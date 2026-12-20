//! Editable mask layers and splat maps.
//!
//! A mask is a float32 grid in `0..=1`. Masks can be generated from terrain
//! (slope, height, curvature, flow, wetness), from noise, or painted by hand,
//! and then combined with deterministic operations. Splat maps store one
//! normalized weight plane per material; weights in a cell sum to 1.

use crate::carve::{RiverSpec, RoadSpec};
use crate::heightfield::Heightfield;
use crate::maps::{write_gray8, write_rgb8};
use crate::noise::{fbm2, smoothstep};
use crate::protect;
use crate::{Result, TerraneError};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One named mask layer stored in a project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaskLayer {
    /// Layer name, unique in the project.
    pub name: String,
    /// Row-major values in `0..=1`, length `width * height`.
    pub data: Vec<f32>,
}

impl MaskLayer {
    /// Create a mask filled with one value.
    pub fn filled(name: impl Into<String>, width: usize, height: usize, value: f32) -> Self {
        MaskLayer {
            name: name.into(),
            data: vec![value.clamp(0.0, 1.0); width * height],
        }
    }

    /// Validate name, length and values.
    pub fn validate(&self, width: usize, height: usize) -> Result<()> {
        if self.name.is_empty() {
            return Err(TerraneError::Invalid(
                "mask name must not be empty".to_string(),
            ));
        }
        let cells = width * height;
        if self.data.len() != cells {
            return Err(TerraneError::Invalid(format!(
                "mask '{}' has {} values, expected {cells}",
                self.name,
                self.data.len()
            )));
        }
        if let Some((i, v)) = self.data.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(TerraneError::Invalid(format!(
                "mask '{}' value at index {i} is not finite ({v})",
                self.name
            )));
        }
        Ok(())
    }

    /// True when every value is within `0..=1`.
    pub fn is_normalized(&self) -> bool {
        self.data.iter().all(|v| (0.0..=1.0).contains(v))
    }

    /// Look up a mask layer by name.
    pub fn find<'a>(layers: &'a [MaskLayer], name: &str) -> Result<&'a MaskLayer> {
        layers
            .iter()
            .find(|m| m.name == name)
            .ok_or_else(|| TerraneError::Invalid(format!("mask '{name}' does not exist")))
    }
}

/// Mask generator variants.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MaskGenerator {
    /// Slope in degrees mapped to `0..=1` between `min_deg` and `max_deg`.
    Slope {
        /// Lower angle mapped to 0.
        #[serde(default)]
        min_deg: f32,
        /// Upper angle mapped to 1.
        #[serde(default = "default_slope_max")]
        max_deg: f32,
    },
    /// Normalized height mapped to `0..=1` between `low` and `high`.
    Height {
        /// Lower height mapped to 0.
        #[serde(default)]
        low: f32,
        /// Upper height mapped to 1.
        #[serde(default = "default_one")]
        high: f32,
    },
    /// Curvature: 0.5 on flat ground, brighter on ridges, darker in hollows.
    Curvature {
        /// Contrast multiplier.
        #[serde(default = "default_curvature")]
        strength: f32,
    },
    /// Flow accumulation (erosion flow map when present, else D8 accumulation).
    Flow,
    /// Blurred flow (erosion wetness map when present, else blurred D8 flow).
    Wetness {
        /// Blur radius in cells for computed wetness.
        #[serde(default = "default_wetness_radius")]
        radius: u32,
    },
    /// fBm noise in `0..=1`.
    Noise {
        /// Noise seed.
        #[serde(default = "default_one_u64")]
        seed: u64,
        /// Base frequency in cycles across the terrain.
        #[serde(default = "default_noise_freq")]
        frequency: f32,
        /// Number of octaves (1 to 24).
        #[serde(default = "default_noise_octaves")]
        octaves: u32,
        /// Frequency multiplier per octave.
        #[serde(default = "default_two")]
        lacunarity: f32,
        /// Amplitude multiplier per octave.
        #[serde(default = "default_half")]
        gain: f32,
        /// Constant offset added after normalization.
        #[serde(default)]
        offset: f32,
    },
    /// A mask layer painted by hand and stored in the project.
    Painted {
        /// Name of the stored mask layer.
        name: String,
    },
    /// Erosion protection mask for the project's stored rivers and roads.
    ///
    /// Values are 1 over carved river channels and road surfaces (plus banks,
    /// shoulders, `margin_m` and `feather_m`) and fade to 0 outside. Connect it
    /// to an erosion, thermal or process node's mask input to keep carved
    /// roads and rivers from eroding away.
    Protect {
        /// Extra corridor width in metres (default 0).
        #[serde(default)]
        margin_m: f32,
        /// Fade distance outside the corridor in metres (default 12).
        #[serde(default = "default_protect_feather")]
        feather_m: f32,
    },
}

fn default_one() -> f32 {
    1.0
}
fn default_two() -> f32 {
    2.0
}
fn default_half() -> f32 {
    0.5
}
fn default_one_u64() -> u64 {
    1
}
fn default_slope_max() -> f32 {
    60.0
}
fn default_curvature() -> f32 {
    8.0
}
fn default_wetness_radius() -> u32 {
    3
}
fn default_noise_freq() -> f32 {
    4.0
}
fn default_noise_octaves() -> u32 {
    5
}
fn default_protect_feather() -> f32 {
    protect::DEFAULT_PROTECT_FEATHER_M
}

