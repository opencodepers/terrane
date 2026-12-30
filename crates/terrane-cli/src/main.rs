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
use terrane_core::interchange::{self, GeoRef, RasterFormat};
use terrane_core::maps::{self, MapKind};
use terrane_core::tile;
use terrane_core::{
    apply_auto_weights, apply_brush, apply_mask_op_sized, apply_plugin, bake_color,
    blend_generated_with_mask, carve_rivers_protected, carve_roads_protected, csg_mesh_objects,
    csg_terrain_heightfield, erode_hydraulic_masked, erode_thermal_masked, export_glb_scene,
    export_gltf_scene, export_material_maps, flatten_pads, format, generate, list_plugins,
    load_gltf_file, load_mask_png, load_obj_file, mesh, paint_mask, parse_river_path, presets,
    project_carve_protect_mask, project_protect_mask, strata_hardness, validate_plugin,
    AlbedoConfig, AlbedoKind, AlbedoLayer, BlendMode, BrushStroke, BrushTool, CoastalParams, CsgOp,
    CutFillMode, DebrisParams, ErosionParams, FluvialParams, GlacialParams, Heightfield, LayerMask,
    MaskCombine, MaskGenerator, MaskLayer, MaskOp, MaterialLayer, MeshObject, MeshObjectKind, Meta,
    NodeGraph, NormalConfig, PadSpec, Pipeline, PluginParams, ProcessParams, RiverSpec, RoadSpec,
    RoughnessConfig, SnowParams, SplatMap, Texture, TextureKind, TextureRef, ThermalParams,
    WindParams,
};

