//! Hydraulic and thermal erosion.
//!
//! Hydraulic erosion simulates water droplets that pick up, carry and drop
//! sediment. Droplets are processed in fixed-size waves. Inside a wave each
//! droplet reads the same snapshot and records sparse deltas. Deltas are then
//! applied in droplet order on one thread. That keeps the result bit-identical
//! for any rayon thread count while doing the expensive path tracing in
//! parallel.
//!
//! Thermal erosion relaxes slopes above a talus angle. Each iteration reads a
//! snapshot and computes the net material change per cell from the eight
//! neighbours (a gather formulation), so it is parallel and deterministic.

use crate::heightfield::{sediment_map, Heightfield};
use crate::noise::{fbm2, rand_f32, smoothstep};
use crate::{Result, TerraneError};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// Parameters for hydraulic erosion.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ErosionParams {
    /// Total number of droplets (also called iterations).
    pub droplets: u32,
    /// How much direction is kept between steps (0 to 1).
    pub inertia: f32,
    /// Sediment capacity multiplier.
    pub capacity: f32,
    /// Fraction of unused capacity eroded per step.
    pub erosion_rate: f32,
    /// Fraction of excess sediment deposited per step.
    pub deposition_rate: f32,
    /// Fraction of water lost per step.
    pub evaporation: f32,
    /// How strongly downhill slope speeds up the droplet.
    pub gravity: f32,
    /// Minimum slope used for capacity on flat ground.
    pub min_slope: f32,
    /// Brush radius in cells for erosion and deposition.
    pub brush_radius: f32,
    /// Droplet seed.
    pub seed: u64,
    /// Maximum steps per droplet.
    pub max_steps: u32,
    /// Droplets simulated together per wave. Affects batching only; thread count never changes the result.
    pub wave_size: u32,
}

impl Default for ErosionParams {
    fn default() -> Self {
        ErosionParams {
            droplets: 150_000,
            inertia: 0.08,
            capacity: 2.5,
            erosion_rate: 0.25,
            deposition_rate: 0.3,
            evaporation: 0.02,
            gravity: 4.0,
            min_slope: 0.001,
            brush_radius: 2.0,
            seed: 1,
            max_steps: 64,
            wave_size: 512,
        }
    }
}

impl ErosionParams {
    /// Validate all parameters, with clear messages.
    pub fn validate(&self) -> Result<()> {
        let finite = |name: &str, v: f32| -> Result<()> {
            if !v.is_finite() {
                Err(TerraneError::Invalid(format!(
                    "{name} must be a finite number, got {v}"
                )))
            } else {
                Ok(())
            }
        };
        if self.droplets == 0 {
            return Err(TerraneError::Invalid(
                "droplets must be at least 1".to_string(),
            ));
        }
        if self.droplets > 50_000_000 {
            return Err(TerraneError::Invalid(format!(
                "droplets must be at most 50000000, got {}",
                self.droplets
            )));
        }
        finite("inertia", self.inertia)?;
        if !(0.0..=1.0).contains(&self.inertia) {
            return Err(TerraneError::Invalid(format!(
                "inertia must be between 0 and 1, got {}",
                self.inertia
            )));
        }
        finite("capacity", self.capacity)?;
        if self.capacity <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "capacity must be positive, got {}",
                self.capacity
            )));
        }
        finite("erosion_rate", self.erosion_rate)?;
        if !(0.0..=1.0).contains(&self.erosion_rate) {
            return Err(TerraneError::Invalid(format!(
                "erosion_rate must be between 0 and 1, got {}",
                self.erosion_rate
            )));
        }
        finite("deposition_rate", self.deposition_rate)?;
        if !(0.0..=1.0).contains(&self.deposition_rate) {
            return Err(TerraneError::Invalid(format!(
                "deposition_rate must be between 0 and 1, got {}",
                self.deposition_rate
            )));
        }
        finite("evaporation", self.evaporation)?;
        if !(0.0..=1.0).contains(&self.evaporation) {
            return Err(TerraneError::Invalid(format!(
                "evaporation must be between 0 and 1, got {}",
                self.evaporation
            )));
        }
        finite("gravity", self.gravity)?;
        if self.gravity <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "gravity must be positive, got {}",
                self.gravity
            )));
        }
        finite("min_slope", self.min_slope)?;
        if self.min_slope < 0.0 {
            return Err(TerraneError::Invalid(format!(
                "min_slope must be zero or positive, got {}",
                self.min_slope
            )));
        }
        finite("brush_radius", self.brush_radius)?;
        if !(0.5..=32.0).contains(&self.brush_radius) {
            return Err(TerraneError::Invalid(format!(
                "brush_radius must be between 0.5 and 32 cells, got {}",
                self.brush_radius
            )));
        }
        if self.max_steps == 0 || self.max_steps > 4096 {
            return Err(TerraneError::Invalid(format!(
                "max_steps must be between 1 and 4096, got {}",
                self.max_steps
            )));
        }
        if self.wave_size == 0 || self.wave_size > 100_000 {
            return Err(TerraneError::Invalid(format!(
                "wave_size must be between 1 and 100000, got {}",
                self.wave_size
            )));
        }
        Ok(())
    }
}

