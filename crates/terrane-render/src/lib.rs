//! Heads-free wgpu renderer for Terrane heightfields.
//!
//! Everything renders offscreen into an RGBA8 texture, so it works on a server
//! or CI machine with no display and no window system (llvmpipe / lavapipe).
//! The terrain shader does a heightfield raymarch from an orbiting camera,
//! soft self-shadows toward the sun, horizon-based ambient occlusion, and
//! palette-based materials (rock, grass, sand, snow, sediment, water).

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::borrow::Cow;
use std::path::Path;
use terrane_core::{Heightfield, Result as CoreResult};
use wgpu::util::DeviceExt;

pub mod farm;
pub mod live;

pub use farm::{render_tile_farm, TileFarmOptions, TileFarmReport, TileFarmTile};
pub use live::LiveTerrain;

const TERRAIN_SHADER: &str = include_str!("terrain.wgsl");
const WIRE_SHADER: &str = include_str!("wire.wgsl");
const OBJECT_SHADER: &str = include_str!("object.wgsl");

/// Backend selection for the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderBackend {
    /// Let wgpu choose (Vulkan first, then GL).
    Auto,
    /// Vulkan only.
    Vulkan,
    /// OpenGL / GLES only.
    Gl,
}

/// Render style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    /// Full material colour with water, sediment, erosion and flow.
    Colour,
    /// Monochrome clay-style shaded relief.
    Shaded,
    /// Mesh wireframe with depth, one line per grid cell edge.
    Wireframe,
}

/// Baked material channels at grid resolution: albedo (RGB8), roughness
/// (`0..=1` per cell) and a tangent-space normal map (RGB8).
///
/// Each channel is optional: `has_albedo`, `has_roughness` and `has_normal`
/// select which channels the renderer blends into the shaded surface. Grid
/// width and height must match the heightfield.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialMaps {
    /// Grid width.
    pub width: usize,
    /// Grid height.
    pub height: usize,
    /// Row-major RGB8 albedo, length `width * height * 3`.
    pub albedo: Vec<u8>,
    /// Row-major roughness in `0..=1`, length `width * height`.
    pub roughness: Vec<f32>,
    /// Row-major RGB8 tangent-space normal map, length `width * height * 3`.
    pub normal: Vec<u8>,
    /// Blend the albedo channel.
    pub has_albedo: bool,
    /// Blend the roughness channel.
    pub has_roughness: bool,
    /// Blend the normal channel.
    pub has_normal: bool,
}

impl MaterialMaps {
    /// Build material maps from a core [`terrane_core::BakedColor`].
    pub fn from_baked(
        baked: &terrane_core::BakedColor,
        has_albedo: bool,
        has_roughness: bool,
        has_normal: bool,
    ) -> Result<Self> {
        let maps = MaterialMaps {
            width: baked.width,
            height: baked.height,
            albedo: baked.albedo.clone(),
            roughness: baked.roughness.clone(),
            normal: baked.normal.clone(),
            has_albedo,
            has_roughness,
            has_normal,
        };
        maps.validate()?;
        Ok(maps)
    }

    /// Validate dimensions, buffer lengths and roughness ranges.
    pub fn validate(&self) -> Result<()> {
        if self.width == 0 || self.height == 0 {
            return Err(RenderError::Invalid(format!(
                "material maps have invalid size {}x{}",
                self.width, self.height
            )));
        }
        let cells = self
            .width
            .checked_mul(self.height)
            .ok_or_else(|| RenderError::Invalid("material map size overflow".to_string()))?;
        let rgb = cells
            .checked_mul(3)
            .ok_or_else(|| RenderError::Invalid("material map size overflow".to_string()))?;
        for (label, len, present) in [
            ("albedo", self.albedo.len(), self.has_albedo),
            ("normal", self.normal.len(), self.has_normal),
        ] {
            if present && len != rgb {
                return Err(RenderError::Invalid(format!(
                    "material {label} map has {len} values, expected {rgb} for {}x{}",
                    self.width, self.height
                )));
            }
            if !present && len != 0 && len != rgb {
                return Err(RenderError::Invalid(format!(
                    "material {label} map has {len} values, expected 0 or {rgb}"
                )));
            }
        }
        if self.has_roughness && self.roughness.len() != cells {
            return Err(RenderError::Invalid(format!(
                "material roughness map has {} values, expected {cells} for {}x{}",
                self.roughness.len(),
                self.width,
                self.height
            )));
        }
        if !self.has_roughness && !self.roughness.is_empty() && self.roughness.len() != cells {
            return Err(RenderError::Invalid(format!(
                "material roughness map has {} values, expected 0 or {cells}",
                self.roughness.len()
            )));
        }
        if self.has_roughness {
            if let Some((i, v)) = self
                .roughness
                .iter()
                .enumerate()
                .find(|(_, v)| !v.is_finite() || **v < 0.0 || **v > 1.0)
            {
                return Err(RenderError::Invalid(format!(
                    "material roughness at cell {i} must be finite and between 0 and 1, got {v}"
                )));
            }
        }
        Ok(())
    }

