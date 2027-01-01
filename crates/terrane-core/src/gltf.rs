//! glTF 2.0 / GLB import for mesh objects and whole-scene glTF export.
//!
//! Import reads POSITION and index accessors of triangle primitives from
//! `.gltf` (embedded base64 or external `.bin` buffers) and `.glb` files,
//! applies node transforms and merges everything into one embedded mesh.
//!
//! Export writes the whole project as a self-contained scene: the terrain mesh
//! (positions, normals, UVs, indices) with a PBR material (baked albedo,
//! roughness and combined normal map), every splat weight map and packed
//! splat map as named images, and every placed mesh object as its own node and
//! mesh. Both `.gltf` (data-URI buffer) and binary `.glb` are written.

use crate::heightfield::Heightfield;
use crate::maps::{colour_map, encode_rgb8_png, encode_rgba8_png, normal_map, write_rgb8};
use crate::materials::{
    bake_material_albedo, bake_material_normal, bake_material_roughness, packed_splat_maps,
    validate_materials,
};
use crate::mesh::mesh_stride;
use crate::objects::{MeshObjectKind, MAX_IMPORT_TRIANGLES, MAX_IMPORT_VERTICES};
use crate::{Project, Result, TerraneError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::path::Path;

/// Summary of a glTF/GLB export.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct GltfExportReport {
    /// `gltf` or `glb`.
    pub format: String,
    /// Terrain mesh vertex count.
    pub terrain_vertices: usize,
    /// Terrain mesh triangle count.
    pub terrain_triangles: usize,
    /// Placed mesh objects exported.
    pub objects: usize,
    /// Embedded images (material maps and splat maps).
    pub images: usize,
    /// glTF materials.
    pub materials: usize,
    /// Splat weight layers embedded.
    pub splat_layers: usize,
    /// Size of the written file in bytes.
    pub bytes: u64,
}

// ---------------------------------------------------------------------------
// Base64
// ---------------------------------------------------------------------------

fn b64_table() -> &'static [u8; 64] {
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
}

