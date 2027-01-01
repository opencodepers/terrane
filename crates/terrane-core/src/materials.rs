//! Material layers: per-layer colour, roughness and texture settings, automatic
//! slope/height/curvature weights, and material-map baking.
//!
//! The splat map (`SplatMap`) owns the weight planes; every weight plane is a
//! payload channel `splat:<name>` in the project file. Material layers add the
//! shading metadata for those planes (colour, roughness, optional colour,
//! roughness and normal textures, mute flag and automatic weight rules). They
//! are stored in the additive top-level header field `materials`, so older
//! Terrane builds preserve them without understanding them.

use crate::color::{blend_channel, BlendMode, Texture, TextureKind, TextureRef};
use crate::heightfield::Heightfield;
use crate::maps::{normal_map, write_gray8, write_rgb8, write_rgba8};
use crate::mask::SplatMap;
use crate::noise::smoothstep;
use crate::{Project, Result, TerraneError};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn one() -> f32 {
    1.0
}
fn default_roughness() -> f32 {
    0.8
}
fn default_slope_max() -> f32 {
    60.0
}
fn default_curv_min() -> f32 {
    -1.0
}

/// One material layer: a splat weight plane plus its shading definition and
/// automatic-weight rules.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MaterialLayer {
    /// Unique layer name; matches a splat material and weight plane.
    pub name: String,
    /// Flat base colour (RGB, 0..=255) used when no colour texture is set.
    #[serde(default = "default_colour")]
    pub colour: [u8; 3],
    /// Base roughness in `0..=1` used when no roughness texture is set.
    #[serde(default = "default_roughness")]
    pub roughness: f32,
    /// Optional stored albedo texture name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour_texture: Option<String>,
    /// Optional stored roughness texture name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roughness_texture: Option<String>,
    /// Optional stored normal texture name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_texture: Option<String>,
    /// Muted layers get zero automatic weight and are skipped when baking.
    #[serde(default)]
    pub muted: bool,
    /// Automatic weight rule: minimum slope in degrees.
    #[serde(default)]
    pub slope_min_deg: f32,
    /// Automatic weight rule: maximum slope in degrees.
    #[serde(default = "default_slope_max")]
    pub slope_max_deg: f32,
    /// Automatic weight rule: minimum normalized height.
    #[serde(default)]
    pub height_min: f32,
    /// Automatic weight rule: maximum normalized height.
    #[serde(default = "one")]
    pub height_max: f32,
    /// Automatic weight rule: minimum normalized curvature (`-1..=1`).
    #[serde(default = "default_curv_min")]
    pub curvature_min: f32,
    /// Automatic weight rule: maximum normalized curvature (`-1..=1`).
    #[serde(default = "one")]
    pub curvature_max: f32,
    /// Texture repeats across the tile (default 1).
    #[serde(default = "one")]
    pub tiling: f32,
    /// How this layer combines with the layers below it when baking colour.
    #[serde(default = "default_blend")]
    pub blend: BlendMode,
}

fn default_blend() -> BlendMode {
    BlendMode::Normal
}

fn default_colour() -> [u8; 3] {
    [128, 128, 128]
}

/// Default colours for the first eight materials, matching earlier splat
/// preview colours.
const COLOURS: [[u8; 3]; 8] = [
    [116, 142, 88],
    [196, 176, 132],
    [124, 126, 130],
    [232, 236, 240],
    [150, 112, 78],
    [72, 112, 138],
    [88, 132, 112],
    [190, 160, 112],
];

