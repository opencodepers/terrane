//! Tiled builds and tile sets.
//!
//! A tile set is a folder with tile `.terrane` v5 files (heightfield plus
//! optional erosion maps) and a `tiles.json` manifest. Tile builds evaluate
//! the generator and operations at global world coordinates so adjacent tiles
//! agree at the border. Total world width and height are capped at
//! [`MAX_RESOLUTION`] so a tile set can always be combined back into one v5
//! project.

use crate::format;
use crate::generator::Pipeline;
use crate::{Heightfield, Maps, Meta, Result, TerraneError, MAX_RESOLUTION, MIN_RESOLUTION};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// Manifest format identifier.
pub const TILE_MANIFEST_FORMAT: &str = "terrane-tiles";
/// Manifest format version.
pub const TILE_MANIFEST_VERSION: u32 = 1;
/// Manifest file name inside a tile folder.
pub const TILE_MANIFEST_FILE: &str = "tiles.json";

/// One tile entry in a tile manifest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TileEntry {
    /// Zero-based row.
    pub row: usize,
    /// Zero-based column.
    pub col: usize,
    /// File name relative to the tile folder.
    pub file: String,
    /// Tile width in samples.
    pub width: usize,
    /// Tile height in samples.
    pub height: usize,
    /// True when the tile stores erosion maps.
    pub has_maps: bool,
}

/// Tile layout and file list stored in `tiles.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TileManifest {
    /// Always [`TILE_MANIFEST_FORMAT`].
    pub format: String,
    /// Always [`TILE_MANIFEST_VERSION`].
    pub version: u32,
    /// Number of tile columns.
    pub cols: usize,
    /// Number of tile rows.
    pub rows: usize,
    /// Tile width in samples.
    pub tile_width: usize,
    /// Tile height in samples.
    pub tile_height: usize,
    /// Combined world width in samples (`cols * tile_width`).
    pub world_width: usize,
    /// Combined world height in samples (`rows * tile_height`).
    pub world_height: usize,
    /// Heightfield metadata shared by all tiles.
    pub meta: Meta,
    /// Tiles in row-major order.
    pub tiles: Vec<TileEntry>,
}

/// File name for a tile.
pub fn tile_file_name(prefix: &str, row: usize, col: usize) -> String {
    format!("{prefix}_r{row}_c{col}.terrane")
}

/// Validate a tile layout. Total world size must fit the `.terrane` v5 limit.
pub fn validate_layout(cols: usize, rows: usize, tile_w: usize, tile_h: usize) -> Result<()> {
    if cols == 0 || rows == 0 {
        return Err(TerraneError::Invalid(
            "tile grid needs at least one row and one column".to_string(),
        ));
    }
    Heightfield::validate_size(tile_w, tile_h)?;
    let total_w = cols
        .checked_mul(tile_w)
        .ok_or_else(|| TerraneError::Invalid("tile world width overflow".to_string()))?;
    let total_h = rows
        .checked_mul(tile_h)
        .ok_or_else(|| TerraneError::Invalid("tile world height overflow".to_string()))?;
    if total_w > MAX_RESOLUTION || total_h > MAX_RESOLUTION {
        return Err(TerraneError::Invalid(format!(
            "tiled world {total_w}x{total_h} is too large (maximum {MAX_RESOLUTION}x{MAX_RESOLUTION})"
        )));
    }
    if total_w < MIN_RESOLUTION || total_h < MIN_RESOLUTION {
        return Err(TerraneError::Invalid(format!(
            "tiled world {total_w}x{total_h} is too small (minimum {MIN_RESOLUTION}x{MIN_RESOLUTION})"
        )));
    }
    Ok(())
}

/// Build a tile set from a pipeline, writing each tile as it is finished.
///
/// Peak memory during the build is one tile, not the whole world. Each tile is
/// evaluated at global world coordinates, so borders are seamless and the
/// result is deterministic.
#[allow(clippy::too_many_arguments)]
pub fn build_tile_set(
    pipeline: &Pipeline,
    cols: usize,
    rows: usize,
    tile_w: usize,
    tile_h: usize,
    meta: Meta,
    out_dir: &Path,
    prefix: &str,
) -> Result<TileManifest> {
    pipeline.validate()?;
    meta.validate()?;
    validate_layout(cols, rows, tile_w, tile_h)?;
    if prefix.is_empty() || prefix.contains('/') || prefix.contains('\\') || prefix.contains("..") {
        return Err(TerraneError::Invalid(format!(
            "invalid tile file prefix '{prefix}'"
        )));
    }
    let total_w = cols * tile_w;
    let total_h = rows * tile_h;
    std::fs::create_dir_all(out_dir)?;
    let mut entries = Vec::with_capacity(cols * rows);
    for row in 0..rows {
        for col in 0..cols {
            let hf = pipeline.tiled_heightfield(
                total_w,
                total_h,
                col * tile_w,
                row * tile_h,
                tile_w,
                tile_h,
                meta.clone(),
            )?;
            let file = tile_file_name(prefix, row, col);
            format::save(&out_dir.join(&file), &hf)?;
            entries.push(TileEntry {
                row,
                col,
                file,
                width: tile_w,
                height: tile_h,
                has_maps: false,
            });
        }
    }
    let manifest = TileManifest {
        format: TILE_MANIFEST_FORMAT.to_string(),
        version: TILE_MANIFEST_VERSION,
        cols,
        rows,
        tile_width: tile_w,
        tile_height: tile_h,
        world_width: total_w,
        world_height: total_h,
        meta,
        tiles: entries,
    };
    write_manifest(out_dir, &manifest)?;
    Ok(manifest)
}

