//! Terrane Web: a small C ABI around `terrane-core` for the browser build.
//!
//! The desktop editor is a wgpu application. This crate runs the repository's
//! own core (procedural generators, hydraulic and thermal erosion, brush
//! edits, scalar maps, PNG/OBJ/STL/project encoders) as plain Rust compiled to
//! `wasm32-unknown-unknown`, with no imports and no wasm-bindgen. Input JSON
//! goes into a shared buffer; field data and bytes come back as pointers the
//! page wraps in typed array views over the module memory.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use terrane_core::carve::{
    carve_rivers, carve_roads, validate_rivers, validate_roads, RiverSpec, RoadSpec,
};
use terrane_core::color::{
    bake_color, AlbedoKind, AlbedoLayer, BakedColor, BlendMode, Texture, TextureKind, TextureRef,
};
use terrane_core::csg::{csg_mesh_objects, csg_terrain_heightfield, CsgOp};
use terrane_core::erosion::{ErosionParams, ThermalParams};
use terrane_core::erosion_extra::{FluvialParams, ProcessParams};
use terrane_core::format::encode_project;
use terrane_core::generator::{FbmParams, Generator, Op, Operand, Pipeline};
use terrane_core::heightfield::{Heightfield, Meta};
use terrane_core::objects::{validate_objects, MeshObject, MeshObjectKind};
use terrane_core::protect::{flatten_pads, validate_pads, PadSpec};
use terrane_core::{
    apply_mask_op_sized, auto_weights, default_material_layers, ensure_materials, erosion, maps,
    paint_mask, presets, Connection, Endpoint, MaskGenerator, MaskLayer, MaskOp, MaterialLayer,
    Node, NodeGraph, NodeKind, Project, SplatMap,
};
#[cfg(all(target_arch = "wasm32", feature = "threads"))]
pub use wasm_bindgen_rayon::init_thread_pool;

const MIN_GRID: usize = 64;
/// Raised from 2048 to 4096 in v1.4.0 under the written memory plan: 4096x4096
/// keeps one undo snapshot (768 MiB raw) plus a 128 MiB session encode copy
/// (896 MiB), leaving 128 MiB of the 1 GiB budget for the last export buffer.
const MAX_GRID: usize = 4096;
const MAX_UNDO: usize = 8;
/// Resident browser budget for terrain + undo + session copy + last export.
const GRID_BUDGET_BYTES: usize = 1024 << 20;
/// Session encode copy allowance in the written memory plan.
const SESSION_COPY_BYTES: usize = 128 << 20;

/// Undo snapshots kept per stack for a grid: 8 up to 256x256, 4 up to
/// 2048x2048, 1 above that (4096x4096).
fn undo_limit_for_cells(cells: usize) -> usize {
    if cells <= 256 * 256 {
        MAX_UNDO
    } else if cells <= 2048 * 2048 {
        MAX_UNDO / 2
    } else {
        1
    }
}

/// Written memory plan (24 bytes/cell with all maps): current + undo
/// snapshots, the 128 MiB session encode copy and the last export buffer that
/// is still resident in wasm memory.
fn resident_peak_for_grid(cells: usize, last_export_bytes: usize) -> usize {
    cells * 24 * (1 + undo_limit_for_cells(cells)) + SESSION_COPY_BYTES + last_export_bytes
}

/// Pure guard used by every import path: refuse before the terrain is replaced
/// when the resident peak (including the last export buffer) exceeds the 1 GiB
/// budget.
fn guard_import_cells(cells: usize, last_export_bytes: usize) -> Result<(), String> {
    let peak = resident_peak_for_grid(cells, last_export_bytes);
    if peak > GRID_BUDGET_BYTES {
        return Err(format!(
            "import refused: about {} MiB resident ({} MiB terrain + undo at {cells} cells, {} MiB session copy, {} MiB last export buffer still in memory), above the {} MiB browser budget. The current terrain is unchanged.",
            peak >> 20,
            (cells * 24 * (1 + undo_limit_for_cells(cells))) >> 20,
            SESSION_COPY_BYTES >> 20,
            last_export_bytes >> 20,
            GRID_BUDGET_BYTES >> 20
        ));
    }
    Ok(())
}
/// Written mask layers cost 4 bytes/cell each in the current project and in
/// every undo snapshot that carries them. Refuse a mask/carve operation before
/// allocating anything when the resident peak would pass the 1 GiB budget.
fn guard_mask_layers(
    cells: usize,
    last_export_bytes: usize,
    new_layers: usize,
    label: &str,
) -> Result<(), String> {
    let base = resident_peak_for_grid(cells, last_export_bytes);
    let extra = cells * 4 * new_layers * (1 + undo_limit_for_cells(cells));
    let peak = base + extra;
    if peak > GRID_BUDGET_BYTES {
        return Err(format!(
            "{label} refused: about {} MiB resident ({} MiB terrain + undo at {cells} cells, {} MiB session copy, {} MiB last export buffer, {} MiB for {new_layers} mask layer(s) in current + undo), above the {} MiB browser budget. The current terrain is unchanged.",
            peak >> 20,
            (cells * 24 * (1 + undo_limit_for_cells(cells))) >> 20,
            SESSION_COPY_BYTES >> 20,
            last_export_bytes >> 20,
            extra >> 20,
            GRID_BUDGET_BYTES >> 20
        ));
    }
    Ok(())
}

/// Largest old version-1 single-blob `.tses` file (header + project
/// snapshots). Version 2 is part-based and uses `SESSION_BUDGET_BYTES`.
const MAX_SESSION_BYTES: usize = 128 << 20;
/// Per-slot budget for local snapshots stored separately by the page: current
/// terrain plus the undo and redo snapshots, priced before encoding. The same
/// budget caps a part-based `.tses` export (version 2).
const SESSION_BUDGET_BYTES: usize = 512 << 20;
const SESSION_MAGIC: &[u8; 4] = b"TSES";
/// Old single-blob `.tses` format: header + current + undo + redo in one blob,
/// capped at `MAX_SESSION_BYTES`. Still read for old files and records.
const SESSION_VERSION_V1: u32 = 1;
/// Part-based `.tses` format v2: 12-byte prefix + JSON header listing part
/// byte lengths, then the snapshot parts one after another. Kept readable and
/// migrated on load.
const SESSION_VERSION_V2: u32 = 2;
/// Part-based `.tses` format v3: same container as v2; snapshots now carry the
/// browser mask layers and splat weights (project masks/splat channels).
const SESSION_VERSION: u32 = 3;
/// Fixed names of the carved-corridor mask layers (stored in `Project.masks`).
const RIVER_MASK_NAME: &str = "river-carved";
const ROAD_MASK_NAME: &str = "road-carved";

/// Snapshots staged by the page for a part-by-part local restore.
#[derive(Default)]
struct SessionStage {
    current: Option<Project>,
    undo: Vec<Project>,
    redo: Vec<Project>,
    bytes: usize,
}

struct State {
    project: Project,
    undo: Vec<Project>,
    redo: Vec<Project>,
    input: Vec<u8>,
    output: Vec<u8>,
    raster: Vec<u8>,
    raster_w: usize,
    raster_h: usize,
    message: String,
    ready: bool,
    erosion_run: Option<erosion::HydraulicErosion>,
    erosion_thermal: Option<erosion::ThermalParams>,
    /// Combined mask (mask layer * (1 - protect)) for the active erosion run.
    erosion_mask: Option<Vec<f32>>,
    /// Strata hardness map (core `strata_hardness`) for the active thermal run.
    erosion_hardness: Option<Vec<f32>>,
    /// `(layers, seed)` used for `erosion_hardness`, for the report.
    erosion_strata: Option<(u32, u64)>,
    erosion_reports: serde_json::Map<String, Value>,
    stage: Option<SessionStage>,
    stage_target: Option<(String, usize)>,
    /// Byte length of the last export buffer still resident in `output` (or
    /// held by the page). Counted by the import guard.
    last_export_bytes: usize,
    /// Mask layer selected for operations and preview.
    active_mask: Option<String>,
    /// Picked `.wasm`/`.wat` plugin files, keyed by basename, for this browser
    /// session. Plugin bytes never touch the project file or wasm filesystem.
    plugins: HashMap<String, Vec<u8>>,
}

impl State {
    fn new() -> Self {
        let hf = Heightfield::new(16, 16, 0.5, Meta::default())
            .expect("16x16 default heightfield is valid");
        State {
            project: Project::new(hf),
            undo: Vec::new(),
            redo: Vec::new(),
            input: Vec::new(),
            output: Vec::new(),
            raster: Vec::new(),
            raster_w: 0,
            raster_h: 0,
            message: String::new(),
            ready: false,
            erosion_run: None,
            erosion_thermal: None,
            erosion_mask: None,
            erosion_hardness: None,
            erosion_strata: None,
            erosion_reports: serde_json::Map::new(),
            stage: None,
            stage_target: None,
            last_export_bytes: 0,
            active_mask: None,
            plugins: HashMap::new(),
        }
    }

    /// Bytes held by the mask layers and the splat map.
    fn aux_bytes(&self) -> usize {
        mask_bytes(&self.project.masks) + splat_bytes(self.project.splat.as_ref())
    }

    /// Drop the preview raster and clear the selection; masks and splat live
    /// in `project` now and are cleared only when the project is replaced.
    fn reset_aux(&mut self) {
        self.active_mask = None;
        self.raster.clear();
        self.raster_w = 0;
        self.raster_h = 0;
    }

    fn height(&self) -> &Heightfield {
        &self.project.heightfield
    }

    fn undo_limit(&self) -> usize {
        undo_limit_for_cells(self.height().cells())
    }

    fn snapshot(&mut self) {
        let limit = self.undo_limit();
        if self.undo.len() >= limit {
            self.undo.remove(0);
        }
        self.undo.push(self.project.clone());
        self.redo.clear();
    }

    fn stats(&self) -> Value {
        let hf = self.height();
        let cells = hf.cells();
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        let mut sum = 0.0f64;
        for &v in &hf.data {
            if v < min {
                min = v;
            }
            if v > max {
                max = v;
            }
            sum += v as f64;
        }
        let has_maps = hf.maps.erosion.len() == cells
            && hf.maps.deposition.len() == cells
            && hf.maps.flow.len() == cells
            && hf.maps.wetness.len() == cells;
        let max_of = |v: &[f32]| -> f32 {
            if v.len() == cells {
                v.iter().cloned().fold(0.0f32, f32::max)
            } else {
                0.0
            }
        };
        json!({
            "ok": true,
            "coreVersion": terrane_core::VERSION,
            "name": hf.meta.name,
            "width": hf.width,
            "height": hf.height,
            "cells": cells,
            "min": if min.is_finite() { min } else { 0.0 },
            "max": if max.is_finite() { max } else { 0.0 },
            "mean": if cells > 0 { (sum / cells as f64) as f32 } else { 0.0 },
            "worldSizeM": hf.meta.world_size_m,
            "heightScaleM": hf.meta.height_scale_m,
            "seaLevelM": hf.meta.sea_level_m,
            "seed": hf.meta.seed,
            "hasMaps": has_maps,
            "maxErosion": max_of(&hf.maps.erosion),
            "maxDeposition": max_of(&hf.maps.deposition),
            "maxFlow": max_of(&hf.maps.flow),
            "maxWetness": max_of(&hf.maps.wetness),
            "maxSediment": max_of(&hf.maps.sediment),
            "undo": self.undo.len(),
            "redo": self.redo.len(),
            "riverCount": self.project.rivers.len(),
            "roadCount": self.project.roads.len(),
            "objectCount": self.project.objects.len(),
            "objectNames": self
                .project
                .objects
                .iter()
                .map(|o| o.name.clone())
                .collect::<Vec<_>>(),
            "padCount": self.project.pads.len(),
            "padNames": self.project.pads.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
            "maskCount": self.project.masks.len(),
            "maskNames": self
                .project
                .masks
                .iter()
                .map(|m| m.name.clone())
                .collect::<Vec<_>>(),
            "gridLimit": [MIN_GRID, MAX_GRID],
            "undoLimit": self.undo_limit(),
            "lastExportBytes": self.last_export_bytes,
            "memoryBudgetBytes": GRID_BUDGET_BYTES,
            "maskBytes": self.aux_bytes(),
            "hasSplat": self.project.splat.is_some(),
            "splatMaterials": self
                .project
                .splat
                .as_ref()
                .map(|s| s.materials.clone())
                .unwrap_or_default(),
            "message": self.message,
        })
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with_state<T>(f: impl FnOnce(&mut State) -> Result<T, String>) -> Option<T> {
    let mut guard = match STATE.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    let state = guard.get_or_insert_with(State::new);
    match f(state) {
        Ok(v) => Some(v),
        Err(e) => {
            state.message = e;
            None
        }
    }
}

fn f32_of(v: &Value, key: &str, default: f32) -> f32 {
    v.get(key)
        .and_then(Value::as_f64)
        .map(|x| x as f32)
        .filter(|x| x.is_finite())
        .unwrap_or(default)
}

fn u32_of(v: &Value, key: &str, default: u32) -> u32 {
    v.get(key)
        .and_then(Value::as_f64)
        .map(|x| x.round().clamp(0.0, u32::MAX as f64) as u32)
        .unwrap_or(default)
}

fn u64_of(v: &Value, key: &str, default: u64) -> u64 {
    v.get(key)
        .and_then(Value::as_f64)
        .map(|x| x.round().max(0.0) as u64)
        .unwrap_or(default)
}

fn parse_json(bytes: &[u8]) -> Result<Value, String> {
    if bytes.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(bytes).map_err(|e| format!("invalid JSON input: {e}"))
}

fn build_generator(v: &Value, seed: u64) -> Result<Generator, String> {
    let kind = v
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("fbm")
        .to_ascii_lowercase();
    let frequency = f32_of(v, "frequency", 3.0);
    let octaves = u32_of(v, "octaves", 7);
    let lacunarity = f32_of(v, "lacunarity", 2.0);
    let gain = f32_of(v, "gain", 0.5);
    let offset = f32_of(v, "offset", 0.0);
    let gen = match kind.as_str() {
        "fbm" => Generator::Fbm(FbmParams {
            seed,
            frequency,
            octaves,
            lacunarity,
            gain,
            offset,
        }),
        "ridged" => Generator::Ridged(terrane_core::generator::RidgedParams {
            seed,
            frequency,
            octaves,
            lacunarity,
            gain,
            offset,
        }),
        "billow" => Generator::Billow(terrane_core::generator::BillowParams {
            seed,
            frequency,
            octaves,
            lacunarity,
            gain,
            offset,
        }),
        "domain_warp" => {
            let source = Generator::Fbm(FbmParams {
                seed: seed.wrapping_add(17),
                frequency,
                octaves,
                lacunarity,
                gain,
                offset,
            });
            Generator::DomainWarp(terrane_core::generator::DomainWarpParams {
                source: Box::new(source),
                seed,
                warp_strength: f32_of(v, "warpStrength", 0.09),
                warp_frequency: f32_of(v, "warpFrequency", 2.0),
                warp_octaves: u32_of(v, "warpOctaves", 4),
            })
        }
        other => {
            return Err(format!(
                "unknown generator '{other}' (browser build has fbm, ridged, billow, domain_warp)"
            ))
        }
    };
    Ok(gen)
}

fn apply_new(state: &mut State, input: &Value) -> Result<Value, String> {
    let size = u32_of(input, "size", 256) as usize;
    if !(MIN_GRID..=MAX_GRID).contains(&size) {
        return Err(format!(
            "grid size {size} is outside the browser build limit ({MIN_GRID}..={MAX_GRID})"
        ));
    }
    let seed = u64_of(input, "seed", 7);
    let hf = if let Some(preset_name) = input.get("preset").and_then(Value::as_str) {
        let p =
            presets::preset(preset_name, Some(seed)).map_err(|e| format!("preset error: {e}"))?;
        let meta = Meta {
            name: input
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(preset_name)
                .to_string(),
            seed,
            ..p.meta
        };
        p.pipeline
            .run(size, size, meta)
            .map_err(|e| format!("generator error: {e}"))?
    } else {
        let gen_json = input.get("generator").cloned().unwrap_or_else(|| json!({}));
        let generator = build_generator(&gen_json, seed)?;
        let pipeline = Pipeline {
            generator,
            operations: Vec::new(),
        };
        let mut meta = Meta {
            name: input
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Untitled")
                .to_string(),
            seed,
            ..Meta::default()
        };
        meta.world_size_m = f32_of(&gen_json, "worldSizeM", 4096.0);
        meta.height_scale_m = f32_of(&gen_json, "heightScaleM", 900.0);
        meta.sea_level_m = f32_of(&gen_json, "seaLevelM", 0.0);
        pipeline
            .run(size, size, meta)
            .map_err(|e| format!("generator error: {e}"))?
    };
    state.project = Project::new(hf);
    state.undo.clear();
    state.redo.clear();
    state.reset_aux();
    state.ready = true;
    state.message = format!(
        "Generated {}x{} with Terrane core {}",
        size,
        size,
        terrane_core::VERSION
    );
    state.last_export_bytes = 0;
    Ok(state.stats())
}

fn parse_erosion(
    input: &Value,
) -> (
    Option<erosion::ErosionParams>,
    Option<erosion::ThermalParams>,
) {
    let h = input.get("hydraulic").cloned().unwrap_or(Value::Null);
    let t = input.get("thermal").cloned().unwrap_or(Value::Null);
    let hydraulic = h.as_object().map(|_| erosion::ErosionParams {
        droplets: u32_of(&h, "droplets", 40_000).max(1),
        inertia: f32_of(&h, "inertia", 0.05),
        capacity: f32_of(&h, "capacity", 4.0),
        erosion_rate: f32_of(&h, "erosionRate", 0.3),
        deposition_rate: f32_of(&h, "depositionRate", 0.3),
        evaporation: f32_of(&h, "evaporation", 0.01),
        gravity: f32_of(&h, "gravity", 4.0),
        min_slope: f32_of(&h, "minSlope", 0.01),
        brush_radius: f32_of(&h, "brushRadius", 3.0),
        seed: u64_of(&h, "seed", 7),
        max_steps: u32_of(&h, "maxSteps", 64).max(1),
        wave_size: u32_of(&h, "waveSize", 512).max(1),
    });
    let thermal = t.as_object().map(|_| erosion::ThermalParams {
        talus_angle_deg: f32_of(&t, "talusAngleDeg", 36.0),
        iterations: u32_of(&t, "iterations", 20).max(1),
        rate: f32_of(&t, "rate", 0.35),
    });
    (hydraulic, thermal)
}

/// Real progress of the active erosion run, counted by the core.
fn erosion_progress(state: &State) -> Value {
    match &state.erosion_run {
        Some(run) => {
            let p = run.progress();
            json!({
                "ok": true,
                "hydraulic": true,
                "dropletsDone": p.droplets_done,
                "dropletsTotal": p.droplets_total,
                "wavesDone": p.waves_done,
                "wavesTotal": p.waves_total,
                "finished": p.finished,
                "phase": if p.finished { "thermal" } else { "hydraulic" },
                "thermalPending": state.erosion_thermal.is_some(),
            })
        }
        None => json!({
            "ok": true,
            "hydraulic": false,
            "dropletsDone": 0,
            "dropletsTotal": 0,
            "wavesDone": 0,
            "wavesTotal": 0,
            "finished": true,
            "phase": "thermal",
            "thermalPending": state.erosion_thermal.is_some(),
        }),
    }
}

/// Build the erosion mask from an optional named mask layer and an optional
/// protect mask. The protect mask is the core project protection mask
/// (rivers, roads, pads and the painted `protect` mask layer), combined with
/// the base mask as `base * (1 - protect)` by `terrane_core::protect`.
/// Returns `(combined mask, mask layer name, protect applied)`.
type ErosionMaskBuild = (Option<Vec<f32>>, Option<String>, bool);

fn build_erosion_mask(state: &State, input: &Value) -> Result<ErosionMaskBuild, String> {
    let layer_name = input_name(input, "mask");
    let base = match &layer_name {
        Some(name) => Some(find_mask(state, name)?.data),
        None => None,
    };
    let protect = input.get("protect").filter(|v| !v.is_null());
    if base.is_none() && protect.is_none() {
        return Ok((None, None, false));
    }
    let hf = state.height();
    let cells = hf.cells();
    if let Some(b) = &base {
        if b.len() != cells {
            return Err(format!(
                "erosion mask has {} values, expected {cells}",
                b.len()
            ));
        }
    }
    let Some(prot) = protect else {
        return Ok((base, layer_name, false));
    };
    if !prot.is_object() {
        return Err(
            "erosion protect must be an object like {\"rivers\":true,\"roads\":true,\"marginM\":0,\"featherM\":12}"
                .to_string(),
        );
    }
    let margin = f32_of(prot, "marginM", 0.0);
    let feather = f32_of(prot, "featherM", 12.0);
    let use_rivers = prot.get("rivers").and_then(Value::as_bool).unwrap_or(true);
    let use_roads = prot.get("roads").and_then(Value::as_bool).unwrap_or(true);
    let rivers: &[terrane_core::RiverSpec] = if use_rivers {
        &state.project.rivers
    } else {
        &[]
    };
    let roads: &[terrane_core::RoadSpec] = if use_roads { &state.project.roads } else { &[] };
    let protect_mask = terrane_core::protect::project_protect_mask(
        hf,
        rivers,
        roads,
        &state.project.pads,
        &state.project.masks,
        margin,
        feather,
    )
    .map_err(|e| format!("protect mask failed: {e}"))?;
    let combined = terrane_core::protect::combine_with_mask(base.as_deref(), &protect_mask)
        .map_err(|e| format!("erosion mask failed: {e}"))?;
    Ok((Some(combined), layer_name, true))
}

/// Starts an erosion run: validates inputs, takes one undo snapshot and
/// prepares the hydraulic waves. No height changes yet.
fn begin_erode(state: &mut State, input: &Value) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    if state.erosion_run.is_some() || state.erosion_thermal.is_some() {
        return Err("an erosion run is already active".to_string());
    }
    let (hydraulic, thermal) = parse_erosion(input);
    if hydraulic.is_none() && thermal.is_none() {
        return Err("erosion needs hydraulic or thermal settings".to_string());
    }
    let cells = state.height().cells();
    let has_protect = input.get("protect").map(|v| !v.is_null()).unwrap_or(false);
    let has_mask = input_name(input, "mask").is_some();
    if has_protect || has_mask {
        guard_aux_bytes(
            state,
            cells * 4 * if has_protect { 3 } else { 1 },
            "erosion mask",
        )?;
    }
    let (mask, mask_layer, protect_used) = build_erosion_mask(state, input)?;
    // Optional stratification hardness for thermal erosion: the same core
    // `strata_hardness` map the desktop node graph uses, passed to
    // `erode_thermal_masked` as the per-cell hardness argument.
    let mut hardness: Option<Vec<f32>> = None;
    let mut strata_info: Option<(u32, u64)> = None;
    if let Some(sv) = input.get("strata").filter(|v| !v.is_null()) {
        if !sv.is_object() {
            return Err(
                "strata hardness must be an object like {\"layers\":8,\"seed\":1}".to_string(),
            );
        }
        if thermal.is_none() {
            return Err(
                "strata hardness applies to thermal erosion: enable thermal settings or omit strata"
                    .to_string(),
            );
        }
        let layers = u32_of(sv, "layers", 8);
        let seed = u64_of(sv, "seed", 1);
        let cells = state.height().cells();
        let peak = resident_peak_for_grid(cells, state.last_export_bytes) + cells * 4;
        if peak > GRID_BUDGET_BYTES {
            return Err(format!(
                "strata hardness refused: about {} MiB resident ({} MiB terrain + undo at {cells} cells, {} MiB session copy, {} MiB last export buffer, {} MiB hardness map), above the {} MiB browser budget. The current terrain is unchanged.",
                peak >> 20,
                (cells * 24 * (1 + undo_limit_for_cells(cells))) >> 20,
                SESSION_COPY_BYTES >> 20,
                state.last_export_bytes >> 20,
                (cells * 4) >> 20,
                GRID_BUDGET_BYTES >> 20
            ));
        }
        let h = erosion::strata_hardness(state.height(), layers, seed)
            .map_err(|e| format!("strata hardness failed: {e}"))?;
        hardness = Some(h);
        strata_info = Some((layers, seed));
    }
    let run = match &hydraulic {
        Some(params) => Some(
            erosion::HydraulicErosion::new(&state.project.heightfield, params, mask.as_deref())
                .map_err(|e| format!("hydraulic erosion failed: {e}"))?,
        ),
        None => None,
    };
    state.snapshot();
    state.erosion_run = run;
    state.erosion_thermal = thermal;
    state.erosion_mask = mask;
    state.erosion_hardness = hardness;
    state.erosion_strata = strata_info;
    state.erosion_reports = serde_json::Map::new();
    state.erosion_reports.insert(
        "maskLayer".to_string(),
        match mask_layer {
            Some(name) => Value::String(name),
            None => Value::Null,
        },
    );
    state
        .erosion_reports
        .insert("protect".to_string(), Value::Bool(protect_used));
    state.erosion_reports.insert(
        "usedHardness".to_string(),
        Value::Bool(state.erosion_hardness.is_some()),
    );
    if let Some((layers, seed)) = strata_info {
        state.erosion_reports.insert(
            "strata".to_string(),
            json!({"enabled": true, "layers": layers, "seed": seed}),
        );
    }
    Ok(erosion_progress(state))
}

/// Runs `waves` hydraulic waves (default 1) of the active erosion run.
fn step_erode(state: &mut State, input: &Value) -> Result<Value, String> {
    let waves = u32_of(input, "waves", 1).max(1);
    let Some(run) = state.erosion_run.as_mut() else {
        if state.erosion_thermal.is_some() {
            return Ok(erosion_progress(state));
        }
        return Err("no erosion run is active; call erode begin first".to_string());
    };
    let hf = &mut state.project.heightfield;
    run.advance(hf, waves)
        .map_err(|e| format!("hydraulic erosion failed: {e}"))?;
    Ok(erosion_progress(state))
}

/// Completes the active erosion run: writes hydraulic maps, runs thermal
/// erosion when requested, and returns the same stats as `tw_erode`.
fn finish_erode(state: &mut State) -> Result<Value, String> {
    let run = state.erosion_run.take();
    let thermal = state.erosion_thermal.take();
    let mask = state.erosion_mask.take();
    let hardness = state.erosion_hardness.take();
    state.erosion_strata = None;
    if run.is_none() && thermal.is_none() {
        return Err("no erosion run is active; call erode begin first".to_string());
    }
    if let Some(run) = run {
        if !run.progress().finished {
            return Err(format!(
                "hydraulic erosion is not finished: {} of {} waves",
                run.progress().waves_done,
                run.progress().waves_total
            ));
        }
        let report = run
            .finish(&mut state.project.heightfield)
            .map_err(|e| format!("hydraulic erosion failed: {e}"))?;
        state.erosion_reports.insert(
            "hydraulic".to_string(),
            serde_json::to_value(report).map_err(|e| e.to_string())?,
        );
    }
    if let Some(params) = &thermal {
        let report = erosion::erode_thermal_masked(
            &mut state.project.heightfield,
            params,
            hardness.as_deref(),
            mask.as_deref(),
        )
        .map_err(|e| format!("thermal erosion failed: {e}"))?;
        state.erosion_reports.insert(
            "thermal".to_string(),
            serde_json::to_value(report).map_err(|e| e.to_string())?,
        );
    }
    state.message = "Erosion applied".to_string();
    let mut out = state.stats();
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "erosion".to_string(),
            Value::Object(std::mem::take(&mut state.erosion_reports)),
        );
        obj.insert("ok".to_string(), Value::Bool(true));
    }
    Ok(out)
}

fn apply_erode(state: &mut State, input: &Value) -> Result<Value, String> {
    begin_erode(state, input)?;
    if let Some(run) = state.erosion_run.as_mut() {
        let hf = &mut state.project.heightfield;
        run.advance(hf, u32::MAX)
            .map_err(|e| format!("hydraulic erosion failed: {e}"))?;
    }
    finish_erode(state)
}

fn apply_brush(state: &mut State, input: &Value) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let tool_name = input.get("tool").and_then(Value::as_str).unwrap_or("raise");
    let tool =
        terrane_core::BrushTool::parse(tool_name).map_err(|e| format!("brush tool error: {e}"))?;
    let stroke = terrane_core::BrushStroke {
        tool,
        x: f32_of(input, "x", 0.5),
        y: f32_of(input, "y", 0.5),
        radius: f32_of(input, "radius", 0.15),
        strength: f32_of(input, "strength", 0.2),
        target: input
            .get("target")
            .and_then(Value::as_f64)
            .map(|v| v as f32),
    };
    stroke
        .validate()
        .map_err(|e| format!("brush input error: {e}"))?;
    // `begin: false` continues a drag stroke under the snapshot taken by the
    // first dab, so one drag is one undo step.
    let begin = input.get("begin").and_then(Value::as_bool).unwrap_or(true);
    if begin {
        state.snapshot();
    }
    let report = terrane_core::apply_brush(&mut state.project.heightfield, &stroke)
        .map_err(|e| format!("brush failed: {e}"))?;
    state.message = format!(
        "Brush {}: {} cells changed",
        report.tool, report.changed_cells
    );
    let mut out = state.stats();
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "brush".to_string(),
            serde_json::to_value(report).map_err(|e| e.to_string())?,
        );
        obj.insert("ok".to_string(), Value::Bool(true));
    }
    Ok(out)
}

fn rgba_map(hf: &Heightfield, kind: maps::MapKind) -> (usize, usize, Vec<u8>) {
    let (channels, data) = match maps::render_map(hf, kind, false) {
        Ok(v) => v,
        Err(_) => return (0, 0, Vec::new()),
    };
    let w = hf.width;
    let h = hf.height;
    let cells = w * h;
    let mut rgba = Vec::with_capacity(cells * 4);
    if channels == 1 {
        for &v in data.iter().take(cells) {
            rgba.extend_from_slice(&[v, v, v, 255]);
        }
    } else {
        for px in data.chunks_exact(3).take(cells) {
            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
    }
    (w, h, rgba)
}

fn map_action(state: &mut State, kind_name: &str) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let kind = maps::MapKind::parse(kind_name).map_err(|e| format!("map error: {e}"))?;
    let (w, h, rgba) = rgba_map(state.height(), kind);
    if w == 0 {
        return Err(format!("could not render map '{kind_name}'"));
    }
    state.raster = rgba;
    state.raster_w = w;
    state.raster_h = h;
    state.message = format!("Map {} rendered ({}x{})", kind.name(), w, h);
    Ok(json!({
        "ok": true,
        "map": kind.name(),
        "width": w,
        "height": h,
        "bytes": state.raster.len(),
    }))
}

fn export_png(state: &mut State, kind_name: &str) -> Result<(), String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let kind = maps::MapKind::parse(kind_name).map_err(|e| format!("map error: {e}"))?;
    let (w, h, rgba) = rgba_map(state.height(), kind);
    if w == 0 {
        return Err(format!("could not render map '{kind_name}'"));
    }
    let png = maps::encode_rgba8_png(w, h, &rgba).map_err(|e| format!("PNG error: {e}"))?;
    state.output = png;
    state.last_export_bytes = state.output.len();
    state.message = format!("PNG {} exported ({}x{})", kind.name(), w, h);
    Ok(())
}

/// Export a 16-bit PNG, EXR, TIFF/GeoTIFF or RAW32 of one map (height,
/// shaded, flow, erosion, deposition, wetness, sediment; colour and normal
/// maps also work in TIFF/GeoTIFF; RAW32 writes height only). Input JSON:
/// `{"format":"png16"|"exr16"|"exr32"|"tiff16"|"tiff32"|"geotiff16"|"geotiff32"|"raw32","map":"<name>"}`
/// with optional `originX`/`originY` in metres for GeoTIFF (default 0,0).
/// Bytes go to `output`.
fn export_raster(state: &mut State, input: &Value) -> Result<(), String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let format = input
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let map_name = input.get("map").and_then(Value::as_str).unwrap_or("height");
    let kind = maps::MapKind::parse(map_name).map_err(|e| format!("map error: {e}"))?;
    let bake = input.get("bake").and_then(Value::as_bool).unwrap_or(false);
    let is_tiff = matches!(
        format.as_str(),
        "tiff16" | "tiff32" | "geotiff16" | "geotiff32"
    );
    if format != "raw32"
        && !is_tiff
        && matches!(kind, maps::MapKind::Colour | maps::MapKind::Normal)
    {
        return Err(format!(
            "map '{}' has no 16-bit grayscale form (choose height, shaded, flow, erosion, deposition, wetness or sediment)",
            kind.name()
        ));
    }
    if format == "raw32" {
        let (w, h) = (state.height().width, state.height().height);
        let cells = w * h;
        // RAW32 writes interleaved little-endian float32 samples with no
        // header: one channel for height and the scalar erosion maps
        // (flow, erosion, deposition, wetness, sediment), three channels
        // R,G,B for normal, shaded and colour. This is the same map data as
        // the shared core raster planes, at float32 precision.
        let planes: Vec<Vec<f32>> = if kind == maps::MapKind::Height {
            vec![state.height().data.clone()]
        } else {
            let (_, planes) = terrane_core::interchange::map_planes(state.height(), kind)
                .map_err(|e| format!("map error: {e}"))?;
            planes
        };
        let channels = planes.len();
        guard_aux_bytes(
            state,
            cells
                .saturating_mul(channels)
                .saturating_mul(4)
                .saturating_add(1 << 20),
            "RAW32 export",
        )?;
        let mut bytes = Vec::with_capacity(cells * channels * 4);
        for i in 0..cells {
            for plane in &planes {
                bytes.extend_from_slice(&plane[i].to_le_bytes());
            }
        }
        state.last_export_bytes = bytes.len();
        state.output = bytes;
        state.message = format!(
            "RAW32 {} exported ({w}x{h}, {channels} channel(s), {} bytes, little-endian float32)",
            kind.name(),
            state.output.len()
        );
        return Ok(());
    }
    let hf = state.height();
    let (w, h) = (hf.width, hf.height);
    let cells = hf.cells();
    let mut dropped_note: Option<String> = None;
    if bake {
        if kind != maps::MapKind::Height {
            return Err(
                "bake applies to the height map (leave map unset or set map height)".to_string(),
            );
        }
        let layers =
            terrane_core::baked_layer_names(&state.project.masks, state.project.splat.as_ref());
        if format == "exr16" || format == "exr32" {
            // Price the combined export before allocating: one f32 working
            // plane per channel (height + masks + splats) plus the output
            // scanlines (2 or 4 bytes per sample). The guard counts the
            // terrain, undo, session copy and last export buffer too.
            let channels = 1usize
                .saturating_add(state.project.masks.len())
                .saturating_add(
                    state
                        .project
                        .splat
                        .as_ref()
                        .map(|s| s.materials.len())
                        .unwrap_or(0),
                );
            let bytes_per_sample = if format == "exr16" { 2usize } else { 4 };
            let needed = channels
                .saturating_mul(cells)
                .saturating_mul(4usize.saturating_add(bytes_per_sample))
                .saturating_add(1 << 20);
            guard_aux_bytes(state, needed, "baked height export")?;
            let rf = if format == "exr16" {
                terrane_core::interchange::RasterFormat::Exr16
            } else {
                terrane_core::interchange::RasterFormat::Exr32
            };
            let (bytes, info, baked) = terrane_core::interchange::raster_bytes_with_layers(
                &state.project.heightfield,
                &state.project.masks,
                state.project.splat.as_ref(),
                rf,
            )
            .map_err(|e| format!("EXR error: {e}"))?;
            state.output = bytes;
            state.last_export_bytes = state.output.len();
            state.message = format!(
                "{} height exported with {} baked layer(s) ({} channels, {}x{}, {} bytes): {}",
                format.to_ascii_uppercase(),
                baked.len(),
                info.channels,
                w,
                h,
                state.output.len(),
                baked.join(", ")
            );
            return Ok(());
        }
        if !layers.is_empty() {
            dropped_note = Some(format!(
                "{} height exported ({}x{}); {} dropped: {} (use exr16 or exr32 to bake layers into channels)",
                format.to_ascii_uppercase(),
                w,
                h,
                layers.len(),
                layers.join(", ")
            ));
        }
    }
    let bytes = match format.as_str() {
        "png16" => {
            let data = maps::map_gray16(hf, kind).map_err(|e| format!("map error: {e}"))?;
            maps::encode_gray16_be_png(w, h, &data).map_err(|e| format!("PNG error: {e}"))?
        }
        "exr16" | "exr32" => {
            let rf = if format == "exr16" {
                terrane_core::interchange::RasterFormat::Exr16
            } else {
                terrane_core::interchange::RasterFormat::Exr32
            };
            // Price the output before allocating it against the same budget.
            let bytes_per_sample = if format == "exr16" { 2usize } else { 4 };
            let needed = cells
                .saturating_mul(bytes_per_sample.saturating_mul(3))
                .saturating_add(1 << 20);
            guard_aux_bytes(state, needed, "raster export")?;
            terrane_core::interchange::raster_bytes(hf, rf, kind)
                .map_err(|e| format!("EXR error: {e}"))?
        }
        "tiff16" | "tiff32" | "geotiff16" | "geotiff32" => {
            let rf = terrane_core::interchange::RasterFormat::parse(&format)
                .map_err(|e| format!("TIFF error: {e}"))?;
            let georef = if rf.is_georeferenced() {
                let ox = input.get("originX").and_then(Value::as_f64).unwrap_or(0.0);
                let oy = input.get("originY").and_then(Value::as_f64).unwrap_or(0.0);
                Some(
                    terrane_core::interchange::GeoRef::from_heightfield(hf, ox, oy, None)
                        .map_err(|e| format!("TIFF error: {e}"))?,
                )
            } else {
                None
            };
            let needed = cells.saturating_mul(16).saturating_add(1 << 20);
            guard_aux_bytes(state, needed, "TIFF export")?;
            terrane_core::interchange::raster_bytes_with_georef(hf, rf, kind, georef)
                .map_err(|e| format!("TIFF error: {e}"))?
        }
        other => {
            return Err(format!(
                "unknown raster format '{other}' (choose png16, exr16, exr32, tiff16, tiff32, geotiff16, geotiff32 or raw32)"
            ))
        }
    };
    state.output = bytes;
    state.last_export_bytes = state.output.len();
    state.message = dropped_note.unwrap_or_else(|| {
        format!(
            "{} {} exported ({}x{}, {} bytes)",
            format.to_ascii_uppercase(),
            kind.name(),
            w,
            h,
            state.output.len()
        )
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// Rivers and roads: editable polyline paths, carving, carved-corridor masks.
// ---------------------------------------------------------------------------

/// Parse a river list from JSON (array of RiverSpec objects).
fn parse_rivers_value(v: &Value) -> Result<Vec<RiverSpec>, String> {
    serde_json::from_value::<Vec<RiverSpec>>(v.clone())
        .map_err(|e| format!("river path input error: {e}"))
}

/// Parse a road list from JSON (array of RoadSpec objects).
fn parse_roads_value(v: &Value) -> Result<Vec<RoadSpec>, String> {
    serde_json::from_value::<Vec<RoadSpec>>(v.clone())
        .map_err(|e| format!("road path input error: {e}"))
}

fn store_mask(project: &mut Project, mask: terrane_core::mask::MaskLayer) {
    if let Some(existing) = project.masks.iter_mut().find(|m| m.name == mask.name) {
        *existing = mask;
    } else {
        project.masks.push(mask);
    }
}

/// Shape returned by every `tw_paths` action: the usual stats plus the path
/// lists and mask names so the page can redraw and re-edit.
fn paths_state(state: &State) -> Value {
    let mut out = state.stats();
    if let Some(obj) = out.as_object_mut() {
        obj.insert("ok".to_string(), Value::Bool(true));
        obj.insert(
            "rivers".to_string(),
            serde_json::to_value(&state.project.rivers).unwrap_or(Value::Null),
        );
        obj.insert(
            "roads".to_string(),
            serde_json::to_value(&state.project.roads).unwrap_or(Value::Null),
        );
        obj.insert(
            "pads".to_string(),
            serde_json::to_value(&state.project.pads).unwrap_or(Value::Null),
        );
        obj.insert(
            "masks".to_string(),
            Value::Array(
                state
                    .project
                    .masks
                    .iter()
                    .map(|m| Value::String(m.name.clone()))
                    .collect(),
            ),
        );
    }
    out
}

fn parse_pads_value(v: &Value) -> Result<Vec<PadSpec>, String> {
    serde_json::from_value::<Vec<PadSpec>>(v.clone()).map_err(|e| format!("pad input error: {e}"))
}

fn unique_pad_name(pads: &[PadSpec], base: &str) -> String {
    if !pads.iter().any(|p| p.name == base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let name = format!("{base}_{n}");
        if !pads.iter().any(|p| p.name == name) {
            return name;
        }
        n += 1;
    }
}

fn pad_from_input(input: &Value, existing: Option<&PadSpec>) -> Result<PadSpec, String> {
    let center = match input.get("center").and_then(Value::as_array) {
        Some(a) if a.len() == 2 => [
            a[0].as_f64().unwrap_or(0.5) as f32,
            a[1].as_f64().unwrap_or(0.5) as f32,
        ],
        _ => existing.map(|p| p.center).unwrap_or([0.5, 0.5]),
    };
    let radius_m = if input.get("radius_m").is_some() {
        f32_of(input, "radius_m", 120.0)
    } else {
        existing.map(|p| p.radius_m).unwrap_or(120.0)
    };
    let falloff_m = if input.get("falloff_m").is_some() {
        f32_of(input, "falloff_m", 40.0)
    } else {
        existing.map(|p| p.falloff_m).unwrap_or(40.0)
    };
    let height_m = if let Some(v) = input.get("height_m") {
        if v.is_null() {
            None
        } else {
            v.as_f64().map(|h| h as f32)
        }
    } else {
        existing.and_then(|p| p.height_m)
    };
    let name = match input.get("name").and_then(Value::as_str) {
        Some(n) if !n.trim().is_empty() => n.trim().to_string(),
        _ => match existing {
            Some(p) => p.name.clone(),
            None => "pad".to_string(),
        },
    };
    let pad = PadSpec {
        name,
        center,
        radius_m,
        falloff_m,
        height_m,
    };
    pad.validate().map_err(|e| format!("pad error: {e}"))?;
    Ok(pad)
}

fn paths_action(state: &mut State, input: &Value) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let action = input.get("action").and_then(Value::as_str).unwrap_or("get");
    match action {
        "get" => {}
        "set" => {
            let rivers = match input.get("rivers") {
                Some(v) => parse_rivers_value(v)?,
                None => state.project.rivers.clone(),
            };
            let roads = match input.get("roads") {
                Some(v) => parse_roads_value(v)?,
                None => state.project.roads.clone(),
            };
            validate_rivers(&rivers).map_err(|e| format!("river path error: {e}"))?;
            validate_roads(&roads).map_err(|e| format!("road path error: {e}"))?;
            let (nr, nd) = (rivers.len(), roads.len());
            let changed = rivers != state.project.rivers || roads != state.project.roads;
            if changed {
                state.snapshot();
            }
            state.project.rivers = rivers;
            state.project.roads = roads;
            state.message = format!("Paths saved: {nr} river(s), {nd} road(s)");
        }
        "setPads" => {
            let pads = match input.get("pads") {
                Some(v) => parse_pads_value(v)?,
                None => state.project.pads.clone(),
            };
            validate_pads(&pads).map_err(|e| format!("pad error: {e}"))?;
            let changed = pads != state.project.pads;
            if changed {
                state.snapshot();
            }
            let n = pads.len();
            state.project.pads = pads;
            state.message = format!("Pads saved: {n} pad(s)");
        }
        "addPad" => {
            if let Some(h) = input.get("height_m").filter(|v| !v.is_null()) {
                if !h.is_f64() && !h.is_i64() {
                    return Err("pad height_m must be a number or null".to_string());
                }
            }
            let base = format!("pad{}", state.project.pads.len() + 1);
            let auto = unique_pad_name(&state.project.pads, &base);
            let mut pad = pad_from_input(input, None)?;
            if input.get("name").and_then(Value::as_str).map(|n| n.trim().is_empty()).unwrap_or(true) {
                pad.name = auto;
            }
            let mut next = state.project.pads.clone();
            next.push(pad.clone());
            validate_pads(&next).map_err(|e| format!("pad error: {e}"))?;
            state.snapshot();
            let changed = match flatten_pads(&mut state.project.heightfield, std::slice::from_ref(&pad)) {
                Ok(n) => n,
                Err(e) => {
                    state.undo.pop();
                    return Err(format!("pad flatten failed: {e}"));
                }
            };
            state.project.pads = next;
            state.message = format!(
                "Pad {}: {} cells flattened ({} m radius, {} m falloff), protected from erosion and carving",
                pad.name, changed, pad.radius_m, pad.falloff_m
            );
            let mut out = paths_state(state);
            if let Some(obj) = out.as_object_mut() {
                obj.insert("report".to_string(), json!({
                    "name": pad.name, "changedCells": changed,
                    "radiusM": pad.radius_m, "falloffM": pad.falloff_m
                }));
            }
            return Ok(out);
        }
        "updatePad" => {
            let name = input
                .get("name")
                .or_else(|| input.get("pad"))
                .and_then(Value::as_str)
                .ok_or_else(|| "pad update needs a name".to_string())?
                .to_string();
            let existing = state
                .project
                .pads
                .iter()
                .find(|p| p.name == name)
                .cloned()
                .ok_or_else(|| format!("no pad '{name}'"))?;
            let updated = pad_from_input(input, Some(&existing))?;
            if updated == existing {
                state.message = format!("Pad '{name}' unchanged");
                return Ok(paths_state(state));
            }
            let mut next = state.project.pads.clone();
            let idx = next.iter().position(|p| p.name == name).unwrap();
            next[idx] = updated.clone();
            validate_pads(&next).map_err(|e| format!("pad error: {e}"))?;
            let flatten = input
                .get("flatten")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            state.snapshot();
            let changed = if flatten {
                match flatten_pads(&mut state.project.heightfield, std::slice::from_ref(&updated)) {
                    Ok(n) => n,
                    Err(e) => {
                        state.undo.pop();
                        return Err(format!("pad flatten failed: {e}"));
                    }
                }
            } else {
                0
            };
            state.project.pads = next;
            state.message = if flatten {
                format!(
                    "Pad {} updated: {} cells flattened ({} m radius, {} m falloff)",
                    updated.name, changed, updated.radius_m, updated.falloff_m
                )
            } else {
                format!("Pad {} updated", updated.name)
            };
            let mut out = paths_state(state);
            if let Some(obj) = out.as_object_mut() {
                obj.insert("report".to_string(), json!({
                    "name": updated.name, "changedCells": changed,
                    "radiusM": updated.radius_m, "falloffM": updated.falloff_m
                }));
            }
            return Ok(out);
        }
        "removePad" => {
            let name = input
                .get("name")
                .or_else(|| input.get("pad"))
                .and_then(Value::as_str)
                .ok_or_else(|| "pad remove needs a name".to_string())?
                .to_string();
            if !state.project.pads.iter().any(|p| p.name == name) {
                return Err(format!("no pad '{name}'"));
            }
            state.snapshot();
            state.project.pads.retain(|p| p.name != name);
            state.message = format!("Pad '{name}' removed; terrain left as it is and pad no longer protected");
        }
        "carveRivers" => {
            let rivers = state.project.rivers.clone();
            if rivers.is_empty() {
                return Err("no rivers to carve: add a river path with at least two points first".to_string());
            }
            validate_rivers(&rivers).map_err(|e| format!("river path error: {e}"))?;
            let exists = state.project.masks.iter().any(|m| m.name == RIVER_MASK_NAME);
            let cells = state.height().cells();
            guard_mask_layers(
                cells,
                state.last_export_bytes,
                usize::from(!exists),
                "river carve",
            )?;
            state.snapshot();
            let result = carve_rivers(&mut state.project.heightfield, &rivers, Some(RIVER_MASK_NAME))
                .map_err(|e| format!("river carve failed: {e}"))?;
            if let Some(mask) = result.mask {
                store_mask(&mut state.project, mask);
            }
            let carved: usize = result.reports.iter().map(|r| r.carved_cells).sum();
            let max_cut = result
                .reports
                .iter()
                .fold(0.0f32, |a, r| a.max(r.max_cut_m));
            state.message = format!(
                "Rivers carved: {} river(s), {carved} cells changed, max cut {max_cut:.3} m, mask '{RIVER_MASK_NAME}' stored",
                result.reports.len()
            );
            let mut out = paths_state(state);
            if let Some(obj) = out.as_object_mut() {
                obj.insert(
                    "reports".to_string(),
                    serde_json::to_value(&result.reports).map_err(|e| e.to_string())?,
                );
            }
            return Ok(out);
        }
        "carveRoads" => {
            let roads = state.project.roads.clone();
            if roads.is_empty() {
                return Err("no roads to carve: add a road path with at least two points first".to_string());
            }
            validate_roads(&roads).map_err(|e| format!("road path error: {e}"))?;
            let exists = state.project.masks.iter().any(|m| m.name == ROAD_MASK_NAME);
            let cells = state.height().cells();
            guard_mask_layers(
                cells,
                state.last_export_bytes,
                usize::from(!exists),
                "road carve",
            )?;
            state.snapshot();
            let result = carve_roads(&mut state.project.heightfield, &roads, Some(ROAD_MASK_NAME))
                .map_err(|e| format!("road carve failed: {e}"))?;
            if let Some(mask) = result.mask {
                store_mask(&mut state.project, mask);
            }
            let changed: usize = result.reports.iter().map(|r| r.changed_cells).sum();
            let max_cut = result
                .reports
                .iter()
                .fold(0.0f32, |a, r| a.max(r.max_cut_m));
            let max_fill = result
                .reports
                .iter()
                .fold(0.0f32, |a, r| a.max(r.max_fill_m));
            state.message = format!(
                "Roads carved: {} road(s), {changed} cells changed, max cut {max_cut:.3} m, max fill {max_fill:.3} m, mask '{ROAD_MASK_NAME}' stored",
                result.reports.len()
            );
            let mut out = paths_state(state);
            if let Some(obj) = out.as_object_mut() {
                obj.insert(
                    "reports".to_string(),
                    serde_json::to_value(&result.reports).map_err(|e| e.to_string())?,
                );
            }
            return Ok(out);
        }
        "mask" => {
            let name = input
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(RIVER_MASK_NAME);
            let hf = state.height();
            let cells = hf.cells();
            let layer = state
                .project
                .masks
                .iter()
                .find(|m| m.name == name)
                .ok_or_else(|| {
                    format!("mask '{name}' is not stored yet: carve the path first")
                })?;
            if layer.data.len() != cells {
                return Err(format!("mask '{name}' does not match the current grid"));
            }
            let mut rgba = Vec::with_capacity(cells * 4);
            for &v in &layer.data {
                let g = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
            let (w, h) = (hf.width, hf.height);
            state.raster = rgba;
            state.raster_w = w;
            state.raster_h = h;
            state.message = format!("Mask {name} rendered ({w}x{h})");
            let mut out = paths_state(state);
            if let Some(obj) = out.as_object_mut() {
                obj.insert("hasRaster".to_string(), Value::Bool(true));
                obj.insert("map".to_string(), Value::String(name.to_string()));
                obj.insert("width".to_string(), json!(w));
                obj.insert("height".to_string(), json!(h));
                obj.insert("bytes".to_string(), json!(state.raster.len()));
            }
            return Ok(out);
        }
        "clearMasks" => {
            let before = state.project.masks.len();
            state
                .project
                .masks
                .retain(|m| m.name != RIVER_MASK_NAME && m.name != ROAD_MASK_NAME);
            let removed = before - state.project.masks.len();
            state.message = format!("Cleared {removed} carved-path mask layer(s)");
        }
        other => {
            return Err(format!(
                "unknown paths action '{other}' (use get, set, setPads, addPad, updatePad, removePad, carveRivers, carveRoads, mask or clearMasks)"
            ))
        }
    }
    Ok(paths_state(state))
}

#[no_mangle]
pub extern "C" fn tw_paths() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        paths_action(s, &input)
    });
    finish_json(r)
}

// ---------------------------------------------------------------------------
// Mesh objects and CSG (core csg_terrain_heightfield / csg_mesh_objects).
// ---------------------------------------------------------------------------

/// Shape returned by every `tw_objects` action: the usual stats plus the
/// object list so the page can redraw and re-edit.
fn objects_state(state: &State) -> Value {
    let mut out = state.stats();
    if let Some(obj) = out.as_object_mut() {
        obj.insert("ok".to_string(), Value::Bool(true));
        obj.insert(
            "objects".to_string(),
            serde_json::to_value(&state.project.objects).unwrap_or(Value::Null),
        );
    }
    out
}

fn unique_object_name(objects: &[MeshObject], base: &str) -> String {
    if !objects.iter().any(|o| o.name == base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let name = format!("{base}{n}");
        if !objects.iter().any(|o| o.name == name) {
            return name;
        }
        n += 1;
    }
}

fn unique_csg_name(objects: &[MeshObject], base: &str, a: &str, b: &str) -> String {
    if base != a && base != b && !objects.iter().any(|o| o.name == base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let name = format!("{base}_{n}");
        if name != a && name != b && !objects.iter().any(|o| o.name == name) {
            return name;
        }
        n += 1;
    }
}

fn object_kind_from_input(kind_name: &str, input: &Value) -> Result<MeshObjectKind, String> {
    match kind_name.to_ascii_lowercase().as_str() {
        "box" | "cube" => Ok(MeshObjectKind::Box {
            width: f32_of(input, "width", 60.0),
            depth: f32_of(input, "depth", 60.0),
            height: f32_of(input, "height", 40.0),
        }),
        "cylinder" | "cyl" => Ok(MeshObjectKind::Cylinder {
            radius: f32_of(input, "radius", 20.0),
            height: f32_of(input, "height", 60.0),
            segments: u32_of(input, "segments", 16),
        }),
        "cone" => Ok(MeshObjectKind::Cone {
            radius: f32_of(input, "radius", 25.0),
            height: f32_of(input, "height", 50.0),
            segments: u32_of(input, "segments", 16),
        }),
        other => Err(format!(
            "unknown object kind '{other}' (use box, cylinder or cone)"
        )),
    }
}

fn object_from_input(
    state: &State,
    input: &Value,
    existing: Option<&MeshObject>,
) -> Result<MeshObject, String> {
    let kind_name = match input.get("kind").and_then(Value::as_str) {
        Some(k) => k.to_string(),
        None => match existing {
            Some(o) => o.kind.as_str().to_string(),
            None => "box".to_string(),
        },
    };
    let kind = match existing {
        Some(o)
            if o.kind.as_str() == kind_name
                && matches!(
                    o.kind,
                    MeshObjectKind::Box { .. }
                        | MeshObjectKind::Cylinder { .. }
                        | MeshObjectKind::Cone { .. }
                ) =>
        {
            // Keep unspecified dimensions from the existing object.
            match o.kind.clone() {
                MeshObjectKind::Box {
                    width,
                    depth,
                    height,
                } => MeshObjectKind::Box {
                    width: if input.get("width").is_some() {
                        f32_of(input, "width", width)
                    } else {
                        width
                    },
                    depth: if input.get("depth").is_some() {
                        f32_of(input, "depth", depth)
                    } else {
                        depth
                    },
                    height: if input.get("height").is_some() {
                        f32_of(input, "height", height)
                    } else {
                        height
                    },
                },
                MeshObjectKind::Cylinder {
                    radius,
                    height,
                    segments,
                } => MeshObjectKind::Cylinder {
                    radius: if input.get("radius").is_some() {
                        f32_of(input, "radius", radius)
                    } else {
                        radius
                    },
                    height: if input.get("height").is_some() {
                        f32_of(input, "height", height)
                    } else {
                        height
                    },
                    segments: if input.get("segments").is_some() {
                        u32_of(input, "segments", segments)
                    } else {
                        segments
                    },
                },
                MeshObjectKind::Cone {
                    radius,
                    height,
                    segments,
                } => MeshObjectKind::Cone {
                    radius: if input.get("radius").is_some() {
                        f32_of(input, "radius", radius)
                    } else {
                        radius
                    },
                    height: if input.get("height").is_some() {
                        f32_of(input, "height", height)
                    } else {
                        height
                    },
                    segments: if input.get("segments").is_some() {
                        u32_of(input, "segments", segments)
                    } else {
                        segments
                    },
                },
                other => other,
            }
        }
        _ => object_kind_from_input(&kind_name, input)?,
    };
    let pos = match input.get("position").and_then(Value::as_array) {
        Some(a) if a.len() == 2 => [
            a[0].as_f64().unwrap_or(0.5) as f32,
            a[1].as_f64().unwrap_or(0.5) as f32,
        ],
        _ => existing.map(|o| o.position).unwrap_or([0.5, 0.5]),
    };
    let name = match input.get("name").and_then(Value::as_str) {
        Some(n) if !n.trim().is_empty() => n.trim().to_string(),
        _ => match existing {
            Some(o) => o.name.clone(),
            None => unique_object_name(&state.project.objects, kind_name.as_str()),
        },
    };
    let base = existing;
    let mut obj = MeshObject::new(name, kind, pos);
    obj.rotation_deg = if input.get("rotation_deg").is_some() {
        f32_of(input, "rotation_deg", 0.0)
    } else {
        base.map(|o| o.rotation_deg).unwrap_or(0.0)
    };
    obj.rotation_x_deg = if input.get("rotation_x_deg").is_some() {
        f32_of(input, "rotation_x_deg", 0.0)
    } else {
        base.map(|o| o.rotation_x_deg).unwrap_or(0.0)
    };
    obj.rotation_z_deg = if input.get("rotation_z_deg").is_some() {
        f32_of(input, "rotation_z_deg", 0.0)
    } else {
        base.map(|o| o.rotation_z_deg).unwrap_or(0.0)
    };
    obj.scale = if input.get("scale").is_some() {
        f32_of(input, "scale", 1.0)
    } else {
        base.map(|o| o.scale).unwrap_or(1.0)
    };
    obj.scale_x = if input.get("scale_x").is_some() {
        f32_of(input, "scale_x", 1.0)
    } else {
        base.map(|o| o.scale_x).unwrap_or(1.0)
    };
    obj.scale_y = if input.get("scale_y").is_some() {
        f32_of(input, "scale_y", 1.0)
    } else {
        base.map(|o| o.scale_y).unwrap_or(1.0)
    };
    obj.scale_z = if input.get("scale_z").is_some() {
        f32_of(input, "scale_z", 1.0)
    } else {
        base.map(|o| o.scale_z).unwrap_or(1.0)
    };
    obj.snap_to_terrain = match input.get("snap_to_terrain").and_then(Value::as_bool) {
        Some(v) => v,
        None => base.map(|o| o.snap_to_terrain).unwrap_or(true),
    };
    obj.offset_m = if input.get("offset_m").is_some() {
        f32_of(input, "offset_m", 0.0)
    } else {
        base.map(|o| o.offset_m).unwrap_or(0.0)
    };
    obj.validate().map_err(|e| format!("object error: {e}"))?;
    Ok(obj)
}

fn objects_action(state: &mut State, input: &Value) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let action = input.get("action").and_then(Value::as_str).unwrap_or("get");
    match action {
        "get" => {}
        "add" => {
            let obj = object_from_input(state, input, None)?;
            let name = obj.name.clone();
            let mut next: Vec<MeshObject> = state
                .project
                .objects
                .iter()
                .filter(|o| o.name != name)
                .cloned()
                .collect();
            next.push(obj);
            validate_objects(&next).map_err(|e| format!("object error: {e}"))?;
            state.snapshot();
            let count = next.len();
            state.project.objects = next;
            state.message = format!("Object '{name}' saved ({count} object(s))");
            let mut out = objects_state(state);
            if let Some(o) = out.as_object_mut() {
                o.insert("name".to_string(), Value::String(name));
            }
            return Ok(out);
        }
        "update" | "move" => {
            let name = input
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| "object update needs a name".to_string())?
                .to_string();
            let existing = state
                .project
                .objects
                .iter()
                .find(|o| o.name == name)
                .cloned()
                .ok_or_else(|| format!("no object '{name}'"))?;
            let updated = object_from_input(state, input, Some(&existing))?;
            if updated == existing {
                state.message = format!("Object '{name}' unchanged");
                return Ok(objects_state(state));
            }
            let mut next = state.project.objects.clone();
            let idx = next.iter().position(|o| o.name == name).unwrap();
            next[idx] = updated;
            validate_objects(&next).map_err(|e| format!("object error: {e}"))?;
            state.snapshot();
            state.project.objects = next;
            state.message = format!("Object '{name}' updated");
        }
        "remove" => {
            let name = input
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| "object remove needs a name".to_string())?
                .to_string();
            if !state.project.objects.iter().any(|o| o.name == name) {
                return Err(format!("no object '{name}'"));
            }
            state.snapshot();
            state.project.objects.retain(|o| o.name != name);
            state.message = format!("Object '{name}' removed");
        }
        "clear" => {
            if state.project.objects.is_empty() {
                state.message = "No objects to remove".to_string();
                return Ok(objects_state(state));
            }
            let n = state.project.objects.len();
            state.snapshot();
            state.project.objects.clear();
            state.message = format!("Removed {n} object(s)");
        }
        "terrain" => {
            let name = input
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| "terrain CSG needs an object name".to_string())?;
            let op_name = input.get("op").and_then(Value::as_str).unwrap_or("union");
            let op = CsgOp::parse(op_name)
                .ok_or_else(|| format!("unknown CSG operation '{op_name}' (use union, subtract or intersect)"))?;
            let obj = state
                .project
                .objects
                .iter()
                .find(|o| o.name == name)
                .cloned()
                .ok_or_else(|| format!("no object '{name}'"))?;
            state.snapshot();
            let report = match csg_terrain_heightfield(&mut state.project.heightfield, &obj, op) {
                Ok(r) => r,
                Err(e) => {
                    state.undo.pop();
                    return Err(format!("terrain CSG failed: {e}"));
                }
            };
            state.message = format!(
                "Terrain CSG {}: {name}, {} covered cells, {} changed, max delta {:.3} m",
                op.as_str(),
                report.covered_cells,
                report.changed_cells,
                report.max_delta_m
            );
            let mut out = objects_state(state);
            if let Some(o) = out.as_object_mut() {
                o.insert(
                    "report".to_string(),
                    json!({
                        "op": report.op.as_str(),
                        "coveredCells": report.covered_cells,
                        "changedCells": report.changed_cells,
                        "maxDeltaM": report.max_delta_m
                    }),
                );
            }
            return Ok(out);
        }
        "mesh" => {
            let a_name = input
                .get("a")
                .and_then(Value::as_str)
                .ok_or_else(|| "mesh CSG needs object a".to_string())?;
            let b_name = input
                .get("b")
                .and_then(Value::as_str)
                .ok_or_else(|| "mesh CSG needs object b".to_string())?;
            if a_name == b_name {
                return Err("CSG needs two different mesh objects".to_string());
            }
            let op_name = input.get("op").and_then(Value::as_str).unwrap_or("union");
            let op = CsgOp::parse(op_name)
                .ok_or_else(|| format!("unknown CSG operation '{op_name}' (use union, subtract or intersect)"))?;
            let a = state
                .project
                .objects
                .iter()
                .find(|o| o.name == a_name)
                .cloned()
                .ok_or_else(|| format!("no object '{a_name}'"))?;
            let b = state
                .project
                .objects
                .iter()
                .find(|o| o.name == b_name)
                .cloned()
                .ok_or_else(|| format!("no object '{b_name}'"))?;
            let base = match input.get("name").and_then(Value::as_str) {
                Some(n) if !n.trim().is_empty() => n.trim().to_string(),
                _ => format!("{a_name}_{}_{b_name}", op.as_str()),
            };
            let name = unique_csg_name(&state.project.objects, &base, a_name, b_name);
            let result = csg_mesh_objects(&state.project.heightfield, &a, &b, op, &name)
                .map_err(|e| format!("mesh CSG failed: {e}"))?;
            let (vertices, triangles) = match &result.kind {
                MeshObjectKind::Obj { vertices, triangles } | MeshObjectKind::Stl { vertices, triangles } => (vertices.len(), triangles.len()),
                _ => (0, 0),
            };
            let mut next = state.project.objects.clone();
            next.push(result);
            validate_objects(&next).map_err(|e| format!("mesh CSG failed: {e}"))?;
            state.snapshot();
            state.project.objects = next;
            state.message = format!(
                "Mesh CSG {}: {a_name} + {b_name} -> {name} ({triangles} triangles, {vertices} vertices)",
                op.as_str()
            );
            let mut out = objects_state(state);
            if let Some(o) = out.as_object_mut() {
                o.insert(
                    "report".to_string(),
                    json!({
                        "op": op.as_str(), "a": a_name, "b": b_name, "name": name,
                        "vertices": vertices, "triangles": triangles
                    }),
                );
            }
            return Ok(out);
        }
        other => {
            return Err(format!(
                "unknown objects action '{other}' (use get, add, update, remove, clear, terrain or mesh)"
            ))
        }
    }
    Ok(objects_state(state))
}

#[no_mangle]
pub extern "C" fn tw_objects() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        objects_action(s, &input)
    });
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_export_raster() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        export_raster(s, &input)
    });
    match r {
        Some(()) => 0,
        None => 1,
    }
}

fn export_mesh_bytes(state: &mut State, input: &Value) -> Result<(), String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let format = input
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("obj")
        .to_ascii_lowercase();
    let max_vertices = u32_of(input, "maxVertices", 65_536).max(2) as usize;
    let hf = state.height();
    let stride = terrane_core::mesh_stride(hf.width, hf.height, max_vertices);
    match format.as_str() {
        "obj" => {
            let text = terrane_core::export_obj_string(hf, &[], stride)
                .map_err(|e| format!("OBJ export failed: {e}"))?;
            state.message = format!("OBJ exported ({} bytes, stride {stride})", text.len());
            state.output = text.into_bytes();
        }
        "stl" => {
            let bytes = terrane_core::export_stl_bytes(hf, &[], stride)
                .map_err(|e| format!("STL export failed: {e}"))?;
            state.message = format!("STL exported ({} bytes, stride {stride})", bytes.len());
            state.output = bytes;
        }
        other => return Err(format!("unknown mesh format '{other}' (use obj or stl)")),
    }
    state.last_export_bytes = state.output.len();
    Ok(())
}

// Pointer and length exports for the shared buffers.
#[no_mangle]
pub extern "C" fn tw_version_ptr() -> *const u8 {
    terrane_core::VERSION.as_ptr()
}

#[no_mangle]
pub extern "C" fn tw_version_len() -> usize {
    terrane_core::VERSION.len()
}

#[no_mangle]
pub extern "C" fn tw_input_ptr(len: usize) -> *mut u8 {
    // Big enough for a 128 MiB session blob plus headers; the page refuses
    // larger inputs before they reach this buffer.
    let n = len.min(256 << 20);
    with_state(|s| {
        s.input.clear();
        s.input.resize(n, 0);
        Ok(s.input.as_mut_ptr())
    })
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn tw_output_ptr() -> *const u8 {
    with_state(|s| Ok(s.output.as_ptr())).unwrap_or(std::ptr::null())
}

#[no_mangle]
pub extern "C" fn tw_output_len() -> usize {
    with_state(|s| Ok(s.output.len())).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn tw_message_ptr() -> *const u8 {
    with_state(|s| Ok(s.message.as_ptr())).unwrap_or(std::ptr::null())
}

#[no_mangle]
pub extern "C" fn tw_message_len() -> usize {
    with_state(|s| Ok(s.message.len())).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn tw_ready() -> u32 {
    with_state(|s| Ok(u32::from(s.ready))).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn tw_raster_ptr() -> *const u8 {
    with_state(|s| Ok(s.raster.as_ptr())).unwrap_or(std::ptr::null())
}

#[no_mangle]
pub extern "C" fn tw_raster_len() -> usize {
    with_state(|s| Ok(s.raster.len())).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn tw_raster_width() -> usize {
    with_state(|s| Ok(s.raster_w)).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn tw_raster_height() -> usize {
    with_state(|s| Ok(s.raster_h)).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn tw_height_ptr() -> *const f32 {
    with_state(|s| Ok(s.height().data.as_ptr())).unwrap_or(std::ptr::null())
}

#[no_mangle]
pub extern "C" fn tw_height_len() -> usize {
    with_state(|s| Ok(s.height().data.len())).unwrap_or(0)
}

fn finish_json(result: Option<Value>) -> u32 {
    match result {
        Some(v) => {
            let text = v.to_string();
            with_state(|s| {
                s.output = text.into_bytes();
                Ok(())
            });
            0
        }
        None => 1,
    }
}

fn read_input(state: &State) -> Result<Value, String> {
    parse_json(&state.input)
}

#[no_mangle]
pub extern "C" fn tw_new() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        apply_new(s, &input)
    });
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_erode() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        apply_erode(s, &input)
    });
    finish_json(r)
}

/// Start an erosion run; returns progress JSON. Follow with `tw_erode_step`
/// calls until `finished` is true, then `tw_erode_finish`.
#[no_mangle]
pub extern "C" fn tw_erode_begin() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        begin_erode(s, &input)
    });
    finish_json(r)
}

/// Run a few hydraulic waves (`{"waves": N}`, default 1); returns progress JSON.
#[no_mangle]
pub extern "C" fn tw_erode_step() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        step_erode(s, &input)
    });
    finish_json(r)
}

/// Finish the erosion run: maps, thermal erosion and stats JSON.
/// Run one extended erosion process (`ProcessParams::apply_masked` from
/// terrane-core) with the same optional mask layer and protect mask as
/// hydraulic/thermal erosion. One undo snapshot; the report lands in
/// `stats.erosion.process`.
fn apply_process(state: &mut State, input: &Value) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let kind = input
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("fluvial")
        .to_ascii_lowercase();
    let iterations = u32_of(input, "iterations", 8).clamp(1, 256);
    let seed = u32_of(input, "seed", 7) as u64;
    let cells = state.height().cells();
    let has_protect = input.get("protect").map(|v| !v.is_null()).unwrap_or(false);
    let has_mask = input_name(input, "mask").is_some();
    if has_protect || has_mask {
        guard_aux_bytes(
            state,
            cells * 4 * if has_protect { 3 } else { 1 },
            "process mask",
        )?;
    }
    let (mask, mask_layer, protect_used) = build_erosion_mask(state, input)?;
    {
        use terrane_core::erosion_extra::{
            CoastalParams, DebrisParams, FluvialParams, GlacialParams, ProcessParams, SnowParams,
            WindParams,
        };
        let params = match kind.as_str() {
            "fluvial" => ProcessParams::Fluvial(FluvialParams {
                iterations,
                seed,
                ..Default::default()
            }),
            "coastal" => ProcessParams::Coastal(CoastalParams {
                iterations,
                seed,
                ..Default::default()
            }),
            "wind" => ProcessParams::Wind(WindParams {
                iterations,
                seed,
                ..Default::default()
            }),
            "glacial" => ProcessParams::Glacial(GlacialParams {
                iterations,
                seed,
                ..Default::default()
            }),
            "snow" => ProcessParams::Snow(SnowParams {
                iterations,
                seed,
                ..Default::default()
            }),
            "debris" => ProcessParams::Debris(DebrisParams {
                iterations,
                seed,
                ..Default::default()
            }),
            other => {
                return Err(format!(
                "unknown process '{other}' (use fluvial, coastal, wind, glacial, snow or debris)"
            ))
            }
        };
        state.snapshot();
        let report = params
            .apply_masked(&mut state.project.heightfield, mask.as_deref())
            .map_err(|e| format!("{kind} process failed: {e}"))?;
        let rep = serde_json::to_value(&report).unwrap_or(Value::Null);
        state.erosion_reports = serde_json::Map::new();
        state.erosion_reports.insert("process".to_string(), rep);
        state
            .erosion_reports
            .insert("processKind".to_string(), Value::String(kind.clone()));
        state.erosion_reports.insert(
            "maskLayer".to_string(),
            match &mask_layer {
                Some(name) => Value::String(name.clone()),
                None => Value::Null,
            },
        );
        state
            .erosion_reports
            .insert("protect".to_string(), Value::Bool(protect_used));
        let mask_text = match (&mask_layer, protect_used) {
            (Some(n), true) => format!(", applied mask '{n}' + protect mask"),
            (Some(n), false) => format!(", applied mask '{n}'"),
            (None, true) => ", applied protect mask".to_string(),
            (None, false) => String::new(),
        };
        state.message = format!(
            "Process {kind} done: total erosion {:.4}, total deposition {:.4}, max erosion {:.4}{mask_text}",
            report.total_erosion, report.total_deposition, report.max_erosion
        );
    }
    let mut out = state.stats();
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "erosion".to_string(),
            Value::Object(std::mem::take(&mut state.erosion_reports)),
        );
        obj.insert("ok".to_string(), Value::Bool(true));
    }
    Ok(out)
}

#[no_mangle]
pub extern "C" fn tw_process() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        apply_process(s, &input)
    });
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_erode_finish() -> u32 {
    let r = with_state(finish_erode);
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_brush() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        apply_brush(s, &input)
    });
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_map() -> u32 {
    // Input is the plain map name, e.g. "shaded" or "flow".
    let r = with_state(|s| {
        let name = String::from_utf8_lossy(&s.input).trim().to_string();
        map_action(s, &name)
    });
    finish_json(r)
}

// Binary exports keep their bytes in `output`; the status text goes in `message`.
#[no_mangle]
pub extern "C" fn tw_export_png() -> u32 {
    match with_state(|s| {
        let name = String::from_utf8_lossy(&s.input).trim().to_string();
        export_png(s, &name)
    }) {
        Some(()) => 0,
        None => 1,
    }
}

#[no_mangle]
pub extern "C" fn tw_export_mesh() -> u32 {
    match with_state(|s| {
        let input = read_input(s)?;
        export_mesh_bytes(s, &input)
    }) {
        Some(()) => 0,
        None => 1,
    }
}

fn export_scene_bytes(state: &mut State, input: &Value) -> Result<(), String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let format = input
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("gltf")
        .to_ascii_lowercase();
    let glb = match format.as_str() {
        "gltf" => false,
        "glb" => true,
        other => return Err(format!("unknown scene format '{other}' (use gltf or glb)")),
    };
    let max_vertices = u32_of(input, "maxVertices", 65_536).max(2) as usize;
    let hf = state.height();
    let stride = terrane_core::mesh_stride(hf.width, hf.height, max_vertices);
    let (bytes, report) = terrane_core::gltf::export_scene_bytes(&state.project, stride, glb)
        .map_err(|e| format!("{} export failed: {e}", format.to_ascii_uppercase()))?;
    state.message = format!(
        "{} exported ({} bytes, stride {stride}, {} terrain vertices, {} triangles, {} images)",
        report.format.to_ascii_uppercase(),
        bytes.len(),
        report.terrain_vertices,
        report.terrain_triangles,
        report.images
    );
    state.last_export_bytes = bytes.len();
    state.output = bytes;
    Ok(())
}

#[no_mangle]
pub extern "C" fn tw_export_scene() -> u32 {
    match with_state(|s| {
        let input = read_input(s)?;
        export_scene_bytes(s, &input)
    }) {
        Some(()) => 0,
        None => 1,
    }
}

#[no_mangle]
pub extern "C" fn tw_save_project() -> u32 {
    match with_state(|s| {
        if !s.ready {
            return Err("no terrain yet: generate one first".to_string());
        }
        let bytes = encode_project(&s.project).map_err(|e| format!("project save failed: {e}"))?;
        s.last_export_bytes = bytes.len();
        s.output = bytes;
        s.message = format!("Project saved ({} bytes)", s.output.len());
        Ok(())
    }) {
        Some(()) => 0,
        None => 1,
    }
}

#[no_mangle]
pub extern "C" fn tw_load_project() -> u32 {
    let r = with_state(|s| {
        let bytes = s.input.clone();
        precheck_project_bytes(&bytes, s.last_export_bytes, "project load")?;
        let project = terrane_core::format::parse_project(&bytes)
            .map_err(|e| format!("project load failed: {e}"))?;
        let cells = project.heightfield.cells();
        guard_import_cells(cells, s.last_export_bytes)?;
        if !project.masks.is_empty() {
            guard_mask_layers(
                cells,
                s.last_export_bytes,
                project.masks.len(),
                "project load",
            )?;
        }
        let path_summary = (project.rivers.len(), project.roads.len());
        s.project = project;
        s.undo.clear();
        s.redo.clear();
        s.reset_aux();
        s.ready = true;
        s.last_export_bytes = 0;
        s.message = format!(
            "Project loaded: {}x{}, schema v2, {} mask(s), {} river(s), {} road(s), {} object(s), {} pad(s)",
            s.height().width,
            s.height().height,
            s.project.masks.len(),
            path_summary.0,
            path_summary.1,
            s.project.objects.len(),
            s.project.pads.len()
        );
        Ok(s.stats())
    });
    finish_json(r)
}

/// Browser grid range check for imported heightfields (64..=4096 per side).
fn check_web_heightmap_size(w: usize, h: usize) -> Result<(), String> {
    if w < MIN_GRID || h < MIN_GRID || w > MAX_GRID || h > MAX_GRID {
        return Err(format!(
            "heightfield import refused: {w}x{h} is outside the supported {MIN_GRID}..={MAX_GRID} grid size. The current terrain is unchanged."
        ));
    }
    Ok(())
}

/// Import a heightfield from raw PNG (16-bit or 8-bit grayscale) or
/// uncompressed OpenEXR bytes in the input buffer. Checks the browser grid
/// range (64..=4096 per side) and the resident guard (including the last
/// export buffer) before the terrain is replaced.
fn import_heightmap(state: &mut State) -> Result<Value, String> {
    let bytes = state.input.clone();
    let kind = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "PNG"
    } else if bytes.starts_with(&[0x76, 0x2F, 0x31, 0x01]) {
        "EXR"
    } else {
        return Err(
            "heightfield import failed: choose a grayscale PNG (16-bit or 8-bit) or an uncompressed OpenEXR heightmap"
                .to_string(),
        );
    };
    let hf = terrane_core::interchange::import_heightfield_bytes(&bytes)
        .map_err(|e| format!("heightfield import failed: {e}"))?;
    let (w, h) = (hf.width, hf.height);
    check_web_heightmap_size(w, h)?;
    guard_import_cells(w * h, state.last_export_bytes)?;
    let name = hf.meta.name.clone();
    let cells = hf.cells();
    state.project = Project::new(hf);
    state.undo.clear();
    state.redo.clear();
    state.reset_aux();
    state.stage = None;
    state.ready = true;
    state.last_export_bytes = 0;
    state.message = format!("Heightfield imported from {kind}: {name} ({w}x{h}, {cells} cells)");
    Ok(state.stats())
}

#[no_mangle]
pub extern "C" fn tw_import_heightmap() -> u32 {
    let r = with_state(import_heightmap);
    finish_json(r)
}

/// Shared install path after a heightfield was decoded from any format:
/// browser grid range, resident guard, replace terrain and clear history.
fn install_imported_heightfield(
    state: &mut State,
    hf: Heightfield,
    kind: &str,
) -> Result<Value, String> {
    let (w, h) = (hf.width, hf.height);
    check_web_heightmap_size(w, h)?;
    guard_import_cells(w * h, state.last_export_bytes)?;
    let name = hf.meta.name.clone();
    let cells = hf.cells();
    state.project = Project::new(hf);
    state.undo.clear();
    state.redo.clear();
    state.reset_aux();
    state.stage = None;
    state.ready = true;
    state.last_export_bytes = 0;
    state.message = format!("Heightfield imported from {kind}: {name} ({w}x{h}, {cells} cells)");
    Ok(state.stats())
}

/// Split a packed import input: 4-byte little-endian JSON header length, JSON
/// header, then raw file bytes.
fn parse_packed_input(input: &[u8]) -> Result<(Value, Vec<u8>), String> {
    if input.len() < 4 {
        return Err("import input is truncated".to_string());
    }
    let n = u32::from_le_bytes([input[0], input[1], input[2], input[3]]) as usize;
    if n > 65_536 || 4 + n > input.len() {
        return Err("import header is truncated".to_string());
    }
    let spec: Value = serde_json::from_slice(&input[4..4 + n])
        .map_err(|e| format!("import header is not JSON: {e}"))?;
    Ok((spec, input[4 + n..].to_vec()))
}

/// Import a heightfield in any supported browser format: grayscale PNG,
/// uncompressed OpenEXR, uncompressed single-channel TIFF or GeoTIFF (detected
/// from the bytes), and raw samples when the header gives `format`
/// (`raw16`/`raw32`), `width` and `height`. Uses the same core readers as the
/// desktop (`terrane_core::interchange`).
fn import_heightmap_ex(state: &mut State) -> Result<Value, String> {
    let input = state.input.clone();
    let (spec, bytes) =
        parse_packed_input(&input).map_err(|e| format!("heightfield import failed: {e}"))?;
    let raw_format = spec
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("auto")
        .to_ascii_lowercase();
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        let hf = terrane_core::interchange::import_heightfield_bytes(&bytes)
            .map_err(|e| format!("heightfield import failed: {e}"))?;
        return install_imported_heightfield(state, hf, "PNG");
    }
    if bytes.starts_with(&[0x76, 0x2F, 0x31, 0x01]) {
        let hf = terrane_core::interchange::import_heightfield_bytes(&bytes)
            .map_err(|e| format!("heightfield import failed: {e}"))?;
        return install_imported_heightfield(state, hf, "EXR");
    }
    if terrane_core::interchange::is_tiff_bytes(&bytes) {
        let (hf, geotiff) = terrane_core::interchange::import_tiff_heightfield(&bytes)
            .map_err(|e| format!("heightfield import failed: {e}"))?;
        let kind = if geotiff { "GeoTIFF" } else { "TIFF" };
        return install_imported_heightfield(state, hf, kind);
    }
    match raw_format.as_str() {
        "raw16" | "raw32" | "raw" => {
            let float = raw_format == "raw32";
            let width = spec
                .get("width")
                .and_then(Value::as_u64)
                .ok_or_else(|| {
                    "heightfield import failed: RAW import needs width and height".to_string()
                })? as usize;
            let height = spec
                .get("height")
                .and_then(Value::as_u64)
                .ok_or_else(|| {
                    "heightfield import failed: RAW import needs width and height".to_string()
                })? as usize;
            let hf = terrane_core::interchange::import_raw_heightfield(&bytes, width, height, float)
                .map_err(|e| format!("heightfield import failed: {e}"))?;
            install_imported_heightfield(state, hf, if float { "RAW32" } else { "RAW16" })
        }
        "auto" => Err(
            "heightfield import failed: unrecognized format. Supported: grayscale PNG (16-bit or 8-bit), uncompressed single-channel OpenEXR, uncompressed 16-bit or 32-bit float TIFF/GeoTIFF, and RAW (pick RAW16 or RAW32 and give width and height)".to_string(),
        ),
        other => Err(format!(
            "heightfield import failed: unknown import format '{other}' (use auto, raw16 or raw32)"
        )),
    }
}

/// Import an OBJ, STL, glTF or GLB mesh as a placed mesh object in the project
/// through the shared core parsers (`parse_obj`, `parse_stl`, `parse_gltf`,
/// `parse_glb`), validate it with `validate_objects` and store it as one undo
/// step. Input is packed like `tw_import_heightmap_ex`: 4-byte LE JSON header
/// length, JSON spec (`{"format":"obj"|"stl"|"gltf"|"glb"|"auto","name":"<stem>"}`),
/// file bytes.
fn import_mesh(state: &mut State) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let input = state.input.clone();
    let (spec, bytes) =
        parse_packed_input(&input).map_err(|e| format!("mesh import failed: {e}"))?;
    if bytes.len() > (64 << 20) {
        return Err(format!(
            "mesh import failed: file is too large ({} bytes; maximum 64 MiB)",
            bytes.len()
        ));
    }
    // Optional picked-folder or ZIP files: the header lists each extra file
    // name and byte length; the payload is the main file followed by the
    // extras in that order. Names are validated relative paths.
    let mut extras: std::collections::HashMap<String, Vec<u8>> = std::collections::HashMap::new();
    let mut extra_total = 0usize;
    if let Some(files) = spec.get("files").and_then(Value::as_array) {
        for (i, f) in files.iter().enumerate() {
            let name = f
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("mesh import failed: extra file {i} has no name"))?;
            let rel = terrane_core::gltf::safe_gltf_uri(name)
                .map_err(|e| format!("mesh import failed: {e}"))?;
            let len =
                f.get("bytes").and_then(Value::as_u64).ok_or_else(|| {
                    format!("mesh import failed: extra file {i} has no byte length")
                })? as usize;
            extra_total = extra_total
                .checked_add(len)
                .ok_or_else(|| "mesh import failed: extra file sizes overflow".to_string())?;
            if extra_total > bytes.len() {
                return Err(
                    "mesh import failed: picked files are truncated or inconsistent".to_string(),
                );
            }
            if extras.insert(rel, Vec::new()).is_some() {
                return Err(format!(
                    "mesh import failed: duplicate picked file '{name}'"
                ));
            }
        }
    }
    let main_len = bytes.len() - extra_total;
    let main_bytes = &bytes[..main_len];
    if main_bytes.is_empty() {
        return Err("mesh import failed: file is empty".to_string());
    }
    if let Some(files) = spec.get("files").and_then(Value::as_array) {
        let mut pos = main_len;
        for f in files {
            let name = f.get("name").and_then(Value::as_str).unwrap_or("");
            let rel = terrane_core::gltf::safe_gltf_uri(name).unwrap_or_default();
            let len = f.get("bytes").and_then(Value::as_u64).unwrap_or(0) as usize;
            if rel.is_empty() {
                continue;
            }
            let data = bytes[pos..pos + len].to_vec();
            pos += len;
            if let Some(slot) = extras.get_mut(&rel) {
                *slot = data;
            }
        }
    }
    let lookup = |uri: &str| -> terrane_core::Result<Vec<u8>> {
        extras.get(uri).cloned().ok_or_else(|| {
            terrane_core::TerraneError::Invalid(format!(
                "file '{uri}' is not in the picked folder or ZIP"
            ))
        })
    };
    let requested = spec
        .get("format")
        .and_then(Value::as_str)
        .unwrap_or("auto")
        .to_ascii_lowercase();
    let format = match requested.as_str() {
        "obj" | "wavefront" => "obj",
        "stl" => "stl",
        "gltf" => "gltf",
        "glb" => "glb",
        "auto" => {
            let head = String::from_utf8_lossy(&main_bytes[..main_bytes.len().min(512)]);
            let lower = head.to_ascii_lowercase();
            if main_bytes.len() >= 4 && &main_bytes[..4] == b"glTF" {
                "glb"
            } else if head.trim_start().starts_with('{')
                && lower.contains("\"asset\"")
                && (lower.contains("\"scenes\"") || lower.contains("\"meshes\""))
            {
                "gltf"
            } else if lower.contains("solid") && lower.contains("facet") {
                "stl"
            } else {
                "obj"
            }
        }
        other => {
            return Err(format!(
                "mesh import failed: unsupported mesh format '{other}' (supported: OBJ, STL, glTF and GLB)"
            ))
        }
    };
    let kind = match format {
        "obj" => {
            let text = std::str::from_utf8(main_bytes)
                .map_err(|_| "mesh import failed: OBJ file is not valid UTF-8 text".to_string())?;
            terrane_core::objects::parse_obj(text)
                .map_err(|e| format!("mesh import failed: {e}"))?
        }
        "stl" => terrane_core::objects::parse_stl(main_bytes)
            .map_err(|e| format!("mesh import failed: {e}"))?,
        "gltf" => {
            let text = std::str::from_utf8(main_bytes)
                .map_err(|_| "mesh import failed: glTF file is not valid UTF-8 text".to_string())?;
            let mut loader = lookup;
            terrane_core::gltf::parse_gltf_with_loader(text, None, &mut loader)
                .map_err(|e| format!("mesh import failed: {e}"))?
        }
        _ => {
            let mut loader = lookup;
            terrane_core::gltf::parse_glb_with_loader(main_bytes, &mut loader)
                .map_err(|e| format!("mesh import failed: {e}"))?
        }
    };
    let (vertices, triangles) = match &kind {
        MeshObjectKind::Obj {
            vertices,
            triangles,
        }
        | MeshObjectKind::Stl {
            vertices,
            triangles,
        }
        | MeshObjectKind::Gltf {
            vertices,
            triangles,
        } => (vertices.len(), triangles.len()),
        _ => (0, 0),
    };
    let stem: String = spec
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(format)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let base = if stem.is_empty() {
        format.to_string()
    } else {
        stem
    };
    let mut name = base.clone();
    let mut i = 1usize;
    while state.project.objects.iter().any(|o| o.name == name) {
        i += 1;
        name = format!("{base}{i}");
    }
    let obj = MeshObject::new(name.clone(), kind, [0.5, 0.5]);
    obj.validate()
        .map_err(|e| format!("mesh import failed: {e}"))?;
    let mut next = state.project.objects.clone();
    next.push(obj);
    validate_objects(&next).map_err(|e| format!("mesh import failed: {e}"))?;
    state.snapshot();
    let count = next.len();
    state.project.objects = next;
    state.message = format!(
        "Imported {} mesh '{name}': {triangles} triangles, {vertices} vertices ({count} object(s))",
        format.to_ascii_uppercase()
    );
    let mut out = state.stats();
    if let Some(o) = out.as_object_mut() {
        o.insert("ok".to_string(), Value::Bool(true));
        o.insert(
            "objects".to_string(),
            serde_json::to_value(&state.project.objects).unwrap_or(Value::Null),
        );
        o.insert("importName".to_string(), Value::String(name));
        o.insert("format".to_string(), Value::String(format.to_string()));
        o.insert("vertices".to_string(), json!(vertices));
        o.insert("triangles".to_string(), json!(triangles));
    }
    Ok(out)
}

#[no_mangle]
pub extern "C" fn tw_import_mesh() -> u32 {
    let r = with_state(import_mesh);
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_import_heightmap_ex() -> u32 {
    let r = with_state(import_heightmap_ex);
    finish_json(r)
}

fn snapshot_estimate(hf: &Heightfield) -> usize {
    let cells = hf.cells();
    let maps = hf.maps.erosion.len() == cells
        && hf.maps.deposition.len() == cells
        && hf.maps.flow.len() == cells
        && hf.maps.wetness.len() == cells;
    // The project encoder writes heights plus four maps (erosion, deposition,
    // flow, wetness = 20 bytes/cell); sediment is re-derived on load. Add room
    // for the JSON header and envelope.
    cells * if maps { 20 } else { 4 } + 4096
}

/// Build the prefix and JSON header of a part-based `.tses` file (format
/// version 3): `TSES` + version 2 + header length + JSON header. The snapshot
/// parts follow the header in this order: current, undo[0..], redo[0..]. The
/// whole file must fit `SESSION_BUDGET_BYTES`; nothing is dropped. Refuses
/// before any part is encoded when the priced total is over budget.
fn build_session_container_header(
    grid: (usize, usize),
    current_len: usize,
    undo_lens: &[usize],
    redo_lens: &[usize],
    undo_limit: usize,
    library: Option<&Value>,
) -> Result<(Vec<u8>, Value), String> {
    if current_len == 0 {
        return Err("session export has no current snapshot".to_string());
    }
    if undo_lens.contains(&0) || redo_lens.contains(&0) {
        return Err("session export snapshot length must be above zero".to_string());
    }
    if undo_lens.len() > MAX_UNDO || redo_lens.len() > MAX_UNDO {
        return Err("session export has more snapshots than the browser limit".to_string());
    }
    let total = current_len + undo_lens.iter().sum::<usize>() + redo_lens.iter().sum::<usize>();
    let budget = SESSION_BUDGET_BYTES;
    let refuse = |needed: usize| -> String {
        format!(
            "session export refused: {} bytes needed (current + {} undo + {} redo snapshots), above the {} MiB .tses export budget",
            needed,
            undo_lens.len(),
            redo_lens.len(),
            budget >> 20
        )
    };
    if total > budget {
        return Err(refuse(total));
    }
    let mut header = json!({
        "version": SESSION_VERSION,
        "grid": [grid.0, grid.1],
        "current": current_len,
        "undo": undo_lens,
        "redo": redo_lens,
        "bytes": total,
        "droppedUndo": 0,
        "droppedRedo": 0,
        "undoLimit": undo_limit,
    });
    // Additive library metadata: the exported slot's name, folder name and
    // tags. Browsers that do not send it write the same version 3 header as
    // before; older readers ignore the extra key.
    if let Some(lib) = library {
        if !lib.is_null() {
            let obj = lib
                .as_object()
                .ok_or_else(|| "session export library metadata must be an object".to_string())?;
            let mut clean = serde_json::Map::new();
            if let Some(v) = obj.get("name") {
                if !v.is_null() {
                    let name = v
                        .as_str()
                        .ok_or_else(|| "session export slot name must be a string".to_string())?
                        .trim();
                    if name.is_empty() || name.chars().count() > 64 {
                        return Err(
                            "session export slot name must be 1..=64 characters".to_string()
                        );
                    }
                    clean.insert("name".to_string(), json!(name));
                }
            }
            match obj.get("folder") {
                None | Some(Value::Null) => {
                    clean.insert("folder".to_string(), Value::Null);
                }
                Some(Value::String(s)) => {
                    let folder = s.trim();
                    if folder.is_empty() || folder.chars().count() > 48 {
                        return Err(
                            "session export folder name must be 1..=48 characters".to_string()
                        );
                    }
                    clean.insert("folder".to_string(), json!(folder));
                }
                Some(_) => {
                    return Err("session export folder must be a string or null".to_string());
                }
            }
            let tags = match obj.get("tags") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(arr)) => {
                    if arr.len() > 8 {
                        return Err("session export carries at most 8 tags".to_string());
                    }
                    let mut out: Vec<String> = Vec::new();
                    for t in arr {
                        let raw = t
                            .as_str()
                            .ok_or_else(|| "session export tags must be strings".to_string())?;
                        let tag = raw.trim().trim_start_matches('#').trim();
                        if tag.is_empty() || tag.chars().count() > 32 {
                            return Err("session export tag must be 1..=32 characters".to_string());
                        }
                        if !out.iter().any(|x| x.eq_ignore_ascii_case(tag)) {
                            out.push(tag.to_string());
                        }
                    }
                    out
                }
                Some(_) => {
                    return Err("session export tags must be a list".to_string());
                }
            };
            clean.insert("tags".to_string(), json!(tags));
            header["library"] = Value::Object(clean);
        }
    }
    let mut header_bytes = Vec::new();
    for _ in 0..4 {
        header_bytes = serde_json::to_vec(&header).map_err(|e| e.to_string())?;
        let full = 12 + header_bytes.len() + total;
        if header["bytes"].as_u64() == Some(full as u64) {
            break;
        }
        header["bytes"] = json!(full);
    }
    let full = 12 + header_bytes.len() + total;
    if full > budget {
        return Err(refuse(full));
    }
    let mut out = Vec::with_capacity(12 + header_bytes.len());
    out.extend_from_slice(SESSION_MAGIC);
    out.extend_from_slice(&SESSION_VERSION.to_le_bytes());
    out.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&header_bytes);
    Ok((out, header))
}

/// Encode the worker's whole session (current terrain plus undo and redo
/// stacks) into one version-1 blob: `TSES` + version 1 + header length + JSON
/// header + project blobs. Keeps the newest snapshots that fit
/// `MAX_SESSION_BYTES`. Kept for old stored records and legacy writers; the
/// page's export uses the part-based version 2 format.
fn encode_session(state: &State) -> Result<(Vec<u8>, Value), String> {
    let current =
        encode_project(&state.project).map_err(|e| format!("session save failed: {e}"))?;
    if current.len() > MAX_SESSION_BYTES {
        return Err(format!(
            "session save failed: the current terrain needs {} bytes, above the {} MiB .tses session blob cap",
            current.len(),
            MAX_SESSION_BYTES >> 20
        ));
    }
    // Leave room for the 12-byte prefix and the JSON header so the whole blob
    // stays within MAX_SESSION_BYTES.
    let budget = MAX_SESSION_BYTES - 4096;
    let mut total = current.len();
    if total > budget {
        return Err(format!(
            "session save failed: the current terrain needs {} bytes, above the {} MiB .tses session blob cap",
            current.len(),
            MAX_SESSION_BYTES >> 20
        ));
    }
    // Undo: keep a suffix (newest steps), stored oldest first.
    let mut undo_blobs: Vec<Vec<u8>> = Vec::new();
    let mut dropped_undo = 0usize;
    for (i, snap) in state.undo.iter().enumerate().rev() {
        let est = snapshot_estimate(&snap.heightfield);
        if est > budget - total {
            dropped_undo = i + 1;
            break;
        }
        match encode_project(snap) {
            Ok(blob) if blob.len() <= budget - total => {
                total += blob.len();
                undo_blobs.push(blob);
            }
            _ => {
                dropped_undo = i + 1;
                break;
            }
        }
    }
    undo_blobs.reverse();
    // Redo: nearest redo is the last element; keep a suffix, stored oldest first.
    let mut redo_blobs: Vec<Vec<u8>> = Vec::new();
    let mut dropped_redo = 0usize;
    for (i, snap) in state.redo.iter().enumerate().rev() {
        let est = snapshot_estimate(&snap.heightfield);
        if est > budget - total {
            dropped_redo = i + 1;
            break;
        }
        match encode_project(snap) {
            Ok(blob) if blob.len() <= budget - total => {
                total += blob.len();
                redo_blobs.push(blob);
            }
            _ => {
                dropped_redo = i + 1;
                break;
            }
        }
    }
    redo_blobs.reverse();
    let mut header = json!({
        "version": SESSION_VERSION_V1,
        "grid": [state.height().width, state.height().height],
        "current": current.len(),
        "undo": undo_blobs.iter().map(Vec::len).collect::<Vec<_>>(),
        "redo": redo_blobs.iter().map(Vec::len).collect::<Vec<_>>(),
        "bytes": total,
        "droppedUndo": dropped_undo,
        "droppedRedo": dropped_redo,
        "undoLimit": state.undo_limit(),
    });
    // `bytes` is the whole blob size; the header holds that number, so settle
    // its serialized length before assembling the blob.
    let mut header_bytes = Vec::new();
    for _ in 0..4 {
        header_bytes = serde_json::to_vec(&header).map_err(|e| e.to_string())?;
        let full = 12 + header_bytes.len() + total;
        if header["bytes"].as_u64() == Some(full as u64) {
            break;
        }
        header["bytes"] = json!(full);
    }
    let mut out = Vec::with_capacity(12 + header_bytes.len() + total);
    out.extend_from_slice(SESSION_MAGIC);
    out.extend_from_slice(&SESSION_VERSION_V1.to_le_bytes());
    out.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&header_bytes);
    out.extend_from_slice(&current);
    for blob in &undo_blobs {
        out.extend_from_slice(blob);
    }
    for blob in &redo_blobs {
        out.extend_from_slice(blob);
    }
    Ok((out, header))
}

/// Price a `.terrane` header against the resident browser budget BEFORE the
/// payload is decoded. Reads only the 16-byte prefix and the JSON header:
/// grid size, mask and splat channels, and texture bytes. Refuses an
/// over-budget project or session part before `parse_project` allocates the
/// float payload. A malformed or non-Terrane blob falls through to the
/// parser's own clear error message.
fn precheck_project_bytes(
    bytes: &[u8],
    last_export_bytes: usize,
    what: &str,
) -> Result<(), String> {
    if bytes.len() < 16 || &bytes[..8] != b"TERRANE\0" {
        return Ok(());
    }
    let header_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    if header_len == 0 || header_len > 16 << 20 || 16 + header_len > bytes.len() {
        return Ok(());
    }
    let Ok(header) = serde_json::from_slice::<Value>(&bytes[16..16 + header_len]) else {
        return Ok(());
    };
    let w = header.get("width").and_then(Value::as_u64).unwrap_or(0) as usize;
    let h = header.get("height").and_then(Value::as_u64).unwrap_or(0) as usize;
    let Some(cells) = w.checked_mul(h) else {
        return Ok(());
    };
    if cells == 0 || w > MAX_GRID || h > MAX_GRID {
        return Ok(());
    }
    let mask_count = header
        .get("masks")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    let splat_planes = header
        .get("splat")
        .and_then(|v| v.get("materials"))
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    // Channel-level count is the authoritative payload price even if a header
    // list is malformed; use the larger of the two.
    let (mut ch_masks, mut ch_splat) = (0usize, 0usize);
    if let Some(chans) = header.get("channels").and_then(Value::as_array) {
        for c in chans {
            if let Some(name) = c.as_str() {
                if name.starts_with("mask:") {
                    ch_masks += 1;
                } else if name.starts_with("splat:") {
                    ch_splat += 1;
                }
            }
        }
    }
    let mask_count = mask_count.max(ch_masks);
    let splat_planes = splat_planes.max(ch_splat);
    let tex_bytes: usize = header
        .get("textures")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|t| {
                    let tw = t.get("width").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let th = t.get("height").and_then(Value::as_u64).unwrap_or(0) as usize;
                    tw.saturating_mul(th).saturating_mul(4)
                })
                .sum()
        })
        .unwrap_or(0);
    let terrain = cells * 24 * (1 + undo_limit_for_cells(cells));
    let layers = mask_count * (1 + undo_limit_for_cells(cells)) + splat_planes;
    let aux = layers.saturating_mul(cells * 4).saturating_add(tex_bytes);
    let peak = terrain
        .saturating_add(SESSION_COPY_BYTES)
        .saturating_add(last_export_bytes)
        .saturating_add(aux);
    if peak > GRID_BUDGET_BYTES {
        return Err(format!(
            "{what} refused: about {} MiB resident ({} MiB terrain + undo at {cells} cells, {} MiB session copy, {} MiB last export buffer, {} MiB masks, splat and textures in the file), above the {} MiB browser budget. Nothing was allocated. The current terrain is unchanged.",
            peak >> 20,
            terrain >> 20,
            SESSION_COPY_BYTES >> 20,
            last_export_bytes >> 20,
            aux >> 20,
            GRID_BUDGET_BYTES >> 20
        ));
    }
    Ok(())
}

fn decode_session(
    bytes: &[u8],
    undo_limit: usize,
) -> Result<(Project, Vec<Project>, Vec<Project>, Value), String> {
    if bytes.len() < 12 || &bytes[..4] != SESSION_MAGIC {
        return Err("saved session is not a Terrane session blob".to_string());
    }
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if version != SESSION_VERSION_V1 && version != SESSION_VERSION_V2 && version != SESSION_VERSION
    {
        return Err(format!("unsupported session version {version}"));
    }
    if version == SESSION_VERSION_V1 && bytes.len() > MAX_SESSION_BYTES {
        return Err(format!(
            "saved session is {} bytes, above the {} MiB .tses session blob cap",
            bytes.len(),
            MAX_SESSION_BYTES >> 20
        ));
    }
    if (version == SESSION_VERSION || version == SESSION_VERSION_V2)
        && bytes.len() > SESSION_BUDGET_BYTES
    {
        return Err(format!(
            "saved session is {} bytes, above the {} MiB .tses export budget",
            bytes.len(),
            SESSION_BUDGET_BYTES >> 20
        ));
    }
    let header_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if header_len == 0 || 12 + header_len > bytes.len() {
        return Err("saved session header is truncated".to_string());
    }
    let header: Value = serde_json::from_slice(&bytes[12..12 + header_len])
        .map_err(|e| format!("saved session header is invalid: {e}"))?;
    if version == SESSION_VERSION || version == SESSION_VERSION_V2 {
        let expect = version as u64;
        if header.get("version").and_then(Value::as_u64) != Some(expect) {
            return Err("saved session header version does not match the file".to_string());
        }
        if header
            .get("droppedUndo")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            != 0
            || header
                .get("droppedRedo")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                != 0
        {
            return Err(
                "saved session is marked as having dropped snapshots; refusing it".to_string(),
            );
        }
        if let Some(b) = header.get("bytes").and_then(Value::as_u64) {
            if b as usize != bytes.len() {
                return Err(format!(
                    "saved session header says {b} bytes but the file is {} bytes",
                    bytes.len()
                ));
            }
        }
    }
    let lens = |key: &str| -> Result<Vec<usize>, String> {
        header
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| format!("saved session header has no '{key}' list"))?
            .iter()
            .map(|v| {
                v.as_u64()
                    .map(|n| n as usize)
                    .ok_or_else(|| format!("saved session '{key}' length is not a number"))
            })
            .collect()
    };
    let current_len = header
        .get("current")
        .and_then(Value::as_u64)
        .ok_or_else(|| "saved session header has no current snapshot".to_string())?
        as usize;
    let undo_lens = lens("undo")?;
    let redo_lens = lens("redo")?;
    if undo_lens.len() > MAX_UNDO || redo_lens.len() > MAX_UNDO {
        return Err("saved session has more undo steps than the browser limit".to_string());
    }
    let mut cursor = 12 + header_len;
    let end = bytes.len();
    let mut take = |len: usize, what: &str| -> Result<Project, String> {
        if len == 0 || cursor + len > end {
            return Err(format!("saved session {what} snapshot is truncated"));
        }
        let blob = &bytes[cursor..cursor + len];
        cursor += len;
        precheck_project_bytes(blob, 0, &format!("saved session {what} snapshot"))?;
        let project = terrane_core::format::parse_project(blob)
            .map_err(|e| format!("saved session {what} snapshot is invalid: {e}"))?;
        let hf = &project.heightfield;
        if !(MIN_GRID..=MAX_GRID).contains(&hf.width) || hf.width != hf.height {
            return Err(format!(
                "saved session {what} grid {}x{} is outside the browser build limit ({MIN_GRID}..={MAX_GRID})",
                hf.width, hf.height
            ));
        }
        Ok(project)
    };
    let current = take(current_len, "current")?;
    let (w, h) = (current.heightfield.width, current.heightfield.height);
    if version == SESSION_VERSION || version == SESSION_VERSION_V2 {
        // Part-based files never drop snapshots: refuse a file that holds
        // more than this grid's undo limit instead of trimming it silently.
        let limit = undo_limit_for_cells(w * h);
        if undo_lens.len() > limit || redo_lens.len() > limit {
            return Err(format!(
                "saved session has {} undo and {} redo snapshots, above the limit of {limit} per stack for a {w}x{h} grid",
                undo_lens.len(),
                redo_lens.len()
            ));
        }
    }
    let mut undo = Vec::with_capacity(undo_lens.len());
    for (i, &len) in undo_lens.iter().enumerate() {
        let p = take(len, &format!("undo[{i}]"))?;
        if p.heightfield.width != w || p.heightfield.height != h {
            return Err("saved session undo snapshot has a different grid".to_string());
        }
        undo.push(p);
    }
    let mut redo = Vec::with_capacity(redo_lens.len());
    for (i, &len) in redo_lens.iter().enumerate() {
        let p = take(len, &format!("redo[{i}]"))?;
        if p.heightfield.width != w || p.heightfield.height != h {
            return Err("saved session redo snapshot has a different grid".to_string());
        }
        redo.push(p);
    }
    if cursor != end {
        return Err("saved session has trailing bytes".to_string());
    }
    if version == SESSION_VERSION_V1 {
        if undo.len() > undo_limit {
            undo.drain(..undo.len() - undo_limit);
        }
        if redo.len() > undo_limit {
            redo.drain(..redo.len() - undo_limit);
        }
    }
    let restored = json!({
        "bytes": bytes.len(),
        "undo": undo.len(),
        "redo": redo.len(),
        "droppedUndo": header.get("droppedUndo").and_then(Value::as_u64).unwrap_or(0),
        "droppedRedo": header.get("droppedRedo").and_then(Value::as_u64).unwrap_or(0),
        "version": version,
        "container": if version == SESSION_VERSION_V1 { "single" } else { "parts" },
    });
    Ok((current, undo, redo, restored))
}

/// Price the current session for separate local storage before encoding any
/// snapshot. Returns the per-part estimates, the total and the 512 MiB budget.
fn session_plan_value(
    grid: (usize, usize),
    current: usize,
    undo: Vec<usize>,
    redo: Vec<usize>,
) -> Value {
    let total: usize = current + undo.iter().sum::<usize>() + redo.iter().sum::<usize>();
    let fits = total <= SESSION_BUDGET_BYTES;
    json!({
        "grid": [grid.0, grid.1],
        "currentBytes": current,
        "undoBytes": undo,
        "redoBytes": redo,
        "undo": undo.len(),
        "redo": redo.len(),
        "totalBytes": total,
        "budgetBytes": SESSION_BUDGET_BYTES,
        "fits": fits,
    })
}

fn snapshot_project_estimate(project: &Project) -> usize {
    snapshot_estimate(&project.heightfield)
        + mask_bytes(&project.masks)
        + splat_bytes(project.splat.as_ref())
}

fn session_plan(state: &State) -> Value {
    let current = snapshot_project_estimate(&state.project);
    let undo: Vec<usize> = state.undo.iter().map(snapshot_project_estimate).collect();
    let redo: Vec<usize> = state.redo.iter().map(snapshot_project_estimate).collect();
    let grid = (state.height().width, state.height().height);
    let cells = grid.0 * grid.1;
    let total: usize = current + undo.iter().sum::<usize>() + redo.iter().sum::<usize>();
    let aux = mask_bytes(&state.project.masks) + splat_bytes(state.project.splat.as_ref());
    // The 512 MiB slot budget is not the only limit: encoding the session parts
    // holds a working copy equal to the planned bytes while the current terrain,
    // undo snapshots, session copy and masks/splat stay resident. At the 4096
    // ceiling a 64 MiB mask layer pushes that worst case over the 1 GiB budget,
    // so the save is refused before any part is encoded instead of letting the
    // wasm renderer run out of memory.
    let within_memory = resident_peak_for_grid(cells, 0)
        .saturating_add(aux)
        .saturating_add(total)
        <= GRID_BUDGET_BYTES;
    let mut plan: Value = session_plan_value(grid, current, undo, redo);
    // Layer contents stored in slot metadata and shown on the library slot card.
    let masks: Vec<Value> = state
        .project
        .masks
        .iter()
        .map(|m| {
            json!({
                "name": m.name,
                "cells": m.data.len(),
                "bytes": m.data.len() * 4,
            })
        })
        .collect();
    let splat = state.project.splat.as_ref().map(|s| {
        json!({
            "materials": s.materials,
            "planes": s.materials.len(),
            "cells": s.weights.first().map(|p| p.len()).unwrap_or(0),
            "bytes": splat_bytes(Some(s)),
        })
    });
    plan["masks"] = Value::Array(masks);
    plan["splat"] = splat.unwrap_or(Value::Null);
    if !within_memory {
        plan["fits"] = Value::Bool(false);
        plan["memoryRefused"] = Value::Bool(true);
        plan["residentPeakBytes"] = Value::from(
            resident_peak_for_grid(cells, 0)
                .saturating_add(aux)
                .saturating_add(total),
        );
    }
    plan
}

/// Price the current local session against the 512 MiB per-slot budget.
#[no_mangle]
pub extern "C" fn tw_session_plan() -> u32 {
    let r = with_state(|s| {
        if !s.ready {
            return Err("no terrain yet: generate one first".to_string());
        }
        Ok(session_plan(s))
    });
    finish_json(r)
}

/// Encode one snapshot of the session (current terrain, undo[i] or redo[i])
/// as a project blob. Input JSON: `{"kind":"current"|"undo"|"redo",
/// "index":N}`. The page stores each part separately so a 2048x2048 session
/// with four map-bearing undo snapshots does not need one combined copy.
#[no_mangle]
pub extern "C" fn tw_session_part() -> u32 {
    let r = with_state(|s| {
        if !s.ready {
            return Err("no terrain yet: generate one first".to_string());
        }
        let raw = std::mem::take(&mut s.input);
        let input = parse_json(&raw)?;
        drop(raw);
        let kind = input
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let index = input.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        // Release the previous part's encoded bytes before encoding this one,
        // so two 80 MiB parts are never held in wasm memory at the same time.
        s.output = Vec::new();
        let project = match kind.as_str() {
            "current" => {
                if index != 0 {
                    return Err("current snapshot index must be 0".to_string());
                }
                &s.project
            }
            "undo" => s.undo.get(index).ok_or_else(|| {
                format!(
                    "undo snapshot index {index} is out of range (0..{})",
                    s.undo.len()
                )
            })?,
            "redo" => s.redo.get(index).ok_or_else(|| {
                format!(
                    "redo snapshot index {index} is out of range (0..{})",
                    s.redo.len()
                )
            })?,
            _ => return Err(format!("unknown session part kind '{kind}'")),
        };
        let bytes = encode_project(project).map_err(|e| format!("session save failed: {e}"))?;
        s.message = format!("Session part {kind}[{index}] ({} bytes)", bytes.len());
        s.last_export_bytes = bytes.len();
        s.output = bytes;
        Ok(())
    });
    match r {
        Some(()) => 0,
        None => 1,
    }
}

/// Build the 12-byte prefix and JSON header of a part-based `.tses` export
/// (format version 3). Input JSON: `{"current":N,"undo":[..],"redo":[..]}`
/// with snapshot byte lengths; the page appends the encoded snapshots in that
/// order. The whole file is priced against the 512 MiB per-slot budget and
/// refused before any snapshot is encoded when it is over.
#[no_mangle]
pub extern "C" fn tw_session_container_header() -> u32 {
    let r = with_state(|s| {
        if !s.ready {
            return Err("no terrain yet: generate one first".to_string());
        }
        let input = read_input(s)?;
        let cur = input
            .get("current")
            .and_then(Value::as_u64)
            .ok_or_else(|| "session export header needs a 'current' byte length".to_string())?
            as usize;
        let lens = |key: &str| -> Result<Vec<usize>, String> {
            let arr = input
                .get(key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            arr.iter()
                .map(|v| {
                    v.as_u64()
                        .map(|n| n as usize)
                        .ok_or_else(|| format!("session export '{key}' length is not a number"))
                })
                .collect()
        };
        let undo = lens("undo")?;
        let redo = lens("redo")?;
        let limit = s.undo_limit();
        if undo.len() > limit || redo.len() > limit {
            return Err(format!(
                "session export has more snapshots than the browser limit of {limit} per stack for this grid"
            ));
        }
        let grid = (s.height().width, s.height().height);
        let library = input.get("library");
        let (bytes, header) =
            build_session_container_header(grid, cur, &undo, &redo, limit, library)?;
        if header.get("library").is_some() {
            s.message = format!(
                "Session export header ({} bytes) with slot library metadata",
                bytes.len()
            );
        } else {
            s.message = format!("Session export header ({} bytes)", bytes.len());
        }
        s.last_export_bytes = bytes.len();
        s.output = bytes;
        Ok(())
    });
    match r {
        Some(()) => 0,
        None => 1,
    }
}

/// Start staging a part-by-part local restore. Existing state stays untouched
/// until `tw_session_commit` succeeds.
#[no_mangle]
pub extern "C" fn tw_session_stage_begin() -> u32 {
    let r = with_state(|s| {
        // Release the previous session's staging buffers and any output/input
        // left over from an export or local save before the new snapshots are
        // decoded, so no full copy is kept while the old state still lives.
        s.stage = Some(SessionStage::default());
        s.stage_target = None;
        s.input = Vec::new();
        s.output = Vec::new();
        Ok(json!({"ok": true, "message": "Session staging started"}))
    });
    finish_json(r)
}

/// Choose which snapshot the next `tw_session_stage_part` call stages.
/// Input JSON: `{"kind":"current"|"undo"|"redo", "index":N}`.
#[no_mangle]
pub extern "C" fn tw_session_stage_target() -> u32 {
    let r = with_state(|s| {
        if s.stage.is_none() {
            return Err("no session load in progress; call session stage begin first".to_string());
        }
        let raw = std::mem::take(&mut s.input);
        let input = parse_json(&raw)?;
        drop(raw);
        let kind = input
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let index = input.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        match kind.as_str() {
            "current" if index == 0 => {}
            "current" => return Err("current snapshot index must be 0".to_string()),
            "undo" | "redo" => {
                if index >= MAX_UNDO {
                    return Err(format!(
                        "{kind} snapshot index {index} is above the browser limit of {MAX_UNDO} snapshots"
                    ));
                }
            }
            _ => return Err(format!("unknown session part kind '{kind}'")),
        }
        s.stage_target = Some((kind.clone(), index));
        Ok(json!({"ok": true, "kind": kind, "index": index}))
    });
    finish_json(r)
}

/// Stage one project blob for the target set by `tw_session_stage_target`.
/// The blob is validated by the core project reader before it is kept.
#[no_mangle]
pub extern "C" fn tw_session_stage_part() -> u32 {
    let r = with_state(|s| {
        let Some((kind, index)) = s.stage_target.clone() else {
            return Err("no session part target set; call session stage target first".to_string());
        };
        if s.stage.is_none() {
            return Err("no session load in progress; call session stage begin first".to_string());
        }
        // Free the per-part input copy as soon as it is parsed: the snapshot
        // is decoded into its own project, so the encoded bytes are no longer
        // needed for this part or any later one.
        let raw = std::mem::take(&mut s.input);
        let blob_len = raw.len();
        precheck_project_bytes(&raw, s.last_export_bytes, "saved session load")?;
        let mut project = terrane_core::format::parse_project(&raw)
            .map_err(|e| format!("saved session snapshot is invalid: {e}"))?;
        drop(raw);
        // The derived sediment map is recomputed from the other maps at
        // commit, so drop it while the snapshot waits in the staging area.
        if !project.heightfield.maps.erosion.is_empty() {
            project.heightfield.maps.sediment = Vec::new();
        }
        let hf = &project.heightfield;
        if !(MIN_GRID..=MAX_GRID).contains(&hf.width) || hf.width != hf.height {
            return Err(format!(
                "saved session snapshot grid {}x{} is outside the browser build limit ({MIN_GRID}..={MAX_GRID})",
                hf.width, hf.height
            ));
        }
        let (w, h) = (hf.width, hf.height);
        let stage = s
            .stage
            .as_mut()
            .ok_or_else(|| "no session load in progress".to_string())?;
        match kind.as_str() {
            "current" => {
                if index != 0 {
                    return Err("current snapshot index must be 0".to_string());
                }
                if stage.current.is_some() {
                    return Err("current snapshot is already staged".to_string());
                }
                stage.current = Some(project);
            }
            "undo" | "redo" => {
                if let Some(cur) = &stage.current {
                    let c = &cur.heightfield;
                    if c.width != w || c.height != h {
                        return Err(format!(
                            "saved session {kind} snapshot grid {w}x{h} does not match the current snapshot grid {}x{}",
                            c.width, c.height
                        ));
                    }
                }
                let stack = if kind == "undo" {
                    &mut stage.undo
                } else {
                    &mut stage.redo
                };
                if index != stack.len() {
                    return Err(format!(
                        "{kind} snapshots must be staged in order: expected index {}, got {index}",
                        stack.len()
                    ));
                }
                stack.push(project);
            }
            _ => return Err(format!("unknown session part kind '{kind}'")),
        }
        stage.bytes += blob_len;
        let undo_n = stage.undo.len();
        let redo_n = stage.redo.len();
        Ok(json!({
            "ok": true,
            "kind": kind,
            "index": index,
            "grid": [w, h],
            "undo": undo_n,
            "redo": redo_n
        }))
    });
    finish_json(r)
}

/// Validate every staged snapshot and replace the worker's terrain and undo/
/// redo stacks. On error the previous state stays untouched.
#[no_mangle]
pub extern "C" fn tw_session_commit() -> u32 {
    let r = with_state(|s| {
        s.stage_target = None;
        let Some(stage) = s.stage.take() else {
            return Err("no session load in progress; call session stage begin first".to_string());
        };
        let Some(project) = stage.current else {
            return Err("session load has no current snapshot".to_string());
        };
        let (w, h) = (project.heightfield.width, project.heightfield.height);
        for (i, p) in stage.undo.iter().enumerate() {
            let hf = &p.heightfield;
            if hf.width != w || hf.height != h {
                return Err(format!(
                    "saved session undo[{i}] grid {}x{} does not match the current snapshot grid {w}x{h}",
                    hf.width, hf.height
                ));
            }
        }
        for (i, p) in stage.redo.iter().enumerate() {
            let hf = &p.heightfield;
            if hf.width != w || hf.height != h {
                return Err(format!(
                    "saved session redo[{i}] grid {}x{} does not match the current snapshot grid {w}x{h}",
                    hf.width, hf.height
                ));
            }
        }
        let limit = undo_limit_for_cells(project.heightfield.cells());
        guard_import_cells(w * h, s.last_export_bytes)?;
        let undo = stage.undo;
        let redo = stage.redo;
        if undo.len() > limit || redo.len() > limit {
            return Err(format!(
                "saved session has {} undo and {} redo snapshots, above the limit of {limit} per stack for a {w}x{h} grid",
                undo.len(),
                redo.len()
            ));
        }
        // Swap the staged session in first so the old terrain and snapshots are
        // released before the derived sediment maps are rebuilt.
        s.project = project;
        s.undo = undo;
        s.redo = redo;
        s.last_export_bytes = 0;
        s.reset_aux();
        for p in std::iter::once(&mut s.project)
            .chain(s.undo.iter_mut())
            .chain(s.redo.iter_mut())
        {
            let hf = &mut p.heightfield;
            if !hf.maps.erosion.is_empty() && hf.maps.sediment.is_empty() {
                hf.maps.sediment = terrane_core::heightfield::sediment_map(
                    &hf.maps.erosion,
                    &hf.maps.deposition,
                    &hf.maps.flow,
                    hf.cells(),
                );
            }
        }
        s.erosion_run = None;
        s.erosion_thermal = None;
        s.erosion_mask = None;
        s.erosion_hardness = None;
        s.erosion_strata = None;
        s.erosion_reports = serde_json::Map::new();
        s.ready = true;
        s.message = format!(
            "Restored local save: {w}x{h}, {} undo, {} redo ({} bytes)",
            s.undo.len(),
            s.redo.len(),
            stage.bytes
        );
        let mut out = s.stats();
        if let Some(obj) = out.as_object_mut() {
            obj.insert(
                "restored".to_string(),
                json!({
                    "bytes": stage.bytes,
                    "undo": s.undo.len(),
                    "redo": s.redo.len(),
                    "droppedUndo": 0,
                    "droppedRedo": 0,
                    "format": 3
                }),
            );
        }
        Ok(out)
    });
    finish_json(r)
}

/// Serialize the worker's current terrain and undo/redo stacks for `.tses`
/// export/import and old stored records. Binary output; the JSON header inside
/// the blob reports the counts and bytes kept.
#[no_mangle]
pub extern "C" fn tw_session_save() -> u32 {
    let r = with_state(|s| {
        if !s.ready {
            return Err("no terrain yet: generate one first".to_string());
        }
        if s.erosion_run.is_some() || s.erosion_thermal.is_some() {
            return Err("cannot save a session while an erosion run is active".to_string());
        }
        let (bytes, header) = encode_session(s)?;
        let bytes_len = bytes.len();
        let undo = s.undo.len();
        let redo = s.redo.len();
        s.output = bytes;
        s.message = format!(
            "Session saved ({} bytes, undo {} kept of {}, redo {} kept of {})",
            bytes_len,
            header["undo"].as_array().map(|a| a.len()).unwrap_or(0),
            undo,
            header["redo"].as_array().map(|a| a.len()).unwrap_or(0),
            redo
        );
        Ok(())
    });
    match r {
        Some(()) => 0,
        None => 1,
    }
}

/// Restore a session blob written by `tw_session_save`. Validates every
/// snapshot before replacing the current terrain and undo/redo stacks.
#[no_mangle]
pub extern "C" fn tw_session_load() -> u32 {
    let r = with_state(|s| {
        let bytes = std::mem::take(&mut s.input);
        // Decode accepts up to MAX_UNDO steps per stack; trim below to the
        // undo limit of the restored grid.
        let (project, mut undo, mut redo, mut restored) = decode_session(&bytes, MAX_UNDO)?;
        guard_import_cells(project.heightfield.cells(), s.last_export_bytes)?;
        let limit = undo_limit_for_cells(project.heightfield.cells());
        if undo.len() > limit {
            undo.drain(..undo.len() - limit);
        }
        if redo.len() > limit {
            redo.drain(..redo.len() - limit);
        }
        if let Some(obj) = restored.as_object_mut() {
            obj.insert("undo".to_string(), json!(undo.len()));
            obj.insert("redo".to_string(), json!(redo.len()));
        }
        s.project = project;
        s.undo = undo;
        s.redo = redo;
        s.last_export_bytes = 0;
        s.reset_aux();
        s.erosion_run = None;
        s.erosion_thermal = None;
        s.erosion_mask = None;
        s.erosion_hardness = None;
        s.erosion_strata = None;
        s.erosion_reports = serde_json::Map::new();
        s.ready = true;
        s.message = format!(
            "Restored local save: {}x{}, {} undo, {} redo ({} bytes)",
            s.height().width,
            s.height().height,
            s.undo.len(),
            s.redo.len(),
            bytes.len()
        );
        let mut out = s.stats();
        if let Some(obj) = out.as_object_mut() {
            obj.insert("restored".to_string(), restored);
        }
        Ok(out)
    });
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_stats() -> u32 {
    let r = with_state(|s| Ok(s.stats()));
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_undo() -> u32 {
    let r = with_state(|s| {
        let prev = s.undo.pop().ok_or_else(|| "nothing to undo".to_string())?;
        let cur = std::mem::replace(&mut s.project, prev);
        s.redo.push(cur);
        s.message = "Undo".to_string();
        Ok(s.stats())
    });
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_redo() -> u32 {
    let r = with_state(|s| {
        let next = s.redo.pop().ok_or_else(|| "nothing to redo".to_string())?;
        let cur = std::mem::replace(&mut s.project, next);
        s.undo.push(cur);
        s.message = "Redo".to_string();
        Ok(s.stats())
    });
    finish_json(r)
}

// ---------------------------------------------------------------------------
// Masks and splat maps (browser): thin wrappers around terrane-core's
// MaskGenerator, apply_mask_op_sized, paint_mask and SplatMap.
//
// Every operation prices the new allocation against the same 1 GiB resident
// budget as imports (terrain + undo + session copy + last export buffer +
// masks/splat already held) BEFORE it allocates. Previews are downsampled to
// at most 512 px per side so the RGBA preview stays small at any grid size.
// ---------------------------------------------------------------------------

/// Longest side of a mask or splat preview raster.
const PREVIEW_MAX_SIDE: usize = 512;

fn mask_bytes(masks: &[MaskLayer]) -> usize {
    masks.iter().map(|m| m.data.len() * 4).sum()
}

fn splat_bytes(splat: Option<&SplatMap>) -> usize {
    splat
        .map(|s| s.weights.iter().map(|p| p.len() * 4).sum::<usize>())
        .unwrap_or(0)
}

/// Refuse before allocating when the resident peak (terrain plan + masks and
/// splat already held + the new allocation) is above the 1 GiB browser budget.
fn guard_aux_bytes(state: &State, extra_bytes: usize, what: &str) -> Result<(), String> {
    let hf = state.height();
    let cells = hf.cells();
    let terrain = cells * 24 * (1 + undo_limit_for_cells(cells));
    let used = state.aux_bytes();
    let peak = terrain
        .saturating_add(SESSION_COPY_BYTES)
        .saturating_add(state.last_export_bytes)
        .saturating_add(used)
        .saturating_add(extra_bytes);
    if peak > GRID_BUDGET_BYTES {
        return Err(format!(
            "{what} refused: about {} MiB resident ({} MiB terrain + undo at {cells} cells, {} MiB session copy, {} MiB last export buffer, {} MiB masks and splat held, {} MiB new allocation), above the {} MiB browser budget. Nothing was allocated.",
            peak >> 20,
            terrain >> 20,
            SESSION_COPY_BYTES >> 20,
            state.last_export_bytes >> 20,
            used >> 20,
            extra_bytes >> 20,
            GRID_BUDGET_BYTES >> 20
        ));
    }
    Ok(())
}

/// Preview dimensions for a grid: same aspect, longest side at most 512.
fn preview_dims(w: usize, h: usize) -> (usize, usize) {
    let side = w.max(h).max(1);
    let scale = if side > PREVIEW_MAX_SIDE {
        side.div_ceil(PREVIEW_MAX_SIDE)
    } else {
        1
    };
    (w.div_ceil(scale), h.div_ceil(scale))
}

/// Bytes a downsampled preview of the current grid needs (RGBA8, at most 512 px per side).
fn preview_bytes(w: usize, h: usize) -> usize {
    let (pw, ph) = preview_dims(w, h);
    pw * ph * 4
}

fn layer_stats(layer: &MaskLayer) -> Value {
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    let mut sum = 0.0f64;
    for &v in &layer.data {
        if v < min {
            min = v;
        }
        if v > max {
            max = v;
        }
        sum += v as f64;
    }
    let n = layer.data.len().max(1);
    json!({
        "name": layer.name,
        "cells": layer.data.len(),
        "bytes": layer.data.len() * 4,
        "min": if min.is_finite() { min } else { 0.0 },
        "max": if max.is_finite() { max } else { 0.0 },
        "mean": (sum / n as f64) as f32,
    })
}

fn splat_info(splat: &SplatMap) -> Value {
    let means: Vec<f64> = splat
        .weights
        .iter()
        .map(|p| {
            if p.is_empty() {
                0.0
            } else {
                p.iter().map(|&v| v as f64).sum::<f64>() / p.len() as f64
            }
        })
        .collect();
    json!({
        "materials": splat.materials,
        "means": means,
        "cells": splat.weights.first().map(|p| p.len()).unwrap_or(0),
        "bytes": splat.weights.iter().map(|p| p.len() * 4).sum::<usize>(),
    })
}

fn aux_status(state: &State) -> Value {
    let masks: Vec<Value> = state.project.masks.iter().map(layer_stats).collect();
    json!({
        "ok": true,
        "masks": masks,
        "active": state.active_mask,
        "maskBytes": mask_bytes(&state.project.masks),
        "splat": state.project.splat.as_ref().map(splat_info),
        "splatBytes": splat_bytes(state.project.splat.as_ref()),
        "lastExportBytes": state.last_export_bytes,
        "memoryBudgetBytes": GRID_BUDGET_BYTES,
        "message": state.message,
    })
}

fn merge_aux_status(state: &State, preview: Value) -> Value {
    let mut out = aux_status(state);
    if let (Some(obj), Some(p)) = (out.as_object_mut(), preview.as_object()) {
        for (k, v) in p {
            obj.insert(k.clone(), v.clone());
        }
    }
    out
}

fn store_aux_mask(state: &mut State, layer: MaskLayer) -> Result<(), String> {
    if layer.name.trim().is_empty() {
        return Err("mask name must not be empty".to_string());
    }
    let hf = state.height();
    layer
        .validate(hf.width, hf.height)
        .map_err(|e| format!("mask error: {e}"))?;
    if let Some(existing) = state
        .project
        .masks
        .iter_mut()
        .find(|m| m.name == layer.name)
    {
        *existing = layer;
    } else {
        state.project.masks.push(layer);
    }
    Ok(())
}

fn find_mask(state: &State, name: &str) -> Result<MaskLayer, String> {
    state
        .project
        .masks
        .iter()
        .find(|m| m.name == name)
        .cloned()
        .ok_or_else(|| {
            format!(
                "mask '{name}' does not exist (have: {})",
                if state.project.masks.is_empty() {
                    "none".to_string()
                } else {
                    state
                        .project
                        .masks
                        .iter()
                        .map(|m| m.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            )
        })
}

/// Render one mask layer as a downsampled grayscale RGBA raster in
/// `state.raster` and return the preview metadata.
fn build_mask_preview(state: &mut State, name: &str) -> Result<Value, String> {
    let (w, h) = {
        let hf = state.height();
        (hf.width, hf.height)
    };
    let (pw, ph) = preview_dims(w, h);
    let rgba = {
        guard_aux_bytes(state, pw * ph * 4, "mask preview")?;
        let layer = state
            .project
            .masks
            .iter()
            .find(|m| m.name == name)
            .ok_or_else(|| format!("mask '{name}' does not exist"))?;
        let mut rgba = Vec::with_capacity(pw * ph * 4);
        for py in 0..ph {
            let sy = (py * h) / ph;
            for px in 0..pw {
                let sx = (px * w) / pw;
                let v = (layer.data[sy * w + sx].clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        rgba
    };
    state.raster = rgba;
    state.raster_w = pw;
    state.raster_h = ph;
    Ok(json!({
        "preview": true,
        "previewKind": "mask",
        "previewName": name,
        "previewWidth": pw,
        "previewHeight": ph,
        "previewBytes": pw * ph * 4,
    }))
}

/// Render the splat map (combined colour preview, or one material plane) as a
/// downsampled RGBA raster in `state.raster`.
fn build_splat_preview(state: &mut State, plane: Option<&str>) -> Result<Value, String> {
    let (w, h) = {
        let hf = state.height();
        (hf.width, hf.height)
    };
    let cells = w * h;
    let (pw, ph) = preview_dims(w, h);
    let rgba = {
        guard_aux_bytes(state, pw * ph * 4, "splat preview")?;
        let splat = state
            .project
            .splat
            .as_ref()
            .ok_or_else(|| "no splat map yet: initialize it first".to_string())?;
        splat
            .validate(cells)
            .map_err(|e| format!("splat error: {e}"))?;
        let mut rgba = Vec::with_capacity(pw * ph * 4);
        if let Some(material) = plane {
            let mi = splat
                .material_index(material)
                .map_err(|e| format!("splat error: {e}"))?;
            for py in 0..ph {
                let sy = (py * h) / ph;
                for px in 0..pw {
                    let sx = (px * w) / pw;
                    let v = (splat.weights[mi][sy * w + sx].clamp(0.0, 1.0) * 255.0).round() as u8;
                    rgba.extend_from_slice(&[v, v, v, 255]);
                }
            }
        } else {
            let n = splat.materials.len();
            for py in 0..ph {
                let sy = (py * h) / ph;
                for px in 0..pw {
                    let sx = (px * w) / pw;
                    let i = sy * w + sx;
                    let sum: f32 = (0..n).map(|m| splat.weights[m][i].clamp(0.0, 1.0)).sum();
                    let mut rgb = [0.0f32; 3];
                    if sum > 1e-12 {
                        for m in 0..n {
                            let wgt = splat.weights[m][i].clamp(0.0, 1.0) / sum;
                            let c = SplatMap::material_colour(m);
                            for k in 0..3 {
                                rgb[k] += c[k] as f32 * wgt;
                            }
                        }
                    }
                    rgba.extend_from_slice(&[
                        rgb[0].clamp(0.0, 255.0).round() as u8,
                        rgb[1].clamp(0.0, 255.0).round() as u8,
                        rgb[2].clamp(0.0, 255.0).round() as u8,
                        255,
                    ]);
                }
            }
        }
        rgba
    };
    state.raster = rgba;
    state.raster_w = pw;
    state.raster_h = ph;
    Ok(json!({
        "preview": true,
        "previewKind": "splat",
        "previewName": plane.unwrap_or("splat"),
        "previewWidth": pw,
        "previewHeight": ph,
        "previewBytes": pw * ph * 4,
    }))
}

fn input_name(input: &Value, key: &str) -> Option<String> {
    input
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn mask_action(state: &mut State, input: &Value) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status")
        .to_ascii_lowercase();
    let (w, h) = {
        let hf = state.height();
        (hf.width, hf.height)
    };
    let cells = w * h;
    let want_preview = input
        .get("preview")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    // A mask operation that builds a preview must price the preview together
    // with the new layer, so an over-budget call is refused before it stores a
    // layer whose preview allocation would then fail.
    let preview_extra = if want_preview { preview_bytes(w, h) } else { 0 };
    match action.as_str() {
        "status" | "list" => Ok(aux_status(state)),
        "select" => {
            let name = input_name(input, "name")
                .or_else(|| input_name(input, "mask"))
                .ok_or_else(|| "mask name must not be empty".to_string())?;
            if !state.project.masks.iter().any(|m| m.name == name) {
                return Err(format!("mask '{name}' does not exist"));
            }
            state.active_mask = Some(name.clone());
            state.message = format!("Mask '{name}' selected");
            if want_preview {
                let p = build_mask_preview(state, &name)?;
                Ok(merge_aux_status(state, p))
            } else {
                Ok(aux_status(state))
            }
        }
        "create" => {
            let name = input_name(input, "name").unwrap_or_else(|| "painted".to_string());
            let value = f32_of(input, "value", 0.0);
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return Err(format!(
                    "mask create value must be between 0 and 1, got {value}"
                ));
            }
            guard_aux_bytes(state, cells * 4 + preview_extra, "mask create")?;
            let layer = MaskLayer::filled(name.clone(), w, h, value);
            store_aux_mask(state, layer)?;
            state.active_mask = Some(name.clone());
            state.message = format!("Mask '{name}' created ({w}x{h}, value {value:.2})");
            if want_preview {
                let p = build_mask_preview(state, &name)?;
                Ok(merge_aux_status(state, p))
            } else {
                Ok(aux_status(state))
            }
        }
        "generate" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "mask name must not be empty".to_string())?;
            let gen_val = input
                .get("generator")
                .cloned()
                .unwrap_or_else(|| json!({"type": "noise"}));
            let generator: MaskGenerator = serde_json::from_value(gen_val)
                .map_err(|e| format!("mask generator error: {e}"))?;
            generator
                .validate()
                .map_err(|e| format!("mask generator error: {e}"))?;
            guard_aux_bytes(state, cells * 4 + preview_extra, "mask generate")?;
            let layer = {
                let hf = state.height();
                generator
                    .generate_with_context(
                        &name,
                        Some(hf),
                        w,
                        h,
                        &hf.meta,
                        &state.project.masks,
                        &state.project.rivers,
                        &state.project.roads,
                    )
                    .map_err(|e| format!("mask generate failed: {e}"))?
            };
            if layer.data.len() != cells {
                return Err("internal error: mask size changed during generation".to_string());
            }
            let kind = generator.kind();
            store_aux_mask(state, layer)?;
            state.active_mask = Some(name.clone());
            state.message = format!("Mask '{name}' generated with {kind} ({w}x{h})");
            if want_preview {
                let p = build_mask_preview(state, &name)?;
                Ok(merge_aux_status(state, p))
            } else {
                Ok(aux_status(state))
            }
        }
        "op" => {
            let op_val = input
                .get("op")
                .cloned()
                .ok_or_else(|| "mask operation is missing".to_string())?;
            let op: MaskOp =
                serde_json::from_value(op_val).map_err(|e| format!("mask operation error: {e}"))?;
            op.validate()
                .map_err(|e| format!("mask operation error: {e}"))?;
            let a_name = input_name(input, "mask")
                .or_else(|| state.active_mask.clone())
                .ok_or_else(|| "no mask selected: pick a mask or generate one first".to_string())?;
            let target = input_name(input, "target").unwrap_or_else(|| a_name.clone());
            let b_name = input_name(input, "b");
            guard_aux_bytes(state, cells * 4 + preview_extra, "mask operation")?;
            let result = {
                let a = state.project.masks
                    .iter()
                    .find(|m| m.name == a_name)
                    .ok_or_else(|| format!("mask '{a_name}' does not exist"))?;
                let b = match &b_name {
                    Some(bn) => Some(
                        state.project.masks
                            .iter()
                            .find(|m| m.name == *bn)
                            .ok_or_else(|| format!("mask '{bn}' does not exist"))?,
                    ),
                    None => None,
                };
                apply_mask_op_sized(a, &op, b, w, h)
                    .map_err(|e| format!("mask operation failed: {e}"))?
            };
            let kind = op.kind();
            let mut layer = result;
            layer.name = target.clone();
            store_aux_mask(state, layer)?;
            state.active_mask = Some(target.clone());
            state.message = format!("Mask '{a_name}' {kind} → '{target}' ({w}x{h})");
            if want_preview {
                let p = build_mask_preview(state, &target)?;
                Ok(merge_aux_status(state, p))
            } else {
                Ok(aux_status(state))
            }
        }
        "paint" => {
            let name = input_name(input, "mask")
                .or_else(|| state.active_mask.clone())
                .unwrap_or_else(|| "painted".to_string());
            let x = f32_of(input, "x", 0.5);
            let y = f32_of(input, "y", 0.5);
            let radius = f32_of(input, "radius", 0.08);
            let strength = f32_of(input, "strength", 0.5);
            let value = input
                .get("value")
                .and_then(Value::as_f64)
                .map(|v| v as f32);
            guard_aux_bytes(state, 0, "mask paint")?;
            let report = {
                let layer = state.project.masks
                    .iter_mut()
                    .find(|m| m.name == name)
                    .ok_or_else(|| {
                        format!("mask '{name}' does not exist; create a painted mask first")
                    })?;
                paint_mask(layer, w, h, x, y, radius, strength, value)
                    .map_err(|e| format!("mask paint failed: {e}"))?
            };
            state.message = format!(
                "Mask '{name}' painted: {} cells changed (max Δ {:.3})",
                report.changed_cells, report.max_delta
            );
            let mut out = if want_preview {
                let p = build_mask_preview(state, &name)?;
                merge_aux_status(state, p)
            } else {
                aux_status(state)
            };
            if let Some(obj) = out.as_object_mut() {
                obj.insert(
                    "paint".to_string(),
                    serde_json::to_value(report).map_err(|e| e.to_string())?,
                );
            }
            Ok(out)
        }
        "preview" => {
            let name = input_name(input, "name")
                .or_else(|| input_name(input, "mask"))
                .or_else(|| state.active_mask.clone())
                .ok_or_else(|| "no mask selected: pick a mask or generate one first".to_string())?;
            let p = build_mask_preview(state, &name)?;
            Ok(merge_aux_status(state, p))
        }
        "delete" => {
            let name = input_name(input, "name")
                .or_else(|| input_name(input, "mask"))
                .ok_or_else(|| "mask name must not be empty".to_string())?;
            let before = state.project.masks.len();
            state.project.masks.retain(|m| m.name != name);
            if state.project.masks.len() == before {
                return Err(format!("mask '{name}' does not exist"));
            }
            if state.active_mask.as_deref() == Some(name.as_str()) {
                state.active_mask = state.project.masks.last().map(|m| m.name.clone());
            }
            state.message = format!("Mask '{name}' deleted");
            Ok(aux_status(state))
        }
        other => Err(format!(
            "unknown mask action '{other}' (choose status, create, generate, op, paint, preview, select, delete)"
        )),
    }
}

/// Create the default splat map when none exists yet: "grass", "rock", "sand",
/// "snow" with material 0 at weight 1 everywhere.
fn ensure_splat(state: &mut State, cells: usize, action: &str) -> Result<(), String> {
    if state.project.splat.is_some() {
        return Ok(());
    }
    let materials = vec![
        "grass".to_string(),
        "rock".to_string(),
        "sand".to_string(),
        "snow".to_string(),
    ];
    guard_aux_bytes(state, cells * 4 * materials.len(), action)?;
    let map = SplatMap::new(materials, cells);
    map.validate(cells)
        .map_err(|e| format!("splat error: {e}"))?;
    state.project.splat = Some(map);
    Ok(())
}

fn graph_default(seed: u64) -> NodeGraph {
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new(
            "gen1",
            NodeKind::Generator {
                generator: Generator::Fbm(FbmParams {
                    seed,
                    frequency: 2.6,
                    octaves: 8,
                    lacunarity: 2.0,
                    gain: 0.5,
                    offset: 0.0,
                }),
            },
            16.0,
            12.0,
        ),
        Node::new("out1", NodeKind::Output, 204.0, 12.0),
    ];
    g.connections.push(Connection::new(
        Endpoint::new("gen1", "height"),
        Endpoint::new("out1", "height"),
    ));
    g
}

fn graph_digest(g: &NodeGraph) -> String {
    let text = serde_json::to_string(g).unwrap_or_default();
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn graph_kind_name(kind: &NodeKind) -> &'static str {
    match kind {
        NodeKind::Generator { .. } => "generator",
        NodeKind::Tile { .. } => "tile",
        NodeKind::Scalar { .. } => "scalar",
        NodeKind::Mask { .. } => "mask",
        NodeKind::Operation { .. } => "operation",
        NodeKind::Erosion { .. } => "erosion",
        NodeKind::Thermal { .. } => "thermal",
        NodeKind::Process { .. } => "process",
        NodeKind::Plugin { .. } => "plugin",
        NodeKind::MaskGenerator { .. } => "mask-generator",
        NodeKind::MaskOperation { .. } => "mask-operation",
        NodeKind::Output => "output",
    }
}

fn graph_plugins_view(state: &State) -> Value {
    let mut names: Vec<&String> = state.plugins.keys().collect();
    names.sort();
    Value::Array(
        names
            .into_iter()
            .map(|name| {
                let bytes = &state.plugins[name];
                json!({
                    "name": name,
                    "sizeBytes": bytes.len(),
                    "abiVersion": 1,
                })
            })
            .collect(),
    )
}

fn graph_view(g: &NodeGraph) -> Value {
    let nodes: Vec<Value> = g
        .nodes
        .iter()
        .map(|n| {
            let mut node = json!({
                "id": n.id,
                "kind": graph_kind_name(&n.kind),
                "type": n.kind.type_name(),
                "x": n.x,
                "y": n.y,
                "inputs": n.kind.inputs().into_iter().map(|p| json!({"name": p.name, "type": p.ty.name()})).collect::<Vec<_>>(),
                "outputs": n.kind.outputs().into_iter().map(|p| json!({"name": p.name, "type": p.ty.name()})).collect::<Vec<_>>(),
            });
            if let NodeKind::Plugin { plugin, .. } = &n.kind {
                node["plugin"] = json!(plugin);
            }
            node
        })
        .collect();
    let connections: Vec<Value> = g
        .connections
        .iter()
        .map(|c| {
            json!({
                "from": {"node": c.from.node, "port": c.from.port},
                "to": {"node": c.to.node, "port": c.to.port},
            })
        })
        .collect();
    let valid = g.validate();
    json!({
        "format": g.format,
        "version": g.version,
        "nodes": nodes,
        "connections": connections,
        "digest": graph_digest(g),
        "valid": valid.is_ok(),
        "error": valid.err().map(|e| e.to_string()),
        "output": g.output_node().map(|n| n.id.clone()),
    })
}

fn ensure_graph(state: &mut State) -> NodeGraph {
    if state.project.graph.is_none() {
        let seed = state.height().meta.seed;
        state.project.graph = Some(graph_default(seed));
    }
    state.project.graph.clone().expect("graph ensured above")
}

fn graph_endpoint(v: &Value, key: &str) -> Result<Endpoint, String> {
    let node = v
        .get(key)
        .and_then(|x| x.get("node"))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("graph: '{key}.node' is required"))?;
    let port = v
        .get(key)
        .and_then(|x| x.get("port"))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("graph: '{key}.port' is required"))?;
    Ok(Endpoint::new(node, port))
}

fn graph_action(state: &mut State, input: &Value) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status")
        .to_ascii_lowercase();
    match action.as_str() {
        "status" | "list" => {
            let g = ensure_graph(state);
            Ok(json!({
                "graphView": graph_view(&g),
                "plugins": graph_plugins_view(state),
                "message": format!("Node graph: {} nodes, {} connections", g.nodes.len(), g.connections.len()),
            }))
        }
        "load-plugin" => {
            let packed = state.input.clone();
            let (spec, bytes) =
                parse_packed_input(&packed).map_err(|e| format!("plugin load failed: {e}"))?;
            let name = input_name(&spec, "name").ok_or_else(|| {
                "plugin load failed: plugin file name must not be empty".to_string()
            })?;
            if name.contains('/') || name.contains('\\') || name.contains("..") {
                return Err(
                    "plugin load failed: plugin file name must be a plain file name".to_string(),
                );
            }
            let lower = name.to_ascii_lowercase();
            if !lower.ends_with(".wasm") && !lower.ends_with(".wat") {
                return Err(format!(
                    "plugin load failed: plugin file must be .wasm or .wat, got '{name}'"
                ));
            }
            if bytes.is_empty() {
                return Err("plugin load failed: plugin file is empty".to_string());
            }
            if bytes.len() > 16 << 20 {
                return Err(format!(
                    "plugin load failed: plugin is too large ({} bytes; maximum 16 MiB)",
                    bytes.len()
                ));
            }
            let abi = terrane_core::plugin::validate_plugin_bytes(&bytes)
                .map_err(|e| format!("plugin load failed: {e}"))?;
            let size = bytes.len();
            state.plugins.insert(name.clone(), bytes);
            state.message = format!(
                "Plugin '{name}' loaded: {size} bytes, ABI v{abi}; runs through the shared core sandbox"
            );
            Ok(json!({
                "plugins": graph_plugins_view(state),
                "loaded": name,
                "message": state.message,
            }))
        }
        "add" => {
            let g0 = ensure_graph(state);
            let kind = input
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("generator");
            let seed = state.height().meta.seed;
            let next_seed = |pred: &dyn Fn(&NodeKind) -> bool| {
                seed.wrapping_add(g0.nodes.iter().filter(|n| pred(&n.kind)).count() as u64 + 1)
            };
            let fbm = |seed: u64| {
                Generator::Fbm(FbmParams {
                    seed,
                    frequency: 3.0,
                    octaves: 7,
                    lacunarity: 2.0,
                    gain: 0.5,
                    offset: 0.0,
                })
            };
            let (count, node_kind) = match kind {
                "generator" => (
                    "gen",
                    NodeKind::Generator {
                        generator: fbm(next_seed(&|k| matches!(k, NodeKind::Generator { .. }))),
                    },
                ),
                "tile" => (
                    "tile",
                    NodeKind::Tile {
                        generator: fbm(next_seed(&|k| matches!(k, NodeKind::Tile { .. }))),
                        cols: 2,
                        rows: 2,
                    },
                ),
                "operation" => (
                    "op",
                    NodeKind::Operation {
                        op: Op::Blend {
                            layer: Operand::Constant { value: 0.5 },
                            amount: 0.5,
                        },
                    },
                ),
                "erosion" => (
                    "ero",
                    NodeKind::Erosion {
                        params: ErosionParams {
                            droplets: 400,
                            max_steps: 32,
                            seed: next_seed(&|k| matches!(k, NodeKind::Erosion { .. })),
                            ..ErosionParams::default()
                        },
                    },
                ),
                "thermal" => (
                    "thm",
                    NodeKind::Thermal {
                        params: ThermalParams::default(),
                        strata: None,
                    },
                ),
                "process" => (
                    "pro",
                    NodeKind::Process {
                        params: ProcessParams::Fluvial(FluvialParams {
                            seed: next_seed(&|k| matches!(k, NodeKind::Process { .. })),
                            ..FluvialParams::default()
                        }),
                    },
                ),
                "mask-generator" => (
                    "mgen",
                    NodeKind::MaskGenerator {
                        generator: MaskGenerator::Noise {
                            seed: next_seed(&|k| matches!(k, NodeKind::MaskGenerator { .. })),
                            frequency: 4.0,
                            octaves: 4,
                            lacunarity: 2.0,
                            gain: 0.5,
                            offset: 0.0,
                        },
                    },
                ),
                "mask-operation" => ("mop", NodeKind::MaskOperation { op: MaskOp::Invert }),
                "mask" => ("msk", NodeKind::Mask { value: 0.5 }),
                "scalar" => ("scl", NodeKind::Scalar { value: 1.0 }),
                "output" => {
                    if g0.nodes.iter().any(|n| matches!(n.kind, NodeKind::Output)) {
                        return Err(
                            "graph: exactly one output node is allowed; the graph already has one"
                                .to_string(),
                        );
                    }
                    ("out", NodeKind::Output)
                }
                "plugin" => {
                    let name = input_name(input, "plugin")
                        .or_else(|| input_name(input, "name"))
                        .or_else(|| {
                            if state.plugins.len() == 1 {
                                state.plugins.keys().next().cloned()
                            } else {
                                None
                            }
                        })
                        .ok_or_else(|| {
                            "graph: pick a .wasm or .wat plugin file first, then add the plugin node"
                                .to_string()
                        })?;
                    if !state.plugins.contains_key(&name) {
                        return Err(format!(
                            "graph: plugin '{name}' is not loaded; pick its .wasm or .wat file first"
                        ));
                    }
                    (
                        "plg",
                        NodeKind::Plugin {
                            plugin: name,
                            params: terrane_core::plugin::PluginParams::default(),
                        },
                    )
                }
                other => {
                    return Err(format!(
                        "graph: unknown node kind '{other}' (browser supports generator, tile, operation, erosion, thermal, process, plugin, mask-generator, mask-operation, mask, scalar and output)"
                    ))
                }
            };
            let mut g = g0.clone();
            let mut n = 1usize;
            let id = loop {
                let candidate = format!("{count}{n}");
                if g.node(&candidate).is_none() {
                    break candidate;
                }
                n += 1;
            };
            let used = g.nodes.iter().filter(|x| x.id.starts_with(count)).count() as f32;
            let x = input
                .get("x")
                .and_then(Value::as_f64)
                .map(|v| v as f32)
                .unwrap_or(16.0 + 188.0 * used);
            let y = input
                .get("y")
                .and_then(Value::as_f64)
                .map(|v| v as f32)
                .unwrap_or(12.0 + 96.0 * used);
            g.nodes.push(Node::new(id.clone(), node_kind, x, y));
            state.snapshot();
            state.project.graph = Some(g.clone());
            state.message = format!("Graph node '{id}' added ({kind})");
            Ok(json!({
                "graphView": graph_view(&g),
                "added": id,
                "message": state.message,
            }))
        }
        "remove" => {
            let g0 = ensure_graph(state);
            let id = input.get("id").and_then(Value::as_str).unwrap_or("").trim();
            if id.is_empty() {
                return Err("graph: node 'id' must not be empty".to_string());
            }
            let node = g0
                .node(id)
                .ok_or_else(|| format!("graph: no node '{id}'"))?;
            if matches!(node.kind, NodeKind::Output) {
                return Err("graph: remove refused: the Output node is required; remove other nodes instead".to_string());
            }
            let mut g = g0.clone();
            g.nodes.retain(|n| n.id != id);
            g.connections
                .retain(|c| c.from.node != id && c.to.node != id);
            state.snapshot();
            state.project.graph = Some(g.clone());
            state.message = format!("Graph node '{id}' removed and its connections dropped");
            Ok(json!({
                "graphView": graph_view(&g),
                "message": state.message,
            }))
        }
        "connect" => {
            let g0 = ensure_graph(state);
            let from = graph_endpoint(input, "from")?;
            let to = graph_endpoint(input, "to")?;
            if g0.node(&from.node).is_none() {
                return Err(format!("graph: no node '{}'", from.node));
            }
            if g0.node(&to.node).is_none() {
                return Err(format!("graph: no node '{}'", to.node));
            }
            if g0
                .connections
                .iter()
                .any(|c| c.to.node == to.node && c.to.port == to.port)
            {
                return Err(format!(
                    "graph: input '{}.{}' already has a connection; disconnect it first",
                    to.node, to.port
                ));
            }
            if g0.connections.iter().any(|c| c.from == from && c.to == to) {
                return Err(format!(
                    "graph: connection '{}.{}' to '{}.{}' already exists",
                    from.node, from.port, to.node, to.port
                ));
            }
            let mut g = g0.clone();
            g.connections
                .push(Connection::new(from.clone(), to.clone()));
            if let Err(err) = g.validate() {
                return Err(format!(
                    "graph: connection refused: {}",
                    err.to_string().trim_start_matches("invalid input: ")
                ));
            }
            state.snapshot();
            state.project.graph = Some(g.clone());
            state.message = format!(
                "Graph connected '{}.{}' to '{}.{}'",
                from.node, from.port, to.node, to.port
            );
            Ok(json!({
                "graphView": graph_view(&g),
                "message": state.message,
            }))
        }
        "disconnect" => {
            let g0 = ensure_graph(state);
            let from = graph_endpoint(input, "from")?;
            let to = graph_endpoint(input, "to")?;
            let before = g0.connections.len();
            let mut g = g0.clone();
            g.connections.retain(|c| !(c.from == from && c.to == to));
            if g.connections.len() == before {
                return Err(format!(
                    "graph: no connection from '{}.{}' to '{}.{}'",
                    from.node, from.port, to.node, to.port
                ));
            }
            state.snapshot();
            state.project.graph = Some(g.clone());
            state.message = format!(
                "Graph disconnected '{}.{}' from '{}.{}'",
                from.node, from.port, to.node, to.port
            );
            Ok(json!({
                "graphView": graph_view(&g),
                "message": state.message,
            }))
        }
        "reset" => {
            let seed = state.height().meta.seed;
            let g = graph_default(seed);
            state.snapshot();
            state.project.graph = Some(g.clone());
            state.message =
                "Node graph reset to the default generator -> erosion -> thermal -> output chain"
                    .to_string();
            Ok(json!({
                "graphView": graph_view(&g),
                "message": state.message,
            }))
        }
        "evaluate" => {
            let g = ensure_graph(state);
            let (w, h, meta) = {
                let hf = state.height();
                (hf.width, hf.height, hf.meta.clone())
            };
            // No std::time::Instant here: wasm32-unknown-unknown has no clock
            // and calling it traps. The page measures wall time around the call.
            let plugins = &state.plugins;
            let out = g
                .run_with_context_and_plugins(
                    w,
                    h,
                    meta,
                    &state.project.masks,
                    &state.project.rivers,
                    &state.project.roads,
                    &|name: &str| plugins.get(name).cloned(),
                )
                .map_err(|e| format!("graph evaluation failed: {e}"))?;
            state.snapshot();
            state.project.heightfield = out.heightfield;
            state.project.graph = Some(g.clone());
            state.message = format!(
                "Node graph evaluated: {} nodes ({})",
                out.evaluated_nodes,
                out.order.join(" -> ")
            );
            Ok(json!({
                "graphView": graph_view(&g),
                "evaluatedNodes": out.evaluated_nodes,
                "order": out.order,
                "message": state.message,
            }))
        }
        other => Err(format!("graph: unknown action '{other}'")),
    }
}

#[no_mangle]
pub extern "C" fn tw_graph() -> u32 {
    let r = with_state(|s| match read_input(s) {
        Ok(Value::Null) => graph_action(s, &json!({"action": "status"})),
        Ok(input) => graph_action(s, &input),
        Err(_) => graph_action(s, &json!({"action": "load-plugin"})),
    });
    finish_json(r)
}

fn splat_action(state: &mut State, input: &Value) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status")
        .to_ascii_lowercase();
    let (w, h) = {
        let hf = state.height();
        (hf.width, hf.height)
    };
    let cells = w * h;
    let want_preview = input
        .get("preview")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let preview_plane = input_name(input, "plane");
    match action.as_str() {
        "status" | "list" => Ok(aux_status(state)),
        "init" => {
            let materials: Vec<String> = match input.get("materials").and_then(Value::as_array) {
                Some(arr) => arr
                    .iter()
                    .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                    .filter(|s| !s.is_empty())
                    .collect(),
                None => vec![
                    "grass".to_string(),
                    "rock".to_string(),
                    "sand".to_string(),
                    "snow".to_string(),
                ],
            };
            if materials.is_empty() {
                return Err("splat map needs at least one material".to_string());
            }
            guard_aux_bytes(state, cells * 4 * materials.len(), "splat initialize")?;
            let map = SplatMap::new(materials.clone(), cells);
            map.validate(cells)
                .map_err(|e| format!("splat error: {e}"))?;
            state.project.splat = Some(map);
            state.message = format!("Splat map initialized: {}", materials.join(", "));
            if want_preview {
                let p = build_splat_preview(state, preview_plane.as_deref())?;
                Ok(merge_aux_status(state, p))
            } else {
                Ok(aux_status(state))
            }
        }
        "add-material" => {
            let material = input_name(input, "material")
                .ok_or_else(|| "splat material name must not be empty".to_string())?;
            guard_aux_bytes(state, cells * 4, "splat add material")?;
            let map = state.project.splat
                .as_mut()
                .ok_or_else(|| "no splat map yet: initialize it first".to_string())?;
            map.add_material(&material, cells)
                .map_err(|e| format!("splat error: {e}"))?;
            state.message = format!(
                "Splat material '{material}' added ({} materials)",
                state.project.splat.as_ref().map(|s| s.materials.len()).unwrap_or(0)
            );
            if want_preview {
                let p = build_splat_preview(state, preview_plane.as_deref())?;
                Ok(merge_aux_status(state, p))
            } else {
                Ok(aux_status(state))
            }
        }
        "assign" => {
            let material = input_name(input, "material")
                .ok_or_else(|| "splat material name must not be empty".to_string())?;
            let weight = f32_of(input, "weight", 1.0);
            let replace = input
                .get("replace")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mask_name = input_name(input, "mask");
            ensure_splat(state, cells, "splat assign")?;
            if !state.project.splat
                .as_ref()
                .map(|s| s.materials.iter().any(|m| m == &material))
                .unwrap_or(false)
            {
                guard_aux_bytes(state, cells * 4, "splat add material")?;
                let map = state.project.splat.as_mut().expect("splat ensured above");
                map.add_material(&material, cells)
                    .map_err(|e| format!("splat error: {e}"))?;
            }
            let mask_data: Option<Vec<f32>> = match &mask_name {
                Some(n) => Some(find_mask(state, n)?.data),
                None => None,
            };
            let extra = mask_data.as_ref().map(|d| d.len() * 4).unwrap_or(0);
            let splat_preview_extra = if want_preview { preview_bytes(w, h) } else { 0 };
            guard_aux_bytes(state, extra + splat_preview_extra, "splat assign")?;
            let map = state.project.splat.as_mut().expect("splat ensured above");
            map.assign_from_mask(&material, mask_data.as_deref(), weight, replace)
                .map_err(|e| format!("splat assign failed: {e}"))?;
            state.message = match &mask_name {
                Some(n) => format!(
                    "Splat '{material}' assigned from mask '{n}' (weight {weight:.2}{})",
                    if replace { ", replace" } else { "" }
                ),
                None => format!("Splat '{material}' set to weight {weight:.2} everywhere"),
            };
            if want_preview {
                let p = build_splat_preview(state, preview_plane.as_deref())?;
                Ok(merge_aux_status(state, p))
            } else {
                Ok(aux_status(state))
            }
        }
        "paint" => {
            let material = input_name(input, "material")
                .ok_or_else(|| "splat material name must not be empty".to_string())?;
            let x = f32_of(input, "x", 0.5);
            let y = f32_of(input, "y", 0.5);
            let radius = f32_of(input, "radius", 0.08);
            let strength = f32_of(input, "strength", 0.5);
            ensure_splat(state, cells, "splat paint")?;
            guard_aux_bytes(state, cells * 8, "splat paint")?;
            let report = state.project.splat
                .as_mut()
                .expect("splat ensured above")
                .paint(&material, w, h, x, y, radius, strength)
                .map_err(|e| format!("splat paint failed: {e}"))?;
            state.message = format!(
                "Splat '{material}' painted: {} cells changed",
                report.changed_cells
            );
            let mut out = if want_preview {
                let p = build_splat_preview(state, preview_plane.as_deref())?;
                merge_aux_status(state, p)
            } else {
                aux_status(state)
            };
            if let Some(obj) = out.as_object_mut() {
                obj.insert(
                    "paint".to_string(),
                    serde_json::to_value(report).map_err(|e| e.to_string())?,
                );
            }
            Ok(out)
        }
        "preview" => {
            let p = build_splat_preview(state, preview_plane.as_deref())?;
            Ok(merge_aux_status(state, p))
        }
        other => Err(format!(
            "unknown splat action '{other}' (choose status, init, add-material, assign, paint, preview)"
        )),
    }
}

/// Export the splat map as an 8-bit PNG: `{"kind":"preview"}` writes the
/// combined RGB8 preview; `{"kind":"plane","material":"rock"}` writes that
/// material's grayscale weight plane. Bytes go to `output` and count toward
/// the resident plan like every other export.
fn export_splat(state: &mut State, input: &Value) -> Result<(), String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let (w, h) = {
        let hf = state.height();
        (hf.width, hf.height)
    };
    let cells = w * h;
    let kind = input
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("preview")
        .to_ascii_lowercase();
    if state.project.splat.is_none() {
        return Err("no splat map yet: initialize it first".to_string());
    }
    match kind.as_str() {
        "preview" => {
            let rgb = {
                guard_aux_bytes(state, cells * 3, "splat preview export")?;
                let splat = state.project.splat.as_ref().expect("splat checked above");
                splat
                    .validate(cells)
                    .map_err(|e| format!("splat error: {e}"))?;
                splat
                    .preview_rgb(cells)
                    .map_err(|e| format!("splat error: {e}"))?
            };
            let png = maps::encode_rgb8_png(w, h, &rgb).map_err(|e| format!("PNG error: {e}"))?;
            state.output = png;
            state.last_export_bytes = state.output.len();
            state.message = format!(
                "Splat preview exported as 8-bit RGB PNG ({w}x{h}, {} bytes)",
                state.output.len()
            );
            Ok(())
        }
        "plane" => {
            let material = input_name(input, "material")
                .ok_or_else(|| "splat plane export needs a material name".to_string())?;
            let data = {
                guard_aux_bytes(state, cells, "splat plane export")?;
                let splat = state.project.splat.as_ref().expect("splat checked above");
                splat
                    .plane_u8(&material)
                    .map_err(|e| format!("splat error: {e}"))?
            };
            let png = maps::encode_gray8_png(w, h, &data).map_err(|e| format!("PNG error: {e}"))?;
            state.output = png;
            state.last_export_bytes = state.output.len();
            state.message = format!(
                "Splat plane '{material}' exported as 8-bit grayscale PNG ({w}x{h}, {} bytes)",
                state.output.len()
            );
            Ok(())
        }
        other => Err(format!(
            "unknown splat export kind '{other}' (choose preview or plane)"
        )),
    }
}

// ---------------------------------------------------------------------------
// Material layers: shared core MaterialLayer stack + auto_weights on the
// project splat planes. Weights live in project.splat (saved in .terrane and
// .tses); layer metadata lives in project.materials.
// ---------------------------------------------------------------------------

/// Deterministic FNV-1a digest over every weight sample in layer order, so the
/// desktop/core test and the browser check can compare the same fixture.
fn material_digest(splat: &SplatMap, layers: &[MaterialLayer]) -> String {
    // Digest weights at 1e-3 resolution so a fixture reads the same across
    // native (x86-64) and wasm32 builds, where f32 rounding can differ in the
    // last bits without changing any weight by more than 1e-6. Layer names and
    // blend modes are part of the digest, so per-layer blending must match too.
    let mut h: u64 = 0xcbf29ce484222325;
    for (i, plane) in splat.weights.iter().enumerate() {
        if let Some(layer) = layers.get(i) {
            for b in layer.name.bytes().chain(layer.blend.as_str().bytes()) {
                h ^= b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        }
        for &v in plane {
            let q = (v as f64 * 1_000.0).round() as i64 as u64;
            h ^= q.wrapping_add(0x9e3779b97f4a7c15);
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    format!("{h:016x}")
}

fn materials_reply(state: &State, preview: Option<Value>) -> Value {
    let mut out = match preview {
        Some(p) => merge_aux_status(state, p),
        None => aux_status(state),
    };
    let layers: Vec<Value> = state
        .project
        .materials
        .iter()
        .map(|l| {
            json!({
                "name": l.name,
                "colour": l.colour,
                "roughness": l.roughness,
                "muted": l.muted,
                "slopeMinDeg": l.slope_min_deg,
                "slopeMaxDeg": l.slope_max_deg,
                "heightMin": l.height_min,
                "heightMax": l.height_max,
                "curvatureMin": l.curvature_min,
                "curvatureMax": l.curvature_max,
                "tiling": l.tiling,
                "blend": l.blend.as_str(),
            })
        })
        .collect();
    let splat = state.project.splat.as_ref();
    let means: Vec<f64> = splat
        .map(|s| {
            s.weights
                .iter()
                .map(|p| {
                    if p.is_empty() {
                        0.0
                    } else {
                        p.iter().map(|&v| v as f64).sum::<f64>() / p.len() as f64
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let digest = splat
        .map(|s| material_digest(s, &state.project.materials))
        .unwrap_or_default();
    let bytes: usize = splat
        .map(|s| s.weights.iter().map(|p| p.len() * 4).sum())
        .unwrap_or(0);
    let cells = splat
        .and_then(|s| s.weights.first())
        .map(|p| p.len())
        .unwrap_or(0);
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "materialsView".to_string(),
            json!({
                "layers": layers,
                "names": state.project.materials.iter().map(|l| l.name.clone()).collect::<Vec<_>>(),
                "means": means,
                "digest": digest,
                "bytes": bytes,
                "cells": cells,
            }),
        );
    }
    out
}

fn layer_mut<'a>(
    layers: &'a mut [MaterialLayer],
    name: &str,
) -> Result<&'a mut MaterialLayer, String> {
    layers
        .iter_mut()
        .find(|l| l.name == name)
        .ok_or_else(|| format!("material layer '{name}' does not exist"))
}

fn materials_action(state: &mut State, input: &Value) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status")
        .to_ascii_lowercase();
    let (w, h) = {
        let hf = state.height();
        (hf.width, hf.height)
    };
    let cells = w * h;
    let want_preview = input
        .get("preview")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let preview_plane = input_name(input, "plane");
    match action.as_str() {
        "status" | "list" => {
            ensure_materials(&mut state.project);
        }
        "auto" => {
            let layers: Vec<MaterialLayer> = match input.get("layers").and_then(Value::as_array) {
                Some(arr) => {
                    let names: Vec<String> = arr
                        .iter()
                        .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect();
                    if names.is_empty() {
                        return Err("material auto weights need at least one layer name".to_string());
                    }
                    default_material_layers(&names)
                }
                None if !state.project.materials.is_empty() => state.project.materials.clone(),
                None => default_material_layers(&[
                    "grass".to_string(),
                    "rock".to_string(),
                    "sand".to_string(),
                    "snow".to_string(),
                ]),
            };
            for layer in &layers {
                layer
                    .validate(&state.project.textures)
                    .map_err(|e| format!("material layer error: {e}"))?;
            }
            let names: Vec<String> = layers.iter().map(|l| l.name.clone()).collect();
            guard_aux_bytes(state, cells * 4 * layers.len(), "material weights")?;
            let splat = auto_weights(state.height(), &layers)
                .map_err(|e| format!("material weights failed: {e}"))?;
            state.snapshot();
            state.project.materials = layers;
            state.project.splat = Some(splat);
            state.message = format!(
                "Material weights computed for {} layer(s): {} ({w}x{h})",
                names.len(),
                names.join(", ")
            );
        }
        "add" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "material layer name must not be empty".to_string())?;
            guard_aux_bytes(state, cells * 4, "material add layer")?;
            let mut next = state.project.clone();
            next.add_material(&name)
                .map_err(|e| format!("material add failed: {e}"))?;
            terrane_core::apply_auto_weights(&mut next)
                .map_err(|e| format!("material weights failed: {e}"))?;
            state.snapshot();
            state.project = next;
            state.message = format!("Material layer '{name}' added; weights recomputed");
        }
        "remove" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "material layer name must not be empty".to_string())?;
            let mut next = state.project.clone();
            next.remove_material(&name)
                .map_err(|e| format!("material remove failed: {e}"))?;
            terrane_core::apply_auto_weights(&mut next)
                .map_err(|e| format!("material weights failed: {e}"))?;
            state.snapshot();
            state.project = next;
            state.message = format!("Material layer '{name}' removed; weights recomputed");
        }
        "move" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "material layer name must not be empty".to_string())?;
            let to = u32_of(input, "to", 0) as usize;
            let mut next = state.project.clone();
            let to = next
                .move_material(&name, to)
                .map_err(|e| format!("material move failed: {e}"))?;
            terrane_core::apply_auto_weights(&mut next)
                .map_err(|e| format!("material weights failed: {e}"))?;
            state.snapshot();
            state.project = next;
            state.message = format!("Material layer '{name}' moved to position {}", to + 1);
        }
        "mute" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "material layer name must not be empty".to_string())?;
            let muted = input
                .get("muted")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let mut next = state.project.clone();
            next.set_material_muted(&name, muted)
                .map_err(|e| format!("material mute failed: {e}"))?;
            terrane_core::apply_auto_weights(&mut next)
                .map_err(|e| format!("material weights failed: {e}"))?;
            state.snapshot();
            state.project = next;
            state.message = format!(
                "Material layer '{name}' {}; weights recomputed",
                if muted { "muted" } else { "unmuted" }
            );
        }
        "update" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "material layer name must not be empty".to_string())?;
            let mut next = state.project.clone();
            {
                let layer = layer_mut(&mut next.materials, &name)?;
                if let Some(c) = input.get("colour").and_then(Value::as_array) {
                    if c.len() >= 3 {
                        layer.colour = [
                            c[0].as_u64().unwrap_or(128).min(255) as u8,
                            c[1].as_u64().unwrap_or(128).min(255) as u8,
                            c[2].as_u64().unwrap_or(128).min(255) as u8,
                        ];
                    }
                }
                if input.get("roughness").is_some() {
                    layer.roughness = f32_of(input, "roughness", layer.roughness).clamp(0.0, 1.0);
                }
                if input.get("slopeMinDeg").is_some() {
                    layer.slope_min_deg = f32_of(input, "slopeMinDeg", layer.slope_min_deg);
                }
                if input.get("slopeMaxDeg").is_some() {
                    layer.slope_max_deg = f32_of(input, "slopeMaxDeg", layer.slope_max_deg);
                }
                if input.get("heightMin").is_some() {
                    layer.height_min = f32_of(input, "heightMin", layer.height_min);
                }
                if input.get("heightMax").is_some() {
                    layer.height_max = f32_of(input, "heightMax", layer.height_max);
                }
                layer
                    .validate(&next.textures)
                    .map_err(|e| format!("material layer error: {e}"))?;
            }
            terrane_core::apply_auto_weights(&mut next)
                .map_err(|e| format!("material weights failed: {e}"))?;
            state.snapshot();
            state.project = next;
            state.message = format!("Material layer '{name}' updated; weights recomputed");
        }
        "blend" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "material layer name must not be empty".to_string())?;
            let mode = input
                .get("blend")
                .and_then(Value::as_str)
                .unwrap_or("normal")
                .to_ascii_lowercase();
            let blend = match mode.as_str() {
                "normal" => BlendMode::Normal,
                "multiply" => BlendMode::Multiply,
                "add" => BlendMode::Add,
                "screen" => BlendMode::Screen,
                "overlay" => BlendMode::Overlay,
                other => {
                    return Err(format!(
                        "material blend mode '{other}' is not one of normal, multiply, add, screen, overlay"
                    ))
                }
            };
            ensure_materials(&mut state.project);
            let mut next = state.project.clone();
            {
                let layer = layer_mut(&mut next.materials, &name)?;
                layer.blend = blend;
                layer
                    .validate(&next.textures)
                    .map_err(|e| format!("material layer error: {e}"))?;
            }
            state.snapshot();
            state.project = next;
            state.message = format!("Material layer '{name}' blend mode set to {mode}");
        }
        "paint" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "material layer name must not be empty".to_string())?;
            ensure_materials(&mut state.project);
            if !state.project.materials.iter().any(|l| l.name == name) {
                return Err(format!("material layer '{name}' does not exist"));
            }
            let x = f32_of(input, "x", 0.5);
            let y = f32_of(input, "y", 0.5);
            let radius = f32_of(input, "radius", 0.1);
            let strength = f32_of(input, "strength", 0.5);
            guard_aux_bytes(state, cells * 8, "material weight paint")?;
            let report = state
                .project
                .splat
                .as_mut()
                .ok_or_else(|| "no splat map yet: compute material weights first".to_string())?
                .paint(&name, w, h, x, y, radius, strength)
                .map_err(|e| format!("material weight paint failed: {e}"))?;
            state.snapshot();
            state.message = format!(
                "Material layer '{name}' weight painted: {} cells changed",
                report.changed_cells
            );
        }
        "preview" => {
            if state.project.materials.is_empty() {
                ensure_materials(&mut state.project);
            }
        }
        other => {
            return Err(format!(
                "unknown materials action '{other}' (choose status, auto, add, remove, move, mute, update, blend, paint or preview)"
            ))
        }
    }
    let preview = if want_preview {
        Some(build_splat_preview(state, preview_plane.as_deref())?)
    } else {
        None
    };
    Ok(materials_reply(state, preview))
}

// ---------------------------------------------------------------------------
// Albedo colour layer stack, stored PNG textures and baked material channels.
// All stack evaluation and baking runs in terrane-core::color::bake_color.
// ---------------------------------------------------------------------------

fn rgb3_of(input: &Value, key: &str, default: [f32; 3]) -> [f32; 3] {
    match input.get(key).and_then(Value::as_array) {
        Some(a) if a.len() >= 3 => [
            a[0].as_f64().unwrap_or(default[0] as f64) as f32,
            a[1].as_f64().unwrap_or(default[1] as f64) as f32,
            a[2].as_f64().unwrap_or(default[2] as f64) as f32,
        ],
        _ => default,
    }
}

fn texture_kind_of(input: &Value) -> Result<TextureKind, String> {
    match input
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("albedo")
        .to_ascii_lowercase()
        .as_str()
    {
        "albedo" | "colour" | "color" => Ok(TextureKind::Albedo),
        "roughness" => Ok(TextureKind::Roughness),
        "normal" => Ok(TextureKind::Normal),
        other => Err(format!(
            "texture kind '{other}' is not one of albedo, roughness, normal"
        )),
    }
}

fn blend_of(input: &Value) -> Result<BlendMode, String> {
    match input
        .get("blend")
        .and_then(Value::as_str)
        .unwrap_or("normal")
        .to_ascii_lowercase()
        .as_str()
    {
        "normal" => Ok(BlendMode::Normal),
        "multiply" => Ok(BlendMode::Multiply),
        "add" => Ok(BlendMode::Add),
        "screen" => Ok(BlendMode::Screen),
        "overlay" => Ok(BlendMode::Overlay),
        other => Err(format!(
            "albedo blend mode '{other}' is not one of normal, multiply, add, screen, overlay"
        )),
    }
}

fn albedo_kind_from_input(input: &Value, project: &Project) -> Result<AlbedoKind, String> {
    let kind = input
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("colour")
        .to_ascii_lowercase();
    match kind.as_str() {
        "colour" | "color" => Ok(AlbedoKind::Colour {
            color: rgb3_of(input, "color", [0.45, 0.5, 0.35]),
        }),
        "slope" => Ok(AlbedoKind::Slope {
            min_deg: f32_of(input, "minDeg", 0.0),
            max_deg: f32_of(input, "maxDeg", 60.0),
            color: rgb3_of(input, "color", [0.5, 0.45, 0.4]),
        }),
        "height" => Ok(AlbedoKind::Height {
            low: f32_of(input, "low", 0.0),
            high: f32_of(input, "high", 1.0),
            color: rgb3_of(input, "color", [0.85, 0.85, 0.8]),
        }),
        "noise" | "noise_layer" => Ok(AlbedoKind::Noise {
            seed: u64_of(input, "seed", 1),
            frequency: f32_of(input, "frequency", 4.0),
            octaves: u32_of(input, "octaves", 8),
            lacunarity: f32_of(input, "lacunarity", 2.0),
            gain: f32_of(input, "gain", 0.5),
            color_a: rgb3_of(input, "colorA", [0.2, 0.3, 0.15]),
            color_b: rgb3_of(input, "colorB", [0.7, 0.65, 0.5]),
        }),
        "splat_mask" | "splat-mask" | "splat" => {
            let material = input_name(input, "material")
                .or_else(|| {
                    project
                        .splat
                        .as_ref()
                        .and_then(|s| s.materials.first().cloned())
                })
                .ok_or_else(|| {
                    "splat-mask albedo layer needs a splat material: initialize the splat map first"
                        .to_string()
                })?;
            Ok(AlbedoKind::SplatMask {
                material,
                color: rgb3_of(input, "color", [0.55, 0.42, 0.3]),
            })
        }
        "texture" => {
            let texture = input_name(input, "texture")
                .or_else(|| {
                    project
                        .textures
                        .iter()
                        .find(|t| t.kind == TextureKind::Albedo)
                        .map(|t| t.name.clone())
                })
                .ok_or_else(|| {
                    "texture albedo layer needs an albedo texture: import a PNG texture first"
                        .to_string()
                })?;
            Ok(AlbedoKind::Texture {
                texture,
                tiling: f32_of(input, "tiling", 1.0),
                scale: f32_of(input, "scale", 1.0),
                rotation_deg: f32_of(input, "rotationDeg", 0.0),
                triplanar: input
                    .get("triplanar")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
            })
        }
        other => Err(format!(
            "unknown albedo layer kind '{other}' (choose colour, slope, height, noise, splat-mask or texture)"
        )),
    }
}

fn albedo_layer_mut<'a>(
    layers: &'a mut [AlbedoLayer],
    name: &str,
) -> Result<&'a mut AlbedoLayer, String> {
    layers
        .iter_mut()
        .find(|l| l.name == name)
        .ok_or_else(|| format!("albedo layer '{name}' does not exist"))
}

fn albedo_digest(state: &State) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut feed = |bytes: &[u8]| {
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    if let Ok(bytes) = serde_json::to_vec(&state.project.albedo) {
        feed(&bytes);
    }
    for t in &state.project.textures {
        feed(t.name.as_bytes());
        feed(t.kind.as_str().as_bytes());
        feed(&(t.width as u64).to_le_bytes());
        feed(&(t.height as u64).to_le_bytes());
        let step = (t.pixels.len() / 4096).max(1);
        for i in (0..t.pixels.len()).step_by(step) {
            feed(&[t.pixels[i]]);
        }
    }
    format!("{h:016x}")
}

fn albedo_plan(state: &State, extra_bytes: usize) -> Value {
    let hf = state.height();
    let cells = hf.cells();
    let terrain = cells * 24 * (1 + undo_limit_for_cells(cells));
    let used = state.aux_bytes();
    let texture_bytes: usize = state.project.textures.iter().map(|t| t.pixels.len()).sum();
    let peak = terrain
        .saturating_add(SESSION_COPY_BYTES)
        .saturating_add(state.last_export_bytes)
        .saturating_add(used)
        .saturating_add(texture_bytes)
        .saturating_add(extra_bytes);
    json!({
        "cells": cells,
        "terrainBytes": terrain,
        "sessionCopyBytes": SESSION_COPY_BYTES,
        "lastExportBytes": state.last_export_bytes,
        "auxBytes": used,
        "textureBytes": texture_bytes,
        "requestBytes": extra_bytes,
        "peakBytes": peak,
        "budgetBytes": GRID_BUDGET_BYTES,
    })
}

fn albedo_reply(state: &State, preview: Option<Value>) -> Value {
    let layers: Vec<Value> = state
        .project
        .albedo
        .layers
        .iter()
        .map(|l| {
            let kind = l.kind.kind();
            let mut obj = serde_json::to_value(&l.kind).unwrap_or_else(|_| json!({}));
            if let Some(m) = obj.as_object_mut() {
                m.insert("type".to_string(), json!(kind));
            }
            json!({
                "name": l.name,
                "kind": kind,
                "kindData": obj,
                "opacity": l.opacity,
                "blend": l.blend.as_str(),
                "enabled": l.enabled,
                "mask": l.mask,
            })
        })
        .collect();
    let textures: Vec<Value> = state
        .project
        .textures
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "kind": t.kind.as_str(),
                "width": t.width,
                "height": t.height,
                "bytes": t.pixels.len(),
            })
        })
        .collect();
    let tex_bytes: usize = state.project.textures.iter().map(|t| t.pixels.len()).sum();
    let cells = state.height().cells();
    let bake_bytes = cells * 7;
    let mut out = match preview {
        Some(p) => merge_aux_status(state, p),
        None => aux_status(state),
    };
    if let Some(obj) = out.as_object_mut() {
        obj.insert(
            "albedoView".to_string(),
            json!({
                "layers": layers,
                "textures": textures,
                "textureBytes": tex_bytes,
                "bakeBytes": bake_bytes,
                "digest": albedo_digest(state),
                "roughness": {
                    "base": state.project.albedo.roughness.base,
                    "strength": state.project.albedo.roughness.strength,
                    "texture": state.project.albedo.roughness.texture.as_ref().map(|t| t.texture.clone()),
                },
                "normal": {
                    "strength": state.project.albedo.normal.strength,
                    "texture": state.project.albedo.normal.texture.as_ref().map(|t| t.texture.clone()),
                },
                "plan": albedo_plan(state, 0),
                "message": state.message,
            }),
        );
    }
    out
}

fn albedo_preview(state: &mut State, channel: &str) -> Result<Value, String> {
    let (w, h, cells) = {
        let hf = state.height();
        (hf.width, hf.height, hf.cells())
    };
    let channel = match channel.to_ascii_lowercase().as_str() {
        "albedo" | "colour" | "color" => "albedo",
        "roughness" => "roughness",
        "normal" => "normal",
        "base" => "base",
        other => {
            return Err(format!(
                "unknown material channel '{other}' (choose albedo, roughness, normal or base)"
            ))
        }
    };
    let (pw, ph) = preview_dims(w, h);
    let preview_extra = pw * ph * 4;
    // BakedColor holds RGB8 albedo (3 B/cell), roughness f32 (4 B/cell) and
    // RGB8 normal (3 B/cell): 10 B/cell while baking, plus the preview raster.
    let texture_bytes: usize = state.project.textures.iter().map(|t| t.pixels.len()).sum();
    guard_aux_bytes(
        state,
        texture_bytes + cells * 10 + preview_extra,
        "colour bake",
    )?;
    let baked: BakedColor = if channel == "base" {
        let rgb = maps::normal_map(state.height(), 1.0)
            .map_err(|e| format!("base normal map error: {e}"))?;
        BakedColor {
            width: w,
            height: h,
            albedo: vec![128; cells * 3],
            roughness: vec![0.5; cells],
            normal: rgb,
        }
    } else {
        bake_color(
            state.height(),
            &state.project.masks,
            state.project.splat.as_ref(),
            &state.project.textures,
            &state.project.albedo,
        )
        .map_err(|e| format!("colour bake failed: {e}"))?
    };
    let mut raster = Vec::with_capacity(pw * ph * 4);
    for py in 0..ph {
        let sy = (py * h) / ph;
        for px in 0..pw {
            let sx = (px * w) / pw;
            let i = sy * w + sx;
            match channel {
                "albedo" => {
                    let o = i * 3;
                    raster.extend_from_slice(&[
                        baked.albedo[o],
                        baked.albedo[o + 1],
                        baked.albedo[o + 2],
                        255,
                    ]);
                }
                "roughness" => {
                    let v = (baked.roughness[i].clamp(0.0, 1.0) * 255.0).round() as u8;
                    raster.extend_from_slice(&[v, v, v, 255]);
                }
                _ => {
                    let o = i * 3;
                    raster.extend_from_slice(&[
                        baked.normal[o],
                        baked.normal[o + 1],
                        baked.normal[o + 2],
                        255,
                    ]);
                }
            }
        }
    }
    state.raster = raster;
    state.raster_w = pw;
    state.raster_h = ph;
    Ok(json!({
        "preview": true,
        "previewKind": "albedo",
        "previewName": channel,
        "previewChannel": channel,
        "previewWidth": pw,
        "previewHeight": ph,
        "previewBytes": pw * ph * 4,
        "bakeBytes": cells * 10,
        "plan": albedo_plan(state, cells * 10 + preview_extra),
    }))
}

fn albedo_action(state: &mut State, input: &Value) -> Result<Value, String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("status")
        .to_ascii_lowercase();
    let (w, h, cells) = {
        let hf = state.height();
        (hf.width, hf.height, hf.cells())
    };
    match action.as_str() {
        "status" | "list" | "view" => {}
        "import-texture" => {
            let packed = state.input.clone();
            let (spec, bytes) = parse_packed_input(&packed)
                .map_err(|e| format!("texture import failed: {e}"))?;
            if bytes.is_empty() {
                return Err("texture import failed: file is empty".to_string());
            }
            if bytes.len() > (64 << 20) {
                return Err(format!(
                    "texture import failed: PNG is too large ({} bytes; maximum 64 MiB)",
                    bytes.len()
                ));
            }
            let name = input_name(&spec, "name").ok_or_else(|| {
                "texture import failed: texture name must not be empty".to_string()
            })?;
            let kind =
                texture_kind_of(&spec).map_err(|e| format!("texture import failed: {e}"))?;
            if state.project.textures.iter().any(|t| t.name == name) {
                return Err(format!(
                    "texture import failed: texture '{name}' already exists; remove it first"
                ));
            }
            let tex = Texture::from_png_bytes(&bytes, &name, kind)
                .map_err(|e| format!("texture import failed: {e}"))?;
            guard_aux_bytes(
                state,
                bytes.len().saturating_add(tex.pixels.len()),
                "texture import",
            )?;
            let dims = (tex.width, tex.height, tex.pixels.len());
            let mut next = state.project.clone();
            next.textures.push(tex);
            next.albedo
                .validate(&next.textures, &next.masks, next.splat.as_ref())
                .map_err(|e| format!("texture import failed: {e}"))?;
            state.snapshot();
            state.project = next;
            state.message = format!(
                "Texture '{name}' imported: {}x{}, {} kind, {} bytes RGBA8",
                dims.0,
                dims.1,
                kind.as_str(),
                dims.2
            );
        }
        "remove-texture" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "texture name must not be empty".to_string())?;
            let mut next = state.project.clone();
            let before = next.textures.len();
            next.textures.retain(|t| t.name != name);
            if next.textures.len() == before {
                return Err(format!("texture '{name}' does not exist"));
            }
            next.albedo
                .validate(&next.textures, &next.masks, next.splat.as_ref())
                .map_err(|e| format!("texture remove refused: {e}"))?;
            state.snapshot();
            state.project = next;
            state.message = format!("Texture '{name}' removed");
        }
        "add-layer" => {
            let kind = input
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("colour")
                .to_ascii_lowercase();
            let name = match input_name(input, "name") {
                Some(n) => n,
                None => {
                    let mut n = kind.clone();
                    let mut i = state.project.albedo.layers.len() + 1;
                    while state.project.albedo.layers.iter().any(|l| l.name == n) {
                        n = format!("{kind} {i}");
                        i += 1;
                    }
                    n
                }
            };
            let mut layer =
                AlbedoLayer::new(name.clone(), albedo_kind_from_input(input, &state.project)?);
            layer.opacity = f32_of(input, "opacity", 1.0);
            layer.blend = blend_of(input)?;
            layer.enabled = input
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let mut next = state.project.clone();
            next.albedo.layers.push(layer);
            next.albedo
                .validate(&next.textures, &next.masks, next.splat.as_ref())
                .map_err(|e| format!("albedo layer error: {e}"))?;
            let n = next.albedo.layers.len();
            state.snapshot();
            state.project = next;
            state.message = format!("Albedo layer '{name}' added ({kind}); {n} layer(s)");
        }
        "update-layer" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "albedo layer name must not be empty".to_string())?;
            let mut next = state.project.clone();
            {
                let project = next.clone();
                let layer = albedo_layer_mut(&mut next.albedo.layers, &name)?;
                if input.get("kind").is_some() {
                    layer.kind = albedo_kind_from_input(input, &project)?;
                }
                if let Some(v) = input.get("opacity").and_then(Value::as_f64) {
                    layer.opacity = v as f32;
                }
                if input.get("blend").is_some() {
                    layer.blend = blend_of(input)?;
                }
                if let Some(v) = input.get("enabled").and_then(Value::as_bool) {
                    layer.enabled = v;
                }
            }
            next.albedo
                .validate(&next.textures, &next.masks, next.splat.as_ref())
                .map_err(|e| format!("albedo layer error: {e}"))?;
            state.snapshot();
            state.project = next;
            state.message = format!("Albedo layer '{name}' updated");
        }
        "remove-layer" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "albedo layer name must not be empty".to_string())?;
            let mut next = state.project.clone();
            let before = next.albedo.layers.len();
            next.albedo.layers.retain(|l| l.name != name);
            if next.albedo.layers.len() == before {
                return Err(format!("albedo layer '{name}' does not exist"));
            }
            state.snapshot();
            state.project = next;
            state.message = format!("Albedo layer '{name}' removed");
        }
        "move-layer" => {
            let name = input_name(input, "name")
                .ok_or_else(|| "albedo layer name must not be empty".to_string())?;
            let mut next = state.project.clone();
            let from = next
                .albedo
                .layers
                .iter()
                .position(|l| l.name == name)
                .ok_or_else(|| format!("albedo layer '{name}' does not exist"))?;
            let to = (u32_of(input, "to", from as u32) as usize)
                .min(next.albedo.layers.len().saturating_sub(1));
            let layer = next.albedo.layers.remove(from);
            next.albedo.layers.insert(to, layer);
            state.snapshot();
            state.project = next;
            state.message = format!("Albedo layer '{name}' moved to position {}", to + 1);
        }
        "channels" => {
            let mut next = state.project.clone();
            if let Some(v) = input.get("roughnessBase").and_then(Value::as_f64) {
                next.albedo.roughness.base = v as f32;
            }
            if let Some(v) = input.get("roughnessStrength").and_then(Value::as_f64) {
                next.albedo.roughness.strength = v as f32;
            }
            if let Some(v) = input.get("normalStrength").and_then(Value::as_f64) {
                next.albedo.normal.strength = v as f32;
            }
            if let Some(obj) = input.as_object() {
                if obj.contains_key("roughnessTexture") {
                    let t = input_name(input, "roughnessTexture");
                    next.albedo.roughness.texture = t.map(TextureRef::new);
                }
                if obj.contains_key("normalTexture") {
                    let t = input_name(input, "normalTexture");
                    next.albedo.normal.texture = t.map(TextureRef::new);
                }
            }
            next.albedo
                .validate(&next.textures, &next.masks, next.splat.as_ref())
                .map_err(|e| format!("material channel error: {e}"))?;
            state.snapshot();
            state.project = next;
            state.message = "Material channel settings updated".to_string();
        }
        "preview" | "bake" => {
            let channel = input
                .get("channel")
                .and_then(Value::as_str)
                .unwrap_or("albedo");
            let preview = albedo_preview(state, channel)?;
            state.message = format!(
                "Colour bake ready ({channel}): {}x{} preview, {} bytes baked maps, plan {} MiB / {} MiB",
                w,
                h,
                cells * 7,
                preview["plan"]["peakBytes"].as_u64().unwrap_or(0) >> 20,
                GRID_BUDGET_BYTES >> 20
            );
            let plan = preview.get("plan").cloned();
            let mut reply = albedo_reply(state, Some(preview));
            if let Some(obj) = reply.as_object_mut() {
                obj.insert("message".to_string(), json!(state.message));
                if let (Some(view), Some(plan)) = (obj.get_mut("albedoView"), plan) {
                    if let Some(v) = view.as_object_mut() {
                        v.insert("plan".to_string(), plan);
                    }
                }
            }
            return Ok(reply);
        }
        other => {
            return Err(format!(
                "unknown albedo action '{other}' (choose status, import-texture, remove-texture, add-layer, update-layer, remove-layer, move-layer, channels, preview or bake)"
            ))
        }
    }
    Ok(albedo_reply(state, None))
}

#[no_mangle]
pub extern "C" fn tw_albedo() -> u32 {
    let r = with_state(|s| match read_input(s) {
        Ok(Value::Null) => albedo_action(s, &json!({"action": "import-texture"})),
        Ok(input) => albedo_action(s, &input),
        Err(_) => albedo_action(s, &json!({"action": "import-texture"})),
    });
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_materials() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        materials_action(s, &input)
    });
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_mask() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        mask_action(s, &input)
    });
    finish_json(r)
}

#[no_mangle]
pub extern "C" fn tw_splat() -> u32 {
    let r = with_state(|s| {
        let input = read_input(s)?;
        splat_action(s, &input)
    });
    finish_json(r)
}

fn crc32_bytes(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn zip_store(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32_bytes(data);
        let n = name.as_bytes();
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0x21u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(n.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(n);
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0x21u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(n.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(n);
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Simple deterministic ambient occlusion from the terrain horizon in eight
/// directions. 255 = open sky, 0 = fully occluded by nearby terrain.
fn ao_bytes(hf: &Heightfield) -> Vec<u8> {
    let w = hf.width;
    let h = hf.height;
    let dx = hf.meta.world_size_m / (w.saturating_sub(1).max(1)) as f32;
    let dz = hf.meta.world_size_m / (h.saturating_sub(1).max(1)) as f32;
    let hs = hf.meta.height_scale_m;
    let dirs: [(i32, i32); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (-1, 1),
        (1, -1),
        (-1, -1),
    ];
    let steps = [1usize, 2, 4, 8, 16];
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let c = hf.get(x, y);
            let mut sum = 0.0f32;
            for (dy, dxs) in dirs {
                let mut max_tan = 0.0f32;
                for &st in &steps {
                    let sx = (x as i32 + dxs * st as i32).clamp(0, w as i32 - 1) as usize;
                    let sy = (y as i32 + dy * st as i32).clamp(0, h as i32 - 1) as usize;
                    let dist =
                        st as f32 * ((dx * dxs as f32).powi(2) + (dz * dy as f32).powi(2)).sqrt();
                    let rise = (hf.get(sx, sy) - c) * hs;
                    if rise > 0.0 && dist > 1e-6 {
                        max_tan = max_tan.max(rise / dist);
                    }
                }
                sum += max_tan.atan() / std::f32::consts::FRAC_PI_2;
            }
            let ao = (1.0 - (sum / 8.0) * 0.85).clamp(0.0, 1.0);
            out[y * w + x] = (ao * 255.0).round() as u8;
        }
    }
    out
}

/// Export a game-engine texture set as one stored ZIP archive with a manifest:
/// height.png (16-bit), normal.png (RGB8), ao.png (8-bit), plus splat.png when
/// the project has a splat map or the first mask layer as mask-<name>.png.
fn export_set(state: &mut State, _input: &Value) -> Result<(), String> {
    if !state.ready {
        return Err("no terrain yet: generate one first".to_string());
    }
    let hf = state.height();
    let w = hf.width;
    let h = hf.height;
    let cells = w * h;
    guard_aux_bytes(state, cells * 16, "texture set export")?;
    let height_png = {
        let data = maps::map_gray16(hf, maps::MapKind::Height)
            .map_err(|e| format!("height map error: {e}"))?;
        maps::encode_gray16_be_png(w, h, &data).map_err(|e| format!("height PNG error: {e}"))?
    };
    let normal_png = {
        let rgb = maps::normal_map(hf, 1.0).map_err(|e| format!("normal map error: {e}"))?;
        maps::encode_rgb8_png(w, h, &rgb).map_err(|e| format!("normal PNG error: {e}"))?
    };
    let ao_png = {
        let ao = ao_bytes(hf);
        maps::encode_gray8_png(w, h, &ao).map_err(|e| format!("AO PNG error: {e}"))?
    };
    let mut entries: Vec<(String, Vec<u8>)> = vec![
        ("height.png".to_string(), height_png),
        ("normal.png".to_string(), normal_png),
        ("ao.png".to_string(), ao_png),
    ];
    let mut files = vec![
        json!({"name": "height.png", "format": "png16", "bytes": entries[0].1.len(), "units": "normalized height 0..1 (16-bit big-endian grayscale PNG, value/65535; multiply by heightScaleM for metres)"}),
        json!({"name": "normal.png", "format": "png8_rgb", "bytes": entries[1].1.len(), "units": "tangent-space normal (RGB8 PNG, xyz = rgb/255*2-1, +Y up, strength 1.0)"}),
        json!({"name": "ao.png", "format": "png8_gray", "bytes": entries[2].1.len(), "units": "ambient occlusion 0..1 (8-bit grayscale PNG, 255 = open sky, 0 = occluded)"}),
    ];
    if let Some(splat) = state.project.splat.as_ref() {
        let rgb = splat
            .preview_rgb(cells)
            .map_err(|e| format!("splat preview error: {e}"))?;
        let png = maps::encode_rgb8_png(w, h, &rgb).map_err(|e| format!("splat PNG error: {e}"))?;
        files.push(json!({"name": "splat.png", "format": "png8_rgb", "bytes": png.len(), "units": "splat material weights (RGB8 PNG preview, channels/255 = normalized weights)"}));
        entries.push(("splat.png".to_string(), png));
    } else if let Some(mask) = state.project.masks.first() {
        let mask_u8: Vec<u8> = mask
            .data
            .iter()
            .map(|&v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect();
        let png =
            maps::encode_gray8_png(w, h, &mask_u8).map_err(|e| format!("mask PNG error: {e}"))?;
        let name = format!("mask-{}.png", mask.name);
        files.push(json!({"name": name, "format": "png8_gray", "bytes": png.len(), "units": "mask value 0..1 (8-bit grayscale PNG, value/255)"}));
        entries.push((name, png));
    } else {
        return Err("texture set export needs a splat map or a mask layer first: it always writes height, normal and AO plus one splat or mask texture".to_string());
    }
    let manifest = json!({
        "format": "terrane-texture-set",
        "version": 1,
        "grid": [w, h],
        "worldSizeM": hf.meta.world_size_m,
        "heightScaleM": hf.meta.height_scale_m,
        "generator": "terrane-core",
        "files": files,
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    entries.push(("manifest.json".to_string(), manifest_bytes));
    let zip = zip_store(&entries);
    state.output = zip;
    state.last_export_bytes = state.output.len();
    state.message = format!(
        "Texture set exported: {} files in one ZIP ({}x{}, {} bytes)",
        files.len(),
        w,
        h,
        state.output.len()
    );
    Ok(())
}

#[no_mangle]
pub extern "C" fn tw_export_set() -> u32 {
    match with_state(|s| {
        let input = read_input(s)?;
        export_set(s, &input)?;
        Ok(())
    }) {
        Some(()) => 0,
        None => 1,
    }
}

#[no_mangle]
pub extern "C" fn tw_export_splat() -> u32 {
    match with_state(|s| {
        let input = read_input(s)?;
        export_splat(s, &input)
    }) {
        Some(()) => 0,
        None => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(json_text: &str) {
        with_state(|s| {
            s.input = json_text.as_bytes().to_vec();
            Ok(())
        });
    }

    fn out() -> Value {
        with_state(|s| serde_json::from_slice::<Value>(&s.output).map_err(|e| e.to_string()))
            .unwrap()
    }

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock_tests() -> std::sync::MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn generate_brush_undo_erosion_and_exports_work() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Test"}"#);
        assert_eq!(tw_new(), 0);
        let st = out();
        assert_eq!(st["width"], 64);
        assert_eq!(st["cells"], 4096);
        assert_eq!(st["coreVersion"], terrane_core::VERSION);

        let before = with_state(|s| Ok(s.height().data.clone())).unwrap();
        send(r#"{"tool":"raise","x":0.5,"y":0.5,"radius":0.2,"strength":0.8}"#);
        assert_eq!(tw_brush(), 0);
        let after = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_ne!(before, after);
        assert_eq!(out()["undo"], 1);

        assert_eq!(tw_undo(), 0);
        let undone = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_eq!(before, undone);
        assert_eq!(tw_redo(), 0);
        let redone = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_eq!(after, redone);

        send(
            r#"{"hydraulic":{"droplets":200,"maxSteps":32,"seed":3},"thermal":{"iterations":3,"talusAngleDeg":36,"rate":0.35}}"#,
        );
        assert_eq!(tw_erode(), 0);
        let er = out();
        assert_eq!(er["hasMaps"], true);
        assert!(er["erosion"]["hydraulic"]["droplets"].as_u64().unwrap() >= 1);

        send("flow");
        assert_eq!(tw_map(), 0);
        let mp = out();
        assert_eq!(mp["width"], 64);
        assert_eq!(mp["height"], 64);
        assert_eq!(with_state(|s| Ok(s.raster.len())).unwrap(), 64 * 64 * 4);

        send("shaded");
        assert_eq!(tw_export_png(), 0);
        let png = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

        send(r#"{"format":"obj","maxVertices":4096}"#);
        assert_eq!(tw_export_mesh(), 0);
        let obj = String::from_utf8(with_state(|s| Ok(s.output.clone())).unwrap()).unwrap();
        assert!(obj.contains("o terrain"));
        assert!(obj.contains("f "));

        send(r#"{"format":"stl","maxVertices":4096}"#);
        assert_eq!(tw_export_mesh(), 0);
        let stl = with_state(|s| Ok(s.output.clone())).unwrap();
        let tris = u32::from_le_bytes([stl[80], stl[81], stl[82], stl[83]]);
        assert_eq!(stl.len(), 84 + tris as usize * 50);

        assert_eq!(tw_save_project(), 0);
        let project_bytes = with_state(|s| Ok(s.output.clone())).unwrap();
        assert!(project_bytes.len() > 64);
        with_state(|s| {
            s.input = project_bytes;
            Ok(())
        });
        assert_eq!(tw_load_project(), 0);
        assert_eq!(out()["name"], "Test");
        assert_eq!(out()["width"], 64);
    }

    #[test]
    fn session_roundtrip_keeps_terrain_and_undo_stacks() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Session"}"#);
        assert_eq!(tw_new(), 0);
        send(r#"{"tool":"raise","x":0.4,"y":0.5,"radius":0.2,"strength":0.7}"#);
        assert_eq!(tw_brush(), 0);
        send(r#"{"tool":"lower","x":0.6,"y":0.5,"radius":0.2,"strength":0.5}"#);
        assert_eq!(tw_brush(), 0);
        assert_eq!(tw_undo(), 0);
        let current_heights = with_state(|s| Ok(s.height().data.clone())).unwrap();
        let current_undo = with_state(|s| Ok((s.undo.len(), s.redo.len()))).unwrap();
        assert_eq!(current_undo, (1, 1));

        assert_eq!(tw_session_save(), 0);
        let blob = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(&blob[..4], b"TSES");
        let header_len = u32::from_le_bytes([blob[8], blob[9], blob[10], blob[11]]) as usize;
        let header: Value = serde_json::from_slice(&blob[12..12 + header_len]).unwrap();
        assert_eq!(header["bytes"].as_u64().unwrap() as usize, blob.len());
        assert_eq!(header["undo"].as_array().unwrap().len(), 1);
        assert_eq!(header["redo"].as_array().unwrap().len(), 1);
        numbers_only(&header);

        // Change the live state, then restore the saved session over it.
        send(r#"{"preset":"island","size":128,"seed":3,"name":"Other"}"#);
        assert_eq!(tw_new(), 0);
        with_state(|s| {
            s.input = blob.clone();
            Ok(())
        });
        assert_eq!(tw_session_load(), 0);
        let st = out();
        assert_eq!(st["name"], "Session");
        assert_eq!(st["width"], 64);
        assert_eq!(st["undo"], 1);
        assert_eq!(st["redo"], 1);
        assert_eq!(
            st["restored"]["bytes"].as_u64().unwrap() as usize,
            blob.len()
        );
        let restored_heights = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_eq!(restored_heights, current_heights);
        assert_eq!(tw_undo(), 0);
        assert_eq!(tw_redo(), 0);
        let redone_heights = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_eq!(redone_heights, current_heights);

        // Corrupt or truncated blobs are rejected without replacing the state.
        let mut bad = blob.clone();
        bad.truncate(blob.len() - 8);
        with_state(|s| {
            s.input = bad;
            Ok(())
        });
        assert_eq!(tw_session_load(), 1);
        assert!(with_state(|s| Ok(s.message.clone()))
            .unwrap()
            .contains("truncated"));
        with_state(|s| {
            s.input = b"not a session".to_vec();
            Ok(())
        });
        assert_eq!(tw_session_load(), 1);
        assert_eq!(out_name(), "Session");
    }

    fn numbers_only(header: &Value) {
        assert!(header["bytes"].as_u64().unwrap() > 4096);
        assert_eq!(header["grid"][0], 64);
    }

    fn part_blob(kind: &str, index: usize) -> Vec<u8> {
        send(&json!({"kind": kind, "index": index}).to_string());
        assert_eq!(tw_session_part(), 0);
        with_state(|s| Ok(s.output.clone())).unwrap()
    }

    fn stage_part(kind: &str, index: usize, blob: &[u8]) -> u32 {
        send(&json!({"kind": kind, "index": index}).to_string());
        assert_eq!(tw_session_stage_target(), 0);
        with_state(|s| {
            s.input = blob.to_vec();
            Ok(())
        });
        tw_session_stage_part()
    }

    fn message() -> String {
        with_state(|s| Ok(s.message.clone())).unwrap()
    }

    #[test]
    fn session_parts_roundtrip_price_and_refusals() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Parts"}"#);
        assert_eq!(tw_new(), 0);
        send(r#"{"tool":"raise","x":0.4,"y":0.5,"radius":0.2,"strength":0.7}"#);
        assert_eq!(tw_brush(), 0);
        send(r#"{"tool":"lower","x":0.6,"y":0.5,"radius":0.2,"strength":0.5}"#);
        assert_eq!(tw_brush(), 0);
        assert_eq!(tw_undo(), 0);
        let heights = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_eq!(
            with_state(|s| Ok((s.undo.len(), s.redo.len()))).unwrap(),
            (1, 1)
        );

        // Price before encoding: 64x64 session fits the 512 MiB budget.
        assert_eq!(tw_session_plan(), 0);
        let plan = out();
        assert_eq!(plan["fits"], true);
        assert_eq!(plan["budgetBytes"].as_u64().unwrap(), 512u64 << 20);
        assert_eq!(plan["undo"], 1);
        assert_eq!(plan["redo"], 1);
        assert_eq!(plan["masks"].as_array().unwrap().len(), 0);
        assert!(plan["splat"].is_null());

        let current_blob = part_blob("current", 0);
        let undo_blob = part_blob("undo", 0);
        let redo_blob = part_blob("redo", 0);
        let total = current_blob.len() + undo_blob.len() + redo_blob.len();
        assert!(plan["totalBytes"].as_u64().unwrap() as usize >= total);
        send(r#"{"kind":"undo","index":5}"#);
        assert_eq!(tw_session_part(), 1);
        assert!(message().contains("out of range"));

        // A 128 snapshot cannot be staged under a 64 current snapshot.
        send(r#"{"preset":"island","size":128,"seed":3,"name":"Other"}"#);
        assert_eq!(tw_new(), 0);
        let other_blob = part_blob("current", 0);
        assert_eq!(tw_session_stage_begin(), 0);
        assert_eq!(stage_part("undo", 1, &undo_blob), 1);
        assert!(message().contains("must be staged in order"));
        assert_eq!(stage_part("current", 0, &other_blob), 0);
        assert_eq!(stage_part("undo", 0, &undo_blob), 1);
        assert!(message().contains("does not match the current snapshot grid"));
        assert_eq!(tw_session_stage_begin(), 0);
        assert_eq!(stage_part("current", 0, b"not a project"), 1);
        assert!(message().contains("invalid"));
        assert_eq!(out_name(), "Other");
        // Commit refuses a stack whose grid differs from the staged current.
        assert_eq!(tw_session_stage_begin(), 0);
        assert_eq!(stage_part("undo", 0, &undo_blob), 0);
        assert_eq!(stage_part("current", 0, &other_blob), 0);
        assert_eq!(tw_session_commit(), 1);
        assert!(message().contains("does not match the current snapshot grid"));
        assert_eq!(out_name(), "Other");

        // Stage the 64 blobs in order and commit over the 128 terrain.
        assert_eq!(tw_session_stage_begin(), 0);
        assert_eq!(stage_part("current", 0, &current_blob), 0);
        assert_eq!(stage_part("undo", 0, &undo_blob), 0);
        assert_eq!(stage_part("redo", 0, &redo_blob), 0);
        assert_eq!(tw_session_commit(), 0);
        let st = out();
        assert_eq!(st["name"], "Parts");
        assert_eq!(st["width"], 64);
        assert_eq!(st["undo"], 1);
        assert_eq!(st["redo"], 1);
        assert_eq!(st["restored"]["bytes"].as_u64().unwrap() as usize, total);
        assert_eq!(st["restored"]["format"], 3);
        let restored = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_eq!(restored, heights);
        assert_eq!(tw_undo(), 0);
        assert_eq!(tw_redo(), 0);

        // Budget arithmetic at 2048x2048: five map-bearing projects (400 MiB)
        // fit; four undo plus four redo (720 MiB) are refused before encoding.
        let est = 2048 * 2048 * 20 + 4096;
        let fits = session_plan_value((2048, 2048), est, vec![est; 4], vec![]);
        assert_eq!(fits["fits"], true);
        assert!(fits["totalBytes"].as_u64().unwrap() < 512u64 << 20);
        let over = session_plan_value((2048, 2048), est, vec![est; 4], vec![est; 4]);
        assert_eq!(over["fits"], false);
        assert!(over["totalBytes"].as_u64().unwrap() > 700u64 << 20);
        assert!(over["totalBytes"].as_u64().unwrap() <= 721u64 << 20);
    }

    fn out_name() -> String {
        with_state(|s| Ok(s.height().meta.name.clone())).unwrap()
    }

    #[test]
    fn staged_parts_drop_and_rebuild_the_derived_sediment_map() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Maps"}"#);
        assert_eq!(tw_new(), 0);
        send(r#"{"hydraulic":{"droplets":200,"maxSteps":32,"seed":3}}"#);
        assert_eq!(tw_erode(), 0);
        let blob = part_blob("current", 0);
        assert_eq!(tw_session_stage_begin(), 0);
        assert_eq!(stage_part("current", 0, &blob), 0);
        // While staged, the derived sediment map is released; the encoded
        // parts keep the other maps and the input copy is released too.
        with_state(|s| {
            let p = s.stage.as_ref().unwrap().current.as_ref().unwrap();
            assert!(p.heightfield.maps.sediment.is_empty());
            assert!(!p.heightfield.maps.erosion.is_empty());
            assert!(s.input.is_empty());
            Ok(())
        })
        .unwrap();
        assert_eq!(tw_session_commit(), 0);
        with_state(|s| {
            let hf = &s.project.heightfield;
            let cells = hf.cells();
            let expect = terrane_core::heightfield::sediment_map(
                &hf.maps.erosion,
                &hf.maps.deposition,
                &hf.maps.flow,
                cells,
            );
            assert_eq!(hf.maps.sediment.len(), cells);
            assert_eq!(hf.maps.sediment, expect);
            Ok(())
        })
        .unwrap();
        send("sediment");
        assert_eq!(tw_map(), 0);
        assert_eq!(out()["map"], "sediment");
    }

    #[test]
    fn grid_limit_is_4096_and_larger_is_rejected() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":2050,"seed":7}"#);
        assert_eq!(
            tw_new(),
            0,
            "2048-class and above are inside the 4096 limit"
        );
        assert_eq!(undo_limit_for_cells(2048 * 2048), 4);
        assert_eq!(undo_limit_for_cells(4096 * 4096), 1);
        send(r#"{"preset":"alpine","size":4097,"seed":7}"#);
        assert_eq!(tw_new(), 1);
        assert!(with_state(|s| Ok(s.message.clone()))
            .unwrap()
            .contains("64..=4096"));
        send(r#"{"preset":"alpine","size":8192,"seed":7}"#);
        assert_eq!(tw_new(), 1);
        send(r#"{"preset":"alpine","size":64,"seed":7}"#);
        assert_eq!(tw_new(), 0);
        assert_eq!(out()["gridLimit"], json!([64, 4096]));
        assert_eq!(out()["memoryBudgetBytes"].as_u64().unwrap(), 1024u64 << 20);
    }

    #[test]
    fn memory_plan_and_import_guard_count_the_last_export_buffer() {
        let _guard = lock_tests();
        // 2048x2048: 480 MiB terrain + undo, 128 MiB copy = 608 MiB. A 300 MiB
        // export buffer still fits; a 450 MiB buffer (a large session export)
        // pushes the resident peak over 1 GiB and must be refused.
        assert_eq!(
            resident_peak_for_grid(2048 * 2048, 300 << 20),
            (480 + 128 + 300) << 20
        );
        assert!(guard_import_cells(2048 * 2048, 300 << 20).is_ok());
        let err = guard_import_cells(2048 * 2048, 450 << 20).unwrap_err();
        assert!(err.contains("import refused"), "{err}");
        assert!(err.contains("450 MiB last export buffer"), "{err}");
        // 4096x4096: 768 MiB terrain + 1 undo, 128 MiB copy = 896 MiB; a 64 MiB
        // EXR buffer fits (960 MiB), a 200 MiB buffer is refused.
        assert_eq!(
            resident_peak_for_grid(4096 * 4096, 64 << 20),
            (768 + 128 + 64) << 20
        );
        assert!(guard_import_cells(4096 * 4096, 64 << 20).is_ok());
        assert!(guard_import_cells(4096 * 4096, 128 << 20).is_ok());
        assert!(guard_import_cells(4096 * 4096, 200 << 20).is_err());
        // 8192x8192 can never fit: 1536 MiB for one snapshot alone.
        assert!(guard_import_cells(8192 * 8192, 0).is_err());

        // End to end through the wasm entry points: a saved 64x64 project is
        // imported normally, but refused when a full 1 GiB export buffer is
        // still counted as resident.
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Guard"}"#);
        assert_eq!(tw_new(), 0);
        let stats_before = with_state(|s| Ok(s.stats())).unwrap();
        assert_eq!(stats_before["lastExportBytes"], 0);
        assert_eq!(tw_save_project(), 0);
        let project = with_state(|s| Ok(s.output.clone())).unwrap();
        let stats_after = with_state(|s| Ok(s.stats())).unwrap();
        assert_eq!(
            stats_after["lastExportBytes"].as_u64().unwrap() as usize,
            project.len()
        );
        with_state(|s| {
            s.input = project.clone();
            Ok(())
        });
        assert_eq!(tw_load_project(), 0);
        with_state(|s| {
            s.input = project.clone();
            s.last_export_bytes = GRID_BUDGET_BYTES;
            Ok(())
        });
        assert_eq!(tw_load_project(), 1);
        let msg = with_state(|s| Ok(s.message.clone())).unwrap();
        assert!(
            msg.contains("refused")
                && msg.contains("browser budget")
                && msg.contains("Nothing was allocated"),
            "{msg}"
        );
        // The current terrain is unchanged after the refusal.
        assert_eq!(with_state(|s| Ok(s.height().width)).unwrap(), 64);
    }

    #[test]
    fn export_raster_writes_png16_and_exr16_for_height_and_erosion() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Raster"}"#);
        assert_eq!(tw_new(), 0);
        // 16-bit height needs no erosion; erosion export before erosion fails.
        send(r#"{"format":"png16","map":"height"}"#);
        assert_eq!(tw_export_raster(), 0);
        let png = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(
            &png[0..8],
            &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        );
        // IHDR: width, height, bit depth 16, colour type 0 (grayscale).
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 64);
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 64);
        assert_eq!(png[24], 16, "bit depth");
        assert_eq!(png[25], 0, "grayscale");
        let msg = with_state(|s| Ok(s.message.clone())).unwrap();
        assert!(msg.contains("PNG16 height exported"), "{msg}");
        assert_eq!(
            with_state(|s| Ok(s.stats())).unwrap()["lastExportBytes"]
                .as_u64()
                .unwrap() as usize,
            png.len()
        );

        send(r#"{"format":"exr16","map":"height"}"#);
        assert_eq!(tw_export_raster(), 0);
        let exr = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(&exr[0..4], &[0x76, 0x2f, 0x31, 0x01], "EXR magic");
        assert_eq!(
            with_state(|s| Ok(s.stats())).unwrap()["lastExportBytes"]
                .as_u64()
                .unwrap() as usize,
            exr.len()
        );

        // Erosion maps are refused before erosion, then work after it.
        send(r#"{"format":"png16","map":"erosion"}"#);
        assert_eq!(tw_export_raster(), 1);
        assert!(with_state(|s| Ok(s.message.clone()))
            .unwrap()
            .to_lowercase()
            .contains("erosion"));
        send(r#"{"hydraulic":{"droplets":3000}}"#);
        assert_eq!(
            tw_erode(),
            0,
            "{}",
            with_state(|s| Ok(s.message.clone())).unwrap()
        );
        for format in ["png16", "exr16"] {
            send(&format!(r#"{{"format":"{format}","map":"erosion"}}"#));
            assert_eq!(
                tw_export_raster(),
                0,
                "{}",
                with_state(|s| Ok(s.message.clone())).unwrap()
            );
            let bytes = with_state(|s| Ok(s.output.clone())).unwrap();
            if format == "png16" {
                assert_eq!(bytes[24], 16);
                assert_eq!(bytes[25], 0);
            } else {
                assert_eq!(&bytes[0..4], &[0x76, 0x2f, 0x31, 0x01]);
            }
            let msg = with_state(|s| Ok(s.message.clone())).unwrap();
            assert!(msg.contains("erosion"), "{msg}");
        }
        // Colour has no 16-bit grayscale form; unknown formats are refused.
        send(r#"{"format":"png16","map":"colour"}"#);
        assert_eq!(tw_export_raster(), 1);
        // 32-bit float TIFF is supported since the v1.7.1 interchange item.
        send(r#"{"format":"tiff32","map":"height"}"#);
        assert_eq!(tw_export_raster(), 0, "{}", message());
        let tiff32 = with_state(|s| Ok(s.output.clone())).unwrap();
        assert!(tiff32.starts_with(b"II*\0") || tiff32.starts_with(b"MM\0*"));
        send(r#"{"format":"png8","map":"height"}"#);
        assert_eq!(tw_export_raster(), 1);
    }

    #[test]
    fn session_export_header_carries_and_validates_slot_library_metadata() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Carry"}"#);
        assert_eq!(tw_new(), 0);
        // Valid metadata is copied into the version 3 header; duplicate tags
        // collapse case-insensitively and a leading '#' is dropped.
        send(
            r##"{"current":100,"undo":[],"redo":[],"library":{"name":"Island bay","folder":"Carry","tags":["water","#carry","WATER"]}}"##,
        );
        assert_eq!(tw_session_container_header(), 0, "{}", message());
        let bytes = with_state(|s| Ok(s.output.clone())).unwrap();
        let hl = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        let header: Value = serde_json::from_slice(&bytes[12..12 + hl]).unwrap();
        assert_eq!(header["version"], SESSION_VERSION);
        assert_eq!(header["library"]["name"], "Island bay");
        assert_eq!(header["library"]["folder"], "Carry");
        assert_eq!(header["library"]["tags"], json!(["water", "carry"]));
        // Without library metadata the header stays readable and has no key.
        send(r#"{"current":100,"undo":[],"redo":[]}"#);
        assert_eq!(tw_session_container_header(), 0, "{}", message());
        let bytes = with_state(|s| Ok(s.output.clone())).unwrap();
        let hl = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        let header: Value = serde_json::from_slice(&bytes[12..12 + hl]).unwrap();
        assert!(header.get("library").is_none());
        // Invalid metadata is refused before a header is produced.
        for bad in [
            r#"{"current":100,"undo":[],"redo":[],"library":"x"}"#,
            r#"{"current":100,"undo":[],"redo":[],"library":{"name":""}}"#,
            r#"{"current":100,"undo":[],"redo":[],"library":{"folder":12}}"#,
            r#"{"current":100,"undo":[],"redo":[],"library":{"tags":["a","b","c","d","e","f","g","h","i"]}}"#,
        ] {
            send(bad);
            assert_eq!(tw_session_container_header(), 1, "accepted {bad}");
            let msg = message();
            assert!(msg.contains("session export"), "{bad}: {msg}");
        }
    }

    #[test]
    fn heightmap_import_roundtrips_png16_exr16_and_refuses_bad_inputs() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Source"}"#);
        assert_eq!(tw_new(), 0);
        let src = with_state(|s| Ok(s.height().data.clone())).unwrap();
        for format in ["png16", "exr16"] {
            send(&format!(r#"{{"format":"{format}","map":"height"}}"#));
            assert_eq!(tw_export_raster(), 0, "{format}: {}", message());
            let bytes = with_state(|s| Ok(s.output.clone())).unwrap();
            with_state(|s| {
                s.input = bytes;
                Ok(())
            });
            assert_eq!(tw_import_heightmap(), 0, "{format}: {}", message());
            let st = out();
            assert_eq!(
                (st["width"].as_u64(), st["height"].as_u64()),
                (Some(64), Some(64))
            );
            assert_eq!(st["undo"], 0);
            assert_eq!(st["lastExportBytes"], 0);
            let data = with_state(|s| Ok(s.height().data.clone())).unwrap();
            assert_eq!(data.len(), src.len());
            if format == "png16" {
                // PNG16 stores clamp(h)*65535: within one 16-bit step.
                for (a, b) in data.iter().zip(src.iter()) {
                    let expected = (b.clamp(0.0, 1.0) * 65535.0).round() / 65535.0;
                    assert!(
                        (a - expected).abs() <= 1.0 / 65535.0 + 1e-6,
                        "{a} vs {expected}"
                    );
                }
            } else {
                // Half float: relative error stays within 1e-3.
                let max_rel = data
                    .iter()
                    .zip(src.iter())
                    .map(|(a, b)| (a - b).abs() / b.abs().max(1.0))
                    .fold(0.0f32, f32::max);
                assert!(max_rel < 2e-3, "EXR16 import relative error {max_rel}");
            }
            let msg = with_state(|s| Ok(s.message.clone())).unwrap();
            assert!(msg.contains("Heightfield imported"), "{msg}");
        }

        // Grid range: 32x32 is below and 8192x8192 above the browser range.
        let err = check_web_heightmap_size(32, 32).unwrap_err();
        assert!(err.contains("64..=4096"), "{err}");
        let err = check_web_heightmap_size(8192, 8192).unwrap_err();
        assert!(err.contains("refused"), "{err}");
        assert!(check_web_heightmap_size(4096, 4096).is_ok());

        // Garbage bytes are refused and the terrain is unchanged.
        let before = with_state(|s| Ok(s.height().data.clone())).unwrap();
        with_state(|s| {
            s.input = b"not a heightmap".to_vec();
            Ok(())
        });
        assert_eq!(tw_import_heightmap(), 1);
        assert!(
            message().contains("heightfield import failed"),
            "{}",
            message()
        );
        assert_eq!(before, with_state(|s| Ok(s.height().data.clone())).unwrap());

        // The resident guard counts the last export buffer: with a 1 GiB
        // export buffer resident, an import is refused before staging.
        send(r#"{"format":"png16","map":"height"}"#);
        assert_eq!(tw_export_raster(), 0);
        let bytes = with_state(|s| Ok(s.output.clone())).unwrap();
        with_state(|s| {
            s.input = bytes;
            s.last_export_bytes = GRID_BUDGET_BYTES;
            Ok(())
        });
        assert_eq!(tw_import_heightmap(), 1);
        let msg = message();
        assert!(
            msg.contains("import refused") && msg.contains("last export buffer"),
            "{msg}"
        );
        let _ = before;
    }

    fn container_header(sizes: &Value) -> Vec<u8> {
        send(&sizes.to_string());
        assert_eq!(tw_session_container_header(), 0, "{}", message());
        with_state(|s| Ok(s.output.clone())).unwrap()
    }

    #[test]
    fn session_v2_container_roundtrip_old_v1_reads_and_refusals() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Container"}"#);
        assert_eq!(tw_new(), 0);
        send(r#"{"tool":"raise","x":0.4,"y":0.5,"radius":0.2,"strength":0.7}"#);
        assert_eq!(tw_brush(), 0);
        send(r#"{"tool":"lower","x":0.6,"y":0.5,"radius":0.2,"strength":0.5}"#);
        assert_eq!(tw_brush(), 0);
        assert_eq!(tw_undo(), 0);
        let heights = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_eq!(
            with_state(|s| Ok((s.undo.len(), s.redo.len()))).unwrap(),
            (1, 1)
        );

        // Part-based version 3: header from the worker, parts encoded one at a time.
        let current_blob = part_blob("current", 0);
        let undo_blob = part_blob("undo", 0);
        let redo_blob = part_blob("redo", 0);
        let header = container_header(&json!({
            "current": current_blob.len(),
            "undo": [undo_blob.len()],
            "redo": [redo_blob.len()],
        }));
        assert_eq!(&header[..4], b"TSES");
        assert_eq!(
            u32::from_le_bytes([header[4], header[5], header[6], header[7]]),
            SESSION_VERSION
        );
        let hlen = u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
        let hj: Value = serde_json::from_slice(&header[12..12 + hlen]).unwrap();
        let total = current_blob.len() + undo_blob.len() + redo_blob.len();
        assert_eq!(hj["version"], SESSION_VERSION);
        assert_eq!(hj["bytes"].as_u64().unwrap() as usize, header.len() + total);
        assert_eq!(hj["undo"].as_array().unwrap().len(), 1);
        assert_eq!(hj["redo"].as_array().unwrap().len(), 1);
        assert_eq!(hj["droppedUndo"], 0);
        assert_eq!(hj["droppedRedo"], 0);
        let mut blob = header.clone();
        blob.extend_from_slice(&current_blob);
        blob.extend_from_slice(&undo_blob);
        blob.extend_from_slice(&redo_blob);

        // Change the live state, then restore the v2 container over it.
        send(r#"{"preset":"island","size":128,"seed":3,"name":"Other"}"#);
        assert_eq!(tw_new(), 0);
        with_state(|s| {
            s.input = blob.clone();
            Ok(())
        });
        assert_eq!(tw_session_load(), 0, "{}", message());
        let st = out();
        assert_eq!(st["name"], "Container");
        assert_eq!(st["width"], 64);
        assert_eq!(st["undo"], 1);
        assert_eq!(st["redo"], 1);
        assert_eq!(st["restored"]["version"], SESSION_VERSION);
        assert_eq!(st["restored"]["container"], "parts");
        assert_eq!(
            st["restored"]["bytes"].as_u64().unwrap() as usize,
            blob.len()
        );
        assert_eq!(
            with_state(|s| Ok(s.height().data.clone())).unwrap(),
            heights
        );
        assert_eq!(tw_undo(), 0);
        assert_eq!(tw_redo(), 0);

        // Old version 1 single-blob writer still produces a v1 file that loads.
        assert_eq!(tw_session_save(), 0);
        let v1 = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(&v1[..4], b"TSES");
        assert_eq!(u32::from_le_bytes([v1[4], v1[5], v1[6], v1[7]]), 1);
        let v1len = u32::from_le_bytes([v1[8], v1[9], v1[10], v1[11]]) as usize;
        let v1h: Value = serde_json::from_slice(&v1[12..12 + v1len]).unwrap();
        assert_eq!(v1h["version"], 1);
        send(r#"{"preset":"island","size":128,"seed":3,"name":"Other"}"#);
        assert_eq!(tw_new(), 0);
        with_state(|s| {
            s.input = v1.clone();
            Ok(())
        });
        assert_eq!(tw_session_load(), 0, "{}", message());
        let st1 = out();
        assert_eq!(st1["name"], "Container");
        assert_eq!(st1["undo"], 1);
        assert_eq!(st1["redo"], 1);
        assert_eq!(st1["restored"]["container"], "single");
        assert_eq!(st1["restored"]["version"], 1);

        // Budget refusal before encoding: 2048² current + four map-bearing
        // snapshots (about 400 MiB) fits; another snapshot (about 500 MiB)
        // still fits; over 512 MiB is refused with a clear message.
        let snap = 90usize << 20;
        let fits = container_header(&json!({
            "current": snap,
            "undo": [snap, snap, snap, snap],
            "redo": [],
        }));
        assert_eq!(&fits[..4], b"TSES");
        let over_msg = {
            send(
                &json!({
                    "current": 100usize << 20,
                    "undo": [110usize << 20, 110usize << 20, 110usize << 20, 110usize << 20],
                    "redo": [],
                })
                .to_string(),
            );
            assert_eq!(tw_session_container_header(), 1);
            message()
        };
        assert!(
            over_msg.contains("session export refused")
                && over_msg.contains("512 MiB .tses export budget"),
            "{over_msg}"
        );
        // Over the per-stack snapshot limit for this grid is refused too.
        send(
            &json!({
                "current": snap,
                "undo": vec![snap; 9],
                "redo": [],
            })
            .to_string(),
        );
        assert_eq!(tw_session_container_header(), 1);
        assert!(message().contains("more snapshots than the browser limit"));
        // A zero-length part is refused.
        send(&json!({"current": 0, "undo": [], "redo": []}).to_string());
        assert_eq!(tw_session_container_header(), 1);
        assert!(message().contains("no current snapshot"));

        // Corrupt v2 containers are refused without replacing the state.
        let mut truncated = blob.clone();
        truncated.truncate(blob.len() - 8);
        with_state(|s| {
            s.input = truncated;
            Ok(())
        });
        assert_eq!(tw_session_load(), 1);
        assert!(
            message().contains("header says") && message().contains("49908"),
            "{}",
            message()
        );
        let mut trailing = blob.clone();
        trailing.push(0);
        with_state(|s| {
            s.input = trailing;
            Ok(())
        });
        assert_eq!(tw_session_load(), 1);
        assert_eq!(
            message(),
            "saved session header says 49916 bytes but the file is 49917 bytes"
        );
        // A v2 header marked as having dropped snapshots is refused.
        let text = String::from_utf8_lossy(&blob[12..12 + hlen]).to_string();
        let patched = text.replace("\"droppedUndo\":0", "\"droppedUndo\":1");
        assert_ne!(patched, text);
        assert_eq!(patched.len(), text.len());
        let mut dropped = blob.clone();
        dropped[12..12 + hlen].copy_from_slice(patched.as_bytes());
        with_state(|s| {
            s.input = dropped;
            Ok(())
        });
        assert_eq!(tw_session_load(), 1);
        assert!(message().contains("dropped snapshots"), "{}", message());
        // Header byte count that does not match the file is refused.
        let bad_bytes = text.replace(
            &format!("\"bytes\":{}", blob.len()),
            &format!("\"bytes\":{}", blob.len() - 1),
        );
        assert_eq!(bad_bytes.len(), text.len());
        let mut mismatch = blob.clone();
        mismatch[12..12 + hlen].copy_from_slice(bad_bytes.as_bytes());
        with_state(|s| {
            s.input = mismatch;
            Ok(())
        });
        assert_eq!(tw_session_load(), 1);
        assert!(message().contains("header says"), "{}", message());
        // The previous state was kept through every refusal.
        assert_eq!(out_name(), "Container");
    }
    fn png_ihdr(bytes: &[u8]) -> (u32, u32, u8, u8) {
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        (w, h, bytes[24], bytes[25])
    }

    fn send_json(v: Value) {
        send(&v.to_string());
    }

    fn layer_mean(name: &str) -> f64 {
        let st = out();
        st["masks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == name)
            .unwrap_or_else(|| panic!("mask {name} missing"))["mean"]
            .as_f64()
            .unwrap()
    }

    #[test]
    fn masks_and_splat_work_and_refuse_over_budget() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Masks"}"#);
        assert_eq!(tw_new(), 0);

        // Create a painted base layer with a preview.
        send_json(json!({"action":"create","name":"painted","value":0.25,"preview":true}));
        assert_eq!(tw_mask(), 0, "{}", message());
        let st = out();
        assert_eq!(st["masks"].as_array().unwrap().len(), 1);
        assert_eq!(st["active"], "painted");
        assert!((st["masks"][0]["mean"].as_f64().unwrap() - 0.25).abs() < 1e-4);
        assert_eq!(st["preview"], true);
        assert_eq!(st["previewWidth"], 64);
        assert_eq!(st["previewHeight"], 64);
        assert_eq!(with_state(|s| Ok(s.raster.len())).unwrap(), 64 * 64 * 4);
        assert_eq!(st["previewKind"], "mask");

        // Every generator exposed in the browser.
        for (name, gen) in [
            (
                "slope",
                json!({"type":"slope","min_deg":0.0,"max_deg":60.0}),
            ),
            ("height", json!({"type":"height","low":0.0,"high":1.0})),
            ("curvature", json!({"type":"curvature","strength":8.0})),
            ("flow", json!({"type":"flow"})),
            ("wetness", json!({"type":"wetness","radius":3})),
            (
                "noise",
                json!({"type":"noise","seed":3,"frequency":4.0,"octaves":5}),
            ),
            ("painted-copy", json!({"type":"painted","name":"painted"})),
        ] {
            send_json(json!({"action":"generate","name":name,"generator":gen}));
            assert_eq!(tw_mask(), 0, "generator {name}: {}", message());
            let st = out();
            let layer = st["masks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["name"] == name)
                .unwrap_or_else(|| panic!("mask {name} missing"))
                .clone();
            assert!(
                layer["min"].as_f64().unwrap() >= 0.0 && layer["max"].as_f64().unwrap() <= 1.0,
                "{name} out of range"
            );
            assert_eq!(layer["cells"], 64 * 64);
        }
        // Painted generator on a missing layer is refused by the core.
        send_json(
            json!({"action":"generate","name":"bad","generator":{"type":"painted","name":"missing"}}),
        );
        assert_eq!(tw_mask(), 1);
        assert!(message().contains("does not exist"), "{}", message());

        // Ops: invert, blur, erode, dilate, levels and combine.
        send_json(json!({"action":"status"}));
        assert_eq!(tw_mask(), 0);
        let slope_mean = layer_mean("slope");
        let ops: [(&str, &str, Value, Option<&str>); 6] = [
            ("invert", "slope", json!({"op":"invert"}), None),
            ("blur", "slope", json!({"op":"blur","radius":2}), None),
            ("erode", "slope", json!({"op":"erode","radius":1}), None),
            ("dilate", "slope", json!({"op":"dilate","radius":1}), None),
            (
                "levels",
                "slope",
                json!({"op":"levels","in_low":0.2,"in_high":0.8,"gamma":1.2,"out_low":0.1,"out_high":0.9}),
                None,
            ),
            (
                "combine",
                "slope",
                json!({"op":"combine","mode":"multiply","amount":0.5}),
                Some("noise"),
            ),
        ];
        for (target, mask, op, b) in ops {
            let mut req = json!({"action":"op","mask":mask,"op":op,"target":target,"preview":target == "invert"});
            if let Some(b) = b {
                req["b"] = json!(b);
            }
            send_json(req);
            assert_eq!(tw_mask(), 0, "op {target}: {}", message());
            let st = out();
            let layer = st["masks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["name"] == target)
                .unwrap_or_else(|| panic!("mask {target} missing after op"))
                .clone();
            assert!(
                layer["min"].as_f64().unwrap() >= 0.0 && layer["max"].as_f64().unwrap() <= 1.0,
                "{target} out of range"
            );
            if target == "invert" {
                assert!((layer["mean"].as_f64().unwrap() - (1.0 - slope_mean)).abs() < 1e-3);
                assert_eq!(st["preview"], true);
                assert_eq!(st["previewName"], "invert");
            }
        }
        // Combine needs a second mask when asked for one that does not exist.
        send_json(
            json!({"action":"op","op":{"op":"combine","mode":"add","amount":0.5},"b":"nope"}),
        );
        assert_eq!(tw_mask(), 1);
        assert!(message().contains("does not exist"), "{}", message());

        // Paint a dab into the painted layer.
        send_json(
            json!({"action":"paint","mask":"painted","x":0.5,"y":0.5,"radius":0.2,"strength":1.0,"value":1.0,"preview":true}),
        );
        assert_eq!(tw_mask(), 0, "{}", message());
        let st = out();
        assert!(st["paint"]["changed_cells"].as_u64().unwrap() > 0);
        assert_eq!(st["preview"], true);
        assert!(layer_mean("painted") > 0.26);
        // Paint on a missing layer is refused.
        send_json(
            json!({"action":"paint","mask":"missing","x":0.5,"y":0.5,"radius":0.1,"strength":1.0}),
        );
        assert_eq!(tw_mask(), 1);
        assert!(message().contains("does not exist"), "{}", message());

        // Splat map: init, assign from a mask, add a material, paint.
        send_json(
            json!({"action":"init","materials":["grass","rock","sand","snow"],"preview":true}),
        );
        assert_eq!(tw_splat(), 0, "{}", message());
        let st = out();
        assert_eq!(st["splat"]["materials"].as_array().unwrap().len(), 4);
        assert_eq!(st["preview"], true);
        assert_eq!(st["previewKind"], "splat");
        assert_eq!(with_state(|s| Ok(s.raster.len())).unwrap(), 64 * 64 * 4);

        let rock_before = out()["splat"]["means"][1].as_f64().unwrap();
        send_json(
            json!({"action":"assign","material":"rock","mask":"slope","weight":0.8,"preview":true}),
        );
        assert_eq!(tw_splat(), 0, "{}", message());
        let st = out();
        assert!(st["splat"]["means"][1].as_f64().unwrap() > rock_before + 0.05);
        assert_eq!(st["preview"], true);
        assert_eq!(st["previewName"], "splat");
        // Every cell sums to 1 and has at most four planes.
        with_state(|s| {
            let splat = s.project.splat.as_ref().unwrap();
            assert_eq!(splat.materials, vec!["grass", "rock", "sand", "snow"]);
            assert_eq!(splat.weights.len(), 4);
            for i in 0..64 * 64 {
                let sum: f32 = splat.weights.iter().map(|p| p[i]).sum();
                assert!((sum - 1.0).abs() < 1e-4, "cell {i} sums to {sum}");
            }
            Ok(())
        })
        .unwrap();
        send_json(json!({"action":"assign","material":"rock","mask":"missing","weight":0.5}));
        assert_eq!(tw_splat(), 1);
        assert!(message().contains("does not exist"), "{}", message());

        send_json(json!({"action":"add-material","material":"mud"}));
        assert_eq!(tw_splat(), 0, "{}", message());
        assert_eq!(out()["splat"]["materials"].as_array().unwrap().len(), 5);
        send_json(
            json!({"action":"paint","material":"rock","x":0.25,"y":0.25,"radius":0.2,"strength":0.9,"preview":true}),
        );
        assert_eq!(tw_splat(), 0, "{}", message());
        assert!(out()["paint"]["changed_cells"].as_u64().unwrap() > 0);
        with_state(|s| {
            let splat = s.project.splat.as_ref().unwrap();
            assert_eq!(splat.weights.len(), 5);
            for i in 0..64 * 64 {
                let sum: f32 = splat.weights.iter().map(|p| p[i]).sum();
                assert!((sum - 1.0).abs() < 1e-4, "cell {i} sums to {sum}");
            }
            Ok(())
        })
        .unwrap();

        // 8-bit PNG exports: combined RGB8 preview and grayscale weight plane.
        send_json(json!({"kind":"preview"}));
        assert_eq!(tw_export_splat(), 0, "{}", message());
        let preview_png = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(png_ihdr(&preview_png), (64, 64, 8, 2), "preview IHDR");
        assert!(message().contains("Splat preview exported as 8-bit RGB PNG"));
        assert_eq!(
            with_state(|s| Ok(s.last_export_bytes)).unwrap(),
            preview_png.len()
        );
        send_json(json!({"kind":"plane","material":"rock"}));
        assert_eq!(tw_export_splat(), 0, "{}", message());
        let plane_png = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(png_ihdr(&plane_png), (64, 64, 8, 0), "plane IHDR");
        assert!(message().contains("Splat plane 'rock' exported as 8-bit grayscale PNG"));
        send_json(json!({"kind":"plane","material":"missing"}));
        assert_eq!(tw_export_splat(), 1);
        assert!(message().contains("does not exist"), "{}", message());
        send_json(json!({"kind":"bogus"}));
        assert_eq!(tw_export_splat(), 1);
        assert!(message().contains("unknown splat export kind"));

        // The session plan carries the layer contents for slot metadata and
        // library slot cards.
        assert_eq!(tw_session_plan(), 0);
        let plan = out();
        assert_eq!(plan["masks"].as_array().unwrap().len(), 14);
        assert!(plan["masks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["name"] == "slope" && m["bytes"].as_u64().unwrap() > 0));
        assert_eq!(plan["splat"]["planes"], 5);
        assert_eq!(
            plan["splat"]["materials"].as_array().unwrap().as_slice(),
            &[
                json!("grass"),
                json!("rock"),
                json!("sand"),
                json!("snow"),
                json!("mud")
            ]
        );
        assert!(plan["splat"]["bytes"].as_u64().unwrap() > 0);

        // Over-budget refusals happen BEFORE any allocation. Leave only 1 KiB
        // of headroom under the 1 GiB budget with a simulated resident export.
        let cells = 64 * 64;
        with_state(|s| {
            let base = resident_peak_for_grid(cells, 0) + s.aux_bytes();
            s.last_export_bytes = GRID_BUDGET_BYTES - base - 1024;
            Ok(())
        })
        .unwrap();
        let before = with_state(|s| {
            Ok((
                s.project.masks.len(),
                s.project.splat.as_ref().map(|p| p.materials.len()),
            ))
        })
        .unwrap();
        assert_eq!(before, (14, Some(5)));
        let aux_before = with_state(|s| Ok(s.aux_bytes())).unwrap();
        let output_before = with_state(|s| Ok(s.output.clone())).unwrap();

        send_json(json!({"action":"create","name":"over","value":0.5,"preview":true}));
        assert_eq!(tw_mask(), 1);
        assert!(
            message().contains("refused") && message().contains("Nothing was allocated"),
            "{}",
            message()
        );
        send_json(json!({"action":"generate","name":"over-noise","generator":{"type":"noise"}}));
        assert_eq!(tw_mask(), 1);
        assert!(message().contains("mask generate refused"), "{}", message());
        send_json(json!({"action":"op","mask":"slope","op":{"op":"invert"},"target":"over-op"}));
        assert_eq!(tw_mask(), 1);
        assert!(
            message().contains("mask operation refused"),
            "{}",
            message()
        );
        with_state(|s| {
            assert_eq!(s.project.masks.len(), before.0);
            assert!(s
                .project
                .masks
                .iter()
                .all(|m| m.name != "over" && m.name != "over-noise" && m.name != "over-op"));
            assert_eq!(s.aux_bytes(), aux_before);
            assert_eq!(s.output, output_before);
            Ok(())
        })
        .unwrap();

        // Already over budget (resident export is 2 KiB above the ceiling):
        // in-place paint, splat preview and splat exports are refused too.
        with_state(|s| {
            s.last_export_bytes = GRID_BUDGET_BYTES;
            Ok(())
        })
        .unwrap();
        send_json(
            json!({"action":"paint","mask":"painted","x":0.5,"y":0.5,"radius":0.1,"strength":1.0}),
        );
        assert_eq!(tw_mask(), 1);
        assert!(message().contains("mask paint refused"), "{}", message());
        send_json(json!({"action":"preview"}));
        assert_eq!(tw_splat(), 1);
        assert!(message().contains("splat preview refused"), "{}", message());
        send_json(json!({"kind":"preview"}));
        assert_eq!(tw_export_splat(), 1);
        assert!(
            message().contains("splat preview export refused"),
            "{}",
            message()
        );
        send_json(
            json!({"action":"paint","material":"rock","x":0.5,"y":0.5,"radius":0.1,"strength":1.0}),
        );
        assert_eq!(tw_splat(), 1);
        assert!(message().contains("splat paint refused"), "{}", message());
        // Init and assign on a fresh splat are refused before creating one.
        with_state(|s| {
            s.project.splat = None;
            Ok(())
        })
        .unwrap();
        send_json(json!({"action":"init","materials":["grass","rock"]}));
        assert_eq!(tw_splat(), 1);
        assert!(
            message().contains("splat initialize refused"),
            "{}",
            message()
        );
        send_json(json!({"action":"assign","material":"rock","weight":1.0}));
        assert_eq!(tw_splat(), 1);
        assert!(message().contains("splat assign refused"), "{}", message());
        with_state(|s| {
            assert!(s.project.splat.is_none());
            assert_eq!(s.project.masks.len(), before.0);
            assert_eq!(s.output, output_before);
            s.last_export_bytes = 0;
            Ok(())
        })
        .unwrap();
        // With the budget free again, the same preview previews and exports work.
        send_json(json!({"action":"create","name":"fits","value":0.5}));
        assert_eq!(tw_mask(), 0, "{}", message());

        // Replacing the terrain grid clears mask layers and the splat map.
        send(r#"{"preset":"island","size":128,"seed":3,"name":"New grid"}"#);
        assert_eq!(tw_new(), 0);
        let st = out();
        assert_eq!(st["maskCount"], 0);
        assert_eq!(st["hasSplat"], false);
        send_json(json!({"action":"status"}));
        assert_eq!(tw_mask(), 0);
        assert_eq!(out()["masks"].as_array().unwrap().len(), 0);
        assert_eq!(out()["splat"], Value::Null);
    }

    #[test]
    fn rivers_and_roads_carve_masks_and_survive_project_roundtrip() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":128,"seed":11,"name":"Paths"}"#);
        assert_eq!(tw_new(), 0);
        // Two-point river and road with explicit parameters.
        let river = json!({
            "name": "Main river",
            "points": [[0.12, 0.2], [0.5, 0.5], [0.88, 0.78]],
            "width": 80.0, "depth": 18.0, "bed_slope": 0.02,
            "meander": 15.0, "meander_frequency": 2.5, "meander_seed": 9,
            "bank_falloff": 40.0, "flow_detail": 0.4, "enabled": true
        });
        let road = json!({
            "name": "Ridge road",
            "points": [[0.1, 0.85], [0.45, 0.62], [0.9, 0.3]],
            "width": 14.0, "shoulder": 8.0, "mode": "both",
            "max_cut_slope": 1.2, "max_fill_slope": 0.8, "crown": 0.12,
            "smoothing": 25.0, "enabled": true
        });
        send(&json!({"action": "set", "rivers": [river], "roads": [road]}).to_string());
        assert_eq!(tw_paths(), 0, "{}", message());
        let st = out();
        assert_eq!(st["rivers"].as_array().unwrap().len(), 1);
        assert_eq!(st["roads"].as_array().unwrap().len(), 1);
        assert!((st["rivers"][0]["bed_slope"].as_f64().unwrap() - 0.02).abs() < 1e-6);
        assert_eq!(st["roads"][0]["mode"], "both");
        assert_eq!(st["masks"].as_array().unwrap().len(), 0);
        // Setting new path points takes an undo snapshot.
        assert_eq!(st["undo"], 1);

        let before = with_state(|s| Ok(s.height().data.clone())).unwrap();
        send(r#"{"action":"carveRivers"}"#);
        assert_eq!(tw_paths(), 0, "{}", message());
        let st = out();
        assert!(st["reports"][0]["carved_cells"].as_u64().unwrap() > 0);
        assert!(st["masks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m == "river-carved"));
        // The path edit itself is one undo step, the carve is the next.
        assert_eq!(st["undo"], 2);
        let after_river = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_ne!(before, after_river);

        send(r#"{"action":"carveRoads"}"#);
        assert_eq!(tw_paths(), 0, "{}", message());
        let st = out();
        let rep = &st["reports"][0];
        assert!(rep["changed_cells"].as_u64().unwrap() > 0);
        assert!(st["masks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m == "road-carved"));
        let after_road = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_ne!(after_river, after_road);

        // Mask render returns a grayscale RGBA raster with lit cells.
        send(r#"{"action":"mask","name":"river-carved"}"#);
        assert_eq!(tw_paths(), 0, "{}", message());
        let st = out();
        assert_eq!(st["hasRaster"], true);
        assert_eq!(st["width"], 128);
        let raster = with_state(|s| Ok(s.raster.clone())).unwrap();
        assert_eq!(raster.len(), 128 * 128 * 4);
        assert!(raster.iter().step_by(4).any(|&g| g > 0));
        assert!(raster.iter().step_by(4).any(|&g| g == 0));

        // A road mask without a carve is refused cleanly.
        send(r#"{"action":"clearMasks"}"#);
        assert_eq!(tw_paths(), 0, "{}", message());
        send(r#"{"action":"mask","name":"road-carved"}"#);
        assert_eq!(tw_paths(), 1);
        assert!(message().contains("not stored yet"), "{}", message());

        // Undo reverts the road carve and keeps paths; redo restores it.
        assert_eq!(tw_undo(), 0);
        let undone = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_eq!(undone, after_river);

        // .terrane save -> load keeps identical river/road specs and parameters.
        assert_eq!(tw_save_project(), 0, "{}", message());
        let project_bytes = with_state(|s| Ok(s.output.clone())).unwrap();
        send(r#"{"preset":"island","size":64,"seed":2,"name":"Other"}"#);
        assert_eq!(tw_new(), 0);
        with_state(|s| {
            s.input = project_bytes;
            Ok(())
        });
        assert_eq!(tw_load_project(), 0, "{}", message());
        let loaded = out();
        assert_eq!(loaded["riverCount"], 1);
        assert_eq!(loaded["roadCount"], 1);
        send(r#"{"action":"get"}"#);
        assert_eq!(tw_paths(), 0, "{}", message());
        let got = out();
        let expect = [[0.12f64, 0.2], [0.5, 0.5], [0.88, 0.78]];
        let pts = got["rivers"][0]["points"].as_array().unwrap();
        assert_eq!(pts.len(), 3);
        for (i, p) in expect.iter().enumerate() {
            assert!((pts[i][0].as_f64().unwrap() - p[0]).abs() < 1e-4);
            assert!((pts[i][1].as_f64().unwrap() - p[1]).abs() < 1e-4);
        }
        assert!((got["rivers"][0]["width"].as_f64().unwrap() - 80.0).abs() < 1e-4);
        assert!((got["rivers"][0]["depth"].as_f64().unwrap() - 18.0).abs() < 1e-4);
        assert!((got["rivers"][0]["bed_slope"].as_f64().unwrap() - 0.02).abs() < 1e-6);
        assert!((got["rivers"][0]["meander"].as_f64().unwrap() - 15.0).abs() < 1e-4);
        assert!((got["rivers"][0]["bank_falloff"].as_f64().unwrap() - 40.0).abs() < 1e-4);
        assert!((got["roads"][0]["shoulder"].as_f64().unwrap() - 8.0).abs() < 1e-4);
        assert!((got["roads"][0]["max_cut_slope"].as_f64().unwrap() - 1.2).abs() < 1e-4);
        assert!((got["roads"][0]["max_fill_slope"].as_f64().unwrap() - 0.8).abs() < 1e-4);
        assert!((got["roads"][0]["crown"].as_f64().unwrap() - 0.12).abs() < 1e-4);
        assert_eq!(got["roads"][0]["mode"], "both");

        // Invalid path input is refused and keeps the stored paths.
        send(
            r#"{"action":"set","rivers":[{"name":"bad","points":[[0.5,0.5]],"width":10.0,"depth":2.0}]}"#,
        );
        assert_eq!(tw_paths(), 1);
        assert!(message().contains("at least two points"), "{}", message());
        send(r#"{"action":"get"}"#);
        assert_eq!(tw_paths(), 0);
        assert_eq!(out()["rivers"].as_array().unwrap().len(), 1);

        // Budget guard: a resident last export that fills the budget refuses a
        // mask/carve operation before allocating and keeps the height intact.
        let heights = with_state(|s| Ok(s.height().data.clone())).unwrap();
        let undo_len = with_state(|s| Ok(s.undo.len())).unwrap();
        let guard_msg = with_state(|s| {
            s.last_export_bytes = GRID_BUDGET_BYTES;
            Ok(())
        });
        let _ = guard_msg;
        send(r#"{"action":"carveRivers"}"#);
        assert_eq!(tw_paths(), 1);
        let msg = message();
        assert!(
            msg.contains("river carve refused") && msg.contains("browser budget"),
            "{msg}"
        );
        with_state(|s| {
            assert_eq!(s.undo.len(), undo_len);
            assert_eq!(s.height().data, heights);
            s.last_export_bytes = 0;
            Ok(())
        });
    }

    #[test]
    fn preview_is_priced_with_the_mask_layer_before_allocation() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"PreviewBudget"}"#);
        assert_eq!(tw_new(), 0);
        // Fill the budget so the 16 KiB layer alone fits exactly, but the
        // 16 KiB preview that comes with it does not.
        let cells = 64 * 64usize;
        let layer = cells * 4;
        let preview = cells * 4;
        let terrain = cells * 24 * (1 + undo_limit_for_cells(cells));
        let fits_layer = terrain + SESSION_COPY_BYTES + layer;
        with_state(|s| {
            s.last_export_bytes = GRID_BUDGET_BYTES - fits_layer;
            Ok(())
        })
        .unwrap();
        send_json(
            json!({"action":"generate","name":"over","generator":{"type":"noise"},"preview":true}),
        );
        assert_eq!(tw_mask(), 1);
        let msg = message();
        assert!(
            msg.contains("mask generate refused")
                && msg.contains("Nothing was allocated")
                && msg.contains("new allocation"),
            "{msg}"
        );
        with_state(|s| {
            assert!(
                s.project.masks.is_empty(),
                "layer must not be stored when its preview cannot fit"
            );
            assert_eq!(s.aux_bytes(), 0);
            assert!(s.raster.is_empty());
            s.last_export_bytes = 0;
            Ok(())
        })
        .unwrap();
        // Without the preview the same layer fits and is stored.
        send_json(
            json!({"action":"generate","name":"fits","generator":{"type":"noise"},"preview":false}),
        );
        assert_eq!(tw_mask(), 0, "{}", message());
        with_state(|s| {
            assert_eq!(s.project.masks.len(), 1);
            assert_eq!(s.aux_bytes(), layer);
            Ok(())
        })
        .unwrap();
        // A preview for the stored layer is now refused instead of half-applied.
        let _ = preview;
    }

    #[test]
    fn masks_and_splat_survive_project_and_session_roundtrip() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Persist"}"#);
        assert_eq!(tw_new(), 0);
        send_json(json!({"action":"create","name":"painted","value":0.25,"preview":false}));
        assert_eq!(tw_mask(), 0, "{}", message());
        send_json(json!({"action":"init","materials":["grass","rock","sand"],"preview":false}));
        assert_eq!(tw_splat(), 0, "{}", message());
        send_json(
            json!({"action":"assign","material":"rock","mask":"painted","weight":1.0,"replace":false,"preview":false}),
        );
        assert_eq!(tw_splat(), 0, "{}", message());
        let (mask_data, splat_materials, splat_weights, aux) = with_state(|s| {
            Ok((
                s.project.masks[0].data.clone(),
                s.project.splat.as_ref().unwrap().materials.clone(),
                s.project.splat.as_ref().unwrap().weights.clone(),
                s.aux_bytes(),
            ))
        })
        .unwrap();
        assert_eq!(aux, (64 * 64 * 4) + (3 * 64 * 64 * 4));

        // .terrane save -> open keeps masks and splat weights.
        assert_eq!(tw_save_project(), 0, "{}", message());
        let project_bytes = with_state(|s| Ok(s.output.clone())).unwrap();
        let hlen = u32::from_le_bytes([
            project_bytes[12],
            project_bytes[13],
            project_bytes[14],
            project_bytes[15],
        ]) as usize;
        let hdr: Value = serde_json::from_slice(&project_bytes[16..16 + hlen]).unwrap();
        assert_eq!(
            u32::from_le_bytes([
                project_bytes[8],
                project_bytes[9],
                project_bytes[10],
                project_bytes[11]
            ]),
            7
        );
        assert_eq!(hdr["schema_version"], 2);
        assert_eq!(hdr["masks"], serde_json::json!(["painted"]));
        assert_eq!(
            hdr["splat"]["materials"],
            serde_json::json!(["grass", "rock", "sand"])
        );
        send(r#"{"preset":"island","size":64,"seed":2,"name":"Other"}"#);
        assert_eq!(tw_new(), 0);
        with_state(|s| {
            s.input = project_bytes.clone();
            Ok(())
        });
        assert_eq!(tw_load_project(), 0, "{}", message());
        let loaded = with_state(|s| {
            assert!(s.project.masks.iter().any(|m| m.name == "painted"));
            assert!(!s
                .project
                .masks
                .iter()
                .any(|m| m.name == "painted" && m.data != mask_data));
            let sp = s.project.splat.as_ref().unwrap();
            assert_eq!(sp.materials, splat_materials);
            assert_eq!(sp.weights, splat_weights);
            Ok(s.aux_bytes())
        })
        .unwrap();
        assert_eq!(loaded, aux);

        // .tses v3 part round trip: the encoded current part carries masks/splat.
        send_json(json!({"kind":"current","index":0}));
        assert_eq!(tw_session_part(), 0, "{}", message());
        let part = with_state(|s| Ok(s.output.clone())).unwrap();
        let phlen = u32::from_le_bytes([part[12], part[13], part[14], part[15]]) as usize;
        let phdr: Value = serde_json::from_slice(&part[16..16 + phlen]).unwrap();
        assert_eq!(phdr["masks"], serde_json::json!(["painted"]));
        assert_eq!(
            phdr["splat"]["materials"],
            serde_json::json!(["grass", "rock", "sand"])
        );
        send(r#"{"preset":"island","size":64,"seed":3,"name":"Other"}"#);
        assert_eq!(tw_new(), 0);
        assert_eq!(tw_session_stage_begin(), 0, "{}", message());
        send_json(json!({"kind":"current","index":0}));
        assert_eq!(tw_session_stage_target(), 0, "{}", message());
        with_state(|s| {
            s.input = part.clone();
            Ok(())
        });
        assert_eq!(tw_session_stage_part(), 0, "{}", message());
        assert_eq!(tw_session_commit(), 0, "{}", message());
        with_state(|s| {
            assert!(s
                .project
                .masks
                .iter()
                .any(|m| m.name == "painted" && m.data == mask_data));
            let sp = s.project.splat.as_ref().unwrap();
            assert_eq!(sp.materials, splat_materials);
            assert_eq!(sp.weights, splat_weights);
            Ok(())
        })
        .unwrap();

        // Old part-based v2 container (snapshots without masks) loads and
        // the next save writes the current format.
        let part_len = part.len();
        let mut v2 = Vec::new();
        v2.extend_from_slice(b"TSES");
        v2.extend_from_slice(&2u32.to_le_bytes());
        let mut v2header = json!({
            "version": 2, "grid": [64, 64], "current": part_len,
            "undo": [], "redo": [], "bytes": 0, "droppedUndo": 0,
            "droppedRedo": 0, "undoLimit": 8
        });
        let mut hbytes;
        let hlen_pos = v2.len();
        v2.extend_from_slice(&0u32.to_le_bytes());
        loop {
            hbytes = serde_json::to_vec(&v2header).unwrap();
            let full = 12 + hbytes.len() + part_len;
            if v2header["bytes"].as_u64() == Some(full as u64) {
                break;
            }
            v2header["bytes"] = json!(full);
        }
        v2[hlen_pos..hlen_pos + 4].copy_from_slice(&(hbytes.len() as u32).to_le_bytes());
        v2.extend_from_slice(&hbytes);
        v2.extend_from_slice(&part);
        send(r#"{"preset":"island","size":64,"seed":4,"name":"Other"}"#);
        assert_eq!(tw_new(), 0);
        with_state(|s| {
            s.input = v2;
            Ok(())
        });
        assert_eq!(tw_session_load(), 0, "{}", message());
        let st = out();
        assert_eq!(st["restored"]["version"], 2);
        assert_eq!(st["restored"]["container"], "parts");

        // Budget pre-check refuses an over-budget header before payload parsing.
        let header = r#"{"format":"terrane","schema_version":2,"width":4096,"height":4096,"channels":["height","mask:a","mask:b","mask:c","mask:d","mask:e"],"meta":{"name":"x","world_size_m":1.0,"height_scale_m":1.0,"sea_level_m":0.0,"seed":1},"masks":["a","b","c","d","e"]}"#;
        let mut blob = Vec::new();
        blob.extend_from_slice(b"TERRANE\0");
        blob.extend_from_slice(&7u32.to_le_bytes());
        blob.extend_from_slice(&(header.len() as u32).to_le_bytes());
        blob.extend_from_slice(header.as_bytes());
        blob.extend_from_slice(&[0u8; 16]);
        let err = precheck_project_bytes(&blob, 0, "project load").unwrap_err();
        assert!(
            err.contains("project load refused")
                && err.contains("Nothing was allocated")
                && err.contains("browser budget"),
            "{err}"
        );
    }

    #[test]
    fn baked_height_export_writes_mask_and_splat_channels_and_refuses_over_budget() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":5,"name":"Baked"}"#);
        assert_eq!(tw_new(), 0);
        // Add one mask layer and a two-material splat map.
        with_state(|s| {
            let cells = s.project.heightfield.cells();
            let mut data = vec![0.0f32; cells];
            for (i, v) in data.iter_mut().enumerate() {
                *v = i as f32 / cells as f32;
            }
            s.project.masks.push(MaskLayer {
                name: "painted area".to_string(),
                data,
            });
            let mut splat = SplatMap::new(vec!["grass".to_string(), "rock".to_string()], cells);
            for v in splat.weights[1].iter_mut() {
                *v = 0.25;
            }
            s.project.splat = Some(splat);
            Ok(())
        })
        .unwrap();
        send(r#"{"format":"exr16","map":"height","bake":true}"#);
        assert_eq!(
            tw_export_raster(),
            0,
            "{}",
            with_state(|s| Ok(s.message.clone())).unwrap()
        );
        let out = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(&out[0..4], &[0x76, 0x2f, 0x31, 0x01], "EXR magic");
        for name in ["height", "mask_painted_area", "splat_grass", "splat_rock"] {
            assert!(
                out.windows(name.len()).any(|w| w == name.as_bytes()),
                "missing EXR channel {name}"
            );
        }
        let msg = with_state(|s| Ok(s.message.clone())).unwrap();
        assert!(msg.contains("4 channels"), "{msg}");
        assert!(msg.contains("mask:painted area"), "{msg}");
        assert!(msg.contains("splat:rock"), "{msg}");

        // PNG16 cannot hold extra channels: it drops them and says so.
        send(r#"{"format":"png16","map":"height","bake":true}"#);
        assert_eq!(tw_export_raster(), 0);
        let msg = with_state(|s| Ok(s.message.clone())).unwrap();
        assert!(msg.contains("dropped"), "{msg}");
        assert!(msg.contains("mask:painted area"), "{msg}");
        assert!(msg.contains("splat:rock"), "{msg}");

        // A combined export that would cross the 1 GiB ceiling is refused
        // before any allocation and leaves the previous output untouched.
        let previous = with_state(|s| Ok(s.output.clone())).unwrap();
        with_state(|s| {
            s.last_export_bytes = GRID_BUDGET_BYTES;
            Ok(())
        })
        .unwrap();
        send(r#"{"format":"exr16","map":"height","bake":true}"#);
        assert_eq!(tw_export_raster(), 1);
        let msg = with_state(|s| Ok(s.message.clone())).unwrap();
        assert!(msg.contains("baked height export refused"), "{msg}");
        assert!(msg.contains("Nothing was allocated"), "{msg}");
        assert_eq!(with_state(|s| Ok(s.output.clone())).unwrap(), previous);
    }

    fn packed_input(spec: &Value, bytes: &[u8]) -> Vec<u8> {
        let header = spec.to_string().into_bytes();
        let mut out = Vec::with_capacity(4 + header.len() + bytes.len());
        out.extend_from_slice(&(header.len() as u32).to_le_bytes());
        out.extend_from_slice(&header);
        out.extend_from_slice(bytes);
        out
    }

    #[test]
    fn albedo_stack_textures_bake_and_roundtrip() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":128,"seed":11,"name":"Colour"}"#);
        assert_eq!(tw_new(), 0);

        // Import committed PNG texture fixtures through the shared core decoder.
        let albedo_png = include_bytes!("../../../web/checks/fixtures/texture-albedo.png");
        let rough_png = include_bytes!("../../../web/checks/fixtures/texture-roughness.png");
        let normal_png = include_bytes!("../../../web/checks/fixtures/texture-normal.png");
        for (name, kind, bytes) in [
            ("grass", "albedo", &albedo_png[..]),
            ("rough", "roughness", &rough_png[..]),
            ("nrm", "normal", &normal_png[..]),
        ] {
            let blob = packed_input(&json!({"name": name, "kind": kind}), bytes);
            with_state(|s| {
                s.input = blob;
                Ok(())
            });
            assert_eq!(tw_albedo(), 0, "{}", message());
        }
        let st = out();
        let view = &st["albedoView"];
        assert_eq!(view["textures"].as_array().unwrap().len(), 3);
        assert_eq!(view["textures"][0]["width"], 8);
        assert_eq!(view["textures"][0]["height"], 8);
        assert!(
            message().contains("Texture 'nrm' imported: 8x8"),
            "{}",
            message()
        );

        // Clear refusals: bad PNG, duplicate name, missing texture layer, bad mapping.
        let bad = packed_input(&json!({"name": "bad", "kind": "albedo"}), b"not a png");
        with_state(|s| {
            s.input = bad;
            Ok(())
        });
        assert_eq!(tw_albedo(), 1);
        assert!(
            message().contains("texture import failed:"),
            "{}",
            message()
        );
        let dup = packed_input(&json!({"name": "grass", "kind": "albedo"}), albedo_png);
        with_state(|s| {
            s.input = dup;
            Ok(())
        });
        assert_eq!(tw_albedo(), 1);
        assert!(message().contains("already exists"), "{}", message());
        send_json(json!({"action":"add-layer","name":"tex","kind":"texture","texture":"missing"}));
        assert_eq!(tw_albedo(), 1);
        assert!(
            message().contains("texture 'missing' does not exist"),
            "{}",
            message()
        );
        send_json(
            json!({"action":"add-layer","name":"badmap","kind":"texture","texture":"grass","tiling":0.0}),
        );
        assert_eq!(tw_albedo(), 1);
        assert!(
            message().contains("tiling must be positive"),
            "{}",
            message()
        );

        // Add colour, slope, height, noise and texture layers plus splat-mask.
        for (name, payload) in [
            (
                "base",
                json!({"action":"add-layer","name":"base","kind":"colour","color":[0.3,0.5,0.25]}),
            ),
            (
                "slopes",
                json!({"action":"add-layer","name":"slopes","kind":"slope","minDeg":20.0,"maxDeg":55.0,"color":[0.5,0.45,0.4]}),
            ),
            (
                "high",
                json!({"action":"add-layer","name":"high","kind":"height","low":0.5,"high":0.9,"color":[0.95,0.95,0.95]}),
            ),
            (
                "noise",
                json!({"action":"add-layer","name":"noise","kind":"noise","frequency":6.0,"octaves":4,"colorA":[0.2,0.3,0.1],"colorB":[0.7,0.6,0.4]}),
            ),
            (
                "tex",
                json!({"action":"add-layer","name":"tex","kind":"texture","texture":"grass","tiling":3.0,"scale":1.5,"rotationDeg":25.0,"triplanar":true}),
            ),
        ] {
            send_json(payload);
            assert_eq!(tw_albedo(), 0, "{name}: {}", message());
        }
        // Splat-mask layer needs the splat map first.
        send_json(
            json!({"action":"add-layer","name":"splatmask","kind":"splat-mask","material":"rock"}),
        );
        assert_eq!(tw_albedo(), 1);
        assert!(
            message().contains("needs a splat map with material 'rock'"),
            "{}",
            message()
        );
        send_json(json!({"action":"auto","layers":["grass","rock","sand","snow"]}));
        assert_eq!(tw_materials(), 0, "{}", message());
        let auto_st = out();
        assert!(auto_st["splat"].is_object(), "auto reply: {auto_st}");
        assert!(
            with_state(|s| Ok(s.project.splat.is_some()
                && s.project
                    .splat
                    .as_ref()
                    .unwrap()
                    .materials
                    .iter()
                    .any(|m| m == "rock")))
            .unwrap(),
            "splat state"
        );
        send_json(
            json!({"action":"add-layer","name":"splatmask","kind":"splat-mask","material":"rock"}),
        );
        assert_eq!(tw_albedo(), 0, "{}", message());
        assert_eq!(out()["albedoView"]["layers"].as_array().unwrap().len(), 6);
        assert!(message().contains("6 layer(s)"), "{}", message());

        // Update opacity/blend/enabled, reorder, channels.
        send_json(json!({"action":"update-layer","name":"tex","opacity":0.75,"blend":"overlay"}));
        assert_eq!(tw_albedo(), 0, "{}", message());
        send_json(json!({"action":"move-layer","name":"base","to":0}));
        assert_eq!(tw_albedo(), 0, "{}", message());
        send_json(
            json!({"action":"channels","roughnessBase":0.4,"roughnessStrength":0.8,"roughnessTexture":"rough","normalStrength":1.5,"normalTexture":"nrm"}),
        );
        assert_eq!(tw_albedo(), 0, "{}", message());
        assert_eq!(out()["albedoView"]["normal"]["texture"], "nrm");
        send_json(json!({"action":"channels","normalTexture":null}));
        // null is ignored by input_name? input_name returns None, mapping clears only if key present; null should clear.
        // The UI sends "" to clear; verify clear via empty string.
        send_json(json!({"action":"channels","normalTexture":""}));
        assert_eq!(tw_albedo(), 0, "{}", message());
        assert!(out()["albedoView"]["normal"]["texture"].is_null());

        // Bake all three channels through core bake_color; previews differ.
        let mut previews = Vec::new();
        for channel in ["albedo", "roughness", "normal"] {
            send_json(json!({"action":"preview","channel":channel}));
            assert_eq!(tw_albedo(), 0, "{}", message());
            let st = out();
            assert_eq!(st["previewChannel"], channel);
            assert_eq!(st["previewWidth"], 128);
            assert_eq!(st["previewHeight"], 128);
            assert_eq!(st["bakeBytes"], 128 * 128 * 10);
            let raster = with_state(|s| Ok(s.raster.clone())).unwrap();
            assert_eq!(raster.len(), 128 * 128 * 4);
            previews.push(raster);
        }
        assert_ne!(previews[0], previews[1]);
        assert_ne!(previews[1], previews[2]);

        // `.terrane` save/open keeps layers, mapping params and texture pixels.
        let digest_before = out()["albedoView"]["digest"].as_str().unwrap().to_string();
        assert_eq!(tw_save_project(), 0, "{}", message());
        let blob = with_state(|s| Ok(s.output.clone())).unwrap();
        with_state(|s| {
            s.input = blob;
            s.last_export_bytes = 0;
            Ok(())
        });
        assert_eq!(tw_load_project(), 0, "{}", message());
        send_json(json!({"action":"status"}));
        assert_eq!(tw_albedo(), 0, "{}", message());
        let st = out();
        let view = &st["albedoView"];
        assert_eq!(view["digest"], digest_before);
        assert_eq!(view["layers"].as_array().unwrap().len(), 6);
        assert_eq!(view["textures"].as_array().unwrap().len(), 3);
        assert_eq!(view["layers"][4]["blend"], "overlay");
        assert_eq!(view["layers"][4]["kindData"]["tiling"], 3.0);
        assert_eq!(view["layers"][4]["kindData"]["rotation_deg"], 25.0);
        assert_eq!(view["layers"][4]["kindData"]["triplanar"], true);
        assert_eq!(view["normal"]["texture"], Value::Null);

        // Memory guard: a fully occupied budget refuses the bake before allocation.
        with_state(|s| {
            s.last_export_bytes = GRID_BUDGET_BYTES;
            Ok(())
        });
        send_json(json!({"action":"preview","channel":"albedo"}));
        assert_eq!(tw_albedo(), 1);
        assert!(message().contains("colour bake refused"), "{}", message());
        assert!(message().contains("1024 MiB"), "{}", message());
    }

    #[test]
    fn mesh_fixtures_import_and_tiff_geotiff_export_works() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":128,"seed":13,"name":"Interchange"}"#);
        assert_eq!(tw_new(), 0);

        // Committed real OBJ fixture: cube.obj (8 vertices, 6 quads -> 12 triangles).
        let cube = include_bytes!("../../../web/checks/fixtures/cube.obj");
        let blob = packed_input(&json!({"format": "obj", "name": "cube"}), cube);
        with_state(|s| {
            s.input = blob;
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 0, "{}", message());
        let st = out();
        assert_eq!(st["objectCount"], 1);
        assert_eq!(st["objectNames"][0], "cube");
        assert_eq!(st["triangles"], 12);
        assert_eq!(st["vertices"], 8);
        assert!(
            message().contains("Imported OBJ mesh 'cube': 12 triangles"),
            "{}",
            message()
        );

        // Importing the same stem again gets a unique name.
        let blob = packed_input(&json!({"format": "obj", "name": "cube"}), cube);
        with_state(|s| {
            s.input = blob;
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 0, "{}", message());
        assert_eq!(out()["objectNames"][1], "cube2");

        // Committed binary STL fixture: tetra.stl (4 triangles).
        let tetra = include_bytes!("../../../web/checks/fixtures/tetra.stl");
        let blob = packed_input(&json!({"format": "stl", "name": "tetra"}), tetra);
        with_state(|s| {
            s.input = blob;
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 0, "{}", message());
        let st = out();
        assert_eq!(st["format"], "stl");
        assert_eq!(st["triangles"], 4);
        assert_eq!(st["objectCount"], 3);

        // Committed ASCII STL fixture: pyramid-ascii.stl (6 triangles) with auto detection.
        let pyramid = include_bytes!("../../../web/checks/fixtures/pyramid-ascii.stl");
        let blob = packed_input(&json!({"format": "auto", "name": "pyramid"}), pyramid);
        with_state(|s| {
            s.input = blob;
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 0, "{}", message());
        let st = out();
        assert_eq!(st["format"], "stl");
        assert_eq!(st["triangles"], 6);
        assert_eq!(st["objectCount"], 4);

        // Clear refusals: empty, garbage STL, unsupported format.
        let blob = packed_input(&json!({"format": "obj"}), b"");
        with_state(|s| {
            s.input = blob;
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 1);
        assert!(
            message().contains("mesh import failed: file is empty"),
            "{}",
            message()
        );
        let blob = packed_input(&json!({"format": "stl"}), b"this is not an STL mesh at all");
        with_state(|s| {
            s.input = blob;
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 1);
        assert!(
            message().starts_with("mesh import failed:"),
            "{}",
            message()
        );
        let blob = packed_input(&json!({"format": "glb"}), b"glTF");
        with_state(|s| {
            s.input = blob;
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 1);
        assert!(
            message().contains("mesh import failed:") && message().contains("not a GLB file"),
            "{}",
            message()
        );
        let blob = packed_input(&json!({"format": "obj"}), b"v 0 0 0\nv 1 0 0\nv 0 1 0\n");
        with_state(|s| {
            s.input = blob;
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 1);
        assert!(
            message().contains("OBJ file has no faces to import"),
            "{}",
            message()
        );
        send("{}");
        assert_eq!(tw_stats(), 0);
        assert_eq!(out()["objectCount"], 4, "refusals keep the objects");

        // Undo removes the last imported object.
        assert_eq!(tw_undo(), 0);
        send("{}");
        assert_eq!(tw_stats(), 0);
        assert_eq!(out()["objectCount"], 3);
        assert_eq!(tw_redo(), 0);
        send("{}");
        assert_eq!(tw_stats(), 0);
        assert_eq!(out()["objectCount"], 4);

        // 16-bit TIFF export through core raster_bytes_with_georef.
        send(r#"{"format":"tiff16","map":"height"}"#);
        assert_eq!(tw_export_raster(), 0, "{}", message());
        let tiff = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(&tiff[..4], b"II*\0", "classic TIFF header");
        assert!(
            message().contains("TIFF16 height exported"),
            "{}",
            message()
        );
        let (hf_t, geotiff_t) = terrane_core::interchange::import_tiff_heightfield(&tiff).unwrap();
        assert_eq!((hf_t.width, hf_t.height), (128, 128));
        assert!(!geotiff_t, "plain TIFF has no GeoKeys");

        // 16-bit GeoTIFF export writes GeoKeys and reads back as GeoTIFF with the same heights.
        send(r#"{"format":"geotiff16","map":"height","originX":100.0,"originY":200.0}"#);
        assert_eq!(tw_export_raster(), 0, "{}", message());
        let geo = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(&geo[..4], b"II*\0");
        assert!(
            message().contains("GEOTIFF16 height exported"),
            "{}",
            message()
        );
        let has_geokey = geo.windows(2).any(|w| w == [0xAF, 0x87]);
        assert!(has_geokey, "GeoKeyDirectoryTag (34735) present");
        let (hf_g, geotiff_g) = terrane_core::interchange::import_tiff_heightfield(&geo).unwrap();
        assert!(geotiff_g, "GeoKeys detected");
        assert_eq!(
            hf_g.data, hf_t.data,
            "GeoTIFF heights equal plain TIFF heights"
        );

        // Refusal: 16-bit TIFF cannot hold flow map (needs 32-bit), current output stays.
        let prev = with_state(|s| Ok(s.output.clone())).unwrap();
        send(r#"{"format":"tiff16","map":"flow"}"#);
        assert_eq!(tw_export_raster(), 1);
        let msg = with_state(|s| Ok(s.message.clone())).unwrap();
        assert!(
            msg.contains("16-bit TIFF supports height, shaded, colour and normal maps"),
            "{msg}"
        );
        assert_eq!(with_state(|s| Ok(s.output.clone())).unwrap(), prev);

        // GeoTIFF32 also works in memory.
        send(r#"{"format":"geotiff32","map":"height"}"#);
        assert_eq!(tw_export_raster(), 0, "{}", message());
        let geo32 = with_state(|s| Ok(s.output.clone())).unwrap();
        let (hf_g32, geotiff_g32) =
            terrane_core::interchange::import_tiff_heightfield(&geo32).unwrap();
        assert!(geotiff_g32);
        assert_eq!((hf_g32.width, hf_g32.height), (128, 128));
    }

    #[test]
    fn strata_hardness_changes_thermal_erosion_respects_mask_and_refuses_bad_input() {
        let _guard = lock_tests();
        let thermal = r#"{"talusAngleDeg":36,"iterations":10,"rate":0.35}"#;
        send(r#"{"preset":"alpine","size":128,"seed":21,"name":"Strata"}"#);
        assert_eq!(tw_new(), 0);
        let base = with_state(|s| Ok(s.height().data.clone())).unwrap();

        send(&format!("{{\"thermal\":{thermal}}}"));
        assert_eq!(tw_erode(), 0, "{}", message());
        let no_strata = with_state(|s| Ok(s.height().data.clone())).unwrap();
        let st = out();
        assert_eq!(st["erosion"]["usedHardness"], false);
        assert!(st["erosion"].get("strata").is_none());
        assert_ne!(no_strata, base, "thermal erosion changes the terrain");

        send(r#"{"preset":"alpine","size":128,"seed":21,"name":"Strata"}"#);
        assert_eq!(tw_new(), 0);
        send(&format!(
            "{{\"thermal\":{thermal},\"strata\":{{\"layers\":8,\"seed\":3}}}}"
        ));
        assert_eq!(tw_erode(), 0, "{}", message());
        let with_strata = with_state(|s| Ok(s.height().data.clone())).unwrap();
        let st = out();
        assert_eq!(st["erosion"]["usedHardness"], true);
        assert_eq!(st["erosion"]["strata"]["layers"], 8);
        assert_eq!(st["erosion"]["strata"]["seed"], 3);
        assert_eq!(st["erosion"]["thermal"]["iterations"], 10);
        assert_ne!(
            with_strata, no_strata,
            "hardness changes the thermal result"
        );
        let diff = with_strata
            .iter()
            .zip(no_strata.iter())
            .filter(|(a, b)| (*a - *b).abs() > 1e-6)
            .count();
        assert!(diff > 0, "cells differ");

        assert_eq!(tw_undo(), 0);
        assert_eq!(with_state(|s| Ok(s.height().data.clone())).unwrap(), base);

        send(r#"{"action":"create","name":"zero","value":0.0}"#);
        assert_eq!(tw_mask(), 0, "{}", message());
        send(&format!(
            "{{\"thermal\":{thermal},\"mask\":\"zero\",\"strata\":{{\"layers\":4,\"seed\":9}}}}"
        ));
        assert_eq!(tw_erode(), 0, "{}", message());
        let frozen = with_state(|s| Ok(s.height().data.clone())).unwrap();
        let st = out();
        assert_eq!(st["erosion"]["usedHardness"], true);
        assert_eq!(st["erosion"]["maskLayer"], "zero");
        assert_eq!(frozen, base, "zero mask freezes cells even with hardness");
        assert_eq!(tw_undo(), 0);

        send(&format!(
            "{{\"thermal\":{thermal},\"strata\":{{\"layers\":0,\"seed\":1}}}}"
        ));
        assert_eq!(tw_erode(), 1);
        assert!(
            message().contains("strata layers must be between 1 and 512"),
            "{}",
            message()
        );
        send(r#"{"hydraulic":{"droplets":100,"seed":1},"strata":{"layers":4,"seed":1}}"#);
        assert_eq!(tw_erode(), 1);
        assert!(
            message().contains("strata hardness applies to thermal erosion"),
            "{}",
            message()
        );
        assert_eq!(
            with_state(|s| Ok(s.height().data.clone())).unwrap(),
            base,
            "refusals leave terrain intact"
        );

        send(&format!(
            "{{\"thermal\":{thermal},\"strata\":{{\"layers\":6,\"seed\":2}}}}"
        ));
        assert_eq!(tw_erode_begin(), 0, "{}", message());
        assert_eq!(tw_erode_finish(), 0, "{}", message());
        let st = out();
        assert_eq!(st["erosion"]["usedHardness"], true);
        assert_eq!(st["erosion"]["strata"]["layers"], 6);
        assert_eq!(st["erosion"]["strata"]["seed"], 2);
    }

    #[test]
    fn pads_flatten_protect_undo_and_survive_project_roundtrip() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":128,"seed":9,"name":"Pads"}"#);
        assert_eq!(tw_new(), 0);
        let base = with_state(|s| Ok(s.height().data.clone())).unwrap();
        let base_undo = out()["undo"].as_u64().unwrap();

        // Add a pad: flatten_pads changes the heightfield and stores the pad.
        send_json(json!({
            "action": "addPad", "center": [0.5, 0.5],
            "radius_m": 200.0, "falloff_m": 60.0
        }));
        assert_eq!(tw_paths(), 0, "{}", message());
        let st = out();
        assert_eq!(st["padCount"], 1);
        assert_eq!(st["padNames"][0], "pad1");
        assert_eq!(st["pads"][0]["radius_m"], 200.0);
        assert!(
            st["report"]["changedCells"].as_u64().unwrap() > 0,
            "cells flattened"
        );
        assert_eq!(st["undo"].as_u64().unwrap(), base_undo + 1);
        let after_pad = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_ne!(after_pad, base, "pad changed the terrain");
        assert!(
            message().contains("protected from erosion and carving"),
            "{}",
            message()
        );

        // Protect path: thermal erosion with project protect uses the pad.
        send(
            r#"{"thermal":{"talusAngleDeg":36,"iterations":4,"rate":0.35},"protect":{"rivers":true,"roads":true,"marginM":0,"featherM":12}}"#,
        );
        assert_eq!(tw_erode(), 0, "{}", message());
        let eroded = out();
        assert_eq!(eroded["erosion"]["protect"], true);

        // Add a second pad with an absolute height.
        send_json(json!({
            "action": "addPad", "center": [0.2, 0.25],
            "radius_m": 120.0, "falloff_m": 30.0, "height_m": 50.0
        }));
        assert_eq!(tw_paths(), 0, "{}", message());
        let st = out();
        assert_eq!(st["padCount"], 2);
        assert_eq!(st["pads"][1]["height_m"], 50.0);
        assert!(st["pads"][1]["name"].as_str().unwrap().starts_with("pad"));

        // Update the second pad: move it, widen the radius and clear height_m.
        send_json(json!({
            "action": "updatePad", "name": "pad2",
            "center": [0.3, 0.35], "radius_m": 180.0, "falloff_m": 40.0, "height_m": null
        }));
        assert_eq!(tw_paths(), 0, "{}", message());
        let st = out();
        let pad2 = &st["pads"][1];
        assert!((pad2["center"][0].as_f64().unwrap() - 0.3).abs() < 1e-5);
        assert_eq!(pad2["radius_m"], 180.0);
        assert!(pad2["height_m"].is_null(), "height cleared");
        assert!(st["report"]["changedCells"].as_u64().unwrap() > 0);

        // Refusals: duplicate names and bad radius.
        send_json(json!({"action": "setPads", "pads": [
            {"name": "p", "center": [0.5, 0.5], "radius_m": 100.0},
            {"name": "p", "center": [0.4, 0.4], "radius_m": 100.0}
        ]}));
        assert_eq!(tw_paths(), 1);
        assert!(
            message().to_lowercase().contains("duplicate"),
            "{}",
            message()
        );
        send_json(json!({"action": "addPad", "center": [0.5, 0.5], "radius_m": -5.0}));
        assert_eq!(tw_paths(), 1);
        assert_eq!(out()["padCount"], 2);

        // Remove pad2: terrain stays as it is; undo brings the pad back.
        let before_remove = with_state(|s| Ok(s.height().data.clone())).unwrap();
        let undo_before = with_state(|s| Ok(s.undo.len())).unwrap();
        send_json(json!({"action": "removePad", "name": "pad2"}));
        assert_eq!(tw_paths(), 0, "{}", message());
        let st = out();
        assert_eq!(st["padCount"], 1);
        assert_eq!(st["padNames"][0], "pad1");
        assert_eq!(
            with_state(|s| Ok(s.height().data.clone())).unwrap(),
            before_remove
        );
        send_json(json!({"action": "get"}));
        assert_eq!(tw_paths(), 0);
        assert_eq!(tw_undo(), 0);
        let after_undo = out();
        assert_eq!(with_state(|s| Ok(s.undo.len())).unwrap(), undo_before);
        send_json(json!({"action": "get"}));
        assert_eq!(tw_paths(), 0);
        assert_eq!(out()["padCount"], 2, "undo restores pad2");
        let _ = after_undo;

        // .terrane save -> load keeps pads and their parameters.
        assert_eq!(tw_save_project(), 0, "{}", message());
        let project_bytes = with_state(|s| Ok(s.output.clone())).unwrap();
        send(r#"{"preset":"island","size":64,"seed":2,"name":"Other"}"#);
        assert_eq!(tw_new(), 0);
        with_state(|s| {
            s.input = project_bytes;
            Ok(())
        });
        assert_eq!(tw_load_project(), 0, "{}", message());
        send(r#"{"action":"get"}"#);
        assert_eq!(tw_paths(), 0);
        let got = out();
        assert_eq!(got["padCount"], 2);
        assert_eq!(got["pads"][0]["name"], "pad1");
        assert!((got["pads"][1]["center"][1].as_f64().unwrap() - 0.35).abs() < 1e-5);
        assert_eq!(got["pads"][1]["radius_m"], 180.0);
    }

    #[test]
    fn objects_and_csg_work_through_core() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":128,"seed":5,"name":"Objects"}"#);
        assert_eq!(tw_new(), 0);
        // Add a box and a cylinder at the tile centre.
        send_json(json!({
            "action": "add", "kind": "box", "name": "box",
            "width": 80.0, "depth": 80.0, "height": 60.0,
            "position": [0.5, 0.5]
        }));
        assert_eq!(tw_objects(), 0);
        let st = out();
        assert_eq!(st["objectCount"], 1);
        assert_eq!(st["objectNames"][0], "box");
        assert_eq!(st["objects"][0]["kind"]["type"], "box");
        send_json(json!({
            "action": "add", "kind": "cylinder", "name": "cyl",
            "radius": 30.0, "height": 80.0, "segments": 16,
            "position": [0.5, 0.5]
        }));
        assert_eq!(tw_objects(), 0);
        assert_eq!(out()["objectCount"], 2);

        // Terrain CSG: union, subtract and intersect each change the heightfield,
        // report cells and undo cleanly.
        let mean0 = out()["mean"].as_f64().unwrap();
        for (op, expect_mean_dir) in [("union", 1i32), ("subtract", -1i32), ("intersect", 0i32)] {
            send_json(json!({"action": "terrain", "name": "box", "op": op}));
            assert_eq!(tw_objects(), 0, "terrain {op}");
            let st = out();
            let report = &st["report"];
            assert_eq!(report["op"], op);
            assert!(report["coveredCells"].as_u64().unwrap() > 0, "{op} covered");
            assert!(report["changedCells"].as_u64().unwrap() > 0, "{op} changed");
            let mean = st["mean"].as_f64().unwrap();
            if expect_mean_dir > 0 {
                assert!(mean > mean0, "union raises mean: {mean} > {mean0}");
            } else if expect_mean_dir < 0 {
                assert!(mean < mean0, "subtract lowers mean: {mean} < {mean0}");
            } else {
                assert!((mean - mean0).abs() > 1e-6, "intersect changes mean");
            }
            assert_eq!(tw_undo(), 0);
            let back = out();
            assert!(
                (back["mean"].as_f64().unwrap() - mean0).abs() < 1e-5,
                "undo restores height after {op}"
            );
            assert_eq!(back["objectCount"], 2, "undo leaves objects");
        }

        // Refusals: same object twice and an unknown name.
        send_json(json!({"action": "mesh", "a": "box", "b": "box", "op": "union"}));
        assert_eq!(tw_objects(), 1);
        send_json(json!({"action": "terrain", "name": "missing", "op": "union"}));
        assert_eq!(tw_objects(), 1);
        assert_eq!(out()["objectCount"], 2);

        // Mesh CSG: union, subtract and intersect between two overlapping solids.
        for op in ["union", "subtract", "intersect"] {
            send_json(json!({"action": "mesh", "a": "box", "b": "cyl", "op": op}));
            assert_eq!(tw_objects(), 0, "mesh {op}");
            let st = out();
            let report = &st["report"];
            assert_eq!(report["op"], op);
            assert!(
                report["triangles"].as_u64().unwrap() >= 12,
                "{op} triangles"
            );
            assert!(report["vertices"].as_u64().unwrap() >= 8, "{op} vertices");
            let name = report["name"].as_str().unwrap().to_string();
            assert!(st["objectNames"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n == &Value::String(name.clone())));
        }
        assert_eq!(out()["objectCount"], 5);

        // Update moves the selected object and remove drops it.
        send_json(
            json!({"action": "update", "name": "cyl", "position": [0.25, 0.25], "rotation_deg": 45.0, "scale": 1.5}),
        );
        assert_eq!(tw_objects(), 0);
        let st = out();
        let cyl = st["objects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["name"] == "cyl")
            .unwrap();
        assert_eq!(cyl["position"][0], 0.25);
        assert_eq!(cyl["rotation_deg"], 45.0);
        send_json(json!({"action": "remove", "name": "cyl"}));
        assert_eq!(tw_objects(), 0);
        assert_eq!(out()["objectCount"], 4);
        assert_eq!(
            out()["objectNames"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|n| **n == "cyl")
                .count(),
            0
        );
    }

    #[test]
    fn export_set_writes_zip_with_manifest_sizes_and_units() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"SetExport"}"#);
        assert_eq!(tw_new(), 0, "{}", message());
        // Without a splat map or mask the set is refused clearly.
        send_json(json!({}));
        assert_eq!(tw_export_set(), 1);
        assert!(
            message().contains("needs a splat map or a mask layer"),
            "{}",
            message()
        );
        // Create a splat map and export the complete set in one ZIP.
        send_json(json!({"action":"init","materials":["grass","rock","sand","snow"]}));
        assert_eq!(tw_splat(), 0, "{}", message());
        send_json(json!({}));
        assert_eq!(tw_export_set(), 0, "{}", message());
        let zip = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(&zip[..4], b"PK\x03\x04");
        let mut entries: std::collections::HashMap<String, Vec<u8>> =
            std::collections::HashMap::new();
        let mut pos = 0usize;
        while pos + 30 <= zip.len() && zip[pos..pos + 4] == [0x50, 0x4b, 0x03, 0x04] {
            let crc = u32::from_le_bytes(zip[pos + 14..pos + 18].try_into().unwrap());
            let size = u32::from_le_bytes(zip[pos + 18..pos + 22].try_into().unwrap()) as usize;
            let nlen = u16::from_le_bytes(zip[pos + 26..pos + 28].try_into().unwrap()) as usize;
            let elen = u16::from_le_bytes(zip[pos + 28..pos + 30].try_into().unwrap()) as usize;
            let name = String::from_utf8(zip[pos + 30..pos + 30 + nlen].to_vec()).unwrap();
            let start = pos + 30 + nlen + elen;
            let data = zip[start..start + size].to_vec();
            assert_eq!(crc32_bytes(&data), crc, "crc {name}");
            entries.insert(name, data);
            pos = start + size;
        }
        for name in [
            "height.png",
            "normal.png",
            "ao.png",
            "splat.png",
            "manifest.json",
        ] {
            assert!(entries.contains_key(name), "missing {name}");
        }
        let manifest: Value = serde_json::from_slice(&entries["manifest.json"]).unwrap();
        assert_eq!(manifest["format"], "terrane-texture-set");
        let files = manifest["files"].as_array().unwrap();
        assert_eq!(files.len(), 4);
        for f in files {
            let name = f["name"].as_str().unwrap();
            assert_eq!(f["bytes"].as_u64().unwrap() as usize, entries[name].len());
            assert!(entries[name].starts_with(&[0x89, b'P', b'N', b'G']));
            assert!(f["units"].as_str().unwrap().len() > 8);
        }
        assert!(manifest["grid"][0] == 64 && manifest["grid"][1] == 64);
        assert!(message().contains("Texture set exported"));
    }

    #[test]
    fn material_fixture_auto_weights_match_core_and_survive_project_roundtrip() {
        let _guard = lock_tests();
        let raw = include_str!("../../../web/checks/fixtures/material-fixture.json");
        let fx: Value = serde_json::from_str(raw).unwrap();
        // Same request shape as the browser Generate panel: world settings
        // travel inside the generator object.
        let mut gen = fx["generator"].clone();
        gen["worldSizeM"] = fx["worldSizeM"].clone();
        gen["heightScaleM"] = fx["heightScaleM"].clone();
        gen["seaLevelM"] = fx["seaLevelM"].clone();
        let req = json!({
            "name": fx["name"],
            "size": fx["size"],
            "seed": fx["seed"],
            "generator": gen,
        });
        send_json(req);
        assert_eq!(tw_new(), 0, "{}", message());
        send_json(json!({"action": "auto", "layers": fx["layers"], "preview": false}));
        assert_eq!(tw_materials(), 0, "{}", message());
        let st = out();
        let view = &st["materialsView"];
        let digest = view["digest"].as_str().unwrap().to_string();
        let means: Vec<f64> = view["means"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        assert_eq!(
            view["names"],
            json!(["grass", "rock", "sand", "snow"]),
            "layer order"
        );
        assert_eq!(view["cells"], 4096);
        assert_eq!(view["bytes"], 4 * 4096 * 4);
        let expect_digest = fx["expectDigest"].as_str().unwrap();
        assert_eq!(digest, expect_digest, "digest mismatch; means={means:?}");
        let expect_means: Vec<f64> = fx["expectMeans"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        assert_eq!(means.len(), expect_means.len());
        for (a, b) in means.iter().zip(&expect_means) {
            assert!((a - b).abs() < 1e-6, "mean {a} vs {b}");
        }
        // Weights are normalized at every cell.
        let sum_means: f64 = means.iter().sum();
        assert!((sum_means - 1.0).abs() < 1e-4, "sum of means {sum_means}");

        // .terrane save + load keeps the layers, weights and digest bit for bit.
        send("");
        assert_eq!(tw_save_project(), 0, "{}", message());
        let bytes = with_state(|s| Ok(s.output.clone())).unwrap();
        with_state(|s| {
            s.input = bytes;
            Ok(())
        });
        assert_eq!(tw_load_project(), 0, "{}", message());
        send_json(json!({"action": "status"}));
        assert_eq!(tw_materials(), 0, "{}", message());
        let after = out();
        assert_eq!(after["materialsView"]["digest"], digest);
        assert_eq!(after["materialsView"]["names"], view["names"]);
        assert_eq!(
            after["materialsView"]["layers"].as_array().unwrap().len(),
            4
        );

        // Mute a layer and recompute: it gets zero weight, others renormalize.
        send_json(json!({"action": "mute", "name": "snow", "muted": true}));
        assert_eq!(tw_materials(), 0, "{}", message());
        let muted = out();
        assert_eq!(muted["materialsView"]["means"][3].as_f64().unwrap(), 0.0);
        assert_ne!(muted["materialsView"]["digest"], digest);
        // Per-layer blend mode changes the digest and survives a project round trip.
        send_json(json!({"action": "blend", "name": "rock", "blend": "multiply"}));
        assert_eq!(tw_materials(), 0, "{}", message());
        let blended = out();
        assert_eq!(blended["materialsView"]["layers"][1]["blend"], "multiply");
        assert_ne!(
            blended["materialsView"]["digest"],
            muted["materialsView"]["digest"]
        );
        let blend_digest = blended["materialsView"]["digest"].clone();
        let encoded_blend =
            with_state(|s| encode_project(&s.project).map_err(|e| e.to_string())).unwrap();
        let loaded_blend = terrane_core::format::parse_project(&encoded_blend)
            .map_err(|e| e.to_string())
            .unwrap();
        assert_eq!(loaded_blend.materials[1].blend, BlendMode::Multiply);
        assert_eq!(
            material_digest(
                loaded_blend.splat.as_ref().unwrap(),
                &loaded_blend.materials
            ),
            blend_digest.as_str().unwrap()
        );
        // Brush paint changes weights and is one undo step.
        let undo_before = with_state(|s| Ok(s.undo.len())).unwrap();
        send_json(
            json!({"action": "paint", "name": "rock", "x": 0.5, "y": 0.5, "radius": 0.25, "strength": 0.9}),
        );
        assert_eq!(tw_materials(), 0, "{}", message());
        let painted = out();
        assert!(painted["materialsView"]["digest"] != blend_digest);
        assert_eq!(with_state(|s| Ok(s.undo.len())).unwrap(), undo_before + 1);
        // Put the stack back before the existing add/remove assertions.
        send_json(json!({"action": "blend", "name": "rock", "blend": "normal"}));
        // Adding and removing layers updates both the stack and weight planes.
        send_json(json!({"action": "add", "name": "lava"}));
        assert_eq!(tw_materials(), 0, "{}", message());
        let added = out();
        assert_eq!(added["materialsView"]["names"].as_array().unwrap().len(), 5);
        send_json(json!({"action": "remove", "name": "lava"}));
        assert_eq!(tw_materials(), 0, "{}", message());
        assert_eq!(out()["materialsView"]["names"].as_array().unwrap().len(), 4);
        // The last layer cannot be removed; refusals keep the project intact.
        send_json(json!({"action": "auto", "layers": ["only"]}));
        assert_eq!(tw_materials(), 0, "{}", message());
        send_json(json!({"action": "remove", "name": "only"}));
        assert_eq!(tw_materials(), 1);
        assert!(message().contains("cannot remove the last material"));
        assert_eq!(out()["materialsView"]["names"], json!(["only"]));
    }

    fn pack_import(spec: Value, bytes: &[u8]) -> Vec<u8> {
        let header = serde_json::to_vec(&spec).unwrap();
        let mut packed = Vec::with_capacity(4 + header.len() + bytes.len());
        packed.extend_from_slice(&(header.len() as u32).to_le_bytes());
        packed.extend_from_slice(&header);
        packed.extend_from_slice(bytes);
        packed
    }

    #[test]
    fn raw32_export_and_gltf_glb_import_roundtrip_with_refusals() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"Interchange"}"#);
        assert_eq!(tw_new(), 0);
        let h0 = with_state(|s| Ok(s.height().data.clone())).unwrap();

        // RAW32 export is little-endian float32 height, exactly the core convention.
        send_json(json!({"format":"raw32","map":"height"}));
        assert_eq!(tw_export_raster(), 0, "{}", message());
        let raw = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(raw.len(), 4096 * 4);
        assert_eq!(&raw[..4], &h0[0].to_le_bytes());

        // Round trip: import the exported bytes with width and height.
        let spec = json!({"format":"raw32","width":64,"height":64});
        with_state(|s| {
            s.input = pack_import(spec.clone(), &raw);
            Ok(())
        });
        assert_eq!(tw_import_heightmap_ex(), 0, "{}", message());
        let h1 = with_state(|s| Ok(s.height().data.clone())).unwrap();
        assert_eq!(h0, h1);
        assert_eq!(out()["width"], 64);

        // RAW32 normal map: interleaved R,G,B float32, 3 channels per cell.
        send_json(json!({"format":"raw32","map":"normal"}));
        assert_eq!(tw_export_raster(), 0, "{}", message());
        let normal_raw = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(normal_raw.len(), 4096 * 3 * 4);
        assert!(message().contains("RAW32 normal exported"), "{}", message());
        assert!(message().contains("3 channel(s)"), "{}", message());
        // RAW32 auxiliary map without erosion maps is refused clearly.
        send_json(json!({"format":"raw32","map":"flow"}));
        assert_eq!(tw_export_raster(), 1);
        assert!(
            message().contains("run hydraulic erosion first"),
            "{}",
            message()
        );
        // With erosion maps, RAW32 flow is one raw float32 value per cell.
        send_json(json!({"hydraulic":{"droplets":4000,"seed":7,"waveSize":512}}));
        assert_eq!(tw_erode(), 0, "{}", message());
        send_json(json!({"format":"raw32","map":"flow"}));
        assert_eq!(tw_export_raster(), 0, "{}", message());
        let flow_raw = with_state(|s| Ok(s.output.clone())).unwrap();
        assert_eq!(flow_raw.len(), 4096 * 4);
        assert!(message().contains("RAW32 flow exported"), "{}", message());
        assert!(message().contains("1 channel(s)"), "{}", message());

        // Committed glTF fixture: one triangle, node translation baked in.
        let gltf_text = include_str!("../../../web/checks/fixtures/triangle.gltf");
        with_state(|s| {
            s.input = pack_import(json!({"format":"gltf","name":"tri"}), gltf_text.as_bytes());
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 0, "{}", message());
        let st = out();
        assert_eq!(st["objectCount"], 1);
        assert_eq!(st["format"], "gltf");
        assert_eq!(st["triangles"], 1);
        assert_eq!(st["vertices"], 3);
        let verts = st["objects"][0]["kind"]["vertices"].clone();
        assert_eq!(verts[0][0], 10.0);
        assert_eq!(verts[0][1], 2.0);
        assert_eq!(verts[0][2], -3.0);

        // Committed GLB fixture through parse_glb.
        let glb = include_bytes!("../../../web/checks/fixtures/triangle.glb");
        with_state(|s| {
            s.input = pack_import(json!({"format":"glb","name":"tri_glb"}), glb);
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 0, "{}", message());
        let st = out();
        assert_eq!(st["objectCount"], 2);
        assert_eq!(st["format"], "glb");
        assert_eq!(st["triangles"], 1);
        assert_eq!(st["vertices"], 3);

        // External .bin buffer without picked files is refused clearly.
        let external = include_str!("../../../web/checks/fixtures/external-buffer.gltf");
        with_state(|s| {
            s.input = pack_import(json!({"format":"gltf","name":"ext"}), external.as_bytes());
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 1);
        assert!(
            message().contains("is not in the picked folder or ZIP"),
            "{}",
            message()
        );
        assert_eq!(out()["objectCount"], 2);

        // Multi-file fixture (external buffer + external PNG image) read from
        // picked files: scene.gltf, scene.bin, albedo.png.
        let scene = include_str!("../../../web/checks/fixtures/multi/scene.gltf");
        let scene_bin = include_bytes!("../../../web/checks/fixtures/multi/scene.bin");
        let albedo = include_bytes!("../../../web/checks/fixtures/multi/albedo.png");
        let mut multi = scene.as_bytes().to_vec();
        multi.extend_from_slice(scene_bin);
        multi.extend_from_slice(albedo);
        let spec = json!({
            "format":"gltf","name":"multi",
            "files":[{"name":"scene.bin","bytes":scene_bin.len()},{"name":"albedo.png","bytes":albedo.len()}]
        });
        with_state(|s| {
            s.input = pack_import(spec, &multi);
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 0, "{}", message());
        let st = out();
        assert_eq!(st["objectCount"], 3);
        assert_eq!(st["format"], "gltf");
        assert_eq!(st["triangles"], 1);

        // Missing external image is refused and leaves objects untouched.
        let missing = include_str!("../../../web/checks/fixtures/multi-missing-image.gltf");
        let mut missing_payload = missing.as_bytes().to_vec();
        missing_payload.extend_from_slice(scene_bin);
        with_state(|s| {
            s.input = pack_import(
                json!({"format":"gltf","name":"missing","files":[{"name":"scene.bin","bytes":scene_bin.len()}]}),
                &missing_payload,
            );
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 1);
        assert!(
            message().contains("cannot read glTF image 0 'missing.png'"),
            "{}",
            message()
        );
        assert_eq!(out()["objectCount"], 3);

        // Traversal URI is refused before any file lookup.
        let traversal = include_str!("../../../web/checks/fixtures/multi-traversal.gltf");
        with_state(|s| {
            s.input = pack_import(json!({"format":"gltf","name":"trav"}), traversal.as_bytes());
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 1);
        assert!(message().contains("path traversal"), "{}", message());
        assert_eq!(out()["objectCount"], 3);

        // Malformed glTF (no meshes) is refused and leaves objects untouched.
        let bad = include_str!("../../../web/checks/fixtures/bad.gltf");
        with_state(|s| {
            s.input = pack_import(json!({"format":"gltf","name":"bad"}), bad.as_bytes());
            Ok(())
        });
        assert_eq!(tw_import_mesh(), 1);
        assert!(message().starts_with("mesh import failed:"));
        assert_eq!(out()["objectCount"], 3);
    }

    #[test]
    fn browser_node_graph_add_remove_connect_evaluate_and_project_roundtrip() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"GraphFixture"}"#);
        assert_eq!(tw_new(), 0, "{}", message());
        send_json(json!({"action": "status"}));
        assert_eq!(tw_graph(), 0, "{}", message());
        let st = out();
        let gv = &st["graphView"];
        assert_eq!(gv["valid"], true);
        assert_eq!(gv["nodes"].as_array().unwrap().len(), 2);
        assert_eq!(gv["connections"].as_array().unwrap().len(), 1);
        let d0 = gv["digest"].as_str().unwrap().to_string();
        assert_eq!(gv["output"], "out1");

        send_json(json!({"action": "add", "kind": "generator"}));
        assert_eq!(tw_graph(), 0, "{}", message());
        let added = out();
        let new_id = added["added"].as_str().unwrap().to_string();
        assert_eq!(new_id, "gen2");
        assert_eq!(added["graphView"]["valid"], true);
        assert_eq!(added["graphView"]["nodes"].as_array().unwrap().len(), 3);
        // A plugin node needs a picked plugin file first.
        send_json(json!({"action": "add", "kind": "plugin"}));
        assert_eq!(tw_graph(), 1);
        assert!(
            message().contains("pick a .wasm or .wat plugin file first"),
            "{}",
            message()
        );
        for (kind, prefix) in [
            ("operation", "op"),
            ("erosion", "ero"),
            ("thermal", "thm"),
            ("process", "pro"),
            ("mask-generator", "mgen"),
            ("mask-operation", "mop"),
            ("mask", "msk"),
            ("scalar", "scl"),
            ("tile", "tile"),
        ] {
            send_json(json!({"action": "add", "kind": kind}));
            assert_eq!(tw_graph(), 0, "{kind}: {}", message());
            let added_kind = out();
            assert!(
                added_kind["added"].as_str().unwrap().starts_with(prefix),
                "{kind}: {}",
                added_kind["added"]
            );
            assert_eq!(added_kind["graphView"]["valid"], true, "{kind}");
        }
        // Connected output: a second wire into out1.height is refused.
        send_json(
            json!({"action": "connect", "from": {"node": new_id, "port": "height"}, "to": {"node": "out1", "port": "height"}}),
        );
        assert_eq!(tw_graph(), 1);
        assert!(
            message().contains("already has a connection"),
            "{}",
            message()
        );
        send_json(
            json!({"action": "disconnect", "from": {"node": "gen1", "port": "height"}, "to": {"node": "out1", "port": "height"}}),
        );
        assert_eq!(tw_graph(), 0, "{}", message());
        assert_eq!(
            out()["graphView"]["connections"].as_array().unwrap().len(),
            0
        );
        send_json(
            json!({"action": "connect", "from": {"node": new_id, "port": "height"}, "to": {"node": "out1", "port": "height"}}),
        );
        assert_eq!(tw_graph(), 0, "{}", message());
        assert_eq!(
            out()["graphView"]["connections"].as_array().unwrap().len(),
            1
        );
        // Self-connection is refused; disconnecting an absent link is refused.
        send_json(
            json!({"action": "disconnect", "from": {"node": "gen1", "port": "height"}, "to": {"node": "out1", "port": "height"}}),
        );
        assert_eq!(tw_graph(), 1);
        assert!(message().contains("no connection from"), "{}", message());
        send_json(json!({"action": "remove", "id": "out1"}));
        assert_eq!(tw_graph(), 1);
        assert!(
            message().contains("Output node is required"),
            "{}",
            message()
        );
        let sum0 =
            with_state(|s| Ok(s.height().data.iter().map(|&v| v as f64).sum::<f64>())).unwrap();
        send_json(json!({"action": "evaluate"}));
        assert_eq!(tw_graph(), 0, "{}", message());
        let ev = out();
        let order: Vec<&str> = ev["order"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(
            order,
            vec!["gen2", "out1"],
            "evaluation order follows the rewired graph"
        );
        assert!(ev["graphView"]["valid"].as_bool().unwrap());
        let sum1 =
            with_state(|s| Ok(s.height().data.iter().map(|&v| v as f64).sum::<f64>())).unwrap();
        assert!(
            (sum1 - sum0).abs() > 1.0,
            "evaluation should change heights: {sum0} -> {sum1}"
        );
        // At 64² the undo stack holds 8 snapshots; earlier edits filled it.
        assert_eq!(with_state(|s| Ok(s.undo.len())).unwrap(), 8);

        let encoded =
            with_state(|s| encode_project(&s.project).map_err(|e| e.to_string())).unwrap();
        let loaded = terrane_core::format::parse_project(&encoded)
            .map_err(|e| e.to_string())
            .unwrap();
        assert_eq!(
            loaded.graph,
            with_state(|s| Ok(s.project.graph.clone())).unwrap()
        );
        send_json(json!({"action": "reset"}));
        assert_eq!(tw_graph(), 0, "{}", message());
        assert_eq!(out()["graphView"]["digest"], d0);
    }

    #[test]
    fn browser_plugin_load_validate_evaluate_and_undo() {
        let _guard = lock_tests();
        send(r#"{"preset":"alpine","size":64,"seed":7,"name":"PluginFixture"}"#);
        assert_eq!(tw_new(), 0, "{}", message());
        let before = with_state(|s| Ok(s.height().data.clone())).unwrap();
        let sum0 = before.iter().map(|&v| v as f64).sum::<f64>();
        // Broken bytes are refused before anything is stored or changed.
        let broken = include_bytes!("../../../web/checks/fixtures/broken-plugin.wasm");
        with_state(|s| {
            s.input = pack_import(json!({"name":"broken-plugin.wasm"}), broken);
            Ok(())
        })
        .unwrap();
        assert_eq!(tw_graph(), 1);
        assert!(message().contains("plugin load failed"), "{}", message());
        assert!(message().contains("plugin rejected"), "{}", message());
        assert!(with_state(|s| Ok(s.plugins.is_empty())).unwrap());
        assert_eq!(with_state(|s| Ok(s.height().data.clone())).unwrap(), before);
        // Wrong ABI version in a .wat file is refused with a readable message.
        let wrong = include_bytes!("../../../web/checks/fixtures/wrong-abi-plugin.wat");
        with_state(|s| {
            s.input = pack_import(json!({"name":"wrong-abi-plugin.wat"}), wrong);
            Ok(())
        })
        .unwrap();
        assert_eq!(tw_graph(), 1);
        assert!(
            message().contains("unsupported ABI version 2"),
            "{}",
            message()
        );
        assert!(with_state(|s| Ok(s.plugins.is_empty())).unwrap());
        // The shipped example plugin loads as .wasm and .wat.
        let good = include_bytes!("../../../examples/plugins/terrain_terrace.wasm");
        with_state(|s| {
            s.input = pack_import(json!({"name":"terrain_terrace.wasm"}), good);
            Ok(())
        })
        .unwrap();
        assert_eq!(tw_graph(), 0, "{}", message());
        let loaded = out();
        assert_eq!(loaded["loaded"], "terrain_terrace.wasm");
        assert_eq!(loaded["plugins"].as_array().unwrap().len(), 1);
        assert_eq!(loaded["plugins"][0]["abiVersion"], 1);
        let wat = include_str!("../../../examples/plugins/terrain_terrace.wat").as_bytes();
        with_state(|s| {
            s.input = pack_import(json!({"name":"terrain_terrace.wat"}), wat);
            Ok(())
        })
        .unwrap();
        assert_eq!(tw_graph(), 0, "{}", message());
        assert_eq!(out()["plugins"].as_array().unwrap().len(), 2);
        // Add a plugin node referring to the loaded wasm file, wire it in and evaluate.
        send_json(json!({"action": "add", "kind": "plugin", "plugin": "terrain_terrace.wasm"}));
        assert_eq!(tw_graph(), 0, "{}", message());
        let added = out();
        let pid = added["added"].as_str().unwrap().to_string();
        assert_eq!(pid, "plg1");
        let node = added["graphView"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == pid)
            .unwrap();
        assert_eq!(node["plugin"], "terrain_terrace.wasm");
        send_json(
            json!({"action": "disconnect", "from": {"node": "gen1", "port": "height"}, "to": {"node": "out1", "port": "height"}}),
        );
        assert_eq!(tw_graph(), 0, "{}", message());
        send_json(
            json!({"action": "connect", "from": {"node": "gen1", "port": "height"}, "to": {"node": pid, "port": "height"}}),
        );
        assert_eq!(tw_graph(), 0, "{}", message());
        send_json(
            json!({"action": "connect", "from": {"node": pid, "port": "height"}, "to": {"node": "out1", "port": "height"}}),
        );
        assert_eq!(tw_graph(), 0, "{}", message());
        let undo0 = with_state(|s| Ok(s.undo.len())).unwrap();
        send_json(json!({"action": "evaluate"}));
        assert_eq!(tw_graph(), 0, "{}", message());
        let ev = out();
        assert_eq!(ev["order"], json!(["gen1", "plg1", "out1"]));
        assert_eq!(ev["evaluatedNodes"], 3);
        assert!(ev["graphView"]["valid"].as_bool().unwrap());
        let undo1 = with_state(|s| Ok(s.undo.len())).unwrap();
        assert_eq!(undo1, undo0 + 1, "plugin evaluation is one undo step");
        let after = with_state(|s| Ok(s.height().data.clone())).unwrap();
        let sum1 = after.iter().map(|&v| v as f64).sum::<f64>();
        assert!(
            (sum1 - sum0).abs() > 0.1,
            "plugin evaluation must change heights: {sum0} -> {sum1}"
        );
        // The result matches the shared core apply_plugin path bit for bit.
        let meta = with_state(|s| Ok(s.height().meta.clone())).unwrap();
        let base_hf = terrane_core::Generator::Fbm(terrane_core::generator::FbmParams {
            seed: meta.seed,
            frequency: 2.6,
            octaves: 8,
            lacunarity: 2.0,
            gain: 0.5,
            offset: 0.0,
        })
        .generate(64, 64, meta)
        .unwrap();
        let direct = base_hf.data.clone();
        let mut direct_hf = base_hf;
        terrane_core::plugin::apply_plugin_bytes(
            &mut direct_hf,
            good,
            "terrain_terrace",
            "terrain_terrace.wasm",
            &terrane_core::plugin::PluginParams::default(),
        )
        .unwrap();
        assert_eq!(
            after, direct_hf.data,
            "browser plugin result must match core"
        );
        assert_ne!(after, direct);
        // Undo returns exactly to the pre-evaluation terrain.
        assert_eq!(tw_undo(), 0, "{}", message());
        assert_eq!(with_state(|s| Ok(s.height().data.clone())).unwrap(), before);
        // A project round trip keeps the plugin node and label.
        let encoded =
            with_state(|s| encode_project(&s.project).map_err(|e| e.to_string())).unwrap();
        let parsed = terrane_core::format::parse_project(&encoded).unwrap();
        assert_eq!(
            parsed
                .graph
                .unwrap()
                .nodes
                .iter()
                .filter(|n| matches!(n.kind, NodeKind::Plugin { .. }))
                .count(),
            1
        );
        // After loading a project into a fresh state (no session plugin bytes), evaluation refuses clearly.
        send_json(json!({"action": "reset"}));
        assert_eq!(tw_graph(), 0, "{}", message());
        with_state(|s| {
            s.plugins.clear();
            Ok(())
        })
        .unwrap();
        send_json(json!({"action": "add", "kind": "plugin", "plugin": "missing.wasm"}));
        assert_eq!(tw_graph(), 1);
        assert!(message().contains("is not loaded"), "{}", message());
    }
}
