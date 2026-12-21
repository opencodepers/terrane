//! Erosion and surface-process suite beyond hydraulic and thermal erosion.
//!
//! Every operator is deterministic for a given seed, grid and metadata and
//! writes its process fields into the four optional maps of the heightfield:
//! `erosion` (material or snow removed), `deposition` (material gained),
//! `flow` (process flux, for example water discharge, ice discharge, wave
//! energy or debris transport) and `wetness` (a normalized 0..1 process map).
//! Each operator validates a per-cell mask in `0..=1` when one is given.

use crate::heightfield::{sediment_map, Heightfield};
use crate::noise::{hash2, smoothstep};
use crate::{Result, TerraneError};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Summary of a process run from [`ProcessParams`].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProcessReport {
    /// Operator name (`fluvial`, `coastal`, `wind`, `glacial`, `snow`, `debris`).
    pub operator: String,
    /// Iterations run.
    pub iterations: u32,
    /// Cells that lost material.
    pub eroded_cells: u32,
    /// Cells that gained material.
    pub deposited_cells: u32,
    /// Largest erosion value.
    pub max_erosion: f32,
    /// Largest deposition value.
    pub max_deposition: f32,
    /// Total material removed (sum of erosion).
    pub total_erosion: f32,
    /// Total material added (sum of deposition).
    pub total_deposition: f32,
    /// Seed used.
    pub seed: u64,
}

fn check_finite_mask(mask: Option<&[f32]>, cells: usize, name: &str) -> Result<()> {
    if let Some(m) = mask {
        if m.len() != cells {
            return Err(TerraneError::Invalid(format!(
                "{name} mask has {} values, expected {cells}",
                m.len()
            )));
        }
        if let Some((i, v)) = m.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(TerraneError::Invalid(format!(
                "{name} mask value at index {i} is not finite ({v})"
            )));
        }
    }
    Ok(())
}

fn check_range(name: &str, v: f32, lo: f32, hi: f32) -> Result<()> {
    if !v.is_finite() || v < lo || v > hi {
        return Err(TerraneError::Invalid(format!(
            "{name} must be between {lo} and {hi}, got {v}"
        )));
    }
    Ok(())
}

fn check_positive(name: &str, v: f32) -> Result<()> {
    if !v.is_finite() || v <= 0.0 {
        return Err(TerraneError::Invalid(format!(
            "{name} must be a positive finite number, got {v}"
        )));
    }
    Ok(())
}

fn mask_at(mask: Option<&[f32]>, i: usize) -> f32 {
    mask.map_or(1.0, |m| m[i].clamp(0.0, 1.0))
}

fn percentile_high(values: &[f32], pct: f32) -> f32 {
    let mut sorted: Vec<f32> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return 0.0;
    }
    sorted.sort_unstable_by(f32::total_cmp);
    let t = ((pct / 100.0).clamp(0.0, 1.0) * (sorted.len() - 1) as f32).round() as usize;
    sorted[t]
}

fn normalize_map(raw: &[f32]) -> Vec<f32> {
    let hi = percentile_high(raw, 99.5).max(1e-12);
    raw.iter().map(|&v| (v / hi).clamp(0.0, 1.0)).collect()
}

fn totals(erosion: &[f32], deposition: &[f32]) -> (u32, u32, f32, f32, f32, f32) {
    let eroded_cells = erosion.iter().filter(|&&v| v > 0.0).count() as u32;
    let deposited_cells = deposition.iter().filter(|&&v| v > 0.0).count() as u32;
    let max_erosion = erosion.iter().copied().fold(0.0f32, f32::max);
    let max_deposition = deposition.iter().copied().fold(0.0f32, f32::max);
    let total_erosion = erosion.iter().map(|&v| v as f64).sum::<f64>() as f32;
    let total_deposition = deposition.iter().map(|&v| v as f64).sum::<f64>() as f32;
    (
        eroded_cells,
        deposited_cells,
        max_erosion,
        max_deposition,
        total_erosion,
        total_deposition,
    )
}

/// Monotonic key for f32 that sorts in the same order as `total_cmp`.
#[inline]
fn order_key(v: f32) -> u32 {
    let bits = v.to_bits();
    if bits & 0x8000_0000 != 0 {
        !bits
    } else {
        bits | 0x8000_0000
    }
}

const NEIGHBORS: [(i32, i32); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];

/// Steepest-descent D8 receiver per cell. `receiver[i] == usize::MAX` means
/// the cell drains out of the grid or has no lower neighbour. Slopes are in
/// grid height units per cell of distance.
fn d8_receivers(data: &[f32], w: usize, h: usize) -> (Vec<usize>, Vec<f32>) {
    let cells = w * h;
    let mut receiver = vec![usize::MAX; cells];
    let mut slope = vec![0.0f32; cells];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let hi = data[i];
            let mut best = 0.0f32;
            let mut best_j = usize::MAX;
            for &(dx, dy) in &NEIGHBORS {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                let d = if dx != 0 && dy != 0 {
                    std::f32::consts::SQRT_2
                } else {
                    1.0
                };
                let s = (hi - data[j]) / d;
                if s > best {
                    best = s;
                    best_j = j;
                }
            }
            receiver[i] = best_j;
            slope[i] = best;
        }
    }
    (receiver, slope)
}

/// Fill depressions with a priority flood so every interior cell drains.
fn fill_depressions(data: &[f32], w: usize, h: usize) -> Vec<f32> {
    let cells = w * h;
    let eps = 1e-6f32;
    let mut filled = data.to_vec();
    let mut closed = vec![false; cells];
    let mut heap: BinaryHeap<Reverse<(u32, usize)>> = BinaryHeap::new();
    for x in 0..w {
        for &y in &[0usize, h - 1] {
            let i = y * w + x;
            if !closed[i] {
                closed[i] = true;
                heap.push(Reverse((order_key(filled[i]), i)));
            }
        }
    }
    for y in 0..h {
        for &x in &[0usize, w - 1] {
            let i = y * w + x;
            if !closed[i] {
                closed[i] = true;
                heap.push(Reverse((order_key(filled[i]), i)));
            }
        }
    }
    while let Some(Reverse((_, i))) = heap.pop() {
        let x = i % w;
        let y = i / w;
        let hi = filled[i];
        for &(dx, dy) in &NEIGHBORS {
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                continue;
            }
            let j = ny as usize * w + nx as usize;
            if closed[j] {
                continue;
            }
            closed[j] = true;
            if filled[j] <= hi {
                filled[j] = hi + eps;
            }
            heap.push(Reverse((order_key(filled[j]), j)));
        }
    }
    filled
}

