//! CPU map generation and image/raw export.
//!
//! The GPU renderer in `terrane-render` is the showpiece for full 3D views.
//! These maps are the fast, deterministic 2D deliverables: 16-bit heightmaps,
//! hillshaded relief, colour maps, erosion maps, RAW and grayscale utilities.

use crate::heightfield::Heightfield;
use crate::noise::{fbm2, smoothstep};
use crate::palette as pal;
use crate::{Result, TerraneError};
use rayon::prelude::*;
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::Path;

/// 2D maps that can be exported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapKind {
    /// 16-bit grayscale heightmap.
    Height,
    /// 8-bit shaded relief.
    Shaded,
    /// 8-bit colour map.
    Colour,
    /// 8-bit RGB tangent-space normal map derived from heights.
    Normal,
    /// 8-bit flow accumulation map.
    Flow,
    /// 8-bit erosion map.
    Erosion,
    /// 8-bit deposition map.
    Deposition,
    /// 8-bit wetness map.
    Wetness,
    /// 8-bit sediment map (deposited material plus settled suspended fines).
    Sediment,
}

impl MapKind {
    /// Parse a map name. Accepts `colour` and `color`.
    pub fn parse(name: &str) -> Result<Self> {
        match name.to_ascii_lowercase().as_str() {
            "height" | "heightmap" | "height16" => Ok(MapKind::Height),
            "shaded" | "shade" | "relief" | "hillshade" => Ok(MapKind::Shaded),
            "colour" | "color" => Ok(MapKind::Colour),
            "normal" | "normalmap" | "normal_map" => Ok(MapKind::Normal),
            "flow" => Ok(MapKind::Flow),
            "erosion" => Ok(MapKind::Erosion),
            "deposition" => Ok(MapKind::Deposition),
            "wetness" | "wet" => Ok(MapKind::Wetness),
            "sediment" | "silt" => Ok(MapKind::Sediment),
            other => Err(TerraneError::Invalid(format!(
                "unknown map '{other}' (choose height, shaded, colour, normal, flow, erosion, deposition, wetness, sediment)"
            ))),
        }
    }

    /// Canonical map name.
    pub fn name(self) -> &'static str {
        match self {
            MapKind::Height => "height",
            MapKind::Shaded => "shaded",
            MapKind::Colour => "colour",
            MapKind::Normal => "normal",
            MapKind::Flow => "flow",
            MapKind::Erosion => "erosion",
            MapKind::Deposition => "deposition",
            MapKind::Wetness => "wetness",
            MapKind::Sediment => "sediment",
        }
    }
}

fn write_png(
    path: &Path,
    width: u32,
    height: u32,
    color: png::ColorType,
    bit_depth: png::BitDepth,
    data: &[u8],
) -> Result<()> {
    let file = File::create(path)?;
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(color);
    encoder.set_depth(bit_depth);
    encoder.set_compression(png::Compression::Default);
    let mut writer = encoder
        .write_header()
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    writer
        .write_image_data(data)
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    writer
        .finish()
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    Ok(())
}

/// Write an 8-bit grayscale PNG.
pub fn write_gray8(path: &Path, width: usize, height: usize, data: &[u8]) -> Result<()> {
    if data.len() != width * height {
        return Err(TerraneError::Invalid(format!(
            "gradient buffer has {} values, expected {}",
            data.len(),
            width * height
        )));
    }
    write_png(
        path,
        width as u32,
        height as u32,
        png::ColorType::Grayscale,
        png::BitDepth::Eight,
        data,
    )
}

/// Encode a 16-bit grayscale PNG from big-endian sample bytes into memory.
pub fn encode_gray16_be_png(width: usize, height: usize, data: &[u8]) -> Result<Vec<u8>> {
    if data.len() != width * height * 2 {
        return Err(TerraneError::Invalid(format!(
            "16-bit buffer has {} bytes, expected {}",
            data.len(),
            width * height * 2
        )));
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Sixteen);
        encoder.set_compression(png::Compression::Default);
        let mut writer = encoder
            .write_header()
            .map_err(|e| TerraneError::Png(format!("{e}")))?;
        writer
            .write_image_data(data)
            .map_err(|e| TerraneError::Png(format!("{e}")))?;
        writer
            .finish()
            .map_err(|e| TerraneError::Png(format!("{e}")))?;
    }
    Ok(out)
}

