//! Constructive solid geometry (CSG) for mesh objects and terrain heightfields.
//!
//! Two families are supported:
//!
//! * **Mesh to mesh** (`union`, `subtract`, `intersect`) uses a deterministic
//!   BSP polygon clipping algorithm (the classic csg.js method) in world
//!   metres. The result is a new embedded `obj` mesh object in world
//!   coordinates, stored relative to the terrain centre.
//! * **Mesh to terrain** edits the heightfield inside the mesh's vertical
//!   column envelope: `union` raises the terrain to the mesh top, `subtract`
//!   cuts it down to the mesh bottom, and `intersect` clamps the terrain
//!   inside the footprint between bottom and top and flattens cells outside
//!   the footprint to zero.
//!
//! All operations are pure functions over the inputs, so the same inputs
//! always give the same output. Mesh CSG accepts up to
//! [`MAX_CSG_TRIANGLES`] triangles per input object and rejects larger inputs
//! with a clear error.

use crate::heightfield::Heightfield;
use crate::objects::{MeshObject, MAX_IMPORT_TRIANGLES, MAX_IMPORT_VERTICES};
use crate::{Result, TerraneError};
use std::collections::HashMap;

/// Indexed triangle mesh: vertex positions and triangle indices.
pub type IndexedMesh = (Vec<[f32; 3]>, Vec<[u32; 3]>);

/// Maximum triangles per input object for mesh-to-mesh CSG.
pub const MAX_CSG_TRIANGLES: usize = 20_000;

/// Maximum vertices of a mesh CSG result.
pub const MAX_CSG_OUTPUT_VERTICES: usize = MAX_IMPORT_VERTICES;

/// Maximum triangles of a mesh CSG result.
pub const MAX_CSG_OUTPUT_TRIANGLES: usize = MAX_IMPORT_TRIANGLES;

/// CSG operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsgOp {
    /// Keep everything inside either solid.
    Union,
    /// Remove the second solid from the first.
    Subtract,
    /// Keep only the overlap of both solids.
    Intersect,
}

impl CsgOp {
    /// Parse an operation name (`union`, `subtract`, `intersect`).
    pub fn parse(name: &str) -> Option<CsgOp> {
        match name.to_ascii_lowercase().as_str() {
            "union" | "or" | "add" => Some(CsgOp::Union),
            "subtract" | "difference" | "cut" => Some(CsgOp::Subtract),
            "intersect" | "intersection" | "and" => Some(CsgOp::Intersect),
            _ => None,
        }
    }

    /// Operation name used in JSON, CLI and MCP.
    pub fn as_str(self) -> &'static str {
        match self {
            CsgOp::Union => "union",
            CsgOp::Subtract => "subtract",
            CsgOp::Intersect => "intersect",
        }
    }
}

/// Report of a terrain heightfield CSG edit.
#[derive(Clone, Debug, PartialEq)]
pub struct CsgTerrainReport {
    /// Operation applied.
    pub op: CsgOp,
    /// Grid cells inside the mesh footprint.
    pub covered_cells: usize,
    /// Grid cells whose height changed.
    pub changed_cells: usize,
    /// Largest absolute height change in metres.
    pub max_delta_m: f32,
}

/// Signed volume of a closed triangle mesh in cubic metres.
pub fn signed_volume(vertices: &[[f32; 3]], triangles: &[[u32; 3]]) -> f64 {
    let mut vol = 0.0f64;
    for t in triangles {
        let a = vertices[t[0] as usize];
        let b = vertices[t[1] as usize];
        let c = vertices[t[2] as usize];
        let ax = a[0] as f64;
        let ay = a[1] as f64;
        let az = a[2] as f64;
        let bx = b[0] as f64;
        let by = b[1] as f64;
        let bz = b[2] as f64;
        let cx = c[0] as f64;
        let cy = c[1] as f64;
        let cz = c[2] as f64;
        vol += ax * (by * cz - bz * cy) - ay * (bx * cz - bz * cx) + az * (bx * cy - by * cx);
    }
    vol / 6.0
}

#[derive(Clone, Copy, Debug)]
struct Plane {
    normal: [f32; 3],
    w: f32,
}