fn descending_order(data: &[f32]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..data.len()).collect();
    order.sort_unstable_by(|&a, &b| data[b].total_cmp(&data[a]).then(a.cmp(&b)));
    order
}

/// Compute flow accumulation over a receiver array. `local` is the water or
/// ice supplied at each cell. Cells are visited in topological order.
fn accumulate_flow(data: &[f32], receiver: &[usize], local: &[f32], order: &[usize]) -> Vec<f32> {
    let mut acc = local.to_vec();
    for &i in order {
        let r = receiver[i];
        if r != usize::MAX && data[r] <= data[i] + 1e-12 {
            acc[r] += acc[i];
        }
    }
    acc
}

/// Sample a heightfield bilinearly at grid coordinates.
fn sample_bilinear(data: &[f32], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    let ix = x.floor() as usize;
    let iy = y.floor() as usize;
    let ix1 = (ix + 1).min(w - 1);
    let iy1 = (iy + 1).min(h - 1);
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let a = data[iy * w + ix];
    let b = data[iy * w + ix1];
    let c = data[iy1 * w + ix];
    let d = data[iy1 * w + ix1];
    (a + (b - a) * fx) + ((c + (d - c) * fx) - (a + (b - a) * fx)) * fy
}

/// Parameters for stream-power fluvial erosion.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FluvialParams {
    /// Time steps (flow routing and incision passes).
    pub iterations: u32,
    /// Rainfall supply multiplier.
    pub precipitation: f32,
    /// Stream-power erodibility K.
    pub erodibility: f32,
    /// Drainage-area exponent m.
    pub m: f32,
    /// Slope exponent n.
    pub n: f32,
    /// Time step length.
    pub dt: f32,
    /// Fraction of detached material redeposited on low slopes.
    pub deposition_rate: f32,
    /// Maximum incision per cell per step, in normalized height.
    pub max_incision: f32,
    /// Seed for deterministic rainfall and erodibility variation.
    pub seed: u64,
}

impl Default for FluvialParams {
    fn default() -> Self {
        FluvialParams {
            iterations: 16,
            precipitation: 1.0,
            erodibility: 0.04,
            m: 0.5,
            n: 1.0,
            dt: 1.0,
            deposition_rate: 0.25,
            max_incision: 0.02,
            seed: 7,
        }
    }
}

impl FluvialParams {
    /// Validate parameters.
    pub fn validate(&self) -> Result<()> {
        if self.iterations == 0 || self.iterations > 200 {
            return Err(TerraneError::Invalid(format!(
                "fluvial iterations must be between 1 and 200, got {}",
                self.iterations
            )));
        }
        check_range("precipitation", self.precipitation, 0.0, 100.0)?;
        check_range("erodibility", self.erodibility, 0.0, 1.0)?;
        check_range("m", self.m, 0.0, 2.0)?;
        check_range("n", self.n, 0.0, 2.0)?;
        check_range("dt", self.dt, 0.0, 10.0)?;
        check_range("deposition_rate", self.deposition_rate, 0.0, 1.0)?;
        check_range("max_incision", self.max_incision, 1e-6, 0.25)?;
        Ok(())
    }
}

/// Stream-power fluvial erosion (detachment-limited incision with optional
/// low-slope redeposition). Fills depressions, routes D8 flow, accumulates
/// discharge and erodes with `K * A^m * S^n * dt`.
pub fn erode_fluvial(hf: &mut Heightfield, params: &FluvialParams) -> Result<ProcessReport> {
    erode_fluvial_masked(hf, params, None)
}

/// Fluvial erosion with an optional per-cell mask in `0..=1`.
pub fn erode_fluvial_masked(
    hf: &mut Heightfield,
    params: &FluvialParams,
    mask: Option<&[f32]>,
) -> Result<ProcessReport> {
    params.validate()?;
    hf.validate()?;
    let cells = hf.cells();
    check_finite_mask(mask, cells, "fluvial")?;
    let w = hf.width;
    let h = hf.height;
    if w < 8 || h < 8 {
        return Err(TerraneError::Invalid(format!(
            "fluvial erosion needs a grid of at least 8x8 cells, got {w}x{h}"
        )));
    }
    let mut erosion = vec![0.0f32; cells];
    let mut deposition = vec![0.0f32; cells];
    let mut flow = vec![0.0f32; cells];

    for iter in 0..params.iterations {
        let filled = fill_depressions(&hf.data, w, h);
        let (receiver, slope) = d8_receivers(&filled, w, h);
        let order = descending_order(&filled);
        let local: Vec<f32> = (0..cells)
            .map(|i| {
                let x = (i % w) as i32;
                let y = (i / w) as i32;
                let n = hash2(params.seed.wrapping_add(iter as u64), x, y);
                let jitter = 0.85 + 0.30 * ((n >> 40) as f32 / 16_777_216.0);
                params.precipitation * jitter * mask_at(mask, i)
            })
            .collect();
        let acc = accumulate_flow(&filled, &receiver, &local, &order);
        let step_ero: Vec<f32> = (0..cells)
            .into_par_iter()
            .map(|i| {
                if receiver[i] == usize::MAX {
                    return 0.0;
                }
                let a = acc[i].max(0.0);
                let s = slope[i].max(0.0);
                let m = mask_at(mask, i);
                let inc =
                    params.erodibility * params.dt * a.powf(params.m) * s.powf(params.n) * 0.02 * m;
                inc.min(params.max_incision).min(hf.data[i].max(0.0))
            })
            .collect();
        for i in 0..cells {
            let e = step_ero[i];
            if e <= 0.0 {
                continue;
            }
            if params.deposition_rate > 0.0 {
                let low = 1.0 - smoothstep(0.002, 0.03, slope[i]);
                let target = if receiver[i] != usize::MAX {
                    receiver[i]
                } else {
                    i
                };
                let dep = e * params.deposition_rate * low * mask_at(mask, target);
                if dep > 0.0 {
                    hf.data[target] += dep;
                    deposition[target] += dep;
                }
            }
            hf.data[i] = (hf.data[i] - e).max(0.0);
            erosion[i] += e;
        }
        flow.par_iter_mut().enumerate().for_each(|(i, f)| {
            if acc[i] > *f {
                *f = acc[i];
            }
        });
    }
    hf.maps.wetness = normalize_map(&flow);
    hf.maps.erosion = erosion;
    hf.maps.deposition = deposition;
    hf.maps.flow = flow;
    hf.maps.sediment = sediment_map(
        &hf.maps.erosion,
        &hf.maps.deposition,
        &hf.maps.flow,
        hf.cells(),
    );
    let (eroded_cells, deposited_cells, max_erosion, max_deposition, te, td) =
        totals(&hf.maps.erosion, &hf.maps.deposition);
    Ok(ProcessReport {
        operator: "fluvial".to_string(),
        iterations: params.iterations,
        eroded_cells,
        deposited_cells,
        max_erosion,
        max_deposition,
        total_erosion: te,
        total_deposition: td,
        seed: params.seed,
    })
}