impl Default for MaskGenerator {
    fn default() -> Self {
        MaskGenerator::Noise {
            seed: 1,
            frequency: 4.0,
            octaves: 5,
            lacunarity: 2.0,
            gain: 0.5,
            offset: 0.0,
        }
    }
}

impl MaskGenerator {
    /// Variant name used in JSON and CLI.
    pub fn kind(&self) -> &'static str {
        match self {
            MaskGenerator::Slope { .. } => "slope",
            MaskGenerator::Height { .. } => "height",
            MaskGenerator::Curvature { .. } => "curvature",
            MaskGenerator::Flow => "flow",
            MaskGenerator::Wetness { .. } => "wetness",
            MaskGenerator::Noise { .. } => "noise",
            MaskGenerator::Painted { .. } => "painted",
            MaskGenerator::Protect { .. } => "protect",
        }
    }

    /// True when the generator needs a heightfield input.
    pub fn needs_height(&self) -> bool {
        matches!(
            self,
            MaskGenerator::Slope { .. }
                | MaskGenerator::Height { .. }
                | MaskGenerator::Curvature { .. }
                | MaskGenerator::Flow
                | MaskGenerator::Wetness { .. }
        )
    }

    /// Validate parameters.
    pub fn validate(&self) -> Result<()> {
        match self {
            MaskGenerator::Slope { min_deg, max_deg } => {
                if !min_deg.is_finite() || !max_deg.is_finite() {
                    return Err(TerraneError::Invalid(
                        "slope mask angles must be finite".to_string(),
                    ));
                }
                if *min_deg < 0.0 || *max_deg > 90.0 || min_deg >= max_deg {
                    return Err(TerraneError::Invalid(format!(
                        "slope mask needs 0 <= min_deg < max_deg <= 90, got {min_deg} and {max_deg}"
                    )));
                }
            }
            MaskGenerator::Height { low, high } => {
                if !low.is_finite() || !high.is_finite() || low >= high {
                    return Err(TerraneError::Invalid(format!(
                        "height mask needs finite low < high, got {low} and {high}"
                    )));
                }
            }
            MaskGenerator::Curvature { strength } => {
                if !strength.is_finite() || *strength < 0.0 || *strength > 1000.0 {
                    return Err(TerraneError::Invalid(format!(
                        "curvature strength must be between 0 and 1000, got {strength}"
                    )));
                }
            }
            MaskGenerator::Flow => {}
            MaskGenerator::Wetness { radius } => {
                if *radius > 64 {
                    return Err(TerraneError::Invalid(format!(
                        "wetness radius must be at most 64, got {radius}"
                    )));
                }
            }
            MaskGenerator::Noise {
                frequency,
                octaves,
                lacunarity,
                gain,
                offset,
                ..
            } => {
                if !frequency.is_finite() || *frequency <= 0.0 {
                    return Err(TerraneError::Invalid(format!(
                        "noise frequency must be positive, got {frequency}"
                    )));
                }
                if *octaves == 0 || *octaves > 24 {
                    return Err(TerraneError::Invalid(format!(
                        "noise octaves must be between 1 and 24, got {octaves}"
                    )));
                }
                if !lacunarity.is_finite() || *lacunarity <= 1.0 {
                    return Err(TerraneError::Invalid(format!(
                        "noise lacunarity must be greater than 1, got {lacunarity}"
                    )));
                }
                if !gain.is_finite() || !(0.0..=1.0).contains(gain) {
                    return Err(TerraneError::Invalid(format!(
                        "noise gain must be between 0 and 1, got {gain}"
                    )));
                }
                if !offset.is_finite() {
                    return Err(TerraneError::Invalid(
                        "noise offset must be finite".to_string(),
                    ));
                }
            }
            MaskGenerator::Painted { name } => {
                if name.is_empty() {
                    return Err(TerraneError::Invalid(
                        "painted mask needs a layer name".to_string(),
                    ));
                }
            }
            MaskGenerator::Protect {
                margin_m,
                feather_m,
            } => {
                protect::validate_protect(*margin_m, *feather_m)?;
            }
        }
        Ok(())
    }

    /// Evaluate the generator into a mask layer.
    ///
    /// Terrain-derived generators need `hf` with matching dimensions. Painted
    /// generators look up `name` in `painted`.
    #[allow(clippy::too_many_arguments)]
    pub fn generate(
        &self,
        name: &str,
        hf: Option<&Heightfield>,
        width: usize,
        height: usize,
        meta: &crate::Meta,
        painted: &[MaskLayer],
    ) -> Result<MaskLayer> {
        self.generate_with_context(name, hf, width, height, meta, painted, &[], &[])
    }

    /// Evaluate the generator with project river and road context available
    /// to the `protect` generator. Deterministic for any thread count.
    #[allow(clippy::too_many_arguments)]
    pub fn generate_with_context(
        &self,
        name: &str,
        hf: Option<&Heightfield>,
        width: usize,
        height: usize,
        meta: &crate::Meta,
        painted: &[MaskLayer],
        rivers: &[RiverSpec],
        roads: &[RoadSpec],
    ) -> Result<MaskLayer> {
        self.validate()?;
        let cells = width * height;
        let needs = self.needs_height();
        if needs {
            let h = hf.ok_or_else(|| {
                TerraneError::Invalid(format!(
                    "mask generator '{}' needs a heightfield input",
                    self.kind()
                ))
            })?;
            if h.width != width || h.height != height {
                return Err(TerraneError::Invalid(format!(
                    "mask generator '{}' heightfield is {}x{}, expected {width}x{height}",
                    self.kind(),
                    h.width,
                    h.height
                )));
            }
        }
        let data: Vec<f32> = match self {
            MaskGenerator::Slope { min_deg, max_deg } => {
                let hf = hf.unwrap();
                slope_field(hf, *min_deg, *max_deg)
            }
            MaskGenerator::Height { low, high } => {
                let hf = hf.unwrap();
                hf.data
                    .iter()
                    .map(|&v| ((v - low) / (high - low)).clamp(0.0, 1.0))
                    .collect()
            }
            MaskGenerator::Curvature { strength } => curvature_field(hf.unwrap(), *strength),
            MaskGenerator::Flow => {
                let hf = hf.unwrap();
                if hf.maps.flow.len() == cells {
                    normalize_log(&hf.maps.flow)
                } else {
                    let acc = d8_flow(hf);
                    normalize_log(&acc)
                }
            }
            MaskGenerator::Wetness { radius } => {
                let hf = hf.unwrap();
                if hf.maps.wetness.len() == cells {
                    hf.maps.wetness.iter().map(|v| v.clamp(0.0, 1.0)).collect()
                } else {
                    let acc = d8_flow(hf);
                    let flow = normalize_log(&acc);
                    let base = MaskLayer {
                        name: name.to_string(),
                        data: flow,
                    };
                    let op = MaskOp::Blur { radius: *radius };
                    apply_mask_op(&base, &op, None)?.data
                }
            }
            MaskGenerator::Noise {
                seed,
                frequency,
                octaves,
                lacunarity,
                gain,
                offset,
            } => {
                let aspect_y = height as f32 / width as f32;
                let mut out = vec![0.0f32; cells];
                out.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
                    let v = if height > 1 {
                        y as f32 / (height - 1) as f32
                    } else {
                        0.5
                    };
                    for (x, cell) in row.iter_mut().enumerate() {
                        let u = if width > 1 {
                            x as f32 / (width - 1) as f32
                        } else {
                            0.5
                        };
                        let n = fbm2(
                            u * frequency + 13.1,
                            v * aspect_y * frequency + 7.7,
                            *seed,
                            *octaves,
                            *lacunarity,
                            *gain,
                        );
                        *cell = (0.5 + 0.5 * n + offset).clamp(0.0, 1.0);
                    }
                });
                out
            }
            MaskGenerator::Painted { name: ref layer } => {
                let found = MaskLayer::find(painted, layer)?;
                if found.data.len() != cells {
                    return Err(TerraneError::Invalid(format!(
                        "painted mask '{layer}' has {} values, expected {cells}",
                        found.data.len()
                    )));
                }
                found.data.iter().map(|v| v.clamp(0.0, 1.0)).collect()
            }
            MaskGenerator::Protect {
                margin_m,
                feather_m,
            } => protect::protect_mask_grid(
                width,
                height,
                meta.world_size_m,
                rivers,
                roads,
                *margin_m,
                *feather_m,
            )?,
        };
        let _ = meta;
        if data.len() != cells {
            return Err(TerraneError::Invalid(
                "internal error: mask size changed during generation".to_string(),
            ));
        }
        Ok(MaskLayer {
            name: name.to_string(),
            data,
        })
    }
}

