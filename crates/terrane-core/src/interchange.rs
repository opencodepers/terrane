//! Interchange exports: 16-bit and 32-bit float OpenEXR, 16-bit and 32-bit
//! float TIFF, and GeoTIFF-style georeferenced TIFF.
//!
//! Everything here is written directly as bytes with no GPU and no external
//! library. Only uncompressed scanline OpenEXR (half or float samples, NO
//! compression) and uncompressed little-endian classic TIFF (strips with one
//! row per strip, 16-bit unsigned or 32-bit IEEE float samples) are written.

use crate::maps::{self, MapKind};
use crate::mask::{MaskLayer, SplatMap};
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

/// Assemble a raster interchange file in memory (no filesystem, used by the
/// wasm build and other in-memory callers). Supports OpenEXR (16-bit half or
/// 32-bit float scanlines) and classic TIFF (16-bit unsigned or 32-bit float)
/// for the maps that [`map_planes`] supports. GeoTIFF-style georeferenced
/// formats need a file path and are refused here.
pub fn raster_bytes(hf: &Heightfield, format: RasterFormat, kind: MapKind) -> Result<Vec<u8>> {
    hf.validate()?;
    if format.is_georeferenced() {
        return Err(TerraneError::Invalid(format!(
            "{} needs georeferencing and a file path; use write_raster instead",
            format.name()
        )));
    }
    if matches!(format, RasterFormat::Tiff16)
        && kind != MapKind::Height
        && kind != MapKind::Shaded
        && kind != MapKind::Colour
        && kind != MapKind::Normal
    {
        return Err(TerraneError::Invalid(format!(
            "16-bit TIFF supports height, shaded, colour and normal maps; map '{}' needs tiff32 or exr16/exr32",
            kind.name()
        )));
    }
    let (channels, planes) = map_planes(hf, kind)?;
    match format {
        RasterFormat::Exr16 | RasterFormat::Exr32 => Ok(exr_bytes(
            hf,
            kind,
            &channels,
            &planes,
            format == RasterFormat::Exr16,
            None,
        )),
        RasterFormat::Tiff16 | RasterFormat::Tiff32 => tiff_bytes(
            hf,
            &channels,
            &planes,
            format == RasterFormat::Tiff32,
            None,
            kind,
        ),
        RasterFormat::GeoTiff16 | RasterFormat::GeoTiff32 => unreachable!(),
    }
}

/// Assemble a raster interchange file in memory with optional georeferencing.
/// Supports OpenEXR (16-bit half or 32-bit float scanlines; georeferencing is
/// noted in the header comment) and classic TIFF / GeoTIFF (16-bit unsigned or
/// 32-bit float) for the maps [`map_planes`] supports. GeoTIFF-style formats
/// (`GeoTiff16`, `GeoTiff32`) need `georef`; pass `GeoRef::from_heightfield`.
pub fn raster_bytes_with_georef(
    hf: &Heightfield,
    format: RasterFormat,
    kind: MapKind,
    georef: Option<GeoRef>,
) -> Result<Vec<u8>> {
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
    let (channels, planes) = map_planes(hf, kind)?;
    match format {
        RasterFormat::Exr16 | RasterFormat::Exr32 => Ok(exr_bytes(
            hf,
            kind,
            &channels,
            &planes,
            format == RasterFormat::Exr16,
            georef.as_ref(),
        )),
        RasterFormat::Tiff16
        | RasterFormat::Tiff32
        | RasterFormat::GeoTiff16
        | RasterFormat::GeoTiff32 => tiff_bytes(
            hf,
            &channels,
            &planes,
            matches!(format, RasterFormat::Tiff32 | RasterFormat::GeoTiff32),
            if format.is_georeferenced() {
                georef.as_ref()
            } else {
                None
            },
            kind,
        ),
    }
}

/// Build channel names and planes for a heightfield with masks and splats
/// baked in. The first channel is `height`, followed by one channel per mask
/// (`mask_<name>`) and one per splat material (`splat_<material>`). Names are
/// reduced to ASCII letters, digits and underscores and made unique so they
/// are valid OpenEXR channel names.
pub fn baked_height_planes(
    hf: &Heightfield,
    masks: &[MaskLayer],
    splat: Option<&SplatMap>,
) -> Result<(Vec<String>, Vec<Vec<f32>>)> {
    hf.validate()?;
    let cells = hf.cells();
    let mut used = std::collections::HashSet::new();
    let mut names = Vec::new();
    let mut planes = Vec::new();
    // Reserve `height`.
    used.insert("height".to_string());
    names.push("height".to_string());
    planes.push(hf.data.clone());
    let unique = |base: String, used: &mut std::collections::HashSet<String>| -> String {
        let mut name = base;
        let mut n = 2usize;
        while !used.insert(name.clone()) {
            name = format!(
                "{}_{}",
                name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_'),
                n
            );
            n += 1;
        }
        name
    };
    for m in masks {
        m.validate(hf.width, hf.height)?;
        let mut base = String::from("mask_");
        for ch in m.name.chars() {
            if ch.is_ascii_alphanumeric() {
                base.push(ch.to_ascii_lowercase());
            } else {
                base.push('_');
            }
        }
        let name = unique(base, &mut used);
        names.push(name);
        planes.push(m.data.clone());
    }
    if let Some(s) = splat {
        s.validate(cells)?;
        for (mi, material) in s.materials.iter().enumerate() {
            let mut base = String::from("splat_");
            for ch in material.chars() {
                if ch.is_ascii_alphanumeric() {
                    base.push(ch.to_ascii_lowercase());
                } else {
                    base.push('_');
                }
            }
            let name = unique(base, &mut used);
            names.push(name);
            planes.push(s.weights[mi].clone());
        }
    }
    Ok((names, planes))
}

