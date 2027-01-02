//! Textures, the albedo layer stack and colour-map baking.
//!
//! Textures are imported PNG images stored in the project as RGBA8. The albedo
//! layer stack combines colour, slope, height, noise, splat-mask and textured
//! layers with per-layer opacity, blend mode and optional mask. Baking turns
//! the stack into grid-resolution albedo, roughness and normal maps.

use crate::heightfield::Heightfield;
use crate::maps::{load_png_rgba, load_png_rgba_bytes, write_gray8, write_rgb8};
use crate::mask::{MaskLayer, SplatMap};
use crate::noise::{fbm2, smoothstep};
use crate::{Result, TerraneError};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Selects the material channel a texture supplies.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TextureKind {
    /// Base colour texture.
    Albedo,
    /// Grayscale roughness texture.
    Roughness,
    /// Tangent-space normal map.
    Normal,
}

impl TextureKind {
    /// Variant name used in JSON and CLI.
    pub fn as_str(&self) -> &'static str {
        match self {
            TextureKind::Albedo => "albedo",
            TextureKind::Roughness => "roughness",
            TextureKind::Normal => "normal",
        }
    }
}

/// A PNG texture stored in the project as RGBA8 pixels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    /// Unique texture name.
    pub name: String,
    /// Material channel this texture supplies.
    pub kind: TextureKind,
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Row-major RGBA8 pixels, length `width * height * 4`.
    pub pixels: Vec<u8>,
}

impl Texture {
    /// Load a PNG file as a texture.
    pub fn from_png(path: &Path, name: impl Into<String>, kind: TextureKind) -> Result<Texture> {
        let name = name.into();
        if name.is_empty() || name.contains(':') {
            return Err(TerraneError::Invalid(
                "texture name must be non-empty and must not contain ':'".to_string(),
            ));
        }
        let (width, height, pixels) = load_png_rgba(path)?;
        let tex = Texture {
            name,
            kind,
            width,
            height,
            pixels,
        };
        tex.validate()?;
        Ok(tex)
    }

    /// Load PNG bytes as a stored texture (browser and in-memory imports).
    pub fn from_png_bytes(
        bytes: &[u8],
        name: impl Into<String>,
        kind: TextureKind,
    ) -> Result<Texture> {
        let name = name.into();
        if name.is_empty() || name.contains(':') {
            return Err(TerraneError::Invalid(
                "texture name must be non-empty and must not contain ':'".to_string(),
            ));
        }
        let (width, height, pixels) = load_png_rgba_bytes(bytes)?;
        let tex = Texture {
            name,
            kind,
            width,
            height,
            pixels,
        };
        tex.validate()?;
        Ok(tex)
    }

    /// Validate dimensions and pixel data.
    pub fn validate(&self) -> Result<()> {
        if self.name.is_empty() || self.name.contains(':') {
            return Err(TerraneError::Invalid(format!(
                "texture name '{}' must be non-empty and must not contain ':'",
                self.name
            )));
        }
        if self.width == 0 || self.height == 0 {
            return Err(TerraneError::Invalid(format!(
                "texture '{}' has invalid size {}x{}",
                self.name, self.width, self.height
            )));
        }
        let expected = self
            .width
            .checked_mul(self.height)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| TerraneError::Invalid("texture size overflow".to_string()))?;
        if self.pixels.len() != expected {
            return Err(TerraneError::Invalid(format!(
                "texture '{}' has {} bytes, expected {expected}",
                self.name,
                self.pixels.len()
            )));
        }
        Ok(())
    }

    /// Find a texture by name.
    pub fn find<'a>(textures: &'a [Texture], name: &str) -> Result<&'a Texture> {
        textures
            .iter()
            .find(|t| t.name == name)
            .ok_or_else(|| TerraneError::Invalid(format!("texture '{name}' does not exist")))
    }

    /// Sample the texture bilinearly with clamp-to-edge; returns RGBA in `0..=1`.
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        if !u.is_finite() || !v.is_finite() {
            return [0.0, 0.0, 0.0, 1.0];
        }
        let x = (u - u.floor()).clamp(0.0, 1.0) * self.width as f32;
        let y = (v - v.floor()).clamp(0.0, 1.0) * self.height as f32;
        let fx = x - x.floor();
        let fy = y - y.floor();
        let x0 = (x.floor() as usize).min(self.width - 1);
        let y0 = (y.floor() as usize).min(self.height - 1);
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let px = |xx: usize, yy: usize| -> [f32; 4] {
            let i = (yy * self.width + xx) * 4;
            [
                self.pixels[i] as f32 / 255.0,
                self.pixels[i + 1] as f32 / 255.0,
                self.pixels[i + 2] as f32 / 255.0,
                self.pixels[i + 3] as f32 / 255.0,
            ]
        };
        let p00 = px(x0, y0);
        let p10 = px(x1, y0);
        let p01 = px(x0, y1);
        let p11 = px(x1, y1);
        let mut out = [0.0f32; 4];
        for c in 0..4 {
            let top = p00[c] + (p10[c] - p00[c]) * fx;
            let bot = p01[c] + (p11[c] - p01[c]) * fx;
            out[c] = top + (bot - top) * fy;
        }
        out
    }
}

