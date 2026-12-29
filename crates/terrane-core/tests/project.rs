use serde_json::json;
use terrane_core::format::{
    self, load, load_project, parse, parse_project, save, save_project, save_with_graph, Project,
};
use terrane_core::graph::NodeGraph;
use terrane_core::{Heightfield, Meta};

fn meta() -> Meta {
    Meta {
        name: "project".into(),
        world_size_m: 1024.0,
        height_scale_m: 300.0,
        sea_level_m: 5.0,
        seed: 9,
    }
}

fn hf() -> Heightfield {
    let mut h = Heightfield::new(32, 24, 0.25, meta()).unwrap();
    let cells = h.data.len();
    for (i, v) in h.data.iter_mut().enumerate() {
        *v = (i as f32 / cells as f32).clamp(0.0, 1.0);
    }
    h
}

fn simple_graph() -> NodeGraph {
    serde_json::from_value(json!({
        "format": "terrane-graph",
        "version": 1,
        "nodes": [
            {"id": "gen", "kind": {"type": "generator", "generator": {"type": "fbm", "seed": 3, "frequency": 2.0, "octaves": 4, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}}, "x": 0.0, "y": 0.0},
            {"id": "out", "kind": {"type": "output"}, "x": 100.0, "y": 0.0}
        ],
        "connections": [
            {"from": {"node": "gen", "port": "height"}, "to": {"node": "out", "port": "height"}}
        ]
    }))
    .unwrap()
}

fn v1_bytes(hf: &Heightfield) -> Vec<u8> {
    let header = json!({
        "format": "terrane",
        "width": hf.width,
        "height": hf.height,
        "channels": ["height"],
        "meta": hf.meta,
    });
    let header_bytes = serde_json::to_vec(&header).unwrap();
    let mut buf = Vec::new();
    buf.extend_from_slice(b"TERRANE\0");
    buf.extend_from_slice(&1u32.to_le_bytes());
    buf.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(&header_bytes);
    for v in &hf.data {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    let crc = crc32fast::hash(&buf);
    buf.extend_from_slice(&crc.to_le_bytes());
    buf
}

#[test]
fn v1_files_load_and_rewrite_as_v4() {
    let original = hf();
    let bytes = v1_bytes(&original);
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 1);
    let loaded = parse(&bytes).unwrap();
    assert_eq!(loaded, original);
    let project = parse_project(&bytes).unwrap();
    assert!(project.graph.is_none());
    assert_eq!(project.heightfield, original);

    // Rewriting turns it into a v3 file that loads the same heights.
    let dir = tempfile::tempdir().unwrap();
    let v1_path = dir.path().join("old.terrane");
    std::fs::write(&v1_path, &bytes).unwrap();
    let loaded_again = load(&v1_path).unwrap();
    assert_eq!(loaded_again, original);
    let v3_path = dir.path().join("new.terrane");
    save(&v3_path, &loaded_again).unwrap();
    let rewritten = std::fs::read(&v3_path).unwrap();
    assert_eq!(
        u32::from_le_bytes(rewritten[8..12].try_into().unwrap()),
        terrane_core::format::FORMAT_VERSION
    );
    let (version, header) = format::read_header(&v3_path).unwrap();
    assert_eq!(version, terrane_core::format::FORMAT_VERSION);
    assert!(header.get("graph").is_none());
    assert_eq!(load(&v3_path).unwrap(), original);
}

#[test]
fn project_save_and_load_roundtrip_with_graph_and_maps() {
    let mut h = hf();
    let cells = h.cells();
    h.maps.erosion = vec![0.1; cells];
    h.maps.deposition = vec![0.2; cells];
    h.maps.flow = vec![0.3; cells];
    h.maps.wetness = vec![0.4; cells];
    h.maps.sediment =
        terrane_core::sediment_map(&h.maps.erosion, &h.maps.deposition, &h.maps.flow, cells);
    let graph = simple_graph();
    let project = Project {
        heightfield: h.clone(),
        graph: Some(graph.clone()),
        masks: Vec::new(),
        splat: None,
        textures: Vec::new(),
        albedo: Default::default(),
        rivers: Vec::new(),
        roads: Vec::new(),
        objects: Vec::new(),
        materials: Vec::new(),
        pads: Vec::new(),
        extra_header: Default::default(),
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("with-graph.terrane");
    save_project(&path, &project).unwrap();
    let loaded = load_project(&path).unwrap();
    assert_eq!(loaded.graph, Some(graph));
    assert_eq!(loaded.heightfield, h);
    assert_eq!(load(&path).unwrap(), h);
    let (version, header) = format::read_header(&path).unwrap();
    assert_eq!(version, terrane_core::format::FORMAT_VERSION);
    assert_eq!(header["graph"]["format"], "terrane-graph");
    assert_eq!(header["channels"].as_array().unwrap().len(), 5);
}

#[test]
fn saving_an_invalid_graph_is_rejected() {
    let h = hf();
    let bad = NodeGraph::new(); // no output node
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.terrane");
    let err = save_with_graph(&path, &h, Some(&bad))
        .unwrap_err()
        .to_string();
    assert!(err.contains("exactly one output"), "{err}");
    assert!(!path.exists());
    let project = Project {
        heightfield: h,
        graph: Some(bad),
        masks: Vec::new(),
        splat: None,
        textures: Vec::new(),
        albedo: Default::default(),
        rivers: Vec::new(),
        roads: Vec::new(),
        objects: Vec::new(),
        materials: Vec::new(),
        pads: Vec::new(),
        extra_header: Default::default(),
    };
    let err = save_project(&path, &project).unwrap_err().to_string();
    assert!(err.contains("exactly one output"), "{err}");
}

#[test]
fn v2_header_with_invalid_embedded_graph_is_rejected_on_load() {
    let h = hf();
    let header = json!({
        "format": "terrane",
        "width": h.width,
        "height": h.height,
        "channels": ["height"],
        "meta": h.meta,
        "graph": {"format": "terrane-graph", "version": 1, "nodes": [], "connections": []}
    });
    let header_bytes = serde_json::to_vec(&header).unwrap();
    let mut buf = Vec::new();
    buf.extend_from_slice(b"TERRANE\0");
    buf.extend_from_slice(&2u32.to_le_bytes());
    buf.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(&header_bytes);
    for v in &h.data {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    let crc = crc32fast::hash(&buf);
    buf.extend_from_slice(&crc.to_le_bytes());
    let err = parse_project(&buf).unwrap_err().to_string();
    assert!(err.contains("invalid node graph"), "{err}");
    assert!(err.contains("exactly one output"), "{err}");
    assert!(parse(&buf).is_err());
}
