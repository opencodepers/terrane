use std::path::PathBuf;
use tempfile::tempdir;
use terrane_core::format::{load_project, save_project, FORMAT_VERSION};
use terrane_core::generator::{FbmParams, Generator};
use terrane_core::{
    accumulate_snow, apply_plugin, apply_plugin_bytes, erode_coastal, erode_debris, erode_fluvial,
    erode_glacial, erode_wind, generate, list_plugins, validate_plugin, validate_plugin_bytes,
    CoastalParams, DebrisParams, FluvialParams, GlacialParams, Heightfield, Meta, Node, NodeGraph,
    NodeKind, PluginParams, ProcessParams, Project, SnowParams, WindParams,
};

fn meta() -> Meta {
    Meta {
        name: "process".into(),
        world_size_m: 1200.0,
        height_scale_m: 400.0,
        sea_level_m: 0.0,
        seed: 31,
    }
}

fn terrain(w: usize, h: usize) -> Heightfield {
    let generator = Generator::Fbm(FbmParams {
        seed: 11,
        frequency: 3.0,
        octaves: 7,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    });
    generate(&generator, &[], w, h, meta()).unwrap()
}

fn sum(data: &[f32]) -> f64 {
    data.iter().map(|&v| v as f64).sum()
}

fn plugin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins/terrain_terrace.wasm")
}

fn quick_fluvial() -> FluvialParams {
    FluvialParams {
        iterations: 4,
        max_incision: 0.02,
        seed: 5,
        ..FluvialParams::default()
    }
}

fn quick_coastal() -> CoastalParams {
    CoastalParams {
        iterations: 4,
        sea_level: 0.35,
        wave_azimuth_deg: 0.0,
        wave_height_m: 20.0,
        ..CoastalParams::default()
    }
}

fn quick_wind() -> WindParams {
    WindParams {
        iterations: 4,
        seed: 9,
        ..WindParams::default()
    }
}

fn quick_glacial() -> GlacialParams {
    GlacialParams {
        iterations: 4,
        ..GlacialParams::default()
    }
}

fn quick_snow() -> SnowParams {
    SnowParams {
        iterations: 3,
        ..SnowParams::default()
    }
}

fn quick_debris() -> DebrisParams {
    DebrisParams {
        iterations: 4,
        ..DebrisParams::default()
    }
}

#[test]
fn fluvial_stream_power_erodes_downhill_and_is_deterministic() {
    let mut a = terrain(48, 48);
    let mut b = a.clone();
    let before = a.data.clone();
    let p = FluvialParams {
        deposition_rate: 0.0,
        ..quick_fluvial()
    };
    let ra = erode_fluvial(&mut a, &p).unwrap();
    let rb = erode_fluvial(&mut b, &p).unwrap();
    assert_eq!(ra, rb);
    assert_eq!(a.data, b.data);
    assert_eq!(ra.operator, "fluvial");
    assert!(ra.total_erosion > 0.0);
    assert!(ra.eroded_cells > 0);
    assert_eq!(ra.total_deposition, 0.0);
    for (new, old) in a.data.iter().zip(before.iter()) {
        assert!(
            *new <= *old + 1e-7,
            "detachment-only fluvial must not raise"
        );
        assert!(*new >= 0.0);
    }
    assert!(a.maps.flow.iter().copied().fold(0.0f32, f32::max) > 0.0);
    assert_eq!(a.maps.erosion.len(), 48 * 48);
    assert!(a.maps.wetness.iter().all(|v| (0.0..=1.0).contains(v)));
    // A different seed changes the rainfall variation.
    let mut c = terrain(48, 48);
    let p2 = FluvialParams { seed: 99, ..p };
    erode_fluvial(&mut c, &p2).unwrap();
    assert_ne!(a.data, c.data);
}