/// Parameters for coastal wave erosion.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CoastalParams {
    /// Wave steps.
    pub iterations: u32,
    /// Sea level in normalized grid height (0 to 1).
    pub sea_level: f32,
    /// Direction waves travel toward, in degrees (0 is +x, 90 is +y).
    pub wave_azimuth_deg: f32,
    /// Deep-water wave height in metres.
    pub wave_height_m: f32,
    /// Wave power multiplier.
    pub wave_power: f32,
    /// Maximum erosion per cell per step, in normalized height.
    pub max_erosion: f32,
    /// Seed for deterministic wave and cliff variation.
    pub seed: u64,
}

impl Default for CoastalParams {
    fn default() -> Self {
        CoastalParams {
            iterations: 12,
            sea_level: 0.35,
            wave_azimuth_deg: 270.0,
            wave_height_m: 4.0,
            wave_power: 0.6,
            max_erosion: 0.02,
            seed: 11,
        }
    }
}

impl CoastalParams {
    /// Validate parameters.
    pub fn validate(&self) -> Result<()> {
        if self.iterations == 0 || self.iterations > 200 {
            return Err(TerraneError::Invalid(format!(
                "coastal iterations must be between 1 and 200, got {}",
                self.iterations
            )));
        }
        check_range("sea_level", self.sea_level, 0.0, 1.0)?;
        if !self.wave_azimuth_deg.is_finite() {
            return Err(TerraneError::Invalid(
                "wave_azimuth_deg must be finite".to_string(),
            ));
        }
        check_positive("wave_height_m", self.wave_height_m)?;
        check_range("wave_power", self.wave_power, 0.0, 10.0)?;
        check_range("max_erosion", self.max_erosion, 1e-6, 0.25)?;
        Ok(())
    }
}

fn coastal_energy(hf: &Heightfield, p: &CoastalParams, iter: u32) -> (Vec<f32>, Vec<f32>) {
    let w = hf.width;
    let h = hf.height;
    let cells = w * h;
    let ang = p.wave_azimuth_deg.to_radians();
    let (dx, dy) = (ang.cos(), ang.sin());
    let sea = p.sea_level;
    let max_fetch = 64usize;
    let wave_h = (p.wave_height_m / 2.0).clamp(0.1, 4.0);
    // Fetch length (water steps upwind) for every water cell.
    let fetch: Vec<f32> = (0..cells)
        .into_par_iter()
        .map(|i| {
            if hf.data[i] >= sea {
                return 0.0;
            }
            let x = (i % w) as f32 + 0.5;
            let y = (i / w) as f32 + 0.5;
            let mut steps = 0usize;
            for s in 1..=max_fetch {
                let px = x - dx * s as f32;
                let py = y - dy * s as f32;
                if px < 0.0 || py < 0.0 || px >= w as f32 || py >= h as f32 {
                    break;
                }
                let j = (py.floor() as usize) * w + px.floor() as usize;
                if hf.data[j] >= sea {
                    break;
                }
                steps = s;
            }
            steps as f32 / max_fetch as f32
        })
        .collect();
    let water_energy: Vec<f32> = (0..cells)
        .into_par_iter()
        .map(|i| {
            if hf.data[i] >= sea {
                return 0.0;
            }
            let depth = (sea - hf.data[i]).max(1e-4);
            let shoal = (0.02 / depth).clamp(0.5, 3.0);
            let f = fetch[i].sqrt();
            let n = hash2(
                p.seed.wrapping_add(iter as u64),
                (i % w) as i32,
                (i / w) as i32,
            );
            let jitter = 0.85 + 0.3 * ((n >> 40) as f32 / 16_777_216.0);
            wave_h * wave_h * 0.5 * shoal * (0.25 + 0.75 * f) * jitter
        })
        .collect();
    // Energy that reaches land: sample water upwind within two cells.
    let reach = (p.wave_height_m / hf.meta.height_scale_m) * 3.0 + 0.01;
    let attack: Vec<f32> = (0..cells)
        .into_par_iter()
        .map(|i| {
            let hi = hf.data[i];
            if hi < sea || hi - sea > reach {
                return 0.0;
            }
            let x = i % w;
            let y = i / w;
            let mut best = 0.0f32;
            for step in 1..=2 {
                for side in [-1.0f32, 0.0, 1.0] {
                    let sx = x as f32 - dx * step as f32 - dy * side;
                    let sy = y as f32 - dy * step as f32 + dx * side;
                    let ix = sx.round() as i32;
                    let iy = sy.round() as i32;
                    if ix < 0 || iy < 0 || ix >= w as i32 || iy >= h as i32 {
                        continue;
                    }
                    let j = iy as usize * w + ix as usize;
                    if hf.data[j] < sea {
                        let decay = if step == 1 { 1.0 } else { 0.55 } / (1.0 + side.abs() * 0.5);
                        best = best.max(water_energy[j] * decay);
                    }
                }
            }
            best
        })
        .collect();
    (water_energy, attack)
}

/// Coastal wave erosion. Waves approach from the wave azimuth, shoal on
/// shallow water and attack land cells within wave reach of the shoreline.
/// Eroded material is deposited on adjacent lower or submerged cells.
pub fn erode_coastal(hf: &mut Heightfield, params: &CoastalParams) -> Result<ProcessReport> {
    erode_coastal_masked(hf, params, None)
}

