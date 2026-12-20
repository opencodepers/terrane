use terrane_core::carve::{carve_rivers, carve_roads, RiverSpec, RoadSpec};
use terrane_core::generator::{FbmParams, Generator};
use terrane_core::graph::{Connection, Endpoint, Node, NodeGraph, NodeKind};
use terrane_core::mask::{MaskGenerator, MaskLayer};
use terrane_core::protect::{combine_with_mask, protect_layer, protect_mask};
use terrane_core::{
    erode_hydraulic_masked, erode_thermal_masked, ErosionParams, Heightfield, Meta, ThermalParams,
};

fn meta() -> Meta {
    Meta {
        name: "protect".into(),
        world_size_m: 1000.0,
        height_scale_m: 200.0,
        sea_level_m: 0.0,
        seed: 5,
    }
}

fn flat(n: usize) -> Heightfield {
    let mut hf = Heightfield::new(n, n, 0.4, meta()).unwrap();
    hf.data.fill(0.4);
    hf
}

fn sloped(n: usize) -> Heightfield {
    let mut data = Vec::with_capacity(n * n);
    for y in 0..n {
        for x in 0..n {
            let u = x as f32 / (n - 1) as f32;
            let v = y as f32 / (n - 1) as f32;
            data.push((0.2 + 0.6 * u + 0.08 * (v * 9.0).sin()).clamp(0.0, 1.0));
        }
    }
    Heightfield::from_data(n, n, data, meta()).unwrap()
}

fn sample_road() -> RoadSpec {
    RoadSpec::new("pass", vec![[0.08, 0.5], [0.5, 0.5], [0.92, 0.5]], 20.0)
}

#[test]
fn protect_mask_covers_river_and_road_corridors_with_feather() {
    let hf = flat(128);
    let river = RiverSpec::new("main", vec![[0.5, 0.1], [0.5, 0.9]], 60.0, 12.0);
    let road = sample_road();
    let layer = protect_layer(&hf, &[river], &[road.clone()], "protect", 0.0, 10.0).unwrap();
    assert_eq!(layer.name, "protect");
    assert_eq!(layer.data.len(), 128 * 128);
    assert!(layer.is_normalized());
    let at = |x: usize, y: usize| layer.data[y * 128 + x];
    // River centre and road centre are fully protected.
    assert_eq!(at(64, 64), 1.0);
    assert_eq!(at(20, 64), 1.0);
    // River core half-width is 30 m + 25 m bank = 55 m; 64 px is ~500 m.
    assert_eq!(at(64, 10), 1.0);
    // Far corners are outside every corridor.
    assert_eq!(at(2, 2), 0.0);
    // Away from the river, a cell just outside the road core (road half 10 +
    // shoulder 6 = 16 m, feather 10 m => core is ~2 cells, fade ends ~3.3 cells).
    let edge = at(20, 66);
    assert!(edge > 0.0 && edge < 1.0, "feather value {edge}");
    assert!(at(20, 67) < edge);
    assert_eq!(at(20, 67), 0.0);
    // Margin widens the corridor.
    let wide = protect_mask(&hf, &[], &[road.clone()], 40.0, 0.0).unwrap();
    let core_only = protect_mask(&hf, &[], &[road], 0.0, 0.0).unwrap();
    let core_cells = core_only.iter().filter(|&&v| v > 0.0).count();
    let wide_cells = wide.iter().filter(|&&v| v > 0.0).count();
    assert!(wide_cells > core_cells);
}

#[test]
fn protect_mask_ignores_disabled_and_missing_paths() {
    let hf = flat(64);
    let none = protect_mask(&hf, &[], &[], 0.0, 10.0).unwrap();
    assert!(none.iter().all(|&v| v == 0.0));
    let mut disabled = sample_road();
    disabled.enabled = false;
    let m = protect_mask(&hf, &[], &[disabled], 0.0, 10.0).unwrap();
    assert!(m.iter().all(|&v| v == 0.0));
    assert!(protect_mask(&hf, &[], &[], -1.0, 10.0).is_err());
    assert!(protect_mask(&hf, &[], &[], 0.0, -1.0).is_err());
}

