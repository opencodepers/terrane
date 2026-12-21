//! River and road carving.
//!
//! Paths are dense polylines in normalized tile coordinates (`0..=1`, x east,
//! y south). Carving is deterministic, per-cell and sequential: rivers are
//! carved in order, then roads in order. Each spec can also produce a mask
//! layer marking the carved corridor.

use crate::heightfield::Heightfield;
use crate::mask::MaskLayer;
use crate::noise::fbm2;
use crate::{Result, TerraneError};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Cut/fill mode for roads.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CutFillMode {
    /// Only lower terrain above the road surface.
    Cut,
    /// Only raise terrain below the road surface.
    Fill,
    /// Cut and fill.
    Both,
}

impl CutFillMode {
    /// Variant name used in JSON and CLI.
    pub fn as_str(&self) -> &'static str {
        match self {
            CutFillMode::Cut => "cut",
            CutFillMode::Fill => "fill",
            CutFillMode::Both => "both",
        }
    }
}

fn default_seed() -> u64 {
    1
}
fn default_meander_frequency() -> f32 {
    2.0
}
fn default_bed_slope() -> f32 {
    0.01
}
fn default_flow_detail() -> f32 {
    0.5
}
fn default_bank_falloff() -> f32 {
    25.0
}
fn default_shoulder() -> f32 {
    6.0
}
fn default_max_slope() -> f32 {
    1.0
}
fn default_crown() -> f32 {
    0.08
}
fn default_smoothing() -> f32 {
    30.0
}
fn default_true() -> bool {
    true
}

/// A river path and channel shape.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RiverSpec {
    /// Unique river name.
    pub name: String,
    /// Path polyline in normalized tile coordinates, at least two points.
    pub points: Vec<[f32; 2]>,
    /// Full channel width in metres at the top of the banks.
    pub width: f32,
    /// Carve depth below the bed start line in metres.
    pub depth: f32,
    /// Downstream bed grade in metres per metre (default 0.01).
    #[serde(default = "default_bed_slope")]
    pub bed_slope: f32,
    /// Meander lateral amplitude in metres (default 0).
    #[serde(default)]
    pub meander: f32,
    /// Meander cycles per 1000 m of path (default 2).
    #[serde(default = "default_meander_frequency")]
    pub meander_frequency: f32,
    /// Meander noise seed (default 1).
    #[serde(default = "default_seed")]
    pub meander_seed: u64,
    /// Bank blend width outside the channel in metres (default 25).
    #[serde(default = "default_bank_falloff")]
    pub bank_falloff: f32,
    /// Flow-aligned bed ripple strength in `0..=1` (default 0.5).
    #[serde(default = "default_flow_detail")]
    pub flow_detail: f32,
    /// Optional per-point channel width in metres along the path. When empty
    /// the constant `width` is used. When set it must match `points.len()`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub width_profile: Vec<f32>,
    /// Optional per-point carve depth in metres along the path. When empty the
    /// constant `depth` is used. When set it must match `points.len()`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depth_profile: Vec<f32>,
    /// Disabled rivers stay in the project but are skipped by carving.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl RiverSpec {
    /// Create a river with default shape values.
    pub fn new(name: impl Into<String>, points: Vec<[f32; 2]>, width: f32, depth: f32) -> Self {
        RiverSpec {
            name: name.into(),
            points,
            width,
            depth,
            bed_slope: default_bed_slope(),
            meander: 0.0,
            meander_frequency: default_meander_frequency(),
            meander_seed: default_seed(),
            bank_falloff: default_bank_falloff(),
            flow_detail: default_flow_detail(),
            width_profile: Vec::new(),
            depth_profile: Vec::new(),
            enabled: true,
        }
    }

    /// Set a per-point width profile (metres). Must match the point count.
    pub fn with_width_profile(mut self, profile: Vec<f32>) -> Self {
        self.width_profile = profile;
        self
    }

    /// Set a per-point depth profile (metres). Must match the point count.
    pub fn with_depth_profile(mut self, profile: Vec<f32>) -> Self {
        self.depth_profile = profile;
        self
    }

    /// Largest channel width in metres (constant width or profile maximum).
    pub fn max_width(&self) -> f32 {
        self.width_profile
            .iter()
            .copied()
            .fold(self.width, f32::max)
    }

    /// Validate fields.
    pub fn validate(&self) -> Result<()> {
        validate_name(&self.name, "river")?;
        validate_points(&self.points, "river")?;
        if !self.width.is_finite() || self.width <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "river '{}' width must be positive, got {}",
                self.name, self.width
            )));
        }
        if !self.depth.is_finite() || self.depth < 0.0 {
            return Err(TerraneError::Invalid(format!(
                "river '{}' depth must be zero or positive, got {}",
                self.name, self.depth
            )));
        }
        for (label, v, lo) in [
            ("bed_slope", self.bed_slope, 0.0),
            ("meander", self.meander, 0.0),
            ("bank_falloff", self.bank_falloff, 0.0),
            ("flow_detail", self.flow_detail, 0.0),
        ] {
            if !v.is_finite() || v < lo {
                return Err(TerraneError::Invalid(format!(
                    "river '{}' {label} is invalid: {v}",
                    self.name
                )));
            }
        }
        if self.flow_detail > 1.0 {
            return Err(TerraneError::Invalid(format!(
                "river '{}' flow_detail must be between 0 and 1, got {}",
                self.name, self.flow_detail
            )));
        }
        if !self.meander_frequency.is_finite() || self.meander_frequency <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "river '{}' meander_frequency must be positive, got {}",
                self.name, self.meander_frequency
            )));
        }
        if self.width > 20000.0 || self.depth > 5000.0 || self.bank_falloff > 20000.0 {
            return Err(TerraneError::Invalid(format!(
                "river '{}' dimensions are unreasonably large",
                self.name
            )));
        }
        for (label, profile, limit) in [
            ("width_profile", &self.width_profile, 20000.0f32),
            ("depth_profile", &self.depth_profile, 5000.0f32),
        ] {
            if !profile.is_empty() {
                if profile.len() != self.points.len() {
                    return Err(TerraneError::Invalid(format!(
                        "river '{}' {label} has {} values, expected {} (one per point)",
                        self.name,
                        profile.len(),
                        self.points.len()
                    )));
                }
                if let Some((i, v)) = profile
                    .iter()
                    .enumerate()
                    .find(|(_, v)| !v.is_finite() || **v <= 0.0)
                {
                    return Err(TerraneError::Invalid(format!(
                        "river '{}' {label} value at index {i} must be positive, got {v}",
                        self.name
                    )));
                }
                if let Some(v) = profile.iter().copied().find(|v| *v > limit) {
                    return Err(TerraneError::Invalid(format!(
                        "river '{}' {label} value {v} is unreasonably large",
                        self.name
                    )));
                }
            }
        }
        Ok(())
    }
}

