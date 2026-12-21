//! Dense float32 heightfield, metadata and auxiliary erosion maps.

use crate::{Result, TerraneError, MAX_RESOLUTION, MIN_RESOLUTION};
use serde::{Deserialize, Serialize};

/// Metadata stored with every heightfield.
///
/// Heights live in the grid as normalized values. A value of `1.0` maps to
/// `height_scale_m` metres. `sea_level_m` is measured in metres above zero.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    /// Human readable terrain name.
    pub name: String,
    /// Width and depth of the terrain in metres (square world).
    pub world_size_m: f32,
    /// Height in metres that a grid value of `1.0` represents.
    pub height_scale_m: f32,
    /// Sea level in metres. Grid values below it are under water.
    pub sea_level_m: f32,
    /// Base seed for procedural generators.
    pub seed: u64,
}

impl Default for Meta {
    fn default() -> Self {
        Meta {
            name: "Untitled".to_string(),
            world_size_m: 4096.0,
            height_scale_m: 800.0,
            sea_level_m: 0.0,
            seed: 1,
        }
    }
}

impl Meta {
    /// Validate metadata values.
    pub fn validate(&self) -> Result<()> {
        if !self.world_size_m.is_finite() || self.world_size_m <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "world_size_m must be a positive number, got {}",
                self.world_size_m
            )));
        }
        if !self.height_scale_m.is_finite() || self.height_scale_m <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "height_scale_m must be a positive number, got {}",
                self.height_scale_m
            )));
        }
        if !self.sea_level_m.is_finite() {
            return Err(TerraneError::Invalid(format!(
                "sea_level_m must be a finite number, got {}",
                self.sea_level_m
            )));
        }
        if self.name.is_empty() {
            return Err(TerraneError::Invalid("name must not be empty".to_string()));
        }
        Ok(())
    }

    /// Sea level as a normalized grid value.
    pub fn sea_level(&self) -> f32 {
        self.sea_level_m / self.height_scale_m
    }
}

/// Auxiliary maps produced by erosion. Empty vectors mean "not computed".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Maps {
    /// Eroded material per cell, in normalized height units (positive).
    pub erosion: Vec<f32>,
    /// Deposited material per cell, in normalized height units (positive).
    pub deposition: Vec<f32>,
    /// Accumulated water flow per cell.
    pub flow: Vec<f32>,
    /// Normalized wetness per cell (flow and deposition moisture, blurred).
    pub wetness: Vec<f32>,
    /// Sediment per cell: deposited material plus fine suspended load that
    /// settled with it. Derived deterministically from the other maps and
    /// re-derived on load when absent, so the project format is unchanged.
    pub sediment: Vec<f32>,
}

impl Maps {
    /// True when no map has been computed.
    pub fn is_empty(&self) -> bool {
        self.erosion.is_empty()
            && self.deposition.is_empty()
            && self.flow.is_empty()
            && self.wetness.is_empty()
            && self.sediment.is_empty()
    }

    /// Allocate zero-filled maps for a grid with `cells` cells.
    pub fn zeros(cells: usize) -> Self {
        Maps {
            erosion: vec![0.0; cells],
            deposition: vec![0.0; cells],
            flow: vec![0.0; cells],
            wetness: vec![0.0; cells],
            sediment: vec![0.0; cells],
        }
    }

    /// Return a copy with maps filled with zeros when absent. The sediment map
    /// is re-derived from the stored erosion, deposition and flow maps when it
    /// is not present.
    pub fn filled(&self, cells: usize) -> Self {
        let erosion = filled_or_zero(&self.erosion, cells);
        let deposition = filled_or_zero(&self.deposition, cells);
        let flow = filled_or_zero(&self.flow, cells);
        let wetness = filled_or_zero(&self.wetness, cells);
        let sediment = if self.sediment.len() == cells {
            self.sediment.clone()
        } else {
            sediment_map(&erosion, &deposition, &flow, cells)
        };
        Maps {
            erosion,
            deposition,
            flow,
            wetness,
            sediment,
        }
    }
}

/// Derive the sediment map from erosion, deposition and flow. Deposited
/// material is sediment, plus a fine suspended fraction (25% of eroded
/// material) that settles with it.
pub fn sediment_map(erosion: &[f32], deposition: &[f32], flow: &[f32], cells: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(cells);
    for i in 0..cells {
        let e = erosion.get(i).copied().unwrap_or(0.0).max(0.0);
        let d = deposition.get(i).copied().unwrap_or(0.0).max(0.0);
        let f = flow.get(i).copied().unwrap_or(0.0).max(0.0);
        let fine = 0.25 * e * (f / (f + 1.0));
        out.push(d + fine);
    }
    out
}

fn filled_or_zero(v: &[f32], cells: usize) -> Vec<f32> {
    if v.len() == cells {
        v.to_vec()
    } else {
        vec![0.0; cells]
    }
}

/// Statistics for one heightfield.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Stats {
    /// Grid width in samples.
    pub width: usize,
    /// Grid height in samples.
    pub height: usize,
    /// Lowest normalized height.
    pub min: f32,
    /// Highest normalized height.
    pub max: f32,
    /// Mean normalized height.
    pub mean: f32,
    /// Metadata.
    pub meta: Meta,
    /// True when erosion, deposition, flow and wetness maps are present.
    pub has_erosion_maps: bool,
}

