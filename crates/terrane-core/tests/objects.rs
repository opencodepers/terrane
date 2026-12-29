use terrane_core::format::{load_project, save_project, Project};
use terrane_core::{
    export_obj_scene, export_stl_scene, load_obj_file, object_footprint_mask, parse_obj,
    render_meshes, scene_meshes, validate_objects, Heightfield, MeshObject, MeshObjectKind, Meta,
};

fn flat(n: usize) -> Heightfield {
    let meta = Meta {
        name: "objects".into(),
        world_size_m: 1000.0,
        height_scale_m: 100.0,
        sea_level_m: 0.0,
        seed: 2,
    };
    let mut hf = Heightfield::new(n, n, 0.3, meta).unwrap();
    hf.data.fill(0.3);
    hf
}

#[test]
fn primitive_kinds_build_valid_meshes() {
    let hf = flat(32);
    let box_obj = MeshObject::new(
        "crate",
        MeshObjectKind::Box {
            width: 10.0,
            depth: 6.0,
            height: 4.0,
        },
        [0.25, 0.25],
    );
    let cyl = MeshObject::new(
        "tower",
        MeshObjectKind::Cylinder {
            radius: 3.0,
            height: 12.0,
            segments: 12,
        },
        [0.5, 0.5],
    );
    let cone = MeshObject::new(
        "peak",
        MeshObjectKind::Cone {
            radius: 5.0,
            height: 9.0,
            segments: 8,
        },
        [0.75, 0.75],
    );
    let objs = vec![box_obj, cyl, cone];
    validate_objects(&objs).unwrap();
    let meshes = scene_meshes(&hf, &objs).unwrap();
    assert_eq!(meshes.len(), 3);
    // Box has 24 vertices and 12 triangles.
    assert_eq!(meshes[0].vertices.len(), 24);
    assert_eq!(meshes[0].triangles.len(), 12);
    // Cylinder side (n quads) + two caps of n triangles.
    assert_eq!(meshes[1].triangles.len(), 12 * 2 + 12 * 2);
    assert_eq!(meshes[2].triangles.len(), 8 + 8);
    for m in &meshes {
        for t in &m.triangles {
            for &i in t {
                assert!((i as usize) < m.vertices.len());
            }
        }
    }
    // World placement: export coordinates put terrain corner at the origin,
    // and the box base snaps to 0.3 * 100 = 30 m.
    let m = &meshes[0];
    let min_x = m.vertices.iter().map(|v| v[0]).fold(f32::MAX, f32::min);
    let max_x = m.vertices.iter().map(|v| v[0]).fold(f32::MIN, f32::max);
    let min_y = m.vertices.iter().map(|v| v[1]).fold(f32::MAX, f32::min);
    let max_y = m.vertices.iter().map(|v| v[1]).fold(f32::MIN, f32::max);
    assert!((min_x - 245.0).abs() < 1e-3);
    assert!((max_x - 255.0).abs() < 1e-3);
    assert!((min_y - 30.0).abs() < 1e-3);
    assert!((max_y - 34.0).abs() < 1e-3);
}