/// A road or path and its cut/fill shape.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RoadSpec {
    /// Unique road name.
    pub name: String,
    /// Path polyline in normalized tile coordinates, at least two points.
    pub points: Vec<[f32; 2]>,
    /// Road surface width in metres.
    pub width: f32,
    /// Shoulder blend width in metres (default 6).
    #[serde(default = "default_shoulder")]
    pub shoulder: f32,
    /// Cut and fill mode (default both).
    #[serde(default = "default_mode")]
    pub mode: CutFillMode,
    /// Maximum cut slope as metres of rise per metre of run (default 1).
    #[serde(default = "default_max_slope")]
    pub max_cut_slope: f32,
    /// Maximum fill slope as metres of rise per metre of run (default 1).
    #[serde(default = "default_max_slope")]
    pub max_fill_slope: f32,
    /// Road crown height at the centre in metres (default 0.08).
    #[serde(default = "default_crown")]
    pub crown: f32,
    /// Path profile smoothing distance in metres (default 30, 0 disables).
    #[serde(default = "default_smoothing")]
    pub smoothing: f32,
    /// Disabled roads stay in the project but are skipped by carving.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_mode() -> CutFillMode {
    CutFillMode::Both
}

impl RoadSpec {
    /// Create a road with default shape values.
    pub fn new(name: impl Into<String>, points: Vec<[f32; 2]>, width: f32) -> Self {
        RoadSpec {
            name: name.into(),
            points,
            width,
            shoulder: default_shoulder(),
            mode: CutFillMode::Both,
            max_cut_slope: default_max_slope(),
            max_fill_slope: default_max_slope(),
            crown: default_crown(),
            smoothing: default_smoothing(),
            enabled: true,
        }
    }