/// Coastal erosion with an optional per-cell mask in `0..=1`.
pub fn erode_coastal_masked(
    hf: &mut Heightfield,
    params: &CoastalParams,
    mask: Option<&[f32]>,
) -> Result<ProcessReport> {
    params.validate()?;
    hf.validate()?;
    let cells = hf.cells();
    check_finite_mask(mask, cells, "coastal")?;
    let w = hf.width;
    let h = hf.height;
    if w < 8 || h < 8 {
        return Err(TerraneError::Invalid(format!(
            "coastal erosion needs a grid of at least 8x8 cells, got {w}x{h}"
        )));
    }
    let mut erosion = vec![0.0f32; cells];
    let mut deposition = vec![0.0f32; cells];
    let mut flow = vec![0.0f32; cells];
    let mut energy_last = vec![0.0f32; cells];

    for iter in 0..params.iterations {
        let (water_energy, attack) = coastal_energy(hf, params, iter);
        let sea = params.sea_level;
        let (_receiver, slope) = d8_receivers(&hf.data, w, h);
        let step_ero: Vec<f32> = (0..cells)
            .into_par_iter()
            .map(|i| {
                let a = attack[i];
                if a <= 0.0 {
                    return 0.0;
                }
                let cliff = 1.0 + slope[i].max(0.0) * 12.0;
                let e = params.wave_power * 0.05 * a * cliff * mask_at(mask, i) * 0.5;
                e.min(params.max_erosion).min((hf.data[i] - sea).max(0.0))
            })
            .collect();
        let mut step_dep = vec![0.0f32; cells];
        for i in 0..cells {
            let e = step_ero[i];
            if e <= 0.0 {
                continue;
            }
            let x = i % w;
            let y = i / w;
            let hi = hf.data[i];
            let mut weights: Vec<(usize, f32)> = Vec::new();
            let mut sum = 0.0f32;
            for &(dx, dy) in &NEIGHBORS {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if hf.data[j] < hi {
                    let submerged = hf.data[j] < sea;
                    let drop = (hi - hf.data[j]).max(1e-5);
                    let wt = drop * if submerged { 4.0 } else { 1.0 };
                    weights.push((j, wt));
                    sum += wt;
                }
            }
            if weights.is_empty() {
                step_dep[i] += e;
                hf.data[i] += e;
                deposition[i] += e;
            } else {
                for (j, wt) in weights {
                    let d = e * wt / sum * mask_at(mask, j);
                    if d > 0.0 {
                        step_dep[j] += d;
                        hf.data[j] += d;
                        deposition[j] += d;
                    }
                }
            }
        }
        for (i, v) in hf.data.iter_mut().enumerate() {
            let e = step_ero[i];
            if e > 0.0 {
                *v = (*v - e).max(0.0);
                erosion[i] += e;
            }
        }
        for i in 0..cells {
            let total = water_energy[i] + attack[i];
            if total > flow[i] {
                flow[i] = total;
            }
            energy_last[i] = attack[i];
        }
    }
    hf.maps.wetness = normalize_map(&energy_last);
    hf.maps.erosion = erosion;
    hf.maps.deposition = deposition;
    hf.maps.flow = flow;
    hf.maps.sediment = sediment_map(
        &hf.maps.erosion,
        &hf.maps.deposition,
        &hf.maps.flow,
        hf.cells(),
    );
    let (eroded_cells, deposited_cells, max_erosion, max_deposition, te, td) =
        totals(&hf.maps.erosion, &hf.maps.deposition);
    Ok(ProcessReport {
        operator: "coastal".to_string(),
        iterations: params.iterations,
        eroded_cells,
        deposited_cells,
        max_erosion,
        max_deposition,
        total_erosion: te,
        total_deposition: td,
        seed: params.seed,
    })
}

/// Parameters for wind (aeolian) erosion.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WindParams {
    /// Saltation steps.
    pub iterations: u32,
    /// Direction the wind blows toward, in degrees (0 is +x, 90 is +y).
    pub wind_azimuth_deg: f32,
    /// Entrainment strength.
    pub strength: f32,
    /// Saltation jump length in cells.
    pub saltation_length: f32,
    /// Maximum erosion per cell per step, in normalized height.
    pub max_erosion: f32,
    /// Seed for deterministic gust variation.
    pub seed: u64,
}

impl Default for WindParams {
    fn default() -> Self {
        WindParams {
            iterations: 16,
            wind_azimuth_deg: 270.0,
            strength: 0.35,
            saltation_length: 2.5,
            max_erosion: 0.015,
            seed: 13,
        }
    }
}

impl WindParams {
    /// Validate parameters.
    pub fn validate(&self) -> Result<()> {
        if self.iterations == 0 || self.iterations > 200 {
            return Err(TerraneError::Invalid(format!(
                "wind iterations must be between 1 and 200, got {}",
                self.iterations
            )));
        }
        if !self.wind_azimuth_deg.is_finite() {
            return Err(TerraneError::Invalid(
                "wind_azimuth_deg must be finite".to_string(),
            ));
        }
        check_range("strength", self.strength, 0.0, 2.0)?;
        check_range("saltation_length", self.saltation_length, 0.5, 32.0)?;
        check_range("max_erosion", self.max_erosion, 1e-6, 0.25)?;
        Ok(())
    }
}

/// Wind erosion. Exposed upwind slopes and crests lose material; the eroded
/// material saltates downwind and is deposited, conserving mass.
pub fn erode_wind(hf: &mut Heightfield, params: &WindParams) -> Result<ProcessReport> {
    erode_wind_masked(hf, params, None)
}