impl Plane {
    fn from_points(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> Option<Plane> {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len <= 1e-10 || !len.is_finite() {
            return None;
        }
        let normal = [n[0] / len, n[1] / len, n[2] / len];
        let w = normal[0] * a[0] + normal[1] * a[1] + normal[2] * a[2];
        Some(Plane { normal, w })
    }

    fn flip(&mut self) {
        self.normal = [-self.normal[0], -self.normal[1], -self.normal[2]];
        self.w = -self.w;
    }

    fn distance(&self, p: [f32; 3]) -> f32 {
        self.normal[0] * p[0] + self.normal[1] * p[1] + self.normal[2] * p[2] - self.w
    }
}

#[derive(Clone, Debug)]
struct Polygon {
    vertices: Vec<[f32; 3]>,
    plane: Plane,
}

impl Polygon {
    fn new(vertices: Vec<[f32; 3]>) -> Option<Polygon> {
        if vertices.len() < 3 {
            return None;
        }
        // Find a non-degenerate plane from the first three distinct points.
        let mut plane = None;
        'outer: for i in 1..vertices.len() - 1 {
            for j in i + 1..vertices.len() {
                let a = vertices[0];
                let b = vertices[i];
                let c = vertices[j];
                let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let cross = [
                    ab[1] * ac[2] - ab[2] * ac[1],
                    ab[2] * ac[0] - ab[0] * ac[2],
                    ab[0] * ac[1] - ab[1] * ac[0],
                ];
                if cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2] > 1e-16 {
                    plane = Plane::from_points(a, b, c);
                    if plane.is_some() {
                        break 'outer;
                    }
                }
            }
        }
        Some(Polygon {
            vertices,
            plane: plane?,
        })
    }

    fn flip(&mut self) {
        self.vertices.reverse();
        self.plane.flip();
    }
}

#[derive(Default)]
struct Split {
    coplanar_front: Vec<Polygon>,
    coplanar_back: Vec<Polygon>,
    front: Vec<Polygon>,
    back: Vec<Polygon>,
}

const PLANE_EPS: f32 = 1e-3;

fn split_polygon(plane: Plane, polygon: Polygon) -> Split {
    const COPLANAR: u8 = 0;
    const FRONT: u8 = 1;
    const BACK: u8 = 2;
    const SPANNING: u8 = 3;

    let mut out = Split::default();
    let mut polygon_type = COPLANAR;
    let mut types: Vec<u8> = Vec::with_capacity(polygon.vertices.len());
    for &v in &polygon.vertices {
        let t = plane.distance(v);
        let ty = if t < -PLANE_EPS {
            BACK
        } else if t > PLANE_EPS {
            FRONT
        } else {
            COPLANAR
        };
        polygon_type |= ty;
        types.push(ty);
    }
    match polygon_type {
        COPLANAR => {
            // Coplanar polygons go in front when their normal agrees with the
            // splitting plane, otherwise behind it.
            let d = plane.normal[0] * polygon.plane.normal[0]
                + plane.normal[1] * polygon.plane.normal[1]
                + plane.normal[2] * polygon.plane.normal[2];
            if d > 0.0 {
                out.coplanar_front.push(polygon);
            } else {
                out.coplanar_back.push(polygon);
            }
        }
        FRONT => out.front.push(polygon),
        BACK => out.back.push(polygon),
        _ => {
            let mut f: Vec<[f32; 3]> = Vec::new();
            let mut b: Vec<[f32; 3]> = Vec::new();
            let n = polygon.vertices.len();
            for i in 0..n {
                let j = (i + 1) % n;
                let ti = types[i];
                let tj = types[j];
                let vi = polygon.vertices[i];
                let vj = polygon.vertices[j];
                if ti != BACK {
                    f.push(vi);
                }
                if ti != FRONT {
                    b.push(vi);
                }
                if (ti | tj) == SPANNING {
                    let di = plane.distance(vi);
                    let dj = plane.distance(vj);
                    let denom = di - dj;
                    let t = if denom.abs() > 1e-12 { di / denom } else { 0.5 };
                    let v = [
                        vi[0] + (vj[0] - vi[0]) * t,
                        vi[1] + (vj[1] - vi[1]) * t,
                        vi[2] + (vj[2] - vi[2]) * t,
                    ];
                    f.push(v);
                    b.push(v);
                }
            }
            let plane = polygon.plane;
            if f.len() >= 3 {
                out.front.push(Polygon { vertices: f, plane });
            }
            if b.len() >= 3 {
                out.back.push(Polygon { vertices: b, plane });
            }
        }
    }
    out
}

#[derive(Default)]
struct BspNode {
    plane: Option<Plane>,
    front: Option<Box<BspNode>>,
    back: Option<Box<BspNode>>,
    polygons: Vec<Polygon>,
}

impl BspNode {
    fn from_polygons(polygons: Vec<Polygon>) -> BspNode {
        let mut node = BspNode::default();
        node.build(polygons);
        node
    }

