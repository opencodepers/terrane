//! Native `.terrane` file format, version 3.
//!
//! Layout (little endian):
//! - 8 bytes magic `TERRANE\0`
//! - u32 version (`3`; versions `1` and `2` still load and rewrite as `3`)
//! - u32 header length in bytes
//! - UTF-8 JSON header, optionally with an embedded node graph, mask names
//!   and splat material names
//! - f32 payload, channels in header order (height first)
//! - u32 CRC32 of every byte before the checksum
//!
//! Version 2 added an optional `graph` field. Version 3 adds optional `masks`
//! and `splat` metadata in the JSON header and stores each mask and splat
//! weight plane as a float32 payload channel named `mask:<name>` or
//! `splat:<material>`. Files without masks or splats are byte-compatible with
//! the v2 payload layout apart from the version number.

use crate::graph::NodeGraph;
use crate::heightfield::{Heightfield, Maps, Meta};
use crate::mask::{MaskLayer, SplatMap};
use crate::{Result, TerraneError};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::Path;

/// File magic.
pub const MAGIC: &[u8; 8] = b"TERRANE\0";
/// Format version written by this build.
pub const FORMAT_VERSION: u32 = 3;
/// Format versions this build can read.
pub const SUPPORTED_VERSIONS: [u32; 3] = [1, 2, 3];
/// Extension used by Terrane files.
pub const EXTENSION: &str = "terrane";

/// Channels in their canonical payload order.
pub const CHANNELS: [&str; 5] = ["height", "erosion", "deposition", "flow", "wetness"];

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct SplatHeader {
    materials: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug)]
struct FileHeader {
    format: String,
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
}

/// A `.terrane` project: a heightfield, optional node graph, editable masks
/// and an optional splat map.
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
}

impl Project {
    /// Create a project with no graph, masks or splat map.
    pub fn new(heightfield: Heightfield) -> Self {
        Project {
            heightfield,
            graph: None,
            masks: Vec::new(),
            splat: None,
        }
    }
}

/// Save a heightfield to a `.terrane` v3 file (without a graph, masks or splat).
///
/// The write is buffered and writes one contiguous payload, so a 4096x4096
/// heightfield saves in a single pass.
pub fn save(path: &Path, hf: &Heightfield) -> Result<()> {
    save_with_graph(path, hf, None)
}

/// Save a heightfield and optional node graph as a `.terrane` v3 project.
pub fn save_with_graph(path: &Path, hf: &Heightfield, graph: Option<&NodeGraph>) -> Result<()> {
    let project = Project {
        heightfield: hf.clone(),
        graph: graph.cloned(),
        masks: Vec::new(),
        splat: None,
    };
    write_project(path, &project)
}

/// Save a project (heightfield, graph, masks and splat map) as `.terrane` v3.
pub fn save_project(path: &Path, project: &Project) -> Result<()> {
    write_project(path, project)
}

fn write_project(path: &Path, project: &Project) -> Result<()> {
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
    let header = FileHeader {
        format: "terrane".to_string(),
        width: hf.width,
        height: hf.height,
        channels,
        meta: hf.meta.clone(),
        graph: project.graph.clone(),
        masks: mask_names,
        splat: project.splat.as_ref().map(|s| SplatHeader {
            materials: s.materials.clone(),
        }),
    };
    let header_bytes = serde_json::to_vec(&header)
        .map_err(|e| TerraneError::Format(format!("cannot encode header: {e}")))?;

    let payload_len = cells * header.channels.len() * 4;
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
    let checksum = crc32fast::hash(&buf);
    buf.extend_from_slice(&checksum.to_le_bytes());

    let file = File::create(path)?;
    let mut writer = BufWriter::with_capacity(1 << 20, file);
    writer.write_all(&buf)?;
    writer.flush()?;
    Ok(())
}

/// Load a heightfield from a `.terrane` file. Versions 1, 2 and 3 all load;
/// an embedded graph, masks and splat map are ignored. Use [`load_project`]
/// to keep them.
///
/// Returns clear errors for bad magic, unsupported versions, truncated data,
/// malformed headers, unknown channels and checksum mismatches.
pub fn load(path: &Path) -> Result<Heightfield> {
    load_project(path).map(|p| p.heightfield)
}

/// Load a `.terrane` project including its graph, masks and splat map.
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
            "unsupported Terrane file version {version} (this build reads versions 1, 2 and 3; {hint})"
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
    let payload_len = header
        .channels
        .len()
        .checked_mul(cells)
        .and_then(|n| n.checked_mul(4))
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
    let hf = Heightfield {
        width: header.width,
        height: header.height,
        data,
        maps,
        meta: header.meta,
    };
    hf.validate()?;
    Ok(Project {
        heightfield: hf,
        graph: header.graph,
        masks,
        splat,
    })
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
    Ok((version, value))
}
