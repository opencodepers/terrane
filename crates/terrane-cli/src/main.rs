//! `terrane` command line interface.

use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

static QUIET: AtomicBool = AtomicBool::new(false);

fn print_enabled() -> bool {
    !QUIET.load(Ordering::Relaxed)
}
use terrane_core::maps::{self, MapKind};
use terrane_core::{
    apply_brush, erode_hydraulic, erode_thermal, format, generate, mesh, presets, strata_hardness,
    BrushStroke, BrushTool, ErosionParams, Heightfield, Meta, NodeGraph, ThermalParams,
};

#[derive(Parser, Debug)]
#[command(
    name = "terrane",
    version,
    about = "Terrane: free, MIT, native terrain studio. Procedural heightfields, hydraulic and thermal erosion, maps, meshes and offscreen renders."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
#[allow(clippy::large_enum_variant)]
enum Command {
    /// Create a new .terrane file (flat, or from a preset)
    New(NewArgs),
    /// Generate a heightfield from a generator and operations
    Gen(GenArgs),
    /// Run hydraulic erosion on a .terrane file
    Erode(ErodeArgs),
    /// Run thermal erosion (talus relaxation)
    Thermal(ThermalArgs),
    /// Print information about a .terrane file
    Info(InfoArgs),
    /// Write 2D map PNGs for a .terrane file
    Maps(MapsArgs),
    /// Export PNG, RAW, OBJ or STL
    Export(ExportArgs),
    /// Render a .terrane file offscreen with wgpu
    Render(RenderArgs),
    /// Change metadata of a .terrane file
    SetMeta(SetMetaArgs),
    /// Validate or run a node graph
    Graph(GraphArgs),
    /// Apply a brush dab to a heightfield
    Brush(BrushArgs),
    /// Run a JSON file of jobs
    Batch(BatchArgs),
    /// Run the built-in MCP server over stdio
    Mcp,
    /// List built-in terrain and erosion presets
    Presets(PresetsArgs),
}