#[derive(Parser, Debug)]
#[command(
    name = "terrane",
    version,
    about = "Terrane: free, MIT, native terrain studio. Procedural heightfields, erosion, editable masks, splat maps, PNG textures, albedo colour layers, baked material channels, node graph, maps, meshes and offscreen renders."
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
    /// Import a heightfield from a 16-bit or 8-bit grayscale PNG or an uncompressed OpenEXR heightmap
    HeightmapImport(HeightmapImportArgs),
    /// Run hydraulic erosion on a .terrane file
    Erode(ErodeArgs),
    /// Run thermal erosion (talus relaxation)
    Thermal(ThermalArgs),
    /// Print information about a .terrane file
    Info(InfoArgs),
    /// Migrate a .terrane file (v1-v5) to the stable project schema v2
    Migrate(MigrateArgs),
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
    /// Generate, edit and export mask layers in a project
    Mask(MaskArgs),
    /// Assign material weights and export splat maps
    Splat(SplatArgs),
    /// Manage material layers: colour, roughness, textures, automatic weights and exports
    Material(MaterialArgs),
    /// Flatten and protect flat pads
    Pad(PadArgs),
    /// Import and list PNG textures in a project
    Texture(TextureArgs),
    /// Edit the albedo colour layer stack and material channels
    Albedo(AlbedoArgs),
    /// Carve and manage rivers in a project
    River(RiverArgs),
    /// Carve and manage roads in a project
    Road(RoadArgs),
    /// Place, list, move and remove mesh objects
    Object(ObjectArgs),
    /// Bake colour, roughness and normal maps at grid resolution
    Bake(BakeArgs),
    /// Run a JSON file of jobs
    Batch(BatchArgs),
    /// Run the built-in MCP server over stdio
    Mcp,
    /// List built-in terrain, erosion, prompt, river, road and object presets
    Presets(PresetsArgs),
    /// Turn a text description into a proposed heightmap plan (offline rules or a local model)
    Prompt(PromptArgs),
    /// Build, split, combine and render tiled terrain sets
    Tile(TileArgs),
    /// Run extended erosion and surface processes (fluvial, coastal, wind, glacial, snow, debris)
    Process(ProcessArgs),
    /// List, validate and run sandboxed WebAssembly plugin nodes
    Plugin(PluginArgs),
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
    /// Grayscale mask PNG that limits where the generated terrain applies
    #[arg(long)]
    mask_png: Option<PathBuf>,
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
    /// Mask layer name from the project, or a grayscale mask PNG
    #[arg(long)]
    mask: Option<String>,
    /// Protect stored rivers and roads from erosion (combined with --mask)
    #[arg(long)]
    protect: bool,
    /// Extra protection width around river and road corridors in metres
    #[arg(long, default_value_t = 0.0)]
    protect_margin_m: f32,
    /// Fade distance outside the protected corridors in metres
    #[arg(long, default_value_t = 12.0)]
    protect_feather_m: f32,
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
    /// Mask layer name from the project, or a grayscale mask PNG
    #[arg(long)]
    mask: Option<String>,
    /// Protect stored rivers and roads from thermal relaxation (combined with --mask)
    #[arg(long)]
    protect: bool,
    /// Extra protection width around river and road corridors in metres
    #[arg(long, default_value_t = 0.0)]
    protect_margin_m: f32,
    /// Fade distance outside the protected corridors in metres
    #[arg(long, default_value_t = 12.0)]
    protect_feather_m: f32,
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
struct MigrateArgs {
    /// Input .terrane file (v1-v7). Rewritten in place unless --out is given
    #[arg(long = "in")]
    input: PathBuf,
    /// Write the migrated file here instead of replacing the input
    #[arg(long)]
    out: Option<PathBuf>,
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
    /// Comma-separated maps: height,shaded,colour,normal,albedo,flow,erosion,deposition,wetness
    #[arg(long)]
    maps: Option<String>,
    /// Write derivative maps as 8-bit grayscale instead of colour ramps
    #[arg(long)]
    grey: bool,
    /// Normal map strength (0 flat, 1 physical, up to 16)
    #[arg(long, default_value_t = 1.0)]
    normal_strength: f32,
    /// Output format: png8 (default) or png16 for scalar maps
    #[arg(long, default_value = "png8")]
    format: String,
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
    /// Format: png16, png8, raw16, raw32, obj, stl, gltf, glb, exr16, exr32, tiff16, tiff32, geotiff16, geotiff32
    #[arg(long)]
    format: String,
    /// Map for png8, png16 and raster formats: height, shaded, colour, normal, albedo, flow, erosion, deposition, wetness, sediment
    #[arg(long)]
    map: Option<String>,
    /// GeoTIFF easting of the top-left pixel corner (metres, default 0)
    #[arg(long, default_value_t = 0.0)]
    origin_x: f64,
    /// GeoTIFF northing of the top-left pixel corner (metres, default 0)
    #[arg(long, default_value_t = 0.0)]
    origin_y: f64,
    /// GeoTIFF pixel size in metres (default world_size_m / width)
    #[arg(long)]
    pixel_size: Option<f64>,
    /// Mesh vertex stride (default automatic)
    #[arg(long)]
    stride: Option<usize>,
    /// Maximum grid vertices per side when picking an automatic mesh stride
    #[arg(long, default_value_t = 512)]
    max_vertices: usize,
    /// Write derivative png8 maps as grayscale
    #[arg(long)]
    grey: bool,
    /// Normal map strength for map normal (0 flat, 1 physical, up to 16)
    #[arg(long, default_value_t = 1.0)]
    normal_strength: f32,
    /// Do not include stored mesh objects in OBJ/STL exports
    #[arg(long)]
    no_objects: bool,
    /// Bake mask layers and splat weights into the height export as extra
    /// channels (EXR, TIFF and GeoTIFF). Single-plane formats (png16, png8,
    /// raw16, raw32) drop them and report the dropped layers in JSON.
    #[arg(long)]
    bake_layers: bool,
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
    /// Tool: raise, lower, smooth, flatten, erode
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
struct MaskArgs {
    #[command(subcommand)]
    command: MaskCommand,
}

#[derive(Subcommand, Debug)]
enum MaskCommand {
    /// Generate a mask layer from terrain, noise or an existing painted mask
    Generate(MaskGenerateArgs),
    /// Combine or filter mask layers
    Op(MaskOpArgs),
    /// Paint a soft dab into a mask layer
    Paint(MaskPaintArgs),
    /// Export a mask layer as an 8-bit grayscale PNG
    Export(MaskExportArgs),
    /// List mask layers in a project
    List(MaskListArgs),
}

#[derive(Args, Debug)]
struct MaskGenerateArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Name of the mask layer to create or replace
    #[arg(long)]
    name: String,
    /// Generator: slope, height, curvature, flow, wetness, noise, painted, protect
    #[arg(long)]
    kind: String,
    /// Slope lower angle in degrees
    #[arg(long)]
    min_deg: Option<f32>,
    /// Slope upper angle in degrees
    #[arg(long)]
    max_deg: Option<f32>,
    /// Height lower bound
    #[arg(long)]
    low: Option<f32>,
    /// Height upper bound
    #[arg(long)]
    high: Option<f32>,
    /// Curvature contrast
    #[arg(long)]
    strength: Option<f32>,
    /// Wetness blur radius in cells
    #[arg(long)]
    radius: Option<u32>,
    /// Noise seed
    #[arg(long)]
    seed: Option<u64>,
    /// Noise frequency
    #[arg(long)]
    frequency: Option<f32>,
    /// Noise octaves
    #[arg(long)]
    octaves: Option<u32>,
    /// Noise lacunarity
    #[arg(long)]
    lacunarity: Option<f32>,
    /// Noise gain
    #[arg(long)]
    gain: Option<f32>,
    /// Noise offset
    #[arg(long)]
    offset: Option<f32>,
    /// Source mask name for kind painted
    #[arg(long)]
    painted: Option<String>,
    /// Extra corridor width in metres for kind protect
    #[arg(long)]
    margin_m: Option<f32>,
    /// Fade distance outside the corridor in metres for kind protect
    #[arg(long)]
    feather_m: Option<f32>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaskOpArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Name of the result mask layer
    #[arg(long)]
    name: String,
    /// Operation: combine, invert, blur, erode, dilate, levels
    #[arg(long)]
    op: String,
    /// First input mask
    #[arg(long)]
    a: String,
    /// Second input mask (combine only)
    #[arg(long)]
    b: Option<String>,
    /// Combine mode: add, multiply, min, max, subtract, screen
    #[arg(long)]
    mode: Option<String>,
    /// Combine blend amount (0 to 1)
    #[arg(long)]
    amount: Option<f32>,
    /// Blur, erode or dilate radius in cells
    #[arg(long)]
    radius: Option<u32>,
    /// Levels input black point
    #[arg(long)]
    in_low: Option<f32>,
    /// Levels input white point
    #[arg(long)]
    in_high: Option<f32>,
    /// Levels gamma
    #[arg(long)]
    gamma: Option<f32>,
    /// Levels output black point
    #[arg(long)]
    out_low: Option<f32>,
    /// Levels output white point
    #[arg(long)]
    out_high: Option<f32>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaskPaintArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Mask layer name (created empty when missing)
    #[arg(long)]
    name: String,
    /// Center X in normalized coordinates
    #[arg(long, default_value_t = 0.5)]
    x: f32,
    /// Center Y in normalized coordinates
    #[arg(long, default_value_t = 0.5)]
    y: f32,
    /// Radius as a fraction of the tile
    #[arg(long, default_value_t = 0.15)]
    radius: f32,
    /// Strength (0 to 1)
    #[arg(long, default_value_t = 0.5)]
    strength: f32,
    /// Painted value (0 to 1, default 1)
    #[arg(long)]
    value: Option<f32>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaskExportArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Mask layer name
    #[arg(long)]
    name: String,
    /// Output 8-bit grayscale PNG
    #[arg(long)]
    out: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaskListArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct SplatArgs {
    #[command(subcommand)]
    command: SplatCommand,
}

#[derive(Subcommand, Debug)]
enum SplatCommand {
    /// Assign a material weight from a mask or a constant
    Assign(SplatAssignArgs),
    /// Paint a material weight dab
    Paint(SplatPaintArgs),
    /// Export each material plane and a combined preview as PNG
    Export(SplatExportArgs),
    /// List splat materials
    List(SplatListArgs),
}

#[derive(Args, Debug)]
struct SplatAssignArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Material name (added when missing)
    #[arg(long)]
    material: String,
    /// Mask layer that weights the assignment
    #[arg(long)]
    mask: Option<String>,
    /// Weight multiplier
    #[arg(long, default_value_t = 1.0)]
    weight: f32,
    /// Replace other materials where the mask is high instead of adding
    #[arg(long)]
    replace: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct SplatPaintArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Material name (added when missing)
    #[arg(long)]
    material: String,
    /// Center X in normalized coordinates
    #[arg(long, default_value_t = 0.5)]
    x: f32,
    /// Center Y in normalized coordinates
    #[arg(long, default_value_t = 0.5)]
    y: f32,
    /// Radius as a fraction of the tile
    #[arg(long, default_value_t = 0.15)]
    radius: f32,
    /// Strength (0 to 1)
    #[arg(long, default_value_t = 0.5)]
    strength: f32,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct SplatExportArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output directory
    #[arg(long)]
    out_dir: PathBuf,
    /// File name prefix
    #[arg(long, default_value = "splat")]
    prefix: String,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct SplatListArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct TextureArgs {
    #[command(subcommand)]
    command: TextureCommand,
}

#[derive(Subcommand, Debug)]
enum TextureCommand {
    /// Import a PNG as an albedo, roughness or normal texture
    Import(TextureImportArgs),
    /// List textures stored in a project
    List(TextureListArgs),
}

#[derive(Args, Debug)]
struct TextureImportArgs {
    /// Input .terrane project (positional or --in)
    input: Option<PathBuf>,
    /// PNG file to import (positional or --png)
    png: Option<PathBuf>,
    /// Input .terrane project
    #[arg(long = "in")]
    input_flag: Option<PathBuf>,
    /// PNG file to import
    #[arg(long = "png")]
    png_flag: Option<PathBuf>,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Texture name
    #[arg(long)]
    name: String,
    /// Texture kind: albedo, roughness, normal
    #[arg(long, default_value = "albedo")]
    kind: String,
    /// Replace an existing texture with the same name
    #[arg(long)]
    replace: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct TextureListArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct AlbedoArgs {
    #[command(subcommand)]
    command: AlbedoCommand,
}

#[derive(Subcommand, Debug)]
#[allow(clippy::large_enum_variant)]
enum AlbedoCommand {
    /// Add, replace or remove an albedo layer
    Layer(AlbedoLayerArgs),
    /// List albedo layers and material channel settings
    List(AlbedoListArgs),
    /// Set the roughness channel
    Roughness(AlbedoRoughnessArgs),
    /// Set the normal channel
    Normal(AlbedoNormalArgs),
    /// Remove all albedo layers (and optionally reset the channels)
    Clear(AlbedoClearArgs),
}

#[derive(Args, Debug)]
struct AlbedoLayerArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Layer name
    #[arg(long)]
    name: String,
    /// Layer kind: colour, slope, height, noise, splat-mask, texture
    #[arg(long)]
    kind: Option<String>,
    /// Remove the named layer instead of adding it
    #[arg(long)]
    remove: bool,
    /// sRGB colour as r,g,b in 0..1
    #[arg(long)]
    color: Option<String>,
    /// Noise colour at 0 as r,g,b in 0..1
    #[arg(long)]
    color_a: Option<String>,
    /// Noise colour at 1 as r,g,b in 0..1
    #[arg(long)]
    color_b: Option<String>,
    /// Slope lower angle in degrees
    #[arg(long)]
    min_deg: Option<f32>,
    /// Slope upper angle in degrees
    #[arg(long)]
    max_deg: Option<f32>,
    /// Height lower bound
    #[arg(long)]
    low: Option<f32>,
    /// Height upper bound
    #[arg(long)]
    high: Option<f32>,
    /// Splat material name for splat-mask layers
    #[arg(long)]
    material: Option<String>,
    /// Stored texture name for texture layers
    #[arg(long)]
    texture: Option<String>,
    /// Texture repeats across the tile
    #[arg(long)]
    tiling: Option<f32>,
    /// Extra texture zoom multiplier
    #[arg(long)]
    scale: Option<f32>,
    /// Texture rotation in degrees
    #[arg(long)]
    rotation: Option<f32>,
    /// Disable triplanar projection (use planar top projection)
    #[arg(long)]
    planar: bool,
    /// Noise frequency in cycles across the terrain
    #[arg(long)]
    frequency: Option<f32>,
    /// Noise octaves
    #[arg(long)]
    octaves: Option<u32>,
    /// Noise frequency multiplier per octave
    #[arg(long)]
    lacunarity: Option<f32>,
    /// Noise amplitude multiplier per octave
    #[arg(long)]
    gain: Option<f32>,
    /// Noise seed
    #[arg(long)]
    seed: Option<u64>,
    /// Layer opacity in 0..1
    #[arg(long)]
    opacity: Option<f32>,
    /// Blend mode: normal, multiply, add, screen, overlay
    #[arg(long)]
    blend: Option<String>,
    /// Mask layer that scales the layer opacity
    #[arg(long)]
    mask: Option<String>,
    /// Splat material whose weight scales the layer opacity
    #[arg(long)]
    splat_mask: Option<String>,
    /// Add the layer disabled
    #[arg(long)]
    disabled: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct AlbedoListArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct AlbedoRoughnessArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Constant roughness in 0..1
    #[arg(long)]
    base: Option<f32>,
    /// Roughness texture name
    #[arg(long)]
    texture: Option<String>,
    /// Remove the roughness texture
    #[arg(long)]
    clear_texture: bool,
    /// Strength of the texture deviation from 0.5
    #[arg(long)]
    strength: Option<f32>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct AlbedoNormalArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Normal texture name
    #[arg(long)]
    texture: Option<String>,
    /// Remove the normal texture
    #[arg(long)]
    clear_texture: bool,
    /// Normal strength in 0..4
    #[arg(long)]
    strength: Option<f32>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct AlbedoClearArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Also reset roughness and normal channels to defaults
    #[arg(long)]
    all: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct BakeArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output albedo (colour map) PNG
    #[arg(long)]
    out: PathBuf,
    /// Optional output roughness PNG
    #[arg(long)]
    roughness: Option<PathBuf>,
    /// Optional output normal map PNG
    #[arg(long)]
    normal: Option<PathBuf>,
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

#[derive(Args, Debug)]
struct PromptArgs {
    /// Description of the terrain, for example "snowy mountain ridge with a river valley"
    #[arg(long)]
    text: String,
    /// Seed for every procedural choice (default 7)
    #[arg(long)]
    seed: Option<u64>,
    /// Force offline keyword rules even when --model-endpoint is given
    #[arg(long)]
    offline: bool,
    /// Loopback OpenAI-compatible endpoint, for example http://127.0.0.1:8080/v1/chat/completions.
    /// The model is used only when this flag is given explicitly; endpoints are never read from the environment
    #[arg(long)]
    model_endpoint: Option<String>,
    /// Model name sent to the local server (only with --model-endpoint)
    #[arg(long)]
    model: Option<String>,
    /// Build and save the proposed project (requires --out)
    #[arg(long)]
    apply: bool,
    /// Output .terrane project path (only used with --apply)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Square grid size for --apply (default 512)
    #[arg(long, default_value_t = 512)]
    size: usize,
    /// Grid width for --apply (overrides --size)
    #[arg(long)]
    width: Option<usize>,
    /// Grid height for --apply (overrides --size)
    #[arg(long)]
    height: Option<usize>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct ProcessArgs {
    #[command(subcommand)]
    command: ProcessCommand,
}

#[derive(Subcommand, Debug)]
enum ProcessCommand {
    /// Stream-power fluvial erosion (D8 flow accumulation and incision)
    Fluvial(FluvialArgs),
    /// Coastal wave erosion with fetch, shoaling and shoreline attack
    Coastal(CoastalArgs),
    /// Wind (aeolian) erosion with downwind saltation
    Wind(WindArgs),
    /// Glacial erosion with ice discharge, abrasion, plucking and till
    Glacial(GlacialArgs),
    /// Snow accumulation with wind redistribution and avalanches
    Snow(SnowArgs),
    /// Debris flow with entrainment, yield strength and fan deposition
    Debris(DebrisArgs),
}

#[derive(Args, Debug)]
struct FluvialArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Mask layer name from the project, or a grayscale mask PNG
    #[arg(long)]
    mask: Option<String>,
    /// Protect stored rivers and roads from this process (combined with --mask)
    #[arg(long)]
    protect: bool,
    /// Extra protection width around river and road corridors in metres
    #[arg(long, default_value_t = 0.0)]
    protect_margin_m: f32,
    /// Fade distance outside the protected corridors in metres
    #[arg(long, default_value_t = 12.0)]
    protect_feather_m: f32,
    /// Iterations (flow routing and incision passes)
    #[arg(long, default_value_t = 16)]
    iterations: u32,
    /// Rainfall supply multiplier
    #[arg(long, default_value_t = 1.0)]
    precipitation: f32,
    /// Stream-power erodibility K
    #[arg(long, default_value_t = 0.04)]
    erodibility: f32,
    /// Drainage-area exponent m
    #[arg(long, default_value_t = 0.5)]
    m: f32,
    /// Slope exponent n
    #[arg(long, default_value_t = 1.0)]
    n: f32,
    /// Time step length
    #[arg(long, default_value_t = 1.0)]
    dt: f32,
    /// Fraction of detached material redeposited on low slopes
    #[arg(long, default_value_t = 0.25)]
    deposition_rate: f32,
    /// Maximum incision per cell per step
    #[arg(long, default_value_t = 0.02)]
    max_incision: f32,
    /// Seed (default: project metadata seed)
    #[arg(long)]
    seed: Option<u64>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct CoastalArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Mask layer name from the project, or a grayscale mask PNG
    #[arg(long)]
    mask: Option<String>,
    /// Protect stored rivers and roads from this process (combined with --mask)
    #[arg(long)]
    protect: bool,
    /// Extra protection width around river and road corridors in metres
    #[arg(long, default_value_t = 0.0)]
    protect_margin_m: f32,
    /// Fade distance outside the protected corridors in metres
    #[arg(long, default_value_t = 12.0)]
    protect_feather_m: f32,
    /// Iterations
    #[arg(long, default_value_t = 12)]
    iterations: u32,
    /// Sea level in normalized grid height (0 to 1)
    #[arg(long, default_value_t = 0.35)]
    sea_level: f32,
    /// Direction waves travel toward in degrees (0 is +x, 90 is +y)
    #[arg(long, default_value_t = 270.0)]
    wave_azimuth_deg: f32,
    /// Deep-water wave height in metres
    #[arg(long, default_value_t = 4.0)]
    wave_height_m: f32,
    /// Wave power multiplier
    #[arg(long, default_value_t = 0.6)]
    wave_power: f32,
    /// Maximum erosion per cell per step
    #[arg(long, default_value_t = 0.02)]
    max_erosion: f32,
    /// Seed (default: project metadata seed)
    #[arg(long)]
    seed: Option<u64>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct WindArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Mask layer name from the project, or a grayscale mask PNG
    #[arg(long)]
    mask: Option<String>,
    /// Protect stored rivers and roads from this process (combined with --mask)
    #[arg(long)]
    protect: bool,
    /// Extra protection width around river and road corridors in metres
    #[arg(long, default_value_t = 0.0)]
    protect_margin_m: f32,
    /// Fade distance outside the protected corridors in metres
    #[arg(long, default_value_t = 12.0)]
    protect_feather_m: f32,
    /// Iterations
    #[arg(long, default_value_t = 16)]
    iterations: u32,
    /// Direction the wind blows toward in degrees (0 is +x, 90 is +y)
    #[arg(long, default_value_t = 270.0)]
    wind_azimuth_deg: f32,
    /// Entrainment strength
    #[arg(long, default_value_t = 0.35)]
    strength: f32,
    /// Saltation jump length in cells
    #[arg(long, default_value_t = 2.5)]
    saltation_length: f32,
    /// Maximum erosion per cell per step
    #[arg(long, default_value_t = 0.015)]
    max_erosion: f32,
    /// Seed (default: project metadata seed)
    #[arg(long)]
    seed: Option<u64>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct GlacialArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Mask layer name from the project, or a grayscale mask PNG
    #[arg(long)]
    mask: Option<String>,
    /// Protect stored rivers and roads from this process (combined with --mask)
    #[arg(long)]
    protect: bool,
    /// Extra protection width around river and road corridors in metres
    #[arg(long, default_value_t = 0.0)]
    protect_margin_m: f32,
    /// Fade distance outside the protected corridors in metres
    #[arg(long, default_value_t = 12.0)]
    protect_feather_m: f32,
    /// Iterations
    #[arg(long, default_value_t = 16)]
    iterations: u32,
    /// Equilibrium line in normalized grid height (0 to 1)
    #[arg(long, default_value_t = 0.5)]
    snowline: f32,
    /// Accumulation multiplier above the snowline
    #[arg(long, default_value_t = 0.12)]
    accumulation_rate: f32,
    /// Abrasion coefficient
    #[arg(long, default_value_t = 0.5)]
    abrasion_rate: f32,
    /// Plucking coefficient
    #[arg(long, default_value_t = 0.25)]
    plucking_rate: f32,
    /// Maximum erosion per cell per step
    #[arg(long, default_value_t = 0.02)]
    max_erosion: f32,
    /// Seed (default: project metadata seed)
    #[arg(long)]
    seed: Option<u64>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct SnowArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Mask layer name from the project, or a grayscale mask PNG
    #[arg(long)]
    mask: Option<String>,
    /// Protect stored rivers and roads from this process (combined with --mask)
    #[arg(long)]
    protect: bool,
    /// Extra protection width around river and road corridors in metres
    #[arg(long, default_value_t = 0.0)]
    protect_margin_m: f32,
    /// Fade distance outside the protected corridors in metres
    #[arg(long, default_value_t = 12.0)]
    protect_feather_m: f32,
    /// Iterations
    #[arg(long, default_value_t = 10)]
    iterations: u32,
    /// Snowline in normalized grid height (0 to 1)
    #[arg(long, default_value_t = 0.45)]
    snowline: f32,
    /// Snowfall added above the snowline per step
    #[arg(long, default_value_t = 0.02)]
    snowfall: f32,
    /// Direction the wind blows toward in degrees (0 is +x, 90 is +y)
    #[arg(long, default_value_t = 270.0)]
    wind_azimuth_deg: f32,
    /// Fraction of snow redistributed by wind on exposed cells per step
    #[arg(long, default_value_t = 0.2)]
    wind_strength: f32,
    /// Avalanche release angle in degrees
    #[arg(long, default_value_t = 38.0)]
    avalanche_angle_deg: f32,
    /// Seed (default: project metadata seed)
    #[arg(long)]
    seed: Option<u64>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct DebrisArgs {
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Mask layer name from the project, or a grayscale mask PNG
    #[arg(long)]
    mask: Option<String>,
    /// Protect stored rivers and roads from this process (combined with --mask)
    #[arg(long)]
    protect: bool,
    /// Extra protection width around river and road corridors in metres
    #[arg(long, default_value_t = 0.0)]
    protect_margin_m: f32,
    /// Fade distance outside the protected corridors in metres
    #[arg(long, default_value_t = 12.0)]
    protect_feather_m: f32,
    /// Iterations
    #[arg(long, default_value_t = 16)]
    iterations: u32,
    /// Slope angle in degrees that starts entrainment
    #[arg(long, default_value_t = 32.0)]
    initiation_angle_deg: f32,
    /// Slope angle in degrees below which material comes to rest
    #[arg(long, default_value_t = 12.0)]
    deposition_angle_deg: f32,
    /// Yield strength in 0..1; raises the effective stopping angle
    #[arg(long, default_value_t = 0.3)]
    yield_strength: f32,
    /// Fraction of available material that may move per step
    #[arg(long, default_value_t = 0.35)]
    flow_rate: f32,
    /// Entrainment strength
    #[arg(long, default_value_t = 0.6)]
    entrainment: f32,
    /// Deposition fraction on slopes above the stopping angle
    #[arg(long, default_value_t = 0.35)]
    deposition_rate: f32,
    /// Maximum entrainment per cell per step
    #[arg(long, default_value_t = 0.02)]
    max_entrainment: f32,
    /// Seed (default: project metadata seed)
    #[arg(long)]
    seed: Option<u64>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct PluginArgs {
    #[command(subcommand)]
    command: PluginCommand,
}

#[derive(Subcommand, Debug)]
enum PluginCommand {
    /// List and validate .wasm plugins in a folder
    List(PluginListArgs),
    /// Validate one plugin file
    Validate(PluginValidateArgs),
    /// Run a plugin on a .terrane heightfield
    Run(PluginRunArgs),
}

#[derive(Args, Debug)]
struct PluginListArgs {
    /// Folder to scan for .wasm plugins
    #[arg(long, default_value = "examples/plugins")]
    dir: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct PluginValidateArgs {
    /// Plugin .wasm or .wat file
    plugin: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct PluginRunArgs {
    /// Plugin .wasm or .wat file
    #[arg(long)]
    plugin: PathBuf,
    /// Input .terrane file
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Seed passed to the plugin (default: project metadata seed)
    #[arg(long)]
    seed: Option<u64>,
    /// Primary strength parameter
    #[arg(long, default_value_t = 1.0)]
    strength: f32,
    /// Spatial frequency parameter
    #[arg(long, default_value_t = 0.05)]
    frequency: f32,
    /// Free auxiliary parameter A
    #[arg(long, default_value_t = 0.0)]
    aux_a: f32,
    /// Free auxiliary parameter B
    #[arg(long, default_value_t = 0.0)]
    aux_b: f32,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct TileArgs {
    #[command(subcommand)]
    command: TileCommand,
}

#[derive(Subcommand, Debug)]
enum TileCommand {
    /// Build a seamless tile set from a generator pipeline
    Build(TileBuildArgs),
    /// Split a .terrane project into tiles
    Split(TileSplitArgs),
    /// Combine a tile set into one .terrane project
    Combine(TileCombineArgs),
    /// Render a tile set to PNGs with resume, jobs and optional mosaic
    Render(TileRenderArgs),
}

#[derive(Args, Debug)]
struct TileBuildArgs {
    /// Output folder for tiles and tiles.json
    #[arg(long)]
    out_dir: PathBuf,
    /// File name prefix for tile files (default tile)
    #[arg(long)]
    prefix: Option<String>,
    /// Number of tile columns
    #[arg(long, default_value_t = 2)]
    cols: usize,
    /// Number of tile rows
    #[arg(long, default_value_t = 2)]
    rows: usize,
    /// Square tile size in samples
    #[arg(long, default_value_t = 512)]
    tile_size: usize,
    /// Tile width in samples (overrides --tile-size)
    #[arg(long)]
    tile_width: Option<usize>,
    /// Tile height in samples (overrides --tile-size)
    #[arg(long)]
    tile_height: Option<usize>,
    /// Generator: fbm, ridged, billow, domain_warp, island, terraces, gradient
    #[arg(long, default_value = "fbm")]
    generator: String,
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
    /// Base frequency in cycles across the whole world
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
struct TileSplitArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output folder for tiles and tiles.json
    #[arg(long)]
    out_dir: PathBuf,
    /// Number of tile columns
    #[arg(long, default_value_t = 2)]
    cols: usize,
    /// Number of tile rows
    #[arg(long, default_value_t = 2)]
    rows: usize,
    /// File name prefix for tile files (default tile)
    #[arg(long)]
    prefix: Option<String>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct TileCombineArgs {
    /// Folder with tiles.json and tile files
    #[arg(long)]
    in_dir: PathBuf,
    /// Output .terrane project
    #[arg(long)]
    out: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct TileRenderArgs {
    /// Folder with tiles.json and tile files
    #[arg(long)]
    in_dir: PathBuf,
    /// Output folder for PNG files and render-manifest.json
    #[arg(long)]
    out_dir: PathBuf,
    /// Output width per tile in pixels
    #[arg(long, default_value_t = 1280)]
    width: u32,
    /// Output height per tile in pixels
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
    /// Zoom (1 fits the tile, 2.5 is a close-up)
    #[arg(long, default_value_t = 1.0)]
    zoom: f32,
    /// Target X within the tile (0 to 1)
    #[arg(long, default_value_t = 0.5)]
    target_x: f32,
    /// Target Z within the tile (0 to 1)
    #[arg(long, default_value_t = 0.5)]
    target_z: f32,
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
    /// Exposure multiplier
    #[arg(long, default_value_t = 1.0)]
    exposure: f32,
    /// Haze (0 to 1)
    #[arg(long, default_value_t = 0.35)]
    haze: f32,
    /// Backend: auto, vulkan, gl
    #[arg(long, default_value = "auto")]
    backend: String,
    /// Worker threads (1 renders sequentially in the calling thread)
    #[arg(long, default_value_t = 1)]
    jobs: usize,
    /// Re-render tiles even when their PNG already exists
    #[arg(long)]
    force: bool,
    /// Optional stitched mosaic PNG of all rendered tiles
    #[arg(long)]
    mosaic: Option<PathBuf>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct RiverArgs {
    #[command(subcommand)]
    command: RiverCommand,
}

#[derive(Subcommand, Debug)]
enum RiverCommand {
    /// Carve a river into the heightfield and store its spec
    Carve(RiverCarveArgs),
    /// List stored rivers
    List(ProjectListArgs),
    /// Remove a stored river (terrain stays carved)
    Remove(PathNameArgs),
}

#[derive(Args, Debug)]
struct RiverCarveArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// River name (replaces a stored river with the same name)
    #[arg(long)]
    name: String,
    /// Path polyline: "x,y;x,y" pairs, whitespace separated pairs, or JSON [[x,y],...]
    #[arg(long, conflicts_with = "path_file")]
    points: Option<String>,
    /// Import a path file: JSON [[x,y],...], GeoJSON LineString or CSV x,y lines
    #[arg(long, conflicts_with = "points")]
    path_file: Option<PathBuf>,
    /// Full channel width in metres
    #[arg(long)]
    width: f32,
    /// Carve depth in metres
    #[arg(long)]
    depth: f32,
    /// Per-point width profile in metres: comma-separated values, one per path point
    #[arg(long)]
    width_profile: Option<String>,
    /// Per-point depth profile in metres: comma-separated values, one per path point
    #[arg(long)]
    depth_profile: Option<String>,
    /// Protection corridor margin in metres added to pads, roads, rivers and the painted protect mask
    #[arg(long, default_value_t = 0.0)]
    protect_margin_m: f32,
    /// Protection fade distance in metres
    #[arg(long, default_value_t = 12.0)]
    protect_feather_m: f32,
    /// Disable protection from pads, painted protect mask and existing roads while carving
    #[arg(long)]
    no_protect: bool,
    /// Downstream bed grade in metres per metre
    #[arg(long, default_value_t = 0.01)]
    bed_slope: f32,
    /// Meander lateral amplitude in metres
    #[arg(long, default_value_t = 0.0)]
    meander: f32,
    /// Meander cycles per 1000 m
    #[arg(long, default_value_t = 2.0)]
    meander_frequency: f32,
    /// Meander noise seed
    #[arg(long, default_value_t = 1)]
    meander_seed: u64,
    /// Bank blend width outside the channel in metres
    #[arg(long, default_value_t = 25.0)]
    bank_falloff: f32,
    /// Flow-aligned bed ripple strength in 0..1
    #[arg(long, default_value_t = 0.5)]
    flow_detail: f32,
    /// Add or replace this carved-river mask layer (omit for no mask)
    #[arg(long)]
    mask: Option<String>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct RoadArgs {
    #[command(subcommand)]
    command: RoadCommand,
}

#[derive(Subcommand, Debug)]
enum RoadCommand {
    /// Carve a road into the heightfield and store its spec
    Carve(RoadCarveArgs),
    /// List stored roads
    List(ProjectListArgs),
    /// Remove a stored road (terrain stays carved)
    Remove(PathNameArgs),
}

#[derive(Args, Debug)]
struct RoadCarveArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Road name (replaces a stored road with the same name)
    #[arg(long)]
    name: String,
    /// Path polyline: "x,y;x,y" pairs, whitespace separated pairs, or JSON [[x,y],...]
    #[arg(long)]
    points: String,
    /// Road surface width in metres
    #[arg(long)]
    width: f32,
    /// Shoulder blend width in metres
    #[arg(long, default_value_t = 6.0)]
    shoulder: f32,
    /// Cut and fill mode: cut, fill or both
    #[arg(long, default_value = "both")]
    mode: String,
    /// Maximum cut slope (rise per run)
    #[arg(long, default_value_t = 1.0)]
    max_cut_slope: f32,
    /// Maximum fill slope (rise per run)
    #[arg(long, default_value_t = 1.0)]
    max_fill_slope: f32,
    /// Road crown height at the centre in metres
    #[arg(long, default_value_t = 0.08)]
    crown: f32,
    /// Path profile smoothing distance in metres (0 disables)
    #[arg(long, default_value_t = 30.0)]
    smoothing: f32,
    /// Add or replace this road mask layer (omit for no mask)
    #[arg(long)]
    mask: Option<String>,
    /// Protection corridor margin in metres added to pads, rivers and the painted protect mask
    #[arg(long, default_value_t = 0.0)]
    protect_margin_m: f32,
    /// Protection fade distance in metres
    #[arg(long, default_value_t = 12.0)]
    protect_feather_m: f32,
    /// Disable protection from pads, painted protect mask and existing rivers while carving
    #[arg(long)]
    no_protect: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct ProjectListArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct PathNameArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Name of the item to remove or update
    #[arg(long)]
    name: String,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct ObjectArgs {
    #[command(subcommand)]
    command: ObjectCommand,
}

#[derive(Subcommand, Debug)]
enum ObjectCommand {
    /// Add a primitives or imported OBJ mesh object
    Add(ObjectAddArgs),
    /// List stored mesh objects
    List(ProjectListArgs),
    /// Move or change transform fields of a stored object
    Move(ObjectMoveArgs),
    /// Remove a stored object
    Remove(PathNameArgs),
    /// Duplicate a stored object under a new name
    Duplicate(ObjectDuplicateArgs),
    /// Apply CSG union, subtract or intersect to mesh objects or the terrain
    Csg(ObjectCsgArgs),
}

#[derive(Args, Debug)]
struct ObjectAddArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Unique object name
    #[arg(long)]
    name: String,
    /// Kind: box, cylinder, cone, obj, stl or gltf
    #[arg(long)]
    kind: String,
    /// Position on the tile as "x,y" in normalized 0..=1 coordinates
    #[arg(long)]
    position: String,
    /// Box width in metres
    #[arg(long)]
    width: Option<f32>,
    /// Box depth in metres
    #[arg(long)]
    depth: Option<f32>,
    /// Box, cylinder or cone height in metres
    #[arg(long)]
    height: Option<f32>,
    /// Cylinder or cone radius in metres
    #[arg(long)]
    radius: Option<f32>,
    /// Cylinder or cone radial segments (default 16)
    #[arg(long)]
    segments: Option<u32>,
    /// Wavefront OBJ file to import (for kind obj)
    #[arg(long)]
    obj: Option<PathBuf>,
    /// Binary or ASCII STL file to import (for kind stl)
    #[arg(long)]
    stl: Option<PathBuf>,
    /// glTF 2.0 (.gltf) or GLB (.glb) file to import (for kind gltf or glb)
    #[arg(long)]
    gltf: Option<PathBuf>,
    /// Yaw rotation around Y in degrees
    #[arg(long, default_value_t = 0.0)]
    rotation: f32,
    /// Pitch rotation around X in degrees
    #[arg(long, default_value_t = 0.0)]
    rotation_x: f32,
    /// Roll rotation around Z in degrees
    #[arg(long, default_value_t = 0.0)]
    rotation_z: f32,
    /// Uniform scale multiplier
    #[arg(long, default_value_t = 1.0)]
    scale: f32,
    /// Extra local X scale multiplier
    #[arg(long, default_value_t = 1.0)]
    scale_x: f32,
    /// Extra local Y scale multiplier
    #[arg(long, default_value_t = 1.0)]
    scale_y: f32,
    /// Extra local Z scale multiplier
    #[arg(long, default_value_t = 1.0)]
    scale_z: f32,
    /// Vertical offset in metres after snapping
    #[arg(long, default_value_t = 0.0)]
    offset: f32,
    /// Keep the base at y = 0 instead of snapping to the terrain
    #[arg(long)]
    no_snap: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct ObjectMoveArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Object name
    #[arg(long)]
    name: String,
    /// New position as "x,y" in normalized 0..=1 coordinates
    #[arg(long)]
    position: Option<String>,
    /// New yaw rotation around Y in degrees
    #[arg(long)]
    rotation: Option<f32>,
    /// New pitch rotation around X in degrees
    #[arg(long)]
    rotation_x: Option<f32>,
    /// New roll rotation around Z in degrees
    #[arg(long)]
    rotation_z: Option<f32>,
    /// New uniform scale multiplier
    #[arg(long)]
    scale: Option<f32>,
    /// New local X scale multiplier
    #[arg(long)]
    scale_x: Option<f32>,
    /// New local Y scale multiplier
    #[arg(long)]
    scale_y: Option<f32>,
    /// New local Z scale multiplier
    #[arg(long)]
    scale_z: Option<f32>,
    /// New vertical offset in metres after snapping
    #[arg(long)]
    offset: Option<f32>,
    /// Snap the base to the terrain
    #[arg(long, conflicts_with = "no_snap")]
    snap: bool,
    /// Do not snap the base to the terrain
    #[arg(long, conflicts_with = "snap")]
    no_snap: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct ObjectDuplicateArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Name of the object to copy
    #[arg(long)]
    name: String,
    /// Name for the copy (default: NAME_copy, with a numeric suffix if taken)
    #[arg(long)]
    new_name: Option<String>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct ObjectCsgArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Operation: union, subtract or intersect
    #[arg(long)]
    op: String,
    /// First mesh object name
    #[arg(long)]
    a: String,
    /// Second mesh object name, or "terrain" to combine with the heightfield
    #[arg(long)]
    b: String,
    /// Name for a mesh-to-mesh result (default: A_op_B)
    #[arg(long)]
    name: Option<String>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaterialArgs {
    #[command(subcommand)]
    command: MaterialCommand,
}

#[derive(Subcommand, Debug)]
enum MaterialCommand {
    /// List material layers with colour, roughness, textures, mute flag and rules
    List(MaterialListArgs),
    /// Add a material layer and its weight plane
    Add(MaterialLayerNameArgs),
    /// Remove a material layer and its weight plane
    Remove(MaterialLayerNameArgs),
    /// Move a material layer up, down or to an index
    Move(MaterialMoveArgs),
    /// Mute or unmute a material layer
    Mute(MaterialMuteArgs),
    /// Attach or clear a stored colour, roughness or normal texture on a layer
    Texture(MaterialTextureArgs),
    /// Generate weights automatically from slope, height and curvature rules
    Auto(MaterialAutoArgs),
    /// Paint a soft dab into a material weight plane
    Paint(MaterialPaintArgs),
    /// Export weight maps, packed RGBA splat maps, albedo, roughness and combined normal
    Export(MaterialExportArgs),
}

#[derive(Args, Debug)]
struct MaterialListArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaterialLayerNameArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Material layer name
    #[arg(long)]
    name: String,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaterialAutoArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaterialMoveArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Material layer name
    #[arg(long)]
    name: String,
    /// Target index (0 is the first layer)
    #[arg(long, conflicts_with_all = ["up", "down"])]
    to: Option<usize>,
    /// Move one position towards the front
    #[arg(long, conflicts_with_all = ["to", "down"])]
    up: bool,
    /// Move one position towards the back
    #[arg(long, conflicts_with_all = ["to", "up"])]
    down: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaterialMuteArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Material layer name
    #[arg(long)]
    name: String,
    /// Mute the layer (default when neither flag is given)
    #[arg(long, conflicts_with = "unmute")]
    muted: bool,
    /// Unmute the layer
    #[arg(long, conflicts_with = "muted")]
    unmute: bool,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaterialTextureArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Material layer name
    #[arg(long)]
    name: String,
    /// Texture channel: albedo, roughness or normal
    #[arg(long)]
    kind: String,
    /// Stored texture name, or "-" to clear the channel
    #[arg(long, allow_hyphen_values = true)]
    texture: String,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaterialPaintArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Material layer name
    #[arg(long)]
    name: String,
    /// Center X in normalized coordinates
    #[arg(long, default_value_t = 0.5)]
    x: f32,
    /// Center Y in normalized coordinates
    #[arg(long, default_value_t = 0.5)]
    y: f32,
    /// Radius as a fraction of the tile
    #[arg(long, default_value_t = 0.15)]
    radius: f32,
    /// Strength (0 to 1)
    #[arg(long, default_value_t = 0.5)]
    strength: f32,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct MaterialExportArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output directory
    #[arg(long)]
    out_dir: PathBuf,
    /// File name prefix
    #[arg(long, default_value = "material")]
    prefix: String,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct PadArgs {
    #[command(subcommand)]
    command: PadCommand,
}

#[derive(Subcommand, Debug)]
enum PadCommand {
    /// Flatten a circular pad into the terrain and protect it from erosion and carving
    Add(PadAddArgs),
    /// List stored flat pads
    List(PadListArgs),
    /// Remove a stored pad (terrain stays flattened)
    Remove(PadRemoveArgs),
}

#[derive(Args, Debug)]
struct PadAddArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Pad name (an existing pad with this name is replaced)
    #[arg(long)]
    name: String,
    /// Centre X in normalized coordinates
    #[arg(long)]
    x: f32,
    /// Centre Y in normalized coordinates
    #[arg(long)]
    y: f32,
    /// Flat radius in metres
    #[arg(long)]
    radius_m: f32,
    /// Blend falloff outside the flat radius in metres
    #[arg(long, default_value_t = 10.0)]
    falloff_m: f32,
    /// Absolute target height in metres (default: terrain height at the centre)
    #[arg(long)]
    height_m: Option<f32>,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct PadListArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Print JSON
    #[arg(long)]
    json: bool,
}

#[derive(Args, Debug)]
struct PadRemoveArgs {
    /// Input .terrane project
    #[arg(long = "in")]
    input: PathBuf,
    /// Output .terrane project (default: overwrite input)
    #[arg(long)]
    out: Option<PathBuf>,
    /// Pad name
    #[arg(long)]
    name: String,
    /// Print JSON
    #[arg(long)]
    json: bool,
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

fn save_project_report(project: &format::Project, out: &Path, extra: Value) -> Result<Value> {
    format::save_project(out, project).context("cannot save .terrane file")?;
    let hf = &project.heightfield;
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
    obj.insert("masks".into(), json!(project.masks.len()));
    obj.insert(
        "splat_materials".into(),
        json!(project.splat.as_ref().map_or(0, |s| s.materials.len())),
    );
    if let Value::Object(m) = extra {
        for (k, v) in m {
            obj.insert(k, v);
        }
    }
    Ok(Value::Object(obj))
}

fn resolve_mask(project: &format::Project, arg: &str) -> Result<Vec<f32>> {
    let path = Path::new(arg);
    let is_png = path
        .extension()
        .map(|e| e.eq_ignore_ascii_case("png"))
        .unwrap_or(false);
    if is_png || path.is_file() {
        let mask = load_mask_png(
            path,
            project.heightfield.width,
            project.heightfield.height,
            "mask",
        )
        .with_context(|| format!("cannot load mask PNG {arg}"))?;
        Ok(mask.data)
    } else {
        let mask = MaskLayer::find(&project.masks, arg).map_err(|e| anyhow!("{e}"))?;
        Ok(mask.data.clone())
    }
}

#[derive(Args, Debug)]
struct HeightmapImportArgs {
    /// Heightfield file: 16-bit or 8-bit grayscale PNG, or uncompressed OpenEXR heightmap (EXR half or float)
    #[arg(long)]
    file: PathBuf,
    /// Output .terrane file
    #[arg(long)]
    out: PathBuf,
    /// Terrain name (default: output file stem)
    #[arg(long)]
    name: Option<String>,
    /// World size in metres (default 4096)
    #[arg(long)]
    world_size: Option<f32>,
    /// Height scale in metres (default 800)
    #[arg(long)]
    height_scale: Option<f32>,
    /// Sea level in metres (default 0)
    #[arg(long)]
    sea_level: Option<f32>,
    /// Seed stored in project metadata (default 1)
    #[arg(long)]
    seed: Option<u64>,
    /// Print JSON
    #[arg(long)]
    json: bool,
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

fn cmd_heightmap_import(args: HeightmapImportArgs) -> Result<Value> {
    let started = Instant::now();
    let bytes = std::fs::read(&args.file)
        .with_context(|| format!("cannot read heightfield {}", args.file.display()))?;
    let format_name = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "png"
    } else {
        "exr"
    };
    let mut hf = interchange::import_heightfield(&args.file).map_err(|e| anyhow!("{e}"))?;
    hf.meta.name = args.name.clone().unwrap_or_else(|| file_stem(&args.out));
    hf.meta.world_size_m = args.world_size.unwrap_or(4096.0);
    hf.meta.height_scale_m = args.height_scale.unwrap_or(800.0);
    hf.meta.sea_level_m = args.sea_level.unwrap_or(0.0);
    hf.meta.seed = args.seed.unwrap_or(1);
    hf.meta.validate().map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = save_report(
        &hf,
        &args.out,
        json!({
            "source": args.file.display().to_string(),
            "format": format_name,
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
            "Imported {} heightfield {} -> {} ({}x{}, {} bytes) in {:.0} ms",
            format_name.to_ascii_uppercase(),
            args.file.display(),
            args.out.display(),
            hf.width,
            hf.height,
            value["size_bytes"],
            elapsed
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
    if let Some(path) = &args.mask_png {
        let mask = load_mask_png(path, hf.width, hf.height, "gen")
            .with_context(|| format!("cannot load mask PNG {}", path.display()))?;
        blend_generated_with_mask(&mut hf, &mask.data).map_err(|e| anyhow!("{e}"))?;
    }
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
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let mask = protected_mask(
        &project,
        &args.mask,
        args.protect,
        args.protect_margin_m,
        args.protect_feather_m,
    )?;
    let seed = args.seed.unwrap_or(project.heightfield.meta.seed);
    let default = if let Some(preset) = &args.preset {
        presets::erosion_preset(preset, seed).map_err(|e| anyhow!("{e}"))?
    } else {
        ErosionParams {
            seed,
            ..ErosionParams::default()
        }
    };
    let mut m = Map::new();
    m.insert("seed".into(), json!(seed));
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
    let report = erode_hydraulic_masked(&mut project.heightfield, &params, mask.as_deref())
        .map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = save_project_report(
        &project,
        &args.out,
        json!({
            "erosion": report,
            "params": params,
            "preset": args.preset,
            "mask": args.mask,
            "protect": args.protect,
            "protect_margin_m": args.protect_margin_m,
            "protect_feather_m": args.protect_feather_m,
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
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let mask = protected_mask(
        &project,
        &args.mask,
        args.protect,
        args.protect_margin_m,
        args.protect_feather_m,
    )?;
    let params = ThermalParams {
        talus_angle_deg: args.talus,
        iterations: args.iterations,
        rate: args.rate,
    };
    params.validate().map_err(|e| anyhow!("{e}"))?;
    let hardness = if let Some(path) = &args.hardness {
        Some(
            maps::load_hardness_png(path, project.heightfield.width, project.heightfield.height)
                .with_context(|| format!("cannot load hardness map {}", path.display()))?,
        )
    } else if let Some(layers) = args.strata {
        Some(
            strata_hardness(
                &project.heightfield,
                layers,
                project.heightfield.meta.seed.wrapping_add(41),
            )
            .map_err(|e| anyhow!("{e}"))?,
        )
    } else {
        None
    };
    let started = Instant::now();
    let report = erode_thermal_masked(
        &mut project.heightfield,
        &params,
        hardness.as_deref(),
        mask.as_deref(),
    )
    .map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = save_project_report(
        &project,
        &args.out,
        json!({
            "thermal": report,
            "params": params,
            "mask": args.mask,
            "protect": args.protect,
            "protect_margin_m": args.protect_margin_m,
            "protect_feather_m": args.protect_feather_m,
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

fn cmd_migrate(args: MigrateArgs) -> Result<Value> {
    let report = format::migrate_file(&args.input, args.out.as_deref())
        .with_context(|| format!("cannot migrate {}", args.input.display()))?;
    let output = args.out.clone().unwrap_or_else(|| args.input.clone());
    let value = json!({
        "input": args.input.display().to_string(),
        "output": output.display().to_string(),
        "migration": report,
    });
    if print_enabled() {
        if args.json {
            println!("{}", serde_json::to_string_pretty(&value)?);
        } else if report.migrated {
            println!(
                "Migrated {} from .terrane v{} to v{} (project schema v{})",
                output.display(),
                report.from_version,
                report.to_version,
                report.to_schema
            );
        } else {
            println!(
                "{} is already .terrane v{} (project schema v{})",
                output.display(),
                report.to_version,
                report.to_schema
            );
        }
    }
    Ok(value)
}

fn cmd_info(args: InfoArgs) -> Result<Value> {
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let hf = &project.heightfield;
    let stats = hf.stats();
    let size = std::fs::metadata(&args.input)?.len();
    let (format_version, header_value) = format::read_header(&args.input)?;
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
                "scalar": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Scalar { .. })).count(),
                "mask": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Mask { .. })).count(),
                "mask_generator": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::MaskGenerator { .. })).count(),
                "mask_operation": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::MaskOperation { .. })).count(),
                "output": g.nodes.iter().filter(|n| matches!(n.kind, terrane_core::NodeKind::Output)).count(),
            }
        })
    });
    let value = json!({
        "input": args.input.display().to_string(),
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
        "masks": project.masks.iter().map(|m| {
            let min = m.data.iter().copied().fold(f32::INFINITY, f32::min);
            let max = m.data.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let mean = if m.data.is_empty() { 0.0 } else {
                m.data.iter().map(|&v| v as f64).sum::<f64>() as f32 / m.data.len() as f32
            };
            json!({"name": m.name, "min": min, "max": max, "mean": mean})
        }).collect::<Vec<_>>(),
        "splat": project.splat.as_ref().map(|s| json!({"materials": s.materials})),
        "materials": material_layers_json(&project),
        "pads": project.pads.iter().map(pad_summary).collect::<Vec<_>>(),
        "textures": texture_summary(&project),
        "albedo": {
            "layers": albedo_layers_json(&project.albedo),
            "roughness": {"base": project.albedo.roughness.base, "texture": texture_ref_json(&project.albedo.roughness.texture), "strength": project.albedo.roughness.strength},
            "normal": {"texture": texture_ref_json(&project.albedo.normal.texture), "strength": project.albedo.normal.strength},
        },
        "rivers": project.rivers.iter().map(river_summary).collect::<Vec<_>>(),
        "roads": project.roads.iter().map(road_summary).collect::<Vec<_>>(),
        "objects": project.objects.iter().map(object_summary).collect::<Vec<_>>(),
        "graph": graph,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("File:       {}", args.input.display());
        match schema_version {
            Some(v) => println!("Format:     .terrane v{format_version} (project schema v{v})"),
            None => println!(
                "Format:     .terrane v{format_version} (older project; migrates to schema v2 on save)"
            ),
        }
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
            "Maps:       erosion {}, deposition {}, flow {}, wetness {}, sediment {}",
            yes_no(!hf.maps.erosion.is_empty()),
            yes_no(!hf.maps.deposition.is_empty()),
            yes_no(!hf.maps.flow.is_empty()),
            yes_no(!hf.maps.wetness.is_empty()),
            yes_no(!hf.maps.sediment.is_empty())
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
        if project.masks.is_empty() {
            println!("Masks:      none");
        } else {
            println!(
                "Masks:      {}",
                project
                    .masks
                    .iter()
                    .map(|m| m.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        match &project.splat {
            Some(s) => println!(
                "Splat:      {} materials ({})",
                s.materials.len(),
                s.materials.join(", ")
            ),
            None => println!("Splat:      none"),
        }
        if project.materials.is_empty() {
            println!("Materials:  none");
        } else {
            println!(
                "Materials:  {} layers ({})",
                project.materials.len(),
                project
                    .materials
                    .iter()
                    .map(|m| m.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if project.pads.is_empty() {
            println!("Pads:       none");
        } else {
            println!(
                "Pads:       {} ({})",
                project.pads.len(),
                project
                    .pads
                    .iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if project.textures.is_empty() {
            println!("Textures:   none");
        } else {
            println!(
                "Textures:   {} ({})",
                project.textures.len(),
                project
                    .textures
                    .iter()
                    .map(|t| format!("{}:{} {}x{}", t.name, t.kind.as_str(), t.width, t.height))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if project.albedo.layers.is_empty() {
            println!("Albedo:     no layers");
        } else {
            println!(
                "Albedo:     {} layers ({})",
                project.albedo.layers.len(),
                project
                    .albedo
                    .layers
                    .iter()
                    .map(|l| format!("{}:{}", l.name, l.kind.kind()))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if project.rivers.is_empty() {
            println!("Rivers:     none");
        } else {
            println!(
                "Rivers:     {} ({})",
                project.rivers.len(),
                project
                    .rivers
                    .iter()
                    .map(|r| r.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if project.roads.is_empty() {
            println!("Roads:      none");
        } else {
            println!(
                "Roads:      {} ({})",
                project.roads.len(),
                project
                    .roads
                    .iter()
                    .map(|r| r.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        if project.objects.is_empty() {
            println!("Objects:    none");
        } else {
            println!(
                "Objects:    {} ({})",
                project.objects.len(),
                project
                    .objects
                    .iter()
                    .map(|o| format!("{}:{}", o.name, o.kind.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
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
    let masks_in = project
        .as_ref()
        .map(|p| p.masks.clone())
        .unwrap_or_default();
    let rivers_in = project
        .as_ref()
        .map(|p| p.rivers.clone())
        .unwrap_or_default();
    let roads_in = project
        .as_ref()
        .map(|p| p.roads.clone())
        .unwrap_or_default();
    let started = Instant::now();
    let out = graph
        .run_with_context(w, h, meta, &masks_in, &rivers_in, &roads_in)
        .map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let mut out_project = match project {
        Some(p) => p,
        None => format::Project::new(out.heightfield.clone()),
    };
    out_project.heightfield = out.heightfield.clone();
    out_project.graph = Some(graph.clone());
    let value = save_project_report(
        &out_project,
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
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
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
    let report = apply_brush(&mut project.heightfield, &stroke).map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = save_project_report(
        &project,
        &args.out,
        json!({
            "input": args.input.display().to_string(),
            "graph_embedded": project.graph.is_some(),
            "stroke": stroke,
            "brush": report,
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

fn mask_stats(m: &MaskLayer) -> Value {
    let min = m.data.iter().copied().fold(f32::INFINITY, f32::min);
    let max = m.data.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mean = if m.data.is_empty() {
        0.0
    } else {
        m.data.iter().map(|&v| v as f64).sum::<f64>() as f32 / m.data.len() as f32
    };
    json!({"name": m.name, "min": min, "max": max, "mean": mean})
}

fn upsert_mask(masks: &mut Vec<MaskLayer>, layer: MaskLayer) {
    if let Some(pos) = masks.iter().position(|m| m.name == layer.name) {
        masks[pos] = layer;
    } else {
        masks.push(layer);
    }
}

fn cmd_mask_generate(args: MaskGenerateArgs) -> Result<Value> {
    let started = Instant::now();
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let seed = args.seed.unwrap_or(project.heightfield.meta.seed);
    let kind = args.kind.to_ascii_lowercase();
    let generator = match kind.as_str() {
        "slope" => MaskGenerator::Slope {
            min_deg: args.min_deg.unwrap_or(0.0),
            max_deg: args.max_deg.unwrap_or(60.0),
        },
        "height" => MaskGenerator::Height {
            low: args.low.unwrap_or(0.0),
            high: args.high.unwrap_or(1.0),
        },
        "curvature" => MaskGenerator::Curvature {
            strength: args.strength.unwrap_or(8.0),
        },
        "flow" => MaskGenerator::Flow,
        "wetness" => MaskGenerator::Wetness {
            radius: args.radius.unwrap_or(3),
        },
        "noise" => MaskGenerator::Noise {
            seed,
            frequency: args.frequency.unwrap_or(4.0),
            octaves: args.octaves.unwrap_or(5),
            lacunarity: args.lacunarity.unwrap_or(2.0),
            gain: args.gain.unwrap_or(0.5),
            offset: args.offset.unwrap_or(0.0),
        },
        "painted" => MaskGenerator::Painted {
            name: args.painted.clone().unwrap_or_else(|| args.name.clone()),
        },
        "protect" => MaskGenerator::Protect {
            margin_m: args
                .margin_m
                .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_MARGIN_M),
            feather_m: args
                .feather_m
                .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_FEATHER_M),
        },
        other => bail!(
            "unknown mask generator '{other}' (choose slope, height, curvature, flow, wetness, noise, painted, protect)"
        ),
    };
    let layer = if kind == "protect" {
        // Protection covers rivers, roads, flat pads and the painted 'protect'
        // mask, matching erosion's --protect behavior.
        let margin = args
            .margin_m
            .unwrap_or(terrane_core::protect::DEFAULT_PROTECT_MARGIN_M);
        let feather = args
            .feather_m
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
        .map_err(|e| anyhow!("{e}"))?;
        MaskLayer {
            name: args.name.clone(),
            data,
        }
    } else {
        generator
            .generate_with_context(
                &args.name,
                Some(&project.heightfield),
                project.heightfield.width,
                project.heightfield.height,
                &project.heightfield.meta,
                &project.masks,
                &project.rivers,
                &project.roads,
            )
            .map_err(|e| anyhow!("{e}"))?
    };
    let mut out_project = project;
    upsert_mask(&mut out_project.masks, layer.clone());
    let out = args.out.clone().unwrap_or_else(|| args.input.clone());
    format::save_project(&out, &out_project).context("cannot save .terrane file")?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = json!({
        "input": args.input.display().to_string(),
        "output": out.display().to_string(),
        "name": layer.name,
        "kind": kind,
        "mask": mask_stats(&layer),
        "masks": out_project.masks.len(),
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Generated mask '{}' ({kind}) in {} -> {} in {:.0} ms",
            value["name"].as_str().unwrap_or(""),
            args.input.display(),
            out.display(),
            elapsed
        );
    }
    Ok(value)
}

fn cmd_mask_op(args: MaskOpArgs) -> Result<Value> {
    let started = Instant::now();
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let op_name = args.op.to_ascii_lowercase();
    let op = match op_name.as_str() {
        "combine" => MaskOp::Combine {
            mode: MaskCombine::parse(args.mode.as_deref().unwrap_or("multiply"))
                .map_err(|e| anyhow!("{e}"))?,
            amount: args.amount.unwrap_or(1.0),
        },
        "invert" => MaskOp::Invert,
        "blur" => MaskOp::Blur {
            radius: args.radius.unwrap_or(2),
        },
        "erode" => MaskOp::Erode {
            radius: args.radius.unwrap_or(1),
        },
        "dilate" => MaskOp::Dilate {
            radius: args.radius.unwrap_or(1),
        },
        "levels" => MaskOp::Levels {
            in_low: args.in_low.unwrap_or(0.0),
            in_high: args.in_high.unwrap_or(1.0),
            gamma: args.gamma.unwrap_or(1.0),
            out_low: args.out_low.unwrap_or(0.0),
            out_high: args.out_high.unwrap_or(1.0),
        },
        other => bail!(
            "unknown mask operation '{other}' (choose combine, invert, blur, erode, dilate, levels)"
        ),
    };
    let a = MaskLayer::find(&project.masks, &args.a)
        .map_err(|e| anyhow!("{e}"))?
        .clone();
    let b = match &args.b {
        Some(name) => Some(
            MaskLayer::find(&project.masks, name)
                .map_err(|e| anyhow!("{e}"))?
                .clone(),
        ),
        None => None,
    };
    let mut result = apply_mask_op_sized(
        &a,
        &op,
        b.as_ref(),
        project.heightfield.width,
        project.heightfield.height,
    )
    .map_err(|e| anyhow!("{e}"))?;
    result.name = args.name.clone();
    upsert_mask(&mut project.masks, result.clone());
    let out = args.out.clone().unwrap_or_else(|| args.input.clone());
    format::save_project(&out, &project).context("cannot save .terrane file")?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = json!({
        "input": args.input.display().to_string(),
        "output": out.display().to_string(),
        "op": op_name,
        "a": args.a,
        "b": args.b,
        "mask": mask_stats(&result),
        "masks": project.masks.len(),
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Applied mask operation {op_name} -> '{}' in {} in {:.0} ms",
            args.name,
            out.display(),
            elapsed
        );
    }
    Ok(value)
}

fn cmd_mask_paint(args: MaskPaintArgs) -> Result<Value> {
    let started = Instant::now();
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let (w, h) = (project.heightfield.width, project.heightfield.height);
    let pos = project.masks.iter().position(|m| m.name == args.name);
    if pos.is_none() {
        project
            .masks
            .push(MaskLayer::filled(args.name.clone(), w, h, 0.0));
    }
    let idx = project
        .masks
        .iter()
        .position(|m| m.name == args.name)
        .unwrap();
    let report = paint_mask(
        &mut project.masks[idx],
        w,
        h,
        args.x,
        args.y,
        args.radius,
        args.strength,
        args.value,
    )
    .map_err(|e| anyhow!("{e}"))?;
    let out = args.out.clone().unwrap_or_else(|| args.input.clone());
    format::save_project(&out, &project).context("cannot save .terrane file")?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = json!({
        "input": args.input.display().to_string(),
        "output": out.display().to_string(),
        "name": args.name,
        "mask": mask_stats(&project.masks[idx]),
        "paint": report,
        "masks": project.masks.len(),
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Painted mask '{}' at ({:.2}, {:.2}): {} cells changed, max delta {:.4} in {:.0} ms",
            args.name, args.x, args.y, report.changed_cells, report.max_delta, elapsed
        );
    }
    Ok(value)
}

fn cmd_mask_export(args: MaskExportArgs) -> Result<Value> {
    let started = Instant::now();
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let mask = MaskLayer::find(&project.masks, &args.name).map_err(|e| anyhow!("{e}"))?;
    let bytes: Vec<u8> = mask
        .data
        .iter()
        .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    maps::write_gray8(
        &args.out,
        project.heightfield.width,
        project.heightfield.height,
        &bytes,
    )
    .map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let size = std::fs::metadata(&args.out).map(|m| m.len()).unwrap_or(0);
    let value = json!({
        "input": args.input.display().to_string(),
        "output": args.out.display().to_string(),
        "name": args.name,
        "width": project.heightfield.width,
        "height": project.heightfield.height,
        "bytes": size,
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Exported mask '{}' to {} ({} bytes) in {:.0} ms",
            args.name,
            args.out.display(),
            size,
            elapsed
        );
    }
    Ok(value)
}

fn cmd_mask_list(args: MaskListArgs) -> Result<Value> {
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let masks: Vec<Value> = project.masks.iter().map(mask_stats).collect();
    let value = json!({
        "input": args.input.display().to_string(),
        "count": masks.len(),
        "masks": masks,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else if project.masks.is_empty() {
        println!("No masks in {}", args.input.display());
    } else {
        println!("Masks in {}:", args.input.display());
        for m in &project.masks {
            println!(
                "  {:<16} min {:.3} max {:.3} mean {:.3}",
                m.name,
                m.data.iter().copied().fold(f32::INFINITY, f32::min),
                m.data.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                if m.data.is_empty() {
                    0.0
                } else {
                    m.data.iter().map(|&v| v as f64).sum::<f64>() as f32 / m.data.len() as f32
                }
            );
        }
    }
    Ok(value)
}

fn ensure_splat(project: &mut format::Project, material: &str) -> Result<()> {
    let cells = project.heightfield.cells();
    if project.splat.is_none() {
        project.splat = Some(SplatMap::new(Vec::new(), cells));
    }
    let splat = project.splat.as_mut().unwrap();
    if !splat.materials.iter().any(|m| m == material) {
        splat
            .add_material(material, cells)
            .map_err(|e| anyhow!("{e}"))?;
    }
    Ok(())
}

fn splat_stats(s: &SplatMap, width: usize, height: usize) -> Value {
    let cells = width * height;
    let materials: Vec<Value> = s
        .materials
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let p = &s.weights[i];
            let min = p.iter().copied().fold(f32::INFINITY, f32::min);
            let max = p.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let mean = if p.is_empty() {
                0.0
            } else {
                p.iter().map(|&v| v as f64).sum::<f64>() as f32 / p.len() as f32
            };
            json!({"name": name, "min": min, "max": max, "mean": mean})
        })
        .collect();
    let mut bad_cells = 0usize;
    for c in 0..cells {
        let sum: f32 = (0..s.materials.len()).map(|m| s.weights[m][c]).sum();
        if (sum - 1.0).abs() > 1e-3 {
            bad_cells += 1;
        }
    }
    json!({"materials": materials, "bad_cells": bad_cells})
}

fn sync_material_layers(project: &mut format::Project) {
    let Some(splat) = &project.splat else {
        return;
    };
    let old = std::mem::take(&mut project.materials);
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

fn cmd_splat_assign(args: SplatAssignArgs) -> Result<Value> {
    let started = Instant::now();
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let mask = match &args.mask {
        Some(name) => Some(
            MaskLayer::find(&project.masks, name)
                .map_err(|e| anyhow!("{e}"))?
                .data
                .clone(),
        ),
        None => None,
    };
    ensure_splat(&mut project, &args.material)?;
    project
        .splat
        .as_mut()
        .unwrap()
        .assign_from_mask(&args.material, mask.as_deref(), args.weight, args.replace)
        .map_err(|e| anyhow!("{e}"))?;
    sync_material_layers(&mut project);
    let out = args.out.clone().unwrap_or_else(|| args.input.clone());
    format::save_project(&out, &project).context("cannot save .terrane file")?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let splat = project.splat.as_ref().unwrap();
    let value = json!({
        "input": args.input.display().to_string(),
        "output": out.display().to_string(),
        "material": args.material,
        "mask": args.mask,
        "weight": args.weight,
        "replace": args.replace,
        "splat": splat_stats(splat, project.heightfield.width, project.heightfield.height),
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Assigned material '{}' in {} ({} materials) in {:.0} ms",
            args.material,
            out.display(),
            splat.materials.len(),
            elapsed
        );
    }
    Ok(value)
}

fn cmd_splat_paint(args: SplatPaintArgs) -> Result<Value> {
    let started = Instant::now();
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let (w, h) = (project.heightfield.width, project.heightfield.height);
    ensure_splat(&mut project, &args.material)?;
    let splat = project.splat.as_mut().unwrap();
    let report = splat
        .paint(
            &args.material,
            w,
            h,
            args.x,
            args.y,
            args.radius,
            args.strength,
        )
        .map_err(|e| anyhow!("{e}"))?;
    sync_material_layers(&mut project);
    let out = args.out.clone().unwrap_or_else(|| args.input.clone());
    format::save_project(&out, &project).context("cannot save .terrane file")?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let splat = project.splat.as_ref().unwrap();
    let value = json!({
        "input": args.input.display().to_string(),
        "output": out.display().to_string(),
        "material": args.material,
        "paint": report,
        "splat": splat_stats(splat, w, h),
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Painted splat material '{}' at ({:.2}, {:.2}): {} cells changed in {:.0} ms",
            args.material, args.x, args.y, report.changed_cells, elapsed
        );
    }
    Ok(value)
}

fn cmd_splat_export(args: SplatExportArgs) -> Result<Value> {
    let started = Instant::now();
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let splat = project.splat.as_ref().ok_or_else(|| {
        anyhow!(
            "{} has no splat map (assign a material first)",
            args.input.display()
        )
    })?;
    let paths = splat
        .export_png(
            project.heightfield.width,
            project.heightfield.height,
            &args.out_dir,
            &args.prefix,
        )
        .map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let files: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
    let value = json!({
        "input": args.input.display().to_string(),
        "out_dir": args.out_dir.display().to_string(),
        "prefix": args.prefix,
        "materials": splat.materials,
        "files": files,
        "width": project.heightfield.width,
        "height": project.heightfield.height,
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Exported {} splat PNGs to {} in {:.0} ms",
            paths.len(),
            args.out_dir.display(),
            elapsed
        );
        for f in &paths {
            println!("  {}", f.display());
        }
    }
    Ok(value)
}

fn cmd_splat_list(args: SplatListArgs) -> Result<Value> {
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let stats = project
        .splat
        .as_ref()
        .map(|s| splat_stats(s, project.heightfield.width, project.heightfield.height))
        .unwrap_or_else(|| json!({"materials": [], "bad_cells": 0}));
    let value = json!({
        "input": args.input.display().to_string(),
        "splat": stats,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        match &project.splat {
            Some(s) => println!(
                "Splat materials in {}: {}",
                args.input.display(),
                s.materials.join(", ")
            ),
            None => println!("No splat map in {}", args.input.display()),
        }
    }
    Ok(value)
}

fn parse_texture_kind(s: &str) -> Result<TextureKind> {
    match s.to_ascii_lowercase().as_str() {
        "albedo" | "colour" | "color" => Ok(TextureKind::Albedo),
        "roughness" | "rough" => Ok(TextureKind::Roughness),
        "normal" => Ok(TextureKind::Normal),
        other => bail!("unknown texture kind '{other}' (choose albedo, roughness, normal)"),
    }
}

fn parse_color_flag(s: &str, flag: &str) -> Result<[f32; 3]> {
    let parts: Vec<&str> = s.split(',').map(|p| p.trim()).collect();
    if parts.len() != 3 {
        bail!("{flag} needs three comma-separated values r,g,b in 0..1, got '{s}'");
    }
    let mut out = [0.0f32; 3];
    for (i, part) in parts.iter().enumerate() {
        let v: f32 = part
            .parse()
            .map_err(|_| anyhow!("{flag} value '{part}' is not a number"))?;
        if !v.is_finite() || !(0.0..=1.0).contains(&v) {
            bail!("{flag} channels must be between 0 and 1, got {v}");
        }
        out[i] = v;
    }
    Ok(out)
}

fn parse_blend_mode(s: &str) -> Result<BlendMode> {
    match s.to_ascii_lowercase().as_str() {
        "normal" => Ok(BlendMode::Normal),
        "multiply" | "mul" => Ok(BlendMode::Multiply),
        "add" | "additive" => Ok(BlendMode::Add),
        "screen" => Ok(BlendMode::Screen),
        "overlay" => Ok(BlendMode::Overlay),
        other => {
            bail!("unknown blend mode '{other}' (choose normal, multiply, add, screen, overlay)")
        }
    }
}

fn texture_summary(project: &format::Project) -> Vec<Value> {
    project
        .textures
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "kind": t.kind.as_str(),
                "width": t.width,
                "height": t.height,
            })
        })
        .collect()
}

fn albedo_layers_json(config: &AlbedoConfig) -> Value {
    serde_json::to_value(&config.layers).unwrap_or_else(|_| json!([]))
}

fn texture_ref_json(t: &Option<TextureRef>) -> Value {
    t.as_ref()
        .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
        .unwrap_or(Value::Null)
}

fn cmd_texture_import(args: TextureImportArgs) -> Result<Value> {
    let started = Instant::now();
    let input = args
        .input
        .clone()
        .or(args.input_flag.clone())
        .ok_or_else(|| anyhow!("give the project path as a positional argument or --in"))?;
    let png = args
        .png
        .clone()
        .or(args.png_flag.clone())
        .ok_or_else(|| anyhow!("give the PNG path as a positional argument or --png"))?;
    let kind = parse_texture_kind(&args.kind)?;
    let mut project =
        format::load_project(&input).with_context(|| format!("cannot load {}", input.display()))?;
    let texture = Texture::from_png(&png, &args.name, kind).map_err(|e| anyhow!("{e}"))?;
    let existing = project.textures.iter().position(|t| t.name == args.name);
    let replaced = if let Some(i) = existing {
        if !args.replace {
            bail!(
                "texture '{}' already exists in {} (use --replace to overwrite it)",
                args.name,
                input.display()
            );
        }
        project.textures[i] = texture.clone();
        true
    } else {
        project.textures.push(texture.clone());
        false
    };
    let out = args.out.clone().unwrap_or_else(|| input.clone());
    format::save_project(&out, &project).context("cannot save .terrane file")?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = json!({
        "input": input.display().to_string(),
        "output": out.display().to_string(),
        "project": out.display().to_string(),
        "texture": {"name": texture.name, "kind": texture.kind.as_str(), "width": texture.width, "height": texture.height},
        "replaced": replaced,
        "textures": texture_summary(&project),
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Imported texture '{}' ({} {}x{}) into {} in {:.0} ms",
            texture.name,
            texture.kind.as_str(),
            texture.width,
            texture.height,
            out.display(),
            elapsed
        );
    }
    Ok(value)
}

fn cmd_texture_list(args: TextureListArgs) -> Result<Value> {
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let textures = texture_summary(&project);
    let value = json!({
        "input": args.input.display().to_string(),
        "count": textures.len(),
        "textures": textures,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else if project.textures.is_empty() {
        println!("No textures in {}", args.input.display());
    } else {
        println!("Textures in {}:", args.input.display());
        for t in &project.textures {
            println!(
                "  {:<16} {:<10} {}x{}",
                t.name,
                t.kind.as_str(),
                t.width,
                t.height
            );
        }
    }
    Ok(value)
}

fn cmd_albedo_layer(args: AlbedoLayerArgs) -> Result<Value> {
    let started = Instant::now();
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let out = args.out.clone().unwrap_or_else(|| args.input.clone());
    if args.remove {
        let before = project.albedo.layers.len();
        project.albedo.layers.retain(|l| l.name != args.name);
        if project.albedo.layers.len() == before {
            bail!("albedo layer '{}' does not exist", args.name);
        }
        format::save_project(&out, &project).context("cannot save .terrane file")?;
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        let value = json!({
            "input": args.input.display().to_string(),
            "output": out.display().to_string(),
            "project": out.display().to_string(),
            "removed": args.name,
            "layer": Value::Null,
            "layers": albedo_layers_json(&project.albedo),
            "elapsed_ms": elapsed,
        });
        if !print_enabled() {
            return Ok(value);
        }
        if args.json {
            println!("{}", serde_json::to_string_pretty(&value)?);
        } else {
            println!(
                "Removed albedo layer '{}' from {} in {:.0} ms",
                args.name,
                out.display(),
                elapsed
            );
        }
        return Ok(value);
    }
    let kind_raw = args
        .kind
        .clone()
        .ok_or_else(|| anyhow!("--kind is required to add an albedo layer"))?;
    let kind_name = kind_raw.to_ascii_lowercase();
    let require_color = |flag: &str, value: &Option<String>| -> Result<[f32; 3]> {
        let s = value
            .as_ref()
            .ok_or_else(|| anyhow!("--{flag} is required for --kind {kind_name}"))?;
        parse_color_flag(s, &format!("--{flag}"))
    };
    let kind = match kind_name.as_str() {
        "colour" | "color" => AlbedoKind::Colour {
            color: require_color("color", &args.color)?,
        },
        "slope" => AlbedoKind::Slope {
            min_deg: args.min_deg.unwrap_or(0.0),
            max_deg: args.max_deg.unwrap_or(60.0),
            color: require_color("color", &args.color)?,
        },
        "height" => AlbedoKind::Height {
            low: args.low.unwrap_or(0.0),
            high: args.high.unwrap_or(1.0),
            color: require_color("color", &args.color)?,
        },
        "noise" => AlbedoKind::Noise {
            seed: args.seed.unwrap_or(1),
            frequency: args.frequency.unwrap_or(4.0),
            octaves: args.octaves.unwrap_or(5),
            lacunarity: args.lacunarity.unwrap_or(2.0),
            gain: args.gain.unwrap_or(0.5),
            color_a: match &args.color_a {
                Some(s) => parse_color_flag(s, "--color-a")?,
                None => [0.0, 0.0, 0.0],
            },
            color_b: match &args.color_b {
                Some(s) => parse_color_flag(s, "--color-b")?,
                None => [1.0, 1.0, 1.0],
            },
        },
        "splat-mask" | "splat_mask" | "splat" => AlbedoKind::SplatMask {
            material: args
                .material
                .clone()
                .ok_or_else(|| anyhow!("--material is required for --kind splat-mask"))?,
            color: require_color("color", &args.color)?,
        },
        "texture" => AlbedoKind::Texture {
            texture: args
                .texture
                .clone()
                .ok_or_else(|| anyhow!("--texture is required for --kind texture"))?,
            tiling: args.tiling.unwrap_or(1.0),
            scale: args.scale.unwrap_or(1.0),
            rotation_deg: args.rotation.unwrap_or(0.0),
            triplanar: !args.planar,
        },
        other => bail!(
            "unknown albedo layer kind '{other}' (choose colour, slope, height, noise, splat-mask, texture)"
        ),
    };
    if args.mask.is_some() && args.splat_mask.is_some() {
        bail!("use either --mask or --splat-mask, not both");
    }
    let mask = match (&args.mask, &args.splat_mask) {
        (Some(name), None) => Some(LayerMask::Mask { name: name.clone() }),
        (None, Some(material)) => Some(LayerMask::Splat {
            material: material.clone(),
        }),
        _ => None,
    };
    let blend = match &args.blend {
        Some(s) => parse_blend_mode(s)?,
        None => BlendMode::Normal,
    };
    let layer = AlbedoLayer {
        name: args.name.clone(),
        kind,
        opacity: args.opacity.unwrap_or(1.0),
        blend,
        mask,
        enabled: !args.disabled,
    };
    let existing = project
        .albedo
        .layers
        .iter()
        .position(|l| l.name == args.name);
    let replaced = if let Some(i) = existing {
        project.albedo.layers[i] = layer.clone();
        true
    } else {
        project.albedo.layers.push(layer.clone());
        false
    };
    format::save_project(&out, &project).context("cannot save .terrane file")?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let layer_value = serde_json::to_value(&layer).unwrap_or(Value::Null);
    let value = json!({
        "input": args.input.display().to_string(),
        "output": out.display().to_string(),
        "project": out.display().to_string(),
        "replaced": replaced,
        "layer": layer_value,
        "layers": albedo_layers_json(&project.albedo),
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "{} albedo layer '{}' ({}) in {} ({} layers) in {:.0} ms",
            if replaced { "Updated" } else { "Added" },
            layer.name,
            layer.kind.kind(),
            out.display(),
            project.albedo.layers.len(),
            elapsed
        );
    }
    Ok(value)
}

fn cmd_albedo_list(args: AlbedoListArgs) -> Result<Value> {
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let layers = albedo_layers_json(&project.albedo);
    let value = json!({
        "input": args.input.display().to_string(),
        "count": project.albedo.layers.len(),
        "layers": layers,
        "roughness": {"base": project.albedo.roughness.base, "texture": texture_ref_json(&project.albedo.roughness.texture), "strength": project.albedo.roughness.strength},
        "normal": {"texture": texture_ref_json(&project.albedo.normal.texture), "strength": project.albedo.normal.strength},
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else if project.albedo.layers.is_empty() {
        println!("No albedo layers in {}", args.input.display());
    } else {
        println!("Albedo layers in {}:", args.input.display());
        for (i, l) in project.albedo.layers.iter().enumerate() {
            println!(
                "  [{}] {:<16} {:<10} opacity {:.2} blend {}{}",
                i,
                l.name,
                l.kind.kind(),
                l.opacity,
                l.blend.as_str(),
                if l.enabled { "" } else { " (disabled)" }
            );
        }
    }
    Ok(value)
}

fn cmd_albedo_roughness(args: AlbedoRoughnessArgs) -> Result<Value> {
    let started = Instant::now();
    if args.texture.is_some() && args.clear_texture {
        bail!("use either --texture or --clear-texture, not both");
    }
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    if let Some(base) = args.base {
        project.albedo.roughness.base = base;
    }
    if let Some(texture) = &args.texture {
        let mut tref = TextureRef::new(texture.clone());
        if let Some(old) = &project.albedo.roughness.texture {
            tref.tiling = old.tiling;
            tref.scale = old.scale;
            tref.rotation_deg = old.rotation_deg;
            tref.triplanar = old.triplanar;
        }
        project.albedo.roughness.texture = Some(tref);
    }
    if args.clear_texture {
        project.albedo.roughness.texture = None;
    }
    if let Some(strength) = args.strength {
        project.albedo.roughness.strength = strength;
    }
    let out = args.out.clone().unwrap_or_else(|| args.input.clone());
    format::save_project(&out, &project).context("cannot save .terrane file")?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let rough = &project.albedo.roughness;
    let value = json!({
        "input": args.input.display().to_string(),
        "output": out.display().to_string(),
        "project": out.display().to_string(),
        "roughness": {"base": rough.base, "texture": texture_ref_json(&rough.texture), "strength": rough.strength},
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Roughness in {}: base {:.3}, strength {:.3}, texture {}",
            out.display(),
            rough.base,
            rough.strength,
            rough
                .texture
                .as_ref()
                .map(|t| t.texture.as_str())
                .unwrap_or("none")
        );
    }
    Ok(value)
}

fn cmd_albedo_normal(args: AlbedoNormalArgs) -> Result<Value> {
    let started = Instant::now();
    if args.texture.is_some() && args.clear_texture {
        bail!("use either --texture or --clear-texture, not both");
    }
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    if let Some(texture) = &args.texture {
        let mut tref = TextureRef::new(texture.clone());
        if let Some(old) = &project.albedo.normal.texture {
            tref.tiling = old.tiling;
            tref.scale = old.scale;
            tref.rotation_deg = old.rotation_deg;
            tref.triplanar = old.triplanar;
        }
        project.albedo.normal.texture = Some(tref);
    }
    if args.clear_texture {
        project.albedo.normal.texture = None;
    }
    if let Some(strength) = args.strength {
        project.albedo.normal.strength = strength;
    }
    let out = args.out.clone().unwrap_or_else(|| args.input.clone());
    format::save_project(&out, &project).context("cannot save .terrane file")?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let normal = &project.albedo.normal;
    let value = json!({
        "input": args.input.display().to_string(),
        "output": out.display().to_string(),
        "project": out.display().to_string(),
        "normal": {"texture": texture_ref_json(&normal.texture), "strength": normal.strength},
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Normal in {}: strength {:.3}, texture {}",
            out.display(),
            normal.strength,
            normal
                .texture
                .as_ref()
                .map(|t| t.texture.as_str())
                .unwrap_or("none")
        );
    }
    Ok(value)
}

fn cmd_albedo_clear(args: AlbedoClearArgs) -> Result<Value> {
    let started = Instant::now();
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let removed = project.albedo.layers.len();
    project.albedo.layers.clear();
    if args.all {
        project.albedo.roughness = RoughnessConfig::default();
        project.albedo.normal = NormalConfig::default();
    }
    let out = args.out.clone().unwrap_or_else(|| args.input.clone());
    format::save_project(&out, &project).context("cannot save .terrane file")?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = json!({
        "input": args.input.display().to_string(),
        "output": out.display().to_string(),
        "project": out.display().to_string(),
        "removed": removed,
        "layers": 0,
        "channels_reset": args.all,
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Cleared {removed} albedo layers from {} in {:.0} ms",
            out.display(),
            elapsed
        );
    }
    Ok(value)
}

fn cmd_bake(args: BakeArgs) -> Result<Value> {
    let started = Instant::now();
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let hf = &project.heightfield;
    let baked = bake_color(
        hf,
        &project.masks,
        project.splat.as_ref(),
        &project.textures,
        &project.albedo,
    )
    .map_err(|e| anyhow!("{e}"))?;
    if let Some(parent) = args.out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    baked
        .save_albedo_png(&args.out)
        .map_err(|e| anyhow!("{e}"))?;
    let mut roughness_path: Option<String> = None;
    let mut normal_path: Option<String> = None;
    if let Some(path) = &args.roughness {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        baked.save_roughness_png(path).map_err(|e| anyhow!("{e}"))?;
        roughness_path = Some(path.display().to_string());
    }
    if let Some(path) = &args.normal {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        baked.save_normal_png(path).map_err(|e| anyhow!("{e}"))?;
        normal_path = Some(path.display().to_string());
    }
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let bytes = std::fs::metadata(&args.out)?.len();
    let value = json!({
        "input": args.input.display().to_string(),
        "output": args.out.display().to_string(),
        "width": baked.width,
        "height": baked.height,
        "albedo": args.out.display().to_string(),
        "roughness": roughness_path,
        "normal": normal_path,
        "layers": project.albedo.layers.len(),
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
            "Baked {}x{} colour map ({} layers, {:.0} ms) -> {}",
            baked.width,
            baked.height,
            project.albedo.layers.len(),
            elapsed,
            args.out.display()
        );
        if let Some(p) = &roughness_path {
            println!("  roughness: {p}");
        }
        if let Some(p) = &normal_path {
            println!("  normal:    {p}");
        }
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
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let hf = project.heightfield.clone();
    let explicit = args.maps.is_some();
    let is_albedo_name = |name: &str| {
        matches!(
            name.to_ascii_lowercase().as_str(),
            "albedo" | "baked" | "material"
        )
    };
    let mut kinds: Vec<(String, Option<MapKind>)> = match &args.maps {
        None => {
            let mut v: Vec<(String, Option<MapKind>)> = vec![
                ("height".into(), Some(MapKind::Height)),
                ("shaded".into(), Some(MapKind::Shaded)),
                ("colour".into(), Some(MapKind::Colour)),
                ("normal".into(), Some(MapKind::Normal)),
                ("flow".into(), Some(MapKind::Flow)),
                ("erosion".into(), Some(MapKind::Erosion)),
                ("deposition".into(), Some(MapKind::Deposition)),
                ("wetness".into(), Some(MapKind::Wetness)),
                ("sediment".into(), Some(MapKind::Sediment)),
            ];
            if !project.albedo.is_empty() || project.splat.is_some() {
                v.push(("albedo".into(), None));
            }
            v
        }
        Some(list) => {
            let mut v = Vec::new();
            for name in list.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
                if is_albedo_name(name) {
                    v.push(("albedo".into(), None));
                } else {
                    let kind = MapKind::parse(name).map_err(|e| anyhow!("{e}"))?;
                    v.push((kind.name().to_string(), Some(kind)));
                }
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
    for (kind_name, kind) in kinds.drain(..) {
        let Some(kind) = kind else {
            // Baked albedo colour map from the layer stack.
            let baked = bake_color(
                &hf,
                &project.masks,
                project.splat.as_ref(),
                &project.textures,
                &project.albedo,
            )
            .map_err(|e| anyhow!("{e}"))?;
            let path = args.out_dir.join("albedo.png");
            baked.save_albedo_png(&path).map_err(|e| anyhow!("{e}"))?;
            files.push(json!(path.display().to_string()));
            continue;
        };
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
            MapKind::Normal => "normal.png",
            MapKind::Flow => "flow.png",
            MapKind::Erosion => "erosion.png",
            MapKind::Deposition => "deposition.png",
            MapKind::Wetness => "wetness.png",
            MapKind::Sediment => "sediment.png",
        };
        let path = args.out_dir.join(name);
        let map_format = args.format.to_ascii_lowercase();
        if map_format == "png16" {
            maps::save_map_png16(&hf, kind, &path).map_err(|e| anyhow!("{e}"))?;
        } else if map_format == "png8" {
            if kind == MapKind::Normal {
                maps::save_normal_map_png(&hf, &path, args.normal_strength)
                    .map_err(|e| anyhow!("{e}"))?;
            } else {
                maps::save_map_png(&hf, kind, &path, !args.grey).map_err(|e| anyhow!("{e}"))?;
            }
        } else {
            bail!("unknown maps format '{map_format}' (choose png8 or png16)");
        }
        files.push(json!(path.display().to_string()));
        let _ = kind_name;
    }
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = json!({
        "input": args.input.display().to_string(),
        "out_dir": args.out_dir.display().to_string(),
        "format": args.format.to_ascii_lowercase(),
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

fn parse_points(text: &str) -> Result<Vec<[f32; 2]>> {
    let trimmed = text.trim();
    if trimmed.starts_with('[') {
        let pts: Vec<[f32; 2]> = serde_json::from_str(trimmed)
            .with_context(|| "points JSON must be an array of [x, y] pairs")?;
        if pts.len() < 2 {
            bail!("points needs at least 2 points");
        }
        for (i, p) in pts.iter().enumerate() {
            if !p[0].is_finite()
                || !p[1].is_finite()
                || !(0.0..=1.0).contains(&p[0])
                || !(0.0..=1.0).contains(&p[1])
            {
                bail!("point {i} ({}, {}) is outside the 0..=1 tile", p[0], p[1]);
            }
        }
        return Ok(pts);
    }
    // Parse "x,y" pairs separated by ';' or whitespace (commas separate x and y).
    let mut out: Vec<[f32; 2]> = Vec::new();
    for part in trimmed
        .split([';', ' ', '\n', '\t'])
        .filter(|p| !p.trim().is_empty())
    {
        let mut xy = part.split(',').map(|v| v.trim());
        let xs = xy.next().unwrap_or("");
        let ys = xy
            .next()
            .ok_or_else(|| anyhow!("points part '{part}' must be 'x,y'"))?;
        if xy.next().is_some() {
            bail!("points part '{part}' must be 'x,y'");
        }
        let x: f32 = xs
            .parse()
            .with_context(|| format!("bad x coordinate '{xs}'"))?;
        let y: f32 = ys
            .parse()
            .with_context(|| format!("bad y coordinate '{ys}'"))?;
        if !x.is_finite()
            || !y.is_finite()
            || !(0.0..=1.0).contains(&x)
            || !(0.0..=1.0).contains(&y)
        {
            bail!("point ({x}, {y}) is outside the 0..=1 tile");
        }
        out.push([x, y]);
    }
    if out.len() < 2 {
        bail!("points needs at least 2 points like \"0.1,0.5;0.9,0.5\"");
    }
    Ok(out)
}

fn parse_position(text: &str, flag: &str) -> Result<[f32; 2]> {
    let mut parts = text.split(',').map(|v| v.trim());
    let xs = parts.next().unwrap_or("");
    let ys = parts
        .next()
        .ok_or_else(|| anyhow!("{flag} must be 'x,y'"))?;
    if parts.next().is_some() {
        bail!("{flag} must be 'x,y'");
    }
    let x: f32 = xs
        .parse()
        .with_context(|| format!("bad x in {flag} '{xs}'"))?;
    let y: f32 = ys
        .parse()
        .with_context(|| format!("bad y in {flag} '{ys}'"))?;
    if !x.is_finite() || !y.is_finite() || !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        bail!("{flag} ({x}, {y}) is outside the 0..=1 tile");
    }
    Ok([x, y])
}

fn parse_road_mode(text: &str) -> Result<CutFillMode> {
    match text.to_ascii_lowercase().as_str() {
        "cut" => Ok(CutFillMode::Cut),
        "fill" => Ok(CutFillMode::Fill),
        "both" => Ok(CutFillMode::Both),
        other => bail!("unknown road mode '{other}' (choose cut, fill, both)"),
    }
}

fn river_summary(r: &RiverSpec) -> Value {
    json!({
        "name": r.name,
        "points": r.points.len(),
        "width": r.width,
        "depth": r.depth,
        "bed_slope": r.bed_slope,
        "meander": r.meander,
        "meander_frequency": r.meander_frequency,
        "meander_seed": r.meander_seed,
        "bank_falloff": r.bank_falloff,
        "flow_detail": r.flow_detail,
        "width_profile": r.width_profile,
        "depth_profile": r.depth_profile,
        "enabled": r.enabled,
    })
}

fn road_summary(r: &RoadSpec) -> Value {
    json!({
        "name": r.name,
        "points": r.points.len(),
        "width": r.width,
        "shoulder": r.shoulder,
        "mode": r.mode.as_str(),
        "max_cut_slope": r.max_cut_slope,
        "max_fill_slope": r.max_fill_slope,
        "crown": r.crown,
        "smoothing": r.smoothing,
        "enabled": r.enabled,
    })
}

fn object_summary(o: &MeshObject) -> Value {
    let kind = match &o.kind {
        MeshObjectKind::Box {
            width,
            depth,
            height,
        } => json!({
            "type": "box", "width": width, "depth": depth, "height": height
        }),
        MeshObjectKind::Cylinder {
            radius,
            height,
            segments,
        } => json!({
            "type": "cylinder", "radius": radius, "height": height, "segments": segments
        }),
        MeshObjectKind::Cone {
            radius,
            height,
            segments,
        } => json!({
            "type": "cone", "radius": radius, "height": height, "segments": segments
        }),
        MeshObjectKind::Obj {
            vertices,
            triangles,
        } => json!({
            "type": "obj", "vertices": vertices.len(), "triangles": triangles.len()
        }),
        MeshObjectKind::Stl {
            vertices,
            triangles,
        } => json!({
            "type": "stl", "vertices": vertices.len(), "triangles": triangles.len()
        }),
        MeshObjectKind::Gltf {
            vertices,
            triangles,
        } => json!({
            "type": "gltf", "vertices": vertices.len(), "triangles": triangles.len()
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
    })
}

fn river_presets() -> Vec<RiverSpec> {
    vec![
        RiverSpec {
            meander: 55.0,
            flow_detail: 0.65,
            bed_slope: 0.012,
            ..RiverSpec::new(
                "alpine-river",
                vec![[0.06, 0.18], [0.38, 0.42], [0.7, 0.58], [0.94, 0.9]],
                110.0,
                28.0,
            )
        },
        RiverSpec {
            meander: 30.0,
            bank_falloff: 35.0,
            flow_detail: 0.4,
            ..RiverSpec::new(
                "valley-creek",
                vec![[0.1, 0.75], [0.5, 0.55], [0.92, 0.35]],
                55.0,
                14.0,
            )
        },
    ]
}

fn road_presets() -> Vec<RoadSpec> {
    vec![
        RoadSpec {
            shoulder: 9.0,
            crown: 0.1,
            smoothing: 45.0,
            ..RoadSpec::new(
                "hill-road",
                vec![[0.04, 0.72], [0.32, 0.5], [0.6, 0.42], [0.96, 0.26]],
                16.0,
            )
        },
        RoadSpec {
            mode: CutFillMode::Cut,
            max_cut_slope: 0.9,
            shoulder: 5.0,
            smoothing: 25.0,
            ..RoadSpec::new(
                "ridge-track",
                vec![[0.08, 0.3], [0.5, 0.36], [0.92, 0.24]],
                9.0,
            )
        },
    ]
}

fn object_presets() -> Vec<MeshObject> {
    vec![
        MeshObject::new(
            "cabin",
            MeshObjectKind::Box {
                width: 14.0,
                depth: 10.0,
                height: 7.0,
            },
            [0.42, 0.55],
        ),
        MeshObject::new(
            "watchtower",
            MeshObjectKind::Cylinder {
                radius: 5.0,
                height: 22.0,
                segments: 16,
            },
            [0.58, 0.48],
        ),
        MeshObject::new(
            "spire",
            MeshObjectKind::Cone {
                radius: 9.0,
                height: 30.0,
                segments: 20,
            },
            [0.68, 0.62],
        ),
    ]
}

fn cmd_river(args: RiverArgs) -> Result<Value> {
    match args.command {
        RiverCommand::Carve(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let points = match (&a.points, &a.path_file) {
                (Some(_), Some(_)) => bail!("use either --points or --path-file, not both"),
                (None, None) => bail!("give a river path with --points or --path-file"),
                (Some(text), None) => parse_points(text)?,
                (None, Some(path)) => {
                    let text = std::fs::read_to_string(path).with_context(|| {
                        format!("cannot read river path file {}", path.display())
                    })?;
                    parse_river_path(&text).map_err(|e| anyhow!("{e}"))?
                }
            };
            let width_profile = match &a.width_profile {
                Some(text) => parse_f32_list(text, "--width-profile")?,
                None => Vec::new(),
            };
            let depth_profile = match &a.depth_profile {
                Some(text) => parse_f32_list(text, "--depth-profile")?,
                None => Vec::new(),
            };
            let spec = RiverSpec {
                name: a.name.clone(),
                points,
                width: a.width,
                depth: a.depth,
                bed_slope: a.bed_slope,
                meander: a.meander,
                meander_frequency: a.meander_frequency,
                meander_seed: a.meander_seed,
                bank_falloff: a.bank_falloff,
                flow_detail: a.flow_detail,
                width_profile,
                depth_profile,
                enabled: true,
            };
            spec.validate().map_err(|e| anyhow!("{e}"))?;
            let protect_mask = if a.no_protect {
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
                        a.protect_margin_m,
                        a.protect_feather_m,
                    )
                    .map_err(|e| anyhow!("{e}"))?,
                )
            };
            let res = carve_rivers_protected(
                &mut project.heightfield,
                std::slice::from_ref(&spec),
                a.mask.as_deref(),
                protect_mask.as_deref(),
            )
            .map_err(|e| anyhow!("{e}"))?;
            let mask_name = res.mask.as_ref().map(|m| m.name.clone());
            if let Some(mask) = res.mask {
                if let Some(existing) = project.masks.iter_mut().find(|m| m.name == mask.name) {
                    *existing = mask;
                } else {
                    project.masks.push(mask);
                }
            }
            let replaced = match project.rivers.iter().position(|r| r.name == spec.name) {
                Some(i) => {
                    project.rivers[i] = spec.clone();
                    true
                }
                None => {
                    project.rivers.push(spec.clone());
                    false
                }
            };
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let report = &res.reports[0];
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "river carve",
                    "name": spec.name,
                    "replaced": replaced,
                    "report": report,
                    "carved_cells": report.carved_cells,
                    "max_cut_m": report.max_cut_m,
                    "mask": mask_name,
                    "protect": !a.no_protect,
                    "protect_margin_m": a.protect_margin_m,
                    "protect_feather_m": a.protect_feather_m,
                    "width_profile": spec.width_profile.len(),
                    "depth_profile": spec.depth_profile.len(),
                    "rivers": project.rivers.len(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Carved river '{}' into {} ({} cells, max cut {:.2} m, {} rivers, mask {})",
                        spec.name,
                        out.display(),
                        report.carved_cells,
                        report.max_cut_m,
                        project.rivers.len(),
                        mask_name.as_deref().unwrap_or("none")
                    );
                }
            }
            Ok(value)
        }
        RiverCommand::List(a) => {
            let project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let rivers: Vec<Value> = project.rivers.iter().map(river_summary).collect();
            let value = json!({
                "command": "river list",
                "input": a.input.display().to_string(),
                "count": rivers.len(),
                "rivers": rivers,
            });
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else if project.rivers.is_empty() {
                    println!("No rivers");
                } else {
                    for r in &project.rivers {
                        println!(
                            "{}: {} points, width {:.1} m, depth {:.1} m, slope {:.4}, meander {:.1} m, enabled {}",
                            r.name, r.points.len(), r.width, r.depth, r.bed_slope, r.meander, r.enabled
                        );
                    }
                }
            }
            Ok(value)
        }
        RiverCommand::Remove(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let Some(pos) = project.rivers.iter().position(|r| r.name == a.name) else {
                bail!("river '{}' not found", a.name);
            };
            project.rivers.remove(pos);
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "river remove",
                    "name": a.name,
                    "removed": true,
                    "rivers": project.rivers.len(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Removed river '{}' ({} rivers left; terrain unchanged)",
                        a.name,
                        project.rivers.len()
                    );
                }
            }
            Ok(value)
        }
    }
}

fn cmd_road(args: RoadArgs) -> Result<Value> {
    match args.command {
        RoadCommand::Carve(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let spec = RoadSpec {
                name: a.name.clone(),
                points: parse_points(&a.points)?,
                width: a.width,
                shoulder: a.shoulder,
                mode: parse_road_mode(&a.mode)?,
                max_cut_slope: a.max_cut_slope,
                max_fill_slope: a.max_fill_slope,
                crown: a.crown,
                smoothing: a.smoothing,
                enabled: true,
            };
            spec.validate().map_err(|e| anyhow!("{e}"))?;
            let protect_mask = if a.no_protect {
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
                        a.protect_margin_m,
                        a.protect_feather_m,
                    )
                    .map_err(|e| anyhow!("{e}"))?,
                )
            };
            let res = carve_roads_protected(
                &mut project.heightfield,
                std::slice::from_ref(&spec),
                a.mask.as_deref(),
                protect_mask.as_deref(),
            )
            .map_err(|e| anyhow!("{e}"))?;
            let mask_name = res.mask.as_ref().map(|m| m.name.clone());
            if let Some(mask) = res.mask {
                if let Some(existing) = project.masks.iter_mut().find(|m| m.name == mask.name) {
                    *existing = mask;
                } else {
                    project.masks.push(mask);
                }
            }
            let replaced = match project.roads.iter().position(|r| r.name == spec.name) {
                Some(i) => {
                    project.roads[i] = spec.clone();
                    true
                }
                None => {
                    project.roads.push(spec.clone());
                    false
                }
            };
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let report = &res.reports[0];
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "road carve",
                    "name": spec.name,
                    "replaced": replaced,
                    "report": report,
                    "changed_cells": report.changed_cells,
                    "cut_cells": report.cut_cells,
                    "fill_cells": report.fill_cells,
                    "mode": spec.mode.as_str(),
                    "mask": mask_name,
                    "protect": !a.no_protect,
                    "protect_margin_m": a.protect_margin_m,
                    "protect_feather_m": a.protect_feather_m,
                    "roads": project.roads.len(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Carved road '{}' into {} ({} cells: {} cut, {} fill, {} roads, mask {})",
                        spec.name,
                        out.display(),
                        report.changed_cells,
                        report.cut_cells,
                        report.fill_cells,
                        project.roads.len(),
                        mask_name.as_deref().unwrap_or("none")
                    );
                }
            }
            Ok(value)
        }
        RoadCommand::List(a) => {
            let project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let roads: Vec<Value> = project.roads.iter().map(road_summary).collect();
            let value = json!({
                "command": "road list",
                "input": a.input.display().to_string(),
                "count": roads.len(),
                "roads": roads,
            });
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else if project.roads.is_empty() {
                    println!("No roads");
                } else {
                    for r in &project.roads {
                        println!(
                            "{}: {} points, width {:.1} m, shoulder {:.1} m, mode {}, slopes {:.2}/{:.2}, crown {:.2} m, smoothing {:.1} m, enabled {}",
                            r.name, r.points.len(), r.width, r.shoulder, r.mode.as_str(), r.max_cut_slope, r.max_fill_slope, r.crown, r.smoothing, r.enabled
                        );
                    }
                }
            }
            Ok(value)
        }
        RoadCommand::Remove(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let Some(pos) = project.roads.iter().position(|r| r.name == a.name) else {
                bail!("road '{}' not found", a.name);
            };
            project.roads.remove(pos);
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "road remove",
                    "name": a.name,
                    "removed": true,
                    "roads": project.roads.len(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Removed road '{}' ({} roads left; terrain unchanged)",
                        a.name,
                        project.roads.len()
                    );
                }
            }
            Ok(value)
        }
    }
}

fn cmd_object(args: ObjectArgs) -> Result<Value> {
    match args.command {
        ObjectCommand::Add(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            if project.objects.iter().any(|o| o.name == a.name) {
                bail!(
                    "object '{}' already exists (use 'object move' or 'object remove')",
                    a.name
                );
            }
            let position = parse_position(&a.position, "--position")?;
            let kind = match a.kind.to_ascii_lowercase().as_str() {
                "box" => MeshObjectKind::Box {
                    width: a.width.ok_or_else(|| anyhow!("box needs --width"))?,
                    depth: a.depth.ok_or_else(|| anyhow!("box needs --depth"))?,
                    height: a.height.ok_or_else(|| anyhow!("box needs --height"))?,
                },
                "cylinder" => MeshObjectKind::Cylinder {
                    radius: a.radius.ok_or_else(|| anyhow!("cylinder needs --radius"))?,
                    height: a.height.ok_or_else(|| anyhow!("cylinder needs --height"))?,
                    segments: a.segments.unwrap_or(16),
                },
                "cone" => MeshObjectKind::Cone {
                    radius: a.radius.ok_or_else(|| anyhow!("cone needs --radius"))?,
                    height: a.height.ok_or_else(|| anyhow!("cone needs --height"))?,
                    segments: a.segments.unwrap_or(16),
                },
                "obj" => {
                    let path = a
                        .obj
                        .as_ref()
                        .ok_or_else(|| anyhow!("kind obj needs --obj FILE"))?;
                    load_obj_file(path)
                        .with_context(|| format!("cannot import OBJ {}", path.display()))?
                }
                "stl" => {
                    let path = a
                        .stl
                        .as_ref()
                        .ok_or_else(|| anyhow!("kind stl needs --stl FILE"))?;
                    terrane_core::objects::load_stl_file(path)
                        .with_context(|| format!("cannot import STL {}", path.display()))?
                }
                "gltf" | "glb" => {
                    let path = a
                        .gltf
                        .as_ref()
                        .ok_or_else(|| anyhow!("kind gltf needs --gltf FILE"))?;
                    load_gltf_file(path)
                        .with_context(|| format!("cannot import glTF/GLB {}", path.display()))?
                }
                other => {
                    bail!("unknown object kind '{other}' (choose box, cylinder, cone, obj, stl, gltf)")
                }
            };
            let mut obj = MeshObject::new(a.name.clone(), kind, position);
            obj.rotation_deg = a.rotation;
            obj.rotation_x_deg = a.rotation_x;
            obj.rotation_z_deg = a.rotation_z;
            obj.scale = a.scale;
            obj.scale_x = a.scale_x;
            obj.scale_y = a.scale_y;
            obj.scale_z = a.scale_z;
            obj.snap_to_terrain = !a.no_snap;
            obj.offset_m = a.offset;
            obj.validate().map_err(|e| anyhow!("{e}"))?;
            project.objects.push(obj.clone());
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "object add",
                    "object": object_summary(&obj),
                    "objects": project.objects.len(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Added object '{}' ({}) at ({:.3}, {:.3}) to {} ({} objects)",
                        obj.name,
                        obj.kind.as_str(),
                        obj.position[0],
                        obj.position[1],
                        out.display(),
                        project.objects.len()
                    );
                }
            }
            Ok(value)
        }
        ObjectCommand::List(a) => {
            let project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let objects: Vec<Value> = project.objects.iter().map(object_summary).collect();
            let value = json!({
                "command": "object list",
                "input": a.input.display().to_string(),
                "count": objects.len(),
                "objects": objects,
            });
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else if project.objects.is_empty() {
                    println!("No objects");
                } else {
                    for o in &project.objects {
                        println!(
                            "{}: {} at ({:.3}, {:.3}), rotation {:.1} deg, scale {:.2}, snap {}, offset {:.2} m",
                            o.name, o.kind.as_str(), o.position[0], o.position[1], o.rotation_deg, o.scale, yes_no(o.snap_to_terrain), o.offset_m
                        );
                    }
                }
            }
            Ok(value)
        }
        ObjectCommand::Move(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let Some(obj) = project.objects.iter_mut().find(|o| o.name == a.name) else {
                bail!("object '{}' not found", a.name);
            };
            if let Some(pos) = &a.position {
                obj.position = parse_position(pos, "--position")?;
            }
            if let Some(v) = a.rotation {
                obj.rotation_deg = v;
            }
            if let Some(v) = a.rotation_x {
                obj.rotation_x_deg = v;
            }
            if let Some(v) = a.rotation_z {
                obj.rotation_z_deg = v;
            }
            if let Some(v) = a.scale {
                obj.scale = v;
            }
            if let Some(v) = a.scale_x {
                obj.scale_x = v;
            }
            if let Some(v) = a.scale_y {
                obj.scale_y = v;
            }
            if let Some(v) = a.scale_z {
                obj.scale_z = v;
            }
            if let Some(v) = a.offset {
                obj.offset_m = v;
            }
            if a.snap {
                obj.snap_to_terrain = true;
            }
            if a.no_snap {
                obj.snap_to_terrain = false;
            }
            obj.validate().map_err(|e| anyhow!("{e}"))?;
            let summary = object_summary(obj);
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "object move",
                    "object": summary,
                    "objects": project.objects.len(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Moved object '{}' to ({:.3}, {:.3}) in {}",
                        a.name,
                        summary["position"][0],
                        summary["position"][1],
                        out.display()
                    );
                }
            }
            Ok(value)
        }
        ObjectCommand::Remove(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let Some(pos) = project.objects.iter().position(|o| o.name == a.name) else {
                bail!("object '{}' not found", a.name);
            };
            let removed = project.objects.remove(pos);
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "object remove",
                    "name": a.name,
                    "removed": true,
                    "kind": removed.kind.as_str(),
                    "objects": project.objects.len(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Removed object '{}' ({} objects left)",
                        a.name,
                        project.objects.len()
                    );
                }
            }
            Ok(value)
        }
        ObjectCommand::Duplicate(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let Some(src) = project.objects.iter().find(|o| o.name == a.name).cloned() else {
                bail!("object '{}' not found", a.name);
            };
            let new_name = match &a.new_name {
                Some(n) if n == &a.name => bail!("new name '{n}' must differ from the source"),
                Some(n) if project.objects.iter().any(|o| &o.name == n) => {
                    bail!("object '{n}' already exists")
                }
                Some(n) => n.clone(),
                None => unique_copy_name(&a.name, |n| project.objects.iter().any(|o| o.name == n)),
            };
            let mut copy = src.clone();
            copy.name = new_name.clone();
            copy.validate().map_err(|e| anyhow!("{e}"))?;
            project.objects.push(copy);
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let summary = object_summary(&project.objects[project.objects.len() - 1]);
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "object duplicate",
                    "source": a.name,
                    "object": summary,
                    "objects": project.objects.len(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Duplicated object '{}' as '{}' in {} ({} objects)",
                        a.name,
                        new_name,
                        out.display(),
                        project.objects.len()
                    );
                }
            }
            Ok(value)
        }
        ObjectCommand::Csg(a) => {
            let op = CsgOp::parse(&a.op).ok_or_else(|| {
                anyhow!(
                    "unknown CSG op '{}' (choose union, subtract or intersect)",
                    a.op
                )
            })?;
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let target = a.b.trim().eq_ignore_ascii_case("terrain");
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            if target {
                let obj = project
                    .objects
                    .iter()
                    .find(|o| o.name == a.a)
                    .cloned()
                    .ok_or_else(|| anyhow!("object '{}' not found", a.a))?;
                let report = csg_terrain_heightfield(&mut project.heightfield, &obj, op)
                    .map_err(|e| anyhow!("{e}"))?;
                let summary = object_summary(&obj);
                let value = save_project_report(
                    &project,
                    &out,
                    json!({
                        "command": "object csg",
                        "op": op.as_str(),
                        "target": "terrain",
                        "object": summary,
                        "report": {
                            "covered_cells": report.covered_cells,
                            "changed_cells": report.changed_cells,
                            "max_delta_m": report.max_delta_m,
                        },
                        "objects": project.objects.len(),
                    }),
                )?;
                if print_enabled() {
                    if a.json {
                        println!("{}", serde_json::to_string_pretty(&value)?);
                    } else {
                        println!(
                            "CSG {} '{}' with terrain: {} cells covered, {} changed, max delta {:.2} m in {}",
                            op.as_str(),
                            a.a,
                            report.covered_cells,
                            report.changed_cells,
                            report.max_delta_m,
                            out.display()
                        );
                    }
                }
                Ok(value)
            } else {
                let b_name = a.b.trim().to_string();
                let b_obj = project
                    .objects
                    .iter()
                    .find(|o| o.name == b_name)
                    .cloned()
                    .ok_or_else(|| anyhow!("object '{b_name}' not found"))?;
                let a_obj = project
                    .objects
                    .iter()
                    .find(|o| o.name == a.a)
                    .cloned()
                    .ok_or_else(|| anyhow!("object '{}' not found", a.a))?;
                let result_name = a
                    .name
                    .clone()
                    .unwrap_or_else(|| format!("{}_{}_{}", a.a, op.as_str(), b_name));
                if result_name == a.a || result_name == b_name {
                    bail!("result name '{result_name}' must differ from the input objects");
                }
                if project.objects.iter().any(|o| o.name == result_name) {
                    bail!("object '{result_name}' already exists");
                }
                let result =
                    csg_mesh_objects(&project.heightfield, &a_obj, &b_obj, op, &result_name)
                        .map_err(|e| anyhow!("{e}"))?;
                project.objects.push(result);
                let summary = object_summary(&project.objects[project.objects.len() - 1]);
                let value = save_project_report(
                    &project,
                    &out,
                    json!({
                        "command": "object csg",
                        "op": op.as_str(),
                        "target": "object",
                        "a": a.a,
                        "b": b_name,
                        "result": summary,
                        "objects": project.objects.len(),
                    }),
                )?;
                if print_enabled() {
                    if a.json {
                        println!("{}", serde_json::to_string_pretty(&value)?);
                    } else {
                        println!(
                            "CSG {} '{}' and '{}' -> '{}' in {} ({} objects)",
                            op.as_str(),
                            a.a,
                            b_name,
                            result_name,
                            out.display(),
                            project.objects.len()
                        );
                    }
                }
                Ok(value)
            }
        }
    }
}

fn parse_f32_list(text: &str, flag: &str) -> Result<Vec<f32>> {
    let mut out = Vec::new();
    for part in text.split(',').map(|v| v.trim()).filter(|v| !v.is_empty()) {
        let v: f32 = part
            .parse()
            .with_context(|| format!("bad number '{part}' in {flag}"))?;
        out.push(v);
    }
    if out.is_empty() {
        bail!("{flag} is empty");
    }
    Ok(out)
}

fn material_summary(layer: &MaterialLayer) -> Value {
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
    })
}

fn material_layers_json(project: &format::Project) -> Value {
    let layers: Vec<Value> = project.materials.iter().map(material_summary).collect();
    let weights = project.splat.as_ref().map(|s| {
        s.materials
            .iter()
            .zip(s.weights.iter())
            .map(|(name, plane)| {
                let mean = if plane.is_empty() {
                    0.0
                } else {
                    plane.iter().map(|&v| v as f64).sum::<f64>() as f32 / plane.len() as f32
                };
                let max = plane.iter().copied().fold(0.0f32, f32::max);
                json!({"name": name, "mean": mean, "max": max})
            })
            .collect::<Vec<_>>()
    });
    json!({
        "count": layers.len(),
        "layers": layers,
        "weights": weights,
    })
}

fn pad_summary(p: &PadSpec) -> Value {
    json!({
        "name": p.name,
        "center": p.center,
        "radius_m": p.radius_m,
        "falloff_m": p.falloff_m,
        "height_m": p.height_m,
    })
}

fn cmd_material(command: MaterialCommand) -> Result<Value> {
    match command {
        MaterialCommand::List(a) => {
            let project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let layers: Vec<Value> = project.materials.iter().map(material_summary).collect();
            let value = json!({
                "command": "material list",
                "input": a.input.display().to_string(),
                "count": layers.len(),
                "layers": layers,
                "weights": project.splat.as_ref().map(|sp| sp.materials.clone()),
            });
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else if project.materials.is_empty() {
                    println!("No material layers");
                } else {
                    for (i, m) in project.materials.iter().enumerate() {
                        println!(
                            "{}: {} colour ({},{},{}) roughness {:.2} textures {}/{}/{} muted {} slope {:.0}-{:.0} deg height {:.2}-{:.2} curvature {:.2}..{:.2} tiling {:.1}",
                            i,
                            m.name,
                            m.colour[0],
                            m.colour[1],
                            m.colour[2],
                            m.roughness,
                            m.colour_texture.as_deref().unwrap_or("-"),
                            m.roughness_texture.as_deref().unwrap_or("-"),
                            m.normal_texture.as_deref().unwrap_or("-"),
                            yes_no(m.muted),
                            m.slope_min_deg,
                            m.slope_max_deg,
                            m.height_min,
                            m.height_max,
                            m.curvature_min,
                            m.curvature_max,
                            m.tiling
                        );
                    }
                }
            }
            Ok(value)
        }
        MaterialCommand::Add(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let index = project.add_material(&a.name).map_err(|e| anyhow!("{e}"))?;
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "material add",
                    "name": a.name,
                    "index": index,
                    "materials": project.materials.len(),
                    "layers": project.materials.iter().map(material_summary).collect::<Vec<_>>(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Added material '{}' at index {} in {} ({} materials)",
                        a.name,
                        index,
                        out.display(),
                        project.materials.len()
                    );
                }
            }
            Ok(value)
        }
        MaterialCommand::Remove(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            project
                .remove_material(&a.name)
                .map_err(|e| anyhow!("{e}"))?;
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "material remove",
                    "name": a.name,
                    "removed": true,
                    "materials": project.materials.len(),
                    "layers": project.materials.iter().map(material_summary).collect::<Vec<_>>(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Removed material '{}' in {} ({} materials left)",
                        a.name,
                        out.display(),
                        project.materials.len()
                    );
                }
            }
            Ok(value)
        }
        MaterialCommand::Move(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let current = project
                .splat
                .as_ref()
                .ok_or_else(|| anyhow!("project has no materials"))?
                .material_index(&a.name)
                .map_err(|e| anyhow!("{e}"))?;
            let target = if let Some(to) = a.to {
                to
            } else if a.up {
                current.saturating_sub(1)
            } else if a.down {
                (current + 1).min(project.materials.len().saturating_sub(1))
            } else {
                bail!("give a target with --to INDEX, --up or --down");
            };
            let index = project
                .move_material(&a.name, target)
                .map_err(|e| anyhow!("{e}"))?;
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "material move",
                    "name": a.name,
                    "from": current,
                    "to": index,
                    "layers": project.materials.iter().map(material_summary).collect::<Vec<_>>(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Moved material '{}' from index {} to {} in {}",
                        a.name,
                        current,
                        index,
                        out.display()
                    );
                }
            }
            Ok(value)
        }
        MaterialCommand::Mute(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            if a.muted && a.unmute {
                bail!("use either --muted or --unmute, not both");
            }
            let muted = !a.unmute;
            project
                .set_material_muted(&a.name, muted)
                .map_err(|e| anyhow!("{e}"))?;
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let layer = project
                .materials
                .iter()
                .find(|m| m.name == a.name)
                .map(material_summary);
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "material mute",
                    "name": a.name,
                    "muted": muted,
                    "layer": layer,
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "{} material '{}' in {}",
                        if muted { "Muted" } else { "Unmuted" },
                        a.name,
                        out.display()
                    );
                }
            }
            Ok(value)
        }
        MaterialCommand::Texture(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let kind = match a.kind.to_ascii_lowercase().as_str() {
                "albedo" | "colour" | "color" => TextureKind::Albedo,
                "roughness" => TextureKind::Roughness,
                "normal" => TextureKind::Normal,
                other => bail!("unknown texture kind '{other}' (choose albedo, roughness, normal)"),
            };
            let clear = a.texture == "-";
            let tex = if clear {
                None
            } else {
                Some(a.texture.as_str())
            };
            project
                .set_material_texture(&a.name, kind, tex)
                .map_err(|e| anyhow!("{e}"))?;
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let layer = project
                .materials
                .iter()
                .find(|m| m.name == a.name)
                .map(material_summary);
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "material texture",
                    "name": a.name,
                    "kind": kind.as_str(),
                    "texture": if clear { Value::Null } else { json!(a.texture) },
                    "layer": layer,
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Set {} texture of material '{}' to {} in {}",
                        kind.as_str(),
                        a.name,
                        if clear { "none" } else { a.texture.as_str() },
                        out.display()
                    );
                }
            }
            Ok(value)
        }
        MaterialCommand::Auto(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let started = Instant::now();
            apply_auto_weights(&mut project).map_err(|e| anyhow!("{e}"))?;
            let elapsed = started.elapsed().as_secs_f64() * 1000.0;
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "material auto",
                    "materials": project.materials.len(),
                    "layers": project.materials.iter().map(material_summary).collect::<Vec<_>>(),
                    "weights": project.splat.as_ref().map(|sp| {
                        sp.materials.iter().zip(sp.weights.iter()).map(|(name, plane)| {
                            let mean = if plane.is_empty() { 0.0 } else {
                                plane.iter().map(|&v| v as f64).sum::<f64>() as f32 / plane.len() as f32
                            };
                            json!({"name": name, "mean": mean})
                        }).collect::<Vec<_>>()
                    }),
                    "elapsed_ms": elapsed,
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Generated automatic weights for {} materials in {} in {:.1} ms",
                        project.materials.len(),
                        out.display(),
                        elapsed
                    );
                }
            }
            Ok(value)
        }
        MaterialCommand::Paint(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let report = project
                .paint_material(&a.name, a.x, a.y, a.radius, a.strength)
                .map_err(|e| anyhow!("{e}"))?;
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "material paint",
                    "name": a.name,
                    "paint": report,
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Painted material '{}' at ({:.3}, {:.3}) in {} ({} cells changed, max {:.3})",
                        a.name,
                        a.x,
                        a.y,
                        out.display(),
                        report.changed_cells,
                        report.max_delta
                    );
                }
            }
            Ok(value)
        }
        MaterialCommand::Export(a) => {
            let project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let splat = project
                .splat
                .as_ref()
                .ok_or_else(|| anyhow!("project has no material layers or splat map"))?;
            if project.materials.is_empty() {
                bail!("project has no material layers");
            }
            let started = Instant::now();
            let paths = export_material_maps(
                &project.heightfield,
                &project.materials,
                splat,
                &project.textures,
                &a.out_dir,
                &a.prefix,
            )
            .map_err(|e| anyhow!("{e}"))?;
            let elapsed = started.elapsed().as_secs_f64() * 1000.0;
            let files: Vec<Value> = paths
                .iter()
                .map(|p| json!(p.display().to_string()))
                .collect();
            let packed: Vec<Value> = paths
                .iter()
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.contains("-packed-"))
                        .unwrap_or(false)
                })
                .map(|p| json!(p.display().to_string()))
                .collect();
            let value = json!({
                "command": "material export",
                "input": a.input.display().to_string(),
                "out_dir": a.out_dir.display().to_string(),
                "prefix": a.prefix,
                "layers": splat.materials.len(),
                "files": files,
                "packed": packed,
                "elapsed_ms": elapsed,
            });
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Exported {} material maps ({} weight planes, {} packed splat maps, albedo, roughness, combined normal) to {} in {:.0} ms",
                        paths.len(),
                        splat.materials.len(),
                        packed.len(),
                        a.out_dir.display(),
                        elapsed
                    );
                }
            }
            Ok(value)
        }
    }
}

