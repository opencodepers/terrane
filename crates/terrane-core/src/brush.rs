//! Deterministic brush edits on a heightfield.
//!
//! A brush stroke is one dab: a tool, a center in normalized terrain
//! coordinates, a radius as a fraction of the tile, and a strength in `0..=1`.
//! The same stroke always produces the same result on the same grid and input,
//! and the editor applies one undoable edit per drag.

use crate::heightfield::Heightfield;
use crate::{Result, TerraneError};
use serde::{Deserialize, Serialize};

/// Brush tool applied to the heightfield.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrushTool {
    /// Raise heights inside the brush.
    Raise,
    /// Lower heights inside the brush.
    Lower,
    /// Smooth heights toward a neighbourhood average.
    Smooth,
    /// Flatten heights toward a target value or the mean under the brush.
    Flatten,
    /// Local erosion simulation: move material down slopes inside the brush
    /// and record it in the erosion and deposition maps.
    Erode,
}

impl BrushTool {
    /// Lowercase tool name used in CLI, MCP and files.
    pub fn name(self) -> &'static str {
        match self {
            BrushTool::Raise => "raise",
            BrushTool::Lower => "lower",
            BrushTool::Smooth => "smooth",
            BrushTool::Flatten => "flatten",
            BrushTool::Erode => "erode",
        }
    }

    /// Parse a tool name.
    pub fn parse(name: &str) -> Result<Self> {
        match name.to_ascii_lowercase().as_str() {
            "raise" => Ok(BrushTool::Raise),
            "lower" => Ok(BrushTool::Lower),
            "smooth" => Ok(BrushTool::Smooth),
            "flatten" => Ok(BrushTool::Flatten),
            "erode" | "erosion" | "simulate" | "simulation" => Ok(BrushTool::Erode),
            other => Err(TerraneError::Invalid(format!(
                "unknown brush tool '{other}' (choose raise, lower, smooth, flatten, erode)"
            ))),
        }
    }
}

/// One brush dab in normalized terrain coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrushStroke {
    /// Tool to apply.
    pub tool: BrushTool,
    /// Center column in normalized coordinates (`0` is the west edge, `1` east).
    pub x: f32,
    /// Center row in normalized coordinates (`0` is the north edge, `1` south).
    pub y: f32,
    /// Radius as a fraction of the terrain tile across (greater than 0, up to 1).
    pub radius: f32,
    /// Strength from 0 (no change) to 1 (full effect).
    pub strength: f32,
    /// Target height for `flatten` in normalized units; `None` uses the mean
    /// height under the brush.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<f32>,
}

impl Default for BrushStroke {
    fn default() -> Self {
        BrushStroke {
            tool: BrushTool::Raise,
            x: 0.5,
            y: 0.5,
            radius: 0.15,
            strength: 0.2,
            target: None,
        }
    }
}

impl BrushStroke {
    /// Validate coordinates, radius, strength and target.
    pub fn validate(&self) -> Result<()> {
        for (name, v) in [("x", self.x), ("y", self.y)] {
            if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                return Err(TerraneError::Invalid(format!(
                    "brush {name} must be between 0 and 1, got {v}"
                )));
            }
        }
        if !self.radius.is_finite() || self.radius <= 0.0 || self.radius > 1.0 {
            return Err(TerraneError::Invalid(format!(
                "brush radius must be greater than 0 and at most 1, got {}",
                self.radius
            )));
        }
        if !self.strength.is_finite() || !(0.0..=1.0).contains(&self.strength) {
            return Err(TerraneError::Invalid(format!(
                "brush strength must be between 0 and 1, got {}",
                self.strength
            )));
        }
        if let Some(t) = self.target {
            if !t.is_finite() || !(0.0..=1.0).contains(&t) {
                return Err(TerraneError::Invalid(format!(
                    "brush target must be between 0 and 1, got {t}"
                )));
            }
        }
        Ok(())
    }
}

/// Summary of one applied brush dab.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrushReport {
    /// Tool that was applied.
    pub tool: String,
    /// Cells inside the brush falloff.
    pub affected_cells: usize,
    /// Cells whose height changed.
    pub changed_cells: usize,
    /// Largest absolute height change in normalized units.
    pub max_delta: f32,
    /// Mean height change in normalized units (signed).
    pub mean_delta: f32,
}