#[derive(Args, Debug)]
struct NewArgs {
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Terrain preset: alpine, island, canyon, badlands, dunes
    #[arg(long)]
    preset: Option<String>,
    /// Square grid size
    #[arg(long, default_value_t = 512)]
    size: usize,
    /// Grid width (overrides --size)
    #[arg(long)]
    width: Option<usize>,
    /// Grid height (overrides --size)
    #[arg(long)]
    height: Option<usize>,
    /// Seed (default 1 for flat files, 7 for presets)
    #[arg(long)]
    seed: Option<u64>,
    /// Terrain name
    #[arg(long)]
    name: Option<String>,
    /// World size in metres
    #[arg(long)]
    world_size: Option<f32>,
    /// Height scale in metres
    #[arg(long)]
    height_scale: Option<f32>,
    /// Sea level in metres
    #[arg(long)]
    sea_level: Option<f32>,
    /// Fill value for a flat file (no preset)
    #[arg(long, default_value_t = 0.5)]
    fill: f32,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct GenArgs {
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Run a full preset (generator, hydraulic and thermal erosion)
    #[arg(long)]
    preset: Option<String>,
    /// Generator: fbm, ridged, billow, domain_warp, island, terraces, gradient
    #[arg(long, default_value = "fbm")]
    generator: String,
    /// Square grid size
    #[arg(long, default_value_t = 512)]
    size: usize,
    /// Grid width (overrides --size)
    #[arg(long)]
    width: Option<usize>,
    /// Grid height (overrides --size)
    #[arg(long)]
    height: Option<usize>,
    /// Generator seed
    #[arg(long)]
    seed: Option<u64>,
    /// Terrain name
    #[arg(long)]
    name: Option<String>,
    /// World size in metres
    #[arg(long)]
    world_size: Option<f32>,
    /// Height scale in metres
    #[arg(long)]
    height_scale: Option<f32>,
    /// Sea level in metres
    #[arg(long)]
    sea_level: Option<f32>,
    /// Base frequency in cycles across the terrain
    #[arg(long)]
    frequency: Option<f32>,
    /// Number of octaves
    #[arg(long)]
    octaves: Option<u32>,
    /// Frequency multiplier per octave
    #[arg(long)]
    lacunarity: Option<f32>,
    /// Amplitude multiplier per octave
    #[arg(long)]
    gain: Option<f32>,
    /// Constant offset
    #[arg(long)]
    offset: Option<f32>,
    /// Domain warp strength (domain_warp, island)
    #[arg(long)]
    warp_strength: Option<f32>,
    /// Domain warp frequency
    #[arg(long)]
    warp_frequency: Option<f32>,
    /// Base frequency for wrapped generators (terraces, domain_warp)
    #[arg(long)]
    base_frequency: Option<f32>,
    /// Base octaves for wrapped generators
    #[arg(long)]
    base_octaves: Option<u32>,
    /// Island mask: radial or noise
    #[arg(long)]
    mask: Option<String>,
    /// Island radial coast radius
    #[arg(long)]
    edge: Option<f32>,
    /// Island radial falloff exponent
    #[arg(long)]
    falloff: Option<f32>,
    /// Noise mask threshold
    #[arg(long)]
    threshold: Option<f32>,
    /// Noise mask softness
    #[arg(long)]
    softness: Option<f32>,
    /// Island warp strength
    #[arg(long)]
    warp: Option<f32>,
    /// Terrace steps
    #[arg(long)]
    steps: Option<u32>,
    /// Terrace sharpness (0 to 1)
    #[arg(long)]
    sharpness: Option<f32>,
    /// Terrace wobble
    #[arg(long)]
    wobble: Option<f32>,
    /// Gradient direction in degrees
    #[arg(long)]
    angle_deg: Option<f32>,
    /// Gradient start value
    #[arg(long)]
    start: Option<f32>,
    /// Gradient end value
    #[arg(long)]
    end: Option<f32>,
    /// Gradient power curve
    #[arg(long)]
    curve: Option<f32>,
    /// Operations as a JSON array
    #[arg(long)]
    ops: Option<String>,
    /// Operations JSON file
    #[arg(long)]
    ops_file: Option<PathBuf>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct ErodeArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Erosion preset: alpine, island, canyon, badlands, dunes
    #[arg(long)]
    preset: Option<String>,
    /// Droplets (iterations)
    #[arg(long)]
    droplets: Option<u32>,
    /// Inertia (0 to 1)
    #[arg(long)]
    inertia: Option<f32>,
    /// Sediment capacity
    #[arg(long)]
    capacity: Option<f32>,
    /// Erosion rate (0 to 1)
    #[arg(long)]
    erosion_rate: Option<f32>,
    /// Deposition rate (0 to 1)
    #[arg(long)]
    deposition_rate: Option<f32>,
    /// Evaporation (0 to 1)
    #[arg(long)]
    evaporation: Option<f32>,
    /// Gravity
    #[arg(long)]
    gravity: Option<f32>,
    /// Minimum slope
    #[arg(long)]
    min_slope: Option<f32>,
    /// Brush radius in cells
    #[arg(long)]
    brush_radius: Option<f32>,
    /// Seed
    #[arg(long)]
    seed: Option<u64>,
    /// Maximum steps per droplet
    #[arg(long)]
    max_steps: Option<u32>,
    /// Wave size (does not change the result)
    #[arg(long)]
    wave_size: Option<u32>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct ThermalArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Talus angle in degrees
    #[arg(long, default_value_t = 35.0)]
    talus: f32,
    /// Iterations
    #[arg(long, default_value_t = 40)]
    iterations: u32,
    /// Relaxation rate (0 to 1)
    #[arg(long, default_value_t = 0.5)]
    rate: f32,
    /// Grayscale hardness PNG (same size as the heightfield)
    #[arg(long)]
    hardness: Option<PathBuf>,
    /// Procedural strata layers for the rock hardness map
    #[arg(long)]
    strata: Option<u32>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct InfoArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MapsArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output directory
    #[arg(long)]
    out_dir: PathBuf,
    /// Comma-separated maps: height,shaded,colour,flow,erosion,deposition,wetness
    #[arg(long)]
    maps: Option<String>,
    /// Write derivative maps as 8-bit grayscale instead of colour ramps
    #[arg(long)]
    grey: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct ExportArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output file
    #[arg(long)]
    out: PathBuf,
    /// Format: png16, png8, raw16, raw32, obj, stl
    #[arg(long)]
    format: String,
    /// Map for png8: height, shaded, colour, flow, erosion, deposition, wetness
    #[arg(long)]
    map: Option<String>,
    /// Mesh vertex stride (default automatic)
    #[arg(long)]
    stride: Option<usize>,
    /// Maximum grid vertices per side when picking an automatic mesh stride
    #[arg(long, default_value_t = 512)]
    max_vertices: usize,
    /// Write derivative png8 maps as grayscale
    #[arg(long)]
    grey: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct RenderArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output PNG file
    #[arg(long)]
    out: PathBuf,
    /// Output width in pixels
    #[arg(long, default_value_t = 1280)]
    width: u32,
    /// Output height in pixels
    #[arg(long, default_value_t = 800)]
    height: u32,
    /// Render mode: colour, shaded, wireframe
    #[arg(long, default_value = "colour")]
    mode: String,
    /// Camera compass azimuth in degrees
    #[arg(long, default_value_t = 205.0)]
    azimuth: f32,
    /// Camera elevation in degrees
    #[arg(long, default_value_t = 30.0)]
    elevation: f32,
    /// Zoom (1 fits the terrain, 2.5 is a close-up)
    #[arg(long, default_value_t = 1.0)]
    zoom: f32,
    /// Target X in normalized coordinates (0 to 1)
    #[arg(long, default_value_t = 0.5)]
    target_x: f32,
    /// Target Z in normalized coordinates (0 to 1)
    #[arg(long, default_value_t = 0.5)]
    target_z: f32,
    /// Target height in normalized units
    #[arg(long)]
    target_height: Option<f32>,
    /// Vertical field of view in degrees
    #[arg(long, default_value_t = 40.0)]
    fov: f32,
    /// Sun azimuth in degrees (compass)
    #[arg(long, default_value_t = 295.0)]
    sun_azimuth: f32,
    /// Sun altitude in degrees
    #[arg(long, default_value_t = 30.0)]
    sun_altitude: f32,
    /// Vertical exaggeration
    #[arg(long, default_value_t = 1.0)]
    exaggeration: f32,
    /// Do not draw the sea plane
    #[arg(long)]
    no_water: bool,
    /// Wireframe mesh vertex stride
    #[arg(long)]
    wire_stride: Option<usize>,
    /// Exposure multiplier
    #[arg(long, default_value_t = 1.0)]
    exposure: f32,
    /// Haze (0 to 1)
    #[arg(long, default_value_t = 0.35)]
    haze: f32,
    /// Backend: auto, vulkan, gl
    #[arg(long, default_value = "auto")]
    backend: String,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct SetMetaArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane file (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// New name
    #[arg(long)]
    name: Option<String>,
    /// New world size in metres
    #[arg(long)]
    world_size: Option<f32>,
    /// New height scale in metres
    #[arg(long)]
    height_scale: Option<f32>,
    /// New sea level in metres
    #[arg(long)]
    sea_level: Option<f32>,
    /// New seed
    #[arg(long)]
    seed: Option<u64>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct GraphArgs {
    #[command(subcommand)]
    command: GraphCommand,
}

#[derive(Subcommand, Debug)]
enum GraphCommand {
    /// Validate a node graph file or an embedded project graph
    Validate(GraphValidateArgs),
    /// Evaluate a node graph and save a .terrane v2 project with the graph embedded
    Run(GraphRunArgs),
}

#[derive(Args, Debug)]
struct GraphValidateArgs {
    /// Graph JSON file
    #[arg(long)]
    file: Option<PathBuf>,
    /// .terrane project with an embedded graph
    #[arg(long = "in")]
    input: Option<PathBuf>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct GraphRunArgs {
    /// Graph JSON file
    #[arg(long)]
    file: Option<PathBuf>,
    /// .terrane project with an embedded graph
    #[arg(long = "in")]
    input: Option<PathBuf>,
    /// Output .terrane project
    #[arg(long)]
    out: PathBuf,
    /// Square grid size (default: input project size, or 512)
    #[arg(long)]
    size: Option<usize>,
    /// Grid width (overrides --size)
    #[arg(long)]
    width: Option<usize>,
    /// Grid height (overrides --size)
    #[arg(long)]
    height: Option<usize>,
    /// Terrain name
    #[arg(long)]
    name: Option<String>,
    /// World size in metres
    #[arg(long)]
    world_size: Option<f32>,
    /// Height scale in metres
    #[arg(long)]
    height_scale: Option<f32>,
    /// Sea level in metres
    #[arg(long)]
    sea_level: Option<f32>,
    /// Metadata seed (generator seeds live inside graph nodes)
    #[arg(long)]
    seed: Option<u64>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct BrushArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane file (may be the same path)
    #[arg(long)]
    out: PathBuf,
    /// Tool: raise, lower, smooth, flatten
    #[arg(long, default_value = "raise")]
    tool: String,
    /// Center X in normalized coordinates (0 to 1)
    #[arg(long, default_value_t = 0.5)]
    x: f32,
    /// Center Y in normalized coordinates (0 to 1)
    #[arg(long, default_value_t = 0.5)]
    y: f32,
    /// Radius as a fraction of the tile across (0 to 1)
    #[arg(long, default_value_t = 0.15)]
    radius: f32,
    /// Strength (0 to 1)
    #[arg(long, default_value_t = 0.2)]
    strength: f32,
    /// Target height for flatten in normalized units (default: mean under brush)
    #[arg(long)]
    target: Option<f32>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct BatchArgs {
    /// JSON plan with a jobs array
    #[arg(long)]
    file: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct PresetsArgs {
    /// Print JSON
    #[arg(long)]
    json: bool,
}

fn size_of(square: usize, width: Option<usize>, height: Option<usize>) -> (usize, usize) {
    (width.unwrap_or(square), height.unwrap_or(square))
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("terrain")
        .to_string()
}

fn apply_meta_flags(
    meta: &mut Meta,
    name: &Option<String>,
    world_size: &Option<f32>,
    height_scale: &Option<f32>,
    sea_level: &Option<f32>,
) {
    if let Some(v) = name {
        meta.name = v.clone();
    }
    if let Some(v) = world_size {
        meta.world_size_m = *v;
    }
    if let Some(v) = height_scale {
        meta.height_scale_m = *v;
    }
    if let Some(v) = sea_level {
        meta.sea_level_m = *v;
    }
}

fn save_report(hf: &Heightfield, out: &Path, extra: Value) -> Result<Value> {
    save_report_with_graph(hf, None, out, extra)
}

fn save_report_with_graph(
    hf: &Heightfield,
    graph: Option<&NodeGraph>,
    out: &Path,
    extra: Value,
) -> Result<Value> {
    format::save_with_graph(out, hf, graph).context("cannot save .terrane file")?;
    let stats = hf.stats();
    let size = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    let mut obj = Map::new();
    obj.insert("output".into(), json!(out.display().to_string()));
    obj.insert("width".into(), json!(stats.width));
    obj.insert("height".into(), json!(stats.height));
    obj.insert("min".into(), json!(stats.min));
    obj.insert("max".into(), json!(stats.max));
    obj.insert("mean".into(), json!(stats.mean));
    obj.insert("meta".into(), json!(stats.meta));
    obj.insert("has_erosion_maps".into(), json!(stats.has_erosion_maps));
    obj.insert("size_bytes".into(), json!(size));
    if let Value::Object(m) = extra {
        for (k, v) in m {
            obj.insert(k, v);
        }
    }
    Ok(Value::Object(obj))
}

fn cmd_new(args: NewArgs) -> Result<Value> {
    let (w, h) = size_of(args.size, args.width, args.height);
    let started = Instant::now();
    let mut hf = if let Some(preset) = &args.preset {
        let mut hf = presets::run_preset(preset, w, h, args.seed).map_err(|e| anyhow!("{e}"))?;
        apply_meta_flags(
            &mut hf.meta,
            &args.name,
            &args.world_size,
            &args.height_scale,
            &args.sea_level,
        );
        hf.meta.validate().map_err(|e| anyhow!("{e}"))?;
        hf
    } else {
        let meta = Meta {
            name: args.name.clone().unwrap_or_else(|| file_stem(&args.out)),
            world_size_m: args.world_size.unwrap_or(4096.0),
            height_scale_m: args.height_scale.unwrap_or(800.0),
            sea_level_m: args.sea_level.unwrap_or(0.0),
            seed: args.seed.unwrap_or(1),
        };
        Heightfield::new(w, h, args.fill, meta).map_err(|e| anyhow!("{e}"))?
    };
    if args.preset.is_none() && hf.meta.name.is_empty() {
        hf.meta.name = file_stem(&args.out);
    }
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = save_report(
        &hf,
        &args.out,
        json!({
            "preset": args.preset,
            "seed": hf.meta.seed,
            "elapsed_ms": elapsed,
        }),
    )?;
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Wrote {} ({}x{}, {} bytes) in {:.0} ms{}",
            args.out.display(),
            hf.width,
            hf.height,
            value["size_bytes"],
            elapsed,
            args.preset
                .as_ref()
                .map(|p| format!(", preset {p}"))
                .unwrap_or_default()
        );
    }
    Ok(value)
}

fn cmd_gen(args: GenArgs) -> Result<Value> {
    let (w, h) = size_of(args.size, args.width, args.height);
    if args.preset.is_some() && (args.ops.is_some() || args.ops_file.is_some()) {
        bail!("--ops and --ops-file cannot be combined with --preset");
    }
    let started = Instant::now();
    let hf = if let Some(preset) = &args.preset {
        let mut hf = presets::run_preset(preset, w, h, args.seed).map_err(|e| anyhow!("{e}"))?;
        apply_meta_flags(
            &mut hf.meta,
            &args.name,
            &args.world_size,
            &args.height_scale,
            &args.sea_level,
        );
        hf.meta.validate().map_err(|e| anyhow!("{e}"))?;
        hf
    } else {
        let mut map = Map::new();
        map.insert("generator".into(), json!(args.generator));
        map.insert("seed".into(), json!(args.seed.unwrap_or(1)));
        let opts: [(&str, Option<Value>); 21] = [
            ("frequency", args.frequency.map(|v| json!(v))),
            ("octaves", args.octaves.map(|v| json!(v))),
            ("lacunarity", args.lacunarity.map(|v| json!(v))),
            ("gain", args.gain.map(|v| json!(v))),
            ("offset", args.offset.map(|v| json!(v))),
            ("warp_strength", args.warp_strength.map(|v| json!(v))),
            ("warp_frequency", args.warp_frequency.map(|v| json!(v))),
            ("base_frequency", args.base_frequency.map(|v| json!(v))),
            ("base_octaves", args.base_octaves.map(|v| json!(v))),
            ("mask", args.mask.clone().map(|v| json!(v))),
            ("edge", args.edge.map(|v| json!(v))),
            ("falloff", args.falloff.map(|v| json!(v))),
            ("threshold", args.threshold.map(|v| json!(v))),
            ("softness", args.softness.map(|v| json!(v))),
            ("warp", args.warp.map(|v| json!(v))),
            ("steps", args.steps.map(|v| json!(v))),
            ("sharpness", args.sharpness.map(|v| json!(v))),
            ("wobble", args.wobble.map(|v| json!(v))),
            ("angle_deg", args.angle_deg.map(|v| json!(v))),
            ("start", args.start.map(|v| json!(v))),
            ("end", args.end.map(|v| json!(v))),
        ];
        for (k, v) in opts {
            if let Some(v) = v {
                map.insert(k.into(), v);
            }
        }
        if let Some(c) = args.curve {
            map.insert("curve".into(), json!(c));
        }
        let args_value = Value::Object(map);
        let gen = terrane_mcp::generator_from_args(&args_value).map_err(|e| anyhow!("{e}"))?;
        let ops_text = match (&args.ops, &args.ops_file) {
            (Some(_), Some(_)) => bail!("use either --ops or --ops-file, not both"),
            (Some(t), None) => Some(t.clone()),
            (None, Some(p)) => Some(
                std::fs::read_to_string(p)
                    .with_context(|| format!("cannot read {}", p.display()))?,
            ),
            (None, None) => None,
        };
        let ops = match ops_text {
            None => Vec::new(),
            Some(text) => {
                let v: Value = serde_json::from_str(&text)
                    .with_context(|| "operations must be valid JSON".to_string())?;
                let mut m = Map::new();
                m.insert("operations".into(), v);
                terrane_mcp::ops_from_args(&Value::Object(m)).map_err(|e| anyhow!("{e}"))?
            }
        };
        let meta = Meta {
            name: args.name.clone().unwrap_or_else(|| file_stem(&args.out)),
            world_size_m: args.world_size.unwrap_or(4096.0),
            height_scale_m: args.height_scale.unwrap_or(800.0),
            sea_level_m: args.sea_level.unwrap_or(0.0),
            seed: args.seed.unwrap_or(1),
        };
        generate(&gen, &ops, w, h, meta).map_err(|e| anyhow!("{e}"))?
    };
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = save_report(
        &hf,
        &args.out,
        json!({
            "generator": if args.preset.is_some() { Value::Null } else { json!(args.generator) },
            "preset": args.preset,
            "seed": hf.meta.seed,
            "elapsed_ms": elapsed,
            "threads": rayon_threads(),
        }),
    )?;
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Wrote {} ({}x{}, range {:.4}..{:.4}) in {:.0} ms",
            args.out.display(),
            hf.width,
            hf.height,
            hf.stats().min,
            hf.stats().max,
            elapsed
        );
    }
    Ok(value)
}

fn rayon_threads() -> usize {
    std::env::var("RAYON_NUM_THREADS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        })
}

fn opt_json<T: serde::Serialize>(v: Option<T>) -> Option<Value> {
    v.map(|x| json!(x))
}

fn cmd_erode(args: ErodeArgs) -> Result<Value> {
    let mut hf = format::load(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let default = if let Some(preset) = &args.preset {
        presets::erosion_preset(preset, args.seed.unwrap_or(hf.meta.seed))
            .map_err(|e| anyhow!("{e}"))?
    } else {
        ErosionParams {
            seed: args.seed.unwrap_or(hf.meta.seed),
            ..ErosionParams::default()
        }
    };
    let mut m = Map::new();
    m.insert("seed".into(), json!(args.seed.unwrap_or(hf.meta.seed)));
    let fields: [(&str, Option<Value>); 11] = [
        ("droplets", opt_json(args.droplets)),
        ("inertia", opt_json(args.inertia)),
        ("capacity", opt_json(args.capacity)),
        ("erosion_rate", opt_json(args.erosion_rate)),
        ("deposition_rate", opt_json(args.deposition_rate)),
        ("evaporation", opt_json(args.evaporation)),
        ("gravity", opt_json(args.gravity)),
        ("min_slope", opt_json(args.min_slope)),
        ("brush_radius", opt_json(args.brush_radius)),
        ("max_steps", opt_json(args.max_steps)),
        ("wave_size", opt_json(args.wave_size)),
    ];
    for (k, v) in fields {
        if let Some(v) = v {
            m.insert(k.into(), v);
        }
    }
    let params = terrane_mcp::erosion_params_from_args(&Value::Object(m), default)
        .map_err(|e| anyhow!("{e}"))?;
    let started = Instant::now();
    let report = erode_hydraulic(&mut hf, &params).map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = save_report(
        &hf,
        &args.out,
        json!({
            "erosion": report,
            "params": params,
            "preset": args.preset,
            "elapsed_ms": elapsed,
        }),
    )?;
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Eroded {} -> {}: {} droplets in {} waves, {} eroded cells, {} deposited cells, max erosion {:.5}, max deposition {:.5} in {:.0} ms",
            args.input.display(),
            args.out.display(),
            params.droplets,
            report.waves,
            report.eroded_cells,
            report.deposited_cells,
            report.max_erosion,
            report.max_deposition,
            elapsed
        );
    }
    Ok(value)
}

fn cmd_thermal(args: ThermalArgs) -> Result<Value> {
    if args.hardness.is_some() && args.strata.is_some() {
        bail!("use either --hardness or --strata, not both");
    }
    let mut hf = format::load(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let params = ThermalParams {
        talus_angle_deg: args.talus,
        iterations: args.iterations,
        rate: args.rate,
    };
    params.validate().map_err(|e| anyhow!("{e}"))?;
    let hardness = if let Some(path) = &args.hardness {
        Some(
            maps::load_hardness_png(path, hf.width, hf.height)
                .with_context(|| format!("cannot load hardness map {}", path.display()))?,
        )
    } else if let Some(layers) = args.strata {
        Some(
            strata_hardness(&hf, layers, hf.meta.seed.wrapping_add(41))
                .map_err(|e| anyhow!("{e}"))?,
        )
    } else {
        None
    };
    let started = Instant::now();
    let report =
        erode_thermal(&mut hf, &params, hardness.as_deref()).map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = save_report(
        &hf,
        &args.out,
        json!({
            "thermal": report,
            "params": params,
            "elapsed_ms": elapsed,
        }),
    )?;
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Thermal erosion {} -> {}: {} iterations at {:.1} deg, {} cells moved, max change {:.5} in {:.0} ms{}",
            args.input.display(),
            args.out.display(),
            report.iterations,
            params.talus_angle_deg,
            report.moved_cells,
            report.max_change,
            elapsed,
            if report.used_hardness { ", with hardness map" } else { "" }
        );
    }
    Ok(value)
}

fn cmd_info(args: InfoArgs) -> Result<Value> {
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let hf = &project.heightfield;
    let stats = hf.stats();
    let size = std::fs::metadata(&args.input)?.len();
    let (format_version, _) = format::read_header(&args.input)?;
    let graph = project.graph.as_ref().map(|g| {
        json!({
            "nodes": g.nodes.len(),
            "connections": g.connections.len(),
            "output": g.output_node().map(|n| n.id.clone()),
            "node_types": {
                "generator": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Generator { .. })).count(),
                "operation": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Operation { .. })).count(),
                "erosion": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Erosion { .. })).count(),
                "thermal": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Thermal { .. })).count(),
                "scalar": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Scalar { .. })).count(),
                "mask": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Mask { .. })).count(),
                "output": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Output)).count(),
            }
        })
    });
    let value = json!({
        "input": args.input.display().to_string(),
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
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("File:       {}", args.input.display());
        println!("Format:     .terrane v{format_version}");
        println!(
            "Size:       {} x {} ({} bytes)",
            stats.width, stats.height, size
        );
        println!("Name:       {}", stats.meta.name);
        println!(
            "World:      {:.1} m, height scale {:.1} m, sea level {:.1} m",
            stats.meta.world_size_m, stats.meta.height_scale_m, stats.meta.sea_level_m
        );
        println!("Seed:       {}", stats.meta.seed);
        println!(
            "Height:     min {:.5}, max {:.5}, mean {:.5} (normalized 0..1)",
            stats.min, stats.max, stats.mean
        );
        println!(
            "Maps:       erosion {}, deposition {}, flow {}, wetness {}",
            yes_no(!hf.maps.erosion.is_empty()),
            yes_no(!hf.maps.deposition.is_empty()),
            yes_no(!hf.maps.flow.is_empty()),
            yes_no(!hf.maps.wetness.is_empty())
        );
        match &project.graph {
            Some(g) => println!(
                "Graph:      embedded, {} nodes, {} connections, output '{}'",
                g.nodes.len(),
                g.connections.len(),
                g.output_node().map(|n| n.id.as_str()).unwrap_or("-")
            ),
            None => println!("Graph:      none"),
        }
    }
    Ok(value)
}