impl MaterialLayer {
    /// Create a material layer with default shading for a name.
    pub fn new(name: impl Into<String>, index: usize) -> Self {
        let name = name.into();
        let mut layer = MaterialLayer {
            colour: COLOURS[index % COLOURS.len()],
            name,
            roughness: default_roughness(),
            colour_texture: None,
            roughness_texture: None,
            normal_texture: None,
            muted: false,
            slope_min_deg: 0.0,
            slope_max_deg: 90.0,
            height_min: 0.0,
            height_max: 1.0,
            curvature_min: -1.0,
            curvature_max: 1.0,
            tiling: 1.0,
            blend: BlendMode::Normal,
        };
        // Sensible automatic rules for the common layer names; other names get
        // a broad rule and stay editable.
        match layer.name.to_ascii_lowercase().as_str() {
            "grass" | "meadow" => {
                layer.slope_max_deg = 30.0;
                layer.height_max = 0.58;
            }
            "rock" | "cliff" | "stone" => {
                layer.slope_min_deg = 28.0;
                layer.height_min = 0.12;
            }
            "sand" | "beach" => {
                layer.slope_max_deg = 16.0;
                layer.height_max = 0.14;
            }
            "snow" | "ice" => {
                layer.slope_max_deg = 44.0;
                layer.height_min = 0.60;
            }
            "dirt" | "soil" => {
                layer.slope_min_deg = 4.0;
                layer.slope_max_deg = 34.0;
                layer.height_max = 0.70;
                layer.curvature_max = -0.02;
            }
            "forest" | "moss" => {
                layer.slope_max_deg = 36.0;
                layer.height_min = 0.12;
                layer.height_max = 0.75;
            }
            _ => {}
        }
        layer
    }

    /// Define the automatic weight rule for slope (degrees).
    pub fn with_slope(mut self, min: f32, max: f32) -> Self {
        self.slope_min_deg = min;
        self.slope_max_deg = max;
        self
    }

    /// Define the automatic weight rule for normalized height.
    pub fn with_height(mut self, min: f32, max: f32) -> Self {
        self.height_min = min;
        self.height_max = max;
        self
    }

    /// Define the automatic weight rule for normalized curvature.
    pub fn with_curvature(mut self, min: f32, max: f32) -> Self {
        self.curvature_min = min;
        self.curvature_max = max;
        self
    }

