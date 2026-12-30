#![recursion_limit = "512"]
//! Terrane MCP server: Model Context Protocol over stdio (newline-delimited JSON-RPC 2.0).
//!
//! Tools cover generation, hydraulic, thermal and extended erosion processes,
//! sandboxed WebAssembly plugins, metadata, maps, mesh
//! export and offscreen rendering. Every tool validates its arguments and
//! returns clear, actionable error messages.

use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use terrane_core::color::{
    bake_color, AlbedoConfig, AlbedoKind, AlbedoLayer, BlendMode, LayerMask, NormalConfig,
    RoughnessConfig, Texture, TextureKind, TextureRef,
};
use terrane_core::generator::{
    BillowParams, DomainWarpParams, FbmParams, Generator, GradientParams, IslandMask, IslandParams,
    Op, RidgedParams, TerracesParams,
};
use terrane_core::interchange::{self, GeoRef, RasterFormat};
use terrane_core::maps::{self, MapKind};
use terrane_core::mask::{
    apply_mask_op_sized, paint_mask, MaskCombine, MaskGenerator, MaskLayer, MaskOp, SplatMap,
};
use terrane_core::materials::{
    apply_auto_weights, ensure_materials, export_material_maps, validate_materials,
};
use terrane_core::tile;
use terrane_core::{
    apply_brush, apply_plugin, carve_rivers_protected, carve_roads_protected, csg_mesh_objects,
    csg_terrain_heightfield, erode_hydraulic_masked, erode_thermal_masked, export_glb_scene,
    export_gltf_scene, flatten_pads, format, generate, list_plugins, load_gltf_file, load_mask_png,
    load_obj_file, mesh, parse_river_path, presets, project_carve_protect_mask,
    project_protect_mask, strata_hardness, validate_objects, validate_plugin, validate_rivers,
    validate_roads, BrushStroke, BrushTool, CoastalParams, CsgOp, CutFillMode, DebrisParams,
    ErosionParams, FluvialParams, GlacialParams, Heightfield, MaterialLayer, MeshObject,
    MeshObjectKind, Meta, NodeGraph, PadSpec, Pipeline, PluginParams, ProcessParams, RiverSpec,
    RoadSpec, SnowParams, ThermalParams, WindParams, VERSION,
};

/// MCP protocol version implemented by this server.
pub const PROTOCOL_VERSION: &str = "2024-11-05";

/// Output of a tool call: JSON text plus an optional PNG image.
#[derive(Debug)]
pub struct ToolOutput {
    /// JSON value returned as text content.
    pub value: Value,
    /// Optional PNG bytes (for render tools).
    pub image: Option<Vec<u8>>,
}

/// A JSON-RPC error.
#[derive(Debug)]
pub struct RpcError {
    /// JSON-RPC error code.
    pub code: i64,
    /// Human readable message.
    pub message: String,
}

impl RpcError {
    fn new(code: i64, message: impl Into<String>) -> Self {
        RpcError {
            code,
            message: message.into(),
        }
    }
}

fn arg<'a>(args: &'a Value, key: &str) -> Option<&'a Value> {
    args.get(key).filter(|v| !v.is_null())
}

fn opt_str(args: &Value, key: &str) -> Result<Option<String>, String> {
    match arg(args, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("argument '{key}' must be a string")),
    }
}

fn req_str(args: &Value, key: &str) -> Result<String, String> {
    opt_str(args, key)?.ok_or_else(|| format!("missing required argument '{key}'"))
}

fn opt_f32(args: &Value, key: &str) -> Result<Option<f32>, String> {
    match arg(args, key) {
        None => Ok(None),
        Some(Value::Number(n)) => n
            .as_f64()
            .map(|v| Some(v as f32))
            .ok_or_else(|| format!("argument '{key}' must be a number")),
        Some(_) => Err(format!("argument '{key}' must be a number")),
    }
}

fn opt_u64(args: &Value, key: &str) -> Result<Option<u64>, String> {
    match arg(args, key) {
        None => Ok(None),
        Some(Value::Number(n)) => n
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("argument '{key}' must be a non-negative integer")),
        Some(_) => Err(format!("argument '{key}' must be a non-negative integer")),
    }
}

fn opt_usize(args: &Value, key: &str) -> Result<Option<usize>, String> {
    opt_u64(args, key).map(|v| v.map(|x| x as usize))
}

fn opt_f64(args: &Value, key: &str) -> Result<Option<f64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|f| f.is_finite())
            .map(Some)
            .ok_or_else(|| format!("'{key}' must be a finite number")),
    }
}

fn opt_u32(args: &Value, key: &str) -> Result<Option<u32>, String> {
    opt_u64(args, key).map(|v| v.map(|x| x as u32))
}

fn opt_bool(args: &Value, key: &str) -> Result<Option<bool>, String> {
    match arg(args, key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("argument '{key}' must be a boolean")),
    }
}

fn opt_f32_list(args: &Value, key: &str) -> Result<Vec<f32>, String> {
    match arg(args, key) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                let v = item
                    .as_f64()
                    .ok_or_else(|| format!("'{key}[{i}]' must be a finite number"))?;
                if !v.is_finite() {
                    return Err(format!("'{key}[{i}]' must be a finite number"));
                }
                out.push(v as f32);
            }
            Ok(out)
        }
        Some(_) => Err(format!("'{key}' must be an array of numbers")),
    }
}

fn meta_from_args(args: &Value, default_name: &str, default_seed: u64) -> Result<Meta, String> {
    let meta = Meta {
        name: opt_str(args, "name")?.unwrap_or_else(|| default_name.to_string()),
        world_size_m: opt_f32(args, "world_size_m")?.unwrap_or(4096.0),
        height_scale_m: opt_f32(args, "height_scale_m")?.unwrap_or(800.0),
        sea_level_m: opt_f32(args, "sea_level_m")?.unwrap_or(0.0),
        seed: opt_u64(args, "seed")?.unwrap_or(default_seed),
    };
    meta.validate().map_err(|e| e.to_string())?;
    Ok(meta)
}

fn dims_from_args(args: &Value, default: usize) -> Result<(usize, usize), String> {
    let size = opt_usize(args, "size")?.unwrap_or(default);
    let w = opt_usize(args, "width")?.unwrap_or(size);
    let h = opt_usize(args, "height")?.unwrap_or(size);
    Heightfield::validate_size(w, h).map_err(|e| e.to_string())?;
    Ok((w, h))
}

/// Build a generator from flat tool arguments.
pub fn generator_from_args(args: &Value) -> Result<Generator, String> {
    let kind = opt_str(args, "generator")?.unwrap_or_else(|| "fbm".to_string());
    let seed = opt_u64(args, "seed")?.unwrap_or(1);
    let frequency = opt_f32(args, "frequency")?.unwrap_or(3.0);
    let octaves = opt_u32(args, "octaves")?.unwrap_or(7);
    let lacunarity = opt_f32(args, "lacunarity")?.unwrap_or(2.0);
    let gain = opt_f32(args, "gain")?.unwrap_or(0.5);
    let offset = opt_f32(args, "offset")?.unwrap_or(0.0);
    let g = match kind.to_ascii_lowercase().as_str() {
        "fbm" => Generator::Fbm(FbmParams {
            seed,
            frequency,
            octaves,
            lacunarity,
            gain,
            offset,
        }),
        "ridged" => Generator::Ridged(RidgedParams {
            seed,
            frequency,
            octaves,
            lacunarity,
            gain,
            offset,
        }),
        "billow" => Generator::Billow(BillowParams {
            seed,
            frequency,
            octaves,
            lacunarity,
            gain,
            offset,
        }),
        "domain_warp" | "warp" => Generator::DomainWarp(DomainWarpParams {
            source: Box::new(Generator::Fbm(FbmParams {
                seed: seed.wrapping_add(1),
                frequency: opt_f32(args, "base_frequency")?.unwrap_or(frequency),
                octaves: opt_u32(args, "base_octaves")?.unwrap_or(octaves),
                lacunarity,
                gain,
                offset,
            })),
            seed,
            warp_strength: opt_f32(args, "warp_strength")?.unwrap_or(0.09),
            warp_frequency: opt_f32(args, "warp_frequency")?.unwrap_or(2.0),
            warp_octaves: opt_u32(args, "warp_octaves")?.unwrap_or(4),
        }),
        "island" | "continent" => {
            let mask_name = opt_str(args, "mask")?.unwrap_or_else(|| "radial".to_string());
            let mask = match mask_name.to_ascii_lowercase().as_str() {
                "radial" => IslandMask::Radial {
                    edge: opt_f32(args, "edge")?.unwrap_or(0.82),
                    falloff: opt_f32(args, "falloff")?.unwrap_or(1.3),
                },
                "noise" | "continents" => IslandMask::Noise {
                    threshold: opt_f32(args, "threshold")?.unwrap_or(0.5),
                    softness: opt_f32(args, "softness")?.unwrap_or(0.12),
                },
                other => {
                    return Err(format!(
                        "unknown island mask '{other}' (choose radial or noise)"
                    ))
                }
            };
            Generator::Island(IslandParams {
                seed,
                frequency,
                octaves,
                lacunarity,
                gain,
                warp: opt_f32(args, "warp")?.unwrap_or(0.08),
                mask,
                offset,
            })
        }
        "terraces" => Generator::Terraces(TerracesParams {
            source: Box::new(Generator::Fbm(FbmParams {
                seed: seed.wrapping_add(1),
                frequency: opt_f32(args, "base_frequency")?.unwrap_or(frequency),
                octaves: opt_u32(args, "base_octaves")?.unwrap_or(octaves),
                lacunarity,
                gain,
                offset: 0.0,
            })),
            steps: opt_u32(args, "steps")?.unwrap_or(12),
            sharpness: opt_f32(args, "sharpness")?.unwrap_or(0.6),
            wobble: opt_f32(args, "wobble")?.unwrap_or(0.12),
            seed,
        }),
        "gradient" => Generator::Gradient(GradientParams {
            angle_deg: opt_f32(args, "angle_deg")?.unwrap_or(45.0),
            start: opt_f32(args, "start")?.unwrap_or(0.0),
            end: opt_f32(args, "end")?.unwrap_or(1.0),
            curve: opt_f32(args, "curve")?.unwrap_or(1.0),
        }),
        other => {
            return Err(format!(
                "unknown generator '{other}' (choose fbm, ridged, billow, domain_warp, island, terraces, gradient)"
            ))
        }
    };
    g.validate().map_err(|e| e.to_string())?;
    Ok(g)
}

/// Parse the optional `operations` array argument.
pub fn ops_from_args(args: &Value) -> Result<Vec<Op>, String> {
    match arg(args, "operations") {
        None => Ok(Vec::new()),
        Some(v) => {
            let ops: Vec<Op> = serde_json::from_value(v.clone())
                .map_err(|e| format!("invalid 'operations': {e}"))?;
            for op in &ops {
                op.validate().map_err(|e| e.to_string())?;
            }
            Ok(ops)
        }
    }
}

/// Parse erosion parameters from flat tool arguments.
pub fn erosion_params_from_args(
    args: &Value,
    default: ErosionParams,
) -> Result<ErosionParams, String> {
    let params = ErosionParams {
        droplets: opt_u32(args, "droplets")?.unwrap_or(default.droplets),
        inertia: opt_f32(args, "inertia")?.unwrap_or(default.inertia),
        capacity: opt_f32(args, "capacity")?.unwrap_or(default.capacity),
        erosion_rate: opt_f32(args, "erosion_rate")?.unwrap_or(default.erosion_rate),
        deposition_rate: opt_f32(args, "deposition_rate")?.unwrap_or(default.deposition_rate),
        evaporation: opt_f32(args, "evaporation")?.unwrap_or(default.evaporation),
        gravity: opt_f32(args, "gravity")?.unwrap_or(default.gravity),
        min_slope: opt_f32(args, "min_slope")?.unwrap_or(default.min_slope),
        brush_radius: opt_f32(args, "brush_radius")?.unwrap_or(default.brush_radius),
        seed: opt_u64(args, "seed")?.unwrap_or(default.seed),
        max_steps: opt_u32(args, "max_steps")?.unwrap_or(default.max_steps),
        wave_size: opt_u32(args, "wave_size")?.unwrap_or(default.wave_size),
    };
    params.validate().map_err(|e| e.to_string())?;
    Ok(params)
}

fn save_and_report(hf: &Heightfield, out: &str, extra: Value) -> Result<Value, String> {
    save_project_report(hf, None, out, extra)
}

fn save_project_report(
    hf: &Heightfield,
    graph: Option<&NodeGraph>,
    out: &str,
    extra: Value,
) -> Result<Value, String> {
    format::save_with_graph(Path::new(out), hf, graph).map_err(|e| e.to_string())?;
    let stats = hf.stats();
    let mut obj = serde_json::Map::new();
    obj.insert("output".into(), json!(out));
    obj.insert("width".into(), json!(stats.width));
    obj.insert("height".into(), json!(stats.height));
    obj.insert("min".into(), json!(stats.min));
    obj.insert("max".into(), json!(stats.max));
    obj.insert("mean".into(), json!(stats.mean));
    obj.insert("meta".into(), json!(stats.meta));
    obj.insert("has_erosion_maps".into(), json!(stats.has_erosion_maps));
    if let Value::Object(extra_map) = extra {
        for (k, v) in extra_map {
            obj.insert(k, v);
        }
    }
    Ok(Value::Object(obj))
}

fn tool_generate(args: &Value) -> Result<ToolOutput, String> {
    let out = req_str(args, "out")?;
    let (w, h) = dims_from_args(args, 256)?;
    let seed = opt_u64(args, "seed")?;
    let hf = if let Some(preset) = opt_str(args, "preset")? {
        if arg(args, "operations").is_some() {
            return Err("'operations' cannot be combined with a preset".to_string());
        }
        let mut hf = presets::run_preset(&preset, w, h, seed).map_err(|e| e.to_string())?;
        apply_meta_overrides(&mut hf.meta, args)?;
        hf
    } else {
        let meta = meta_from_args(args, "terrain", seed.unwrap_or(1))?;
        let gen = generator_from_args(args)?;
        let ops = ops_from_args(args)?;
        generate(&gen, &ops, w, h, meta).map_err(|e| e.to_string())?
    };
    let value = save_and_report(
        &hf,
        &out,
        json!({
            "generator": opt_str(args, "generator")?.unwrap_or_else(|| "fbm".into()),
            "preset": opt_str(args, "preset")?,
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn apply_meta_overrides(meta: &mut Meta, args: &Value) -> Result<(), String> {
    if let Some(v) = opt_str(args, "name")? {
        meta.name = v;
    }
    if let Some(v) = opt_f32(args, "world_size_m")? {
        meta.world_size_m = v;
    }
    if let Some(v) = opt_f32(args, "height_scale_m")? {
        meta.height_scale_m = v;
    }
    if let Some(v) = opt_f32(args, "sea_level_m")? {
        meta.sea_level_m = v;
    }
    if let Some(v) = opt_u64(args, "seed")? {
        meta.seed = v;
    }
    meta.validate().map_err(|e| e.to_string())
}

fn save_full_project_report(
    project: &format::Project,
    out: &str,
    extra: Value,
) -> Result<Value, String> {
    format::save_project(Path::new(out), project).map_err(|e| e.to_string())?;
    let hf = &project.heightfield;
    let stats = hf.stats();
    let mut obj = serde_json::Map::new();
    obj.insert("output".into(), json!(out));
    obj.insert("width".into(), json!(stats.width));
    obj.insert("height".into(), json!(stats.height));
    obj.insert("min".into(), json!(stats.min));
    obj.insert("max".into(), json!(stats.max));
    obj.insert("mean".into(), json!(stats.mean));
    obj.insert("meta".into(), json!(stats.meta));
    obj.insert("has_erosion_maps".into(), json!(stats.has_erosion_maps));
    if let Value::Object(extra_map) = extra {
        for (k, v) in extra_map {
            obj.insert(k, v);
        }
    }
    Ok(Value::Object(obj))
}

fn tool_erode(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let out = req_str(args, "output")?;
    let mut project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    let default = if let Some(preset) = opt_str(args, "preset")? {
        presets::erosion_preset(&preset, project.heightfield.meta.seed)
            .map_err(|e| e.to_string())?
    } else {
        ErosionParams {
            seed: project.heightfield.meta.seed,
            ..ErosionParams::default()
        }
    };
    let params = erosion_params_from_args(args, default)?;
    let mask_arg = opt_str(args, "mask")?;
    let base = match &mask_arg {
        Some(m) => Some(resolve_process_mask(&project, m)?),
        None => None,
    };
    let mask = apply_protect(args, &project, base)?;
    let report = erode_hydraulic_masked(&mut project.heightfield, &params, mask.as_deref())
        .map_err(|e| e.to_string())?;
    let value = save_full_project_report(
        &project,
        &out,
        json!({ "erosion": report, "params": params, "mask": mask_arg, "protect": opt_bool(args, "protect")?.unwrap_or(false) }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_thermal(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let out = req_str(args, "output")?;
    let mut project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    let params = ThermalParams {
        talus_angle_deg: opt_f32(args, "talus_angle_deg")?.unwrap_or(35.0),
        iterations: opt_u32(args, "iterations")?.unwrap_or(40),
        rate: opt_f32(args, "rate")?.unwrap_or(0.5),
    };
    params.validate().map_err(|e| e.to_string())?;
    let hardness = if let Some(path) = opt_str(args, "hardness_png")? {
        Some(
            maps::load_hardness_png(
                Path::new(&path),
                project.heightfield.width,
                project.heightfield.height,
            )
            .map_err(|e| e.to_string())?,
        )
    } else if let Some(layers) = opt_u32(args, "strata_layers")? {
        Some(
            strata_hardness(
                &project.heightfield,
                layers,
                project.heightfield.meta.seed.wrapping_add(41),
            )
            .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    let mask_arg = opt_str(args, "mask")?;
    let base = match &mask_arg {
        Some(m) => Some(resolve_process_mask(&project, m)?),
        None => None,
    };
    let mask = apply_protect(args, &project, base)?;
    let report = erode_thermal_masked(
        &mut project.heightfield,
        &params,
        hardness.as_deref(),
        mask.as_deref(),
    )
    .map_err(|e| e.to_string())?;
    let value = save_full_project_report(
        &project,
        &out,
        json!({ "thermal": report, "params": params, "mask": mask_arg, "protect": opt_bool(args, "protect")?.unwrap_or(false) }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_migrate(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let out = args
        .get("output")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from);
    let report =
        format::migrate_file(Path::new(&input), out.as_deref()).map_err(|e| e.to_string())?;
    let output = out.unwrap_or_else(|| PathBuf::from(&input));
    Ok(ToolOutput {
        value: json!({
            "input": input,
            "output": output.display().to_string(),
            "migration": report,
        }),
        image: None,
    })
}

fn tool_info(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    let hf = &project.heightfield;
    let stats = hf.stats();
    let size = std::fs::metadata(&input)
        .map(|m| m.len())
        .map_err(|e| e.to_string())?;
    let (format_version, header_value) =
        format::read_header(Path::new(&input)).map_err(|e| e.to_string())?;
    let schema_version = header_value.get("schema_version").and_then(|v| v.as_u64());
    let graph = project.graph.as_ref().map(|g| {
        json!({
            "nodes": g.nodes.len(),
            "connections": g.connections.len(),
            "output": g.output_node().map(|n| n.id.clone()),
            "node_types": {
                "generator": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Generator { .. })).count(),
                "tile": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Tile { .. })).count(),
                "operation": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Operation { .. })).count(),
                "erosion": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Erosion { .. })).count(),
                "thermal": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Thermal { .. })).count(),
                "process": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Process { .. })).count(),
                "plugin": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Plugin { .. })).count(),
                "mask_generator": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::MaskGenerator { .. })).count(),
                "mask_operation": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::MaskOperation { .. })).count(),
                "output": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Output)).count(),
            },
        })
    });
    let masks: Vec<String> = project.masks.iter().map(|m| m.name.clone()).collect();
    let splat = project.splat.as_ref().map(|s| {
        json!({
            "materials": s.materials,
            "planes": s.weights.len(),
        })
    });
    let textures: Vec<Value> = project.textures.iter().map(texture_summary).collect();
    let albedo = json!({
        "layers": project.albedo.layers,
        "layer_count": project.albedo.layers.len(),
        "roughness": project.albedo.roughness,
        "normal": project.albedo.normal,
    });
    let objects: Vec<Value> = project.objects.iter().map(mesh_object_summary).collect();
    let value = json!({
        "input": input,
        "format_version": format_version,
        "schema_version": schema_version,
        "width": stats.width,
        "height": stats.height,
        "min": stats.min,
        "max": stats.max,
        "mean": stats.mean,
        "meta": stats.meta,
        "size_bytes": size,
        "maps": {
            "erosion": !hf.maps.erosion.is_empty(),
            "deposition": !hf.maps.deposition.is_empty(),
            "flow": !hf.maps.flow.is_empty(),
            "wetness": !hf.maps.wetness.is_empty(),
            "sediment": !hf.maps.sediment.is_empty(),
        },
        "materials": project.materials,
        "material_count": project.materials.len(),
        "pads": project.pads,
        "pad_count": project.pads.len(),
        "masks": masks,
        "splat": splat,
        "textures": textures,
        "albedo": albedo,
        "graph": graph,
        "rivers": project.rivers,
        "river_count": project.rivers.len(),
        "roads": project.roads,
        "road_count": project.roads.len(),
        "objects": objects,
        "object_count": project.objects.len(),
    });
    Ok(ToolOutput { value, image: None })
}