/// Names of the layers that [`baked_height_planes`] would write, in channel
/// order after `height`.
pub fn baked_layer_names(masks: &[MaskLayer], splat: Option<&SplatMap>) -> Vec<String> {
    let mut names = Vec::new();
    for m in masks {
        names.push(format!("mask:{}", m.name));
    }
    if let Some(s) = splat {
        for m in &s.materials {
            names.push(format!("splat:{m}"));
        }
    }
    names
}

/// Write a heightfield with masks and splat weights baked in as extra raster
/// channels. Supports every multi-channel raster format (OpenEXR, TIFF and
/// GeoTIFF). Returns the file info and the layers that were baked.
pub fn write_raster_with_layers(
    path: &Path,
    hf: &Heightfield,
    masks: &[MaskLayer],
    splat: Option<&SplatMap>,
    format: RasterFormat,
    georef: Option<GeoRef>,
) -> Result<(RasterInfo, Vec<String>)> {
    if format.is_georeferenced() && georef.is_none() {
        return Err(TerraneError::Invalid(
            "georeferencing is required for GeoTIFF export".to_string(),
        ));
    }
    let (names, planes) = baked_height_planes(hf, masks, splat)?;
    let layers = baked_layer_names(masks, splat);
    let bytes = match format {
        RasterFormat::Exr16 | RasterFormat::Exr32 => exr_bytes(
            hf,
            MapKind::Height,
            &names,
            &planes,
            format == RasterFormat::Exr16,
            georef.as_ref(),
        ),
        RasterFormat::Tiff16
        | RasterFormat::Tiff32
        | RasterFormat::GeoTiff16
        | RasterFormat::GeoTiff32 => tiff_bytes(
            hf,
            &names,
            &planes,
            matches!(format, RasterFormat::Tiff32 | RasterFormat::GeoTiff32),
            if format.is_georeferenced() {
                georef.as_ref()
            } else {
                None
            },
            MapKind::Height,
        )?,
    };
    let file = File::create(path)?;
    let mut w = BufWriter::with_capacity(1 << 20, file);
    w.write_all(&bytes)?;
    w.flush()?;
    Ok((
        RasterInfo {
            format: format.name(),
            map: "height",
            width: hf.width,
            height: hf.height,
            channels: names.len(),
            sample: match format {
                RasterFormat::Exr16 | RasterFormat::GeoTiff16 | RasterFormat::Tiff16 => {
                    if format == RasterFormat::Exr16 {
                        "float16"
                    } else {
                        "uint16"
                    }
                }
                RasterFormat::Exr32 => "float32",
                _ => "float32",
            },
            georeferenced: format.is_georeferenced(),
            bytes: bytes.len() as u64,
        },
        layers,
    ))
}

/// In-memory version of [`write_raster_with_layers`]. GeoTIFF-style formats
/// need a file path and are refused here.
pub fn raster_bytes_with_layers(
    hf: &Heightfield,
    masks: &[MaskLayer],
    splat: Option<&SplatMap>,
    format: RasterFormat,
) -> Result<(Vec<u8>, RasterInfo, Vec<String>)> {
    if format.is_georeferenced() {
        return Err(TerraneError::Invalid(format!(
            "{} needs georeferencing and a file path; use write_raster_with_layers instead",
            format.name()
        )));
    }
    hf.validate()?;
    let (names, planes) = baked_height_planes(hf, masks, splat)?;
    let layers = baked_layer_names(masks, splat);
    let bytes = match format {
        RasterFormat::Exr16 | RasterFormat::Exr32 => exr_bytes(
            hf,
            MapKind::Height,
            &names,
            &planes,
            format == RasterFormat::Exr16,
            None,
        ),
        RasterFormat::Tiff16 | RasterFormat::Tiff32 => tiff_bytes(
            hf,
            &names,
            &planes,
            format == RasterFormat::Tiff32,
            None,
            MapKind::Height,
        )?,
        RasterFormat::GeoTiff16 | RasterFormat::GeoTiff32 => unreachable!(),
    };
    let info = RasterInfo {
        format: format.name(),
        map: "height",
        width: hf.width,
        height: hf.height,
        channels: names.len(),
        sample: match format {
            RasterFormat::Exr16 => "float16",
            RasterFormat::Tiff16 => "uint16",
            _ => "float32",
        },
        georeferenced: false,
        bytes: bytes.len() as u64,
    };
    Ok((bytes, info, layers))
}

