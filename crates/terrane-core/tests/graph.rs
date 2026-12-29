use terrane_core::erosion::{erode_hydraulic, erode_thermal, strata_hardness};
use terrane_core::format;
use terrane_core::generator::{FbmParams, Generator, Op, Operand, RidgedParams};
use terrane_core::graph::{Connection, Endpoint, Node, NodeGraph, NodeKind};
use terrane_core::{generate, ErosionParams, Heightfield, Meta, ThermalParams};

fn meta() -> Meta {
    Meta {
        name: "graph-test".into(),
        world_size_m: 1024.0,
        height_scale_m: 300.0,
        sea_level_m: 10.0,
        seed: 7,
    }
}

fn fbm(seed: u64) -> Generator {
    Generator::Fbm(FbmParams {
        seed,
        frequency: 2.6,
        octaves: 6,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    })
}

fn ridged(seed: u64) -> Generator {
    Generator::Ridged(RidgedParams {
        seed,
        frequency: 3.2,
        octaves: 5,
        lacunarity: 2.1,
        gain: 0.52,
        offset: 0.0,
    })
}

fn chain_graph() -> NodeGraph {
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new("gen1", NodeKind::Generator { generator: fbm(7) }, 0.0, 0.0),
        Node::new(
            "gen2",
            NodeKind::Generator {
                generator: ridged(38),
            },
            0.0,
            80.0,
        ),
        Node::new(
            "op1",
            NodeKind::Operation {
                op: Op::Blend {
                    layer: Operand::Constant { value: 0.5 },
                    amount: 0.42,
                },
            },
            180.0,
            40.0,
        ),
        Node::new(
            "op2",
            NodeKind::Operation {
                op: Op::Curve {
                    points: vec![
                        [0.0, 0.0],
                        [0.3, 0.24],
                        [0.55, 0.58],
                        [0.78, 0.86],
                        [1.0, 1.0],
                    ],
                },
            },
            180.0,
            160.0,
        ),
        Node::new(
            "op3",
            NodeKind::Operation {
                op: Op::AutoLevel {
                    low_percentile: 0.5,
                    high_percentile: 99.5,
                },
            },
            180.0,
            240.0,
        ),
        Node::new("out", NodeKind::Output, 360.0, 160.0),
    ];
    let links = [
        ("gen1", "height", "op1", "height"),
        ("gen2", "height", "op1", "layer"),
        ("op1", "height", "op2", "height"),
        ("op2", "height", "op3", "height"),
        ("op3", "height", "out", "height"),
    ];
    for (from, fp, to, tp) in links {
        g.connections.push(Connection::new(
            Endpoint::new(from, fp),
            Endpoint::new(to, tp),
        ));
    }
    g
}

fn bits(hf: &Heightfield) -> Vec<u32> {
    hf.data.iter().map(|v| v.to_bits()).collect()
}

#[test]
fn graph_matches_equivalent_pipeline_bit_for_bit() {
    let graph = chain_graph();
    graph.validate().unwrap();
    let out = graph.run(96, 72, meta()).unwrap();
    let ops = vec![
        Op::Blend {
            layer: Operand::Generator {
                generator: ridged(38),
            },
            amount: 0.42,
        },
        Op::Curve {
            points: vec![
                [0.0, 0.0],
                [0.3, 0.24],
                [0.55, 0.58],
                [0.78, 0.86],
                [1.0, 1.0],
            ],
        },
        Op::AutoLevel {
            low_percentile: 0.5,
            high_percentile: 99.5,
        },
    ];
    let direct = generate(&fbm(7), &ops, 96, 72, meta()).unwrap();
    assert_eq!(bits(&out.heightfield), bits(&direct));
    assert_eq!(out.evaluated_nodes, 6);
}

#[test]
fn graph_evaluation_is_deterministic() {
    let graph = chain_graph();
    let a = graph.run(64, 64, meta()).unwrap();
    let b = graph.run(64, 64, meta()).unwrap();
    assert_eq!(bits(&a.heightfield), bits(&b.heightfield));
    assert_eq!(a.order, b.order);
}