/// Summary of a hydraulic erosion run.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ErosionReport {
    /// Droplets simulated.
    pub droplets: u32,
    /// Waves used.
    pub waves: u32,
    /// Cells that lost material.
    pub eroded_cells: u32,
    /// Cells that gained material.
    pub deposited_cells: u32,
    /// Largest erosion value.
    pub max_erosion: f32,
    /// Largest deposition value.
    pub max_deposition: f32,
    /// Seed used.
    pub seed: u64,
}

struct Brush {
    offsets: Vec<(i32, i32, f32)>,
}

impl Brush {
    fn new(radius: f32) -> Self {
        if radius <= 0.5 {
            return Brush {
                offsets: vec![(0, 0, 1.0)],
            };
        }
        let ir = radius.ceil() as i32;
        let mut offsets = Vec::new();
        let mut sum = 0.0f32;
        for dy in -ir..=ir {
            for dx in -ir..=ir {
                let d = ((dx * dx + dy * dy) as f32).sqrt();
                if d <= radius {
                    let w = 1.0 - (d / radius).powi(2);
                    let w = w * w;
                    if w > 1e-6 {
                        offsets.push((dx, dy, w));
                        sum += w;
                    }
                }
            }
        }
        if sum <= 0.0 {
            return Brush {
                offsets: vec![(0, 0, 1.0)],
            };
        }
        for o in &mut offsets {
            o.2 /= sum;
        }
        Brush { offsets }
    }
}

/// One cell change.
#[derive(Clone, Copy)]
struct Delta {
    idx: u32,
    amount: f32,
}

struct DropletOutput {
    erode: Vec<Delta>,
    deposit: Vec<Delta>,
    flow: Vec<Delta>,
}

/// Bilinear height and analytic gradient at continuous grid coordinates.
#[inline]
fn height_grad(data: &[f32], w: usize, x: f32, y: f32) -> (f32, f32, f32) {
    let x = x.clamp(0.0, (w - 2) as f32);
    let y = y.clamp(0.0, (w - 2) as f32);
    let ix = x.floor() as usize;
    let iy = y.floor() as usize;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let i = iy * w + ix;
    let a = data[i];
    let b = data[i + 1];
    let c = data[i + w];
    let d = data[i + w + 1];
    let top = a + (b - a) * fx;
    let bot = c + (d - c) * fx;
    let h = top + (bot - top) * fy;
    let gx = (b - a) + ((d - c) - (b - a)) * fy;
    let gy = (c - a) + ((d - b) - (c - a)) * fx;
    (h, gx, gy)
}

#[inline]
fn splat_brush(
    out: &mut Vec<Delta>,
    brush: &Brush,
    x: f32,
    y: f32,
    amount: f32,
    w: usize,
    h: usize,
) {
    let cx = x.round() as i32;
    let cy = y.round() as i32;
    for &(dx, dy, bw) in &brush.offsets {
        let px = cx + dx;
        let py = cy + dy;
        if px >= 0 && py >= 0 && px < w as i32 && py < h as i32 {
            out.push(Delta {
                idx: (py as usize * w + px as usize) as u32,
                amount: amount * bw,
            });
        }
    }
}

