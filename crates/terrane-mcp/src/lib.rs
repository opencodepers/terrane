#![recursion_limit = "512"]
//! Terrane MCP server: Model Context Protocol over stdio (newline-delimited JSON-RPC 2.0).
//!
//! Tools cover generation, hydraulic and thermal erosion, metadata, maps, mesh
//! export and offscreen rendering. Every tool validates its arguments and
//! returns clear, actionable error messages.

use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use terrane_core::generator::{
    BillowParams, DomainWarpParams, FbmParams, Generator, GradientParams, IslandMask, IslandParams,
    Op, RidgedParams, TerracesParams,
};
use terrane_core::maps::{self, MapKind};
use terrane_core::{
    apply_brush, erode_hydraulic, erode_thermal, format, generate, mesh, presets, strata_hardness,
    BrushStroke, BrushTool, ErosionParams, Heightfield, Meta, NodeGraph, ThermalParams, VERSION,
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

fn tool_erode(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let out = req_str(args, "output")?;
    let mut hf = format::load(Path::new(&input)).map_err(|e| e.to_string())?;
    let default = if let Some(preset) = opt_str(args, "preset")? {
        presets::erosion_preset(&preset, hf.meta.seed).map_err(|e| e.to_string())?
    } else {
        ErosionParams {
            seed: hf.meta.seed,
            ..ErosionParams::default()
        }
    };
    let params = erosion_params_from_args(args, default)?;
    let report = erode_hydraulic(&mut hf, &params).map_err(|e| e.to_string())?;
    let value = save_and_report(&hf, &out, json!({ "erosion": report, "params": params }))?;
    Ok(ToolOutput { value, image: None })
}

fn tool_thermal(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let out = req_str(args, "output")?;
    let mut hf = format::load(Path::new(&input)).map_err(|e| e.to_string())?;
    let params = ThermalParams {
        talus_angle_deg: opt_f32(args, "talus_angle_deg")?.unwrap_or(35.0),
        iterations: opt_u32(args, "iterations")?.unwrap_or(40),
        rate: opt_f32(args, "rate")?.unwrap_or(0.5),
    };
    params.validate().map_err(|e| e.to_string())?;
    let hardness = if let Some(path) = opt_str(args, "hardness_png")? {
        Some(
            maps::load_hardness_png(Path::new(&path), hf.width, hf.height)
                .map_err(|e| e.to_string())?,
        )
    } else if let Some(layers) = opt_u32(args, "strata_layers")? {
        Some(
            strata_hardness(&hf, layers, hf.meta.seed.wrapping_add(41))
                .map_err(|e| e.to_string())?,
        )
    } else {
        None
    };
    let report = erode_thermal(&mut hf, &params, hardness.as_deref()).map_err(|e| e.to_string())?;
    let value = save_and_report(&hf, &out, json!({ "thermal": report, "params": params }))?;
    Ok(ToolOutput { value, image: None })
}

fn tool_info(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    let hf = &project.heightfield;
    let stats = hf.stats();
    let size = std::fs::metadata(&input)
        .map(|m| m.len())
        .map_err(|e| e.to_string())?;
    let (format_version, _) = format::read_header(Path::new(&input)).map_err(|e| e.to_string())?;
    let graph = project.graph.as_ref().map(|g| {
        json!({
            "nodes": g.nodes.len(),
            "connections": g.connections.len(),
            "output": g.output_node().map(|n| n.id.clone()),
        })
    });
    let value = json!({
        "input": input,
        "format_version": format_version,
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
        },
        "graph": graph,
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
        MapKind::Flow => "flow.png",
        MapKind::Erosion => "erosion.png",
        MapKind::Deposition => "deposition.png",
        MapKind::Wetness => "wetness.png",
    }
}

fn tool_maps(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let out_dir = req_str(args, "out_dir")?;
    let grey = opt_bool(args, "grey")?.unwrap_or(false);
    let explicit = arg(args, "maps").is_some();
    let hf = format::load(Path::new(&input)).map_err(|e| e.to_string())?;
    let default: Vec<MapKind> = vec![
        MapKind::Height,
        MapKind::Shaded,
        MapKind::Colour,
        MapKind::Flow,
        MapKind::Erosion,
        MapKind::Deposition,
        MapKind::Wetness,
    ];
    let kinds = parse_map_list(args, &default)?;
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("cannot create {out_dir}: {e}"))?;
    let mut written = Vec::new();
    let mut skipped = Vec::new();
    for kind in kinds {
        let needs_maps = matches!(
            kind,
            MapKind::Flow | MapKind::Erosion | MapKind::Deposition | MapKind::Wetness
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
        maps::save_map_png(&hf, kind, &path, !grey).map_err(|e| e.to_string())?;
        written.push(path.display().to_string());
    }
    Ok(ToolOutput {
        value: json!({ "out_dir": out_dir, "files": written, "skipped": skipped }),
        image: None,
    })
}

fn tool_export(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let output = req_str(args, "output")?;
    let fmt = req_str(args, "format")?.to_ascii_lowercase();
    let hf = format::load(Path::new(&input)).map_err(|e| e.to_string())?;
    let out_path = Path::new(&output);
    let mut stride_used: Option<usize> = None;
    match fmt.as_str() {
        "png16" => maps::save_heightmap_png(&hf, out_path).map_err(|e| e.to_string())?,
        "png8" => {
            let map = MapKind::parse(&opt_str(args, "map")?.unwrap_or_else(|| "shaded".into()))
                .map_err(|e| e.to_string())?;
            let grey = opt_bool(args, "grey")?.unwrap_or(false);
            maps::save_map_png(&hf, map, out_path, !grey).map_err(|e| e.to_string())?;
        }
        "raw16" => maps::save_raw16(out_path, &hf).map_err(|e| e.to_string())?,
        "raw32" => maps::save_raw32(out_path, &hf).map_err(|e| e.to_string())?,
        "obj" | "stl" => {
            let max_vertices = opt_usize(args, "max_vertices")?.unwrap_or(512);
            let stride = opt_usize(args, "stride")?
                .unwrap_or_else(|| mesh::mesh_stride(hf.width, hf.height, max_vertices));
            stride_used = Some(stride);
            if fmt == "obj" {
                mesh::export_obj(&hf, out_path, stride).map_err(|e| e.to_string())?;
            } else {
                mesh::export_stl(&hf, out_path, stride).map_err(|e| e.to_string())?;
            }
        }
        other => {
            return Err(format!(
                "unknown export format '{other}' (choose png16, png8, raw16, raw32, obj, stl)"
            ))
        }
    }
    let bytes = std::fs::metadata(out_path)
        .map(|m| m.len())
        .map_err(|e| e.to_string())?;
    Ok(ToolOutput {
        value: json!({ "output": output, "format": fmt, "bytes": bytes, "stride": stride_used }),
        image: None,
    })
}

fn tool_render(args: &Value) -> Result<ToolOutput, String> {
    let input = req_str(args, "input")?;
    let output = req_str(args, "output")?;
    let hf = format::load(Path::new(&input)).map_err(|e| e.to_string())?;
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
    let image = terrane_render::render_heightfield(&hf, &opts).map_err(|e| e.to_string())?;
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
    });
    Ok(ToolOutput {
        value,
        image: Some(png_bytes),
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
    let result = graph.run(w, h, meta).map_err(|e| e.to_string())?;
    let value = save_project_report(
        &result.heightfield,
        Some(&graph),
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
    let project = format::load_project(Path::new(&input)).map_err(|e| e.to_string())?;
    let mut hf = project.heightfield;
    let report = apply_brush(&mut hf, &stroke).map_err(|e| e.to_string())?;
    let value = save_project_report(
        &hf,
        project.graph.as_ref(),
        &out,
        json!({
            "stroke": stroke,
            "brush": report,
            "graph_embedded": project.graph.is_some(),
        }),
    )?;
    Ok(ToolOutput { value, image: None })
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
    Ok(ToolOutput {
        value: json!({ "terrain_presets": list, "erosion_presets": presets::EROSION_PRESET_NAMES }),
        image: None,
    })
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
            "description": "List built-in terrain presets and erosion presets.",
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
            }), &["input", "output"]),
        }),
        json!({
            "name": "terrane_info",
            "description": "Read a .terrane file and report size, range, metadata and available maps.",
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
            "description": "Write 2D map PNGs (heightmap 16-bit, shaded, colour, flow, erosion, deposition, wetness) for a .terrane file.",
            "inputSchema": obj_schema(json!({
                "input": string, "out_dir": string,
                "maps": {"type": "array", "items": {"type": "string", "enum": ["height", "shaded", "colour", "flow", "erosion", "deposition", "wetness"]}},
                "grey": boolean,
            }), &["input", "out_dir"]),
        }),
        json!({
            "name": "terrane_export",
            "description": "Export a .terrane file as png16 heightmap, png8 map, raw16, raw32, OBJ or binary STL mesh.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "format": {"type": "string", "enum": ["png16", "png8", "raw16", "raw32", "obj", "stl"]},
                "map": {"type": "string", "enum": ["height", "shaded", "colour", "flow", "erosion", "deposition", "wetness"]},
                "stride": int, "max_vertices": int, "grey": boolean,
            }), &["input", "output", "format"]),
        }),
        json!({
            "name": "terrane_render",
            "description": "Render a .terrane file offscreen with wgpu (colour, shaded or wireframe) and save a PNG. Works headless on llvmpipe.",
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
            "description": "Evaluate a node graph deterministically through terrane-core and save a .terrane v2 project with the graph embedded as JSON. Give 'graph', 'graph_path' or 'input' (project with embedded graph).",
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
            "description": "Apply one brush dab (raise, lower, smooth or flatten) to a heightfield and save the result. Keeps an embedded node graph when the input is a project.",
            "inputSchema": obj_schema(json!({
                "input": string, "output": string,
                "tool": {"type": "string", "enum": ["raise", "lower", "smooth", "flatten"]},
                "x": num, "y": num, "radius": num, "strength": num, "target": num,
            }), &["input", "output"]),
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
        "terrane_info" => tool_info(&args).map_err(map_err),
        "terrane_set_meta" => tool_set_meta(&args).map_err(map_err),
        "terrane_maps" => tool_maps(&args).map_err(map_err),
        "terrane_export" => tool_export(&args).map_err(map_err),
        "terrane_render" => tool_render(&args).map_err(map_err),
        "terrane_graph_validate" => tool_graph_validate(&args).map_err(map_err),
        "terrane_graph_run" => tool_graph_run(&args).map_err(map_err),
        "terrane_brush" => tool_brush(&args).map_err(map_err),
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
                "instructions": "Terrane terrain studio. Use terrane_generate, terrane_erode, terrane_thermal, terrane_info, terrane_set_meta, terrane_maps, terrane_export, terrane_render, terrane_graph_validate, terrane_graph_run and terrane_brush. All paths are on the local machine. Renders are offscreen and work on llvmpipe."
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