#[test]
fn combine_with_mask_keeps_base_mask_and_clears_protected_cells() {
    let base = vec![0.5, 0.5, 0.5, 0.5];
    let protect = vec![0.0, 1.0, 0.5, 2.0];
    let out = combine_with_mask(Some(&base), &protect).unwrap();
    assert_eq!(out, vec![0.5, 0.0, 0.25, 0.0]);
    let only = combine_with_mask(None, &protect).unwrap();
    assert_eq!(only, vec![1.0, 0.0, 0.5, 0.0]);
    assert!(combine_with_mask(Some(&[0.0, 1.0]), &protect).is_err());
}

#[test]
fn protect_generator_matches_direct_mask_with_project_context() {
    let hf = flat(64);
    let road = sample_road();
    let generator = MaskGenerator::Protect {
        margin_m: 5.0,
        feather_m: 8.0,
    };
    let direct = protect_mask(&hf, &[], &[road.clone()], 5.0, 8.0).unwrap();
    let via_context = generator
        .generate_with_context("protect", Some(&hf), 64, 64, &hf.meta, &[], &[], &[road])
        .unwrap();
    assert_eq!(via_context.data, direct);
    // Painted/no-context generation is still fine for other generators.
    let noise = MaskGenerator::Noise {
        seed: 1,
        frequency: 4.0,
        octaves: 4,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    };
    assert_eq!(noise.kind(), "noise");
    assert_eq!(generator.kind(), "protect");
}

#[test]
fn protected_cells_survive_hydraulic_and_thermal_erosion() {
    let mut hf = sloped(96);
    let road = sample_road();
    let river = RiverSpec::new("main", vec![[0.2, 0.12], [0.8, 0.85]], 50.0, 10.0);
    let _ = carve_roads(&mut hf, &[road.clone()], None).unwrap();
    let _ = carve_rivers(&mut hf, &[river.clone()], None).unwrap();
    let before = hf.data.clone();
    let protect = protect_mask(&hf, &[river.clone()], &[road.clone()], 0.0, 8.0).unwrap();
    let protected_count = protect.iter().filter(|&&v| v == 1.0).count();
    assert!(protected_count > 50);

    let params = ErosionParams {
        droplets: 4000,
        seed: 11,
        ..ErosionParams::default()
    };
    let mut masked = hf.clone();
    let mask = combine_with_mask(None, &protect).unwrap();
    erode_hydraulic_masked(&mut masked, &params, Some(&mask)).unwrap();
    let mut changed_protected = 0usize;
    let mut changed_unprotected = 0usize;
    for (i, &p) in protect.iter().enumerate() {
        if p == 1.0 {
            if masked.data[i] != before[i] {
                changed_protected += 1;
            }
        } else if masked.data[i] != before[i] {
            changed_unprotected += 1;
        }
    }
    assert_eq!(changed_protected, 0, "fully protected cells must not erode");
    assert!(changed_unprotected > 0, "unprotected terrain must erode");

    let mut unguarded = hf.clone();
    erode_hydraulic_masked(&mut unguarded, &params, None).unwrap();
    assert_ne!(unguarded.data, masked.data);

    // Thermal relaxation honours the same protection mask.
    let mut thermal = hf.clone();
    let tparams = ThermalParams {
        talus_angle_deg: 20.0,
        iterations: 20,
        rate: 0.5,
    };
    erode_thermal_masked(&mut thermal, &tparams, None, Some(&mask)).unwrap();
    for (i, &p) in protect.iter().enumerate() {
        if p == 1.0 {
            assert_eq!(thermal.data[i], before[i], "cell {i} moved");
        }
    }
}