#[test]
fn coastal_wave_erodes_shore_not_high_inland_and_conserves_mass() {
    let w = 64;
    let h = 48;
    let mut data = Vec::with_capacity(w * h);
    for _y in 0..h {
        for x in 0..w {
            let u = x as f32 / (w - 1) as f32;
            let value = if u < 0.30 {
                0.20
            } else if u < 0.50 {
                0.20 + (u - 0.30) / 0.20 * 0.25
            } else {
                0.45 + (u - 0.50) / 0.50 * 0.45
            };
            data.push(value);
        }
    }
    let mut hf = Heightfield::from_data(w, h, data, meta()).unwrap();
    let before_sum = sum(&hf.data);
    let before = hf.data.clone();
    let p = quick_coastal();
    let report = erode_coastal(&mut hf, &p).unwrap();
    assert_eq!(report.operator, "coastal");
    assert!(report.total_erosion > 0.0, "shore must erode");
    assert!(report.total_deposition > 0.0, "sediment must deposit");
    let delta = (sum(&hf.data) - before_sum).abs();
    assert!(delta < before_sum * 1e-4, "coastal mass drift {delta}");
    // High inland cells above wave reach stay unchanged.
    let inland = 20 * w + 60;
    assert!(before[inland] > p.sea_level + 0.2);
    assert_eq!(hf.data[inland], before[inland]);
    // Some shore cell lost height.
    let mut eroded_land = false;
    for (new, old) in hf.data.iter().zip(before.iter()) {
        if *old >= p.sea_level && *new < *old - 1e-6 {
            eroded_land = true;
        }
    }
    assert!(eroded_land);
    // Deterministic.
    let mut again = Heightfield::from_data(w, h, before.clone(), meta()).unwrap();
    erode_coastal(&mut again, &p).unwrap();
    assert_eq!(again.data, hf.data);
}

#[test]
fn wind_conserves_mass_and_depends_on_direction_and_seed() {
    let mut hf = terrain(48, 48);
    let before = hf.data.clone();
    let before_sum = sum(&before);
    let p = quick_wind();
    let report = erode_wind(&mut hf, &p).unwrap();
    assert_eq!(report.operator, "wind");
    assert!(report.total_erosion > 0.0);
    assert!(report.total_deposition > 0.0);
    let after_sum = sum(&hf.data);
    assert!((after_sum - before_sum).abs() < before_sum * 1e-4);
    assert_ne!(hf.data, before);
    assert!(hf.maps.flow.iter().all(|v| v.is_finite() && *v >= 0.0));
    // Different direction gives a different result.
    let mut east = terrain(48, 48);
    let p_east = WindParams {
        wind_azimuth_deg: 0.0,
        ..p.clone()
    };
    erode_wind(&mut east, &p_east).unwrap();
    assert_ne!(east.data, hf.data);
    // Flat ground has no upwind exposure and does not change.
    let flat = Heightfield::new(32, 32, 0.5, meta()).unwrap();
    let mut flat2 = flat.clone();
    let r = erode_wind(&mut flat2, &p).unwrap();
    assert_eq!(r.total_erosion, 0.0);
    assert_eq!(flat.data, flat2.data);
    // Seed changes gusts.
    let mut other = terrain(48, 48);
    let p2 = WindParams { seed: 77, ..p };
    erode_wind(&mut other, &p2).unwrap();
    assert_ne!(other.data, hf.data);
}

#[test]
fn glacial_conserves_mass_and_needs_ice_above_snowline() {
    let mut hf = terrain(48, 48);
    let before = hf.data.clone();
    let before_sum = sum(&before);
    let p = quick_glacial();
    let report = erode_glacial(&mut hf, &p).unwrap();
    assert_eq!(report.operator, "glacial");
    assert!(report.total_erosion > 0.0);
    assert!(report.total_deposition > 0.0);
    let mass_err = (report.total_erosion - report.total_deposition).abs();
    assert!(
        mass_err < report.total_erosion * 1e-3 + 1e-6,
        "glacial erosion {} != deposition {}",
        report.total_erosion,
        report.total_deposition
    );
    let after_sum = sum(&hf.data);
    assert!((after_sum - before_sum).abs() < before_sum * 1e-4);
    assert_ne!(hf.data, before);
    // No ice when the snowline is at the top: no change.
    let mut dry = terrain(48, 48);
    let before_dry = dry.data.clone();
    let p_dry = GlacialParams {
        snowline: 1.0,
        ..quick_glacial()
    };
    let rd = erode_glacial(&mut dry, &p_dry).unwrap();
    assert_eq!(rd.total_erosion, 0.0);
    assert_eq!(dry.data, before_dry);
    // Deterministic and seed-sensitive.
    let mut same = terrain(48, 48);
    let r2 = erode_glacial(&mut same, &p).unwrap();
    assert_eq!(r2, report);
    assert_eq!(same.data, hf.data);
    let mut other = terrain(48, 48);
    let p2 = GlacialParams { seed: 88, ..p };
    erode_glacial(&mut other, &p2).unwrap();
    assert_ne!(other.data, hf.data);
}

