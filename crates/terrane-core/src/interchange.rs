//! Interchange exports: 16-bit and 32-bit float OpenEXR, 16-bit and 32-bit
//! float TIFF, and GeoTIFF-style georeferenced TIFF.
//!
//! Everything here is written directly as bytes with no GPU and no external
//! library. Only uncompressed scanline OpenEXR (half or float samples, NO
//! compression) and uncompressed little-endian classic TIFF (strips with one
//! row per strip, 16-bit unsigned or 32-bit IEEE float samples) are written.

use crate::maps::{self, MapKind};
use crate::{Heightfield, Result, TerraneError};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

/// Raster interchange format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RasterFormat {
    /// OpenEXR, 16-bit half float samples, uncompressed scanlines.
    Exr16,
    /// OpenEXR, 32-bit float samples, uncompressed scanlines.
    Exr32,
    /// Classic TIFF, 16-bit unsigned integer samples.
    Tiff16,
    /// Classic TIFF, 32-bit IEEE float samples.
    Tiff32,
    /// GeoTIFF-style TIFF, 16-bit unsigned integer samples with geo tags.
    GeoTiff16,
    /// GeoTIFF-style TIFF, 32-bit IEEE float samples with geo tags.
    GeoTiff32,
}

impl RasterFormat {
    /// Parse a CLI / MCP format name.
    pub fn parse(name: &str) -> Result<Self> {
        match name.to_ascii_lowercase().as_str() {
            "exr16" | "exr-half" | "exr_half" => Ok(RasterFormat::Exr16),
            "exr32" | "exr" | "exr-float" | "exr_float" => Ok(RasterFormat::Exr32),
            "tiff16" | "tif16" => Ok(RasterFormat::Tiff16),
            "tiff32" | "tif32" | "tif" => Ok(RasterFormat::Tiff32),
            "geotiff16" | "geotif16" => Ok(RasterFormat::GeoTiff16),
            "geotiff32" | "geotiff" | "geotif" => Ok(RasterFormat::GeoTiff32),
            other => Err(TerraneError::Invalid(format!(
                "unknown raster format '{other}' (choose exr16, exr32, tiff16, tiff32, geotiff16, geotiff32)"
            ))),
        }
    }

    /// Canonical format name.
    pub fn name(self) -> &'static str {
        match self {
            RasterFormat::Exr16 => "exr16",
            RasterFormat::Exr32 => "exr32",
            RasterFormat::Tiff16 => "tiff16",
            RasterFormat::Tiff32 => "tiff32",
            RasterFormat::GeoTiff16 => "geotiff16",
            RasterFormat::GeoTiff32 => "geotiff32",
        }
    }

    /// True for the GeoTIFF-style variants.
    pub fn is_georeferenced(self) -> bool {
        matches!(self, RasterFormat::GeoTiff16 | RasterFormat::GeoTiff32)
    }
}

/// Georeferencing written to GeoTIFF-style files.
///
/// The projection is user-defined (GTModelTypeGeoKey 1 with
/// ProjectedCSTypeGeoKey 32767) with metre linear units, a pixel-is-area
/// raster, a top-left tiepoint at `(origin_x, origin_y)` and positive
/// `pixel_size_x` / `pixel_size_y` in metres. The pixel scale tag stores the
/// positive Y scale; the Y axis of raster rows runs south, as the GeoTIFF
/// model requires.
#[derive(Clone, Debug, PartialEq)]
pub struct GeoRef {
    /// Easting of the top-left pixel corner in metres.
    pub origin_x: f64,
    /// Northing of the top-left pixel corner in metres.
    pub origin_y: f64,
    /// Pixel width in metres.
    pub pixel_size_x: f64,
    /// Pixel height in metres.
    pub pixel_size_y: f64,
    /// Human readable citation stored in GeoAsciiParamsTag.
    pub citation: String,
}