/// A reference to a stored texture with mapping parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextureRef {
    /// Name of a stored texture.
    pub texture: String,
    /// Repeats across the tile (default 1).
    #[serde(default = "one")]
    pub tiling: f32,
    /// Extra zoom multiplier on the texture coordinates (default 1).
    #[serde(default = "one")]
    pub scale: f32,
    /// Rotation of the texture coordinates in degrees (default 0).
    #[serde(default)]
    pub rotation_deg: f32,
    /// Use triplanar projection on steep faces (default true).
    #[serde(default = "default_true")]
    pub triplanar: bool,
}

fn one() -> f32 {
    1.0
}
fn default_true() -> bool {
    true
}

impl TextureRef {
    /// Create a default reference (tiling 1, scale 1, no rotation, triplanar).
    pub fn new(texture: impl Into<String>) -> Self {
        TextureRef {
            texture: texture.into(),
            tiling: 1.0,
            scale: 1.0,
            rotation_deg: 0.0,
            triplanar: true,
        }
    }

    /// Validate mapping parameters against stored textures and check the kind.
    pub fn validate(&self, textures: &[Texture], kind: TextureKind) -> Result<()> {
        if !self.tiling.is_finite() || self.tiling <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "texture tiling must be positive, got {}",
                self.tiling
            )));
        }
        if !self.scale.is_finite() || self.scale <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "texture scale must be positive, got {}",
                self.scale
            )));
        }
        if !self.rotation_deg.is_finite() {
            return Err(TerraneError::Invalid(
                "texture rotation must be finite".to_string(),
            ));
        }
        let tex = Texture::find(textures, &self.texture)?;
        if tex.kind != kind {
            return Err(TerraneError::Invalid(format!(
                "texture '{}' has kind '{}', expected '{}'",
                self.texture,
                tex.kind.as_str(),
                kind.as_str()
            )));
        }
        Ok(())
    }
}

/// A mask source that scales one layer's opacity.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LayerMask {
    /// A stored mask layer by name.
    Mask {
        /// Mask layer name.
        name: String,
    },
    /// A splat weight plane by material name.
    Splat {
        /// Splat material name.
        material: String,
    },
}

/// How a layer combines with the colour below it.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    /// Standard alpha blend.
    Normal,
    /// Multiply.
    Multiply,
    /// Additive.
    Add,
    /// Screen.
    Screen,
    /// Overlay.
    Overlay,
}

impl BlendMode {
    /// Variant name used in JSON and CLI.
    pub fn as_str(&self) -> &'static str {
        match self {
            BlendMode::Normal => "normal",
            BlendMode::Multiply => "multiply",
            BlendMode::Add => "add",
            BlendMode::Screen => "screen",
            BlendMode::Overlay => "overlay",
        }
    }
}

/// The source of colour and coverage for an albedo layer.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AlbedoKind {
    /// Flat colour.
    Colour {
        /// sRGB colour in `0..=1`.
        color: [f32; 3],
    },
    /// Colour limited to slopes between `min_deg` and `max_deg`.
    Slope {
        /// Lower slope mapped to 0.
        #[serde(default)]
        min_deg: f32,
        /// Upper slope mapped to 1.
        #[serde(default = "default_slope_max")]
        max_deg: f32,
        /// sRGB colour in `0..=1`.
        color: [f32; 3],
    },
    /// Colour between two normalized heights.
    Height {
        /// Lower height mapped to 0.
        #[serde(default)]
        low: f32,
        /// Upper height mapped to 1.
        #[serde(default = "one")]
        high: f32,
        /// sRGB colour in `0..=1`.
        color: [f32; 3],
    },
    /// Two-colour fBm noise blend.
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
        /// Colour at noise 0.
        color_a: [f32; 3],
        /// Colour at noise 1.
        color_b: [f32; 3],
    },
    /// Colour weighted by one splat material's weight.
    SplatMask {
        /// Splat material name.
        material: String,
        /// sRGB colour in `0..=1`.
        color: [f32; 3],
    },
    /// Colour sampled from a stored texture.
    Texture {
        /// Stored texture name.
        texture: String,
        /// Repeats across the tile.
        #[serde(default = "one")]
        tiling: f32,
        /// Extra zoom multiplier.
        #[serde(default = "one")]
        scale: f32,
        /// Rotation in degrees.
        #[serde(default)]
        rotation_deg: f32,
        /// Triplanar projection on steep faces.
        #[serde(default = "default_true")]
        triplanar: bool,
    },
}

