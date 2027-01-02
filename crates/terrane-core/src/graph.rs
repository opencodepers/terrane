//! Node graph: typed nodes, connections and deterministic evaluation.
//!
//! A graph is plain JSON (`format: "terrane-graph"`, `version: 1`). Nodes are
//! generators, scalar/mask constants, operations, hydraulic erosion, thermal
//! erosion and one output. Evaluation runs through the same `terrane-core`
//! functions as the CLI pipelines, so a graph and an equivalent pipeline give
//! bit-identical heightfields.

use crate::carve::{RiverSpec, RoadSpec};
use crate::erosion::{
    erode_hydraulic_masked, erode_thermal_masked, strata_hardness, ErosionParams, ThermalParams,
};
use crate::erosion_extra::ProcessParams;
use crate::generator::{apply_op, Generator, Op, OpInputs, Pipeline};
use crate::heightfield::{Heightfield, Meta};
use crate::mask::{
    apply_mask_op_sized, blend_generated_with_mask, MaskGenerator, MaskLayer, MaskOp,
};
use crate::plugin::{apply_plugin, apply_plugin_bytes, PluginParams};
use crate::tile::combine_heightfield_tiles;
use crate::{Result, TerraneError};

type PluginBytes<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

/// Type carried by a node port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortType {
    /// A full heightfield grid (with optional erosion maps).
    Heightfield,
    /// A single scalar number.
    Scalar,
    /// A normalized mask-style number in `0..=1`.
    Mask,
    /// A full mask grid in `0..=1`.
    MaskField,
}

impl PortType {
    /// Name used in JSON and error messages.
    pub fn name(self) -> &'static str {
        match self {
            PortType::Heightfield => "heightfield",
            PortType::Scalar => "scalar",
            PortType::Mask => "mask",
            PortType::MaskField => "mask_field",
        }
    }
}

/// One typed input or output port.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    /// Port name, unique within its node and direction.
    pub name: String,
    /// Value type carried by the port.
    pub ty: PortType,
}

impl Port {
    fn new(name: &str, ty: PortType) -> Self {
        Port {
            name: name.to_string(),
            ty,
        }
    }
}

fn default_tile_cols() -> u32 {
    2
}
fn default_tile_rows() -> u32 {
    2
}

/// Kind of a graph node and its parameters.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NodeKind {
    /// Procedural generator; outputs a heightfield.
    Generator {
        /// Generator and its parameters (including its seed).
        generator: Generator,
    },
    /// Tiled world generator: evaluates a generator in a cols x rows tile grid
    /// using the global-coordinate tile evaluator and stitches the tiles back
    /// into one heightfield, so it matches a full-world run bit for bit.
    Tile {
        /// Base generator (including its seed).
        generator: Generator,
        /// Number of tile columns (1..=16).
        #[serde(default = "default_tile_cols")]
        cols: u32,
        /// Number of tile rows (1..=16).
        #[serde(default = "default_tile_rows")]
        rows: u32,
    },
    /// Constant scalar value; outputs a scalar.
    Scalar {
        /// The scalar value.
        value: f32,
    },
    /// Constant mask value in `0..=1`; outputs a mask.
    Mask {
        /// The mask value.
        value: f32,
    },
    /// Heightfield operation; inputs depend on the op variant.
    Operation {
        /// Operation and its default parameters. Connected ports override the
        /// matching fields.
        op: Op,
    },
    /// Hydraulic erosion; outputs the eroded heightfield with its four maps.
    Erosion {
        /// Erosion parameters.
        #[serde(default)]
        params: ErosionParams,
    },
    /// Thermal erosion; outputs the relaxed heightfield.
    Thermal {
        /// Thermal parameters.
        #[serde(default)]
        params: ThermalParams,
        /// Optional procedural strata layers for rock hardness (1..=512).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        strata: Option<u32>,
    },
    /// Extended process operator: fluvial, coastal, wind, glacial, snow or debris.
    Process {
        /// Operator and its parameters (including the seed).
        params: ProcessParams,
    },
    /// Sandboxed WebAssembly plugin operator; outputs the modified heightfield.
    Plugin {
        /// Path to the plugin `.wasm` or `.wat` file.
        plugin: String,
        /// Parameters passed to the plugin.
        #[serde(default)]
        params: PluginParams,
    },
    /// Mask generator; outputs a mask grid.
    MaskGenerator {
        /// Mask generator and its parameters.
        generator: MaskGenerator,
    },
    /// Mask operation; inputs depend on the op variant.
    MaskOperation {
        /// Mask operation and its parameters.
        op: MaskOp,
    },
    /// Final output of the graph. Exactly one output node is required.
    Output,
}