    /// Validate fields.
    pub fn validate(&self) -> Result<()> {
        validate_name(&self.name, "road")?;
        validate_points(&self.points, "road")?;
        if !self.width.is_finite() || self.width <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "road '{}' width must be positive, got {}",
                self.name, self.width
            )));
        }
        for (label, v) in [
            ("shoulder", self.shoulder),
            ("crown", self.crown),
            ("smoothing", self.smoothing),
        ] {
            if !v.is_finite() || v < 0.0 {
                return Err(TerraneError::Invalid(format!(
                    "road '{}' {label} must be zero or positive, got {v}",
                    self.name
                )));
            }
        }
        for (label, v) in [
            ("max_cut_slope", self.max_cut_slope),
            ("max_fill_slope", self.max_fill_slope),
        ] {
            if !v.is_finite() || v <= 0.0 || v > 20.0 {
                return Err(TerraneError::Invalid(format!(
                    "road '{}' {label} must be between 0 and 20, got {v}",
                    self.name
                )));
            }
        }
        if self.width > 20000.0 || self.shoulder > 20000.0 || self.crown > 50.0 {
            return Err(TerraneError::Invalid(format!(
                "road '{}' dimensions are unreasonably large",
                self.name
            )));
        }
        Ok(())
    }
}

fn validate_name(name: &str, kind: &str) -> Result<()> {
    if name.is_empty() {
        return Err(TerraneError::Invalid(format!(
            "{kind} name must not be empty"
        )));
    }
    if name.contains(':') {
        return Err(TerraneError::Invalid(format!(
            "{kind} name '{name}' must not contain ':'"
        )));
    }
    Ok(())
}

fn validate_points(points: &[[f32; 2]], kind: &str) -> Result<()> {
    if points.len() < 2 {
        return Err(TerraneError::Invalid(format!(
            "{kind} path needs at least two points"
        )));
    }
    if points.len() > 4096 {
        return Err(TerraneError::Invalid(format!(
            "{kind} path has too many points ({}; maximum 4096)",
            points.len()
        )));
    }
    for (i, p) in points.iter().enumerate() {
        if !p[0].is_finite() || !p[1].is_finite() {
            return Err(TerraneError::Invalid(format!(
                "{kind} point {i} is not finite"
            )));
        }
        if !(0.0..=1.0).contains(&p[0]) || !(0.0..=1.0).contains(&p[1]) {
            return Err(TerraneError::Invalid(format!(
                "{kind} point {i} ({}, {}) is outside the 0..=1 tile",
                p[0], p[1]
            )));
        }
    }
    Ok(())
}

/// Validate unique names in a river list.
pub fn validate_rivers(rivers: &[RiverSpec]) -> Result<()> {
    let mut seen = HashSet::new();
    for r in rivers {
        r.validate()?;
        if !seen.insert(r.name.as_str()) {
            return Err(TerraneError::Invalid(format!(
                "duplicate river name '{}'",
                r.name
            )));
        }
    }
    Ok(())
}

/// Validate unique names in a road list.
pub fn validate_roads(roads: &[RoadSpec]) -> Result<()> {
    let mut seen = HashSet::new();
    for r in roads {
        r.validate()?;
        if !seen.insert(r.name.as_str()) {
            return Err(TerraneError::Invalid(format!(
                "duplicate road name '{}'",
                r.name
            )));
        }
    }
    Ok(())
}

/// Sample a heightfield bilinearly at normalized coordinates.
pub(crate) fn sample_height(hf: &Heightfield, x: f32, y: f32) -> f32 {
    let w = hf.width;
    let h = hf.height;
    let px = x.clamp(0.0, 1.0) * (w - 1) as f32;
    let py = y.clamp(0.0, 1.0) * (h - 1) as f32;
    let x0 = (px.floor() as usize).min(w - 1);
    let y0 = (py.floor() as usize).min(h - 1);
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = px - px.floor();
    let fy = py - py.floor();
    let h00 = hf.data[y0 * w + x0];
    let h10 = hf.data[y0 * w + x1];
    let h01 = hf.data[y1 * w + x0];
    let h11 = hf.data[y1 * w + x1];
    let top = h00 + (h10 - h00) * fx;
    let bot = h01 + (h11 - h01) * fx;
    top + (bot - top) * fy
}

#[derive(Clone, Copy)]
pub(crate) struct Sample {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) s: f32,
}