fn cmd_pad(command: PadCommand) -> Result<Value> {
    match command {
        PadCommand::Add(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let pad = PadSpec::new(a.name.clone(), [a.x, a.y], a.radius_m, a.falloff_m)
                .with_height(a.height_m);
            pad.validate().map_err(|e| anyhow!("{e}"))?;
            let replaced = match project.pads.iter().position(|p| p.name == pad.name) {
                Some(i) => {
                    project.pads[i] = pad.clone();
                    true
                }
                None => {
                    project.pads.push(pad.clone());
                    false
                }
            };
            let changed_cells = flatten_pads(&mut project.heightfield, &project.pads)
                .map_err(|e| anyhow!("{e}"))?;
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "pad add",
                    "name": pad.name,
                    "replaced": replaced,
                    "pad": pad_summary(&pad),
                    "changed_cells": changed_cells,
                    "pads": project.pads.len(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Flattened pad '{}' at ({:.3}, {:.3}) in {} ({} cells changed, {} pads)",
                        pad.name,
                        a.x,
                        a.y,
                        out.display(),
                        changed_cells,
                        project.pads.len()
                    );
                }
            }
            Ok(value)
        }
        PadCommand::List(a) => {
            let project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let pads: Vec<Value> = project.pads.iter().map(pad_summary).collect();
            let value = json!({
                "command": "pad list",
                "input": a.input.display().to_string(),
                "count": pads.len(),
                "pads": pads,
            });
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else if project.pads.is_empty() {
                    println!("No pads");
                } else {
                    for p in &project.pads {
                        println!(
                            "{}: centre ({:.3}, {:.3}), radius {:.1} m, falloff {:.1} m, height {}",
                            p.name,
                            p.center[0],
                            p.center[1],
                            p.radius_m,
                            p.falloff_m,
                            p.height_m
                                .map(|h| format!("{h:.1} m"))
                                .unwrap_or_else(|| "terrain".to_string())
                        );
                    }
                }
            }
            Ok(value)
        }
        PadCommand::Remove(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let Some(pos) = project.pads.iter().position(|p| p.name == a.name) else {
                bail!("pad '{}' not found", a.name);
            };
            project.pads.remove(pos);
            let out = a.out.clone().unwrap_or_else(|| a.input.clone());
            let value = save_project_report(
                &project,
                &out,
                json!({
                    "command": "pad remove",
                    "name": a.name,
                    "removed": true,
                    "pads": project.pads.len(),
                }),
            )?;
            if print_enabled() {
                if a.json {
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!(
                        "Removed pad '{}' ({} pads left; terrain unchanged)",
                        a.name,
                        project.pads.len()
                    );
                }
            }
            Ok(value)
        }
    }
}