#[inline]
fn splat_flow(out: &mut Vec<Delta>, x: f32, y: f32, amount: f32, w: usize, h: usize) {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let corners = [
        (ix, iy, (1.0 - fx) * (1.0 - fy)),
        (ix + 1, iy, fx * (1.0 - fy)),
        (ix, iy + 1, (1.0 - fx) * fy),
        (ix + 1, iy + 1, fx * fy),
    ];
    for (px, py, weight) in corners {
        if px >= 0 && py >= 0 && px < w as i32 && py < h as i32 && weight > 0.0 {
            out.push(Delta {
                idx: (py as usize * w + px as usize) as u32,
                amount: amount * weight,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn simulate_droplet(
    data: &[f32],
    w: usize,
    h: usize,
    params: &ErosionParams,
    brush: &Brush,
    droplet_index: u64,
) -> DropletOutput {
    let mut erode = Vec::new();
    let mut deposit = Vec::new();
    let mut flow = Vec::new();

    let seed = params.seed;
    let x0 = 0.5 + rand_f32(seed, droplet_index, 0) * (w as f32 - 2.0);
    let y0 = 0.5 + rand_f32(seed, droplet_index, 1) * (h as f32 - 2.0);
    let mut x = x0;
    let mut y = y0;
    let mut dir_x = 0.0f32;
    let mut dir_y = 0.0f32;
    let mut speed = 1.0f32;
    let mut water = 1.0f32;
    let mut sediment = 0.0f32;

    let max_x = (w - 2) as f32;
    let max_y = (h - 2) as f32;

    for _ in 0..params.max_steps {
        let (height, gx, gy) = height_grad(data, w, x, y);
        dir_x = dir_x * params.inertia - gx * (1.0 - params.inertia);
        dir_y = dir_y * params.inertia - gy * (1.0 - params.inertia);
        let len = (dir_x * dir_x + dir_y * dir_y).sqrt();
        if len < 1e-12 {
            break;
        }
        dir_x /= len;
        dir_y /= len;

        let nx = x + dir_x;
        let ny = y + dir_y;
        if nx < 0.5 || nx > max_x + 0.5 || ny < 0.5 || ny > max_y + 0.5 {
            break;
        }
        let (next_height, _, _) = height_grad(data, w, nx.clamp(0.0, max_x), ny.clamp(0.0, max_y));
        let dh = next_height - height;

        splat_flow(&mut flow, x, y, water, w, h);

        let slope = (-dh).max(params.min_slope);
        let capacity = slope * speed * water * params.capacity;
        if sediment > capacity || dh > 0.0 {
            let amount = if dh > 0.0 {
                sediment.min(dh)
            } else {
                (sediment - capacity) * params.deposition_rate
            };
            let amount = amount.clamp(0.0, sediment);
            if amount > 0.0 {
                splat_brush(&mut deposit, brush, x, y, amount, w, h);
                sediment -= amount;
            }
        } else {
            let amount = ((capacity - sediment) * params.erosion_rate).max(0.0);
            if amount > 0.0 {
                splat_brush(&mut erode, brush, x, y, amount, w, h);
                sediment += amount;
            }
        }

        speed = (speed * speed + (-dh).max(0.0) * params.gravity)
            .sqrt()
            .min(20.0);
        water *= 1.0 - params.evaporation;
        x = nx.clamp(0.0, max_x);
        y = ny.clamp(0.0, max_y);
        if water < 0.01 {
            break;
        }
    }

    if sediment > 0.0 {
        splat_brush(&mut deposit, brush, x, y, sediment, w, h);
    }

    DropletOutput {
        erode,
        deposit,
        flow,
    }
}

fn blur3_into(src: &[f32], dst: &mut [f32], w: usize, h: usize) {
    dst.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(h - 1);
        for (x, out) in row.iter_mut().enumerate() {
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(w - 1);
            let mut sum = 0.0f32;
            let mut weight = 0.0f32;
            for yy in y0..=y1 {
                for xx in x0..=x1 {
                    let k = if xx == x && yy == y {
                        4.0
                    } else if xx == x || yy == y {
                        2.0
                    } else {
                        1.0
                    };
                    sum += src[yy * w + xx] * k;
                    weight += k;
                }
            }
            *out = sum / weight;
        }
    });
}

fn percentile_high(values: &[f32], pct: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let t = ((pct / 100.0).clamp(0.0, 1.0) * (values.len() - 1) as f32).round() as usize;
    // Select the k-th value in linear time instead of sorting the whole
    // map. The returned value is the same one a full sort would put at t.
    let mut scratch: Vec<f32> = values.to_vec();
    let t = t.min(scratch.len() - 1);
    let (_, picked, _) = scratch.select_nth_unstable_by(t, f32::total_cmp);
    *picked
}

/// Run hydraulic erosion on `hf` in place.
///
/// Fills `erosion`, `deposition`, `flow` and `wetness` maps on `hf`.
pub fn erode_hydraulic(hf: &mut Heightfield, params: &ErosionParams) -> Result<ErosionReport> {
    erode_hydraulic_masked(hf, params, None)
}

/// Run hydraulic erosion with an optional per-cell mask in `0..=1`.
///
/// The mask limits where erosion and deposition apply: a value of 0 leaves
/// the cell unchanged, 1 applies the full droplet change. Flow is recorded
/// everywhere so flow and wetness maps stay complete.
pub fn erode_hydraulic_masked(
    hf: &mut Heightfield,
    params: &ErosionParams,
    mask: Option<&[f32]>,
) -> Result<ErosionReport> {
    let mut runner = HydraulicErosion::new(hf, params, mask)?;
    runner.advance(hf, u32::MAX)?;
    runner.finish(hf)
}

/// Progress of an incremental hydraulic erosion run.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ErosionProgress {
    /// Droplets simulated so far.
    pub droplets_done: u32,
    /// Droplets in the full run (`ErosionParams::droplets`).
    pub droplets_total: u32,
    /// Waves completed so far.
    pub waves_done: u32,
    /// Waves in the full run.
    pub waves_total: u32,
    /// True when all waves are complete.
    pub finished: bool,
}

/// Incremental hydraulic erosion.
///
/// Runs the same droplet waves as [`erode_hydraulic`], a few waves per call,
/// so a caller can report real progress. `advance` changes the heightfield in
/// place; `finish` writes the erosion, deposition, flow, wetness and sediment
/// maps and returns the same report as [`erode_hydraulic`].
pub struct HydraulicErosion {
    params: ErosionParams,
    mask: Option<Vec<f32>>,
    width: usize,
    height: usize,
    brush: Brush,
    droplets_done: u64,
    waves_done: u32,
    waves_total: u32,
    erosion: Vec<f32>,
    deposition: Vec<f32>,
    flow: Vec<f32>,
}

impl HydraulicErosion {
    /// Validate the inputs and prepare a run without changing `hf`.
    pub fn new(hf: &Heightfield, params: &ErosionParams, mask: Option<&[f32]>) -> Result<Self> {
        params.validate()?;
        hf.validate()?;
        if let Some(m) = mask {
            if m.len() != hf.cells() {
                return Err(TerraneError::Invalid(format!(
                    "erosion mask has {} values, expected {}",
                    m.len(),
                    hf.cells()
                )));
            }
            if let Some((i, v)) = m.iter().enumerate().find(|(_, v)| !v.is_finite()) {
                return Err(TerraneError::Invalid(format!(
                    "erosion mask value at index {i} is not finite ({v})"
                )));
            }
        }
        let w = hf.width;
        let h = hf.height;
        let cells = hf.cells();
        if w < 8 || h < 8 {
            return Err(TerraneError::Invalid(format!(
                "erosion needs a grid of at least 8x8 cells, got {w}x{h}"
            )));
        }
        let waves_total = (params.droplets as u64).div_ceil(params.wave_size as u64) as u32;
        Ok(HydraulicErosion {
            params: params.clone(),
            mask: mask.map(|m| m.to_vec()),
            width: w,
            height: h,
            brush: Brush::new(params.brush_radius),
            droplets_done: 0,
            waves_done: 0,
            waves_total,
            erosion: vec![0.0f32; cells],
            deposition: vec![0.0f32; cells],
            flow: vec![0.0f32; cells],
        })
    }

    /// Current progress, counted from completed waves and droplets.
    pub fn progress(&self) -> ErosionProgress {
        ErosionProgress {
            droplets_done: self.droplets_done.min(self.params.droplets as u64) as u32,
            droplets_total: self.params.droplets,
            waves_done: self.waves_done,
            waves_total: self.waves_total,
            finished: self.waves_done >= self.waves_total,
        }
    }

    /// Run at most `max_waves` waves on `hf` and return the new progress.
    pub fn advance(&mut self, hf: &mut Heightfield, max_waves: u32) -> Result<ErosionProgress> {
        if hf.width != self.width || hf.height != self.height {
            return Err(TerraneError::Invalid(format!(
                "erosion run is for {}x{} but the heightfield is {}x{}",
                self.width, self.height, hf.width, hf.height
            )));
        }
        let total = self.params.droplets as u64;
        let wave_size = self.params.wave_size as u64;
        let mut ran = 0u32;
        while self.droplets_done < total && ran < max_waves {
            let count = (total - self.droplets_done).min(wave_size) as usize;
            let base = self.droplets_done;
            let results: Vec<DropletOutput> = (0..count)
                .into_par_iter()
                .map(|i| {
                    simulate_droplet(
                        &hf.data,
                        self.width,
                        self.height,
                        &self.params,
                        &self.brush,
                        base + i as u64,
                    )
                })
                .collect();
            for out in &results {
                for d in &out.erode {
                    let i = d.idx as usize;
                    let m = self.mask.as_ref().map_or(1.0, |m| m[i].clamp(0.0, 1.0));
                    let cur = hf.data[i];
                    let dec = (d.amount * m).min(cur.max(0.0));
                    hf.data[i] = cur - dec;
                    self.erosion[i] += dec;
                }
                for d in &out.deposit {
                    let i = d.idx as usize;
                    let m = self.mask.as_ref().map_or(1.0, |m| m[i].clamp(0.0, 1.0));
                    let amount = d.amount * m;
                    hf.data[i] += amount;
                    self.deposition[i] += amount;
                }
                for d in &out.flow {
                    let i = d.idx as usize;
                    self.flow[i] += d.amount;
                }
            }
            self.droplets_done += count as u64;
            self.waves_done += 1;
            ran += 1;
        }
        Ok(self.progress())
    }

    /// Write the maps for a finished run and return the erosion report.
    pub fn finish(mut self, hf: &mut Heightfield) -> Result<ErosionReport> {
        if hf.width != self.width || hf.height != self.height {
            return Err(TerraneError::Invalid(format!(
                "erosion run is for {}x{} but the heightfield is {}x{}",
                self.width, self.height, hf.width, hf.height
            )));
        }
        if self.waves_done < self.waves_total {
            return Err(TerraneError::Invalid(format!(
                "hydraulic erosion is not finished: {} of {} waves",
                self.waves_done, self.waves_total
            )));
        }
        let w = self.width;
        let h = self.height;
        let cells = self.erosion.len();
        let erosion = std::mem::take(&mut self.erosion);
        let deposition = std::mem::take(&mut self.deposition);
        let flow = std::mem::take(&mut self.flow);

        // Wetness: blurred flow plus blurred deposition moisture.
        let flow_scale = percentile_high(&flow, 99.5).max(1e-9);
        let dep_scale = percentile_high(&deposition, 99.5).max(1e-9);
        let mut flow_norm = vec![0.0f32; cells];
        flow_norm
            .par_chunks_mut(w)
            .enumerate()
            .for_each(|(y, row)| {
                for (x, v) in row.iter_mut().enumerate() {
                    *v = (flow[y * w + x] / flow_scale).min(1.0);
                }
            });
        let mut dep_norm = vec![0.0f32; cells];
        dep_norm.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, v) in row.iter_mut().enumerate() {
                *v = (deposition[y * w + x] / dep_scale).min(1.0);
            }
        });
        let mut wet_flow = vec![0.0f32; cells];
        let mut wet_dep = vec![0.0f32; cells];
        blur3_into(&flow_norm, &mut wet_flow, w, h);
        blur3_into(&dep_norm, &mut wet_dep, w, h);
        let mut wetness: Vec<f32> = wet_flow
            .par_iter()
            .zip(wet_dep.par_iter())
            .map(|(f, d)| (f * 0.8 + d * 0.6).clamp(0.0, 1.0))
            .collect();
        let wet_hi = percentile_high(&wetness, 99.5).max(1e-9);
        wetness.par_iter_mut().for_each(|v| {
            *v = (*v / wet_hi).clamp(0.0, 1.0);
        });

        let eroded_cells = erosion.iter().filter(|&&v| v > 0.0).count() as u32;
        let deposited_cells = deposition.iter().filter(|&&v| v > 0.0).count() as u32;
        let max_erosion = erosion.iter().copied().fold(0.0f32, f32::max);
        let max_deposition = deposition.iter().copied().fold(0.0f32, f32::max);

        hf.maps.erosion = erosion;
        hf.maps.deposition = deposition;
        hf.maps.flow = flow;
        hf.maps.wetness = wetness;
        hf.maps.sediment =
            sediment_map(&hf.maps.erosion, &hf.maps.deposition, &hf.maps.flow, cells);

        Ok(ErosionReport {
            droplets: self.params.droplets,
            waves: self.waves_total,
            eroded_cells,
            deposited_cells,
            max_erosion,
            max_deposition,
            seed: self.params.seed,
        })
    }
}