/// Import a heightfield from a 16-bit (or 8-bit) grayscale PNG or from an
/// uncompressed scanline OpenEXR written by this module.
///
/// PNG samples `v` become `v / 65535` (16-bit) or `v / 255` (8-bit). EXR
/// samples keep their stored value (normalized grid heights; half and float
/// scanlines are both accepted). Compressed or tiled OpenEXR files are refused
/// with a clear error: this is a reader for the format Terrane writes, not a
/// general OpenEXR decoder.
pub fn import_heightfield(path: &Path) -> Result<Heightfield> {
    let bytes = std::fs::read(path)?;
    import_heightfield_bytes(&bytes)
}

/// Import a heightfield from in-memory PNG or OpenEXR bytes (see
/// [`import_heightfield`]).
pub fn import_heightfield_bytes(bytes: &[u8]) -> Result<Heightfield> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return import_png_heightfield(bytes);
    }
    if bytes.starts_with(&[0x76, 0x2F, 0x31, 0x01]) {
        return import_exr_heightfield(bytes);
    }
    if is_tiff_bytes(bytes) {
        return import_tiff_heightfield(bytes).map(|(hf, _)| hf);
    }
    Err(TerraneError::Invalid(
        "unrecognized heightfield file: expected PNG, EXR, uncompressed TIFF or GeoTIFF; RAW needs a width, height and raw16/raw32".to_string(),
    ))
}

/// True when the bytes start with a classic TIFF header (`II*\0` or `MM\0*`).
pub fn is_tiff_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 8
        && ((bytes[0] == b'I' && bytes[1] == b'I' && bytes[2] == 42 && bytes[3] == 0)
            || (bytes[0] == b'M' && bytes[1] == b'M' && bytes[2] == 0 && bytes[3] == 42))
}

fn tiff_u16(bytes: &[u8], le: bool, off: usize) -> Result<u16> {
    if off + 2 > bytes.len() {
        return Err(TerraneError::Invalid("TIFF is truncated".to_string()));
    }
    Ok(if le {
        u16::from_le_bytes([bytes[off], bytes[off + 1]])
    } else {
        u16::from_be_bytes([bytes[off], bytes[off + 1]])
    })
}

fn tiff_u32(bytes: &[u8], le: bool, off: usize) -> Result<u32> {
    if off + 4 > bytes.len() {
        return Err(TerraneError::Invalid("TIFF is truncated".to_string()));
    }
    let b = [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]];
    Ok(if le {
        u32::from_le_bytes(b)
    } else {
        u32::from_be_bytes(b)
    })
}

fn tiff_f64(bytes: &[u8], le: bool, off: usize) -> Result<f64> {
    if off + 8 > bytes.len() {
        return Err(TerraneError::Invalid("TIFF is truncated".to_string()));
    }
    let mut b = [0u8; 8];
    b.copy_from_slice(&bytes[off..off + 8]);
    Ok(if le {
        f64::from_le_bytes(b)
    } else {
        f64::from_be_bytes(b)
    })
}

fn tiff_type_size(typ: u16) -> usize {
    match typ {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 => 4,
        5 | 10 | 12 => 8,
        _ => 1,
    }
}