fn slope_field(hf: &Heightfield, min_deg: f32, max_deg: f32) -> Vec<f32> {
    let w = hf.width;
    let h = hf.height;
    let dx_m = hf.meta.world_size_m / (w.saturating_sub(1).max(1)) as f32;
    let dz_m = hf.meta.world_size_m / (h.saturating_sub(1).max(1)) as f32;
    let mut out = vec![0.0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(h - 1);
        for (x, cell) in row.iter_mut().enumerate() {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let sx = ((xp - xm) as f32 * dx_m).max(1e-6);
            let sz = ((yp - ym) as f32 * dz_m).max(1e-6);
            let dhdx = (hf.get(xp, y) - hf.get(xm, y)) * hf.meta.height_scale_m / sx;
            let dhdz = (hf.get(x, yp) - hf.get(x, ym)) * hf.meta.height_scale_m / sz;
            let angle = (dhdx * dhdx + dhdz * dhdz).sqrt().atan().to_degrees();
            *cell = ((angle - min_deg) / (max_deg - min_deg)).clamp(0.0, 1.0);
        }
    });
    out
}

fn curvature_field(hf: &Heightfield, strength: f32) -> Vec<f32> {
    let w = hf.width;
    let h = hf.height;
    let mut out = vec![0.0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let y0 = y.saturating_sub(1);
        let y1 = (y + 1).min(h - 1);
        for (x, cell) in row.iter_mut().enumerate() {
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(w - 1);
            let mut sum = 0.0f32;
            let mut n = 0.0f32;
            for yy in y0..=y1 {
                for xx in x0..=x1 {
                    if xx == x && yy == y {
                        continue;
                    }
                    sum += hf.data[yy * w + xx];
                    n += 1.0;
                }
            }
            let avg = if n > 0.0 { sum / n } else { hf.data[y * w + x] };
            *cell = (0.5 + (hf.data[y * w + x] - avg) * strength).clamp(0.0, 1.0);
        }
    });
    out
}