#[test]
fn rotation_scale_snap_and_offset_work() {
    let hf = flat(32);
    let mut obj = MeshObject::new(
        "marker",
        MeshObjectKind::Box {
            width: 4.0,
            depth: 2.0,
            height: 1.0,
        },
        [0.5, 0.5],
    );
    obj.rotation_deg = 90.0;
    obj.scale = 2.0;
    obj.offset_m = 1.5;
    let m = obj.world_mesh(&hf).unwrap();
    let xs: Vec<f32> = m.vertices.iter().map(|v| v[0]).collect();
    let zs: Vec<f32> = m.vertices.iter().map(|v| v[2]).collect();
    let w = xs.iter().fold(f32::MIN, |a, b| a.max(*b)) - xs.iter().fold(f32::MAX, |a, b| a.min(*b));
    let d = zs.iter().fold(f32::MIN, |a, b| a.max(*b)) - zs.iter().fold(f32::MAX, |a, b| a.min(*b));
    // 90 degrees swaps width and depth, scale 2 doubles them.
    assert!((w - 4.0).abs() < 1e-3);
    assert!((d - 8.0).abs() < 1e-3);
    let min_y = m.vertices.iter().map(|v| v[1]).fold(f32::MAX, f32::min);
    assert!((min_y - 31.5).abs() < 1e-3);

    let mut floating = obj.clone();
    floating.snap_to_terrain = false;
    floating.offset_m = 0.0;
    let fm = floating.world_mesh(&hf).unwrap();
    assert!(fm
        .vertices
        .iter()
        .all(|v| v[1] >= 0.0 && v[1] <= 2.0 + 1e-4));

    // Render coordinates centre the terrain on the origin.
    let rm = obj.render_mesh(&hf).unwrap();
    let mean_x: f32 = rm.vertices.iter().map(|v| v[0]).sum::<f32>() / rm.vertices.len() as f32;
    let mean_z: f32 = rm.vertices.iter().map(|v| v[2]).sum::<f32>() / rm.vertices.len() as f32;
    assert!(mean_x.abs() < 1e-2 && mean_z.abs() < 1e-2);
}

#[test]
fn obj_import_parses_faces_uvs_negatives_and_polygons() {
    let text = "\
# pyramid
v 0 0 0
v 1 0 0
v 1 0 1
v 0 0 1
v 0.5 1 0.5
f 1 2 3 4
f 2/1 5/1 3/1
f -4//1 -2//1 -1//1
";
    let kind = parse_obj(text).unwrap();
    match &kind {
        MeshObjectKind::Obj {
            vertices,
            triangles,
        } => {
            assert_eq!(vertices.len(), 5);
            assert_eq!(triangles.len(), 4);
            assert_eq!(triangles[0], [0, 1, 2]);
            assert_eq!(triangles[1], [0, 2, 3]);
            assert_eq!(triangles[2], [1, 4, 2]);
            assert_eq!(triangles[3], [1, 3, 4]);
        }
        _ => panic!("expected Obj"),
    }
    assert_eq!(kind.as_str(), "obj");
    assert!(parse_obj("v 0 0 0\n").is_err());
    assert!(parse_obj("v 0 0 0\nv 1 0 0\nv 0 0 1\nf 1 2 9\n").is_err());
    assert!(parse_obj("v 0 0 x\nf 1 1 1\n").is_err());
}

#[test]
fn obj_file_import_and_validation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tetra.obj");
    std::fs::write(
        &path,
        "v 0 0 0\nv 1 0 0\nv 0 0 1\nv 0 1 0\nf 1 3 2\nf 1 2 4\nf 2 3 4\nf 3 1 4\n",
    )
    .unwrap();
    let kind = load_obj_file(&path).unwrap();
    let obj = MeshObject::new("tetra", kind, [0.5, 0.5]);
    let hf = flat(16);
    let m = obj.world_mesh(&hf).unwrap();
    assert_eq!(m.vertices.len(), 4);
    assert_eq!(m.triangles.len(), 4);
    assert!(load_obj_file(&dir.path().join("missing.obj")).is_err());

    let mut bad_name = obj.clone();
    bad_name.name = "bad:name".into();
    assert!(validate_objects(&[bad_name]).is_err());
    let mut bad_pos = obj.clone();
    bad_pos.position = [1.5, 0.5];
    assert!(validate_objects(&[bad_pos]).is_err());
    let mut bad_scale = obj.clone();
    bad_scale.scale = 0.0;
    assert!(validate_objects(&[bad_scale]).is_err());
    let mut bad_box = obj.clone();
    bad_box.kind = MeshObjectKind::Box {
        width: -1.0,
        depth: 1.0,
        height: 1.0,
    };
    assert!(validate_objects(&[bad_box]).is_err());
    let mut bad_seg = obj.clone();
    bad_seg.kind = MeshObjectKind::Cone {
        radius: 1.0,
        height: 1.0,
        segments: 2,
    };
    assert!(validate_objects(&[bad_seg]).is_err());
    let dup = vec![obj.clone(), obj];
    assert!(validate_objects(&dup).is_err());
}

