//! Mesh objects placed on the terrain: primitives and imported OBJ meshes.
//!
//! Objects are stored in the project and are exported with the terrain in OBJ
//! and STL, and rendered by the offscreen renderer. Local meshes have their
//! origin at the base centre, +Y up and units in metres before scaling.

use crate::carve::sample_height;
use crate::heightfield::Heightfield;
use crate::{Result, TerraneError};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

/// Shape of a placed mesh object.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MeshObjectKind {
    /// Rectangular box resting on the ground.
    Box {
        /// Width along local X in metres.
        width: f32,
        /// Depth along local Z in metres.
        depth: f32,
        /// Height along Y in metres.
        height: f32,
    },
    /// Upright cylinder resting on the ground.
    Cylinder {
        /// Radius in metres.
        radius: f32,
        /// Height along Y in metres.
        height: f32,
        /// Number of radial segments (3 to 256).
        segments: u32,
    },
    /// Upright cone resting on the ground.
    Cone {
        /// Base radius in metres.
        radius: f32,
        /// Height along Y in metres.
        height: f32,
        /// Number of radial segments (3 to 256).
        segments: u32,
    },
    /// Imported Wavefront OBJ mesh (vertices and triangles embedded).
    Obj {
        /// Vertex positions in local metres.
        vertices: Vec<[f32; 3]>,
        /// Triangle vertex indices into `vertices`.
        triangles: Vec<[u32; 3]>,
    },
}

/// A mesh object placed in the project.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MeshObject {
    /// Unique object name.
    pub name: String,
    /// Shape and local dimensions.
    pub kind: MeshObjectKind,
    /// Placement in normalized tile coordinates (`0..=1`, x east, y south).
    pub position: [f32; 2],
    /// Yaw rotation around Y in degrees.
    #[serde(default)]
    pub rotation_deg: f32,
    /// Uniform scale multiplier (default 1).
    #[serde(default = "one")]
    pub scale: f32,
    /// Snap the base to the terrain surface at `position` (default true).
    #[serde(default = "default_true")]
    pub snap_to_terrain: bool,
    /// Extra vertical offset in metres added after snapping (default 0).
    #[serde(default)]
    pub offset_m: f32,
}

fn one() -> f32 {
    1.0
}
fn default_true() -> bool {
    true
}

/// World-space triangle mesh of one placed object.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldMesh {
    /// Object name.
    pub name: String,
    /// World-space vertices in metres.
    pub vertices: Vec<[f32; 3]>,
    /// Triangle indices into `vertices`.
    pub triangles: Vec<[u32; 3]>,
}

/// One parsed Wavefront OBJ file.
pub fn load_obj_file(path: &Path) -> Result<MeshObjectKind> {
    let text = std::fs::read_to_string(path)?;
    parse_obj(&text)
}

/// Parse Wavefront OBJ text into vertices and triangles.
///
/// Reads `v x y z` vertices and `f` faces. Face tokens may be `v`, `v/vt`,
/// `v//vn` or `v/vt/vn`; negative indices are resolved relative to the
/// current vertex count; polygons are triangulated as a fan.
pub fn parse_obj(text: &str) -> Result<MeshObjectKind> {
    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    for (lineno, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("v") => {
                let mut vals = [0.0f32; 3];
                for slot in vals.iter_mut() {
                    let tok = parts.next().ok_or_else(|| {
                        TerraneError::Invalid(format!(
                            "OBJ line {}: vertex needs 3 coordinates",
                            lineno + 1
                        ))
                    })?;
                    *slot = tok.parse::<f32>().map_err(|_| {
                        TerraneError::Invalid(format!(
                            "OBJ line {}: bad vertex coordinate '{tok}'",
                            lineno + 1
                        ))
                    })?;
                    if !slot.is_finite() {
                        return Err(TerraneError::Invalid(format!(
                            "OBJ line {}: vertex coordinate is not finite",
                            lineno + 1
                        )));
                    }
                }
                if vertices.len() >= 200_000 {
                    return Err(TerraneError::Invalid(
                        "OBJ mesh has too many vertices (maximum 200000)".to_string(),
                    ));
                }
                vertices.push(vals);
            }
            Some("f") => {
                let mut idx: Vec<u32> = Vec::new();
                for tok in parts {
                    let vi = tok.split('/').next().unwrap_or("");
                    let n: i64 = vi.parse().map_err(|_| {
                        TerraneError::Invalid(format!(
                            "OBJ line {}: bad face index '{tok}'",
                            lineno + 1
                        ))
                    })?;
                    let resolved = if n > 0 {
                        n - 1
                    } else if n < 0 {
                        vertices.len() as i64 + n
                    } else {
                        return Err(TerraneError::Invalid(format!(
                            "OBJ line {}: face index 0 is not valid",
                            lineno + 1
                        )));
                    };
                    if resolved < 0 || resolved >= vertices.len() as i64 {
                        return Err(TerraneError::Invalid(format!(
                            "OBJ line {}: face index {n} is out of range",
                            lineno + 1
                        )));
                    }
                    idx.push(resolved as u32);
                }
                if idx.len() < 3 {
                    return Err(TerraneError::Invalid(format!(
                        "OBJ line {}: face needs at least 3 vertices",
                        lineno + 1
                    )));
                }
                for k in 1..idx.len() - 1 {
                    triangles.push([idx[0], idx[k], idx[k + 1]]);
                }
            }
            _ => {}
        }
    }
    if vertices.is_empty() || triangles.is_empty() {
        return Err(TerraneError::Invalid(
            "OBJ file has no faces to import".to_string(),
        ));
    }
    if triangles.len() > 400_000 {
        return Err(TerraneError::Invalid(
            "OBJ mesh has too many triangles (maximum 400000)".to_string(),
        ));
    }
    Ok(MeshObjectKind::Obj {
        vertices,
        triangles,
    })
}

