//! OBJ and STL mesh export with vertex stride for large grids.

use crate::heightfield::Heightfield;
use crate::objects::scene_meshes;
use crate::{MeshObject, Result, TerraneError};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

/// Heightfield point in metres, with y up.
#[inline]
fn vertex(hf: &Heightfield, x: usize, y: usize) -> [f32; 3] {
    let dx = hf.meta.world_size_m / (hf.width - 1).max(1) as f32;
    let dz = hf.meta.world_size_m / (hf.height - 1).max(1) as f32;
    [
        x as f32 * dx,
        hf.data[y * hf.width + x] * hf.meta.height_scale_m,
        y as f32 * dz,
    ]
}

#[inline]
fn normal(hf: &Heightfield, x: usize, y: usize, dx: f32, dz: f32) -> [f32; 3] {
    let xm = x.saturating_sub(1);
    let xp = (x + 1).min(hf.width - 1);
    let ym = y.saturating_sub(1);
    let yp = (y + 1).min(hf.height - 1);
    let sx = ((xp - xm) as f32 * dx).max(1e-6);
    let sz = ((yp - ym) as f32 * dz).max(1e-6);
    let dhdx = (hf.get(xp, y) - hf.get(xm, y)) * hf.meta.height_scale_m / sx;
    let dhdz = (hf.get(x, yp) - hf.get(x, ym)) * hf.meta.height_scale_m / sz;
    let len = (dhdx * dhdx + 1.0 + dhdz * dhdz).sqrt();
    [-dhdx / len, 1.0 / len, -dhdz / len]
}

/// Choose a vertex stride so the mesh has at most `max_vertices` grid points.
///
/// Always returns at least 1. A grid of 4096x4096 with `max_vertices` 512 gives
/// stride 9 (456x456 points).
pub fn mesh_stride(width: usize, height: usize, max_vertices: usize) -> usize {
    let dim = width.max(height);
    let max_side = max_vertices.max(2);
    if dim <= max_side {
        return 1;
    }
    (dim - 1).div_ceil(max_side - 1).max(1)
}

/// Validate a stride argument.
fn check_stride(stride: usize) -> Result<()> {
    if stride == 0 {
        return Err(TerraneError::Invalid(
            "mesh stride must be at least 1".to_string(),
        ));
    }
    Ok(())
}

/// Export a heightfield as a Wavefront OBJ mesh (y up, metres).
///
/// `stride` samples every Nth grid vertex; 1 exports the full grid.
pub fn export_obj(hf: &Heightfield, path: &Path, stride: usize) -> Result<()> {
    export_obj_scene(hf, &[], path, stride)
}

/// Export a heightfield plus placed mesh objects as one Wavefront OBJ mesh.
///
/// Terrain comes first as `o terrain`; each object follows as its own `o`
/// group in world coordinates (terrain spans `0..world_size_m` in X and Z).
pub fn export_obj_scene(
    hf: &Heightfield,
    objects: &[MeshObject],
    path: &Path,
    stride: usize,
) -> Result<()> {
    hf.validate()?;
    check_stride(stride)?;
    let meshes = scene_meshes(hf, objects)?;
    let dx = hf.meta.world_size_m / (hf.width - 1).max(1) as f32;
    let dz = hf.meta.world_size_m / (hf.height - 1).max(1) as f32;

    // Collect sampled coordinates, always including the last row and column.
    let mut xs: Vec<usize> = (0..hf.width).step_by(stride).collect();
    if *xs.last().unwrap_or(&0) != hf.width - 1 {
        xs.push(hf.width - 1);
    }
    let mut ys: Vec<usize> = (0..hf.height).step_by(stride).collect();
    if *ys.last().unwrap_or(&0) != hf.height - 1 {
        ys.push(hf.height - 1);
    }
    let cols = xs.len();
    let rows = ys.len();
    let count = cols * rows;
    let object_verts: usize = meshes.iter().map(|m| m.vertices.len()).sum();
    let object_tris: usize = meshes.iter().map(|m| m.triangles.len()).sum();

    let file = File::create(path)?;
    let mut w = BufWriter::with_capacity(1 << 20, file);
    writeln!(
        w,
        "# Terrane {} {}x{} stride {} vertices {}",
        crate::VERSION,
        hf.width,
        hf.height,
        stride,
        count + object_verts
    )?;
    writeln!(w, "o terrain")?;
    for &y in &ys {
        for &x in &xs {
            let v = vertex(hf, x, y);
            writeln!(w, "v {:.4} {:.4} {:.4}", v[0], v[1], v[2])?;
        }
    }
    for &y in &ys {
        for &x in &xs {
            let n = normal(hf, x, y, dx, dz);
            writeln!(w, "vn {:.5} {:.5} {:.5}", n[0], n[1], n[2])?;
        }
    }
    for r in 0..rows - 1 {
        for c in 0..cols - 1 {
            let a = r * cols + c + 1;
            let b = a + 1;
            let cc = a + cols;
            let d = cc + 1;
            // Counter-clockwise when seen from above (y up).
            writeln!(w, "f {a}//{a} {cc}//{cc} {b}//{b}")?;
            writeln!(w, "f {b}//{b} {cc}//{cc} {d}//{d}")?;
        }
    }
    if !meshes.is_empty() {
        writeln!(w, "# objects {object_tris}")?;
    }
    let mut vbase = count;
    let mut nbase = count;
    for m in &meshes {
        writeln!(w, "o {}", m.name)?;
        for v in &m.vertices {
            writeln!(w, "v {:.4} {:.4} {:.4}", v[0], v[1], v[2])?;
        }
        let mut face_normals: Vec<[f32; 3]> = Vec::with_capacity(m.triangles.len());
        for t in &m.triangles {
            let a = m.vertices[t[0] as usize];
            let b = m.vertices[t[1] as usize];
            let c = m.vertices[t[2] as usize];
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let nx = u[1] * v[2] - u[2] * v[1];
            let ny = u[2] * v[0] - u[0] * v[2];
            let nz = u[0] * v[1] - u[1] * v[0];
            let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-12);
            face_normals.push([nx / len, ny / len, nz / len]);
        }
        for n in &face_normals {
            writeln!(w, "vn {:.5} {:.5} {:.5}", n[0], n[1], n[2])?;
        }
        for (i, t) in m.triangles.iter().enumerate() {
            let a = vbase + t[0] as usize + 1;
            let b = vbase + t[1] as usize + 1;
            let c = vbase + t[2] as usize + 1;
            let n = nbase + i + 1;
            writeln!(w, "f {a}//{n} {b}//{n} {c}//{n}")?;
        }
        vbase += m.vertices.len();
        nbase += m.triangles.len();
    }
    w.flush()?;
    Ok(())
}