/// Split a heightfield into tiles. Width and height must divide evenly by the
/// tile counts and each tile must be at least 16x16 samples. Heightfield
/// values and erosion maps are copied exactly.
pub fn split_heightfield_tiles(
    hf: &Heightfield,
    cols: usize,
    rows: usize,
) -> Result<(usize, usize, Vec<Heightfield>)> {
    hf.validate()?;
    if cols == 0 || rows == 0 {
        return Err(TerraneError::Invalid(
            "tile grid needs at least one row and one column".to_string(),
        ));
    }
    if hf.width % cols != 0 || hf.height % rows != 0 {
        return Err(TerraneError::Invalid(format!(
            "grid {}x{} does not divide evenly into {cols}x{rows} tiles",
            hf.width, hf.height
        )));
    }
    let tw = hf.width / cols;
    let th = hf.height / rows;
    validate_layout(cols, rows, tw, th)?;
    let has_maps = !hf.maps.is_empty();
    let mut tiles = Vec::with_capacity(cols * rows);
    for row in 0..rows {
        for col in 0..cols {
            let mut data = Vec::with_capacity(tw * th);
            for y in 0..th {
                let gy = row * th + y;
                let start = gy * hf.width + col * tw;
                data.extend_from_slice(&hf.data[start..start + tw]);
            }
            let maps = if has_maps {
                let slice = |src: &[f32]| -> Vec<f32> {
                    let mut out = Vec::with_capacity(tw * th);
                    for y in 0..th {
                        let gy = row * th + y;
                        let start = gy * hf.width + col * tw;
                        out.extend_from_slice(&src[start..start + tw]);
                    }
                    out
                };
                Maps {
                    erosion: slice(&hf.maps.erosion),
                    deposition: slice(&hf.maps.deposition),
                    flow: slice(&hf.maps.flow),
                    wetness: slice(&hf.maps.wetness),
                    sediment: slice(&hf.maps.sediment),
                }
            } else {
                Maps::default()
            };
            let mut tile = Heightfield::from_data(tw, th, data, hf.meta.clone())?;
            tile.maps = maps;
            tile.validate()?;
            tiles.push(tile);
        }
    }
    Ok((tw, th, tiles))
}

/// Combine tiles in row-major order into one heightfield. All tiles must have
/// the same size and either all or none must carry erosion maps.
pub fn combine_heightfield_tiles(
    tiles: &[Heightfield],
    cols: usize,
    rows: usize,
) -> Result<Heightfield> {
    if cols == 0 || rows == 0 || tiles.len() != cols * rows {
        return Err(TerraneError::Invalid(format!(
            "expected {cols}x{rows} tiles, got {}",
            tiles.len()
        )));
    }
    let first = &tiles[0];
    first.validate()?;
    let tw = first.width;
    let th = first.height;
    validate_layout(cols, rows, tw, th)?;
    let any_maps = tiles.iter().any(|t| !t.maps.is_empty());
    for (i, t) in tiles.iter().enumerate() {
        t.validate()?;
        if t.width != tw || t.height != th {
            return Err(TerraneError::Invalid(format!(
                "tile {} is {}x{}, expected {}x{}",
                i, t.width, t.height, tw, th
            )));
        }
        if any_maps && t.maps.is_empty() {
            return Err(TerraneError::Invalid(format!(
                "tile {i} has no erosion maps while other tiles do"
            )));
        }
    }
    let total_w = cols * tw;
    let total_h = rows * th;
    let mut data = vec![0.0f32; total_w * total_h];
    let mut maps = if any_maps {
        Maps {
            erosion: vec![0.0; total_w * total_h],
            deposition: vec![0.0; total_w * total_h],
            flow: vec![0.0; total_w * total_h],
            wetness: vec![0.0; total_w * total_h],
            sediment: vec![0.0; total_w * total_h],
        }
    } else {
        Maps::default()
    };
    for row in 0..rows {
        for col in 0..cols {
            let t = &tiles[row * cols + col];
            for y in 0..th {
                let dst = (row * th + y) * total_w + col * tw;
                let src = y * tw;
                data[dst..dst + tw].copy_from_slice(&t.data[src..src + tw]);
                if any_maps {
                    maps.erosion[dst..dst + tw].copy_from_slice(&t.maps.erosion[src..src + tw]);
                    maps.deposition[dst..dst + tw]
                        .copy_from_slice(&t.maps.deposition[src..src + tw]);
                    maps.flow[dst..dst + tw].copy_from_slice(&t.maps.flow[src..src + tw]);
                    maps.wetness[dst..dst + tw].copy_from_slice(&t.maps.wetness[src..src + tw]);
                    maps.sediment[dst..dst + tw].copy_from_slice(&t.maps.sediment[src..src + tw]);
                }
            }
        }
    }
    let mut hf = Heightfield::from_data(total_w, total_h, data, first.meta.clone())?;
    hf.maps = maps;
    hf.validate()?;
    Ok(hf)
}

