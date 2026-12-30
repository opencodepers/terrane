//! Headless editor state: project, node graph edits, brush tools, camera and
//! undo/redo. The windowed app and the offscreen snapshot/benchmark modes all
//! drive this same state, and unit tests exercise it without a display.

use crate::theme::ThemeMode;
use std::path::{Path, PathBuf};
use std::time::Instant;
use terrane_core::brush::{apply_brush, BrushReport, BrushStroke, BrushTool};
use terrane_core::carve::{
    carve_rivers, carve_rivers_protected, carve_roads, carve_roads_protected, parse_river_path,
    validate_rivers, validate_roads, CutFillMode, RiverReport, RiverSpec, RoadReport, RoadSpec,
};
use terrane_core::color::{
    bake_color, AlbedoConfig, AlbedoKind, AlbedoLayer, BakedColor, BlendMode, Texture, TextureKind,
};
use terrane_core::format::{self, Project};
use terrane_core::generator::{
    BillowParams, DomainWarpParams, FbmParams, Generator, GradientParams, IslandParams, Op,
    Operand, RidgedParams, TerracesParams,
};
use terrane_core::graph::{Connection, Endpoint, Node, NodeGraph, NodeKind, PortType};
use terrane_core::maps::{self, MapKind};
use terrane_core::mask::{
    apply_mask_op_sized, paint_mask, MaskCombine, MaskGenerator, MaskLayer, MaskOp,
    MaskPaintReport, SplatMap,
};
use terrane_core::materials::{default_material_layers, export_material_maps, MaterialLayer};
use terrane_core::objects::{
    load_gltf_file, load_obj_file, load_stl_file, object_footprint_mask, validate_objects,
    MeshObject, MeshObjectKind,
};
use terrane_core::prompt::{plan_for, PromptPlan, DEFAULT_PROMPT_SEED};
use terrane_core::protect::{
    flatten_pads, project_carve_protect_mask, project_protect_mask, PadSpec,
};
use terrane_core::{ErosionParams, Heightfield, Meta, ThermalParams};
use terrane_render::MaterialMaps;

/// Active viewport tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Orbit the camera with the left mouse button.
    Orbit,
    /// Raise heights.
    Raise,
    /// Lower heights.
    Lower,
    /// Smooth heights.
    Smooth,
    /// Flatten heights.
    Flatten,
    /// Local erosion simulation under the brush (writes erosion/deposition maps).
    Erode,
    /// Paint the active mask layer.
    PaintMask,
    /// Paint the active material weight.
    PaintSplat,
    /// Draw a river polyline and carve the channel.
    River,
    /// Draw a road polyline and cut/fill the road surface.
    Road,
    /// Place the selected mesh object on the terrain.
    Object,
    /// Paint the painted protection mask (`protect`).
    Protect,
}

impl Tool {
    /// All tools in toolbar order.
    pub const ALL: [Tool; 12] = [
        Tool::Orbit,
        Tool::Raise,
        Tool::Lower,
        Tool::Smooth,
        Tool::Flatten,
        Tool::Erode,
        Tool::PaintMask,
        Tool::PaintSplat,
        Tool::River,
        Tool::Road,
        Tool::Object,
        Tool::Protect,
    ];

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Tool::Orbit => "Orbit",
            Tool::Raise => "Raise",
            Tool::Lower => "Lower",
            Tool::Smooth => "Smooth",
            Tool::Flatten => "Flatten",
            Tool::Erode => "Erode",
            Tool::PaintMask => "Mask",
            Tool::PaintSplat => "Splat",
            Tool::River => "River",
            Tool::Road => "Road",
            Tool::Object => "Object",
            Tool::Protect => "Protect",
        }
    }

    /// Keyboard shortcut digit.
    pub fn shortcut(self) -> &'static str {
        match self {
            Tool::Orbit => "1",
            Tool::Raise => "2",
            Tool::Lower => "3",
            Tool::Smooth => "4",
            Tool::Flatten => "5",
            Tool::Erode => "E",
            Tool::PaintMask => "6",
            Tool::PaintSplat => "7",
            Tool::River => "8",
            Tool::Road => "9",
            Tool::Object => "0",
            Tool::Protect => "P",
        }
    }

    /// Brush tool used by this tool, or `None` for non-brush tools.
    pub fn brush_tool(self) -> Option<BrushTool> {
        match self {
            Tool::Orbit
            | Tool::PaintMask
            | Tool::PaintSplat
            | Tool::River
            | Tool::Road
            | Tool::Object
            | Tool::Protect => None,
            Tool::Raise => Some(BrushTool::Raise),
            Tool::Lower => Some(BrushTool::Lower),
            Tool::Smooth => Some(BrushTool::Smooth),
            Tool::Flatten => Some(BrushTool::Flatten),
            Tool::Erode => Some(BrushTool::Erode),
        }
    }

    /// Parse a tool name.
    pub fn parse(name: &str) -> Option<Tool> {
        match name.to_ascii_lowercase().as_str() {
            "orbit" => Some(Tool::Orbit),
            "raise" => Some(Tool::Raise),
            "lower" => Some(Tool::Lower),
            "smooth" => Some(Tool::Smooth),
            "flatten" => Some(Tool::Flatten),
            "erode" | "erosion" | "simulate" | "simulation" => Some(Tool::Erode),
            "mask" | "paint_mask" => Some(Tool::PaintMask),
            "splat" | "paint_splat" => Some(Tool::PaintSplat),
            "river" => Some(Tool::River),
            "road" => Some(Tool::Road),
            "object" | "objects" | "place" => Some(Tool::Object),
            "protect" => Some(Tool::Protect),
            _ => None,
        }
    }
}

/// Viewport display mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    /// Normal terrain materials.
    Terrain,
    /// Active mask as a grayscale overlay.
    Mask,
    /// Splat material weights as a colour overlay.
    Splat,
    /// Baked albedo colour map.
    Texture,
    /// Carved river corridors.
    River,
    /// Road corridors.
    Road,
    /// Mesh object footprints.
    Objects,
}

impl ViewMode {
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Terrain => "Terrain",
            ViewMode::Mask => "Mask",
            ViewMode::Splat => "Splat",
            ViewMode::Texture => "Texture",
            ViewMode::River => "River",
            ViewMode::Road => "Road",
            ViewMode::Objects => "Objects",
        }
    }

    /// Parse a view mode name.
    pub fn parse(name: &str) -> Option<ViewMode> {
        match name.to_ascii_lowercase().as_str() {
            "terrain" => Some(ViewMode::Terrain),
            "mask" | "masks" => Some(ViewMode::Mask),
            "splat" | "splats" => Some(ViewMode::Splat),
            "texture" | "textures" | "colour" | "color" | "albedo" => Some(ViewMode::Texture),
            "river" | "rivers" => Some(ViewMode::River),
            "road" | "roads" => Some(ViewMode::Road),
            "object" | "objects" | "mesh" => Some(ViewMode::Objects),
            _ => None,
        }
    }

    /// Next mode in the cycle.
    pub fn next(self) -> ViewMode {
        match self {
            ViewMode::Terrain => ViewMode::Mask,
            ViewMode::Mask => ViewMode::Splat,
            ViewMode::Splat => ViewMode::Texture,
            ViewMode::Texture => ViewMode::River,
            ViewMode::River => ViewMode::Road,
            ViewMode::Road => ViewMode::Objects,
            ViewMode::Objects => ViewMode::Terrain,
        }
    }
}

/// Map shown in the map viewer panel and exported as PNG / 16-bit PNG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapView {
    /// Erosion map (requires erosion maps).
    Erosion,
    /// Deposition map (requires erosion maps).
    Deposition,
    /// Sediment map (requires erosion maps).
    Sediment,
    /// Flow accumulation map (requires erosion maps).
    Flow,
    /// Wetness map (requires erosion maps).
    Wetness,
    /// Tangent-space normal map.
    Normal,
    /// Normalized height map.
    Height,
    /// Shaded relief map.
    Shaded,
}

impl MapView {
    /// All map viewer options in panel order.
    pub const ALL: [MapView; 8] = [
        MapView::Flow,
        MapView::Sediment,
        MapView::Erosion,
        MapView::Deposition,
        MapView::Wetness,
        MapView::Normal,
        MapView::Height,
        MapView::Shaded,
    ];

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            MapView::Erosion => "Erosion",
            MapView::Deposition => "Deposition",
            MapView::Sediment => "Sediment",
            MapView::Flow => "Flow",
            MapView::Wetness => "Wetness",
            MapView::Normal => "Normal",
            MapView::Height => "Height",
            MapView::Shaded => "Shaded",
        }
    }

    /// Parse a map view name.
    pub fn parse(name: &str) -> Option<MapView> {
        match name.to_ascii_lowercase().as_str() {
            "erosion" => Some(MapView::Erosion),
            "deposition" => Some(MapView::Deposition),
            "sediment" | "silt" => Some(MapView::Sediment),
            "flow" => Some(MapView::Flow),
            "wetness" | "wet" => Some(MapView::Wetness),
            "normal" => Some(MapView::Normal),
            "height" | "heightmap" => Some(MapView::Height),
            "shaded" | "relief" | "hillshade" => Some(MapView::Shaded),
            _ => None,
        }
    }

    /// Next map in the panel order.
    pub fn next(self) -> MapView {
        let idx = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    /// Core map kind for rendering and export.
    pub fn map_kind(self) -> MapKind {
        match self {
            MapView::Erosion => MapKind::Erosion,
            MapView::Deposition => MapKind::Deposition,
            MapView::Sediment => MapKind::Sediment,
            MapView::Flow => MapKind::Flow,
            MapView::Wetness => MapKind::Wetness,
            MapView::Normal => MapKind::Normal,
            MapView::Height => MapKind::Height,
            MapView::Shaded => MapKind::Shaded,
        }
    }

    /// True when the map comes from erosion/deposition/flow/wetness/sediment.
    pub fn needs_erosion(self) -> bool {
        matches!(
            self,
            MapView::Erosion
                | MapView::Deposition
                | MapView::Sediment
                | MapView::Flow
                | MapView::Wetness
        )
    }
}

/// Orbit camera state for the live preview.
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    /// Compass azimuth in degrees.
    pub azimuth: f32,
    /// Elevation above the horizon in degrees.
    pub elevation: f32,
    /// Zoom factor.
    pub zoom: f32,
    /// Target X in normalized terrain coordinates.
    pub target_x: f32,
    /// Target Z in normalized terrain coordinates.
    pub target_z: f32,
    /// Optional target height in normalized units.
    pub target_height: Option<f32>,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            azimuth: 205.0,
            elevation: 28.0,
            zoom: 1.08,
            target_x: 0.5,
            target_z: 0.5,
            target_height: None,
        }
    }
}

impl Camera {
    /// Orbit by a mouse delta in logical pixels.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.azimuth = (self.azimuth + dx * 0.35).rem_euclid(360.0);
        self.elevation = (self.elevation + dy * 0.3).clamp(5.0, 85.0);
    }

    /// Zoom by a multiplicative factor.
    pub fn zoom_by(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(0.35, 12.0);
    }

    /// Pan the target in normalized terrain coordinates.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let k = 0.0016 / self.zoom.max(0.35);
        self.target_x = (self.target_x + dx * k).clamp(0.0, 1.0);
        self.target_z = (self.target_z + dy * k).clamp(0.0, 1.0);
    }

    /// Reset to the default view.
    pub fn reset(&mut self) {
        *self = Camera::default();
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    graph: NodeGraph,
    heightfield: Heightfield,
    masks: Vec<MaskLayer>,
    splat: Option<SplatMap>,
    textures: Vec<Texture>,
    albedo: AlbedoConfig,
    rivers: Vec<RiverSpec>,
    roads: Vec<RoadSpec>,
    objects: Vec<MeshObject>,
    materials: Vec<MaterialLayer>,
    pads: Vec<PadSpec>,
}

/// The editor document and interaction state.
pub struct Editor {
    /// Active heightfield shown in the viewport and saved in the project.
    pub heightfield: Heightfield,
    /// Node graph embedded in the project.
    pub graph: NodeGraph,
    /// Selected node id, if any.
    pub selected_node: Option<String>,
    /// Active viewport tool.
    pub tool: Tool,
    /// Brush radius as a fraction of the tile.
    pub brush_radius: f32,
    /// Brush strength in `0..=1`.
    pub brush_strength: f32,
    /// True for shaded clay preview, false for colour materials.
    pub shaded: bool,
    /// Orbit camera.
    pub camera: Camera,
    /// Current project path, when saved or opened.
    pub file_path: Option<PathBuf>,
    /// Last status or error message.
    pub status: String,
    /// True when there are unsaved changes.
    pub dirty: bool,
    /// Incremented whenever the heightfield, masks or splat data change, so
    /// the renderer knows to re-upload textures and overlays.
    pub heightfield_rev: u64,
    /// Editable mask layers stored in the project.
    pub masks: Vec<MaskLayer>,
    /// Splat map stored in the project.
    pub splat: Option<SplatMap>,
    /// Imported PNG textures stored in the project.
    pub textures: Vec<Texture>,
    /// Albedo layer stack and material channel settings.
    pub albedo: AlbedoConfig,
    /// River definitions stored in the project.
    pub rivers: Vec<RiverSpec>,
    /// Road definitions stored in the project.
    pub roads: Vec<RoadSpec>,
    /// Mesh objects stored in the project.
    pub objects: Vec<MeshObject>,
    /// Material layers (shading metadata and automatic weight rules).
    pub materials: Vec<MaterialLayer>,
    /// Flat pads flattened into the terrain and protected from erosion and carving.
    pub pads: Vec<PadSpec>,
    /// True when the Material layers panel replaces the left column.
    pub show_materials_panel: bool,
    /// True when the map viewer panel is open.
    pub show_map_panel: bool,
    /// Map shown in the map viewer.
    pub map_view: MapView,
    /// True when the Objects panel is open in the left panel.
    pub show_objects_panel: bool,
    /// True when the Prompt panel is open.
    pub show_prompt_panel: bool,
    /// Active UI colour theme (Spectrum 2 light or dark).
    pub theme: ThemeMode,
    /// Active UI density (comfortable or compact).
    pub density: crate::theme::Density,
    /// Description typed into the Prompt panel.
    pub prompt_text: String,
    /// Seed used for the prompt proposal.
    pub prompt_seed: u64,
    /// Last proposed (unapplied) prompt plan, when present.
    pub prompt_plan: Option<PromptPlan>,
    /// Optional loopback model endpoint. `None` keeps the prompt path offline.
    pub prompt_model_endpoint: Option<String>,
    /// Optional local model name sent with a model request.
    pub prompt_model: Option<String>,
    /// Selected object name for the Objects panel and placement tool.
    pub selected_object: Option<String>,
    /// Active numeric transform field edit in the Objects panel.
    pub object_field_edit: Option<(ObjectField, String, bool)>,
    /// Active object rename text edit in the Objects panel.
    pub object_name_edit: Option<String>,
    /// CSG target object name; `None` means the terrain heightfield.
    pub csg_target: Option<String>,
    /// Points of the river path being drawn.
    pub river_points: Vec<[f32; 2]>,
    /// River name used when the path is finished.
    pub river_name: String,
    /// River channel width in metres.
    pub river_width: f32,
    /// River carve depth in metres.
    pub river_depth: f32,
    /// River bed slope in metres per metre.
    pub river_bed_slope: f32,
    /// River meander amplitude in metres.
    pub river_meander: f32,
    /// River bank falloff in metres.
    pub river_bank_falloff: f32,
    /// River flow-aligned bed detail in 0..=1.
    pub river_flow_detail: f32,
    /// Points of the road path being drawn.
    pub road_points: Vec<[f32; 2]>,
    /// Road name used when the path is finished.
    pub road_name: String,
    /// Road surface width in metres.
    pub road_width: f32,
    /// Road shoulder blend width in metres.
    pub road_shoulder: f32,
    /// Road cut/fill mode.
    pub road_mode: CutFillMode,
    /// Maximum road cut slope (rise over run).
    pub road_max_cut_slope: f32,
    /// Maximum road fill slope (rise over run).
    pub road_max_fill_slope: f32,
    /// Road crown height in metres.
    pub road_crown: f32,
    /// Road profile smoothing in metres.
    pub road_smoothing: f32,
    /// Current viewport display mode.
    pub view_mode: ViewMode,
    /// Active mask layer name used for painting and mask view.
    pub active_mask: String,
    /// Active splat material name used for painting and assignment.
    pub active_material: String,
    /// Active albedo layer name used by the Colour panel.
    pub active_colour_layer: String,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    pending: Option<Snapshot>,
    next_id: u32,
}

const MAX_UNDO: usize = 32;
/// Soft cap for heightfield undo snapshots (bytes). Each snapshot is roughly
/// height + four erosion maps + masks + splat weights; on large grids the
/// stack keeps fewer steps so undo memory stays bounded near this budget.
const UNDO_MEMORY_BUDGET: usize = 256 * 1024 * 1024;
fn undo_limit(hf: &Heightfield, masks: &[MaskLayer], splat: Option<&SplatMap>) -> usize {
    let cells = hf.width.saturating_mul(hf.height);
    let mut floats = cells.saturating_mul(5);
    for m in masks {
        floats = floats.saturating_add(m.data.len());
    }
    if let Some(s) = splat {
        for w in &s.weights {
            floats = floats.saturating_add(w.len());
        }
    }
    let bytes = floats.saturating_mul(4).max(1);
    (UNDO_MEMORY_BUDGET / bytes).clamp(1, MAX_UNDO)
}

/// A numeric transform field in the Objects panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectField {
    PosX,
    PosZ,
    Offset,
    RotX,
    RotY,
    RotZ,
    ScaleX,
    ScaleY,
    ScaleZ,
}

impl ObjectField {
    pub const ALL: [ObjectField; 9] = [
        ObjectField::PosX,
        ObjectField::PosZ,
        ObjectField::Offset,
        ObjectField::RotX,
        ObjectField::RotY,
        ObjectField::RotZ,
        ObjectField::ScaleX,
        ObjectField::ScaleY,
        ObjectField::ScaleZ,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ObjectField::PosX => "Pos X",
            ObjectField::PosZ => "Pos Z",
            ObjectField::Offset => "Offset Y",
            ObjectField::RotX => "Rot X",
            ObjectField::RotY => "Rot Y",
            ObjectField::RotZ => "Rot Z",
            ObjectField::ScaleX => "Scale X",
            ObjectField::ScaleY => "Scale Y",
            ObjectField::ScaleZ => "Scale Z",
        }
    }

    /// Current value shown in the field. Position is normalized 0..1,
    /// offset and rotation are in metres/degrees, scale is the total
    /// per-axis multiplier.
    pub fn value(self, o: &MeshObject) -> f32 {
        match self {
            ObjectField::PosX => o.position[0],
            ObjectField::PosZ => o.position[1],
            ObjectField::Offset => o.offset_m,
            ObjectField::RotX => o.rotation_x_deg,
            ObjectField::RotY => o.rotation_deg,
            ObjectField::RotZ => o.rotation_z_deg,
            ObjectField::ScaleX => o.scale * o.scale_x,
            ObjectField::ScaleY => o.scale * o.scale_y,
            ObjectField::ScaleZ => o.scale * o.scale_z,
        }
    }

    pub fn apply(self, o: &mut MeshObject, v: f32) {
        match self {
            ObjectField::PosX => o.position[0] = v.clamp(0.0, 1.0),
            ObjectField::PosZ => o.position[1] = v.clamp(0.0, 1.0),
            ObjectField::Offset => o.offset_m = v.clamp(-1000.0, 1000.0),
            ObjectField::RotX => o.rotation_x_deg = v.clamp(-360.0, 360.0),
            ObjectField::RotY => o.rotation_deg = v.clamp(-360.0, 360.0),
            ObjectField::RotZ => o.rotation_z_deg = v.clamp(-360.0, 360.0),
            ObjectField::ScaleX => {
                let s = v.clamp(0.01, 100.0);
                o.scale_x = if o.scale.abs() > 1e-6 { s / o.scale } else { s };
            }
            ObjectField::ScaleY => {
                let s = v.clamp(0.01, 100.0);
                o.scale_y = if o.scale.abs() > 1e-6 { s / o.scale } else { s };
            }
            ObjectField::ScaleZ => {
                let s = v.clamp(0.01, 100.0);
                o.scale_z = if o.scale.abs() > 1e-6 { s / o.scale } else { s };
            }
        }
    }

    pub fn format(self, v: f32) -> String {
        match self {
            ObjectField::PosX | ObjectField::PosZ => format!("{v:.3}"),
            ObjectField::Offset => format!("{v:.1}"),
            ObjectField::RotX | ObjectField::RotY | ObjectField::RotZ => format!("{v:.1}"),
            ObjectField::ScaleX | ObjectField::ScaleY | ObjectField::ScaleZ => {
                format!("{v:.2}")
            }
        }
    }
}

impl Editor {
    /// Create the default demo project: an alpine-style node graph evaluated
    /// at 512x512.
    pub fn new_default() -> Self {
        let meta = Meta {
            name: "alpine".to_string(),
            world_size_m: 4096.0,
            height_scale_m: 1150.0,
            sea_level_m: 69.0,
            seed: 7,
        };
        let graph = default_graph(meta.seed);
        let heightfield =
            Heightfield::new(512, 512, 0.5, meta).expect("default heightfield is valid");
        let mut editor = Editor {
            heightfield,
            graph,
            selected_node: Some("op1".to_string()),
            tool: Tool::Raise,
            brush_radius: 0.15,
            brush_strength: 0.2,
            shaded: false,
            camera: Camera::default(),
            file_path: None,
            status: "Ready".to_string(),
            dirty: false,
            heightfield_rev: 0,
            masks: Vec::new(),
            splat: None,
            textures: Vec::new(),
            albedo: AlbedoConfig::default(),
            rivers: Vec::new(),
            roads: Vec::new(),
            objects: Vec::new(),
            materials: Vec::new(),
            pads: Vec::new(),
            show_materials_panel: false,
            show_map_panel: false,
            map_view: MapView::Flow,
            show_objects_panel: false,
            show_prompt_panel: false,
            theme: ThemeMode::Dark,
            density: crate::theme::Density::Comfortable,
            prompt_text: String::new(),
            prompt_seed: DEFAULT_PROMPT_SEED,
            prompt_plan: None,
            prompt_model_endpoint: None,
            prompt_model: None,
            selected_object: None,
            object_field_edit: None,
            object_name_edit: None,
            csg_target: None,
            river_points: Vec::new(),
            river_name: "river".to_string(),
            river_width: 60.0,
            river_depth: 18.0,
            river_bed_slope: 0.01,
            river_meander: 12.0,
            river_bank_falloff: 25.0,
            river_flow_detail: 0.5,
            road_points: Vec::new(),
            road_name: "road".to_string(),
            road_width: 14.0,
            road_shoulder: 6.0,
            road_mode: CutFillMode::Both,
            road_max_cut_slope: 1.0,
            road_max_fill_slope: 1.0,
            road_crown: 0.08,
            road_smoothing: 30.0,
            view_mode: ViewMode::Terrain,
            active_mask: String::new(),
            active_material: String::new(),
            active_colour_layer: String::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            pending: None,
            next_id: 100,
        };
        let _ = editor.evaluate();
        editor.init_demo_mask_splat();
        if let Some(splat) = &editor.splat {
            editor.materials = default_material_layers(&splat.materials);
        }
        editor.dirty = false;
        editor.status = "Ready".to_string();
        editor
    }

    fn init_demo_mask_splat(&mut self) {
        let w = self.heightfield.width;
        let h = self.heightfield.height;
        let cells = self.heightfield.cells();
        let meta = self.heightfield.meta.clone();
        let Ok(high) = (MaskGenerator::Height {
            low: 0.18,
            high: 0.82,
        })
        .generate("highlands", Some(&self.heightfield), w, h, &meta, &[]) else {
            return;
        };
        let Ok(slope) = (MaskGenerator::Slope {
            min_deg: 10.0,
            max_deg: 55.0,
        })
        .generate("slope", Some(&self.heightfield), w, h, &meta, &[]) else {
            return;
        };
        let mut valley = MaskLayer::filled("valley", w, h, 0.1);
        let _ = paint_mask(&mut valley, w, h, 0.5, 0.64, 0.28, 0.9, Some(1.0));
        self.masks = vec![high, slope, valley];
        let mut splat = SplatMap::new(
            vec![
                "grass".to_string(),
                "rock".to_string(),
                "sand".to_string(),
                "snow".to_string(),
                "dirt".to_string(),
            ],
            cells,
        );
        let _ = splat.assign_from_mask("rock", Some(&self.masks[1].data), 1.0, false);
        let _ = splat.assign_from_mask("sand", Some(&self.masks[2].data), 0.9, false);
        let _ = splat.assign_from_mask("snow", Some(&self.masks[0].data), 0.95, false);
        self.active_mask = "highlands".to_string();
        self.active_material = "grass".to_string();
        self.splat = Some(splat);
    }

