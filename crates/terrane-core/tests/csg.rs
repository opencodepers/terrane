use terrane_core::csg::{
    csg_mesh_objects, csg_terrain_heightfield, csg_world_meshes, signed_volume, CsgOp,
};
use terrane_core::{Heightfield, MeshObject, MeshObjectKind, Meta};

fn hf(width: usize, height: usize, fill: f32) -> Heightfield {
    let meta = Meta {
        world_size_m: 400.0,
        height_scale_m: 200.0,
        ..Default::default()
    };
    Heightfield::new(width, height, fill, meta).unwrap()
}

fn box_verts_tris(w: f32, d: f32, h: f32) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
    let kind = MeshObjectKind::Box {
        width: w,
        depth: d,
        height: h,
    };
    kind.local_mesh()
}

#[test]
fn cube_union_subtract_intersect_have_expected_volumes() {
    // Unit-cube style boxes: A spans 0..20 on all axes, B spans 10..30 in X
    // and 0..20 in Y and Z. Overlap is 10x20x20 = 4000.
    let (av, at) = box_verts_tris(20.0, 20.0, 20.0);
    let (bv, bt) = box_verts_tris(20.0, 20.0, 20.0);
    let shift = |v: &mut Vec<[f32; 3]>| {
        for p in v {
            p[0] += 10.0;
        }
    };
    let mut bv2 = bv.clone();
    shift(&mut bv2);

    let (uv, ut) = csg_world_meshes(&av, &at, &bv2, &bt, CsgOp::Union).unwrap();
    let (sv, st) = csg_world_meshes(&av, &at, &bv2, &bt, CsgOp::Subtract).unwrap();
    let (iv, it) = csg_world_meshes(&av, &at, &bv2, &bt, CsgOp::Intersect).unwrap();

    let vu = signed_volume(&uv, &ut).abs();
    let vs = signed_volume(&sv, &st).abs();
    let vi = signed_volume(&iv, &it).abs();
    assert!((vu - 12000.0).abs() < 1.0, "union volume {vu}");
    assert!((vs - 4000.0).abs() < 1.0, "subtract volume {vs}");
    assert!((vi - 4000.0).abs() < 1.0, "intersect volume {vi}");

    // Box A spans X -10..10 and box B spans X 0..20, so the union spans
    // -10..20 and the intersection spans 0..10.
    let min_x = uv.iter().map(|v| v[0]).fold(f32::INFINITY, f32::min);
    let max_x = uv.iter().map(|v| v[0]).fold(f32::NEG_INFINITY, f32::max);
    assert!((min_x + 10.0).abs() < 1e-2, "union min x {min_x}");
    assert!((max_x - 20.0).abs() < 1e-2, "union max x {max_x}");

    let min_ix = iv.iter().map(|v| v[0]).fold(f32::INFINITY, f32::min);
    let max_ix = iv.iter().map(|v| v[0]).fold(f32::NEG_INFINITY, f32::max);
    assert!((min_ix - 0.0).abs() < 1e-2, "intersect min x {min_ix}");
    assert!((max_ix - 10.0).abs() < 1e-2, "intersect max x {max_ix}");
}

#[test]
fn mesh_csg_is_deterministic_and_handles_primitives() {
    let hf = hf(33, 33, 0.25);
    let mut a = MeshObject::new(
        "a",
        MeshObjectKind::Box {
            width: 80.0,
            depth: 80.0,
            height: 60.0,
        },
        [0.5, 0.5],
    );
    a.snap_to_terrain = false;
    let mut b = MeshObject::new(
        "b",
        MeshObjectKind::Cylinder {
            radius: 30.0,
            height: 50.0,
            segments: 12,
        },
        [0.55, 0.5],
    );
    b.snap_to_terrain = false;
    b.offset_m = 10.0;

    for op in [CsgOp::Union, CsgOp::Subtract, CsgOp::Intersect] {
        let r1 = csg_mesh_objects(&hf, &a, &b, op, "result").unwrap();
        let r2 = csg_mesh_objects(&hf, &a, &b, op, "result").unwrap();
        assert_eq!(r1, r2, "{} must be deterministic", op.as_str());
        let (verts, tris) = r1.kind.local_mesh();
        assert!(!verts.is_empty() && !tris.is_empty());
        assert_eq!(r1.position, [0.5, 0.5]);
        assert!(!r1.snap_to_terrain);
        r1.validate().unwrap();
    }
}

