use terrane_core::generator::{FbmParams, Generator};
use terrane_core::graph::{Connection, Endpoint, Node, NodeGraph, NodeKind, PortType};
use terrane_core::{Heightfield, Meta};

fn fbm(seed: u64) -> Generator {
    Generator::Fbm(FbmParams {
        seed,
        frequency: 3.0,
        octaves: 5,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    })
}

fn tile_graph(cols: u32, rows: u32) -> NodeGraph {
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new(
            "tile1",
            NodeKind::Tile {
                generator: fbm(11),
                cols,
                rows,
            },
            0.0,
            0.0,
        ),
        Node::new("out", NodeKind::Output, 160.0, 0.0),
    ];
    g.connections = vec![Connection::new(
        Endpoint::new("tile1", "height"),
        Endpoint::new("out", "height"),
    )];
    g
}

#[test]
fn tile_node_outputs_identical_heightfield_to_full_world_generator() {
    let meta = Meta {
        name: "tiled".into(),
        seed: 11,
        ..Meta::default()
    };
    let full = fbm(11).generate(64, 64, meta.clone()).unwrap();
    for (cols, rows) in [(1, 1), (2, 2), (4, 2)] {
        let g = tile_graph(cols, rows);
        g.validate().unwrap();
        let out = g.run(64, 64, meta.clone()).unwrap();
        assert_eq!(out.heightfield.data, full.data, "{cols}x{rows} tiles");
        assert_eq!(out.heightfield.width, 64);
        assert_eq!(out.heightfield.height, 64);
        assert!(out.order.contains(&"tile1".to_string()));
    }
}

#[test]
fn tile_node_rejects_grids_it_cannot_split_evenly_or_small_tiles() {
    let meta = Meta::default();
    let err = tile_graph(2, 2)
        .run(65, 64, meta.clone())
        .unwrap_err()
        .to_string();
    assert!(err.contains("does not divide evenly"), "{err}");
    let err = tile_graph(8, 1)
        .run(64, 64, meta.clone())
        .unwrap_err()
        .to_string();
    assert!(err.contains("smaller than 16x16"), "{err}");
    let bad = tile_graph(0, 2);
    let err = bad.validate().unwrap_err().to_string();
    assert!(err.contains("between 1 and 16"), "{err}");
}

#[test]
fn tile_node_ports_roundtrip_and_defaults() {
    let g = tile_graph(3, 2);
    let text = serde_json::to_string(&g).unwrap();
    assert!(text.contains("\"type\":\"tile\""));
    let back: NodeGraph = serde_json::from_str(&text).unwrap();
    assert_eq!(back, g);
    let node = back.node("tile1").unwrap();
    assert_eq!(node.kind.type_name(), "tile");
    assert!(node.kind.inputs().is_empty());
    let outs = node.kind.outputs();
    assert_eq!(outs.len(), 1);
    assert_eq!(outs[0].name, "height");
    assert_eq!(outs[0].ty, PortType::Heightfield);

    let defaults: NodeGraph = serde_json::from_value(serde_json::json!({
        "format": "terrane-graph",
        "version": 1,
        "nodes": [
            {"id": "tile1", "kind": {"type": "tile", "generator": {"type": "fbm", "seed": 1, "frequency": 2.0, "octaves": 4, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}}},
            {"id": "out", "kind": {"type": "output"}}
        ],
        "connections": [{"from": {"node": "tile1", "port": "height"}, "to": {"node": "out", "port": "height"}}]
    }))
    .unwrap();
    match &defaults.node("tile1").unwrap().kind {
        NodeKind::Tile { cols, rows, .. } => {
            assert_eq!((*cols, *rows), (2, 2));
        }
        other => panic!("expected tile, got {other:?}"),
    }
    let out = defaults.run(32, 32, Meta::default()).unwrap();
    assert_eq!(out.heightfield.data.len(), 32 * 32);
    assert!(Heightfield::from_data(32, 32, out.heightfield.data, Meta::default()).is_ok());
}