    /// Validate names, colour, roughness, textures and automatic rules against
    /// the stored textures.
    pub fn validate(&self, textures: &[Texture]) -> Result<()> {
        if self.name.is_empty() || self.name.contains(':') {
            return Err(TerraneError::Invalid(format!(
                "material name '{}' must be non-empty and must not contain ':'",
                self.name
            )));
        }
        if !self.roughness.is_finite() || !(0.0..=1.0).contains(&self.roughness) {
            return Err(TerraneError::Invalid(format!(
                "material '{}' roughness must be between 0 and 1, got {}",
                self.name, self.roughness
            )));
        }
        if !self.tiling.is_finite() || self.tiling <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "material '{}' tiling must be positive, got {}",
                self.name, self.tiling
            )));
        }
        for (label, v) in [
            ("slope_min_deg", self.slope_min_deg),
            ("slope_max_deg", self.slope_max_deg),
            ("height_min", self.height_min),
            ("height_max", self.height_max),
            ("curvature_min", self.curvature_min),
            ("curvature_max", self.curvature_max),
        ] {
            if !v.is_finite() {
                return Err(TerraneError::Invalid(format!(
                    "material '{}' {label} must be finite",
                    self.name
                )));
            }
        }
        if self.slope_min_deg < 0.0
            || self.slope_max_deg > 90.0
            || self.slope_min_deg >= self.slope_max_deg
        {
            return Err(TerraneError::Invalid(format!(
                "material '{}' slope rule must satisfy 0 <= min < max <= 90, got {}..{}",
                self.name, self.slope_min_deg, self.slope_max_deg
            )));
        }
        if self.height_min < 0.0 || self.height_max > 1.0 || self.height_min >= self.height_max {
            return Err(TerraneError::Invalid(format!(
                "material '{}' height rule must satisfy 0 <= min < max <= 1, got {}..{}",
                self.name, self.height_min, self.height_max
            )));
        }
        if self.curvature_min < -1.0
            || self.curvature_max > 1.0
            || self.curvature_min >= self.curvature_max
        {
            return Err(TerraneError::Invalid(format!(
                "material '{}' curvature rule must satisfy -1 <= min < max <= 1, got {}..{}",
                self.name, self.curvature_min, self.curvature_max
            )));
        }
        for (label, name, kind) in [
            ("colour_texture", &self.colour_texture, TextureKind::Albedo),
            (
                "roughness_texture",
                &self.roughness_texture,
                TextureKind::Roughness,
            ),
            ("normal_texture", &self.normal_texture, TextureKind::Normal),
        ] {
            if let Some(name) = name {
                let tex = Texture::find(textures, name)?;
                if tex.kind != kind {
                    return Err(TerraneError::Invalid(format!(
                        "material '{}' {label} '{}' has kind '{}', expected '{}'",
                        self.name,
                        name,
                        tex.kind.as_str(),
                        kind.as_str()
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Default material layers for a list of splat material names.
pub fn default_material_layers(materials: &[String]) -> Vec<MaterialLayer> {
    materials
        .iter()
        .enumerate()
        .map(|(i, name)| MaterialLayer::new(name.clone(), i))
        .collect()
}

/// Validate a material layer list against the splat map and stored textures.
pub fn validate_materials(
    materials: &[MaterialLayer],
    textures: &[Texture],
    splat: Option<&SplatMap>,
) -> Result<()> {
    if materials.is_empty() {
        return Ok(());
    }
    let splat = splat.ok_or_else(|| {
        TerraneError::Invalid("material layers need a matching splat map".to_string())
    })?;
    if materials.len() != splat.materials.len() {
        return Err(TerraneError::Invalid(format!(
            "material layer count {} does not match splat material count {}",
            materials.len(),
            splat.materials.len()
        )));
    }
    let mut seen = std::collections::HashSet::new();
    for (i, layer) in materials.iter().enumerate() {
        layer.validate(textures)?;
        if !seen.insert(layer.name.as_str()) {
            return Err(TerraneError::Invalid(format!(
                "duplicate material layer '{}'",
                layer.name
            )));
        }
        if layer.name != splat.materials[i] {
            return Err(TerraneError::Invalid(format!(
                "material layer {} is '{}' but splat material {} is '{}'",
                i, layer.name, i, splat.materials[i]
            )));
        }
    }
    Ok(())
}

/// Fill in a default material layer for every splat material when the project
/// has no material layers yet. Does nothing when there is no splat map.
pub fn ensure_materials(project: &mut Project) {
    if project.materials.is_empty() {
        if let Some(splat) = &project.splat {
            project.materials = default_material_layers(&splat.materials);
        }
    }
}

fn band(v: f32, min: f32, max: f32, feather: f32, full_min: f32, full_max: f32) -> f32 {
    let lo = if min <= full_min + 1e-6 {
        1.0
    } else {
        smoothstep(min - feather, min, v)
    };
    let hi = if max >= full_max - 1e-6 {
        1.0
    } else {
        1.0 - smoothstep(max, max + feather, v)
    };
    (lo * hi).clamp(0.0, 1.0)
}

/// Per-cell slope in degrees, normalized height and normalized curvature.
fn terrain_features(hf: &Heightfield) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let w = hf.width;
    let h = hf.height;
    let cells = w * h;
    let dx = hf.meta.world_size_m / (w - 1).max(1) as f32;
    let dz = hf.meta.world_size_m / (h - 1).max(1) as f32;
    let hs = hf.meta.height_scale_m;
    let mut slope = vec![0.0f32; cells];
    let mut curvature = vec![0.0f32; cells];
    let data = &hf.data;
    slope.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, s) in row.iter_mut().enumerate() {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let ym = y.saturating_sub(1);
            let yp = (y + 1).min(h - 1);
            let sx = (xp - xm) as f32 * dx;
            let sz = (yp - ym) as f32 * dz;
            let dhdx = (hf.get(xp, y) - hf.get(xm, y)) * hs / sx.max(1e-6);
            let dhdz = (hf.get(x, yp) - hf.get(x, ym)) * hs / sz.max(1e-6);
            let grade = (dhdx * dhdx + dhdz * dhdz).sqrt();
            *s = grade.atan().to_degrees();
        }
    });
    curvature
        .par_chunks_mut(w)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, c) in row.iter_mut().enumerate() {
                let i = y * w + x;
                let avg = (hf.get(x.saturating_sub(1), y)
                    + hf.get((x + 1).min(w - 1), y)
                    + hf.get(x, y.saturating_sub(1))
                    + hf.get(x, (y + 1).min(h - 1)))
                    * 0.25;
                *c = ((data[i] - avg) * 24.0).clamp(-1.0, 1.0);
            }
        });
    (slope, data.clone(), curvature)
}