impl NodeKind {
    /// Short type name used in JSON and the editor.
    pub fn type_name(&self) -> &'static str {
        match self {
            NodeKind::Generator { .. } => "generator",
            NodeKind::Tile { .. } => "tile",
            NodeKind::Scalar { .. } => "scalar",
            NodeKind::Mask { .. } => "mask",
            NodeKind::Operation { .. } => "operation",
            NodeKind::Erosion { .. } => "erosion",
            NodeKind::Thermal { .. } => "thermal",
            NodeKind::Process { .. } => "process",
            NodeKind::Plugin { .. } => "plugin",
            NodeKind::MaskGenerator { .. } => "mask_generator",
            NodeKind::MaskOperation { .. } => "mask_operation",
            NodeKind::Output => "output",
        }
    }

    /// Input ports in display order.
    pub fn inputs(&self) -> Vec<Port> {
        match self {
            NodeKind::Generator { .. } => vec![Port::new("mask", PortType::MaskField)],
            NodeKind::Tile { .. } => Vec::new(),
            NodeKind::Scalar { .. } | NodeKind::Mask { .. } => Vec::new(),
            NodeKind::MaskGenerator { generator } => {
                if generator.needs_height() {
                    vec![Port::new("height", PortType::Heightfield)]
                } else {
                    Vec::new()
                }
            }
            NodeKind::MaskOperation { op } => {
                let mut ports = vec![Port::new("a", PortType::MaskField)];
                if op.needs_b() {
                    ports.push(Port::new("b", PortType::MaskField));
                }
                ports
            }
            NodeKind::Operation { op } => {
                let mut ports = vec![Port::new("height", PortType::Heightfield)];
                ports.push(Port::new("mask", PortType::MaskField));
                match op {
                    Op::Add { .. } | Op::Multiply { .. } => {
                        ports.push(Port::new("layer", PortType::Heightfield));
                        ports.push(Port::new("scale", PortType::Scalar));
                    }
                    Op::Blend { .. } => {
                        ports.push(Port::new("layer", PortType::Heightfield));
                        ports.push(Port::new("amount", PortType::Mask));
                    }
                    Op::Min { .. } | Op::Max { .. } => {
                        ports.push(Port::new("layer", PortType::Heightfield));
                    }
                    Op::Clamp { .. } => {
                        ports.push(Port::new("min", PortType::Mask));
                        ports.push(Port::new("max", PortType::Mask));
                    }
                    Op::Curve { .. } | Op::Levels { .. } | Op::Invert | Op::AutoLevel { .. } => {}
                }
                ports
            }
            NodeKind::Erosion { .. }
            | NodeKind::Thermal { .. }
            | NodeKind::Process { .. }
            | NodeKind::Plugin { .. } => vec![
                Port::new("height", PortType::Heightfield),
                Port::new("mask", PortType::MaskField),
            ],
            NodeKind::Output => vec![Port::new("height", PortType::Heightfield)],
        }
    }

    /// Output ports in display order.
    pub fn outputs(&self) -> Vec<Port> {
        match self {
            NodeKind::Generator { .. }
            | NodeKind::Tile { .. }
            | NodeKind::Operation { .. }
            | NodeKind::Erosion { .. }
            | NodeKind::Thermal { .. }
            | NodeKind::Process { .. }
            | NodeKind::Plugin { .. } => vec![Port::new("height", PortType::Heightfield)],
            NodeKind::Scalar { .. } => vec![Port::new("value", PortType::Scalar)],
            NodeKind::Mask { .. } => vec![Port::new("value", PortType::Mask)],
            NodeKind::MaskGenerator { .. } | NodeKind::MaskOperation { .. } => {
                vec![Port::new("mask", PortType::MaskField)]
            }
            NodeKind::Output => Vec::new(),
        }
    }

    /// Validate parameters that do not depend on connections.
    pub fn validate(&self) -> Result<()> {
        match self {
            NodeKind::Generator { generator } => generator.validate(),
            NodeKind::Tile {
                generator,
                cols,
                rows,
            } => {
                generator.validate()?;
                if *cols == 0 || *cols > 16 || *rows == 0 || *rows > 16 {
                    return Err(TerraneError::Invalid(format!(
                        "graph: tile cols and rows must be between 1 and 16, got {cols}x{rows}"
                    )));
                }
                Ok(())
            }
            NodeKind::Scalar { value } => {
                if !value.is_finite() {
                    return Err(TerraneError::Invalid(
                        "graph: scalar node value must be finite".to_string(),
                    ));
                }
                Ok(())
            }
            NodeKind::Mask { value } => {
                if !value.is_finite() || !(0.0..=1.0).contains(value) {
                    return Err(TerraneError::Invalid(format!(
                        "graph: mask node value must be between 0 and 1, got {value}"
                    )));
                }
                Ok(())
            }
            NodeKind::Operation { op } => op.validate(),
            NodeKind::Erosion { params } => params.validate(),
            NodeKind::Thermal { params, strata } => {
                params.validate()?;
                if let Some(n) = strata {
                    if *n == 0 || *n > 512 {
                        return Err(TerraneError::Invalid(format!(
                            "graph: thermal strata must be between 1 and 512, got {n}"
                        )));
                    }
                }
                Ok(())
            }
            NodeKind::Process { params } => params.validate(),
            NodeKind::Plugin { plugin, params } => {
                if plugin.trim().is_empty() {
                    return Err(TerraneError::Invalid(
                        "graph: plugin node needs a non-empty plugin path".to_string(),
                    ));
                }
                params.validate()
            }
            NodeKind::MaskGenerator { generator } => generator.validate(),
            NodeKind::MaskOperation { op } => op.validate(),
            NodeKind::Output => Ok(()),
        }
    }
}

