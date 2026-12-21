//! Prompt to heightmap: text descriptions become deterministic proposals.
//!
//! Two paths exist:
//! - **Offline keyword rules** (always available, no model, no network): map
//!   words in a description to a prompt-friendly preset graph, carved rivers
//!   and roads, splat materials, albedo layers and placed mesh objects.
//! - **Optional local model** (explicitly enabled by the user): send the
//!   description to an OpenAI-compatible HTTP server on loopback only
//!   (`http://127.0.0.1`, `http://localhost` or `http://[::1]`). The server
//!   returns a preset choice or a node graph; the result is validated into the
//!   same [`PromptPlan`] shape. Terrane never calls any other address and
//!   never reads API keys.
//!
//! A plan is only a proposal. Nothing is written or applied until the caller
//! accepts it, either by calling [`PromptPlan::apply`] or by using the CLI,
//! MCP, batch or editor accept path.

use crate::carve::{
    carve_rivers, carve_roads, validate_rivers, validate_roads, RiverSpec, RoadSpec,
};
use crate::color::{AlbedoKind, AlbedoLayer};
use crate::format::Project;
use crate::generator::{Op, Operand};
use crate::graph::{Connection, Endpoint, Node, NodeGraph, NodeKind};
use crate::heightfield::{Heightfield, Meta};
use crate::mask::{MaskGenerator, SplatMap};
use crate::objects::{validate_objects, MeshObject, MeshObjectKind};
use crate::presets::{self, Preset, PROMPT_PRESET_NAMES};
use crate::{Result, TerraneError};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

/// Format tag for a prompt plan.
pub const PROMPT_PLAN_FORMAT: &str = "terrane-prompt";
/// Prompt plan schema version.
pub const PROMPT_PLAN_VERSION: u32 = 1;
/// Default seed for offline prompt plans.
pub const DEFAULT_PROMPT_SEED: u64 = 7;
/// Default model name sent to an OpenAI-compatible server.
pub const DEFAULT_MODEL_NAME: &str = "local-model";
/// Default HTTP timeout for a local model call.
pub const DEFAULT_MODEL_TIMEOUT_SECS: u64 = 60;

/// One splat material driven by a terrain mask in a prompt plan.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PromptSplat {
    /// Material name; must exist in the plan's material list.
    pub material: String,
    /// Mask generator that weights the material.
    pub mask: MaskGenerator,
    /// Blend weight in `0..=1`.
    pub weight: f32,
}

/// A validated proposal built from a text description.
///
/// `source` is `"offline"` or `"model"`. `disclosure` is a plain sentence that
/// says which path was used. Deserialized plans are validated before use.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PromptPlan {
    /// Always `terrane-prompt`.
    pub format: String,
    /// Schema version, currently `1`.
    pub version: u32,
    /// The description the plan was built from.
    pub text: String,
    /// Seed used for every procedural choice.
    pub seed: u64,
    /// `"offline"` or `"model"`.
    pub source: String,
    /// Local model name when `source` is `"model"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Loopback endpoint used when `source` is `"model"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    /// Plain-language disclosure of how the proposal was made.
    pub disclosure: String,
    /// Keywords that matched the offline rules (empty for a model graph).
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Prompt-friendly preset name used as the base recipe.
    pub preset: String,
    /// Proposed terrain metadata.
    pub meta: Meta,
    /// Proposed node graph.
    pub graph: NodeGraph,
    /// Proposed rivers, carved after the graph runs.
    #[serde(default)]
    pub rivers: Vec<RiverSpec>,
    /// Proposed roads, carved after the rivers.
    #[serde(default)]
    pub roads: Vec<RoadSpec>,
    /// Proposed mesh objects, placed after carving.
    #[serde(default)]
    pub objects: Vec<MeshObject>,
    /// Splat material names in plane order; the first is the base material.
    #[serde(default)]
    pub materials: Vec<String>,
    /// Mask-weighted splat materials blended over the base material.
    #[serde(default)]
    pub splats: Vec<PromptSplat>,
    /// Albedo layers proposed for the splat materials.
    #[serde(default)]
    pub albedo_layers: Vec<AlbedoLayer>,
    /// Human-readable summary of the proposed steps.
    pub steps: Vec<String>,
}