/// Generate splat weights automatically from each layer's slope, height and
/// curvature rules. Muted layers get weight 0. Every cell is normalized to sum
/// 1; when all layers are muted or excluded the first unmuted layer (or layer
/// 0) takes the full weight.
pub fn auto_weights(hf: &Heightfield, layers: &[MaterialLayer]) -> Result<SplatMap> {
    hf.validate()?;
    if layers.is_empty() {
        return Err(TerraneError::Invalid(
            "auto weights need at least one material layer".to_string(),
        ));
    }
    let cells = hf.cells();
    let (slope, height, curvature) = terrain_features(hf);
    let mut weights = vec![vec![0.0f32; cells]; layers.len()];
    for (li, layer) in layers.iter().enumerate() {
        if layer.muted {
            continue;
        }
        let plane = &mut weights[li];
        for i in 0..cells {
            let fs = band(
                slope[i],
                layer.slope_min_deg,
                layer.slope_max_deg,
                6.0,
                0.0,
                90.0,
            );
            let fh_ = band(
                height[i],
                layer.height_min,
                layer.height_max,
                0.06,
                0.0,
                1.0,
            );
            let fc = band(
                curvature[i],
                layer.curvature_min,
                layer.curvature_max,
                0.12,
                -1.0,
                1.0,
            );
            plane[i] = (fs * fh_ * fc).clamp(0.0, 1.0);
        }
    }
    let fallback = layers.iter().position(|l| !l.muted).unwrap_or(0);
    for i in 0..cells {
        let sum: f32 = weights.iter().map(|p| p[i]).sum();
        if sum > 1e-12 {
            for p in &mut weights {
                p[i] = (p[i] / sum).clamp(0.0, 1.0);
            }
        } else {
            for (li, p) in weights.iter_mut().enumerate() {
                p[i] = if li == fallback { 1.0 } else { 0.0 };
            }
        }
    }
    let splat = SplatMap {
        materials: layers.iter().map(|l| l.name.clone()).collect(),
        weights,
    };
    splat.validate(cells)?;
    Ok(splat)
}

/// Recompute automatic weights and store them in the project. Adds default
/// material layers when missing and requites an existing splat map when its
/// materials match.
pub fn apply_auto_weights(project: &mut Project) -> Result<()> {
    ensure_materials(project);
    if project.materials.is_empty() {
        return Err(TerraneError::Invalid(
            "auto weights need at least one material layer; add a material first".to_string(),
        ));
    }
    validate_materials(
        &project.materials,
        &project.textures,
        project.splat.as_ref(),
    )?;
    let splat = auto_weights(&project.heightfield, &project.materials)?;
    project.splat = Some(splat);
    Ok(())
}