fn load_graph_source(
    file: &Option<PathBuf>,
    input: &Option<PathBuf>,
) -> Result<(NodeGraph, Option<format::Project>, String)> {
    match (file, input) {
        (Some(_), Some(_)) => bail!("use either --file or --in, not both"),
        (None, None) => bail!("give a graph with --file graph.json or --in project.terrane"),
        (Some(path), None) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("cannot read graph file {}", path.display()))?;
            let graph: NodeGraph = serde_json::from_str(&text)
                .with_context(|| format!("graph file {} is not valid JSON", path.display()))?;
            Ok((graph, None, path.display().to_string()))
        }
        (None, Some(path)) => {
            let project = format::load_project(path)
                .with_context(|| format!("cannot load {}", path.display()))?;
            let graph = project.graph.clone().ok_or_else(|| {
                anyhow!(
                    "{} has no embedded node graph (save one with 'terrane graph run')",
                    path.display()
                )
            })?;
            Ok((graph, Some(project), path.display().to_string()))
        }
    }
}

fn cmd_graph_validate(args: GraphValidateArgs) -> Result<Value> {
    let (graph, _project, source) = load_graph_source(&args.file, &args.input)?;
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
        "errors": errors,
    });
    if print_enabled() {
        if args.json {
            println!("{}", serde_json::to_string_pretty(&value)?);
        } else if result.is_ok() {
            println!(
                "Graph is valid: {} nodes, {} connections",
                graph.nodes.len(),
                graph.connections.len()
            );
        } else {
            println!(
                "Graph is invalid: {} nodes, {} connections",
                graph.nodes.len(),
                graph.connections.len()
            );
            for e in &errors {
                println!("  {e}");
            }
        }
    }
    if let Err(e) = result {
        bail!("{e}");
    }
    Ok(value)
}