/// Parameters for thermal erosion.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ThermalParams {
    /// Talus angle in degrees (0 to 89).
    pub talus_angle_deg: f32,
    /// Number of relaxation iterations.
    pub iterations: u32,
    /// Relaxation rate (0 to 1).
    pub rate: f32,
}

impl Default for ThermalParams {
    fn default() -> Self {
        ThermalParams {
            talus_angle_deg: 35.0,
            iterations: 40,
            rate: 0.5,
        }
    }
}

impl ThermalParams {
    /// Validate parameters.
    pub fn validate(&self) -> Result<()> {
        if !self.talus_angle_deg.is_finite()
            || self.talus_angle_deg < 0.0
            || self.talus_angle_deg >= 89.0
        {
            return Err(TerraneError::Invalid(format!(
                "talus_angle_deg must be between 0 and 89, got {}",
                self.talus_angle_deg
            )));
        }
        if self.iterations > 10_000 {
            return Err(TerraneError::Invalid(format!(
                "iterations must be at most 10000, got {}",
                self.iterations
            )));
        }
        if !self.rate.is_finite() || !(0.0..=1.0).contains(&self.rate) {
            return Err(TerraneError::Invalid(format!(
                "thermal rate must be between 0 and 1, got {}",
                self.rate
            )));
        }
        Ok(())
    }
}