    /// Channel bitmask for the shader: 1 albedo, 2 roughness, 4 normal.
    pub fn flags(&self) -> u32 {
        (self.has_albedo as u32)
            | ((self.has_roughness as u32) << 1)
            | ((self.has_normal as u32) << 2)
    }
}

/// One placed mesh object prepared for the offline renderer.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderObject {
    /// Object name (for diagnostics).
    pub name: String,
    /// Vertices in centred render coordinates: terrain spans `-world/2..world/2`
    /// in X and Z, +Y up, metres.
    pub vertices: Vec<[f32; 3]>,
    /// Triangle vertex indices into `vertices`.
    pub triangles: Vec<[u32; 3]>,
    /// Base surface colour in sRGB (`0..=1`).
    pub color: [f32; 3],
}

/// Convert project mesh objects to renderer objects with deterministic
/// material colours. The meshes come from `terrane_core::render_meshes`.
pub fn objects_from_meshes(
    hf: &Heightfield,
    objects: &[terrane_core::MeshObject],
) -> CoreResult<Vec<RenderObject>> {
    const PALETTE: [[f32; 3]; 8] = [
        [0.78, 0.66, 0.50],
        [0.56, 0.38, 0.24],
        [0.45, 0.50, 0.55],
        [0.72, 0.38, 0.24],
        [0.80, 0.78, 0.70],
        [0.25, 0.42, 0.30],
        [0.76, 0.62, 0.32],
        [0.55, 0.55, 0.52],
    ];
    let meshes = terrane_core::render_meshes(hf, objects)?;
    Ok(meshes
        .into_iter()
        .enumerate()
        .map(|(i, m)| RenderObject {
            name: m.name,
            vertices: m.vertices,
            triangles: m.triangles,
            color: PALETTE[i % PALETTE.len()],
        })
        .collect())
}

/// All camera, lighting and render settings.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderOptions {
    /// Output width in pixels.
    pub width: u32,
    /// Output height in pixels.
    pub height: u32,
    /// Render style.
    pub mode: RenderMode,
    /// Camera compass azimuth in degrees (180 looks from the south).
    pub azimuth: f32,
    /// Camera elevation above the horizon in degrees.
    pub elevation: f32,
    /// Zoom factor; 1 fits the whole terrain, 2.5 is a close-up.
    pub zoom: f32,
    /// Target X in normalized terrain coordinates (0 to 1).
    pub target_x: f32,
    /// Target Z in normalized terrain coordinates (0 to 1).
    pub target_z: f32,
    /// Target height in normalized units; `None` picks 38% of the terrain max.
    pub target_height: Option<f32>,
    /// Vertical field of view in degrees.
    pub fov_deg: f32,
    /// Sun azimuth in degrees (compass: 0 north, 90 east, 270 west).
    pub sun_azimuth: f32,
    /// Sun altitude above the horizon in degrees.
    pub sun_altitude: f32,
    /// Vertical exaggeration multiplier for heights.
    pub exaggeration: f32,
    /// Show the sea plane when sea level is above zero.
    pub show_water: bool,
    /// Mesh vertex stride for wireframe mode; `None` picks an automatic stride.
    pub wire_stride: Option<usize>,
    /// Exposure multiplier before tone mapping.
    pub exposure: f32,
    /// Haze amount (0 to 1).
    pub haze: f32,
    /// Backend selection.
    pub backend: RenderBackend,
    /// Optional baked material channels (albedo, roughness, normal) blended
    /// into the surface shading. `None` keeps the built-in palette materials.
    pub material: Option<MaterialMaps>,
    /// Mesh objects rendered in Colour and Shaded modes with depth testing
    /// against the terrain. Ignored in wireframe mode.
    pub objects: Vec<RenderObject>,
    /// Selected mesh object name. The live editor viewport draws a bounding
    /// box outline and axis gizmo around this object; offline renders ignore it.
    pub selected_object: Option<String>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            width: 1280,
            height: 800,
            mode: RenderMode::Colour,
            azimuth: 205.0,
            elevation: 30.0,
            zoom: 1.0,
            target_x: 0.5,
            target_z: 0.5,
            target_height: None,
            fov_deg: 40.0,
            sun_azimuth: 295.0,
            sun_altitude: 30.0,
            exaggeration: 1.0,
            show_water: true,
            wire_stride: None,
            exposure: 1.0,
            haze: 0.35,
            backend: RenderBackend::Auto,
            material: None,
            objects: Vec::new(),
            selected_object: None,
        }
    }
}

