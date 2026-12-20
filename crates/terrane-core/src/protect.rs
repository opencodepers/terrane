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
        let half = river.width * 0.5;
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