#[test]
fn snow_only_raises_terrain_and_follows_the_snowline() {
    let mut hf = terrain(48, 48);
    let before = hf.data.clone();
    let p = quick_snow();
    let report = accumulate_snow(&mut hf, &p).unwrap();
    assert_eq!(report.operator, "snow");
    assert!(report.total_deposition > 0.0);
    let mut changed_high = false;
    for (i, (new, old)) in hf.data.iter().zip(before.iter()).enumerate() {
        assert!(
            *new >= *old - 1e-7,
            "snow must not lower the surface at {i}"
        );
        if *new > *old + 1e-5 {
            changed_high = true;
        }
    }
    assert!(changed_high, "high terrain must gain snow");
    // Low flat terrain below the snowline gets no snow at all.
    let low = Heightfield::new(32, 32, 0.2, meta()).unwrap();
    let mut low2 = low.clone();
    let r_low = accumulate_snow(&mut low2, &p).unwrap();
    assert_eq!(r_low.total_deposition, 0.0);
    assert_eq!(low.data, low2.data);
    let gained = sum(&hf.data) - sum(&before);
    assert!((gained - report.total_deposition as f64).abs() < 1e-3);
    assert!(hf.maps.wetness.iter().all(|v| (0.0..=1.0).contains(v)));
    let mut other = terrain(48, 48);
    let p2 = SnowParams { seed: 123, ..p };
    accumulate_snow(&mut other, &p2).unwrap();
    assert_ne!(other.data, hf.data);
}

#[test]
fn debris_flow_conserves_mass_and_needs_steep_slope() {
    let w = 48;
    let h = 48;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f32 - (w as f32 - 1.0) / 2.0) / (w as f32 / 2.0);
            let dy = (y as f32 - (h as f32 - 1.0) / 2.0) / (h as f32 / 2.0);
            let r = (dx * dx + dy * dy).sqrt();
            data.push((0.95 - 1.3 * r).clamp(0.05, 0.95));
        }
    }
    let mut hf = Heightfield::from_data(w, h, data, meta()).unwrap();
    let before = hf.data.clone();
    let before_sum = sum(&before);
    let p = quick_debris();
    let report = erode_debris(&mut hf, &p).unwrap();
    assert_eq!(report.operator, "debris");
    assert!(report.total_erosion > 0.0);
    assert!(report.total_deposition > 0.0);
    let mass_err = (report.total_erosion - report.total_deposition).abs();
    assert!(
        mass_err < report.total_erosion * 1e-3 + 1e-6,
        "debris erosion {} != deposition {}",
        report.total_erosion,
        report.total_deposition
    );
    let after_sum = sum(&hf.data);
    assert!((after_sum - before_sum).abs() < before_sum * 1e-4);
    // The steep summit area loses material.
    let center = (h / 2) * w + w / 2;
    assert!(hf.data[center] < before[center]);
    // Flat ground is below the initiation angle and does not change.
    let flat = Heightfield::new(32, 32, 0.5, meta()).unwrap();
    let mut flat2 = flat.clone();
    let r = erode_debris(&mut flat2, &p).unwrap();
    assert_eq!(r.total_erosion, 0.0);
    assert_eq!(flat.data, flat2.data);
    // Deterministic and seed-sensitive.
    let mut same = Heightfield::from_data(w, h, before.clone(), meta()).unwrap();
    let r2 = erode_debris(&mut same, &p).unwrap();
    assert_eq!(r2, report);
    assert_eq!(same.data, hf.data);
    let mut other = Heightfield::from_data(w, h, before, meta()).unwrap();
    let p2 = DebrisParams { seed: 55, ..p };
    erode_debris(&mut other, &p2).unwrap();
    assert_ne!(other.data, hf.data);
}

