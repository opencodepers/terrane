//! Terrane core: heightfields, procedural generators, erosion, maps, meshes,
//! node graphs and brush edits.
//!
//! Everything in this crate is deterministic and headless. Generators, operations
//! and thermal erosion are parallelised with rayon and produce bit-identical
//! output for any thread count.

pub mod brush;
pub mod carve;
pub mod color;
pub mod csg;
pub mod erosion;
pub mod erosion_extra;
pub mod format;
pub mod generator;
pub mod gltf;
pub mod graph;
pub mod heightfield;
pub mod interchange;
pub mod maps;
pub mod mask;
pub mod materials;
pub mod mesh;
pub mod noise;
pub mod objects;
pub mod palette;
pub mod plugin;
pub mod presets;
pub mod prompt;
pub mod protect;
pub mod tile;

pub use brush::{apply_brush, BrushReport, BrushStroke, BrushTool};
pub use carve::{
    carve_rivers, carve_rivers_protected, carve_roads, carve_roads_protected, parse_river_path,
    validate_rivers, validate_roads, CutFillMode, RiverCarveResult, RiverReport, RiverSpec,
    RoadCarveResult, RoadReport, RoadSpec,
};
pub use color::{
    bake_color, AlbedoConfig, AlbedoKind, AlbedoLayer, BakedColor, BlendMode, LayerMask,
    NormalConfig, RoughnessConfig, Texture, TextureKind, TextureRef,
};
pub use csg::{
    csg_mesh_objects, csg_terrain_heightfield, csg_world_meshes, signed_volume, CsgOp,
    CsgTerrainReport, IndexedMesh, MAX_CSG_TRIANGLES,
};
pub use erosion::{
    erode_hydraulic, erode_hydraulic_masked, erode_thermal, erode_thermal_masked, strata_hardness,
    ErosionParams, ErosionProgress, ErosionReport, HydraulicErosion, ThermalParams, ThermalReport,
};
pub use erosion_extra::{
    accumulate_snow, accumulate_snow_masked, erode_coastal, erode_coastal_masked, erode_debris,
    erode_debris_masked, erode_fluvial, erode_fluvial_masked, erode_glacial, erode_glacial_masked,
    erode_wind, erode_wind_masked, CoastalParams, DebrisParams, FluvialParams, GlacialParams,
    ProcessParams, ProcessReport, SnowParams, WindParams,
};
pub use format::{encode_project, load, load_project, save, save_project, Project};
pub use generator::{apply_op, apply_ops, generate, Generator, Op, OpInputs, Operand, Pipeline};
pub use gltf::{
    export_glb_scene, export_gltf_scene, export_scene, export_scene_maps, load_gltf_file,
    parse_glb, parse_gltf, GltfExportReport,
};
pub use graph::{Connection, Endpoint, GraphOutput, Node, NodeGraph, NodeKind, Port, PortType};
pub use heightfield::{sediment_map, Heightfield, Maps, Meta, Stats};
pub use interchange::write_raster_with_normal_strength;
pub use interchange::{
    baked_height_planes, baked_layer_names, map_planes, raster_bytes_with_layers, write_raster,
    write_raster_with_layers, GeoRef, RasterFormat, RasterInfo,
};
pub use mask::{
    apply_mask_op, apply_mask_op_sized, blend_generated_with_mask, load_mask_png, paint_mask,
    MaskCombine, MaskGenerator, MaskLayer, MaskOp, MaskPaintReport, SplatMap,
};
pub use materials::{
    apply_auto_weights, auto_weights, bake_material_albedo, bake_material_normal,
    bake_material_roughness, default_material_layers, ensure_materials, export_material_maps,
    packed_splat_maps, validate_materials, MaterialLayer, PackedSplatMap,
};
pub use mesh::{
    export_obj, export_obj_scene, export_obj_string, export_stl, export_stl_bytes,
    export_stl_scene, mesh_stride,
};
pub use objects::{
    load_obj_file, load_stl_file, object_footprint_mask, parse_obj, parse_stl, parse_stl_ascii,
    parse_stl_binary, render_meshes, scene_meshes, validate_objects, MeshObject, MeshObjectKind,
    WorldMesh,
};
pub use plugin::{
    apply_plugin, apply_plugin_bytes, list_plugins, validate_plugin, validate_plugin_bytes,
    PluginInfo, PluginParams, PluginReport, PLUGIN_ABI_EXPORT, PLUGIN_ABI_VERSION,
    PLUGIN_APPLY_EXPORT, PLUGIN_FUEL_BASE, PLUGIN_FUEL_PER_CELL, PLUGIN_MAX_FUEL,
    PLUGIN_MAX_MEMORY_BYTES, PLUGIN_MEMORY_EXPORT,
};
pub use prompt::{
    model_plan, offline_plan, plan_for, validate_local_endpoint, PromptPlan, PromptSplat,
    DEFAULT_MODEL_NAME, DEFAULT_MODEL_TIMEOUT_SECS, DEFAULT_PROMPT_SEED, PROMPT_PLAN_FORMAT,
    PROMPT_PLAN_VERSION,
};
pub use protect::{
    combine_with_mask, flatten_pads, painted_protect_mask, project_carve_protect_mask,
    project_protect_mask, protect_layer, protect_mask, protect_mask_full, protect_mask_grid,
    validate_pads, PadSpec, DEFAULT_PROTECT_FEATHER_M, DEFAULT_PROTECT_MARGIN_M,
};

/// Crate version, kept in step with the workspace version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Minimum accepted grid dimension.
pub const MIN_RESOLUTION: usize = 16;
/// Maximum accepted grid dimension.
pub const MAX_RESOLUTION: usize = 8192;

/// Errors returned by Terrane core.
#[derive(Debug)]
pub enum TerraneError {
    /// Filesystem failure.
    Io(std::io::Error),
    /// Invalid argument or value.
    Invalid(String),
    /// Invalid or corrupt `.terrane` file.
    Format(String),
    /// PNG encoding or decoding failure.
    Png(String),
    /// A map was requested but the heightfield has no erosion maps yet.
    MissingMaps(String),
}

impl std::fmt::Display for TerraneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TerraneError::Io(e) => write!(f, "I/O error: {e}"),
            TerraneError::Invalid(m) => write!(f, "invalid input: {m}"),
            TerraneError::Format(m) => write!(f, "file format error: {m}"),
            TerraneError::Png(m) => write!(f, "PNG error: {m}"),
            TerraneError::MissingMaps(m) => write!(
                f,
                "map '{m}' is not available: run hydraulic erosion first (it creates the erosion, deposition, flow and wetness maps)"
            ),
        }
    }
}

impl std::error::Error for TerraneError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            TerraneError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for TerraneError {
    fn from(e: std::io::Error) -> Self {
        TerraneError::Io(e)
    }
}

/// Result alias for Terrane core.
pub type Result<T> = std::result::Result<T, TerraneError>;