impl RenderOptions {
    /// Validate option ranges with clear messages.
    pub fn validate(&self) -> CoreResult<()> {
        let invalid = |m: String| terrane_core::TerraneError::Invalid(m);
        if self.width < 16 || self.height < 16 {
            return Err(invalid(format!(
                "render size {}x{} is too small (minimum 16x16)",
                self.width, self.height
            )));
        }
        if self.width > 16384 || self.height > 16384 {
            return Err(invalid(format!(
                "render size {}x{} is too large (maximum 16384x16384)",
                self.width, self.height
            )));
        }
        if !self.elevation.is_finite() || self.elevation < -5.0 || self.elevation > 89.0 {
            return Err(invalid(format!(
                "camera elevation must be between -5 and 89 degrees, got {}",
                self.elevation
            )));
        }
        if !self.azimuth.is_finite() {
            return Err(invalid("camera azimuth must be finite".to_string()));
        }
        if !self.zoom.is_finite() || self.zoom <= 0.0 || self.zoom > 100.0 {
            return Err(invalid(format!(
                "zoom must be greater than 0 and at most 100, got {}",
                self.zoom
            )));
        }
        if !self.fov_deg.is_finite() || self.fov_deg < 10.0 || self.fov_deg > 120.0 {
            return Err(invalid(format!(
                "fov_deg must be between 10 and 120, got {}",
                self.fov_deg
            )));
        }
        if !self.sun_altitude.is_finite() || self.sun_altitude < 1.0 || self.sun_altitude > 89.0 {
            return Err(invalid(format!(
                "sun_altitude must be between 1 and 89 degrees, got {}",
                self.sun_altitude
            )));
        }
        if !self.sun_azimuth.is_finite() {
            return Err(invalid("sun_azimuth must be finite".to_string()));
        }
        if !self.exaggeration.is_finite() || self.exaggeration <= 0.0 || self.exaggeration > 20.0 {
            return Err(invalid(format!(
                "exaggeration must be greater than 0 and at most 20, got {}",
                self.exaggeration
            )));
        }
        if !self.exposure.is_finite() || self.exposure <= 0.0 || self.exposure > 20.0 {
            return Err(invalid(format!(
                "exposure must be greater than 0 and at most 20, got {}",
                self.exposure
            )));
        }
        if !self.haze.is_finite() || !(0.0..=1.0).contains(&self.haze) {
            return Err(invalid(format!(
                "haze must be between 0 and 1, got {}",
                self.haze
            )));
        }
        if !(0.0..=1.0).contains(&self.target_x) || !(0.0..=1.0).contains(&self.target_z) {
            return Err(invalid(
                "target_x and target_z must be between 0 and 1".to_string(),
            ));
        }
        if let Some(s) = self.wire_stride {
            if s == 0 {
                return Err(invalid("wire_stride must be at least 1".to_string()));
            }
        }
        if let Some(m) = &self.material {
            m.validate().map_err(|e| invalid(e.to_string()))?;
        }
        for (oi, o) in self.objects.iter().enumerate() {
            let label = if o.name.is_empty() {
                format!("object {oi}")
            } else {
                format!("object '{}'", o.name)
            };
            if o.vertices.is_empty() || o.triangles.is_empty() {
                return Err(invalid(format!(
                    "{label} needs at least one vertex and one triangle"
                )));
            }
            if let Some((vi, _)) = o
                .vertices
                .iter()
                .enumerate()
                .find(|(_, v)| v.iter().any(|c| !c.is_finite()))
            {
                return Err(invalid(format!(
                    "{label} vertex {vi} has a non-finite coordinate"
                )));
            }
            if o.color.iter().any(|c| !c.is_finite()) {
                return Err(invalid(format!("{label} colour is not finite")));
            }
            for (ti, t) in o.triangles.iter().enumerate() {
                if let Some(&idx) = t.iter().find(|&&i| i as usize >= o.vertices.len()) {
                    return Err(invalid(format!(
                        "{label} triangle {ti} references vertex {idx}, but there are {} vertices",
                        o.vertices.len()
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Error from the renderer.
#[derive(Debug)]
pub enum RenderError {
    /// Invalid option or input data.
    Invalid(String),
    /// No suitable wgpu adapter was found.
    NoAdapter(String),
    /// wgpu device or surface error.
    Gpu(String),
    /// File write failure.
    Io(std::io::Error),
    /// PNG encoding failure.
    Png(String),
    /// Core validation failure.
    Core(terrane_core::TerraneError),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::Invalid(m) => write!(f, "invalid render option: {m}"),
            RenderError::NoAdapter(m) => write!(f, "no usable graphics adapter: {m}"),
            RenderError::Gpu(m) => write!(f, "GPU error: {m}"),
            RenderError::Io(e) => write!(f, "I/O error: {e}"),
            RenderError::Png(m) => write!(f, "PNG error: {m}"),
            RenderError::Core(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for RenderError {}

impl From<std::io::Error> for RenderError {
    fn from(e: std::io::Error) -> Self {
        RenderError::Io(e)
    }
}

impl From<terrane_core::TerraneError> for RenderError {
    fn from(e: terrane_core::TerraneError) -> Self {
        RenderError::Core(e)
    }
}

/// Result alias for the renderer.
pub type Result<T> = std::result::Result<T, RenderError>;

/// A rendered image in RGBA8.
#[derive(Clone, Debug)]
pub struct RenderedImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Row-major RGBA8 pixels.
    pub rgba: Vec<u8>,
    /// Graphics adapter name reported by wgpu (for example `llvmpipe`).
    pub adapter: String,
    /// Backend name (`Vulkan`, `Gl`, ...).
    pub backend: String,
    /// Driver name reported by wgpu (for example `llvmpipe` or `Mesa`).
    pub driver: String,
    /// Driver version or info string reported by wgpu.
    pub driver_info: String,
}

impl RenderedImage {
    /// Save the image as an 8-bit RGB PNG.
    pub fn save_png(&self, path: &Path) -> Result<()> {
        let file = std::fs::File::create(path)?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Default);
        let mut writer = encoder
            .write_header()
            .map_err(|e| RenderError::Png(e.to_string()))?;
        let mut rgb = Vec::with_capacity(self.rgba.len() / 4 * 3);
        for px in self.rgba.chunks_exact(4) {
            rgb.extend_from_slice(&px[..3]);
        }
        writer
            .write_image_data(&rgb)
            .map_err(|e| RenderError::Png(e.to_string()))?;
        writer
            .finish()
            .map_err(|e| RenderError::Png(e.to_string()))?;
        Ok(())
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TerrainUniform {
    pos: [f32; 4],
    forward: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    sun: [f32; 4],
    params: [f32; 4],
    params2: [f32; 4],
    bg_top: [f32; 4],
    bg_bottom: [f32; 4],
    grid: [f32; 4],
    flags: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct WireUniform {
    view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    params: [f32; 4],
    color_low: [f32; 4],
    color_high: [f32; 4],
    color_bg: [f32; 4],
}

fn try_request(backends: wgpu::Backends) -> Result<(wgpu::Device, wgpu::Queue, wgpu::AdapterInfo)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .ok_or_else(|| {
        RenderError::NoAdapter(
            "wgpu found no adapter. On a headless Linux machine install Mesa Vulkan drivers (lavapipe) and set VK_ICD_FILENAMES to lvp_icd.json".to_string(),
        )
    })?;
    let info = adapter.get_info();
    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("terrane"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        },
        None,
    ))
    .map_err(|e| RenderError::Gpu(format!("cannot create device: {e}")))?;
    Ok((device, queue, info))
}

fn request_device(
    backend: RenderBackend,
) -> Result<(wgpu::Device, wgpu::Queue, wgpu::AdapterInfo)> {
    match backend {
        RenderBackend::Auto => {
            let native = wgpu::Backends::VULKAN | wgpu::Backends::METAL | wgpu::Backends::DX12;
            match try_request(native) {
                Ok(v) => Ok(v),
                Err(_) => try_request(wgpu::Backends::GL),
            }
        }
        RenderBackend::Vulkan => try_request(wgpu::Backends::VULKAN),
        RenderBackend::Gl => try_request(wgpu::Backends::GL),
    }
}

/// Query the graphics adapter that would be used, without rendering.
pub fn probe_adapter(backend: RenderBackend) -> Result<(String, String)> {
    let (_, _, info) = request_device(backend)?;
    Ok((info.name, format!("{:?}", info.backend)))
}

pub(crate) fn percentile_high(values: &[f32], pct: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f32::total_cmp);
    let t = ((pct / 100.0).clamp(0.0, 1.0) * (sorted.len() - 1) as f32).round() as usize;
    sorted[t]
}

pub(crate) fn normalize_maps(hf: &Heightfield) -> Vec<f32> {
    let cells = hf.cells();
    let maps = hf.maps.filled(cells);
    let ero_hi = percentile_high(&maps.erosion, 99.5).max(1e-12);
    let dep_hi = percentile_high(&maps.deposition, 99.5).max(1e-12);
    let flow_hi = percentile_high(&maps.flow, 99.5).max(1e-12);
    let mut out = Vec::with_capacity(cells * 4);
    for i in 0..cells {
        let ero = (maps.erosion[i] / ero_hi).clamp(0.0, 1.0).powf(0.6);
        let dep = (maps.deposition[i] / dep_hi).clamp(0.0, 1.0).powf(0.6);
        let flow = ((1.0 + 9.0 * (maps.flow[i] / flow_hi).clamp(0.0, 1.0)).ln() / 10.0f32.ln())
            .clamp(0.0, 1.0);
        let wet = maps.wetness[i].clamp(0.0, 1.0);
        out.extend_from_slice(&[ero, dep, flow, wet]);
    }
    out
}

pub(crate) fn base_colour(c: [u8; 3]) -> [f32; 4] {
    // Convert sRGB palette colours to linear floats for the shader.
    let l = |v: u8| -> f32 {
        let s = v as f32 / 255.0;
        s.powf(2.2)
    };
    [l(c[0]), l(c[1]), l(c[2]), 1.0]
}

/// Render a heightfield offscreen.
pub fn render_heightfield(hf: &Heightfield, opts: &RenderOptions) -> Result<RenderedImage> {
    opts.validate()
        .map_err(|e| RenderError::Invalid(e.to_string()))?;
    hf.validate()?;
    if hf.width < 2 || hf.height < 2 {
        return Err(RenderError::Invalid(
            "heightfield is too small to render".to_string(),
        ));
    }
    if let Some(m) = &opts.material {
        m.validate()?;
        if m.width != hf.width || m.height != hf.height {
            return Err(RenderError::Invalid(format!(
                "material maps are {}x{}, but the heightfield is {}x{}",
                m.width, m.height, hf.width, hf.height
            )));
        }
    }
    let (device, queue, info) = request_device(opts.backend)?;

    let (min_h, max_h) = hf.min_max();
    let exag = opts.exaggeration;
    let height_scale_eff = hf.meta.height_scale_m * exag;
    let sea_norm = hf.meta.sea_level();
    let sea_y = sea_norm * height_scale_eff;
    let max_y =
        (max_h.max(if opts.show_water { sea_norm } else { min_h })).max(0.05) * height_scale_eff;
    let world = hf.meta.world_size_m;

    // An island (most of the border below sea level) gets an open sea to the
    // horizon; closed terrains keep a water plane that matches the tile.
    let mut border_cells = 0usize;
    let mut border_under = 0usize;
    for x in 0..hf.width {
        for y in [0, hf.height - 1] {
            border_cells += 1;
            if hf.get(x, y) <= sea_norm + 0.01 {
                border_under += 1;
            }
        }
    }
    for y in 1..hf.height.saturating_sub(1) {
        for x in [0, hf.width - 1] {
            border_cells += 1;
            if hf.get(x, y) <= sea_norm + 0.01 {
                border_under += 1;
            }
        }
    }
    let open_sea = opts.show_water
        && sea_norm > 0.01
        && border_cells > 0
        && (border_under as f32 / border_cells as f32) > 0.75;

    // Camera.
    let tx = (opts.target_x - 0.5) * world;
    let tz = (opts.target_z - 0.5) * world;
    let target_y = match opts.target_height {
        Some(h) => h * height_scale_eff,
        None => 0.38 * max_h.max(0.1) * height_scale_eff,
    };
    let target = Vec3::new(tx, target_y, tz);
    let az = opts.azimuth.to_radians();
    let el = opts.elevation.to_radians();
    let dist = world * 1.3 / opts.zoom;
    let eye = target + Vec3::new(az.sin() * el.cos(), el.sin(), -az.cos() * el.cos()) * dist;
    let forward = (target - eye).normalize();
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward).normalize();
    let tan_half = (opts.fov_deg.to_radians() * 0.5).tan();
    let aspect = opts.width as f32 / opts.height as f32;

    let sun_az = opts.sun_azimuth.to_radians();
    let sun_alt = opts.sun_altitude.to_radians();
    let sun_dir = Vec3::new(
        sun_alt.cos() * sun_az.sin(),
        sun_alt.sin(),
        -sun_alt.cos() * sun_az.cos(),
    )
    .normalize();

    let image_width = opts.width;
    let image_height = opts.height;
    let adapter_name = info.name.clone();
    let backend_name = format!("{:?}", info.backend);
    let driver_name = info.driver.clone();
    let driver_info = info.driver_info.clone();

    if opts.mode == RenderMode::Wireframe {
        let image = render_wireframe(
            &device,
            &queue,
            hf,
            opts,
            eye,
            target,
            height_scale_eff,
            world,
        )?;
        return Ok(RenderedImage {
            width: image_width,
            height: image_height,
            rgba: image,
            adapter: adapter_name,
            backend: backend_name,
            driver: driver_name,
            driver_info,
        });
    }

    // Uniform buffer.
    let uniform = TerrainUniform {
        pos: [eye.x, eye.y, eye.z, tan_half],
        forward: [forward.x, forward.y, forward.z, aspect],
        right: [right.x, right.y, right.z, image_width as f32],
        up: [up.x, up.y, up.z, image_height as f32],
        sun: [sun_dir.x, sun_dir.y, sun_dir.z, opts.exposure],
        params: [world, height_scale_eff, sea_y, max_y],
        params2: [
            exag,
            if opts.mode == RenderMode::Shaded {
                1.0
            } else {
                0.0
            },
            if opts.show_water { 1.0 } else { 0.0 },
            opts.haze,
        ],
        bg_top: base_colour([0x0C, 0x1E, 0x2E]),
        bg_bottom: base_colour([0x5D, 0x83, 0x96]),
        grid: [
            hf.width as f32,
            hf.height as f32,
            if hf.maps.is_empty() { 0.0 } else { 1.0 },
            if open_sea { 1.0 } else { 0.0 },
        ],
        flags: [
            0.0,
            opts.material
                .as_ref()
                .map(|m| m.flags() as f32)
                .unwrap_or(0.0),
            world * 0.01,
            world * 30.0,
        ],
    };

    let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("terrain uniform"),
        contents: bytemuck::bytes_of(&uniform),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });

    // Textures.
    let height_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("heightfield"),
        size: wgpu::Extent3d {
            width: hf.width as u32,
            height: hf.height as u32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let height_bytes: &[u8] = bytemuck::cast_slice(&hf.data);
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture: &height_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        height_bytes,
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: Some(hf.width as u32 * 4),
            rows_per_image: Some(hf.height as u32),
        },
        wgpu::Extent3d {
            width: hf.width as u32,
            height: hf.height as u32,
            depth_or_array_layers: 1,
        },
    );

    let map_data = normalize_maps(hf);
    let data_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("erosion maps"),
        size: wgpu::Extent3d {
            width: hf.width as u32,
            height: hf.height as u32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture: &data_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&map_data),
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: Some(hf.width as u32 * 16),
            rows_per_image: Some(hf.height as u32),
        },
        wgpu::Extent3d {
            width: hf.width as u32,
            height: hf.height as u32,
            depth_or_array_layers: 1,
        },
    );

    let height_view = height_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let data_view = data_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let (albedo_tex, rough_tex, normal_tex) =
        create_material_textures(&device, &queue, opts.material.as_ref(), hf.width, hf.height);
    let albedo_view = albedo_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let rough_view = rough_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let normal_view = normal_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("terrain shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(TERRAIN_SHADER)),
    });

    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("terrain bind group layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("terrain bind group"),
        layout: &bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&height_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&data_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&albedo_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&rough_view),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&normal_view),
            },
        ],
    });

    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("terrain pipeline layout"),
        bind_group_layouts: &[&bgl],
        push_constant_ranges: &[],
    });

    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("terrain pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: "vs_main",
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: "fs_main",
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Always,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
    });

    // Object pipeline and vertex buffer (flat-shaded triangles with per-vertex
    // colour, sharing the terrain camera and depth buffer).
    #[repr(C)]
    #[derive(Clone, Copy, Pod, Zeroable)]
    struct ObjVertex {
        pos: [f32; 3],
        normal: [f32; 3],
        color: [f32; 3],
    }
    #[repr(C)]
    #[derive(Clone, Copy, Pod, Zeroable)]
    struct ObjectUniform {
        view_proj: [[f32; 4]; 4],
        eye: [f32; 4],
        sun: [f32; 4],
        misc: [f32; 4],
    }
    let objects_present = !opts.objects.is_empty();
    let mut obj_state: Option<(Option<wgpu::BindGroup>, wgpu::BindGroupLayout)> = None;
    let mut obj_pipeline_opt: Option<wgpu::RenderPipeline> = None;
    let mut obj_vertex_buf_opt: Option<wgpu::Buffer> = None;
    let mut obj_vertex_count = 0u32;
    if objects_present {
        let mut verts: Vec<ObjVertex> = Vec::new();
        for o in &opts.objects {
            for t in &o.triangles {
                let a = o.vertices[t[0] as usize];
                let b = o.vertices[t[1] as usize];
                let c = o.vertices[t[2] as usize];
                let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let nx = u[1] * v[2] - u[2] * v[1];
                let ny = u[2] * v[0] - u[0] * v[2];
                let nz = u[0] * v[1] - u[1] * v[0];
                let len = (nx * nx + ny * ny + nz * nz).sqrt();
                let n = if len > 1e-12 {
                    [nx / len, ny / len, nz / len]
                } else {
                    [0.0, 1.0, 0.0]
                };
                for p in [a, b, c] {
                    verts.push(ObjVertex {
                        pos: p,
                        normal: n,
                        color: o.color,
                    });
                }
            }
        }
        obj_vertex_count = verts.len() as u32;
        obj_vertex_buf_opt = Some(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("object vertices"),
                contents: bytemuck::cast_slice(&verts),
                usage: wgpu::BufferUsages::VERTEX,
            }),
        );
        let proj = Mat4::perspective_rh(
            opts.fov_deg.to_radians(),
            aspect,
            world * 0.01,
            world * 30.0,
        );
        let view = Mat4::look_at_rh(eye, target, Vec3::Y);
        let obj_uniform = ObjectUniform {
            view_proj: (proj * view).to_cols_array_2d(),
            eye: [eye.x, eye.y, eye.z, world],
            sun: [sun_dir.x, sun_dir.y, sun_dir.z, opts.exposure],
            misc: [opts.haze, 0.0, 0.0, 0.0],
        };
        let obj_uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("object uniform"),
            contents: bytemuck::bytes_of(&obj_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let obj_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("object shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(OBJECT_SHADER)),
        });
        let obj_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("object bind group layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let obj_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("object pipeline layout"),
            bind_group_layouts: &[&obj_bgl],
            push_constant_ranges: &[],
        });
        let obj_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("object pipeline"),
            layout: Some(&obj_layout),
            vertex: wgpu::VertexState {
                module: &obj_shader,
                entry_point: "vs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<ObjVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 0,
                            shader_location: 0,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 12,
                            shader_location: 1,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 24,
                            shader_location: 2,
                        },
                    ],
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &obj_shader,
                entry_point: "fs_main",
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        let obj_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("object bind group"),
            layout: &obj_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: obj_uniform_buf.as_entire_binding(),
            }],
        });
        // Store the bind group in a thread-local-free way: keep it alongside
        // the pipeline in an option tuple below.
        obj_pipeline_opt = Some(obj_pipeline);
        // Bind group lifetime must outlive the pass; leak-free storage via
        // a Vec kept in this scope.
        let obj_bind_group = Some(obj_bind_group);
        // Keep variables alive by shadowing into an options tuple used later.
        obj_state = Some((obj_bind_group, obj_bgl));
    }

    let out_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("render output"),
        size: wgpu::Extent3d {
            width: image_width,
            height: image_height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("terrain depth"),
        size: wgpu::Extent3d {
            width: image_width,
            height: image_height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("terrain encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("terrain pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &out_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.043,
                        g: 0.086,
                        b: 0.125,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.draw(0..3, 0..1);
        if let (Some(obj_pipe), Some((Some(obj_bg), _)), Some(vb)) = (
            obj_pipeline_opt.as_ref(),
            obj_state.as_ref(),
            obj_vertex_buf_opt.as_ref(),
        ) {
            pass.set_pipeline(obj_pipe);
            pass.set_bind_group(0, obj_bg, &[]);
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.draw(0..obj_vertex_count, 0..1);
        }
    }

    let rgba = copy_texture_out(
        &device,
        &queue,
        encoder,
        &out_tex,
        image_width,
        image_height,
    )?;
    Ok(RenderedImage {
        width: image_width,
        height: image_height,
        rgba,
        adapter: adapter_name,
        backend: backend_name,
        driver: driver_name,
        driver_info,
    })
}

/// Create the three material channel textures. When maps is `None` or a
/// channel is absent, a 1x1 neutral dummy texture is created so the bind
/// group layout stays fixed.
pub(crate) fn create_material_textures(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    maps: Option<&MaterialMaps>,
    width: usize,
    height: usize,
) -> (wgpu::Texture, wgpu::Texture, wgpu::Texture) {
    let size = wgpu::Extent3d {
        width: width as u32,
        height: height as u32,
        depth_or_array_layers: 1,
    };
    let tex = |label: &str, format: wgpu::TextureFormat| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    };
    let albedo_tex = tex("material albedo", wgpu::TextureFormat::Rgba8Unorm);
    let rough_tex = tex("material roughness", wgpu::TextureFormat::R32Float);
    let normal_tex = tex("material normal", wgpu::TextureFormat::Rgba8Unorm);
    write_material_textures(
        queue,
        &albedo_tex,
        &rough_tex,
        &normal_tex,
        maps,
        width,
        height,
    );
    (albedo_tex, rough_tex, normal_tex)
}