#[test]
fn mesh_csg_rejects_same_object_and_oversized_input() {
    let hf = hf(17, 17, 0.2);
    let obj = MeshObject::new(
        "a",
        MeshObjectKind::Box {
            width: 20.0,
            depth: 20.0,
            height: 20.0,
        },
        [0.5, 0.5],
    );
    let err = csg_mesh_objects(&hf, &obj, &obj, CsgOp::Union, "out").unwrap_err();
    assert!(err.to_string().contains("two different mesh objects"));

    let mut verts = Vec::new();
    let mut tris = Vec::new();
    for i in 0..20_001 {
        let x = (i % 200) as f32;
        let y = (i / 200) as f32;
        let b = verts.len() as u32;
        verts.extend_from_slice(&[[x, y, 0.0], [x + 1.0, y, 0.0], [x, y + 1.0, 1.0]]);
        tris.push([b, b + 1, b + 2]);
    }
    let err = csg_world_meshes(&verts, &tris, &verts[..3], &[[0, 1, 2]], CsgOp::Union).unwrap_err();
    assert!(err.to_string().contains("up to 20000"));
}

#[test]
fn terrain_union_raises_covered_cells_to_mesh_top() {
    // Terrain is flat at 60 m (0.3 * 200 m). Box base at 50 m, top at 80 m.
    let mut hf = hf(41, 41, 0.3);
    let mut obj = MeshObject::new(
        "box",
        MeshObjectKind::Box {
            width: 100.0,
            depth: 100.0,
            height: 30.0,
        },
        [0.5, 0.5],
    );
    obj.snap_to_terrain = false;
    obj.offset_m = 50.0;
    let report = csg_terrain_heightfield(&mut hf, &obj, CsgOp::Union).unwrap();
    assert_eq!(report.op, CsgOp::Union);
    assert!(report.covered_cells > 0);
    assert!(report.changed_cells > 0);
    assert!((report.max_delta_m - 20.0).abs() < 0.5);
    // Centre cell becomes 80 m / 200 m.
    let centre = hf.get(20, 20);
    assert!((centre - 0.4).abs() < 1e-3, "centre {centre}");
    // Corner cells stay untouched.
    assert!((hf.get(0, 0) - 0.3).abs() < 1e-6);
}

#[test]
fn terrain_subtract_cuts_covered_cells_to_mesh_bottom() {
    // Terrain is flat at 60 m. Box base at 50 m, top at 80 m.
    let mut hf = hf(41, 41, 0.3);
    let mut obj = MeshObject::new(
        "box",
        MeshObjectKind::Box {
            width: 100.0,
            depth: 100.0,
            height: 30.0,
        },
        [0.5, 0.5],
    );
    obj.snap_to_terrain = false;
    obj.offset_m = 50.0;
    let report = csg_terrain_heightfield(&mut hf, &obj, CsgOp::Subtract).unwrap();
    assert!(report.changed_cells > 0);
    assert!((report.max_delta_m - 10.0).abs() < 0.5);
    let centre = hf.get(20, 20);
    assert!((centre - 0.25).abs() < 1e-3, "centre {centre}");
    assert!((hf.get(0, 0) - 0.3).abs() < 1e-6);
}

#[test]
fn terrain_intersect_clamps_inside_and_flattens_outside() {
    // Terrain is flat at 60 m. Box base at 50 m, top at 80 m.
    let mut hf = hf(41, 41, 0.3);
    let mut obj = MeshObject::new(
        "box",
        MeshObjectKind::Box {
            width: 100.0,
            depth: 100.0,
            height: 30.0,
        },
        [0.5, 0.5],
    );
    obj.snap_to_terrain = false;
    obj.offset_m = 50.0;
    let report = csg_terrain_heightfield(&mut hf, &obj, CsgOp::Intersect).unwrap();
    assert!(report.changed_cells > 0);
    // Inside the footprint 60 m is already within 50..80 m, so it stays 0.3.
    assert!((hf.get(20, 20) - 0.3).abs() < 1e-6);
    // Outside the footprint the terrain is flattened to zero.
    assert_eq!(hf.get(0, 0), 0.0);
}