    /// Build an editor around an existing project.
    pub fn from_project(project: Project, path: Option<PathBuf>) -> Self {
        let graph = match project.graph {
            Some(g) => g,
            None => starter_graph(project.heightfield.meta.seed),
        };
        let mut editor = Editor {
            heightfield: project.heightfield,
            graph,
            selected_node: None,
            tool: Tool::Raise,
            brush_radius: 0.15,
            brush_strength: 0.2,
            shaded: false,
            camera: Camera::default(),
            file_path: path,
            status: "Opened project".to_string(),
            dirty: false,
            heightfield_rev: 0,
            masks: project.masks,
            splat: project.splat,
            textures: project.textures,
            albedo: project.albedo,
            rivers: project.rivers,
            roads: project.roads,
            objects: project.objects,
            materials: project.materials,
            pads: project.pads,
            show_materials_panel: false,
            show_map_panel: false,
            map_view: MapView::Flow,
            show_objects_panel: false,
            show_prompt_panel: false,
            theme: ThemeMode::Dark,
            density: crate::theme::Density::Comfortable,
            prompt_text: String::new(),
            prompt_seed: DEFAULT_PROMPT_SEED,
            prompt_plan: None,
            prompt_model_endpoint: None,
            prompt_model: None,
            selected_object: None,
            object_field_edit: None,
            object_name_edit: None,
            csg_target: None,
            river_points: Vec::new(),
            river_name: "river".to_string(),
            river_width: 60.0,
            river_depth: 18.0,
            river_bed_slope: 0.01,
            river_meander: 12.0,
            river_bank_falloff: 25.0,
            river_flow_detail: 0.5,
            road_points: Vec::new(),
            road_name: "road".to_string(),
            road_width: 14.0,
            road_shoulder: 6.0,
            road_mode: CutFillMode::Both,
            road_max_cut_slope: 1.0,
            road_max_fill_slope: 1.0,
            road_crown: 0.08,
            road_smoothing: 30.0,
            view_mode: ViewMode::Terrain,
            active_mask: String::new(),
            active_material: String::new(),
            active_colour_layer: String::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            pending: None,
            next_id: 100,
        };
        if editor.graph.output_node().is_none() {
            editor.graph = starter_graph(editor.heightfield.meta.seed);
        }
        if editor.materials.is_empty() {
            if let Some(splat) = &editor.splat {
                editor.materials = default_material_layers(&splat.materials);
            }
        }
        editor.sync_selection();
        editor
    }

    fn sync_selection(&mut self) {
        if !self.masks.iter().any(|m| m.name == self.active_mask) {
            self.active_mask = self
                .masks
                .first()
                .map(|m| m.name.clone())
                .unwrap_or_default();
        }
        let mat_ok = self
            .splat
            .as_ref()
            .map(|s| s.materials.iter().any(|m| m == &self.active_material))
            .unwrap_or(false);
        if !mat_ok {
            self.active_material = self
                .splat
                .as_ref()
                .and_then(|s| s.materials.first().cloned())
                .unwrap_or_default();
        }
        if !self
            .albedo
            .layers
            .iter()
            .any(|l| l.name == self.active_colour_layer)
        {
            self.active_colour_layer = self
                .albedo
                .layers
                .first()
                .map(|l| l.name.clone())
                .unwrap_or_default();
        }
        if let Some(name) = &self.selected_object {
            if !self.objects.iter().any(|o| &o.name == name) {
                self.selected_object = None;
            }
        }
    }

    /// Open a `.terrane` file. Version 1 files load and get a starter graph.
    pub fn open(&mut self, path: &Path) -> Result<(), String> {
        let project = format::load_project(path).map_err(|e| e.to_string())?;
        let had_graph = project.graph.is_some();
        let mut next = Editor::from_project(project, Some(path.to_path_buf()));
        next.next_id = self.next_id;
        next.status = if had_graph {
            format!("Opened {}", path.display())
        } else {
            format!(
                "Opened {} (no graph in file; starter graph added, press G to evaluate)",
                path.display()
            )
        };
        *self = next;
        Ok(())
    }