impl GeoRef {
    /// Build georeferencing from heightfield metadata.
    ///
    /// `pixel_size` is in metres; when `None`, `world_size_m / width` is used.
    pub fn from_heightfield(
        hf: &Heightfield,
        origin_x: f64,
        origin_y: f64,
        pixel_size: Option<f64>,
    ) -> Result<Self> {
        let px = match pixel_size {
            Some(v) => v,
            None => hf.meta.world_size_m as f64 / hf.width as f64,
        };
        let py = match pixel_size {
            Some(v) => v,
            None => hf.meta.world_size_m as f64 / hf.height as f64,
        };
        if !px.is_finite() || px <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "pixel size must be a positive finite number, got {px}"
            )));
        }
        if !py.is_finite() || py <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "pixel size must be a positive finite number, got {py}"
            )));
        }
        if !origin_x.is_finite() || !origin_y.is_finite() {
            return Err(TerraneError::Invalid(
                "georeference origin must be finite".to_string(),
            ));
        }
        Ok(GeoRef {
            origin_x,
            origin_y,
            pixel_size_x: px,
            pixel_size_y: py,
            citation: format!("Terrane local metres: {}", hf.meta.name),
        })
    }
}

/// What a raster export wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct RasterInfo {
    /// Canonical format name.
    pub format: &'static str,
    /// Canonical map name.
    pub map: &'static str,
    /// Pixel width.
    pub width: usize,
    /// Pixel height.
    pub height: usize,
    /// Number of samples per pixel (1 grayscale, 3 RGB).
    pub channels: usize,
    /// Sample storage description.
    pub sample: &'static str,
    /// True when GeoTIFF-style geo tags were written.
    pub georeferenced: bool,
    /// Number of bytes written.
    pub bytes: u64,
}

/// Extract floating-point channel planes for a map.
///
/// Returns `(channel_names, planes)` where each plane has `width * height`
/// values in row-major order. Height and the derivative maps use raw values
/// (height in normalized grid units, derivatives as stored by erosion).
/// Shaded and colour maps use the 8-bit map values scaled to `0..1`.
pub fn map_planes(hf: &Heightfield, kind: MapKind) -> Result<(Vec<&'static str>, Vec<Vec<f32>>)> {
    map_planes_with_normal_strength(hf, kind, 1.0)
}

/// Extract floating-point channel planes for a map, using `normal_strength`
/// for the derived normal map.
pub fn map_planes_with_normal_strength(
    hf: &Heightfield,
    kind: MapKind,
    normal_strength: f32,
) -> Result<(Vec<&'static str>, Vec<Vec<f32>>)> {
    let cells = hf.cells();
    match kind {
        MapKind::Height => Ok((vec!["Y"], vec![hf.data.clone()])),
        MapKind::Shaded => {
            let shaded = maps::shaded_relief(hf, 315.0, 42.0, 1.0)?;
            let plane: Vec<f32> = shaded.iter().map(|&v| v as f32 / 255.0).collect();
            Ok((
                vec!["R", "G", "B"],
                vec![plane.clone(), plane.clone(), plane],
            ))
        }
        MapKind::Colour => {
            let rgb = maps::colour_map(hf)?;
            if rgb.len() != cells * 3 {
                return Err(TerraneError::Invalid(
                    "colour map has an unexpected length".to_string(),
                ));
            }
            let mut r = Vec::with_capacity(cells);
            let mut g = Vec::with_capacity(cells);
            let mut b = Vec::with_capacity(cells);
            for px in rgb.chunks_exact(3) {
                r.push(px[0] as f32 / 255.0);
                g.push(px[1] as f32 / 255.0);
                b.push(px[2] as f32 / 255.0);
            }
            Ok((vec!["R", "G", "B"], vec![r, g, b]))
        }
        MapKind::Normal => {
            let rgb = maps::normal_map(hf, normal_strength)?;
            if rgb.len() != cells * 3 {
                return Err(TerraneError::Invalid(
                    "normal map has an unexpected length".to_string(),
                ));
            }
            let mut r = Vec::with_capacity(cells);
            let mut g = Vec::with_capacity(cells);
            let mut b = Vec::with_capacity(cells);
            for px in rgb.chunks_exact(3) {
                r.push(px[0] as f32 / 255.0);
                g.push(px[1] as f32 / 255.0);
                b.push(px[2] as f32 / 255.0);
            }
            Ok((vec!["R", "G", "B"], vec![r, g, b]))
        }
        MapKind::Flow
        | MapKind::Erosion
        | MapKind::Deposition
        | MapKind::Wetness
        | MapKind::Sediment => {
            let values: &[f32] = match kind {
                MapKind::Flow => &hf.maps.flow,
                MapKind::Erosion => &hf.maps.erosion,
                MapKind::Deposition => &hf.maps.deposition,
                MapKind::Wetness => &hf.maps.wetness,
                MapKind::Sediment => &hf.maps.sediment,
                _ => unreachable!(),
            };
            if values.len() != cells {
                return Err(TerraneError::MissingMaps(kind.name().to_string()));
            }
            Ok((vec!["Y"], vec![values.to_vec()]))
        }
    }
}