#[test]
fn graph_erosion_and_thermal_match_core_pipeline() {
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new("gen", NodeKind::Generator { generator: fbm(11) }, 0.0, 0.0),
        Node::new(
            "ero",
            NodeKind::Erosion {
                params: ErosionParams {
                    droplets: 300,
                    seed: 3,
                    ..ErosionParams::default()
                },
            },
            0.0,
            80.0,
        ),
        Node::new(
            "thm",
            NodeKind::Thermal {
                params: ThermalParams {
                    talus_angle_deg: 32.0,
                    iterations: 4,
                    rate: 0.5,
                },
                strata: Some(5),
            },
            0.0,
            160.0,
        ),
        Node::new("out", NodeKind::Output, 180.0, 100.0),
    ];
    for (from, to, port) in [
        ("gen", "ero", "height"),
        ("ero", "thm", "height"),
        ("thm", "out", "height"),
    ] {
        g.connections.push(Connection::new(
            Endpoint::new(from, "height"),
            Endpoint::new(to, port),
        ));
    }
    let out = g.run(48, 48, meta()).unwrap();

    let mut direct = fbm(11).generate(48, 48, meta()).unwrap();
    erode_hydraulic(
        &mut direct,
        &ErosionParams {
            droplets: 300,
            seed: 3,
            ..ErosionParams::default()
        },
    )
    .unwrap();
    let hardness = strata_hardness(&direct, 5, meta().seed.wrapping_add(41)).unwrap();
    erode_thermal(
        &mut direct,
        &ThermalParams {
            talus_angle_deg: 32.0,
            iterations: 4,
            rate: 0.5,
        },
        Some(&hardness),
    )
    .unwrap();
    assert_eq!(bits(&out.heightfield), bits(&direct));
    assert_eq!(out.heightfield.maps.erosion.len(), out.heightfield.cells());
    assert_eq!(
        out.heightfield
            .maps
            .flow
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>(),
        direct
            .maps
            .flow
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>()
    );
}

#[test]
fn connected_scalar_and_mask_override_op_parameters() {
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new("gen", NodeKind::Generator { generator: fbm(5) }, 0.0, 0.0),
        Node::new("scale", NodeKind::Scalar { value: 0.25 }, 0.0, 80.0),
        Node::new(
            "add",
            NodeKind::Operation {
                op: Op::Add {
                    layer: Operand::Constant { value: 0.5 },
                    scale: 99.0,
                },
            },
            180.0,
            20.0,
        ),
        Node::new("mask", NodeKind::Mask { value: 0.7 }, 180.0, 120.0),
        Node::new(
            "blend",
            NodeKind::Operation {
                op: Op::Blend {
                    layer: Operand::Constant { value: 0.1 },
                    amount: 0.01,
                },
            },
            360.0,
            20.0,
        ),
        Node::new("out", NodeKind::Output, 540.0, 20.0),
    ];
    for (from, fp, to, tp) in [
        ("gen", "height", "add", "height"),
        ("scale", "value", "add", "scale"),
        ("add", "height", "blend", "height"),
        ("mask", "value", "blend", "amount"),
        ("blend", "height", "out", "height"),
    ] {
        g.connections.push(Connection::new(
            Endpoint::new(from, fp),
            Endpoint::new(to, tp),
        ));
    }
    g.validate().unwrap();
    let out = g.run(64, 64, meta()).unwrap();
    let direct = generate(
        &fbm(5),
        &[
            Op::Add {
                layer: Operand::Constant { value: 0.5 },
                scale: 0.25,
            },
            Op::Blend {
                layer: Operand::Constant { value: 0.1 },
                amount: 0.7,
            },
        ],
        64,
        64,
        meta(),
    )
    .unwrap();
    assert_eq!(bits(&out.heightfield), bits(&direct));
}