/// A dense grid of normalized float32 heights with metadata and optional maps.
#[derive(Clone, Debug, PartialEq)]
pub struct Heightfield {
    /// Grid width in samples.
    pub width: usize,
    /// Grid height in samples.
    pub height: usize,
    /// Row-major heights, length `width * height`.
    pub data: Vec<f32>,
    /// Auxiliary erosion maps.
    pub maps: Maps,
    /// Terrain metadata.
    pub meta: Meta,
}

impl Heightfield {
    /// Check that a grid dimension is supported.
    pub fn validate_size(width: usize, height: usize) -> Result<()> {
        if width < MIN_RESOLUTION || height < MIN_RESOLUTION {
            return Err(TerraneError::Invalid(format!(
                "resolution {width}x{height} is too small (minimum {MIN_RESOLUTION})"
            )));
        }
        if width > MAX_RESOLUTION || height > MAX_RESOLUTION {
            return Err(TerraneError::Invalid(format!(
                "resolution {width}x{height} is too large (maximum {MAX_RESOLUTION})"
            )));
        }
        Ok(())
    }

    /// Create a flat heightfield filled with `fill`.
    pub fn new(width: usize, height: usize, fill: f32, meta: Meta) -> Result<Self> {
        Self::validate_size(width, height)?;
        meta.validate()?;
        if !fill.is_finite() {
            return Err(TerraneError::Invalid(
                "fill height must be finite".to_string(),
            ));
        }
        Ok(Heightfield {
            width,
            height,
            data: vec![fill; width * height],
            maps: Maps::default(),
            meta,
        })
    }

    /// Build a heightfield from raw data, validating size and values.
    pub fn from_data(width: usize, height: usize, data: Vec<f32>, meta: Meta) -> Result<Self> {
        Self::validate_size(width, height)?;
        meta.validate()?;
        let expected = width
            .checked_mul(height)
            .ok_or_else(|| TerraneError::Invalid("grid size overflow".to_string()))?;
        if data.len() != expected {
            return Err(TerraneError::Invalid(format!(
                "data has {} values, expected {expected} for {width}x{height}",
                data.len()
            )));
        }
        if let Some((i, v)) = data.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(TerraneError::Invalid(format!(
                "height at index {i} is not finite ({v})"
            )));
        }
        Ok(Heightfield {
            width,
            height,
            data,
            maps: Maps::default(),
            meta,
        })
    }

    /// Number of cells in the grid.
    pub fn cells(&self) -> usize {
        self.width * self.height
    }

    /// Verify internal consistency of the heightfield.
    pub fn validate(&self) -> Result<()> {
        Self::validate_size(self.width, self.height)?;
        self.meta.validate()?;
        let cells = self.cells();
        if self.data.len() != cells {
            return Err(TerraneError::Invalid(format!(
                "height data has {} values, expected {cells}",
                self.data.len()
            )));
        }
        if self.data.iter().any(|v| !v.is_finite()) {
            return Err(TerraneError::Invalid(
                "height data contains non-finite values".to_string(),
            ));
        }
        for (name, map) in [
            ("erosion", &self.maps.erosion),
            ("deposition", &self.maps.deposition),
            ("flow", &self.maps.flow),
            ("wetness", &self.maps.wetness),
        ] {
            if !map.is_empty() && map.len() != cells {
                return Err(TerraneError::Invalid(format!(
                    "map '{name}' has {} values, expected {cells}",
                    map.len()
                )));
            }
            if map.iter().any(|v| !v.is_finite()) {
                return Err(TerraneError::Invalid(format!(
                    "map '{name}' contains non-finite values"
                )));
            }
        }
        Ok(())
    }

    /// Index of the cell at column `x`, row `y`.
    #[inline]
    pub fn idx(&self, x: usize, y: usize) -> usize {
        y * self.width + x
    }

    /// Height at column `x`, row `y` (clamped coordinates).
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> f32 {
        let x = x.min(self.width - 1);
        let y = y.min(self.height - 1);
        self.data[y * self.width + x]
    }

    /// Height in metres at column `x`, row `y`.
    #[inline]
    pub fn height_m(&self, x: usize, y: usize) -> f32 {
        self.get(x, y) * self.meta.height_scale_m
    }

    /// Minimum, maximum and mean height.
    pub fn min_max(&self) -> (f32, f32) {
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        for &v in &self.data {
            if v < min {
                min = v;
            }
            if v > max {
                max = v;
            }
        }
        if self.data.is_empty() {
            (0.0, 0.0)
        } else {
            (min, max)
        }
    }

    /// Statistics summary.
    pub fn stats(&self) -> Stats {
        let (min, max) = self.min_max();
        let mean = if self.data.is_empty() {
            0.0
        } else {
            self.data.iter().map(|&v| v as f64).sum::<f64>() as f32 / self.data.len() as f32
        };
        Stats {
            width: self.width,
            height: self.height,
            min,
            max,
            mean,
            meta: self.meta.clone(),
            has_erosion_maps: !self.maps.is_empty(),
        }
    }

    /// Clamp every height into `[0, 1]`.
    pub fn clamp01(&mut self) {
        for v in &mut self.data {
            *v = v.clamp(0.0, 1.0);
        }
    }

    /// Scale and shift heights so the current range maps to `[0, 1]`.
    pub fn normalize(&mut self) {
        let (min, max) = self.min_max();
        let range = max - min;
        if range > 1e-12 {
            for v in &mut self.data {
                *v = (*v - min) / range;
            }
        } else {
            for v in &mut self.data {
                *v = 0.5;
            }
        }
    }
}