#[test]
fn all_process_operators_respect_a_zero_mask_and_validate() {
    let ops: Vec<ProcessParams> = vec![
        ProcessParams::Fluvial(quick_fluvial()),
        ProcessParams::Coastal(quick_coastal()),
        ProcessParams::Wind(quick_wind()),
        ProcessParams::Glacial(quick_glacial()),
        ProcessParams::Snow(quick_snow()),
        ProcessParams::Debris(quick_debris()),
    ];
    for op in &ops {
        let mut hf = terrain(32, 32);
        let before = hf.data.clone();
        let mask = vec![0.0f32; hf.cells()];
        let report = op.apply_masked(&mut hf, Some(&mask)).unwrap();
        assert_eq!(report.operator, op.name());
        assert_eq!(hf.data, before, "zero mask changed {}", op.name());
        assert_eq!(report.total_erosion, 0.0, "zero mask eroded {}", op.name());
        // Bad mask length and non-finite mask values are rejected.
        let mut hf2 = terrain(32, 32);
        assert!(op.apply_masked(&mut hf2, Some(&[0.5f32; 5])).is_err());
        let mut bad = vec![0.5f32; hf2.cells()];
        bad[3] = f32::NAN;
        assert!(op.apply_masked(&mut hf2, Some(&bad)).is_err());
        // Serde round trip.
        let json = serde_json::to_string(op).unwrap();
        let back: ProcessParams = serde_json::from_str(&json).unwrap();
        assert_eq!(&back, op);
    }
    let bad = FluvialParams {
        iterations: 0,
        ..FluvialParams::default()
    };
    assert!(bad.validate().is_err());
    let bad = DebrisParams {
        deposition_angle_deg: 50.0,
        initiation_angle_deg: 30.0,
        ..DebrisParams::default()
    };
    assert!(bad.validate().is_err());
    let bad = CoastalParams {
        sea_level: 2.0,
        ..CoastalParams::default()
    };
    assert!(bad.validate().is_err());
    let bad = SnowParams {
        snowfall: -1.0,
        ..SnowParams::default()
    };
    assert!(bad.validate().is_err());
}