/// One node in the graph.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Node {
    /// Unique node id (for example `gen1`).
    pub id: String,
    /// Node kind and parameters.
    pub kind: NodeKind,
    /// Editor x position in graph canvas units.
    #[serde(default)]
    pub x: f32,
    /// Editor y position in graph canvas units.
    #[serde(default)]
    pub y: f32,
}

impl Node {
    /// Create a node at a canvas position.
    pub fn new(id: impl Into<String>, kind: NodeKind, x: f32, y: f32) -> Self {
        Node {
            id: id.into(),
            kind,
            x,
            y,
        }
    }
}

/// One end of a connection: a node id and a port name.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Endpoint {
    /// Node id.
    pub node: String,
    /// Port name on that node.
    pub port: String,
}

impl Endpoint {
    /// Create an endpoint.
    pub fn new(node: impl Into<String>, port: impl Into<String>) -> Self {
        Endpoint {
            node: node.into(),
            port: port.into(),
        }
    }
}

/// A directed connection from an output port to an input port.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Connection {
    /// Source node and output port.
    pub from: Endpoint,
    /// Target node and input port.
    pub to: Endpoint,
}

impl Connection {
    /// Create a connection.
    pub fn new(from: Endpoint, to: Endpoint) -> Self {
        Connection { from, to }
    }
}

fn default_graph_format() -> String {
    "terrane-graph".to_string()
}

fn default_graph_version() -> u32 {
    1
}