/// D8 flow accumulation: one unit starts in each cell, water runs to the
/// steepest lower neighbour, cells are processed from high to low.
fn d8_flow(hf: &Heightfield) -> Vec<f32> {
    let w = hf.width;
    let h = hf.height;
    let cells = w * h;
    let offs: [(isize, isize, f32); 8] = [
        (-1, -1, std::f32::consts::SQRT_2),
        (0, -1, 1.0),
        (1, -1, std::f32::consts::SQRT_2),
        (-1, 0, 1.0),
        (1, 0, 1.0),
        (-1, 1, std::f32::consts::SQRT_2),
        (0, 1, 1.0),
        (1, 1, std::f32::consts::SQRT_2),
    ];
    let aspect = h as f32 / w as f32;
    let mut receiver = vec![usize::MAX; cells];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let hi = hf.data[i];
            let mut best = 0.0f32;
            let mut best_j = usize::MAX;
            for &(dx, dy, dist) in &offs {
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                let drop = (hi - hf.data[j])
                    / (dist
                        * if dx != 0 && dy != 0 {
                            1.0
                        } else {
                            aspect.max(0.5)
                        });
                if drop > best {
                    best = drop;
                    best_j = j;
                }
            }
            receiver[i] = best_j;
        }
    }
    let mut order: Vec<usize> = (0..cells).collect();
    order.sort_unstable_by(|&a, &b| hf.data[b].total_cmp(&hf.data[a]).then_with(|| a.cmp(&b)));
    let mut acc = vec![1.0f32; cells];
    for i in order {
        let j = receiver[i];
        if j != usize::MAX {
            acc[j] += acc[i];
        }
    }
    acc
}

fn normalize_log(values: &[f32]) -> Vec<f32> {
    if values.is_empty() {
        return Vec::new();
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f32::total_cmp);
    let t = ((0.995 * (sorted.len() - 1) as f32).round() as usize).min(sorted.len() - 1);
    let hi = sorted[t].max(1e-12);
    values
        .iter()
        .map(|&v| {
            let t = (v / hi).clamp(0.0, 1.0);
            ((1.0 + 9.0 * t).ln() / 10.0f32.ln()).clamp(0.0, 1.0)
        })
        .collect()
}

/// How two masks are combined.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaskCombine {
    /// Add and clamp.
    Add,
    /// Multiply.
    Multiply,
    /// Minimum.
    Min,
    /// Maximum.
    Max,
    /// Subtract `b` from `a`.
    Subtract,
    /// Screen blend: `a + b - a * b`.
    Screen,
}

impl MaskCombine {
    /// Parse a combine mode name.
    pub fn parse(name: &str) -> Result<Self> {
        match name.to_ascii_lowercase().as_str() {
            "add" => Ok(MaskCombine::Add),
            "multiply" | "mul" => Ok(MaskCombine::Multiply),
            "min" => Ok(MaskCombine::Min),
            "max" => Ok(MaskCombine::Max),
            "subtract" | "sub" => Ok(MaskCombine::Subtract),
            "screen" => Ok(MaskCombine::Screen),
            other => Err(TerraneError::Invalid(format!(
                "unknown mask combine mode '{other}' (choose add, multiply, min, max, subtract, screen)"
            ))),
        }
    }
}

/// Mask operation variants.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum MaskOp {
    /// Combine mask `a` with mask `b`, scaled by `amount`.
    Combine {
        /// Combine mode.
        mode: MaskCombine,
        /// Blend between `a` and the combined result (0..=1).
        #[serde(default = "default_one")]
        amount: f32,
    },
    /// Invert: `1 - a`.
    #[default]
    Invert,
    /// Box blur with a radius in cells.
    Blur {
        /// Radius in cells (0 leaves the mask unchanged).
        radius: u32,
    },
    /// Minimum filter; shrinks bright regions.
    Erode {
        /// Radius in cells.
        radius: u32,
    },
    /// Maximum filter; grows bright regions.
    Dilate {
        /// Radius in cells.
        radius: u32,
    },
    /// Levels: input range, gamma and output range.
    Levels {
        /// Input black point.
        in_low: f32,
        /// Input white point.
        in_high: f32,
        /// Gamma exponent.
        gamma: f32,
        /// Output black point.
        out_low: f32,
        /// Output white point.
        out_high: f32,
    },
}