/// Upload material channel data, filling absent channels with neutral values.
pub(crate) fn write_material_textures(
    queue: &wgpu::Queue,
    albedo_tex: &wgpu::Texture,
    rough_tex: &wgpu::Texture,
    normal_tex: &wgpu::Texture,
    maps: Option<&MaterialMaps>,
    width: usize,
    height: usize,
) {
    let cells = width * height;
    let extent = wgpu::Extent3d {
        width: width as u32,
        height: height as u32,
        depth_or_array_layers: 1,
    };
    let mut albedo = Vec::with_capacity(cells * 4);
    let mut normal = Vec::with_capacity(cells * 4);
    let mut rough = vec![0.0f32; cells];
    let use_albedo = maps.map(|m| m.has_albedo).unwrap_or(false);
    let use_rough = maps.map(|m| m.has_roughness).unwrap_or(false);
    let use_normal = maps.map(|m| m.has_normal).unwrap_or(false);
    for (i, r) in rough.iter_mut().enumerate() {
        if use_albedo {
            let m = maps.unwrap();
            albedo.extend_from_slice(&[
                m.albedo[i * 3],
                m.albedo[i * 3 + 1],
                m.albedo[i * 3 + 2],
                255,
            ]);
        } else {
            albedo.extend_from_slice(&[255, 255, 255, 255]);
        }
        if use_normal {
            let m = maps.unwrap();
            normal.extend_from_slice(&[
                m.normal[i * 3],
                m.normal[i * 3 + 1],
                m.normal[i * 3 + 2],
                255,
            ]);
        } else {
            normal.extend_from_slice(&[128, 128, 255, 255]);
        }
        if use_rough {
            *r = maps.unwrap().roughness[i];
        }
    }
    let write = |tex: &wgpu::Texture, data: &[u8], bpp: u32| {
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(width as u32 * bpp),
                rows_per_image: Some(height as u32),
            },
            extent,
        );
    };
    write(albedo_tex, &albedo, 4);
    write(rough_tex, bytemuck::cast_slice(&rough), 4);
    write(normal_tex, &normal, 4);
}

