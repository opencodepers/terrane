//! Erosion protection masks for carved rivers and roads.
//!
//! The protection mask marks the carved corridor of every enabled river and
//! road as 1 and fades to 0 over a feather distance outside it. Multiply an
//! erosion mask by `1 - protect` to keep the carved geometry intact while the
//! surrounding terrain erodes.
//!
//! River corridors cover the channel width plus the bank falloff. Road
//! corridors cover the road surface plus the shoulder. `margin_m` widens both
//! corridors; `feather_m` is the distance over which protection fades out.

use crate::carve::{
    nearest_on_path, resample_path, validate_rivers, validate_roads, RiverSpec, RoadSpec,
};
use crate::heightfield::Heightfield;
use crate::mask::MaskLayer;
use crate::{Result, TerraneError};
use serde::{Deserialize, Serialize};

/// Default extra corridor width in metres.
pub const DEFAULT_PROTECT_MARGIN_M: f32 = 0.0;
/// Default fade distance outside the corridor in metres.
pub const DEFAULT_PROTECT_FEATHER_M: f32 = 12.0;

/// Validate protection mask parameters.
pub fn validate_protect(margin_m: f32, feather_m: f32) -> Result<()> {
    if !margin_m.is_finite() || !(0.0..=20000.0).contains(&margin_m) {
        return Err(TerraneError::Invalid(format!(
            "protect margin_m must be between 0 and 20000, got {margin_m}"
        )));
    }
    if !feather_m.is_finite() || !(0.0..=20000.0).contains(&feather_m) {
        return Err(TerraneError::Invalid(format!(
            "protect feather_m must be between 0 and 20000, got {feather_m}"
        )));
    }
    Ok(())
}

/// A flat pad: a circular area flattened to a target height and protected from
/// erosion and later carving.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PadSpec {
    /// Unique pad name.
    pub name: String,
    /// Centre in normalized tile coordinates (`0..=1`).
    pub center: [f32; 2],
    /// Flat radius in metres.
    pub radius_m: f32,
    /// Blend distance outside the flat radius in metres (default 10).
    #[serde(default = "default_pad_falloff")]
    pub falloff_m: f32,
    /// Target height in metres. `None` flattens to the terrain height at the
    /// pad centre.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_m: Option<f32>,
}

fn default_pad_falloff() -> f32 {
    10.0
}

impl PadSpec {
    /// Create a flat pad with a blend falloff.
    pub fn new(name: impl Into<String>, center: [f32; 2], radius_m: f32, falloff_m: f32) -> Self {
        PadSpec {
            name: name.into(),
            center,
            radius_m,
            falloff_m,
            height_m: None,
        }
    }

    /// Set an absolute target height in metres.
    pub fn with_height(mut self, height_m: Option<f32>) -> Self {
        self.height_m = height_m;
        self
    }

    /// Validate fields.
    pub fn validate(&self) -> Result<()> {
        if self.name.is_empty() || self.name.contains(':') {
            return Err(TerraneError::Invalid(format!(
                "pad name '{}' must be non-empty and must not contain ':'",
                self.name
            )));
        }
        if !self.center[0].is_finite()
            || !self.center[1].is_finite()
            || !(0.0..=1.0).contains(&self.center[0])
            || !(0.0..=1.0).contains(&self.center[1])
        {
            return Err(TerraneError::Invalid(format!(
                "pad '{}' centre ({}, {}) must be inside the 0..=1 tile",
                self.name, self.center[0], self.center[1]
            )));
        }
        if !self.radius_m.is_finite() || self.radius_m <= 0.0 || self.radius_m > 20000.0 {
            return Err(TerraneError::Invalid(format!(
                "pad '{}' radius_m must be between 0 and 20000, got {}",
                self.name, self.radius_m
            )));
        }
        if !self.falloff_m.is_finite() || !(0.0..=20000.0).contains(&self.falloff_m) {
            return Err(TerraneError::Invalid(format!(
                "pad '{}' falloff_m must be between 0 and 20000, got {}",
                self.name, self.falloff_m
            )));
        }
        if let Some(h) = self.height_m {
            if !h.is_finite() {
                return Err(TerraneError::Invalid(format!(
                    "pad '{}' height_m must be finite",
                    self.name
                )));
            }
        }
        Ok(())
    }
}

