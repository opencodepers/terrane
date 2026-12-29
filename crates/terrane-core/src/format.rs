//! Native `.terrane` file format, envelope version 7, project schema v2.
//!
//! Project format v2 is the stable format promised from Terrane 1.0.0. The
//! binary envelope version is the on-disk container version (currently 6);
//! `schema_version` in the JSON header is the project schema version (2). The
//! JSON schema is documented in `docs/FORMAT.md`.
//!
//! Layout (little endian):
//! - 8 bytes magic `TERRANE\0`
//! - u32 envelope version (`6`; versions `1` to `5` still load and rewrite as
//!   envelope 7 / project schema v2)
//! - u32 header length in bytes
//! - UTF-8 JSON header, optionally with an embedded node graph, mask names,
//!   splat material names, texture metadata and albedo layer config
//! - f32 payload, channels in header order (height first)
//! - raw RGBA8 bytes for each texture, in header order
//! - u32 CRC32 of every byte before the checksum
//!
//! Version 2 added an optional `graph` field. Version 3 adds optional `masks`
//! and `splat` metadata in the JSON header and stores each mask and splat
//! weight plane as a float32 payload channel named `mask:<name>` or
//! `splat:<material>`. Version 4 adds optional `textures` (name, kind, width,
//! height) and `albedo` (layer stack and channel settings) to the header, with
//! each texture's raw RGBA8 pixels after the float channels. Version 5 adds
//! optional `rivers`, `roads` and `objects` (placed mesh objects, with OBJ
//! meshes embedded) to the header with no payload change. Files without v4/v5
//! data are byte-compatible with older payload layouts apart from the version
//! number. Envelope version 6 marks project schema v2: it adds
//! `schema_version: 2` to the header, validates it strictly, ignores and
//! preserves unknown additive top-level header fields, and rewrites older
//! files as schema v2 on the next save.

use crate::carve::{validate_rivers, validate_roads, RiverSpec, RoadSpec};
use crate::color::{AlbedoConfig, Texture, TextureKind};
use crate::graph::NodeGraph;
use crate::heightfield::{sediment_map, Heightfield, Maps, Meta};
use crate::mask::{MaskLayer, SplatMap};
use crate::materials::{
    default_material_layers, ensure_materials, validate_materials, MaterialLayer,
};
use crate::objects::{validate_objects, MeshObject};
use crate::protect::{validate_pads, PadSpec};
use crate::{Result, TerraneError};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::Path;

/// File magic.
pub const MAGIC: &[u8; 8] = b"TERRANE\0";
/// Format version written by this build.
pub const FORMAT_VERSION: u32 = 7;
/// Project schema version written by this build (stable v2 format).
pub const SCHEMA_VERSION: u32 = 2;
/// Format versions this build can read.
pub const SUPPORTED_VERSIONS: [u32; 7] = [1, 2, 3, 4, 5, 6, 7];
/// Extension used by Terrane files.
pub const EXTENSION: &str = "terrane";