/// Summary of a thermal erosion run.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ThermalReport {
    /// Iterations run.
    pub iterations: u32,
    /// Cells that moved material on the last iteration.
    pub moved_cells: u32,
    /// Largest absolute height change on the last iteration.
    pub max_change: f32,
    /// True when a rock hardness map was used.
    pub used_hardness: bool,
}

/// Run thermal erosion on `hf` in place.
///
/// `hardness` is an optional per-cell map in `[0, 1]`. Hard rock gets a higher
/// effective talus angle, so hard layers stand as cliffs and ledges while soft
/// layers relax.
pub fn erode_thermal(
    hf: &mut Heightfield,
    params: &ThermalParams,
    hardness: Option<&[f32]>,
) -> Result<ThermalReport> {
    erode_thermal_masked(hf, params, hardness, None)
}

/// Run thermal erosion with an optional per-cell mask in `0..=1`.
///
/// The mask scales the relaxation change per cell: 0 freezes the cell, 1
/// relaxes it fully.
pub fn erode_thermal_masked(
    hf: &mut Heightfield,
    params: &ThermalParams,
    hardness: Option<&[f32]>,
    mask: Option<&[f32]>,
) -> Result<ThermalReport> {
    params.validate()?;
    hf.validate()?;
    if let Some(m) = mask {
        if m.len() != hf.cells() {
            return Err(TerraneError::Invalid(format!(
                "thermal mask has {} values, expected {}",
                m.len(),
                hf.cells()
            )));
        }
        if let Some((i, v)) = m.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(TerraneError::Invalid(format!(
                "thermal mask value at index {i} is not finite ({v})"
            )));
        }
    }
    let w = hf.width;
    let h = hf.height;
    let cells = hf.cells();
    if let Some(hd) = hardness {
        if hd.len() != cells {
            return Err(TerraneError::Invalid(format!(
                "hardness map has {} values, expected {cells}",
                hd.len()
            )));
        }
        if let Some((i, v)) = hd.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(TerraneError::Invalid(format!(
                "hardness map value at index {i} is not finite ({v})"
            )));
        }
    }
    let dx_m = hf.meta.world_size_m / (w.saturating_sub(1).max(1)) as f32;
    let dz_m = hf.meta.world_size_m / (h.saturating_sub(1).max(1)) as f32;
    let talus = params.talus_angle_deg.to_radians().tan();
    let hscale = hf.meta.height_scale_m;
    let rate = params.rate * 0.25;

    let mut moved_cells = 0u32;
    let mut max_change = 0.0f32;
    let mut delta = vec![0.0f32; cells];

    for _ in 0..params.iterations {
        let data = &hf.data;
        delta.par_chunks_mut(w).enumerate().for_each(|(y, drow)| {
            for (x, d) in drow.iter_mut().enumerate() {
                let i = y * w + x;
                let hi = data[i];
                let hard_i = hardness.map_or(1.0, |hd| hd[i].clamp(0.0, 1.0));
                let mut change = 0.0f32;
                let y0 = y.saturating_sub(1);
                let y1 = (y + 1).min(h - 1);
                let x0 = x.saturating_sub(1);
                let x1 = (x + 1).min(w - 1);
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        if nx == x && ny == y {
                            continue;
                        }
                        let j = ny * w + nx;
                        let hn = data[j];
                        let dist_m = (((nx as f32 - x as f32) * dx_m).powi(2)
                            + ((ny as f32 - y as f32) * dz_m).powi(2))
                        .sqrt();
                        let base_thresh = talus * dist_m / hscale;
                        if hi > hn {
                            let thresh = base_thresh * (0.35 + 0.65 * hard_i);
                            let excess = hi - hn - thresh;
                            if excess > 0.0 {
                                change -= excess * rate;
                            }
                        } else if hn > hi {
                            let hard_n = hardness.map_or(1.0, |hd| hd[j].clamp(0.0, 1.0));
                            let thresh = base_thresh * (0.35 + 0.65 * hard_n);
                            let excess = hn - hi - thresh;
                            if excess > 0.0 {
                                change += excess * rate;
                            }
                        }
                    }
                }
                *d = change;
            }
        });
        moved_cells = 0;
        max_change = 0.0;
        for (i, (h, &d)) in hf.data.iter_mut().zip(delta.iter()).enumerate() {
            let d = d * mask.map_or(1.0, |m| m[i].clamp(0.0, 1.0));
            if d != 0.0 {
                moved_cells += 1;
                let ad = d.abs();
                if ad > max_change {
                    max_change = ad;
                }
                *h = (*h + d).max(0.0);
            }
        }
    }

    Ok(ThermalReport {
        iterations: params.iterations,
        moved_cells,
        max_change,
        used_hardness: hardness.is_some(),
    })
}