impl Project {
    /// Add a material layer and its zero-initialized weight plane, then
    /// normalize the splat map. Creates a splat map when the project has none.
    pub fn add_material(&mut self, name: &str) -> Result<usize> {
        if name.is_empty() || name.contains(':') {
            return Err(TerraneError::Invalid(
                "material name must be non-empty and must not contain ':'".to_string(),
            ));
        }
        let cells = self.heightfield.cells();
        ensure_materials(self);
        if self.splat.is_none() {
            self.splat = Some(SplatMap::new(vec![name.to_string()], cells));
            self.materials = vec![MaterialLayer::new(name, 0)];
            return Ok(0);
        }
        let splat = self.splat.as_mut().expect("splat created above");
        if splat.materials.iter().any(|m| m == name) {
            return Err(TerraneError::Invalid(format!(
                "material '{name}' already exists"
            )));
        }
        let index = splat.materials.len();
        splat.add_material(name, cells)?;
        splat.normalize();
        self.materials.push(MaterialLayer::new(name, index));
        Ok(index)
    }

    /// Remove a material layer and its weight plane. At least one material
    /// must remain.
    pub fn remove_material(&mut self, name: &str) -> Result<()> {
        ensure_materials(self);
        let splat = self
            .splat
            .as_mut()
            .ok_or_else(|| TerraneError::Invalid("project has no materials".to_string()))?;
        let idx = splat.material_index(name)?;
        if splat.materials.len() <= 1 {
            return Err(TerraneError::Invalid(
                "cannot remove the last material".to_string(),
            ));
        }
        splat.materials.remove(idx);
        splat.weights.remove(idx);
        splat.normalize();
        if idx < self.materials.len() {
            self.materials.remove(idx);
        }
        Ok(())
    }

    /// Move a material layer (and its weight plane) to a new index.
    pub fn move_material(&mut self, name: &str, to: usize) -> Result<usize> {
        ensure_materials(self);
        let splat = self
            .splat
            .as_mut()
            .ok_or_else(|| TerraneError::Invalid("project has no materials".to_string()))?;
        let idx = splat.material_index(name)?;
        if splat.materials.len() <= 1 {
            return Ok(idx);
        }
        let to = to.min(splat.materials.len() - 1);
        if to == idx {
            return Ok(idx);
        }
        let m = splat.materials.remove(idx);
        splat.materials.insert(to, m);
        let w = splat.weights.remove(idx);
        splat.weights.insert(to, w);
        if idx < self.materials.len() && to <= self.materials.len() {
            let layer = self.materials.remove(idx);
            self.materials.insert(to.min(self.materials.len()), layer);
        }
        Ok(to)
    }

    /// Mute or unmute a material layer. A muted layer gets zero weight from
    /// automatic generation and is skipped when baking.
    pub fn set_material_muted(&mut self, name: &str, muted: bool) -> Result<()> {
        ensure_materials(self);
        let layer = self
            .materials
            .iter_mut()
            .find(|l| l.name == name)
            .ok_or_else(|| TerraneError::Invalid(format!("material '{name}' does not exist")))?;
        layer.muted = muted;
        Ok(())
    }

    /// Attach a stored texture to a material layer (colour, roughness or
    /// normal).
    pub fn set_material_texture(
        &mut self,
        name: &str,
        kind: TextureKind,
        texture: Option<&str>,
    ) -> Result<()> {
        ensure_materials(self);
        let idx = self
            .materials
            .iter()
            .position(|l| l.name == name)
            .ok_or_else(|| TerraneError::Invalid(format!("material '{name}' does not exist")))?;
        if let Some(tex_name) = texture {
            let tex = Texture::find(&self.textures, tex_name)?;
            if tex.kind != kind {
                return Err(TerraneError::Invalid(format!(
                    "texture '{tex_name}' has kind '{}', expected '{}'",
                    tex.kind.as_str(),
                    kind.as_str()
                )));
            }
        }
        let layer = &mut self.materials[idx];
        match kind {
            TextureKind::Albedo => layer.colour_texture = texture.map(str::to_string),
            TextureKind::Roughness => layer.roughness_texture = texture.map(str::to_string),
            TextureKind::Normal => layer.normal_texture = texture.map(str::to_string),
        }
        Ok(())
    }