/// Encode 8-bit grayscale pixels as PNG bytes in memory.
pub fn encode_gray8_png(width: usize, height: usize, data: &[u8]) -> Result<Vec<u8>> {
    if data.len() != width * height {
        return Err(TerraneError::Invalid(format!(
            "8-bit grayscale buffer has {} values, expected {}",
            data.len(),
            width * height
        )));
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    writer
        .write_image_data(data)
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    writer
        .finish()
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    Ok(out)
}

/// Write a 16-bit grayscale PNG from big-endian sample bytes.
pub fn write_gray16_be(path: &Path, width: usize, height: usize, data: &[u8]) -> Result<()> {
    let bytes = encode_gray16_be_png(width, height, data)?;
    std::fs::write(path, bytes)?;
    Ok(())
}

/// Write an 8-bit RGBA PNG.
pub fn write_rgba8(path: &Path, width: usize, height: usize, data: &[u8]) -> Result<()> {
    if data.len() != width * height * 4 {
        return Err(TerraneError::Invalid(format!(
            "RGBA buffer has {} bytes, expected {}",
            data.len(),
            width * height * 4
        )));
    }
    write_png(
        path,
        width as u32,
        height as u32,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        data,
    )
}

/// Encode 8-bit RGBA pixels as PNG bytes in memory.
pub fn encode_rgba8_png(width: usize, height: usize, data: &[u8]) -> Result<Vec<u8>> {
    if data.len() != width * height * 4 {
        return Err(TerraneError::Invalid(format!(
            "RGBA buffer has {} bytes, expected {}",
            data.len(),
            width * height * 4
        )));
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    writer
        .write_image_data(data)
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    writer
        .finish()
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    Ok(out)
}

/// Encode 8-bit RGB pixels as PNG bytes in memory.
pub fn encode_rgb8_png(width: usize, height: usize, data: &[u8]) -> Result<Vec<u8>> {
    if data.len() != width * height * 3 {
        return Err(TerraneError::Invalid(format!(
            "RGB buffer has {} bytes, expected {}",
            data.len(),
            width * height * 3
        )));
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    writer
        .write_image_data(data)
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    writer
        .finish()
        .map_err(|e| TerraneError::Png(format!("{e}")))?;
    Ok(out)
}

/// Write an 8-bit RGB PNG.
pub fn write_rgb8(path: &Path, width: usize, height: usize, data: &[u8]) -> Result<()> {
    if data.len() != width * height * 3 {
        return Err(TerraneError::Invalid(format!(
            "RGB buffer has {} values, expected {}",
            data.len(),
            width * height * 3
        )));
    }
    write_png(
        path,
        width as u32,
        height as u32,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        data,
    )
}

/// Encode heights as 16-bit grayscale samples (0 is 0.0, 65535 is 1.0).
pub fn height_u16(hf: &Heightfield) -> Vec<u16> {
    hf.data
        .iter()
        .map(|&h| (h.clamp(0.0, 1.0) * 65535.0).round() as u16)
        .collect()
}

/// Write a 16-bit grayscale PNG heightmap.
pub fn save_heightmap_png(hf: &Heightfield, path: &Path) -> Result<()> {
    let vals = height_u16(hf);
    let mut bytes = Vec::with_capacity(vals.len() * 2);
    for v in vals {
        bytes.extend_from_slice(&v.to_be_bytes());
    }
    write_gray16_be(path, hf.width, hf.height, &bytes)
}

/// Write 16-bit little-endian raw samples (RGB16 / R16).
pub fn save_raw16(path: &Path, hf: &Heightfield) -> Result<()> {
    let vals = height_u16(hf);
    let file = File::create(path)?;
    let mut w = BufWriter::with_capacity(1 << 20, file);
    for v in vals {
        w.write_all(&v.to_le_bytes())?;
    }
    w.flush()?;
    Ok(())
}

/// Write 32-bit little-endian float samples (R32).
pub fn save_raw32(path: &Path, hf: &Heightfield) -> Result<()> {
    let file = File::create(path)?;
    let mut w = BufWriter::with_capacity(1 << 20, file);
    for v in &hf.data {
        w.write_all(&v.to_le_bytes())?;
    }
    w.flush()?;
    Ok(())
}

fn percentile_sorted(sorted: &[f32], pct: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let t = (pct / 100.0).clamp(0.0, 1.0) * (sorted.len() - 1) as f32;
    let lo = t.floor() as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    let f = t - lo as f32;
    sorted[lo] + (sorted[hi] - sorted[lo]) * f
}

fn high_percentile(values: &[f32], pct: f32) -> f32 {
    if values.is_empty() {
        return 1.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f32::total_cmp);
    percentile_sorted(&sorted, pct)
}

#[inline]
fn mix_f(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn to_u8(c: [f32; 3]) -> [u8; 3] {
    [
        (c[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (c[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

#[inline]
fn ramp(stops: &[([f32; 3], f32)], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    if t <= stops[0].1 {
        return stops[0].0;
    }
    for pair in stops.windows(2) {
        if t <= pair[1].1 {
            let span = (pair[1].1 - pair[0].1).max(1e-6);
            return mix_f(pair[0].0, pair[1].0, (t - pair[0].1) / span);
        }
    }
    stops[stops.len() - 1].0
}

fn flow_ramp() -> Vec<([f32; 3], f32)> {
    vec![
        (pal::rgb_f(pal::INK.rgb), 0.0),
        (pal::rgb_f(pal::DEEP.rgb), 0.25),
        (pal::rgb_f(pal::MERIDIAN.rgb), 0.62),
        (pal::rgb_f(pal::SHALLOW.rgb), 0.85),
        (pal::rgb_f(pal::SNOW.rgb), 1.0),
    ]
}

fn erosion_ramp() -> Vec<([f32; 3], f32)> {
    vec![
        (pal::rgb_f(pal::INK.rgb), 0.0),
        (pal::rgb_f(pal::ROCK_DARK.rgb), 0.3),
        (pal::rgb_f(pal::EROSION.rgb), 0.62),
        (pal::rgb_f(pal::AMBER.rgb), 0.85),
        (pal::rgb_f(pal::SAND.rgb), 1.0),
    ]
}

fn deposition_ramp() -> Vec<([f32; 3], f32)> {
    vec![
        (pal::rgb_f(pal::INK.rgb), 0.0),
        (pal::rgb_f(pal::ROCK_DARK.rgb), 0.3),
        (pal::rgb_f(pal::SEDIMENT.rgb), 0.7),
        (pal::rgb_f(pal::SAND.rgb), 0.9),
        (pal::rgb_f(pal::SNOW.rgb), 1.0),
    ]
}

fn wetness_ramp() -> Vec<([f32; 3], f32)> {
    vec![
        (pal::rgb_f(pal::INK.rgb), 0.0),
        (pal::rgb_f(pal::DEEP.rgb), 0.3),
        (pal::rgb_f(pal::WET.rgb), 0.6),
        (pal::rgb_f(pal::SHALLOW.rgb), 0.85),
        (pal::rgb_f(pal::SNOW.rgb), 1.0),
    ]
}

/// 8-bit grayscale value for a raw map channel (0..255), with log scaling for
/// flow and power scaling for erosion maps.
pub fn map_gray(hf: &Heightfield, kind: MapKind) -> Result<Vec<u8>> {
    let n = hf.cells();
    let values: Option<&[f32]> = match kind {
        MapKind::Flow => Some(&hf.maps.flow),
        MapKind::Erosion => Some(&hf.maps.erosion),
        MapKind::Deposition => Some(&hf.maps.deposition),
        MapKind::Wetness => Some(&hf.maps.wetness),
        MapKind::Sediment => {
            if hf.maps.sediment.len() == n {
                Some(&hf.maps.sediment)
            } else {
                return Err(TerraneError::MissingMaps(kind.name().to_string()));
            }
        }
        _ => None,
    };
    let Some(values) = values else {
        return Err(TerraneError::Invalid(format!(
            "map '{}' is not a scalar erosion map",
            kind.name()
        )));
    };
    if values.len() != n {
        return Err(TerraneError::MissingMaps(kind.name().to_string()));
    }
    let hi = high_percentile(values, 99.5).max(1e-12);
    Ok(values
        .iter()
        .map(|&v| {
            let t = (v / hi).clamp(0.0, 1.0);
            let t = match kind {
                MapKind::Flow => (1.0 + 9.0 * t).ln() / 10.0f32.ln(),
                MapKind::Wetness => t,
                _ => t.powf(0.6),
            };
            (t.clamp(0.0, 1.0) * 255.0).round() as u8
        })
        .collect())
}

/// RGB colour render of an erosion-related map using the Meridian ramps.
pub fn map_rgb(hf: &Heightfield, kind: MapKind) -> Result<Vec<u8>> {
    let n = hf.cells();
    let values: &[f32] = match kind {
        MapKind::Flow => &hf.maps.flow,
        MapKind::Erosion => &hf.maps.erosion,
        MapKind::Deposition => &hf.maps.deposition,
        MapKind::Wetness => &hf.maps.wetness,
        MapKind::Sediment => &hf.maps.sediment,
        _ => {
            return Err(TerraneError::Invalid(format!(
                "map '{}' has no RGB ramp",
                kind.name()
            )))
        }
    };
    if values.len() != n {
        return Err(TerraneError::MissingMaps(kind.name().to_string()));
    }
    let hi = high_percentile(values, 99.5).max(1e-12);
    let stops = match kind {
        MapKind::Flow => flow_ramp(),
        MapKind::Erosion => erosion_ramp(),
        MapKind::Deposition => deposition_ramp(),
        MapKind::Wetness => wetness_ramp(),
        MapKind::Sediment => deposition_ramp(),
        _ => unreachable!(),
    };
    let mut out = Vec::with_capacity(n * 3);
    for &v in values {
        let t = (v / hi).clamp(0.0, 1.0);
        let t = match kind {
            MapKind::Flow => ((1.0 + 9.0 * t).ln() / 10.0f32.ln()).powf(2.4),
            MapKind::Wetness => t.sqrt(),
            _ => t.powf(0.55),
        };
        let c = to_u8(ramp(&stops, t));
        out.extend_from_slice(&c);
    }
    Ok(out)
}

/// Compute slope (rise over run) and normal from the heightfield helpers.
#[inline]
fn surface_normal(
    hf: &Heightfield,
    x: usize,
    y: usize,
    dx_m: f32,
    dz_m: f32,
    exaggeration: f32,
) -> [f32; 3] {
    let xm = x.saturating_sub(1);
    let xp = (x + 1).min(hf.width - 1);
    let ym = y.saturating_sub(1);
    let yp = (y + 1).min(hf.height - 1);
    let span_x = ((xp - xm) as f32 * dx_m).max(1e-6);
    let span_z = ((yp - ym) as f32 * dz_m).max(1e-6);
    let dhdx = (hf.get(xp, y) - hf.get(xm, y)) * hf.meta.height_scale_m * exaggeration / span_x;
    let dhdz = (hf.get(x, yp) - hf.get(x, ym)) * hf.meta.height_scale_m * exaggeration / span_z;
    let len = (dhdx * dhdx + 1.0 + dhdz * dhdz).sqrt();
    [-dhdx / len, 1.0 / len, -dhdz / len]
}

/// Tangent-space normal map from the heightfield gradients, 8-bit RGB.
///
/// Encodes an OpenGL-convention normal map: R is +X (east), G is +Y (north,
/// image up), B is +Z (out of the surface). Flat ground is `(128, 128, 255)`.
/// `strength` exaggerates the height gradient (0 gives a flat map, 1 is
/// physical, larger values sharpen the relief).
pub fn normal_map(hf: &Heightfield, strength: f32) -> Result<Vec<u8>> {
    hf.validate()?;
    if !strength.is_finite() || !(0.0..=16.0).contains(&strength) {
        return Err(TerraneError::Invalid(format!(
            "normal strength must be between 0 and 16, got {strength}"
        )));
    }
    let w = hf.width;
    let h = hf.height;
    let dx_m = hf.meta.world_size_m / (w - 1).max(1) as f32;
    let dz_m = hf.meta.world_size_m / (h - 1).max(1) as f32;
    let mut out = vec![0u8; w * h * 3];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let n = surface_normal(hf, x, y, dx_m, dz_m, strength);
            // World: X east, Y up, Z south. Tangent: T +X, B north (-Z), N up.
            let tx = n[0];
            let ty = -n[2];
            let tz = n[1];
            // Normalize (surface_normal already unit length) and encode.
            let len = (tx * tx + ty * ty + tz * tz).sqrt().max(1e-6);
            let enc = |v: f32| ((v / len * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            let o = x * 3;
            row[o] = enc(tx);
            row[o + 1] = enc(ty);
            row[o + 2] = enc(tz);
        }
    });
    Ok(out)
}

/// Save a normal map PNG at the requested strength.
pub fn save_normal_map_png(hf: &Heightfield, path: &Path, strength: f32) -> Result<()> {
    let data = normal_map(hf, strength)?;
    write_rgb8(path, hf.width, hf.height, &data)
}

/// Sun direction unit vector from azimuth (degrees clockwise from north) and
/// altitude (degrees above the horizon).
pub fn sun_direction(azimuth_deg: f32, altitude_deg: f32) -> [f32; 3] {
    let az = azimuth_deg.to_radians();
    let alt = altitude_deg.to_radians();
    let ca = alt.cos();
    [ca * az.sin(), alt.sin(), -ca * az.cos()]
}

/// Compute shaded relief as 8-bit grayscale.
///
/// Uses Lambert lighting, sky ambient, local curvature occlusion and a grid
/// raymarch toward the sun for cast shadows.
pub fn shaded_relief(
    hf: &Heightfield,
    sun_azimuth_deg: f32,
    sun_altitude_deg: f32,
    exaggeration: f32,
) -> Result<Vec<u8>> {
    hf.validate()?;
    let w = hf.width;
    let h = hf.height;
    let dx_m = hf.meta.world_size_m / (w - 1).max(1) as f32;
    let dz_m = hf.meta.world_size_m / (h - 1).max(1) as f32;
    let light = sun_direction(sun_azimuth_deg, sun_altitude_deg);
    let tan_alt = light[1].max(0.02) / (light[0] * light[0] + light[2] * light[2]).sqrt().max(1e-4);
    let step_px = (w as f32 / 256.0).max(1.0);
    let steps = 40usize;
    let mut out = vec![0u8; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, cell) in row.iter_mut().enumerate() {
            let n = surface_normal(hf, x, y, dx_m, dz_m, exaggeration);
            let ndl = (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]).max(0.0);
            let curvature = {
                let c = hf.get(x, y);
                let avg = (hf.get(x.saturating_sub(1), y)
                    + hf.get((x + 1).min(w - 1), y)
                    + hf.get(x, y.saturating_sub(1))
                    + hf.get(x, (y + 1).min(h - 1)))
                    * 0.25;
                c - avg
            };
            let ao = (1.0 - (curvature * 60.0).clamp(-0.25, 0.55)).clamp(0.35, 1.0);
            // Cast shadow: step toward the sun on the grid.
            let mut occl = 0.0f32;
            let horiz = (light[0] * light[0] + light[2] * light[2]).sqrt().max(1e-4);
            let dir_x = light[0] / horiz;
            let dir_y = light[2] / horiz;
            for s in 1..=steps {
                let dist = s as f32 * step_px;
                let px = x as f32 + dir_x * dist;
                let py = y as f32 + dir_y * dist;
                let pxi = px.round() as isize;
                let pyi = py.round() as isize;
                if pxi < 0 || pyi < 0 || pxi >= w as isize || pyi >= h as isize {
                    break;
                }
                let terrain = (hf.get(pxi as usize, pyi as usize) - hf.get(x, y))
                    * hf.meta.height_scale_m
                    * exaggeration;
                let ray = tan_alt * dist * dx_m;
                let gap = terrain - ray;
                if gap > 0.0 {
                    occl = occl.max((gap / (dist * dx_m * 0.12 + 1.0)).clamp(0.0, 1.0));
                }
            }
            let shadow = (1.0 - occl).clamp(0.0, 1.0);
            let ambient = 0.1 + 0.16 * (0.5 + 0.5 * n[1]);
            let value = ambient + 0.92 * ndl * shadow;
            let value = (value * ao).clamp(0.0, 1.0);
            *cell = (value.powf(0.9) * 255.0).round() as u8;
        }
    });
    Ok(out)
}

/// Compute the colour map as 8-bit RGB.
///
/// Colours use the Meridian palette: water, sand, grass, forest, rock and snow,
/// tinted by erosion, sediment and wetness maps, then lit with a north-west sun.
pub fn colour_map(hf: &Heightfield) -> Result<Vec<u8>> {
    hf.validate()?;
    let w = hf.width;
    let h = hf.height;
    let cells = w * h;
    let dx_m = hf.meta.world_size_m / (w - 1).max(1) as f32;
    let dz_m = hf.meta.world_size_m / (h - 1).max(1) as f32;
    let light = sun_direction(315.0, 42.0);
    let sea = hf.meta.sea_level();
    let maps = hf.maps.filled(cells);
    let flow_hi = high_percentile(&maps.flow, 99.0).max(1e-12);
    let ero_hi = high_percentile(&maps.erosion, 99.0).max(1e-12);
    let dep_hi = high_percentile(&maps.deposition, 99.0).max(1e-12);
    let sea_m = sea;
    let mut out = vec![0u8; cells * 3];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            let i = y * w + x;
            let hv = hf.data[i];
            let n = surface_normal(hf, x, y, dx_m, dz_m, 1.0);
            let slope = (1.0 - n[1]).clamp(0.0, 1.0);
            let slope_norm = (1.0 - n[1]).acos() / std::f32::consts::FRAC_PI_2;
            let u = x as f32 / (w - 1).max(1) as f32;
            let v = y as f32 / (h - 1).max(1) as f32;
            let jitter = fbm2(
                u * 9.0 + 2.0,
                v * 9.0 + 5.0,
                hf.meta.seed ^ 0x321,
                3,
                2.0,
                0.5,
            ) * 0.035;
            let curvature = {
                let avg = (hf.get(x.saturating_sub(1), y)
                    + hf.get((x + 1).min(w - 1), y)
                    + hf.get(x, y.saturating_sub(1))
                    + hf.get(x, (y + 1).min(h - 1)))
                    * 0.25;
                hv - avg
            };
            let mut c = if hv < sea_m && sea_m > 0.0 {
                let depth = ((sea_m - hv) / sea_m.max(1e-6)).clamp(0.0, 1.0);
                mix_f(
                    pal::rgb_f(pal::SHALLOW.rgb),
                    pal::rgb_f(pal::DEEP.rgb),
                    (depth * 1.35).powf(0.8),
                )
            } else {
                let above = hv - sea_m.min(hv);
                let span = (1.0 - sea_m).max(1e-6);
                let e = (above / span).clamp(0.0, 1.0);
                let sand_line = 0.035;
                let mut col = if e < sand_line && slope_norm < 0.32 {
                    mix_f(
                        pal::rgb_f(pal::SAND.rgb),
                        pal::rgb_f(pal::GRASS.rgb),
                        smoothstep(0.012, 0.04, e + jitter * 0.3),
                    )
                } else {
                    let grass = pal::rgb_f(pal::GRASS.rgb);
                    let forest = pal::rgb_f(pal::FOREST.rgb);
                    let rock = pal::rgb_f(pal::ROCK.rgb);
                    let rock_dark = pal::rgb_f(pal::ROCK_DARK.rgb);
                    let snow = pal::rgb_f(pal::SNOW.rgb);
                    let veg = mix_f(grass, forest, smoothstep(0.08, 0.42, e + jitter));
                    let rock_line = 0.46 + jitter * 1.6 + slope_norm * 0.35;
                    let mut col = mix_f(
                        veg,
                        mix_f(rock, rock_dark, smoothstep(0.35, 0.8, slope_norm)),
                        smoothstep(rock_line - 0.12, rock_line + 0.12, e),
                    );
                    let steep = smoothstep(0.24, 0.62, slope_norm);
                    col = mix_f(
                        col,
                        mix_f(rock, rock_dark, smoothstep(0.25, 0.7, slope_norm)),
                        steep * 0.85,
                    );
                    let snow_line = 0.72 + jitter * 1.2 - (1.0 - slope_norm) * 0.06;
                    let snow_m = smoothstep(snow_line - 0.07, snow_line + 0.05, e)
                        * (1.0 - smoothstep(0.55, 0.85, slope_norm));
                    col = mix_f(col, snow, snow_m);
                    col
                };
                let dep = (maps.deposition[i] / dep_hi).clamp(0.0, 1.0).powf(0.6);
                col = mix_f(col, pal::rgb_f(pal::SEDIMENT.rgb), dep * 0.45);
                let ero = (maps.erosion[i] / ero_hi).clamp(0.0, 1.0).powf(0.6);
                col = mix_f(col, pal::rgb_f(pal::EROSION.rgb), ero * 0.28);
                let wet = maps.wetness[i].clamp(0.0, 1.0) * 0.18;
                col = mix_f(col, pal::rgb_f(pal::WET.rgb), wet);
                let flow = ((1.0 + 9.0 * (maps.flow[i] / flow_hi).clamp(0.0, 1.0)).ln()
                    / 10.0f32.ln())
                .powf(2.4)
                    * 0.4;
                col = mix_f(col, pal::rgb_f(pal::FLOW.rgb), flow * (1.0 - slope * 0.5));
                // Extra deterministic micro detail.
                let detail =
                    1.0 + fbm2(u * 60.0, v * 60.0, hf.meta.seed ^ 0x77, 2, 2.0, 0.5) * 0.06;
                let _ = slope;
                [col[0] * detail, col[1] * detail, col[2] * detail]
            };
            let ndl = (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]).max(0.0);
            let sky = 0.5 + 0.5 * n[1];
            let ao = (1.0 - (curvature * 45.0).clamp(-0.2, 0.45)).clamp(0.45, 1.0);
            let shade = ((0.34 + 0.2 * sky + 0.72 * ndl).clamp(0.0, 1.25)) * ao;
            if hv < sea_m && sea_m > 0.0 {
                let sparkle = ndl.powf(12.0) * 0.35;
                c = [
                    c[0] * (0.8 + 0.35 * shade),
                    c[1] * (0.85 + 0.3 * shade),
                    c[2] * (0.9 + 0.3 * shade),
                ];
                c = [c[0] + sparkle, c[1] + sparkle, c[2] + sparkle];
            } else {
                c = [c[0] * shade, c[1] * shade, c[2] * shade];
            }
            let rgb = to_u8(c);
            row[x * 3..x * 3 + 3].copy_from_slice(&rgb);
        }
    });
    Ok(out)
}

/// Render any map kind to an 8-bit image buffer plus colour type.
pub fn render_map(hf: &Heightfield, kind: MapKind, rgb_derivatives: bool) -> Result<(u8, Vec<u8>)> {
    // Returns (channels: 1 or 3, bytes).
    match kind {
        MapKind::Shaded => {
            let data = shaded_relief(hf, 315.0, 42.0, 1.0)?;
            Ok((1, data))
        }
        MapKind::Colour => Ok((3, colour_map(hf)?)),
        MapKind::Normal => Ok((3, normal_map(hf, 1.0)?)),
        MapKind::Flow
        | MapKind::Erosion
        | MapKind::Deposition
        | MapKind::Wetness
        | MapKind::Sediment => {
            if rgb_derivatives {
                Ok((3, map_rgb(hf, kind)?))
            } else {
                Ok((1, map_gray(hf, kind)?))
            }
        }
        MapKind::Height => {
            let g = map_gray_from_heights(hf);
            Ok((1, g))
        }
    }
}

fn map_gray_from_heights(hf: &Heightfield) -> Vec<u8> {
    hf.data
        .iter()
        .map(|&h| (h.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect()
}

/// 16-bit grayscale value for a scalar map (0..65535, big-endian bytes).
///
/// Height uses the normalized heightfield directly. Shaded, flow, erosion,
/// deposition, sediment and wetness are normalized by their 99.5th percentile
/// so the full 16-bit range is used. Colour and normal maps have no 16-bit
/// grayscale form and return an error.
pub fn map_gray16(hf: &Heightfield, kind: MapKind) -> Result<Vec<u8>> {
    let n = hf.cells();
    let values: &[f32] = match kind {
        MapKind::Flow => &hf.maps.flow,
        MapKind::Erosion => &hf.maps.erosion,
        MapKind::Deposition => &hf.maps.deposition,
        MapKind::Wetness => &hf.maps.wetness,
        MapKind::Sediment => &hf.maps.sediment,
        MapKind::Height => &hf.data,
        MapKind::Shaded => {
            let shaded = shaded_relief(hf, 315.0, 42.0, 1.0)?;
            let mut out = Vec::with_capacity(n * 2);
            for v in shaded {
                let u = (v as u16) * 257;
                out.extend_from_slice(&u.to_be_bytes());
            }
            return Ok(out);
        }
        MapKind::Colour | MapKind::Normal => {
            return Err(TerraneError::Invalid(format!(
                "map '{}' has no 16-bit grayscale form (choose height, shaded, flow, erosion, deposition, wetness or sediment)",
                kind.name()
            )));
        }
    };
    if values.len() != n {
        return Err(TerraneError::MissingMaps(kind.name().to_string()));
    }
    let (scale, log_flow) = if kind == MapKind::Height {
        (1.0f32, false)
    } else {
        (high_percentile(values, 99.5).max(1e-12), true)
    };
    let mut out = Vec::with_capacity(n * 2);
    for &v in values {
        let mut t = (v / scale).clamp(0.0, 1.0);
        if log_flow && kind == MapKind::Flow {
            t = (1.0 + 9.0 * t).ln() / 10.0f32.ln();
        }
        let u = (t.clamp(0.0, 1.0) * 65535.0).round() as u16;
        out.extend_from_slice(&u.to_be_bytes());
    }
    Ok(out)
}

/// Save a scalar map as a 16-bit grayscale PNG (big-endian samples).
pub fn save_map_png16(hf: &Heightfield, kind: MapKind, path: &Path) -> Result<()> {
    let data = map_gray16(hf, kind)?;
    write_gray16_be(path, hf.width, hf.height, &data)
}

/// Save a 2D map as PNG. Height is written as 16-bit grayscale; shaded is
/// 8-bit grayscale; colour is 8-bit RGB; derivative maps are 8-bit RGB ramps
/// when `rgb_derivatives` is true, else 8-bit grayscale.
pub fn save_map_png(
    hf: &Heightfield,
    kind: MapKind,
    path: &Path,
    rgb_derivatives: bool,
) -> Result<()> {
    if kind == MapKind::Height {
        return save_heightmap_png(hf, path);
    }
    let (channels, data) = render_map(hf, kind, rgb_derivatives)?;
    if channels == 3 {
        write_rgb8(path, hf.width, hf.height, &data)
    } else {
        write_gray8(path, hf.width, hf.height, &data)
    }
}

/// Load any PNG as RGBA8 pixels, expanding grayscale, grayscale-alpha, RGB and
/// palette images as needed.
pub fn load_png_rgba(path: &Path) -> Result<(usize, usize, Vec<u8>)> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    load_png_rgba_bytes(&bytes)
}

/// Decode any PNG byte slice as RGBA8 pixels (same rules as `load_png_rgba`).
pub fn load_png_rgba_bytes(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder
        .read_info()
        .map_err(|e| TerraneError::Png(format!("cannot read PNG: {e}")))?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| TerraneError::Png(format!("cannot decode PNG: {e}")))?;
    let w = info.width as usize;
    let h = info.height as usize;
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return Err(TerraneError::Invalid(format!(
            "texture PNG has unsupported size {w}x{h}"
        )));
    }
    let data = &buf[..info.buffer_size()];
    let channels = info.color_type.samples();
    let depth = info.bit_depth as usize;
    let bytes_per_sample = depth / 8;
    if depth != 8 && depth != 16 {
        return Err(TerraneError::Png(format!(
            "unsupported PNG bit depth {depth}"
        )));
    }
    let row_bytes = w * channels * bytes_per_sample;
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let base = y * row_bytes + x * channels * bytes_per_sample;
            // For 16-bit samples the high byte is the 8-bit approximation.
            let sample = |c: usize| -> u8 { data[base + c * bytes_per_sample] };
            let o = (y * w + x) * 4;
            match channels {
                1 => {
                    let g = sample(0);
                    out[o] = g;
                    out[o + 1] = g;
                    out[o + 2] = g;
                    out[o + 3] = 255;
                }
                2 => {
                    let g = sample(0);
                    out[o] = g;
                    out[o + 1] = g;
                    out[o + 2] = g;
                    out[o + 3] = sample(1);
                }
                3 => {
                    out[o] = sample(0);
                    out[o + 1] = sample(1);
                    out[o + 2] = sample(2);
                    out[o + 3] = 255;
                }
                _ => {
                    out[o] = sample(0);
                    out[o + 1] = sample(1);
                    out[o + 2] = sample(2);
                    out[o + 3] = sample(3);
                }
            }
        }
    }
    Ok((w, h, out))
}