/// Write a manifest as pretty JSON.
pub fn write_manifest(dir: &Path, manifest: &TileManifest) -> Result<()> {
    let text = serde_json::to_string_pretty(manifest)
        .map_err(|e| TerraneError::Invalid(format!("cannot serialize tile manifest: {e}")))?;
    std::fs::write(dir.join(TILE_MANIFEST_FILE), text)?;
    Ok(())
}

/// Read and validate `tiles.json` from a tile folder.
pub fn load_manifest(dir: &Path) -> Result<TileManifest> {
    let path = dir.join(TILE_MANIFEST_FILE);
    let text = std::fs::read_to_string(&path).map_err(|e| {
        TerraneError::Invalid(format!("cannot read tile manifest {}: {e}", path.display()))
    })?;
    let manifest: TileManifest = serde_json::from_str(&text).map_err(|e| {
        TerraneError::Invalid(format!("invalid tile manifest {}: {e}", path.display()))
    })?;
    if manifest.format != TILE_MANIFEST_FORMAT {
        return Err(TerraneError::Format(format!(
            "{} has format '{}', expected '{TILE_MANIFEST_FORMAT}'",
            path.display(),
            manifest.format
        )));
    }
    if manifest.version != TILE_MANIFEST_VERSION {
        return Err(TerraneError::Format(format!(
            "tile manifest version {} is not supported (expected {TILE_MANIFEST_VERSION})",
            manifest.version
        )));
    }
    validate_layout(
        manifest.cols,
        manifest.rows,
        manifest.tile_width,
        manifest.tile_height,
    )?;
    manifest.meta.validate()?;
    if manifest.world_width != manifest.cols * manifest.tile_width
        || manifest.world_height != manifest.rows * manifest.tile_height
    {
        return Err(TerraneError::Format(
            "tile manifest world size does not match its layout".to_string(),
        ));
    }
    if manifest.tiles.len() != manifest.cols * manifest.rows {
        return Err(TerraneError::Format(format!(
            "tile manifest lists {} tiles, expected {}",
            manifest.tiles.len(),
            manifest.cols * manifest.rows
        )));
    }
    for (i, t) in manifest.tiles.iter().enumerate() {
        let row = i / manifest.cols;
        let col = i % manifest.cols;
        if t.row != row || t.col != col {
            return Err(TerraneError::Format(format!(
                "tile manifest entry {i} is row {} col {}, expected row {row} col {col}",
                t.row, t.col
            )));
        }
        if t.width != manifest.tile_width || t.height != manifest.tile_height {
            return Err(TerraneError::Format(format!(
                "tile manifest entry {i} is {}x{}, expected {}x{}",
                t.width, t.height, manifest.tile_width, manifest.tile_height
            )));
        }
        if t.file.is_empty()
            || t.file.contains('/')
            || t.file.contains('\\')
            || t.file.contains("..")
        {
            return Err(TerraneError::Format(format!(
                "tile manifest entry {i} has an unsafe file name '{}'",
                t.file
            )));
        }
    }
    Ok(manifest)
}