/// Resample a normalized polyline at `step` metres, optionally meandering.
pub(crate) fn resample_path(
    points: &[[f32; 2]],
    world: f32,
    step: f32,
    meander: Option<(f32, f32, u64)>,
) -> Vec<Sample> {
    // Convert to metres with the origin at the north-west corner.
    let pts: Vec<(f32, f32)> = points
        .iter()
        .map(|p| (p[0] * world, p[1] * world))
        .collect();
    let step = step.max(world / 4096.0).max(0.05);
    let mut out = Vec::new();
    let mut s_acc = 0.0f32;
    for pair in pts.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-6 {
            continue;
        }
        let nx = -dy / len;
        let ny = dx / len;
        let n = (len / step).ceil().max(1.0) as usize;
        for i in 0..n {
            let t = i as f32 / n as f32;
            let px = x0 + dx * t;
            let py = y0 + dy * t;
            let s = s_acc + len * t;
            let (ox, oy) = match meander {
                Some((amp, freq, seed)) if amp > 0.0 => {
                    let v = fbm2(s * freq / 1000.0 + 17.3, 3.7, seed, 3, 2.0, 0.5);
                    (nx * amp * v, ny * amp * v)
                }
                _ => (0.0, 0.0),
            };
            out.push(Sample {
                x: px + ox,
                y: py + oy,
                s,
            });
        }
        s_acc += len;
    }
    // Final point.
    if let Some(last) = pts.last() {
        let (ox, oy) = match meander {
            Some((amp, freq, seed)) if amp > 0.0 && out.len() >= 2 => {
                let prev2 = out[out.len() - 2];
                let dx = last.0 - prev2.x;
                let dy = last.1 - prev2.y;
                let len = (dx * dx + dy * dy).sqrt().max(1e-6);
                let v = fbm2(s_acc * freq / 1000.0 + 17.3, 3.7, seed, 3, 2.0, 0.5);
                ((-dy / len) * amp * v, (dx / len) * amp * v)
            }
            _ => (0.0, 0.0),
        };
        out.push(Sample {
            x: last.0 + ox,
            y: last.1 + oy,
            s: s_acc,
        });
    }
    out
}

/// Distance from a point to a resampled path: returns (distance, arc length).
pub(crate) fn nearest_on_path(samples: &[Sample], px: f32, py: f32) -> (f32, f32) {
    let mut best_d2 = f32::MAX;
    let mut best_s = 0.0f32;
    for (i, a) in samples.iter().enumerate() {
        let b = samples.get(i + 1).copied().unwrap_or(*a);
        let abx = b.x - a.x;
        let aby = b.y - a.y;
        let len2 = abx * abx + aby * aby;
        let t = if len2 > 1e-12 {
            (((px - a.x) * abx + (py - a.y) * aby) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let qx = a.x + abx * t;
        let qy = a.y + aby * t;
        let dx = px - qx;
        let dy = py - qy;
        let d2 = dx * dx + dy * dy;
        if d2 < best_d2 {
            best_d2 = d2;
            best_s = a.s + (b.s - a.s) * t;
        }
    }
    (best_d2.sqrt(), best_s)
}

fn smooth_mask_name(mask_name: Option<&str>) -> Result<Option<String>> {
    match mask_name {
        None => Ok(None),
        Some(name) => {
            if name.is_empty() || name.contains(':') {
                return Err(TerraneError::Invalid(format!(
                    "carve mask name '{name}' must be non-empty and must not contain ':'"
                )));
            }
            Ok(Some(name.to_string()))
        }
    }
}

/// One river's carve report.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RiverReport {
    /// River name.
    pub name: String,
    /// Cells changed by the carve.
    pub carved_cells: usize,
    /// Deepest cut in metres.
    pub max_cut_m: f32,
    /// Mean cut over changed cells in metres.
    pub mean_cut_m: f32,
}

/// Result of carving rivers.
#[derive(Clone, Debug, PartialEq)]
pub struct RiverCarveResult {
    /// Per-river reports in order.
    pub reports: Vec<RiverReport>,
    /// Combined carved corridor mask, when requested.
    pub mask: Option<MaskLayer>,
}

/// Result of carving roads.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadCarveResult {
    /// Per-road reports in order.
    pub reports: Vec<RoadReport>,
    /// Combined road corridor mask, when requested.
    pub mask: Option<MaskLayer>,
}

/// One road's carve report.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RoadReport {
    /// Road name.
    pub name: String,
    /// Cells changed by cut or fill.
    pub changed_cells: usize,
    /// Cells cut.
    pub cut_cells: usize,
    /// Cells filled.
    pub fill_cells: usize,
    /// Largest cut in metres.
    pub max_cut_m: f32,
    /// Largest fill in metres.
    pub max_fill_m: f32,
}

/// Carve one or more rivers into a heightfield.
///
/// Each river starts at the terrain height at its first point, drops by
/// `bed_slope` per metre downstream, and cuts a flat-bottomed channel with
/// smooth banks. The channel never raises terrain. `mask_name = Some(name)`
/// returns a combined mask layer covering the carved channels and banks.
pub fn carve_rivers(
    hf: &mut Heightfield,
    rivers: &[RiverSpec],
    mask_name: Option<&str>,
) -> Result<RiverCarveResult> {
    carve_rivers_protected(hf, rivers, mask_name, None)
}