    /// Save the project (heightfield, graph, masks, splat, textures, albedo,
    /// rivers, roads and objects) as `.terrane` project schema v2.
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let project = Project {
            heightfield: self.heightfield.clone(),
            graph: Some(self.graph.clone()),
            masks: self.masks.clone(),
            splat: self.splat.clone(),
            textures: self.textures.clone(),
            albedo: self.albedo.clone(),
            rivers: self.rivers.clone(),
            roads: self.roads.clone(),
            objects: self.objects.clone(),
            materials: self.materials.clone(),
            pads: self.pads.clone(),
            extra_header: Default::default(),
        };
        format::save_project(path, &project).map_err(|e| e.to_string())?;
        self.file_path = Some(path.to_path_buf());
        self.dirty = false;
        self.status = format!("Saved {}", path.display());
        Ok(())
    }

    /// Render the current heightfield (with baked material and placed objects)
    /// to a PNG file from the editor UI. Deterministic for a given project,
    /// size and renderer; uses whichever wgpu adapter is available.
    pub fn render_png(&self, path: &Path, width: u32, height: u32) -> Result<(), String> {
        let has_albedo = !self.albedo.layers.is_empty();
        let has_roughness = self.albedo.roughness.texture.is_some()
            || (self.albedo.roughness.base - 0.55).abs() > 1e-6;
        let has_normal = self.albedo.normal.texture.is_some();
        let material = if has_albedo || has_roughness || has_normal {
            let baked = bake_color(
                &self.heightfield,
                &self.masks,
                self.splat.as_ref(),
                &self.textures,
                &self.albedo,
            )
            .map_err(|e| e.to_string())?;
            Some(
                MaterialMaps::from_baked(&baked, has_albedo, has_roughness, has_normal)
                    .map_err(|e| e.to_string())?,
            )
        } else {
            None
        };
        let objects = terrane_render::objects_from_meshes(&self.heightfield, &self.objects)
            .map_err(|e| e.to_string())?;
        let opts = terrane_render::RenderOptions {
            width,
            height,
            material,
            objects,
            ..terrane_render::RenderOptions::default()
        };
        terrane_render::render_to_png(&self.heightfield, &opts, path)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Export the current terrain (and placed objects) as a Wavefront OBJ file
    /// from the editor UI. `max_vertices` bounds the mesh size so memory stays
    /// bounded on large heightfields.
    pub fn export_obj_file(&self, path: &Path, max_vertices: usize) -> Result<(), String> {
        let stride = terrane_core::mesh::mesh_stride(
            self.heightfield.width,
            self.heightfield.height,
            max_vertices.max(16),
        );
        if self.objects.is_empty() {
            terrane_core::mesh::export_obj(&self.heightfield, path, stride)
                .map_err(|e| e.to_string())
        } else {
            terrane_core::mesh::export_obj_scene(&self.heightfield, &self.objects, path, stride)
                .map_err(|e| e.to_string())
        }
    }

    /// Evaluate the node graph and replace the active heightfield.
    pub fn evaluate(&mut self) -> Result<(), String> {
        let started = Instant::now();
        let out = self
            .graph
            .run_with_context(
                self.heightfield.width,
                self.heightfield.height,
                self.heightfield.meta.clone(),
                &self.masks,
                &self.rivers,
                &self.roads,
            )
            .map_err(|e| e.to_string())?;
        self.heightfield = out.heightfield;
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!(
            "Evaluated {} nodes in {:.0} ms",
            out.evaluated_nodes,
            started.elapsed().as_secs_f64() * 1000.0
        );
        Ok(())
    }

    /// Number of undo steps available.
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// Number of redo steps available.
    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            graph: self.graph.clone(),
            heightfield: self.heightfield.clone(),
            masks: self.masks.clone(),
            splat: self.splat.clone(),
            textures: self.textures.clone(),
            albedo: self.albedo.clone(),
            rivers: self.rivers.clone(),
            roads: self.roads.clone(),
            objects: self.objects.clone(),
            materials: self.materials.clone(),
            pads: self.pads.clone(),
        }
    }

    fn restore(&mut self, snap: Snapshot) {
        self.graph = snap.graph;
        self.heightfield = snap.heightfield;
        self.masks = snap.masks;
        self.splat = snap.splat;
        self.textures = snap.textures;
        self.albedo = snap.albedo;
        self.rivers = snap.rivers;
        self.roads = snap.roads;
        self.objects = snap.objects;
        self.materials = snap.materials;
        self.pads = snap.pads;
        self.sync_selection();
        if let Some(name) = &self.selected_object {
            if !self.objects.iter().any(|o| &o.name == name) {
                self.selected_object = self.objects.first().map(|o| o.name.clone());
            }
        }
        self.heightfield_rev += 1;
        if let Some(id) = &self.selected_node {
            if self.graph.node(id).is_none() {
                self.selected_node = None;
            }
        }
        self.dirty = true;
    }

    fn record(&mut self) {
        self.undo_stack.push(self.snapshot());
        let limit = undo_limit(&self.heightfield, &self.masks, self.splat.as_ref());
        while self.undo_stack.len() > limit {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    /// Start a drag edit (brush stroke or node drag). One undo step is recorded
    /// when the drag ends and the state changed.
    pub fn begin_drag(&mut self) {
        if self.pending.is_none() {
            self.pending = Some(self.snapshot());
        }
    }

    /// Finish a drag edit and push one undo step if anything changed.
    pub fn end_drag(&mut self) {
        if let Some(before) = self.pending.take() {
            if before.graph != self.graph
                || before.heightfield != self.heightfield
                || before.masks != self.masks
                || before.splat != self.splat
                || before.textures != self.textures
                || before.albedo != self.albedo
                || before.rivers != self.rivers
                || before.roads != self.roads
                || before.objects != self.objects
                || before.materials != self.materials
                || before.pads != self.pads
            {
                let masks_changed = before.masks != self.masks;
                self.undo_stack.push(before);
                let limit = undo_limit(&self.heightfield, &self.masks, self.splat.as_ref());
                while self.undo_stack.len() > limit {
                    self.undo_stack.remove(0);
                }
                self.redo_stack.clear();
                self.dirty = true;
                if masks_changed && self.graph_uses_painted_mask() {
                    let _ = self.evaluate();
                }
            }
        }
    }

    /// Undo the last edit. Returns true when something was undone.
    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            let current = self.snapshot();
            self.redo_stack.push(current);
            self.restore(prev);
            self.status = "Undo".to_string();
            true
        } else {
            false
        }
    }

    /// Redo the last undone edit. Returns true when something was redone.
    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            let current = self.snapshot();
            self.undo_stack.push(current);
            self.restore(next);
            self.status = "Redo".to_string();
            true
        } else {
            false
        }
    }

    fn fresh_id(&mut self, prefix: &str) -> String {
        loop {
            self.next_id += 1;
            let id = format!("{prefix}{}", self.next_id);
            if self.graph.node(&id).is_none() {
                return id;
            }
        }
    }

    /// Add a node, select it and re-evaluate the graph. Returns the new id.
    pub fn add_node(&mut self, kind: NodeKind) -> String {
        self.record();
        let prefix = match &kind {
            NodeKind::Generator { .. } => "gen",
            NodeKind::Tile { .. } => "tile",
            NodeKind::Scalar { .. } => "scl",
            NodeKind::Mask { .. } => "msk",
            NodeKind::Operation { .. } => "op",
            NodeKind::Erosion { .. } => "ero",
            NodeKind::Thermal { .. } => "thm",
            NodeKind::Process { .. } => "proc",
            NodeKind::Plugin { .. } => "plug",
            NodeKind::MaskGenerator { .. } => "mgen",
            NodeKind::MaskOperation { .. } => "mop",
            NodeKind::Output => "out",
        };
        let id = self.fresh_id(prefix);
        let count = self.graph.nodes.len();
        let x = 16.0 + (count % 2) as f32 * 184.0;
        let y = 24.0 + (count / 2) as f32 * 84.0;
        self.graph.nodes.push(Node::new(id.clone(), kind, x, y));
        self.selected_node = Some(id.clone());
        let _ = self.evaluate();
        id
    }

    /// Delete a node and its connections. The only output node cannot be
    /// deleted.
    pub fn delete_node(&mut self, id: &str) -> Result<(), String> {
        let Some(node) = self.graph.node(id) else {
            return Err(format!("no node '{id}'"));
        };
        if matches!(node.kind, NodeKind::Output) {
            let outputs = self
                .graph
                .nodes
                .iter()
                .filter(|n| matches!(n.kind, NodeKind::Output))
                .count();
            if outputs <= 1 {
                return Err("the output node cannot be deleted".to_string());
            }
        }
        self.record();
        self.graph.nodes.retain(|n| n.id != id);
        self.graph
            .connections
            .retain(|c| c.from.node != id && c.to.node != id);
        if self.selected_node.as_deref() == Some(id) {
            self.selected_node = None;
        }
        let _ = self.evaluate();
        Ok(())
    }

    /// Connect an output port to an input port. Replaces any existing
    /// connection into the same input.
    pub fn connect(
        &mut self,
        from_node: &str,
        from_port: &str,
        to_node: &str,
        to_port: &str,
    ) -> Result<(), String> {
        if from_node == to_node {
            return Err("a node cannot connect to itself".to_string());
        }
        let from = self
            .graph
            .node(from_node)
            .ok_or_else(|| format!("no node '{from_node}'"))?;
        let to = self
            .graph
            .node(to_node)
            .ok_or_else(|| format!("no node '{to_node}'"))?;
        let out_port = from
            .kind
            .outputs()
            .into_iter()
            .find(|p| p.name == from_port)
            .ok_or_else(|| format!("node '{from_node}' has no output '{from_port}'"))?;
        let in_port = to
            .kind
            .inputs()
            .into_iter()
            .find(|p| p.name == to_port)
            .ok_or_else(|| format!("node '{to_node}' has no input '{to_port}'"))?;
        if out_port.ty != in_port.ty {
            return Err(format!(
                "type mismatch: '{}' is {} but '{}' expects {}",
                from_port,
                out_port.ty.name(),
                to_port,
                in_port.ty.name()
            ));
        }
        self.record();
        self.graph
            .connections
            .retain(|c| !(c.to.node == to_node && c.to.port == to_port));
        self.graph.connections.push(Connection::new(
            Endpoint::new(from_node, from_port),
            Endpoint::new(to_node, to_port),
        ));
        let _ = self.evaluate();
        Ok(())
    }

    /// Remove the connection feeding an input port.
    #[allow(dead_code)]
    pub fn disconnect(&mut self, to_node: &str, to_port: &str) -> Result<(), String> {
        let before = self.graph.connections.len();
        self.record();
        self.graph
            .connections
            .retain(|c| !(c.to.node == to_node && c.to.port == to_port));
        if self.graph.connections.len() == before {
            self.undo_stack.pop();
            return Err(format!("input '{to_node}.{to_port}' is not connected"));
        }
        let _ = self.evaluate();
        Ok(())
    }

    /// Remove a connection by index (used by right-click in the graph).
    pub fn disconnect_index(&mut self, index: usize) -> Result<(), String> {
        if index >= self.graph.connections.len() {
            return Err("no such connection".to_string());
        }
        self.record();
        self.graph.connections.remove(index);
        let _ = self.evaluate();
        Ok(())
    }

    /// Move a node without recording an undo step (drag edits call
    /// `begin_drag`/`end_drag` around the drag).
    pub fn move_node(&mut self, id: &str, x: f32, y: f32) {
        if let Some(node) = self.graph.node_mut(id) {
            node.x = x.max(0.0);
            node.y = y.max(0.0);
            self.dirty = true;
        }
    }

    /// Replace a node's kind/parameters and re-evaluate.
    pub fn set_node_kind(&mut self, id: &str, kind: NodeKind) -> Result<(), String> {
        if self.graph.node(id).is_none() {
            return Err(format!("no node '{id}'"));
        }
        self.record();
        if let Some(node) = self.graph.node_mut(id) {
            node.kind = kind;
        }
        // Drop connections whose ports no longer exist or no longer match.
        let nodes = self.graph.nodes.clone();
        self.graph.connections.retain(|c| {
            let from = nodes.iter().find(|n| n.id == c.from.node);
            let to = nodes.iter().find(|n| n.id == c.to.node);
            match (from, to) {
                (Some(f), Some(t)) => {
                    let op = f.kind.outputs().into_iter().find(|p| p.name == c.from.port);
                    let ip = t.kind.inputs().into_iter().find(|p| p.name == c.to.port);
                    matches!((op, ip), (Some(a), Some(b)) if a.ty == b.ty)
                }
                _ => false,
            }
        });
        let _ = self.evaluate();
        Ok(())
    }

    fn graph_uses_painted_mask(&self) -> bool {
        self.graph.nodes.iter().any(|n| {
            matches!(
                n.kind,
                NodeKind::MaskGenerator {
                    generator: MaskGenerator::Painted { .. }
                }
            )
        })
    }

    fn next_mask_name(&self, prefix: &str) -> String {
        let mut n = 1usize;
        loop {
            let name = format!("{prefix}{n}");
            if !self.masks.iter().any(|m| m.name == name) {
                return name;
            }
            n += 1;
        }
    }

    /// Add a new empty or filled mask layer.
    #[allow(dead_code)]
    pub fn new_mask(&mut self, name: &str, fill: f32) -> Result<(), String> {
        if name.is_empty() {
            return Err("mask name must not be empty".to_string());
        }
        if self.masks.iter().any(|m| m.name == name) {
            return Err(format!("mask '{name}' already exists"));
        }
        self.record();
        let w = self.heightfield.width;
        let h = self.heightfield.height;
        self.masks
            .push(MaskLayer::filled(name, w, h, fill.clamp(0.0, 1.0)));
        self.active_mask = name.to_string();
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Added mask '{name}'");
        Ok(())
    }

    /// Generate a mask layer and store it in the project. `name` defaults to a
    /// unique name based on the generator kind. Returns the layer name.
    pub fn generate_mask(
        &mut self,
        kind: MaskGenerator,
        name: Option<&str>,
    ) -> Result<String, String> {
        let chosen = name
            .map(|s| s.to_string())
            .unwrap_or_else(|| self.next_mask_name(kind.kind()));
        if chosen.is_empty() {
            return Err("mask name must not be empty".to_string());
        }
        let w = self.heightfield.width;
        let h = self.heightfield.height;
        let meta = self.heightfield.meta.clone();
        let layer = kind
            .generate_with_context(
                &chosen,
                Some(&self.heightfield),
                w,
                h,
                &meta,
                &self.masks,
                &self.rivers,
                &self.roads,
            )
            .map_err(|e| e.to_string())?;
        self.record();
        if let Some(existing) = self.masks.iter_mut().find(|m| m.name == chosen) {
            *existing = layer;
        } else {
            self.masks.push(layer);
        }
        self.active_mask = chosen.clone();
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Generated mask '{chosen}' ({})", kind.kind());
        if self.graph_uses_painted_mask() {
            let _ = self.evaluate();
        }
        Ok(chosen)
    }

    /// Apply a mask operation to a stored mask in place. `b_name` is required
    /// for `Combine`.
    pub fn run_mask_op(
        &mut self,
        name: &str,
        op: MaskOp,
        b_name: Option<&str>,
    ) -> Result<(), String> {
        let a = self
            .masks
            .iter()
            .find(|m| m.name == name)
            .cloned()
            .ok_or_else(|| format!("mask '{name}' does not exist"))?;
        let b = match b_name {
            Some(bn) => Some(
                self.masks
                    .iter()
                    .find(|m| m.name == bn)
                    .cloned()
                    .ok_or_else(|| format!("mask '{bn}' does not exist"))?,
            ),
            None => None,
        };
        let out = apply_mask_op_sized(
            &a,
            &op,
            b.as_ref(),
            self.heightfield.width,
            self.heightfield.height,
        )
        .map_err(|e| e.to_string())?;
        self.record();
        if let Some(m) = self.masks.iter_mut().find(|m| m.name == name) {
            m.data = out.data;
        }
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Mask '{name}': applied {}", op.kind());
        if self.graph_uses_painted_mask() {
            let _ = self.evaluate();
        }
        Ok(())
    }

    /// Invert the active mask.
    pub fn invert_active_mask(&mut self) -> Result<(), String> {
        let name = self.active_mask.clone();
        self.run_mask_op(&name, MaskOp::Invert, None)
    }

    /// Paint the active mask at normalized coordinates. Returns `None` when no
    /// mask exists.
    pub fn paint_mask_at(&mut self, x: f32, y: f32) -> Option<MaskPaintReport> {
        let w = self.heightfield.width;
        let h = self.heightfield.height;
        let radius = self.brush_radius;
        let strength = self.brush_strength;
        let name = self.active_mask.clone();
        let Some(mask) = self.masks.iter_mut().find(|m| m.name == name) else {
            self.status = "No active mask (generate or add one first)".to_string();
            return None;
        };
        match paint_mask(mask, w, h, x, y, radius, strength, Some(1.0)) {
            Ok(report) => {
                self.heightfield_rev += 1;
                self.dirty = true;
                self.status = format!(
                    "Mask '{name}': {} cells changed, max delta {:.4}",
                    report.changed_cells, report.max_delta
                );
                Some(report)
            }
            Err(e) => {
                self.status = format!("Mask paint error: {e}");
                None
            }
        }
    }

    /// One mask paint dab as a single undoable edit.
    #[allow(dead_code)]
    pub fn paint_mask_click(&mut self, x: f32, y: f32) -> Option<MaskPaintReport> {
        self.begin_drag();
        let report = self.paint_mask_at(x, y);
        self.end_drag();
        report
    }

    /// Assign a material weight from a stored mask into the splat map.
    pub fn splat_assign(
        &mut self,
        material: &str,
        mask_name: &str,
        weight: f32,
    ) -> Result<(), String> {
        let data = self
            .masks
            .iter()
            .find(|m| m.name == mask_name)
            .map(|m| m.data.clone())
            .ok_or_else(|| format!("mask '{mask_name}' does not exist"))?;
        if self.splat.is_none() {
            return Err("project has no splat map".to_string());
        }
        self.record();
        let splat = self.splat.as_mut().unwrap();
        splat
            .assign_from_mask(material, Some(&data), weight, false)
            .map_err(|e| e.to_string())?;
        self.active_material = material.to_string();
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Assigned '{material}' from mask '{mask_name}'");
        Ok(())
    }

    /// Assign the active material using the active mask at a fixed weight.
    pub fn assign_material_from_active_mask(&mut self, weight: f32) -> Result<(), String> {
        let material = self.active_material.clone();
        let mask = self.active_mask.clone();
        if material.is_empty() || mask.is_empty() {
            return Err("no active material or mask".to_string());
        }
        self.splat_assign(&material, &mask, weight)
    }

    /// Paint the active material weight at normalized coordinates.
    pub fn splat_paint_at(&mut self, x: f32, y: f32) -> Option<MaskPaintReport> {
        let w = self.heightfield.width;
        let h = self.heightfield.height;
        let radius = self.brush_radius;
        let strength = self.brush_strength;
        let material = self.active_material.clone();
        let Some(splat) = self.splat.as_mut() else {
            self.status = "Project has no splat map".to_string();
            return None;
        };
        match splat.paint(&material, w, h, x, y, radius, strength) {
            Ok(report) => {
                self.heightfield_rev += 1;
                self.dirty = true;
                self.status = format!("Splat '{material}': {} cells changed", report.changed_cells);
                Some(report)
            }
            Err(e) => {
                self.status = format!("Splat paint error: {e}");
                None
            }
        }
    }

    /// One splat paint dab as a single undoable edit.
    #[allow(dead_code)]
    pub fn splat_paint_click(&mut self, x: f32, y: f32) -> Option<MaskPaintReport> {
        self.begin_drag();
        let report = self.splat_paint_at(x, y);
        self.end_drag();
        report
    }

    /// Set the viewport view mode.
    pub fn set_view_mode(&mut self, mode: ViewMode) {
        self.view_mode = mode;
        self.heightfield_rev += 1;
        self.status = format!("View: {}", mode.label());
    }

    /// Cycle Terrain -> Mask -> Splat -> Terrain.
    pub fn cycle_view_mode(&mut self) {
        self.set_view_mode(self.view_mode.next());
    }

    /// Select the next stored mask layer.
    pub fn cycle_active_mask(&mut self) {
        if self.masks.is_empty() {
            return;
        }
        let next = self
            .masks
            .iter()
            .position(|m| m.name == self.active_mask)
            .map(|i| (i + 1) % self.masks.len())
            .unwrap_or(0);
        self.active_mask = self.masks[next].name.clone();
        self.heightfield_rev += 1;
        self.status = format!("Mask: {}", self.active_mask);
    }

    /// Select the next splat material.
    pub fn cycle_active_material(&mut self) {
        let Some(splat) = &self.splat else {
            return;
        };
        if splat.materials.is_empty() {
            return;
        }
        let next = splat
            .materials
            .iter()
            .position(|m| m == &self.active_material)
            .map(|i| (i + 1) % splat.materials.len())
            .unwrap_or(0);
        self.active_material = splat.materials[next].clone();
        self.heightfield_rev += 1;
        self.status = format!("Material: {}", self.active_material);
    }

    /// True when the project has albedo layers, textures or non-default
    /// material channel settings worth rendering with baked material maps.
    pub fn has_material(&self) -> bool {
        !self.albedo.layers.is_empty()
            || !self.textures.is_empty()
            || self.albedo.roughness.texture.is_some()
            || self.albedo.normal.texture.is_some()
            || (self.albedo.roughness.base - 0.55).abs() > 1e-6
            || (self.albedo.normal.strength - 1.0).abs() > 1e-6
    }

    /// Bake the project's albedo, roughness and normal maps at grid resolution.
    pub fn baked(&self) -> Result<BakedColor, String> {
        bake_color(
            &self.heightfield,
            &self.masks,
            self.splat.as_ref(),
            &self.textures,
            &self.albedo,
        )
        .map_err(|e| e.to_string())
    }

    /// Baked material maps for the renderer, or `None` when the project has
    /// no material configuration.
    pub fn material_maps(&self) -> Option<MaterialMaps> {
        if !self.has_material() {
            return None;
        }
        let baked = self.baked().ok()?;
        let has_albedo = !self.albedo.layers.is_empty() || !self.textures.is_empty();
        let has_roughness = self.albedo.roughness.texture.is_some()
            || (self.albedo.roughness.base - 0.55).abs() > 1e-6;
        let has_normal = self.albedo.normal.texture.is_some();
        MaterialMaps::from_baked(&baked, has_albedo, has_roughness, has_normal).ok()
    }

    /// Select an albedo layer by name.
    pub fn select_colour_layer(&mut self, name: &str) -> Result<(), String> {
        if !self.albedo.layers.iter().any(|l| l.name == name) {
            return Err(format!("no albedo layer '{name}' in the project"));
        }
        self.active_colour_layer = name.to_string();
        self.status = format!("Colour layer: {name}");
        Ok(())
    }

    /// Select the next albedo layer, wrapping around.
    pub fn cycle_colour_layer(&mut self) {
        if self.albedo.layers.is_empty() {
            self.status = "No colour layers (press Add colour)".to_string();
            return;
        }
        let next = self
            .albedo
            .layers
            .iter()
            .position(|l| l.name == self.active_colour_layer)
            .map(|i| (i + 1) % self.albedo.layers.len())
            .unwrap_or(0);
        self.active_colour_layer = self.albedo.layers[next].name.clone();
        self.heightfield_rev += 1;
        self.status = format!("Colour layer: {}", self.active_colour_layer);
    }

    fn active_colour_index(&self) -> Option<usize> {
        self.albedo
            .layers
            .iter()
            .position(|l| l.name == self.active_colour_layer)
    }

    /// Append a new flat-colour layer with the next palette colour.
    pub fn add_colour_layer(&mut self) -> String {
        const PALETTE: [[f32; 3]; 6] = [
            [0.42, 0.56, 0.30],
            [0.55, 0.49, 0.42],
            [0.78, 0.72, 0.60],
            [0.35, 0.44, 0.52],
            [0.72, 0.38, 0.24],
            [0.88, 0.88, 0.86],
        ];
        self.record();
        let mut n = self.albedo.layers.len() + 1;
        let name = loop {
            let candidate = format!("colour-{n}");
            if !self.albedo.layers.iter().any(|l| l.name == candidate) {
                break candidate;
            }
            n += 1;
        };
        let colour = PALETTE[(n - 1) % PALETTE.len()];
        self.albedo.layers.push(AlbedoLayer::new(
            name.clone(),
            AlbedoKind::Colour { color: colour },
        ));
        self.active_colour_layer = name.clone();
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Added colour layer '{name}'");
        name
    }

    /// Append a texture layer using the first stored albedo texture.
    pub fn add_texture_layer(&mut self) -> Result<String, String> {
        let Some(tex) = self.textures.iter().find(|t| t.kind == TextureKind::Albedo) else {
            let msg = "No albedo texture in the project (import one with terrane texture import)"
                .to_string();
            self.status = msg.clone();
            return Err(msg);
        };
        let texture_name = tex.name.clone();
        self.record();
        let mut n = 1;
        let name = loop {
            let candidate = format!("texture-{n}");
            if !self.albedo.layers.iter().any(|l| l.name == candidate) {
                break candidate;
            }
            n += 1;
        };
        self.albedo.layers.push(AlbedoLayer::new(
            name.clone(),
            AlbedoKind::Texture {
                texture: texture_name.clone(),
                tiling: 3.0,
                scale: 1.0,
                rotation_deg: 0.0,
                triplanar: true,
            },
        ));
        self.active_colour_layer = name.clone();
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Added texture layer '{name}' ({texture_name})");
        Ok(name)
    }

    /// Point the active texture layer at the next stored albedo texture.
    pub fn cycle_layer_texture(&mut self) -> Result<(), String> {
        let Some(idx) = self.active_colour_index() else {
            return Err("no active colour layer".to_string());
        };
        let AlbedoKind::Texture { texture, .. } = &self.albedo.layers[idx].kind else {
            return Err("active layer is not a texture layer".to_string());
        };
        let current = texture.clone();
        let names: Vec<String> = self
            .textures
            .iter()
            .filter(|t| t.kind == TextureKind::Albedo)
            .map(|t| t.name.clone())
            .collect();
        if names.is_empty() {
            return Err("no albedo textures in the project".to_string());
        }
        let next = names
            .iter()
            .position(|n| n == &current)
            .map(|i| (i + 1) % names.len())
            .unwrap_or(0);
        let new_name = names[next].clone();
        self.record();
        if let AlbedoKind::Texture { texture, .. } = &mut self.albedo.layers[idx].kind {
            *texture = new_name.clone();
        }
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Layer texture: {new_name}");
        Ok(())
    }

    /// Remove the active albedo layer.
    pub fn remove_colour_layer(&mut self) -> Result<String, String> {
        let Some(idx) = self.active_colour_index() else {
            return Err("no active colour layer".to_string());
        };
        self.record();
        let removed = self.albedo.layers.remove(idx);
        self.sync_selection();
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Removed colour layer '{}'", removed.name);
        Ok(removed.name)
    }

    /// Change the active layer opacity by `delta`, clamped to `0..=1`.
    pub fn adjust_layer_opacity(&mut self, delta: f32) -> Result<(), String> {
        let Some(idx) = self.active_colour_index() else {
            return Err("no active colour layer".to_string());
        };
        let before = self.albedo.layers[idx].clone();
        let next = AlbedoLayer {
            opacity: (before.opacity + delta).clamp(0.0, 1.0),
            ..before.clone()
        };
        if next == before {
            return Ok(());
        }
        self.record();
        self.albedo.layers[idx] = next.clone();
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Layer '{}' opacity {:.2}", next.name, next.opacity);
        Ok(())
    }

    /// Cycle the active layer blend mode.
    pub fn cycle_layer_blend(&mut self) -> Result<(), String> {
        let Some(idx) = self.active_colour_index() else {
            return Err("no active colour layer".to_string());
        };
        let next = match self.albedo.layers[idx].blend {
            BlendMode::Normal => BlendMode::Multiply,
            BlendMode::Multiply => BlendMode::Add,
            BlendMode::Add => BlendMode::Screen,
            BlendMode::Screen => BlendMode::Overlay,
            BlendMode::Overlay => BlendMode::Normal,
        };
        self.record();
        self.albedo.layers[idx].blend = next;
        self.heightfield_rev += 1;
        self.dirty = true;
        let name = self.albedo.layers[idx].name.clone();
        self.status = format!("Layer '{name}' blend {}", next.as_str());
        Ok(())
    }

    /// Toggle the active layer between enabled and disabled.
    pub fn toggle_colour_layer(&mut self) -> Result<(), String> {
        let Some(idx) = self.active_colour_index() else {
            return Err("no active colour layer".to_string());
        };
        self.record();
        self.albedo.layers[idx].enabled = !self.albedo.layers[idx].enabled;
        self.heightfield_rev += 1;
        self.dirty = true;
        let name = self.albedo.layers[idx].name.clone();
        let on = self.albedo.layers[idx].enabled;
        self.status = format!("Layer '{name}' {}", if on { "enabled" } else { "disabled" });
        Ok(())
    }

    /// Change the roughness base by `delta`, clamped to `0..=1`.
    pub fn adjust_roughness(&mut self, delta: f32) {
        let before = self.albedo.roughness.base;
        let next = (before + delta).clamp(0.0, 1.0);
        if (next - before).abs() < 1e-6 {
            return;
        }
        self.record();
        self.albedo.roughness.base = next;
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Roughness base {next:.2}");
    }

    /// RGB overlay for the current view mode, one colour per grid cell.
    pub fn overlay_rgb(&self) -> Option<Vec<[u8; 3]>> {
        match self.view_mode {
            ViewMode::Terrain => None,
            ViewMode::Mask => {
                let m = self.masks.iter().find(|m| m.name == self.active_mask)?;
                Some(
                    m.data
                        .iter()
                        .map(|&v| {
                            let g = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                            [g, g, g]
                        })
                        .collect(),
                )
            }
            ViewMode::Splat => {
                let splat = self.splat.as_ref()?;
                let rgb = splat.preview_rgb(self.heightfield.cells()).ok()?;
                Some(rgb.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect())
            }
            ViewMode::Texture => {
                let baked = self.baked().ok()?;
                Some(
                    baked
                        .albedo
                        .chunks_exact(3)
                        .map(|c| [c[0], c[1], c[2]])
                        .collect(),
                )
            }
            ViewMode::River => Some(self.corridor_overlay(true)),
            ViewMode::Road => Some(self.corridor_overlay(false)),
            ViewMode::Objects => {
                let cells = self.heightfield.cells();
                let mask = if self.objects.is_empty() {
                    vec![0.0f32; cells]
                } else {
                    object_footprint_mask(&self.heightfield, &self.objects).ok()?
                };
                Some(
                    mask.iter()
                        .map(|&v| {
                            let v = v.clamp(0.0, 1.0);
                            [
                                (v * 255.0).round() as u8,
                                (v * 150.0).round() as u8,
                                (v * 40.0).round() as u8,
                            ]
                        })
                        .collect(),
                )
            }
        }
    }

    fn corridor_overlay(&self, rivers: bool) -> Vec<[u8; 3]> {
        let cells = self.heightfield.cells();
        let names: Vec<&str> = if rivers {
            self.rivers.iter().map(|r| r.name.as_str()).collect()
        } else {
            self.roads.iter().map(|r| r.name.as_str()).collect()
        };
        let mut union = vec![0.0f32; cells];
        let mut found = false;
        for layer in &self.masks {
            if names.contains(&layer.name.as_str()) && layer.data.len() == cells {
                found = true;
                for (u, &v) in union.iter_mut().zip(&layer.data) {
                    if v > *u {
                        *u = v;
                    }
                }
            }
        }
        if !found && !names.is_empty() {
            // Projects without stored masks still show their carved corridor.
            let mut copy = self.heightfield.clone();
            let label = if rivers { "river-view" } else { "road-view" };
            let mask = if rivers {
                carve_rivers(&mut copy, &self.rivers, Some(label))
                    .ok()
                    .and_then(|r| r.mask)
            } else {
                carve_roads(&mut copy, &self.roads, Some(label))
                    .ok()
                    .and_then(|r| r.mask)
            };
            if let Some(m) = mask {
                if m.data.len() == cells {
                    union = m.data;
                }
            }
        }
        union
            .iter()
            .map(|&v| {
                let v = v.clamp(0.0, 1.0);
                if rivers {
                    [
                        (v * 50.0).round() as u8,
                        (v * 140.0).round() as u8,
                        (v * 235.0).round() as u8,
                    ]
                } else {
                    [
                        (v * 235.0).round() as u8,
                        (v * 175.0).round() as u8,
                        (v * 50.0).round() as u8,
                    ]
                }
            })
            .collect()
    }

    /// Toggle the Objects panel.
    pub fn toggle_objects_panel(&mut self) {
        self.show_objects_panel = !self.show_objects_panel;
    }

    /// True when the Objects panel should replace the node area in the left
    /// panel.
    pub fn objects_panel_visible(&self) -> bool {
        self.show_objects_panel || self.tool == Tool::Object || self.view_mode == ViewMode::Objects
    }

    /// Toggle the Prompt panel.
    pub fn toggle_prompt_panel(&mut self) {
        self.show_prompt_panel = !self.show_prompt_panel;
    }

    /// True when the Prompt panel is shown instead of the node palette.
    pub fn prompt_panel_visible(&self) -> bool {
        self.show_prompt_panel
    }

    /// Set the description used by the next proposal.
    pub fn set_prompt_text(&mut self, text: &str) {
        self.prompt_text = text.to_string();
    }

    /// Set the seed used by the next proposal.
    pub fn set_prompt_seed(&mut self, seed: u64) {
        self.prompt_seed = seed;
    }

    /// Build a proposal from the current text and seed. Nothing in the
    /// document changes: the proposal stays in `prompt_plan` until accepted.
    pub fn propose_prompt(&mut self) -> Result<(), String> {
        let text = self.prompt_text.trim().to_string();
        if text.is_empty() {
            self.prompt_plan = None;
            let msg = "Prompt error: enter a description first".to_string();
            self.status = msg.clone();
            return Err(msg);
        }
        let endpoint = self
            .prompt_model_endpoint
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let offline = endpoint.is_none();
        let plan = plan_for(
            &text,
            Some(self.prompt_seed),
            offline,
            endpoint,
            self.prompt_model.as_deref(),
        )
        .map_err(|e| {
            let msg = format!("Prompt error: {e}");
            self.status = msg.clone();
            msg
        })?;
        plan.validate().map_err(|e| {
            let msg = format!("Prompt error: {e}");
            self.status = msg.clone();
            msg
        })?;
        self.prompt_plan = Some(plan.clone());
        self.status = format!(
            "Proposed preset '{}' ({} nodes, {} steps, seed {}) - Accept, Edit or Reject. {}",
            plan.preset,
            plan.graph.nodes.len(),
            plan.steps.len(),
            plan.seed,
            plan.disclosure
        );
        Ok(())
    }

    /// Apply the current proposal as one undoable edit. The proposal is only
    /// applied when this is called explicitly.
    pub fn accept_prompt(&mut self) -> Result<(), String> {
        let plan = self
            .prompt_plan
            .clone()
            .ok_or_else(|| "no prompt proposal to accept".to_string())?;
        plan.validate().map_err(|e| e.to_string())?;
        let project = plan
            .apply(self.heightfield.width, self.heightfield.height)
            .map_err(|e| {
                let msg = format!("Prompt apply error: {e}");
                self.status = msg.clone();
                msg
            })?;
        self.record();
        self.heightfield = project.heightfield;
        self.graph = project.graph.unwrap_or_else(|| self.graph.clone());
        self.masks = project.masks;
        self.splat = project.splat;
        self.albedo = project.albedo;
        self.rivers = project.rivers;
        self.roads = project.roads;
        self.objects = project.objects;
        self.selected_node = self
            .graph
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Output))
            .or_else(|| self.graph.nodes.first())
            .map(|n| n.id.clone());
        self.selected_object = self.objects.first().map(|o| o.name.clone());
        self.sync_selection();
        self.prompt_plan = None;
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!(
            "Applied prompt '{}' ({} rivers, {} roads, {} objects). {}",
            plan.preset,
            plan.rivers.len(),
            plan.roads.len(),
            plan.objects.len(),
            plan.disclosure
        );
        Ok(())
    }

    /// Reject the current proposal. The document is left untouched.
    pub fn reject_prompt(&mut self) {
        self.prompt_plan = None;
        self.status = "Prompt proposal rejected".to_string();
    }

    /// Edit the proposal by advancing to the next deterministic seed and
    /// proposing again. Nothing is applied.
    pub fn edit_prompt(&mut self) -> Result<(), String> {
        self.prompt_seed = self.prompt_seed.wrapping_add(1);
        self.propose_prompt()
    }

    /// Add a point to the river path being drawn.
    pub fn river_click(&mut self, x: f32, y: f32) -> bool {
        let p = [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)];
        if let Some(last) = self.river_points.last() {
            if (last[0] - p[0]).abs() < 0.002 && (last[1] - p[1]).abs() < 0.002 {
                return false;
            }
        }
        self.river_points.push(p);
        self.status = format!(
            "River: {} point(s), Enter to carve",
            self.river_points.len()
        );
        self.heightfield_rev += 1;
        true
    }

    /// Remove the last river point. Returns true if one was removed.
    pub fn undo_river_point(&mut self) -> bool {
        let removed = self.river_points.pop().is_some();
        if removed {
            self.status = format!("River: {} point(s)", self.river_points.len());
        }
        removed
    }

    /// Discard the river path being drawn.
    pub fn cancel_river(&mut self) {
        self.river_points.clear();
        self.status = "River path cancelled".to_string();
    }

    /// Carve the river path with the current settings as one undo step.
    pub fn finish_river(&mut self) -> Result<RiverReport, String> {
        let name = if self.river_name.trim().is_empty() {
            "river".to_string()
        } else {
            self.river_name.trim().to_string()
        };
        let spec = RiverSpec {
            name: name.clone(),
            points: self.river_points.clone(),
            width: self.river_width,
            depth: self.river_depth,
            bed_slope: self.river_bed_slope,
            meander: self.river_meander,
            meander_frequency: 2.0,
            meander_seed: 1,
            bank_falloff: self.river_bank_falloff,
            flow_detail: self.river_flow_detail,
            width_profile: Vec::new(),
            depth_profile: Vec::new(),
            enabled: true,
        };
        validate_rivers(&[spec.clone()]).map_err(|e| e.to_string())?;
        let protect = project_carve_protect_mask(
            &self.heightfield,
            &self.rivers,
            &self.roads,
            &self.pads,
            &self.masks,
            true,
            0.0,
            0.0,
        )
        .map_err(|e| e.to_string())?;
        self.record();
        let result = carve_rivers_protected(
            &mut self.heightfield,
            &[spec.clone()],
            Some(&name),
            Some(&protect),
        );
        let res = match result {
            Ok(r) => r,
            Err(e) => {
                self.undo_stack.pop();
                return Err(e.to_string());
            }
        };
        let report = res
            .reports
            .into_iter()
            .next()
            .ok_or_else(|| "river carve produced no report".to_string())?;
        self.rivers.retain(|r| r.name != name);
        self.rivers.push(spec);
        if let Some(mask) = res.mask {
            self.masks.retain(|m| m.name != name);
            self.masks.push(mask);
            self.active_mask = name.clone();
        }
        self.river_points.clear();
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!(
            "River {}: {} cells, max cut {:.1} m",
            name, report.carved_cells, report.max_cut_m
        );
        Ok(report)
    }

    /// Add a point to the road path being drawn.
    pub fn road_click(&mut self, x: f32, y: f32) -> bool {
        let p = [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)];
        if let Some(last) = self.road_points.last() {
            if (last[0] - p[0]).abs() < 0.002 && (last[1] - p[1]).abs() < 0.002 {
                return false;
            }
        }
        self.road_points.push(p);
        self.status = format!("Road: {} point(s), Enter to carve", self.road_points.len());
        self.heightfield_rev += 1;
        true
    }

    /// Remove the last road point. Returns true if one was removed.
    pub fn undo_road_point(&mut self) -> bool {
        let removed = self.road_points.pop().is_some();
        if removed {
            self.status = format!("Road: {} point(s)", self.road_points.len());
        }
        removed
    }

    /// Discard the road path being drawn.
    pub fn cancel_road(&mut self) {
        self.road_points.clear();
        self.status = "Road path cancelled".to_string();
    }

    /// Cycle the road cut/fill mode.
    pub fn cycle_road_mode(&mut self) {
        self.road_mode = match self.road_mode {
            CutFillMode::Cut => CutFillMode::Fill,
            CutFillMode::Fill => CutFillMode::Both,
            CutFillMode::Both => CutFillMode::Cut,
        };
    }

    /// Carve the road path with the current settings as one undo step.
    pub fn finish_road(&mut self) -> Result<RoadReport, String> {
        let name = if self.road_name.trim().is_empty() {
            "road".to_string()
        } else {
            self.road_name.trim().to_string()
        };
        let spec = RoadSpec {
            name: name.clone(),
            points: self.road_points.clone(),
            width: self.road_width,
            shoulder: self.road_shoulder,
            mode: self.road_mode,
            max_cut_slope: self.road_max_cut_slope,
            max_fill_slope: self.road_max_fill_slope,
            crown: self.road_crown,
            smoothing: self.road_smoothing,
            enabled: true,
        };
        validate_roads(&[spec.clone()]).map_err(|e| e.to_string())?;
        let protect = project_carve_protect_mask(
            &self.heightfield,
            &self.rivers,
            &self.roads,
            &self.pads,
            &self.masks,
            false,
            0.0,
            0.0,
        )
        .map_err(|e| e.to_string())?;
        self.record();
        let result = carve_roads_protected(
            &mut self.heightfield,
            &[spec.clone()],
            Some(&name),
            Some(&protect),
        );
        let res = match result {
            Ok(r) => r,
            Err(e) => {
                self.undo_stack.pop();
                return Err(e.to_string());
            }
        };
        let report = res
            .reports
            .into_iter()
            .next()
            .ok_or_else(|| "road carve produced no report".to_string())?;
        self.roads.retain(|r| r.name != name);
        self.roads.push(spec);
        if let Some(mask) = res.mask {
            self.masks.retain(|m| m.name != name);
            self.masks.push(mask);
            self.active_mask = name.clone();
        }
        self.road_points.clear();
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!(
            "Road {}: {} cells ({} cut, {} fill), max cut {:.1} m fill {:.1} m",
            name,
            report.changed_cells,
            report.cut_cells,
            report.fill_cells,
            report.max_cut_m,
            report.max_fill_m
        );
        Ok(report)
    }

    /// Add or replace a mesh object as one undo step.
    pub fn add_object(&mut self, obj: MeshObject) -> Result<String, String> {
        let name = obj.name.clone();
        if name.trim().is_empty() {
            return Err("object name must not be empty".to_string());
        }
        let mut next: Vec<MeshObject> = self
            .objects
            .iter()
            .filter(|o| o.name != name)
            .cloned()
            .collect();
        next.push(obj);
        validate_objects(&next).map_err(|e| e.to_string())?;
        self.record();
        self.objects = next;
        self.selected_object = Some(name.clone());
        self.show_objects_panel = true;
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Added object {name}");
        Ok(name)
    }

    fn unique_object_name(&self, base: &str) -> String {
        for i in 1..=9999 {
            let name = format!("{base}{i}");
            if !self.objects.iter().any(|o| o.name == name) {
                return name;
            }
        }
        format!("{base}_{}", self.objects.len() + 1)
    }

    /// Add a primitive object (box, cylinder or cone) at the tile centre.
    pub fn add_primitive(&mut self, kind: &str) -> Result<String, String> {
        let base = kind.to_ascii_lowercase();
        let (shape, prefix) = match base.as_str() {
            "box" | "cube" => (
                MeshObjectKind::Box {
                    width: 60.0,
                    depth: 60.0,
                    height: 40.0,
                },
                "box",
            ),
            "cylinder" | "cyl" => (
                MeshObjectKind::Cylinder {
                    radius: 20.0,
                    height: 60.0,
                    segments: 16,
                },
                "cylinder",
            ),
            "cone" => (
                MeshObjectKind::Cone {
                    radius: 25.0,
                    height: 50.0,
                    segments: 16,
                },
                "cone",
            ),
            _ => {
                return Err(format!(
                    "unknown primitive '{kind}' (choose box, cylinder or cone)"
                ))
            }
        };
        let name = self.unique_object_name(prefix);
        let obj = MeshObject::new(name, shape, [0.5, 0.5]);
        self.add_object(obj)
    }

    fn import_mesh_kind(
        &mut self,
        path: &Path,
        kind: Result<MeshObjectKind, terrane_core::TerraneError>,
        fallback: &str,
    ) -> Result<String, String> {
        let kind = kind.map_err(|e| e.to_string())?;
        let stem: String = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(fallback)
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let base = if stem.is_empty() {
            fallback.to_string()
        } else {
            stem
        };
        let mut name = base.clone();
        let mut i = 1;
        while self.objects.iter().any(|o| o.name == name) {
            i += 1;
            name = format!("{base}{i}");
        }
        let obj = MeshObject::new(name, kind, [0.5, 0.5]);
        self.add_object(obj)
    }

    /// Import a Wavefront OBJ file as a placed mesh object.
    pub fn import_obj(&mut self, path: &Path) -> Result<String, String> {
        let kind = load_obj_file(path);
        self.import_mesh_kind(path, kind, "obj")
    }

    /// Import a binary or ASCII STL file as a placed mesh object.
    pub fn import_stl(&mut self, path: &Path) -> Result<String, String> {
        let kind = load_stl_file(path);
        self.import_mesh_kind(path, kind, "stl")
    }

    /// Build an erosion protection mask from the stored river and road
    /// corridors. Returns an error when the project has no enabled river or
    /// road.
    pub fn generate_protect_mask(&mut self, name: Option<&str>) -> Result<String, String> {
        let painted = self
            .masks
            .iter()
            .any(|m| m.name == "protect" && m.data.iter().any(|v| *v > 0.0));
        let has_sources = self.rivers.iter().any(|r| r.enabled)
            || self.roads.iter().any(|r| r.enabled)
            || !self.pads.is_empty()
            || painted;
        if !has_sources {
            return Err(
                "carve a river or road, add a pad or paint the Protect mask first to build a protect mask"
                    .to_string(),
            );
        }
        let label = name
            .map(str::to_string)
            .unwrap_or_else(|| unique_mask_name(&self.masks, "protect-roads"));
        if label.is_empty() || label.contains(':') {
            return Err(format!(
                "mask name '{label}' must be non-empty and must not contain ':'"
            ));
        }
        let data = project_protect_mask(
            &self.heightfield,
            &self.rivers,
            &self.roads,
            &self.pads,
            &self.masks,
            0.0,
            12.0,
        )
        .map_err(|e| e.to_string())?;
        if data.len() != self.heightfield.cells() {
            return Err("protect mask has an unexpected size".to_string());
        }
        self.record();
        let layer = MaskLayer {
            name: label.clone(),
            data,
        };
        if let Some(existing) = self.masks.iter_mut().find(|m| m.name == label) {
            *existing = layer;
        } else {
            self.masks.push(layer);
        }
        self.active_mask = label.clone();
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status =
            format!("Protect mask '{label}' built from roads, rivers, pads and painted mask");
        Ok(label)
    }

    /// Paint the painted protection mask (`protect`) at normalized coordinates.
    /// Creates the mask layer on the first dab.
    pub fn paint_protect_at(&mut self, x: f32, y: f32) -> Option<MaskPaintReport> {
        let w = self.heightfield.width;
        let h = self.heightfield.height;
        let radius = self.brush_radius;
        let strength = self.brush_strength;
        if !self.masks.iter().any(|m| m.name == "protect") {
            self.masks.push(MaskLayer {
                name: "protect".to_string(),
                data: vec![0.0; self.heightfield.cells()],
            });
        }
        let mask = self.masks.iter_mut().find(|m| m.name == "protect")?;
        match paint_mask(mask, w, h, x, y, radius, strength, Some(1.0)) {
            Ok(report) => {
                self.heightfield_rev += 1;
                self.dirty = true;
                self.status = format!(
                    "Protect: {} cells painted, max {:.3}",
                    report.changed_cells, report.max_delta
                );
                Some(report)
            }
            Err(e) => {
                self.status = format!("Protect paint error: {e}");
                None
            }
        }
    }

    /// Import a river path from a JSON, GeoJSON or CSV file into the draft
    /// river polyline. Press Enter or Finish to carve it.
    pub fn import_river_path_file(&mut self, path: &Path) -> Result<usize, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read river path {}: {e}", path.display()))?;
        let points = parse_river_path(&text).map_err(|e| e.to_string())?;
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            let clean: String = stem
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if !clean.is_empty() {
                self.river_name = clean;
            }
        }
        self.set_river_path(points)
    }

    /// Set the draft river path from parsed points.
    pub fn set_river_path(&mut self, points: Vec<[f32; 2]>) -> Result<usize, String> {
        if points.len() < 2 {
            return Err("river path needs at least 2 points".to_string());
        }
        validate_rivers(&[RiverSpec::new(
            self.river_name.clone(),
            points.clone(),
            self.river_width,
            self.river_depth,
        )])
        .map_err(|e| e.to_string())?;
        let n = points.len();
        self.river_points = points;
        self.tool = Tool::River;
        self.heightfield_rev += 1;
        self.status = format!("River path imported: {n} points, Enter to carve");
        Ok(n)
    }

    /// Add a flat pad at normalized coordinates, flatten it into the terrain
    /// and store it for protection. One undo step.
    pub fn add_pad_at(
        &mut self,
        x: f32,
        y: f32,
        radius_m: f32,
        falloff_m: f32,
    ) -> Result<String, String> {
        let base = format!("pad{}", self.pads.len() + 1);
        let name = unique_pad_name(&self.pads, &base);
        let pad = PadSpec::new(
            name.clone(),
            [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)],
            radius_m,
            falloff_m,
        );
        pad.validate().map_err(|e| e.to_string())?;
        self.record();
        let changed = match flatten_pads(&mut self.heightfield, std::slice::from_ref(&pad)) {
            Ok(n) => n,
            Err(e) => {
                self.undo_stack.pop();
                return Err(e.to_string());
            }
        };
        self.pads.push(pad);
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!(
            "Pad {name}: {changed} cells flattened ({radius_m} m radius), protected from erosion and carving"
        );
        Ok(name)
    }

    /// Remove a stored pad. The terrain stays as it is; the pad is no longer
    /// protected.
    pub fn remove_pad(&mut self, name: &str) -> Result<(), String> {
        let idx = self
            .pads
            .iter()
            .position(|p| p.name == name)
            .ok_or_else(|| format!("no pad '{name}'"))?;
        self.record();
        self.pads.remove(idx);
        self.dirty = true;
        self.status = format!("Pad '{name}' removed");
        Ok(())
    }

    /// Select a material layer by name.
    pub fn select_material(&mut self, name: &str) -> bool {
        let ok = self
            .splat
            .as_ref()
            .map(|s| s.materials.iter().any(|m| m == name))
            .unwrap_or(false);
        if ok {
            self.active_material = name.to_string();
            self.show_materials_panel = true;
            true
        } else {
            false
        }
    }

    /// Build a project value from the current editor state.
    pub fn to_project(&self) -> Project {
        Project {
            heightfield: self.heightfield.clone(),
            graph: Some(self.graph.clone()),
            masks: self.masks.clone(),
            splat: self.splat.clone(),
            textures: self.textures.clone(),
            albedo: self.albedo.clone(),
            rivers: self.rivers.clone(),
            roads: self.roads.clone(),
            objects: self.objects.clone(),
            materials: self.materials.clone(),
            pads: self.pads.clone(),
            extra_header: Default::default(),
        }
    }

    /// Apply an undoable material edit through the core project helpers.
    fn edit_materials(
        &mut self,
        f: impl FnOnce(&mut Project) -> Result<(), terrane_core::TerraneError>,
    ) -> Result<(), String> {
        let mut project = self.to_project();
        let before_materials = project.materials.clone();
        let before_splat = project.splat.clone();
        if let Err(e) = f(&mut project) {
            return Err(e.to_string());
        }
        if project.materials == before_materials && project.splat == before_splat {
            return Ok(());
        }
        self.record();
        self.materials = project.materials;
        self.splat = project.splat;
        self.heightfield_rev += 1;
        self.dirty = true;
        self.sync_selection();
        Ok(())
    }

    /// Add a material layer (and weight plane). Returns the new layer name.
    pub fn add_material_layer(&mut self) -> Result<String, String> {
        let mut name = format!("layer{}", self.materials.len() + 1);
        let mut n = self.materials.len() + 1;
        let existing: Vec<String> = self
            .splat
            .as_ref()
            .map(|s| s.materials.clone())
            .unwrap_or_default();
        while existing.contains(&name) || self.materials.iter().any(|l| l.name == name) {
            n += 1;
            name = format!("layer{n}");
        }
        let target = name.clone();
        self.edit_materials(|p| {
            p.add_material(&target)?;
            Ok(())
        })?;
        self.active_material = target.clone();
        self.status = format!("Material layer '{target}' added");
        Ok(target)
    }

    /// Remove a material layer and its weight plane. At least one stays.
    pub fn remove_material_layer(&mut self, name: &str) -> Result<(), String> {
        let target = name.to_string();
        self.edit_materials(|p| p.remove_material(&target))?;
        if self.active_material == target {
            if let Some(splat) = &self.splat {
                self.active_material = splat.materials.first().cloned().unwrap_or_default();
            }
        }
        self.status = format!("Material layer '{target}' removed");
        Ok(())
    }

    /// Move a material layer up (`delta < 0`) or down (`delta > 0`).
    pub fn move_material_layer(&mut self, name: &str, delta: i32) -> Result<(), String> {
        let len = self.materials.len();
        if len <= 1 {
            return Ok(());
        }
        let idx = self
            .materials
            .iter()
            .position(|l| l.name == name)
            .ok_or_else(|| format!("no material '{name}'"))?;
        let to = (idx as i32 + delta).clamp(0, len as i32 - 1) as usize;
        if to == idx {
            return Ok(());
        }
        let target = name.to_string();
        self.edit_materials(|p| {
            p.move_material(&target, to)?;
            Ok(())
        })?;
        self.status = format!("Material layer '{target}' moved to position {}", to + 1);
        Ok(())
    }

    /// Toggle the mute flag of a material layer.
    pub fn toggle_material_muted(&mut self, name: &str) -> Result<bool, String> {
        let target = name.to_string();
        let muted = !self
            .materials
            .iter()
            .find(|l| l.name == name)
            .map(|l| l.muted)
            .ok_or_else(|| format!("no material '{name}'"))?;
        self.edit_materials(|p| p.set_material_muted(&target, muted))?;
        self.status = format!(
            "Material layer '{target}' {}",
            if muted { "muted" } else { "unmuted" }
        );
        Ok(muted)
    }

    /// Attach or clear a stored texture on a material layer.
    pub fn set_material_texture_name(
        &mut self,
        name: &str,
        kind: TextureKind,
        texture: Option<&str>,
    ) -> Result<(), String> {
        let target = name.to_string();
        let tex = texture.map(str::to_string);
        self.edit_materials(|p| p.set_material_texture(&target, kind, tex.as_deref()))?;
        self.status = match texture {
            Some(t) => format!("Material '{target}' {} texture: {t}", kind.as_str()),
            None => format!("Material '{target}' {} texture cleared", kind.as_str()),
        };
        Ok(())
    }

    /// Cycle the selected layer's texture of one kind through stored textures
    /// of that kind (None -> first -> ... -> None).
    pub fn cycle_material_texture(
        &mut self,
        name: &str,
        kind: TextureKind,
    ) -> Result<Option<String>, String> {
        let current = self
            .materials
            .iter()
            .find(|l| l.name == name)
            .ok_or_else(|| format!("no material '{name}'"))?;
        let cur = match kind {
            TextureKind::Albedo => current.colour_texture.clone(),
            TextureKind::Roughness => current.roughness_texture.clone(),
            TextureKind::Normal => current.normal_texture.clone(),
        };
        let available: Vec<String> = self
            .textures
            .iter()
            .filter(|t| t.kind == kind)
            .map(|t| t.name.clone())
            .collect();
        let next = if available.is_empty() {
            None
        } else {
            match cur
                .as_ref()
                .and_then(|c| available.iter().position(|a| a == c))
            {
                Some(i) => available.get(i + 1).cloned(),
                None => available.first().cloned(),
            }
        };
        self.set_material_texture_name(name, kind, next.as_deref())?;
        Ok(next)
    }

    /// Recompute material weights automatically from slope, height and
    /// curvature rules. One undo step.
    pub fn auto_weight_materials(&mut self) -> Result<(), String> {
        self.edit_materials(terrane_core::apply_auto_weights)?;
        self.status = "Material weights generated from slope, height and curvature".to_string();
        Ok(())
    }

    /// Export weight maps, packed splat maps, albedo, roughness and the
    /// combined normal map for the material layers into `dir`.
    pub fn export_material_maps_to(
        &self,
        dir: &Path,
        prefix: &str,
    ) -> Result<Vec<PathBuf>, String> {
        let splat = self
            .splat
            .as_ref()
            .ok_or_else(|| "project has no splat map or materials".to_string())?;
        if self.materials.is_empty() {
            return Err("project has no material layers".to_string());
        }
        export_material_maps(
            &self.heightfield,
            &self.materials,
            splat,
            &self.textures,
            dir,
            prefix,
        )
        .map_err(|e| e.to_string())
    }

    /// Import a heightfield from a 16-bit/8-bit grayscale PNG or an
    /// uncompressed single-channel OpenEXR file, replacing the terrain with a
    /// fresh project on the imported grid. Returns the new size.
    pub fn import_heightfield_file(&mut self, path: &Path) -> Result<(usize, usize), String> {
        let hf = terrane_core::interchange::import_heightfield(path).map_err(|e| e.to_string())?;
        let (w, h) = (hf.width, hf.height);
        if !(64..=8192).contains(&w) || !(64..=8192).contains(&h) {
            return Err(format!(
                "heightfield {w}x{h} is outside the supported 64..=8192 desktop grid"
            ));
        }
        let project = Project {
            heightfield: hf,
            graph: None,
            masks: Vec::new(),
            splat: None,
            textures: Vec::new(),
            albedo: Default::default(),
            rivers: Vec::new(),
            roads: Vec::new(),
            objects: Vec::new(),
            materials: Vec::new(),
            pads: Vec::new(),
            extra_header: Default::default(),
        };
        let mut next = Editor::from_project(project, None);
        next.next_id = self.next_id;
        next.theme = self.theme;
        next.density = self.density;
        next.status = format!("Imported heightfield {w}x{h} from {}", path.display());
        *self = next;
        Ok((w, h))
    }

    /// Export the selected material or map as an 8-bit or 16-bit PNG.
    pub fn export_map_png(&self, path: &Path, bits16: bool) -> Result<(), String> {
        let kind = self.map_view.map_kind();
        if bits16 {
            maps::save_map_png16(&self.heightfield, kind, path).map_err(|e| e.to_string())
        } else {
            maps::save_map_png(&self.heightfield, kind, path, false).map_err(|e| e.to_string())
        }
    }

    /// Export the selected material or map as an uncompressed 16-bit half
    /// float OpenEXR (`Exr16`). The same map plane the PNG export uses is
    /// written, so height and erosion maps export the same data in both
    /// formats. Returns a short status summary.
    pub fn export_map_exr(&self, path: &Path) -> Result<String, String> {
        let kind = self.map_view.map_kind();
        let info = terrane_core::interchange::write_raster(
            path,
            &self.heightfield,
            terrane_core::interchange::RasterFormat::Exr16,
            kind,
            None,
        )
        .map_err(|e| e.to_string())?;
        Ok(format!(
            "Exported {} map to {} as EXR16 ({} bytes, {} channel{}, {})",
            kind.name(),
            path.display(),
            info.bytes,
            info.channels,
            if info.channels == 1 { "" } else { "s" },
            info.sample
        ))
    }

    /// Render the selected map viewer image as 8-bit RGB or grayscale bytes
    /// plus channel count (1 or 3).
    pub fn map_view_image(&self) -> Result<(u8, Vec<u8>), String> {
        maps::render_map(&self.heightfield, self.map_view.map_kind(), false)
            .map_err(|e| e.to_string())
    }

    /// Select a map in the viewer and open the panel.
    pub fn set_map_view(&mut self, view: MapView) {
        self.map_view = view;
        self.show_map_panel = true;
        self.status = format!("Map viewer: {}", view.label());
    }

    /// Import a glTF 2.0 or GLB file as a placed mesh object.
    pub fn import_gltf(&mut self, path: &Path) -> Result<String, String> {
        let kind = load_gltf_file(path);
        self.import_mesh_kind(path, kind, "gltf")
    }

    /// Export the whole scene (terrain, material, splat maps, objects) as glTF
    /// or GLB. Returns a short status summary.
    pub fn export_gltf_file(&self, path: &Path, glb: bool) -> Result<String, String> {
        let project = self.to_project();
        let stride = terrane_core::mesh::mesh_stride(
            self.heightfield.width,
            self.heightfield.height,
            750_000,
        );
        let report = if glb {
            terrane_core::export_glb_scene(&project, path, stride)
        } else {
            terrane_core::export_gltf_scene(&project, path, stride)
        }
        .map_err(|e| e.to_string())?;
        Ok(format!(
            "Exported {} ({} terrain vertices, {} objects, {} images) to {}",
            report.format.to_uppercase(),
            report.terrain_vertices,
            report.objects,
            report.images,
            path.display()
        ))
    }

    /// Default folder for material map export: next to the project file, or
    /// the current directory for unsaved projects.
    pub fn default_material_export_dir(&self) -> PathBuf {
        match &self.file_path {
            Some(p) => p.parent().unwrap_or(Path::new(".")).to_path_buf(),
            None => PathBuf::from("."),
        }
    }

    /// Select an object by name.
    pub fn select_object(&mut self, name: &str) -> bool {
        if self.objects.iter().any(|o| o.name == name) {
            self.selected_object = Some(name.to_string());
            self.show_objects_panel = true;
            true
        } else {
            false
        }
    }

    fn edit_object(&mut self, name: &str, f: impl FnOnce(&mut MeshObject)) -> Result<(), String> {
        let idx = self
            .objects
            .iter()
            .position(|o| o.name == name)
            .ok_or_else(|| format!("no object '{name}'"))?;
        let mut next = self.objects.clone();
        f(&mut next[idx]);
        validate_objects(&next).map_err(|e| e.to_string())?;
        if next == self.objects {
            return Ok(());
        }
        self.record();
        self.objects = next;
        self.selected_object = Some(name.to_string());
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Moved object {name}");
        Ok(())
    }

    /// Move or edit a stored object. Any field set to `None` is unchanged.
    pub fn move_object(
        &mut self,
        name: &str,
        position: Option<[f32; 2]>,
        rotation_deg: Option<f32>,
        scale: Option<f32>,
        offset_m: Option<f32>,
        snap_to_terrain: Option<bool>,
    ) -> Result<(), String> {
        self.edit_object(name, |o| {
            if let Some(p) = position {
                o.position = p;
            }
            if let Some(r) = rotation_deg {
                o.rotation_deg = r;
            }
            if let Some(s) = scale {
                o.scale = s;
            }
            if let Some(off) = offset_m {
                o.offset_m = off;
            }
            if let Some(snap) = snap_to_terrain {
                o.snap_to_terrain = snap;
            }
        })
    }

    /// Set one numeric transform field on an object as one undo step.
    pub fn set_object_field(
        &mut self,
        name: &str,
        field: ObjectField,
        value: f32,
    ) -> Result<(), String> {
        if !value.is_finite() {
            return Err("transform value must be a finite number".to_string());
        }
        self.edit_object(name, |o| field.apply(o, value))
    }

    /// Duplicate an object as one undo step. The copy gets a unique name and
    /// the same transform and shape. Returns the new name.
    pub fn duplicate_object(&mut self, name: &str) -> Result<String, String> {
        let source = self
            .objects
            .iter()
            .find(|o| o.name == name)
            .cloned()
            .ok_or_else(|| format!("no object '{name}'"))?;
        let new_name = self.unique_named_object(&format!("{name}_copy"), &[]);
        let mut copy = source;
        copy.name = new_name.clone();
        let mut next = self.objects.clone();
        next.push(copy);
        validate_objects(&next).map_err(|e| e.to_string())?;
        self.record();
        self.objects = next;
        self.selected_object = Some(new_name.clone());
        self.show_objects_panel = true;
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Duplicated {name} to {new_name}");
        Ok(new_name)
    }

    /// Rename an object as one undo step. Names must be non-empty, unique and
    /// must not contain ':'. Returns the trimmed new name.
    pub fn rename_object(&mut self, old: &str, new: &str) -> Result<String, String> {
        let trimmed = new.trim();
        if trimmed.is_empty() {
            return Err("object name must not be empty".to_string());
        }
        if trimmed.contains(':') {
            return Err("object name must not contain ':'".to_string());
        }
        if !self.objects.iter().any(|o| o.name == old) {
            return Err(format!("no object '{old}'"));
        }
        if trimmed == old {
            return Ok(old.to_string());
        }
        if self.objects.iter().any(|o| o.name == trimmed) {
            return Err(format!("object '{trimmed}' already exists"));
        }
        let mut next = self.objects.clone();
        for o in &mut next {
            if o.name == old {
                o.name = trimmed.to_string();
            }
        }
        validate_objects(&next).map_err(|e| e.to_string())?;
        self.record();
        self.objects = next;
        if self.selected_object.as_deref() == Some(old) {
            self.selected_object = Some(trimmed.to_string());
        }
        if self.csg_target.as_deref() == Some(old) {
            self.csg_target = Some(trimmed.to_string());
        }
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Renamed {old} to {trimmed}");
        Ok(trimmed.to_string())
    }

    fn unique_named_object(&self, base: &str, exclude: &[&str]) -> String {
        let taken = |candidate: &str| {
            exclude.contains(&candidate) || self.objects.iter().any(|o| o.name == candidate)
        };
        if !taken(base) {
            return base.to_string();
        }
        for i in 2..=9999 {
            let candidate = format!("{base}_{i}");
            if !taken(&candidate) {
                return candidate;
            }
        }
        format!("{base}_{}", self.objects.len() + 2)
    }

    /// CSG between two mesh objects (A and B) as one undo step. Both inputs
    /// stay in the scene; the result is added as a new object and selected.
    /// Returns the result object name and a summary.
    pub fn csg_mesh_objects(
        &mut self,
        a_name: &str,
        b_name: &str,
        op: terrane_core::CsgOp,
        result_name: Option<&str>,
    ) -> Result<(String, usize), String> {
        if a_name == b_name {
            return Err("CSG needs two different objects".to_string());
        }
        let a = self
            .objects
            .iter()
            .find(|o| o.name == a_name)
            .cloned()
            .ok_or_else(|| format!("no object '{a_name}'"))?;
        let b = self
            .objects
            .iter()
            .find(|o| o.name == b_name)
            .cloned()
            .ok_or_else(|| format!("no object '{b_name}'"))?;
        let base = match result_name {
            Some(n) if !n.trim().is_empty() => n.trim().to_string(),
            _ => format!("{a_name}_{}_{b_name}", op.as_str()),
        };
        if result_name.is_some() && (base == a_name || base == b_name) {
            return Err("CSG result name must differ from the inputs".to_string());
        }
        let name = self.unique_named_object(&base, &[a_name, b_name]);
        let obj = terrane_core::csg_mesh_objects(&self.heightfield, &a, &b, op, &name)
            .map_err(|e| e.to_string())?;
        let triangles = match &obj.kind {
            terrane_core::MeshObjectKind::Obj { triangles, .. } => triangles.len(),
            _ => 0,
        };
        let mut next = self.objects.clone();
        next.push(obj);
        validate_objects(&next).map_err(|e| e.to_string())?;
        self.record();
        self.objects = next;
        self.selected_object = Some(name.clone());
        self.show_objects_panel = true;
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!(
            "CSG {}: {} + {} -> {} ({} triangles)",
            op.as_str(),
            a_name,
            b_name,
            name,
            triangles
        );
        Ok((name, triangles))
    }

    /// CSG between one mesh object and the terrain heightfield as one undo
    /// step. Union raises covered cells to the mesh top, subtract lowers them
    /// to the mesh bottom and intersect clamps inside the footprint.
    pub fn csg_terrain(
        &mut self,
        object_name: &str,
        op: terrane_core::CsgOp,
    ) -> Result<terrane_core::CsgTerrainReport, String> {
        let obj = self
            .objects
            .iter()
            .find(|o| o.name == object_name)
            .cloned()
            .ok_or_else(|| format!("no object '{object_name}'"))?;
        let mut next = self.heightfield.clone();
        let report = terrane_core::csg_terrain_heightfield(&mut next, &obj, op)
            .map_err(|e| e.to_string())?;
        self.record();
        self.heightfield = next;
        self.selected_object = Some(object_name.to_string());
        self.show_objects_panel = true;
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!(
            "Terrain CSG {}: {} cells changed, max delta {:.2} m",
            op.as_str(),
            report.changed_cells,
            report.max_delta_m
        );
        Ok(report)
    }

    /// Remove an object by name as one undo step.
    pub fn remove_object(&mut self, name: &str) -> Result<(), String> {
        if !self.objects.iter().any(|o| o.name == name) {
            return Err(format!("no object '{name}'"));
        }
        self.record();
        self.objects.retain(|o| o.name != name);
        if self.selected_object.as_deref() == Some(name) {
            self.selected_object = self.objects.first().map(|o| o.name.clone());
        }
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = format!("Removed object {name}");
        Ok(())
    }

    /// Place the selected object at normalized coordinates on the terrain.
    /// With no selected object a box is added there.
    pub fn place_object_click(&mut self, x: f32, y: f32) -> Result<(), String> {
        let p = [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)];
        if let Some(name) = self.selected_object.clone() {
            if self.objects.iter().any(|o| o.name == name) {
                return self.move_object(&name, Some(p), None, None, None, None);
            }
        }
        let name = self.unique_object_name("box");
        let obj = MeshObject::new(
            name,
            MeshObjectKind::Box {
                width: 60.0,
                depth: 60.0,
                height: 40.0,
            },
            p,
        );
        self.add_object(obj)?;
        Ok(())
    }

    /// Apply the active brush at normalized viewport coordinates. Returns
    /// `None` when the orbit tool is active.
    pub fn brush_at(&mut self, x: f32, y: f32) -> Option<BrushReport> {
        let tool = self.tool.brush_tool()?;
        let stroke = BrushStroke {
            tool,
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
            radius: self.brush_radius,
            strength: self.brush_strength,
            target: None,
        };
        match apply_brush(&mut self.heightfield, &stroke) {
            Ok(report) => {
                self.heightfield_rev += 1;
                self.dirty = true;
                self.status = format!(
                    "{}: {} cells changed, max delta {:.4}",
                    report.tool, report.changed_cells, report.max_delta
                );
                Some(report)
            }
            Err(e) => {
                self.status = format!("Brush error: {e}");
                None
            }
        }
    }

    /// Apply one brush dab as a single undoable edit.
    pub fn brush_click(&mut self, x: f32, y: f32) -> Option<BrushReport> {
        self.begin_drag();
        let report = self.brush_at(x, y);
        self.end_drag();
        report
    }

    /// Flatten the active heightfield to 0.5 and clear erosion maps.
    pub fn clear(&mut self) {
        self.record();
        self.heightfield.data.fill(0.5);
        self.heightfield.maps = terrane_core::Maps::default();
        self.heightfield_rev += 1;
        self.dirty = true;
        self.status = "Cleared terrain to flat 0.5".to_string();
    }

    /// Replace the document with a fresh default project.
    pub fn new_project(&mut self) {
        let fresh = Editor::new_default();
        let next_id = self.next_id;
        *self = fresh;
        self.next_id = next_id;
        self.status = "New project".to_string();
    }
}