/// Channels in their canonical payload order.
pub const CHANNELS: [&str; 5] = ["height", "erosion", "deposition", "flow", "wetness"];

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct SplatHeader {
    materials: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct TextureHeader {
    name: String,
    kind: TextureKind,
    width: usize,
    height: usize,
}

fn albedo_is_empty(config: &AlbedoConfig) -> bool {
    config.is_empty()
}

#[derive(Serialize, Deserialize, Debug)]
struct FileHeader {
    format: String,
    /// Project schema version (`2` for stable v2). Absent in v1-v5 files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schema_version: Option<u32>,
    width: usize,
    height: usize,
    channels: Vec<String>,
    meta: Meta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    graph: Option<NodeGraph>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    masks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    splat: Option<SplatHeader>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    textures: Vec<TextureHeader>,
    #[serde(default, skip_serializing_if = "albedo_is_empty")]
    albedo: AlbedoConfig,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rivers: Vec<RiverSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    roads: Vec<RoadSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    objects: Vec<MeshObject>,
    /// Material layer metadata matching the splat materials (1.3.0, additive).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    materials: Vec<MaterialLayer>,
    /// Flat pads protected from erosion and carving (1.3.0, additive).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pads: Vec<PadSpec>,
    /// Unknown additive top-level header fields from newer v2 writers; kept on
    /// rewrite so a round trip through an older reader does not drop them.
    #[serde(flatten)]
    extra: serde_json::Map<String, serde_json::Value>,
}

/// A `.terrane` project: a heightfield, optional node graph, editable masks,
/// an optional splat map, stored textures and the albedo layer stack.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    /// The terrain grid.
    pub heightfield: Heightfield,
    /// Node graph stored in the file, when present.
    pub graph: Option<NodeGraph>,
    /// Editable mask layers stored in the file.
    pub masks: Vec<MaskLayer>,
    /// Splat map stored in the file, when present.
    pub splat: Option<SplatMap>,
    /// PNG textures stored in the file.
    pub textures: Vec<Texture>,
    /// Albedo layer stack and material channel settings.
    pub albedo: AlbedoConfig,
    /// River paths stored in the project.
    pub rivers: Vec<RiverSpec>,
    /// Road paths stored in the project.
    pub roads: Vec<RoadSpec>,
    /// Placed mesh objects stored in the project.
    pub objects: Vec<MeshObject>,
    /// Material layers (shading metadata, textures, automatic rules) matching
    /// the splat materials. Populated with defaults on load when absent.
    pub materials: Vec<MaterialLayer>,
    /// Flat pads flattened into the terrain and protected from erosion and
    /// carving.
    pub pads: Vec<PadSpec>,
    /// Unknown additive header fields preserved across load and save.
    pub extra_header: serde_json::Map<String, serde_json::Value>,
}

impl Project {
    /// Create a project with no graph, masks, splat map, textures or albedo.
    pub fn new(heightfield: Heightfield) -> Self {
        Project {
            heightfield,
            graph: None,
            masks: Vec::new(),
            splat: None,
            textures: Vec::new(),
            albedo: AlbedoConfig::default(),
            rivers: Vec::new(),
            roads: Vec::new(),
            objects: Vec::new(),
            materials: Vec::new(),
            pads: Vec::new(),
            extra_header: serde_json::Map::new(),
        }
    }
}

/// Save a heightfield to a `.terrane` v2 schema (envelope 7) file (without a graph, masks, splat,
/// textures, albedo layers, rivers, roads or objects).
///
/// The write is buffered and writes one contiguous payload, so a 4096x4096
/// heightfield saves in a single pass.
pub fn save(path: &Path, hf: &Heightfield) -> Result<()> {
    save_with_graph(path, hf, None)
}

/// Save a heightfield and optional node graph as a `.terrane` v2 project.
pub fn save_with_graph(path: &Path, hf: &Heightfield, graph: Option<&NodeGraph>) -> Result<()> {
    let mut project = Project::new(hf.clone());
    project.graph = graph.cloned();
    write_project(path, &project)
}

/// Save a project (heightfield, graph, masks, splat map, textures, albedo,
/// rivers, roads and objects) as `.terrane` project schema v2 (envelope 7).
pub fn save_project(path: &Path, project: &Project) -> Result<()> {
    write_project(path, project)
}