#[test]
fn validation_rejects_cycles_type_mismatches_and_bad_outputs() {
    // Type mismatch: heightfield output into mask input.
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new("gen", NodeKind::Generator { generator: fbm(1) }, 0.0, 0.0),
        Node::new(
            "blend",
            NodeKind::Operation {
                op: Op::Blend {
                    layer: Operand::Constant { value: 0.5 },
                    amount: 0.5,
                },
            },
            0.0,
            0.0,
        ),
        Node::new("out", NodeKind::Output, 0.0, 0.0),
    ];
    g.connections.push(Connection::new(
        Endpoint::new("gen", "height"),
        Endpoint::new("blend", "amount"),
    ));
    let err = g.validate().unwrap_err().to_string();
    assert!(err.contains("type mismatch"), "{err}");

    // Cycle between two operations.
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new("a", NodeKind::Operation { op: Op::Invert }, 0.0, 0.0),
        Node::new("b", NodeKind::Operation { op: Op::Invert }, 0.0, 0.0),
        Node::new("out", NodeKind::Output, 0.0, 0.0),
    ];
    g.connections = vec![
        Connection::new(Endpoint::new("a", "height"), Endpoint::new("b", "height")),
        Connection::new(Endpoint::new("b", "height"), Endpoint::new("a", "height")),
        Connection::new(Endpoint::new("b", "height"), Endpoint::new("out", "height")),
    ];
    let err = g.validate().unwrap_err().to_string();
    assert!(err.contains("cycle"), "{err}");

    // No output node.
    let mut g = NodeGraph::new();
    g.nodes.push(Node::new(
        "gen",
        NodeKind::Generator { generator: fbm(1) },
        0.0,
        0.0,
    ));
    let err = g.validate().unwrap_err().to_string();
    assert!(err.contains("exactly one output"), "{err}");

    // Two output nodes.
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new("out1", NodeKind::Output, 0.0, 0.0),
        Node::new("out2", NodeKind::Output, 0.0, 0.0),
    ];
    let err = g.validate().unwrap_err().to_string();
    assert!(err.contains("exactly one output"), "{err}");

    // Duplicate node ids.
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new("x", NodeKind::Output, 0.0, 0.0),
        Node::new("x", NodeKind::Scalar { value: 0.5 }, 0.0, 0.0),
    ];
    let err = g.validate().unwrap_err().to_string();
    assert!(err.contains("duplicate node id"), "{err}");

    // Unknown port and unknown node.
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new("gen", NodeKind::Generator { generator: fbm(1) }, 0.0, 0.0),
        Node::new("out", NodeKind::Output, 0.0, 0.0),
    ];
    g.connections.push(Connection::new(
        Endpoint::new("gen", "nope"),
        Endpoint::new("out", "height"),
    ));
    let err = g.validate().unwrap_err().to_string();
    assert!(err.contains("no output port"), "{err}");
    g.connections[0].from = Endpoint::new("missing", "height");
    let err = g.validate().unwrap_err().to_string();
    assert!(err.contains("unknown node"), "{err}");

    // Mask value out of range.
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new("m", NodeKind::Mask { value: 1.5 }, 0.0, 0.0),
        Node::new("out", NodeKind::Output, 0.0, 0.0),
    ];
    let err = g.validate().unwrap_err().to_string();
    assert!(err.contains("mask node value"), "{err}");

    // Unconnected required input is a run error.
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new("gen", NodeKind::Generator { generator: fbm(1) }, 0.0, 0.0),
        Node::new("out", NodeKind::Output, 0.0, 0.0),
    ];
    g.validate().unwrap();
    let err = g.run(32, 32, meta()).unwrap_err().to_string();
    assert!(err.contains("is not connected"), "{err}");
}

#[test]
fn graph_json_roundtrips_through_serde_and_project_files() {
    let graph = chain_graph();
    let json = serde_json::to_string(&graph).unwrap();
    assert!(json.contains("\"format\":\"terrane-graph\""));
    let back: NodeGraph = serde_json::from_str(&json).unwrap();
    assert_eq!(graph, back);

    let hf = graph.run(48, 48, meta()).unwrap().heightfield;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.terrane");
    format::save_with_graph(&path, &hf, Some(&graph)).unwrap();
    let project = format::load_project(&path).unwrap();
    assert_eq!(project.graph, Some(graph));
    assert_eq!(project.heightfield, hf);
    let (version, header) = format::read_header(&path).unwrap();
    assert_eq!(version, terrane_core::format::FORMAT_VERSION);
    assert!(header["graph"]["nodes"].is_array());
    assert!(header.get("graph").is_some());
}

#[test]
fn graph_with_unconnected_nodes_only_evaluates_ancestors_of_output() {
    let mut g = chain_graph();
    g.nodes.push(Node::new(
        "extra",
        NodeKind::Generator {
            generator: ridged(99),
        },
        0.0,
        0.0,
    ));
    let out = g.run(32, 32, meta()).unwrap();
    assert_eq!(out.evaluated_nodes, 6);
    assert!(!out.order.contains(&"extra".to_string()));
}