/// Build a procedural rock hardness map with horizontal strata in elevation.
///
/// `layers` controls how many hard bands appear from the lowest to the highest
/// point. Values are in `[0, 1]`, where 1 is hardest.
pub fn strata_hardness(hf: &Heightfield, layers: u32, seed: u64) -> Result<Vec<f32>> {
    hf.validate()?;
    if layers == 0 || layers > 512 {
        return Err(TerraneError::Invalid(format!(
            "strata layers must be between 1 and 512, got {layers}"
        )));
    }
    let w = hf.width;
    let h = hf.height;
    let (min, max) = hf.min_max();
    let span = (max - min).max(1e-6);
    let mut out = vec![0.0f32; hf.cells()];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let v = y as f32 / (h.saturating_sub(1).max(1)) as f32;
        for (x, cell) in row.iter_mut().enumerate() {
            let u = x as f32 / (w.saturating_sub(1).max(1)) as f32;
            let height = (hf.data[y * w + x] - min) / span;
            let warp = fbm2(u * 3.0 + 1.3, v * 3.0 + 2.7, seed, 3, 2.0, 0.5) * 0.9;
            let band = (height * layers as f32 * std::f32::consts::TAU + warp).sin();
            let layer = smoothstep(-0.25, 0.25, band);
            let patch = 0.5
                + 0.5
                    * fbm2(
                        u * 7.0 + 4.1,
                        v * 7.0 + 8.3,
                        seed.wrapping_add(17),
                        4,
                        2.0,
                        0.5,
                    );
            *cell = (0.25 + 0.5 * layer + 0.25 * patch).clamp(0.0, 1.0);
        }
    });
    Ok(out)
}