#[test]
fn plugin_example_runs_is_deterministic_and_reports_fuel() {
    let path = plugin_path();
    assert!(path.is_file(), "missing {}", path.display());
    let info = validate_plugin(&path).unwrap();
    assert!(info.valid, "{:?}", info.error);
    assert_eq!(info.abi_version, Some(1));
    assert_eq!(info.name, "terrain_terrace");
    let params = PluginParams {
        seed: 7,
        strength: 0.9,
        frequency: 0.12,
        aux_a: 7.0,
        aux_b: 0.03,
    };
    let mut a = terrain(48, 48);
    let mut b = a.clone();
    let before = a.data.clone();
    let ra = apply_plugin(&mut a, &path, &params).unwrap();
    let rb = apply_plugin(&mut b, &path, &params).unwrap();
    assert_eq!(ra, rb);
    assert_eq!(a.data, b.data);
    assert_ne!(a.data, before);
    assert_eq!(ra.abi_version, 1);
    assert_eq!(ra.plugin, "terrain_terrace");
    assert!(ra.fuel_used > 0);
    assert!(
        ra.fuel_used < ra.fuel_limit,
        "used {} of {}",
        ra.fuel_used,
        ra.fuel_limit
    );
    assert!(ra.memory_bytes >= 48 * 48 * 4);
    assert!(ra.mean_abs_change > 0.0);
    assert!(a
        .data
        .iter()
        .all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
    // Different seed changes the ripple phase.
    let mut c = terrain(48, 48);
    let p2 = PluginParams { seed: 8, ..params };
    apply_plugin(&mut c, &path, &p2).unwrap();
    assert_ne!(c.data, a.data);
    // Invalid parameter values are rejected before the plugin runs.
    let bad = PluginParams {
        strength: 100.0,
        ..params
    };
    assert!(apply_plugin(&mut c, &path, &bad).is_err());
}

#[test]
fn plugin_rejects_bad_and_hostile_modules() {
    let mut hf = terrain(16, 16);
    let before = hf.data.clone();
    let params = PluginParams::default();
    let prefix = r#"(module (memory (export "memory") 1)
        (func (export "terrane_abi_version") (result i32) i32.const 1)"#;

    // Malformed bytes.
    let err = apply_plugin_bytes(&mut hf, b"not wasm", "bad", "bad", &params).unwrap_err();
    assert!(err.to_string().contains("plugin rejected"), "{err}");

    // Missing exports.
    let missing = wat::parse_str(r#"(module (memory (export "memory") 1))"#).unwrap();
    let err = apply_plugin_bytes(&mut hf, &missing, "m", "m", &params).unwrap_err();
    assert!(err.to_string().contains("terrane_abi_version"), "{err}");

    // Wrong ABI version.
    let wrong_abi = wat::parse_str(
        r#"(module (memory (export "memory") 1)
           (func (export "terrane_abi_version") (result i32) i32.const 2)
           (func (export "terrane_apply") (param i32 i32 i64 f32 f32 f32 f32) (result i32) i32.const 0))"#,
    )
    .unwrap();
    let err = apply_plugin_bytes(&mut hf, &wrong_abi, "a", "a", &params).unwrap_err();
    assert!(err.to_string().contains("ABI version"), "{err}");

    // Wrong signature.
    let bad_sig = wat::parse_str(
        r#"(module (memory (export "memory") 1)
           (func (export "terrane_abi_version") (result i32) i32.const 1)
           (func (export "terrane_apply") (param i32) (result i32) i32.const 0))"#,
    )
    .unwrap();
    let err = apply_plugin_bytes(&mut hf, &bad_sig, "s", "s", &params).unwrap_err();
    assert!(err.to_string().contains("signature"), "{err}");

    // Any import is rejected because the linker defines no host functions.
    let imported = wat::parse_str(
        r#"(module (import "env" "net" (func $n)) (memory (export "memory") 1)
           (func (export "terrane_abi_version") (result i32) i32.const 1)
           (func (export "terrane_apply") (param i32 i32 i64 f32 f32 f32 f32) (result i32) i32.const 0))"#,
    )
    .unwrap();
    let err = apply_plugin_bytes(&mut hf, &imported, "i", "i", &params).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("plugin rejected") && msg.contains("instantiate"),
        "{msg}"
    );

    // Infinite loop burns the fuel limit and traps.
    let spin = wat::parse_str(format!(
        r#"{prefix}
           (func (export "terrane_apply") (param i32 i32 i64 f32 f32 f32 f32) (result i32)
             (loop $l (br $l)) i32.const 0))"#
    ))
    .unwrap();
    let err = apply_plugin_bytes(&mut hf, &spin, "spin", "spin", &params).unwrap_err();
    let msg = err.to_string().to_lowercase();
    assert!(
        msg.contains("plugin trapped") && msg.contains("fuel"),
        "{msg}"
    );
    assert_eq!(hf.data, before);

    // Memory growth loop hits the memory limit and traps.
    let hog = wat::parse_str(format!(
        r#"{prefix}
           (func (export "terrane_apply") (param i32 i32 i64 f32 f32 f32 f32) (result i32)
             (loop $l (drop (memory.grow (i32.const 1))) (br $l)) i32.const 0))"#
    ))
    .unwrap();
    let err = apply_plugin_bytes(&mut hf, &hog, "hog", "hog", &params).unwrap_err();
    let msg = err.to_string().to_lowercase();
    assert!(
        msg.contains("plugin trapped") || msg.contains("memory"),
        "{msg}"
    );
    assert_eq!(hf.data, before);

    // Out-of-bounds access traps.
    let oob = wat::parse_str(format!(
        r#"{prefix}
           (func (export "terrane_apply") (param i32 i32 i64 f32 f32 f32 f32) (result i32)
             (drop (i32.load (i32.const 0x7fffffff))) i32.const 0))"#
    ))
    .unwrap();
    let err = apply_plugin_bytes(&mut hf, &oob, "oob", "oob", &params).unwrap_err();
    assert!(err.to_string().contains("plugin trapped"), "{err}");
    assert_eq!(hf.data, before);

    // NaN output is rejected and the heightfield is unchanged.
    let nan = wat::parse_str(format!(
        r#"{prefix}
           (func (export "terrane_apply") (param i32 i32 i64 f32 f32 f32 f32) (result i32)
             (f32.store (i32.const 0) (f32.const nan)) i32.const 0))"#
    ))
    .unwrap();
    let err = apply_plugin_bytes(&mut hf, &nan, "nan", "nan", &params).unwrap_err();
    assert!(err.to_string().contains("non-finite"), "{err}");
    assert_eq!(hf.data, before);

    // Non-zero status is reported.
    let status = wat::parse_str(format!(
        r#"{prefix}
           (func (export "terrane_apply") (param i32 i32 i64 f32 f32 f32 f32) (result i32) i32.const 7))"#
    ))
    .unwrap();
    let err = apply_plugin_bytes(&mut hf, &status, "st", "st", &params).unwrap_err();
    assert!(err.to_string().contains("status 7"), "{err}");
    assert_eq!(hf.data, before);

    // A module whose memory is too small and cannot grow is rejected clearly.
    let tiny = wat::parse_str(
        r#"(module (memory (export "memory") 1 1)
           (func (export "terrane_abi_version") (result i32) i32.const 1)
           (func (export "terrane_apply") (param i32 i32 i64 f32 f32 f32 f32) (result i32) i32.const 0))"#,
    )
    .unwrap();
    let mut big = terrain(256, 256);
    let big_before = big.data.clone();
    let err = apply_plugin_bytes(&mut big, &tiny, "tiny", "tiny", &params).unwrap_err();
    assert!(err.to_string().contains("memory"), "{err}");
    assert_eq!(big.data, big_before);
}