/// A node graph with typed ports and deterministic evaluation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NodeGraph {
    /// Always `terrane-graph`.
    #[serde(default = "default_graph_format")]
    pub format: String,
    /// Schema version, currently `1`.
    #[serde(default = "default_graph_version")]
    pub version: u32,
    /// Nodes in the graph.
    #[serde(default)]
    pub nodes: Vec<Node>,
    /// Connections between node ports.
    #[serde(default)]
    pub connections: Vec<Connection>,
}

impl Default for NodeGraph {
    fn default() -> Self {
        NodeGraph {
            format: default_graph_format(),
            version: default_graph_version(),
            nodes: Vec::new(),
            connections: Vec::new(),
        }
    }
}

/// Result of evaluating a graph.
#[derive(Clone, Debug)]
pub struct GraphOutput {
    /// Final heightfield from the output node.
    pub heightfield: Heightfield,
    /// Number of nodes that contributed to the output.
    pub evaluated_nodes: usize,
    /// Node ids in evaluation order.
    pub order: Vec<String>,
}

enum EvalValue {
    Height(Heightfield),
    Scalar(f32),
    Mask(f32),
    MaskField(MaskLayer),
}

impl NodeGraph {
    /// Create an empty graph with the current format and version.
    pub fn new() -> Self {
        NodeGraph::default()
    }