fn cmd_export(args: ExportArgs) -> Result<Value> {
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let hf = project.heightfield.clone();
    let fmt = args.format.to_ascii_lowercase();
    let started = Instant::now();
    let mut stride_used: Option<usize> = None;
    let mut map_used: Option<String> = None;
    let mut raster_info: Option<terrane_core::RasterInfo> = None;
    let mut scene_report: Option<terrane_core::GltfExportReport> = None;
    let mut baked_layers: Vec<String> = Vec::new();
    let mut dropped_layers: Vec<String> = Vec::new();
    let layer_names = terrane_core::baked_layer_names(&project.masks, project.splat.as_ref());
    match fmt.as_str() {
        "png16" => {
            let map_name = args.map.as_deref().unwrap_or("height");
            let kind = MapKind::parse(map_name).map_err(|e| anyhow!("{e}"))?;
            if args.bake_layers {
                if kind != MapKind::Height {
                    bail!("--bake-layers applies to the height map (png16 cannot store masks or splats; use exr16, exr32, tiff16, tiff32, geotiff16 or geotiff32)");
                }
                dropped_layers = layer_names;
            }
            map_used = Some(kind.name().to_string());
            maps::save_map_png16(&hf, kind, &args.out).map_err(|e| anyhow!("{e}"))?;
        }
        "png8" => {
            let map_name = args.map.as_deref().unwrap_or("shaded");
            if args.bake_layers {
                if !map_name.eq_ignore_ascii_case("height") {
                    bail!("--bake-layers applies to the height map (png8 cannot store masks or splats; use exr16, exr32, tiff16, tiff32, geotiff16 or geotiff32)");
                }
                dropped_layers = layer_names;
            }
            if matches!(
                map_name.to_ascii_lowercase().as_str(),
                "albedo" | "baked" | "material"
            ) {
                let baked = bake_color(
                    &hf,
                    &project.masks,
                    project.splat.as_ref(),
                    &project.textures,
                    &project.albedo,
                )
                .map_err(|e| anyhow!("{e}"))?;
                map_used = Some("albedo".to_string());
                baked
                    .save_albedo_png(&args.out)
                    .map_err(|e| anyhow!("{e}"))?;
            } else {
                let kind = MapKind::parse(map_name).map_err(|e| anyhow!("{e}"))?;
                map_used = Some(kind.name().to_string());
                if kind == MapKind::Normal {
                    maps::save_normal_map_png(&hf, &args.out, args.normal_strength)
                        .map_err(|e| anyhow!("{e}"))?;
                } else {
                    maps::save_map_png(&hf, kind, &args.out, !args.grey)
                        .map_err(|e| anyhow!("{e}"))?;
                }
            }
        }
        "raw16" => {
            if args.bake_layers {
                dropped_layers = layer_names;
            }
            maps::save_raw16(&args.out, &hf).map_err(|e| anyhow!("{e}"))?;
        }
        "raw32" => {
            if args.bake_layers {
                dropped_layers = layer_names;
            }
            maps::save_raw32(&args.out, &hf).map_err(|e| anyhow!("{e}"))?;
        }
        "obj" | "stl" => {
            let stride = args
                .stride
                .unwrap_or_else(|| mesh::mesh_stride(hf.width, hf.height, args.max_vertices));
            if stride == 0 {
                bail!("--stride must be at least 1");
            }
            stride_used = Some(stride);
            let include_objects = !args.no_objects && !project.objects.is_empty();
            if fmt == "obj" {
                if include_objects {
                    mesh::export_obj_scene(&hf, &project.objects, &args.out, stride)
                        .map_err(|e| anyhow!("{e}"))?;
                } else {
                    mesh::export_obj(&hf, &args.out, stride).map_err(|e| anyhow!("{e}"))?;
                }
            } else if include_objects {
                mesh::export_stl_scene(&hf, &project.objects, &args.out, stride)
                    .map_err(|e| anyhow!("{e}"))?;
            } else {
                mesh::export_stl(&hf, &args.out, stride).map_err(|e| anyhow!("{e}"))?;
            }
        }
        "gltf" | "glb" => {
            let stride = args
                .stride
                .unwrap_or_else(|| mesh::mesh_stride(hf.width, hf.height, args.max_vertices));
            if stride == 0 {
                bail!("--stride must be at least 1");
            }
            stride_used = Some(stride);
            let report = if fmt == "glb" {
                export_glb_scene(&project, &args.out, stride)
            } else {
                export_gltf_scene(&project, &args.out, stride)
            }
            .map_err(|e| anyhow!("{e}"))?;
            scene_report = Some(report);
        }
        "exr16" | "exr32" | "tiff16" | "tiff32" | "geotiff16" | "geotiff32" => {
            let rf = RasterFormat::parse(&fmt).map_err(|e| anyhow!("{e}"))?;
            let map_name = args.map.as_deref().unwrap_or("height");
            let kind = MapKind::parse(map_name).map_err(|e| anyhow!("{e}"))?;
            let georef = if rf.is_georeferenced() {
                Some(
                    GeoRef::from_heightfield(&hf, args.origin_x, args.origin_y, args.pixel_size)
                        .map_err(|e| anyhow!("{e}"))?,
                )
            } else {
                None
            };
            if args.bake_layers {
                if kind != MapKind::Height {
                    bail!("--bake-layers applies to the height map (leave --map unset or set --map height)");
                }
                let (info, layers) = interchange::write_raster_with_layers(
                    &args.out,
                    &hf,
                    &project.masks,
                    project.splat.as_ref(),
                    rf,
                    georef,
                )
                .map_err(|e| anyhow!("{e}"))?;
                map_used = Some("height".to_string());
                raster_info = Some(info);
                baked_layers = layers;
            } else {
                let info = interchange::write_raster_with_normal_strength(
                    &args.out,
                    &hf,
                    rf,
                    kind,
                    georef,
                    args.normal_strength,
                )
                .map_err(|e| anyhow!("{e}"))?;
                map_used = Some(kind.name().to_string());
                raster_info = Some(info);
            }
        }
        other => {
            bail!(
                "unknown export format '{other}' (choose png16, png8, raw16, raw32, obj, stl, gltf, glb, exr16, exr32, tiff16, tiff32, geotiff16, geotiff32)"
            )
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
        "objects": if matches!(fmt.as_str(), "obj" | "stl" | "gltf" | "glb") && !args.no_objects { project.objects.len() } else { 0 },
        "scene": scene_report,
        "channels": raster_info.as_ref().map(|i| i.channels),
        "sample": raster_info.as_ref().map(|i| i.sample),
        "georeferenced": raster_info.as_ref().map(|i| i.georeferenced),
        "origin_x": if raster_info.as_ref().is_some_and(|i| i.georeferenced) { Some(args.origin_x) } else { None },
        "origin_y": if raster_info.as_ref().is_some_and(|i| i.georeferenced) { Some(args.origin_y) } else { None },
        "pixel_size": if raster_info.as_ref().is_some_and(|i| i.georeferenced) {
            args.pixel_size.or(Some(hf.meta.world_size_m as f64 / hf.width as f64))
        } else {
            None
        },
        "baked_layers": baked_layers,
        "dropped_layers": dropped_layers,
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
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let hf = project.heightfield.clone();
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
    let material = if mode != terrane_render::RenderMode::Wireframe {
        let has_albedo = !project.albedo.layers.is_empty();
        let has_roughness = project.albedo.roughness.texture.is_some()
            || (project.albedo.roughness.base - 0.55).abs() > 1e-6;
        let has_normal = project.albedo.normal.texture.is_some();
        if has_albedo || has_roughness || has_normal {
            let baked = bake_color(
                &hf,
                &project.masks,
                project.splat.as_ref(),
                &project.textures,
                &project.albedo,
            )
            .map_err(|e| anyhow!("{e}"))?;
            Some(
                terrane_render::MaterialMaps::from_baked(
                    &baked,
                    has_albedo,
                    has_roughness,
                    has_normal,
                )
                .map_err(|e| anyhow!("{e}"))?,
            )
        } else {
            None
        }
    } else {
        None
    };
    let has_material = material.is_some();
    let objects =
        terrane_render::objects_from_meshes(&hf, &project.objects).map_err(|e| anyhow!("{e}"))?;
    let object_count = objects.len();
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
        material,
        objects,
        selected_object: None,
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
        "driver": image.driver,
        "driver_info": image.driver_info,
        "material": has_material,
        "objects": object_count,
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Rendered {} -> {} ({}x{}, {:?}, {}) in {:.0} ms on {} [{}] driver {} ({})",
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
            image.backend,
            image.driver,
            image.driver_info
        );
    }
    Ok(value)
}