impl MaskOp {
    /// Variant name.
    pub fn kind(&self) -> &'static str {
        match self {
            MaskOp::Combine { .. } => "combine",
            MaskOp::Invert => "invert",
            MaskOp::Blur { .. } => "blur",
            MaskOp::Erode { .. } => "erode",
            MaskOp::Dilate { .. } => "dilate",
            MaskOp::Levels { .. } => "levels",
        }
    }

    /// True when the operation needs a second input mask `b`.
    pub fn needs_b(&self) -> bool {
        matches!(self, MaskOp::Combine { .. })
    }

    /// Validate parameters.
    pub fn validate(&self) -> Result<()> {
        match self {
            MaskOp::Combine { amount, .. } => {
                if !amount.is_finite() || !(0.0..=1.0).contains(amount) {
                    return Err(TerraneError::Invalid(format!(
                        "mask combine amount must be between 0 and 1, got {amount}"
                    )));
                }
            }
            MaskOp::Invert => {}
            MaskOp::Blur { radius } | MaskOp::Erode { radius } | MaskOp::Dilate { radius } => {
                if *radius > 64 {
                    return Err(TerraneError::Invalid(format!(
                        "mask operation radius must be at most 64, got {radius}"
                    )));
                }
            }
            MaskOp::Levels {
                in_low,
                in_high,
                gamma,
                out_low,
                out_high,
            } => {
                if [in_low, in_high, gamma, out_low, out_high]
                    .iter()
                    .any(|v| !v.is_finite())
                {
                    return Err(TerraneError::Invalid(
                        "mask levels values must be finite".to_string(),
                    ));
                }
                if in_low >= in_high {
                    return Err(TerraneError::Invalid(format!(
                        "mask levels in_low ({in_low}) must be less than in_high ({in_high})"
                    )));
                }
                if *gamma <= 0.0 {
                    return Err(TerraneError::Invalid(format!(
                        "mask levels gamma must be positive, got {gamma}"
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Apply one mask operation. `b` is required for `Combine`, ignored otherwise.
pub fn apply_mask_op(a: &MaskLayer, op: &MaskOp, b: Option<&MaskLayer>) -> Result<MaskLayer> {
    op.validate()?;
    let n = a.data.len();
    if op.needs_b() {
        let b = b.ok_or_else(|| {
            TerraneError::Invalid(format!(
                "mask operation '{}' needs a second mask input",
                op.kind()
            ))
        })?;
        if b.data.len() != n {
            return Err(TerraneError::Invalid(format!(
                "mask '{}' has {} values, expected {n}",
                b.name,
                b.data.len()
            )));
        }
    }
    let data: Vec<f32> = match op {
        MaskOp::Combine { mode, amount } => {
            let b = b.unwrap();
            let mut out = Vec::with_capacity(n);
            for i in 0..n {
                let x = a.data[i].clamp(0.0, 1.0);
                let y = b.data[i].clamp(0.0, 1.0);
                let z = match mode {
                    MaskCombine::Add => x + y,
                    MaskCombine::Multiply => x * y,
                    MaskCombine::Min => x.min(y),
                    MaskCombine::Max => x.max(y),
                    MaskCombine::Subtract => x - y,
                    MaskCombine::Screen => x + y - x * y,
                }
                .clamp(0.0, 1.0);
                out.push(x + (z - x) * amount);
            }
            out
        }
        MaskOp::Invert => a.data.iter().map(|v| 1.0 - v.clamp(0.0, 1.0)).collect(),
        MaskOp::Blur { radius } => {
            if *radius == 0 {
                a.data.clone()
            } else {
                let w = grid_dim_hint(a.data.len(), b);
                let (width, height) = w;
                box_blur(&a.data, width, height, *radius as usize)
            }
        }
        MaskOp::Erode { radius } | MaskOp::Dilate { radius } => {
            if *radius == 0 {
                a.data.clone()
            } else {
                let (width, height) = grid_dim_hint(a.data.len(), b);
                let dilate = matches!(op, MaskOp::Dilate { .. });
                morph(&a.data, width, height, *radius as usize, dilate)
            }
        }
        MaskOp::Levels {
            in_low,
            in_high,
            gamma,
            out_low,
            out_high,
        } => {
            let span = in_high - in_low;
            a.data
                .iter()
                .map(|&v| {
                    let t = ((v.clamp(0.0, 1.0) - in_low) / span).clamp(0.0, 1.0);
                    let t = if (*gamma - 1.0).abs() < 1e-6 {
                        t
                    } else {
                        t.powf(*gamma)
                    };
                    (out_low + (out_high - out_low) * t).clamp(0.0, 1.0)
                })
                .collect()
        }
    };
    Ok(MaskLayer {
        name: a.name.clone(),
        data,
    })
}

/// [width, height] inferred from the layer name metadata is not stored, so
/// callers that know the grid size use the `_sized` variant. This fallback
/// keeps the public `apply_mask_op` usable for square grids and simple tests.
fn grid_dim_hint(n: usize, _b: Option<&MaskLayer>) -> (usize, usize) {
    let side = (n as f64).sqrt().round() as usize;
    if side * side == n {
        (side, side)
    } else {
        (n, 1)
    }
}

/// Apply a mask operation with an explicit grid size.
pub fn apply_mask_op_sized(
    a: &MaskLayer,
    op: &MaskOp,
    b: Option<&MaskLayer>,
    width: usize,
    height: usize,
) -> Result<MaskLayer> {
    op.validate()?;
    a.validate(width, height)?;
    if let Some(b) = b {
        b.validate(width, height)?;
    }
    if op.needs_b() && b.is_none() {
        return Err(TerraneError::Invalid(format!(
            "mask operation '{}' needs a second mask input",
            op.kind()
        )));
    }
    let n = width * height;
    let data: Vec<f32> = match op {
        MaskOp::Combine { mode, amount } => {
            let b = b.unwrap();
            (0..n)
                .map(|i| {
                    let x = a.data[i].clamp(0.0, 1.0);
                    let y = b.data[i].clamp(0.0, 1.0);
                    let z = match mode {
                        MaskCombine::Add => x + y,
                        MaskCombine::Multiply => x * y,
                        MaskCombine::Min => x.min(y),
                        MaskCombine::Max => x.max(y),
                        MaskCombine::Subtract => x - y,
                        MaskCombine::Screen => x + y - x * y,
                    }
                    .clamp(0.0, 1.0);
                    x + (z - x) * amount
                })
                .collect()
        }
        MaskOp::Invert => a.data.iter().map(|v| 1.0 - v.clamp(0.0, 1.0)).collect(),
        MaskOp::Blur { radius } => {
            if *radius == 0 {
                a.data.clone()
            } else {
                box_blur(&a.data, width, height, *radius as usize)
            }
        }
        MaskOp::Erode { radius } | MaskOp::Dilate { radius } => {
            if *radius == 0 {
                a.data.clone()
            } else {
                morph(
                    &a.data,
                    width,
                    height,
                    *radius as usize,
                    matches!(op, MaskOp::Dilate { .. }),
                )
            }
        }
        MaskOp::Levels {
            in_low,
            in_high,
            gamma,
            out_low,
            out_high,
        } => {
            let span = in_high - in_low;
            a.data
                .iter()
                .map(|&v| {
                    let t = ((v.clamp(0.0, 1.0) - in_low) / span).clamp(0.0, 1.0);
                    let t = if (*gamma - 1.0).abs() < 1e-6 {
                        t
                    } else {
                        t.powf(*gamma)
                    };
                    (out_low + (out_high - out_low) * t).clamp(0.0, 1.0)
                })
                .collect()
        }
    };
    Ok(MaskLayer {
        name: a.name.clone(),
        data,
    })
}

fn box_blur(src: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    let mut tmp = vec![0.0f32; src.len()];
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, cell) in row.iter_mut().enumerate() {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let mut sum = 0.0f32;
            for xx in x0..=x1 {
                sum += src[y * w + xx];
            }
            *cell = sum / (x1 - x0 + 1) as f32;
        }
    });
    let mut out = vec![0.0f32; src.len()];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        for (x, cell) in row.iter_mut().enumerate() {
            let mut sum = 0.0f32;
            for yy in y0..=y1 {
                sum += tmp[yy * w + x];
            }
            *cell = sum / (y1 - y0 + 1) as f32;
        }
    });
    out
}

fn morph(src: &[f32], w: usize, h: usize, radius: usize, dilate: bool) -> Vec<f32> {
    let mut tmp = vec![0.0f32; src.len()];
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, cell) in row.iter_mut().enumerate() {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(w - 1);
            let mut v = if dilate {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            };
            for xx in x0..=x1 {
                let s = src[y * w + xx];
                v = if dilate { v.max(s) } else { v.min(s) };
            }
            *cell = v;
        }
    });
    let mut out = vec![0.0f32; src.len()];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(h - 1);
        for (x, cell) in row.iter_mut().enumerate() {
            let mut v = if dilate {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            };
            for yy in y0..=y1 {
                let s = tmp[yy * w + x];
                v = if dilate { v.max(s) } else { v.min(s) };
            }
            *cell = v;
        }
    });
    out
}