fn cmd_graph_run(args: GraphRunArgs) -> Result<Value> {
    let (graph, project, _source) = load_graph_source(&args.file, &args.input)?;
    let (mut meta, default_w, default_h) = match &project {
        Some(p) => (
            p.heightfield.meta.clone(),
            p.heightfield.width,
            p.heightfield.height,
        ),
        None => (
            Meta {
                name: file_stem(&args.out),
                world_size_m: 4096.0,
                height_scale_m: 800.0,
                sea_level_m: 0.0,
                seed: 1,
            },
            512,
            512,
        ),
    };
    apply_meta_flags(
        &mut meta,
        &args.name,
        &args.world_size,
        &args.height_scale,
        &args.sea_level,
    );
    if let Some(seed) = args.seed {
        meta.seed = seed;
    }
    let square = args.size.unwrap_or(default_w);
    let w = args.width.unwrap_or(square);
    let h = args.height.unwrap_or(if args.size.is_some() {
        args.size.unwrap_or(default_h)
    } else {
        default_h
    });
    let started = Instant::now();
    let out = graph.run(w, h, meta).map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = save_report_with_graph(
        &out.heightfield,
        Some(&graph),
        &args.out,
        json!({
            "graph": {
                "nodes": graph.nodes.len(),
                "connections": graph.connections.len(),
                "evaluated_nodes": out.evaluated_nodes,
                "order": out.order,
            },
            "elapsed_ms": elapsed,
        }),
    )?;
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Ran graph ({} nodes, {} connections, {} evaluated) -> {} ({}x{}) in {:.0} ms",
            graph.nodes.len(),
            graph.connections.len(),
            out.evaluated_nodes,
            args.out.display(),
            out.heightfield.width,
            out.heightfield.height,
            elapsed
        );
    }
    Ok(value)
}