    /// Paint a soft dab into a material weight plane with the splat brush.
    pub fn paint_material(
        &mut self,
        name: &str,
        x: f32,
        y: f32,
        radius: f32,
        strength: f32,
    ) -> Result<crate::MaskPaintReport> {
        ensure_materials(self);
        let splat = self
            .splat
            .as_mut()
            .ok_or_else(|| TerraneError::Invalid("project has no materials".to_string()))?;
        splat.paint(
            name,
            self.heightfield.width,
            self.heightfield.height,
            x,
            y,
            radius,
            strength,
        )
    }
}

fn sample_layer_rgb(layer: &MaterialLayer, textures: &[Texture], u: f32, v: f32) -> [f32; 3] {
    if let Some(name) = &layer.colour_texture {
        if let Ok(tex) = Texture::find(textures, name) {
            let p = tex.sample(u, v);
            return [p[0], p[1], p[2]];
        }
    }
    [
        layer.colour[0] as f32 / 255.0,
        layer.colour[1] as f32 / 255.0,
        layer.colour[2] as f32 / 255.0,
    ]
}

fn sample_layer_roughness(layer: &MaterialLayer, textures: &[Texture], u: f32, v: f32) -> f32 {
    if let Some(name) = &layer.roughness_texture {
        if let Ok(tex) = Texture::find(textures, name) {
            let p = tex.sample(u, v);
            return (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).clamp(0.0, 1.0);
        }
    }
    layer.roughness.clamp(0.0, 1.0)
}

/// Normalized layer weights for one cell: muted layers are skipped, the
/// remaining weights are normalized to sum 1. Returns the weights as stored
/// (after mute filtering) without renormalising the splat map itself.
fn cell_weights(layers: &[MaterialLayer], splat: &SplatMap, cell: usize) -> Vec<f32> {
    let mut out: Vec<f32> = layers
        .iter()
        .enumerate()
        .map(|(i, layer)| {
            if layer.muted {
                0.0
            } else {
                splat
                    .weights
                    .get(i)
                    .and_then(|p| p.get(cell))
                    .copied()
                    .unwrap_or(0.0)
                    .clamp(0.0, 1.0)
            }
        })
        .collect();
    let sum: f32 = out.iter().sum();
    if sum > 1e-12 {
        for w in &mut out {
            *w /= sum;
        }
    } else {
        let fallback = layers.iter().position(|l| !l.muted).unwrap_or(0);
        if let Some(w) = out.get_mut(fallback) {
            *w = 1.0;
        }
    }
    out
}

/// Bake the material albedo at grid resolution: each cell blends the layer
/// colours or colour textures by the splat weights. Returns RGB8.
pub fn bake_material_albedo(
    hf: &Heightfield,
    layers: &[MaterialLayer],
    splat: &SplatMap,
    textures: &[Texture],
) -> Result<Vec<u8>> {
    let cells = hf.cells();
    splat.validate(cells)?;
    validate_materials(layers, textures, Some(splat))?;
    let w = hf.width;
    let h = hf.height;
    let mut out = vec![0u8; cells * 3];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let cell = y * w + x;
            let ws = cell_weights(layers, splat, cell);
            let mut rgb = [0.0f32; 3];
            let u = x as f32 / (w.saturating_sub(1).max(1)) as f32;
            let v = y as f32 / (h.saturating_sub(1).max(1)) as f32;
            for (li, layer) in layers.iter().enumerate() {
                let wt = ws[li];
                if wt <= 0.0 {
                    continue;
                }
                let c = sample_layer_rgb(layer, textures, u * layer.tiling, v * layer.tiling);
                for ch in 0..3 {
                    rgb[ch] = blend_channel(rgb[ch], c[ch], wt, layer.blend);
                }
            }
            for (c, v) in row[x * 3..x * 3 + 3].iter_mut().zip(rgb.iter()) {
                *c = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    });
    Ok(out)
}