/// Wind erosion with an optional per-cell mask in `0..=1`.
pub fn erode_wind_masked(
    hf: &mut Heightfield,
    params: &WindParams,
    mask: Option<&[f32]>,
) -> Result<ProcessReport> {
    params.validate()?;
    hf.validate()?;
    let cells = hf.cells();
    check_finite_mask(mask, cells, "wind")?;
    let w = hf.width;
    let h = hf.height;
    if w < 8 || h < 8 {
        return Err(TerraneError::Invalid(format!(
            "wind erosion needs a grid of at least 8x8 cells, got {w}x{h}"
        )));
    }
    let ang = params.wind_azimuth_deg.to_radians();
    let (dx, dy) = (ang.cos(), ang.sin());
    let mut erosion = vec![0.0f32; cells];
    let mut deposition = vec![0.0f32; cells];
    let mut flow = vec![0.0f32; cells];

    for iter in 0..params.iterations {
        let step_ero: Vec<f32> = (0..cells)
            .into_par_iter()
            .map(|i| {
                let x = (i % w) as f32;
                let y = (i / w) as f32;
                let up = sample_bilinear(&hf.data, w, h, x - dx * 1.5, y - dy * 1.5);
                let exposed = (hf.data[i] - up).max(0.0);
                if exposed <= 1e-6 {
                    return 0.0;
                }
                let n = hash2(
                    params
                        .seed
                        .wrapping_add(iter as u64)
                        .wrapping_mul(0x9E37_79B9),
                    (i % w) as i32,
                    (i / w) as i32,
                );
                let gust = 0.7 + 0.6 * ((n >> 40) as f32 / 16_777_216.0);
                let e = params.strength * exposed * 0.5 * gust * mask_at(mask, i);
                e.min(params.max_erosion).min(hf.data[i].max(0.0))
            })
            .collect();
        let mut step_dep = vec![0.0f32; cells];
        for i in 0..cells {
            let e = step_ero[i];
            if e <= 0.0 {
                continue;
            }
            let x = (i % w) as f32 + dx * params.saltation_length;
            let y = (i / w) as f32 + dy * params.saltation_length;
            let tx = x.clamp(0.0, (w - 1) as f32);
            let ty = y.clamp(0.0, (h - 1) as f32);
            let ix = tx.floor() as usize;
            let iy = ty.floor() as usize;
            let ix1 = (ix + 1).min(w - 1);
            let iy1 = (iy + 1).min(h - 1);
            let fx = tx - ix as f32;
            let fy = ty - iy as f32;
            let corners = [
                (iy * w + ix, (1.0 - fx) * (1.0 - fy)),
                (iy * w + ix1, fx * (1.0 - fy)),
                (iy1 * w + ix, (1.0 - fx) * fy),
                (iy1 * w + ix1, fx * fy),
            ];
            for (j, wt) in corners {
                let d = e * wt * mask_at(mask, j);
                if d > 0.0 {
                    step_dep[j] += d;
                    hf.data[j] += d;
                    deposition[j] += d;
                }
            }
            hf.data[i] = (hf.data[i] - e).max(0.0);
            erosion[i] += e;
            flow[i] += e;
        }
        let _ = step_dep;
    }
    hf.maps.wetness = normalize_map(&flow);
    hf.maps.erosion = erosion;
    hf.maps.deposition = deposition;
    hf.maps.flow = flow;
    hf.maps.sediment = sediment_map(
        &hf.maps.erosion,
        &hf.maps.deposition,
        &hf.maps.flow,
        hf.cells(),
    );
    let (eroded_cells, deposited_cells, max_erosion, max_deposition, te, td) =
        totals(&hf.maps.erosion, &hf.maps.deposition);
    Ok(ProcessReport {
        operator: "wind".to_string(),
        iterations: params.iterations,
        eroded_cells,
        deposited_cells,
        max_erosion,
        max_deposition,
        total_erosion: te,
        total_deposition: td,
        seed: params.seed,
    })
}

/// Parameters for glacial erosion.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GlacialParams {
    /// Ice-flow steps.
    pub iterations: u32,
    /// Equilibrium line in normalized grid height (0 to 1).
    pub snowline: f32,
    /// Accumulation multiplier above the snowline.
    pub accumulation_rate: f32,
    /// Abrasion coefficient (proportional to ice discharge and slope).
    pub abrasion_rate: f32,
    /// Plucking coefficient (proportional to discharge and slope squared).
    pub plucking_rate: f32,
    /// Maximum erosion per cell per step, in normalized height.
    pub max_erosion: f32,
    /// Seed for deterministic accumulation variation.
    pub seed: u64,
}

impl Default for GlacialParams {
    fn default() -> Self {
        GlacialParams {
            iterations: 16,
            snowline: 0.5,
            accumulation_rate: 0.12,
            abrasion_rate: 0.5,
            plucking_rate: 0.25,
            max_erosion: 0.02,
            seed: 17,
        }
    }
}

impl GlacialParams {
    /// Validate parameters.
    pub fn validate(&self) -> Result<()> {
        if self.iterations == 0 || self.iterations > 200 {
            return Err(TerraneError::Invalid(format!(
                "glacial iterations must be between 1 and 200, got {}",
                self.iterations
            )));
        }
        check_range("snowline", self.snowline, 0.0, 1.0)?;
        check_range("accumulation_rate", self.accumulation_rate, 0.0, 10.0)?;
        check_range("abrasion_rate", self.abrasion_rate, 0.0, 10.0)?;
        check_range("plucking_rate", self.plucking_rate, 0.0, 10.0)?;
        check_range("max_erosion", self.max_erosion, 1e-6, 0.25)?;
        Ok(())
    }
}

/// Glacial erosion. Ice accumulates above the snowline, flows down the D8
/// gradient as ice discharge, abrades and plucks bedrock, and deposits till
/// where the ice leaves steep terrain or reaches the terminus.
pub fn erode_glacial(hf: &mut Heightfield, params: &GlacialParams) -> Result<ProcessReport> {
    erode_glacial_masked(hf, params, None)
}

/// Glacial erosion with an optional per-cell mask in `0..=1`.
pub fn erode_glacial_masked(
    hf: &mut Heightfield,
    params: &GlacialParams,
    mask: Option<&[f32]>,
) -> Result<ProcessReport> {
    params.validate()?;
    hf.validate()?;
    let cells = hf.cells();
    check_finite_mask(mask, cells, "glacial")?;
    let w = hf.width;
    let h = hf.height;
    if w < 8 || h < 8 {
        return Err(TerraneError::Invalid(format!(
            "glacial erosion needs a grid of at least 8x8 cells, got {w}x{h}"
        )));
    }
    let mut erosion = vec![0.0f32; cells];
    let mut deposition = vec![0.0f32; cells];
    let mut flow = vec![0.0f32; cells];

    for iter in 0..params.iterations {
        let (receiver, slope) = d8_receivers(&hf.data, w, h);
        let order = descending_order(&hf.data);
        let local: Vec<f32> = (0..cells)
            .map(|i| {
                let above = (hf.data[i] - params.snowline).max(0.0);
                let n = hash2(
                    params.seed.wrapping_add(iter as u64),
                    (i % w) as i32,
                    (i / w) as i32,
                );
                let jitter = 0.75 + 0.5 * ((n >> 40) as f32 / 16_777_216.0);
                above * params.accumulation_rate * jitter * mask_at(mask, i)
            })
            .collect();
        let discharge = accumulate_flow(&hf.data, &receiver, &local, &order);
        let step_ero: Vec<f32> = (0..cells)
            .into_par_iter()
            .map(|i| {
                let q = discharge[i];
                if q <= 1e-9 {
                    return 0.0;
                }
                let s = slope[i].max(0.0);
                let m = mask_at(mask, i);
                let e = (params.abrasion_rate * q * s + params.plucking_rate * q * s * s) * m;
                e.min(params.max_erosion).min(hf.data[i].max(0.0))
            })
            .collect();
        let mut step_dep = vec![0.0f32; cells];
        let mut sediment = vec![0.0f32; cells];
        for &i in &order {
            let load = sediment[i] + step_ero[i];
            sediment[i] = 0.0;
            if load <= 0.0 {
                continue;
            }
            let r = receiver[i];
            let terminus = hf.data[i] < params.snowline || slope[i] < 0.002 || r == usize::MAX;
            if terminus {
                step_dep[i] += load;
            } else {
                let keep = 0.15;
                let dep = load * keep;
                step_dep[i] += dep;
                sediment[r] += load - dep;
            }
        }
        let mut remainder = 0.0f32;
        for &v in &sediment {
            remainder += v;
        }
        if remainder > 0.0 {
            let sink = order
                .iter()
                .copied()
                .min_by(|&a, &b| hf.data[a].total_cmp(&hf.data[b]).then(a.cmp(&b)))
                .unwrap_or(0);
            step_dep[sink] += remainder;
        }
        for i in 0..cells {
            let dep = step_dep[i] * mask_at(mask, i);
            hf.data[i] = (hf.data[i] - step_ero[i] + dep).max(0.0);
            erosion[i] += step_ero[i];
            deposition[i] += dep;
            if discharge[i] > flow[i] {
                flow[i] = discharge[i];
            }
        }
    }
    hf.maps.wetness = normalize_map(&flow);
    hf.maps.erosion = erosion;
    hf.maps.deposition = deposition;
    hf.maps.flow = flow;
    hf.maps.sediment = sediment_map(
        &hf.maps.erosion,
        &hf.maps.deposition,
        &hf.maps.flow,
        hf.cells(),
    );
    let (eroded_cells, deposited_cells, max_erosion, max_deposition, te, td) =
        totals(&hf.maps.erosion, &hf.maps.deposition);
    Ok(ProcessReport {
        operator: "glacial".to_string(),
        iterations: params.iterations,
        eroded_cells,
        deposited_cells,
        max_erosion,
        max_deposition,
        total_erosion: te,
        total_deposition: td,
        seed: params.seed,
    })
}