/// Carve rivers while respecting a per-cell protection mask in `0..=1`.
///
/// A protected cell (`protect[i] == 1`) is never changed by the carve; values
/// between 0 and 1 scale the carve strength. Pass `None` for no protection.
pub fn carve_rivers_protected(
    hf: &mut Heightfield,
    rivers: &[RiverSpec],
    mask_name: Option<&str>,
    protect: Option<&[f32]>,
) -> Result<RiverCarveResult> {
    hf.validate()?;
    validate_rivers(rivers)?;
    validate_protect_arg(protect, hf.cells(), "carve")?;
    let mask_label = smooth_mask_name(mask_name)?;
    let w = hf.width;
    let h = hf.height;
    let world = hf.meta.world_size_m.max(1.0);
    let hs = hf.meta.height_scale_m.max(1e-6);
    let mut mask = mask_label.as_ref().map(|_| vec![0.0f32; w * h]);
    let mut reports = Vec::new();

    for river in rivers {
        if !river.enabled {
            reports.push(RiverReport {
                name: river.name.clone(),
                carved_cells: 0,
                max_cut_m: 0.0,
                mean_cut_m: 0.0,
            });
            continue;
        }
        let start = river.points[0];
        let start_m = sample_height(hf, start[0], start[1]) * hs;
        let max_width = river.max_width();
        let half_max = max_width * 0.5;
        let bank = river.bank_falloff;
        let reach = half_max + bank;
        let step = (half_max * 0.35).max(world / 1024.0).max(0.05);
        let total_len: f32 = river
            .points
            .windows(2)
            .map(|p| {
                let dx = (p[1][0] - p[0][0]) * world;
                let dy = (p[1][1] - p[0][1]) * world;
                (dx * dx + dy * dy).sqrt()
            })
            .sum::<f32>()
            .max(1e-6);
        let samples = resample_path(
            &river.points,
            world,
            step,
            Some((river.meander, river.meander_frequency, river.meander_seed)),
        );
        // Bounding box of the meandered path in metres.
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for s in &samples {
            min_x = min_x.min(s.x);
            max_x = max_x.max(s.x);
            min_y = min_y.min(s.y);
            max_y = max_y.max(s.y);
        }
        let cell_x = world / (w - 1).max(1) as f32;
        let cell_y = world / (h - 1).max(1) as f32;
        let ix0 = (((min_x - reach) / cell_x).floor().max(0.0) as usize).min(w - 1);
        let ix1 = (((max_x + reach) / cell_x).ceil().max(0.0) as usize).min(w - 1);
        let iy0 = (((min_y - reach) / cell_y).floor().max(0.0) as usize).min(h - 1);
        let iy1 = (((max_y + reach) / cell_y).ceil().max(0.0) as usize).min(h - 1);

        let mut carved = 0usize;
        let mut max_cut = 0.0f32;
        let mut sum_cut = 0.0f64;
        for y in iy0..=iy1 {
            for x in ix0..=ix1 {
                let px = x as f32 * cell_x;
                let py = y as f32 * cell_y;
                let (d, s) = nearest_on_path(&samples, px, py);
                let along = (s / total_len).clamp(0.0, 1.0);
                let width = profile_value(&river.width_profile, river.width, along);
                let depth = profile_value(&river.depth_profile, river.depth, along);
                let half = width * 0.5;
                let reach_here = half + bank;
                if d >= reach_here {
                    continue;
                }
                // Coverage fades over the banks; core is flat over the inner 55%.
                let mut cover = 1.0 - smoothstep(half, reach_here, d);
                if let Some(p) = protect {
                    let keep = (1.0 - p[y * w + x].clamp(0.0, 1.0)).clamp(0.0, 1.0);
                    cover *= keep;
                }
                if cover <= 0.0 {
                    continue;
                }
                let bed_m = start_m - river.bed_slope * s - depth;
                // Flow-aligned ripples: low frequency along s, higher across.
                let ripple = if river.flow_detail > 0.0 {
                    let n = fbm2(
                        s * 0.018 + 5.1,
                        d * 0.33 + s * 0.004,
                        river.meander_seed ^ 0x9E37_79B9,
                        3,
                        2.0,
                        0.5,
                    );
                    n * depth.max(width * 0.05) * 0.16 * river.flow_detail
                } else {
                    0.0
                };
                let target = ((bed_m + ripple) / hs).clamp(0.0, 1.0);
                let i = y * w + x;
                let before = hf.data[i];
                // Rivers only cut; they never raise terrain. The channel core
                // reaches the bed and banks blend smoothly back to the terrain.
                let want = before + (target - before) * cover;
                let after = want.min(before);
                let cut = (before - after) * hs;
                if cut > 0.0 {
                    hf.data[i] = after;
                    carved += 1;
                    if cut > max_cut {
                        max_cut = cut;
                    }
                    sum_cut += cut as f64;
                }
                if let Some(m) = mask.as_mut() {
                    let cov = cover.max(0.0);
                    if cov > m[i] {
                        m[i] = cov;
                    }
                }
            }
        }
        reports.push(RiverReport {
            name: river.name.clone(),
            carved_cells: carved,
            max_cut_m: max_cut,
            mean_cut_m: if carved > 0 {
                (sum_cut / carved as f64) as f32
            } else {
                0.0
            },
        });
    }

    let mask = mask.map(|data| MaskLayer {
        name: mask_label.expect("mask label present"),
        data,
    });
    Ok(RiverCarveResult { reports, mask })
}

