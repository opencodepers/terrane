//! Resumable, optionally parallel render farm for tile sets.

use crate::RenderError;
use crate::{render_to_png, RenderOptions};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use terrane_core::format;
use terrane_core::tile::{load_manifest, mosaic_pngs, TILE_MANIFEST_FILE};
use terrane_core::{Result as CoreResult, TerraneError};

/// Render manifest file name written into the output folder.
pub const RENDER_MANIFEST_FILE: &str = "render-manifest.json";

/// Options for a tile render farm.
#[derive(Clone, Debug)]
pub struct TileFarmOptions {
    /// Render options shared by every tile (size, mode, camera, exposure).
    pub render: RenderOptions,
    /// Number of worker threads (1 renders sequentially in this thread).
    pub jobs: usize,
    /// Re-render tiles even when their PNG already exists.
    pub force: bool,
    /// Optional path for a stitched mosaic PNG of all rendered tiles.
    pub mosaic: Option<PathBuf>,
}

impl Default for TileFarmOptions {
    fn default() -> Self {
        TileFarmOptions {
            render: RenderOptions::default(),
            jobs: 1,
            force: false,
            mosaic: None,
        }
    }
}

/// Result for one tile.
#[derive(Clone, Debug, Serialize)]
pub struct TileFarmTile {
    /// Zero-based row.
    pub row: usize,
    /// Zero-based column.
    pub col: usize,
    /// Input tile file.
    pub input: String,
    /// Output PNG file name.
    pub output: String,
    /// `rendered`, `skipped` or `failed:pending`.
    pub status: String,
}

/// Render manifest and summary.
#[derive(Clone, Debug, Serialize)]
pub struct TileFarmReport {
    /// Manifest format name.
    pub format: String,
    /// Manifest version.
    pub version: u32,
    /// Output width of each tile in pixels.
    pub width: u32,
    /// Output height of each tile in pixels.
    pub height: u32,
    /// Worker count requested.
    pub jobs: usize,
    /// Passed to the renderer's first adapter.
    pub adapter: String,
    /// Passed to the renderer's first backend.
    pub backend: String,
    /// Tiles rendered in this run.
    pub rendered: usize,
    /// Tiles skipped because the PNG already existed.
    pub skipped: usize,
    /// Tiles that failed.
    pub failed: usize,
    /// Per-tile results in row-major order.
    pub tiles: Vec<TileFarmTile>,
    /// Mosaic path, when requested and written.
    pub mosaic: Option<String>,
    /// Wall time in milliseconds.
    pub elapsed_ms: f64,
    /// Failure messages, when any.
    pub errors: Vec<String>,
}