impl PromptPlan {
    /// Validate every part of the plan and its disclosure consistency.
    pub fn validate(&self) -> Result<()> {
        if self.format != PROMPT_PLAN_FORMAT {
            return Err(TerraneError::Invalid(format!(
                "prompt plan format must be '{PROMPT_PLAN_FORMAT}', got '{}'",
                self.format
            )));
        }
        if self.version != PROMPT_PLAN_VERSION {
            return Err(TerraneError::Invalid(format!(
                "unsupported prompt plan version {} (this build reads version {})",
                self.version, PROMPT_PLAN_VERSION
            )));
        }
        if self.text.trim().is_empty() {
            return Err(TerraneError::Invalid(
                "prompt text must not be empty".to_string(),
            ));
        }
        self.meta.validate()?;
        self.graph.validate()?;
        validate_rivers(&self.rivers)?;
        validate_roads(&self.roads)?;
        validate_objects(&self.objects)?;
        match self.source.as_str() {
            "offline" => {
                if self.model.is_some() || self.endpoint.is_some() {
                    return Err(TerraneError::Invalid(
                        "prompt plan: offline source must not name a model or endpoint".to_string(),
                    ));
                }
            }
            "model" => {
                if self.model.as_deref().unwrap_or("").trim().is_empty() {
                    return Err(TerraneError::Invalid(
                        "prompt plan: model source needs a model name".to_string(),
                    ));
                }
                let endpoint = self.endpoint.as_deref().unwrap_or("");
                validate_local_endpoint(endpoint)?;
            }
            other => {
                return Err(TerraneError::Invalid(format!(
                    "prompt plan: source must be 'offline' or 'model', got '{other}'"
                )))
            }
        }
        if self.disclosure.trim().is_empty() {
            return Err(TerraneError::Invalid(
                "prompt plan: disclosure must not be empty".to_string(),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for material in &self.materials {
            if material.trim().is_empty() {
                return Err(TerraneError::Invalid(
                    "prompt plan: splat material names must not be empty".to_string(),
                ));
            }
            if !seen.insert(material.as_str()) {
                return Err(TerraneError::Invalid(format!(
                    "prompt plan: duplicate splat material '{material}'"
                )));
            }
        }
        for splat in &self.splats {
            if !self.materials.iter().any(|m| m == &splat.material) {
                return Err(TerraneError::Invalid(format!(
                    "prompt plan: splat references missing material '{}'",
                    splat.material
                )));
            }
            if !splat.weight.is_finite() || !(0.0..=1.0).contains(&splat.weight) {
                return Err(TerraneError::Invalid(format!(
                    "prompt plan: splat weight must be in 0..=1, got {}",
                    splat.weight
                )));
            }
            splat.mask.validate()?;
        }
        Ok(())
    }

    /// Apply the proposal at `width` x `height` and return a project.
    ///
    /// The order is deterministic: graph evaluation (generators, operations,
    /// hydraulic erosion, thermal erosion), then rivers, then roads, then the
    /// splat map and albedo layers, then mesh objects. The graph is embedded
    /// in the project so the result stays editable.
    pub fn apply(&self, width: usize, height: usize) -> Result<Project> {
        self.validate()?;
        Heightfield::validate_size(width, height)?;
        let out = self.graph.run(width, height, self.meta.clone())?;
        let mut project = Project::new(out.heightfield);
        project.graph = Some(self.graph.clone());
        for river in &self.rivers {
            let res = carve_rivers(
                &mut project.heightfield,
                std::slice::from_ref(river),
                Some(&river.name),
            )?;
            project.rivers.retain(|r| r.name != river.name);
            project.rivers.push(river.clone());
            if let Some(mask) = res.mask {
                project.masks.retain(|m| m.name != mask.name);
                project.masks.push(mask);
            }
        }
        for road in &self.roads {
            let res = carve_roads(
                &mut project.heightfield,
                std::slice::from_ref(road),
                Some(&road.name),
            )?;
            project.roads.retain(|r| r.name != road.name);
            project.roads.push(road.clone());
            if let Some(mask) = res.mask {
                project.masks.retain(|m| m.name != mask.name);
                project.masks.push(mask);
            }
        }
        if !self.materials.is_empty() {
            let cells = width * height;
            let mut splat = SplatMap::new(self.materials.clone(), cells);
            for sp in &self.splats {
                let mask = sp.mask.generate(
                    &format!("splat-{}", sp.material),
                    Some(&project.heightfield),
                    width,
                    height,
                    &project.heightfield.meta,
                    &project.masks,
                )?;
                splat.assign_from_mask(&sp.material, Some(&mask.data), sp.weight, false)?;
            }
            splat.validate(cells)?;
            project.splat = Some(splat);
        }
        project.albedo.layers = self.albedo_layers.clone();
        project
            .albedo
            .validate(&project.textures, &project.masks, project.splat.as_ref())?;
        project.objects = self.objects.clone();
        validate_objects(&project.objects)?;
        Ok(project)
    }
}

/// Offline rule result for a description.
#[derive(Clone, Debug)]
struct OfflineMatch {
    scene: &'static str,
    keywords: Vec<String>,
}

fn has_phrase(text: &str, phrase: &str) -> bool {
    let bytes = text.as_bytes();
    let p = phrase.as_bytes();
    if p.is_empty() || p.len() > bytes.len() {
        return false;
    }
    let is_word = |b: u8| b.is_ascii_alphanumeric();
    let mut start = 0;
    while let Some(pos) = text[start..].find(phrase) {
        let i = start + pos;
        let end = i + p.len();
        let left_ok = i == 0 || !is_word(bytes[i - 1]);
        let right_ok = end == bytes.len() || !is_word(bytes[end]);
        if left_ok && right_ok {
            return true;
        }
        start = i + 1;
    }
    false
}

fn matched_terms(text: &str, terms: &[&'static str]) -> Vec<&'static str> {
    terms
        .iter()
        .copied()
        .filter(|t| has_phrase(text, t))
        .collect()
}

/// Map a description to a scene with deterministic keyword rules.
fn match_offline(text: &str) -> OfflineMatch {
    let lower = text.to_ascii_lowercase();
    let groups: [(&str, &[&'static str]); 8] = [
        (
            "mountain",
            &[
                "mountain",
                "mountains",
                "peak",
                "peaks",
                "ridge",
                "ridges",
                "alpine",
                "summit",
                "summits",
                "snowy",
                "snow",
                "snowcapped",
            ],
        ),
        (
            "ridge",
            &["ridge", "ridges", "peak", "peaks", "summit", "summits"],
        ),
        (
            "river",
            &[
                "river", "rivers", "stream", "streams", "creek", "valley", "valleys",
            ],
        ),
        (
            "desert",
            &[
                "desert", "deserts", "dune", "dunes", "sand", "sandy", "arid", "oasis",
            ],
        ),
        (
            "coast",
            &[
                "coast", "coastal", "beach", "beaches", "cliff", "cliffs", "island", "islands",
                "sea", "ocean", "shore", "bay", "lagoon",
            ],
        ),
        (
            "road",
            &[
                "road", "roads", "highway", "track", "pass", "route", "street", "trail",
            ],
        ),
        (
            "hills",
            &[
                "hill",
                "hills",
                "rolling",
                "meadow",
                "meadows",
                "plain",
                "plains",
                "grass",
                "grassland",
                "pasture",
                "forest",
                "woodland",
                "woods",
            ],
        ),
        (
            "volcano",
            &["volcano", "volcanic", "crater", "craters", "caldera"],
        ),
    ];
    let counts: Vec<usize> = groups
        .iter()
        .map(|(_, terms)| terms.iter().filter(|t| has_phrase(&lower, t)).count())
        .collect();
    let mountain = counts[0] + counts[1];
    let river = counts[2];
    let desert = counts[3];
    let coast = counts[4];
    let road = counts[5];
    let hills = counts[6];
    let volcano = counts[7];
    let lake = matched_terms(&lower, &["lake", "lakes", "pond", "tarn"]).len();
    let canyon = matched_terms(
        &lower,
        &[
            "canyon", "canyons", "gorge", "gorges", "badlands", "mesa", "mesas", "plateau",
        ],
    )
    .len();
    let road_scene = if road > 0 { road * 3 + hills } else { 0 };
    let hill_scene = hills + lake;
    let scores: [(&'static str, usize); 8] = [
        (
            "mountain-river",
            if mountain > 0 && river > 0 {
                mountain * 2 + river * 2 + 4
            } else {
                0
            },
        ),
        (
            "volcanic-crater-lake",
            if volcano > 0 {
                volcano * 3 + lake * 2 + 2
            } else {
                0
            },
        ),
        ("desert-dunes", desert * 3),
        ("coastal-cliffs", coast * 3),
        ("rolling-road", road_scene),
        ("canyon", canyon * 3),
        ("alpine-peaks", mountain * 2),
        ("rolling-hills", hill_scene),
    ];
    let mut best: Option<(&'static str, usize)> = None;
    for (name, score) in scores {
        if score > 0 && best.map(|(_, b)| score > b).unwrap_or(true) {
            best = Some((name, score));
        }
    }
    let (scene, matched_any) = match best {
        Some((name, _)) => (name, true),
        None => ("rolling-hills", false),
    };
    let mut keywords: Vec<String> = Vec::new();
    for (_, terms) in groups {
        for term in matched_terms(&lower, terms) {
            let s = term.to_string();
            if !keywords.contains(&s) {
                keywords.push(s);
            }
        }
    }
    for term in matched_terms(&lower, &["lake", "lakes", "pond", "tarn"]) {
        let s = term.to_string();
        if !keywords.contains(&s) {
            keywords.push(s);
        }
    }
    for term in matched_terms(
        &lower,
        &[
            "canyon", "canyons", "gorge", "gorges", "badlands", "mesa", "mesas", "plateau",
        ],
    ) {
        let s = term.to_string();
        if !keywords.contains(&s) {
            keywords.push(s);
        }
    }
    for term in matched_terms(
        &lower,
        &[
            "watchtower",
            "tower",
            "lighthouse",
            "beacon",
            "cabin",
            "hut",
            "house",
        ],
    ) {
        let s = term.to_string();
        if !keywords.contains(&s) {
            keywords.push(s);
        }
    }
    if !matched_any {
        keywords.push("fallback:rolling-hills".to_string());
    }
    OfflineMatch { scene, keywords }
}

fn make_river() -> RiverSpec {
    RiverSpec {
        name: "river".to_string(),
        points: vec![[0.06, 0.2], [0.3, 0.4], [0.56, 0.52], [0.94, 0.88]],
        width: 120.0,
        depth: 24.0,
        bed_slope: 0.008,
        meander: 40.0,
        meander_frequency: 2.0,
        meander_seed: 1,
        bank_falloff: 70.0,
        flow_detail: 0.55,
        width_profile: Vec::new(),
        depth_profile: Vec::new(),
        enabled: true,
    }
}

fn make_road() -> RoadSpec {
    RoadSpec {
        name: "road".to_string(),
        points: vec![
            [0.04, 0.78],
            [0.3, 0.6],
            [0.56, 0.46],
            [0.8, 0.32],
            [0.96, 0.2],
        ],
        width: 16.0,
        shoulder: 10.0,
        mode: crate::carve::CutFillMode::Both,
        max_cut_slope: 1.0,
        max_fill_slope: 1.0,
        crown: 0.12,
        smoothing: 36.0,
        enabled: true,
    }
}

fn scene_materials(scene: &str, seed: u64) -> (Vec<String>, Vec<PromptSplat>, Vec<AlbedoLayer>) {
    let colour = |name: &str, c: [f32; 3]| AlbedoLayer::new(name, AlbedoKind::Colour { color: c });
    let splat_layer = |name: &str, material: &str, c: [f32; 3]| {
        AlbedoLayer::new(
            name,
            AlbedoKind::SplatMask {
                material: material.to_string(),
                color: c,
            },
        )
    };
    let slope = |min_deg: f32, max_deg: f32| MaskGenerator::Slope { min_deg, max_deg };
    let height = |low: f32, high: f32| MaskGenerator::Height { low, high };
    match scene {
        "desert-dunes" => (
            vec!["sand".into(), "rock".into()],
            vec![PromptSplat {
                material: "rock".into(),
                mask: slope(18.0, 55.0),
                weight: 0.8,
            }],
            vec![
                colour("sand", [0.82, 0.7, 0.46]),
                splat_layer("rock", "rock", [0.56, 0.45, 0.34]),
            ],
        ),
        "coastal-cliffs" => (
            vec!["grass".into(), "sand".into(), "rock".into()],
            vec![
                PromptSplat {
                    material: "sand".into(),
                    mask: height(0.0, 0.34),
                    weight: 1.0,
                },
                PromptSplat {
                    material: "rock".into(),
                    mask: slope(20.0, 60.0),
                    weight: 0.9,
                },
            ],
            vec![
                colour("grass", [0.26, 0.45, 0.2]),
                splat_layer("sand", "sand", [0.85, 0.78, 0.58]),
                splat_layer("rock", "rock", [0.45, 0.42, 0.4]),
            ],
        ),
        "rolling-road" | "rolling-hills" => (
            vec!["grass".into(), "forest".into(), "rock".into()],
            vec![
                PromptSplat {
                    material: "forest".into(),
                    mask: MaskGenerator::Noise {
                        seed: seed.wrapping_add(7),
                        frequency: 3.0,
                        octaves: 5,
                        lacunarity: 2.0,
                        gain: 0.5,
                        offset: 0.0,
                    },
                    weight: 0.75,
                },
                PromptSplat {
                    material: "rock".into(),
                    mask: slope(22.0, 55.0),
                    weight: 0.8,
                },
            ],
            vec![
                colour("grass", [0.3, 0.5, 0.2]),
                splat_layer("forest", "forest", [0.14, 0.3, 0.12]),
                splat_layer("rock", "rock", [0.45, 0.42, 0.4]),
            ],
        ),
        "volcanic-crater-lake" => (
            vec!["ash".into(), "rock".into(), "snow".into()],
            vec![
                PromptSplat {
                    material: "rock".into(),
                    mask: slope(15.0, 55.0),
                    weight: 0.9,
                },
                PromptSplat {
                    material: "snow".into(),
                    mask: height(0.62, 0.95),
                    weight: 0.9,
                },
            ],
            vec![
                colour("ash", [0.25, 0.24, 0.24]),
                splat_layer("rock", "rock", [0.35, 0.32, 0.3]),
                splat_layer("snow", "snow", [0.92, 0.94, 0.97]),
            ],
        ),
        "canyon" => (
            vec!["sand".into(), "rock".into()],
            vec![PromptSplat {
                material: "rock".into(),
                mask: slope(15.0, 55.0),
                weight: 0.85,
            }],
            vec![
                colour("sand", [0.76, 0.58, 0.4]),
                splat_layer("rock", "rock", [0.6, 0.38, 0.26]),
            ],
        ),
        _ => (
            vec!["grass".into(), "rock".into(), "snow".into()],
            vec![
                PromptSplat {
                    material: "rock".into(),
                    mask: slope(18.0, 55.0),
                    weight: 1.0,
                },
                PromptSplat {
                    material: "snow".into(),
                    mask: height(0.58, 0.9),
                    weight: 1.0,
                },
            ],
            vec![
                colour("grass", [0.24, 0.42, 0.18]),
                splat_layer("rock", "rock", [0.43, 0.4, 0.38]),
                splat_layer("snow", "snow", [0.93, 0.95, 0.98]),
            ],
        ),
    }
}

fn scene_objects(_scene: &str, keywords: &[String]) -> Vec<MeshObject> {
    let has = |w: &str| keywords.iter().any(|k| k == w);
    let mut objects = Vec::new();
    if has("watchtower") || has("tower") {
        objects.push(MeshObject::new(
            "watchtower",
            MeshObjectKind::Cylinder {
                radius: 5.0,
                height: 22.0,
                segments: 16,
            },
            [0.62, 0.42],
        ));
    }
    if has("lighthouse") || has("beacon") {
        objects.push(MeshObject::new(
            "lighthouse",
            MeshObjectKind::Cylinder {
                radius: 4.0,
                height: 28.0,
                segments: 16,
            },
            [0.2, 0.24],
        ));
    }
    if has("cabin") || has("hut") || has("house") {
        objects.push(MeshObject::new(
            "cabin",
            MeshObjectKind::Box {
                width: 14.0,
                depth: 10.0,
                height: 7.0,
            },
            [0.42, 0.55],
        ));
    }
    objects
}

fn op_layer_generator(op: &Op) -> Option<&crate::generator::Generator> {
    let layer = match op {
        Op::Add { layer, .. }
        | Op::Multiply { layer, .. }
        | Op::Blend { layer, .. }
        | Op::Min { layer }
        | Op::Max { layer } => layer,
        _ => return None,
    };
    match layer {
        Operand::Generator { generator } => Some(generator),
        Operand::Constant { .. } => None,
    }
}

fn graph_from_preset(preset: &Preset) -> Result<NodeGraph> {
    let mut graph = NodeGraph::new();
    let mut links: Vec<(String, &'static str, String, &'static str)> = Vec::new();
    graph.nodes.push(Node::new(
        "gen1",
        NodeKind::Generator {
            generator: preset.pipeline.generator.clone(),
        },
        16.0,
        12.0,
    ));
    let mut current = "gen1".to_string();
    let mut gen_idx = 2u32;
    let mut op_idx = 1u32;
    for (i, op) in preset.pipeline.operations.iter().enumerate() {
        let op_id = format!("op{op_idx}");
        op_idx += 1;
        graph.nodes.push(Node::new(
            &op_id,
            NodeKind::Operation { op: op.clone() },
            204.0,
            24.0 + 96.0 * i as f32,
        ));
        links.push((current.clone(), "height", op_id.clone(), "height"));
        if let Some(generator) = op_layer_generator(op) {
            let layer_id = format!("gen{gen_idx}");
            gen_idx += 1;
            graph.nodes.push(Node::new(
                &layer_id,
                NodeKind::Generator {
                    generator: generator.clone(),
                },
                16.0,
                24.0 + 96.0 * i as f32,
            ));
            links.push((layer_id, "height", op_id.clone(), "layer"));
        }
        current = op_id;
    }
    let mut y = 24.0 + 96.0 * preset.pipeline.operations.len() as f32;
    if let Some(erosion) = &preset.erosion {
        let id = "ero1";
        graph.nodes.push(Node::new(
            id,
            NodeKind::Erosion {
                params: erosion.clone(),
            },
            204.0,
            y,
        ));
        links.push((current.clone(), "height", id.to_string(), "height"));
        current = id.to_string();
        y += 96.0;
    }
    if let Some(thermal) = &preset.thermal {
        let id = "thm1";
        let strata = if preset.name == "canyon" {
            Some(9)
        } else {
            None
        };
        graph.nodes.push(Node::new(
            id,
            NodeKind::Thermal {
                params: thermal.clone(),
                strata,
            },
            204.0,
            y,
        ));
        links.push((current.clone(), "height", id.to_string(), "height"));
        current = id.to_string();
        y += 96.0;
    }
    graph
        .nodes
        .push(Node::new("out1", NodeKind::Output, 420.0, y));
    links.push((current, "height", "out1".to_string(), "height"));
    for (from, fp, to, tp) in links {
        graph.connections.push(Connection::new(
            Endpoint::new(from, fp),
            Endpoint::new(to, tp),
        ));
    }
    graph.validate()?;
    Ok(graph)
}

#[allow(clippy::too_many_arguments)]
fn plan_steps(
    preset: &Preset,
    graph: &NodeGraph,
    rivers: &[RiverSpec],
    roads: &[RoadSpec],
    objects: &[MeshObject],
    materials: &[String],
    albedo_layers: &[AlbedoLayer],
    seed: u64,
) -> Vec<String> {
    let mut steps = Vec::new();
    steps.push(format!(
        "Use prompt preset '{}': {}",
        preset.name, preset.description
    ));
    let ops = graph
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, NodeKind::Operation { .. }))
        .count();
    let mut erosion = Vec::new();
    if preset.erosion.is_some() {
        erosion.push("hydraulic");
    }
    if preset.thermal.is_some() {
        erosion.push("thermal");
    }
    steps.push(format!(
        "Build node graph: {} nodes (1 base generator, {} layers, {} operations, erosion: {}) with seed {}",
        graph.nodes.len(),
        graph
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, NodeKind::Generator { .. }))
            .count()
            .saturating_sub(1),
        ops,
        if erosion.is_empty() {
            "none".to_string()
        } else {
            erosion.join(" + ")
        },
        seed
    ));
    for r in rivers {
        steps.push(format!(
            "Carve river '{}' ({} points, width {:.0} m, depth {:.0} m, meander {:.0} m) and store its mask",
            r.name,
            r.points.len(),
            r.width,
            r.depth,
            r.meander
        ));
    }
    for r in roads {
        steps.push(format!(
            "Carve road '{}' ({} points, width {:.0} m, shoulder {:.0} m, mode {:?}, smoothing {:.0} m) and store its mask",
            r.name,
            r.points.len(),
            r.width,
            r.shoulder,
            r.mode,
            r.smoothing
        ));
    }
    if !materials.is_empty() {
        steps.push(format!(
            "Create splat map with {} materials ({}) from slope, height and noise masks",
            materials.len(),
            materials.join(", ")
        ));
    }
    if !albedo_layers.is_empty() {
        steps.push(format!(
            "Add {} albedo layers ({}) bound to the splat materials",
            albedo_layers.len(),
            albedo_layers
                .iter()
                .map(|l| l.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    for o in objects {
        steps.push(format!(
            "Place mesh object '{}' ({}) at ({:.2}, {:.2}) snapped to terrain",
            o.name,
            o.kind.type_name(),
            o.position[0],
            o.position[1]
        ));
    }
    steps
}

#[allow(clippy::too_many_arguments)]
fn base_plan(
    text: &str,
    preset_name: &str,
    seed: u64,
    scene: &str,
    keywords: Vec<String>,
    source: &str,
    model: Option<&str>,
    endpoint: Option<&str>,
    disclosure: String,
) -> Result<PromptPlan> {
    let preset = presets::prompt_preset(preset_name, Some(seed))?;
    let graph = graph_from_preset(&preset)?;
    let lower = text.to_ascii_lowercase();
    let has_river = scene == "mountain-river"
        || !matched_terms(
            &lower,
            &[
                "river", "rivers", "stream", "streams", "creek", "valley", "valleys",
            ],
        )
        .is_empty();
    let has_road = scene == "rolling-road"
        || !matched_terms(
            &lower,
            &[
                "road", "roads", "highway", "track", "pass", "route", "street", "trail",
            ],
        )
        .is_empty();
    let rivers = if has_river {
        vec![make_river()]
    } else {
        Vec::new()
    };
    let roads = if has_road {
        vec![make_road()]
    } else {
        Vec::new()
    };
    let objects = scene_objects(scene, &keywords);
    let (materials, splats, albedo_layers) = scene_materials(scene, seed);
    let mut meta = preset.meta.clone();
    meta.seed = seed;
    meta.name = format!("prompt-{scene}");
    let steps = plan_steps(
        &preset,
        &graph,
        &rivers,
        &roads,
        &objects,
        &materials,
        &albedo_layers,
        seed,
    );
    let plan = PromptPlan {
        format: PROMPT_PLAN_FORMAT.to_string(),
        version: PROMPT_PLAN_VERSION,
        text: text.to_string(),
        seed,
        source: source.to_string(),
        model: model.map(str::to_string),
        endpoint: endpoint.map(str::to_string),
        disclosure,
        keywords,
        preset: preset.name.to_string(),
        meta,
        graph,
        rivers,
        roads,
        objects,
        materials,
        splats,
        albedo_layers,
        steps,
    };
    plan.validate()?;
    Ok(plan)
}

/// Build a proposal with deterministic offline keyword rules.
///
/// This path does no network I/O and uses no model. The same text and seed
/// always produce the same plan.
pub fn offline_plan(text: &str, seed: Option<u64>) -> Result<PromptPlan> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(TerraneError::Invalid(
            "prompt text must not be empty".to_string(),
        ));
    }
    let seed = seed.unwrap_or(DEFAULT_PROMPT_SEED);
    let matched = match_offline(trimmed);
    base_plan(
        trimmed,
        matched.scene,
        seed,
        matched.scene,
        matched.keywords,
        "offline",
        None,
        None,
        "Offline keyword rules (no model was used and no network call was made).".to_string(),
    )
}

/// True when an endpoint URL points at the local loopback interface.
///
/// Only plain `http://` URLs with host `localhost`, `127.0.0.0/8` or `::1`
/// are accepted. Other hosts, LAN addresses and `https://` are rejected so a
/// model call can never leave the machine.
pub fn validate_local_endpoint(endpoint: &str) -> Result<()> {
    let rest = endpoint.strip_prefix("http://").ok_or_else(|| {
        TerraneError::Invalid(format!(
            "model endpoint must be a loopback http:// URL such as http://127.0.0.1:8080/v1/chat/completions, got '{endpoint}'"
        ))
    })?;
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(TerraneError::Invalid(format!(
            "model endpoint has an invalid host: '{endpoint}'"
        )));
    }
    let host = if let Some(inner) = authority.strip_prefix('[') {
        inner.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let is_local = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false);
    if !is_local {
        return Err(TerraneError::Invalid(format!(
            "model endpoint host '{host}' is not local; only loopback (localhost, 127.0.0.1, ::1) is allowed"
        )));
    }
    Ok(())
}

/// Split a loopback `http://` URL into `(host, port, path)`.
fn parse_local_http_url(endpoint: &str) -> Result<(String, u16, String)> {
    validate_local_endpoint(endpoint)?;
    let rest = endpoint.strip_prefix("http://").unwrap_or(endpoint);
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let end = inner.find(']').ok_or_else(|| {
            TerraneError::Invalid(format!(
                "model endpoint has an invalid IPv6 host: '{endpoint}'"
            ))
        })?;
        let host = inner[..end].to_string();
        let after = &inner[end + 1..];
        let port = if let Some(p) = after.strip_prefix(':') {
            p.parse::<u16>().map_err(|_| {
                TerraneError::Invalid(format!("model endpoint has an invalid port: '{endpoint}'"))
            })?
        } else {
            80
        };
        (host, port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p.parse::<u16>().map_err(|_| {
            TerraneError::Invalid(format!("model endpoint has an invalid port: '{endpoint}'"))
        })?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), 80)
    };
    let path = if path.is_empty() || path == "/" {
        "/v1/chat/completions".to_string()
    } else {
        path.to_string()
    };
    Ok((host, port, path))
}

fn resolve_loopback(host: &str, port: u16) -> Result<SocketAddr> {
    if host.eq_ignore_ascii_case("localhost") {
        return Ok(SocketAddr::new(IpAddr::from([127, 0, 0, 1]), port));
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if ip.is_loopback() {
            return Ok(SocketAddr::new(ip, port));
        }
    }
    (host, port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut addrs| addrs.find(|a| a.ip().is_loopback()))
        .ok_or_else(|| TerraneError::Invalid(format!("model endpoint host '{host}' is not local")))
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let Some(line_end) = data.windows(2).position(|w| w == b"\r\n") else {
            return Err(TerraneError::Invalid(
                "model server sent a malformed chunked response".to_string(),
            ));
        };
        let size_line = std::str::from_utf8(&data[..line_end])
            .map_err(|_| TerraneError::Invalid("model server sent invalid chunk size".into()))?;
        let size = usize::from_str_radix(size_line.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| TerraneError::Invalid("model server sent invalid chunk size".into()))?;
        data = &data[line_end + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size + 2 {
            return Err(TerraneError::Invalid(
                "model server sent a truncated chunked response".to_string(),
            ));
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
    Ok(out)
}

fn http_post_json(endpoint: &str, body: &str, timeout: Duration) -> Result<String> {
    let (host, port, path) = parse_local_http_url(endpoint)?;
    let addr = resolve_loopback(&host, port)?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(|e| {
        TerraneError::Invalid(format!(
            "cannot connect to local model at {endpoint}: {e}. Start your local server (llama.cpp, Ollama or another OpenAI-compatible server) or use --offline."
        ))
    })?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let host_header = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| TerraneError::Invalid(format!("cannot send request to local model: {e}")))?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| {
        TerraneError::Invalid(format!("cannot read response from local model: {e}"))
    })?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| {
            TerraneError::Invalid("local model returned an invalid HTTP response".to_string())
        })?;
    let headers = std::str::from_utf8(&raw[..split])
        .map_err(|_| TerraneError::Invalid("local model returned invalid HTTP headers".into()))?;
    let status_line = headers.lines().next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let mut payload = &raw[split + 4..];
    let chunked = headers
        .to_ascii_lowercase()
        .lines()
        .any(|l| l.starts_with("transfer-encoding:") && l.contains("chunked"));
    let decoded;
    if chunked {
        decoded = decode_chunked(payload)?;
        payload = &decoded;
    }
    let text = String::from_utf8_lossy(payload).to_string();
    if !(200..300).contains(&status) {
        let snippet: String = text.chars().take(300).collect();
        return Err(TerraneError::Invalid(format!(
            "local model at {endpoint} returned HTTP {status}: {snippet}"
        )));
    }
    Ok(text)
}

fn strip_code_fence(text: &str) -> &str {
    let t = text.trim();
    if !t.starts_with("```") {
        return t;
    }
    let after = match t.find('\n') {
        Some(i) => &t[i + 1..],
        None => return t,
    };
    match after.rfind("```") {
        Some(i) => after[..i].trim(),
        None => after.trim(),
    }
}

#[derive(Debug, Default, Deserialize)]
struct ModelReply {
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    seed: Option<u64>,
    #[serde(default)]
    height_scale_m: Option<f32>,
    #[serde(default)]
    sea_level_m: Option<f32>,
    #[serde(default)]
    world_size_m: Option<f32>,
    #[serde(default)]
    rivers: Option<Vec<RiverSpec>>,
    #[serde(default)]
    roads: Option<Vec<RoadSpec>>,
    #[serde(default)]
    objects: Option<Vec<MeshObject>>,
    #[serde(default)]
    materials: Option<Vec<String>>,
    #[serde(default)]
    splats: Option<Vec<PromptSplat>>,
    #[serde(default)]
    albedo_layers: Option<Vec<AlbedoLayer>>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    graph: Option<NodeGraph>,
}

fn model_system_prompt() -> String {
    format!(
        "You turn a terrain description into a Terrane v0.6 prompt plan. Reply with one JSON object only, no prose. Either give \"preset\" (one of: {}) with optional \"seed\", \"height_scale_m\", \"sea_level_m\", \"world_size_m\", \"rivers\", \"roads\", \"objects\", \"materials\", \"splats\", \"albedo_layers\", \"notes\"; or give a complete \"graph\" object (format terrane-graph, version 1) plus optional rivers, roads, objects, materials. Do not invent fields that are not in the Terrane schema.",
        PROMPT_PRESET_NAMES.join(", ")
    )
}

fn parse_model_reply(
    text: &str,
    content: &str,
    seed_override: Option<u64>,
    model: &str,
    endpoint: &str,
) -> Result<PromptPlan> {
    let json_text = strip_code_fence(content);
    let reply: ModelReply = serde_json::from_str(json_text).map_err(|e| {
        TerraneError::Invalid(format!(
            "local model did not return a valid Terrane prompt JSON object: {e}"
        ))
    })?;
    let seed = seed_override.or(reply.seed).unwrap_or(DEFAULT_PROMPT_SEED);
    let disclosure =
        format!("Local model '{model}' at {endpoint} was used (explicitly enabled by the user).");
    let mut plan = if let Some(graph) = reply.graph {
        graph.validate()?;
        let meta = Meta {
            name: "prompt-model".to_string(),
            world_size_m: reply.world_size_m.unwrap_or(4096.0),
            height_scale_m: reply.height_scale_m.unwrap_or(1000.0),
            sea_level_m: reply.sea_level_m.unwrap_or(0.0),
            seed,
        };
        PromptPlan {
            format: PROMPT_PLAN_FORMAT.to_string(),
            version: PROMPT_PLAN_VERSION,
            text: text.to_string(),
            seed,
            source: "model".to_string(),
            model: Some(model.to_string()),
            endpoint: Some(endpoint.to_string()),
            disclosure: disclosure.clone(),
            keywords: Vec::new(),
            preset: "custom-graph".to_string(),
            meta,
            graph,
            rivers: reply.rivers.unwrap_or_default(),
            roads: reply.roads.unwrap_or_default(),
            objects: reply.objects.unwrap_or_default(),
            materials: reply.materials.unwrap_or_default(),
            splats: reply.splats.unwrap_or_default(),
            albedo_layers: reply.albedo_layers.unwrap_or_default(),
            steps: Vec::new(),
        }
    } else if let Some(preset_name) = reply.preset {
        let name = preset_name.to_ascii_lowercase();
        let scene = if PROMPT_PRESET_NAMES.contains(&name.as_str()) {
            name.as_str()
        } else {
            return Err(TerraneError::Invalid(format!(
                "local model chose unknown preset '{preset_name}' (choose {})",
                PROMPT_PRESET_NAMES.join(", ")
            )));
        };
        let mut plan = base_plan(
            text,
            scene,
            seed,
            scene,
            Vec::new(),
            "model",
            Some(model),
            Some(endpoint),
            disclosure,
        )?;
        if let Some(v) = reply.height_scale_m {
            plan.meta.height_scale_m = v;
        }
        if let Some(v) = reply.sea_level_m {
            plan.meta.sea_level_m = v;
        }
        if let Some(v) = reply.world_size_m {
            plan.meta.world_size_m = v;
        }
        if let Some(rivers) = reply.rivers {
            plan.rivers = rivers;
        }
        if let Some(roads) = reply.roads {
            plan.roads = roads;
        }
        if let Some(objects) = reply.objects {
            plan.objects = objects;
        }
        if let Some(materials) = reply.materials {
            plan.materials = materials;
        }
        if let Some(splats) = reply.splats {
            plan.splats = splats;
        }
        if let Some(layers) = reply.albedo_layers {
            plan.albedo_layers = layers;
        }
        let preset = presets::prompt_preset(scene, Some(seed))?;
        plan.steps = plan_steps(
            &preset,
            &plan.graph,
            &plan.rivers,
            &plan.roads,
            &plan.objects,
            &plan.materials,
            &plan.albedo_layers,
            seed,
        );
        plan
    } else {
        return Err(TerraneError::Invalid(
            "local model reply needs either 'preset' or 'graph'".to_string(),
        ));
    };
    if let Some(notes) = reply.notes.filter(|n| !n.trim().is_empty()) {
        plan.steps
            .push(format!("Model note: {}", notes.trim().replace('\n', " ")));
    }
    plan.validate()?;
    Ok(plan)
}

/// Ask an explicitly configured loopback OpenAI-compatible model for a plan.
///
/// This is the only function in the crate that opens a network socket, and it
/// only connects to loopback addresses after [`validate_local_endpoint`].
pub fn model_plan(
    text: &str,
    seed: Option<u64>,
    endpoint: &str,
    model: Option<&str>,
) -> Result<PromptPlan> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(TerraneError::Invalid(
            "prompt text must not be empty".to_string(),
        ));
    }
    validate_local_endpoint(endpoint)?;
    let model = model
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .unwrap_or(DEFAULT_MODEL_NAME);
    let body = serde_json::json!({
        "model": model,
        "messages": [
            {"role": "system", "content": model_system_prompt()},
            {"role": "user", "content": trimmed}
        ],
        "temperature": 0,
        "stream": false
    });
    let raw = http_post_json(
        endpoint,
        &body.to_string(),
        Duration::from_secs(DEFAULT_MODEL_TIMEOUT_SECS),
    )?;
    let root: serde_json::Value = serde_json::from_str(&raw).map_err(|e| {
        TerraneError::Invalid(format!("local model server did not return JSON: {e}"))
    })?;
    let content = root
        .pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            TerraneError::Invalid(
                "local model response has no choices[0].message.content string".to_string(),
            )
        })?;
    parse_model_reply(trimmed, content, seed, model, endpoint)
}

/// Return the plan source label for a request where the model endpoint is
/// optional. An endpoint must be passed explicitly; nothing is read from the
/// environment, so leaving it out never touches the network.
pub fn plan_for(
    text: &str,
    seed: Option<u64>,
    offline: bool,
    model_endpoint: Option<&str>,
    model: Option<&str>,
) -> Result<PromptPlan> {
    match (offline, model_endpoint) {
        (false, Some(endpoint)) if !endpoint.trim().is_empty() => {
            model_plan(text, seed, endpoint.trim(), model)
        }
        _ => offline_plan(text, seed),
    }
}

impl MeshObjectKind {
    fn type_name(&self) -> &'static str {
        match self {
            MeshObjectKind::Box { .. } => "box",
            MeshObjectKind::Cylinder { .. } => "cylinder",
            MeshObjectKind::Cone { .. } => "cone",
            MeshObjectKind::Obj { .. } => "obj",
            MeshObjectKind::Stl { .. } => "stl",
            MeshObjectKind::Gltf { .. } => "gltf",
        }
    }
}