fn default_slope_max() -> f32 {
    60.0
}
fn default_one_u64() -> u64 {
    1
}
fn default_noise_freq() -> f32 {
    4.0
}
fn default_noise_octaves() -> u32 {
    5
}
fn default_two() -> f32 {
    2.0
}
fn default_half() -> f32 {
    0.5
}

impl AlbedoKind {
    /// Variant name used in JSON and CLI.
    pub fn kind(&self) -> &'static str {
        match self {
            AlbedoKind::Colour { .. } => "colour",
            AlbedoKind::Slope { .. } => "slope",
            AlbedoKind::Height { .. } => "height",
            AlbedoKind::Noise { .. } => "noise",
            AlbedoKind::SplatMask { .. } => "splat_mask",
            AlbedoKind::Texture { .. } => "texture",
        }
    }

    /// Validate parameters and references.
    pub fn validate(
        &self,
        textures: &[Texture],
        masks: &[MaskLayer],
        splat: Option<&SplatMap>,
    ) -> Result<()> {
        let check_color = |c: &[f32; 3], label: &str| -> Result<()> {
            if c.iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(v)) {
                return Err(TerraneError::Invalid(format!(
                    "{label} colour channels must be between 0 and 1"
                )));
            }
            Ok(())
        };
        match self {
            AlbedoKind::Colour { color } => check_color(color, "colour layer")?,
            AlbedoKind::Slope {
                min_deg,
                max_deg,
                color,
            } => {
                if !min_deg.is_finite() || !max_deg.is_finite() {
                    return Err(TerraneError::Invalid(
                        "slope layer angles must be finite".to_string(),
                    ));
                }
                if *min_deg < 0.0 || *max_deg > 90.0 || min_deg >= max_deg {
                    return Err(TerraneError::Invalid(format!(
                        "slope layer needs 0 <= min_deg < max_deg <= 90, got {min_deg} and {max_deg}"
                    )));
                }
                check_color(color, "slope layer")?;
            }
            AlbedoKind::Height { low, high, color } => {
                if !low.is_finite() || !high.is_finite() || low >= high {
                    return Err(TerraneError::Invalid(format!(
                        "height layer needs finite low < high, got {low} and {high}"
                    )));
                }
                check_color(color, "height layer")?;
            }
            AlbedoKind::Noise {
                frequency,
                octaves,
                lacunarity,
                gain,
                color_a,
                color_b,
                ..
            } => {
                if !frequency.is_finite() || *frequency <= 0.0 {
                    return Err(TerraneError::Invalid(format!(
                        "noise layer frequency must be positive, got {frequency}"
                    )));
                }
                if *octaves == 0 || *octaves > 24 {
                    return Err(TerraneError::Invalid(format!(
                        "noise layer octaves must be between 1 and 24, got {octaves}"
                    )));
                }
                if !lacunarity.is_finite() || *lacunarity <= 1.0 {
                    return Err(TerraneError::Invalid(format!(
                        "noise layer lacunarity must be greater than 1, got {lacunarity}"
                    )));
                }
                if !gain.is_finite() || !(0.0..=1.0).contains(gain) {
                    return Err(TerraneError::Invalid(format!(
                        "noise layer gain must be between 0 and 1, got {gain}"
                    )));
                }
                check_color(color_a, "noise layer color_a")?;
                check_color(color_b, "noise layer color_b")?;
            }
            AlbedoKind::SplatMask { material, color } => {
                check_color(color, "splat mask layer")?;
                let splat = splat.ok_or_else(|| {
                    TerraneError::Invalid(format!(
                        "splat mask layer needs a splat map with material '{material}'"
                    ))
                })?;
                if !splat.materials.iter().any(|m| m == material) {
                    return Err(TerraneError::Invalid(format!(
                        "splat material '{material}' does not exist"
                    )));
                }
            }
            AlbedoKind::Texture {
                texture,
                tiling,
                scale,
                rotation_deg,
                triplanar,
            } => {
                TextureRef {
                    texture: texture.clone(),
                    tiling: *tiling,
                    scale: *scale,
                    rotation_deg: *rotation_deg,
                    triplanar: *triplanar,
                }
                .validate(textures, TextureKind::Albedo)?;
            }
        }
        let _ = masks;
        Ok(())
    }
}

