//! Headless editor state: project, node graph edits, brush tools, camera and
//! undo/redo. The windowed app and the offscreen snapshot/benchmark modes all
//! drive this same state, and unit tests exercise it without a display.

use std::path::{Path, PathBuf};
use std::time::Instant;
use terrane_core::brush::{apply_brush, BrushReport, BrushStroke, BrushTool};
use terrane_core::format::{self, Project};
use terrane_core::generator::{
    BillowParams, DomainWarpParams, FbmParams, Generator, GradientParams, IslandParams, Op,
    Operand, RidgedParams, TerracesParams,
};
use terrane_core::graph::{Connection, Endpoint, Node, NodeGraph, NodeKind, PortType};
use terrane_core::{ErosionParams, Heightfield, Meta, ThermalParams};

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
}

impl Tool {
    /// All tools in toolbar order.
    pub const ALL: [Tool; 5] = [
        Tool::Orbit,
        Tool::Raise,
        Tool::Lower,
        Tool::Smooth,
        Tool::Flatten,
    ];

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Tool::Orbit => "Orbit",
            Tool::Raise => "Raise",
            Tool::Lower => "Lower",
            Tool::Smooth => "Smooth",
            Tool::Flatten => "Flatten",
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
        }
    }

    /// Brush tool used by this tool, or `None` for orbit.
    pub fn brush_tool(self) -> Option<BrushTool> {
        match self {
            Tool::Orbit => None,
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
            _ => None,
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
    /// Incremented whenever the heightfield data changes, so the renderer knows
    /// to re-upload textures.
    pub heightfield_rev: u64,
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
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            pending: None,
            next_id: 100,
        };
        let _ = editor.evaluate();
        editor.dirty = false;
        editor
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
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            pending: None,
            next_id: 100,
        };
        if editor.graph.output_node().is_none() {
            editor.graph = starter_graph(editor.heightfield.meta.seed);
        }
        editor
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

    /// Save the project (heightfield plus embedded graph) as `.terrane` v2.
    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let project = Project {
            heightfield: self.heightfield.clone(),
            graph: Some(self.graph.clone()),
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
            .run(
                self.heightfield.width,
                self.heightfield.height,
                self.heightfield.meta.clone(),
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
        }
    }

    fn restore(&mut self, snap: Snapshot) {
        self.graph = snap.graph;
        self.heightfield = snap.heightfield;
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
            if before.graph != self.graph || before.heightfield != self.heightfield {
                self.undo_stack.push(before);
                if self.undo_stack.len() > MAX_UNDO {
                    self.undo_stack.remove(0);
                }
                self.redo_stack.clear();
                self.dirty = true;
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
/// hydraulic erosion and thermal erosion.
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
        _ => NodeKind::Output,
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
        assert_eq!(g.nodes.len(), 8);
        assert_eq!(g.connections.len(), 7);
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
        assert_eq!(version, 2);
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

    impl Editor {
        fn new_default_for_test() -> Editor {
            Editor::from_project(
                Project {
                    heightfield: flat(16),
                    graph: None,
                },
                None,
            )
        }
    }
}