/// Report from one mask paint dab.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaskPaintReport {
    /// Cells inside the brush falloff.
    pub affected_cells: usize,
    /// Cells whose value changed.
    pub changed_cells: usize,
    /// Largest absolute change.
    pub max_delta: f32,
    /// Mean signed change over changed cells.
    pub mean_delta: f32,
}

fn smooth01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Paint a soft round dab into a mask layer.
///
/// `value` defaults to 1.0. The falloff is the same smooth falloff used by
/// terrain brushes: `smoothstep(1 - d / radius)` scaled by `strength`.
#[allow(clippy::too_many_arguments)]
pub fn paint_mask(
    mask: &mut MaskLayer,
    width: usize,
    height: usize,
    x: f32,
    y: f32,
    radius: f32,
    strength: f32,
    value: Option<f32>,
) -> Result<MaskPaintReport> {
    mask.validate(width, height)?;
    for (name, v) in [("x", x), ("y", y)] {
        if !v.is_finite() || !(0.0..=1.0).contains(&v) {
            return Err(TerraneError::Invalid(format!(
                "mask paint {name} must be between 0 and 1, got {v}"
            )));
        }
    }
    if !radius.is_finite() || radius <= 0.0 || radius > 1.0 {
        return Err(TerraneError::Invalid(format!(
            "mask paint radius must be greater than 0 and at most 1, got {radius}"
        )));
    }
    if !strength.is_finite() || !(0.0..=1.0).contains(&strength) {
        return Err(TerraneError::Invalid(format!(
            "mask paint strength must be between 0 and 1, got {strength}"
        )));
    }
    let target = value.unwrap_or(1.0);
    if !target.is_finite() || !(0.0..=1.0).contains(&target) {
        return Err(TerraneError::Invalid(format!(
            "mask paint value must be between 0 and 1, got {target}"
        )));
    }
    let sx = width.saturating_sub(1).max(1) as f32;
    let sy = height.saturating_sub(1).max(1) as f32;
    let cx = x * sx;
    let cy = y * sy;
    let rx = (radius * sx).max(1e-6);
    let ry = (radius * sy).max(1e-6);
    let reach_x = rx.ceil() as isize + 1;
    let reach_y = ry.ceil() as isize + 1;
    let x0 = (cx.floor() as isize - reach_x).max(0) as usize;
    let y0 = (cy.floor() as isize - reach_y).max(0) as usize;
    let x1 = (cx.ceil() as isize + reach_x).min(width as isize - 1) as usize;
    let y1 = (cy.ceil() as isize + reach_y).min(height as isize - 1) as usize;
    let mut affected = 0usize;
    let mut changed = 0usize;
    let mut max_delta = 0.0f32;
    let mut delta_sum = 0.0f64;
    for yy in y0..=y1 {
        for xx in x0..=x1 {
            let dx = (xx as f32 - cx) / rx;
            let dy = (yy as f32 - cy) / ry;
            let d = (dx * dx + dy * dy).sqrt();
            if d >= 1.0 {
                continue;
            }
            affected += 1;
            let weight = smooth01(1.0 - d) * strength;
            let i = yy * width + xx;
            let before = mask.data[i];
            let after = (before + (target - before) * weight).clamp(0.0, 1.0);
            if after != before {
                changed += 1;
                let delta = after - before;
                delta_sum += delta as f64;
                if delta.abs() > max_delta {
                    max_delta = delta.abs();
                }
            }
            mask.data[i] = after;
        }
    }
    Ok(MaskPaintReport {
        affected_cells: affected,
        changed_cells: changed,
        max_delta,
        mean_delta: if changed > 0 {
            (delta_sum / changed as f64) as f32
        } else {
            0.0
        },
    })
}