fn tool_set_meta(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let out = opt_str(args, "output")?.unwrap_or_else(|| input.clone());
    let mut hf = format::load(Path::new(&input)).map_err(|e| e.to_string())?;
    let any = arg(args, "name").is_some()
        || arg(args, "world_size_m").is_some()
        || arg(args, "height_scale_m").is_some()
        || arg(args, "sea_level_m").is_some()
        || arg(args, "seed").is_some();
    if !any {
        return Err(
            "set at least one of name, world_size_m, height_scale_m, sea_level_m, seed".to_string(),
        );
    }
    apply_meta_overrides(&mut hf.meta, args)?;
    format::save(Path::new(&out), &hf).map_err(|e| e.to_string())?;
    Ok(ToolOutput {
        value: json!({ "output": out, "meta": hf.meta }),
        image: None,
    })
}

fn parse_map_list(args: &Value, default: &[MapKind]) -> Result<Vec<MapKind>, String> {
    match arg(args, "maps") {
        None => Ok(default.to_vec()),
        Some(Value::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                let s = item
                    .as_str()
                    .ok_or_else(|| "each entry in 'maps' must be a string".to_string())?;
                out.push(MapKind::parse(s).map_err(|e| e.to_string())?);
            }
            Ok(out)
        }
        Some(_) => Err("argument 'maps' must be an array of map names".to_string()),
    }
}

fn map_file_name(kind: MapKind) -> &'static str {
    match kind {
        MapKind::Height => "heightmap.png",
        MapKind::Shaded => "shaded.png",
        MapKind::Colour => "colour.png",
        MapKind::Normal => "normal.png",
        MapKind::Flow => "flow.png",
        MapKind::Erosion => "erosion.png",
        MapKind::Deposition => "deposition.png",
        MapKind::Wetness => "wetness.png",
        MapKind::Sediment => "sediment.png",
    }
}

fn tool_maps(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let out_dir = req_str(args, "out_dir")?;
    let grey = opt_bool(args, "grey")?.unwrap_or(false);
    let bits = opt_u32(args, "bits")?.unwrap_or(8);
    if bits != 8 && bits != 16 {
        return Err(format!("'bits' must be 8 or 16, got {bits}"));
    }
    let explicit = arg(args, "maps").is_some();
    let hf = format::load(Path::new(&input)).map_err(|e| e.to_string())?;
    let default: Vec<MapKind> = vec![
        MapKind::Height,
        MapKind::Shaded,
        MapKind::Colour,
        MapKind::Normal,
        MapKind::Flow,
        MapKind::Erosion,
        MapKind::Deposition,
        MapKind::Wetness,
        MapKind::Sediment,
    ];
    let normal_strength = opt_f32(args, "normal_strength")?.unwrap_or(1.0);
    let kinds = parse_map_list(args, &default)?;
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("cannot create {out_dir}: {e}"))?;
    let mut written = Vec::new();
    let mut skipped = Vec::new();
    for kind in kinds {
        let needs_maps = matches!(
            kind,
            MapKind::Flow
                | MapKind::Erosion
                | MapKind::Deposition
                | MapKind::Wetness
                | MapKind::Sediment
        );
        if needs_maps && hf.maps.is_empty() {
            if explicit {
                return Err(format!(
                    "map '{}' is not available: run hydraulic erosion first",
                    kind.name()
                ));
            }
            skipped.push(kind.name());
            continue;
        }
        let path = PathBuf::from(&out_dir).join(map_file_name(kind));
        if bits == 16 {
            if explicit && matches!(kind, MapKind::Colour | MapKind::Normal) {
                return Err(format!(
                    "map '{}' has no 16-bit grayscale form (choose height, shaded, flow, erosion, deposition, wetness or sediment)",
                    kind.name()
                ));
            }
            if let Err(e) = maps::save_map_png16(&hf, kind, &path) {
                if explicit {
                    return Err(e.to_string());
                }
                skipped.push(kind.name());
                continue;
            }
        } else if kind == MapKind::Normal {
            maps::save_normal_map_png(&hf, &path, normal_strength).map_err(|e| e.to_string())?;
        } else {
            maps::save_map_png(&hf, kind, &path, !grey).map_err(|e| e.to_string())?;
        }
        written.push(path.display().to_string());
    }
    Ok(ToolOutput {
        value: json!({ "out_dir": out_dir, "files": written, "skipped": skipped, "bits": bits }),
        image: None,
    })
}

fn tool_export(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let output = req_str(args, "output")?;
    let fmt = req_str(args, "format")?.to_ascii_lowercase();
    let project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    let hf = &project.heightfield;
    let object_count = project.objects.len();
    let out_path = Path::new(&output);
    let mut stride_used: Option<usize> = None;
    let mut map_used: Option<&'static str> = None;
    let bake_layers = opt_bool(args, "bake_layers")?.unwrap_or(false);
    let layer_names = terrane_core::baked_layer_names(&project.masks, project.splat.as_ref());
    let mut baked_layers: Vec<String> = Vec::new();
    let mut dropped_layers: Vec<String> = Vec::new();
    match fmt.as_str() {
        "png16" => {
            let map = MapKind::parse(&opt_str(args, "map")?.unwrap_or_else(|| "height".into()))
                .map_err(|e| e.to_string())?;
            if bake_layers {
                if map != MapKind::Height {
                    return Err("bake_layers applies to the height map (png16 cannot store masks or splats; use exr16, exr32, tiff16, tiff32, geotiff16 or geotiff32)".to_string());
                }
                dropped_layers = layer_names.clone();
            }
            map_used = Some(map.name());
            maps::save_map_png16(hf, map, out_path).map_err(|e| e.to_string())?;
        }
        "png8" => {
            let map = MapKind::parse(&opt_str(args, "map")?.unwrap_or_else(|| "shaded".into()))
                .map_err(|e| e.to_string())?;
            if bake_layers {
                if map != MapKind::Height {
                    return Err("bake_layers applies to the height map (png8 cannot store masks or splats; use exr16, exr32, tiff16, tiff32, geotiff16 or geotiff32)".to_string());
                }
                dropped_layers = layer_names.clone();
            }
            map_used = Some(map.name());
            let grey = opt_bool(args, "grey")?.unwrap_or(false);
            let strength = opt_f32(args, "normal_strength")?.unwrap_or(1.0);
            if map == MapKind::Normal {
                maps::save_normal_map_png(hf, out_path, strength).map_err(|e| e.to_string())?;
            } else {
                maps::save_map_png(hf, map, out_path, !grey).map_err(|e| e.to_string())?;
            }
        }
        "raw16" => {
            if bake_layers {
                dropped_layers = layer_names.clone();
            }
            maps::save_raw16(out_path, hf).map_err(|e| e.to_string())?;
        }
        "raw32" => {
            if bake_layers {
                dropped_layers = layer_names.clone();
            }
            maps::save_raw32(out_path, hf).map_err(|e| e.to_string())?;
        }
        "exr16" | "exr32" | "tiff16" | "tiff32" | "geotiff16" | "geotiff32" => {
            let rf = RasterFormat::parse(&fmt).map_err(|e| e.to_string())?;
            let kind = MapKind::parse(&opt_str(args, "map")?.unwrap_or_else(|| "height".into()))
                .map_err(|e| e.to_string())?;
            let georef = if rf.is_georeferenced() {
                Some(
                    GeoRef::from_heightfield(
                        hf,
                        opt_f64(args, "origin_x")?.unwrap_or(0.0),
                        opt_f64(args, "origin_y")?.unwrap_or(0.0),
                        opt_f64(args, "pixel_size")?,
                    )
                    .map_err(|e| e.to_string())?,
                )
            } else {
                None
            };
            let strength = opt_f32(args, "normal_strength")?.unwrap_or(1.0);
            let info = if bake_layers {
                if kind != MapKind::Height {
                    return Err("bake_layers applies to the height map (leave map unset or set map height)".to_string());
                }
                let (info, layers) = interchange::write_raster_with_layers(
                    out_path,
                    hf,
                    &project.masks,
                    project.splat.as_ref(),
                    rf,
                    georef.clone(),
                )
                .map_err(|e| e.to_string())?;
                baked_layers = layers;
                info
            } else {
                interchange::write_raster_with_normal_strength(
                    out_path,
                    hf,
                    rf,
                    kind,
                    georef.clone(),
                    strength,
                )
                .map_err(|e| e.to_string())?
            };
            let bytes = std::fs::metadata(out_path)
                .map(|m| m.len())
                .map_err(|e| e.to_string())?;
            return Ok(ToolOutput {
                value: json!({
                    "output": output,
                    "format": fmt,
                    "map": info.map,
                    "width": info.width,
                    "height": info.height,
                    "channels": info.channels,
                    "sample": info.sample,
                    "georeferenced": info.georeferenced,
                    "origin_x": georef.as_ref().map(|g| g.origin_x),
                    "origin_y": georef.as_ref().map(|g| g.origin_y),
                    "pixel_size_x": georef.as_ref().map(|g| g.pixel_size_x),
                    "pixel_size_y": georef.as_ref().map(|g| g.pixel_size_y),
                    "baked_layers": baked_layers,
                    "dropped_layers": dropped_layers,
                    "bytes": bytes,
                    "objects": 0,
                }),
                image: None,
            });
        }
        "obj" | "stl" => {
            let max_vertices = opt_usize(args, "max_vertices")?.unwrap_or(512);
            let stride = opt_usize(args, "stride")?
                .unwrap_or_else(|| mesh::mesh_stride(hf.width, hf.height, max_vertices));
            stride_used = Some(stride);
            if fmt == "obj" {
                mesh::export_obj_scene(hf, &project.objects, out_path, stride)
                    .map_err(|e| e.to_string())?;
            } else {
                mesh::export_stl_scene(hf, &project.objects, out_path, stride)
                    .map_err(|e| e.to_string())?;
            }
        }
        "gltf" | "glb" => {
            let max_vertices = opt_usize(args, "max_vertices")?.unwrap_or(512);
            let stride = opt_usize(args, "stride")?
                .unwrap_or_else(|| mesh::mesh_stride(hf.width, hf.height, max_vertices));
            let report = if fmt == "gltf" {
                export_gltf_scene(&project, out_path, stride).map_err(|e| e.to_string())?
            } else {
                export_glb_scene(&project, out_path, stride).map_err(|e| e.to_string())?
            };
            let bytes = std::fs::metadata(out_path)
                .map(|m| m.len())
                .map_err(|e| e.to_string())?;
            return Ok(ToolOutput {
                value: json!({
                    "output": output,
                    "format": report.format,
                    "map": null,
                    "bytes": bytes,
                    "stride": stride,
                    "objects": report.objects,
                    "terrain_vertices": report.terrain_vertices,
                    "terrain_triangles": report.terrain_triangles,
                    "images": report.images,
                    "materials": report.materials,
                    "splat_layers": report.splat_layers,
                }),
                image: None,
            });
        }
        other => {
            return Err(format!(
                "unknown export format '{other}' (choose png16, png8, raw16, raw32, obj, stl, gltf, glb, exr16, exr32, tiff16, tiff32, geotiff16, geotiff32)"
            ))
        }
    }
    let bytes = std::fs::metadata(out_path)
        .map(|m| m.len())
        .map_err(|e| e.to_string())?;
    Ok(ToolOutput {
        value: json!({ "output": output, "format": fmt, "map": map_used, "baked_layers": baked_layers, "dropped_layers": dropped_layers, "bytes": bytes, "stride": stride_used, "objects": object_count }),
        image: None,
    })
}

fn tool_render(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let output = req_str(args, "output")?;
    let project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    let hf = &project.heightfield;
    let mut opts = terrane_render::RenderOptions::default();
    opts.objects =
        terrane_render::objects_from_meshes(hf, &project.objects).map_err(|e| e.to_string())?;
    opts.width = opt_u32(args, "width")?.unwrap_or(opts.width);
    opts.height = opt_u32(args, "height")?.unwrap_or(opts.height);
    if let Some(m) = opt_str(args, "mode")? {
        opts.mode = match m.to_ascii_lowercase().as_str() {
            "colour" | "color" => terrane_render::RenderMode::Colour,
            "shaded" | "shade" | "clay" => terrane_render::RenderMode::Shaded,
            "wireframe" | "wire" => terrane_render::RenderMode::Wireframe,
            other => {
                return Err(format!(
                    "unknown render mode '{other}' (choose colour, shaded, wireframe)"
                ))
            }
        };
    }
    opts.azimuth = opt_f32(args, "azimuth")?.unwrap_or(opts.azimuth);
    opts.elevation = opt_f32(args, "elevation")?.unwrap_or(opts.elevation);
    opts.zoom = opt_f32(args, "zoom")?.unwrap_or(opts.zoom);
    opts.target_x = opt_f32(args, "target_x")?.unwrap_or(opts.target_x);
    opts.target_z = opt_f32(args, "target_z")?.unwrap_or(opts.target_z);
    opts.target_height = opt_f32(args, "target_height")?;
    opts.fov_deg = opt_f32(args, "fov")?.unwrap_or(opts.fov_deg);
    opts.sun_azimuth = opt_f32(args, "sun_azimuth")?.unwrap_or(opts.sun_azimuth);
    opts.sun_altitude = opt_f32(args, "sun_altitude")?.unwrap_or(opts.sun_altitude);
    opts.exaggeration = opt_f32(args, "exaggeration")?.unwrap_or(opts.exaggeration);
    opts.show_water = !opt_bool(args, "no_water")?.unwrap_or(false);
    opts.wire_stride = opt_usize(args, "wire_stride")?;
    opts.exposure = opt_f32(args, "exposure")?.unwrap_or(opts.exposure);
    opts.haze = opt_f32(args, "haze")?.unwrap_or(opts.haze);
    if let Some(b) = opt_str(args, "backend")? {
        opts.backend = match b.to_ascii_lowercase().as_str() {
            "auto" => terrane_render::RenderBackend::Auto,
            "vulkan" | "vk" => terrane_render::RenderBackend::Vulkan,
            "gl" | "opengl" => terrane_render::RenderBackend::Gl,
            other => {
                return Err(format!(
                    "unknown render backend '{other}' (choose auto, vulkan, gl)"
                ))
            }
        };
    }
    opts.validate().map_err(|e| e.to_string())?;
    let image = terrane_render::render_heightfield(hf, &opts).map_err(|e| e.to_string())?;
    image
        .save_png(Path::new(&output))
        .map_err(|e| e.to_string())?;
    let png_bytes = std::fs::read(&output).map_err(|e| e.to_string())?;
    let value = json!({
        "output": output,
        "width": image.width,
        "height": image.height,
        "mode": format!("{:?}", opts.mode).to_lowercase(),
        "adapter": image.adapter,
        "backend": image.backend,
        "driver": image.driver,
        "driver_info": image.driver_info,
        "objects": project.objects.len(),
    });
    Ok(ToolOutput {
        value,
        image: Some(png_bytes),
    })
}

fn tool_tile_build(args: &Value) -> Result<ToolOutput, String> {
    let out_dir = req_str(args, "out_dir")?;
    let cols = opt_usize(args, "cols")?.unwrap_or(2);
    let rows = opt_usize(args, "rows")?.unwrap_or(2);
    let size = opt_usize(args, "tile_size")?.unwrap_or(512);
    let tw = opt_usize(args, "tile_width")?.unwrap_or(size);
    let th = opt_usize(args, "tile_height")?.unwrap_or(size);
    let prefix = opt_str(args, "prefix")?.unwrap_or_else(|| "tile".to_string());
    let generator = generator_from_args(args)?;
    let operations = ops_from_args(args)?;
    let meta = meta_from_args(args, "tiled-world", opt_u64(args, "seed")?.unwrap_or(1))?;
    let pipeline = Pipeline {
        generator,
        operations,
    };
    let manifest = tile::build_tile_set(
        &pipeline,
        cols,
        rows,
        tw,
        th,
        meta,
        Path::new(&out_dir),
        &prefix,
    )
    .map_err(|e| e.to_string())?;
    Ok(ToolOutput {
        value: json!({
            "out_dir": out_dir,
            "manifest": Path::new(&out_dir).join(tile::TILE_MANIFEST_FILE).display().to_string(),
            "format": manifest.format,
            "version": manifest.version,
            "cols": manifest.cols,
            "rows": manifest.rows,
            "tile_width": manifest.tile_width,
            "tile_height": manifest.tile_height,
            "world_width": manifest.world_width,
            "world_height": manifest.world_height,
            "tile_count": manifest.tiles.len(),
            "tiles": manifest.tiles,
            "meta": manifest.meta,
            "peak_tile_bytes": tw * th * 4,
        }),
        image: None,
    })
}

fn tool_tile_split(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let out_dir = req_str(args, "out_dir")?;
    let cols = opt_usize(args, "cols")?.unwrap_or(2);
    let rows = opt_usize(args, "rows")?.unwrap_or(2);
    let prefix = opt_str(args, "prefix")?.unwrap_or_else(|| "tile".to_string());
    let project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    let hf = &project.heightfield;
    let (tw, th, tiles) =
        tile::split_heightfield_tiles(hf, cols, rows).map_err(|e| e.to_string())?;
    let manifest = tile::write_tile_set(
        Path::new(&out_dir),
        &prefix,
        cols,
        rows,
        tw,
        th,
        hf.meta.clone(),
        &tiles,
    )
    .map_err(|e| e.to_string())?;
    Ok(ToolOutput {
        value: json!({
            "input": input,
            "out_dir": out_dir,
            "manifest": Path::new(&out_dir).join(tile::TILE_MANIFEST_FILE).display().to_string(),
            "format": manifest.format,
            "version": manifest.version,
            "cols": manifest.cols,
            "rows": manifest.rows,
            "tile_width": manifest.tile_width,
            "tile_height": manifest.tile_height,
            "world_width": manifest.world_width,
            "world_height": manifest.world_height,
            "tile_count": manifest.tiles.len(),
            "has_maps": !hf.maps.is_empty(),
            "tiles": manifest.tiles,
            "meta": manifest.meta,
        }),
        image: None,
    })
}