/// Write a raster interchange file. The file is written without a GPU.
pub fn write_raster(
    path: &Path,
    hf: &Heightfield,
    format: RasterFormat,
    kind: MapKind,
    georef: Option<GeoRef>,
) -> Result<RasterInfo> {
    write_raster_with_normal_strength(path, hf, format, kind, georef, 1.0)
}

/// Write a raster interchange file with a normal-map strength for
/// `MapKind::Normal`. The file is written without a GPU.
pub fn write_raster_with_normal_strength(
    path: &Path,
    hf: &Heightfield,
    format: RasterFormat,
    kind: MapKind,
    georef: Option<GeoRef>,
    normal_strength: f32,
) -> Result<RasterInfo> {
    hf.validate()?;
    if format.is_georeferenced() && georef.is_none() {
        return Err(TerraneError::Invalid(
            "georeferencing is required for GeoTIFF export".to_string(),
        ));
    }
    if matches!(format, RasterFormat::Tiff16 | RasterFormat::GeoTiff16)
        && kind != MapKind::Height
        && kind != MapKind::Shaded
        && kind != MapKind::Colour
        && kind != MapKind::Normal
    {
        return Err(TerraneError::Invalid(format!(
            "16-bit TIFF supports height, shaded, colour and normal maps; map '{}' needs tiff32 or geotiff32",
            kind.name()
        )));
    }
    let (channels, planes) = map_planes_with_normal_strength(hf, kind, normal_strength)?;
    let info_common = |sample: &'static str, nch: usize| RasterInfo {
        format: format.name(),
        map: kind.name(),
        width: hf.width,
        height: hf.height,
        channels: nch,
        sample,
        georeferenced: format.is_georeferenced(),
        bytes: 0,
    };
    match format {
        RasterFormat::Exr16 | RasterFormat::Exr32 => {
            let half = format == RasterFormat::Exr16;
            let bytes = write_exr(path, hf, kind, &channels, &planes, half, georef.as_ref())?;
            let mut info = info_common(if half { "float16" } else { "float32" }, channels.len());
            info.bytes = bytes;
            Ok(info)
        }
        RasterFormat::Tiff16 | RasterFormat::Tiff32 => {
            let float = format == RasterFormat::Tiff32;
            if !float
                && kind != MapKind::Height
                && kind != MapKind::Shaded
                && kind != MapKind::Colour
                && kind != MapKind::Normal
            {
                return Err(TerraneError::Invalid(format!(
                    "16-bit TIFF supports height, shaded, colour and normal maps; map '{}' needs tiff32 or geotiff32",
                    kind.name()
                )));
            }
            let bytes = write_tiff(
                path,
                hf,
                &channels,
                &planes,
                float,
                if format.is_georeferenced() {
                    georef.as_ref()
                } else {
                    None
                },
                kind,
            )?;
            let mut info = info_common(if float { "float32" } else { "uint16" }, channels.len());
            info.bytes = bytes;
            Ok(info)
        }
        RasterFormat::GeoTiff16 | RasterFormat::GeoTiff32 => {
            let float = format == RasterFormat::GeoTiff32;
            if !float
                && kind != MapKind::Height
                && kind != MapKind::Shaded
                && kind != MapKind::Colour
                && kind != MapKind::Normal
            {
                return Err(TerraneError::Invalid(format!(
                    "16-bit GeoTIFF supports height, shaded, colour and normal maps; map '{}' needs geotiff32",
                    kind.name()
                )));
            }
            let bytes = write_tiff(path, hf, &channels, &planes, float, georef.as_ref(), kind)?;
            let mut info = info_common(if float { "float32" } else { "uint16" }, channels.len());
            info.bytes = bytes;
            Ok(info)
        }
    }
}