fn cmd_brush(args: BrushArgs) -> Result<Value> {
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let mut hf = project.heightfield;
    let tool = BrushTool::parse(&args.tool).map_err(|e| anyhow!("{e}"))?;
    let stroke = BrushStroke {
        tool,
        x: args.x,
        y: args.y,
        radius: args.radius,
        strength: args.strength,
        target: args.target,
    };
    let started = Instant::now();
    let report = apply_brush(&mut hf, &stroke).map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    format::save_with_graph(&args.out, &hf, project.graph.as_ref())
        .context("cannot save .terrane file")?;
    let stats = hf.stats();
    let size = std::fs::metadata(&args.out).map(|m| m.len()).unwrap_or(0);
    let value = json!({
        "input": args.input.display().to_string(),
        "output": args.out.display().to_string(),
        "width": hf.width,
        "height": hf.height,
        "min": stats.min,
        "max": stats.max,
        "mean": stats.mean,
        "meta": stats.meta,
        "size_bytes": size,
        "graph_embedded": project.graph.is_some(),
        "stroke": stroke,
        "brush": report,
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Brushed {} -> {} with {} at ({:.2}, {:.2}), radius {:.2}, strength {:.2}: {} cells changed, max delta {:.5} in {:.0} ms",
            args.input.display(),
            args.out.display(),
            report.tool,
            stroke.x,
            stroke.y,
            stroke.radius,
            stroke.strength,
            report.changed_cells,
            report.max_delta,
            elapsed
        );
    }
    Ok(value)
}