fn tool_tile_combine(args: &Value) -> Result<ToolOutput, String> {
    let input_dir = req_str(args, "input_dir")?;
    let output = req_str(args, "output")?;
    let (manifest, tiles) =
        tile::load_tiles_from_dir(Path::new(&input_dir)).map_err(|e| e.to_string())?;
    let combined = tile::combine_heightfield_tiles(&tiles, manifest.cols, manifest.rows)
        .map_err(|e| e.to_string())?;
    let width = combined.width;
    let height = combined.height;
    let has_maps = !combined.maps.is_empty();
    let mut project = format::Project::new(combined);
    project.heightfield.meta = manifest.meta.clone();
    let value = save_full_project_report(
        &project,
        &output,
        json!({
            "input_dir": input_dir,
            "format": manifest.format,
            "version": manifest.version,
            "cols": manifest.cols,
            "rows": manifest.rows,
            "tile_count": tiles.len(),
            "world_width": width,
            "world_height": height,
            "has_maps": has_maps,
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn render_options_from_args(args: &Value) -> Result<terrane_render::RenderOptions, String> {
    let mut opts = terrane_render::RenderOptions::default();
    opts.width = opt_u32(args, "width")?.unwrap_or(opts.width);
    opts.height = opt_u32(args, "height")?.unwrap_or(opts.height);
    if let Some(m) = opt_str(args, "mode")? {
        opts.mode = match m.to_ascii_lowercase().as_str() {
            "colour" | "color" => terrane_render::RenderMode::Colour,
            "shaded" | "shade" | "clay" => terrane_render::RenderMode::Shaded,
            "wireframe" | "wire" => terrane_render::RenderMode::Wireframe,
            other => {
                return Err(format!(
                    "unknown render mode '{other}' (choose colour, shaded, wireframe)"
                ))
            }
        };
    }
    opts.azimuth = opt_f32(args, "azimuth")?.unwrap_or(opts.azimuth);
    opts.elevation = opt_f32(args, "elevation")?.unwrap_or(opts.elevation);
    opts.zoom = opt_f32(args, "zoom")?.unwrap_or(opts.zoom);
    opts.target_x = opt_f32(args, "target_x")?.unwrap_or(opts.target_x);
    opts.target_z = opt_f32(args, "target_z")?.unwrap_or(opts.target_z);
    opts.target_height = opt_f32(args, "target_height")?;
    opts.fov_deg = opt_f32(args, "fov")?.unwrap_or(opts.fov_deg);
    opts.sun_azimuth = opt_f32(args, "sun_azimuth")?.unwrap_or(opts.sun_azimuth);
    opts.sun_altitude = opt_f32(args, "sun_altitude")?.unwrap_or(opts.sun_altitude);
    opts.exaggeration = opt_f32(args, "exaggeration")?.unwrap_or(opts.exaggeration);
    opts.show_water = !opt_bool(args, "no_water")?.unwrap_or(false);
    opts.wire_stride = opt_usize(args, "wire_stride")?;
    opts.exposure = opt_f32(args, "exposure")?.unwrap_or(opts.exposure);
    opts.haze = opt_f32(args, "haze")?.unwrap_or(opts.haze);
    if let Some(b) = opt_str(args, "backend")? {
        opts.backend = match b.to_ascii_lowercase().as_str() {
            "auto" => terrane_render::RenderBackend::Auto,
            "vulkan" | "vk" => terrane_render::RenderBackend::Vulkan,
            "gl" | "opengl" => terrane_render::RenderBackend::Gl,
            other => {
                return Err(format!(
                    "unknown render backend '{other}' (choose auto, vulkan, gl)"
                ))
            }
        };
    }
    opts.validate().map_err(|e| e.to_string())?;
    Ok(opts)
}

fn tool_tile_render(args: &Value) -> Result<ToolOutput, String> {
    let input_dir = req_str(args, "input_dir")?;
    let out_dir = req_str(args, "out_dir")?;
    let opts = terrane_render::TileFarmOptions {
        render: render_options_from_args(args)?,
        jobs: opt_usize(args, "jobs")?.unwrap_or(1),
        force: opt_bool(args, "force")?.unwrap_or(false),
        mosaic: opt_str(args, "mosaic")?.map(PathBuf::from),
    };
    let report =
        terrane_render::render_tile_farm(Path::new(&input_dir), Path::new(&out_dir), &opts)
            .map_err(|e| e.to_string())?;
    let image = match &report.mosaic {
        Some(path) => std::fs::read(path).ok(),
        None => None,
    };
    Ok(ToolOutput {
        value: serde_json::to_value(&report).map_err(|e| e.to_string())?,
        image,
    })
}

fn graph_from_tool_args(
    args: &Value,
) -> Result<(NodeGraph, Option<format::Project>, String), String> {
    if let Some(v) = arg(args, "graph") {
        if !v.is_object() {
            return Err("argument 'graph' must be a JSON object".to_string());
        }
        let graph: NodeGraph =
            serde_json::from_value(v.clone()).map_err(|e| format!("invalid 'graph': {e}"))?;
        return Ok((graph, None, "graph".to_string()));
    }
    if let Some(path) = opt_str(args, "graph_path")? {
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read graph file '{path}': {e}"))?;
        let graph: NodeGraph = serde_json::from_str(&text)
            .map_err(|e| format!("graph file '{path}' is not valid JSON: {e}"))?;
        return Ok((graph, None, path));
    }
    if let Some(input) = opt_str(args, "input")? {
        let project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
        let graph = project.graph.clone().ok_or_else(|| {
            format!("'{input}' has no embedded node graph (save one with terrane_graph_run)")
        })?;
        return Ok((graph, Some(project), input));
    }
    Err("give 'graph' (object), 'graph_path' or 'input' (project with embedded graph)".to_string())
}

fn tool_graph_validate(args: &Value) -> Result<ToolOutput, String> {
    let (graph, _project, source) = graph_from_tool_args(args)?;
    let result = graph.validate();
    let errors: Vec<String> = match &result {
        Ok(()) => Vec::new(),
        Err(e) => vec![format!("{e}")],
    };
    let value = json!({
        "source": source,
        "valid": result.is_ok(),
        "nodes": graph.nodes.len(),
        "connections": graph.connections.len(),
        "output": graph.output_node().map(|n| n.id.clone()),
        "errors": errors,
    });
    Ok(ToolOutput { value, image: None })
}

fn tool_graph_run(args: &Value) -> Result<ToolOutput, String> {
    let out = req_str(args, "out")?;
    let (graph, project, _source) = graph_from_tool_args(args)?;
    let (mut meta, default_w, default_h) = match &project {
        Some(p) => (
            p.heightfield.meta.clone(),
            p.heightfield.width,
            p.heightfield.height,
        ),
        None => (
            Meta {
                name: "terrain".to_string(),
                world_size_m: 4096.0,
                height_scale_m: 800.0,
                sea_level_m: 0.0,
                seed: 1,
            },
            512,
            512,
        ),
    };
    apply_meta_overrides(&mut meta, args)?;
    let size = opt_usize(args, "size")?;
    let w = opt_usize(args, "width")?.unwrap_or(size.unwrap_or(default_w));
    let h = opt_usize(args, "height")?.unwrap_or(size.unwrap_or(default_h));
    let masks = project
        .as_ref()
        .map(|p| p.masks.clone())
        .unwrap_or_default();
    let splat = project.as_ref().and_then(|p| p.splat.clone());
    let textures = project
        .as_ref()
        .map(|p| p.textures.clone())
        .unwrap_or_default();
    let albedo = project
        .as_ref()
        .map(|p| p.albedo.clone())
        .unwrap_or_default();
    let rivers = project
        .as_ref()
        .map(|p| p.rivers.clone())
        .unwrap_or_default();
    let roads = project
        .as_ref()
        .map(|p| p.roads.clone())
        .unwrap_or_default();
    let objects = project
        .as_ref()
        .map(|p| p.objects.clone())
        .unwrap_or_default();
    let result = graph
        .run_with_context(w, h, meta, &masks, &rivers, &roads)
        .map_err(|e| e.to_string())?;
    let out_project = format::Project {
        heightfield: result.heightfield,
        graph: Some(graph.clone()),
        masks,
        splat,
        textures,
        albedo,
        rivers,
        roads,
        objects,
        materials: project
            .as_ref()
            .map(|p| p.materials.clone())
            .unwrap_or_default(),
        pads: project.as_ref().map(|p| p.pads.clone()).unwrap_or_default(),
        extra_header: Default::default(),
    };
    let value = save_full_project_report(
        &out_project,
        &out,
        json!({
            "graph": {
                "nodes": graph.nodes.len(),
                "connections": graph.connections.len(),
                "evaluated_nodes": result.evaluated_nodes,
                "order": result.order,
            }
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn process_params_from_args(
    operator: &str,
    args: &Value,
    default_seed: u64,
) -> Result<ProcessParams, String> {
    let seed = opt_u64(args, "seed")?.unwrap_or(default_seed);
    match operator {
        "fluvial" => {
            let d = FluvialParams::default();
            Ok(ProcessParams::Fluvial(FluvialParams {
                iterations: opt_u32(args, "iterations")?.unwrap_or(d.iterations),
                precipitation: opt_f32(args, "precipitation")?.unwrap_or(d.precipitation),
                erodibility: opt_f32(args, "erodibility")?.unwrap_or(d.erodibility),
                m: opt_f32(args, "m")?.unwrap_or(d.m),
                n: opt_f32(args, "n")?.unwrap_or(d.n),
                dt: opt_f32(args, "dt")?.unwrap_or(d.dt),
                deposition_rate: opt_f32(args, "deposition_rate")?.unwrap_or(d.deposition_rate),
                max_incision: opt_f32(args, "max_incision")?.unwrap_or(d.max_incision),
                seed,
            }))
        }
        "coastal" => {
            let d = CoastalParams::default();
            Ok(ProcessParams::Coastal(CoastalParams {
                iterations: opt_u32(args, "iterations")?.unwrap_or(d.iterations),
                sea_level: opt_f32(args, "sea_level")?.unwrap_or(d.sea_level),
                wave_azimuth_deg: opt_f32(args, "wave_azimuth_deg")?.unwrap_or(d.wave_azimuth_deg),
                wave_height_m: opt_f32(args, "wave_height_m")?.unwrap_or(d.wave_height_m),
                wave_power: opt_f32(args, "wave_power")?.unwrap_or(d.wave_power),
                max_erosion: opt_f32(args, "max_erosion")?.unwrap_or(d.max_erosion),
                seed,
            }))
        }
        "wind" => {
            let d = WindParams::default();
            Ok(ProcessParams::Wind(WindParams {
                iterations: opt_u32(args, "iterations")?.unwrap_or(d.iterations),
                wind_azimuth_deg: opt_f32(args, "wind_azimuth_deg")?.unwrap_or(d.wind_azimuth_deg),
                strength: opt_f32(args, "strength")?.unwrap_or(d.strength),
                saltation_length: opt_f32(args, "saltation_length")?.unwrap_or(d.saltation_length),
                max_erosion: opt_f32(args, "max_erosion")?.unwrap_or(d.max_erosion),
                seed,
            }))
        }
        "glacial" => {
            let d = GlacialParams::default();
            Ok(ProcessParams::Glacial(GlacialParams {
                iterations: opt_u32(args, "iterations")?.unwrap_or(d.iterations),
                snowline: opt_f32(args, "snowline")?.unwrap_or(d.snowline),
                accumulation_rate: opt_f32(args, "accumulation_rate")?
                    .unwrap_or(d.accumulation_rate),
                abrasion_rate: opt_f32(args, "abrasion_rate")?.unwrap_or(d.abrasion_rate),
                plucking_rate: opt_f32(args, "plucking_rate")?.unwrap_or(d.plucking_rate),
                max_erosion: opt_f32(args, "max_erosion")?.unwrap_or(d.max_erosion),
                seed,
            }))
        }
        "snow" => {
            let d = SnowParams::default();
            Ok(ProcessParams::Snow(SnowParams {
                iterations: opt_u32(args, "iterations")?.unwrap_or(d.iterations),
                snowline: opt_f32(args, "snowline")?.unwrap_or(d.snowline),
                snowfall: opt_f32(args, "snowfall")?.unwrap_or(d.snowfall),
                wind_azimuth_deg: opt_f32(args, "wind_azimuth_deg")?.unwrap_or(d.wind_azimuth_deg),
                wind_strength: opt_f32(args, "wind_strength")?.unwrap_or(d.wind_strength),
                avalanche_angle_deg: opt_f32(args, "avalanche_angle_deg")?
                    .unwrap_or(d.avalanche_angle_deg),
                seed,
            }))
        }
        "debris" => {
            let d = DebrisParams::default();
            Ok(ProcessParams::Debris(DebrisParams {
                iterations: opt_u32(args, "iterations")?.unwrap_or(d.iterations),
                initiation_angle_deg: opt_f32(args, "initiation_angle_deg")?
                    .unwrap_or(d.initiation_angle_deg),
                deposition_angle_deg: opt_f32(args, "deposition_angle_deg")?
                    .unwrap_or(d.deposition_angle_deg),
                yield_strength: opt_f32(args, "yield_strength")?.unwrap_or(d.yield_strength),
                flow_rate: opt_f32(args, "flow_rate")?.unwrap_or(d.flow_rate),
                entrainment: opt_f32(args, "entrainment")?.unwrap_or(d.entrainment),
                deposition_rate: opt_f32(args, "deposition_rate")?.unwrap_or(d.deposition_rate),
                max_entrainment: opt_f32(args, "max_entrainment")?.unwrap_or(d.max_entrainment),
                seed,
            }))
        }
        other => Err(format!(
            "unknown process operator '{other}' (expected fluvial, coastal, wind, glacial, snow or debris)"
        )),
    }
}

fn resolve_process_mask(project: &format::Project, arg: &str) -> Result<Vec<f32>, String> {
    let path = Path::new(arg);
    let is_png = path
        .extension()
        .map(|e| e.eq_ignore_ascii_case("png"))
        .unwrap_or(false);
    if is_png || path.is_file() {
        let m = load_mask_png(
            path,
            project.heightfield.width,
            project.heightfield.height,
            "mask",
        )
        .map_err(|e| e.to_string())?;
        Ok(m.data)
    } else {
        let layer = MaskLayer::find(&project.masks, arg).map_err(|e| e.to_string())?;
        Ok(layer.data.clone())
    }
}

/// Combine an optional base erosion mask with protection for stored river and
/// road corridors when `protect` is true.
fn apply_protect(
    args: &Value,
    project: &format::Project,
    base: Option<Vec<f32>>,
) -> Result<Option<Vec<f32>>, String> {
    if !opt_bool(args, "protect")?.unwrap_or(false) {
        return Ok(base);
    }
    let has_paths = project.rivers.iter().any(|r| r.enabled)
        || project.roads.iter().any(|r| r.enabled)
        || !project.pads.is_empty()
        || project
            .masks
            .iter()
            .any(|m| m.name == "protect" && m.data.iter().any(|&v| v > 0.0));
    if !has_paths {
        return Err(
            "'protect' needs at least one stored river or road, flat pad or painted 'protect' mask"
                .to_string(),
        );
    }
    let margin = opt_f32(args, "protect_margin_m")?
        .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_MARGIN_M);
    let feather = opt_f32(args, "protect_feather_m")?
        .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_FEATHER_M);
    let protection = project_protect_mask(
        &project.heightfield,
        &project.rivers,
        &project.roads,
        &project.pads,
        &project.masks,
        margin,
        feather,
    )
    .map_err(|e| e.to_string())?;
    terrane_core::protect::combine_with_mask(base.as_deref(), &protection)
        .map(Some)
        .map_err(|e| e.to_string())
}

fn tool_process(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let out = req_str(args, "output")?;
    let operator = req_str(args, "operator")?;
    let mut project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    let mask_arg = opt_str(args, "mask")?;
    let base = match &mask_arg {
        Some(m) => Some(resolve_process_mask(&project, m)?),
        None => None,
    };
    let mask = apply_protect(args, &project, base)?;
    let params = process_params_from_args(&operator, args, project.heightfield.meta.seed)?;
    let report = params
        .apply_masked(&mut project.heightfield, mask.as_deref())
        .map_err(|e| e.to_string())?;
    let value = save_full_project_report(
        &project,
        &out,
        json!({
            "process": report,
            "params": params,
            "mask": mask_arg,
            "protect": opt_bool(args, "protect")?.unwrap_or(false),
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_plugin_list(args: &Value) -> Result<ToolOutput, String> {
    let dir = opt_str(args, "dir")?.unwrap_or_else(|| "examples/plugins".to_string());
    let plugins = list_plugins(Path::new(&dir)).map_err(|e| e.to_string())?;
    let valid = plugins.iter().filter(|p| p.valid).count();
    Ok(ToolOutput {
        value: json!({
            "dir": dir,
            "count": plugins.len(),
            "valid": valid,
            "plugins": plugins,
        }),
        image: None,
    })
}

fn tool_plugin_validate(args: &Value) -> Result<ToolOutput, String> {
    let plugin = req_str(args, "plugin")?;
    let info = validate_plugin(Path::new(&plugin)).map_err(|e| e.to_string())?;
    if !info.valid {
        return Err(format!(
            "plugin '{plugin}' is invalid: {}",
            info.error.as_deref().unwrap_or("unknown error")
        ));
    }
    let value = serde_json::to_value(&info).map_err(|e| e.to_string())?;
    Ok(ToolOutput { value, image: None })
}

fn tool_plugin_run(args: &Value) -> Result<ToolOutput, String> {
    let plugin = req_str(args, "plugin")?;
    let input = req_str(args, "input")?;
    let out = req_str(args, "output")?;
    let mut project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    let params = PluginParams {
        seed: opt_u64(args, "seed")?.unwrap_or(project.heightfield.meta.seed),
        strength: opt_f32(args, "strength")?.unwrap_or(1.0),
        frequency: opt_f32(args, "frequency")?.unwrap_or(0.05),
        aux_a: opt_f32(args, "aux_a")?.unwrap_or(0.0),
        aux_b: opt_f32(args, "aux_b")?.unwrap_or(0.0),
    };
    let report = apply_plugin(&mut project.heightfield, Path::new(&plugin), &params)
        .map_err(|e| e.to_string())?;
    let value = save_full_project_report(
        &project,
        &out,
        json!({
            "plugin": report,
            "params": params,
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_brush(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let out = req_str(args, "output")?;
    let tool_name = opt_str(args, "tool")?.unwrap_or_else(|| "raise".to_string());
    let tool = BrushTool::parse(&tool_name).map_err(|e| e.to_string())?;
    let stroke = BrushStroke {
        tool,
        x: opt_f32(args, "x")?.unwrap_or(0.5),
        y: opt_f32(args, "y")?.unwrap_or(0.5),
        radius: opt_f32(args, "radius")?.unwrap_or(0.15),
        strength: opt_f32(args, "strength")?.unwrap_or(0.2),
        target: opt_f32(args, "target")?,
    };
    let mut project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    let report = apply_brush(&mut project.heightfield, &stroke).map_err(|e| e.to_string())?;
    let graph_embedded = project.graph.is_some();
    let value = save_full_project_report(
        &project,
        &out,
        json!({
            "stroke": stroke,
            "brush": report,
            "graph_embedded": graph_embedded,
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn mask_stats(mask: &MaskLayer, cells: usize) -> Value {
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    let mut sum = 0.0f64;
    let mut nonzero = 0usize;
    let mut above_half = 0usize;
    for &v in &mask.data {
        min = min.min(v);
        max = max.max(v);
        sum += v as f64;
        if v > 0.0 {
            nonzero += 1;
        }
        if v >= 0.5 {
            above_half += 1;
        }
    }
    let mean = if cells > 0 { sum / cells as f64 } else { 0.0 };
    json!({
        "min": if min.is_finite() { min } else { 0.0 },
        "max": if max.is_finite() { max } else { 0.0 },
        "mean": mean,
        "nonzero_cells": nonzero,
        "cells_above_half": above_half,
        "cells": cells,
    })
}

fn splat_stats(splat: &SplatMap, cells: usize) -> Value {
    let materials: Vec<Value> = splat
        .materials
        .iter()
        .enumerate()
        .map(|(mi, name)| {
            let plane = &splat.weights[mi];
            let sum: f64 = plane.iter().map(|&v| v as f64).sum();
            let max = plane.iter().copied().fold(0.0f32, f32::max);
            let covered = plane.iter().filter(|&&v| v >= 0.5).count();
            json!({
                "material": name,
                "mean": if cells > 0 { sum / cells as f64 } else { 0.0 },
                "max": max,
                "dominant_cells": covered,
            })
        })
        .collect();
    json!({"materials": splat.materials, "planes": splat.weights.len(), "stats": materials})
}

fn load_project_args(args: &Value) -> Result<(format::Project, String, String), String> {
    let input = opt_str(args, "in")?
        .or(opt_str(args, "input")?)
        .ok_or_else(|| "missing required argument 'in'".to_string())?;
    let out = opt_str(args, "out")?
        .or(opt_str(args, "output")?)
        .unwrap_or_else(|| input.clone());
    let project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    Ok((project, input, out))
}

fn save_edit_project(project: &format::Project, out: &str, extra: Value) -> Result<Value, String> {
    format::save_project(Path::new(out), project).map_err(|e| e.to_string())?;
    let mut obj = serde_json::Map::new();
    obj.insert("output".into(), json!(out));
    obj.insert("width".into(), json!(project.heightfield.width));
    obj.insert("height".into(), json!(project.heightfield.height));
    if let Value::Object(extra_map) = extra {
        for (k, v) in extra_map {
            obj.insert(k, v);
        }
    }
    Ok(Value::Object(obj))
}

fn mask_generator_from_args(args: &Value, name: &str) -> Result<MaskGenerator, String> {
    let kind = req_str(args, "type")?;
    let gen = match kind.to_ascii_lowercase().as_str() {
        "slope" => MaskGenerator::Slope {
            min_deg: opt_f32(args, "min_deg")?.unwrap_or(0.0),
            max_deg: opt_f32(args, "max_deg")?.unwrap_or(60.0),
        },
        "height" => MaskGenerator::Height {
            low: opt_f32(args, "low")?.unwrap_or(0.0),
            high: opt_f32(args, "high")?.unwrap_or(1.0),
        },
        "curvature" => MaskGenerator::Curvature {
            strength: opt_f32(args, "strength")?.unwrap_or(8.0),
        },
        "flow" => MaskGenerator::Flow,
        "wetness" => MaskGenerator::Wetness {
            radius: opt_u32(args, "radius")?.unwrap_or(3),
        },
        "noise" => MaskGenerator::Noise {
            seed: opt_u64(args, "seed")?.unwrap_or(1),
            frequency: opt_f32(args, "frequency")?.unwrap_or(4.0),
            octaves: opt_u32(args, "octaves")?.unwrap_or(5),
            lacunarity: opt_f32(args, "lacunarity")?.unwrap_or(2.0),
            gain: opt_f32(args, "gain")?.unwrap_or(0.5),
            offset: opt_f32(args, "offset")?.unwrap_or(0.0),
        },
        "painted" => {
            let source = opt_str(args, "painted")?
                .or(opt_str(args, "source")?)
                .ok_or_else(|| {
                    "mask type 'painted' needs a 'painted' argument with a stored mask name"
                        .to_string()
                })?;
            MaskGenerator::Painted { name: source }
        }
        "protect" => MaskGenerator::Protect {
            margin_m: opt_f32(args, "margin_m")?
                .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_MARGIN_M),
            feather_m: opt_f32(args, "feather_m")?
                .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_FEATHER_M),
        },
        other => {
            return Err(format!(
                "unknown mask type '{other}' (choose slope, height, curvature, flow, wetness, noise, painted, protect)"
            ))
        }
    };
    let _ = name;
    gen.validate().map_err(|e| e.to_string())?;
    Ok(gen)
}

fn tool_mask_generate(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let generator = mask_generator_from_args(args, &name)?;
    let w = project.heightfield.width;
    let h = project.heightfield.height;
    let cells = w * h;
    let kind = generator.kind();
    let layer = if kind == "protect" {
        // Protection covers road and river corridors, flat pads and the
        // painted mask named "protect".
        let margin = opt_f32(args, "margin_m")?
            .or(opt_f32(args, "margin")?)
            .or(opt_f32(args, "protect_margin_m")?)
            .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_MARGIN_M);
        let feather = opt_f32(args, "feather_m")?
            .or(opt_f32(args, "feather")?)
            .or(opt_f32(args, "protect_feather_m")?)
            .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_FEATHER_M);
        let data = project_protect_mask(
            &project.heightfield,
            &project.rivers,
            &project.roads,
            &project.pads,
            &project.masks,
            margin,
            feather,
        )
        .map_err(|e| e.to_string())?;
        MaskLayer {
            name: name.clone(),
            data,
        }
    } else {
        generator
            .generate_with_context(
                &name,
                Some(&project.heightfield),
                w,
                h,
                &project.heightfield.meta,
                &project.masks,
                &project.rivers,
                &project.roads,
            )
            .map_err(|e| e.to_string())?
    };
    let stats = mask_stats(&layer, cells);
    if let Some(existing) = project.masks.iter_mut().find(|m| m.name == name) {
        *existing = layer;
    } else {
        project.masks.push(layer);
    }
    let count = project.masks.len();
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "name": name,
            "type": kind,
            "mask": stats,
            "mask_count": count,
            "masks": project.masks.iter().map(|m| m.name.clone()).collect::<Vec<_>>(),
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_mask_op(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let a_name = req_str(args, "a")?;
    let op_name = req_str(args, "op")?;
    let a = MaskLayer::find(&project.masks, &a_name)
        .map_err(|e| e.to_string())?
        .clone();
    let op = match op_name.to_ascii_lowercase().as_str() {
        "combine" => {
            let mode = MaskCombine::parse(
                &opt_str(args, "mode")?.unwrap_or_else(|| "multiply".to_string()),
            )
            .map_err(|e| e.to_string())?;
            MaskOp::Combine {
                mode,
                amount: opt_f32(args, "amount")?.unwrap_or(1.0),
            }
        }
        "invert" => MaskOp::Invert,
        "blur" => MaskOp::Blur {
            radius: opt_u32(args, "radius")?.unwrap_or(2),
        },
        "erode" => MaskOp::Erode {
            radius: opt_u32(args, "radius")?.unwrap_or(2),
        },
        "dilate" => MaskOp::Dilate {
            radius: opt_u32(args, "radius")?.unwrap_or(2),
        },
        "levels" => MaskOp::Levels {
            in_low: opt_f32(args, "in_low")?.unwrap_or(0.0),
            in_high: opt_f32(args, "in_high")?.unwrap_or(1.0),
            gamma: opt_f32(args, "gamma")?.unwrap_or(1.0),
            out_low: opt_f32(args, "out_low")?.unwrap_or(0.0),
            out_high: opt_f32(args, "out_high")?.unwrap_or(1.0),
        },
        other => {
            return Err(format!(
                "unknown mask operation '{other}' (choose combine, invert, blur, erode, dilate, levels)"
            ))
        }
    };
    let b = if op.needs_b() {
        let b_name = req_str(args, "b")?;
        Some(
            MaskLayer::find(&project.masks, &b_name)
                .map_err(|e| e.to_string())?
                .clone(),
        )
    } else {
        None
    };
    let w = project.heightfield.width;
    let h = project.heightfield.height;
    let mut result = apply_mask_op_sized(&a, &op, b.as_ref(), w, h).map_err(|e| e.to_string())?;
    result.name = name.clone();
    let cells = w * h;
    let stats = mask_stats(&result, cells);
    if let Some(existing) = project.masks.iter_mut().find(|m| m.name == name) {
        *existing = result;
    } else {
        project.masks.push(result);
    }
    let count = project.masks.len();
    let kind = op.kind();
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "name": name,
            "op": kind,
            "inputs": [a_name, b.map(|layer| layer.name).unwrap_or_default()],
            "mask": stats,
            "mask_count": count,
            "masks": project.masks.iter().map(|m| m.name.clone()).collect::<Vec<_>>(),
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_mask_paint(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let w = project.heightfield.width;
    let h = project.heightfield.height;
    let cells = w * h;
    let index = if let Some(i) = project.masks.iter().position(|m| m.name == name) {
        i
    } else {
        project
            .masks
            .push(MaskLayer::filled(name.clone(), w, h, 0.0));
        project.masks.len() - 1
    };
    let report = paint_mask(
        &mut project.masks[index],
        w,
        h,
        opt_f32(args, "x")?.unwrap_or(0.5),
        opt_f32(args, "y")?.unwrap_or(0.5),
        opt_f32(args, "radius")?.unwrap_or(0.15),
        opt_f32(args, "strength")?.unwrap_or(0.2),
        opt_f32(args, "value")?.or(Some(1.0)),
    )
    .map_err(|e| e.to_string())?;
    let stats = mask_stats(&project.masks[index], cells);
    let count = project.masks.len();
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "name": name,
            "paint": report,
            "mask": stats,
            "mask_count": count,
            "masks": project.masks.iter().map(|m| m.name.clone()).collect::<Vec<_>>(),
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn ensure_material(splat: &mut SplatMap, material: &str, cells: usize) -> Result<usize, String> {
    if let Some(i) = splat.materials.iter().position(|m| m == material) {
        return Ok(i);
    }
    if splat.materials.is_empty() {
        splat.materials.push(material.to_string());
        splat.weights.push(vec![0.0; cells]);
        return Ok(0);
    }
    splat
        .add_material(material, cells)
        .map_err(|e| e.to_string())
}

/// Keep `project.materials` in step with the splat map after low-level splat
/// edits: existing layers are kept, new splat materials get default layers and
/// the order follows the splat materials.
fn sync_materials_to_splat(project: &mut format::Project) {
    let Some(splat) = &project.splat else {
        return;
    };
    let same = project.materials.len() == splat.materials.len()
        && project
            .materials
            .iter()
            .zip(splat.materials.iter())
            .all(|(layer, name)| &layer.name == name);
    if same {
        return;
    }
    let old = project.materials.clone();
    project.materials = splat
        .materials
        .iter()
        .enumerate()
        .map(|(i, name)| {
            old.iter()
                .find(|l| &l.name == name)
                .cloned()
                .unwrap_or_else(|| MaterialLayer::new(name.clone(), i))
        })
        .collect();
}

fn tool_splat_assign(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let material = req_str(args, "material")?;
    let w = project.heightfield.width;
    let h = project.heightfield.height;
    let cells = w * h;
    let mask_name = opt_str(args, "mask")?;
    let mask = match &mask_name {
        Some(m) => Some(
            MaskLayer::find(&project.masks, m)
                .map_err(|e| e.to_string())?
                .data
                .clone(),
        ),
        None => None,
    };
    let weight = opt_f32(args, "weight")?.unwrap_or(1.0);
    let replace = opt_bool(args, "replace")?.unwrap_or(false);
    let splat = project.splat.get_or_insert_with(SplatMap::default);
    ensure_material(splat, &material, cells)?;
    splat
        .assign_from_mask(&material, mask.as_deref(), weight, replace)
        .map_err(|e| e.to_string())?;
    let stats = splat_stats(splat, cells);
    sync_materials_to_splat(&mut project);
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "material": material,
            "from_mask": mask_name,
            "weight": weight,
            "replace": replace,
            "splat": stats,
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_splat_paint(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let material = req_str(args, "material")?;
    let w = project.heightfield.width;
    let h = project.heightfield.height;
    let cells = w * h;
    let splat = project.splat.get_or_insert_with(SplatMap::default);
    if splat.materials.is_empty() {
        splat.materials.push("ground".to_string());
        splat.weights.push(vec![1.0; cells]);
    }
    ensure_material(splat, &material, cells)?;
    let report = splat
        .paint(
            &material,
            w,
            h,
            opt_f32(args, "x")?.unwrap_or(0.5),
            opt_f32(args, "y")?.unwrap_or(0.5),
            opt_f32(args, "radius")?.unwrap_or(0.15),
            opt_f32(args, "strength")?.unwrap_or(0.5),
        )
        .map_err(|e| e.to_string())?;
    let stats = splat_stats(splat, cells);
    sync_materials_to_splat(&mut project);
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "material": material,
            "paint": report,
            "splat": stats,
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_splat_export(args: &Value) -> Result<ToolOutput, String> {
    let (project, _input, _out) = load_project_args(args)?;
    let out_dir = req_str(args, "out_dir")?;
    let prefix = opt_str(args, "prefix")?.unwrap_or_else(|| "splat".to_string());
    let splat = project
        .splat
        .as_ref()
        .ok_or_else(|| "project has no splat map (assign a material first)".to_string())?;
    let w = project.heightfield.width;
    let h = project.heightfield.height;
    let paths = splat
        .export_png(w, h, Path::new(&out_dir), &prefix)
        .map_err(|e| e.to_string())?;
    let files: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
    let value = json!({
        "out_dir": out_dir,
        "prefix": prefix,
        "materials": splat.materials,
        "files": files,
        "planes": files.len().saturating_sub(1),
        "preview": files.last().cloned().unwrap_or_default(),
    });
    Ok(ToolOutput { value, image: None })
}

fn material_layer_summary(project: &format::Project, index: usize) -> Value {
    let layer = &project.materials[index];
    let cells = project.heightfield.cells();
    let weight = project
        .splat
        .as_ref()
        .and_then(|sp| sp.weights.get(index))
        .map(|plane| {
            let sum: f64 = plane.iter().map(|&v| v as f64).sum();
            let max = plane.iter().copied().fold(0.0f32, f32::max);
            let covered = plane.iter().filter(|&&v| v >= 0.5).count();
            json!({
                "mean": if cells > 0 { sum / cells as f64 } else { 0.0 },
                "max": max,
                "dominant_cells": covered,
                "cells": cells,
            })
        });
    json!({
        "name": layer.name,
        "colour": layer.colour,
        "roughness": layer.roughness,
        "colour_texture": layer.colour_texture,
        "roughness_texture": layer.roughness_texture,
        "normal_texture": layer.normal_texture,
        "muted": layer.muted,
        "slope_min_deg": layer.slope_min_deg,
        "slope_max_deg": layer.slope_max_deg,
        "height_min": layer.height_min,
        "height_max": layer.height_max,
        "curvature_min": layer.curvature_min,
        "curvature_max": layer.curvature_max,
        "tiling": layer.tiling,
        "weight": weight,
    })
}

fn material_layers_value(project: &format::Project) -> Value {
    let layers: Vec<Value> = (0..project.materials.len())
        .map(|i| material_layer_summary(project, i))
        .collect();
    json!({
        "materials": project.splat.as_ref().map(|s| s.materials.clone()).unwrap_or_default(),
        "layers": layers,
    })
}

fn tool_material_list(args: &Value) -> Result<ToolOutput, String> {
    let (project, input, _out) = load_project_args(args)?;
    let mut out = material_layers_value(&project);
    out["input"] = json!(input);
    out["count"] = json!(project.materials.len());
    Ok(ToolOutput {
        value: out,
        image: None,
    })
}

fn tool_material_add(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let index = project.add_material(&name).map_err(|e| e.to_string())?;
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "name": name,
            "index": index,
            "count": project.materials.len(),
            "materials": project.splat.as_ref().map(|s| s.materials.clone()).unwrap_or_default(),
            "layers": project.materials.iter().enumerate().map(|(i, _)| material_layer_summary(&project, i)).collect::<Vec<_>>(),
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_material_remove(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    project.remove_material(&name).map_err(|e| e.to_string())?;
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "removed": name,
            "count": project.materials.len(),
            "materials": project.splat.as_ref().map(|s| s.materials.clone()).unwrap_or_default(),
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_material_move(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let from = project
        .splat
        .as_ref()
        .map(|s| s.material_index(&name))
        .transpose()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("material '{name}' does not exist"))?;
    let to = opt_usize(args, "to")?.ok_or_else(|| "missing required argument 'to'".to_string())?;
    let count = project.materials.len();
    if to >= count {
        return Err(format!(
            "'to' index {to} is outside 0..{count} for material '{name}'"
        ));
    }
    let actual = project
        .move_material(&name, to)
        .map_err(|e| e.to_string())?;
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "name": name,
            "from": from,
            "to": actual,
            "materials": project.splat.as_ref().map(|s| s.materials.clone()).unwrap_or_default(),
            "layers": project.materials.iter().enumerate().map(|(i, _)| material_layer_summary(&project, i)).collect::<Vec<_>>(),
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_material_mute(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let muted = opt_bool(args, "muted")?.unwrap_or(true);
    project
        .set_material_muted(&name, muted)
        .map_err(|e| e.to_string())?;
    let index = project
        .materials
        .iter()
        .position(|l| l.name == name)
        .unwrap_or(0);
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "layer": material_layer_summary(&project, index),
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_material_texture(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let kind = parse_texture_kind(&req_str(args, "kind")?)?;
    let texture = match arg(args, "texture") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err("argument 'texture' must be a string or null".to_string()),
    };
    project
        .set_material_texture(&name, kind, texture.as_deref())
        .map_err(|e| e.to_string())?;
    let index = project
        .materials
        .iter()
        .position(|l| l.name == name)
        .unwrap_or(0);
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "layer": material_layer_summary(&project, index),
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_material_auto(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    ensure_materials(&mut project);
    if project.materials.is_empty() {
        return Err("project has no material layers; add a material first".to_string());
    }
    apply_auto_weights(&mut project).map_err(|e| e.to_string())?;
    let splat = project
        .splat
        .as_ref()
        .ok_or_else(|| "auto weights did not produce a splat map".to_string())?;
    let stats = splat_stats(splat, project.heightfield.cells());
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "auto_weights": true,
            "splat": stats,
            "layers": project.materials.iter().enumerate().map(|(i, _)| material_layer_summary(&project, i)).collect::<Vec<_>>(),
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_material_paint(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let material = req_str(args, "material")?;
    let report = project
        .paint_material(
            &material,
            opt_f32(args, "x")?.unwrap_or(0.5),
            opt_f32(args, "y")?.unwrap_or(0.5),
            opt_f32(args, "radius")?.unwrap_or(0.15),
            opt_f32(args, "strength")?.unwrap_or(0.5),
        )
        .map_err(|e| e.to_string())?;
    let splat = project
        .splat
        .as_ref()
        .ok_or_else(|| "project has no splat map".to_string())?;
    let stats = splat_stats(splat, project.heightfield.cells());
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "material": material,
            "paint": report,
            "splat": stats,
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_material_export(args: &Value) -> Result<ToolOutput, String> {
    let (project, _input, _out) = load_project_args(args)?;
    let out_dir = req_str(args, "out_dir")?;
    let prefix = opt_str(args, "prefix")?.unwrap_or_else(|| "material".to_string());
    let splat = project
        .splat
        .as_ref()
        .ok_or_else(|| "project has no splat map (add and assign materials first)".to_string())?;
    if project.materials.is_empty() {
        return Err("project has no material layers".to_string());
    }
    validate_materials(&project.materials, &project.textures, Some(splat))
        .map_err(|e| e.to_string())?;
    let paths = export_material_maps(
        &project.heightfield,
        &project.materials,
        splat,
        &project.textures,
        Path::new(&out_dir),
        &prefix,
    )
    .map_err(|e| e.to_string())?;
    let files: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
    let weights: Vec<String> = splat
        .materials
        .iter()
        .map(|m| {
            let safe: String = m
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            format!("{prefix}-{safe}.png")
        })
        .collect();
    let packed: Vec<String> = files
        .iter()
        .filter(|f| f.contains("-packed-"))
        .cloned()
        .collect();
    let find = |suffix: &str| -> String {
        let name = format!("{prefix}-{suffix}.png");
        paths
            .iter()
            .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(name.as_str()))
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    };
    let value = json!({
        "out_dir": out_dir,
        "prefix": prefix,
        "materials": splat.materials,
        "files": files,
        "weights": weights,
        "preview": find("preview"),
        "packed": packed,
        "albedo": find("albedo"),
        "roughness": find("roughness"),
        "normal": find("normal"),
    });
    Ok(ToolOutput { value, image: None })
}

fn tool_pad_add(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let x = opt_f32(args, "x")?.unwrap_or(0.5);
    let y = opt_f32(args, "y")?.unwrap_or(0.5);
    let radius_m = opt_f32(args, "radius_m")?
        .ok_or_else(|| "missing required argument 'radius_m'".to_string())?;
    let falloff_m = opt_f32(args, "falloff_m")?.unwrap_or(10.0);
    let height_m = opt_f32(args, "height_m")?;
    let pad = PadSpec {
        name: name.clone(),
        center: [x, y],
        radius_m,
        falloff_m,
        height_m,
    };
    pad.validate().map_err(|e| e.to_string())?;
    let changed = flatten_pads(&mut project.heightfield, std::slice::from_ref(&pad))
        .map_err(|e| e.to_string())?;
    if let Some(existing) = project.pads.iter_mut().find(|p| p.name == name) {
        *existing = pad.clone();
    } else {
        project.pads.push(pad.clone());
    }
    let count = project.pads.len();
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "pad": pad,
            "changed_cells": changed,
            "pad_count": count,
            "pads": project.pads,
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_pad_list(args: &Value) -> Result<ToolOutput, String> {
    let (project, input, _out) = load_project_args(args)?;
    Ok(ToolOutput {
        value: json!({
            "input": input,
            "pads": project.pads,
            "count": project.pads.len(),
        }),
        image: None,
    })
}

fn tool_pad_remove(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let before = project.pads.len();
    project.pads.retain(|p| p.name != name);
    if project.pads.len() == before {
        return Err(format!("pad '{name}' does not exist"));
    }
    let count = project.pads.len();
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "removed": name,
            "pad_count": count,
            "pads": project.pads,
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn texture_summary(tex: &Texture) -> Value {
    json!({
        "name": tex.name,
        "kind": tex.kind.as_str(),
        "width": tex.width,
        "height": tex.height,
    })
}

fn project_arg(args: &Value) -> Result<String, String> {
    opt_str(args, "project")?
        .or(opt_str(args, "in")?)
        .or(opt_str(args, "input")?)
        .ok_or_else(|| "missing required argument 'project'".to_string())
}

fn edit_out_arg(args: &Value, project: &str) -> Result<String, String> {
    Ok(opt_str(args, "out")?
        .or(opt_str(args, "output")?)
        .unwrap_or_else(|| project.to_string()))
}

fn load_new_project(args: &Value) -> Result<(format::Project, String), String> {
    let project_path = project_arg(args)?;
    let out = edit_out_arg(args, &project_path)?;
    let project = format::load_project(Path::new(&project_path)).map_err(|e| e.to_string())?;
    Ok((project, out))
}

fn project_save_and_report(
    project: &format::Project,
    out: &str,
    extra: Value,
) -> Result<Value, String> {
    format::save_project(Path::new(out), project).map_err(|e| e.to_string())?;
    let mut obj = serde_json::Map::new();
    obj.insert("project".into(), json!(out));
    obj.insert("width".into(), json!(project.heightfield.width));
    obj.insert("height".into(), json!(project.heightfield.height));
    if let Value::Object(extra_map) = extra {
        for (k, v) in extra_map {
            obj.insert(k, v);
        }
    }
    Ok(Value::Object(obj))
}

fn parse_texture_kind(s: &str) -> Result<TextureKind, String> {
    match s.to_ascii_lowercase().as_str() {
        "albedo" | "colour" | "color" => Ok(TextureKind::Albedo),
        "roughness" => Ok(TextureKind::Roughness),
        "normal" => Ok(TextureKind::Normal),
        other => Err(format!(
            "unknown texture kind '{other}' (choose albedo, roughness, normal)"
        )),
    }
}

fn parse_blend_mode(s: &str) -> Result<BlendMode, String> {
    match s.to_ascii_lowercase().as_str() {
        "normal" => Ok(BlendMode::Normal),
        "multiply" => Ok(BlendMode::Multiply),
        "add" => Ok(BlendMode::Add),
        "screen" => Ok(BlendMode::Screen),
        "overlay" => Ok(BlendMode::Overlay),
        other => Err(format!(
            "unknown blend mode '{other}' (choose normal, multiply, add, screen, overlay)"
        )),
    }
}

fn opt_rgb(args: &Value, key: &str, default: [f32; 3]) -> Result<[f32; 3], String> {
    match arg(args, key) {
        None => Ok(default),
        Some(Value::Array(items)) => {
            if items.len() != 3 {
                return Err(format!(
                    "argument '{key}' must be an array of three numbers [r, g, b]"
                ));
            }
            let mut out = [0.0f32; 3];
            for (i, item) in items.iter().enumerate() {
                let v = item
                    .as_f64()
                    .ok_or_else(|| format!("argument '{key}' must contain numbers"))?;
                out[i] = v as f32;
            }
            Ok(out)
        }
        Some(_) => Err(format!(
            "argument '{key}' must be an array of three numbers [r, g, b]"
        )),
    }
}

fn opt_texture_ref(
    args: &Value,
    key: &str,
    kind: TextureKind,
    textures: &[Texture],
) -> Result<Option<TextureRef>, String> {
    let Some(name) = opt_str(args, key)? else {
        return Ok(None);
    };
    let tref = TextureRef {
        texture: name,
        tiling: opt_f32(args, "tiling")?.unwrap_or(1.0),
        scale: opt_f32(args, "scale")?.unwrap_or(1.0),
        rotation_deg: opt_f32(args, "rotation_deg")?
            .or(opt_f32(args, "rotation")?)
            .unwrap_or(0.0),
        triplanar: opt_bool(args, "triplanar")?.unwrap_or(true),
    };
    tref.validate(textures, kind).map_err(|e| e.to_string())?;
    Ok(Some(tref))
}

fn tool_texture_import(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, out) = load_new_project(args)?;
    let png = req_str(args, "png")?;
    let name = req_str(args, "name")?;
    let kind = parse_texture_kind(&req_str(args, "kind")?)?;
    let replace = opt_bool(args, "replace")?.unwrap_or(false);
    let tex = Texture::from_png(Path::new(&png), &name, kind).map_err(|e| e.to_string())?;
    let existing = project.textures.iter().position(|t| t.name == name);
    if existing.is_some() && !replace {
        return Err(format!(
            "texture '{name}' already exists (set replace=true to overwrite it)"
        ));
    }
    let summary = texture_summary(&tex);
    match existing {
        Some(i) => project.textures[i] = tex,
        None => project.textures.push(tex),
    }
    project
        .albedo
        .validate(&project.textures, &project.masks, project.splat.as_ref())
        .map_err(|e| e.to_string())?;
    let textures: Vec<Value> = project.textures.iter().map(texture_summary).collect();
    let value = project_save_and_report(
        &project,
        &out,
        json!({ "texture": summary, "textures": textures }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_texture_list(args: &Value) -> Result<ToolOutput, String> {
    let project_path = project_arg(args)?;
    let project = format::load_project(Path::new(&project_path)).map_err(|e| e.to_string())?;
    let textures: Vec<Value> = project.textures.iter().map(texture_summary).collect();
    let value = json!({ "project": project_path, "textures": textures });
    Ok(ToolOutput { value, image: None })
}

fn albedo_layer_from_args(args: &Value, project: &format::Project) -> Result<AlbedoLayer, String> {
    let name = req_str(args, "name")?;
    let kind_name = req_str(args, "kind")?;
    let kind = match kind_name.to_ascii_lowercase().replace('-', "_").as_str() {
        "colour" | "color" => AlbedoKind::Colour {
            color: opt_rgb(args, "color", [0.8, 0.8, 0.8])?,
        },
        "slope" => AlbedoKind::Slope {
            min_deg: opt_f32(args, "min_deg")?.unwrap_or(0.0),
            max_deg: opt_f32(args, "max_deg")?.unwrap_or(60.0),
            color: opt_rgb(args, "color", [0.5, 0.5, 0.5])?,
        },
        "height" => AlbedoKind::Height {
            low: opt_f32(args, "low")?.unwrap_or(0.0),
            high: opt_f32(args, "high")?.unwrap_or(1.0),
            color: opt_rgb(args, "color", [0.5, 0.5, 0.5])?,
        },
        "noise" => AlbedoKind::Noise {
            seed: opt_u64(args, "seed")?.unwrap_or(1),
            frequency: opt_f32(args, "frequency")?.unwrap_or(4.0),
            octaves: opt_u32(args, "octaves")?.unwrap_or(5),
            lacunarity: opt_f32(args, "lacunarity")?.unwrap_or(2.0),
            gain: opt_f32(args, "gain")?.unwrap_or(0.5),
            color_a: opt_rgb(args, "color_a", [0.2, 0.2, 0.2])?,
            color_b: opt_rgb(args, "color_b", [0.8, 0.8, 0.8])?,
        },
        "splat_mask" | "splatm" => AlbedoKind::SplatMask {
            material: req_str(args, "material")?,
            color: opt_rgb(args, "color", [0.7, 0.7, 0.7])?,
        },
        "texture" => AlbedoKind::Texture {
            texture: req_str(args, "texture")?,
            tiling: opt_f32(args, "tiling")?.unwrap_or(1.0),
            scale: opt_f32(args, "scale")?.unwrap_or(1.0),
            rotation_deg: opt_f32(args, "rotation_deg")?
                .or(opt_f32(args, "rotation")?)
                .unwrap_or(0.0),
            triplanar: opt_bool(args, "triplanar")?.unwrap_or(true),
        },
        other => {
            return Err(format!(
                "unknown albedo layer kind '{other}' (choose colour, slope, height, noise, splat_mask, texture)"
            ))
        }
    };
    let mut mask = None;
    if let Some(m) = opt_str(args, "mask")? {
        if m.is_empty() {
            return Err("argument 'mask' must not be empty".to_string());
        }
        mask = Some(LayerMask::Mask { name: m });
    }
    if let Some(s) = opt_str(args, "splat_mask")? {
        if mask.is_some() {
            return Err("use only one of 'mask' and 'splat_mask'".to_string());
        }
        if s.is_empty() {
            return Err("argument 'splat_mask' must not be empty".to_string());
        }
        mask = Some(LayerMask::Splat { material: s });
    }
    let blend = match opt_str(args, "blend")? {
        Some(b) => parse_blend_mode(&b)?,
        None => BlendMode::Normal,
    };
    let layer = AlbedoLayer {
        name,
        kind,
        opacity: opt_f32(args, "opacity")?.unwrap_or(1.0),
        blend,
        mask,
        enabled: opt_bool(args, "enabled")?.unwrap_or(true),
    };
    layer
        .validate(&project.textures, &project.masks, project.splat.as_ref())
        .map_err(|e| e.to_string())?;
    Ok(layer)
}

fn tool_albedo_layer(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, out) = load_new_project(args)?;
    let name = req_str(args, "name")?;
    if opt_bool(args, "remove")?.unwrap_or(false) {
        let before = project.albedo.layers.len();
        project.albedo.layers.retain(|l| l.name != name);
        if project.albedo.layers.len() == before {
            return Err(format!("albedo layer '{name}' does not exist"));
        }
        let layers = json!(project.albedo.layers);
        let value = project_save_and_report(
            &project,
            &out,
            json!({ "removed": name, "layer": Value::Null, "layers": layers }),
        )?;
        return Ok(ToolOutput { value, image: None });
    }
    let layer = albedo_layer_from_args(args, &project)?;
    if let Some(existing) = project.albedo.layers.iter_mut().find(|l| l.name == name) {
        *existing = layer.clone();
    } else {
        project.albedo.layers.push(layer.clone());
    }
    project
        .albedo
        .validate(&project.textures, &project.masks, project.splat.as_ref())
        .map_err(|e| e.to_string())?;
    let layers = json!(project.albedo.layers);
    let value =
        project_save_and_report(&project, &out, json!({ "layer": layer, "layers": layers }))?;
    Ok(ToolOutput { value, image: None })
}

fn tool_albedo_list(args: &Value) -> Result<ToolOutput, String> {
    let project_path = project_arg(args)?;
    let project = format::load_project(Path::new(&project_path)).map_err(|e| e.to_string())?;
    let value = json!({
        "project": project_path,
        "layers": project.albedo.layers,
        "layer_count": project.albedo.layers.len(),
        "roughness": project.albedo.roughness,
        "normal": project.albedo.normal,
        "textures": project.textures.iter().map(texture_summary).collect::<Vec<_>>(),
    });
    Ok(ToolOutput { value, image: None })
}

fn tool_albedo_roughness(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, out) = load_new_project(args)?;
    let clear = opt_bool(args, "clear_texture")?.unwrap_or(false);
    let mut cfg = project.albedo.roughness.clone();
    if let Some(base) = opt_f32(args, "base")? {
        cfg.base = base;
    }
    if let Some(strength) = opt_f32(args, "strength")? {
        cfg.strength = strength;
    }
    if clear {
        cfg.texture = None;
    } else if let Some(t) =
        opt_texture_ref(args, "texture", TextureKind::Roughness, &project.textures)?
    {
        cfg.texture = Some(t);
    }
    project.albedo.roughness = cfg;
    project
        .albedo
        .validate(&project.textures, &project.masks, project.splat.as_ref())
        .map_err(|e| e.to_string())?;
    let value = project_save_and_report(
        &project,
        &out,
        json!({ "roughness": project.albedo.roughness }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_albedo_normal(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, out) = load_new_project(args)?;
    let clear = opt_bool(args, "clear_texture")?.unwrap_or(false);
    let mut cfg = project.albedo.normal.clone();
    if let Some(strength) = opt_f32(args, "strength")? {
        cfg.strength = strength;
    }
    if clear {
        cfg.texture = None;
    } else if let Some(t) =
        opt_texture_ref(args, "texture", TextureKind::Normal, &project.textures)?
    {
        cfg.texture = Some(t);
    }
    project.albedo.normal = cfg;
    project
        .albedo
        .validate(&project.textures, &project.masks, project.splat.as_ref())
        .map_err(|e| e.to_string())?;
    let value =
        project_save_and_report(&project, &out, json!({ "normal": project.albedo.normal }))?;
    Ok(ToolOutput { value, image: None })
}

fn tool_albedo_clear(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, out) = load_new_project(args)?;
    let all = opt_bool(args, "all")?.unwrap_or(false);
    let cleared = project.albedo.layers.len();
    project.albedo.layers.clear();
    if all {
        project.albedo.roughness = RoughnessConfig::default();
        project.albedo.normal = NormalConfig::default();
    }
    let value = project_save_and_report(
        &project,
        &out,
        json!({
            "cleared_layers": cleared,
            "all": all,
            "layers": project.albedo.layers,
            "roughness": project.albedo.roughness,
            "normal": project.albedo.normal,
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_bake(args: &Value) -> Result<ToolOutput, String> {
    let project_path = project_arg(args)?;
    let out = req_str(args, "out")?;
    let project = format::load_project(Path::new(&project_path)).map_err(|e| e.to_string())?;
    let cfg: AlbedoConfig = project.albedo.clone();
    let baked = bake_color(
        &project.heightfield,
        &project.masks,
        project.splat.as_ref(),
        &project.textures,
        &cfg,
    )
    .map_err(|e| e.to_string())?;
    baked
        .save_albedo_png(Path::new(&out))
        .map_err(|e| e.to_string())?;
    let roughness = match opt_str(args, "roughness")? {
        Some(path) => {
            baked
                .save_roughness_png(Path::new(&path))
                .map_err(|e| e.to_string())?;
            Some(path)
        }
        None => None,
    };
    let normal = match opt_str(args, "normal")? {
        Some(path) => {
            baked
                .save_normal_png(Path::new(&path))
                .map_err(|e| e.to_string())?;
            Some(path)
        }
        None => None,
    };
    let value = json!({
        "project": project_path,
        "width": baked.width,
        "height": baked.height,
        "albedo": out,
        "roughness": roughness,
        "normal": normal,
        "layers": project.albedo.layers.len(),
    });
    Ok(ToolOutput { value, image: None })
}

fn parse_points_value(v: &Value, what: &str) -> Result<Vec<[f32; 2]>, String> {
    if let Some(s) = v.as_str() {
        let mut pts: Vec<[f32; 2]> = Vec::new();
        for tok in s.split([';', '\n']) {
            let tok = tok.trim();
            if tok.is_empty() {
                continue;
            }
            let mut it = tok.split(',');
            let x = it
                .next()
                .ok_or_else(|| format!("{what}: expected 'x,y' in '{tok}'"))?
                .trim()
                .parse::<f32>()
                .map_err(|_| format!("{what}: bad x coordinate in '{tok}'"))?;
            let y = it
                .next()
                .ok_or_else(|| format!("{what}: expected 'x,y' in '{tok}'"))?
                .trim()
                .parse::<f32>()
                .map_err(|_| format!("{what}: bad y coordinate in '{tok}'"))?;
            if it.next().is_some() || !x.is_finite() || !y.is_finite() {
                return Err(format!("{what}: expected finite 'x,y' pairs"));
            }
            pts.push([x, y]);
        }
        if pts.is_empty() {
            return Err(format!("{what}: give at least one 'x,y' point"));
        }
        return Ok(pts);
    }
    let arr = v
        .as_array()
        .ok_or_else(|| format!("{what} must be an array of [x, y] pairs or a string 'x,y;x,y'"))?;
    let mut pts: Vec<[f32; 2]> = Vec::new();
    for (i, item) in arr.iter().enumerate() {
        let pair = item
            .as_array()
            .ok_or_else(|| format!("{what}[{i}] must be a pair [x, y]"))?;
        if pair.len() != 2 {
            return Err(format!("{what}[{i}] must have exactly two numbers"));
        }
        let mut c = [0.0f32; 2];
        for (j, slot) in c.iter_mut().enumerate() {
            let n = pair[j]
                .as_f64()
                .ok_or_else(|| format!("{what}[{i}][{j}] must be a number"))?;
            *slot = n as f32;
            if !slot.is_finite() {
                return Err(format!("{what}[{i}][{j}] must be finite"));
            }
        }
        pts.push(c);
    }
    if pts.is_empty() {
        return Err(format!("{what}: give at least one [x, y] pair"));
    }
    Ok(pts)
}

fn points_arg(args: &Value, key: &str) -> Result<Vec<[f32; 2]>, String> {
    let v = arg(args, key).ok_or_else(|| {
        format!("missing required argument '{key}' (array of [x, y] pairs or string 'x,y;x,y')")
    })?;
    parse_points_value(v, key)
}

fn position_arg(args: &Value) -> Result<[f32; 2], String> {
    let Some(v) = arg(args, "position") else {
        return Err(
            "missing required argument 'position' (an [x, y] pair or 'x,y' in 0..=1)".to_string(),
        );
    };
    if let Some(arr) = v.as_array() {
        if arr.len() == 2 && arr.iter().all(|c| c.is_number()) {
            let mut out = [0.0f32; 2];
            for (j, slot) in out.iter_mut().enumerate() {
                let n = arr[j]
                    .as_f64()
                    .ok_or_else(|| format!("position[{j}] must be a number"))?;
                *slot = n as f32;
                if !slot.is_finite() {
                    return Err(format!("position[{j}] must be finite"));
                }
            }
            return Ok(out);
        }
        if arr.len() == 1 {
            let pts = parse_points_value(v, "position")?;
            return Ok(pts[0]);
        }
        return Err("argument 'position' must be one [x, y] pair".to_string());
    }
    let pts = parse_points_value(v, "position")?;
    if pts.len() != 1 {
        return Err("argument 'position' must be one [x, y] pair".to_string());
    }
    Ok(pts[0])
}

fn parse_cut_fill_mode(s: &str) -> Result<CutFillMode, String> {
    match s.to_ascii_lowercase().as_str() {
        "cut" => Ok(CutFillMode::Cut),
        "fill" => Ok(CutFillMode::Fill),
        "both" => Ok(CutFillMode::Both),
        other => Err(format!(
            "unknown road mode '{other}' (choose cut, fill or both)"
        )),
    }
}

fn mesh_object_summary(o: &MeshObject) -> Value {
    let (verts, tris) = o.kind.local_mesh();
    let kind = match &o.kind {
        MeshObjectKind::Box {
            width,
            depth,
            height,
        } => json!({"type": "box", "width": width, "depth": depth, "height": height}),
        MeshObjectKind::Cylinder {
            radius,
            height,
            segments,
        } => json!({"type": "cylinder", "radius": radius, "height": height, "segments": segments}),
        MeshObjectKind::Cone {
            radius,
            height,
            segments,
        } => json!({"type": "cone", "radius": radius, "height": height, "segments": segments}),
        MeshObjectKind::Obj { .. } => json!({
            "type": "obj",
            "vertices": verts.len(),
            "triangles": tris.len(),
        }),
        MeshObjectKind::Stl { .. } => json!({
            "type": "stl",
            "vertices": verts.len(),
            "triangles": tris.len(),
        }),
        MeshObjectKind::Gltf { .. } => json!({
            "type": "gltf",
            "vertices": verts.len(),
            "triangles": tris.len(),
        }),
    };
    json!({
        "name": o.name,
        "kind": kind,
        "position": o.position,
        "rotation_deg": o.rotation_deg,
        "rotation_x_deg": o.rotation_x_deg,
        "rotation_z_deg": o.rotation_z_deg,
        "scale": o.scale,
        "scale_x": o.scale_x,
        "scale_y": o.scale_y,
        "scale_z": o.scale_z,
        "snap_to_terrain": o.snap_to_terrain,
        "offset_m": o.offset_m,
        "vertices": verts.len(),
        "triangles": tris.len(),
    })
}

fn tool_river_carve(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let points = match opt_str(args, "path_file")? {
        Some(path) => {
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("cannot read river path file '{path}': {e}"))?;
            parse_river_path(&text).map_err(|e| e.to_string())?
        }
        None => points_arg(args, "points")?,
    };
    let width =
        opt_f32(args, "width")?.ok_or_else(|| "missing required argument 'width'".to_string())?;
    let depth =
        opt_f32(args, "depth")?.ok_or_else(|| "missing required argument 'depth'".to_string())?;
    let width_profile = opt_f32_list(args, "width_profile")?;
    let depth_profile = opt_f32_list(args, "depth_profile")?;
    let spec = RiverSpec {
        name: name.clone(),
        points,
        width,
        depth,
        bed_slope: opt_f32(args, "bed_slope")?.unwrap_or(0.01),
        meander: opt_f32(args, "meander")?.unwrap_or(0.0),
        meander_frequency: opt_f32(args, "meander_frequency")?.unwrap_or(2.0),
        meander_seed: opt_u64(args, "meander_seed")?.unwrap_or(1),
        bank_falloff: opt_f32(args, "bank_falloff")?.unwrap_or(25.0),
        flow_detail: opt_f32(args, "flow_detail")?.unwrap_or(0.5),
        width_profile,
        depth_profile,
        enabled: opt_bool(args, "enabled")?.unwrap_or(true),
    };
    validate_rivers(&[spec.clone()]).map_err(|e| e.to_string())?;
    let mask_name = opt_str(args, "mask")?.or(opt_str(args, "mask_name")?);
    let no_protect = opt_bool(args, "no_protect")?.unwrap_or(false);
    let margin = opt_f32(args, "protect_margin_m")?
        .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_MARGIN_M);
    let feather = opt_f32(args, "protect_feather_m")?
        .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_FEATHER_M);
    let protect = if no_protect {
        None
    } else {
        Some(
            project_carve_protect_mask(
                &project.heightfield,
                &project.rivers,
                &project.roads,
                &project.pads,
                &project.masks,
                true,
                margin,
                feather,
            )
            .map_err(|e| e.to_string())?,
        )
    };
    let result = carve_rivers_protected(
        &mut project.heightfield,
        &[spec.clone()],
        mask_name.as_deref(),
        protect.as_deref(),
    )
    .map_err(|e| e.to_string())?;
    if let Some(i) = project.rivers.iter().position(|r| r.name == name) {
        project.rivers[i] = spec.clone();
    } else {
        project.rivers.push(spec.clone());
    }
    if let Some(mask) = result.mask {
        if let Some(existing) = project.masks.iter_mut().find(|m| m.name == mask.name) {
            *existing = mask;
        } else {
            project.masks.push(mask);
        }
    }
    let report = result.reports.first().cloned();
    let river_count = project.rivers.len();
    let mask_count = project.masks.len();
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "river": spec.name,
            "report": report,
            "mask": mask_name,
            "river_count": river_count,
            "mask_count": mask_count,
            "rivers": project.rivers.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
            "protection": {
                "enabled": !no_protect,
                "margin_m": margin,
                "feather_m": feather,
            },
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_river_list(args: &Value) -> Result<ToolOutput, String> {
    let (project, input, _out) = load_project_args(args)?;
    let masks: Vec<String> = project.masks.iter().map(|m| m.name.clone()).collect();
    let value = json!({
        "input": input,
        "rivers": project.rivers,
        "count": project.rivers.len(),
        "masks": masks,
    });
    Ok(ToolOutput { value, image: None })
}

fn tool_river_remove(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let Some(i) = project.rivers.iter().position(|r| r.name == name) else {
        return Err(format!("river '{name}' not found in project"));
    };
    project.rivers.remove(i);
    let count = project.rivers.len();
    let value = save_edit_project(
        &project,
        &out,
        json!({ "removed": name, "river_count": count }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_road_carve(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let points = points_arg(args, "points")?;
    let width =
        opt_f32(args, "width")?.ok_or_else(|| "missing required argument 'width'".to_string())?;
    let mode = match opt_str(args, "mode")? {
        Some(m) => parse_cut_fill_mode(&m)?,
        None => CutFillMode::Both,
    };
    let spec = RoadSpec {
        name: name.clone(),
        points,
        width,
        shoulder: opt_f32(args, "shoulder")?.unwrap_or(6.0),
        mode,
        max_cut_slope: opt_f32(args, "max_cut_slope")?.unwrap_or(1.0),
        max_fill_slope: opt_f32(args, "max_fill_slope")?.unwrap_or(1.0),
        crown: opt_f32(args, "crown")?.unwrap_or(0.08),
        smoothing: opt_f32(args, "smoothing")?.unwrap_or(30.0),
        enabled: opt_bool(args, "enabled")?.unwrap_or(true),
    };
    validate_roads(&[spec.clone()]).map_err(|e| e.to_string())?;
    let mask_name = opt_str(args, "mask")?.or(opt_str(args, "mask_name")?);
    let no_protect = opt_bool(args, "no_protect")?.unwrap_or(false);
    let margin = opt_f32(args, "protect_margin_m")?
        .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_MARGIN_M);
    let feather = opt_f32(args, "protect_feather_m")?
        .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_FEATHER_M);
    let protect = if no_protect {
        None
    } else {
        Some(
            project_carve_protect_mask(
                &project.heightfield,
                &project.rivers,
                &project.roads,
                &project.pads,
                &project.masks,
                false,
                margin,
                feather,
            )
            .map_err(|e| e.to_string())?,
        )
    };
    let result = carve_roads_protected(
        &mut project.heightfield,
        &[spec.clone()],
        mask_name.as_deref(),
        protect.as_deref(),
    )
    .map_err(|e| e.to_string())?;
    if let Some(i) = project.roads.iter().position(|r| r.name == name) {
        project.roads[i] = spec.clone();
    } else {
        project.roads.push(spec.clone());
    }
    if let Some(mask) = result.mask {
        if let Some(existing) = project.masks.iter_mut().find(|m| m.name == mask.name) {
            *existing = mask;
        } else {
            project.masks.push(mask);
        }
    }
    let report = result.reports.first().cloned();
    let road_count = project.roads.len();
    let mask_count = project.masks.len();
    let value = save_edit_project(
        &project,
        &out,
        json!({
            "road": spec.name,
            "mode": spec.mode.as_str(),
            "report": report,
            "mask": mask_name,
            "road_count": road_count,
            "mask_count": mask_count,
            "roads": project.roads.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
            "protection": {
                "enabled": !no_protect,
                "margin_m": margin,
                "feather_m": feather,
            },
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_road_list(args: &Value) -> Result<ToolOutput, String> {
    let (project, input, _out) = load_project_args(args)?;
    let masks: Vec<String> = project.masks.iter().map(|m| m.name.clone()).collect();
    let value = json!({
        "input": input,
        "roads": project.roads,
        "count": project.roads.len(),
        "masks": masks,
    });
    Ok(ToolOutput { value, image: None })
}

fn tool_road_remove(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let Some(i) = project.roads.iter().position(|r| r.name == name) else {
        return Err(format!("road '{name}' not found in project"));
    };
    project.roads.remove(i);
    let count = project.roads.len();
    let value = save_edit_project(
        &project,
        &out,
        json!({ "removed": name, "road_count": count }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn opt_f32_any(args: &Value, keys: &[&str]) -> Result<Option<f32>, String> {
    for k in keys {
        if let Some(v) = opt_f32(args, k)? {
            return Ok(Some(v));
        }
    }
    Ok(None)
}

fn unique_copy_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    let first = format!("{base}_copy");
    if !taken(&first) {
        return first;
    }
    for i in 2..=9999 {
        let candidate = format!("{first}{i}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    format!("{first}_extra")
}

fn tool_object_add(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    if project.objects.iter().any(|o| o.name == name) {
        return Err(format!(
            "object '{name}' already exists (remove it or move it with terrane_object_move)"
        ));
    }
    let position = position_arg(args)?;
    let kind_name = req_str(args, "kind")?.to_ascii_lowercase();
    let segments = opt_u32(args, "segments")?.unwrap_or(16);
    let kind = match kind_name.as_str() {
        "box" => MeshObjectKind::Box {
            width: opt_f32(args, "width")?.unwrap_or(10.0),
            depth: opt_f32(args, "depth")?.unwrap_or(10.0),
            height: opt_f32(args, "height")?.unwrap_or(10.0),
        },
        "cylinder" => MeshObjectKind::Cylinder {
            radius: opt_f32(args, "radius")?.unwrap_or(5.0),
            height: opt_f32(args, "height")?.unwrap_or(12.0),
            segments,
        },
        "cone" => MeshObjectKind::Cone {
            radius: opt_f32(args, "radius")?.unwrap_or(5.0),
            height: opt_f32(args, "height")?.unwrap_or(12.0),
            segments,
        },
        "obj" => {
            let path = opt_str(args, "obj_path")?
                .or(opt_str(args, "obj")?)
                .ok_or_else(|| {
                    "kind 'obj' needs 'obj_path' pointing to a Wavefront OBJ file".to_string()
                })?;
            load_obj_file(Path::new(&path)).map_err(|e| e.to_string())?
        }
        "stl" => {
            let path = opt_str(args, "stl_path")?
                .or(opt_str(args, "stl")?)
                .ok_or_else(|| {
                    "kind 'stl' needs 'stl_path' pointing to a binary or ASCII STL file".to_string()
                })?;
            terrane_core::objects::load_stl_file(Path::new(&path)).map_err(|e| e.to_string())?
        }
        "gltf" | "glb" => {
            let path = opt_str(args, "gltf_path")?
                .or(opt_str(args, "gltf")?)
                .or(opt_str(args, "glb_path")?)
                .ok_or_else(|| {
                    "kind 'gltf' needs 'gltf_path' pointing to a .gltf or .glb file".to_string()
                })?;
            load_gltf_file(Path::new(&path)).map_err(|e| e.to_string())?
        }
        other => {
            return Err(format!(
                "unknown object kind '{other}' (choose box, cylinder, cone, obj, stl or gltf)"
            ))
        }
    };
    let obj = MeshObject {
        name: name.clone(),
        kind,
        position,
        rotation_deg: opt_f32_any(args, &["rotation", "rotation_deg", "rotation_y"])?
            .unwrap_or(0.0),
        rotation_x_deg: opt_f32_any(args, &["rotation_x", "rotation_x_deg"])?.unwrap_or(0.0),
        rotation_z_deg: opt_f32_any(args, &["rotation_z", "rotation_z_deg"])?.unwrap_or(0.0),
        scale: opt_f32(args, "scale")?.unwrap_or(1.0),
        scale_x: opt_f32(args, "scale_x")?.unwrap_or(1.0),
        scale_y: opt_f32(args, "scale_y")?.unwrap_or(1.0),
        scale_z: opt_f32(args, "scale_z")?.unwrap_or(1.0),
        snap_to_terrain: opt_bool(args, "snap_to_terrain")?.unwrap_or(true),
        offset_m: opt_f32(args, "offset")?
            .or(opt_f32(args, "offset_m")?)
            .unwrap_or(0.0),
    };
    obj.validate().map_err(|e| e.to_string())?;
    let summary = mesh_object_summary(&obj);
    project.objects.push(obj);
    let count = project.objects.len();
    let value = save_edit_project(
        &project,
        &out,
        json!({ "object": summary, "object_count": count }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_object_list(args: &Value) -> Result<ToolOutput, String> {
    let (project, input, _out) = load_project_args(args)?;
    let objects: Vec<Value> = project.objects.iter().map(mesh_object_summary).collect();
    let value = json!({
        "input": input,
        "objects": objects,
        "count": project.objects.len(),
    });
    Ok(ToolOutput { value, image: None })
}

fn tool_object_move(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let Some(i) = project.objects.iter().position(|o| o.name == name) else {
        return Err(format!("object '{name}' not found in project"));
    };
    let has_pos = arg(args, "position").is_some();
    let has_rot = [
        "rotation",
        "rotation_deg",
        "rotation_y",
        "rotation_x",
        "rotation_x_deg",
        "rotation_z",
        "rotation_z_deg",
    ]
    .iter()
    .any(|k| arg(args, k).is_some());
    let has_scale = ["scale", "scale_x", "scale_y", "scale_z"]
        .iter()
        .any(|k| arg(args, k).is_some());
    let has_offset = arg(args, "offset").is_some() || arg(args, "offset_m").is_some();
    let has_snap = arg(args, "snap_to_terrain").is_some();
    if !(has_pos || has_rot || has_scale || has_offset || has_snap) {
        return Err(
            "give at least one of position, rotation, rotation_x, rotation_z, scale, scale_x, scale_y, scale_z, offset or snap_to_terrain".to_string(),
        );
    }
    let obj = &mut project.objects[i];
    if has_pos {
        obj.position = position_arg(args)?;
    }
    if let Some(r) = opt_f32_any(args, &["rotation", "rotation_deg", "rotation_y"])? {
        obj.rotation_deg = r;
    }
    if let Some(r) = opt_f32_any(args, &["rotation_x", "rotation_x_deg"])? {
        obj.rotation_x_deg = r;
    }
    if let Some(r) = opt_f32_any(args, &["rotation_z", "rotation_z_deg"])? {
        obj.rotation_z_deg = r;
    }
    if let Some(s) = opt_f32(args, "scale")? {
        obj.scale = s;
    }
    if let Some(s) = opt_f32(args, "scale_x")? {
        obj.scale_x = s;
    }
    if let Some(s) = opt_f32(args, "scale_y")? {
        obj.scale_y = s;
    }
    if let Some(s) = opt_f32(args, "scale_z")? {
        obj.scale_z = s;
    }
    if let Some(o) = opt_f32(args, "offset")?.or(opt_f32(args, "offset_m")?) {
        obj.offset_m = o;
    }
    if let Some(snap) = opt_bool(args, "snap_to_terrain")? {
        obj.snap_to_terrain = snap;
    }
    validate_objects(&project.objects).map_err(|e| e.to_string())?;
    let summary = mesh_object_summary(&project.objects[i]);
    let count = project.objects.len();
    let value = save_edit_project(
        &project,
        &out,
        json!({ "object": summary, "object_count": count }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_object_remove(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let Some(i) = project.objects.iter().position(|o| o.name == name) else {
        return Err(format!("object '{name}' not found in project"));
    };
    project.objects.remove(i);
    let count = project.objects.len();
    let value = save_edit_project(
        &project,
        &out,
        json!({ "removed": name, "object_count": count }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_object_duplicate(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let name = req_str(args, "name")?;
    let Some(src) = project.objects.iter().find(|o| o.name == name).cloned() else {
        return Err(format!("object '{name}' not found in project"));
    };
    let new_name = match opt_str(args, "new_name")? {
        Some(n) if n == name => return Err(format!("new name '{n}' must differ from the source")),
        Some(n) if project.objects.iter().any(|o| o.name == n) => {
            return Err(format!("object '{n}' already exists in project"))
        }
        Some(n) => n,
        None => unique_copy_name(&name, |n| project.objects.iter().any(|o| o.name == n)),
    };
    let mut copy = src;
    copy.name = new_name.clone();
    copy.validate().map_err(|e| e.to_string())?;
    project.objects.push(copy);
    let count = project.objects.len();
    let summary = mesh_object_summary(&project.objects[count - 1]);
    let value = save_edit_project(
        &project,
        &out,
        json!({ "source": name, "object": summary, "object_count": count }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn tool_object_csg(args: &Value) -> Result<ToolOutput, String> {
    let (mut project, _input, out) = load_project_args(args)?;
    let op_name = req_str(args, "op")?;
    let op = CsgOp::parse(&op_name).ok_or_else(|| {
        format!("unknown CSG op '{op_name}' (choose union, subtract or intersect)")
    })?;
    let a_name = req_str(args, "a")?;
    let b_name = req_str(args, "b")?;
    let Some(a_obj) = project.objects.iter().find(|o| o.name == a_name).cloned() else {
        return Err(format!("object '{a_name}' not found in project"));
    };
    if b_name.eq_ignore_ascii_case("terrain") {
        let report = csg_terrain_heightfield(&mut project.heightfield, &a_obj, op)
            .map_err(|e| e.to_string())?;
        let summary = mesh_object_summary(&a_obj);
        let count = project.objects.len();
        let value = save_edit_project(
            &project,
            &out,
            json!({
                "op": op.as_str(),
                "target": "terrain",
                "object": summary,
                "report": {
                    "covered_cells": report.covered_cells,
                    "changed_cells": report.changed_cells,
                    "max_delta_m": report.max_delta_m,
                },
                "object_count": count,
            }),
        )?;
        Ok(ToolOutput { value, image: None })
    } else {
        let Some(b_obj) = project.objects.iter().find(|o| o.name == b_name).cloned() else {
            return Err(format!("object '{b_name}' not found in project"));
        };
        let result_name =
            opt_str(args, "name")?.unwrap_or_else(|| format!("{a_name}_{}_{b_name}", op.as_str()));
        if result_name == a_name || result_name == b_name {
            return Err(format!(
                "result name '{result_name}' must differ from the input objects"
            ));
        }
        if project.objects.iter().any(|o| o.name == result_name) {
            return Err(format!("object '{result_name}' already exists in project"));
        }
        let result = csg_mesh_objects(&project.heightfield, &a_obj, &b_obj, op, &result_name)
            .map_err(|e| e.to_string())?;
        project.objects.push(result);
        let count = project.objects.len();
        let summary = mesh_object_summary(&project.objects[count - 1]);
        let value = save_edit_project(
            &project,
            &out,
            json!({
                "op": op.as_str(),
                "target": "object",
                "a": a_name,
                "b": b_name,
                "result": summary,
                "object_count": count,
            }),
        )?;
        Ok(ToolOutput { value, image: None })
    }
}

fn tool_list_presets() -> Result<ToolOutput, String> {
    let list: Vec<Value> = presets::list()
        .into_iter()
        .map(|p| {
            json!({
                "name": p.name,
                "description": p.description,
                "erosion": p.erosion,
                "thermal": p.thermal,
                "meta": p.meta,
            })
        })
        .collect();
    let prompt_list: Vec<Value> = presets::list_prompt()
        .into_iter()
        .map(|p| {
            json!({
                "name": p.name,
                "description": p.description,
                "erosion": p.erosion,
                "thermal": p.thermal,
                "meta": p.meta,
            })
        })
        .collect();
    Ok(ToolOutput {
        value: json!({
            "terrain_presets": list,
            "erosion_presets": presets::EROSION_PRESET_NAMES,
            "prompt_presets": prompt_list,
        }),
        image: None,
    })
}

fn prompt_plan_from_args(args: &Value) -> Result<terrane_core::prompt::PromptPlan, String> {
    let text = req_str(args, "text")?;
    let seed = opt_u64(args, "seed")?;
    let offline = opt_bool(args, "offline")?.unwrap_or(false);
    let endpoint = opt_str(args, "model_endpoint")?;
    let model = opt_str(args, "model")?;
    terrane_core::prompt::plan_for(&text, seed, offline, endpoint.as_deref(), model.as_deref())
        .map_err(|e| e.to_string())
}

fn tool_prompt_propose(args: &Value) -> Result<ToolOutput, String> {
    let plan = prompt_plan_from_args(args)?;
    plan.validate().map_err(|e| e.to_string())?;
    let value = serde_json::to_value(&plan).map_err(|e| e.to_string())?;
    Ok(ToolOutput { value, image: None })
}

fn tool_prompt_apply(args: &Value) -> Result<ToolOutput, String> {
    let out = req_str(args, "out")?;
    let plan = prompt_plan_from_args(args)?;
    plan.validate().map_err(|e| e.to_string())?;
    let (w, h) = dims_from_args(args, 512)?;
    let started = std::time::Instant::now();
    let project = plan.apply(w, h).map_err(|e| e.to_string())?;
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let graph = json!({
        "nodes": plan.graph.nodes.len(),
        "connections": plan.graph.connections.len(),
    });
    let mask_names: Vec<String> = project.masks.iter().map(|m| m.name.clone()).collect();
    let value = save_full_project_report(
        &project,
        &out,
        json!({
            "disclosure": plan.disclosure,
            "source": plan.source,
            "model": plan.model,
            "endpoint": plan.endpoint,
            "preset": plan.preset,
            "seed": plan.seed,
            "keywords": plan.keywords,
            "steps": plan.steps,
            "graph": graph,
            "river_count": project.rivers.len(),
            "road_count": project.roads.len(),
            "object_count": project.objects.len(),
            "materials": project.splat.as_ref().map(|s| s.materials.clone()).unwrap_or_default(),
            "albedo_layers": project.albedo.layers.len(),
            "mask_count": project.masks.len(),
            "masks": mask_names,
            "elapsed_ms": elapsed_ms,
        }),
    )?;
    Ok(ToolOutput { value, image: None })
}

fn obj_schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": true,
    })
}

/// Tool definitions with JSON schemas.
pub fn tool_definitions() -> Vec<Value> {
    let num = json!({"type": "number"});
    let int = json!({"type": "integer", "minimum": 0});
    let boolean = json!({"type": "boolean"});
    let string = json!({"type": "string"});
    vec![
        json!({
            "name": "terrane_list_presets",
            "description": "List built-in terrain presets, erosion presets and prompt-friendly scene presets.",
            "inputSchema": obj_schema(json!({}), &[]),
        }),
        json!({
            "name": "terrane_generate",
            "description": "Generate a heightfield from a generator or a preset, apply optional operations, and save a .terrane file.",
            "inputSchema": obj_schema(json!({
                "out": {"type": "string", "description": "Output .terrane path"},
                "preset": {"type": "string", "enum": ["alpine", "island", "canyon", "badlands", "dunes"], "description": "Run a full preset (generator, hydraulic and thermal erosion)"},
                "generator": {"type": "string", "enum": ["fbm", "ridged", "billow", "domain_warp", "island", "terraces", "gradient"]},
                "size": int, "width": int, "height": int,
                "seed": int,
                "name": string,
                "world_size_m": num, "height_scale_m": num, "sea_level_m": num,
                "frequency": num, "octaves": int, "lacunarity": num, "gain": num, "offset": num,
                "warp_strength": num, "warp_frequency": num, "warp_octaves": int,
                "mask": {"type": "string", "enum": ["radial", "noise"]},
                "edge": num, "falloff": num, "threshold": num, "softness": num, "warp": num,
                "steps": int, "sharpness": num, "wobble": num,
                "angle_deg": num, "start": num, "end": num, "curve": num,
                "operations": {"type": "array", "description": "Heightfield operations: add, multiply, blend, min, max, clamp, curve, levels, invert, autolevel", "items": {"type": "object"}},
            }), &["out"]),
        }),
        json!({
            "name": "terrane_erode",
            "description": "Run hydraulic erosion on a .terrane file. Stores erosion, deposition, flow and wetness maps.",
            "inputSchema": obj_schema(json!({
                "input": {"type": "string"}, "output": {"type": "string"},
                "preset": {"type": "string", "enum": ["alpine", "island", "canyon", "badlands", "dunes"]},
                "droplets": int, "inertia": num, "capacity": num, "erosion_rate": num,
                "deposition_rate": num, "evaporation": num, "gravity": num,
                "min_slope": num, "brush_radius": num, "seed": int, "max_steps": int, "wave_size": int,
                "mask": {"type": "string", "description": "Optional mask layer name or grayscale mask PNG path"},
                "protect": {"type": "boolean", "description": "Protect stored river and road corridors, flat pads and the painted protect mask from erosion (combined with mask)"},
                "protect_margin_m": num, "protect_feather_m": num,
            }), &["input", "output"]),
        }),
        json!({
            "name": "terrane_thermal",
            "description": "Run thermal erosion (talus relaxation) with an optional rock hardness map or procedural strata.",
            "inputSchema": obj_schema(json!({
                "input": {"type": "string"}, "output": {"type": "string"},
                "talus_angle_deg": num, "iterations": int, "rate": num,
                "hardness_png": {"type": "string", "description": "Grayscale PNG matching the heightfield size"},
                "strata_layers": int,
                "mask": {"type": "string", "description": "Optional mask layer name or grayscale mask PNG path"},
                "protect": {"type": "boolean", "description": "Protect stored river and road corridors, flat pads and the painted protect mask from relaxation (combined with mask)"},
                "protect_margin_m": num, "protect_feather_m": num,
            }), &["input", "output"]),
        }),
        json!({
            "name": "terrane_info",
            "description": "Read a .terrane file and report format version, size, range, metadata, masks, splat map, textures, albedo layers, rivers, roads and mesh objects.",
            "inputSchema": obj_schema(json!({"input": string}), &["input"]),
        }),
        json!({
            "name": "terrane_set_meta",
            "description": "Change heightfield metadata (name, world size, height scale, sea level, seed). Writes in place unless output is given.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string, "name": string,
                "world_size_m": num, "height_scale_m": num, "sea_level_m": num, "seed": int,
            }), &["input"]),
        }),
        json!({
            "name": "terrane_maps",
            "description": "Write 2D map PNGs (heightmap 16-bit, shaded, colour, normal, flow, erosion, deposition, wetness, sediment) for a .terrane file. The normal map is a tangent-space RGB normal map derived from the heightfield (OpenGL convention, +Y up; flat ground is 128,128,255). With bits=16 scalar maps (height, shaded, flow, erosion, deposition, wetness, sediment) are written as 16-bit grayscale PNGs.",
            "inputSchema": obj_schema(json!({
                "input": string, "out_dir": string,
                "maps": {"type": "array", "items": {"type": "string", "enum": ["height", "shaded", "colour", "normal", "flow", "erosion", "deposition", "wetness", "sediment"]}},
                "grey": boolean,
                "bits": {"type": "integer", "enum": [8, 16], "description": "PNG bit depth for scalar maps (default 8)"},
                "normal_strength": {"type": "number", "description": "Normal map strength (0 flat, 1 physical, up to 16; default 1)"},
            }), &["input", "out_dir"]),
        }),
        json!({
            "name": "terrane_export",
            "description": "Export a .terrane file as png16 map (height, shaded, flow, erosion, deposition, wetness or sediment), png8 map, raw16, raw32, OBJ or binary STL mesh, glTF (.gltf) or binary glTF (.glb) scene, or as uncompressed 16-bit half float / 32-bit float OpenEXR, 16-bit unsigned / 32-bit float TIFF, or GeoTIFF-style georeferenced TIFF. Raster formats support the height map and the maps that make sense (shaded, colour, normal, flow, erosion, deposition, wetness, sediment); tiff16/geotiff16 are unsigned 16-bit and support height, shaded, colour and normal. With bake_layers true on a height export, EXR/TIFF/GeoTIFF carry height, mask_<name> and splat_<material> channels; png16, png8, raw16 and raw32 cannot store extra layers and drop them (reported in dropped_layers). GeoTIFF writes ModelPixelScaleTag, ModelTiepointTag and a GeoKeyDirectory with a user-defined projected CRS in metres. OBJ and STL include stored mesh objects as one scene. glTF/GLB export the whole scene: terrain mesh with baked albedo, roughness and combined normal material, embedded splat weight maps, packed splat maps and placed objects.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "format": {"type": "string", "enum": ["png16", "png8", "raw16", "raw32", "obj", "stl", "gltf", "glb", "exr16", "exr32", "tiff16", "tiff32", "geotiff16", "geotiff32"]},
                "map": {"type": "string", "enum": ["height", "shaded", "colour", "normal", "flow", "erosion", "deposition", "wetness", "sediment"]},
                "normal_strength": {"type": "number", "description": "Normal map strength for map normal (0 flat, 1 physical, up to 16; default 1)"},
                "origin_x": num, "origin_y": num, "pixel_size": num,
                "stride": int, "max_vertices": int, "grey": boolean,
                "bake_layers": boolean,
            }), &["input", "output", "format"]),
        }),
        json!({
            "name": "terrane_render",
            "description": "Render a .terrane file offscreen with wgpu (colour, shaded or wireframe) and save a PNG, including stored mesh objects. Works headless on llvmpipe.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "width": int, "height": int,
                "mode": {"type": "string", "enum": ["colour", "shaded", "wireframe"]},
                "azimuth": num, "elevation": num, "zoom": num,
                "target_x": num, "target_z": num, "target_height": num,
                "fov": num, "sun_azimuth": num, "sun_altitude": num,
                "exaggeration": num, "no_water": boolean, "wire_stride": int,
                "exposure": num, "haze": num,
                "backend": {"type": "string", "enum": ["auto", "vulkan", "gl"]},
            }), &["input", "output"]),
        }),
        json!({
            "name": "terrane_tile_build",
            "description": "Build a seamless tile set from a generator pipeline: writes tile .terrane v5 files (heightfield only, no erosion) and tiles.json. Tiles are evaluated at global world coordinates so borders have no cracks; total world size is capped at 8192x8192 and peak memory is one tile.",
            "inputSchema": obj_schema(json!({
                "out_dir": {"type": "string", "description": "Output folder for tiles and tiles.json"},
                "cols": int, "rows": int,
                "tile_size": int, "tile_width": int, "tile_height": int,
                "prefix": string,
                "generator": {"type": "string", "enum": ["fbm", "ridged", "billow", "domain_warp", "island", "terraces", "gradient"]},
                "seed": int, "name": string,
                "world_size_m": num, "height_scale_m": num, "sea_level_m": num,
                "frequency": num, "octaves": int, "lacunarity": num, "gain": num, "offset": num,
                "warp_strength": num, "warp_frequency": num,
                "mask": {"type": "string", "enum": ["radial", "noise"]},
                "edge": num, "falloff": num, "threshold": num, "softness": num, "warp": num,
                "steps": int, "sharpness": num, "wobble": num,
                "angle_deg": num, "start": num, "end": num, "curve": num,
                "operations": {"type": "array", "items": {"type": "object"}, "description": "Heightfield operations: add, multiply, blend, min, max, clamp, curve, levels, invert, autolevel"},
            }), &["out_dir"]),
        }),
        json!({
            "name": "terrane_tile_split",
            "description": "Split a .terrane v5 project into a tile set folder with tiles.json. Width and height must divide evenly by cols and rows; each tile must be at least 16x16 samples. Tile values and erosion maps are copied exactly; graph, masks, splat, textures, albedo, rivers, roads and objects are not split.",
            "inputSchema": obj_schema(json!({
                "input": string,
                "out_dir": {"type": "string"},
                "cols": int, "rows": int, "prefix": string,
            }), &["input", "out_dir"]),
        }),
        json!({
            "name": "terrane_tile_combine",
            "description": "Combine a tile set folder (tiles.json and tile files) into one .terrane v5 project with the heights and erosion maps stitched in row-major order.",
            "inputSchema": obj_schema(json!({
                "input_dir": string, "output": string,
            }), &["input_dir", "output"]),
        }),
        json!({
            "name": "terrane_tile_render",
            "description": "Render every tile in a tile set folder to PNG with wgpu offscreen rendering. Resumable: existing PNGs are skipped unless force is true. jobs > 1 uses OS threads, one wgpu instance per worker. Optionally writes a stitched mosaic PNG. Writes render-manifest.json after each tile.",
            "inputSchema": obj_schema(json!({
                "input_dir": string, "out_dir": string,
                "width": int, "height": int,
                "mode": {"type": "string", "enum": ["colour", "shaded", "wireframe"]},
                "azimuth": num, "elevation": num, "zoom": num,
                "target_x": num, "target_z": num, "target_height": num,
                "fov": num, "sun_azimuth": num, "sun_altitude": num,
                "exaggeration": num, "no_water": boolean, "wire_stride": int,
                "exposure": num, "haze": num,
                "backend": {"type": "string", "enum": ["auto", "vulkan", "gl"]},
                "jobs": int, "force": boolean, "mosaic": string,
            }), &["input_dir", "out_dir"]),
        }),
        json!({
            "name": "terrane_graph_validate",
            "description": "Validate a node graph (generator, scalar, mask, operation, erosion, thermal and output nodes with typed ports). Give 'graph' as an object, 'graph_path' as a JSON file, or 'input' as a .terrane project with an embedded graph.",
            "inputSchema": obj_schema(json!({
                "graph": {"type": "object", "description": "Node graph JSON: format 'terrane-graph', version 1, nodes and connections"},
                "graph_path": {"type": "string", "description": "Path to a graph JSON file"},
                "input": {"type": "string", "description": "Path to a .terrane project with an embedded graph"},
            }), &[]),
        }),
        json!({
            "name": "terrane_graph_run",
            "description": "Evaluate a node graph deterministically through terrane-core and save a .terrane v3 project with the graph embedded as JSON. Give 'graph', 'graph_path' or 'input' (project with embedded graph).",
            "inputSchema": obj_schema(json!({
                "graph": {"type": "object"},
                "graph_path": string,
                "input": string,
                "out": {"type": "string", "description": "Output .terrane project path"},
                "size": int, "width": int, "height": int,
                "name": string,
                "world_size_m": num, "height_scale_m": num, "sea_level_m": num, "seed": int,
            }), &["out"]),
        }),
        json!({
            "name": "terrane_brush",
            "description": "Apply one brush dab (raise, lower, smooth, flatten or erode) to a heightfield and save the result. Erode runs a deterministic local erosion simulation and writes the erosion and deposition maps. Keeps an embedded node graph when the input is a project.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "tool": {"type": "string", "enum": ["raise", "lower", "smooth", "flatten", "erode"]},
                "x": num, "y": num, "radius": num, "strength": num, "target": num,
            }), &["input", "output"]),
        }),
        json!({
            "name": "terrane_mask_generate",
            "description": "Generate a named mask layer from slope, height, curvature, flow, wetness, noise, a stored painted mask, or a protect mask for the project's carved rivers and roads, and save it in the .terrane project. Writes in place unless 'out' is given.",
            "inputSchema": obj_schema(json!({
                "in": {"type": "string", "description": "Input .terrane project"},
                "out": {"type": "string", "description": "Output .terrane project (default: in)"},
                "name": {"type": "string", "description": "Mask layer name"},
                "type": {"type": "string", "enum": ["slope", "height", "curvature", "flow", "wetness", "noise", "painted", "protect"]},
                "margin_m": {"type": "number", "description": "Extra corridor width in metres for type protect (default 0)"},
                "feather_m": {"type": "number", "description": "Fade distance outside the corridor in metres for type protect (default 12)"},
                "min_deg": num, "max_deg": num, "low": num, "high": num, "strength": num, "radius": int,
                "seed": int, "frequency": num, "octaves": int, "lacunarity": num, "gain": num, "offset": num,
                "painted": {"type": "string", "description": "Stored mask name to copy when type is painted"},
            }), &["in", "name", "type"]),
        }),
        json!({
            "name": "terrane_mask_op",
            "description": "Apply a mask operation (combine, invert, blur, erode, dilate, levels) to stored masks and save the result as a named mask in the .terrane v3 project.",
            "inputSchema": obj_schema(json!({
                "in": string, "out": string,
                "name": {"type": "string", "description": "Output mask name"},
                "op": {"type": "string", "enum": ["combine", "invert", "blur", "erode", "dilate", "levels"]},
                "a": {"type": "string", "description": "First input mask name"},
                "b": {"type": "string", "description": "Second input mask name (required for combine)"},
                "mode": {"type": "string", "enum": ["add", "multiply", "min", "max", "subtract", "screen"]},
                "amount": num, "radius": int,
                "in_low": num, "in_high": num, "gamma": num, "out_low": num, "out_high": num,
            }), &["in", "name", "op", "a"]),
        }),
        json!({
            "name": "terrane_mask_paint",
            "description": "Paint a soft round dab into a stored mask layer (creates the mask if missing) and save the .terrane v5 project.",
            "inputSchema": obj_schema(json!({
                "in": string, "out": string,
                "name": {"type": "string", "description": "Mask layer name"},
                "x": num, "y": num, "radius": num, "strength": num,
                "value": {"type": "number", "description": "Target value 0..1 (default 1)"},
            }), &["in", "name"]),
        }),
        json!({
            "name": "terrane_splat_assign",
            "description": "Assign a material weight plane in the project splat map from a stored mask (or a constant), normalize weights and save the .terrane v5 project.",
            "inputSchema": obj_schema(json!({
                "in": string, "out": string,
                "material": {"type": "string"},
                "mask": {"type": "string", "description": "Stored mask name (omit for a constant weight)"},
                "weight": num, "replace": boolean,
            }), &["in", "material"]),
        }),
        json!({
            "name": "terrane_splat_paint",
            "description": "Paint a soft splat dab for a material into the project splat map, normalize weights and save the .terrane v5 project.",
            "inputSchema": obj_schema(json!({
                "in": string, "out": string,
                "material": {"type": "string"},
                "x": num, "y": num, "radius": num, "strength": num,
            }), &["in", "material"]),
        }),
        json!({
            "name": "terrane_splat_export",
            "description": "Export the project splat map as one 8-bit grayscale PNG per material plus a combined RGB preview PNG.",
            "inputSchema": obj_schema(json!({
                "in": string,
                "out_dir": {"type": "string"},
                "prefix": {"type": "string", "description": "File prefix (default: splat)"},
            }), &["in", "out_dir"]),
        }),
        json!({
            "name": "terrane_texture_import",
            "description": "Import a PNG texture (albedo, roughness or normal) into a .terrane v5 project.",
            "inputSchema": obj_schema(json!({
                "project": string, "png": string,
                "name": {"type": "string", "description": "Unique texture name (no ':')"},
                "kind": {"type": "string", "enum": ["albedo", "roughness", "normal"]},
                "out": string, "replace": boolean,
            }), &["project", "png", "name", "kind"]),
        }),
        json!({
            "name": "terrane_texture_list",
            "description": "List the PNG textures stored in a .terrane project.",
            "inputSchema": obj_schema(json!({ "project": string }), &["project"]),
        }),
        json!({
            "name": "terrane_albedo_layer",
            "description": "Add, replace or remove a layer in the albedo stack (colour, slope, height, noise, splat_mask or texture) with opacity, blend mode and optional mask or splat mask. Saves the .terrane v5 project.",
            "inputSchema": obj_schema(json!({
                "project": string, "out": string, "name": string,
                "kind": {"type": "string", "enum": ["colour", "slope", "height", "noise", "splat_mask", "texture"]},
                "remove": boolean,
                "color": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
                "color_a": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
                "color_b": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
                "min_deg": num, "max_deg": num, "low": num, "high": num,
                "material": string,
                "texture": string, "tiling": num, "scale": num, "rotation_deg": num, "triplanar": boolean,
                "frequency": num, "octaves": int, "lacunarity": num, "gain": num, "seed": int,
                "opacity": num,
                "blend": {"type": "string", "enum": ["normal", "multiply", "add", "screen", "overlay"]},
                "mask": string, "splat_mask": string, "enabled": boolean,
            }), &["project", "name"]),
        }),
        json!({
            "name": "terrane_albedo_list",
            "description": "List the albedo layer stack, roughness/normal settings and stored textures of a .terrane project.",
            "inputSchema": obj_schema(json!({ "project": string }), &["project"]),
        }),
        json!({
            "name": "terrane_albedo_roughness",
            "description": "Set the roughness channel (base value, optional roughness texture, strength) of a .terrane v5 project.",
            "inputSchema": obj_schema(json!({
                "project": string, "out": string,
                "base": num, "texture": string, "tiling": num, "scale": num, "rotation_deg": num, "triplanar": boolean,
                "strength": num, "clear_texture": boolean,
            }), &["project"]),
        }),
        json!({
            "name": "terrane_albedo_normal",
            "description": "Set the normal map channel (optional normal texture, strength) of a .terrane v5 project.",
            "inputSchema": obj_schema(json!({
                "project": string, "out": string,
                "texture": string, "tiling": num, "scale": num, "rotation_deg": num, "triplanar": boolean,
                "strength": num, "clear_texture": boolean,
            }), &["project"]),
        }),
        json!({
            "name": "terrane_albedo_clear",
            "description": "Clear the albedo layer stack; with all=true also reset roughness and normal settings. Saves the .terrane v5 project.",
            "inputSchema": obj_schema(json!({ "project": string, "out": string, "all": boolean }), &["project"]),
        }),
        json!({
            "name": "terrane_bake",
            "description": "Deterministically bake the albedo layer stack and material channels at grid resolution. Writes the colour map PNG to 'out' and optional roughness/normal PNGs.",
            "inputSchema": obj_schema(json!({
                "project": string,
                "out": {"type": "string", "description": "Albedo PNG output path"},
                "roughness": {"type": "string", "description": "Optional roughness PNG output path"},
                "normal": {"type": "string", "description": "Optional normal map output path"},
            }), &["project", "out"]),
        }),
        json!({
            "name": "terrane_river_carve",
            "description": "Carve a river channel into the project heightfield, store or replace the river spec in the .terrane v5 project and optionally save a carved-river mask layer. Rivers only cut: a flat-bottomed bed starts at the terrain height at the first point, drops downstream by bed_slope per metre, gets flow-aligned bed ripples and smooth bank falloff. Deterministic and repeatable. Writes in place unless output is given.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "name": {"type": "string", "description": "Unique river name (replaces an existing river with the same name)"},
                "points": {"oneOf": [
                    {"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "description": "Polyline points in normalized tile coordinates 0..=1 (x east, y south)"},
                    {"type": "string", "description": "Polyline as 'x,y;x,y' in normalized 0..=1 coordinates"}
                ]},
                "width": {"type": "number", "description": "Channel width in metres at the bank top"},
                "depth": {"type": "number", "description": "Carve depth in metres below the bed start line"},
                "bed_slope": {"type": "number", "description": "Downstream bed grade in metres per metre (default 0.01)"},
                "meander": {"type": "number", "description": "Meander lateral amplitude in metres (default 0, off)"},
                "meander_frequency": {"type": "number", "description": "Meander cycles per 1000 m (default 2)"},
                "meander_seed": int,
                "bank_falloff": {"type": "number", "description": "Bank blend width outside the channel in metres (default 25)"},
                "flow_detail": {"type": "number", "description": "Flow-aligned bed ripple strength 0..=1 (default 0.5)"},
                "mask": {"type": "string", "description": "Optional mask layer name to store the carved corridor mask (creates or replaces it)"},
                "enabled": {"type": "boolean", "description": "Store the river disabled without carving when false (default true)"},
                "path_file": {"type": "string", "description": "Import the river path from a file instead of points: JSON [[x,y],...], GeoJSON LineString or CSV x,y lines in normalized 0..=1 coordinates"},
                "width_profile": {"type": "array", "items": {"type": "number"}, "description": "Optional per-point channel width in metres along the path (one value per point)"},
                "depth_profile": {"type": "array", "items": {"type": "number"}, "description": "Optional per-point carve depth in metres along the path (one value per point)"},
                "protect_margin_m": num, "protect_feather_m": num,
                "no_protect": {"type": "boolean", "description": "Disable protection of pads, painted protect mask and existing roads while carving (default false)"},
            }), &["input", "name", "width", "depth"]),
        }),
        json!({
            "name": "terrane_river_list",
            "description": "List river specs stored in a .terrane v5 project and the names of mask layers in the project.",
            "inputSchema": obj_schema(json!({ "input": string }), &["input"]),
        }),
        json!({
            "name": "terrane_river_remove",
            "description": "Remove a stored river spec by name from a .terrane v5 project. The heightfield is not changed. Writes in place unless output is given.",
            "inputSchema": obj_schema(json!({ "input": string, "output": string, "name": string }), &["input", "name"]),
        }),
        json!({
            "name": "terrane_road_carve",
            "description": "Carve a road along a polyline into the project heightfield, store or replace the road spec in the .terrane v5 project and optionally save a road mask layer. Follows a smoothed centreline profile, lays a crowned road surface across width, blends shoulders and applies cut and/or fill side slopes limited by max_cut_slope and max_fill_slope. Deterministic and repeatable. Writes in place unless output is given.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "name": {"type": "string", "description": "Unique road name (replaces an existing road with the same name)"},
                "points": {"oneOf": [
                    {"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "description": "Polyline points in normalized tile coordinates 0..=1 (x east, y south)"},
                    {"type": "string", "description": "Polyline as 'x,y;x,y' in normalized 0..=1 coordinates"}
                ]},
                "width": {"type": "number", "description": "Road surface width in metres"},
                "shoulder": {"type": "number", "description": "Shoulder blend width in metres (default 6)"},
                "mode": {"type": "string", "enum": ["cut", "fill", "both"], "description": "Cut and fill mode (default both)"},
                "max_cut_slope": {"type": "number", "description": "Maximum cut slope in metres of rise per metre of run (default 1)"},
                "max_fill_slope": {"type": "number", "description": "Maximum fill slope in metres of rise per metre of run (default 1)"},
                "crown": {"type": "number", "description": "Road crown height at the centre in metres (default 0.08)"},
                "smoothing": {"type": "number", "description": "Centreline profile smoothing distance in metres (default 30, 0 disables)"},
                "mask": {"type": "string", "description": "Optional mask layer name to store the road corridor mask (creates or replaces it)"},
                "enabled": {"type": "boolean", "description": "Store the road disabled without carving when false (default true)"},
                "protect_margin_m": num, "protect_feather_m": num,
                "no_protect": {"type": "boolean", "description": "Disable protection of pads, painted protect mask and existing rivers while carving (default false)"},
            }), &["input", "name", "points", "width"]),
        }),
        json!({
            "name": "terrane_road_list",
            "description": "List road specs stored in a .terrane v5 project and the names of mask layers in the project.",
            "inputSchema": obj_schema(json!({ "input": string }), &["input"]),
        }),
        json!({
            "name": "terrane_road_remove",
            "description": "Remove a stored road spec by name from a .terrane v5 project. The heightfield is not changed. Writes in place unless output is given.",
            "inputSchema": obj_schema(json!({ "input": string, "output": string, "name": string }), &["input", "name"]),
        }),
        json!({
            "name": "terrane_object_add",
            "description": "Place a mesh object on the terrain and store it in the .terrane project. Kinds: box, cylinder, cone, obj (imported Wavefront OBJ), stl (imported binary or ASCII STL) or gltf/glb (imported glTF 2.0 or binary GLB), embedded in the project. Position is normalized 0..=1 tile coordinates; the base snaps to the terrain surface at that position by default. Objects are rendered by terrane_render and included in OBJ/STL exports. Writes in place unless output is given.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "name": {"type": "string", "description": "Unique object name (must not contain ':')"},
                "kind": {"type": "string", "enum": ["box", "cylinder", "cone", "obj", "stl", "gltf", "glb"]},
                "position": {"oneOf": [
                    {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "Normalized 0..=1 tile coordinates [x, y] (x east, y south)"},
                    {"type": "string", "description": "'x,y' normalized coordinates"}
                ]},
                "width": {"type": "number", "description": "Box width along local X in metres (default 10)"},
                "depth": {"type": "number", "description": "Box depth along local Z in metres (default 10)"},
                "height": {"type": "number", "description": "Box/cylinder/cone height along Y in metres (default 10 for box, 12 for cylinder/cone)"},
                "radius": {"type": "number", "description": "Cylinder/cone radius in metres (default 5)"},
                "segments": {"type": "integer", "minimum": 3, "maximum": 256, "description": "Cylinder/cone radial segments (default 16)"},
                "obj_path": {"type": "string", "description": "Wavefront OBJ file path for kind 'obj'"},
                "stl_path": {"type": "string", "description": "Binary or ASCII STL file path for kind 'stl'"},
                "gltf_path": {"type": "string", "description": ".gltf or .glb file path for kind 'gltf'/'glb'"},
                "rotation": {"type": "number", "description": "Yaw rotation around Y in degrees (default 0)"},
                "rotation_x_deg": {"type": "number", "description": "Pitch rotation around X in degrees (default 0)"},
                "rotation_z_deg": {"type": "number", "description": "Roll rotation around Z in degrees (default 0)"},
                "scale": {"type": "number", "description": "Uniform scale multiplier (default 1)"},
                "scale_x": {"type": "number", "description": "Extra local X scale multiplier (default 1)"},
                "scale_y": {"type": "number", "description": "Extra local Y scale multiplier (default 1)"},
                "scale_z": {"type": "number", "description": "Extra local Z scale multiplier (default 1)"},
                "offset": {"type": "number", "description": "Extra vertical offset in metres after snapping (default 0)"},
                "snap_to_terrain": {"type": "boolean", "description": "Snap the base to terrain height at position (default true)"},
            }), &["input", "name", "kind", "position"]),
        }),
        json!({
            "name": "terrane_object_list",
            "description": "List mesh objects stored in a .terrane v5 project with kind, placement, vertex and triangle counts.",
            "inputSchema": obj_schema(json!({ "input": string }), &["input"]),
        }),
        json!({
            "name": "terrane_object_move",
            "description": "Update placement of a stored mesh object in a .terrane v5 project. Only the given fields (position, rotation, scale, offset, snap_to_terrain) change. Writes in place unless output is given.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "name": {"type": "string", "description": "Name of the stored object to update"},
                "position": {"oneOf": [
                    {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "Normalized 0..=1 tile coordinates [x, y]"},
                    {"type": "string", "description": "'x,y' normalized coordinates"}
                ]},
                "rotation": {"type": "number", "description": "Yaw rotation around Y in degrees"},
                "rotation_x": {"type": "number", "description": "Pitch rotation around X in degrees"},
                "rotation_z": {"type": "number", "description": "Roll rotation around Z in degrees"},
                "scale": {"type": "number", "description": "Uniform scale multiplier (positive)"},
                "scale_x": {"type": "number", "description": "Extra local X scale multiplier (positive)"},
                "scale_y": {"type": "number", "description": "Extra local Y scale multiplier (positive)"},
                "scale_z": {"type": "number", "description": "Extra local Z scale multiplier (positive)"},
                "offset": {"type": "number", "description": "Extra vertical offset in metres"},
                "snap_to_terrain": {"type": "boolean", "description": "Snap the base to terrain height at position"},
            }), &["input", "name"]),
        }),
        json!({
            "name": "terrane_object_remove",
            "description": "Remove a stored mesh object by name from a .terrane v5 project. Writes in place unless output is given.",
            "inputSchema": obj_schema(json!({ "input": string, "output": string, "name": string }), &["input", "name"]),
        }),
        json!({
            "name": "terrane_object_duplicate",
            "description": "Duplicate a stored mesh object, keeping its kind and full transform (position, rotations, scale, offset, snap). The copy gets new_name, or NAME_copy with a numeric suffix when new_name is omitted. Writes in place unless output is given.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "name": {"type": "string", "description": "Name of the stored object to copy"},
                "new_name": {"type": "string", "description": "Name for the copy (optional; default NAME_copy)"},
            }), &["input", "name"]),
        }),
        json!({
            "name": "terrane_object_csg",
            "description": "Apply constructive solid geometry to mesh objects. op is union, subtract or intersect. With b set to another object name, the result is a new embedded obj mesh object named name (default A_op_B) and both inputs stay in the project. With b set to 'terrain', the heightfield is edited in place: union raises covered cells to the mesh top, subtract cuts them to the mesh bottom, and intersect clamps cells inside the footprint between bottom and top and flattens cells outside it to zero. Writes in place unless output is given.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "op": {"type": "string", "enum": ["union", "subtract", "intersect"]},
                "a": {"type": "string", "description": "First mesh object name"},
                "b": {"type": "string", "description": "Second mesh object name, or 'terrain'"},
                "name": {"type": "string", "description": "Name for the mesh-to-mesh result object (default A_op_B)"},
            }), &["input", "op", "a", "b"]),
        }),
        json!({
            "name": "terrane_prompt_propose",
            "description": "Turn a terrain text description into a preview prompt plan: preset, node graph, rivers, roads, objects, splat materials and albedo layers, plus a disclosure saying whether offline keyword rules or an explicitly enabled local model was used. Preview only: writes no files and applies nothing. Offline by default and never touches the network unless model_endpoint is explicitly given. Only loopback http:// endpoints (localhost, 127.0.0.1, ::1) are accepted; no API keys or environment variables are read.",
            "inputSchema": obj_schema(json!({
                "text": {"type": "string", "description": "Terrain description, for example 'snowy mountain ridge with a river valley'"},
                "seed": {"type": "integer", "minimum": 0, "description": "Seed for procedural choices (default 7)"},
                "offline": {"type": "boolean", "description": "Force offline keyword rules even when model_endpoint is given (default false)"},
                "model_endpoint": {"type": "string", "description": "Optional loopback OpenAI-compatible chat completions URL, for example http://127.0.0.1:8080/v1/chat/completions. Supplying it explicitly enables the local model."},
                "model": {"type": "string", "description": "Model name sent to the local server (default 'local-model')"},
            }), &["text"]),
        }),
        json!({
            "name": "terrane_prompt_apply",
            "description": "Turn a terrain text description into a prompt plan and apply it deterministically: evaluate the proposed graph, carve rivers and roads, build the splat map and albedo layers, place mesh objects and save a .terrane v5 project with the graph embedded. The result discloses whether offline keyword rules or an explicitly enabled local model was used. Offline by default; the model is used only when model_endpoint is explicitly supplied and loopback-only.",
            "inputSchema": obj_schema(json!({
                "text": {"type": "string", "description": "Terrain description"},
                "out": {"type": "string", "description": "Output .terrane v5 project path"},
                "seed": {"type": "integer", "minimum": 0, "description": "Seed for procedural choices (default 7)"},
                "offline": {"type": "boolean", "description": "Force offline keyword rules even when model_endpoint is given (default false)"},
                "model_endpoint": {"type": "string", "description": "Optional loopback OpenAI-compatible chat completions URL; supplying it explicitly enables the local model"},
                "model": {"type": "string", "description": "Model name sent to the local server (default 'local-model')"},
                "size": {"type": "integer", "minimum": 16, "maximum": 8192, "description": "Square grid size (default 512)"},
                "width": {"type": "integer", "minimum": 16, "maximum": 8192, "description": "Grid width (overrides size)"},
                "height": {"type": "integer", "minimum": 16, "maximum": 8192, "description": "Grid height (overrides size)"},
            }), &["text", "out"]),
        }),
        json!({
            "name": "terrane_process",
            "description": "Run an extended deterministic erosion or surface process on a .terrane v5 project: fluvial (stream-power), coastal (waves), wind (aeolian), glacial, snow accumulation or debris flow. Writes process fields into the existing erosion, deposition, flow and wetness maps. Optional mask is a stored mask layer name or a grayscale PNG path.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "operator": {"type": "string", "enum": ["fluvial", "coastal", "wind", "glacial", "snow", "debris"], "description": "Process operator"},
                "mask": {"type": "string", "description": "Optional mask layer name or grayscale mask PNG path"},
                "protect": {"type": "boolean", "description": "Protect stored river and road corridors from this process (combined with mask)"},
                "protect_margin_m": num, "protect_feather_m": num,
                "seed": {"type": "integer", "minimum": 0, "description": "Seed (default: project metadata seed)"},
                "iterations": {"type": "integer", "minimum": 1, "description": "Iterations"},
                "precipitation": {"type": "number", "description": "Fluvial rainfall supply multiplier"},
                "erodibility": {"type": "number", "description": "Fluvial stream-power erodibility K"},
                "m": {"type": "number", "description": "Fluvial drainage-area exponent m"},
                "n": {"type": "number", "description": "Fluvial slope exponent n"},
                "dt": {"type": "number", "description": "Fluvial time step"},
                "deposition_rate": {"type": "number", "description": "Fluvial or debris deposition fraction"},
                "max_incision": {"type": "number", "description": "Fluvial maximum incision per cell per step"},
                "sea_level": {"type": "number", "description": "Coastal sea level in normalized grid height (0 to 1)"},
                "wave_azimuth_deg": {"type": "number", "description": "Coastal direction waves travel toward in degrees"},
                "wave_height_m": {"type": "number", "description": "Coastal deep-water wave height in metres"},
                "wave_power": {"type": "number", "description": "Coastal wave power multiplier"},
                "max_erosion": {"type": "number", "description": "Coastal, wind or glacial maximum erosion per cell per step"},
                "wind_azimuth_deg": {"type": "number", "description": "Wind or snow direction the wind blows toward in degrees"},
                "strength": {"type": "number", "description": "Wind entrainment strength"},
                "saltation_length": {"type": "number", "description": "Wind saltation jump length in cells"},
                "snowline": {"type": "number", "description": "Glacial or snow equilibrium line in normalized grid height (0 to 1)"},
                "accumulation_rate": {"type": "number", "description": "Glacial accumulation multiplier above the snowline"},
                "abrasion_rate": {"type": "number", "description": "Glacial abrasion coefficient"},
                "plucking_rate": {"type": "number", "description": "Glacial plucking coefficient"},
                "snowfall": {"type": "number", "description": "Snow added above the snowline per step"},
                "wind_strength": {"type": "number", "description": "Snow fraction redistributed by wind per step"},
                "avalanche_angle_deg": {"type": "number", "description": "Snow avalanche release angle in degrees"},
                "initiation_angle_deg": {"type": "number", "description": "Debris flow slope angle in degrees that starts entrainment"},
                "deposition_angle_deg": {"type": "number", "description": "Debris flow slope angle in degrees below which material stops"},
                "yield_strength": {"type": "number", "description": "Debris yield strength in 0..1"},
                "flow_rate": {"type": "number", "description": "Debris fraction of material moved per step"},
                "entrainment": {"type": "number", "description": "Debris entrainment strength"},
                "max_entrainment": {"type": "number", "description": "Debris maximum entrainment per cell per step"},
            }), &["input", "output", "operator"]),
        }),
        json!({
            "name": "terrane_plugin_list",
            "description": "List and validate sandboxed WebAssembly plugin nodes (.wasm or .wat) in a folder. Each entry reports validity, ABI version, size and any error.",
            "inputSchema": obj_schema(json!({
                "dir": {"type": "string", "description": "Folder to scan (default 'examples/plugins')"},
            }), &[]),
        }),
        json!({
            "name": "terrane_plugin_validate",
            "description": "Validate one sandboxed WebAssembly plugin file against Terrane plugin ABI v1. Returns plugin info or a clear error when the module is malformed, has imports, or does not export the required functions.",
            "inputSchema": obj_schema(json!({
                "plugin": {"type": "string", "description": "Plugin .wasm or .wat file path"},
            }), &["plugin"]),
        }),
        json!({
            "name": "terrane_plugin_run",
            "description": "Run a sandboxed WebAssembly plugin node on a .terrane v5 heightfield. The plugin runs with no imports, no network, a 64 MiB memory limit and a deterministic fuel limit; a trap, error status or non-finite output leaves the heightfield unchanged.",
            "inputSchema": obj_schema(json!({
                "plugin": {"type": "string", "description": "Plugin .wasm or .wat file path"},
                "input": string, "output": string,
                "seed": {"type": "integer", "minimum": 0, "description": "Seed passed to the plugin (default: project metadata seed)"},
                "strength": {"type": "number", "description": "Primary strength parameter (default 1.0)"},
                "frequency": {"type": "number", "description": "Spatial frequency parameter (default 0.05)"},
                "aux_a": {"type": "number", "description": "Free auxiliary parameter A (default 0.0)"},
                "aux_b": {"type": "number", "description": "Free auxiliary parameter B (default 0.0)"},
            }), &["plugin", "input", "output"]),
        }),
        json!({
            "name": "terrane_migrate",
            "description": "Migrate a .terrane v1-v7 file to the stable project schema v2 (envelope version 7). One-way: older files are read with strict validation and rewritten; unknown additive v2 header fields are preserved. Replaces the input in place unless output is given.",
            "inputSchema": obj_schema(json!({
                "input": string,
                "output": string,
            }), &["input"]),
        }),
        json!({
            "name": "terrane_material_list",
            "description": "List material layers of a .terrane project: colour, roughness, colour/roughness/normal texture names, mute flag, automatic slope/height/curvature weight rules, tiling and weight-plane statistics.",
            "inputSchema": obj_schema(json!({ "in": string }), &["in"]),
        }),
        json!({
            "name": "terrane_material_add",
            "description": "Add a material layer and its weight plane to a .terrane project. Creates the splat map when missing. Writes in place unless out is given.",
            "inputSchema": obj_schema(json!({ "in": string, "out": string, "name": {"type": "string", "description": "Unique material name (no ':')"} }), &["in", "name"]),
        }),
        json!({
            "name": "terrane_material_remove",
            "description": "Remove a material layer and its weight plane from a .terrane project. At least one material must remain. Writes in place unless out is given.",
            "inputSchema": obj_schema(json!({ "in": string, "out": string, "name": string }), &["in", "name"]),
        }),
        json!({
            "name": "terrane_material_move",
            "description": "Move a material layer (and its weight plane) to a new 0-based index in the .terrane project. Writes in place unless out is given.",
            "inputSchema": obj_schema(json!({ "in": string, "out": string, "name": string, "to": int }), &["in", "name", "to"]),
        }),
        json!({
            "name": "terrane_material_mute",
            "description": "Mute or unmute a material layer. Muted layers get zero automatic weight and are skipped when baking. Writes in place unless out is given.",
            "inputSchema": obj_schema(json!({ "in": string, "out": string, "name": string, "muted": boolean }), &["in", "name", "muted"]),
        }),
        json!({
            "name": "terrane_material_texture",
            "description": "Attach or clear a stored texture on a material layer (kind albedo, roughness or normal). The texture must already be imported with terrane_texture_import and have the matching kind. Writes in place unless out is given.",
            "inputSchema": obj_schema(json!({ "in": string, "out": string, "name": string, "kind": {"type": "string", "enum": ["albedo", "roughness", "normal"]}, "texture": {"type": ["string", "null"]} }), &["in", "name", "kind"]),
        }),
        json!({
            "name": "terrane_material_auto",
            "description": "Generate splat weights automatically from every layer's slope, height and curvature rules and store them in the project. Muted layers get weight 0. Writes in place unless out is given.",
            "inputSchema": obj_schema(json!({ "in": string, "out": string }), &["in"]),
        }),
        json!({
            "name": "terrane_material_paint",
            "description": "Paint a soft dab into one material weight plane with the splat brush (normalized across all materials). Writes in place unless out is given.",
            "inputSchema": obj_schema(json!({ "in": string, "out": string, "material": {"type": "string"}, "x": num, "y": num, "radius": num, "strength": num }), &["in", "material"]),
        }),
        json!({
            "name": "terrane_material_export",
            "description": "Export material maps: one 8-bit weight PNG per layer, combined RGB preview, packed RGBA splat maps (four layers per image), baked material albedo, roughness and combined tangent-space normal map.",
            "inputSchema": obj_schema(json!({ "in": string, "out_dir": string, "prefix": {"type": "string", "description": "File prefix (default: material)"} }), &["in", "out_dir"]),
        }),
        json!({
            "name": "terrane_pad_add",
            "description": "Flatten a circular flat pad into the terrain and store it. Pads are protected from erosion and later carving. Writes in place unless out is given.",
            "inputSchema": obj_schema(json!({ "in": string, "out": string, "name": string, "x": num, "y": num, "radius_m": num, "falloff_m": num, "height_m": {"type": ["number", "null"]} }), &["in", "name", "radius_m"]),
        }),
        json!({
            "name": "terrane_pad_list",
            "description": "List flat pads stored in a .terrane project.",
            "inputSchema": obj_schema(json!({ "in": string }), &["in"]),
        }),
        json!({
            "name": "terrane_pad_remove",
            "description": "Remove a stored flat pad by name. The heightfield is not restored. Writes in place unless out is given.",
            "inputSchema": obj_schema(json!({ "in": string, "out": string, "name": string }), &["in", "name"]),
        }),
    ]
}

/// Call a tool by name with a JSON arguments object.
pub fn call_tool(name: &str, args: &Value) -> Result<ToolOutput, RpcError> {
    if !args.is_object() && !args.is_null() {
        return Err(RpcError::new(-32602, "tool arguments must be an object"));
    }
    let args = if args.is_null() {
        json!({})
    } else {
        args.clone()
    };
    let map_err = |e: String| RpcError::new(-32000, e);
    match name {
        "terrane_list_presets" => tool_list_presets().map_err(map_err),
        "terrane_generate" => tool_generate(&args).map_err(map_err),
        "terrane_erode" => tool_erode(&args).map_err(map_err),
        "terrane_thermal" => tool_thermal(&args).map_err(map_err),
        "terrane_process" => tool_process(&args).map_err(map_err),
        "terrane_plugin_list" => tool_plugin_list(&args).map_err(map_err),
        "terrane_plugin_validate" => tool_plugin_validate(&args).map_err(map_err),
        "terrane_plugin_run" => tool_plugin_run(&args).map_err(map_err),
        "terrane_migrate" => tool_migrate(&args).map_err(map_err),
        "terrane_info" => tool_info(&args).map_err(map_err),
        "terrane_set_meta" => tool_set_meta(&args).map_err(map_err),
        "terrane_maps" => tool_maps(&args).map_err(map_err),
        "terrane_export" => tool_export(&args).map_err(map_err),
        "terrane_render" => tool_render(&args).map_err(map_err),
        "terrane_graph_validate" => tool_graph_validate(&args).map_err(map_err),
        "terrane_graph_run" => tool_graph_run(&args).map_err(map_err),
        "terrane_brush" => tool_brush(&args).map_err(map_err),
        "terrane_mask_generate" => tool_mask_generate(&args).map_err(map_err),
        "terrane_mask_op" => tool_mask_op(&args).map_err(map_err),
        "terrane_mask_paint" => tool_mask_paint(&args).map_err(map_err),
        "terrane_splat_assign" => tool_splat_assign(&args).map_err(map_err),
        "terrane_splat_paint" => tool_splat_paint(&args).map_err(map_err),
        "terrane_splat_export" => tool_splat_export(&args).map_err(map_err),
        "terrane_material_list" => tool_material_list(&args).map_err(map_err),
        "terrane_material_add" => tool_material_add(&args).map_err(map_err),
        "terrane_material_remove" => tool_material_remove(&args).map_err(map_err),
        "terrane_material_move" => tool_material_move(&args).map_err(map_err),
        "terrane_material_mute" => tool_material_mute(&args).map_err(map_err),
        "terrane_material_texture" => tool_material_texture(&args).map_err(map_err),
        "terrane_material_auto" => tool_material_auto(&args).map_err(map_err),
        "terrane_material_paint" => tool_material_paint(&args).map_err(map_err),
        "terrane_material_export" => tool_material_export(&args).map_err(map_err),
        "terrane_pad_add" => tool_pad_add(&args).map_err(map_err),
        "terrane_pad_list" => tool_pad_list(&args).map_err(map_err),
        "terrane_pad_remove" => tool_pad_remove(&args).map_err(map_err),
        "terrane_texture_import" => tool_texture_import(&args).map_err(map_err),
        "terrane_texture_list" => tool_texture_list(&args).map_err(map_err),
        "terrane_albedo_layer" => tool_albedo_layer(&args).map_err(map_err),
        "terrane_albedo_list" => tool_albedo_list(&args).map_err(map_err),
        "terrane_albedo_roughness" => tool_albedo_roughness(&args).map_err(map_err),
        "terrane_albedo_normal" => tool_albedo_normal(&args).map_err(map_err),
        "terrane_albedo_clear" => tool_albedo_clear(&args).map_err(map_err),
        "terrane_bake" => tool_bake(&args).map_err(map_err),
        "terrane_river_carve" => tool_river_carve(&args).map_err(map_err),
        "terrane_river_list" => tool_river_list(&args).map_err(map_err),
        "terrane_river_remove" => tool_river_remove(&args).map_err(map_err),
        "terrane_road_carve" => tool_road_carve(&args).map_err(map_err),
        "terrane_road_list" => tool_road_list(&args).map_err(map_err),
        "terrane_road_remove" => tool_road_remove(&args).map_err(map_err),
        "terrane_object_add" => tool_object_add(&args).map_err(map_err),
        "terrane_object_list" => tool_object_list(&args).map_err(map_err),
        "terrane_object_move" => tool_object_move(&args).map_err(map_err),
        "terrane_object_remove" => tool_object_remove(&args).map_err(map_err),
        "terrane_object_duplicate" => tool_object_duplicate(&args).map_err(map_err),
        "terrane_object_csg" => tool_object_csg(&args).map_err(map_err),
        "terrane_prompt_propose" => tool_prompt_propose(&args).map_err(map_err),
        "terrane_prompt_apply" => tool_prompt_apply(&args).map_err(map_err),
        "terrane_tile_build" => tool_tile_build(&args).map_err(map_err),
        "terrane_tile_split" => tool_tile_split(&args).map_err(map_err),
        "terrane_tile_combine" => tool_tile_combine(&args).map_err(map_err),
        "terrane_tile_render" => tool_tile_render(&args).map_err(map_err),
        other => Err(RpcError::new(-32602, format!("unknown tool '{other}'"))),
    }
}

fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

/// Handle one JSON-RPC request or notification. Returns `None` for notifications.
pub fn handle_request(req: &Value) -> Option<Value> {
    let obj = match req.as_object() {
        Some(o) => o,
        None => {
            return Some(rpc_error(
                Value::Null,
                -32600,
                "request must be a JSON object",
            ));
        }
    };
    let id = obj.get("id").cloned();
    let method = match obj.get("method").and_then(|m| m.as_str()) {
        Some(m) => m,
        None => {
            return id.map(|id| rpc_error(id, -32600, "missing method"));
        }
    };
    // Notifications have no id and expect no response.
    id.as_ref()?;
    let id = id.unwrap();
    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));
    match method {
        "initialize" => Some(rpc_result(
            id,
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "terrane", "version": VERSION },
                "instructions": "Terrane terrain studio. Use terrane_prompt_propose to preview a text-to-terrain plan and terrane_prompt_apply to build and save it; both use offline keyword rules by default and call a local OpenAI-compatible model only when model_endpoint is explicitly given (loopback http:// only, no API keys or environment variables). Other tools: terrane_generate, terrane_erode, terrane_thermal, terrane_migrate, terrane_info, terrane_set_meta, terrane_maps, terrane_export, terrane_render, terrane_process, terrane_plugin_list, terrane_plugin_validate, terrane_plugin_run, terrane_graph_validate, terrane_graph_run, terrane_brush, terrane_mask_generate, terrane_mask_op, terrane_mask_paint, terrane_splat_assign, terrane_splat_paint, terrane_splat_export, terrane_texture_import, terrane_texture_list, terrane_albedo_layer, terrane_albedo_list, terrane_albedo_roughness, terrane_albedo_normal, terrane_albedo_clear, terrane_bake, terrane_river_carve, terrane_river_list, terrane_river_remove, terrane_road_carve, terrane_road_list, terrane_road_remove, terrane_object_add, terrane_object_list, terrane_object_move, terrane_object_remove, terrane_object_duplicate, terrane_object_csg, terrane_tile_build, terrane_tile_split, terrane_tile_combine and terrane_tile_render. terrane_export also writes uncompressed EXR (exr16/exr32), TIFF (tiff16/tiff32) and GeoTIFF-style georeferenced TIFF (geotiff16/geotiff32). All paths are on the local machine. Renders are offscreen and work on llvmpipe."
            }),
        )),
        "ping" => Some(rpc_result(id, json!({}))),
        "tools/list" => Some(rpc_result(id, json!({ "tools": tool_definitions() }))),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(|v| v.as_str()) else {
                return Some(rpc_error(id, -32602, "tools/call needs a tool name"));
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call_tool(name, &args) {
                Ok(out) => {
                    let mut content = vec![json!({
                        "type": "text",
                        "text": serde_json::to_string_pretty(&out.value).unwrap_or_else(|_| "{}".into()),
                    })];
                    if let Some(png) = &out.image {
                        content.push(json!({
                            "type": "image",
                            "data": base64(png),
                            "mimeType": "image/png",
                        }));
                    }
                    Some(rpc_result(
                        id,
                        json!({ "content": content, "isError": false }),
                    ))
                }
                Err(e) => Some(rpc_result(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": e.message }],
                        "isError": true,
                    }),
                )),
            }
        }
        other => Some(rpc_error(id, -32601, format!("method not found: {other}"))),
    }
}

fn handle_line(line: &str) -> Option<Value> {
    let v: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(rpc_error(Value::Null, -32700, format!("parse error: {e}"))),
    };
    handle_request(&v)
}

/// Serve MCP over stdin/stdout until EOF. One JSON message per line.
pub fn serve_stdio() -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(resp) = handle_line(trimmed) {
            let text = serde_json::to_string(&resp).unwrap_or_else(|_| "{}".to_string());
            writeln!(out, "{text}")?;
            out.flush()?;
        }
    }
    Ok(())
}