fn fbm(seed: u64) -> Generator {
    Generator::Fbm(FbmParams {
        seed,
        frequency: 2.6,
        octaves: 8,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    })
}

/// Default demo graph: fBm blended with ridged noise, curve, autolevel,
/// a height mask limiting hydraulic erosion, then thermal erosion.
pub fn default_graph(seed: u64) -> NodeGraph {
    let mut graph = NodeGraph::new();
    graph.nodes = vec![
        Node::new(
            "gen1",
            NodeKind::Generator {
                generator: fbm(seed),
            },
            16.0,
            12.0,
        ),
        Node::new(
            "gen2",
            NodeKind::Generator {
                generator: Generator::Ridged(RidgedParams {
                    seed: seed.wrapping_add(31),
                    frequency: 3.2,
                    octaves: 8,
                    lacunarity: 2.1,
                    gain: 0.52,
                    offset: 0.0,
                }),
            },
            16.0,
            108.0,
        ),
        Node::new(
            "op1",
            NodeKind::Operation {
                op: Op::Blend {
                    layer: Operand::Constant { value: 0.5 },
                    amount: 0.42,
                },
            },
            204.0,
            50.0,
        ),
        Node::new(
            "op2",
            NodeKind::Operation {
                op: Op::Curve {
                    points: vec![
                        [0.0, 0.0],
                        [0.3, 0.24],
                        [0.55, 0.58],
                        [0.78, 0.86],
                        [1.0, 1.0],
                    ],
                },
            },
            204.0,
            162.0,
        ),
        Node::new(
            "op3",
            NodeKind::Operation {
                op: Op::AutoLevel {
                    low_percentile: 0.5,
                    high_percentile: 99.5,
                },
            },
            204.0,
            264.0,
        ),
        Node::new(
            "msk1",
            NodeKind::MaskGenerator {
                generator: MaskGenerator::Height {
                    low: 0.22,
                    high: 0.86,
                },
            },
            204.0,
            392.0,
        ),
        Node::new(
            "ero1",
            NodeKind::Erosion {
                params: ErosionParams {
                    droplets: 30_000,
                    seed,
                    ..ErosionParams::default()
                },
            },
            16.0,
            356.0,
        ),
        Node::new(
            "thm1",
            NodeKind::Thermal {
                params: ThermalParams {
                    talus_angle_deg: 34.0,
                    iterations: 12,
                    rate: 0.5,
                },
                strata: Some(9),
            },
            16.0,
            452.0,
        ),
        Node::new("out1", NodeKind::Output, 204.0, 500.0),
    ];
    let links = [
        ("gen1", "height", "op1", "height"),
        ("gen2", "height", "op1", "layer"),
        ("op1", "height", "op2", "height"),
        ("op2", "height", "op3", "height"),
        ("op3", "height", "ero1", "height"),
        ("op3", "height", "msk1", "height"),
        ("msk1", "mask", "ero1", "mask"),
        ("ero1", "height", "thm1", "height"),
        ("thm1", "height", "out1", "height"),
    ];
    for (from, fp, to, tp) in links {
        graph.connections.push(Connection::new(
            Endpoint::new(from, fp),
            Endpoint::new(to, tp),
        ));
    }
    graph
}