fn cmd_set_meta(args: SetMetaArgs) -> Result<Value> {
    let mut project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let hf = &mut project.heightfield;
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
    format::save_project(&out, &project).context("cannot save .terrane file")?;
    let value = json!({
        "output": out.display().to_string(),
        "before": meta_before,
        "meta": project.heightfield.meta,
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
            project.heightfield.meta.name,
            project.heightfield.meta.world_size_m,
            project.heightfield.meta.height_scale_m,
            project.heightfield.meta.sea_level_m,
            project.heightfield.meta.seed
        );
    }
    Ok(value)
}

fn prompt_plan_fields(plan: &terrane_core::PromptPlan) -> Value {
    json!({
        "source": plan.source,
        "model": plan.model,
        "endpoint": plan.endpoint,
        "disclosure": plan.disclosure,
        "text": plan.text,
        "seed": plan.seed,
        "preset": plan.preset,
        "keywords": plan.keywords,
        "meta": plan.meta,
        "steps": plan.steps,
        "graph": {
            "nodes": plan.graph.nodes.len(),
            "connections": plan.graph.connections.len(),
        },
        "rivers": plan.rivers.len(),
        "roads": plan.roads.len(),
        "objects": plan.objects.iter().map(|o| o.name.clone()).collect::<Vec<_>>(),
        "materials": plan.materials,
        "splats": plan.splats.len(),
        "albedo_layers": plan.albedo_layers.len(),
    })
}