/// Load all tiles listed in a folder's manifest, in row-major order.
pub fn load_tiles_from_dir(dir: &Path) -> Result<(TileManifest, Vec<Heightfield>)> {
    let manifest = load_manifest(dir)?;
    let mut tiles = Vec::with_capacity(manifest.tiles.len());
    for entry in &manifest.tiles {
        let path = dir.join(&entry.file);
        let hf = format::load(&path).map_err(|e| {
            TerraneError::Format(format!("cannot load tile {}: {e}", path.display()))
        })?;
        if hf.width != entry.width || hf.height != entry.height {
            return Err(TerraneError::Format(format!(
                "tile {} is {}x{}, manifest says {}x{}",
                entry.file, hf.width, hf.height, entry.width, entry.height
            )));
        }
        if hf.maps.is_empty() == entry.has_maps {
            return Err(TerraneError::Format(format!(
                "tile {} map presence does not match its manifest entry",
                entry.file
            )));
        }
        tiles.push(hf);
    }
    Ok((manifest, tiles))
}

/// Write tiles to a folder with a manifest. Used by split and by tests.
#[allow(clippy::too_many_arguments)]
pub fn write_tile_set(
    out_dir: &Path,
    prefix: &str,
    cols: usize,
    rows: usize,
    tile_w: usize,
    tile_h: usize,
    meta: Meta,
    tiles: &[Heightfield],
) -> Result<TileManifest> {
    if tiles.len() != cols * rows {
        return Err(TerraneError::Invalid(format!(
            "expected {} tiles, got {}",
            cols * rows,
            tiles.len()
        )));
    }
    validate_layout(cols, rows, tile_w, tile_h)?;
    std::fs::create_dir_all(out_dir)?;
    let mut entries = Vec::with_capacity(tiles.len());
    for (i, tile) in tiles.iter().enumerate() {
        let row = i / cols;
        let col = i % cols;
        if tile.width != tile_w || tile.height != tile_h {
            return Err(TerraneError::Invalid(format!(
                "tile {} is {}x{}, expected {}x{}",
                i, tile.width, tile.height, tile_w, tile_h
            )));
        }
        let file = tile_file_name(prefix, row, col);
        format::save(&out_dir.join(&file), tile)?;
        entries.push(TileEntry {
            row,
            col,
            file,
            width: tile_w,
            height: tile_h,
            has_maps: !tile.maps.is_empty(),
        });
    }
    let manifest = TileManifest {
        format: TILE_MANIFEST_FORMAT.to_string(),
        version: TILE_MANIFEST_VERSION,
        cols,
        rows,
        tile_width: tile_w,
        tile_height: tile_h,
        world_width: cols * tile_w,
        world_height: rows * tile_h,
        meta,
        tiles: entries,
    };
    write_manifest(out_dir, &manifest)?;
    Ok(manifest)
}

/// Stitch rendered tile PNGs into one mosaic PNG. Images must be RGB or RGBA
/// 8-bit PNGs with identical dimensions.
pub fn mosaic_pngs(paths: &[PathBuf], cols: usize, rows: usize, out: &Path) -> Result<()> {
    if cols == 0 || rows == 0 || paths.len() != cols * rows {
        return Err(TerraneError::Invalid(format!(
            "mosaic needs {cols}x{rows} images, got {}",
            paths.len()
        )));
    }
    let mut images = Vec::with_capacity(paths.len());
    let mut tw = 0usize;
    let mut th = 0usize;
    for (i, path) in paths.iter().enumerate() {
        let (w, h, rgba) = crate::maps::load_png_rgba(path).map_err(|e| {
            TerraneError::Invalid(format!("cannot read tile PNG {}: {e}", path.display()))
        })?;
        if i == 0 {
            tw = w;
            th = h;
        } else if w != tw || h != th {
            return Err(TerraneError::Invalid(format!(
                "tile PNG {} is {w}x{h}, expected {tw}x{th} for a seamless mosaic",
                path.display()
            )));
        }
        images.push(rgba);
    }
    let mw = cols * tw;
    let mh = rows * th;
    let mut rgb = vec![0u8; mw * mh * 3];
    for row in 0..rows {
        for col in 0..cols {
            let img = &images[row * cols + col];
            for y in 0..th {
                for x in 0..tw {
                    let s = (y * tw + x) * 4;
                    let d = ((row * th + y) * mw + col * tw + x) * 3;
                    rgb[d] = img[s];
                    rgb[d + 1] = img[s + 1];
                    rgb[d + 2] = img[s + 2];
                }
            }
        }
    }
    let file = File::create(out)?;
    let mut w = BufWriter::new(file);
    let mut enc = png::Encoder::new(&mut w, mw as u32, mh as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Default);
    let mut writer = enc
        .write_header()
        .map_err(|e| TerraneError::Png(e.to_string()))?;
    writer
        .write_image_data(&rgb)
        .map_err(|e| TerraneError::Png(e.to_string()))?;
    writer
        .finish()
        .map_err(|e| TerraneError::Png(e.to_string()))?;
    w.flush()?;
    Ok(())
}