/// Minimal graph for a heightfield opened from a v1 file: fBm generator to
/// output. The loaded heightfield is kept until the user evaluates the graph.
pub fn starter_graph(seed: u64) -> NodeGraph {
    let mut graph = NodeGraph::new();
    graph.nodes = vec![
        Node::new(
            "gen1",
            NodeKind::Generator {
                generator: fbm(seed),
            },
            16.0,
            40.0,
        ),
        Node::new("out1", NodeKind::Output, 204.0, 40.0),
    ];
    graph.connections.push(Connection::new(
        Endpoint::new("gen1", "height"),
        Endpoint::new("out1", "height"),
    ));
    graph
}

/// Default node kind for each palette button.
pub fn palette_kind(kind: &str, seed: u64) -> NodeKind {
    match kind {
        "generator" => NodeKind::Generator {
            generator: fbm(seed),
        },
        "tile" => NodeKind::Tile {
            generator: fbm(seed),
            cols: 2,
            rows: 2,
        },
        "process" => NodeKind::Process {
            params: terrane_core::erosion_extra::ProcessParams::Fluvial(
                terrane_core::erosion_extra::FluvialParams {
                    seed,
                    ..Default::default()
                },
            ),
        },
        "plugin" => NodeKind::Plugin {
            plugin: "examples/plugins/terrain_terrace.wasm".to_string(),
            params: terrane_core::plugin::PluginParams {
                seed,
                ..Default::default()
            },
        },
        "operation" => NodeKind::Operation {
            op: Op::Blend {
                layer: Operand::Constant { value: 0.5 },
                amount: 0.5,
            },
        },
        "erosion" => NodeKind::Erosion {
            params: ErosionParams {
                droplets: 30_000,
                seed,
                ..ErosionParams::default()
            },
        },
        "thermal" => NodeKind::Thermal {
            params: ThermalParams::default(),
            strata: None,
        },
        "output" => NodeKind::Output,
        "scalar" => NodeKind::Scalar { value: 0.5 },
        "mask" => NodeKind::Mask { value: 0.5 },
        "mask_generator" => NodeKind::MaskGenerator {
            generator: MaskGenerator::Noise {
                seed,
                frequency: 4.0,
                octaves: 5,
                lacunarity: 2.0,
                gain: 0.5,
                offset: 0.0,
            },
        },
        "mask_operation" => NodeKind::MaskOperation { op: MaskOp::Invert },
        _ => NodeKind::Output,
    }
}

/// Cycle a mask generator to the next variant.
pub fn cycle_mask_generator(g: &MaskGenerator) -> MaskGenerator {
    match g {
        MaskGenerator::Noise { .. } => MaskGenerator::Height {
            low: 0.2,
            high: 0.8,
        },
        MaskGenerator::Height { .. } => MaskGenerator::Slope {
            min_deg: 0.0,
            max_deg: 60.0,
        },
        MaskGenerator::Slope { .. } => MaskGenerator::Curvature { strength: 8.0 },
        MaskGenerator::Curvature { .. } => MaskGenerator::Flow,
        MaskGenerator::Flow => MaskGenerator::Wetness { radius: 3 },
        MaskGenerator::Wetness { .. } => MaskGenerator::Painted {
            name: "valley".to_string(),
        },
        MaskGenerator::Painted { .. } => MaskGenerator::Protect {
            margin_m: 0.0,
            feather_m: 12.0,
        },
        MaskGenerator::Protect { .. } => MaskGenerator::Noise {
            seed: 1,
            frequency: 4.0,
            octaves: 5,
            lacunarity: 2.0,
            gain: 0.5,
            offset: 0.0,
        },
    }
}

/// Cycle a mask operation to the next variant.
pub fn cycle_mask_op(op: &MaskOp) -> MaskOp {
    match op {
        MaskOp::Invert => MaskOp::Blur { radius: 2 },
        MaskOp::Blur { .. } => MaskOp::Erode { radius: 1 },
        MaskOp::Erode { .. } => MaskOp::Dilate { radius: 1 },
        MaskOp::Dilate { .. } => MaskOp::Levels {
            in_low: 0.0,
            in_high: 1.0,
            gamma: 1.0,
            out_low: 0.0,
            out_high: 1.0,
        },
        MaskOp::Levels { .. } => MaskOp::Combine {
            mode: MaskCombine::Multiply,
            amount: 1.0,
        },
        MaskOp::Combine { .. } => MaskOp::Invert,
    }
}

/// Cycle a generator to the next variant, keeping the seed.
pub fn cycle_generator(g: &Generator) -> Generator {
    let seed = match g {
        Generator::Fbm(p) => p.seed,
        Generator::Ridged(p) => p.seed,
        Generator::Billow(p) => p.seed,
        Generator::DomainWarp(p) => p.seed,
        Generator::Island(p) => p.seed,
        Generator::Terraces(p) => p.seed,
        Generator::Gradient(_) => 1,
    };
    match g {
        Generator::Fbm(_) => Generator::Ridged(RidgedParams {
            seed,
            ..RidgedParams::default()
        }),
        Generator::Ridged(_) => Generator::Billow(BillowParams {
            seed,
            ..BillowParams::default()
        }),
        Generator::Billow(_) => Generator::DomainWarp(DomainWarpParams {
            seed,
            source: Box::new(Generator::Fbm(FbmParams {
                seed: seed.wrapping_add(1),
                ..FbmParams::default()
            })),
            ..DomainWarpParams::default()
        }),
        Generator::DomainWarp(_) => Generator::Island(IslandParams {
            seed,
            ..IslandParams::default()
        }),
        Generator::Island(_) => Generator::Terraces(TerracesParams {
            seed,
            source: Box::new(Generator::Fbm(FbmParams {
                seed,
                ..FbmParams::default()
            })),
            ..TerracesParams::default()
        }),
        Generator::Terraces(_) => Generator::Gradient(GradientParams::default()),
        Generator::Gradient(_) => Generator::Fbm(FbmParams {
            seed,
            ..FbmParams::default()
        }),
    }
}

/// Cycle an operation to the next variant with sensible defaults.
pub fn cycle_op(op: &Op) -> Op {
    let layer = match op {
        Op::Add { layer, .. }
        | Op::Multiply { layer, .. }
        | Op::Blend { layer, .. }
        | Op::Min { layer }
        | Op::Max { layer } => layer.clone(),
        _ => Operand::Constant { value: 0.5 },
    };
    match op {
        Op::Add { .. } => Op::Multiply { layer, scale: 1.0 },
        Op::Multiply { .. } => Op::Blend { layer, amount: 0.5 },
        Op::Blend { .. } => Op::Min { layer },
        Op::Min { .. } => Op::Max { layer },
        Op::Max { .. } => Op::Clamp { min: 0.0, max: 1.0 },
        Op::Clamp { .. } => Op::Curve {
            points: vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]],
        },
        Op::Curve { .. } => Op::Levels {
            in_low: 0.0,
            in_high: 1.0,
            gamma: 1.0,
            out_low: 0.0,
            out_high: 1.0,
        },
        Op::Levels { .. } => Op::Invert,
        Op::Invert => Op::AutoLevel {
            low_percentile: 0.5,
            high_percentile: 99.5,
        },
        Op::AutoLevel { .. } => Op::Add { layer, scale: 0.1 },
    }
}

/// Port type colour hint for the graph UI.
pub fn port_colour(ty: PortType) -> [u8; 3] {
    match ty {
        PortType::Heightfield => terrane_core::palette::MERIDIAN.rgb,
        PortType::Scalar => terrane_core::palette::AMBER.rgb,
        PortType::Mask => terrane_core::palette::FLOW.rgb,
        PortType::MaskField => terrane_core::palette::WET.rgb,
    }
}

fn unique_mask_name(masks: &[MaskLayer], base: &str) -> String {
    if !masks.iter().any(|m| m.name == base) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let name = format!("{base}-{n}");
        if !masks.iter().any(|m| m.name == name) {
            return name;
        }
        n += 1;
    }
}