    /// Find a node by id.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Find a mutable node by id.
    pub fn node_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    /// Index of the single output node, if there is exactly one.
    pub fn output_node(&self) -> Option<&Node> {
        let mut outputs = self
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, NodeKind::Output));
        let first = outputs.next()?;
        if outputs.next().is_some() {
            None
        } else {
            Some(first)
        }
    }

    /// Validate structure, parameters, connections, acyclicity and the single
    /// output node.
    pub fn validate(&self) -> Result<()> {
        if self.format != "terrane-graph" {
            return Err(TerraneError::Invalid(format!(
                "graph: format must be 'terrane-graph', got '{}'",
                self.format
            )));
        }
        if self.version != 1 {
            return Err(TerraneError::Invalid(format!(
                "graph: unsupported graph version {} (this build reads version 1)",
                self.version
            )));
        }
        let mut index: HashMap<&str, usize> = HashMap::new();
        for (i, node) in self.nodes.iter().enumerate() {
            if node.id.is_empty() {
                return Err(TerraneError::Invalid(
                    "graph: node id must not be empty".to_string(),
                ));
            }
            if index.insert(node.id.as_str(), i).is_some() {
                return Err(TerraneError::Invalid(format!(
                    "graph: duplicate node id '{}'",
                    node.id
                )));
            }
            if !node.x.is_finite() || !node.y.is_finite() {
                return Err(TerraneError::Invalid(format!(
                    "graph: node '{}' position must be finite",
                    node.id
                )));
            }
            node.kind.validate().map_err(|e| match e {
                TerraneError::Invalid(m) => {
                    TerraneError::Invalid(format!("graph: node '{}': {m}", node.id))
                }
                other => other,
            })?;
        }
        let outputs = self
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, NodeKind::Output))
            .count();
        if outputs != 1 {
            return Err(TerraneError::Invalid(format!(
                "graph: exactly one output node is required, found {outputs}"
            )));
        }
        let mut used_inputs: HashMap<(&str, &str), usize> = HashMap::new();
        for (ci, conn) in self.connections.iter().enumerate() {
            let from_idx = *index.get(conn.from.node.as_str()).ok_or_else(|| {
                TerraneError::Invalid(format!(
                    "graph: connection {ci} starts at unknown node '{}'",
                    conn.from.node
                ))
            })?;
            let to_idx = *index.get(conn.to.node.as_str()).ok_or_else(|| {
                TerraneError::Invalid(format!(
                    "graph: connection {ci} ends at unknown node '{}'",
                    conn.to.node
                ))
            })?;
            let from_node = &self.nodes[from_idx];
            let to_node = &self.nodes[to_idx];
            let out_port = from_node
                .kind
                .outputs()
                .into_iter()
                .find(|p| p.name == conn.from.port)
                .ok_or_else(|| {
                    TerraneError::Invalid(format!(
                        "graph: node '{}' has no output port '{}'",
                        from_node.id, conn.from.port
                    ))
                })?;
            let in_port = to_node
                .kind
                .inputs()
                .into_iter()
                .find(|p| p.name == conn.to.port)
                .ok_or_else(|| {
                    TerraneError::Invalid(format!(
                        "graph: node '{}' has no input port '{}'",
                        to_node.id, conn.to.port
                    ))
                })?;
            if out_port.ty != in_port.ty {
                return Err(TerraneError::Invalid(format!(
                    "graph: type mismatch on connection {ci}: '{}'.{} is {} but '{}'.{} expects {}",
                    from_node.id,
                    conn.from.port,
                    out_port.ty.name(),
                    to_node.id,
                    conn.to.port,
                    in_port.ty.name()
                )));
            }
            if from_idx == to_idx {
                return Err(TerraneError::Invalid(format!(
                    "graph: node '{}' cannot connect to itself",
                    from_node.id
                )));
            }
            if used_inputs
                .insert((conn.to.node.as_str(), conn.to.port.as_str()), ci)
                .is_some()
            {
                return Err(TerraneError::Invalid(format!(
                    "graph: input '{}.{}' has more than one connection",
                    to_node.id, conn.to.port
                )));
            }
        }
        // Cycle check over all nodes (Kahn's algorithm).
        let mut indegree = vec![0usize; self.nodes.len()];
        let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        for conn in &self.connections {
            let from = index[conn.from.node.as_str()];
            let to = index[conn.to.node.as_str()];
            adjacency[from].push(to);
            indegree[to] += 1;
        }
        let mut queue: VecDeque<usize> = (0..self.nodes.len())
            .filter(|&i| indegree[i] == 0)
            .collect();
        let mut visited = 0usize;
        while let Some(i) = queue.pop_front() {
            visited += 1;
            for &next in &adjacency[i] {
                indegree[next] -= 1;
                if indegree[next] == 0 {
                    queue.push_back(next);
                }
            }
        }
        if visited != self.nodes.len() {
            return Err(TerraneError::Invalid(
                "graph: connections form a cycle".to_string(),
            ));
        }
        Ok(())
    }

    /// Evaluate the graph into a heightfield with the given grid size and
    /// metadata. Deterministic for any thread count.
    pub fn run(&self, width: usize, height: usize, meta: Meta) -> Result<GraphOutput> {
        self.run_with_masks(width, height, meta, &[])
    }

    /// Evaluate the graph with editable project masks available to painted
    /// mask generators. Deterministic for any thread count.
    pub fn run_with_masks(
        &self,
        width: usize,
        height: usize,
        meta: Meta,
        masks: &[MaskLayer],
    ) -> Result<GraphOutput> {
        self.run_with_context(width, height, meta, masks, &[], &[])
    }

    /// Evaluate the graph with project masks, rivers and roads available to
    /// painted and protect mask generators. Deterministic for any thread count.
    pub fn run_with_context(
        &self,
        width: usize,
        height: usize,
        meta: Meta,
        masks: &[MaskLayer],
        rivers: &[RiverSpec],
        roads: &[RoadSpec],
    ) -> Result<GraphOutput> {
        self.run_with_context_inner(width, height, meta, masks, rivers, roads, None)
    }

    /// Evaluate the graph with plugin bytes supplied by the caller instead of
    /// plugin files on disk. `plugin_bytes` receives the node's `plugin` label
    /// and returns the `.wasm` or `.wat` bytes, or `None` when that plugin is
    /// not loaded. This is the browser path; desktop evaluation keeps using
    /// [`Self::run_with_context`] on files. Real plugins still run through the
    /// same sandboxed `wasmi` ABI, fuel and memory checks.
    #[allow(clippy::too_many_arguments)]
    pub fn run_with_context_and_plugins(
        &self,
        width: usize,
        height: usize,
        meta: Meta,
        masks: &[MaskLayer],
        rivers: &[RiverSpec],
        roads: &[RoadSpec],
        plugin_bytes: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<GraphOutput> {
        self.run_with_context_inner(
            width,
            height,
            meta,
            masks,
            rivers,
            roads,
            Some(plugin_bytes),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_with_context_inner(
        &self,
        width: usize,
        height: usize,
        meta: Meta,
        masks: &[MaskLayer],
        rivers: &[RiverSpec],
        roads: &[RoadSpec],
        plugin_bytes: Option<PluginBytes<'_>>,
    ) -> Result<GraphOutput> {
        self.validate()?;
        Heightfield::validate_size(width, height)?;
        meta.validate()?;
        let index: HashMap<&str, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let output_idx = self
            .nodes
            .iter()
            .position(|n| matches!(n.kind, NodeKind::Output))
            .ok_or_else(|| TerraneError::Invalid("graph: no output node".to_string()))?;
        // Incoming source per (target node, input port).
        let mut incoming: Vec<HashMap<&str, usize>> = vec![HashMap::new(); self.nodes.len()];
        for conn in &self.connections {
            let from = index[conn.from.node.as_str()];
            let to = index[conn.to.node.as_str()];
            incoming[to].insert(conn.to.port.as_str(), from);
        }
        // Nodes that contribute to the output.
        let mut needed = vec![false; self.nodes.len()];
        let mut stack = vec![output_idx];
        while let Some(i) = stack.pop() {
            if needed[i] {
                continue;
            }
            needed[i] = true;
            for &src in incoming[i].values() {
                stack.push(src);
            }
        }
        // Topological order of needed nodes, deterministic by node index.
        let mut indegree = vec![0usize; self.nodes.len()];
        let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        for (to, sources) in incoming.iter().enumerate() {
            if !needed[to] {
                continue;
            }
            for &from in sources.values() {
                adjacency[from].push(to);
                indegree[to] += 1;
            }
        }
        let mut queue: VecDeque<usize> = (0..self.nodes.len())
            .filter(|&i| needed[i] && indegree[i] == 0)
            .collect();
        let mut order: Vec<usize> = Vec::new();
        while let Some(i) = queue.pop_front() {
            order.push(i);
            let mut nexts = adjacency[i].clone();
            nexts.sort_unstable();
            for next in nexts {
                indegree[next] -= 1;
                if indegree[next] == 0 {
                    queue.push_back(next);
                }
            }
        }
        if order.len() != needed.iter().filter(|&&n| n).count() {
            return Err(TerraneError::Invalid(
                "graph: connections form a cycle".to_string(),
            ));
        }

        let mut values: Vec<Option<EvalValue>> = (0..self.nodes.len()).map(|_| None).collect();
        for &i in &order {
            let node = &self.nodes[i];
            let input = |port: &str| -> Option<usize> { incoming[i].get(port).copied() };
            let height_input = |port: &str| -> Result<Heightfield> {
                let src = input(port).ok_or_else(|| {
                    TerraneError::Invalid(format!(
                        "graph: node '{}' input '{port}' is not connected",
                        node.id
                    ))
                })?;
                match values[src].as_ref() {
                    Some(EvalValue::Height(hf)) => Ok(hf.clone()),
                    _ => Err(TerraneError::Invalid(format!(
                        "graph: node '{}' input '{port}' needs a heightfield",
                        node.id
                    ))),
                }
            };
            let scalar_input = |port: &str| -> Result<Option<f32>> {
                match input(port) {
                    None => Ok(None),
                    Some(src) => match values[src].as_ref() {
                        Some(EvalValue::Scalar(v)) => Ok(Some(*v)),
                        _ => Err(TerraneError::Invalid(format!(
                            "graph: node '{}' input '{port}' needs a scalar",
                            node.id
                        ))),
                    },
                }
            };
            let mask_input = |port: &str| -> Result<Option<f32>> {
                match input(port) {
                    None => Ok(None),
                    Some(src) => match values[src].as_ref() {
                        Some(EvalValue::Mask(v)) => Ok(Some(*v)),
                        _ => Err(TerraneError::Invalid(format!(
                            "graph: node '{}' input '{port}' needs a mask",
                            node.id
                        ))),
                    },
                }
            };
            let mask_field_input = |port: &str| -> Result<Option<MaskLayer>> {
                match input(port) {
                    None => Ok(None),
                    Some(src) => match values[src].as_ref() {
                        Some(EvalValue::MaskField(m)) => Ok(Some(m.clone())),
                        _ => Err(TerraneError::Invalid(format!(
                            "graph: node '{}' input '{port}' needs a mask field",
                            node.id
                        ))),
                    },
                }
            };
            let value = match &node.kind {
                NodeKind::Generator { generator } => {
                    let mut hf = generator.generate(width, height, meta.clone())?;
                    if let Some(mask) = mask_field_input("mask")? {
                        blend_generated_with_mask(&mut hf, &mask.data)?;
                    }
                    EvalValue::Height(hf)
                }
                NodeKind::Tile {
                    generator,
                    cols,
                    rows,
                } => {
                    let (cols, rows) = (*cols as usize, *rows as usize);
                    if widths_ok(width, cols) && widths_ok(height, rows) {
                        let tw = width / cols;
                        let th = height / rows;
                        if tw >= 16 && th >= 16 {
                            let pipeline = Pipeline {
                                generator: generator.clone(),
                                operations: Vec::new(),
                            };
                            let mut tiles = Vec::with_capacity(cols * rows);
                            for row in 0..rows {
                                for col in 0..cols {
                                    tiles.push(pipeline.tiled_heightfield(
                                        width,
                                        height,
                                        col * tw,
                                        row * th,
                                        tw,
                                        th,
                                        meta.clone(),
                                    )?);
                                }
                            }
                            return_combine(&tiles, cols, rows, &node.id)?
                        } else {
                            return Err(TerraneError::Invalid(format!(
                                "graph: node '{}': tile grid {cols}x{rows} gives tiles smaller than 16x16 for a {width}x{height} grid",
                                node.id
                            )));
                        }
                    } else {
                        return Err(TerraneError::Invalid(format!(
                            "graph: node '{}': a {width}x{height} grid does not divide evenly into {cols}x{rows} tiles",
                            node.id
                        )));
                    }
                }
                NodeKind::Scalar { value } => EvalValue::Scalar(*value),
                NodeKind::Mask { value } => EvalValue::Mask(*value),
                NodeKind::Operation { op } => {
                    let mut hf = height_input("height")?;
                    let layer_hf = match input("layer") {
                        None => None,
                        Some(_) => Some(height_input("layer")?),
                    };
                    let mask = mask_field_input("mask")?;
                    let inputs = OpInputs {
                        layer: layer_hf.as_ref().map(|h| h.data.as_slice()),
                        scale: scalar_input("scale")?,
                        amount: mask_input("amount")?,
                        clamp_min: mask_input("min")?,
                        clamp_max: mask_input("max")?,
                        mask: mask.as_ref().map(|m| m.data.as_slice()),
                    };
                    apply_op(&mut hf, op, &inputs)?;
                    EvalValue::Height(hf)
                }
                NodeKind::Erosion { params } => {
                    let mut hf = height_input("height")?;
                    let mask = mask_field_input("mask")?;
                    erode_hydraulic_masked(
                        &mut hf,
                        params,
                        mask.as_ref().map(|m| m.data.as_slice()),
                    )?;
                    EvalValue::Height(hf)
                }
                NodeKind::Thermal { params, strata } => {
                    let mut hf = height_input("height")?;
                    let hardness = match strata {
                        Some(layers) => Some(strata_hardness(
                            &hf,
                            *layers,
                            hf.meta.seed.wrapping_add(41),
                        )?),
                        None => None,
                    };
                    let mask = mask_field_input("mask")?;
                    erode_thermal_masked(
                        &mut hf,
                        params,
                        hardness.as_deref(),
                        mask.as_ref().map(|m| m.data.as_slice()),
                    )?;
                    EvalValue::Height(hf)
                }
                NodeKind::Process { params } => {
                    let mut hf = height_input("height")?;
                    let mask = mask_field_input("mask")?;
                    let before = hf.data.clone();
                    params.apply_masked(&mut hf, mask.as_ref().map(|m| m.data.as_slice()))?;
                    if let Some(m) = &mask {
                        for (i, v) in hf.data.iter_mut().enumerate() {
                            let m = m.data[i].clamp(0.0, 1.0);
                            *v = before[i] + (*v - before[i]) * m;
                        }
                    }
                    EvalValue::Height(hf)
                }
                NodeKind::Plugin { plugin, params } => {
                    let mut hf = height_input("height")?;
                    let mask = mask_field_input("mask")?;
                    let before = hf.data.clone();
                    let report = match plugin_bytes {
                        Some(lookup) => {
                            let bytes = lookup(plugin).ok_or_else(|| {
                                TerraneError::Invalid(format!(
                                    "graph: node '{}': plugin '{plugin}' is not loaded; pick its .wasm or .wat file again", node.id
                                ))
                            })?;
                            let name = std::path::Path::new(plugin)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("plugin");
                            apply_plugin_bytes(&mut hf, &bytes, name, plugin, params)
                        }
                        None => apply_plugin(&mut hf, std::path::Path::new(plugin), params),
                    };
                    report.map_err(|e| match e {
                        TerraneError::Invalid(m) => {
                            TerraneError::Invalid(format!("graph: node '{}': {m}", node.id))
                        }
                        other => other,
                    })?;
                    if let Some(m) = &mask {
                        for (i, v) in hf.data.iter_mut().enumerate() {
                            let m = m.data[i].clamp(0.0, 1.0);
                            *v = before[i] + (*v - before[i]) * m;
                        }
                    }
                    EvalValue::Height(hf)
                }
                NodeKind::MaskGenerator { generator } => {
                    let hf = if generator.needs_height() {
                        Some(height_input("height")?)
                    } else {
                        None
                    };
                    let layer = generator.generate_with_context(
                        &node.id,
                        hf.as_ref(),
                        width,
                        height,
                        &meta,
                        masks,
                        rivers,
                        roads,
                    )?;
                    EvalValue::MaskField(layer)
                }
                NodeKind::MaskOperation { op } => {
                    let a = mask_field_input("a")?.ok_or_else(|| {
                        TerraneError::Invalid(format!(
                            "graph: node '{}' input 'a' is not connected",
                            node.id
                        ))
                    })?;
                    let b = if op.needs_b() {
                        Some(mask_field_input("b")?.ok_or_else(|| {
                            TerraneError::Invalid(format!(
                                "graph: node '{}' input 'b' is not connected",
                                node.id
                            ))
                        })?)
                    } else {
                        None
                    };
                    let out = apply_mask_op_sized(&a, op, b.as_ref(), width, height)?;
                    EvalValue::MaskField(out)
                }
                NodeKind::Output => {
                    let hf = height_input("height")?;
                    EvalValue::Height(hf)
                }
            };
            values[i] = Some(value);
        }
        let heightfield = match values[output_idx].take() {
            Some(EvalValue::Height(hf)) => hf,
            _ => {
                return Err(TerraneError::Invalid(
                    "graph: output node did not produce a heightfield".to_string(),
                ))
            }
        };
        Ok(GraphOutput {
            heightfield,
            evaluated_nodes: order.len(),
            order: order.iter().map(|&i| self.nodes[i].id.clone()).collect(),
        })
    }
}

fn widths_ok(total: usize, parts: usize) -> bool {
    parts >= 1 && total % parts == 0
}

fn return_combine(tiles: &[Heightfield], cols: usize, rows: usize, id: &str) -> Result<EvalValue> {
    let hf = combine_heightfield_tiles(tiles, cols, rows)
        .map_err(|e| TerraneError::Invalid(format!("graph: node '{id}': {e}")))?;
    Ok(EvalValue::Height(hf))
}