/// Bake material roughness as float values in `0..=1` at grid resolution.
pub fn bake_material_roughness(
    hf: &Heightfield,
    layers: &[MaterialLayer],
    splat: &SplatMap,
    textures: &[Texture],
) -> Result<Vec<f32>> {
    let cells = hf.cells();
    splat.validate(cells)?;
    validate_materials(layers, textures, Some(splat))?;
    let w = hf.width;
    let h = hf.height;
    let mut out = vec![0.0f32; cells];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, slot) in row.iter_mut().enumerate() {
            let cell = y * w + x;
            let ws = cell_weights(layers, splat, cell);
            let u = x as f32 / (w.saturating_sub(1).max(1)) as f32;
            let v = y as f32 / (h.saturating_sub(1).max(1)) as f32;
            let mut r = 0.0f32;
            for (li, layer) in layers.iter().enumerate() {
                let wt = ws[li];
                if wt <= 0.0 {
                    continue;
                }
                r += sample_layer_roughness(layer, textures, u * layer.tiling, v * layer.tiling)
                    * wt;
            }
            *slot = r.clamp(0.0, 1.0);
        }
    });
    Ok(out)
}

/// Bake the combined tangent-space normal map: the terrain normal perturbed by
/// every layer's stored normal texture, weighted by the splat weights per cell.
/// Returns RGB8 (flat ground is `128,128,255`).
pub fn bake_material_normal(
    hf: &Heightfield,
    layers: &[MaterialLayer],
    splat: &SplatMap,
    textures: &[Texture],
) -> Result<Vec<u8>> {
    let cells = hf.cells();
    splat.validate(cells)?;
    validate_materials(layers, textures, Some(splat))?;
    let base = normal_map(hf, 1.0)?;
    let w = hf.width;
    let h = hf.height;
    let mut out = vec![0u8; cells * 3];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let cell = y * w + x;
            let decode = |b: u8| b as f32 / 127.5 - 1.0;
            let mut v = [
                decode(base[cell * 3]),
                decode(base[cell * 3 + 1]),
                decode(base[cell * 3 + 2]),
            ];
            let ws = cell_weights(layers, splat, cell);
            let u = x as f32 / (w.saturating_sub(1).max(1)) as f32;
            let v_uv = y as f32 / (h.saturating_sub(1).max(1)) as f32;
            for (li, layer) in layers.iter().enumerate() {
                let wt = ws[li];
                if wt <= 0.0 {
                    continue;
                }
                if let Some(name) = &layer.normal_texture {
                    if let Ok(tex) = Texture::find(textures, name) {
                        let p = tex.sample(u * layer.tiling, v_uv * layer.tiling);
                        // Add the texture's perturbation (relative to flat) to
                        // the terrain normal, then weight it.
                        v[0] += (decode((p[0] * 255.0).round() as u8)) * wt;
                        v[1] += (decode((p[1] * 255.0).round() as u8)) * wt;
                        v[2] += (decode((p[2] * 255.0).round() as u8) - 1.0) * wt;
                    }
                }
            }
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
            for c in 0..3 {
                let n = (v[c] / len * 0.5 + 0.5).clamp(0.0, 1.0);
                row[x * 3 + c] = (n * 255.0).round() as u8;
            }
        }
    });
    Ok(out)
}

/// One packed splat map: up to four material weight planes packed into RGBA.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedSplatMap {
    /// File suffix (`0`, `1`, ...).
    pub index: usize,
    /// Layer names packed into R, G, B, A.
    pub layers: [Option<String>; 4],
    /// Row-major RGBA8 pixels.
    pub rgba: Vec<u8>,
}

