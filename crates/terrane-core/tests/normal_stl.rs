use tempfile::tempdir;
use terrane_core::format::{load_project, save_project, Project};
use terrane_core::interchange::{map_planes, write_raster, GeoRef, RasterFormat};
use terrane_core::maps::{self, MapKind};
use terrane_core::objects::{
    load_stl_file, parse_stl, parse_stl_ascii, parse_stl_binary, MeshObjectKind,
};
use terrane_core::{validate_objects, Heightfield, MeshObject, Meta};

fn meta() -> Meta {
    Meta {
        name: "normal-stl".into(),
        world_size_m: 1000.0,
        height_scale_m: 200.0,
        sea_level_m: 0.0,
        seed: 4,
    }
}

fn flat(n: usize) -> Heightfield {
    let mut hf = Heightfield::new(n, n, 0.5, meta()).unwrap();
    hf.data.fill(0.5);
    hf
}

#[test]
fn normal_map_is_flat_for_flat_ground() {
    let hf = flat(16);
    let normal = maps::normal_map(&hf, 1.0).unwrap();
    assert_eq!(normal.len(), 16 * 16 * 3);
    for px in normal.chunks_exact(3) {
        assert_eq!(px, [128, 128, 255]);
    }
    assert_eq!(maps::MapKind::parse("normal").unwrap(), MapKind::Normal);
    assert_eq!(MapKind::Normal.name(), "normal");
}

#[test]
fn normal_map_encodes_slope_direction_and_strength() {
    let n = 32;
    // Ramp rising to the east: the surface normal tilts west, so R < 128.
    let mut data = vec![0.0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            data[y * n + x] = 0.2 + 0.6 * x as f32 / (n - 1) as f32;
        }
    }
    let hf = Heightfield::from_data(n, n, data.clone(), meta()).unwrap();
    let normal = maps::normal_map(&hf, 1.0).unwrap();
    let centre = (n / 2 * n + n / 2) * 3;
    assert!(
        normal[centre] < 128,
        "east-facing ramp R={}",
        normal[centre]
    );
    assert!((normal[centre + 1] as i32 - 128).abs() <= 1);
    assert!(normal[centre + 2] > 128 && normal[centre + 2] < 255);
    // Every encoded vector is unit length within rounding.
    for px in normal.chunks_exact(3) {
        let v = [
            px[0] as f32 / 255.0 * 2.0 - 1.0,
            px[1] as f32 / 255.0 * 2.0 - 1.0,
            px[2] as f32 / 255.0 * 2.0 - 1.0,
        ];
        let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        assert!((len - 1.0).abs() < 0.03, "normal length {len}");
    }

    // Ramp rising to the north (smaller y): normal tilts south, so G < 128.
    let mut north = vec![0.0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            north[y * n + x] = 0.2 + 0.6 * (n - 1 - y) as f32 / (n - 1) as f32;
        }
    }
    let hf2 = Heightfield::from_data(n, n, north, meta()).unwrap();
    let normal2 = maps::normal_map(&hf2, 1.0).unwrap();
    assert!(
        normal2[centre + 1] < 128,
        "north-rising G={}",
        normal2[centre + 1]
    );

    // Strength zero is flat; larger strength pushes the red channel further.
    let zero = maps::normal_map(&hf, 0.0).unwrap();
    assert!(zero.chunks_exact(3).all(|p| p == [128, 128, 255]));
    let strong = maps::normal_map(&hf, 4.0).unwrap();
    assert!(strong[centre] < normal[centre]);
    assert!(maps::normal_map(&hf, -1.0).is_err());
    assert!(maps::normal_map(&hf, 17.0).is_err());
    assert_eq!(normal, maps::normal_map(&hf, 1.0).unwrap());
}

#[test]
fn normal_map_saves_png_and_enters_raster_exports() {
    let dir = tempdir().unwrap();
    let n = 24;
    let mut data = vec![0.0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            data[y * n + x] = 0.5 + 0.3 * ((x + y) as f32 / n as f32).sin();
        }
    }
    let hf = Heightfield::from_data(n, n, data, meta()).unwrap();
    let png = dir.path().join("normal.png");
    maps::save_normal_map_png(&hf, &png, 1.5).unwrap();
    let bytes = std::fs::read(&png).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let png1 = dir.path().join("normal1.png");
    maps::save_normal_map_png(&hf, &png1, 1.0).unwrap();
    assert_ne!(bytes, std::fs::read(&png1).unwrap());

    let (channels, planes) = map_planes(&hf, MapKind::Normal).unwrap();
    assert_eq!(channels, vec!["R", "G", "B"]);
    assert_eq!(planes.len(), 3);
    assert!(planes[0].len() == n * n);

    let geo = GeoRef::from_heightfield(&hf, 0.0, 0.0, None).unwrap();
    for (format, path) in [
        (RasterFormat::Exr16, "n.exr"),
        (RasterFormat::Tiff16, "n.tif"),
        (RasterFormat::GeoTiff16, "n-geo.tif"),
        (RasterFormat::Tiff32, "n32.tif"),
    ] {
        let info = write_raster(
            &dir.path().join(path),
            &hf,
            format,
            MapKind::Normal,
            Some(geo.clone()),
        )
        .unwrap();
        assert_eq!(info.map, "normal");
        assert_eq!(info.channels, 3);
    }
    let info = write_raster(
        &dir.path().join("n-plain.exr"),
        &hf,
        RasterFormat::Exr16,
        MapKind::Normal,
        None,
    )
    .unwrap();
    assert_eq!(info.map, "normal");
}