fn smoothstep01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Deterministic local erosion simulation for the `erode` brush.
///
/// Six passes move material from each footprint cell to its lowest 4-neighbour
/// inside the footprint, scaled by the brush falloff and strength. The removed
/// amount is added to `maps.erosion`, the received amount to
/// `maps.deposition`; both maps are created when missing and never cleared, so
/// repeated dabs accumulate. Only cells inside the brush footprint change.
fn apply_erode_brush(hf: &mut Heightfield, weights: &[(usize, usize, f32)]) -> Result<BrushReport> {
    let w = hf.width;
    let cells = hf.cells();
    if weights.is_empty() {
        return Ok(BrushReport {
            tool: BrushTool::Erode.name().to_string(),
            affected_cells: 0,
            changed_cells: 0,
            max_delta: 0.0,
            mean_delta: 0.0,
        });
    }
    // Footprint-local storage: cell index -> position in `heights`.
    let mut pos = std::collections::HashMap::with_capacity(weights.len() * 2);
    let mut heights: Vec<f32> = Vec::with_capacity(weights.len());
    for (i, &(x, y, _)) in weights.iter().enumerate() {
        pos.insert(y * w + x, i);
        heights.push(hf.data[y * w + x]);
    }
    let before = heights.clone();
    let mut eroded = vec![0.0f32; weights.len()];
    let mut deposited = vec![0.0f32; weights.len()];
    const PASSES: usize = 6;
    for _ in 0..PASSES {
        let pass = heights.clone();
        let mut next = pass.clone();
        for (i, &(x, y, weight)) in weights.iter().enumerate() {
            let here = pass[i];
            let mut lowest: Option<(usize, f32)> = None;
            for (dx, dy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                if nx < 0 || ny < 0 || nx >= w as isize || ny >= hf.height as isize {
                    continue;
                }
                let nidx = ny as usize * w + nx as usize;
                let Some(&j) = pos.get(&nidx) else { continue };
                let hv = pass[j];
                if hv < here && lowest.map(|(_, lh)| hv < lh).unwrap_or(true) {
                    lowest = Some((j, hv));
                }
            }
            let Some((j, lower)) = lowest else { continue };
            let diff = here - lower;
            if diff <= 0.0 {
                continue;
            }
            let want = diff * weight * 0.2;
            let new_here = (here - want).max(0.0);
            let moved = here - new_here;
            let target = (pass[j] + moved).min(1.0);
            let received = (target - pass[j]).max(0.0);
            // Weighted damping keeps the pass update smooth; both cells move
            // toward each other without overshooting.
            next[i] -= moved;
            next[j] += received;
            eroded[i] += moved;
            deposited[j] += received;
        }
        heights = next.into_iter().map(|v| v.clamp(0.0, 1.0)).collect();
    }
    let mut changed = 0usize;
    let mut max_delta = 0.0f32;
    let mut delta_sum = 0.0f64;
    for (i, &(x, y, _)) in weights.iter().enumerate() {
        let idx = y * w + x;
        let b = before[i];
        let a = heights[i];
        if a != b {
            changed += 1;
            let delta = a - b;
            delta_sum += delta as f64;
            if delta.abs() > max_delta {
                max_delta = delta.abs();
            }
        }
        hf.data[idx] = a;
    }
    // Create every map plane when missing so the saved project keeps the
    // erosion and deposition layers: the .terrane encoder only writes maps
    // when all four planes are present.
    if hf.maps.erosion.len() != cells {
        hf.maps.erosion = vec![0.0; cells];
    }
    if hf.maps.deposition.len() != cells {
        hf.maps.deposition = vec![0.0; cells];
    }
    if hf.maps.flow.len() != cells {
        hf.maps.flow = vec![0.0; cells];
    }
    if hf.maps.wetness.len() != cells {
        hf.maps.wetness = vec![0.0; cells];
    }
    for (i, &(x, y, _)) in weights.iter().enumerate() {
        let idx = y * w + x;
        hf.maps.erosion[idx] += eroded[i];
        hf.maps.deposition[idx] += deposited[i];
    }
    hf.validate()?;
    Ok(BrushReport {
        tool: BrushTool::Erode.name().to_string(),
        affected_cells: weights.len(),
        changed_cells: changed,
        max_delta,
        mean_delta: if weights.is_empty() {
            0.0
        } else {
            (delta_sum / changed.max(1) as f64) as f32
        },
    })
}