/// Pack splat weights into RGBA maps (four layers per map, R/G/B/A order).
/// Unused channels are 0.
pub fn packed_splat_maps(splat: &SplatMap, cells: usize) -> Result<Vec<PackedSplatMap>> {
    splat.validate(cells)?;
    let mut out = Vec::new();
    for (chunk_idx, chunk) in splat.materials.chunks(4).enumerate() {
        let mut rgba = vec![0u8; cells * 4];
        let mut names: [Option<String>; 4] = [None, None, None, None];
        for (c, name) in chunk.iter().enumerate() {
            names[c] = Some(name.clone());
            let plane = &splat.weights[chunk_idx * 4 + c];
            for i in 0..cells {
                rgba[i * 4 + c] = (plane[i].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        out.push(PackedSplatMap {
            index: chunk_idx,
            layers: names,
            rgba,
        });
    }
    Ok(out)
}

fn safe_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Export all material deliverables for a project into `dir`:
/// - `<prefix>-<layer>.png` weight map per layer (8-bit grayscale),
/// - `<prefix>-preview.png` weighted colour preview,
/// - `<prefix>-packed-<n>.png` packed RGBA splat maps (four layers each),
/// - `<prefix>-albedo.png` baked material albedo (RGB),
/// - `<prefix>-roughness.png` baked roughness (8-bit grayscale),
/// - `<prefix>-normal.png` combined tangent-space normal map (RGB).
///
/// Returns the written paths in that order.
pub fn export_material_maps(
    hf: &Heightfield,
    layers: &[MaterialLayer],
    splat: &SplatMap,
    textures: &[Texture],
    dir: &Path,
    prefix: &str,
) -> Result<Vec<PathBuf>> {
    let cells = hf.cells();
    splat.validate(cells)?;
    validate_materials(layers, textures, Some(splat))?;
    std::fs::create_dir_all(dir)?;
    let mut paths = Vec::new();
    for name in &splat.materials {
        let path = dir.join(format!("{prefix}-{}.png", safe_name(name)));
        write_gray8(&path, hf.width, hf.height, &splat.plane_u8(name)?)?;
        paths.push(path);
    }
    let preview = dir.join(format!("{prefix}-preview.png"));
    write_rgb8(&preview, hf.width, hf.height, &splat.preview_rgb(cells)?)?;
    paths.push(preview);
    for packed in packed_splat_maps(splat, cells)? {
        let path = dir.join(format!("{prefix}-packed-{}.png", packed.index));
        write_rgba8(&path, hf.width, hf.height, &packed.rgba)?;
        paths.push(path);
    }
    let albedo = dir.join(format!("{prefix}-albedo.png"));
    write_rgb8(
        &albedo,
        hf.width,
        hf.height,
        &bake_material_albedo(hf, layers, splat, textures)?,
    )?;
    paths.push(albedo);
    let roughness = bake_material_roughness(hf, layers, splat, textures)?;
    let rough_u8: Vec<u8> = roughness
        .iter()
        .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    let rough_path = dir.join(format!("{prefix}-roughness.png"));
    write_gray8(&rough_path, hf.width, hf.height, &rough_u8)?;
    paths.push(rough_path);
    let normal = dir.join(format!("{prefix}-normal.png"));
    write_rgb8(
        &normal,
        hf.width,
        hf.height,
        &bake_material_normal(hf, layers, splat, textures)?,
    )?;
    paths.push(normal);
    Ok(paths)
}

/// Validate a material layer's texture references using the same rules as
/// `TextureRef::validate` (kept for tools that build references).
pub fn validate_material_texture_ref(layer: &MaterialLayer, textures: &[Texture]) -> Result<()> {
    if let Some(name) = &layer.colour_texture {
        TextureRef::new(name).validate(textures, TextureKind::Albedo)?;
    }
    if let Some(name) = &layer.roughness_texture {
        TextureRef::new(name).validate(textures, TextureKind::Roughness)?;
    }
    if let Some(name) = &layer.normal_texture {
        TextureRef::new(name).validate(textures, TextureKind::Normal)?;
    }
    Ok(())
}