impl MeshObjectKind {
    /// Variant name used in JSON and CLI.
    pub fn as_str(&self) -> &'static str {
        match self {
            MeshObjectKind::Box { .. } => "box",
            MeshObjectKind::Cylinder { .. } => "cylinder",
            MeshObjectKind::Cone { .. } => "cone",
            MeshObjectKind::Obj { .. } => "obj",
        }
    }

    /// Validate dimensions, segment counts and embedded OBJ data.
    pub fn validate(&self) -> Result<()> {
        match self {
            MeshObjectKind::Box {
                width,
                depth,
                height,
            } => {
                for (label, v) in [("width", width), ("depth", depth), ("height", height)] {
                    if !v.is_finite() || *v <= 0.0 {
                        return Err(TerraneError::Invalid(format!(
                            "box {label} must be positive, got {v}"
                        )));
                    }
                }
            }
            MeshObjectKind::Cylinder {
                radius,
                height,
                segments,
            }
            | MeshObjectKind::Cone {
                radius,
                height,
                segments,
            } => {
                if !radius.is_finite() || *radius <= 0.0 {
                    return Err(TerraneError::Invalid(format!(
                        "object radius must be positive, got {radius}"
                    )));
                }
                if !height.is_finite() || *height <= 0.0 {
                    return Err(TerraneError::Invalid(format!(
                        "object height must be positive, got {height}"
                    )));
                }
                if !(3..=256).contains(segments) {
                    return Err(TerraneError::Invalid(format!(
                        "object segments must be between 3 and 256, got {segments}"
                    )));
                }
            }
            MeshObjectKind::Obj {
                vertices,
                triangles,
            } => {
                if vertices.is_empty() || triangles.is_empty() {
                    return Err(TerraneError::Invalid(
                        "OBJ object needs vertices and triangles".to_string(),
                    ));
                }
                if vertices.len() > 200_000 || triangles.len() > 400_000 {
                    return Err(TerraneError::Invalid("OBJ object is too large".to_string()));
                }
                for (i, v) in vertices.iter().enumerate() {
                    if v.iter().any(|c| !c.is_finite()) {
                        return Err(TerraneError::Invalid(format!(
                            "OBJ vertex {i} is not finite"
                        )));
                    }
                }
                for (i, t) in triangles.iter().enumerate() {
                    for &idx in t {
                        if idx as usize >= vertices.len() {
                            return Err(TerraneError::Invalid(format!(
                                "OBJ triangle {i} references missing vertex {idx}"
                            )));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Local-space vertices and triangles (metres, base at y = 0).
    pub fn local_mesh(&self) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
        match self {
            MeshObjectKind::Box {
                width,
                depth,
                height,
            } => {
                let (hw, hd) = (*width * 0.5, *depth * 0.5);
                let h = *height;
                let mut v = Vec::with_capacity(24);
                // Four side faces and top/bottom with per-face vertices.
                let quads: [[[f32; 3]; 4]; 6] = [
                    // bottom (y=0), facing down
                    [
                        [-hw, 0.0, hd],
                        [hw, 0.0, hd],
                        [hw, 0.0, -hd],
                        [-hw, 0.0, -hd],
                    ],
                    // top (y=h)
                    [[-hw, h, -hd], [hw, h, -hd], [hw, h, hd], [-hw, h, hd]],
                    // front (+z)
                    [[-hw, 0.0, hd], [-hw, h, hd], [hw, h, hd], [hw, 0.0, hd]],
                    // back (-z)
                    [[hw, 0.0, -hd], [hw, h, -hd], [-hw, h, -hd], [-hw, 0.0, -hd]],
                    // right (+x)
                    [[hw, 0.0, hd], [hw, h, hd], [hw, h, -hd], [hw, 0.0, -hd]],
                    // left (-x)
                    [[-hw, 0.0, -hd], [-hw, h, -hd], [-hw, h, hd], [-hw, 0.0, hd]],
                ];
                let mut tris = Vec::with_capacity(12);
                for (qi, q) in quads.iter().enumerate() {
                    let base = (qi * 4) as u32;
                    v.extend_from_slice(q);
                    tris.push([base, base + 2, base + 1]);
                    tris.push([base, base + 3, base + 2]);
                }
                (v, tris)
            }
            MeshObjectKind::Cylinder {
                radius,
                height,
                segments,
            } => {
                let n = *segments as usize;
                let mut v = Vec::new();
                let mut tris = Vec::new();
                // Side quads.
                for i in 0..n {
                    let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
                    let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
                    let (x0, z0) = (a0.cos() * radius, a0.sin() * radius);
                    let (x1, z1) = (a1.cos() * radius, a1.sin() * radius);
                    let base = v.len() as u32;
                    v.extend_from_slice(&[
                        [x0, 0.0, z0],
                        [x0, *height, z0],
                        [x1, *height, z1],
                        [x1, 0.0, z1],
                    ]);
                    tris.push([base, base + 1, base + 2]);
                    tris.push([base, base + 2, base + 3]);
                }
                // Caps.
                let top_c = v.len() as u32;
                v.push([0.0, *height, 0.0]);
                let top_ring = v.len() as u32;
                for i in 0..n {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    v.push([a.cos() * radius, *height, a.sin() * radius]);
                }
                for i in 0..n {
                    let a = top_ring + i as u32;
                    let b = top_ring + ((i + 1) % n) as u32;
                    tris.push([top_c, b, a]);
                }
                let bot_c = v.len() as u32;
                v.push([0.0, 0.0, 0.0]);
                let bot_ring = v.len() as u32;
                for i in 0..n {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    v.push([a.cos() * radius, 0.0, a.sin() * radius]);
                }
                for i in 0..n {
                    let a = bot_ring + i as u32;
                    let b = bot_ring + ((i + 1) % n) as u32;
                    tris.push([bot_c, a, b]);
                }
                (v, tris)
            }
            MeshObjectKind::Cone {
                radius,
                height,
                segments,
            } => {
                let n = *segments as usize;
                let mut v = Vec::new();
                let mut tris = Vec::new();
                let apex = v.len() as u32;
                v.push([0.0, *height, 0.0]);
                let ring = v.len() as u32;
                for i in 0..n {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    v.push([a.cos() * radius, 0.0, a.sin() * radius]);
                }
                for i in 0..n {
                    let a = ring + i as u32;
                    let b = ring + ((i + 1) % n) as u32;
                    tris.push([apex, b, a]);
                }
                let centre = v.len() as u32;
                v.push([0.0, 0.0, 0.0]);
                for i in 0..n {
                    let a = ring + i as u32;
                    let b = ring + ((i + 1) % n) as u32;
                    tris.push([centre, a, b]);
                }
                (v, tris)
            }
            MeshObjectKind::Obj {
                vertices,
                triangles,
            } => (vertices.clone(), triangles.clone()),
        }
    }
}

impl MeshObject {
    /// Create an object snapped to the terrain at `position`.
    pub fn new(name: impl Into<String>, kind: MeshObjectKind, position: [f32; 2]) -> Self {
        MeshObject {
            name: name.into(),
            kind,
            position,
            rotation_deg: 0.0,
            scale: 1.0,
            snap_to_terrain: true,
            offset_m: 0.0,
        }
    }

    /// Validate the name, placement and kind.
    pub fn validate(&self) -> Result<()> {
        if self.name.is_empty() || self.name.contains(':') {
            return Err(TerraneError::Invalid(format!(
                "object name '{}' must be non-empty and must not contain ':'",
                self.name
            )));
        }
        if !self.position[0].is_finite() || !self.position[1].is_finite() {
            return Err(TerraneError::Invalid(format!(
                "object '{}' position is not finite",
                self.name
            )));
        }
        if !(0.0..=1.0).contains(&self.position[0]) || !(0.0..=1.0).contains(&self.position[1]) {
            return Err(TerraneError::Invalid(format!(
                "object '{}' position ({}, {}) is outside the 0..=1 tile",
                self.name, self.position[0], self.position[1]
            )));
        }
        if !self.rotation_deg.is_finite() {
            return Err(TerraneError::Invalid(format!(
                "object '{}' rotation must be finite",
                self.name
            )));
        }
        if !self.scale.is_finite() || self.scale <= 0.0 {
            return Err(TerraneError::Invalid(format!(
                "object '{}' scale must be positive, got {}",
                self.name, self.scale
            )));
        }
        if !self.offset_m.is_finite() {
            return Err(TerraneError::Invalid(format!(
                "object '{}' offset must be finite",
                self.name
            )));
        }
        self.kind.validate()
    }

    /// World-space mesh in export coordinates (terrain spans `0..world` in X
    /// and Z, origin at the north-west corner, +Y up, metres).
    pub fn world_mesh(&self, hf: &Heightfield) -> Result<WorldMesh> {
        self.build_world(hf, false)
    }

    /// World-space mesh in renderer coordinates (terrain centred on the
    /// origin, X and Z span `-world/2..world/2`, +Y up, metres).
    pub fn render_mesh(&self, hf: &Heightfield) -> Result<WorldMesh> {
        self.build_world(hf, true)
    }

    fn build_world(&self, hf: &Heightfield, centered: bool) -> Result<WorldMesh> {
        self.validate()?;
        let world = hf.meta.world_size_m;
        let base_y = if self.snap_to_terrain {
            sample_height(hf, self.position[0], self.position[1]) * hf.meta.height_scale_m
        } else {
            0.0
        } + self.offset_m;
        let tx = if centered {
            (self.position[0] - 0.5) * world
        } else {
            self.position[0] * world
        };
        let tz = if centered {
            (self.position[1] - 0.5) * world
        } else {
            self.position[1] * world
        };
        let (sin_r, cos_r) = self.rotation_deg.to_radians().sin_cos();
        let (verts, tris) = self.kind.local_mesh();
        let vertices = verts
            .into_iter()
            .map(|v| {
                let sx = v[0] * self.scale;
                let sy = v[1] * self.scale;
                let sz = v[2] * self.scale;
                let rx = sx * cos_r - sz * sin_r;
                let rz = sx * sin_r + sz * cos_r;
                [tx + rx, base_y + sy, tz + rz]
            })
            .collect();
        Ok(WorldMesh {
            name: self.name.clone(),
            vertices,
            triangles: tris,
        })
    }
}

/// Validate a list of objects: unique names and valid fields.
pub fn validate_objects(objects: &[MeshObject]) -> Result<()> {
    let mut seen = HashSet::new();
    for o in objects {
        o.validate()?;
        if !seen.insert(o.name.as_str()) {
            return Err(TerraneError::Invalid(format!(
                "duplicate object name '{}'",
                o.name
            )));
        }
    }
    Ok(())
}

/// World-space meshes of all objects in export coordinates.
pub fn scene_meshes(hf: &Heightfield, objects: &[MeshObject]) -> Result<Vec<WorldMesh>> {
    validate_objects(objects)?;
    objects.iter().map(|o| o.world_mesh(hf)).collect()
}

/// World-space meshes of all objects in renderer coordinates.
pub fn render_meshes(hf: &Heightfield, objects: &[MeshObject]) -> Result<Vec<WorldMesh>> {
    validate_objects(objects)?;
    objects.iter().map(|o| o.render_mesh(hf)).collect()
}

/// Footprint mask in `0..=1` marking where objects stand, used by the editor
/// Objects view. Values are 1 under an object's footprint and fade out over
/// its bounding radius.
pub fn object_footprint_mask(hf: &Heightfield, objects: &[MeshObject]) -> Result<Vec<f32>> {
    validate_objects(objects)?;
    let w = hf.width;
    let h = hf.height;
    let world = hf.meta.world_size_m.max(1.0);
    let mut mask = vec![0.0f32; w * h];
    for obj in objects {
        let (verts, _) = obj.kind.local_mesh();
        let mut radius = 0.0f32;
        for v in &verts {
            radius = radius.max((v[0] * v[0] + v[2] * v[2]).sqrt());
        }
        let radius = (radius * obj.scale).max(world * 0.005);
        let cx = obj.position[0] * world;
        let cz = obj.position[1] * world;
        for y in 0..h {
            for x in 0..w {
                let px = x as f32 / (w - 1).max(1) as f32 * world;
                let pz = y as f32 / (h - 1).max(1) as f32 * world;
                let d = ((px - cx).powi(2) + (pz - cz).powi(2)).sqrt();
                let v = (1.0 - smoothstep(radius * 0.75, radius, d)).clamp(0.0, 1.0);
                let i = y * w + x;
                if v > mask[i] {
                    mask[i] = v;
                }
            }
        }
    }
    Ok(mask)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge1 <= edge0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