/// Render every tile in a tile folder.
///
/// Resumable: a tile whose PNG already exists in `out_dir` is skipped unless
/// `force` is true. Tiles are loaded and rendered one per worker, so each
/// worker holds one tile and one wgpu instance. `jobs > 1` uses OS threads;
/// how well that parallelises depends on the GPU driver (llvmpipe renders on
/// the CPU, so more jobs use more CPU cores).
pub fn render_tile_farm(
    in_dir: &Path,
    out_dir: &Path,
    opts: &TileFarmOptions,
) -> Result<TileFarmReport, RenderError> {
    let manifest = if in_dir.join(TILE_MANIFEST_FILE).exists() {
        load_manifest(in_dir)?
    } else {
        return Err(RenderError::Invalid(format!(
            "{} has no {TILE_MANIFEST_FILE}; run tile build or tile split first",
            in_dir.display()
        )));
    };
    opts.render.validate()?;
    if opts.jobs == 0 {
        return Err(RenderError::Invalid("jobs must be at least 1".into()));
    }
    if opts.jobs > 64 {
        return Err(RenderError::Invalid("jobs must be at most 64".into()));
    }
    std::fs::create_dir_all(out_dir)?;
    let started = Instant::now();
    let n = manifest.tiles.len();
    let tiles: Vec<TileFarmTile> = manifest
        .tiles
        .iter()
        .map(|t| {
            let stem = Path::new(&t.file)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("tile");
            TileFarmTile {
                row: t.row,
                col: t.col,
                input: t.file.clone(),
                output: format!("{stem}.png"),
                status: "pending".to_string(),
            }
        })
        .collect();
    let statuses: Vec<Mutex<String>> = (0..n).map(|_| Mutex::new("pending".to_string())).collect();
    let errors: Mutex<Vec<(usize, String)>> = Mutex::new(Vec::new());
    let next = AtomicUsize::new(0);
    let adapter: Mutex<String> = Mutex::new(String::new());
    let backend: Mutex<String> = Mutex::new(String::new());
    let write_lock = Mutex::new(());
    let write_manifest = |statuses: &[Mutex<String>], mosaic: Option<&str>| {
        let _guard = write_lock.lock().unwrap();
        let list: Vec<TileFarmTile> = tiles
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut copy = t.clone();
                copy.status = statuses[i].lock().unwrap().clone();
                copy
            })
            .collect();
        let rendered = list.iter().filter(|t| t.status == "rendered").count();
        let skipped = list.iter().filter(|t| t.status == "skipped").count();
        let failed = list
            .iter()
            .filter(|t| t.status.starts_with("failed"))
            .count();
        let doc = serde_json::json!({
            "format": "terrane-tile-renders",
            "version": 1,
            "width": opts.render.width,
            "height": opts.render.height,
            "jobs": opts.jobs,
            "force": opts.force,
            "rendered": rendered,
            "skipped": skipped,
            "failed": failed,
            "mosaic": mosaic,
            "tiles": list,
        });
        let _ = std::fs::write(
            out_dir.join(RENDER_MANIFEST_FILE),
            serde_json::to_string_pretty(&doc).unwrap_or_default(),
        );
    };
    let work = || loop {
        let i = next.fetch_add(1, Ordering::SeqCst);
        if i >= n {
            break;
        }
        let entry = &manifest.tiles[i];
        let out_path = out_dir.join(&tiles[i].output);
        if !opts.force && out_path.exists() {
            *statuses[i].lock().unwrap() = "skipped".to_string();
            write_manifest(&statuses, opts.mosaic.as_ref().and_then(|p| p.to_str()));
            continue;
        }
        let input = in_dir.join(&entry.file);
        let result: CoreResult<()> = (|| {
            let mut hf = format::load(&input)?;
            // Tile files carry the whole-world metadata. Scale world_size_m to
            // the tile width so slopes match the combined world render (exact
            // for square worlds; Meta stores one square world size).
            if manifest.world_width > 0 {
                hf.meta.world_size_m *= entry.width as f32 / manifest.world_width as f32;
            }
            let mut ropts = opts.render.clone();
            ropts.material = None;
            ropts.objects = Vec::new();
            match render_to_png(&hf, &ropts, &out_path) {
                Ok(img) => {
                    let needs = adapter.lock().unwrap().is_empty();
                    if needs {
                        *adapter.lock().unwrap() = img.adapter;
                        *backend.lock().unwrap() = img.backend;
                    }
                }
                Err(e) => return Err(TerraneError::Invalid(e.to_string())),
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                *statuses[i].lock().unwrap() = "rendered".to_string();
            }
            Err(e) => {
                *statuses[i].lock().unwrap() = "failed".to_string();
                errors
                    .lock()
                    .unwrap()
                    .push((i, format!("tile {}: {e}", entry.file)));
            }
        }
        write_manifest(&statuses, opts.mosaic.as_ref().and_then(|p| p.to_str()));
    };
    if opts.jobs <= 1 {
        work();
    } else {
        std::thread::scope(|scope| {
            for _ in 0..opts.jobs {
                scope.spawn(work);
            }
        });
    }
    let mut errs: Vec<(usize, String)> = errors.into_inner().unwrap();
    errs.sort_by_key(|(i, _)| *i);
    let error_messages: Vec<String> = errs.iter().map(|(_, m)| m.clone()).collect();
    let final_tiles: Vec<TileFarmTile> = tiles
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut copy = t.clone();
            copy.status = statuses[i].lock().unwrap().clone();
            copy
        })
        .collect();
    let rendered = final_tiles
        .iter()
        .filter(|t| t.status == "rendered")
        .count();
    let skipped = final_tiles.iter().filter(|t| t.status == "skipped").count();
    let failed = final_tiles.iter().filter(|t| t.status == "failed").count();
    let mut mosaic_written = None;
    if error_messages.is_empty() {
        if let Some(mosaic) = &opts.mosaic {
            let paths: Vec<PathBuf> = final_tiles
                .iter()
                .map(|t| out_dir.join(&t.output))
                .collect();
            mosaic_pngs(&paths, manifest.cols, manifest.rows, mosaic)?;
            mosaic_written = Some(mosaic.display().to_string());
        }
    }
    let a = adapter.into_inner().unwrap();
    let b = backend.into_inner().unwrap();
    write_manifest(&statuses, mosaic_written.as_deref());
    let report = TileFarmReport {
        format: "terrane-tile-renders".to_string(),
        version: 1,
        width: opts.render.width,
        height: opts.render.height,
        jobs: opts.jobs,
        adapter: a,
        backend: b,
        rendered,
        skipped,
        failed,
        tiles: final_tiles,
        mosaic: mosaic_written,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        errors: error_messages,
    };
    if report.failed > 0 {
        return Err(RenderError::Invalid(format!(
            "{} of {} tiles failed: {}",
            report.failed,
            report.tiles.len(),
            report.errors.join("; ")
        )));
    }
    Ok(report)
}