/// Parameters for snow accumulation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SnowParams {
    /// Snow steps.
    pub iterations: u32,
    /// Snowline in normalized grid height (0 to 1).
    pub snowline: f32,
    /// Snowfall added above the snowline per step, in normalized height.
    pub snowfall: f32,
    /// Direction the wind blows toward, in degrees (0 is +x, 90 is +y).
    pub wind_azimuth_deg: f32,
    /// Fraction of snow redistributed by wind on exposed cells per step.
    pub wind_strength: f32,
    /// Avalanche release angle in degrees.
    pub avalanche_angle_deg: f32,
    /// Seed for deterministic snowfall and gust variation.
    pub seed: u64,
}

impl Default for SnowParams {
    fn default() -> Self {
        SnowParams {
            iterations: 10,
            snowline: 0.45,
            snowfall: 0.02,
            wind_azimuth_deg: 270.0,
            wind_strength: 0.2,
            avalanche_angle_deg: 38.0,
            seed: 19,
        }
    }
}

impl SnowParams {
    /// Validate parameters.
    pub fn validate(&self) -> Result<()> {
        if self.iterations == 0 || self.iterations > 200 {
            return Err(TerraneError::Invalid(format!(
                "snow iterations must be between 1 and 200, got {}",
                self.iterations
            )));
        }
        check_range("snowline", self.snowline, 0.0, 1.0)?;
        check_range("snowfall", self.snowfall, 0.0, 0.25)?;
        if !self.wind_azimuth_deg.is_finite() {
            return Err(TerraneError::Invalid(
                "wind_azimuth_deg must be finite".to_string(),
            ));
        }
        check_range("wind_strength", self.wind_strength, 0.0, 1.0)?;
        check_range("avalanche_angle_deg", self.avalanche_angle_deg, 5.0, 85.0)?;
        Ok(())
    }
}

/// Snow accumulation. Snow falls above the snowline, is redistributed by wind
/// and avalanches off steep slopes, and raises the terrain surface. The snow
/// layer is conserved through wind and avalanche transport.
pub fn accumulate_snow(hf: &mut Heightfield, params: &SnowParams) -> Result<ProcessReport> {
    accumulate_snow_masked(hf, params, None)
}