#[test]
fn plugin_runs_inside_a_node_graph_and_roundtrips_v6() {
    let path = plugin_path();
    let plugin_str = path.display().to_string();
    let params = PluginParams {
        seed: 3,
        strength: 0.8,
        frequency: 0.1,
        aux_a: 6.0,
        aux_b: 0.02,
    };
    let mut graph = NodeGraph::new();
    graph.nodes.push(Node::new(
        "gen1",
        NodeKind::Generator {
            generator: Generator::Fbm(FbmParams::default()),
        },
        0.0,
        0.0,
    ));
    graph.nodes.push(Node::new(
        "plugin1",
        NodeKind::Plugin {
            plugin: plugin_str.clone(),
            params: params.clone(),
        },
        200.0,
        0.0,
    ));
    graph
        .nodes
        .push(Node::new("out", NodeKind::Output, 400.0, 0.0));
    graph.connections.push(terrane_core::Connection::new(
        terrane_core::Endpoint::new("gen1", "height"),
        terrane_core::Endpoint::new("plugin1", "height"),
    ));
    graph.connections.push(terrane_core::Connection::new(
        terrane_core::Endpoint::new("plugin1", "height"),
        terrane_core::Endpoint::new("out", "height"),
    ));
    graph.validate().unwrap();
    let out = graph.run(32, 32, meta()).unwrap();
    assert_eq!(out.order, vec!["gen1", "plugin1", "out"]);
    let mut direct = Generator::Fbm(FbmParams::default())
        .generate(32, 32, meta())
        .unwrap();
    let base = direct.data.clone();
    apply_plugin(&mut direct, &path, &params).unwrap();
    assert_eq!(out.heightfield.data, direct.data);
    assert_ne!(out.heightfield.data, base);
    assert!(out.heightfield.maps.is_empty());

    // A broken plugin path fails in the graph with the node id.
    let mut broken = graph.clone();
    if let NodeKind::Plugin { plugin, .. } = &mut broken.nodes[1].kind {
        *plugin = "does-not-exist.wasm".to_string();
    }
    let err = broken.run(32, 32, meta()).unwrap_err().to_string();
    assert!(err.contains("plugin1"), "{err}");

    // Save and load the project; format stays envelope 6 / schema v2 and the plugin node survives.
    let mut project = Project::new(out.heightfield.clone());
    project.graph = Some(graph);
    let dir = tempdir().unwrap();
    let file = dir.path().join("plugin_graph.terrane");
    save_project(&file, &project).unwrap();
    let loaded = load_project(&file).unwrap();
    assert_eq!(loaded.graph, project.graph);
    assert_eq!(loaded.heightfield, out.heightfield);
    let header = terrane_core::format::read_header(&file).unwrap();
    assert_eq!(header.0, FORMAT_VERSION);
    assert_eq!(header.0, FORMAT_VERSION);
    let rerun = loaded.graph.as_ref().unwrap().run(32, 32, meta()).unwrap();
    assert_eq!(rerun.heightfield.data, out.heightfield.data);
}

