//! Headless editor state: project, node graph edits, brush tools, camera and
//! undo/redo. The windowed app and the offscreen snapshot/benchmark modes all
//! drive this same state, and unit tests exercise it without a display.

use std::path::{Path, PathBuf};
use std::time::Instant;
use terrane_core::brush::{apply_brush, BrushReport, BrushStroke, BrushTool};
use terrane_core::color::{
    bake_color, AlbedoConfig, AlbedoKind, AlbedoLayer, BakedColor, BlendMode, Texture, TextureKind,
};
use terrane_core::format::{self, Project};
use terrane_core::generator::{
    BillowParams, DomainWarpParams, FbmParams, Generator, GradientParams, IslandParams, Op,
    Operand, RidgedParams, TerracesParams,
};
use terrane_core::graph::{Connection, Endpoint, Node, NodeGraph, NodeKind, PortType};
use terrane_core::mask::{
    apply_mask_op_sized, paint_mask, MaskCombine, MaskGenerator, MaskLayer, MaskOp,
    MaskPaintReport, SplatMap,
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
    /// Paint the active mask layer.
    PaintMask,
    /// Paint the active material weight.
    PaintSplat,
}

impl Tool {
    /// All tools in toolbar order.
    pub const ALL: [Tool; 7] = [
        Tool::Orbit,
        Tool::Raise,
        Tool::Lower,
        Tool::Smooth,
        Tool::Flatten,
        Tool::PaintMask,
        Tool::PaintSplat,
    ];

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Tool::Orbit => "Orbit",
            Tool::Raise => "Raise",
            Tool::Lower => "Lower",
            Tool::Smooth => "Smooth",
            Tool::Flatten => "Flatten",
            Tool::PaintMask => "Mask",
            Tool::PaintSplat => "Splat",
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
            Tool::PaintMask => "6",
            Tool::PaintSplat => "7",
        }
    }

    /// Brush tool used by this tool, or `None` for orbit, mask and splat.
    pub fn brush_tool(self) -> Option<BrushTool> {
        match self {
            Tool::Orbit | Tool::PaintMask | Tool::PaintSplat => None,
            Tool::Raise => Some(BrushTool::Raise),
            Tool::Lower => Some(BrushTool::Lower),
            Tool::Smooth => Some(BrushTool::Smooth),
            Tool::Flatten => Some(BrushTool::Flatten),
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
            "mask" | "paint_mask" => Some(Tool::PaintMask),
            "splat" | "paint_splat" => Some(Tool::PaintSplat),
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
}

impl ViewMode {
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Terrain => "Terrain",
            ViewMode::Mask => "Mask",
            ViewMode::Splat => "Splat",
            ViewMode::Texture => "Texture",
        }
    }

    /// Parse a view mode name.
    pub fn parse(name: &str) -> Option<ViewMode> {
        match name.to_ascii_lowercase().as_str() {
            "terrain" => Some(ViewMode::Terrain),
            "mask" | "masks" => Some(ViewMode::Mask),
            "splat" | "splats" => Some(ViewMode::Splat),
            "texture" | "textures" | "colour" | "color" | "albedo" => Some(ViewMode::Texture),
            _ => None,
        }
    }

    /// Next mode in the cycle.
    pub fn next(self) -> ViewMode {
        match self {
            ViewMode::Terrain => ViewMode::Mask,
            ViewMode::Mask => ViewMode::Splat,
            ViewMode::Splat => ViewMode::Texture,
            ViewMode::Texture => ViewMode::Terrain,
        }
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

    /// Save the project (heightfield, graph, masks, splat, textures and albedo)
    /// as `.terrane` v4.
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let project = Project {
            heightfield: self.heightfield.clone(),
            graph: Some(self.graph.clone()),
            masks: self.masks.clone(),
            splat: self.splat.clone(),
            textures: self.textures.clone(),
            albedo: self.albedo.clone(),
        };
        format::save_project(path, &project).map_err(|e| e.to_string())?;
        self.file_path = Some(path.to_path_buf());
        self.dirty = false;
        self.status = format!("Saved {}", path.display());
        Ok(())
    }

    /// Evaluate the node graph and replace the active heightfield.
    pub fn evaluate(&mut self) -> Result<(), String> {
        let started = Instant::now();
        let out = self
            .graph
            .run_with_masks(
                self.heightfield.width,
                self.heightfield.height,
                self.heightfield.meta.clone(),
                &self.masks,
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
        }
    }

    fn restore(&mut self, snap: Snapshot) {
        self.graph = snap.graph;
        self.heightfield = snap.heightfield;
        self.masks = snap.masks;
        self.splat = snap.splat;
        self.textures = snap.textures;
        self.albedo = snap.albedo;
        self.sync_selection();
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
        if self.undo_stack.len() > MAX_UNDO {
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
            {
                let masks_changed = before.masks != self.masks;
                self.undo_stack.push(before);
                if self.undo_stack.len() > MAX_UNDO {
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
            NodeKind::Scalar { .. } => "scl",
            NodeKind::Mask { .. } => "msk",
            NodeKind::Operation { .. } => "op",
            NodeKind::Erosion { .. } => "ero",
            NodeKind::Thermal { .. } => "thm",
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
            .generate(&chosen, Some(&self.heightfield), w, h, &meta, &self.masks)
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
        }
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
        MaskGenerator::Painted { .. } => MaskGenerator::Noise {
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
        assert_eq!(version, 4);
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
        assert_eq!(splat.materials, vec!["grass", "rock", "sand", "snow"]);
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
        assert_eq!(Tool::ALL.len(), 7);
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
        assert_eq!(version, 4);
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
        assert_eq!(version, 4);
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
        assert_eq!(version, 4);
        assert_eq!(header["textures"].as_array().unwrap().len(), 2);
        assert_eq!(header["albedo"]["layers"][0]["name"], "texture-1");
        let mut reopened = Editor::new_default_for_test();
        reopened.open(&path).unwrap();
        assert_eq!(reopened.textures, ed.textures);
        assert_eq!(reopened.albedo, ed.albedo);
        assert_eq!(reopened.active_colour_layer, "texture-1");
    }

    impl Editor {
        fn new_default_for_test() -> Editor {
            Editor::from_project(
                Project {
                    heightfield: flat(16),
                    graph: None,
                    masks: Vec::new(),
                    splat: None,
                    albedo: Default::default(),
                    textures: Vec::new(),
                },
                None,
            )
        }
    }
}