/// Snow accumulation with an optional per-cell mask in `0..=1`.
pub fn accumulate_snow_masked(
    hf: &mut Heightfield,
    params: &SnowParams,
    mask: Option<&[f32]>,
) -> Result<ProcessReport> {
    params.validate()?;
    hf.validate()?;
    let cells = hf.cells();
    check_finite_mask(mask, cells, "snow")?;
    let w = hf.width;
    let h = hf.height;
    if w < 8 || h < 8 {
        return Err(TerraneError::Invalid(format!(
            "snow accumulation needs a grid of at least 8x8 cells, got {w}x{h}"
        )));
    }
    let mut snow = vec![0.0f32; cells];
    let mut scour_total = vec![0.0f32; cells];
    let mut flux_total = vec![0.0f32; cells];
    let ang = params.wind_azimuth_deg.to_radians();
    let (dx, dy) = (ang.cos(), ang.sin());
    let tan_av = params.avalanche_angle_deg.to_radians().tan();
    let dx_m = hf.meta.world_size_m / (w.saturating_sub(1).max(1)) as f32;
    let dz_m = hf.meta.world_size_m / (h.saturating_sub(1).max(1)) as f32;
    let hscale = hf.meta.height_scale_m;

    for iter in 0..params.iterations {
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let elev = smoothstep(params.snowline - 0.05, params.snowline + 0.10, hf.data[i]);
                // Smooth seed-dependent supply variation instead of per-cell
                // noise, so snowfall stays a coherent snow layer.
                let phase = (params.seed % 997) as f32 * 0.006283;
                let jitter = 1.0
                    + 0.15
                        * 0.5
                        * ((x as f32 * 0.11 + phase).sin() + (y as f32 * 0.09 - phase).cos());
                snow[i] += params.snowfall * elev * jitter * mask_at(mask, i);
            }
        }
        // Wind scour on exposed upwind cells.
        let mut scoured = vec![0.0f32; cells];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if snow[i] <= 0.0 || params.wind_strength <= 0.0 {
                    continue;
                }
                let up = sample_bilinear(&hf.data, w, h, x as f32 - dx * 1.5, y as f32 - dy * 1.5);
                let exposure = ((hf.data[i] - up).max(0.0) * 8.0).min(1.0);
                let n = hash2(
                    params.seed.wrapping_add(iter as u64).wrapping_mul(31),
                    x as i32,
                    y as i32,
                );
                let gust = 0.7 + 0.6 * ((n >> 40) as f32 / 16_777_216.0);
                let s = snow[i] * params.wind_strength * exposure * gust;
                if s > 0.0 {
                    snow[i] -= s;
                    scoured[i] = s;
                    scour_total[i] += s;
                }
            }
        }
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let s = scoured[i];
                if s <= 0.0 {
                    continue;
                }
                let tx = (x as f32 + dx * 2.5).clamp(0.0, (w - 1) as f32);
                let ty = (y as f32 + dy * 2.5).clamp(0.0, (h - 1) as f32);
                let ix = tx.floor() as usize;
                let iy = ty.floor() as usize;
                let ix1 = (ix + 1).min(w - 1);
                let iy1 = (iy + 1).min(h - 1);
                let fx = tx - ix as f32;
                let fy = ty - iy as f32;
                let corners = [
                    (iy * w + ix, (1.0 - fx) * (1.0 - fy)),
                    (iy * w + ix1, fx * (1.0 - fy)),
                    (iy1 * w + ix, (1.0 - fx) * fy),
                    (iy1 * w + ix1, fx * fy),
                ];
                for (j, wt) in corners {
                    let d = s * wt;
                    snow[j] += d;
                    flux_total[j] += d;
                }
            }
        }
        // Avalanche relaxation on steep slopes.
        let mut order: Vec<usize> = (0..cells).collect();
        order.sort_unstable_by(|&a, &b| {
            (hf.data[b] + snow[b])
                .total_cmp(&(hf.data[a] + snow[a]))
                .then(a.cmp(&b))
        });
        for _ in 0..2 {
            for &i in &order {
                if snow[i] <= 0.0 {
                    continue;
                }
                let x = i % w;
                let y = i / w;
                let mut best = usize::MAX;
                let mut best_excess = 0.0f32;
                for &(ox, oy) in &NEIGHBORS {
                    let nx = x as i32 + ox;
                    let ny = y as i32 + oy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    let dist = if ox != 0 && oy != 0 {
                        (dx_m * dx_m + dz_m * dz_m).sqrt()
                    } else if ox != 0 {
                        dx_m
                    } else {
                        dz_m
                    };
                    let drop_m = ((hf.data[i] + snow[i]) - (hf.data[j] + snow[j])) * hscale;
                    let slope = drop_m / dist.max(1e-6);
                    if slope > tan_av {
                        let excess = snow[i] * ((slope - tan_av) / tan_av).min(1.0);
                        if excess > best_excess {
                            best_excess = excess;
                            best = j;
                        }
                    }
                }
                if best != usize::MAX && best_excess > 0.0 {
                    let mv = (best_excess * 0.25).min(snow[i]);
                    snow[i] -= mv;
                    snow[best] += mv;
                    flux_total[best] += mv;
                }
            }
        }
    }
    let mut deposition = vec![0.0f32; cells];
    for i in 0..cells {
        let before = hf.data[i];
        let add = snow[i].max(0.0) * mask_at(mask, i);
        let after = (before + add).min(1.0);
        hf.data[i] = after;
        deposition[i] = (after - before).max(0.0);
    }
    hf.maps.wetness = normalize_map(&deposition);
    hf.maps.erosion = scour_total;
    hf.maps.deposition = deposition;
    hf.maps.flow = flux_total;
    hf.maps.sediment = sediment_map(
        &hf.maps.erosion,
        &hf.maps.deposition,
        &hf.maps.flow,
        hf.cells(),
    );
    let (eroded_cells, deposited_cells, max_erosion, max_deposition, te, td) =
        totals(&hf.maps.erosion, &hf.maps.deposition);
    Ok(ProcessReport {
        operator: "snow".to_string(),
        iterations: params.iterations,
        eroded_cells,
        deposited_cells,
        max_erosion,
        max_deposition,
        total_erosion: te,
        total_deposition: td,
        seed: params.seed,
    })
}

/// Parameters for debris flow.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DebrisParams {
    /// Flow steps.
    pub iterations: u32,
    /// Slope angle in degrees that starts entrainment.
    pub initiation_angle_deg: f32,
    /// Slope angle in degrees below which material comes to rest.
    pub deposition_angle_deg: f32,
    /// Yield strength in `0..=1`; raises the effective stopping angle.
    pub yield_strength: f32,
    /// Fraction of available material that may move per step.
    pub flow_rate: f32,
    /// Entrainment strength.
    pub entrainment: f32,
    /// Deposition fraction on slopes above the stopping angle.
    pub deposition_rate: f32,
    /// Maximum entrainment per cell per step, in normalized height.
    pub max_entrainment: f32,
    /// Seed for deterministic source and flow variation.
    pub seed: u64,
}

impl Default for DebrisParams {
    fn default() -> Self {
        DebrisParams {
            iterations: 16,
            initiation_angle_deg: 32.0,
            deposition_angle_deg: 12.0,
            yield_strength: 0.3,
            flow_rate: 0.35,
            entrainment: 0.6,
            deposition_rate: 0.35,
            max_entrainment: 0.02,
            seed: 23,
        }
    }
}

impl DebrisParams {
    /// Validate parameters.
    pub fn validate(&self) -> Result<()> {
        if self.iterations == 0 || self.iterations > 200 {
            return Err(TerraneError::Invalid(format!(
                "debris iterations must be between 1 and 200, got {}",
                self.iterations
            )));
        }
        check_range("initiation_angle_deg", self.initiation_angle_deg, 5.0, 80.0)?;
        check_range("deposition_angle_deg", self.deposition_angle_deg, 0.0, 70.0)?;
        if self.deposition_angle_deg >= self.initiation_angle_deg {
            return Err(TerraneError::Invalid(format!(
                "deposition_angle_deg ({}) must be smaller than initiation_angle_deg ({})",
                self.deposition_angle_deg, self.initiation_angle_deg
            )));
        }
        check_range("yield_strength", self.yield_strength, 0.0, 1.0)?;
        check_range("flow_rate", self.flow_rate, 0.0, 1.0)?;
        check_range("entrainment", self.entrainment, 0.0, 5.0)?;
        check_range("deposition_rate", self.deposition_rate, 0.0, 1.0)?;
        check_range("max_entrainment", self.max_entrainment, 1e-6, 0.25)?;
        Ok(())
    }
}

/// Debris flow. Steep cells above the initiation angle entrain material, the
/// slurry runs downslope and deposits when the slope falls below the stopping
/// angle (raised by yield strength). Material is conserved.
pub fn erode_debris(hf: &mut Heightfield, params: &DebrisParams) -> Result<ProcessReport> {
    erode_debris_masked(hf, params, None)
}