#[test]
fn process_node_in_graph_runs_and_roundtrips_v6() {
    for op in [
        ProcessParams::Fluvial(quick_fluvial()),
        ProcessParams::Coastal(quick_coastal()),
        ProcessParams::Wind(quick_wind()),
        ProcessParams::Glacial(quick_glacial()),
        ProcessParams::Snow(quick_snow()),
        ProcessParams::Debris(quick_debris()),
    ] {
        let mut graph = NodeGraph::new();
        graph.nodes.push(Node::new(
            "gen1",
            NodeKind::Generator {
                generator: Generator::Fbm(FbmParams::default()),
            },
            0.0,
            0.0,
        ));
        graph.nodes.push(Node::new(
            "proc1",
            NodeKind::Process { params: op.clone() },
            200.0,
            0.0,
        ));
        graph
            .nodes
            .push(Node::new("out", NodeKind::Output, 400.0, 0.0));
        graph.connections.push(terrane_core::Connection::new(
            terrane_core::Endpoint::new("gen1", "height"),
            terrane_core::Endpoint::new("proc1", "height"),
        ));
        graph.connections.push(terrane_core::Connection::new(
            terrane_core::Endpoint::new("proc1", "height"),
            terrane_core::Endpoint::new("out", "height"),
        ));
        graph.validate().unwrap();
        let out = graph.run(32, 32, meta()).unwrap();
        let mut direct = Generator::Fbm(FbmParams::default())
            .generate(32, 32, meta())
            .unwrap();
        op.apply(&mut direct).unwrap();
        assert_eq!(
            out.heightfield.data,
            direct.data,
            "graph and direct {} differ",
            op.name()
        );
        assert!(!out.heightfield.maps.is_empty(), "{} needs maps", op.name());
        let mut project = Project::new(out.heightfield.clone());
        project.graph = Some(graph);
        let dir = tempdir().unwrap();
        let file = dir.path().join(format!("{}.terrane", op.name()));
        save_project(&file, &project).unwrap();
        let loaded = load_project(&file).unwrap();
        assert_eq!(loaded.graph, project.graph);
        assert_eq!(loaded.heightfield, out.heightfield);
        assert_eq!(
            terrane_core::format::read_header(&file).unwrap().0,
            FORMAT_VERSION
        );
    }
}