/// Convert an IEEE 754 f32 to IEEE 754 binary16 (half) bits, round to nearest
/// even.
pub fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;
    if exp == 255 {
        let m = if mant != 0 {
            0x0200 | ((mant >> 13) as u16)
        } else {
            0
        };
        return sign | 0x7c00 | m;
    }
    let unbiased = exp - 127;
    if unbiased > 15 {
        return sign | 0x7c00;
    }
    if unbiased < -24 {
        return sign;
    }
    if unbiased < -14 {
        let shift = (-14 - unbiased) as u32;
        let full = 0x0080_0000u32 | mant;
        let round_shift = 13 + shift;
        let mut h = full >> round_shift;
        let rem = full & ((1u32 << round_shift) - 1);
        let halfway = 1u32 << (round_shift - 1);
        if rem > halfway || (rem == halfway && (h & 1) == 1) {
            h += 1;
        }
        return sign | (h as u16);
    }
    let mut h_exp = (unbiased + 15) as u32;
    let mut h_mant = mant >> 13;
    let rem = mant & 0x1fff;
    if rem > 0x1000 || (rem == 0x1000 && (h_mant & 1) == 1) {
        h_mant += 1;
        if h_mant == 0x400 {
            h_mant = 0;
            h_exp += 1;
            if h_exp >= 31 {
                return sign | 0x7c00;
            }
        }
    }
    sign | ((h_exp as u16) << 10) | (h_mant as u16)
}

/// Decode IEEE 754 binary16 bits to f32.
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits >> 15) & 1) as u32;
    let exp = ((bits >> 10) & 0x1f) as u32;
    let mant = (bits & 0x03ff) as u32;
    if exp == 0 {
        if mant == 0 {
            return f32::from_bits(sign << 31);
        }
        let mut m = mant;
        let mut e: i32 = -14;
        while (m & 0x0400) == 0 {
            m <<= 1;
            e -= 1;
        }
        m &= 0x03ff;
        let bits = (sign << 31) | (((e + 127) as u32) << 23) | (m << 13);
        return f32::from_bits(bits);
    }
    if exp == 31 {
        let bits = (sign << 31) | 0x7f80_0000 | (mant << 13);
        return f32::from_bits(bits);
    }
    let bits = (sign << 31) | ((exp + 112) << 23) | (mant << 13);
    f32::from_bits(bits)
}

fn push_exr_attr(out: &mut Vec<u8>, name: &str, kind: &str, data: &[u8]) {
    out.extend_from_slice(name.as_bytes());
    out.push(0);
    out.extend_from_slice(kind.as_bytes());
    out.push(0);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
}