/// Export a heightfield as a binary STL mesh (y up, metres).
///
/// `stride` samples every Nth grid vertex; 1 exports the full grid.
pub fn export_stl(hf: &Heightfield, path: &Path, stride: usize) -> Result<()> {
    export_stl_scene(hf, &[], path, stride)
}

/// Export a heightfield plus placed mesh objects as one binary STL mesh.
pub fn export_stl_scene(
    hf: &Heightfield,
    objects: &[MeshObject],
    path: &Path,
    stride: usize,
) -> Result<()> {
    hf.validate()?;
    check_stride(stride)?;
    let meshes = scene_meshes(hf, objects)?;
    let dx = hf.meta.world_size_m / (hf.width - 1).max(1) as f32;
    let dz = hf.meta.world_size_m / (hf.height - 1).max(1) as f32;

    let mut xs: Vec<usize> = (0..hf.width).step_by(stride).collect();
    if *xs.last().unwrap_or(&0) != hf.width - 1 {
        xs.push(hf.width - 1);
    }
    let mut ys: Vec<usize> = (0..hf.height).step_by(stride).collect();
    if *ys.last().unwrap_or(&0) != hf.height - 1 {
        ys.push(hf.height - 1);
    }
    let cols = xs.len();
    let rows = ys.len();
    let object_tris: usize = meshes.iter().map(|m| m.triangles.len()).sum();
    let tris = ((cols - 1) * (rows - 1) * 2 + object_tris) as u32;

    let file = File::create(path)?;
    let mut w = BufWriter::with_capacity(1 << 20, file);
    let mut header = [0u8; 80];
    let title = format!("Terrane {} binary STL", crate::VERSION);
    let tb = title.as_bytes();
    let n = tb.len().min(80);
    header[..n].copy_from_slice(&tb[..n]);
    w.write_all(&header)?;
    w.write_all(&tris.to_le_bytes())?;

    let mut write_tri = |a: [f32; 3], b: [f32; 3], c: [f32; 3]| -> std::io::Result<()> {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let nx = u[1] * v[2] - u[2] * v[1];
        let ny = u[2] * v[0] - u[0] * v[2];
        let nz = u[0] * v[1] - u[1] * v[0];
        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-12);
        let nrm = [nx / len, ny / len, nz / len];
        for p in [nrm, a, b, c] {
            w.write_all(&p[0].to_le_bytes())?;
            w.write_all(&p[1].to_le_bytes())?;
            w.write_all(&p[2].to_le_bytes())?;
        }
        w.write_all(&0u16.to_le_bytes())
    };

    for r in 0..rows - 1 {
        for c in 0..cols - 1 {
            let a = vertex(hf, xs[c], ys[r]);
            let b = vertex(hf, xs[c + 1], ys[r]);
            let cc = vertex(hf, xs[c], ys[r + 1]);
            let d = vertex(hf, xs[c + 1], ys[r + 1]);
            write_tri(a, cc, b)?;
            write_tri(b, cc, d)?;
        }
    }
    for m in &meshes {
        for t in &m.triangles {
            write_tri(
                m.vertices[t[0] as usize],
                m.vertices[t[1] as usize],
                m.vertices[t[2] as usize],
            )?;
        }
    }
    let _ = (dx, dz);
    w.flush()?;
    Ok(())
}