/// Validate unique pad names and fields.
pub fn validate_pads(pads: &[PadSpec]) -> Result<()> {
    let mut seen = std::collections::HashSet::new();
    for pad in pads {
        pad.validate()?;
        if !seen.insert(pad.name.as_str()) {
            return Err(TerraneError::Invalid(format!(
                "duplicate pad name '{}'",
                pad.name
            )));
        }
    }
    Ok(())
}

/// Flatten every pad into the heightfield. Inside `radius_m` the terrain
/// becomes the pad target height; over `falloff_m` it blends back to the
/// original terrain. Returns the number of cells changed.
pub fn flatten_pads(hf: &mut Heightfield, pads: &[PadSpec]) -> Result<usize> {
    hf.validate()?;
    validate_pads(pads)?;
    let w = hf.width;
    let h = hf.height;
    let world = hf.meta.world_size_m.max(1.0);
    let hs = hf.meta.height_scale_m.max(1e-6);
    let cell_x = world / (w - 1).max(1) as f32;
    let cell_y = world / (h - 1).max(1) as f32;
    let mut changed = 0usize;
    for pad in pads {
        let centre_h = crate::carve::sample_height(hf, pad.center[0], pad.center[1]);
        let target = match pad.height_m {
            Some(m) => (m / hs).clamp(0.0, 1.0),
            None => centre_h,
        };
        let reach = pad.radius_m + pad.falloff_m;
        let cx = pad.center[0] * world;
        let cy = pad.center[1] * world;
        let ix0 = (((cx - reach) / cell_x).floor().max(0.0) as usize).min(w - 1);
        let ix1 = (((cx + reach) / cell_x).ceil().max(0.0) as usize).min(w - 1);
        let iy0 = (((cy - reach) / cell_y).floor().max(0.0) as usize).min(h - 1);
        let iy1 = (((cy + reach) / cell_y).ceil().max(0.0) as usize).min(h - 1);
        for y in iy0..=iy1 {
            for x in ix0..=ix1 {
                let dx = x as f32 * cell_x - cx;
                let dy = y as f32 * cell_y - cy;
                let d = (dx * dx + dy * dy).sqrt();
                if d >= reach {
                    continue;
                }
                let cov = if d <= pad.radius_m {
                    1.0
                } else {
                    1.0 - smoothstep(pad.radius_m, reach, d)
                };
                let i = y * w + x;
                let before = hf.data[i];
                let after = before + (target - before) * cov;
                if after != before {
                    hf.data[i] = after;
                    changed += 1;
                }
            }
        }
    }
    Ok(changed)
}

/// Build a full protection mask: river/road corridors, flat pads and an
/// optional painted mask, combined with the maximum operation.
#[allow(clippy::too_many_arguments)]
pub fn protect_mask_full(
    width: usize,
    height: usize,
    world_size_m: f32,
    rivers: &[RiverSpec],
    roads: &[RoadSpec],
    pads: &[PadSpec],
    painted: Option<&[f32]>,
    margin_m: f32,
    feather_m: f32,
) -> Result<Vec<f32>> {
    validate_protect(margin_m, feather_m)?;
    validate_pads(pads)?;
    let mut mask = protect_mask_grid(
        width,
        height,
        world_size_m,
        rivers,
        roads,
        margin_m,
        feather_m,
    )?;
    let world = world_size_m.max(1.0);
    let cell_x = world / (width - 1).max(1) as f32;
    let cell_y = world / (height - 1).max(1) as f32;
    for pad in pads {
        let core = pad.radius_m + margin_m;
        let reach = core + pad.falloff_m + feather_m;
        let cx = pad.center[0] * world;
        let cy = pad.center[1] * world;
        let ix0 = (((cx - reach) / cell_x).floor().max(0.0) as usize).min(width - 1);
        let ix1 = (((cx + reach) / cell_x).ceil().max(0.0) as usize).min(width - 1);
        let iy0 = (((cy - reach) / cell_y).floor().max(0.0) as usize).min(height - 1);
        let iy1 = (((cy + reach) / cell_y).ceil().max(0.0) as usize).min(height - 1);
        for y in iy0..=iy1 {
            for x in ix0..=ix1 {
                let dx = x as f32 * cell_x - cx;
                let dy = y as f32 * cell_y - cy;
                let d = (dx * dx + dy * dy).sqrt();
                if d >= reach {
                    continue;
                }
                let v = if d <= core {
                    1.0
                } else {
                    1.0 - smoothstep(core, reach, d)
                };
                let i = y * width + x;
                if v > mask[i] {
                    mask[i] = v;
                }
            }
        }
    }
    if let Some(p) = painted {
        if p.len() != width * height {
            return Err(TerraneError::Invalid(format!(
                "painted protect mask has {} values, expected {}",
                p.len(),
                width * height
            )));
        }
        for (i, &v) in p.iter().enumerate() {
            if !v.is_finite() {
                return Err(TerraneError::Invalid(format!(
                    "painted protect mask value at index {i} is not finite"
                )));
            }
            if v > mask[i] {
                mask[i] = v.clamp(0.0, 1.0);
            }
        }
    }
    Ok(mask)
}