#[test]
fn terrain_csg_roundtrips_through_undo_like_snapshot() {
    let mut hf = hf(33, 33, 0.5);
    let before = hf.clone();
    let mut obj = MeshObject::new(
        "box",
        MeshObjectKind::Box {
            width: 80.0,
            depth: 80.0,
            height: 40.0,
        },
        [0.5, 0.5],
    );
    obj.snap_to_terrain = false;
    csg_terrain_heightfield(&mut hf, &obj, CsgOp::Subtract).unwrap();
    assert_ne!(hf.data, before.data);
    assert_eq!(hf.data.len(), before.data.len());
    // A second identical subtract is stable: heights already at mesh bottom.
    let second = csg_terrain_heightfield(&mut hf, &obj, CsgOp::Subtract).unwrap();
    assert_eq!(second.changed_cells, 0);
}

#[test]
fn terrain_csg_errors_when_object_covers_no_cells() {
    let mut hf = hf(17, 17, 0.2);
    let mut obj = MeshObject::new(
        "tiny",
        MeshObjectKind::Box {
            width: 0.001,
            depth: 0.001,
            height: 1.0,
        },
        [0.123, 0.456],
    );
    obj.snap_to_terrain = false;
    let err = csg_terrain_heightfield(&mut hf, &obj, CsgOp::Union).unwrap_err();
    assert!(err
        .to_string()
        .contains("does not cover any terrain grid cell"));
}

#[test]
fn mesh_object_new_transform_fields_default_and_apply() {
    let hf = hf(17, 17, 0.0);
    let mut obj = MeshObject::new(
        "box",
        MeshObjectKind::Box {
            width: 20.0,
            depth: 10.0,
            height: 10.0,
        },
        [0.5, 0.5],
    );
    obj.snap_to_terrain = false;
    assert_eq!(obj.rotation_x_deg, 0.0);
    assert_eq!(obj.rotation_z_deg, 0.0);
    assert_eq!((obj.scale_x, obj.scale_y, obj.scale_z), (1.0, 1.0, 1.0));

    let base = obj.world_mesh(&hf).unwrap();
    let base_top = base
        .vertices
        .iter()
        .map(|v| v[1])
        .fold(f32::NEG_INFINITY, f32::max);
    assert!((base_top - 10.0).abs() < 1e-4);

    obj.scale_y = 2.0;
    let taller = obj.world_mesh(&hf).unwrap();
    let taller_top = taller
        .vertices
        .iter()
        .map(|v| v[1])
        .fold(f32::NEG_INFINITY, f32::max);
    assert!((taller_top - 20.0).abs() < 1e-4);

    // A 90 degree pitch around X turns the 10 m deep box on its side: its
    // half depth (5 m) becomes the top height.
    obj.scale_y = 1.0;
    obj.rotation_x_deg = 90.0;
    let pitched = obj.world_mesh(&hf).unwrap();
    let top = pitched
        .vertices
        .iter()
        .map(|v| v[1])
        .fold(f32::NEG_INFINITY, f32::max);
    assert!((top - 5.0).abs() < 1e-2, "pitched top {top}");
    // A 90 degree roll around Z turns the 20 m wide box upright (half width 10).
    obj.rotation_x_deg = 0.0;
    obj.rotation_z_deg = 90.0;
    let rolled = obj.world_mesh(&hf).unwrap();
    let rtop = rolled
        .vertices
        .iter()
        .map(|v| v[1])
        .fold(f32::NEG_INFINITY, f32::max);
    assert!((rtop - 10.0).abs() < 1e-2, "rolled top {rtop}");

    let mut bad = obj.clone();
    bad.scale_x = 0.0;
    assert!(bad.validate().is_err());
    bad.scale_x = 1.0;
    bad.rotation_z_deg = f32::NAN;
    assert!(bad.validate().is_err());
}

#[test]
fn project_roundtrip_keeps_extended_transform_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transform.terrane");
    let mut project = terrane_core::Project::new(hf(17, 17, 0.2));
    let mut obj = MeshObject::new(
        "box",
        MeshObjectKind::Box {
            width: 10.0,
            depth: 20.0,
            height: 30.0,
        },
        [0.25, 0.75],
    );
    obj.rotation_deg = 15.0;
    obj.rotation_x_deg = -20.0;
    obj.rotation_z_deg = 35.0;
    obj.scale = 1.5;
    obj.scale_x = 0.5;
    obj.scale_y = 2.0;
    obj.scale_z = 3.0;
    project.objects.push(obj.clone());
    terrane_core::format::save_project(&path, &project).unwrap();
    let loaded = terrane_core::format::load_project(&path).unwrap();
    assert_eq!(loaded.objects.len(), 1);
    assert_eq!(loaded.objects[0], obj);
}