#[test]
fn graph_protect_node_uses_project_roads_and_matches_core() {
    let road = sample_road();
    let fbm = Generator::Fbm(FbmParams {
        seed: 7,
        frequency: 3.0,
        octaves: 5,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    });
    let params = ErosionParams {
        droplets: 1200,
        seed: 3,
        ..ErosionParams::default()
    };
    let mut graph = NodeGraph::new();
    graph.nodes.push(Node::new(
        "gen",
        NodeKind::Generator {
            generator: fbm.clone(),
        },
        0.0,
        0.0,
    ));
    graph.nodes.push(Node::new(
        "prot",
        NodeKind::MaskGenerator {
            generator: MaskGenerator::Protect {
                margin_m: 0.0,
                feather_m: 6.0,
            },
        },
        0.0,
        80.0,
    ));
    graph.nodes.push(Node::new(
        "ero",
        NodeKind::Erosion {
            params: params.clone(),
        },
        0.0,
        160.0,
    ));
    graph
        .nodes
        .push(Node::new("out", NodeKind::Output, 0.0, 240.0));
    graph.connections.push(Connection::new(
        Endpoint::new("gen", "height"),
        Endpoint::new("ero", "height"),
    ));
    graph.connections.push(Connection::new(
        Endpoint::new("prot", "mask"),
        Endpoint::new("ero", "mask"),
    ));
    graph.connections.push(Connection::new(
        Endpoint::new("ero", "height"),
        Endpoint::new("out", "height"),
    ));
    let m = meta();
    let via_graph = graph
        .run_with_context(48, 48, m.clone(), &[], &[], &[road.clone()])
        .unwrap();
    let mut expected = fbm.generate(48, 48, m).unwrap();
    let mask = protect_mask(&expected, &[], &[road.clone()], 0.0, 6.0).unwrap();
    erode_hydraulic_masked(&mut expected, &params, Some(&mask)).unwrap();
    assert_eq!(via_graph.heightfield.data, expected.data);

    // Without river/road context the protect mask is empty and the result differs.
    let no_context = graph.run_with_masks(48, 48, meta(), &[]).unwrap();
    assert_ne!(no_context.heightfield.data, via_graph.heightfield.data);
    let _ = MaskLayer::filled("unused", 1, 1, 0.0);
}

#[test]
fn all_process_operators_respect_protected_cells() {
    use terrane_core::{
        CoastalParams, DebrisParams, FluvialParams, GlacialParams, ProcessParams, SnowParams,
        WindParams,
    };
    let variants: Vec<(&str, ProcessParams)> = vec![
        (
            "fluvial",
            ProcessParams::Fluvial(FluvialParams {
                iterations: 4,
                ..FluvialParams::default()
            }),
        ),
        (
            "coastal",
            ProcessParams::Coastal(CoastalParams {
                iterations: 4,
                ..CoastalParams::default()
            }),
        ),
        (
            "wind",
            ProcessParams::Wind(WindParams {
                iterations: 4,
                ..WindParams::default()
            }),
        ),
        (
            "glacial",
            ProcessParams::Glacial(GlacialParams {
                iterations: 4,
                ..GlacialParams::default()
            }),
        ),
        (
            "snow",
            ProcessParams::Snow(SnowParams {
                iterations: 3,
                ..SnowParams::default()
            }),
        ),
        (
            "debris",
            ProcessParams::Debris(DebrisParams {
                iterations: 4,
                ..DebrisParams::default()
            }),
        ),
    ];
    let mut steep_meta = meta();
    steep_meta.height_scale_m = 1500.0;
    let steep = |n: usize| {
        let mut data = Vec::with_capacity(n * n);
        for y in 0..n {
            for x in 0..n {
                let u = x as f32 / (n - 1) as f32;
                let v = y as f32 / (n - 1) as f32;
                data.push((0.2 + 0.6 * u + 0.05 * (v * 7.0).sin()).clamp(0.0, 1.0));
            }
        }
        Heightfield::from_data(n, n, data, steep_meta.clone()).unwrap()
    };
    for (name, params) in variants {
        let mut hf = steep(64);
        let road = sample_road();
        let _ = carve_roads(&mut hf, &[road.clone()], None).unwrap();
        let before = hf.data.clone();
        let protect = protect_mask(&hf, &[], &[road], 0.0, 6.0).unwrap();
        let mask = combine_with_mask(None, &protect).unwrap();
        let mut work = hf.clone();
        params.apply_masked(&mut work, Some(&mask)).unwrap();
        let mut protected_changed = 0usize;
        let mut other_changed = 0usize;
        for (i, &g) in protect.iter().enumerate() {
            if g == 1.0 {
                if work.data[i] != before[i] {
                    protected_changed += 1;
                }
            } else if work.data[i] != before[i] {
                other_changed += 1;
            }
        }
        assert_eq!(protected_changed, 0, "{name} changed protected cells");
        assert!(other_changed > 0, "{name} changed no unprotected cells");
    }
}