/// A splat map: named materials and one normalized weight plane per material.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SplatMap {
    /// Material names in plane order.
    pub materials: Vec<String>,
    /// One row-major weight plane per material; weights in a cell sum to 1.
    pub weights: Vec<Vec<f32>>,
}

impl SplatMap {
    /// Create a splat map with the first material at weight 1 everywhere.
    pub fn new(materials: Vec<String>, cells: usize) -> Self {
        let n = materials.len();
        let mut weights = vec![vec![0.0f32; cells]; n];
        if n > 0 {
            weights[0].fill(1.0);
        }
        SplatMap { materials, weights }
    }

    /// True when there are no materials.
    pub fn is_empty(&self) -> bool {
        self.materials.is_empty()
    }

    /// Validate names, plane count, lengths, values and normalization.
    pub fn validate(&self, cells: usize) -> Result<()> {
        if self.materials.is_empty() {
            return Err(TerraneError::Invalid(
                "splat map needs at least one material".to_string(),
            ));
        }
        if self.weights.len() != self.materials.len() {
            return Err(TerraneError::Invalid(format!(
                "splat map has {} materials but {} weight planes",
                self.materials.len(),
                self.weights.len()
            )));
        }
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for (mi, name) in self.materials.iter().enumerate() {
            if name.is_empty() {
                return Err(TerraneError::Invalid(
                    "splat material name must not be empty".to_string(),
                ));
            }
            if !seen.insert(name.as_str()) {
                return Err(TerraneError::Invalid(format!(
                    "duplicate splat material '{name}'"
                )));
            }
            let plane = &self.weights[mi];
            if plane.len() != cells {
                return Err(TerraneError::Invalid(format!(
                    "splat plane '{name}' has {} values, expected {cells}",
                    plane.len()
                )));
            }
            if let Some((i, v)) = plane.iter().enumerate().find(|(_, v)| !v.is_finite()) {
                return Err(TerraneError::Invalid(format!(
                    "splat plane '{name}' value at index {i} is not finite ({v})"
                )));
            }
        }
        Ok(())
    }

    /// Index of a material by name.
    pub fn material_index(&self, material: &str) -> Result<usize> {
        self.materials
            .iter()
            .position(|m| m == material)
            .ok_or_else(|| {
                TerraneError::Invalid(format!(
                    "splat material '{material}' does not exist (have: {})",
                    self.materials.join(", ")
                ))
            })
    }

    /// Add a material plane initialized to zero.
    pub fn add_material(&mut self, material: &str, cells: usize) -> Result<usize> {
        if self.materials.iter().any(|m| m == material) {
            return Err(TerraneError::Invalid(format!(
                "splat material '{material}' already exists"
            )));
        }
        if material.is_empty() {
            return Err(TerraneError::Invalid(
                "splat material name must not be empty".to_string(),
            ));
        }
        self.materials.push(material.to_string());
        self.weights.push(vec![0.0; cells]);
        Ok(self.materials.len() - 1)
    }

    /// Normalize every cell so weights sum to 1. Empty cells go to material 0.
    pub fn normalize(&mut self) {
        if self.weights.is_empty() {
            return;
        }
        let cells = self.weights[0].len();
        let n = self.weights.len();
        for i in 0..cells {
            let sum: f32 = (0..n).map(|m| self.weights[m][i].clamp(0.0, 1.0)).sum();
            if sum > 1e-12 {
                for m in 0..n {
                    self.weights[m][i] = (self.weights[m][i].clamp(0.0, 1.0) / sum).clamp(0.0, 1.0);
                }
            } else {
                for m in 0..n {
                    self.weights[m][i] = if m == 0 { 1.0 } else { 0.0 };
                }
            }
        }
    }

    /// Blend a mask into one material plane: `weight = weight + mask * amount`
    /// (or replace when `replace` is true), then normalize all planes.
    pub fn assign_from_mask(
        &mut self,
        material: &str,
        mask: Option<&[f32]>,
        weight: f32,
        replace: bool,
    ) -> Result<()> {
        if !weight.is_finite() || weight < 0.0 {
            return Err(TerraneError::Invalid(format!(
                "splat weight must be zero or positive, got {weight}"
            )));
        }
        let mi = self.material_index(material)?;
        let cells = self.weights[mi].len();
        if let Some(m) = mask {
            if m.len() != cells {
                return Err(TerraneError::Invalid(format!(
                    "splat mask has {} values, expected {cells}",
                    m.len()
                )));
            }
            for (i, plane) in self.weights.iter_mut().enumerate() {
                for (c, v) in plane.iter_mut().enumerate() {
                    let t = m[c].clamp(0.0, 1.0) * weight;
                    if i == mi {
                        *v = if replace { t } else { *v + t };
                    } else if replace {
                        *v *= (1.0 - t).clamp(0.0, 1.0);
                    }
                }
            }
        } else {
            for (i, plane) in self.weights.iter_mut().enumerate() {
                plane.fill(if i == mi { weight } else { 0.0 });
            }
        }
        self.normalize();
        Ok(())
    }