fn tiff_shorts(
    bytes: &[u8],
    le: bool,
    typ: u16,
    count: usize,
    value_off: usize,
) -> Result<Vec<u32>> {
    if typ != 3 && typ != 4 {
        return Err(TerraneError::Invalid(format!(
            "TIFF tag has unsupported value type {typ}"
        )));
    }
    let size = tiff_type_size(typ);
    let total = size * count;
    let start = if total <= 4 {
        value_off
    } else {
        tiff_u32(bytes, le, value_off)? as usize
    };
    if start + total > bytes.len() {
        return Err(TerraneError::Invalid(
            "TIFF tag values are truncated".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        if typ == 3 {
            out.push(tiff_u16(bytes, le, start + i * 2)? as u32);
        } else {
            out.push(tiff_u32(bytes, le, start + i * 4)?);
        }
    }
    Ok(out)
}

/// Import a single-channel uncompressed TIFF (16-bit unsigned or 32-bit IEEE
/// float). Returns the heightfield and `true` when GeoKeys (tag 34735) mark it
/// as a GeoTIFF. Compressed, tiled, multi-sample and colour TIFFs are refused
/// with a clear message.
pub fn import_tiff_heightfield(bytes: &[u8]) -> Result<(Heightfield, bool)> {
    if !is_tiff_bytes(bytes) {
        return Err(TerraneError::Invalid(
            "not a classic TIFF file (expected II*\0 or MM\0*)".to_string(),
        ));
    }
    let le = bytes[0] == b'I';
    let ifd = tiff_u32(bytes, le, 4)? as usize;
    if ifd + 2 > bytes.len() {
        return Err(TerraneError::Invalid("TIFF IFD is truncated".to_string()));
    }
    let n = tiff_u16(bytes, le, ifd)? as usize;
    if ifd + 2 + n * 12 + 4 > bytes.len() {
        return Err(TerraneError::Invalid("TIFF IFD is truncated".to_string()));
    }
    let mut tags: std::collections::HashMap<u16, (u16, usize, usize)> =
        std::collections::HashMap::new();
    for i in 0..n {
        let base = ifd + 2 + i * 12;
        let tag = tiff_u16(bytes, le, base)?;
        let typ = tiff_u16(bytes, le, base + 2)?;
        let count = tiff_u32(bytes, le, base + 4)? as usize;
        tags.insert(tag, (typ, count, base + 8));
    }
    let one = |tag: u16, what: &str| -> Result<u32> {
        let (typ, count, voff) = tags.get(&tag).copied().ok_or_else(|| {
            TerraneError::Invalid(format!("TIFF is missing the {what} tag ({tag})"))
        })?;
        let v = tiff_shorts(bytes, le, typ, count, voff)?;
        v.first()
            .copied()
            .ok_or_else(|| TerraneError::Invalid(format!("TIFF {what} tag is empty")))
    };
    let w = one(256, "ImageWidth")? as usize;
    let h = one(257, "ImageLength")? as usize;
    let spp = one(277, "SamplesPerPixel")? as usize;
    let compression = tags
        .get(&259)
        .map(|_| one(259, "Compression"))
        .transpose()?
        .unwrap_or(1);
    if compression != 1 {
        let name = match compression {
            2 => "CCITT RLE",
            5 => "LZW",
            6 => "old JPEG",
            7 => "JPEG",
            8 | 32946 => "Deflate",
            32773 => "PackBits",
            other => return Err(TerraneError::Invalid(format!(
                "TIFF compression {other} is not supported: save uncompressed 16-bit unsigned or 32-bit float single-channel TIFF"
            ))),
        };
        return Err(TerraneError::Invalid(format!(
            "TIFF compression {name} is not supported: save uncompressed 16-bit unsigned or 32-bit float single-channel TIFF"
        )));
    }
    if spp != 1 {
        return Err(TerraneError::Invalid(format!(
            "TIFF heightfield must be single-channel (SamplesPerPixel 1), found {spp}"
        )));
    }
    let photometric = tags
        .get(&262)
        .map(|_| one(262, "PhotometricInterpretation"))
        .transpose()?
        .unwrap_or(1);
    if photometric != 1 && photometric != 0 {
        return Err(TerraneError::Invalid(format!(
            "TIFF heightfield must be grayscale (PhotometricInterpretation 1), found {photometric}"
        )));
    }
    if tags.contains_key(&324) || tags.contains_key(&325) {
        return Err(TerraneError::Invalid(
            "tiled TIFF is not supported: save a stripped uncompressed TIFF".to_string(),
        ));
    }
    let (bits_typ, bits_n, bits_off) = tags.get(&258).copied().ok_or_else(|| {
        TerraneError::Invalid("TIFF is missing the BitsPerSample tag (258)".to_string())
    })?;
    let bits = tiff_shorts(bytes, le, bits_typ, bits_n, bits_off)?;
    let bits = *bits
        .first()
        .ok_or_else(|| TerraneError::Invalid("TIFF BitsPerSample is empty".to_string()))?;
    let sample_format = match tags.get(&339).copied() {
        Some((typ, count, voff)) => *tiff_shorts(bytes, le, typ, count, voff)?
            .first()
            .unwrap_or(&1),
        None => 1,
    };
    let float = match (bits, sample_format) {
        (16, 1) => false,
        (32, 3) => true,
        (b, f) => {
            return Err(TerraneError::Invalid(format!(
                "unsupported TIFF sample format (bits {b}, sample format {f}): use 16-bit unsigned or 32-bit float"
            )))
        }
    };
    let (off_typ, off_n, off_off) = tags
        .get(&273)
        .copied()
        .ok_or_else(|| TerraneError::Invalid("TIFF is missing StripOffsets (273)".to_string()))?;
    let offsets = tiff_shorts(bytes, le, off_typ, off_n, off_off)?;
    let (cnt_typ, cnt_n, cnt_off) = tags.get(&279).copied().ok_or_else(|| {
        TerraneError::Invalid("TIFF is missing StripByteCounts (279)".to_string())
    })?;
    let counts = tiff_shorts(bytes, le, cnt_typ, cnt_n, cnt_off)?;
    if offsets.len() != counts.len() || offsets.is_empty() {
        return Err(TerraneError::Invalid(
            "TIFF strip offsets and byte counts do not match".to_string(),
        ));
    }
    let cells = w
        .checked_mul(h)
        .ok_or_else(|| TerraneError::Invalid("grid size overflow".to_string()))?;
    let bps = if float { 4 } else { 2 };
    let mut data = Vec::with_capacity(cells * bps);
    for (o, c) in offsets.iter().zip(counts.iter()) {
        let start = *o as usize;
        let len = *c as usize;
        if start
            .checked_add(len)
            .map(|e| e > bytes.len())
            .unwrap_or(true)
        {
            return Err(TerraneError::Invalid(
                "TIFF strip data is truncated".to_string(),
            ));
        }
        data.extend_from_slice(&bytes[start..start + len]);
    }
    if data.len() != cells * bps {
        return Err(TerraneError::Invalid(format!(
            "TIFF sample data has {} bytes, expected {} for {w}x{h}",
            data.len(),
            cells * bps
        )));
    }
    let mut values = Vec::with_capacity(cells);
    if float {
        for c in data.chunks_exact(4) {
            let b = [c[0], c[1], c[2], c[3]];
            let v = if le {
                f32::from_le_bytes(b)
            } else {
                f32::from_be_bytes(b)
            };
            if !v.is_finite() {
                return Err(TerraneError::Invalid(
                    "TIFF heightfield contains a non-finite float sample".to_string(),
                ));
            }
            values.push(v);
        }
    } else {
        for c in data.chunks_exact(2) {
            let v = if le {
                u16::from_le_bytes([c[0], c[1]])
            } else {
                u16::from_be_bytes([c[0], c[1]])
            };
            values.push(v as f32 / 65535.0);
        }
    }
    let geotiff = tags.contains_key(&34735);
    let hf = Heightfield::from_data(w, h, values, import_meta(w, h))?;
    Ok((hf, geotiff))
}

/// Import raw single-channel height samples: `raw16` is 16-bit unsigned
/// little-endian (0..65535 maps to 0..1, like `maps::save_raw16`), `raw32` is
/// 32-bit IEEE float little-endian (normalized grid heights, like
/// `maps::save_raw32`). RAW carries no size, so width and height are required.
pub fn import_raw_heightfield(
    bytes: &[u8],
    width: usize,
    height: usize,
    float: bool,
) -> Result<Heightfield> {
    if width == 0 || height == 0 {
        return Err(TerraneError::Invalid(
            "RAW import needs a width and height above zero".to_string(),
        ));
    }
    let cells = width
        .checked_mul(height)
        .ok_or_else(|| TerraneError::Invalid("grid size overflow".to_string()))?;
    let bps = if float { 4 } else { 2 };
    if bytes.len() != cells * bps {
        return Err(TerraneError::Invalid(format!(
            "RAW {} file has {} bytes, expected {} for {width}x{height}",
            if float { "f32" } else { "u16" },
            bytes.len(),
            cells * bps
        )));
    }
    let mut values = Vec::with_capacity(cells);
    if float {
        for c in bytes.chunks_exact(4) {
            let v = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
            if !v.is_finite() {
                return Err(TerraneError::Invalid(
                    "RAW f32 heightfield contains a non-finite sample".to_string(),
                ));
            }
            values.push(v);
        }
    } else {
        for c in bytes.chunks_exact(2) {
            values.push(u16::from_le_bytes([c[0], c[1]]) as f32 / 65535.0);
        }
    }
    Heightfield::from_data(width, height, values, import_meta(width, height))
}

/// Georeferencing tags of a GeoTIFF read back from bytes, if present.
pub fn tiff_georef_summary(bytes: &[u8]) -> Option<String> {
    if !is_tiff_bytes(bytes) {
        return None;
    }
    let le = bytes[0] == b'I';
    let ifd = tiff_u32(bytes, le, 4).ok()? as usize;
    let n = tiff_u16(bytes, le, ifd).ok()? as usize;
    let mut out = None;
    for i in 0..n {
        let base = ifd + 2 + i * 12;
        let tag = tiff_u16(bytes, le, base).ok()?;
        let typ = tiff_u16(bytes, le, base + 2).ok()?;
        let count = tiff_u32(bytes, le, base + 4).ok()? as usize;
        if tag == 33550 && typ == 12 && count >= 2 {
            let off = tiff_u32(bytes, le, base + 8).ok()? as usize;
            let sx = tiff_f64(bytes, le, off).ok()?;
            let sy = tiff_f64(bytes, le, off + 8).ok()?;
            out = Some(format!("pixel size {sx}x{sy} m"));
        }
    }
    out
}

fn import_png_heightfield(bytes: &[u8]) -> Result<Heightfield> {
    let cursor = std::io::Cursor::new(bytes);
    let mut decoder = png::Decoder::new(cursor);
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder
        .read_info()
        .map_err(|e| TerraneError::Invalid(format!("PNG heightfield: {e}")))?;
    let (width, height, color, depth) = {
        let info = reader.info();
        (
            info.width as usize,
            info.height as usize,
            info.color_type,
            info.bit_depth,
        )
    };
    if color != png::ColorType::Grayscale {
        return Err(TerraneError::Invalid(format!(
            "PNG heightfield must be grayscale (colour type 0), found {}",
            png_color_name(color)
        )));
    }
    if depth != png::BitDepth::Sixteen && depth != png::BitDepth::Eight {
        return Err(TerraneError::Invalid(format!(
            "PNG heightfield must be 16-bit or 8-bit grayscale, found {depth:?}"
        )));
    }
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let out = reader
        .next_frame(&mut buf)
        .map_err(|e| TerraneError::Invalid(format!("PNG heightfield: {e}")))?;
    let data = &buf[..out.buffer_size()];
    let cells = width
        .checked_mul(height)
        .ok_or_else(|| TerraneError::Invalid("grid size overflow".to_string()))?;
    let mut values = Vec::with_capacity(cells);
    if depth == png::BitDepth::Sixteen {
        if data.len() != cells * 2 {
            return Err(TerraneError::Invalid(format!(
                "PNG heightfield has {} sample bytes, expected {} for {width}x{height}",
                data.len(),
                cells * 2
            )));
        }
        for c in data.chunks_exact(2) {
            values.push(u16::from_be_bytes([c[0], c[1]]) as f32 / 65535.0);
        }
    } else {
        if data.len() != cells {
            return Err(TerraneError::Invalid(format!(
                "PNG heightfield has {} sample bytes, expected {cells} for {width}x{height}",
                data.len()
            )));
        }
        for &b in data {
            values.push(b as f32 / 255.0);
        }
    }
    Heightfield::from_data(width, height, values, import_meta(width, height))
}

fn png_color_name(c: png::ColorType) -> &'static str {
    match c {
        png::ColorType::Grayscale => "grayscale",
        png::ColorType::Rgb => "RGB",
        png::ColorType::Indexed => "indexed",
        png::ColorType::GrayscaleAlpha => "grayscale+alpha",
        png::ColorType::Rgba => "RGBA",
    }
}

fn import_meta(width: usize, height: usize) -> crate::Meta {
    crate::Meta {
        name: format!("Imported {width}x{height}"),
        ..crate::Meta::default()
    }
}

fn read_cstr<'a>(bytes: &'a [u8], p: &mut usize, what: &str) -> Result<&'a str> {
    let start = *p;
    while *p < bytes.len() && bytes[*p] != 0 {
        *p += 1;
    }
    if *p >= bytes.len() {
        return Err(TerraneError::Invalid(format!(
            "EXR heightfield is truncated in {what}"
        )));
    }
    let s = std::str::from_utf8(&bytes[start..*p])
        .map_err(|_| TerraneError::Invalid(format!("EXR heightfield: {what} is not UTF-8")))?;
    *p += 1;
    Ok(s)
}