fn copy_texture_out(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mut encoder: wgpu::CommandEncoder,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<Vec<u8>> {
    let bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = bytes_per_row.div_ceil(align) * align;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: padded as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::ImageCopyTexture {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::ImageCopyBuffer {
            buffer: &buffer,
            layout: wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(Some(encoder.finish()));
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv()
        .map_err(|e| RenderError::Gpu(format!("readback channel closed: {e}")))?
        .map_err(|e| RenderError::Gpu(format!("buffer map failed: {e}")))?;
    let mapped = slice.get_mapped_range();
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height as usize {
        let start = row * padded as usize;
        out.extend_from_slice(&mapped[start..start + bytes_per_row as usize]);
    }
    drop(mapped);
    buffer.unmap();
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn render_wireframe(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    hf: &Heightfield,
    opts: &RenderOptions,
    eye: Vec3,
    target: Vec3,
    height_scale_eff: f32,
    world: f32,
) -> Result<Vec<u8>> {
    let w = hf.width;
    let h = hf.height;
    let stride = opts
        .wire_stride
        .unwrap_or_else(|| terrane_core::mesh_stride(w, h, 220));
    let mut xs: Vec<usize> = (0..w).step_by(stride).collect();
    if *xs.last().unwrap_or(&0) != w - 1 {
        xs.push(w - 1);
    }
    let mut ys: Vec<usize> = (0..h).step_by(stride).collect();
    if *ys.last().unwrap_or(&0) != h - 1 {
        ys.push(h - 1);
    }
    let cols = xs.len();
    let rows = ys.len();
    let dx = world / (w - 1).max(1) as f32;
    let dz = world / (h - 1).max(1) as f32;

    #[repr(C)]
    #[derive(Clone, Copy, Pod, Zeroable)]
    struct WireVertex {
        pos: [f32; 3],
        height: f32,
    }
    let vertex_at = |ix: usize, iy: usize| -> WireVertex {
        let x = ix as f32 * dx - world * 0.5;
        let z = iy as f32 * dz - world * 0.5;
        let hn = hf.data[iy * w + ix];
        WireVertex {
            pos: [x, hn * height_scale_eff, z],
            height: hn,
        }
    };
    let mut verts: Vec<WireVertex> =
        Vec::with_capacity((cols * (rows - 1) + (cols - 1) * rows) * 2);
    for &iy in &ys {
        for pair in xs.windows(2) {
            verts.push(vertex_at(pair[0], iy));
            verts.push(vertex_at(pair[1], iy));
        }
    }
    for pair in ys.windows(2) {
        for &ix in &xs {
            verts.push(vertex_at(ix, pair[0]));
            verts.push(vertex_at(ix, pair[1]));
        }
    }
    let vertex_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("wire vertices"),
        contents: bytemuck::cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX,
    });

    let aspect = opts.width as f32 / opts.height as f32;
    let proj = Mat4::perspective_rh(
        opts.fov_deg.to_radians(),
        aspect,
        world * 0.01,
        world * 30.0,
    );
    let view = Mat4::look_at_rh(eye, target, Vec3::Y);
    let view_proj = proj * view;
    let uniform = WireUniform {
        view_proj: view_proj.to_cols_array_2d(),
        eye: [eye.x, eye.y, eye.z, 1.0],
        params: [world, opts.haze, opts.width as f32, opts.height as f32],
        color_low: base_colour(terrane_core::palette::MERIDIAN.rgb),
        color_high: base_colour(terrane_core::palette::SNOW.rgb),
        color_bg: base_colour(terrane_core::palette::INK.rgb),
    };
    let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("wire uniform"),
        contents: bytemuck::bytes_of(&uniform),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("wire shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(WIRE_SHADER)),
    });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("wire bind group layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("wire bind group"),
        layout: &bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform_buf.as_entire_binding(),
        }],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("wire pipeline layout"),
        bind_group_layouts: &[&bgl],
        push_constant_ranges: &[],
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("wire pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: "vs_main",
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<WireVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute {
                        offset: 0,
                        shader_location: 0,
                        format: wgpu::VertexFormat::Float32x3,
                    },
                    wgpu::VertexAttribute {
                        offset: 12,
                        shader_location: 1,
                        format: wgpu::VertexFormat::Float32,
                    },
                ],
            }],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: "fs_main",
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::LineList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: true,
            depth_compare: wgpu::CompareFunction::Less,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
    });

    let out_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("wire output"),
        size: wgpu::Extent3d {
            width: opts.width,
            height: opts.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("wire depth"),
        size: wgpu::Extent3d {
            width: opts.width,
            height: opts.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("wire encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("wire pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &out_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.043,
                        g: 0.086,
                        b: 0.125,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_vertex_buffer(0, vertex_buf.slice(..));
        pass.draw(0..verts.len() as u32, 0..1);
    }
    copy_texture_out(device, queue, encoder, &out_tex, opts.width, opts.height)
}

/// Render and save a PNG in one call.
pub fn render_to_png(hf: &Heightfield, opts: &RenderOptions, path: &Path) -> Result<RenderedImage> {
    let image = render_heightfield(hf, opts)?;
    image.save_png(path)?;
    Ok(image)
}
