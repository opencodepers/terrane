//! Native `.terrane` file format, version 1.
//!
//! Layout (little endian):
//! - 8 bytes magic `TERRANE\0`
//! - u32 version (1)
//! - u32 header length in bytes
//! - UTF-8 JSON header
//! - f32 payload, channels in header order (height first)
//! - u32 CRC32 of every byte before the checksum

use crate::heightfield::{Heightfield, Maps, Meta};
use crate::{Result, TerraneError};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::Path;

/// File magic.
pub const MAGIC: &[u8; 8] = b"TERRANE\0";
/// Format version written by this build.
pub const FORMAT_VERSION: u32 = 1;
/// Extension used by Terrane files.
pub const EXTENSION: &str = "terrane";

/// Channels in their canonical payload order.
pub const CHANNELS: [&str; 5] = ["height", "erosion", "deposition", "flow", "wetness"];

#[derive(Serialize, Deserialize, Debug)]
struct FileHeader {
    format: String,
    width: usize,
    height: usize,
    channels: Vec<String>,
    meta: Meta,
}

/// Save a heightfield to a `.terrane` file.
///
/// The write is buffered and writes one contiguous payload, so a 4096x4096
/// heightfield saves in a single pass.
pub fn save(path: &Path, hf: &Heightfield) -> Result<()> {
    hf.validate()?;
    let cells = hf.cells();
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
    let header = FileHeader {
        format: "terrane".to_string(),
        width: hf.width,
        height: hf.height,
        channels,
        meta: hf.meta.clone(),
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
    let checksum = crc32fast::hash(&buf);
    buf.extend_from_slice(&checksum.to_le_bytes());

    let file = File::create(path)?;
    let mut writer = BufWriter::with_capacity(1 << 20, file);
    writer.write_all(&buf)?;
    writer.flush()?;
    Ok(())
}

/// Load a heightfield from a `.terrane` file.
///
/// Returns clear errors for bad magic, unsupported versions, truncated data,
/// malformed headers, unknown channels and checksum mismatches.
pub fn load(path: &Path) -> Result<Heightfield> {
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    parse(&bytes)
}

/// Parse `.terrane` bytes. See [`load`].
pub fn parse(bytes: &[u8]) -> Result<Heightfield> {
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
    if version != FORMAT_VERSION {
        let hint = if version > FORMAT_VERSION {
            "this file was written by a newer Terrane"
        } else {
            "this is an older or unknown Terrane version"
        };
        return Err(TerraneError::Format(format!(
            "unsupported Terrane file version {version} (this build reads version {FORMAT_VERSION}; {hint})"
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
    for ch in &header.channels {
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
        match ch.as_str() {
            "height" => data = values,
            "erosion" => maps.erosion = values,
            "deposition" => maps.deposition = values,
            "flow" => maps.flow = values,
            "wetness" => maps.wetness = values,
            _ => unreachable!("channel list was checked above"),
        }
    }
    let hf = Heightfield {
        width: header.width,
        height: header.height,
        data,
        maps,
        meta: header.meta,
    };
    hf.validate()?;
    Ok(hf)
}

/// Read the header only, without decoding the payload.
pub fn read_header(path: &Path) -> Result<(u32, serde_json::Value)> {
    let mut file = File::open(path)?;
    let mut prefix = [0u8; 16];
    file.read_exact(&mut prefix)
        .map_err(|_| TerraneError::Format("file is too short to be a Terrane file".to_string()))?;
    if &prefix[8..16] != &MAGIC[..] {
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