#[test]
fn scene_export_includes_objects_in_obj_and_stl() {
    let hf = flat(17);
    let objs = vec![
        MeshObject::new(
            "crate",
            MeshObjectKind::Box {
                width: 10.0,
                depth: 10.0,
                height: 5.0,
            },
            [0.5, 0.5],
        ),
        MeshObject::new(
            "post",
            MeshObjectKind::Cylinder {
                radius: 2.0,
                height: 8.0,
                segments: 6,
            },
            [0.2, 0.2],
        ),
    ];
    let dir = tempfile::tempdir().unwrap();
    let obj_path = dir.path().join("scene.obj");
    export_obj_scene(&hf, &objs, &obj_path, 1).unwrap();
    let text = std::fs::read_to_string(&obj_path).unwrap();
    assert!(text.contains("o terrain"));
    assert!(text.contains("o crate"));
    assert!(text.contains("o post"));
    assert!(text.contains("# objects 36"));
    let obj_faces = text.lines().filter(|l| l.starts_with("f ")).count();
    let terrain_tris = 16 * 16 * 2;
    assert_eq!(obj_faces, terrain_tris + 12 + 24);

    let plain = dir.path().join("plain.obj");
    terrane_core::export_obj(&hf, &plain, 1).unwrap();
    let plain_text = std::fs::read_to_string(&plain).unwrap();
    assert_eq!(
        plain_text.lines().filter(|l| l.starts_with("f ")).count(),
        terrain_tris
    );

    let stl_path = dir.path().join("scene.stl");
    export_stl_scene(&hf, &objs, &stl_path, 1).unwrap();
    let bytes = std::fs::read(&stl_path).unwrap();
    assert_eq!(bytes.len(), 84 + (terrain_tris + 12 + 24) * 50);
    let tris = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
    assert_eq!(tris, terrain_tris + 36);
    let plain_stl = dir.path().join("plain.stl");
    terrane_core::export_stl(&hf, &plain_stl, 1).unwrap();
    assert_eq!(
        std::fs::read(&plain_stl).unwrap().len(),
        84 + terrain_tris * 50
    );

    // Render meshes use centred coordinates.
    let rm = render_meshes(&hf, &objs).unwrap();
    assert_eq!(rm.len(), 2);
    assert!(rm[0].vertices.iter().all(|v| v[0].abs() <= 6.0));
}

#[test]
fn footprint_mask_marks_object_positions() {
    let hf = flat(32);
    let obj = MeshObject::new(
        "tower",
        MeshObjectKind::Box {
            width: 100.0,
            depth: 100.0,
            height: 20.0,
        },
        [0.5, 0.5],
    );
    let mask = object_footprint_mask(&hf, &[obj]).unwrap();
    assert_eq!(mask.len(), 32 * 32);
    let centre = mask[16 * 32 + 16];
    assert_eq!(centre, 1.0);
    assert_eq!(mask[0], 0.0);
}

#[test]
fn objects_roundtrip_in_v5_project() {
    let hf = flat(17);
    let mut project = Project::new(hf);
    let obj = MeshObject {
        rotation_deg: 35.0,
        scale: 1.5,
        snap_to_terrain: false,
        offset_m: 2.0,
        ..MeshObject::new(
            "shrine",
            parse_obj("v 0 0 0\nv 2 0 0\nv 0 2 0\nv 0 0 2\nf 1 2 3\nf 1 2 4\nf 2 3 4\nf 1 3 4\n")
                .unwrap(),
            [0.4, 0.6],
        )
    };
    project.objects.push(obj.clone());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("obj.terrane");
    save_project(&path, &project).unwrap();
    let (version, header) = terrane_core::format::read_header(&path).unwrap();
    assert_eq!(version, terrane_core::format::FORMAT_VERSION);
    assert_eq!(header["objects"][0]["name"], "shrine");
    assert_eq!(header["objects"][0]["kind"]["type"], "obj");
    let loaded = load_project(&path).unwrap();
    assert_eq!(loaded.objects, vec![obj]);
    assert_eq!(loaded, project);
}