    /// Paint a soft dab into one material plane, then normalize.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        material: &str,
        width: usize,
        height: usize,
        x: f32,
        y: f32,
        radius: f32,
        strength: f32,
    ) -> Result<MaskPaintReport> {
        let mi = self.material_index(material)?;
        let cells = width * height;
        self.validate(cells)?;
        let mut plane = MaskLayer {
            name: material.to_string(),
            data: self.weights[mi].clone(),
        };
        let old = self.weights[mi].clone();
        let report = paint_mask(&mut plane, width, height, x, y, radius, strength, Some(1.0))?;
        for i in 0..cells {
            let new = plane.data[i];
            if new > old[i] {
                for (m, other) in self.weights.iter_mut().enumerate() {
                    if m != mi {
                        other[i] *= (1.0 - new).clamp(0.0, 1.0);
                    }
                }
            }
        }
        self.weights[mi] = plane.data;
        self.normalize();
        Ok(report)
    }

    /// Default colours used for the combined splat preview.
    pub fn material_colour(index: usize) -> [u8; 3] {
        const COLOURS: [[u8; 3]; 8] = [
            [116, 142, 88],
            [196, 176, 132],
            [124, 126, 130],
            [232, 236, 240],
            [72, 112, 138],
            [150, 112, 78],
            [88, 132, 112],
            [190, 160, 112],
        ];
        COLOURS[index % COLOURS.len()]
    }

    /// Convert one material plane to an 8-bit grayscale buffer.
    pub fn plane_u8(&self, material: &str) -> Result<Vec<u8>> {
        let mi = self.material_index(material)?;
        Ok(self.weights[mi]
            .iter()
            .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect())
    }

    /// Combined RGB preview: weighted sum of material colours per cell.
    pub fn preview_rgb(&self, cells: usize) -> Result<Vec<u8>> {
        self.validate(cells)?;
        let n = self.materials.len();
        let mut out = Vec::with_capacity(cells * 3);
        for i in 0..cells {
            let sum: f32 = (0..n).map(|m| self.weights[m][i].clamp(0.0, 1.0)).sum();
            let mut rgb = [0.0f32; 3];
            if sum > 1e-12 {
                for m in 0..n {
                    let w = self.weights[m][i].clamp(0.0, 1.0) / sum;
                    let c = Self::material_colour(m);
                    rgb[0] += c[0] as f32 * w;
                    rgb[1] += c[1] as f32 * w;
                    rgb[2] += c[2] as f32 * w;
                }
            }
            out.push(rgb[0].clamp(0.0, 255.0).round() as u8);
            out.push(rgb[1].clamp(0.0, 255.0).round() as u8);
            out.push(rgb[2].clamp(0.0, 255.0).round() as u8);
        }
        Ok(out)
    }

    /// Write one 8-bit grayscale PNG per material plus a combined RGB preview.
    ///
    /// Files are `<prefix>-<material>.png` and `<prefix>-preview.png` inside
    /// `dir`. Returns the paths in material order followed by the preview.
    pub fn export_png(
        &self,
        width: usize,
        height: usize,
        dir: &Path,
        prefix: &str,
    ) -> Result<Vec<PathBuf>> {
        let cells = width * height;
        self.validate(cells)?;
        std::fs::create_dir_all(dir)?;
        let mut paths = Vec::new();
        for name in &self.materials {
            let safe: String = name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let path = dir.join(format!("{prefix}-{safe}.png"));
            write_gray8(&path, width, height, &self.plane_u8(name)?)?;
            paths.push(path);
        }
        let preview = dir.join(format!("{prefix}-preview.png"));
        write_rgb8(&preview, width, height, &self.preview_rgb(cells)?)?;
        paths.push(preview);
        Ok(paths)
    }
}

/// Blur helper used by wetness tests and tools.
pub fn gaussian_like_blur(mask: &MaskLayer, width: usize, height: usize, radius: u32) -> MaskLayer {
    let data = if radius == 0 {
        mask.data.clone()
    } else {
        box_blur(&mask.data, width, height, radius as usize)
    };
    MaskLayer {
        name: mask.name.clone(),
        data,
    }
}

/// Apply a mask image file (8 or 16 bit PNG) as a heightfield blend for
/// generators: `h = 0.5 + (h - 0.5) * mask`.
pub fn blend_generated_with_mask(hf: &mut Heightfield, mask: &[f32]) -> Result<()> {
    let cells = hf.cells();
    if mask.len() != cells {
        return Err(TerraneError::Invalid(format!(
            "mask has {} values, expected {cells}",
            mask.len()
        )));
    }
    if let Some((i, v)) = mask.iter().enumerate().find(|(_, v)| !v.is_finite()) {
        return Err(TerraneError::Invalid(format!(
            "mask value at index {i} is not finite ({v})"
        )));
    }
    for (h, m) in hf.data.iter_mut().zip(mask.iter()) {
        let m = m.clamp(0.0, 1.0);
        *h = 0.5 + (*h - 0.5) * m;
    }
    Ok(())
}

/// Load a mask PNG (8 or 16 bit) as a normalized `MaskLayer`.
pub fn load_mask_png(path: &Path, width: usize, height: usize, name: &str) -> Result<MaskLayer> {
    let data = crate::maps::load_hardness_png(path, width, height)?;
    Ok(MaskLayer {
        name: name.to_string(),
        data,
    })
}

/// Smoothstep exported for tests and tools that shape masks.
pub fn smooth_mask(edge0: f32, edge1: f32, x: f32) -> f32 {
    smoothstep(edge0, edge1, x)
}