fn read_i32_at(bytes: &[u8], p: usize, what: &str) -> Result<i32> {
    bytes
        .get(p..p + 4)
        .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| TerraneError::Invalid(format!("EXR heightfield is truncated in {what}")))
}

fn import_exr_heightfield(bytes: &[u8]) -> Result<Heightfield> {
    if bytes.len() < 8 {
        return Err(TerraneError::Invalid(
            "EXR heightfield is truncated".to_string(),
        ));
    }
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if version != 2 {
        // Byte 0..1: version 2; flags (tiled / long names / multipart /
        // deep) are refused: Terrane only reads single-part scanline files.
        return Err(TerraneError::Invalid(format!(
            "EXR heightfield: unsupported OpenEXR flags/version {version} (only single-part scanline OpenEXR is supported)"
        )));
    }
    let mut p = 8usize;
    struct Channel {
        name: String,
        pixel_type: i32,
    }
    let mut channels: Vec<Channel> = Vec::new();
    let mut compression: Option<u8> = None;
    let mut window: Option<[i32; 4]> = None;
    loop {
        let name = read_cstr(bytes, &mut p, "the header")?.to_string();
        if name.is_empty() {
            break;
        }
        let ty = read_cstr(bytes, &mut p, "an attribute type")?.to_string();
        let size = read_i32_at(bytes, p, "an attribute size")?;
        p += 4;
        if size < 0 {
            return Err(TerraneError::Invalid(
                "EXR heightfield: negative attribute size".to_string(),
            ));
        }
        let end = p
            .checked_add(size as usize)
            .filter(|&e| e <= bytes.len())
            .ok_or_else(|| TerraneError::Invalid("EXR heightfield is truncated".to_string()))?;
        let value = &bytes[p..end];
        match (name.as_str(), ty.as_str()) {
            ("channels", "chlist") => {
                let mut q = 0usize;
                loop {
                    let cname = read_cstr(value, &mut q, "the channel list")?.to_string();
                    if cname.is_empty() {
                        break;
                    }
                    if q + 16 > value.len() {
                        return Err(TerraneError::Invalid(
                            "EXR heightfield is truncated in the channel list".to_string(),
                        ));
                    }
                    let pixel_type =
                        i32::from_le_bytes([value[q], value[q + 1], value[q + 2], value[q + 3]]);
                    let xs = i32::from_le_bytes([
                        value[q + 8],
                        value[q + 9],
                        value[q + 10],
                        value[q + 11],
                    ]);
                    let ys = i32::from_le_bytes([
                        value[q + 12],
                        value[q + 13],
                        value[q + 14],
                        value[q + 15],
                    ]);
                    if xs != 1 || ys != 1 {
                        return Err(TerraneError::Invalid(
                            "EXR heightfield: subsampled channels are not supported".to_string(),
                        ));
                    }
                    if pixel_type != 0 && pixel_type != 1 && pixel_type != 2 {
                        return Err(TerraneError::Invalid(format!(
                            "EXR heightfield: unknown channel pixel type {pixel_type}"
                        )));
                    }
                    channels.push(Channel {
                        name: cname,
                        pixel_type,
                    });
                    q += 16;
                }
                if channels.is_empty() {
                    return Err(TerraneError::Invalid(
                        "EXR heightfield has no channels".to_string(),
                    ));
                }
            }
            ("compression", "compression") => {
                if value.is_empty() {
                    return Err(TerraneError::Invalid(
                        "EXR heightfield: empty compression attribute".to_string(),
                    ));
                }
                compression = Some(value[0]);
            }
            ("dataWindow", "box2i") => {
                if value.len() != 16 {
                    return Err(TerraneError::Invalid(
                        "EXR heightfield: bad dataWindow".to_string(),
                    ));
                }
                window = Some([
                    read_i32_at(value, 0, "dataWindow")?,
                    read_i32_at(value, 4, "dataWindow")?,
                    read_i32_at(value, 8, "dataWindow")?,
                    read_i32_at(value, 12, "dataWindow")?,
                ]);
            }
            _ => {}
        }
        p = end;
    }
    if compression != Some(0) {
        return Err(TerraneError::Invalid(format!(
            "EXR heightfield: compression {compression:?} is not supported (only uncompressed scanlines are read)"
        )));
    }
    let [x_min, y_min, x_max, y_max] = window
        .ok_or_else(|| TerraneError::Invalid("EXR heightfield: missing dataWindow".to_string()))?;
    if x_max < x_min || y_max < y_min {
        return Err(TerraneError::Invalid(
            "EXR heightfield: empty dataWindow".to_string(),
        ));
    }
    let width = (x_max - x_min + 1) as usize;
    let height = (y_max - y_min + 1) as usize;
    // The height channel is "Y" when present, otherwise the only channel.
    let target = if channels.len() == 1 {
        0
    } else {
        channels.iter().position(|c| c.name == "Y").ok_or_else(|| {
            TerraneError::Invalid(
                "EXR heightfield: multi-channel file has no Y height channel".to_string(),
            )
        })?
    };
    let sample_bytes: Vec<usize> = channels
        .iter()
        .map(|c| match c.pixel_type {
            1 => 2,
            2 => 4,
            _ => 4,
        })
        .collect();
    let row_bytes: usize = sample_bytes.iter().sum::<usize>() * width;
    let mut data = vec![f32::INFINITY; width * height];
    for row in 0..height {
        let off_pos = p + row * 8;
        let off = bytes
            .get(off_pos..off_pos + 8)
            .map(|b| u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
            .ok_or_else(|| {
                TerraneError::Invalid(
                    "EXR heightfield is truncated in the scanline offset table".to_string(),
                )
            })? as usize;
        if off + 8 > bytes.len() {
            return Err(TerraneError::Invalid(
                "EXR heightfield: scanline offset out of range".to_string(),
            ));
        }
        let y = read_i32_at(bytes, off, "a scanline header")?;
        let data_size = read_i32_at(bytes, off + 4, "a scanline header")?;
        if data_size < 0 || data_size as usize != row_bytes {
            return Err(TerraneError::Invalid(format!(
                "EXR heightfield: scanline {row} has {data_size} data bytes, expected {row_bytes}"
            )));
        }
        let mut q = off + 8;
        if q + row_bytes > bytes.len() {
            return Err(TerraneError::Invalid(
                "EXR heightfield is truncated in scanline data".to_string(),
            ));
        }
        let out_row = (y - y_min) as isize;
        if out_row < 0 || out_row as usize >= height {
            return Err(TerraneError::Invalid(format!(
                "EXR heightfield: scanline y={y} is outside dataWindow"
            )));
        }
        let out_row = out_row as usize;
        for (ci, ch) in channels.iter().enumerate() {
            let sb = sample_bytes[ci];
            if ci == target {
                for x in 0..width {
                    let at = q + x * sb;
                    let v = if ch.pixel_type == 1 {
                        let bits = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
                        f16_to_f32(bits)
                    } else {
                        f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
                    };
                    data[out_row * width + x] = v;
                }
            }
            q += sb * width;
        }
    }
    if let Some((i, v)) = data.iter().enumerate().find(|(_, v)| !v.is_finite()) {
        return Err(TerraneError::Invalid(format!(
            "EXR heightfield: height at index {i} is not finite ({v})"
        )));
    }
    Heightfield::from_data(width, height, data, import_meta(width, height))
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

fn exr_header<S: AsRef<str>>(
    hf: &Heightfield,
    channels: &[S],
    half: bool,
    kind: MapKind,
    georef: Option<&GeoRef>,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&20000630u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    // Channels, sorted by name (B, G, R, Y or baked layer names).
    let mut names: Vec<&str> = channels.iter().map(|c| c.as_ref()).collect();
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

fn write_exr<S: AsRef<str>>(
    path: &Path,
    hf: &Heightfield,
    kind: MapKind,
    channels: &[S],
    planes: &[Vec<f32>],
    half: bool,
    georef: Option<&GeoRef>,
) -> Result<u64> {
    let out = exr_bytes(hf, kind, channels, planes, half, georef);
    let file = File::create(path)?;
    let mut w = BufWriter::with_capacity(1 << 20, file);
    w.write_all(&out)?;
    w.flush()?;
    Ok(out.len() as u64)
}

/// Assemble an uncompressed scanline OpenEXR file in memory.
fn exr_bytes<S: AsRef<str>>(
    hf: &Heightfield,
    kind: MapKind,
    channels: &[S],
    planes: &[Vec<f32>],
    half: bool,
    georef: Option<&GeoRef>,
) -> Vec<u8> {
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
    let mut names: Vec<&str> = channels.iter().map(|c| c.as_ref()).collect();
    names.sort_unstable();
    let order: Vec<usize> = names
        .iter()
        .map(|n| channels.iter().position(|c| c.as_ref() == *n).unwrap())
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
    out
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
fn write_tiff<S: AsRef<str>>(
    path: &Path,
    hf: &Heightfield,
    channels: &[S],
    planes: &[Vec<f32>],
    float: bool,
    georef: Option<&GeoRef>,
    kind: MapKind,
) -> Result<u64> {
    let out = tiff_bytes(hf, channels, planes, float, georef, kind)?;
    let file = File::create(path)?;
    let mut wtr = BufWriter::with_capacity(1 << 20, file);
    wtr.write_all(&out)?;
    wtr.flush()?;
    Ok(out.len() as u64)
}

/// Assemble an uncompressed little-endian classic TIFF in memory.
fn tiff_bytes<S: AsRef<str>>(
    hf: &Heightfield,
    channels: &[S],
    planes: &[Vec<f32>],
    float: bool,
    georef: Option<&GeoRef>,
    kind: MapKind,
) -> Result<Vec<u8>> {
    let w = hf.width;
    let h = hf.height;
    let names: Vec<&str> = channels.iter().map(|c| c.as_ref()).collect();
    if names.is_empty() || names.len() != planes.len() {
        return Err(TerraneError::Invalid(
            "TIFF export needs one plane per channel".to_string(),
        ));
    }
    let rgb = names == ["R", "G", "B"];
    let samples = if names.len() == 1 {
        1usize
    } else {
        names.len()
    };
    let cells = w * h;
    let mut data = Vec::with_capacity(cells * samples * if float { 4 } else { 2 });
    if float {
        for i in 0..cells {
            for plane in planes.iter().take(samples) {
                data.extend_from_slice(&plane[i].to_le_bytes());
            }
        }
    } else {
        for i in 0..cells {
            for plane in planes.iter().take(samples) {
                let v = (plane[i].clamp(0.0, 1.0) * 65535.0).round() as u16;
                data.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    let layout = if rgb {
        "3 samples per pixel RGB"
    } else if samples == 1 {
        "1 sample per pixel"
    } else {
        "multi-band samples per pixel"
    };
    let desc = format!(
        "Terrane {} map '{}', {}x{}, {} ({}); height values are normalized grid units (multiply by height_scale_m={} for metres){}",
        if float { "32-bit IEEE float" } else { "16-bit unsigned" },
        kind.name(),
        w,
        h,
        layout,
        names.join(","),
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
    if samples > 1 {
        entries.push((
            258,
            TIFF_SHORT,
            samples as u32,
            external_shorts(&vec![if float { 32 } else { 16 }; samples]),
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
    entries.push((262, TIFF_SHORT, 1, inline_short(if rgb { 2 } else { 1 })));
    if !rgb && samples > 1 {
        entries.push((
            338,
            TIFF_SHORT,
            (samples - 1) as u32,
            external_shorts(&vec![0u16; samples - 1]),
        ));
    }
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
    if samples > 1 {
        entries.push((
            339,
            TIFF_SHORT,
            samples as u32,
            external_shorts(&vec![fmtval; samples]),
        ));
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
    Ok(out)
}

fn align_even(v: usize) -> usize {
    (v + 1) & !1
}

fn align_to(v: usize, a: usize) -> usize {
    v.div_ceil(a) * a
}