#[test]
fn list_plugins_validates_every_wasm_in_a_folder() {
    let dir = tempdir().unwrap();
    std::fs::copy(plugin_path(), dir.path().join("terrain_terrace.wasm")).unwrap();
    std::fs::write(dir.path().join("broken.wasm"), b"junk").unwrap();
    std::fs::write(dir.path().join("notes.txt"), b"ignored").unwrap();
    let list = list_plugins(dir.path()).unwrap();
    assert_eq!(list.len(), 2);
    let good = list.iter().find(|p| p.name == "terrain_terrace").unwrap();
    assert!(good.valid);
    assert_eq!(good.abi_version, Some(1));
    let bad = list.iter().find(|p| p.name == "broken").unwrap();
    assert!(!bad.valid);
    assert!(bad.error.as_deref().unwrap().contains("plugin rejected"));
    assert!(list_plugins(&dir.path().join("missing")).is_err());
    // validate_plugin_bytes accepts the example and rejects garbage.
    assert_eq!(
        validate_plugin_bytes(&std::fs::read(plugin_path()).unwrap()).unwrap(),
        1
    );
    assert!(validate_plugin_bytes(b"bad").is_err());
}

#[test]
fn plugin_wat_file_and_bytes_resolver_match_wasm() {
    let wasm_path = plugin_path();
    let wat_path = wasm_path.with_extension("wat");
    let params = PluginParams::default();
    let mut from_wasm = terrain(24, 24);
    let mut from_wat = terrain(24, 24);
    let base = from_wasm.data.clone();
    let a = apply_plugin(&mut from_wasm, &wasm_path, &params).unwrap();
    let b = apply_plugin(&mut from_wat, &wat_path, &params).unwrap();
    assert_eq!(a.plugin, "terrain_terrace");
    assert_eq!(b.abi_version, 1);
    assert_ne!(from_wasm.data, base, "wasm plugin changes heights");
    assert_ne!(from_wat.data, base, "wat plugin changes heights");
    assert_eq!(
        validate_plugin(&wat_path).unwrap().abi_version,
        Some(1),
        "desktop .wat plugin validation"
    );
    // The resolver path used by the browser runs the same sandboxed ABI from bytes.
    let mut graph = NodeGraph::new();
    graph.nodes.push(Node::new(
        "gen1",
        NodeKind::Generator {
            generator: Generator::Fbm(FbmParams::default()),
        },
        0.0,
        0.0,
    ));
    graph.nodes.push(Node::new(
        "plugin1",
        NodeKind::Plugin {
            plugin: "virtual.wat".to_string(),
            params: params.clone(),
        },
        100.0,
        0.0,
    ));
    graph
        .nodes
        .push(Node::new("out", NodeKind::Output, 200.0, 0.0));
    graph.connections.push(terrane_core::Connection::new(
        terrane_core::Endpoint::new("gen1", "height"),
        terrane_core::Endpoint::new("plugin1", "height"),
    ));
    graph.connections.push(terrane_core::Connection::new(
        terrane_core::Endpoint::new("plugin1", "height"),
        terrane_core::Endpoint::new("out", "height"),
    ));
    let wat_bytes = std::fs::read(&wat_path).unwrap();
    let out = graph
        .run_with_context_and_plugins(24, 24, meta(), &[], &[], &[], &|name: &str| {
            if name == "virtual.wat" {
                Some(wat_bytes.clone())
            } else {
                None
            }
        })
        .unwrap();
    let mut graph_file = graph.clone();
    if let NodeKind::Plugin { plugin, .. } = &mut graph_file.nodes[1].kind {
        *plugin = wat_path.display().to_string();
    }
    let file_out = graph_file.run(24, 24, meta()).unwrap();
    assert_eq!(
        out.heightfield.data, file_out.heightfield.data,
        "wat resolver matches the desktop file path"
    );
    let mut direct = terrain(24, 24);
    apply_plugin_bytes(
        &mut direct,
        &wat_bytes,
        "terrain_terrace",
        "virtual.wat",
        &params,
    )
    .unwrap();
    assert_eq!(from_wat.data, direct.data, "wat file and byte paths match");
    let err = graph
        .run_with_context_and_plugins(24, 24, meta(), &[], &[], &[], &|_| None)
        .unwrap_err()
        .to_string();
    assert!(err.contains("is not loaded"), "{err}");
}