fn cmd_prompt(args: PromptArgs) -> Result<Value> {
    if args.apply && args.out.is_none() {
        bail!("prompt --apply requires --out PATH for the output .terrane project");
    }
    let started = Instant::now();
    let plan = terrane_core::plan_for(
        &args.text,
        args.seed,
        args.offline,
        args.model_endpoint.as_deref(),
        args.model.as_deref(),
    )
    .map_err(|e| anyhow!("{e}"))?;
    plan.validate().map_err(|e| anyhow!("{e}"))?;
    let fields = prompt_plan_fields(&plan);
    let value = if args.apply {
        let out = args.out.clone().expect("checked above");
        let w = args.width.unwrap_or(args.size);
        let h = args.height.unwrap_or(args.size);
        let project = plan.apply(w, h).map_err(|e| anyhow!("{e}"))?;
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        let mut extra = fields.clone();
        if let Value::Object(map) = &mut extra {
            map.insert("applied".into(), json!(true));
            map.insert("elapsed_ms".into(), json!(elapsed));
            map.insert("plan".into(), fields);
            map.insert("prompt_plan".into(), json!(plan));
        }
        save_project_report(&project, &out, extra)?
    } else {
        let mut value = fields.clone();
        if let Value::Object(map) = &mut value {
            map.insert("applied".into(), json!(false));
            map.insert("plan".into(), fields.clone());
            map.insert("prompt_plan".into(), json!(plan));
        }
        value
    };
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!("Prompt proposal ({}):", plan.source);
        println!("  {}", plan.disclosure);
        println!("  Preset: {}", plan.preset);
        println!("  Seed: {}", plan.seed);
        if !plan.keywords.is_empty() {
            println!("  Keywords: {}", plan.keywords.join(", "));
        }
        println!(
            "  Graph: {} nodes, {} connections",
            plan.graph.nodes.len(),
            plan.graph.connections.len()
        );
        println!("  Steps:");
        for step in &plan.steps {
            println!("    - {step}");
        }
        if args.apply {
            println!(
                "Applied proposal -> {} ({}x{}) in {:.0} ms",
                value["output"].as_str().unwrap_or(""),
                value["width"],
                value["height"],
                value["elapsed_ms"].as_f64().unwrap_or(0.0)
            );
        } else {
            println!("Nothing was applied or written. Re-run with --apply --out PATH to build the project.");
        }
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
    let river_list = river_presets();
    let road_list = road_presets();
    let object_list = object_presets();
    let value = json!({
        "terrain_presets": list,
        "erosion_presets": presets::EROSION_PRESET_NAMES,
        "prompt_presets": prompt_list,
        "river_presets": river_list,
        "road_presets": road_list,
        "object_presets": object_list.iter().map(object_summary).collect::<Vec<_>>(),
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
        println!("Prompt presets:");
        for p in presets::list_prompt() {
            println!("  {:<20} {}", p.name, p.description);
        }
        println!(
            "River presets:  {}",
            river_list
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        println!(
            "Road presets:   {}",
            road_list
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        println!(
            "Object presets: {}",
            object_list
                .iter()
                .map(|o| o.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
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
            if cmd == "graph"
                || cmd == "mask"
                || cmd == "splat"
                || cmd == "material"
                || cmd == "pad"
                || cmd == "texture"
                || cmd == "albedo"
                || cmd == "river"
                || cmd == "road"
                || cmd == "object"
                || cmd == "tile"
                || cmd == "process"
                || cmd == "plugin"
            {
                let action = obj
                    .get("action")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow!("batch job {i} ('{cmd}') needs a string 'action'"))?;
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

/// Resolve the optional erosion mask and combine it with protection for stored
/// river and road corridors when `protect` is true.
fn protected_mask(
    project: &format::Project,
    mask_arg: &Option<String>,
    protect: bool,
    margin_m: f32,
    feather_m: f32,
) -> Result<Option<Vec<f32>>> {
    let base = match mask_arg {
        Some(arg) => Some(resolve_mask(project, arg)?),
        None => None,
    };
    if !protect {
        return Ok(base);
    }
    let has_paths = project.rivers.iter().any(|r| r.enabled)
        || project.roads.iter().any(|r| r.enabled)
        || !project.pads.is_empty()
        || project.masks.iter().any(|m| m.name == "protect");
    if !has_paths {
        bail!(
            "--protect needs at least one stored river or road, flat pad or a painted mask named 'protect' (carve or paint one first)"
        );
    }
    let protection = project_protect_mask(
        &project.heightfield,
        &project.rivers,
        &project.roads,
        &project.pads,
        &project.masks,
        margin_m,
        feather_m,
    )
    .map_err(|e| anyhow!("{e}"))?;
    let combined = terrane_core::protect::combine_with_mask(base.as_deref(), &protection)
        .map_err(|e| anyhow!("{e}"))?;
    Ok(Some(combined))
}

#[allow(clippy::too_many_arguments)]
fn run_process(
    input: &Path,
    out: &Path,
    mask_arg: &Option<String>,
    protect: bool,
    protect_margin_m: f32,
    protect_feather_m: f32,
    params: ProcessParams,
    json_out: bool,
) -> Result<Value> {
    let mut project =
        format::load_project(input).with_context(|| format!("cannot load {}", input.display()))?;
    let mask = protected_mask(
        &project,
        mask_arg,
        protect,
        protect_margin_m,
        protect_feather_m,
    )?;
    let started = Instant::now();
    let report = params
        .apply_masked(&mut project.heightfield, mask.as_deref())
        .map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = save_project_report(
        &project,
        out,
        json!({
            "process": report,
            "params": params,
            "mask": mask_arg,
            "protect": protect,
            "protect_margin_m": protect_margin_m,
            "protect_feather_m": protect_feather_m,
            "elapsed_ms": elapsed,
        }),
    )?;
    if !print_enabled() {
        return Ok(value);
    }
    if json_out {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Ran {} on {} -> {}: {} eroded cells, {} deposited cells, total erosion {:.5}, total deposition {:.5} in {:.0} ms",
            report.operator,
            input.display(),
            out.display(),
            report.eroded_cells,
            report.deposited_cells,
            report.total_erosion,
            report.total_deposition,
            elapsed
        );
    }
    Ok(value)
}

fn seed_or_project(seed: Option<u64>, input: &Path) -> Result<u64> {
    match seed {
        Some(s) => Ok(s),
        None => Ok(format::load_project(input)?.heightfield.meta.seed),
    }
}

fn cmd_process(args: ProcessArgs) -> Result<Value> {
    match args.command {
        ProcessCommand::Fluvial(a) => {
            let p = FluvialParams {
                iterations: a.iterations,
                precipitation: a.precipitation,
                erodibility: a.erodibility,
                m: a.m,
                n: a.n,
                dt: a.dt,
                deposition_rate: a.deposition_rate,
                max_incision: a.max_incision,
                seed: seed_or_project(a.seed, &a.input)?,
            };
            run_process(
                &a.input,
                &a.out,
                &a.mask,
                a.protect,
                a.protect_margin_m,
                a.protect_feather_m,
                ProcessParams::Fluvial(p),
                a.json,
            )
        }
        ProcessCommand::Coastal(a) => {
            let p = CoastalParams {
                iterations: a.iterations,
                sea_level: a.sea_level,
                wave_azimuth_deg: a.wave_azimuth_deg,
                wave_height_m: a.wave_height_m,
                wave_power: a.wave_power,
                max_erosion: a.max_erosion,
                seed: seed_or_project(a.seed, &a.input)?,
            };
            run_process(
                &a.input,
                &a.out,
                &a.mask,
                a.protect,
                a.protect_margin_m,
                a.protect_feather_m,
                ProcessParams::Coastal(p),
                a.json,
            )
        }
        ProcessCommand::Wind(a) => {
            let p = WindParams {
                iterations: a.iterations,
                wind_azimuth_deg: a.wind_azimuth_deg,
                strength: a.strength,
                saltation_length: a.saltation_length,
                max_erosion: a.max_erosion,
                seed: seed_or_project(a.seed, &a.input)?,
            };
            run_process(
                &a.input,
                &a.out,
                &a.mask,
                a.protect,
                a.protect_margin_m,
                a.protect_feather_m,
                ProcessParams::Wind(p),
                a.json,
            )
        }
        ProcessCommand::Glacial(a) => {
            let p = GlacialParams {
                iterations: a.iterations,
                snowline: a.snowline,
                accumulation_rate: a.accumulation_rate,
                abrasion_rate: a.abrasion_rate,
                plucking_rate: a.plucking_rate,
                max_erosion: a.max_erosion,
                seed: seed_or_project(a.seed, &a.input)?,
            };
            run_process(
                &a.input,
                &a.out,
                &a.mask,
                a.protect,
                a.protect_margin_m,
                a.protect_feather_m,
                ProcessParams::Glacial(p),
                a.json,
            )
        }
        ProcessCommand::Snow(a) => {
            let p = SnowParams {
                iterations: a.iterations,
                snowline: a.snowline,
                snowfall: a.snowfall,
                wind_azimuth_deg: a.wind_azimuth_deg,
                wind_strength: a.wind_strength,
                avalanche_angle_deg: a.avalanche_angle_deg,
                seed: seed_or_project(a.seed, &a.input)?,
            };
            run_process(
                &a.input,
                &a.out,
                &a.mask,
                a.protect,
                a.protect_margin_m,
                a.protect_feather_m,
                ProcessParams::Snow(p),
                a.json,
            )
        }
        ProcessCommand::Debris(a) => {
            let p = DebrisParams {
                iterations: a.iterations,
                initiation_angle_deg: a.initiation_angle_deg,
                deposition_angle_deg: a.deposition_angle_deg,
                yield_strength: a.yield_strength,
                flow_rate: a.flow_rate,
                entrainment: a.entrainment,
                deposition_rate: a.deposition_rate,
                max_entrainment: a.max_entrainment,
                seed: seed_or_project(a.seed, &a.input)?,
            };
            run_process(
                &a.input,
                &a.out,
                &a.mask,
                a.protect,
                a.protect_margin_m,
                a.protect_feather_m,
                ProcessParams::Debris(p),
                a.json,
            )
        }
    }
}

fn cmd_plugin(args: PluginArgs) -> Result<Value> {
    match args.command {
        PluginCommand::List(a) => {
            let plugins = list_plugins(&a.dir).map_err(|e| anyhow!("{e}"))?;
            let value = json!({
                "dir": a.dir.display().to_string(),
                "count": plugins.len(),
                "valid": plugins.iter().filter(|p| p.valid).count(),
                "plugins": plugins,
            });
            if !print_enabled() {
                return Ok(value);
            }
            if a.json {
                println!("{}", serde_json::to_string_pretty(&value)?);
            } else {
                println!("{} plugin(s) in {}", plugins.len(), a.dir.display());
                for p in &plugins {
                    if p.valid {
                        println!(
                            "  {} ({} bytes, ABI {}) {}",
                            p.name,
                            p.size_bytes,
                            p.abi_version.unwrap_or(0),
                            p.path
                        );
                    } else {
                        println!(
                            "  {} ({} bytes, INVALID: {}) {}",
                            p.name,
                            p.size_bytes,
                            p.error.as_deref().unwrap_or("unknown error"),
                            p.path
                        );
                    }
                }
            }
            Ok(value)
        }
        PluginCommand::Validate(a) => {
            let info = validate_plugin(&a.plugin).map_err(|e| anyhow!("{e}"))?;
            let value = serde_json::to_value(&info)?;
            if !info.valid {
                bail!(
                    "plugin '{}' is invalid: {}",
                    a.plugin.display(),
                    info.error.as_deref().unwrap_or("unknown error")
                );
            }
            if !print_enabled() {
                return Ok(value);
            }
            if a.json {
                println!("{}", serde_json::to_string_pretty(&value)?);
            } else {
                println!(
                    "Plugin {} is valid: ABI {}, {} bytes, {}",
                    info.name,
                    info.abi_version.unwrap_or(0),
                    info.size_bytes,
                    info.path
                );
            }
            Ok(value)
        }
        PluginCommand::Run(a) => {
            let mut project = format::load_project(&a.input)
                .with_context(|| format!("cannot load {}", a.input.display()))?;
            let params = PluginParams {
                seed: a.seed.unwrap_or(project.heightfield.meta.seed),
                strength: a.strength,
                frequency: a.frequency,
                aux_a: a.aux_a,
                aux_b: a.aux_b,
            };
            let started = Instant::now();
            let report = apply_plugin(&mut project.heightfield, &a.plugin, &params)
                .map_err(|e| anyhow!("{e}"))?;
            let elapsed = started.elapsed().as_secs_f64() * 1000.0;
            let value = save_project_report(
                &project,
                &a.out,
                json!({
                    "plugin": report,
                    "params": params,
                    "elapsed_ms": elapsed,
                }),
            )?;
            if !print_enabled() {
                return Ok(value);
            }
            if a.json {
                println!("{}", serde_json::to_string_pretty(&value)?);
            } else {
                println!(
                    "Ran plugin {} on {} -> {}: {}x{}, fuel {} of {}, mean change {:.5} in {:.0} ms",
                    report.plugin,
                    a.input.display(),
                    a.out.display(),
                    report.width,
                    report.height,
                    report.fuel_used,
                    report.fuel_limit,
                    report.mean_abs_change,
                    elapsed
                );
            }
            Ok(value)
        }
    }
}

fn cmd_tile_build(args: TileBuildArgs) -> Result<Value> {
    let (tw, th) = size_of(args.tile_size, args.tile_width, args.tile_height);
    if args.ops.is_some() && args.ops_file.is_some() {
        bail!("use either --ops or --ops-file, not both");
    }
    let started = Instant::now();
    let seed = args.seed.unwrap_or(1);
    let mut gm = Map::new();
    gm.insert("generator".into(), json!(args.generator));
    gm.insert("seed".into(), json!(seed));
    let opts: [(&str, Option<Value>); 10] = [
        ("frequency", args.frequency.map(|v| json!(v))),
        ("octaves", args.octaves.map(|v| json!(v))),
        ("lacunarity", args.lacunarity.map(|v| json!(v))),
        ("gain", args.gain.map(|v| json!(v))),
        ("offset", args.offset.map(|v| json!(v))),
        ("warp_strength", args.warp_strength.map(|v| json!(v))),
        ("warp_frequency", args.warp_frequency.map(|v| json!(v))),
        ("base_frequency", None),
        ("base_octaves", None),
        ("mask", None),
    ];
    for (k, v) in opts {
        if let Some(v) = v {
            gm.insert(k.into(), v);
        }
    }
    let generator =
        terrane_mcp::generator_from_args(&Value::Object(gm)).map_err(|e| anyhow!("{e}"))?;
    let operations = match (&args.ops, &args.ops_file) {
        (None, None) => Vec::new(),
        (Some(t), None) => {
            let v: Value = serde_json::from_str(t)
                .with_context(|| "operations must be valid JSON".to_string())?;
            let mut m = Map::new();
            m.insert("operations".into(), v);
            terrane_mcp::ops_from_args(&Value::Object(m)).map_err(|e| anyhow!("{e}"))?
        }
        (None, Some(p)) => {
            let text = std::fs::read_to_string(p)
                .with_context(|| format!("cannot read {}", p.display()))?;
            let v: Value = serde_json::from_str(&text)
                .with_context(|| "operations file must be valid JSON".to_string())?;
            let mut m = Map::new();
            m.insert("operations".into(), v);
            terrane_mcp::ops_from_args(&Value::Object(m)).map_err(|e| anyhow!("{e}"))?
        }
        _ => bail!("use either --ops or --ops-file, not both"),
    };
    let pipeline = Pipeline {
        generator,
        operations,
    };
    let meta = Meta {
        name: args.name.unwrap_or_else(|| "tiled-world".to_string()),
        world_size_m: args.world_size.unwrap_or(4096.0),
        height_scale_m: args.height_scale.unwrap_or(800.0),
        sea_level_m: args.sea_level.unwrap_or(0.0),
        seed,
    };
    let prefix = args.prefix.as_deref().unwrap_or("tile");
    let manifest = tile::build_tile_set(
        &pipeline,
        args.cols,
        args.rows,
        tw,
        th,
        meta,
        &args.out_dir,
        prefix,
    )
    .map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = json!({
        "out_dir": args.out_dir.display().to_string(),
        "manifest": args.out_dir.join(tile::TILE_MANIFEST_FILE).display().to_string(),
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
        "generator": args.generator,
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Built {} tiles ({}x{} of {}x{}) in {} in {:.0} ms",
            value["tile_count"],
            manifest.cols,
            manifest.rows,
            manifest.tile_width,
            manifest.tile_height,
            args.out_dir.display(),
            elapsed
        );
    }
    Ok(value)
}

fn cmd_tile_split(args: TileSplitArgs) -> Result<Value> {
    let started = Instant::now();
    let project = format::load_project(&args.input)
        .with_context(|| format!("cannot load {}", args.input.display()))?;
    let hf = &project.heightfield;
    let (tw, th, tiles) =
        tile::split_heightfield_tiles(hf, args.cols, args.rows).map_err(|e| anyhow!("{e}"))?;
    let prefix = args.prefix.as_deref().unwrap_or("tile");
    let manifest = tile::write_tile_set(
        &args.out_dir,
        prefix,
        args.cols,
        args.rows,
        tw,
        th,
        hf.meta.clone(),
        &tiles,
    )
    .map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let value = json!({
        "input": args.input.display().to_string(),
        "out_dir": args.out_dir.display().to_string(),
        "manifest": args.out_dir.join(tile::TILE_MANIFEST_FILE).display().to_string(),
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
        "elapsed_ms": elapsed,
    });
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Split {} into {} tiles ({}x{} of {}x{}) in {} in {:.0} ms{}",
            args.input.display(),
            manifest.tiles.len(),
            manifest.cols,
            manifest.rows,
            manifest.tile_width,
            manifest.tile_height,
            args.out_dir.display(),
            elapsed,
            if !hf.maps.is_empty() {
                ", with maps"
            } else {
                ""
            }
        );
    }
    Ok(value)
}

fn cmd_tile_combine(args: TileCombineArgs) -> Result<Value> {
    let started = Instant::now();
    let (manifest, tiles) = tile::load_tiles_from_dir(&args.in_dir).map_err(|e| anyhow!("{e}"))?;
    let combined = tile::combine_heightfield_tiles(&tiles, manifest.cols, manifest.rows)
        .map_err(|e| anyhow!("{e}"))?;
    let width = combined.width;
    let height = combined.height;
    let has_maps = !combined.maps.is_empty();
    let mut project = terrane_core::Project::new(combined);
    project.heightfield.meta = manifest.meta.clone();
    format::save_project(&args.out, &project).map_err(|e| anyhow!("{e}"))?;
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let bytes = std::fs::metadata(&args.out)?.len();
    let value = json!({
        "in_dir": args.in_dir.display().to_string(),
        "output": args.out.display().to_string(),
        "format": manifest.format,
        "version": manifest.version,
        "cols": manifest.cols,
        "rows": manifest.rows,
        "tile_count": tiles.len(),
        "width": width,
        "height": height,
        "world_width": width,
        "world_height": height,
        "has_maps": has_maps,
        "meta": project.heightfield.meta,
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
            "Combined {} tiles into {} ({}x{}) in {:.0} ms",
            tiles.len(),
            args.out.display(),
            width,
            height,
            elapsed
        );
    }
    Ok(value)
}

fn cmd_tile_render(args: TileRenderArgs) -> Result<Value> {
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
    let render = terrane_render::RenderOptions {
        width: args.width,
        height: args.height,
        mode,
        azimuth: args.azimuth,
        elevation: args.elevation,
        zoom: args.zoom,
        target_x: args.target_x,
        target_z: args.target_z,
        target_height: None,
        fov_deg: 40.0,
        sun_azimuth: args.sun_azimuth,
        sun_altitude: args.sun_altitude,
        exaggeration: args.exaggeration,
        show_water: !args.no_water,
        wire_stride: None,
        exposure: args.exposure,
        haze: args.haze,
        backend,
        material: None,
        objects: Vec::new(),
        selected_object: None,
    };
    let opts = terrane_render::TileFarmOptions {
        render,
        jobs: args.jobs,
        force: args.force,
        mosaic: args.mosaic.clone(),
    };
    let report = terrane_render::render_tile_farm(&args.in_dir, &args.out_dir, &opts)
        .map_err(|e| anyhow!("{e}"))?;
    let value = serde_json::to_value(&report)?;
    if !print_enabled() {
        return Ok(value);
    }
    if args.json {
        println!("{}", serde_json::to_string_pretty(&value)?);
    } else {
        println!(
            "Rendered {} tiles, skipped {} ({}x{} each, jobs {}) in {:.0} ms on {} [{}]{}",
            report.rendered,
            report.skipped,
            report.width,
            report.height,
            report.jobs,
            report.elapsed_ms,
            report.adapter,
            report.backend,
            report
                .mosaic
                .as_ref()
                .map(|m| format!(", mosaic {m}"))
                .unwrap_or_default()
        );
    }
    Ok(value)
}

fn run(cli: Cli) -> Result<Option<Value>> {
    match cli.command {
        Command::New(a) => Ok(Some(cmd_new(a)?)),
        Command::HeightmapImport(a) => Ok(Some(cmd_heightmap_import(a)?)),
        Command::Gen(a) => Ok(Some(cmd_gen(a)?)),
        Command::Erode(a) => Ok(Some(cmd_erode(a)?)),
        Command::Thermal(a) => Ok(Some(cmd_thermal(a)?)),
        Command::Info(a) => Ok(Some(cmd_info(a)?)),
        Command::Migrate(a) => Ok(Some(cmd_migrate(a)?)),
        Command::Maps(a) => Ok(Some(cmd_maps(a)?)),
        Command::Export(a) => Ok(Some(cmd_export(a)?)),
        Command::Render(a) => Ok(Some(cmd_render(a)?)),
        Command::SetMeta(a) => Ok(Some(cmd_set_meta(a)?)),
        Command::Presets(a) => Ok(Some(cmd_presets(a)?)),
        Command::Prompt(a) => Ok(Some(cmd_prompt(a)?)),
        Command::Tile(a) => Ok(Some(match a.command {
            TileCommand::Build(b) => cmd_tile_build(b)?,
            TileCommand::Split(s) => cmd_tile_split(s)?,
            TileCommand::Combine(c) => cmd_tile_combine(c)?,
            TileCommand::Render(r) => cmd_tile_render(r)?,
        })),
        Command::Process(a) => Ok(Some(cmd_process(a)?)),
        Command::Plugin(a) => Ok(Some(cmd_plugin(a)?)),
        Command::Graph(a) => Ok(Some(match a.command {
            GraphCommand::Validate(v) => cmd_graph_validate(v)?,
            GraphCommand::Run(r) => cmd_graph_run(r)?,
        })),
        Command::Brush(a) => Ok(Some(cmd_brush(a)?)),
        Command::Mask(a) => Ok(Some(match a.command {
            MaskCommand::Generate(g) => cmd_mask_generate(g)?,
            MaskCommand::Op(o) => cmd_mask_op(o)?,
            MaskCommand::Paint(p) => cmd_mask_paint(p)?,
            MaskCommand::Export(e) => cmd_mask_export(e)?,
            MaskCommand::List(l) => cmd_mask_list(l)?,
        })),
        Command::Splat(a) => Ok(Some(match a.command {
            SplatCommand::Assign(s) => cmd_splat_assign(s)?,
            SplatCommand::Paint(p) => cmd_splat_paint(p)?,
            SplatCommand::Export(e) => cmd_splat_export(e)?,
            SplatCommand::List(l) => cmd_splat_list(l)?,
        })),
        Command::Material(a) => Ok(Some(match a.command {
            MaterialCommand::List(l) => cmd_material(MaterialCommand::List(l))?,
            MaterialCommand::Add(x) => cmd_material(MaterialCommand::Add(x))?,
            MaterialCommand::Remove(x) => cmd_material(MaterialCommand::Remove(x))?,
            MaterialCommand::Move(x) => cmd_material(MaterialCommand::Move(x))?,
            MaterialCommand::Mute(x) => cmd_material(MaterialCommand::Mute(x))?,
            MaterialCommand::Texture(x) => cmd_material(MaterialCommand::Texture(x))?,
            MaterialCommand::Auto(x) => cmd_material(MaterialCommand::Auto(x))?,
            MaterialCommand::Paint(x) => cmd_material(MaterialCommand::Paint(x))?,
            MaterialCommand::Export(x) => cmd_material(MaterialCommand::Export(x))?,
        })),
        Command::Pad(a) => Ok(Some(match a.command {
            PadCommand::Add(x) => cmd_pad(PadCommand::Add(x))?,
            PadCommand::List(x) => cmd_pad(PadCommand::List(x))?,
            PadCommand::Remove(x) => cmd_pad(PadCommand::Remove(x))?,
        })),
        Command::Texture(a) => Ok(Some(match a.command {
            TextureCommand::Import(i) => cmd_texture_import(i)?,
            TextureCommand::List(l) => cmd_texture_list(l)?,
        })),
        Command::Albedo(a) => Ok(Some(match a.command {
            AlbedoCommand::Layer(l) => cmd_albedo_layer(l)?,
            AlbedoCommand::List(l) => cmd_albedo_list(l)?,
            AlbedoCommand::Roughness(r) => cmd_albedo_roughness(r)?,
            AlbedoCommand::Normal(n) => cmd_albedo_normal(n)?,
            AlbedoCommand::Clear(c) => cmd_albedo_clear(c)?,
        })),
        Command::River(a) => Ok(Some(cmd_river(a)?)),
        Command::Road(a) => Ok(Some(cmd_road(a)?)),
        Command::Object(a) => Ok(Some(cmd_object(a)?)),
        Command::Bake(b) => Ok(Some(cmd_bake(b)?)),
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