/// Debris flow with an optional per-cell mask in `0..=1`.
pub fn erode_debris_masked(
    hf: &mut Heightfield,
    params: &DebrisParams,
    mask: Option<&[f32]>,
) -> Result<ProcessReport> {
    params.validate()?;
    hf.validate()?;
    let cells = hf.cells();
    check_finite_mask(mask, cells, "debris")?;
    let w = hf.width;
    let h = hf.height;
    if w < 8 || h < 8 {
        return Err(TerraneError::Invalid(format!(
            "debris flow needs a grid of at least 8x8 cells, got {w}x{h}"
        )));
    }
    let dx_m = hf.meta.world_size_m / (w.saturating_sub(1).max(1)) as f32;
    let dz_m = hf.meta.world_size_m / (h.saturating_sub(1).max(1)) as f32;
    let hscale = hf.meta.height_scale_m;
    let tan_init = params.initiation_angle_deg.to_radians().tan();
    let tan_dep = (params.deposition_angle_deg + params.yield_strength * 20.0)
        .to_radians()
        .tan();
    let mut erosion = vec![0.0f32; cells];
    let mut deposition = vec![0.0f32; cells];
    let mut flow = vec![0.0f32; cells];

    for iter in 0..params.iterations {
        let mut receiver = vec![usize::MAX; cells];
        let mut slope_tan = vec![0.0f32; cells];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let hi = hf.data[i];
                let mut best = 0.0f32;
                let mut best_j = usize::MAX;
                for &(ox, oy) in &NEIGHBORS {
                    let nx = x as i32 + ox;
                    let ny = y as i32 + oy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    let dist = if ox != 0 && oy != 0 {
                        (dx_m * dx_m + dz_m * dz_m).sqrt()
                    } else if ox != 0 {
                        dx_m
                    } else {
                        dz_m
                    };
                    let s = (hi - hf.data[j]) * hscale / dist.max(1e-6);
                    if s > best {
                        best = s;
                        best_j = j;
                    }
                }
                receiver[i] = best_j;
                slope_tan[i] = best;
            }
        }
        let order = descending_order(&hf.data);
        let mut pending = vec![0.0f32; cells];
        let mut step_ero = vec![0.0f32; cells];
        let mut step_dep = vec![0.0f32; cells];
        for &i in &order {
            let s = slope_tan[i];
            let m = mask_at(mask, i);
            let mut load = pending[i];
            if s > tan_init && m > 0.0 {
                let n = hash2(
                    params
                        .seed
                        .wrapping_add(iter as u64)
                        .wrapping_mul(0x9E37_79B9),
                    (i % w) as i32,
                    (i / w) as i32,
                );
                let jitter = 0.75 + 0.5 * ((n >> 40) as f32 / 16_777_216.0);
                let rel = ((s - tan_init) / tan_init).clamp(0.0, 2.0);
                let e = (params.flow_rate * params.entrainment * 0.25 * rel * jitter * m)
                    .min(params.max_entrainment)
                    .min(hf.data[i].max(0.0));
                step_ero[i] = e;
                hf.data[i] = (hf.data[i] - e).max(0.0);
                load += e;
            }
            if load <= 0.0 {
                continue;
            }
            let r = receiver[i];
            if r == usize::MAX || s <= tan_dep {
                let dep = load * m;
                step_dep[i] += dep;
                hf.data[i] += dep;
            } else if m <= 0.0 {
                // Fully protected cells pass sediment through unchanged.
                pending[r] += load;
                flow[i] += load;
            } else {
                let frac = (params.deposition_rate * (1.0 - smoothstep(tan_dep, tan_dep * 2.5, s)))
                    .clamp(0.0, 1.0);
                let dep = load * frac * m;
                let mv = load - dep;
                step_dep[i] += dep;
                hf.data[i] += dep;
                pending[r] += mv;
                flow[i] += mv;
            }
        }
        for i in 0..cells {
            erosion[i] += step_ero[i];
            deposition[i] += step_dep[i];
        }
    }
    hf.maps.wetness = normalize_map(&flow);
    hf.maps.erosion = erosion;
    hf.maps.deposition = deposition;
    hf.maps.flow = flow;
    hf.maps.sediment = sediment_map(
        &hf.maps.erosion,
        &hf.maps.deposition,
        &hf.maps.flow,
        hf.cells(),
    );
    let (eroded_cells, deposited_cells, max_erosion, max_deposition, te, td) =
        totals(&hf.maps.erosion, &hf.maps.deposition);
    Ok(ProcessReport {
        operator: "debris".to_string(),
        iterations: params.iterations,
        eroded_cells,
        deposited_cells,
        max_erosion,
        max_deposition,
        total_erosion: te,
        total_deposition: td,
        seed: params.seed,
    })
}

/// Parameters for one of the six process operators.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "operator", rename_all = "snake_case")]
pub enum ProcessParams {
    /// Stream-power fluvial erosion.
    Fluvial(FluvialParams),
    /// Coastal wave erosion.
    Coastal(CoastalParams),
    /// Wind erosion.
    Wind(WindParams),
    /// Glacial erosion.
    Glacial(GlacialParams),
    /// Snow accumulation.
    Snow(SnowParams),
    /// Debris flow.
    Debris(DebrisParams),
}

impl ProcessParams {
    /// Operator name.
    pub fn name(&self) -> &'static str {
        match self {
            ProcessParams::Fluvial(_) => "fluvial",
            ProcessParams::Coastal(_) => "coastal",
            ProcessParams::Wind(_) => "wind",
            ProcessParams::Glacial(_) => "glacial",
            ProcessParams::Snow(_) => "snow",
            ProcessParams::Debris(_) => "debris",
        }
    }

    /// Validate parameters.
    pub fn validate(&self) -> Result<()> {
        match self {
            ProcessParams::Fluvial(p) => p.validate(),
            ProcessParams::Coastal(p) => p.validate(),
            ProcessParams::Wind(p) => p.validate(),
            ProcessParams::Glacial(p) => p.validate(),
            ProcessParams::Snow(p) => p.validate(),
            ProcessParams::Debris(p) => p.validate(),
        }
    }

    /// Run the operator in place.
    pub fn apply(&self, hf: &mut Heightfield) -> Result<ProcessReport> {
        self.apply_masked(hf, None)
    }

    /// Run the operator with an optional per-cell mask in `0..=1`.
    pub fn apply_masked(
        &self,
        hf: &mut Heightfield,
        mask: Option<&[f32]>,
    ) -> Result<ProcessReport> {
        match self {
            ProcessParams::Fluvial(p) => erode_fluvial_masked(hf, p, mask),
            ProcessParams::Coastal(p) => erode_coastal_masked(hf, p, mask),
            ProcessParams::Wind(p) => erode_wind_masked(hf, p, mask),
            ProcessParams::Glacial(p) => erode_glacial_masked(hf, p, mask),
            ProcessParams::Snow(p) => accumulate_snow_masked(hf, p, mask),
            ProcessParams::Debris(p) => erode_debris_masked(hf, p, mask),
        }
    }
}