fn base64_encode(data: &[u8]) -> String {
    let table = b64_table();
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(table[((n >> 18) & 63) as usize] as char);
        out.push(table[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            table[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            table[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn base64_decode(text: &str) -> Result<Vec<u8>> {
    let mut values = Vec::with_capacity(text.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for c in text.bytes() {
        if c.is_ascii_whitespace() {
            continue;
        }
        if c == b'=' {
            break;
        }
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            other => {
                return Err(TerraneError::Invalid(format!(
                    "invalid base64 character '{}' in glTF data URI",
                    other as char
                )))
            }
        };
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            values.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(values)
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

/// Load a `.gltf` or `.glb` file as an imported mesh object.
pub fn load_gltf_file(path: &Path) -> Result<MeshObjectKind> {
    let bytes = std::fs::read(path)?;
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    if bytes.len() >= 4 && &bytes[..4] == b"glTF" {
        parse_glb(&bytes, base)
    } else {
        let text = String::from_utf8(bytes).map_err(|_| {
            TerraneError::Invalid(
                "glTF file is not valid UTF-8 JSON or a GLB container".to_string(),
            )
        })?;
        parse_gltf(&text, base, None)
    }
}

/// Parse a binary GLB container, reading any external buffers and images
/// through `loader`.
pub fn parse_glb_with_loader<F>(bytes: &[u8], loader: F) -> Result<MeshObjectKind>
where
    F: FnMut(&str) -> Result<Vec<u8>>,
{
    let (text, bin) = glb_parts(bytes)?;
    parse_gltf_with_loader(&text, bin, loader)
}

/// Parse a binary GLB container relative to `base_dir` on disk.
pub fn parse_glb(bytes: &[u8], base_dir: &Path) -> Result<MeshObjectKind> {
    let base = base_dir.to_path_buf();
    parse_glb_with_loader(bytes, |uri| {
        let path = base.join(uri);
        std::fs::read(&path)
            .map_err(|e| TerraneError::Invalid(format!("cannot read '{}': {e}", path.display())))
    })
}

fn glb_parts(bytes: &[u8]) -> Result<(String, Option<&[u8]>)> {
    if bytes.len() < 20 || &bytes[..4] != b"glTF" {
        return Err(TerraneError::Invalid(
            "not a GLB file (bad magic; expected glTF)".to_string(),
        ));
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    if version != 2 {
        return Err(TerraneError::Invalid(format!(
            "unsupported GLB version {version} (only glTF 2.0 is supported)"
        )));
    }
    let declared = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if declared != bytes.len() {
        return Err(TerraneError::Invalid(format!(
            "GLB length mismatch: header says {declared} bytes, file has {}",
            bytes.len()
        )));
    }
    let mut offset = 12usize;
    let mut json_text: Option<String> = None;
    let mut bin: Option<&[u8]> = None;
    while offset + 8 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        let kind = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap());
        let start = offset + 8;
        let end = start
            .checked_add(len)
            .ok_or_else(|| TerraneError::Invalid("GLB chunk length overflow".to_string()))?;
        if end > bytes.len() {
            return Err(TerraneError::Invalid("GLB chunk is truncated".to_string()));
        }
        match kind {
            0x4E4F534A => {
                let text = std::str::from_utf8(&bytes[start..end]).map_err(|_| {
                    TerraneError::Invalid("GLB JSON chunk is not valid UTF-8".to_string())
                })?;
                json_text = Some(text.to_string());
            }
            0x004E4942 => bin = Some(&bytes[start..end]),
            _ => {}
        }
        offset = end + ((4 - (len % 4)) % 4);
    }
    let text =
        json_text.ok_or_else(|| TerraneError::Invalid("GLB file has no JSON chunk".to_string()))?;
    Ok((text, bin))
}

fn gltf_number(v: &Value, key: &str, what: &str) -> Result<usize> {
    v.get(key)
        .and_then(|x| x.as_u64())
        .map(|x| x as usize)
        .ok_or_else(|| TerraneError::Invalid(format!("{what} is missing '{key}'")))
}

fn identity() -> [f32; 16] {
    [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

fn mul4(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            out[col * 4 + row] = sum;
        }
    }
    out
}

fn apply4(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    let x = m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12];
    let y = m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13];
    let z = m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14];
    [x, y, z]
}

fn node_matrix(node: &Map<String, Value>) -> Result<[f32; 16]> {
    if let Some(m) = node.get("matrix").and_then(|v| v.as_array()) {
        if m.len() != 16 {
            return Err(TerraneError::Invalid(
                "glTF node matrix must have 16 values".to_string(),
            ));
        }
        let mut out = [0.0f32; 16];
        for (i, v) in m.iter().enumerate() {
            out[i] = v.as_f64().ok_or_else(|| {
                TerraneError::Invalid("glTF node matrix value is not a number".to_string())
            })? as f32;
        }
        return Ok(out);
    }
    let t = node
        .get("translation")
        .and_then(|v| v.as_array())
        .map(|a| -> Result<[f32; 3]> {
            Ok([
                a.first().and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                a.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                a.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
            ])
        })
        .transpose()?
        .unwrap_or([0.0; 3]);
    let r = node
        .get("rotation")
        .and_then(|v| v.as_array())
        .map(|a| {
            [
                a.first().and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                a.get(1).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                a.get(2).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32,
                a.get(3).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
            ]
        })
        .unwrap_or([0.0, 0.0, 0.0, 1.0]);
    let s = node
        .get("scale")
        .and_then(|v| v.as_array())
        .map(|a| {
            [
                a.first().and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                a.get(1).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                a.get(2).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
            ]
        })
        .unwrap_or([1.0; 3]);
    let (x, y, z, w) = (r[0], r[1], r[2], r[3]);
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, xz, yz) = (x * y, x * z, y * z);
    let (wx, wy, wz) = (w * x, w * y, w * z);
    let rot = [
        1.0 - 2.0 * (yy + zz),
        2.0 * (xy + wz),
        2.0 * (xz - wy),
        0.0,
        2.0 * (xy - wz),
        1.0 - 2.0 * (xx + zz),
        2.0 * (yz + wx),
        0.0,
        2.0 * (xz + wy),
        2.0 * (yz - wx),
        1.0 - 2.0 * (xx + yy),
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    let scale = [
        s[0], 0.0, 0.0, 0.0, 0.0, s[1], 0.0, 0.0, 0.0, 0.0, s[2], 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let mut trans = identity();
    trans[12] = t[0];
    trans[13] = t[1];
    trans[14] = t[2];
    Ok(mul4(&trans, &mul4(&rot, &scale)))
}

/// Validate a relative URI inside a glTF file. Absolute paths, backslashes
/// and `..` traversal are refused; the URI is always resolved inside the
/// picked folder, ZIP or the desktop file's directory.
pub fn safe_gltf_uri(uri: &str) -> Result<String> {
    if uri.is_empty() {
        return Err(TerraneError::Invalid(
            "glTF external URI is empty".to_string(),
        ));
    }
    if uri.contains('\\') || uri.starts_with('/') || uri.contains(':') {
        return Err(TerraneError::Invalid(format!(
            "glTF external URI '{uri}' must be a relative path without a drive or scheme"
        )));
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in uri.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                return Err(TerraneError::Invalid(format!(
                    "glTF external URI '{uri}' contains path traversal ('..') and is refused"
                )))
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return Err(TerraneError::Invalid(format!(
            "glTF external URI '{uri}' does not name a file"
        )));
    }
    Ok(parts.join("/"))
}

fn decode_data_uri(uri: &str, what: &str) -> Result<Vec<u8>> {
    let comma = uri
        .find(',')
        .ok_or_else(|| TerraneError::Invalid(format!("{what} has a malformed data URI")))?;
    let meta = &uri[..comma];
    let payload = &uri[comma + 1..];
    if meta.contains(";base64") {
        base64_decode(payload)
    } else {
        Ok(payload.replace("%20", " ").into_bytes())
    }
}

fn validate_image_bytes(i: usize, uri: &str, data: &[u8], mime: Option<&str>) -> Result<()> {
    let is_png = data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let is_jpeg = data.starts_with(&[0xFF, 0xD8, 0xFF]);
    let is_webp = data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP";
    if !(is_png || is_jpeg || is_webp) {
        return Err(TerraneError::Invalid(format!(
            "glTF image {i} '{uri}' is not a PNG, JPEG or WebP image"
        )));
    }
    if let Some(mime) = mime {
        let ok = match mime {
            "image/png" => is_png,
            "image/jpeg" => is_jpeg,
            "image/webp" => is_webp,
            _ => true,
        };
        if !ok {
            return Err(TerraneError::Invalid(format!(
                "glTF image {i} '{uri}' does not match its mimeType '{mime}'"
            )));
        }
    }
    Ok(())
}

/// Parse glTF 2.0 JSON text, reading external buffers and images through
/// `loader`. The loader receives the validated relative URI and must return
/// the file bytes (or a clear error when the file is missing).
pub fn parse_gltf_with_loader<F>(
    text: &str,
    glb_bin: Option<&[u8]>,
    mut loader: F,
) -> Result<MeshObjectKind>
where
    F: FnMut(&str) -> Result<Vec<u8>>,
{
    let root: Value = serde_json::from_str(text)
        .map_err(|e| TerraneError::Invalid(format!("invalid glTF JSON: {e}")))?;
    let asset_version = root
        .get("asset")
        .and_then(|a| a.get("version"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| TerraneError::Invalid("glTF is missing asset.version".to_string()))?;
    if !asset_version.starts_with("2.") {
        return Err(TerraneError::Invalid(format!(
            "unsupported glTF asset version '{asset_version}' (only 2.x is supported)"
        )));
    }
    let empty = Vec::new();
    // Validate and read every external or embedded image referenced by the
    // scene. Imported materials stay ignored, but external images must exist
    // and be real image files so a broken multi-file scene is refused clearly.
    if let Some(images) = root.get("images").and_then(|v| v.as_array()) {
        for (i, image) in images.iter().enumerate() {
            let mime = image.get("mimeType").and_then(|v| v.as_str());
            match image.get("uri").and_then(|v| v.as_str()) {
                Some(uri) if uri.starts_with("data:") => {
                    let data = decode_data_uri(uri, &format!("glTF image {i}"))?;
                    validate_image_bytes(i, "data URI", &data, mime)?;
                }
                Some(uri) => {
                    let rel = safe_gltf_uri(uri)?;
                    let data = loader(&rel).map_err(|e| {
                        TerraneError::Invalid(format!("cannot read glTF image {i} '{uri}': {e}"))
                    })?;
                    if data.len() > 64 << 20 {
                        return Err(TerraneError::Invalid(format!(
                            "glTF image {i} '{uri}' is too large ({} bytes; maximum 64 MiB)",
                            data.len()
                        )));
                    }
                    validate_image_bytes(i, uri, &data, mime)?;
                }
                None => {
                    let view = gltf_number(image, "bufferView", &format!("glTF image {i}"))?;
                    let views = root
                        .get("bufferViews")
                        .and_then(|v| v.as_array())
                        .ok_or_else(|| {
                            TerraneError::Invalid(format!(
                                "glTF image {i} references bufferView {view} but the file has no bufferViews"
                            ))
                        })?;
                    if view >= views.len() {
                        return Err(TerraneError::Invalid(format!(
                            "glTF image {i} references missing bufferView {view}"
                        )));
                    }
                }
            }
        }
    }
    let buffers_json = root
        .get("buffers")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    let mut buffers: Vec<Vec<u8>> = Vec::with_capacity(buffers_json.len());
    for (i, b) in buffers_json.iter().enumerate() {
        let uri = b.get("uri").and_then(|v| v.as_str());
        let byte_len = gltf_number(b, "byteLength", &format!("glTF buffer {i}"))?;
        let data = match uri {
            Some(uri) if uri.starts_with("data:") => {
                decode_data_uri(uri, &format!("glTF buffer {i}"))?
            }
            Some(uri) if !uri.is_empty() => {
                let rel = safe_gltf_uri(uri)?;
                loader(&rel).map_err(|e| {
                    TerraneError::Invalid(format!("cannot read glTF buffer {i} '{uri}': {e}"))
                })?
            }
            _ => {
                if i == 0 {
                    glb_bin.map(|b| b.to_vec()).ok_or_else(|| {
                        TerraneError::Invalid(
                            "glTF buffer 0 has no URI and no GLB binary chunk".to_string(),
                        )
                    })?
                } else {
                    return Err(TerraneError::Invalid(format!(
                        "glTF buffer {i} has no URI and no binary chunk"
                    )));
                }
            }
        };
        if data.len() > 256 << 20 {
            return Err(TerraneError::Invalid(format!(
                "glTF buffer {i} is too large ({} bytes; maximum 256 MiB)",
                data.len()
            )));
        }
        if data.len() < byte_len {
            return Err(TerraneError::Invalid(format!(
                "glTF buffer {i} is truncated: {} bytes, expected {byte_len}",
                data.len()
            )));
        }
        buffers.push(data);
    }
    parse_gltf_body(&root, buffers)
}

/// Parse glTF 2.0 JSON text. `glb_bin` is the GLB binary chunk when the JSON
/// came from a `.glb` file. External buffers and images are read relative to
/// `base_dir` on disk.
pub fn parse_gltf(text: &str, base_dir: &Path, glb_bin: Option<&[u8]>) -> Result<MeshObjectKind> {
    let base = base_dir.to_path_buf();
    parse_gltf_with_loader(text, glb_bin, |uri| {
        let path = base.join(uri);
        std::fs::read(&path)
            .map_err(|e| TerraneError::Invalid(format!("cannot read '{}': {e}", path.display())))
    })
}

fn parse_gltf_body(root: &Value, buffers: Vec<Vec<u8>>) -> Result<MeshObjectKind> {
    let empty: Vec<Value> = Vec::new();
    let views_json = root
        .get("bufferViews")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    let accessors_json = root
        .get("accessors")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty);
    // (buffer, byte_offset, byte_length, byte_stride)
    let mut views: Vec<(usize, usize, usize, usize)> = Vec::with_capacity(views_json.len());
    for (i, v) in views_json.iter().enumerate() {
        let buffer = gltf_number(v, "buffer", &format!("glTF bufferView {i}"))?;
        let offset = v.get("byteOffset").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
        let length = gltf_number(v, "byteLength", &format!("glTF bufferView {i}"))?;
        let stride = v.get("byteStride").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
        if buffer >= buffers.len() {
            return Err(TerraneError::Invalid(format!(
                "glTF bufferView {i} references missing buffer {buffer}"
            )));
        }
        if offset
            .checked_add(length)
            .map(|e| e > buffers[buffer].len())
            .unwrap_or(true)
        {
            return Err(TerraneError::Invalid(format!(
                "glTF bufferView {i} reads past the end of buffer {buffer}"
            )));
        }
        views.push((buffer, offset, length, stride));
    }
    type AccessorSlice<'a> = (&'a [u8], usize, usize, usize, usize, &'a Value);
    let accessor_slice = |acc_idx: usize, what: &str| -> Result<AccessorSlice> {
        let acc = accessors_json.get(acc_idx).ok_or_else(|| {
            TerraneError::Invalid(format!("{what} references missing accessor {acc_idx}"))
        })?;
        let view_idx = gltf_number(acc, "bufferView", &format!("{what} accessor"))?;
        let (buffer, voff, vlen, stride) = *views.get(view_idx).ok_or_else(|| {
            TerraneError::Invalid(format!(
                "{what} accessor {acc_idx} references missing bufferView {view_idx}"
            ))
        })?;
        let count = gltf_number(acc, "count", &format!("{what} accessor"))?;
        let comp_type = gltf_number(acc, "componentType", &format!("{what} accessor"))?;
        let acc_off = acc.get("byteOffset").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
        if acc_off > vlen {
            return Err(TerraneError::Invalid(format!(
                "{what} accessor {acc_idx} offset is outside its bufferView"
            )));
        }
        let slice = &buffers[buffer][voff..voff + vlen];
        Ok((slice, acc_off, count, comp_type, stride, acc))
    };
    let empty_vec = Vec::new();
    let meshes_json = root
        .get("meshes")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty_vec);
    let nodes_json = root
        .get("nodes")
        .and_then(|v| v.as_array())
        .unwrap_or(&empty_vec);

    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();

    let mut add_mesh = |mesh_idx: usize, world: &[f32; 16]| -> Result<()> {
        let mesh = meshes_json.get(mesh_idx).ok_or_else(|| {
            TerraneError::Invalid(format!("glTF node references missing mesh {mesh_idx}"))
        })?;
        let prims = mesh
            .get("primitives")
            .and_then(|v| v.as_array())
            .ok_or_else(|| {
                TerraneError::Invalid(format!("glTF mesh {mesh_idx} has no primitives"))
            })?;
        for (pi, prim) in prims.iter().enumerate() {
            let what = format!("glTF mesh {mesh_idx} primitive {pi}");
            let mode = prim.get("mode").and_then(|v| v.as_u64()).unwrap_or(4);
            if mode != 4 {
                return Err(TerraneError::Invalid(format!(
                    "{what} uses primitive mode {mode}; only triangles (mode 4) are supported"
                )));
            }
            let pos_idx = prim
                .get("attributes")
                .and_then(|a| a.get("POSITION"))
                .and_then(|v| v.as_u64())
                .ok_or_else(|| TerraneError::Invalid(format!("{what} has no POSITION attribute")))?
                as usize;
            let (pslice, poff, pcount, ptype, pstride, pacc) = accessor_slice(pos_idx, &what)?;
            if ptype != 5126 {
                return Err(TerraneError::Invalid(format!(
                    "{what} POSITION must be float32 (componentType 5126)"
                )));
            }
            if pacc.get("type").and_then(|v| v.as_str()) != Some("VEC3") {
                return Err(TerraneError::Invalid(format!(
                    "{what} POSITION must be VEC3"
                )));
            }
            if pacc.get("sparse").is_some() {
                return Err(TerraneError::Invalid(format!(
                    "{what} uses a sparse POSITION accessor, which is not supported"
                )));
            }
            if vertices.len() + pcount > MAX_IMPORT_VERTICES {
                return Err(TerraneError::Invalid(format!(
                    "glTF mesh has too many vertices (maximum {MAX_IMPORT_VERTICES})"
                )));
            }
            let stride = if pstride > 0 { pstride } else { 12 };
            if stride < 12 {
                return Err(TerraneError::Invalid(format!(
                    "{what} POSITION byteStride {stride} is too small"
                )));
            }
            let base = vertices.len() as u32;
            for i in 0..pcount {
                let o = poff + i * stride;
                if o + 12 > pslice.len() {
                    return Err(TerraneError::Invalid(format!(
                        "{what} POSITION reads past the end of its bufferView"
                    )));
                }
                let p = [
                    f32::from_le_bytes(pslice[o..o + 4].try_into().unwrap()),
                    f32::from_le_bytes(pslice[o + 4..o + 8].try_into().unwrap()),
                    f32::from_le_bytes(pslice[o + 8..o + 12].try_into().unwrap()),
                ];
                if p.iter().any(|c| !c.is_finite()) {
                    return Err(TerraneError::Invalid(format!(
                        "{what} has a non-finite vertex"
                    )));
                }
                vertices.push(apply4(world, p));
            }
            let mut local_indices: Vec<u32> = Vec::new();
            if let Some(idx) = prim.get("indices").and_then(|v| v.as_u64()) {
                let (islice, ioff, icount, itype, istride, iacc) =
                    accessor_slice(idx as usize, &what)?;
                if iacc.get("type").and_then(|v| v.as_str()) != Some("SCALAR") {
                    return Err(TerraneError::Invalid(format!(
                        "{what} indices must be SCALAR"
                    )));
                }
                let elem = match itype {
                    5121 => 1usize,
                    5123 => 2,
                    5125 => 4,
                    other => {
                        return Err(TerraneError::Invalid(format!(
                            "{what} indices have unsupported componentType {other}"
                        )))
                    }
                };
                let stride = if istride > 0 { istride } else { elem };
                for i in 0..icount {
                    let o = ioff + i * stride;
                    if o + elem > islice.len() {
                        return Err(TerraneError::Invalid(format!(
                            "{what} indices read past the end of their bufferView"
                        )));
                    }
                    let v = match elem {
                        1 => islice[o] as u32,
                        2 => u16::from_le_bytes(islice[o..o + 2].try_into().unwrap()) as u32,
                        _ => u32::from_le_bytes(islice[o..o + 4].try_into().unwrap()),
                    };
                    local_indices.push(v);
                }
            } else {
                local_indices.extend(0..pcount as u32);
            }
            if local_indices.len() % 3 != 0 {
                return Err(TerraneError::Invalid(format!(
                    "{what} index count {} is not a multiple of 3",
                    local_indices.len()
                )));
            }
            if triangles.len() + local_indices.len() / 3 > MAX_IMPORT_TRIANGLES {
                return Err(TerraneError::Invalid(format!(
                    "glTF mesh has too many triangles (maximum {MAX_IMPORT_TRIANGLES})"
                )));
            }
            for tri in local_indices.chunks_exact(3) {
                for &idx in tri {
                    if idx as usize >= pcount {
                        return Err(TerraneError::Invalid(format!(
                            "{what} index {idx} is outside POSITION count {pcount}"
                        )));
                    }
                }
                triangles.push([base + tri[0], base + tri[1], base + tri[2]]);
            }
        }
        Ok(())
    };

    // Build the node forest and traverse from scene roots (or all root nodes).
    let mut has_parent: HashSet<usize> = HashSet::new();
    for n in nodes_json {
        if let Some(children) = n.get("children").and_then(|v| v.as_array()) {
            for c in children {
                if let Some(i) = c.as_u64() {
                    has_parent.insert(i as usize);
                }
            }
        }
    }
    let mut roots: Vec<usize> = Vec::new();
    if let Some(scene_idx) = root.get("scene").and_then(|v| v.as_u64()) {
        if let Some(nodes) = root
            .get("scenes")
            .and_then(|s| s.as_array())
            .and_then(|s| s.get(scene_idx as usize))
            .and_then(|s| s.get("nodes"))
            .and_then(|n| n.as_array())
        {
            roots.extend(nodes.iter().filter_map(|v| v.as_u64()).map(|v| v as usize));
        }
    } else if let Some(nodes) = root
        .get("scenes")
        .and_then(|s| s.as_array())
        .and_then(|s| s.first())
        .and_then(|s| s.get("nodes"))
        .and_then(|n| n.as_array())
    {
        roots.extend(nodes.iter().filter_map(|v| v.as_u64()).map(|v| v as usize));
    }
    if roots.is_empty() {
        roots.extend((0..nodes_json.len()).filter(|i| !has_parent.contains(i)));
    }
    fn visit(
        node_idx: usize,
        parent: &[f32; 16],
        nodes: &[Value],
        add_mesh: &mut dyn FnMut(usize, &[f32; 16]) -> Result<()>,
        depth: usize,
    ) -> Result<()> {
        if depth > 64 {
            return Err(TerraneError::Invalid(
                "glTF node hierarchy is too deep or contains a cycle".to_string(),
            ));
        }
        let node = nodes
            .get(node_idx)
            .and_then(|n| n.as_object())
            .ok_or_else(|| {
                TerraneError::Invalid(format!("glTF scene references missing node {node_idx}"))
            })?;
        let local = node_matrix(node)?;
        let world = mul4(parent, &local);
        if let Some(mesh_idx) = node.get("mesh").and_then(|v| v.as_u64()) {
            add_mesh(mesh_idx as usize, &world)?;
        }
        if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
            for c in children {
                if let Some(ci) = c.as_u64() {
                    visit(ci as usize, &world, nodes, add_mesh, depth + 1)?;
                }
            }
        }
        Ok(())
    }
    for r in roots {
        visit(r, &identity(), nodes_json, &mut add_mesh, 0)?;
    }
    if triangles.is_empty() {
        return Err(TerraneError::Invalid(
            "glTF file has no triangle geometry to import".to_string(),
        ));
    }
    let kind = MeshObjectKind::Gltf {
        vertices,
        triangles,
    };
    kind.validate()?;
    Ok(kind)
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

struct BufferBuilder {
    bytes: Vec<u8>,
    views: Vec<Value>,
}

impl BufferBuilder {
    fn new() -> Self {
        BufferBuilder {
            bytes: Vec::new(),
            views: Vec::new(),
        }
    }

    fn align(&mut self) {
        while self.bytes.len() % 4 != 0 {
            self.bytes.push(0);
        }
    }

    fn add_view(&mut self, data: &[u8], target: Option<u32>) -> usize {
        self.align();
        let offset = self.bytes.len();
        self.bytes.extend_from_slice(data);
        let mut view = json!({
            "buffer": 0,
            "byteOffset": offset,
            "byteLength": data.len(),
        });
        if let Some(t) = target {
            view["target"] = json!(t);
        }
        self.views.push(view);
        self.views.len() - 1
    }
}

fn f32_bytes(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out
}

fn u32_bytes(v: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out
}

fn min_max(v: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in v {
        for c in 0..3 {
            lo[c] = lo[c].min(p[c]);
            hi[c] = hi[c].max(p[c]);
        }
    }
    if v.is_empty() {
        ([0.0; 3], [0.0; 3])
    } else {
        (lo, hi)
    }
}

fn vertex_normals(vertices: &[[f32; 3]], triangles: &[[u32; 3]]) -> Vec<[f32; 3]> {
    let mut normals = vec![[0.0f32; 3]; vertices.len()];
    for t in triangles {
        let a = vertices[t[0] as usize];
        let b = vertices[t[1] as usize];
        let c = vertices[t[2] as usize];
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        for &idx in t {
            let slot = &mut normals[idx as usize];
            slot[0] += n[0];
            slot[1] += n[1];
            slot[2] += n[2];
        }
    }
    for n in &mut normals {
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len > 1e-12 {
            n[0] /= len;
            n[1] /= len;
            n[2] /= len;
        } else {
            *n = [0.0, 1.0, 0.0];
        }
    }
    normals
}

/// Build the terrain mesh in renderer/world coordinates with the given vertex
/// stride: X east and Z south span `-world/2..world/2`, Y is height in metres.
#[allow(clippy::type_complexity)]
fn terrain_mesh(
    hf: &Heightfield,
    stride: usize,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<u32>) {
    let stride = stride.max(1);
    let w = hf.width;
    let h = hf.height;
    let mut cols: Vec<usize> = (0..w).step_by(stride).collect();
    if *cols.last().unwrap() != w - 1 {
        cols.push(w - 1);
    }
    let mut rows: Vec<usize> = (0..h).step_by(stride).collect();
    if *rows.last().unwrap() != h - 1 {
        rows.push(h - 1);
    }
    let world = hf.meta.world_size_m;
    let hs = hf.meta.height_scale_m;
    let cell_x = world / (w - 1).max(1) as f32;
    let cell_z = world / (h - 1).max(1) as f32;
    let mut positions = Vec::with_capacity(cols.len() * rows.len());
    let mut normals = Vec::with_capacity(cols.len() * rows.len());
    let mut uvs = Vec::with_capacity(cols.len() * rows.len());
    for &y in &rows {
        for &x in &cols {
            let px = x as f32 * cell_x - world * 0.5;
            let pz = y as f32 * cell_z - world * 0.5;
            let py = hf.get(x, y) * hs;
            positions.push([px, py, pz]);
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let ym = y.saturating_sub(1);
            let yp = (y + 1).min(h - 1);
            let dhdx =
                (hf.get(xp, y) - hf.get(xm, y)) * hs / (((xp - xm) as f32) * cell_x).max(1e-6);
            let dhdz =
                (hf.get(x, yp) - hf.get(x, ym)) * hs / (((yp - ym) as f32) * cell_z).max(1e-6);
            let len = (dhdx * dhdx + 1.0 + dhdz * dhdz).sqrt();
            normals.push([-dhdx / len, 1.0 / len, -dhdz / len]);
            uvs.push([
                x as f32 / (w - 1).max(1) as f32,
                y as f32 / (h - 1).max(1) as f32,
            ]);
        }
    }
    let nc = cols.len() as u32;
    let mut indices = Vec::with_capacity((cols.len() - 1) * (rows.len() - 1) * 6);
    for ry in 0..rows.len() - 1 {
        for cx in 0..cols.len() - 1 {
            let a = ry as u32 * nc + cx as u32;
            let b = a + 1;
            let c = a + nc;
            let d = c + 1;
            // Counter-clockwise seen from above (+Y) for a right-handed frame.
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    (positions, normals, uvs, indices)
}

fn add_mesh_to(
    bb: &mut BufferBuilder,
    accessors: &mut Vec<Value>,
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    indices: &[u32],
) -> Value {
    let mut add_accessor =
        |data: &[u8], component: u32, count: usize, ty: &str, target: u32, bounds: bool| -> usize {
            let view = bb.add_view(data, Some(target));
            let mut acc = json!({
                "bufferView": view,
                "componentType": component,
                "count": count,
                "type": ty,
            });
            if bounds {
                let (lo, hi) = min_max(positions);
                acc["min"] = json!(lo);
                acc["max"] = json!(hi);
            }
            accessors.push(acc);
            accessors.len() - 1
        };
    let pos_flat: Vec<f32> = positions.iter().flat_map(|p| p.iter().copied()).collect();
    let nrm_flat: Vec<f32> = normals.iter().flat_map(|p| p.iter().copied()).collect();
    let uv_flat: Vec<f32> = uvs.iter().flat_map(|p| p.iter().copied()).collect();
    let pos = add_accessor(
        &f32_bytes(&pos_flat),
        5126,
        positions.len(),
        "VEC3",
        34962,
        true,
    );
    let nrm = add_accessor(
        &f32_bytes(&nrm_flat),
        5126,
        normals.len(),
        "VEC3",
        34962,
        false,
    );
    let uv = add_accessor(&f32_bytes(&uv_flat), 5126, uvs.len(), "VEC2", 34962, false);
    let idx = add_accessor(
        &u32_bytes(indices),
        5125,
        indices.len(),
        "SCALAR",
        34963,
        false,
    );
    json!({
        "attributes": { "POSITION": pos, "NORMAL": nrm, "TEXCOORD_0": uv },
        "indices": idx,
        "mode": 4,
    })
}

fn rgba_from_gray(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 4);
    for &v in data {
        out.extend_from_slice(&[v, v, v, 255]);
    }
    out
}

/// Export the whole project as glTF or GLB. `glb = true` writes a binary
/// `.glb`; otherwise a self-contained `.gltf` with a base64 data-URI buffer.
pub fn export_scene(
    project: &Project,
    path: &Path,
    stride: usize,
    glb: bool,
) -> Result<GltfExportReport> {
    let (bytes, report) = export_scene_bytes(project, stride, glb)?;
    std::fs::write(path, &bytes)?;
    Ok(report)
}

/// Export the whole project as glTF (`glb = false`, self-contained JSON with a
/// base64 data-URI buffer) or GLB (`glb = true`) bytes in memory, with the
/// same validation, mesh, material maps and extras as [`export_scene`].
pub fn export_scene_bytes(
    project: &Project,
    stride: usize,
    glb: bool,
) -> Result<(Vec<u8>, GltfExportReport)> {
    let hf = &project.heightfield;
    hf.validate()?;
    for o in &project.objects {
        o.validate()?;
    }
    let cells = hf.cells();
    if let Some(splat) = &project.splat {
        splat.validate(cells)?;
        validate_materials(&project.materials, &project.textures, Some(splat))?;
    }
    let stride = if stride == 0 {
        mesh_stride(hf.width, hf.height, 512)
    } else {
        stride.max(1)
    };
    let (t_pos, t_nrm, t_uv, t_idx) = terrain_mesh(hf, stride);
    let mut bb = BufferBuilder::new();
    let mut accessors: Vec<Value> = Vec::new();
    let mut images: Vec<Value> = Vec::new();
    let mut textures: Vec<Value> = Vec::new();
    let mut push_image = |bb: &mut BufferBuilder, name: &str, png: Vec<u8>| -> (usize, usize) {
        let view = bb.add_view(&png, None);
        images.push(json!({
            "name": name,
            "mimeType": "image/png",
            "bufferView": view,
        }));
        textures.push(json!({
            "name": name,
            "source": images.len() - 1,
            "sampler": 0,
        }));
        (images.len() - 1, textures.len() - 1)
    };

    // Material maps for the terrain.
    let (albedo_rgb, roughness, normal_rgb) = if project.materials.len()
        == project
            .splat
            .as_ref()
            .map(|s| s.materials.len())
            .unwrap_or(0)
        && project.splat.is_some()
    {
        let splat = project.splat.as_ref().unwrap();
        (
            bake_material_albedo(hf, &project.materials, splat, &project.textures)?,
            bake_material_roughness(hf, &project.materials, splat, &project.textures)?,
            bake_material_normal(hf, &project.materials, splat, &project.textures)?,
        )
    } else {
        let albedo = colour_map(hf)?;
        let normal = normal_map(hf, 1.0)?;
        (albedo, vec![0.8f32; cells], normal)
    };
    let albedo_png = encode_rgb8_png(hf.width, hf.height, &albedo_rgb)?;
    let (_, albedo_tex) = push_image(&mut bb, "terrain-albedo", albedo_png);
    // glTF metallic-roughness: G = roughness, B = metallic (0). R and A unused.
    let rough_rgba: Vec<u8> = roughness
        .iter()
        .flat_map(|r| {
            let g = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
            [255u8, g, 0u8, 255u8]
        })
        .collect();
    let rough_png = encode_rgba8_png(hf.width, hf.height, &rough_rgba)?;
    let (_, rough_tex) = push_image(&mut bb, "terrain-roughness", rough_png);
    let normal_png = encode_rgb8_png(hf.width, hf.height, &normal_rgb)?;
    let (_, normal_tex) = push_image(&mut bb, "terrain-normal", normal_png);

    let mut splat_refs: Vec<Value> = Vec::new();
    let mut packed_refs: Vec<Value> = Vec::new();
    let mut splat_layers = 0usize;
    if let Some(splat) = &project.splat {
        splat_layers = splat.materials.len();
        for name in &splat.materials {
            let plane = splat.plane_u8(name)?;
            let png = encode_rgba8_png(hf.width, hf.height, &rgba_from_gray(&plane))?;
            let (image, tex) = push_image(&mut bb, &format!("splat-{name}"), png);
            splat_refs.push(json!({
                "material": name,
                "image": image,
                "texture": tex,
            }));
        }
        for packed in packed_splat_maps(splat, cells)? {
            let png = encode_rgba8_png(hf.width, hf.height, &packed.rgba)?;
            let (image, tex) = push_image(&mut bb, &format!("splat-packed-{}", packed.index), png);
            let layers: Vec<String> = packed
                .layers
                .iter()
                .map(|l| l.clone().unwrap_or_default())
                .collect();
            packed_refs.push(json!({
                "index": packed.index,
                "layers": layers,
                "image": image,
                "texture": tex,
            }));
        }
    }

    // Terrain mesh and object meshes.
    let terrain_prim = add_mesh_to(&mut bb, &mut accessors, &t_pos, &t_nrm, &t_uv, &t_idx);
    let mut meshes: Vec<Value> = vec![json!({
        "name": "terrain",
        "primitives": [terrain_prim],
    })];
    let mut nodes: Vec<Value> = vec![json!({ "name": "terrain", "mesh": 0 })];
    let mut object_count = 0usize;
    for object in &project.objects {
        let wm = object.render_mesh(hf)?;
        if wm.triangles.is_empty() {
            continue;
        }
        let normals = vertex_normals(&wm.vertices, &wm.triangles);
        let world = hf.meta.world_size_m.max(1.0);
        let uvs: Vec<[f32; 2]> = wm
            .vertices
            .iter()
            .map(|p| [p[0] / world + 0.5, p[2] / world + 0.5])
            .collect();
        let indices: Vec<u32> = wm
            .triangles
            .iter()
            .flat_map(|t| t.iter().copied())
            .collect();
        let prim = add_mesh_to(
            &mut bb,
            &mut accessors,
            &wm.vertices,
            &normals,
            &uvs,
            &indices,
        );
        let mesh_idx = meshes.len();
        meshes.push(json!({ "name": object.name, "primitives": [prim] }));
        nodes.push(json!({ "name": object.name, "mesh": mesh_idx }));
        object_count += 1;
    }

    let terrain_extras = json!({
        "splat": splat_refs,
        "packedSplat": packed_refs,
        "worldSizeM": hf.meta.world_size_m,
        "heightScaleM": hf.meta.height_scale_m,
        "seaLevelM": hf.meta.sea_level_m,
        "stride": stride,
    });
    let materials_json = json!([
        {
            "name": "terrain",
            "pbrMetallicRoughness": {
                "baseColorTexture": { "index": albedo_tex },
                "metallicRoughnessTexture": { "index": rough_tex },
                "metallicFactor": 0.0,
                "roughnessFactor": 1.0,
            },
            "normalTexture": { "index": normal_tex },
            "extras": { "terrane": terrain_extras.clone() },
        },
        {
            "name": "object",
            "pbrMetallicRoughness": {
                "baseColorFactor": [0.65, 0.68, 0.72, 1.0],
                "metallicFactor": 0.0,
                "roughnessFactor": 0.8,
            },
        }
    ]);
    let scene_extras = json!({
        "terrane": {
            "version": crate::VERSION,
            "terrainMesh": 0,
            "terrainMaterial": 0,
            "splat": splat_refs,
            "packedSplat": packed_refs,
        }
    });

    bb.align();
    let bin = bb.bytes;
    let mut root = json!({
        "asset": {
            "version": "2.0",
            "generator": format!("Terrane {}", crate::VERSION),
        },
        "scene": 0,
        "scenes": [{
            "name": project.heightfield.meta.name,
            "nodes": (0..nodes.len()).collect::<Vec<_>>(),
            "extras": scene_extras,
        }],
        "nodes": nodes,
        "meshes": meshes,
        "materials": materials_json,
        "textures": textures,
        "images": images,
        "samplers": [{
            "magFilter": 9729,
            "minFilter": 9987,
            "wrapS": 10497,
            "wrapT": 10497,
        }],
        "accessors": accessors,
        "bufferViews": bb.views,
        "buffers": [{
            "byteLength": bin.len(),
            "uri": format!("data:application/octet-stream;base64,{}", base64_encode(&bin)),
        }],
    });
    let bytes = if glb {
        root["buffers"][0].as_object_mut().unwrap().remove("uri");
        let json_bytes = serde_json::to_vec(&root)
            .map_err(|e| TerraneError::Invalid(format!("cannot encode glTF JSON: {e}")))?;
        let json_pad = (4 - (json_bytes.len() % 4)) % 4;
        let mut json_chunk = json_bytes;
        json_chunk.extend(std::iter::repeat_n(b' ', json_pad));
        let bin_pad = (4 - (bin.len() % 4)) % 4;
        let total = 12 + 8 + json_chunk.len() + 8 + bin.len() + bin_pad;
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
        out.extend_from_slice(&json_chunk);
        out.extend_from_slice(&((bin.len() + bin_pad) as u32).to_le_bytes());
        out.extend_from_slice(&0x004E4942u32.to_le_bytes());
        out.extend_from_slice(&bin);
        out.extend(std::iter::repeat_n(0u8, bin_pad));
        out
    } else {
        serde_json::to_vec_pretty(&root)
            .map_err(|e| TerraneError::Invalid(format!("cannot encode glTF JSON: {e}")))?
    };
    let report = GltfExportReport {
        format: if glb {
            "glb".to_string()
        } else {
            "gltf".to_string()
        },
        terrain_vertices: t_pos.len(),
        terrain_triangles: t_idx.len() / 3,
        objects: object_count,
        images: images.len(),
        materials: 2,
        splat_layers,
        bytes: bytes.len() as u64,
    };
    Ok((bytes, report))
}

/// Export the whole scene as a self-contained `.gltf` (data-URI buffer).
pub fn export_gltf_scene(
    project: &Project,
    path: &Path,
    stride: usize,
) -> Result<GltfExportReport> {
    export_scene(project, path, stride, false)
}

/// Export the whole scene as a binary `.glb`.
pub fn export_glb_scene(project: &Project, path: &Path, stride: usize) -> Result<GltfExportReport> {
    export_scene(project, path, stride, true)
}

/// Write the material albedo/roughness/normal maps and splat maps of a project
/// as PNG files (helper used by tests and tools that want separate images
/// matching the glTF export). Returns the written paths.
pub fn export_scene_maps(
    project: &Project,
    dir: &Path,
    prefix: &str,
) -> Result<Vec<std::path::PathBuf>> {
    let hf = &project.heightfield;
    std::fs::create_dir_all(dir)?;
    let mut paths = Vec::new();
    let mut material_paths = Vec::new();
    if let Some(splat) = &project.splat {
        if project.materials.len() == splat.materials.len() {
            material_paths = crate::materials::export_material_maps(
                hf,
                &project.materials,
                splat,
                &project.textures,
                dir,
                prefix,
            )?;
        }
    }
    if material_paths.is_empty() {
        let albedo = dir.join(format!("{prefix}-albedo.png"));
        write_rgb8(&albedo, hf.width, hf.height, &colour_map(hf)?)?;
        paths.push(albedo);
        let normal = dir.join(format!("{prefix}-normal.png"));
        write_rgb8(&normal, hf.width, hf.height, &normal_map(hf, 1.0)?)?;
        paths.push(normal);
    } else {
        paths.extend(material_paths);
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        for data in [
            &b""[..],
            b"f",
            b"fo",
            b"foo",
            b"foob",
            b"fooba",
            b"foobar",
            &[0u8, 255, 1, 2, 3][..],
        ] {
            let enc = base64_encode(data);
            assert_eq!(base64_decode(&enc).unwrap(), data, "data {data:?}");
        }
    }
}