/// Encode a project as `.terrane` project schema v2 (envelope 7) bytes.
///
/// The same bytes [`save_project`] writes; used by the browser build, which
/// has no filesystem. Validate the result with [`parse_project`].
pub fn encode_project(project: &Project) -> Result<Vec<u8>> {
    let hf = &project.heightfield;
    hf.validate()?;
    if let Some(g) = &project.graph {
        g.validate()?;
    }
    let cells = hf.cells();
    let mut mask_names = Vec::new();
    let mut seen_masks = HashSet::new();
    for mask in &project.masks {
        mask.validate(hf.width, hf.height)?;
        if mask.name.contains(':') {
            return Err(TerraneError::Invalid(format!(
                "mask name '{}' must not contain ':'",
                mask.name
            )));
        }
        if !seen_masks.insert(mask.name.as_str()) {
            return Err(TerraneError::Invalid(format!(
                "duplicate mask name '{}'",
                mask.name
            )));
        }
        mask_names.push(mask.name.clone());
    }
    if let Some(splat) = &project.splat {
        splat.validate(cells)?;
        for m in &splat.materials {
            if m.contains(':') {
                return Err(TerraneError::Invalid(format!(
                    "splat material name '{m}' must not contain ':'"
                )));
            }
        }
    }
    let mut texture_headers = Vec::new();
    let mut seen_textures = HashSet::new();
    for tex in &project.textures {
        tex.validate()?;
        if !seen_textures.insert(tex.name.as_str()) {
            return Err(TerraneError::Invalid(format!(
                "duplicate texture name '{}'",
                tex.name
            )));
        }
        texture_headers.push(TextureHeader {
            name: tex.name.clone(),
            kind: tex.kind,
            width: tex.width,
            height: tex.height,
        });
    }
    project
        .albedo
        .validate(&project.textures, &project.masks, project.splat.as_ref())?;
    validate_pads(&project.pads)?;
    // Older projects without material layers get default layers for their splat
    // materials; new projects keep their layers in sync with the splat map.
    let materials = if project.materials.is_empty() {
        match &project.splat {
            Some(splat) => default_material_layers(&splat.materials),
            None => Vec::new(),
        }
    } else {
        project.materials.clone()
    };
    validate_materials(&materials, &project.textures, project.splat.as_ref())?;
    let include_maps = hf.maps.erosion.len() == cells
        && hf.maps.deposition.len() == cells
        && hf.maps.flow.len() == cells
        && hf.maps.wetness.len() == cells;
    let mut channels = vec!["height".to_string()];
    if include_maps {
        for c in &CHANNELS[1..] {
            channels.push((*c).to_string());
        }
    }
    for name in &mask_names {
        channels.push(format!("mask:{name}"));
    }
    if let Some(splat) = &project.splat {
        for m in &splat.materials {
            channels.push(format!("splat:{m}"));
        }
    }
    if let Some(g) = &project.graph {
        g.validate()?;
    }
    let header = FileHeader {
        format: "terrane".to_string(),
        schema_version: Some(SCHEMA_VERSION),
        width: hf.width,
        height: hf.height,
        channels,
        meta: hf.meta.clone(),
        graph: project.graph.clone(),
        masks: mask_names,
        splat: project.splat.as_ref().map(|s| SplatHeader {
            materials: s.materials.clone(),
        }),
        textures: texture_headers,
        albedo: project.albedo.clone(),
        rivers: project.rivers.clone(),
        roads: project.roads.clone(),
        objects: project.objects.clone(),
        materials,
        pads: project.pads.clone(),
        extra: project.extra_header.clone(),
    };
    let header_bytes = serde_json::to_vec(&header)
        .map_err(|e| TerraneError::Format(format!("cannot encode header: {e}")))?;

    let texture_bytes: usize = project.textures.iter().map(|t| t.pixels.len()).sum();
    let payload_len = cells * header.channels.len() * 4 + texture_bytes;
    let mut buf = Vec::with_capacity(8 + 4 + 4 + header_bytes.len() + payload_len + 4);
    buf.extend_from_slice(MAGIC);
    buf.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    buf.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(&header_bytes);
    for v in &hf.data {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    if include_maps {
        for map in [
            &hf.maps.erosion,
            &hf.maps.deposition,
            &hf.maps.flow,
            &hf.maps.wetness,
        ] {
            for v in map {
                buf.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    for mask in &project.masks {
        for v in &mask.data {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }
    if let Some(splat) = &project.splat {
        for plane in &splat.weights {
            for v in plane {
                buf.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    for tex in &project.textures {
        buf.extend_from_slice(&tex.pixels);
    }
    let checksum = crc32fast::hash(&buf);
    buf.extend_from_slice(&checksum.to_le_bytes());

    Ok(buf)
}

fn write_project(path: &Path, project: &Project) -> Result<()> {
    let buf = encode_project(project)?;
    let file = File::create(path)?;
    let mut writer = BufWriter::with_capacity(1 << 20, file);
    writer.write_all(&buf)?;
    writer.flush()?;
    Ok(())
}

/// Load a heightfield from a `.terrane` file. Versions 1 to 5 all load; an
/// embedded graph, masks, splat map, textures, albedo config, rivers, roads
/// and objects are ignored. Use [`load_project`] to keep them.
///
/// Returns clear errors for bad magic, unsupported versions, truncated data,
/// malformed headers, unknown channels and checksum mismatches.
pub fn load(path: &Path) -> Result<Heightfield> {
    load_project(path).map(|p| p.heightfield)
}

/// Load a `.terrane` project including its graph, masks, splat map, textures,
/// albedo config, rivers, roads and objects.
pub fn load_project(path: &Path) -> Result<Project> {
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    parse_project(&bytes)
}

/// Parse `.terrane` bytes into a heightfield. See [`load`].
pub fn parse(bytes: &[u8]) -> Result<Heightfield> {
    parse_project(bytes).map(|p| p.heightfield)
}

/// Parse `.terrane` bytes into a project. See [`load_project`].
pub fn parse_project(bytes: &[u8]) -> Result<Project> {
    if bytes.len() < 8 {
        return Err(TerraneError::Format(format!(
            "file is too short to be a Terrane file ({} bytes)",
            bytes.len()
        )));
    }
    if &bytes[..8] != MAGIC {
        return Err(TerraneError::Format(
            "not a Terrane file (bad magic; expected TERRANE\\0)".to_string(),
        ));
    }
    if bytes.len() < 16 {
        return Err(TerraneError::Format(
            "truncated Terrane file: missing version or header length".to_string(),
        ));
    }
    let version = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if !SUPPORTED_VERSIONS.contains(&version) {
        let hint = if version > FORMAT_VERSION {
            "this file was written by a newer Terrane"
        } else {
            "this is an older or unknown Terrane version"
        };
        return Err(TerraneError::Format(format!(
            "unsupported Terrane file version {version} (this build reads versions 1, 2, 3, 4, 5, 6 and 7; {hint})"
        )));
    }
    let header_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let header_start: usize = 16;
    let header_end = header_start
        .checked_add(header_len)
        .ok_or_else(|| TerraneError::Format("header length overflow".to_string()))?;
    if bytes.len() < header_end + 4 {
        return Err(TerraneError::Format(format!(
            "truncated Terrane file: header needs {} bytes, file has {}",
            header_len,
            bytes.len().saturating_sub(header_start)
        )));
    }
    let header: FileHeader = serde_json::from_slice(&bytes[header_start..header_end])
        .map_err(|e| TerraneError::Format(format!("malformed JSON header: {e}")))?;
    if header.format != "terrane" {
        return Err(TerraneError::Format(format!(
            "unexpected header format '{}' (expected 'terrane')",
            header.format
        )));
    }
    match (version, header.schema_version) {
        (6 | 7, Some(v)) if v == SCHEMA_VERSION => {}
        (6 | 7, Some(v)) => {
            return Err(TerraneError::Format(format!(
                "unsupported project schema version {v} (this build reads schema version {SCHEMA_VERSION})"
            )));
        }
        (6 | 7, None) => {
            return Err(TerraneError::Format(format!(
                "missing schema_version in envelope version {version} (expected {SCHEMA_VERSION})"
            )));
        }
        (_, Some(v)) => {
            return Err(TerraneError::Format(format!(
                "schema_version {v} is not valid in envelope version {version} (only versions 6 and 7 use schema_version)"
            )));
        }
        (_, None) => {}
    }
    if let Some(graph) = &header.graph {
        graph
            .validate()
            .map_err(|e| TerraneError::Format(format!("invalid node graph in header: {e}")))?;
    }
    if header.width == 0 || header.height == 0 {
        return Err(TerraneError::Format(format!(
            "invalid grid size {}x{} in header",
            header.width, header.height
        )));
    }
    let cells = header
        .width
        .checked_mul(header.height)
        .ok_or_else(|| TerraneError::Format("grid size overflow in header".to_string()))?;
    if header.channels.is_empty() || header.channels[0] != "height" {
        return Err(TerraneError::Format(
            "header channel list must start with 'height'".to_string(),
        ));
    }
    let mut seen = [false; 5];
    let mut mask_channels: Vec<(String, Vec<f32>)> = Vec::new();
    let mut splat_channels: Vec<(String, Vec<f32>)> = Vec::new();
    let mut seen_mask_channels: HashSet<String> = HashSet::new();
    let mut seen_splat_channels: HashSet<String> = HashSet::new();
    for ch in &header.channels {
        if let Some(name) = ch.strip_prefix("mask:") {
            if version < 3 {
                return Err(TerraneError::Format(format!(
                    "mask channel '{ch}' is not valid in a version {version} file"
                )));
            }
            if name.is_empty() || !seen_mask_channels.insert(name.to_string()) {
                return Err(TerraneError::Format(format!(
                    "invalid or duplicate mask channel '{ch}' in header"
                )));
            }
            continue;
        }
        if let Some(name) = ch.strip_prefix("splat:") {
            if version < 3 {
                return Err(TerraneError::Format(format!(
                    "splat channel '{ch}' is not valid in a version {version} file"
                )));
            }
            if name.is_empty() || !seen_splat_channels.insert(name.to_string()) {
                return Err(TerraneError::Format(format!(
                    "invalid or duplicate splat channel '{ch}' in header"
                )));
            }
            continue;
        }
        let pos = CHANNELS
            .iter()
            .position(|c| c == ch)
            .ok_or_else(|| TerraneError::Format(format!("unknown channel '{ch}' in header")))?;
        if seen[pos] {
            return Err(TerraneError::Format(format!(
                "duplicate channel '{ch}' in header"
            )));
        }
        seen[pos] = true;
    }
    if !seen[0] {
        return Err(TerraneError::Format(
            "payload has no height channel".to_string(),
        ));
    }
    if (seen[1] || seen[2] || seen[3] || seen[4]) && !(seen[1] && seen[2] && seen[3] && seen[4]) {
        return Err(TerraneError::Format(
            "erosion maps must be stored together (erosion, deposition, flow, wetness)".to_string(),
        ));
    }
    let mut seen_names: HashSet<&str> = HashSet::new();
    for name in &header.masks {
        if name.is_empty() || name.contains(':') || !seen_names.insert(name.as_str()) {
            return Err(TerraneError::Format(format!(
                "invalid or duplicate mask name '{name}' in header"
            )));
        }
        if !seen_mask_channels.contains(name) {
            return Err(TerraneError::Format(format!(
                "header lists mask '{name}' but payload has no 'mask:{name}' channel"
            )));
        }
    }
    for name in &seen_mask_channels {
        if !header.masks.contains(name) {
            return Err(TerraneError::Format(format!(
                "payload has 'mask:{name}' channel but header masks list does not include it"
            )));
        }
    }
    if let Some(splat) = &header.splat {
        if splat.materials.is_empty() {
            return Err(TerraneError::Format(
                "splat header needs at least one material".to_string(),
            ));
        }
        let mut seen_mat: HashSet<&str> = HashSet::new();
        for m in &splat.materials {
            if m.is_empty() || m.contains(':') || !seen_mat.insert(m.as_str()) {
                return Err(TerraneError::Format(format!(
                    "invalid or duplicate splat material '{m}' in header"
                )));
            }
            if !seen_splat_channels.contains(m) {
                return Err(TerraneError::Format(format!(
                    "header lists splat material '{m}' but payload has no 'splat:{m}' channel"
                )));
            }
        }
        for m in &seen_splat_channels {
            if !splat.materials.contains(m) {
                return Err(TerraneError::Format(format!(
                    "payload has 'splat:{m}' channel but header splat list does not include it"
                )));
            }
        }
    } else if !seen_splat_channels.is_empty() {
        return Err(TerraneError::Format(
            "payload has splat channels but header has no splat metadata".to_string(),
        ));
    }
    // Texture metadata and payload bytes (version 4).
    let mut seen_tex: HashSet<&str> = HashSet::new();
    for t in &header.textures {
        if version < 4 {
            return Err(TerraneError::Format(
                "texture metadata is not valid in a version {version} file".to_string(),
            ));
        }
        if t.name.is_empty() || t.name.contains(':') || !seen_tex.insert(t.name.as_str()) {
            return Err(TerraneError::Format(format!(
                "invalid or duplicate texture name '{}' in header",
                t.name
            )));
        }
        if t.width == 0 || t.height == 0 {
            return Err(TerraneError::Format(format!(
                "texture '{}' has invalid size {}x{}",
                t.name, t.width, t.height
            )));
        }
    }
    if version < 4 && !header.albedo.is_empty() {
        return Err(TerraneError::Format(
            "albedo config is not valid in a version 3 or older file".to_string(),
        ));
    }
    if version < 5
        && (!header.rivers.is_empty() || !header.roads.is_empty() || !header.objects.is_empty())
    {
        return Err(TerraneError::Format(format!(
            "rivers, roads and objects are not valid in a version {version} file"
        )));
    }
    validate_rivers(&header.rivers)
        .map_err(|e| TerraneError::Format(format!("invalid rivers in header: {e}")))?;
    validate_roads(&header.roads)
        .map_err(|e| TerraneError::Format(format!("invalid roads in header: {e}")))?;
    validate_objects(&header.objects)
        .map_err(|e| TerraneError::Format(format!("invalid objects in header: {e}")))?;
    validate_pads(&header.pads)
        .map_err(|e| TerraneError::Format(format!("invalid pads in header: {e}")))?;
    let texture_bytes: usize = header
        .textures
        .iter()
        .try_fold(0usize, |acc, t| {
            t.width
                .checked_mul(t.height)
                .and_then(|n| n.checked_mul(4))
                .and_then(|n| acc.checked_add(n))
        })
        .ok_or_else(|| TerraneError::Format("texture payload size overflow".to_string()))?;
    let payload_len = header
        .channels
        .len()
        .checked_mul(cells)
        .and_then(|n| n.checked_mul(4))
        .and_then(|n| n.checked_add(texture_bytes))
        .ok_or_else(|| TerraneError::Format("payload size overflow".to_string()))?;
    let payload_end = header_end
        .checked_add(payload_len)
        .ok_or_else(|| TerraneError::Format("payload size overflow".to_string()))?;
    if bytes.len() < payload_end + 4 {
        return Err(TerraneError::Format(format!(
            "truncated Terrane file: payload needs {payload_len} bytes, file has {}",
            bytes.len().saturating_sub(header_end)
        )));
    }
    if bytes.len() > payload_end + 4 {
        return Err(TerraneError::Format(format!(
            "corrupt Terrane file: {} trailing bytes after checksum",
            bytes.len() - payload_end - 4
        )));
    }
    let stored = u32::from_le_bytes([
        bytes[payload_end],
        bytes[payload_end + 1],
        bytes[payload_end + 2],
        bytes[payload_end + 3],
    ]);
    let actual = crc32fast::hash(&bytes[..payload_end]);
    if stored != actual {
        return Err(TerraneError::Format(format!(
            "checksum mismatch: file says {stored:08x}, computed {actual:08x}"
        )));
    }
    let mut data = Vec::with_capacity(cells);
    let mut maps = Maps::default();
    let mut offset = header_end;
    for ch in &header.channels {
        let mut values = Vec::with_capacity(cells);
        for _ in 0..cells {
            let v = f32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ]);
            if !v.is_finite() {
                return Err(TerraneError::Format(format!(
                    "channel '{ch}' contains a non-finite value"
                )));
            }
            values.push(v);
            offset += 4;
        }
        if let Some(name) = ch.strip_prefix("mask:") {
            mask_channels.push((name.to_string(), values));
        } else if let Some(name) = ch.strip_prefix("splat:") {
            splat_channels.push((name.to_string(), values));
        } else {
            match ch.as_str() {
                "height" => data = values,
                "erosion" => maps.erosion = values,
                "deposition" => maps.deposition = values,
                "flow" => maps.flow = values,
                "wetness" => maps.wetness = values,
                _ => unreachable!("channel list was checked above"),
            }
        }
    }
    let masks: Vec<MaskLayer> = header
        .masks
        .iter()
        .map(|name| {
            let (_, data) = mask_channels
                .iter()
                .find(|(n, _)| n == name)
                .expect("mask channels were checked above");
            MaskLayer {
                name: name.clone(),
                data: data.clone(),
            }
        })
        .collect();
    let splat = header.splat.as_ref().map(|sh| {
        let weights: Vec<Vec<f32>> = sh
            .materials
            .iter()
            .map(|m| {
                splat_channels
                    .iter()
                    .find(|(n, _)| n == m)
                    .expect("splat channels were checked above")
                    .1
                    .clone()
            })
            .collect();
        SplatMap {
            materials: sh.materials.clone(),
            weights,
        }
    });
    let mut textures = Vec::with_capacity(header.textures.len());
    for t in &header.textures {
        let len = t.width * t.height * 4;
        let pixels = bytes[offset..offset + len].to_vec();
        offset += len;
        textures.push(Texture {
            name: t.name.clone(),
            kind: t.kind,
            width: t.width,
            height: t.height,
            pixels,
        });
    }
    if !maps.is_empty() && maps.sediment.is_empty() {
        maps.sediment = sediment_map(&maps.erosion, &maps.deposition, &maps.flow, cells);
    }
    let hf = Heightfield {
        width: header.width,
        height: header.height,
        data,
        maps,
        meta: header.meta,
    };
    hf.validate()?;
    header
        .albedo
        .validate(&textures, &masks, splat.as_ref())
        .map_err(|e| TerraneError::Format(format!("invalid albedo config in header: {e}")))?;
    validate_materials(&header.materials, &textures, splat.as_ref())
        .map_err(|e| TerraneError::Format(format!("invalid material layers in header: {e}")))?;
    let mut project = Project {
        heightfield: hf,
        graph: header.graph,
        masks,
        splat,
        textures,
        albedo: header.albedo,
        rivers: header.rivers,
        roads: header.roads,
        objects: header.objects,
        materials: header.materials,
        pads: header.pads,
        extra_header: header.extra,
    };
    ensure_materials(&mut project);
    Ok(project)
}

/// Read the header only, without decoding the payload.
pub fn read_header(path: &Path) -> Result<(u32, serde_json::Value)> {
    let mut file = File::open(path)?;
    let mut prefix = [0u8; 16];
    file.read_exact(&mut prefix)
        .map_err(|_| TerraneError::Format("file is too short to be a Terrane file".to_string()))?;
    if &prefix[..8] != MAGIC {
        return Err(TerraneError::Format(
            "not a Terrane file (bad magic)".to_string(),
        ));
    }
    let version = u32::from_le_bytes([prefix[8], prefix[9], prefix[10], prefix[11]]);
    let header_len = u32::from_le_bytes([prefix[12], prefix[13], prefix[14], prefix[15]]) as usize;
    let mut header = vec![0u8; header_len];
    file.read_exact(&mut header)
        .map_err(|_| TerraneError::Format("truncated Terrane header".to_string()))?;
    let value: serde_json::Value = serde_json::from_slice(&header)
        .map_err(|e| TerraneError::Format(format!("malformed JSON header: {e}")))?;
    let _ = version;
    Ok((
        u32::from_le_bytes([prefix[8], prefix[9], prefix[10], prefix[11]]),
        value,
    ))
}

/// Result of migrating a `.terrane` file to the current stable format.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationReport {
    /// Envelope version read from the source file.
    pub from_version: u32,
    /// Project schema version read from the source file (if present).
    pub from_schema: Option<u32>,
    /// Envelope version written.
    pub to_version: u32,
    /// Project schema version written.
    pub to_schema: u32,
    /// True when the source was not already envelope 7 / schema v2.
    pub migrated: bool,
    /// Number of unknown additive header fields preserved.
    pub preserved_extra_fields: usize,
}

/// Migrate a `.terrane` file to the current stable project format.
///
/// This is one-way: v1-v5 files are read with the same strict validation as a
/// normal load, then written as envelope 7 / schema v2. With `out` omitted the
/// source file is atomically replaced (written to a sibling temporary file and
/// renamed). Already-current files are rewritten byte-for-byte in the current
/// canonical encoding and reported as `migrated: false`.
pub fn migrate_file(path: &Path, out: Option<&Path>) -> Result<MigrationReport> {
    let (version, header) = read_header(path)?;
    let from_schema = header
        .get("schema_version")
        .and_then(|v| v.as_u64())
        .and_then(|v| u32::try_from(v).ok());
    let project = load_project(path)?;
    let dest = out.unwrap_or(path);
    if out.is_none() {
        let tmp = path.with_extension("terrane.migrating");
        save_project(&tmp, &project)?;
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            TerraneError::Io(e)
        })?;
    } else {
        save_project(dest, &project)?;
    }
    Ok(MigrationReport {
        from_version: version,
        from_schema,
        to_version: FORMAT_VERSION,
        to_schema: SCHEMA_VERSION,
        migrated: version != FORMAT_VERSION || from_schema != Some(SCHEMA_VERSION),
        preserved_extra_fields: project.extra_header.len(),
    })
}