fn exr_header(
    hf: &Heightfield,
    channels: &[&'static str],
    half: bool,
    kind: MapKind,
    georef: Option<&GeoRef>,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&20000630u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    // Channels, sorted by name (B, G, R or Y).
    let mut names: Vec<&'static str> = channels.to_vec();
    names.sort_unstable();
    let mut chlist = Vec::new();
    for name in &names {
        chlist.extend_from_slice(name.as_bytes());
        chlist.push(0);
        let pixel_type: i32 = if half { 1 } else { 2 };
        chlist.extend_from_slice(&pixel_type.to_le_bytes());
        chlist.push(0); // pLinear
        chlist.extend_from_slice(&[0u8; 3]);
        chlist.extend_from_slice(&1i32.to_le_bytes());
        chlist.extend_from_slice(&1i32.to_le_bytes());
    }
    chlist.push(0);
    push_exr_attr(&mut out, "channels", "chlist", &chlist);
    push_exr_attr(&mut out, "compression", "compression", &[0u8]);
    let mut window = Vec::new();
    for v in [0i32, 0, hf.width as i32 - 1, hf.height as i32 - 1] {
        window.extend_from_slice(&v.to_le_bytes());
    }
    push_exr_attr(&mut out, "dataWindow", "box2i", &window);
    push_exr_attr(&mut out, "displayWindow", "box2i", &window);
    push_exr_attr(&mut out, "lineOrder", "lineOrder", &[0u8]);
    push_exr_attr(&mut out, "pixelAspectRatio", "float", &1.0f32.to_le_bytes());
    push_exr_attr(
        &mut out,
        "screenWindowCenter",
        "v2f",
        &[0.0f32.to_le_bytes(), 0.0f32.to_le_bytes()].concat(),
    );
    push_exr_attr(
        &mut out,
        "screenWindowWidth",
        "float",
        &1.0f32.to_le_bytes(),
    );
    let mut note = format!(
        "Terrane {} map '{}', {}x{}, normalized height grid; multiply by height_scale_m={} for metres",
        if half { "half-float" } else { "float" },
        kind.name(),
        hf.width,
        hf.height,
        hf.meta.height_scale_m
    );
    if let Some(g) = georef {
        note.push_str(&format!(
            "; georeference origin=({},{}) pixel=({},{}) metres",
            g.origin_x, g.origin_y, g.pixel_size_x, g.pixel_size_y
        ));
    }
    push_exr_attr(&mut out, "comments", "string", note.as_bytes());
    out.push(0);
    out
}

fn write_exr(
    path: &Path,
    hf: &Heightfield,
    kind: MapKind,
    channels: &[&'static str],
    planes: &[Vec<f32>],
    half: bool,
    georef: Option<&GeoRef>,
) -> Result<u64> {
    let header = exr_header(hf, channels, half, kind, georef);
    let samples = if half { 2usize } else { 4 };
    let row_bytes = hf.width * channels.len() * samples;
    // Keep every scanline chunk start 4-byte aligned (OpenEXR recommends
    // 4-byte alignment for scanline blocks).
    let chunk_bytes = (8 + row_bytes + 3) & !3;
    let table_bytes = hf.height * 8;
    let data_start = (header.len() + table_bytes + 3) & !3;
    let mut out = Vec::with_capacity(data_start + hf.height * chunk_bytes);
    out.extend_from_slice(&header);
    for y in 0..hf.height {
        let off = (data_start + y * chunk_bytes) as u64;
        out.extend_from_slice(&off.to_le_bytes());
    }
    while out.len() < data_start {
        out.push(0);
    }
    let mut names: Vec<&'static str> = channels.to_vec();
    names.sort_unstable();
    let order: Vec<usize> = names
        .iter()
        .map(|n| channels.iter().position(|c| c == n).unwrap())
        .collect();
    for y in 0..hf.height {
        out.extend_from_slice(&(y as i32).to_le_bytes());
        out.extend_from_slice(&(row_bytes as i32).to_le_bytes());
        for &c in &order {
            let plane = &planes[c];
            for x in 0..hf.width {
                let v = plane[y * hf.width + x];
                if half {
                    out.extend_from_slice(&f32_to_f16(v).to_le_bytes());
                } else {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    let file = File::create(path)?;
    let mut w = BufWriter::with_capacity(1 << 20, file);
    w.write_all(&out)?;
    w.flush()?;
    Ok(out.len() as u64)
}

const TIFF_SHORT: u16 = 3;
const TIFF_LONG: u16 = 4;
const TIFF_DOUBLE: u16 = 12;
const TIFF_ASCII: u16 = 2;

enum TiffValue {
    Inline([u8; 4]),
    External(Vec<u8>),
}

fn inline_short(v: u16) -> TiffValue {
    TiffValue::Inline([v as u8, (v >> 8) as u8, 0, 0])
}

fn inline_long(v: u32) -> TiffValue {
    TiffValue::Inline(v.to_le_bytes())
}

fn external_shorts(vals: &[u16]) -> TiffValue {
    let mut b = Vec::with_capacity(vals.len() * 2);
    for v in vals {
        b.extend_from_slice(&v.to_le_bytes());
    }
    TiffValue::External(b)
}

fn external_doubles(vals: &[f64]) -> TiffValue {
    let mut b = Vec::with_capacity(vals.len() * 8);
    for v in vals {
        b.extend_from_slice(&v.to_le_bytes());
    }
    TiffValue::External(b)
}

#[allow(clippy::too_many_arguments)]
fn write_tiff(
    path: &Path,
    hf: &Heightfield,
    channels: &[&'static str],
    planes: &[Vec<f32>],
    float: bool,
    georef: Option<&GeoRef>,
    kind: MapKind,
) -> Result<u64> {
    let w = hf.width;
    let h = hf.height;
    let samples = if channels.len() == 3 {
        if channels == ["R", "G", "B"] {
            3usize
        } else {
            return Err(TerraneError::Invalid(
                "TIFF export supports one-channel or R,G,B channels".to_string(),
            ));
        }
    } else {
        1usize
    };
    let cells = w * h;
    let mut data = Vec::with_capacity(cells * samples * if float { 4 } else { 2 });
    if float {
        for i in 0..cells {
            for plane in planes.iter().take(samples) {
                data.extend_from_slice(&plane[i].to_le_bytes());
            }
        }
    } else if samples == 3 {
        for i in 0..cells {
            for plane in planes.iter().take(samples) {
                let v = (plane[i].clamp(0.0, 1.0) * 65535.0).round() as u16;
                data.extend_from_slice(&v.to_le_bytes());
            }
        }
    } else {
        for i in 0..cells {
            let v = (planes[0][i].clamp(0.0, 1.0) * 65535.0).round() as u16;
            data.extend_from_slice(&v.to_le_bytes());
        }
    }
    let desc = format!(
        "Terrane {} map '{}', {}x{}, {}; height values are normalized grid units (multiply by height_scale_m={} for metres){}",
        if float { "32-bit IEEE float" } else { "16-bit unsigned" },
        kind.name(),
        w,
        h,
        if samples == 3 { "3 samples per pixel RGB" } else { "1 sample per pixel" },
        hf.meta.height_scale_m,
        georef
            .map(|g| format!(
                "; georeferenced: origin=({},{}) pixel=({},{}) metres, {}",
                g.origin_x, g.origin_y, g.pixel_size_x, g.pixel_size_y, g.citation
            ))
            .unwrap_or_default()
    );
    let mut entries: Vec<(u16, u16, u32, TiffValue)> = Vec::new();
    entries.push((256, TIFF_LONG, 1, inline_long(w as u32)));
    entries.push((257, TIFF_LONG, 1, inline_long(h as u32)));
    if samples == 3 {
        entries.push((
            258,
            TIFF_SHORT,
            3,
            external_shorts(&[if float { 32 } else { 16 }; 3]),
        ));
    } else {
        entries.push((
            258,
            TIFF_SHORT,
            1,
            inline_short(if float { 32 } else { 16 }),
        ));
    }
    entries.push((259, TIFF_SHORT, 1, inline_short(1)));
    entries.push((
        262,
        TIFF_SHORT,
        1,
        inline_short(if samples == 3 { 2 } else { 1 }),
    ));
    let mut ascii = desc.into_bytes();
    ascii.push(0);
    entries.push((
        270,
        TIFF_ASCII,
        ascii.len() as u32,
        TiffValue::External(ascii),
    ));
    entries.push((273, TIFF_LONG, 1, inline_long(8)));
    entries.push((277, TIFF_SHORT, 1, inline_short(samples as u16)));
    entries.push((278, TIFF_LONG, 1, inline_long(h as u32)));
    entries.push((279, TIFF_LONG, 1, inline_long(data.len() as u32)));
    entries.push((284, TIFF_SHORT, 1, inline_short(1)));
    let fmtval = if float { 3 } else { 1 };
    if samples == 3 {
        entries.push((339, TIFF_SHORT, 3, external_shorts(&[fmtval; 3])));
    } else {
        entries.push((339, TIFF_SHORT, 1, inline_short(fmtval)));
    }
    if let Some(g) = georef {
        let citation = format!("{}|", g.citation);
        let mut cbytes = citation.into_bytes();
        let clen = cbytes.len() as u32;
        cbytes.push(0);
        entries.push((
            33550,
            TIFF_DOUBLE,
            3,
            external_doubles(&[g.pixel_size_x, g.pixel_size_y, 0.0]),
        ));
        entries.push((
            33922,
            TIFF_DOUBLE,
            6,
            external_doubles(&[0.0, 0.0, 0.0, g.origin_x, g.origin_y, 0.0]),
        ));
        // GeoKeyDirectory: version 1.1.0, 5 keys.
        let keys: Vec<u16> = vec![
            1,
            1,
            0,
            5, // header
            1024,
            0,
            1,
            1, // GTModelTypeGeoKey = ModelTypeProjected
            1025,
            0,
            1,
            1, // GTRasterTypeGeoKey = RasterPixelIsArea
            3072,
            0,
            1,
            32767, // ProjectedCSTypeGeoKey = user-defined
            3076,
            0,
            1,
            9001, // ProjLinearUnitsGeoKey = metre
            1026,
            34737,
            clen as u16,
            0, // GTCitationGeoKey
        ];
        entries.push((34735, TIFF_SHORT, keys.len() as u32, external_shorts(&keys)));
        entries.push((
            34737,
            TIFF_ASCII,
            cbytes.len() as u32,
            TiffValue::External(cbytes),
        ));
    }
    entries.sort_by_key(|e| e.0);
    let ifd_offset = align_even(8 + data.len());
    let ifd_size = 2 + entries.len() * 12 + 4;
    let mut extras: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut cursor = align_to(ifd_offset + ifd_size, 8);
    for (idx, (_, _, _, val)) in entries.iter().enumerate() {
        if let TiffValue::External(bytes) = val {
            cursor = align_to(cursor, 8);
            extras.push((cursor, bytes.clone()));
            let _ = idx;
            cursor += bytes.len();
        }
    }
    let total = cursor;
    let mut out = vec![0u8; total];
    out[0] = b'I';
    out[1] = b'I';
    out[2..4].copy_from_slice(&42u16.to_le_bytes());
    out[4..8].copy_from_slice(&(ifd_offset as u32).to_le_bytes());
    out[8..8 + data.len()].copy_from_slice(&data);
    out[ifd_offset..ifd_offset + 2].copy_from_slice(&(entries.len() as u16).to_le_bytes());
    let mut extra_iter = extras.into_iter();
    for (i, (tag, typ, count, val)) in entries.iter().enumerate() {
        let base = ifd_offset + 2 + i * 12;
        out[base..base + 2].copy_from_slice(&tag.to_le_bytes());
        out[base + 2..base + 4].copy_from_slice(&typ.to_le_bytes());
        out[base + 4..base + 8].copy_from_slice(&count.to_le_bytes());
        let value_bytes: [u8; 4] = match val {
            TiffValue::Inline(b) => *b,
            TiffValue::External(bytes) => {
                let (off, ext) = extra_iter.next().unwrap();
                debug_assert_eq!(ext.len(), bytes.len());
                out[off..off + ext.len()].copy_from_slice(&ext);
                (off as u32).to_le_bytes()
            }
        };
        out[base + 8..base + 12].copy_from_slice(&value_bytes);
    }
    let file = File::create(path)?;
    let mut wtr = BufWriter::with_capacity(1 << 20, file);
    wtr.write_all(&out)?;
    wtr.flush()?;
    Ok(out.len() as u64)
}

fn align_even(v: usize) -> usize {
    (v + 1) & !1
}

fn align_to(v: usize, a: usize) -> usize {
    v.div_ceil(a) * a
}