/// Load a grayscale hardness map from PNG (8 or 16 bit, gray, RGB or RGBA).
///
/// Values are normalized to `[0, 1]`. Dimensions must match the heightfield.
pub fn load_hardness_png(path: &Path, expected_w: usize, expected_h: usize) -> Result<Vec<f32>> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|e| TerraneError::Png(format!("cannot read hardness PNG: {e}")))?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| TerraneError::Png(format!("cannot decode hardness PNG: {e}")))?;
    let w = info.width as usize;
    let h = info.height as usize;
    if w != expected_w || h != expected_h {
        return Err(TerraneError::Invalid(format!(
            "hardness PNG is {w}x{h}, but the heightfield is {expected_w}x{expected_h}"
        )));
    }
    let data = &buf[..info.buffer_size()];
    let channels = info.color_type.samples();
    let depth = info.bit_depth as usize;
    let bytes_per_sample = depth / 8;
    let row_bytes = w * channels * bytes_per_sample;
    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let base = y * row_bytes + x * channels * bytes_per_sample;
            let value = if depth == 16 {
                let hi = data[base] as u16;
                let lo = data[base + 1] as u16;
                ((hi << 8) | lo) as f32 / 65535.0
            } else {
                data[base] as f32 / 255.0
            };
            out[y * w + x] = value.clamp(0.0, 1.0);
        }
    }
    Ok(out)
}