/// Carve one or more roads into a heightfield.
///
/// Each road follows a smoothed centreline profile sampled from the current
/// terrain, lays a crowned road surface across `width`, blends shoulders over
/// `shoulder` metres and applies cut and/or fill side slopes limited by
/// `max_cut_slope` and `max_fill_slope` (metres of rise per metre of run).
/// `mask_name = Some(name)` returns a combined road mask layer.
pub fn carve_roads(
    hf: &mut Heightfield,
    roads: &[RoadSpec],
    mask_name: Option<&str>,
) -> Result<RoadCarveResult> {
    carve_roads_protected(hf, roads, mask_name, None)
}

/// Carve roads while respecting a per-cell protection mask in `0..=1`.
///
/// A protected cell (`protect[i] == 1`) is never changed by the carve; values
/// between 0 and 1 scale the carve strength. Pass `None` for no protection.
pub fn carve_roads_protected(
    hf: &mut Heightfield,
    roads: &[RoadSpec],
    mask_name: Option<&str>,
    protect: Option<&[f32]>,
) -> Result<RoadCarveResult> {
    hf.validate()?;
    validate_roads(roads)?;
    validate_protect_arg(protect, hf.cells(), "carve")?;
    let mask_label = smooth_mask_name(mask_name)?;
    let w = hf.width;
    let h = hf.height;
    let world = hf.meta.world_size_m.max(1.0);
    let hs = hf.meta.height_scale_m.max(1e-6);
    let mut mask = mask_label.as_ref().map(|_| vec![0.0f32; w * h]);
    let mut reports = Vec::new();

    for road in roads {
        if !road.enabled {
            reports.push(RoadReport {
                name: road.name.clone(),
                changed_cells: 0,
                cut_cells: 0,
                fill_cells: 0,
                max_cut_m: 0.0,
                max_fill_m: 0.0,
            });
            continue;
        }
        let half = road.width * 0.5;
        let shoulder = road.shoulder;
        let step = (road.width * 0.25).max(world / 1024.0).max(0.05);
        let samples = resample_path(&road.points, world, step, None);
        // Centreline elevation profile in metres, then smooth it along the path.
        let mut profile: Vec<f32> = samples
            .iter()
            .map(|s| sample_height(hf, s.x / world, s.y / world) * hs)
            .collect();
        if road.smoothing > 0.0 && profile.len() > 2 {
            let radius = ((road.smoothing / step).round() as usize).clamp(1, 256);
            let src = profile.clone();
            let n = src.len();
            for (i, out) in profile.iter_mut().enumerate() {
                let lo = i.saturating_sub(radius);
                let hi = (i + radius).min(n - 1);
                let mut sum = 0.0f64;
                let mut wsum = 0.0f64;
                for (j, &v) in src.iter().enumerate().take(hi + 1).skip(lo) {
                    let dist = (j as isize - i as isize).unsigned_abs() as f64;
                    let wt = (radius as f64 + 1.0) - dist;
                    sum += v as f64 * wt;
                    wsum += wt;
                }
                *out = (sum / wsum.max(1e-9)) as f32;
            }
        }
        // Smoothing pass can move the ends; keep them anchored to the terrain
        // only when smoothing is zero. Other values stay as computed so the
        // road ends meet the surrounding ground through the shoulders.

        let cell_x = world / (w - 1).max(1) as f32;
        let cell_y = world / (h - 1).max(1) as f32;
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for s in &samples {
            min_x = min_x.min(s.x);
            max_x = max_x.max(s.x);
            min_y = min_y.min(s.y);
            max_y = max_y.max(s.y);
        }
        let max_slope = road.max_cut_slope.max(road.max_fill_slope).max(0.05);
        // Cells are only touched where the cut/fill envelope can reach; use a
        // generous bound of terrain height range divided by the slope.
        let span_m = hf.meta.height_scale_m;
        let reach = half + shoulder + span_m / max_slope;
        let ix0 = (((min_x - reach) / cell_x).floor().max(0.0) as usize).min(w - 1);
        let ix1 = (((max_x + reach) / cell_x).ceil().max(0.0) as usize).min(w - 1);
        let iy0 = (((min_y - reach) / cell_y).floor().max(0.0) as usize).min(h - 1);
        let iy1 = (((max_y + reach) / cell_y).ceil().max(0.0) as usize).min(h - 1);

        let mut changed = 0usize;
        let mut cut_cells = 0usize;
        let mut fill_cells = 0usize;
        let mut max_cut = 0.0f32;
        let mut max_fill = 0.0f32;

        for y in iy0..=iy1 {
            for x in ix0..=ix1 {
                let px = x as f32 * cell_x;
                let py = y as f32 * cell_y;
                let (d, s) = nearest_on_path(&samples, px, py);
                // Profile elevation at arc length s.
                let prof = if samples.len() == 1 {
                    profile[0]
                } else {
                    let mut lo = 0usize;
                    let mut hi = samples.len() - 1;
                    while hi > lo + 1 {
                        let mid = (lo + hi) / 2;
                        if samples[mid].s <= s {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    let a = samples[lo];
                    let b = samples[hi];
                    let t = if b.s > a.s {
                        ((s - a.s) / (b.s - a.s)).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    profile[lo] + (profile[hi] - profile[lo]) * t
                };
                let i = y * w + x;
                let before_n = hf.data[i];
                let natural = before_n * hs;
                let mut target = natural;
                let mut mask_val = 0.0f32;
                if d <= half {
                    let t = d / half;
                    let surf = prof + road.crown * (1.0 - t * t);
                    target = surf;
                    mask_val = 1.0;
                } else if d <= half + shoulder && shoulder > 0.0 {
                    let t = ((d - half) / shoulder).clamp(0.0, 1.0);
                    let st = t * t * (3.0 - 2.0 * t);
                    target = prof + (natural - prof) * st;
                    mask_val = 1.0 - st;
                } else {
                    let xx = (d - half - shoulder).max(0.0);
                    if natural > prof {
                        let allowed = prof + road.max_cut_slope * xx;
                        if natural > allowed {
                            if matches!(road.mode, CutFillMode::Cut | CutFillMode::Both) {
                                target = allowed;
                            }
                        } else {
                            continue;
                        }
                    } else if natural < prof {
                        let allowed = prof - road.max_fill_slope * xx;
                        if natural < allowed {
                            if matches!(road.mode, CutFillMode::Fill | CutFillMode::Both) {
                                target = allowed;
                            }
                        } else {
                            continue;
                        }
                    } else {
                        continue;
                    }
                }
                let target = match road.mode {
                    CutFillMode::Cut => target.min(natural),
                    CutFillMode::Fill => target.max(natural),
                    CutFillMode::Both => target,
                };
                let mut target_n = (target / hs).clamp(0.0, 1.0);
                match road.mode {
                    CutFillMode::Cut => target_n = target_n.min(before_n),
                    CutFillMode::Fill => target_n = target_n.max(before_n),
                    CutFillMode::Both => {}
                }
                if let Some(p) = protect {
                    let keep = (1.0 - p[i].clamp(0.0, 1.0)).clamp(0.0, 1.0);
                    if keep <= 0.0 {
                        continue;
                    }
                    target_n = before_n + (target_n - before_n) * keep;
                    mask_val *= keep;
                }
                let delta_m = (target_n - before_n) * hs;
                if delta_m > 1e-5 {
                    fill_cells += 1;
                    if delta_m > max_fill {
                        max_fill = delta_m;
                    }
                } else if delta_m < -1e-5 {
                    cut_cells += 1;
                    if -delta_m > max_cut {
                        max_cut = -delta_m;
                    }
                } else {
                    if let Some(m) = mask.as_mut() {
                        if mask_val > m[i] {
                            m[i] = mask_val;
                        }
                    }
                    continue;
                }
                hf.data[i] = target_n;
                changed += 1;
                if let Some(m) = mask.as_mut() {
                    if mask_val > m[i] {
                        m[i] = mask_val;
                    }
                }
            }
        }
        reports.push(RoadReport {
            name: road.name.clone(),
            changed_cells: changed,
            cut_cells,
            fill_cells,
            max_cut_m: max_cut,
            max_fill_m: max_fill,
        });
    }

    let mask = mask.map(|data| MaskLayer {
        name: mask_label.expect("mask label present"),
        data,
    });
    Ok(RoadCarveResult { reports, mask })
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge1 <= edge0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn validate_protect_arg(protect: Option<&[f32]>, cells: usize, label: &str) -> Result<()> {
    if let Some(p) = protect {
        if p.len() != cells {
            return Err(TerraneError::Invalid(format!(
                "{label} protect mask has {} values, expected {cells}",
                p.len()
            )));
        }
        if let Some((i, v)) = p.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(TerraneError::Invalid(format!(
                "{label} protect mask value at index {i} is not finite ({v})"
            )));
        }
    }
    Ok(())
}

/// Value of an optional per-point profile at normalized path position `t`.
/// Empty profile returns `default`; a one-point profile is constant.
pub(crate) fn profile_value(profile: &[f32], default: f32, t: f32) -> f32 {
    if profile.is_empty() {
        return default;
    }
    if profile.len() == 1 {
        return profile[0];
    }
    let t = t.clamp(0.0, 1.0) * (profile.len() - 1) as f32;
    let lo = (t.floor() as usize).min(profile.len() - 1);
    let hi = (lo + 1).min(profile.len() - 1);
    let f = t - lo as f32;
    profile[lo] + (profile[hi] - profile[lo]) * f
}

/// Parse an imported river path from text.
///
/// Accepts a JSON array of `[x, y]` pairs (or an object with a `points`
/// array), GeoJSON `LineString` coordinates, or one `x,y` pair per line in
/// CSV text (blank lines and lines starting with `#` are skipped). Coordinates
/// stay normalized `0..=1`.
pub fn parse_river_path(text: &str) -> Result<Vec<[f32; 2]>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(TerraneError::Invalid(
            "river path file is empty".to_string(),
        ));
    }
    let mut points: Vec<[f32; 2]> = Vec::new();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let value: serde_json::Value = serde_json::from_str(trimmed)
            .map_err(|e| TerraneError::Invalid(format!("invalid river path JSON: {e}")))?;
        let coords: &Vec<serde_json::Value> = if let Some(arr) = value.as_array() {
            arr
        } else if let Some(arr) = value.get("points").and_then(|p| p.as_array()) {
            arr
        } else if let Some(arr) = value.get("coordinates").and_then(|c| c.as_array()) {
            arr
        } else if let Some(arr) = value
            .get("geometry")
            .and_then(|g| g.get("coordinates"))
            .and_then(|c| c.as_array())
        {
            arr
        } else {
            return Err(TerraneError::Invalid(
                "river path JSON must be an array of [x, y] pairs or a GeoJSON LineString"
                    .to_string(),
            ));
        };
        for (i, item) in coords.iter().enumerate() {
            let pair = item.as_array().ok_or_else(|| {
                TerraneError::Invalid(format!("river path point {i} is not a [x, y] pair"))
            })?;
            if pair.len() < 2 {
                return Err(TerraneError::Invalid(format!(
                    "river path point {i} needs at least two numbers"
                )));
            }
            let x = pair[0].as_f64().ok_or_else(|| {
                TerraneError::Invalid(format!("river path point {i} x is not a number"))
            })?;
            let y = pair[1].as_f64().ok_or_else(|| {
                TerraneError::Invalid(format!("river path point {i} y is not a number"))
            })?;
            points.push([x as f32, y as f32]);
        }
    } else {
        for (lineno, line) in trimmed.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.split([',', ';', ' ', '\t']).filter(|p| !p.is_empty());
            let x = parts.next().ok_or_else(|| {
                TerraneError::Invalid(format!("river path line {} is empty", lineno + 1))
            })?;
            let y = parts.next().ok_or_else(|| {
                TerraneError::Invalid(format!("river path line {} needs x,y", lineno + 1))
            })?;
            let x: f32 = x.parse().map_err(|_| {
                TerraneError::Invalid(format!("river path line {} x is not a number", lineno + 1))
            })?;
            let y: f32 = y.parse().map_err(|_| {
                TerraneError::Invalid(format!("river path line {} y is not a number", lineno + 1))
            })?;
            points.push([x, y]);
        }
    }
    validate_points(&points, "river")?;
    Ok(points)
}