/// One layer in the albedo stack.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AlbedoLayer {
    /// Layer name, unique in the stack.
    pub name: String,
    /// Colour source.
    pub kind: AlbedoKind,
    /// Opacity in `0..=1` (default 1).
    #[serde(default = "one")]
    pub opacity: f32,
    /// Blend mode (default normal).
    #[serde(default = "default_blend")]
    pub blend: BlendMode,
    /// Optional mask that scales the opacity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<LayerMask>,
    /// Disabled layers stay in the stack but are skipped during bake.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_blend() -> BlendMode {
    BlendMode::Normal
}

impl AlbedoLayer {
    /// Create a normal-blend layer at full opacity.
    pub fn new(name: impl Into<String>, kind: AlbedoKind) -> Self {
        AlbedoLayer {
            name: name.into(),
            kind,
            opacity: 1.0,
            blend: BlendMode::Normal,
            mask: None,
            enabled: true,
        }
    }

    /// Validate layer fields against the project data.
    pub fn validate(
        &self,
        textures: &[Texture],
        masks: &[MaskLayer],
        splat: Option<&SplatMap>,
    ) -> Result<()> {
        if self.name.is_empty() {
            return Err(TerraneError::Invalid(
                "albedo layer name must not be empty".to_string(),
            ));
        }
        if !self.opacity.is_finite() || !(0.0..=1.0).contains(&self.opacity) {
            return Err(TerraneError::Invalid(format!(
                "albedo layer '{}' opacity must be between 0 and 1, got {}",
                self.name, self.opacity
            )));
        }
        self.kind.validate(textures, masks, splat)?;
        if let Some(mask) = &self.mask {
            match mask {
                LayerMask::Mask { name } => {
                    if !masks.iter().any(|m| &m.name == name) {
                        return Err(TerraneError::Invalid(format!(
                            "albedo layer '{}' references missing mask '{name}'",
                            self.name
                        )));
                    }
                }
                LayerMask::Splat { material } => {
                    let splat = splat.ok_or_else(|| {
                        TerraneError::Invalid(format!(
                            "albedo layer '{}' references splat material '{material}' but the project has no splat map",
                            self.name
                        ))
                    })?;
                    if !splat.materials.iter().any(|m| m == material) {
                        return Err(TerraneError::Invalid(format!(
                            "albedo layer '{}' references missing splat material '{material}'",
                            self.name
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Roughness channel settings.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RoughnessConfig {
    /// Constant roughness in `0..=1` (default 0.55).
    #[serde(default = "default_roughness")]
    pub base: f32,
    /// Optional roughness texture modulating the base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<TextureRef>,
    /// Strength of the texture deviation from 0.5 (default 0.5).
    #[serde(default = "default_strength")]
    pub strength: f32,
}

fn default_roughness() -> f32 {
    0.55
}
fn default_strength() -> f32 {
    0.5
}

impl Default for RoughnessConfig {
    fn default() -> Self {
        RoughnessConfig {
            base: 0.55,
            texture: None,
            strength: 0.5,
        }
    }
}

impl RoughnessConfig {
    /// Validate roughness settings.
    pub fn validate(&self, textures: &[Texture]) -> Result<()> {
        if !self.base.is_finite() || !(0.0..=1.0).contains(&self.base) {
            return Err(TerraneError::Invalid(format!(
                "roughness base must be between 0 and 1, got {}",
                self.base
            )));
        }
        if !self.strength.is_finite() || self.strength < 0.0 || self.strength > 4.0 {
            return Err(TerraneError::Invalid(format!(
                "roughness strength must be between 0 and 4, got {}",
                self.strength
            )));
        }
        if let Some(t) = &self.texture {
            t.validate(textures, TextureKind::Roughness)?;
        }
        Ok(())
    }
}

/// Normal map channel settings.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NormalConfig {
    /// Optional normal texture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<TextureRef>,
    /// Normal strength in `0..=4` (default 1).
    #[serde(default = "default_one_normal")]
    pub strength: f32,
}

fn default_one_normal() -> f32 {
    1.0
}

impl Default for NormalConfig {
    fn default() -> Self {
        NormalConfig {
            texture: None,
            strength: 1.0,
        }
    }
}

impl NormalConfig {
    /// Validate normal settings.
    pub fn validate(&self, textures: &[Texture]) -> Result<()> {
        if !self.strength.is_finite() || self.strength < 0.0 || self.strength > 4.0 {
            return Err(TerraneError::Invalid(format!(
                "normal strength must be between 0 and 4, got {}",
                self.strength
            )));
        }
        if let Some(t) = &self.texture {
            t.validate(textures, TextureKind::Normal)?;
        }
        Ok(())
    }
}

/// The complete albedo layer stack and material channel settings.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AlbedoConfig {
    /// Ordered layers, bottom to top.
    #[serde(default)]
    pub layers: Vec<AlbedoLayer>,
    /// Roughness channel.
    #[serde(default)]
    pub roughness: RoughnessConfig,
    /// Normal channel.
    #[serde(default)]
    pub normal: NormalConfig,
}

impl AlbedoConfig {
    /// True when the config has no layers and no channel textures.
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty() && self.roughness.texture.is_none() && self.normal.texture.is_none()
    }

    /// Validate the stack and channel settings.
    pub fn validate(
        &self,
        textures: &[Texture],
        masks: &[MaskLayer],
        splat: Option<&SplatMap>,
    ) -> Result<()> {
        let mut names = std::collections::HashSet::new();
        for layer in &self.layers {
            layer.validate(textures, masks, splat)?;
            if !names.insert(layer.name.as_str()) {
                return Err(TerraneError::Invalid(format!(
                    "duplicate albedo layer name '{}'",
                    layer.name
                )));
            }
        }
        self.roughness.validate(textures)?;
        self.normal.validate(textures)?;
        Ok(())
    }
}

/// Grid-resolution baked material channels.
#[derive(Clone, Debug, PartialEq)]
pub struct BakedColor {
    /// Grid width.
    pub width: usize,
    /// Grid height.
    pub height: usize,
    /// Row-major RGB8 albedo, length `width * height * 3`.
    pub albedo: Vec<u8>,
    /// Row-major roughness in `0..=1`, length `width * height`.
    pub roughness: Vec<f32>,
    /// Row-major RGB8 normal map, length `width * height * 3`.
    pub normal: Vec<u8>,
}

impl BakedColor {
    /// Roughness as an 8-bit grayscale buffer.
    pub fn roughness_u8(&self) -> Vec<u8> {
        self.roughness
            .iter()
            .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect()
    }

    /// Write the albedo map as an 8-bit RGB PNG.
    pub fn save_albedo_png(&self, path: &Path) -> Result<()> {
        write_rgb8(path, self.width, self.height, &self.albedo)
    }

    /// Write the roughness map as an 8-bit grayscale PNG.
    pub fn save_roughness_png(&self, path: &Path) -> Result<()> {
        write_gray8(path, self.width, self.height, &self.roughness_u8())
    }

    /// Write the normal map as an 8-bit RGB PNG.
    pub fn save_normal_png(&self, path: &Path) -> Result<()> {
        write_rgb8(path, self.width, self.height, &self.normal)
    }

    /// Write `<prefix>-albedo.png`, `<prefix>-roughness.png` and
    /// `<prefix>-normal.png` inside `dir`.
    pub fn export_png(&self, dir: &Path, prefix: &str) -> Result<Vec<PathBuf>> {
        std::fs::create_dir_all(dir)?;
        let albedo = dir.join(format!("{prefix}-albedo.png"));
        let roughness = dir.join(format!("{prefix}-roughness.png"));
        let normal = dir.join(format!("{prefix}-normal.png"));
        self.save_albedo_png(&albedo)?;
        self.save_roughness_png(&roughness)?;
        self.save_normal_png(&normal)?;
        Ok(vec![albedo, roughness, normal])
    }
}

fn texture_ref_of(kind: &AlbedoKind) -> Option<TextureRef> {
    match kind {
        AlbedoKind::Texture {
            texture,
            tiling,
            scale,
            rotation_deg,
            triplanar,
        } => Some(TextureRef {
            texture: texture.clone(),
            tiling: *tiling,
            scale: *scale,
            rotation_deg: *rotation_deg,
            triplanar: *triplanar,
        }),
        _ => None,
    }
}

/// Sample a referenced texture at one cell.
///
/// `u`, `v` are normalized tile coordinates in `0..=1`, `y_norm` is metric
/// height over world size, and `normal` is the surface normal used to weight
/// triplanar projections.
fn sample_ref(
    tex: &Texture,
    tref: &TextureRef,
    u: f32,
    v: f32,
    y_norm: f32,
    normal: [f32; 3],
) -> [f32; 4] {
    let rot = tref.rotation_deg.to_radians();
    let (sr, cr) = rot.sin_cos();
    let freq = tref.tiling * tref.scale;
    let map_uv = |a: f32, b: f32| -> [f32; 4] {
        let da = (a - 0.5) * freq;
        let db = (b - 0.5) * freq;
        let ra = da * cr - db * sr + 0.5;
        let rb = da * sr + db * cr + 0.5;
        tex.sample(ra, rb)
    };
    if !tref.triplanar {
        return map_uv(u, v);
    }
    let w = [
        normal[0].abs().powi(4),
        normal[1].abs().powi(4),
        normal[2].abs().powi(4),
    ];
    let sum = w[0] + w[1] + w[2];
    if sum <= 1e-12 {
        return map_uv(u, v);
    }
    let top = map_uv(u, v);
    let side_x = map_uv(v, 1.0 - y_norm.min(1.0));
    let side_z = map_uv(u, 1.0 - y_norm.min(1.0));
    let mut out = [0.0f32; 4];
    for c in 0..4 {
        out[c] = (top[c] * w[1] + side_x[c] * w[0] + side_z[c] * w[2]) / sum;
    }
    out
}

pub(crate) fn blend_channel(dst: f32, src: f32, alpha: f32, mode: BlendMode) -> f32 {
    let mixed = match mode {
        BlendMode::Normal => src,
        BlendMode::Multiply => dst * src,
        BlendMode::Add => dst + src,
        BlendMode::Screen => 1.0 - (1.0 - dst) * (1.0 - src),
        BlendMode::Overlay => {
            if dst < 0.5 {
                2.0 * dst * src
            } else {
                1.0 - 2.0 * (1.0 - dst) * (1.0 - src)
            }
        }
    };
    (dst + (mixed - dst) * alpha).clamp(0.0, 1.0)
}

/// Bake the albedo stack and material channels at grid resolution.
///
/// The result is deterministic for any thread count: each cell is computed
/// independently from the heightfield, masks, splat map and stored textures.
pub fn bake_color(
    hf: &Heightfield,
    masks: &[MaskLayer],
    splat: Option<&SplatMap>,
    textures: &[Texture],
    config: &AlbedoConfig,
) -> Result<BakedColor> {
    hf.validate()?;
    let cells = hf.cells();
    config.validate(textures, masks, splat)?;
    let w = hf.width;
    let h = hf.height;
    let world = hf.meta.world_size_m.max(1e-6);
    let dx_m = world / (w.saturating_sub(1).max(1)) as f32;
    let dz_m = world / (h.saturating_sub(1).max(1)) as f32;
    let height_scale = hf.meta.height_scale_m;

    // Pre-resolve layer references.
    enum Resolved {
        Colour([f32; 3]),
        Slope(f32, f32, [f32; 3]),
        Height(f32, f32, [f32; 3]),
        Noise {
            seed: u64,
            frequency: f32,
            octaves: u32,
            lacunarity: f32,
            gain: f32,
            color_a: [f32; 3],
            color_b: [f32; 3],
        },
        SplatMask(usize, [f32; 3]),
        TextureIndex(usize, TextureRef),
    }
    let mut resolved: Vec<(Resolved, f32, BlendMode, Option<LayerMask>, bool)> = Vec::new();
    for layer in &config.layers {
        let r = match &layer.kind {
            AlbedoKind::Colour { color } => Resolved::Colour(*color),
            AlbedoKind::Slope {
                min_deg,
                max_deg,
                color,
            } => Resolved::Slope(*min_deg, *max_deg, *color),
            AlbedoKind::Height { low, high, color } => Resolved::Height(*low, *high, *color),
            AlbedoKind::Noise {
                seed,
                frequency,
                octaves,
                lacunarity,
                gain,
                color_a,
                color_b,
            } => Resolved::Noise {
                seed: *seed,
                frequency: *frequency,
                octaves: *octaves,
                lacunarity: *lacunarity,
                gain: *gain,
                color_a: *color_a,
                color_b: *color_b,
            },
            AlbedoKind::SplatMask { material, color } => {
                let splat = splat.expect("validated above");
                let mi = splat
                    .materials
                    .iter()
                    .position(|m| m == material)
                    .expect("validated above");
                Resolved::SplatMask(mi, *color)
            }
            AlbedoKind::Texture { .. } => {
                let tref = texture_ref_of(&layer.kind).expect("texture kind");
                let idx = textures
                    .iter()
                    .position(|t| t.name == tref.texture)
                    .expect("validated above");
                Resolved::TextureIndex(idx, tref)
            }
        };
        resolved.push((
            r,
            layer.opacity,
            layer.blend,
            layer.mask.clone(),
            layer.enabled,
        ));
    }

    // Roughness/normal textures resolved to indices.
    let rough_ref = config.roughness.texture.clone();
    let rough_idx = rough_ref
        .as_ref()
        .and_then(|t| textures.iter().position(|x| x.name == t.texture));
    let normal_ref = config.normal.texture.clone();
    let normal_idx = normal_ref
        .as_ref()
        .and_then(|t| textures.iter().position(|x| x.name == t.texture));

    let mask_lookup = |m: &LayerMask| -> Option<&[f32]> {
        match m {
            LayerMask::Mask { name } => masks.iter().find(|x| &x.name == name).map(|x| &x.data[..]),
            LayerMask::Splat { material } => {
                let s = splat?;
                let i = s.materials.iter().position(|x| x == material)?;
                Some(&s.weights[i][..])
            }
        }
    };
    let resolved_masks: Vec<Option<&[f32]>> = resolved
        .iter()
        .map(|(_, _, _, m, _)| match m {
            Some(m) => mask_lookup(m),
            None => None,
        })
        .collect();

    let mut albedo = vec![0u8; cells * 3];
    let mut roughness = vec![0.0f32; cells];
    let mut normal = vec![0u8; cells * 3];

    let base_color = |i: usize| -> [f32; 3] {
        if let Some(s) = splat {
            let n = s.materials.len();
            let mut sum = 0.0f32;
            for m in 0..n {
                sum += s.weights[m][i].clamp(0.0, 1.0);
            }
            if sum > 1e-12 {
                let mut rgb = [0.0f32; 3];
                for m in 0..n {
                    let wt = s.weights[m][i].clamp(0.0, 1.0) / sum;
                    let c = SplatMap::material_colour(m);
                    rgb[0] += c[0] as f32 / 255.0 * wt;
                    rgb[1] += c[1] as f32 / 255.0 * wt;
                    rgb[2] += c[2] as f32 / 255.0 * wt;
                }
                return rgb;
            }
        }
        [0.55, 0.53, 0.50]
    };

    let aspect_y = h as f32 / w as f32;
    let row_len = w * 3;
    albedo
        .par_chunks_mut(row_len)
        .zip(roughness.par_chunks_mut(w))
        .zip(normal.par_chunks_mut(row_len))
        .enumerate()
        .for_each(|(y, ((alb_row, rough_row), norm_row))| {
            let v = if h > 1 {
                y as f32 / (h - 1) as f32
            } else {
                0.5
            };
            for x in 0..w {
                let i = y * w + x;
                let u = if w > 1 {
                    x as f32 / (w - 1) as f32
                } else {
                    0.5
                };
                // Surface normal for triplanar weights.
                let xm = x.saturating_sub(1);
                let xp = (x + 1).min(w - 1);
                let ym = y.saturating_sub(1);
                let yp = (y + 1).min(h - 1);
                let hxm = hf.data[y * w + xm];
                let hxp = hf.data[y * w + xp];
                let hym = hf.data[ym * w + x];
                let hyp = hf.data[yp * w + x];
                let sx = ((xp - xm).max(1)) as f32;
                let sz = ((yp - ym).max(1)) as f32;
                let grad_x = (hxp - hxm) * height_scale / (sx * dx_m);
                let grad_z = (hyp - hym) * height_scale / (sz * dz_m);
                let nx = -grad_x;
                let nz = -grad_z;
                let inv = 1.0 / (nx * nx + 1.0 + nz * nz).sqrt();
                let normal_vec = [nx * inv, inv, nz * inv];
                let y_norm = hf.data[i] * height_scale / world;

                let mut col = base_color(i);

                // Slope in degrees for slope layers.
                let slope_deg = {
                    let gx = (hxp - hxm) / (sx * dx_m);
                    let gz = (hyp - hym) / (sz * dz_m);
                    (gx.hypot(gz) * height_scale).atan().to_degrees()
                };

                for (li, (r, opacity, blend, _mask, enabled)) in resolved.iter().enumerate() {
                    if !enabled {
                        continue;
                    }
                    let mask_v = resolved_masks[li].map(|m| m[i]).unwrap_or(1.0);
                    let alpha = (opacity * mask_v).clamp(0.0, 1.0);
                    if alpha <= 0.0 {
                        continue;
                    }
                    let (src, kind_mask) = match r {
                        Resolved::Colour(c) => (*c, 1.0),
                        Resolved::Slope(min_deg, max_deg, c) => {
                            let t = ((slope_deg - min_deg) / (max_deg - min_deg)).clamp(0.0, 1.0);
                            (*c, t)
                        }
                        Resolved::Height(low, high, c) => {
                            let t = ((hf.data[i] - low) / (high - low)).clamp(0.0, 1.0);
                            (*c, t)
                        }
                        Resolved::Noise {
                            seed,
                            frequency,
                            octaves,
                            lacunarity,
                            gain,
                            color_a,
                            color_b,
                        } => {
                            let n = fbm2(
                                u * frequency + 13.1,
                                v * aspect_y * frequency + 7.7,
                                *seed,
                                *octaves,
                                *lacunarity,
                                *gain,
                            );
                            let t = (0.5 + 0.5 * n).clamp(0.0, 1.0);
                            (
                                [
                                    color_a[0] + (color_b[0] - color_a[0]) * t,
                                    color_a[1] + (color_b[1] - color_a[1]) * t,
                                    color_a[2] + (color_b[2] - color_a[2]) * t,
                                ],
                                1.0,
                            )
                        }
                        Resolved::SplatMask(mi, c) => (
                            *c,
                            splat.expect("validated").weights[*mi][i].clamp(0.0, 1.0),
                        ),
                        Resolved::TextureIndex(ti, tref) => {
                            let tex = &textures[*ti];
                            let s = sample_ref(tex, tref, u, v, y_norm, normal_vec);
                            ([s[0], s[1], s[2]], 1.0)
                        }
                    };
                    let a = alpha * kind_mask;
                    for c in 0..3 {
                        col[c] = blend_channel(col[c], src[c], a, *blend);
                    }
                }

                alb_row[x * 3] = (col[0].clamp(0.0, 1.0) * 255.0).round() as u8;
                alb_row[x * 3 + 1] = (col[1].clamp(0.0, 1.0) * 255.0).round() as u8;
                alb_row[x * 3 + 2] = (col[2].clamp(0.0, 1.0) * 255.0).round() as u8;

                // Roughness.
                let mut r = config.roughness.base;
                if let (Some(ti), Some(tref)) = (rough_idx, &rough_ref) {
                    let s = sample_ref(&textures[ti], tref, u, v, y_norm, normal_vec);
                    let lum = 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2];
                    r += (lum - 0.5) * config.roughness.strength;
                }
                rough_row[x] = r.clamp(0.0, 1.0);

                // Normal.
                let mut nrm = [0.5f32, 0.5, 1.0];
                if let (Some(ti), Some(tref)) = (normal_idx, &normal_ref) {
                    let s = sample_ref(&textures[ti], tref, u, v, y_norm, normal_vec);
                    let st = config.normal.strength;
                    for c in 0..3 {
                        nrm[c] = (0.5 + (s[c] - 0.5) * st).clamp(0.0, 1.0);
                    }
                }
                norm_row[x * 3] = (nrm[0] * 255.0).round() as u8;
                norm_row[x * 3 + 1] = (nrm[1] * 255.0).round() as u8;
                norm_row[x * 3 + 2] = (nrm[2] * 255.0).round() as u8;
            }
        });

    Ok(BakedColor {
        width: w,
        height: h,
        albedo,
        roughness,
        normal,
    })
}

/// Convenience: source a colour layer from a [`MaskGenerator`]-style slope
/// mask is not needed here; smoothstep is re-exported for tests.
pub fn color_smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    smoothstep(edge0, edge1, x)
}