fn unique_pad_name(pads: &[PadSpec], base: &str) -> String {
    if !pads.iter().any(|p| p.name == base) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let name = format!("{base}-{n}");
        if !pads.iter().any(|p| p.name == name) {
            return name;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(size: u32) -> Heightfield {
        let meta = Meta {
            name: "test".into(),
            world_size_m: 1024.0,
            height_scale_m: 300.0,
            sea_level_m: 10.0,
            seed: 11,
        };
        Heightfield::new(size as usize, size as usize, 0.2, meta).unwrap()
    }

    fn simple_graph(seed: u64) -> NodeGraph {
        serde_json::from_value(serde_json::json!({
            "format": "terrane-graph",
            "version": 1,
            "nodes": [
                {"id": "gen", "kind": {"type": "generator", "generator": {"type": "fbm", "seed": seed, "frequency": 3.0, "octaves": 5, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}}, "x": 16.0, "y": 16.0},
                {"id": "out", "kind": {"type": "output"}, "x": 204.0, "y": 16.0}
            ],
            "connections": [
                {"from": {"node": "gen", "port": "height"}, "to": {"node": "out", "port": "height"}}
            ]
        }))
        .unwrap()
    }

    fn editor_with(graph: NodeGraph) -> Editor {
        let hf = flat(40);
        let mut ed = Editor::from_project(
            Project {
                heightfield: hf,
                graph: Some(graph),
                masks: Vec::new(),
                splat: None,

                textures: Vec::new(),

                albedo: Default::default(),
                rivers: Vec::new(),
                roads: Vec::new(),
                objects: Vec::new(),
                materials: Vec::new(),
                pads: Vec::new(),
                extra_header: Default::default(),
            },
            None,
        );
        ed.evaluate().unwrap();
        ed.dirty = false;
        ed
    }

    fn v1_file(hf: &Heightfield) -> Vec<u8> {
        let header = serde_json::json!({
            "format": "terrane", "width": hf.width, "height": hf.height,
            "channels": ["height"], "meta": hf.meta,
        });
        let hb = serde_json::to_vec(&header).unwrap();
        let mut buf = Vec::new();
        buf.extend_from_slice(b"TERRANE\0");
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&(hb.len() as u32).to_le_bytes());
        buf.extend_from_slice(&hb);
        for v in &hf.data {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        let crc = crc32(&buf);
        buf.extend_from_slice(&crc.to_le_bytes());
        buf
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    #[test]
    fn default_and_starter_graphs_validate() {
        let g = default_graph(7);
        g.validate().unwrap();
        assert_eq!(g.nodes.len(), 9);
        assert_eq!(g.connections.len(), 9);
        assert_eq!(g.output_node().unwrap().id, "out1");
        let count = |name: &str| {
            g.nodes
                .iter()
                .filter(|n| n.kind.type_name() == name)
                .count()
        };
        assert_eq!(count("generator"), 2);
        assert_eq!(count("operation"), 3);
        assert_eq!(count("erosion"), 1);
        assert_eq!(count("thermal"), 1);
        assert_eq!(count("mask_generator"), 1);
        assert_eq!(count("output"), 1);
        let s = starter_graph(7);
        s.validate().unwrap();
        assert_eq!(s.nodes.len(), 2);
        assert_eq!(s.connections.len(), 1);
        for kind in [
            "generator",
            "scalar",
            "mask",
            "operation",
            "erosion",
            "thermal",
            "mask_generator",
            "mask_operation",
        ] {
            let k = palette_kind(kind, 7);
            let _ = k.inputs();
            let _ = k.outputs();
        }
        assert_ne!(
            port_colour(PortType::Heightfield),
            port_colour(PortType::Scalar)
        );
        assert_ne!(port_colour(PortType::Scalar), port_colour(PortType::Mask));
        assert_ne!(
            port_colour(PortType::Mask),
            port_colour(PortType::MaskField)
        );
        let mut mg = MaskGenerator::Noise {
            seed: 1,
            frequency: 4.0,
            octaves: 5,
            lacunarity: 2.0,
            gain: 0.5,
            offset: 0.0,
        };
        for _ in 0..10 {
            let next = cycle_mask_generator(&mg);
            assert_ne!(next, mg);
            mg = next;
        }
        let mut mo = MaskOp::Invert;
        for _ in 0..10 {
            let next = cycle_mask_op(&mo);
            assert_ne!(next, mo);
            mo = next;
        }
        let g1 = cycle_generator(&fbm(7));
        assert_ne!(g1, fbm(7));
        assert_ne!(cycle_generator(&g1), g1);
        let base = Op::Invert;
        let mut op = base.clone();
        for _ in 0..30 {
            let next = cycle_op(&op);
            assert_ne!(next, op);
            op = next;
        }
    }

    #[test]
    fn evaluation_is_deterministic_and_matches_core_graph() {
        let mut a = editor_with(simple_graph(5));
        let graph = a.graph.clone();
        let core = graph.run(40, 40, a.heightfield.meta.clone()).unwrap();
        assert_eq!(a.heightfield.data, core.heightfield.data);
        let first = a.heightfield.data.clone();
        a.evaluate().unwrap();
        assert_eq!(a.heightfield.data, first);
        a.graph.nodes.iter_mut().for_each(|n| {
            if let NodeKind::Generator {
                generator: Generator::Fbm(p),
            } = &mut n.kind
            {
                p.seed = 6;
            }
        });
        a.evaluate().unwrap();
        assert_ne!(a.heightfield.data, first);
    }

    #[test]
    fn node_graph_edits_are_undoable_and_redoable() {
        let mut ed = editor_with(simple_graph(5));
        let base_heights = ed.heightfield.data.clone();
        assert_eq!(ed.graph.nodes.len(), 2);

        // Move with drag coalescing records one step.
        ed.begin_drag();
        ed.move_node("gen", 30.0, 40.0);
        ed.move_node("gen", 50.0, 60.0);
        ed.end_drag();
        assert_eq!(ed.undo_depth(), 1);
        assert_eq!(ed.graph.node("gen").unwrap().x, 50.0);
        assert!(ed.undo());
        assert_eq!(ed.graph.node("gen").unwrap().x, 16.0);
        assert_eq!(ed.undo_depth(), 0);
        assert!(ed.redo());
        assert_eq!(ed.graph.node("gen").unwrap().x, 50.0);

        // Parameter edits re-evaluate and undo bit-for-bit.
        let changed = fbm(99);
        ed.set_node_kind(
            "gen",
            NodeKind::Generator {
                generator: changed.clone(),
            },
        )
        .unwrap();
        let changed_heights = ed.heightfield.data.clone();
        assert_ne!(changed_heights, base_heights);
        assert!(ed.undo());
        assert_eq!(ed.heightfield.data, base_heights);
        assert!(ed.redo());
        assert_eq!(ed.heightfield.data, changed_heights);
        assert!(ed.undo());

        // Add, connect, disconnect, delete.
        let scalar = ed.add_node(NodeKind::Scalar { value: 0.5 });
        assert_eq!(ed.graph.nodes.len(), 3);
        assert_eq!(ed.selected_node.as_deref(), Some(scalar.as_str()));
        let mut scalar_link = ed.add_node(NodeKind::Operation {
            op: Op::Multiply {
                layer: Operand::Constant { value: 1.0 },
                scale: 1.0,
            },
        });
        let _ = &mut scalar_link;
        // Delete the extra operation again.
        ed.delete_node(&scalar_link).unwrap();
        let depth = ed.undo_depth();
        ed.delete_node(&scalar).unwrap();
        assert_eq!(ed.graph.nodes.len(), 2);
        assert_eq!(ed.undo_depth(), depth + 1);
        assert!(ed.undo());
        assert_eq!(ed.graph.nodes.len(), 3);
        assert!(ed.undo());
        assert_eq!(ed.graph.nodes.len(), 4);
        assert!(ed.undo());
        assert_eq!(ed.graph.nodes.len(), 3);
        assert!(ed.undo());
        assert_eq!(ed.graph.nodes.len(), 2);
        ed.graph.validate().unwrap();
        assert!(ed.delete_node("out").is_err());

        // Type checking on connect.
        let scalar = ed.add_node(NodeKind::Scalar { value: 0.5 });
        assert!(ed.connect(&scalar, "value", "out", "height").is_err());
        assert!(ed.connect("gen", "height", &scalar, "value").is_err());
        assert!(ed.connect("gen", "height", "out", "height").is_ok());
        ed.delete_node(&scalar).unwrap();
        assert_eq!(ed.graph.nodes.len(), 2);

        // Disconnect and reconnect via undo.
        assert!(ed.disconnect_index(5).is_err());
        ed.disconnect_index(0).unwrap();
        assert!(ed.graph.connections.is_empty());
        assert!(ed.graph.validate().is_ok());
        assert!(ed.undo());
        assert_eq!(ed.graph.connections.len(), 1);
        ed.graph.validate().unwrap();
        assert!(ed.disconnect("out", "height").is_ok());
        assert!(ed.disconnect("out", "height").is_err());
        assert!(ed.undo());
        ed.graph.validate().unwrap();
        assert!(ed.heightfield.data.len() == 40 * 40);
    }

    #[test]
    fn brush_dabs_and_strokes_are_undoable() {
        let mut ed = Editor::from_project(
            Project {
                heightfield: flat(48),
                graph: Some(simple_graph(5)),
                masks: Vec::new(),
                splat: None,

                textures: Vec::new(),

                albedo: Default::default(),
                rivers: Vec::new(),
                roads: Vec::new(),
                objects: Vec::new(),
                materials: Vec::new(),
                pads: Vec::new(),
                extra_header: Default::default(),
            },
            None,
        );
        ed.tool = Tool::Raise;
        ed.brush_radius = 0.25;
        ed.brush_strength = 1.0;
        let flat_heights = ed.heightfield.data.clone();
        let report = ed.brush_click(0.5, 0.5).unwrap();
        assert!(report.changed_cells > 0);
        assert!(report.max_delta > 0.2);
        let raised = ed.heightfield.data.clone();
        assert_ne!(raised, flat_heights);
        assert_eq!(ed.undo_depth(), 1);
        assert!(ed.undo());
        assert_eq!(ed.heightfield.data, flat_heights);
        assert!(ed.redo());
        assert_eq!(ed.heightfield.data, raised);
        assert!(ed.undo());

        // One drag of several dabs is one undo step.
        ed.begin_drag();
        for i in 0..4 {
            ed.brush_at(0.2 + i as f32 * 0.1, 0.4).unwrap();
        }
        ed.end_drag();
        assert_eq!(ed.undo_depth(), 1);
        let stroke = ed.heightfield.data.clone();
        assert!(ed.undo());
        assert_eq!(ed.heightfield.data, flat_heights);
        assert!(ed.redo());
        assert_eq!(ed.heightfield.data, stroke);
        assert!(ed.undo());

        // Build a bump, then each tool changes it and undoes cleanly.
        ed.tool = Tool::Raise;
        ed.brush_click(0.5, 0.5).unwrap();
        ed.brush_click(0.6, 0.5).unwrap();
        let bump = ed.heightfield.data.clone();
        for tool in [Tool::Lower, Tool::Smooth, Tool::Flatten] {
            ed.tool = tool;
            let before = ed.heightfield.data.clone();
            let r = ed.brush_click(0.5, 0.5).unwrap();
            assert!(r.changed_cells > 0, "{tool:?}");
            assert_ne!(ed.heightfield.data, before, "{tool:?}");
            assert!(ed.undo());
            assert_eq!(ed.heightfield.data, before, "{tool:?}");
            assert_eq!(ed.heightfield.data, bump, "{tool:?}");
        }
        // Erode brush: writes the height layer and the erosion/deposition
        // maps in one undo step in the same history stack as the other tools.
        {
            let mut ramp = editor_with(simple_graph(33));
            for y in 0..33 {
                for x in 0..33 {
                    ramp.heightfield.data[y * 33 + x] = 0.2 + 0.6 * (x as f32 / 32.0);
                }
            }
            ramp.tool = Tool::Erode;
            ramp.brush_radius = 0.25;
            ramp.brush_strength = 1.0;
            assert!(ramp.heightfield.maps.erosion.is_empty());
            let before = ramp.heightfield.clone();
            let r = ramp.brush_click(0.5, 0.5).unwrap();
            assert!(r.changed_cells > 0, "erode brush changed nothing");
            assert_ne!(ramp.heightfield.data, before.data);
            assert!(ramp.heightfield.maps.erosion.iter().any(|&v| v > 0.0));
            assert!(ramp.heightfield.maps.deposition.iter().any(|&v| v > 0.0));
            assert!(ramp.undo());
            assert_eq!(ramp.heightfield.data, before.data);
            assert!(ramp.heightfield.maps.erosion.is_empty());
            assert!(ramp.redo());
            assert!(ramp.heightfield.maps.erosion.iter().any(|&v| v > 0.0));
            // Shared history stack with a path edit.
            ramp.tool = Tool::River;
            ramp.tool = Tool::Erode;
            let after_erode = ramp.heightfield.data.clone();
            ramp.begin_drag();
            ramp.brush_at(0.5, 0.5);
            ramp.end_drag();
            assert_eq!(ramp.undo_depth(), 2);
            assert!(ramp.undo());
            assert_eq!(ramp.heightfield.data, after_erode);
        }
        ed.tool = Tool::Orbit;
        ed.brush_at(0.5, 0.5);
        ed.brush_click(0.5, 0.5);
        while ed.undo() {}
        ed.tool = Tool::Orbit;
        assert!(ed.brush_at(0.5, 0.5).is_none());
        assert!(ed.brush_click(0.5, 0.5).is_none());
        assert_eq!(ed.undo_depth(), 0);
    }

    #[test]
    fn clear_is_undoable() {
        let mut ed = editor_with(simple_graph(5));
        let before = ed.heightfield.data.clone();
        ed.clear();
        assert!(ed.heightfield.data.iter().all(|v| (*v - 0.5).abs() < 1e-6));
        assert!(ed.undo());
        assert_eq!(ed.heightfield.data, before);
        assert!(ed.redo());
        assert!(ed.heightfield.data.iter().all(|v| (*v - 0.5).abs() < 1e-6));
    }

    #[test]
    fn save_and_reopen_keeps_graph_and_v1_gets_starter_graph() {
        let dir = tempfile::tempdir().unwrap();
        let mut ed = editor_with(simple_graph(5));
        ed.brush_click(0.5, 0.5).unwrap();
        let path = dir.path().join("roundtrip.terrane");
        ed.save(&path).unwrap();
        assert!(!ed.dirty);
        assert_eq!(ed.file_path.as_deref(), Some(path.as_path()));

        let mut opened = Editor::new_default_for_test();
        opened.open(&path).unwrap();
        assert_eq!(opened.graph, ed.graph);
        assert_eq!(opened.heightfield.data, ed.heightfield.data);
        assert!(!opened.dirty);
        assert_eq!(opened.file_path.as_deref(), Some(path.as_path()));

        // v1 file: heights open as-is and a starter graph is added.
        let hf = flat(24);
        let v1 = dir.path().join("old.terrane");
        std::fs::write(&v1, v1_file(&hf)).unwrap();
        opened.open(&v1).unwrap();
        assert_eq!(opened.heightfield.data, hf.data);
        assert_eq!(opened.graph.nodes.len(), 2);
        opened.graph.validate().unwrap();
        assert!(opened.status.contains("no graph"));
        let v2 = dir.path().join("upgraded.terrane");
        opened.save(&v2).unwrap();
        let (version, header) = format::read_header(&v2).unwrap();
        assert_eq!(version, 7);
        assert!(header.get("graph").is_some());
        let reloaded = format::load_project(&v2).unwrap();
        assert_eq!(reloaded.heightfield.data, hf.data);
        assert_eq!(reloaded.graph.unwrap().nodes.len(), 2);

        // Saving with a graph that has no output fails cleanly.
        let mut broken = editor_with(simple_graph(5));
        broken
            .graph
            .nodes
            .retain(|n| !matches!(n.kind, NodeKind::Output));
        let bad = dir.path().join("bad.terrane");
        assert!(broken.save(&bad).is_err());
        assert!(!bad.exists());
    }

    #[test]
    fn default_project_has_masks_and_splat_and_cycles_views() {
        let mut ed = Editor::new_default();
        assert!(ed.masks.len() >= 3);
        let splat = ed.splat.as_ref().unwrap();
        assert_eq!(
            splat.materials,
            vec!["grass", "rock", "sand", "snow", "dirt"]
        );
        assert_eq!(ed.active_mask, "highlands");
        assert_eq!(ed.active_material, "grass");
        assert!(ed
            .graph
            .nodes
            .iter()
            .any(|n| matches!(n.kind, NodeKind::MaskGenerator { .. })));
        assert_eq!(ed.view_mode, ViewMode::Terrain);
        assert!(ed.overlay_rgb().is_none());
        ed.cycle_view_mode();
        assert_eq!(ed.view_mode, ViewMode::Mask);
        let mask_ov = ed.overlay_rgb().unwrap();
        assert_eq!(mask_ov.len(), ed.heightfield.cells());
        let g = mask_ov[0][0];
        assert!(mask_ov.iter().all(|c| c[0] == c[1] && c[1] == c[2]));
        let _ = g;
        ed.cycle_view_mode();
        assert_eq!(ed.view_mode, ViewMode::Splat);
        let splat_ov = ed.overlay_rgb().unwrap();
        assert_eq!(splat_ov.len(), ed.heightfield.cells());
        assert!(splat_ov.iter().any(|c| c[0] != c[1] || c[1] != c[2]));
        ed.cycle_view_mode();
        assert_eq!(ed.view_mode, ViewMode::Texture);
        let tex_ov = ed.overlay_rgb().unwrap();
        assert_eq!(tex_ov.len(), ed.heightfield.cells());
        assert!(tex_ov.iter().any(|c| c[0] != c[1] || c[1] != c[2]));
        assert!(!ed.has_material());
        assert!(ed.material_maps().is_none());
        ed.cycle_view_mode();
        assert_eq!(ed.view_mode, ViewMode::River);
        let river_ov = ed.overlay_rgb().unwrap();
        assert_eq!(river_ov.len(), ed.heightfield.cells());
        ed.cycle_view_mode();
        assert_eq!(ed.view_mode, ViewMode::Road);
        assert!(ed.overlay_rgb().is_some());
        ed.cycle_view_mode();
        assert_eq!(ed.view_mode, ViewMode::Objects);
        let obj_ov = ed.overlay_rgb().unwrap();
        assert_eq!(obj_ov.len(), ed.heightfield.cells());
        assert!(obj_ov.iter().all(|c| *c == [0, 0, 0]));
        ed.cycle_view_mode();
        assert_eq!(ed.view_mode, ViewMode::Terrain);
        let first_mask = ed.active_mask.clone();
        ed.cycle_active_mask();
        assert_ne!(ed.active_mask, first_mask);
        let first_mat = ed.active_material.clone();
        ed.cycle_active_material();
        assert_ne!(ed.active_material, first_mat);
        assert_eq!(ViewMode::parse("mask"), Some(ViewMode::Mask));
        assert_eq!(ViewMode::parse("texture"), Some(ViewMode::Texture));
        assert_eq!(ViewMode::parse("colour"), Some(ViewMode::Texture));
        assert_eq!(ViewMode::parse("river"), Some(ViewMode::River));
        assert_eq!(ViewMode::parse("road"), Some(ViewMode::Road));
        assert_eq!(ViewMode::parse("objects"), Some(ViewMode::Objects));
        assert_eq!(Tool::parse("river"), Some(Tool::River));
        assert_eq!(Tool::parse("road"), Some(Tool::Road));
        assert_eq!(Tool::parse("object"), Some(Tool::Object));
        assert_eq!(Tool::parse("erode"), Some(Tool::Erode));
        assert_eq!(Tool::parse("simulate"), Some(Tool::Erode));
        assert_eq!(Tool::ALL.len(), 12);
    }

    #[test]
    fn mask_generation_ops_and_painting_are_undoable() {
        let mut ed = editor_with(simple_graph(5));
        assert!(ed.masks.is_empty());
        // Generate every non-painted mask kind from the heightfield.
        for kind in [
            MaskGenerator::Slope {
                min_deg: 0.0,
                max_deg: 60.0,
            },
            MaskGenerator::Height {
                low: 0.2,
                high: 0.8,
            },
            MaskGenerator::Curvature { strength: 8.0 },
            MaskGenerator::Flow,
            MaskGenerator::Wetness { radius: 2 },
        ] {
            let name = ed.generate_mask(kind.clone(), None).unwrap();
            assert_eq!(ed.active_mask, name);
            let mask = ed.masks.iter().find(|m| m.name == name).unwrap();
            assert_eq!(mask.data.len(), 40 * 40);
            assert!(mask.data.iter().all(|v| (0.0..=1.0).contains(v)));
            let _ = kind.kind();
        }
        let noise_name = ed
            .generate_mask(
                MaskGenerator::Noise {
                    seed: 3,
                    frequency: 4.0,
                    octaves: 4,
                    lacunarity: 2.0,
                    gain: 0.5,
                    offset: 0.0,
                },
                Some("noise".to_string().as_str()),
            )
            .unwrap();
        assert_eq!(noise_name, "noise");
        // Painted generator reads a stored layer.
        ed.new_mask("paint", 0.0).unwrap();
        ed.generate_mask(
            MaskGenerator::Painted {
                name: "paint".to_string(),
            },
            Some("copy"),
        )
        .unwrap();
        assert!(ed.masks.iter().any(|m| m.name == "copy"));

        // Paint dab, undo and redo.
        ed.active_mask = "paint".to_string();
        ed.tool = Tool::PaintMask;
        ed.brush_radius = 0.25;
        ed.brush_strength = 1.0;
        let before = ed
            .masks
            .iter()
            .find(|m| m.name == "paint")
            .unwrap()
            .data
            .clone();
        let report = ed.paint_mask_click(0.5, 0.5).unwrap();
        assert!(report.changed_cells > 0);
        let painted = ed
            .masks
            .iter()
            .find(|m| m.name == "paint")
            .unwrap()
            .data
            .clone();
        assert_ne!(painted, before);
        assert!(ed.undo());
        assert_eq!(
            ed.masks.iter().find(|m| m.name == "paint").unwrap().data,
            before
        );
        assert!(ed.redo());
        assert_eq!(
            ed.masks.iter().find(|m| m.name == "paint").unwrap().data,
            painted
        );
        assert!(ed.undo());

        // Every mask operation.
        ed.masks.push(MaskLayer::filled("b", 40, 40, 0.5));
        ed.active_mask = "paint".to_string();
        for op in [
            MaskOp::Invert,
            MaskOp::Blur { radius: 2 },
            MaskOp::Erode { radius: 2 },
            MaskOp::Dilate { radius: 2 },
            MaskOp::Levels {
                in_low: 0.1,
                in_high: 0.9,
                gamma: 1.0,
                out_low: 0.0,
                out_high: 1.0,
            },
            MaskOp::Combine {
                mode: MaskCombine::Multiply,
                amount: 1.0,
            },
            MaskOp::Combine {
                mode: MaskCombine::Add,
                amount: 1.0,
            },
        ] {
            let b = if op.needs_b() { Some("b") } else { None };
            ed.run_mask_op("paint", op, b).unwrap();
            let m = ed.masks.iter().find(|m| m.name == "paint").unwrap();
            assert!(m.data.iter().all(|v| (0.0..=1.0).contains(v)));
        }
        assert!(ed.run_mask_op("missing", MaskOp::Invert, None).is_err());
        assert!(ed
            .run_mask_op(
                "paint",
                MaskOp::Combine {
                    mode: MaskCombine::Multiply,
                    amount: 1.0
                },
                None
            )
            .is_err());
        assert!(ed.invert_active_mask().is_ok());
    }

    #[test]
    fn splat_assignment_and_painting_are_undoable() {
        let mut hf = flat(40);
        hf.data.iter_mut().enumerate().for_each(|(i, v)| {
            *v = (i as f32 / 1600.0).clamp(0.0, 1.0);
        });
        let mut splat = SplatMap::new(vec!["grass".into(), "rock".into()], 40 * 40);
        let mut ed = Editor::from_project(
            Project {
                heightfield: hf,
                graph: Some(simple_graph(5)),
                masks: vec![MaskLayer::filled("half", 40, 40, 0.5)],
                splat: Some(splat.clone()),

                textures: Vec::new(),

                albedo: Default::default(),
                rivers: Vec::new(),
                roads: Vec::new(),
                objects: Vec::new(),
                materials: Vec::new(),
                pads: Vec::new(),
                extra_header: Default::default(),
            },
            None,
        );
        ed.active_mask = "half".to_string();
        ed.active_material = "rock".to_string();
        let before = ed.splat.clone();
        ed.assign_material_from_active_mask(0.8).unwrap();
        let assigned = ed.splat.clone().unwrap();
        assert_ne!(assigned, splat);
        let sum: f32 = assigned.weights.iter().map(|p| p[0]).sum();
        assert!((sum - 1.0).abs() < 1e-5);
        assert!(ed.undo());
        assert_eq!(ed.splat, before);
        assert!(ed.redo());
        assert_eq!(ed.splat.as_ref().unwrap(), &assigned);
        assert!(ed.undo());

        // Paint rock at the centre and undo.
        ed.tool = Tool::PaintSplat;
        ed.brush_radius = 0.3;
        ed.brush_strength = 1.0;
        let start = ed.splat.clone();
        let idx = 20 * 40 + 20;
        let r = ed.splat_paint_click(0.5, 0.5).unwrap();
        assert!(r.changed_cells > 0);
        let after = ed.splat.clone().unwrap();
        assert!(after.weights[1][idx] > start.as_ref().unwrap().weights[1][idx]);
        assert!(ed.undo());
        assert_eq!(ed.splat, start);
        assert!(ed.redo());
        assert_eq!(ed.splat.as_ref().unwrap(), &after);
        ed.splat = Some(splat.clone());
        splat
            .assign_from_mask("rock", Some(&vec![1.0; 1600]), 1.0, true)
            .unwrap();
        assert_eq!(splat.weights[0][0], 0.0);
        assert_eq!(splat.weights[1][0], 1.0);
    }

    #[test]
    fn masked_erosion_and_painted_mask_graph_re_evaluate() {
        use terrane_core::erosion::erode_hydraulic_masked;
        let mut g = NodeGraph::new();
        let mk_gen = |seed: u64| NodeKind::Generator {
            generator: fbm(seed),
        };
        g.nodes = vec![
            Node::new("gen", mk_gen(9), 0.0, 0.0),
            Node::new(
                "mask",
                NodeKind::MaskGenerator {
                    generator: MaskGenerator::Height {
                        low: 0.3,
                        high: 0.7,
                    },
                },
                0.0,
                60.0,
            ),
            Node::new(
                "ero",
                NodeKind::Erosion {
                    params: ErosionParams {
                        droplets: 120,
                        seed: 4,
                        ..ErosionParams::default()
                    },
                },
                0.0,
                120.0,
            ),
            Node::new("out", NodeKind::Output, 180.0, 120.0),
        ];
        for (from, fp, to, tp) in [
            ("gen", "height", "mask", "height"),
            ("gen", "height", "ero", "height"),
            ("mask", "mask", "ero", "mask"),
            ("ero", "height", "out", "height"),
        ] {
            g.connections.push(Connection::new(
                Endpoint::new(from, fp),
                Endpoint::new(to, tp),
            ));
        }
        g.validate().unwrap();
        let out = g.run(32, 32, flat(32).meta).unwrap().heightfield;
        let mut direct = fbm(9).generate(32, 32, flat(32).meta).unwrap();
        let mask = MaskGenerator::Height {
            low: 0.3,
            high: 0.7,
        }
        .generate("m", Some(&direct), 32, 32, &direct.meta, &[])
        .unwrap();
        erode_hydraulic_masked(
            &mut direct,
            &ErosionParams {
                droplets: 120,
                seed: 4,
                ..ErosionParams::default()
            },
            Some(&mask.data),
        )
        .unwrap();
        assert_eq!(out.data, direct.data);

        // Painted mask node uses stored layer and re-evaluates after a paint.
        let mut graph = NodeGraph::new();
        graph.nodes = vec![
            Node::new("gen", mk_gen(5), 0.0, 0.0),
            Node::new(
                "painted",
                NodeKind::MaskGenerator {
                    generator: MaskGenerator::Painted {
                        name: "valley".to_string(),
                    },
                },
                0.0,
                60.0,
            ),
            Node::new(
                "add",
                NodeKind::Operation {
                    op: Op::Add {
                        layer: Operand::Constant { value: 0.2 },
                        scale: 1.0,
                    },
                },
                0.0,
                120.0,
            ),
            Node::new("out", NodeKind::Output, 180.0, 120.0),
        ];
        for (from, fp, to, tp) in [
            ("gen", "height", "add", "height"),
            ("painted", "mask", "add", "mask"),
            ("add", "height", "out", "height"),
        ] {
            graph.connections.push(Connection::new(
                Endpoint::new(from, fp),
                Endpoint::new(to, tp),
            ));
        }
        graph.validate().unwrap();
        let mut ed = Editor::from_project(
            Project {
                heightfield: flat(32),
                graph: Some(graph),
                masks: vec![MaskLayer::filled("valley", 32, 32, 0.0)],
                splat: None,

                textures: Vec::new(),

                albedo: Default::default(),
                rivers: Vec::new(),
                roads: Vec::new(),
                objects: Vec::new(),
                materials: Vec::new(),
                pads: Vec::new(),
                extra_header: Default::default(),
            },
            None,
        );
        ed.evaluate().unwrap();
        ed.dirty = false;
        let before = ed.heightfield.data.clone();
        ed.active_mask = "valley".to_string();
        ed.tool = Tool::PaintMask;
        ed.brush_radius = 0.3;
        ed.brush_strength = 1.0;
        let report = ed.paint_mask_click(0.5, 0.5).unwrap();
        assert!(report.changed_cells > 0);
        assert_ne!(ed.heightfield.data, before);
        assert!(ed.undo());
        assert_eq!(ed.heightfield.data, before);
        assert!(ed.redo());
        assert_ne!(ed.heightfield.data, before);
    }

    #[test]
    fn save_reopen_keeps_masks_and_splat_and_v2_rewrites_as_v3() {
        let dir = tempfile::tempdir().unwrap();
        let mut ed = Editor::new_default();
        ed.paint_mask_click(0.4, 0.4);
        ed.splat_paint_click(0.6, 0.6);
        let path = dir.path().join("v3.terrane");
        ed.save(&path).unwrap();
        let (version, header) = format::read_header(&path).unwrap();
        assert_eq!(version, 7);
        assert!(header["masks"].is_array());
        assert!(header["splat"]["materials"].is_array());
        let opened = format::load_project(&path).unwrap();
        assert_eq!(opened.masks, ed.masks);
        assert_eq!(opened.splat, ed.splat);
        let mut reopened = Editor::new_default_for_test();
        reopened.open(&path).unwrap();
        assert_eq!(reopened.masks, ed.masks);
        assert_eq!(reopened.splat, ed.splat);
        assert!(!reopened.active_mask.is_empty());
        assert!(!reopened.active_material.is_empty());

        // v2 file with a graph opens, then rewrites as v3.
        let hf = flat(24);
        let header = serde_json::json!({
            "format": "terrane", "width": hf.width, "height": hf.height,
            "channels": ["height"], "meta": hf.meta,
            "graph": serde_json::to_value(simple_graph(5)).unwrap(),
        });
        let hb = serde_json::to_vec(&header).unwrap();
        let mut buf = Vec::new();
        buf.extend_from_slice(b"TERRANE\0");
        buf.extend_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(&(hb.len() as u32).to_le_bytes());
        buf.extend_from_slice(&hb);
        for v in &hf.data {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        let crc = crc32(&buf);
        buf.extend_from_slice(&crc.to_le_bytes());
        let v2 = dir.path().join("old.terrane");
        std::fs::write(&v2, &buf).unwrap();
        let mut up = Editor::new_default_for_test();
        up.open(&v2).unwrap();
        assert_eq!(up.heightfield.data, hf.data);
        assert_eq!(up.graph.nodes.len(), 2);
        let out = dir.path().join("v2-upgraded.terrane");
        up.save(&out).unwrap();
        let (version, _) = format::read_header(&out).unwrap();
        assert_eq!(version, 7);
        assert_eq!(format::load(&out).unwrap().data, hf.data);
    }

    fn png_texture(name: &str, rgba: [u8; 4]) -> Texture {
        Texture {
            name: name.to_string(),
            kind: TextureKind::Albedo,
            width: 2,
            height: 2,
            pixels: rgba.iter().copied().cycle().take(16).collect(),
        }
    }

    #[test]
    fn colour_layers_bake_render_maps_and_are_undoable() {
        let mut ed = Editor::new_default();
        assert!(ed.albedo.layers.is_empty());
        assert!(!ed.has_material());
        let name = ed.add_colour_layer();
        assert_eq!(name, "colour-1");
        assert_eq!(ed.active_colour_layer, "colour-1");
        assert_eq!(ed.albedo.layers.len(), 1);
        assert!(ed.has_material());
        let maps = ed.material_maps().unwrap();
        assert_eq!(maps.width, 512);
        assert_eq!(maps.height, 512);
        assert!(maps.has_albedo);
        assert_eq!(maps.albedo.len(), 512 * 512 * 3);
        assert!(ed.dirty);

        // Adding a second layer and cycling selection.
        let second = ed.add_colour_layer();
        assert_ne!(second, name);
        assert_eq!(ed.albedo.layers.len(), 2);
        ed.cycle_colour_layer();
        assert_eq!(ed.active_colour_layer, "colour-1");
        // Undo restores both layers and selection follows the stack.
        assert!(ed.undo());
        assert_eq!(ed.albedo.layers.len(), 1);
        assert_eq!(ed.active_colour_layer, "colour-1");
        assert!(ed.redo());
        assert_eq!(ed.albedo.layers.len(), 2);

        // Opacity, blend, toggle and roughness are individual undo steps.
        ed.select_colour_layer("colour-2").unwrap();
        ed.adjust_layer_opacity(-0.25).unwrap();
        let l = ed
            .albedo
            .layers
            .iter()
            .find(|l| l.name == "colour-2")
            .unwrap();
        assert!((l.opacity - 0.75).abs() < 1e-6);
        ed.cycle_layer_blend().unwrap();
        assert_eq!(
            ed.albedo
                .layers
                .iter()
                .find(|l| l.name == "colour-2")
                .unwrap()
                .blend,
            BlendMode::Multiply
        );
        ed.toggle_colour_layer().unwrap();
        assert!(
            !ed.albedo
                .layers
                .iter()
                .find(|l| l.name == "colour-2")
                .unwrap()
                .enabled
        );
        ed.adjust_roughness(0.15);
        assert!((ed.albedo.roughness.base - 0.70).abs() < 1e-6);
        assert!(ed.material_maps().unwrap().has_roughness);
        assert!(ed.undo());
        assert!((ed.albedo.roughness.base - 0.55).abs() < 1e-6);
        assert!(ed.undo());
        assert!(
            ed.albedo
                .layers
                .iter()
                .find(|l| l.name == "colour-2")
                .unwrap()
                .enabled
        );
        assert!(ed.undo());
        assert_eq!(
            ed.albedo
                .layers
                .iter()
                .find(|l| l.name == "colour-2")
                .unwrap()
                .blend,
            BlendMode::Normal
        );
        assert!(ed.undo());
        assert!(
            (ed.albedo
                .layers
                .iter()
                .find(|l| l.name == "colour-2")
                .unwrap()
                .opacity
                - 1.0)
                .abs()
                < 1e-6
        );

        // Texture view shows the baked albedo.
        ed.set_view_mode(ViewMode::Texture);
        let ov = ed.overlay_rgb().unwrap();
        assert_eq!(ov.len(), ed.heightfield.cells());
        let p = ov[0];
        assert!(p != [0, 0, 0] && p != [255, 255, 255], "{p:?}");

        // Removing a layer is undoable.
        ed.remove_colour_layer().unwrap();
        assert_eq!(ed.albedo.layers.len(), 1);
        assert!(ed.undo());
        assert_eq!(ed.albedo.layers.len(), 2);
        assert!(ed.select_colour_layer("missing").is_err());
        assert!(ed.remove_colour_layer().is_ok() || ed.albedo.layers.len() == 1);
    }

    #[test]
    fn texture_layers_use_stored_textures_and_are_undoable() {
        let hf = flat(24);
        let mut ed = Editor::from_project(
            Project {
                heightfield: hf,
                graph: Some(simple_graph(5)),
                masks: Vec::new(),
                splat: None,
                textures: vec![
                    png_texture("tile-a", [200, 120, 60, 255]),
                    png_texture("tile-b", [40, 80, 200, 255]),
                ],
                albedo: Default::default(),
                rivers: Vec::new(),
                roads: Vec::new(),
                objects: Vec::new(),
                materials: Vec::new(),
                pads: Vec::new(),
                extra_header: Default::default(),
            },
            None,
        );
        assert!(ed.has_material());
        let name = ed.add_texture_layer().unwrap();
        assert_eq!(name, "texture-1");
        assert_eq!(ed.active_colour_layer, "texture-1");
        match &ed.albedo.layers[0].kind {
            AlbedoKind::Texture {
                texture,
                tiling,
                triplanar,
                ..
            } => {
                assert_eq!(texture, "tile-a");
                assert_eq!(*tiling, 3.0);
                assert!(*triplanar);
            }
            other => panic!("unexpected kind {other:?}"),
        }
        ed.cycle_layer_texture().unwrap();
        match &ed.albedo.layers[0].kind {
            AlbedoKind::Texture { texture, .. } => assert_eq!(texture, "tile-b"),
            other => panic!("unexpected kind {other:?}"),
        }
        assert!(ed.undo());
        match &ed.albedo.layers[0].kind {
            AlbedoKind::Texture { texture, .. } => assert_eq!(texture, "tile-a"),
            other => panic!("unexpected kind {other:?}"),
        }
        assert!(ed.undo());
        assert!(ed.albedo.layers.is_empty());
        assert!(ed.cycle_layer_texture().is_err());

        // Projects without textures reject adding a texture layer cleanly.
        let mut plain = editor_with(simple_graph(5));
        assert!(plain.add_texture_layer().is_err());
        assert!(plain.albedo.layers.is_empty());

        // Saving and reopening keeps textures and albedo layers (v4).
        let dir = tempfile::tempdir().unwrap();
        ed.add_texture_layer().unwrap();
        let path = dir.path().join("textured.terrane");
        ed.save(&path).unwrap();
        let (version, header) = format::read_header(&path).unwrap();
        assert_eq!(version, 7);
        assert_eq!(header["textures"].as_array().unwrap().len(), 2);
        assert_eq!(header["albedo"]["layers"][0]["name"], "texture-1");
        let mut reopened = Editor::new_default_for_test();
        reopened.open(&path).unwrap();
        assert_eq!(reopened.textures, ed.textures);
        assert_eq!(reopened.albedo, ed.albedo);
        assert_eq!(reopened.active_colour_layer, "texture-1");
    }

    #[test]
    fn river_tool_carves_stores_mask_and_undoes_as_one_step() {
        let mut ed = editor_with(simple_graph(5));
        ed.masks.clear();
        ed.tool = Tool::River;
        ed.river_width = 30.0;
        ed.river_depth = 10.0;
        ed.river_meander = 5.0;
        assert!(ed.river_click(0.1, 0.5));
        assert!(ed.river_click(0.5, 0.52));
        assert!(ed.river_click(0.9, 0.5));
        assert!(!ed.river_click(0.9, 0.5));
        assert_eq!(ed.river_points.len(), 3);
        assert!(ed.undo_river_point());
        assert!(ed.river_click(0.9, 0.5));
        let before = ed.heightfield.data.clone();
        let report = ed.finish_river().unwrap();
        assert_eq!(report.name, "river");
        assert!(report.carved_cells > 10);
        assert!(report.max_cut_m > 1.0);
        assert_ne!(ed.heightfield.data, before);
        assert_eq!(ed.rivers.len(), 1);
        assert_eq!(ed.rivers[0].name, "river");
        assert!(ed.rivers[0].points.len() >= 2);
        assert!(ed.masks.iter().any(|m| m.name == "river"));
        assert_eq!(ed.active_mask, "river");
        assert!(ed.river_points.is_empty());
        assert!(ed.dirty);
        assert_eq!(ed.undo_depth(), 1);

        ed.view_mode = ViewMode::River;
        let ov = ed.overlay_rgb().unwrap();
        assert!(ov.iter().any(|c| c[2] > c[0]));

        assert!(ed.undo());
        assert_eq!(ed.heightfield.data, before);
        assert!(ed.rivers.is_empty());
        assert!(ed.masks.is_empty());
        assert!(ed.redo());
        assert_eq!(ed.rivers.len(), 1);
        assert!(ed.masks.iter().any(|m| m.name == "river"));
        assert_ne!(ed.heightfield.data, before);

        // A second river with the same name replaces the first.
        ed.cancel_river();
        ed.river_click(0.2, 0.2);
        ed.river_click(0.8, 0.2);
        ed.finish_river().unwrap();
        assert_eq!(ed.rivers.len(), 1);
        assert_eq!(ed.rivers[0].points[0], [0.2, 0.2]);

        // A single point cannot be finished and does not add an undo step.
        let depth = ed.undo_depth();
        ed.cancel_river();
        ed.river_click(0.5, 0.5);
        assert!(ed.finish_river().is_err());
        assert_eq!(ed.undo_depth(), depth);
        ed.cancel_river();
        assert!(ed.river_points.is_empty());
    }

    #[test]
    fn road_tool_carves_cut_fill_and_undoes() {
        let mut ed = editor_with(simple_graph(5));
        ed.masks.clear();
        ed.tool = Tool::Road;
        ed.road_width = 20.0;
        ed.road_shoulder = 4.0;
        ed.road_mode = terrane_core::CutFillMode::Fill;
        ed.road_smoothing = 20.0;
        assert!(ed.road_click(0.1, 0.5));
        assert!(ed.road_click(0.5, 0.5));
        assert!(ed.road_click(0.9, 0.5));
        let before = ed.heightfield.data.clone();
        let report = ed.finish_road().unwrap();
        assert_eq!(report.name, "road");
        assert!(report.changed_cells > 10);
        assert_eq!(report.cut_cells, 0);
        assert!(report.fill_cells > 0);
        assert_ne!(ed.heightfield.data, before);
        assert_eq!(ed.roads.len(), 1);
        assert_eq!(ed.roads[0].mode, terrane_core::CutFillMode::Fill);
        assert!(ed.masks.iter().any(|m| m.name == "road"));
        assert!(ed.road_points.is_empty());
        assert_eq!(ed.undo_depth(), 1);

        ed.view_mode = ViewMode::Road;
        let ov = ed.overlay_rgb().unwrap();
        assert!(ov.iter().any(|c| c[0] > c[2]));

        // Cycle mode and carve a cut-only replacement over the same name.
        ed.cycle_road_mode();
        assert_eq!(ed.road_mode, terrane_core::CutFillMode::Both);
        ed.cycle_road_mode();
        assert_eq!(ed.road_mode, terrane_core::CutFillMode::Cut);
        assert!(ed.undo());
        assert!(ed.roads.is_empty());
        assert_eq!(ed.heightfield.data, before);
        assert!(ed.redo());
        assert_eq!(ed.roads.len(), 1);
    }

    #[test]
    fn objects_add_move_place_remove_undo_and_overlay() {
        let mut ed = Editor::new_default_for_test();
        ed.masks.clear();
        let a = ed.add_primitive("box").unwrap();
        let b = ed.add_primitive("cylinder").unwrap();
        let c = ed.add_primitive("cone").unwrap();
        assert_eq!(
            (a.as_str(), b.as_str(), c.as_str()),
            ("box1", "cylinder1", "cone1")
        );
        assert_eq!(ed.objects.len(), 3);
        assert_eq!(ed.selected_object.as_deref(), Some("cone1"));
        assert!(ed.objects_panel_visible());

        let depth = ed.undo_depth();
        ed.move_object(
            "box1",
            Some([0.25, 0.75]),
            Some(45.0),
            Some(2.0),
            Some(3.0),
            Some(false),
        )
        .unwrap();
        let o = ed.objects.iter().find(|o| o.name == "box1").unwrap();
        assert_eq!(o.position, [0.25, 0.75]);
        assert_eq!(o.rotation_deg, 45.0);
        assert_eq!(o.scale, 2.0);
        assert_eq!(o.offset_m, 3.0);
        assert!(!o.snap_to_terrain);
        assert_eq!(ed.undo_depth(), depth + 1);
        assert!(ed.undo());
        let o = ed.objects.iter().find(|o| o.name == "box1").unwrap();
        assert_eq!(o.position, [0.5, 0.5]);
        assert!(ed.redo());
        assert_eq!(
            ed.objects
                .iter()
                .find(|o| o.name == "box1")
                .unwrap()
                .position,
            [0.25, 0.75]
        );

        // Invalid edits are rejected without adding undo steps.
        let depth = ed.undo_depth();
        assert!(ed
            .move_object("box1", Some([2.0, 0.5]), None, None, None, None)
            .is_err());
        assert!(ed
            .move_object("missing", None, None, None, None, None)
            .is_err());
        assert_eq!(ed.undo_depth(), depth);

        // Placement tool moves the selected object on a viewport click.
        ed.tool = Tool::Object;
        ed.select_object("cylinder1");
        ed.place_object_click(0.3, 0.4).unwrap();
        assert_eq!(
            ed.objects
                .iter()
                .find(|o| o.name == "cylinder1")
                .unwrap()
                .position,
            [0.3, 0.4]
        );

        ed.view_mode = ViewMode::Objects;
        let ov = ed.overlay_rgb().unwrap();
        assert_eq!(ov.len(), ed.heightfield.cells());
        assert!(ov.iter().any(|c| c[0] > 200 && c[1] > 100));

        assert!(ed.remove_object("cone1").is_ok());
        assert_eq!(ed.objects.len(), 2);
        assert!(ed.remove_object("cone1").is_err());
        assert!(ed.undo());
        assert_eq!(ed.objects.len(), 3);
        assert!(ed.redo());
        assert_eq!(ed.objects.len(), 2);
    }

    #[test]
    fn objects_duplicate_transform_fields_and_csg_undo_redo() {
        let mut ed = Editor::new_default_for_test();
        ed.masks.clear();
        let a = ed.add_primitive("box").unwrap();
        let b = ed.add_primitive("cylinder").unwrap();
        assert_eq!((a.as_str(), b.as_str()), ("box1", "cylinder1"));
        ed.move_object(
            "box1",
            Some([0.42, 0.5]),
            None,
            Some(2.0),
            None,
            Some(false),
        )
        .unwrap();
        ed.move_object("cylinder1", Some([0.58, 0.5]), None, None, None, None)
            .unwrap();

        // Editable per-object number fields.
        ed.set_object_field("box1", ObjectField::RotX, 30.0)
            .unwrap();
        ed.set_object_field("box1", ObjectField::RotZ, -15.0)
            .unwrap();
        ed.set_object_field("box1", ObjectField::ScaleX, 2.5)
            .unwrap();
        ed.set_object_field("box1", ObjectField::ScaleY, 1.5)
            .unwrap();
        ed.set_object_field("box1", ObjectField::Offset, 4.0)
            .unwrap();
        let o = ed.objects.iter().find(|o| o.name == "box1").unwrap();
        assert_eq!(o.rotation_x_deg, 30.0);
        assert_eq!(o.rotation_z_deg, -15.0);
        assert!((o.scale * o.scale_x - 2.5).abs() < 1e-5);
        assert!((o.scale * o.scale_y - 1.5).abs() < 1e-5);
        assert_eq!(o.offset_m, 4.0);
        let depth = ed.undo_depth();
        assert!(ed
            .set_object_field("box1", ObjectField::RotY, f32::NAN)
            .is_err());
        assert!(ed
            .set_object_field("missing", ObjectField::RotY, 5.0)
            .is_err());
        assert_eq!(ed.undo_depth(), depth);
        assert!(ed.undo());
        assert_eq!(
            ed.objects
                .iter()
                .find(|o| o.name == "box1")
                .unwrap()
                .offset_m,
            0.0
        );
        assert!(ed.redo());

        // Duplicate as one undo step with a unique name.
        let depth = ed.undo_depth();
        let copy = ed.duplicate_object("box1").unwrap();
        assert_eq!(copy, "box1_copy");
        assert_eq!(ed.objects.len(), 3);
        assert_eq!(ed.selected_object.as_deref(), Some("box1_copy"));
        assert_eq!(ed.undo_depth(), depth + 1);
        let copy2 = ed.duplicate_object("box1").unwrap();
        assert_eq!(copy2, "box1_copy_2");
        assert!(ed.undo());
        assert_eq!(ed.objects.len(), 3);
        assert!(ed.undo());
        assert_eq!(ed.objects.len(), 2);
        assert!(ed.redo());
        assert_eq!(ed.objects.len(), 3);

        // Rename as one undo step; validates name and updates selection/target.
        let depth = ed.undo_depth();
        ed.selected_object = Some(copy.clone());
        ed.csg_target = Some(copy.clone());
        assert_eq!(ed.rename_object(&copy, "  tower  ").unwrap(), "tower");
        assert!(ed.objects.iter().any(|o| o.name == "tower"));
        assert_eq!(ed.selected_object.as_deref(), Some("tower"));
        assert_eq!(ed.csg_target.as_deref(), Some("tower"));
        assert_eq!(ed.undo_depth(), depth + 1);
        assert!(ed.rename_object("tower", "box1").is_err());
        assert!(ed.rename_object("tower", "   ").is_err());
        assert!(ed.rename_object("tower", "bad:name").is_err());
        assert!(ed.rename_object("missing", "other").is_err());
        assert_eq!(ed.undo_depth(), depth + 1);
        assert_eq!(ed.rename_object("tower", "tower").unwrap(), "tower");
        assert_eq!(ed.undo_depth(), depth + 1);
        assert!(ed.undo());
        assert_eq!(ed.objects.len(), 3);
        assert!(ed.objects.iter().any(|o| o.name == "box1_copy"));
        assert!(ed.redo());
        assert!(ed.objects.iter().any(|o| o.name == "tower"));

        // Mesh vs mesh CSG: result is a new Obj object, inputs stay.
        let depth = ed.undo_depth();
        let (name, tris) = ed
            .csg_mesh_objects("box1", "cylinder1", terrane_core::CsgOp::Union, None)
            .unwrap();
        assert_eq!(name, "box1_union_cylinder1");
        assert!(tris > 0);
        assert_eq!(ed.objects.len(), 4);
        let result = ed.objects.iter().find(|o| o.name == name).unwrap();
        assert_eq!(result.kind.as_str(), "obj");
        assert_eq!(ed.selected_object.as_deref(), Some(name.as_str()));
        assert_eq!(ed.undo_depth(), depth + 1);
        assert!(ed
            .csg_mesh_objects("box1", "box1", terrane_core::CsgOp::Union, None)
            .is_err());
        assert!(ed.undo());
        assert_eq!(ed.objects.len(), 3);
        assert!(ed.redo());
        assert_eq!(ed.objects.len(), 4);

        // Terrain CSG subtract edits heights as one undo step.
        let before = ed.heightfield.data.clone();
        let report = ed
            .csg_terrain("box1", terrane_core::CsgOp::Subtract)
            .unwrap();
        assert!(report.changed_cells > 0);
        assert_ne!(ed.heightfield.data, before);
        assert_eq!(ed.undo_depth(), depth + 2);
        assert!(ed.undo());
        assert_eq!(ed.heightfield.data, before);
        assert!(ed.redo());
        assert_ne!(ed.heightfield.data, before);
        let second = ed
            .csg_terrain("box1", terrane_core::CsgOp::Subtract)
            .unwrap();
        assert_eq!(second.changed_cells, 0);
    }

    #[test]
    fn obj_import_and_v5_save_reopen_keep_carves_and_objects() {
        let dir = tempfile::tempdir().unwrap();
        let obj_path = dir.path().join("shrine.obj");
        std::fs::write(
            &obj_path,
            "v 0 0 0\nv 2 0 0\nv 0 2 0\nv 0 0 2\nf 1 2 3\nf 1 2 4\nf 2 3 4\nf 1 3 4\n",
        )
        .unwrap();
        let mut ed = Editor::new_default_for_test();
        ed.masks.clear();
        let name = ed.import_obj(&obj_path).unwrap();
        assert_eq!(name, "shrine");
        assert_eq!(ed.objects.len(), 1);
        assert_eq!(ed.objects[0].kind.as_str(), "obj");
        assert!(ed.import_obj(&dir.path().join("missing.obj")).is_err());
        assert!(ed.add_primitive("sphere").is_err());

        ed.tool = Tool::River;
        ed.river_width = 24.0;
        ed.river_depth = 8.0;
        ed.river_click(0.1, 0.3);
        ed.river_click(0.9, 0.3);
        ed.finish_river().unwrap();
        ed.tool = Tool::Road;
        ed.road_width = 12.0;
        ed.road_click(0.1, 0.7);
        ed.road_click(0.9, 0.7);
        ed.finish_road().unwrap();
        ed.add_primitive("cone").unwrap();

        let path = dir.path().join("v5.terrane");
        ed.save(&path).unwrap();
        let (version, header) = format::read_header(&path).unwrap();
        assert_eq!(version, 7);
        assert_eq!(header["rivers"][0]["name"], "river");
        assert_eq!(header["roads"][0]["name"], "road");
        assert_eq!(header["objects"].as_array().unwrap().len(), 2);

        let mut reopened = Editor::new_default_for_test();
        reopened.open(&path).unwrap();
        assert_eq!(reopened.rivers, ed.rivers);
        assert_eq!(reopened.roads, ed.roads);
        assert_eq!(reopened.objects, ed.objects);
        assert!(reopened.masks.iter().any(|m| m.name == "river"));
        assert!(reopened.masks.iter().any(|m| m.name == "road"));
        let loaded = format::load_project(&path).unwrap();
        assert_eq!(loaded.rivers, ed.rivers);
        assert_eq!(loaded.roads, ed.roads);
        assert_eq!(loaded.objects, ed.objects);

        // Views work from a reopened project, with and without stored masks.
        reopened.masks.clear();
        reopened.view_mode = ViewMode::River;
        let ov = reopened.overlay_rgb().unwrap();
        assert!(ov.iter().any(|c| c[2] > c[0]));
        reopened.view_mode = ViewMode::Road;
        let ov = reopened.overlay_rgb().unwrap();
        assert!(ov.iter().any(|c| c[0] > c[2]));
    }

    #[test]
    fn prompt_propose_is_side_effect_free_and_accept_is_one_undo_step() {
        let mut ed = editor_with(simple_graph(3));
        let before_hf: Vec<u32> = ed.heightfield.data.iter().map(|v| v.to_bits()).collect();
        let before_graph = ed.graph.clone();
        let before_rivers = ed.rivers.clone();
        let before_roads = ed.roads.clone();
        let before_objects = ed.objects.clone();
        let before_masks = ed.masks.clone();
        let before_splat = ed.splat.clone();
        let before_albedo = ed.albedo.clone();
        assert_eq!(ed.undo_depth(), 0);
        assert_eq!(ed.redo_depth(), 0);
        assert!(ed.prompt_model_endpoint.is_none());
        assert!(ed.prompt_model.is_none());
        assert!(!ed.prompt_panel_visible());

        ed.show_prompt_panel = true;
        assert!(ed.prompt_panel_visible());
        ed.set_prompt_text("snowy mountain ridge with a river valley");
        ed.propose_prompt().unwrap();
        let plan = ed.prompt_plan.clone().expect("proposal stored");
        assert_eq!(plan.source, "offline");
        assert!(plan.disclosure.contains("Offline keyword rules"));
        assert!(plan.disclosure.contains("no network"));
        assert_eq!(plan.preset, "mountain-river");
        assert_eq!(plan.seed, 7);
        assert!(ed.status.contains("Offline keyword rules"));
        // Proposing changes nothing in the document.
        let after_propose: Vec<u32> = ed.heightfield.data.iter().map(|v| v.to_bits()).collect();
        assert_eq!(after_propose, before_hf);
        assert_eq!(ed.graph, before_graph);
        assert_eq!(ed.rivers, before_rivers);
        assert_eq!(ed.roads, before_roads);
        assert_eq!(ed.objects, before_objects);
        assert_eq!(ed.masks, before_masks);
        assert_eq!(ed.splat, before_splat);
        assert_eq!(ed.albedo, before_albedo);
        assert_eq!(ed.undo_depth(), 0);
        assert_eq!(ed.redo_depth(), 0);
        assert!(!ed.dirty);

        // Accept applies the plan as one undo step.
        ed.accept_prompt().unwrap();
        assert!(ed.prompt_plan.is_none());
        assert_eq!(ed.graph, plan.graph);
        assert_eq!(ed.rivers.len(), 1);
        assert_eq!(ed.rivers[0].name, "river");
        assert!(ed.masks.iter().any(|m| m.name == "river"));
        assert_eq!(
            ed.splat.as_ref().unwrap().materials,
            vec!["grass", "rock", "snow"]
        );
        assert_eq!(ed.albedo.layers.len(), 3);
        assert_eq!(ed.undo_depth(), 1);
        assert!(ed.dirty);
        assert!(ed.status.contains("Offline keyword rules"));
        let accepted_hf: Vec<u32> = ed.heightfield.data.iter().map(|v| v.to_bits()).collect();
        assert_ne!(accepted_hf, before_hf);
        let accepted_graph = ed.graph.clone();
        let accepted_rivers = ed.rivers.clone();
        let accepted_splat = ed.splat.clone();

        // Undo restores the previous document, redo reapplies it.
        assert!(ed.undo());
        let undone: Vec<u32> = ed.heightfield.data.iter().map(|v| v.to_bits()).collect();
        assert_eq!(undone, before_hf);
        assert_eq!(ed.graph, before_graph);
        assert_eq!(ed.rivers, before_rivers);
        assert_eq!(ed.roads, before_roads);
        assert_eq!(ed.objects, before_objects);
        assert_eq!(ed.masks, before_masks);
        assert_eq!(ed.splat, before_splat);
        assert_eq!(ed.albedo, before_albedo);
        assert!(ed.redo());
        let redone: Vec<u32> = ed.heightfield.data.iter().map(|v| v.to_bits()).collect();
        assert_eq!(redone, accepted_hf);
        assert_eq!(ed.graph, accepted_graph);
        assert_eq!(ed.rivers, accepted_rivers);
        assert_eq!(ed.splat, accepted_splat);
    }

    #[test]
    fn prompt_reject_leaves_document_untouched() {
        let mut ed = editor_with(simple_graph(4));
        ed.show_prompt_panel = true;
        ed.set_prompt_text("rolling hills with a road over the pass");
        ed.propose_prompt().unwrap();
        let hf: Vec<u32> = ed.heightfield.data.iter().map(|v| v.to_bits()).collect();
        let graph = ed.graph.clone();
        let roads = ed.roads.clone();
        assert!(ed.prompt_plan.is_some());
        ed.reject_prompt();
        assert!(ed.prompt_plan.is_none());
        assert_eq!(ed.status, "Prompt proposal rejected");
        let after: Vec<u32> = ed.heightfield.data.iter().map(|v| v.to_bits()).collect();
        assert_eq!(after, hf);
        assert_eq!(ed.graph, graph);
        assert_eq!(ed.roads, roads);
        assert_eq!(ed.undo_depth(), 0);
        assert!(!ed.dirty);
    }

    #[test]
    fn prompt_proposals_are_deterministic_and_edit_changes_seed() {
        let mut ed = editor_with(simple_graph(1));
        ed.show_prompt_panel = true;
        ed.set_prompt_text("desert dunes");
        ed.set_prompt_seed(12);
        ed.propose_prompt().unwrap();
        let first = ed.prompt_plan.clone().unwrap();
        assert_eq!(first.source, "offline");
        ed.propose_prompt().unwrap();
        let again = ed.prompt_plan.clone().unwrap();
        assert_eq!(first, again);

        ed.edit_prompt().unwrap();
        let edited = ed.prompt_plan.clone().unwrap();
        assert_eq!(edited.seed, 13);
        assert_eq!(edited.source, "offline");
        assert_ne!(edited.graph, first.graph);
        assert_ne!(edited.meta, first.meta);
        assert_eq!(ed.undo_depth(), 0);
        assert!(!ed.dirty);

        // Empty text fails clearly and leaves no stale proposal.
        ed.set_prompt_text("   ");
        let err = ed.propose_prompt().unwrap_err();
        assert!(err.contains("enter a description"), "{err}");
        assert!(ed.prompt_plan.is_none());

        // Accepting without a proposal is a clear error.
        let err = ed.accept_prompt().unwrap_err();
        assert!(err.contains("no prompt proposal"), "{err}");
    }

    #[test]
    fn prompt_refuses_remote_model_endpoints() {
        let mut ed = editor_with(simple_graph(1));
        ed.show_prompt_panel = true;
        ed.set_prompt_text("desert dunes");
        ed.prompt_model_endpoint = Some("http://example.com/v1/chat/completions".to_string());
        let err = ed.propose_prompt().unwrap_err();
        assert!(err.contains("not local"), "{err}");
        assert!(ed.prompt_plan.is_none());
        assert_eq!(ed.undo_depth(), 0);
        assert!(!ed.dirty);
    }

    #[test]
    fn palette_covers_process_plugin_and_tile_nodes() {
        assert!(matches!(
            palette_kind("process", 7),
            NodeKind::Process { .. }
        ));
        match palette_kind("process", 7) {
            NodeKind::Process { params } => {
                assert_eq!(params.name(), "fluvial");
                assert!(params.validate().is_ok());
            }
            _ => unreachable!(),
        }
        match palette_kind("plugin", 7) {
            NodeKind::Plugin { plugin, params } => {
                assert!(plugin.ends_with("terrain_terrace.wasm"));
                assert_eq!(params.seed, 7);
                assert!(params.validate().is_ok());
            }
            _ => panic!("plugin palette kind"),
        }
        match palette_kind("tile", 7) {
            NodeKind::Tile {
                generator,
                cols,
                rows,
            } => {
                assert_eq!(generator.kind(), "fbm");
                assert_eq!((cols, rows), (2, 2));
            }
            _ => panic!("tile palette kind"),
        }
        let mut ed = Editor::new_default();
        let id = ed.add_node(palette_kind("tile", 7));
        assert!(ed.graph.node(&id).is_some());
        assert_eq!(ed.selected_node.as_deref(), Some(id.as_str()));
        assert_eq!(ed.graph.node(&id).unwrap().kind.type_name(), "tile");
    }

    #[test]
    fn undo_memory_budget_limits_steps_on_large_grids() {
        let mut hf = flat(16);
        hf.width = 512;
        hf.height = 512;
        assert_eq!(undo_limit(&hf, &[], None), 32);
        hf.width = 1024;
        hf.height = 1024;
        assert_eq!(undo_limit(&hf, &[], None), 12);
        hf.width = 2048;
        hf.height = 2048;
        assert_eq!(undo_limit(&hf, &[], None), 3);
        hf.width = 4096;
        hf.height = 4096;
        assert_eq!(undo_limit(&hf, &[], None), 1);
        // Masks count toward the snapshot size and can only lower the limit.
        hf.width = 1024;
        hf.height = 1024;
        let masks = vec![MaskLayer::filled("m", 1024, 1024, 0.5)];
        let with_mask = undo_limit(&hf, &masks, None);
        assert!(with_mask < 12, "with mask limit {with_mask}");
    }

    #[test]
    fn editor_export_obj_is_deterministic_and_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let ed = Editor::new_default_for_test();
        let a = dir.path().join("a.obj");
        let b = dir.path().join("b.obj");
        ed.export_obj_file(&a, 16).unwrap();
        ed.export_obj_file(&b, 16).unwrap();
        let text = std::fs::read_to_string(&a).unwrap();
        assert_eq!(text, std::fs::read_to_string(&b).unwrap());
        assert!(text.lines().any(|l| l.starts_with("v ")), "{text:?}");
        assert!(text.lines().any(|l| l.starts_with("f ")));
        let vertices = text.lines().filter(|l| l.starts_with("v ")).count();
        // max_vertices is the per-axis stride limit: 16 gives stride 5 on a
        // 64x64 grid, so at most 17 x 17 exported terrain vertices.
        assert!(vertices > 0 && vertices <= 17 * 17, "vertices {vertices}");
    }

    #[test]
    fn editor_render_png_writes_a_png_and_is_deterministic() {
        let dir = tempfile::tempdir().unwrap();
        let ed = Editor::new_default_for_test();
        let a = dir.path().join("a.png");
        let b = dir.path().join("b.png");
        ed.render_png(&a, 96, 72).unwrap();
        ed.render_png(&b, 96, 72).unwrap();
        let bytes = std::fs::read(&a).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(bytes, std::fs::read(&b).unwrap());
    }

    fn test_cube_stl(size: f32) -> Vec<u8> {
        let v = [
            [0.0f32, 0.0, 0.0],
            [size, 0.0, 0.0],
            [size, size, 0.0],
            [0.0, size, 0.0],
            [0.0, 0.0, size],
            [size, 0.0, size],
            [size, size, size],
            [0.0, size, size],
        ];
        let tris: [[usize; 3]; 12] = [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ];
        let mut bytes = vec![0u8; 80];
        bytes[..12].copy_from_slice(b"terrane cube");
        bytes.extend_from_slice(&12u32.to_le_bytes());
        for t in tris {
            bytes.extend_from_slice(&[0u8; 12]);
            for idx in t {
                for c in v[idx] {
                    bytes.extend_from_slice(&c.to_le_bytes());
                }
            }
            bytes.extend_from_slice(&[0u8; 2]);
        }
        bytes
    }

    #[test]
    fn editor_imports_stl_and_builds_protect_mask() {
        let dir = tempfile::tempdir().unwrap();
        let mut ed = Editor::new_default_for_test();
        let err = ed.generate_protect_mask(Some("guard")).unwrap_err();
        assert!(err.contains("river or road"), "{err}");
        ed.roads
            .push(RoadSpec::new("trail", vec![[0.1, 0.5], [0.9, 0.5]], 40.0));
        let name = ed.generate_protect_mask(Some("guard")).unwrap();
        assert_eq!(name, "guard");
        let mask = ed.masks.iter().find(|m| m.name == "guard").unwrap();
        assert_eq!(mask.data[32 * 64 + 32], 1.0);
        assert_eq!(mask.data[0], 0.0);

        let path = dir.path().join("cube.stl");
        std::fs::write(&path, test_cube_stl(200.0)).unwrap();
        let added = ed.import_stl(&path).unwrap();
        assert_eq!(added, "cube");
        assert_eq!(ed.objects.len(), 1);
        assert!(matches!(ed.objects[0].kind, MeshObjectKind::Stl { .. }));
        let footprint = object_footprint_mask(&ed.heightfield, &ed.objects).unwrap();
        assert!(footprint.iter().any(|&v| v > 0.0));
        let err = ed.import_stl(&dir.path().join("missing.stl")).unwrap_err();
        assert!(!err.is_empty());
        let corrupt = dir.path().join("empty.stl");
        std::fs::write(&corrupt, b"solid x\nendsolid x\n").unwrap();
        let err = ed.import_stl(&corrupt).unwrap_err();
        assert!(err.contains("no facets"), "{err}");
        assert_eq!(ed.objects.len(), 1);
    }

    impl Editor {
        fn new_default_for_test() -> Editor {
            Editor::from_project(
                Project {
                    heightfield: flat(64),
                    graph: None,
                    masks: Vec::new(),
                    splat: None,
                    albedo: Default::default(),
                    rivers: Vec::new(),
                    roads: Vec::new(),
                    objects: Vec::new(),
                    materials: Vec::new(),
                    pads: Vec::new(),
                    textures: Vec::new(),
                    extra_header: Default::default(),
                },
                None,
            )
        }
    }
    #[test]
    fn material_layer_panel_actions_are_undoable_and_saved() {
        let dir = tempfile::tempdir().unwrap();
        let mut ed = Editor::new_default();
        assert_eq!(ed.materials.len(), 5);
        let before_mats = ed.materials.clone();
        let before_splat = ed.splat.clone();
        let a = ed.add_material_layer().unwrap();
        let b = ed.add_material_layer().unwrap();
        assert_eq!(ed.materials.len(), 7);
        assert_ne!(a, b);
        assert!(ed.materials.iter().any(|m| m.name == a));
        assert!(ed.select_material(&b));
        assert_eq!(ed.active_material, b);
        ed.auto_weight_materials().unwrap();
        let auto_splat = ed.splat.clone().unwrap();
        assert_eq!(auto_splat.materials.len(), 7);
        // Auto weights normalize every cell and give the new layers weight.
        for i in 0..ed.heightfield.cells() {
            let sum: f32 = auto_splat.weights.iter().map(|p| p[i]).sum();
            assert!((sum - 1.0).abs() < 1e-4, "cell {i} sum {sum}");
        }
        let before_paint = ed.splat.clone().unwrap();
        ed.tool = Tool::PaintSplat;
        let report = ed.splat_paint_click(0.5, 0.5).expect("paint dab");
        assert!(report.changed_cells > 0);
        assert_ne!(ed.splat.as_ref().unwrap(), &before_paint);
        // Mute, move, delete.
        assert!(ed.toggle_material_muted(&a).unwrap());
        assert!(ed.materials.iter().find(|m| m.name == a).unwrap().muted);
        let idx_before = ed.materials.iter().position(|m| m.name == a).unwrap();
        ed.move_material_layer(&a, -1).unwrap();
        assert_eq!(
            ed.materials.iter().position(|m| m.name == a).unwrap(),
            idx_before - 1
        );
        assert_eq!(ed.splat.as_ref().unwrap().materials[idx_before - 1], a);
        ed.remove_material_layer(&b).unwrap();
        assert_eq!(ed.materials.len(), 6);
        assert!(!ed.materials.iter().any(|m| m.name == b));
        // Undo/redo walks all of it back and forward.
        assert!(ed.undo());
        assert_eq!(ed.materials.len(), 7);
        assert!(ed.redo());
        assert_eq!(ed.materials.len(), 6);
        assert!(ed.undo_depth() >= 6);
        // Material maps export: weight PNGs, packed splat, albedo, roughness, normal.
        let out = dir.path().join("maps");
        let paths = ed.export_material_maps_to(&out, "test").unwrap();
        let names: Vec<String> = paths
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert!(names.iter().any(|n| n == "test-packed-0.png"), "{names:?}");
        assert!(names.iter().any(|n| n == "test-packed-1.png"), "{names:?}");
        assert!(names.iter().any(|n| n == "test-albedo.png"), "{names:?}");
        assert!(names.iter().any(|n| n == "test-roughness.png"), "{names:?}");
        assert!(names.iter().any(|n| n == "test-normal.png"), "{names:?}");
        assert!(names.iter().any(|n| n == "test-grass.png"), "{names:?}");
        // Save and reopen: materials and pads round trip through the project.
        ed.add_pad_at(0.4, 0.6, 80.0, 20.0).unwrap();
        let path = dir.path().join("mats.terrane");
        ed.save(&path).unwrap();
        let reopened = Editor::from_project(
            terrane_core::format::load_project(&path).unwrap(),
            Some(path.clone()),
        );
        assert_eq!(reopened.materials, ed.materials);
        assert_eq!(reopened.pads, ed.pads);
        assert_eq!(reopened.splat, ed.splat);
        let _ = (before_mats, before_splat);
    }

    #[test]
    fn pad_flattens_protects_and_carving_skips_it() {
        let mut ed = Editor::new_default();
        let cells = ed.heightfield.cells();
        let flat = ed.add_pad_at(0.5, 0.5, 160.0, 60.0).unwrap();
        assert_eq!(ed.pads.len(), 1);
        assert_eq!(ed.pads[0].name, flat);
        // Centre of the pad is flat across a horizontal span.
        let w = ed.heightfield.width;
        let cy = ed.heightfield.height / 2;
        let h_mid = ed.heightfield.get(w / 2, cy);
        let h_a = ed.heightfield.get(w / 2 - 3, cy);
        let h_b = ed.heightfield.get(w / 2 + 3, cy);
        assert!((h_mid - h_a).abs() < 1e-6);
        assert!((h_mid - h_b).abs() < 1e-6);
        // A protect mask built from the pad is non-zero at the centre.
        let mask_name = ed.generate_protect_mask(None).unwrap();
        let mask = ed.masks.iter().find(|m| m.name == mask_name).unwrap();
        assert_eq!(mask.data.len(), cells);
        assert!(mask.data[cy * w + w / 2] > 0.9);
        // Paint the Protect mask at another point and check it is picked up.
        ed.brush_radius = 0.08;
        ed.brush_strength = 1.0;
        ed.paint_protect_at(0.2, 0.2).unwrap();
        let protect = project_protect_mask(
            &ed.heightfield,
            &ed.rivers,
            &ed.roads,
            &ed.pads,
            &ed.masks,
            0.0,
            0.0,
        )
        .unwrap();
        let px = (0.2 * (w - 1) as f32).round() as usize;
        let py = (0.2 * (ed.heightfield.height - 1) as f32).round() as usize;
        assert!(protect[py * w + px] > 0.5);
        // Carve a river straight through the pad centre; protected cells stay.
        let before_centre = ed.heightfield.get(w / 2, cy);
        ed.river_points = vec![[0.1, 0.5], [0.9, 0.5]];
        ed.river_width = 80.0;
        ed.river_depth = 25.0;
        ed.river_meander = 0.0;
        let report = ed.finish_river().unwrap();
        assert!(report.carved_cells > 0);
        let after_centre = ed.heightfield.get(w / 2, cy);
        assert!(
            (after_centre - before_centre).abs() < 1e-6,
            "protected pad centre changed: {before_centre} -> {after_centre}"
        );
        // Undo restores the carve and the pad.
        assert!(ed.undo());
        assert_eq!(ed.heightfield.get(w / 2, cy), before_centre);
        assert!(ed.undo()); // protect mask paint/generate
        assert!(ed.undo());
        assert!(ed.pads.is_empty());
    }

    #[test]
    fn map_view_state_parses_and_exports_png_and_png16() {
        let dir = tempfile::tempdir().unwrap();
        for (name, view) in [
            ("erosion", MapView::Erosion),
            ("deposition", MapView::Deposition),
            ("sediment", MapView::Sediment),
            ("flow", MapView::Flow),
            ("wetness", MapView::Wetness),
            ("normal", MapView::Normal),
            ("height", MapView::Height),
            ("shaded", MapView::Shaded),
        ] {
            assert_eq!(MapView::parse(name), Some(view));
            assert!(!view.label().is_empty());
        }
        assert_eq!(MapView::parse("bogus"), None);
        assert_eq!(MapView::Flow.next(), MapView::Sediment);
        assert!(MapView::Flow.needs_erosion());
        assert!(!MapView::Height.needs_erosion());
        let mut ed = Editor::new_default();
        // Clear the demo erosion maps to exercise the missing-map path.
        ed.heightfield.maps = terrane_core::Maps::default();
        assert!(ed.heightfield.maps.erosion.is_empty());
        ed.set_map_view(MapView::Sediment);
        assert!(ed.show_map_panel);
        assert_eq!(ed.map_view, MapView::Sediment);
        assert!(ed.map_view_image().is_err());
        assert!(ed
            .export_map_png(&dir.path().join("missing.png"), false)
            .is_err());
        // Fill erosion maps and check image + 8-bit/16-bit PNG export.
        let cells = ed.heightfield.cells();
        let mut maps = terrane_core::Maps::zeros(cells);
        for (i, v) in maps.flow.iter_mut().enumerate() {
            *v = (i as f32 * 0.001).sin().abs();
        }
        for (i, v) in maps.deposition.iter_mut().enumerate() {
            *v = (i as f32 * 0.002).cos().abs() * 0.01;
        }
        for (i, v) in maps.erosion.iter_mut().enumerate() {
            *v = (i as f32 * 0.003).sin().abs() * 0.02;
        }
        maps.sediment =
            terrane_core::sediment_map(&maps.erosion, &maps.deposition, &maps.flow, cells);
        ed.heightfield.maps = maps;
        let (ch, img) = ed.map_view_image().unwrap();
        assert_eq!(ch, 1);
        assert_eq!(img.len(), cells);
        let p8 = dir.path().join("sediment.png");
        let p16 = dir.path().join("sediment16.png");
        ed.export_map_png(&p8, false).unwrap();
        ed.export_map_png(&p16, true).unwrap();
        let b8 = std::fs::read(&p8).unwrap();
        let b16 = std::fs::read(&p16).unwrap();
        assert_eq!(&b8[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(b8[24], 8);
        assert_eq!(b16[24], 16, "16-bit PNG bit depth");
        // Normal/height maps export without erosion maps too.
        ed.set_map_view(MapView::Normal);
        let n = dir.path().join("normal.png");
        ed.export_map_png(&n, false).unwrap();
        assert!(std::fs::metadata(&n).unwrap().len() > 100);
        let h16 = dir.path().join("height16.png");
        ed.set_map_view(MapView::Height);
        ed.export_map_png(&h16, true).unwrap();
        assert_eq!(std::fs::read(&h16).unwrap()[24], 16);

        // EXR16 export for the height and erosion maps: real file, magic bytes
        // and nonzero size; a missing erosion map is refused with a message.
        let hexr = dir.path().join("height.exr");
        let msg = ed.export_map_exr(&hexr).unwrap();
        assert!(msg.contains("EXR16"), "{msg}");
        let bytes = std::fs::read(&hexr).unwrap();
        assert_eq!(&bytes[..4], &[0x76, 0x2f, 0x31, 0x01], "EXR magic");
        assert!(bytes.len() > 64, "EXR too small: {}", bytes.len());
        ed.set_map_view(MapView::Erosion);
        let eexr = dir.path().join("erosion.exr");
        ed.export_map_exr(&eexr).unwrap();
        let ebytes = std::fs::read(&eexr).unwrap();
        assert_eq!(&ebytes[..4], &[0x76, 0x2f, 0x31, 0x01], "erosion EXR magic");
        let empty = Editor::new_default();
        let mut no_maps = empty;
        no_maps.heightfield.maps = terrane_core::Maps::default();
        no_maps.set_map_view(MapView::Erosion);
        assert!(no_maps
            .export_map_exr(&dir.path().join("missing.exr"))
            .is_err());
    }

    #[test]
    fn river_path_import_and_gltf_export_import_from_editor() {
        let dir = tempfile::tempdir().unwrap();
        let mut ed = Editor::new_default();
        let csv = dir.path().join("valley.csv");
        std::fs::write(&csv, "# x,y\n0.1,0.2\n0.4,0.5\n0.9,0.8\n").unwrap();
        let n = ed.import_river_path_file(&csv).unwrap();
        assert_eq!(n, 3);
        assert_eq!(ed.river_points.len(), 3);
        assert_eq!(ed.tool, Tool::River);
        assert_eq!(ed.river_name, "valley");
        let before = ed.heightfield.clone();
        let report = ed.finish_river().unwrap();
        assert!(report.carved_cells > 0);
        assert_ne!(ed.heightfield.data, before.data);
        assert!(ed.undo());
        // glTF scene export (.glb) includes terrain, material and splat maps.
        ed.heightfield.maps = terrane_core::Maps::zeros(ed.heightfield.cells());
        let glb = dir.path().join("scene.glb");
        let msg = ed.export_gltf_file(&glb, true).unwrap();
        assert!(msg.contains("Exported GLB"), "{msg}");
        let bytes = std::fs::read(&glb).unwrap();
        assert_eq!(&bytes[..4], b"glTF");
        // .gltf variant is written too.
        let gltf = dir.path().join("scene.gltf");
        let msg = ed.export_gltf_file(&gltf, false).unwrap();
        assert!(msg.contains("Exported GLTF"), "{msg}");
        assert!(std::fs::metadata(&gltf).unwrap().len() > 100);
        // A small external-buffer glTF imports as a placed glTF object.
        let mut bin = Vec::new();
        for v in [0.0f32, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 3.0, 0.0] {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        for i in [0u16, 1, 2] {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        std::fs::write(dir.path().join("tri.bin"), &bin).unwrap();
        let tri_gltf = dir.path().join("tri.gltf");
        std::fs::write(
            &tri_gltf,
            r#"{
              "asset": {"version": "2.0"},
              "scene": 0,
              "scenes": [{"nodes": [0]}],
              "nodes": [{"mesh": 0, "translation": [1.0, 2.0, 3.0]}],
              "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "mode": 4}]}],
              "buffers": [{"uri": "tri.bin", "byteLength": 42}],
              "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 36},
                {"buffer": 0, "byteOffset": 36, "byteLength": 6}
              ],
              "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR"}
              ]
            }"#,
        )
        .unwrap();
        let name = ed.import_gltf(&tri_gltf).unwrap();
        let obj = ed.objects.iter().find(|o| o.name == name).unwrap();
        match &obj.kind {
            MeshObjectKind::Gltf {
                vertices,
                triangles,
            } => {
                assert_eq!(triangles.len(), 1);
                assert_eq!(vertices[0], [1.0, 2.0, 3.0]);
                assert_eq!(vertices[2], [1.0, 5.0, 3.0]);
            }
            _ => panic!("expected gltf object"),
        }
    }
    #[test]
    fn import_heightfield_roundtrips_png16_and_exr_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut ed = Editor::new_default_for_test();
        // A 64x64 non-flat terrain so the round-trip checks real values.
        ed.heightfield =
            terrane_core::heightfield::Heightfield::new(64, 64, 0.5, ed.heightfield.meta.clone())
                .unwrap();
        for (i, v) in ed.heightfield.data.iter_mut().enumerate() {
            *v = (i as f32 / 4096.0).clamp(0.0, 1.0);
        }
        let png = dir.path().join("height16.png");
        let exr = dir.path().join("height16.exr");
        terrane_core::maps::save_map_png16(
            &ed.heightfield,
            terrane_core::maps::MapKind::Height,
            &png,
        )
        .unwrap();
        terrane_core::interchange::write_raster(
            &exr,
            &ed.heightfield,
            terrane_core::interchange::RasterFormat::Exr16,
            terrane_core::maps::MapKind::Height,
            None,
        )
        .unwrap();
        let want = ed.heightfield.data.clone();
        for (path, tol) in [(png, 1.0 / 65535.0), (exr, 1e-3)] {
            let (w, h) = ed.import_heightfield_file(&path).unwrap();
            assert_eq!((w, h), (64, 64));
            assert_eq!(ed.heightfield.data.len(), want.len());
            let diff = ed
                .heightfield
                .data
                .iter()
                .zip(want.iter())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(diff <= tol, "{}: max diff {diff} > {tol}", path.display());
            assert!(ed.heightfield.maps.erosion.is_empty());
            assert!(ed.status.contains("Imported heightfield 64x64"));
        }
        let bad = dir.path().join("junk.png");
        std::fs::write(&bad, b"not a png").unwrap();
        assert!(ed.import_heightfield_file(&bad).is_err());
    }
}