fn yes_no(v: bool) -> &'static str {
    if v {
        "yes"
    } else {
        "no"
    }
}

fn cmd_maps(args: MapsArgs) -> Result<Value> {
    let hf = format::load(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let explicit = args.maps.is_some();
    let kinds: Vec<MapKind> = match &args.maps {
        None => vec![
            MapKind::Height,
            MapKind::Shaded,
            MapKind::Colour,
            MapKind::Flow,
            MapKind::Erosion,
            MapKind::Deposition,
            MapKind::Wetness,
        ],
        Some(list) => {
            let mut v = Vec::new();
            for name in list.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
                v.push(MapKind::parse(name).map_err(|e| anyhow!("{e}"))?);
            }
            if v.is_empty() {
                bail!("--maps is empty");
            }
            v
        }
    };
    std::fs::create_dir_all(&args.out_dir)
        .with_context(|| format!("cannot create directory {}", args.out_dir.display()))?;
    let started = Instant::now();
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    for kind in kinds {
        let needs_maps = matches!(
            kind,
            MapKind::Flow | MapKind::Erosion | MapKind::Deposition | MapKind::Wetness
        );
        if needs_maps && hf.maps.is_empty() {
            if explicit {
                bail!(
                    "map '{}' is not available: run hydraulic erosion first (it creates erosion, deposition, flow and wetness)",
                    kind.name()
                );
            }
            skipped.push(json!(kind.name()));
            continue;
        }
        let name = match kind {
            MapKind::Height => "heightmap.png",
            MapKind::Shaded => "shaded.png",
            MapKind::Colour => "colour.png",
            MapKind::Flow => "flow.png",
            MapKind::Erosion => "erosion.png",
            MapKind::Deposition => "deposition.png",
            MapKind::Wetness => "wetness.png",
        };
        let path = args.out_dir.join(name);
        maps::save_map_png(&hf, kind, &path, !args.grey).map_err(|e| anyhow!("{e}"))?;
        files.push(json!(path.display().to_string()));
    }
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = json!({
        "input": args.input.display().to_string(),
        "out_dir": args.out_dir.display().to_string(),
        "files": files,
        "skipped": skipped,
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Wrote {} map files to {} in {:.0} ms",
            files.len(),
            args.out_dir.display(),
            elapsed
        );
        for f in &files {
            println!("  {}", f.as_str().unwrap_or(""));
        }
        if !skipped.is_empty() {
            println!(
                "Skipped (run hydraulic erosion first): {}",
                skipped
                    .iter()
                    .filter_map(|v| v.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    Ok(value)
}

fn cmd_export(args: ExportArgs) -> Result<Value> {
    let hf = format::load(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let fmt = args.format.to_ascii_lowercase();
    let started = Instant::now();
    let mut stride_used: Option<usize> = None;
    let mut map_used: Option<String> = None;
    match fmt.as_str() {
        "png16" => maps::save_heightmap_png(&hf, &args.out).map_err(|e| anyhow!("{e}"))?,
        "png8" => {
            let kind = MapKind::parse(args.map.as_deref().unwrap_or("shaded"))
                .map_err(|e| anyhow!("{e}"))?;
            map_used = Some(kind.name().to_string());
            maps::save_map_png(&hf, kind, &args.out, !args.grey).map_err(|e| anyhow!("{e}"))?;
        }
        "raw16" => maps::save_raw16(&args.out, &hf).map_err(|e| anyhow!("{e}"))?,
        "raw32" => maps::save_raw32(&args.out, &hf).map_err(|e| anyhow!("{e}"))?,
        "obj" | "stl" => {
            let stride = args
                .stride
                .unwrap_or_else(|| mesh::mesh_stride(hf.width, hf.height, args.max_vertices));
            if stride == 0 {
                bail!("--stride must be at least 1");
            }
            stride_used = Some(stride);
            if fmt == "obj" {
                mesh::export_obj(&hf, &args.out, stride).map_err(|e| anyhow!("{e}"))?;
            } else {
                mesh::export_stl(&hf, &args.out, stride).map_err(|e| anyhow!("{e}"))?;
            }
        }
        other => {
            bail!("unknown export format '{other}' (choose png16, png8, raw16, raw32, obj, stl)")
        }
    }
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let bytes = std::fs::metadata(&args.out)?.len();
    let value = json!({
        "input": args.input.display().to_string(),
        "output": args.out.display().to_string(),
        "format": fmt,
        "map": map_used,
        "stride": stride_used,
        "bytes": bytes,
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Exported {} as {} ({} bytes) in {:.0} ms{}",
            args.input.display(),
            fmt,
            bytes,
            elapsed,
            stride_used
                .map(|s| format!(", stride {s}"))
                .unwrap_or_default()
        );
    }
    Ok(value)
}

fn cmd_render(args: RenderArgs) -> Result<Value> {
    let hf = format::load(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let mode = match args.mode.to_ascii_lowercase().as_str() {
        "colour" | "color" => terrane_render::RenderMode::Colour,
        "shaded" | "shade" | "clay" => terrane_render::RenderMode::Shaded,
        "wireframe" | "wire" => terrane_render::RenderMode::Wireframe,
        other => bail!("unknown render mode '{other}' (choose colour, shaded, wireframe)"),
    };
    let backend = match args.backend.to_ascii_lowercase().as_str() {
        "auto" => terrane_render::RenderBackend::Auto,
        "vulkan" | "vk" => terrane_render::RenderBackend::Vulkan,
        "gl" | "opengl" => terrane_render::RenderBackend::Gl,
        other => bail!("unknown render backend '{other}' (choose auto, vulkan, gl)"),
    };
    let opts = terrane_render::RenderOptions {
        width: args.width,
        height: args.height,
        mode,
        azimuth: args.azimuth,
        elevation: args.elevation,
        zoom: args.zoom,
        target_x: args.target_x,
        target_z: args.target_z,
        target_height: args.target_height,
        fov_deg: args.fov,
        sun_azimuth: args.sun_azimuth,
        sun_altitude: args.sun_altitude,
        exaggeration: args.exaggeration,
        show_water: !args.no_water,
        wire_stride: args.wire_stride,
        exposure: args.exposure,
        haze: args.haze,
        backend,
    };
    opts.validate().map_err(|e| anyhow!("{e}"))?;
    let started = Instant::now();
    let image = terrane_render::render_to_png(&hf, &opts, &args.out).map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = json!({
        "input": args.input.display().to_string(),
        "output": args.out.display().to_string(),
        "width": image.width,
        "height": image.height,
        "mode": format!("{:?}", opts.mode).to_lowercase(),
        "adapter": image.adapter,
        "backend": image.backend,
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Rendered {} -> {} ({}x{}, {:?}, {}) in {:.0} ms on {} [{}]",
            args.input.display(),
            args.out.display(),
            image.width,
            image.height,
            opts.mode,
            match opts.mode {
                terrane_render::RenderMode::Colour => "colour",
                terrane_render::RenderMode::Shaded => "shaded",
                terrane_render::RenderMode::Wireframe => "wireframe",
            },
            elapsed,
            image.adapter,
            image.backend
        );
    }
    Ok(value)
}

fn cmd_set_meta(args: SetMetaArgs) -> Result<Value> {
    let mut hf = format::load(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    if args.name.is_none()
        && args.world_size.is_none()
        && args.height_scale.is_none()
        && args.sea_level.is_none()
        && args.seed.is_none()
    {
        bail!("set at least one of --name, --world-size, --height-scale, --sea-level, --seed");
    }
    let meta_before = hf.meta.clone();
    if let Some(v) = &args.name {
        hf.meta.name = v.clone();
    }
    if let Some(v) = args.world_size {
        hf.meta.world_size_m = v;
    }
    if let Some(v) = args.height_scale {
        hf.meta.height_scale_m = v;
    }
    if let Some(v) = args.sea_level {
        hf.meta.sea_level_m = v;
    }
    if let Some(v) = args.seed {
        hf.meta.seed = v;
    }
    hf.meta.validate().map_err(|e| anyhow!("{e}"))?;
    hf.validate().map_err(|e| anyhow!("{e}"))?;
    let out = args.out.clone().unwrap_or_else(|| args.input.clone());
    format::save(&out, &hf).context("cannot save .terrane file")?;
    let value = json!({
        "output": out.display().to_string(),
        "before": meta_before,
        "meta": hf.meta,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Updated metadata in {}: name '{}', world {:.1} m, height scale {:.1} m, sea level {:.1} m, seed {}",
            out.display(),
            hf.meta.name,
            hf.meta.world_size_m,
            hf.meta.height_scale_m,
            hf.meta.sea_level_m,
            hf.meta.seed
        );
    }
    Ok(value)
}

fn cmd_presets(args: PresetsArgs) -> Result<Value> {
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
    let value = json!({
        "terrain_presets": list,
        "erosion_presets": presets::EROSION_PRESET_NAMES,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("Terrain presets:");
        for p in presets::list() {
            println!("  {:<10} {}", p.name, p.description);
        }
        println!(
            "Erosion presets: {}",
            presets::EROSION_PRESET_NAMES.join(", ")
        );
    }
    Ok(value)
}

fn json_to_cli_args(cmd: &str, obj: &Map<String, Value>) -> Result<Vec<String>> {
    let mut argv = vec!["terrane".to_string(), cmd.to_string()];
    for (key, value) in obj {
        if key == "cmd" || key == "action" || value.is_null() {
            continue;
        }
        if let Value::Bool(false) = value {
            continue;
        }
        let flag = format!("--{}", key.replace('_', "-"));
        match value {
            Value::Bool(true) => argv.push(flag),
            Value::String(s) => {
                argv.push(flag);
                argv.push(s.clone());
            }
            Value::Number(n) => {
                argv.push(flag);
                argv.push(n.to_string());
            }
            Value::Bool(false) | Value::Null => {}
            other => {
                argv.push(flag);
                argv.push(serde_json::to_string(other)?);
            }
        }
    }
    Ok(argv)
}

fn cmd_batch(args: BatchArgs) -> Result<Value> {
    let text = std::fs::read_to_string(&args.file)
        .with_context(|| format!("cannot read batch plan {}", args.file.display()))?;
    let plan: Value = serde_json::from_str(&text).context("batch plan must be valid JSON")?;
    let jobs = plan
        .get("jobs")
        .and_then(|j| j.as_array())
        .ok_or_else(|| anyhow!("batch plan needs a 'jobs' array"))?;
    let mut results = Vec::new();
    QUIET.store(true, Ordering::Relaxed);
    let mut batch_result: Result<()> = Ok(());
    for (i, job) in jobs.iter().enumerate() {
        let outcome = (|| -> Result<()> {
            let obj = job
                .as_object()
                .ok_or_else(|| anyhow!("batch job {i} must be a JSON object"))?;
            let cmd = obj
                .get("cmd")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("batch job {i} needs a string 'cmd'"))?;
            if cmd == "batch" || cmd == "mcp" {
                bail!("batch job {i}: '{cmd}' cannot be nested in a batch");
            }
            let mut argv = json_to_cli_args(cmd, obj)
                .with_context(|| format!("batch job {i} ('{cmd}') has invalid arguments"))?;
            if cmd == "graph" {
                let action = obj.get("action").and_then(|v| v.as_str()).ok_or_else(|| {
                    anyhow!("batch job {i} ('graph') needs 'action': 'validate' or 'run'")
                })?;
                argv.insert(2, action.to_string());
            }
            let cli = Cli::try_parse_from(&argv)
                .map_err(|e| anyhow!("batch job {i} ('{cmd}'): {}", e.to_string().trim()))?;
            let result = run(cli).with_context(|| format!("batch job {i} ('{cmd}') failed"))?;
            results.push(json!({
                "index": i,
                "cmd": cmd,
                "result": result.unwrap_or(Value::Null),
            }));
            Ok(())
        })();
        if let Err(e) = outcome {
            batch_result = Err(e);
            break;
        }
    }
    QUIET.store(false, Ordering::Relaxed);
    batch_result?;
    let value = json!({
        "file": args.file.display().to_string(),
        "count": results.len(),
        "jobs": results,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Ran {} batch jobs from {}",
            results.len(),
            args.file.display()
        );
        for r in &results {
            println!("  [{}] {}", r["index"], r["cmd"].as_str().unwrap_or(""));
        }
    }
    Ok(value)
}

fn run(cli: Cli) -> Result<Option<Value>> {
    match cli.command {
        Command::New(a) => Ok(Some(cmd_new(a)?)),
        Command::Gen(a) => Ok(Some(cmd_gen(a)?)),
        Command::Erode(a) => Ok(Some(cmd_erode(a)?)),
        Command::Thermal(a) => Ok(Some(cmd_thermal(a)?)),
        Command::Info(a) => Ok(Some(cmd_info(a)?)),
        Command::Maps(a) => Ok(Some(cmd_maps(a)?)),
        Command::Export(a) => Ok(Some(cmd_export(a)?)),
        Command::Render(a) => Ok(Some(cmd_render(a)?)),
        Command::SetMeta(a) => Ok(Some(cmd_set_meta(a)?)),
        Command::Presets(a) => Ok(Some(cmd_presets(a)?)),
        Command::Graph(a) => Ok(Some(match a.command {
            GraphCommand::Validate(v) => cmd_graph_validate(v)?,
            GraphCommand::Run(r) => cmd_graph_run(r)?,
        })),
        Command::Brush(a) => Ok(Some(cmd_brush(a)?)),
        Command::Batch(a) => Ok(Some(cmd_batch(a)?)),
        Command::Mcp => {
            terrane_mcp::serve_stdio().context("MCP server failed")?;
            Ok(None)
        }
    }
}

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