/// Painted protection mask from a project: the stored mask layer named
/// `protect`, when present.
pub fn painted_protect_mask(masks: &[MaskLayer]) -> Option<&[f32]> {
    masks
        .iter()
        .find(|m| m.name == "protect")
        .map(|m| m.data.as_slice())
}

/// Protection mask for erosion: roads, rivers, flat pads and the painted
/// `protect` mask.
pub fn project_protect_mask(
    hf: &Heightfield,
    rivers: &[RiverSpec],
    roads: &[RoadSpec],
    pads: &[PadSpec],
    masks: &[MaskLayer],
    margin_m: f32,
    feather_m: f32,
) -> Result<Vec<f32>> {
    hf.validate()?;
    protect_mask_full(
        hf.width,
        hf.height,
        hf.meta.world_size_m,
        rivers,
        roads,
        pads,
        painted_protect_mask(masks),
        margin_m,
        feather_m,
    )
}

/// Protection mask for carving: flat pads, the painted `protect` mask and the
/// opposite carved features (roads when carving rivers, rivers when carving
/// roads). The feature being carved is not protected against itself.
#[allow(clippy::too_many_arguments)]
pub fn project_carve_protect_mask(
    hf: &Heightfield,
    rivers: &[RiverSpec],
    roads: &[RoadSpec],
    pads: &[PadSpec],
    masks: &[MaskLayer],
    carving_rivers: bool,
    margin_m: f32,
    feather_m: f32,
) -> Result<Vec<f32>> {
    hf.validate()?;
    let (r, d) = if carving_rivers {
        (&[][..], roads)
    } else {
        (rivers, &[][..])
    };
    protect_mask_full(
        hf.width,
        hf.height,
        hf.meta.world_size_m,
        r,
        d,
        pads,
        painted_protect_mask(masks),
        margin_m,
        feather_m,
    )
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge1 <= edge0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[allow(clippy::too_many_arguments)]
fn stamp_corridor(
    mask: &mut [f32],
    width: usize,
    height: usize,
    world: f32,
    samples: &[crate::carve::Sample],
    core: f32,
    feather: f32,
) {
    let reach = core + feather;
    if reach <= 0.0 || samples.is_empty() {
        return;
    }
    let cell_x = world / (width - 1).max(1) as f32;
    let cell_y = world / (height - 1).max(1) as f32;
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for s in samples {
        min_x = min_x.min(s.x);
        max_x = max_x.max(s.x);
        min_y = min_y.min(s.y);
        max_y = max_y.max(s.y);
    }
    let ix0 = (((min_x - reach) / cell_x).floor().max(0.0) as usize).min(width - 1);
    let ix1 = (((max_x + reach) / cell_x).ceil().max(0.0) as usize).min(width - 1);
    let iy0 = (((min_y - reach) / cell_y).floor().max(0.0) as usize).min(height - 1);
    let iy1 = (((max_y + reach) / cell_y).ceil().max(0.0) as usize).min(height - 1);
    for y in iy0..=iy1 {
        let py = y as f32 * cell_y;
        for x in ix0..=ix1 {
            let px = x as f32 * cell_x;
            let (d, _) = nearest_on_path(samples, px, py);
            if d >= reach {
                continue;
            }
            let v = if d <= core {
                1.0
            } else {
                1.0 - smoothstep(core, reach, d)
            };
            let i = y * width + x;
            if v > mask[i] {
                mask[i] = v;
            }
        }
    }
}

/// Build a protection mask on an explicit grid.
///
/// Values are 1 inside every enabled river channel and road surface (plus
/// their banks, shoulders, `margin_m` and `feather_m`) and fade to 0 outside.
/// A project with no enabled rivers or roads gives an all-zero mask.
#[allow(clippy::too_many_arguments)]
pub fn protect_mask_grid(
    width: usize,
    height: usize,
    world_size_m: f32,
    rivers: &[RiverSpec],
    roads: &[RoadSpec],
    margin_m: f32,
    feather_m: f32,
) -> Result<Vec<f32>> {
    validate_protect(margin_m, feather_m)?;
    validate_rivers(rivers)?;
    validate_roads(roads)?;
    if width == 0 || height == 0 {
        return Err(TerraneError::Invalid(
            "protect mask needs a non-empty grid".to_string(),
        ));
    }
    let world = world_size_m.max(1.0);
    let mut mask = vec![0.0f32; width * height];
    for river in rivers {
        if !river.enabled {
            continue;
        }
        let half = river.max_width() * 0.5;
        let core = half + river.bank_falloff + margin_m;
        let step = (half * 0.35).max(world / 1024.0).max(0.05);
        let samples = resample_path(
            &river.points,
            world,
            step,
            Some((river.meander, river.meander_frequency, river.meander_seed)),
        );
        stamp_corridor(&mut mask, width, height, world, &samples, core, feather_m);
    }
    for road in roads {
        if !road.enabled {
            continue;
        }
        let half = road.width * 0.5;
        let core = half + road.shoulder + margin_m;
        let step = (road.width * 0.25).max(world / 1024.0).max(0.05);
        let samples = resample_path(&road.points, world, step, None);
        stamp_corridor(&mut mask, width, height, world, &samples, core, feather_m);
    }
    Ok(mask)
}

/// Build a protection mask for a heightfield's stored rivers and roads.
pub fn protect_mask(
    hf: &Heightfield,
    rivers: &[RiverSpec],
    roads: &[RoadSpec],
    margin_m: f32,
    feather_m: f32,
) -> Result<Vec<f32>> {
    hf.validate()?;
    protect_mask_grid(
        hf.width,
        hf.height,
        hf.meta.world_size_m,
        rivers,
        roads,
        margin_m,
        feather_m,
    )
}

/// Build a named protection mask layer for a heightfield.
pub fn protect_layer(
    hf: &Heightfield,
    rivers: &[RiverSpec],
    roads: &[RoadSpec],
    name: &str,
    margin_m: f32,
    feather_m: f32,
) -> Result<MaskLayer> {
    if name.is_empty() || name.contains(':') {
        return Err(TerraneError::Invalid(format!(
            "protect mask name '{name}' must be non-empty and must not contain ':'"
        )));
    }
    let data = protect_mask(hf, rivers, roads, margin_m, feather_m)?;
    Ok(MaskLayer {
        name: name.to_string(),
        data,
    })
}

/// Multiply an optional erosion mask by `1 - protect`.
///
/// A cell protected with 1 is never eroded; a cell protected with 0 keeps the
/// base mask value. The returned mask is always present.
pub fn combine_with_mask(base: Option<&[f32]>, protect: &[f32]) -> Result<Vec<f32>> {
    if let Some(b) = base {
        if b.len() != protect.len() {
            return Err(TerraneError::Invalid(format!(
                "erosion mask has {} values, protect mask has {}",
                b.len(),
                protect.len()
            )));
        }
    }
    Ok(protect
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let keep = (1.0 - p.clamp(0.0, 1.0)).clamp(0.0, 1.0);
            match base {
                Some(b) => b[i].clamp(0.0, 1.0) * keep,
                None => keep,
            }
        })
        .collect())
}