fn box_binary_stl() -> Vec<u8> {
    // Unit cube from 12 triangles, binary STL.
    let v = [
        [0.0f32, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 1.0, 1.0],
    ];
    let tris: [[usize; 3]; 12] = [
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    let mut bytes = vec![0u8; 80];
    bytes[..14].copy_from_slice(b"terrane cube\0\0");
    bytes.extend_from_slice(&12u32.to_le_bytes());
    for t in tris {
        bytes.extend_from_slice(&[0u8; 12]); // normal
        for idx in t {
            for c in v[idx] {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&[0u8; 2]);
    }
    bytes
}

fn tetra_ascii_stl() -> String {
    "solid tetra\n\
     facet normal 0 0 -1\n outer loop\n  vertex 0 0 0\n  vertex 1 0 0\n  vertex 0 1 0\n endloop\n endfacet\n\
     facet normal 0 -1 0\n outer loop\n  vertex 0 0 0\n  vertex 0 1 0\n  vertex 0 0 1\n endloop\n endfacet\n\
     facet normal -1 0 0\n outer loop\n  vertex 0 0 0\n  vertex 0 0 1\n  vertex 1 0 0\n endloop\n endfacet\n\
     facet normal 1 1 1\n outer loop\n  vertex 1 0 0\n  vertex 0 0 1\n  vertex 0 1 0\n endloop\n endfacet\n\
     endsolid tetra\n"
        .to_string()
}

#[test]
fn binary_stl_imports_and_dedupes_vertices() {
    let bytes = box_binary_stl();
    let kind = parse_stl(&bytes).unwrap();
    let MeshObjectKind::Stl {
        vertices,
        triangles,
    } = &kind
    else {
        panic!("expected STL kind");
    };
    assert_eq!(vertices.len(), 8, "cube corners are merged");
    assert_eq!(triangles.len(), 12);
    assert_eq!(kind.as_str(), "stl");
    kind.validate().unwrap();
    let (lv, lt) = kind.local_mesh();
    assert_eq!((lv.len(), lt.len()), (8, 12));
    // The binary parser and direct binary entry point agree.
    let direct = parse_stl_binary(&bytes).unwrap();
    assert_eq!(direct, kind);
}

#[test]
fn ascii_stl_imports_multiple_facets() {
    let text = tetra_ascii_stl();
    let kind = parse_stl(text.as_bytes()).unwrap();
    let MeshObjectKind::Stl {
        vertices,
        triangles,
    } = &kind
    else {
        panic!("expected STL kind");
    };
    assert_eq!(vertices.len(), 4);
    assert_eq!(triangles.len(), 4);
    assert_eq!(parse_stl_ascii(&text).unwrap(), kind);
}

#[test]
fn stl_import_rejects_bad_files_with_clear_errors() {
    let bytes = box_binary_stl();
    assert!(parse_stl(&bytes[..bytes.len() - 3]).is_err());
    let mut zero = bytes[..84].to_vec();
    zero[80..84].copy_from_slice(&0u32.to_le_bytes());
    let err = parse_stl_bytes_err(&zero);
    assert!(err.contains("no triangles"), "{err}");
    let err = parse_stl_bytes_err(&[0u8; 10]);
    assert!(err.contains("too short") || err.contains("STL"), "{err}");
    let bad_ascii = "solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nendloop\nendfacet\nendsolid\n";
    let err = parse_stl_ascii(bad_ascii).unwrap_err().to_string();
    assert!(err.contains("expected 3"), "{err}");
    let no_faces = "solid empty\nendsolid empty\n";
    let err = parse_stl(no_faces.as_bytes()).unwrap_err().to_string();
    assert!(err.contains("no facets"), "{err}");
    let nan = "solid bad\nfacet normal 0 0 1\nouter loop\nvertex 0 0 NaN\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid\n";
    let err = parse_stl_ascii(nan).unwrap_err().to_string();
    assert!(err.contains("not finite"), "{err}");
}

fn parse_stl_bytes_err(bytes: &[u8]) -> String {
    match parse_stl(bytes) {
        Ok(_) => String::new(),
        Err(e) => e.to_string(),
    }
}

#[test]
fn stl_object_loads_from_file_and_roundtrips_project() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cube.stl");
    std::fs::write(&path, box_binary_stl()).unwrap();
    let kind = load_stl_file(&path).unwrap();
    let obj = MeshObject::new("cube", kind, [0.5, 0.5]);
    validate_objects(&[obj.clone()]).unwrap();
    let hf = flat(32);
    let mesh = obj.world_mesh(&hf).unwrap();
    assert_eq!(mesh.vertices.len(), 8);
    assert_eq!(mesh.triangles.len(), 12);

    let mut project = Project::new(hf);
    project.objects.push(obj);
    let saved = dir.path().join("stl.terrane");
    save_project(&saved, &project).unwrap();
    let loaded = load_project(&saved).unwrap();
    assert_eq!(loaded.objects.len(), 1);
    assert_eq!(loaded.objects[0].kind.as_str(), "stl");
    assert_eq!(loaded.objects[0].kind, project.objects[0].kind);

    let err = load_stl_file(&dir.path().join("missing.stl")).unwrap_err();
    assert!(err.to_string().contains("I/O"), "{err}");
}