/// Apply one brush dab to a heightfield in place.
///
/// The falloff is `smoothstep(1 - d / radius)` in normalized coordinates. Raise
/// and lower change heights by at most `strength * 0.25` at the center. Smooth
/// interpolates toward a 3x3 neighbourhood average, and flatten interpolates
/// toward the mean under the brush (or `target`). All tools clamp to `[0, 1]`.
pub fn apply_brush(hf: &mut Heightfield, stroke: &BrushStroke) -> Result<BrushReport> {
    stroke.validate()?;
    hf.validate()?;
    let w = hf.width;
    let h = hf.height;
    let sx = w as f32 - 1.0;
    let sy = h as f32 - 1.0;
    let cx = stroke.x * sx;
    let cy = stroke.y * sy;
    let rx = stroke.radius * sx;
    let ry = stroke.radius * sy;
    let reach_x = rx.ceil() as usize + 1;
    let reach_y = ry.ceil() as usize + 1;
    let x0 = cx.floor() as isize - reach_x as isize;
    let x1 = cx.ceil() as isize + reach_x as isize;
    let y0 = cy.floor() as isize - reach_y as isize;
    let y1 = cy.ceil() as isize + reach_y as isize;
    let x0 = x0.max(0) as usize;
    let y0 = y0.max(0) as usize;
    let x1 = (x1.min(w as isize - 1)).max(0) as usize;
    let y1 = (y1.min(h as isize - 1)).max(0) as usize;

    let mut weights: Vec<(usize, usize, f32)> = Vec::new();
    let mut weight_sum = 0.0f64;
    let mut height_sum = 0.0f64;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = if sx > 0.0 { (x as f32 - cx) / rx } else { 0.0 };
            let dy = if sy > 0.0 { (y as f32 - cy) / ry } else { 0.0 };
            let d = (dx * dx + dy * dy).sqrt();
            if d < 1.0 {
                let falloff = smoothstep01(1.0 - d);
                let weight = falloff * stroke.strength;
                if weight > 0.0 {
                    weights.push((x, y, weight));
                    weight_sum += weight as f64;
                    height_sum += hf.data[y * w + x] as f64 * weight as f64;
                }
            }
        }
    }
    let mean_under = if weight_sum > 0.0 {
        (height_sum / weight_sum) as f32
    } else {
        0.0
    };
    if stroke.tool == BrushTool::Erode {
        return apply_erode_brush(hf, &weights);
    }
    let snapshot = match stroke.tool {
        BrushTool::Smooth => hf.data.clone(),
        _ => Vec::new(),
    };

    let target = match stroke.tool {
        BrushTool::Flatten => Some(stroke.target.unwrap_or(mean_under)),
        _ => None,
    };

    let mut changed = 0usize;
    let mut max_delta = 0.0f32;
    let mut delta_sum = 0.0f64;
    for &(x, y, weight) in &weights {
        let idx = y * w + x;
        let before = hf.data[idx];
        let new = match stroke.tool {
            BrushTool::Raise => before + weight * 0.25,
            BrushTool::Lower => before - weight * 0.25,
            BrushTool::Smooth => {
                let mut sum = 0.0f32;
                let mut count = 0.0f32;
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        let nx = (x as isize + dx).clamp(0, w as isize - 1) as usize;
                        let ny = (y as isize + dy).clamp(0, h as isize - 1) as usize;
                        sum += snapshot[ny * w + nx];
                        count += 1.0;
                    }
                }
                let avg = sum / count;
                before + (avg - before) * weight
            }
            BrushTool::Flatten => {
                let t = target.unwrap_or(before);
                before + (t - before) * weight
            }
            BrushTool::Erode => unreachable!("erode is applied before the per-cell loop"),
        };
        let after = new.clamp(0.0, 1.0);
        if after != before {
            changed += 1;
            let delta = after - before;
            delta_sum += delta as f64;
            if delta.abs() > max_delta {
                max_delta = delta.abs();
            }
        }
        hf.data[idx] = after;
    }
    hf.validate()?;
    Ok(BrushReport {
        tool: stroke.tool.name().to_string(),
        affected_cells: weights.len(),
        changed_cells: changed,
        max_delta,
        mean_delta: if weights.is_empty() {
            0.0
        } else {
            (delta_sum / changed.max(1) as f64) as f32
        },
    })
}