    fn build(&mut self, polygons: Vec<Polygon>) {
        if polygons.is_empty() {
            return;
        }
        let plane = match self.plane {
            Some(p) => p,
            None => {
                let p = polygons[0].plane;
                self.plane = Some(p);
                p
            }
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        for poly in polygons {
            let mut s = split_polygon(plane, poly);
            self.polygons.append(&mut s.coplanar_front);
            self.polygons.append(&mut s.coplanar_back);
            front.append(&mut s.front);
            back.append(&mut s.back);
        }
        if !front.is_empty() {
            self.front
                .get_or_insert_with(|| Box::new(BspNode::default()))
                .build(front);
        }
        if !back.is_empty() {
            self.back
                .get_or_insert_with(|| Box::new(BspNode::default()))
                .build(back);
        }
    }

    fn invert(&mut self) {
        for p in &mut self.polygons {
            p.flip();
        }
        if let Some(plane) = &mut self.plane {
            plane.flip();
        }
        if let Some(front) = &mut self.front {
            front.invert();
        }
        if let Some(back) = &mut self.back {
            back.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }

    fn clip_polygons(&self, polygons: Vec<Polygon>) -> Vec<Polygon> {
        let Some(plane) = self.plane else {
            return polygons;
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        for poly in polygons {
            let mut s = split_polygon(plane, poly);
            front.append(&mut s.front);
            back.append(&mut s.back);
            front.append(&mut s.coplanar_front);
            back.append(&mut s.coplanar_back);
        }
        let mut out = if let Some(f) = &self.front {
            f.clip_polygons(front)
        } else {
            front
        };
        let mut back_out = if let Some(b) = &self.back {
            b.clip_polygons(back)
        } else {
            Vec::new()
        };
        out.append(&mut back_out);
        out
    }

    fn clip_to(&mut self, other: &BspNode) {
        let polys = std::mem::take(&mut self.polygons);
        self.polygons = other.clip_polygons(polys);
        if let Some(f) = &mut self.front {
            f.clip_to(other);
        }
        if let Some(b) = &mut self.back {
            b.clip_to(other);
        }
    }

    fn all_polygons(&self) -> Vec<Polygon> {
        let mut out = self.polygons.clone();
        if let Some(f) = &self.front {
            out.extend(f.all_polygons());
        }
        if let Some(b) = &self.back {
            out.extend(b.all_polygons());
        }
        out
    }
}

fn triangles_to_polygons(
    vertices: &[[f32; 3]],
    triangles: &[[u32; 3]],
    label: &str,
) -> Result<Vec<Polygon>> {
    if triangles.len() > MAX_CSG_TRIANGLES {
        return Err(TerraneError::Invalid(format!(
            "{label} has {} triangles; CSG supports up to {MAX_CSG_TRIANGLES} per object",
            triangles.len()
        )));
    }
    if triangles.is_empty() {
        return Err(TerraneError::Invalid(format!("{label} has no triangles")));
    }
    // Make the input solid face outward regardless of the source winding.
    let flip = signed_volume(vertices, triangles) < 0.0;
    let mut polygons = Vec::with_capacity(triangles.len());
    for t in triangles {
        let a = vertices[t[0] as usize];
        let b = vertices[t[1] as usize];
        let c = vertices[t[2] as usize];
        let tri = if flip { vec![a, c, b] } else { vec![a, b, c] };
        if let Some(p) = Polygon::new(tri) {
            polygons.push(p);
        }
    }
    if polygons.is_empty() {
        return Err(TerraneError::Invalid(format!(
            "{label} has no valid (non-degenerate) triangles"
        )));
    }
    Ok(polygons)
}

fn quant_key(v: [f32; 3]) -> [i64; 3] {
    let q = |x: f32| (x as f64 * 10_000.0).round() as i64;
    [q(v[0]), q(v[1]), q(v[2])]
}

/// Convert CSG polygon soup to indexed triangles, merging coincident vertices.
fn polygons_to_mesh(polygons: &[Polygon]) -> Result<IndexedMesh> {
    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    let mut map: HashMap<[i64; 3], u32> = HashMap::new();
    let mut push = |v: [f32; 3], vertices: &mut Vec<[f32; 3]>| -> Result<u32> {
        let key = quant_key(v);
        if let Some(&i) = map.get(&key) {
            return Ok(i);
        }
        if vertices.len() >= MAX_CSG_OUTPUT_VERTICES {
            return Err(TerraneError::Invalid(format!(
                "CSG result has too many vertices (maximum {MAX_CSG_OUTPUT_VERTICES})"
            )));
        }
        let i = vertices.len() as u32;
        vertices.push(v);
        map.insert(key, i);
        Ok(i)
    };
    for poly in polygons {
        if poly.vertices.len() < 3 {
            continue;
        }
        for k in 1..poly.vertices.len() - 1 {
            let a = poly.vertices[0];
            let b = poly.vertices[k];
            let c = poly.vertices[k + 1];
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                u[1] * w[2] - u[2] * w[1],
                u[2] * w[0] - u[0] * w[2],
                u[0] * w[1] - u[1] * w[0],
            ];
            if n[0] * n[0] + n[1] * n[1] + n[2] * n[2] <= 1e-14 {
                continue;
            }
            let ia = push(a, &mut vertices)?;
            let ib = push(b, &mut vertices)?;
            let ic = push(c, &mut vertices)?;
            if ia == ib || ib == ic || ia == ic {
                continue;
            }
            if triangles.len() >= MAX_CSG_OUTPUT_TRIANGLES {
                return Err(TerraneError::Invalid(format!(
                    "CSG result has too many triangles (maximum {MAX_CSG_OUTPUT_TRIANGLES})"
                )));
            }
            triangles.push([ia, ib, ic]);
        }
    }
    if triangles.is_empty() {
        return Err(TerraneError::Invalid(
            "CSG result is empty (the solids do not overlap for this operation)".to_string(),
        ));
    }
    Ok((vertices, triangles))
}

/// Run a CSG operation on two world-space triangle meshes.
///
/// Inputs must be closed solids; the winding is normalized so both face
/// outward. Returns indexed world-space triangles.
pub fn csg_world_meshes(
    a_vertices: &[[f32; 3]],
    a_triangles: &[[u32; 3]],
    b_vertices: &[[f32; 3]],
    b_triangles: &[[u32; 3]],
    op: CsgOp,
) -> Result<IndexedMesh> {
    let a_polys = triangles_to_polygons(a_vertices, a_triangles, "object A")?;
    let b_polys = triangles_to_polygons(b_vertices, b_triangles, "object B")?;
    let mut a = BspNode::from_polygons(a_polys);
    let mut b = BspNode::from_polygons(b_polys);
    let result = match op {
        CsgOp::Union => {
            a.clip_to(&b);
            b.clip_to(&a);
            b.invert();
            b.clip_to(&a);
            b.invert();
            a.build(b.all_polygons());
            a.all_polygons()
        }
        CsgOp::Subtract => {
            a.invert();
            a.clip_to(&b);
            b.clip_to(&a);
            b.invert();
            b.clip_to(&a);
            b.invert();
            a.build(b.all_polygons());
            a.invert();
            a.all_polygons()
        }
        CsgOp::Intersect => {
            a.invert();
            b.clip_to(&a);
            b.invert();
            a.clip_to(&b);
            b.invert();
            a.build(b.all_polygons());
            a.invert();
            a.all_polygons()
        }
    };
    polygons_to_mesh(&result)
}

/// Apply a mesh-to-mesh CSG operation and return a new placed object holding
/// the world-space result (identity transform, base at the terrain centre).
///
/// The two input objects must be distinct. The returned object has the given
/// unique name and is not yet added to the project.
pub fn csg_mesh_objects(
    hf: &Heightfield,
    a: &MeshObject,
    b: &MeshObject,
    op: CsgOp,
    name: &str,
) -> Result<MeshObject> {
    a.validate()?;
    b.validate()?;
    if a.name == b.name {
        return Err(TerraneError::Invalid(
            "CSG needs two different mesh objects".to_string(),
        ));
    }
    let wa = a.world_mesh(hf)?;
    let wb = b.world_mesh(hf)?;
    let (vertices, triangles) =
        csg_world_meshes(&wa.vertices, &wa.triangles, &wb.vertices, &wb.triangles, op)?;
    let obj = MeshObject::from_world_mesh(name, vertices, triangles, hf.meta.world_size_m);
    obj.validate()?;
    Ok(obj)
}

/// Vertical column envelope of a world-space mesh on the terrain grid.
/// Returns `None` for cells outside the mesh footprint, `Some((lo, hi))` in
/// world metres for covered cells.
fn column_envelope(
    hf: &Heightfield,
    vertices: &[[f32; 3]],
    triangles: &[[u32; 3]],
) -> Vec<Option<(f32, f32)>> {
    let w = hf.width;
    let h = hf.height;
    let world = hf.meta.world_size_m;
    let mut env: Vec<Option<(f32, f32)>> = vec![None; w * h];
    let step_x = world / (w - 1).max(1) as f32;
    let step_z = world / (h - 1).max(1) as f32;
    for t in triangles {
        let a = vertices[t[0] as usize];
        let b = vertices[t[1] as usize];
        let c = vertices[t[2] as usize];
        // Barycentric coordinates in the XZ plane.
        let area = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
        if area.abs() < 1e-9 {
            continue;
        }
        let minx = a[0].min(b[0]).min(c[0]);
        let maxx = a[0].max(b[0]).max(c[0]);
        let minz = a[2].min(b[2]).min(c[2]);
        let maxz = a[2].max(b[2]).max(c[2]);
        let eps = 1e-4;
        let x0 = (((minx - eps) / step_x).floor().max(0.0)) as isize;
        let x1 = (((maxx + eps) / step_x).ceil().min((w - 1) as f32)) as isize;
        let y0 = (((minz - eps) / step_z).floor().max(0.0)) as isize;
        let y1 = (((maxz + eps) / step_z).ceil().min((h - 1) as f32)) as isize;
        for gy in y0..=y1 {
            let pz = gy as f32 * step_z;
            for gx in x0..=x1 {
                let px = gx as f32 * step_x;
                let u = ((b[0] - px) * (c[2] - pz) - (c[0] - px) * (b[2] - pz)) / area;
                let v = ((c[0] - px) * (a[2] - pz) - (a[0] - px) * (c[2] - pz)) / area;
                let t = 1.0 - u - v;
                if u < -1e-4 || v < -1e-4 || t < -1e-4 {
                    continue;
                }
                let y = u * a[1] + v * b[1] + t * c[1];
                let idx = gy as usize * w + gx as usize;
                env[idx] = Some(match env[idx] {
                    Some((lo, hi)) => (lo.min(y), hi.max(y)),
                    None => (y, y),
                });
            }
        }
    }
    env
}

/// Apply a mesh-to-terrain CSG operation in place on a heightfield.
///
/// The mesh is evaluated in world export coordinates. Its vertical column
/// envelope `(lo, hi)` is sampled at every terrain grid point inside the mesh
/// footprint:
///
/// * `union`: `h' = max(h, hi)`.
/// * `subtract`: `h' = min(h, lo)`.
/// * `intersect`: `h' = clamp(h, lo, hi)` inside the footprint and `h' = 0`
///   outside it.
///
/// Heights are clamped to the heightfield's `0..=1` range.
pub fn csg_terrain_heightfield(
    hf: &mut Heightfield,
    object: &MeshObject,
    op: CsgOp,
) -> Result<CsgTerrainReport> {
    object.validate()?;
    let mesh = object.world_mesh(hf)?;
    if mesh.triangles.len() > MAX_CSG_TRIANGLES {
        return Err(TerraneError::Invalid(format!(
            "object '{}' has {} triangles; terrain CSG supports up to {MAX_CSG_TRIANGLES}",
            object.name,
            mesh.triangles.len()
        )));
    }
    let env = column_envelope(hf, &mesh.vertices, &mesh.triangles);
    let scale = hf.meta.height_scale_m;
    let mut covered_cells = 0usize;
    let mut changed_cells = 0usize;
    let mut max_delta = 0.0f32;
    let mut changed: Vec<(usize, f32)> = Vec::new();
    for (i, cell) in env.iter().enumerate() {
        let old = hf.data[i];
        let new = match (op, cell) {
            (CsgOp::Union, Some((_, hi))) => old.max(hi / scale),
            (CsgOp::Subtract, Some((lo, _))) => old.min(lo / scale),
            (CsgOp::Intersect, Some((lo, hi))) => old.clamp(lo / scale, hi / scale),
            (CsgOp::Intersect, None) => 0.0,
            (_, None) => old,
        };
        if cell.is_some() {
            covered_cells += 1;
        }
        let new = new.clamp(0.0, 1.0);
        if (new - old).abs() > 1e-6 {
            changed_cells += 1;
            let delta = ((new - old) * scale).abs();
            if delta > max_delta {
                max_delta = delta;
            }
            changed.push((i, new));
        }
    }
    if covered_cells == 0 {
        return Err(TerraneError::Invalid(format!(
            "object '{}' does not cover any terrain grid cell",
            object.name
        )));
    }
    for (i, v) in changed {
        hf.data[i] = v;
    }
    Ok(CsgTerrainReport {
        op,
        covered_cells,
        changed_cells,
        max_delta_m: max_delta,
    })
}
