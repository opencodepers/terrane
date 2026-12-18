use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use tempfile::tempdir;

fn terrane() -> Command {
    Command::new(env!("CARGO_BIN_EXE_terrane"))
}

fn run(args: &[&str]) -> Output {
    terrane().args(args).output().unwrap()
}

fn run_ok(args: &[&str]) -> Output {
    let out = run(args);
    assert!(
        out.status.success(),
        "terrane {:?} failed:\nstdout: {}\nstderr: {}",
        args,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn run_json(args: &[&str]) -> Value {
    let out = run_ok(args);
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
        panic!(
            "invalid JSON from {:?}: {e}\n{}",
            args,
            String::from_utf8_lossy(&out.stdout)
        )
    })
}

fn s(p: &Path) -> String {
    p.display().to_string()
}

fn gpu_available() -> bool {
    terrane_render::probe_adapter(terrane_render::RenderBackend::Vulkan).is_ok()
}

#[test]
fn version_prints_crate_version() {
    let out = run_ok(&["--version"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("0.3.0"), "version output: {text}");
    assert!(text.contains("terrane"));
}

#[test]
fn help_lists_all_commands() {
    let out = run_ok(&["--help"]);
    let text = String::from_utf8_lossy(&out.stdout);
    for cmd in [
        "new", "gen", "erode", "thermal", "info", "maps", "export", "render", "set-meta", "graph",
        "brush", "mask", "splat", "batch", "mcp", "presets",
    ] {
        assert!(text.contains(cmd), "help is missing command {cmd}");
    }
}

#[test]
fn presets_json_lists_five_terrain_and_erosion_presets() {
    let v = run_json(&["presets", "--json"]);
    assert_eq!(v["terrain_presets"].as_array().unwrap().len(), 5);
    assert_eq!(v["erosion_presets"].as_array().unwrap().len(), 5);
}

#[test]
fn new_flat_writes_valid_file_and_info_reads_it() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("flat.terrane");
    let v = run_json(&[
        "new",
        "--out",
        &s(&file),
        "--size",
        "64",
        "--name",
        "flatland",
        "--world-size",
        "2000",
        "--height-scale",
        "400",
        "--sea-level",
        "25",
        "--seed",
        "12",
        "--json",
    ]);
    assert_eq!(v["width"], 64);
    assert_eq!(v["height"], 64);
    assert_eq!(v["meta"]["name"], "flatland");
    assert_eq!(v["meta"]["seed"], 12);
    let info = run_json(&["info", "--in", &s(&file), "--json"]);
    assert_eq!(info["width"], 64);
    assert_eq!(info["meta"]["world_size_m"], 2000.0);
    assert_eq!(info["meta"]["height_scale_m"], 400.0);
    assert_eq!(info["meta"]["sea_level_m"], 25.0);
    assert_eq!(info["min"], 0.5);
    assert_eq!(info["max"], 0.5);
    assert_eq!(info["maps"]["erosion"], false);
}

#[test]
fn new_supports_non_square_and_rejects_bad_sizes() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("rect.terrane");
    let v = run_json(&[
        "new",
        "--out",
        &s(&file),
        "--width",
        "64",
        "--height",
        "32",
        "--json",
    ]);
    assert_eq!(v["height"], 32);
    let bad = run(&["new", "--out", &s(&file), "--size", "8"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("too small"));
    let bad = run(&["new", "--out", &s(&file), "--size", "9000"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("too large"));
}

#[test]
fn new_preset_unknown_is_clean_error() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("x.terrane");
    let out = run(&["new", "--out", &s(&file), "--preset", "volcano"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("unknown preset 'volcano'"));
    assert!(!err.contains("panicked"));
}

#[test]
fn gen_fbm_is_deterministic_and_seed_sensitive() {
    let dir = tempdir().unwrap();
    let a = dir.path().join("a.terrane");
    let b = dir.path().join("b.terrane");
    let c = dir.path().join("c.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&a),
        "--generator",
        "fbm",
        "--size",
        "64",
        "--seed",
        "5",
        "--name",
        "same",
    ]);
    run_ok(&[
        "gen",
        "--out",
        &s(&b),
        "--generator",
        "fbm",
        "--size",
        "64",
        "--seed",
        "5",
        "--name",
        "same",
    ]);
    run_ok(&[
        "gen",
        "--out",
        &s(&c),
        "--generator",
        "fbm",
        "--size",
        "64",
        "--seed",
        "6",
        "--name",
        "same",
    ]);
    assert_eq!(fs::read(&a).unwrap(), fs::read(&b).unwrap());
    assert_ne!(fs::read(&a).unwrap(), fs::read(&c).unwrap());
}

#[test]
fn gen_supports_every_generator_with_flags() {
    let dir = tempdir().unwrap();
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("fbm", vec!["--frequency", "4", "--octaves", "5"]),
        ("ridged", vec!["--frequency", "2.5", "--octaves", "6"]),
        ("billow", vec!["--frequency", "2", "--octaves", "5"]),
        (
            "domain_warp",
            vec!["--warp-strength", "0.12", "--base-frequency", "2.5"],
        ),
        (
            "island",
            vec!["--mask", "radial", "--edge", "0.8", "--falloff", "1.4"],
        ),
        (
            "island",
            vec![
                "--mask",
                "noise",
                "--threshold",
                "0.45",
                "--softness",
                "0.1",
            ],
        ),
        (
            "terraces",
            vec!["--steps", "9", "--sharpness", "0.7", "--wobble", "0.1"],
        ),
        (
            "gradient",
            vec!["--angle-deg", "30", "--start", "0.1", "--end", "0.9"],
        ),
    ];
    for (i, (gen, flags)) in cases.iter().enumerate() {
        let file = dir.path().join(format!("g{i}.terrane"));
        let mut args = vec![
            "gen".to_string(),
            "--out".into(),
            s(&file),
            "--generator".into(),
            (*gen).into(),
            "--size".into(),
            "64".into(),
            "--seed".into(),
            "3".into(),
            "--json".into(),
        ];
        for f in flags {
            args.push((*f).to_string());
        }
        let arg_refs: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
        let out = run_ok(&arg_refs);
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["width"], 64, "{gen}");
        assert!(v["max"].as_f64().unwrap() > 0.0, "{gen}");
        assert_eq!(v["has_erosion_maps"], false, "{gen}");
    }
}

#[test]
fn gen_ops_json_clamps_and_invalid_ops_fail() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("ops.terrane");
    let ops = r#"[{"op":"clamp","min":0.0,"max":0.3}]"#;
    let v = run_json(&[
        "gen",
        "--out",
        &s(&file),
        "--generator",
        "fbm",
        "--size",
        "64",
        "--ops",
        ops,
        "--json",
    ]);
    assert!(v["max"].as_f64().unwrap() <= 0.3001);
    let bad = run(&[
        "gen",
        "--out",
        &s(&file),
        "--generator",
        "fbm",
        "--size",
        "64",
        "--ops",
        "[{\"op\":\"invert\",}]",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("valid JSON"));
}

#[test]
fn gen_unknown_generator_fails_cleanly() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("x.terrane");
    let out = run(&["gen", "--out", &s(&file), "--generator", "nope"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown generator"));
}

#[test]
fn gen_preset_rejects_ops() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("x.terrane");
    let out = run(&[
        "gen",
        "--out",
        &s(&file),
        "--preset",
        "alpine",
        "--size",
        "64",
        "--ops",
        "[]",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("preset"));
}

#[test]
fn erode_and_maps_produce_all_outputs() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    let eroded = dir.path().join("er.terrane");
    let maps_dir = dir.path().join("maps");
    run_ok(&[
        "gen",
        "--out",
        &s(&input),
        "--generator",
        "fbm",
        "--size",
        "64",
        "--seed",
        "4",
    ]);
    let v = run_json(&[
        "erode",
        "--in",
        &s(&input),
        "--out",
        &s(&eroded),
        "--droplets",
        "2000",
        "--max-steps",
        "30",
        "--brush-radius",
        "1.5",
        "--wave-size",
        "64",
        "--seed",
        "9",
        "--json",
    ]);
    assert_eq!(v["erosion"]["droplets"], 2000);
    assert_eq!(v["erosion"]["seed"], 9);
    assert!(v["erosion"]["eroded_cells"].as_u64().unwrap() > 0);
    assert_eq!(v["has_erosion_maps"], true);
    let info = run_json(&["info", "--in", &s(&eroded), "--json"]);
    assert_eq!(info["maps"]["flow"], true);
    assert_eq!(info["maps"]["wetness"], true);

    let v = run_json(&[
        "maps",
        "--in",
        &s(&eroded),
        "--out-dir",
        &s(&maps_dir),
        "--json",
    ]);
    assert_eq!(v["files"].as_array().unwrap().len(), 7);
    for name in [
        "heightmap.png",
        "shaded.png",
        "colour.png",
        "flow.png",
        "erosion.png",
        "deposition.png",
        "wetness.png",
    ] {
        let p = maps_dir.join(name);
        assert!(p.exists(), "missing {}", p.display());
        let bytes = fs::read(&p).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    }
}

#[test]
fn maps_default_skips_missing_and_explicit_errors() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    let maps_dir = dir.path().join("maps");
    run_ok(&["gen", "--out", &s(&input), "--size", "32"]);
    let v = run_json(&[
        "maps",
        "--in",
        &s(&input),
        "--out-dir",
        &s(&maps_dir),
        "--json",
    ]);
    assert_eq!(v["files"].as_array().unwrap().len(), 3);
    assert_eq!(v["skipped"].as_array().unwrap().len(), 4);
    let out = run(&[
        "maps",
        "--in",
        &s(&input),
        "--out-dir",
        &s(&maps_dir),
        "--maps",
        "flow",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("hydraulic erosion"));
}

#[test]
fn erode_invalid_parameter_is_clear() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    run_ok(&["gen", "--out", &s(&input), "--size", "32"]);
    let out = run(&[
        "erode",
        "--in",
        &s(&input),
        "--out",
        &s(&input),
        "--inertia",
        "2.0",
    ]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("inertia"));
    assert!(!err.contains("panicked"));
}

#[test]
fn thermal_with_strata_and_hardness_png() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    let t1 = dir.path().join("t1.terrane");
    let t2 = dir.path().join("t2.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&input),
        "--generator",
        "ridged",
        "--size",
        "48",
        "--seed",
        "3",
    ]);
    let v = run_json(&[
        "thermal",
        "--in",
        &s(&input),
        "--out",
        &s(&t1),
        "--talus",
        "30",
        "--iterations",
        "5",
        "--strata",
        "7",
        "--json",
    ]);
    assert_eq!(v["thermal"]["used_hardness"], true);
    let hardness = dir.path().join("hard.png");
    terrane_core::maps::write_gray8(&hardness, 48, 48, &vec![160u8; 48 * 48]).unwrap();
    let v = run_json(&[
        "thermal",
        "--in",
        &s(&input),
        "--out",
        &s(&t2),
        "--iterations",
        "3",
        "--hardness",
        &s(&hardness),
        "--json",
    ]);
    assert_eq!(v["thermal"]["used_hardness"], true);
    let both = run(&[
        "thermal",
        "--in",
        &s(&input),
        "--out",
        &s(&t2),
        "--strata",
        "3",
        "--hardness",
        &s(&hardness),
    ]);
    assert!(!both.status.success());
    assert!(String::from_utf8_lossy(&both.stderr).contains("not both"));
}

#[test]
fn export_formats_write_expected_files() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    run_ok(&["gen", "--out", &s(&input), "--size", "32", "--seed", "2"]);

    let png = dir.path().join("h.png");
    run_ok(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&png),
        "--format",
        "png16",
    ]);
    let data = fs::read(&png).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(data));
    let reader = dec.read_info().unwrap();
    assert_eq!(reader.info().bit_depth, png::BitDepth::Sixteen);
    assert_eq!(reader.info().width, 32);

    let colour = dir.path().join("c.png");
    run_ok(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&colour),
        "--format",
        "png8",
        "--map",
        "colour",
    ]);
    let data = fs::read(&colour).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(data));
    let reader = dec.read_info().unwrap();
    assert_eq!(reader.info().color_type, png::ColorType::Rgb);

    let r16 = dir.path().join("h.r16");
    run_ok(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&r16),
        "--format",
        "raw16",
    ]);
    assert_eq!(fs::metadata(&r16).unwrap().len(), 32 * 32 * 2);

    let r32 = dir.path().join("h.r32");
    run_ok(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&r32),
        "--format",
        "raw32",
    ]);
    assert_eq!(fs::metadata(&r32).unwrap().len(), 32 * 32 * 4);

    let obj = dir.path().join("m.obj");
    let v = run_json(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&obj),
        "--format",
        "obj",
        "--stride",
        "4",
        "--json",
    ]);
    assert_eq!(v["stride"], 4);
    let text = fs::read_to_string(&obj).unwrap();
    assert!(text.starts_with("# Terrane"));
    assert_eq!(text.lines().filter(|l| l.starts_with("v ")).count(), 9 * 9);

    let stl = dir.path().join("m.stl");
    run_ok(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&stl),
        "--format",
        "stl",
        "--stride",
        "4",
    ]);
    let bytes = fs::read(&stl).unwrap();
    let tris = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]);
    assert_eq!(tris, 2 * 8 * 8);
    assert_eq!(bytes.len() as u32, 84 + tris * 50);
}

#[test]
fn export_invalid_format_fails_cleanly() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    run_ok(&["gen", "--out", &s(&input), "--size", "32"]);
    let out = run(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&dir.path().join("x")),
        "--format",
        "tiff",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown export format"));
}

#[test]
fn set_meta_updates_and_requires_a_field() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    let out = dir.path().join("out.terrane");
    run_ok(&["gen", "--out", &s(&input), "--size", "32"]);
    let v = run_json(&[
        "set-meta",
        "--in",
        &s(&input),
        "--out",
        &s(&out),
        "--name",
        "Peak",
        "--world-size",
        "3000",
        "--height-scale",
        "600",
        "--sea-level",
        "40",
        "--seed",
        "77",
        "--json",
    ]);
    assert_eq!(v["meta"]["name"], "Peak");
    assert_eq!(v["meta"]["seed"], 77);
    let info = run_json(&["info", "--in", &s(&out), "--json"]);
    assert_eq!(info["meta"]["sea_level_m"], 40.0);
    let bad = run(&["set-meta", "--in", &s(&input), "--out", &s(&out)]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("at least one"));
}

#[test]
fn batch_runs_jobs_from_json() {
    let dir = tempdir().unwrap();
    let base = dir.path().join("base.terrane");
    let eroded = dir.path().join("eroded.terrane");
    let maps = dir.path().join("maps");
    let plan = dir.path().join("plan.json");
    let plan_json = serde_json::json!({
        "jobs": [
            {"cmd": "gen", "out": s(&base), "generator": "fbm", "size": 48, "seed": 3},
            {"cmd": "erode", "in": s(&base), "out": s(&eroded), "droplets": 900, "max_steps": 20, "wave_size": 64},
            {"cmd": "maps", "in": s(&eroded), "out_dir": s(&maps), "maps": "height,shaded,colour"},
            {"cmd": "info", "in": s(&eroded)}
        ]
    });
    fs::write(&plan, serde_json::to_string_pretty(&plan_json).unwrap()).unwrap();
    let v = run_json(&["batch", "--file", &s(&plan), "--json"]);
    assert_eq!(v["count"], 4);
    assert!(base.exists() && eroded.exists());
    assert!(maps.join("heightmap.png").exists());
    assert!(maps.join("shaded.png").exists());
    assert!(maps.join("colour.png").exists());
}

#[test]
fn batch_rejects_nested_batch_and_bad_plan() {
    let dir = tempdir().unwrap();
    let plan = dir.path().join("bad.json");
    fs::write(&plan, r#"{"jobs":[{"cmd":"batch","file":"x.json"}]}"#).unwrap();
    let out = run(&["batch", "--file", &s(&plan)]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot be nested"));
    fs::write(&plan, r#"{"nope":[]}"#).unwrap();
    let out = run(&["batch", "--file", &s(&plan)]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("jobs"));
}

#[test]
fn missing_and_corrupt_files_give_clear_errors() {
    let dir = tempdir().unwrap();
    let missing = dir.path().join("missing.terrane");
    let out = run(&["info", "--in", &s(&missing)]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("cannot load"));
    assert!(!err.contains("panicked"));

    let corrupt = dir.path().join("corrupt.terrane");
    fs::write(&corrupt, b"not a terrane file at all").unwrap();
    let out = run(&["info", "--in", &s(&corrupt)]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("not a Terrane file"));
    assert!(!err.contains("panicked"));
}

#[test]
fn render_smoke_writes_colour_shaded_and_wireframe_pngs() {
    if !gpu_available() {
        eprintln!("skipping GPU test: no Vulkan adapter");
        return;
    }
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&input),
        "--generator",
        "fbm",
        "--size",
        "64",
        "--seed",
        "5",
    ]);
    for (mode, name) in [
        ("colour", "c.png"),
        ("shaded", "s.png"),
        ("wireframe", "w.png"),
    ] {
        let out = dir.path().join(name);
        let v = run_json(&[
            "render",
            "--in",
            &s(&input),
            "--out",
            &s(&out),
            "--width",
            "160",
            "--height",
            "100",
            "--mode",
            mode,
            "--backend",
            "vulkan",
            "--json",
        ]);
        assert_eq!(v["width"], 160);
        assert_eq!(v["height"], 100);
        assert_eq!(v["mode"], mode);
        assert!(!v["adapter"].as_str().unwrap().is_empty());
        let bytes = fs::read(&out).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let dec = png::Decoder::new(std::io::Cursor::new(bytes));
        let reader = dec.read_info().unwrap();
        assert_eq!(reader.info().width, 160);
        assert_eq!(reader.info().height, 100);
    }
}

#[test]
fn render_rejects_bad_mode() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    run_ok(&["gen", "--out", &s(&input), "--size", "32"]);
    let out = run(&[
        "render",
        "--in",
        &s(&input),
        "--out",
        &s(&dir.path().join("x.png")),
        "--mode",
        "hologram",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown render mode"));
}

#[test]
fn mcp_subcommand_initializes() {
    let mut child = terrane()
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let req = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}});
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(format!("{req}\n").as_bytes())
        .unwrap();
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    let v: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(v["result"]["serverInfo"]["name"], "terrane");
}

fn simple_graph_json(seed: u64) -> String {
    serde_json::to_string(&serde_json::json!({
        "format": "terrane-graph",
        "version": 1,
        "nodes": [
            {"id": "gen", "kind": {"type": "generator", "generator": {"type": "fbm", "seed": seed, "frequency": 2.6, "octaves": 6, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}}, "x": 0.0, "y": 0.0},
            {"id": "out", "kind": {"type": "output"}, "x": 180.0, "y": 0.0}
        ],
        "connections": [
            {"from": {"node": "gen", "port": "height"}, "to": {"node": "out", "port": "height"}}
        ]
    }))
    .unwrap()
}

#[test]
fn graph_validate_run_and_embed_roundtrip() {
    let dir = tempdir().unwrap();
    let graph_path = dir.path().join("graph.json");
    fs::write(&graph_path, simple_graph_json(7)).unwrap();
    let valid = run_json(&["graph", "validate", "--file", &s(&graph_path), "--json"]);
    assert_eq!(valid["valid"], true);
    assert_eq!(valid["nodes"], 2);
    assert_eq!(valid["connections"], 1);
    assert_eq!(valid["errors"].as_array().unwrap().len(), 0);

    let project = dir.path().join("project.terrane");
    let ran = run_json(&[
        "graph",
        "run",
        "--file",
        &s(&graph_path),
        "--out",
        &s(&project),
        "--size",
        "64",
        "--name",
        "graph project",
        "--world-size",
        "2000",
        "--height-scale",
        "500",
        "--sea-level",
        "25",
        "--seed",
        "9",
        "--json",
    ]);
    assert_eq!(ran["width"], 64);
    assert_eq!(ran["meta"]["name"], "graph project");
    assert_eq!(ran["meta"]["world_size_m"], 2000.0);
    assert_eq!(ran["meta"]["seed"], 9);
    assert_eq!(ran["graph"]["nodes"], 2);
    assert_eq!(ran["graph"]["evaluated_nodes"], 2);
    assert_eq!(ran["graph"]["order"], serde_json::json!(["gen", "out"]));

    let info = run_json(&["info", "--in", &s(&project), "--json"]);
    assert_eq!(info["format_version"], 3);
    assert_eq!(info["graph"]["nodes"], 2);
    assert_eq!(info["graph"]["connections"], 1);
    assert_eq!(info["graph"]["output"], "out");
    assert_eq!(info["graph"]["node_types"]["generator"], 1);
    assert_eq!(info["graph"]["node_types"]["output"], 1);

    let from_project = run_json(&["graph", "validate", "--in", &s(&project), "--json"]);
    assert_eq!(from_project["valid"], true);

    let rerun = dir.path().join("rerun.terrane");
    let out2 = run_json(&[
        "graph",
        "run",
        "--in",
        &s(&project),
        "--out",
        &s(&rerun),
        "--json",
    ]);
    assert_eq!(out2["width"], 64);
    assert_eq!(out2["meta"]["name"], "graph project");
    let raw_a = dir.path().join("a.raw32");
    let raw_b = dir.path().join("b.raw32");
    run_ok(&[
        "export",
        "--in",
        &s(&project),
        "--out",
        &s(&raw_a),
        "--format",
        "raw32",
    ]);
    run_ok(&[
        "export",
        "--in",
        &s(&rerun),
        "--out",
        &s(&raw_b),
        "--format",
        "raw32",
    ]);
    assert_eq!(fs::read(&raw_a).unwrap(), fs::read(&raw_b).unwrap());
}

#[test]
fn graph_run_matches_gen_cli_bit_for_bit() {
    let dir = tempdir().unwrap();
    let graph_path = dir.path().join("graph.json");
    fs::write(&graph_path, simple_graph_json(7)).unwrap();
    let graph_out = dir.path().join("graph.terrane");
    run_ok(&[
        "graph",
        "run",
        "--file",
        &s(&graph_path),
        "--out",
        &s(&graph_out),
        "--size",
        "64",
        "--json",
    ]);
    let gen_out = dir.path().join("gen.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&gen_out),
        "--generator",
        "fbm",
        "--size",
        "64",
        "--seed",
        "7",
        "--frequency",
        "2.6",
        "--octaves",
        "6",
        "--lacunarity",
        "2.0",
        "--gain",
        "0.5",
        "--json",
    ]);
    let raw_g = dir.path().join("graph.raw32");
    let raw_c = dir.path().join("gen.raw32");
    run_ok(&[
        "export",
        "--in",
        &s(&graph_out),
        "--out",
        &s(&raw_g),
        "--format",
        "raw32",
    ]);
    run_ok(&[
        "export",
        "--in",
        &s(&gen_out),
        "--out",
        &s(&raw_c),
        "--format",
        "raw32",
    ]);
    assert_eq!(fs::read(&raw_g).unwrap(), fs::read(&raw_c).unwrap());
}

#[test]
fn graph_validate_reports_invalid_graphs_and_missing_source() {
    let dir = tempdir().unwrap();
    let bad = dir.path().join("bad.json");
    fs::write(
        &bad,
        r#"{"format":"terrane-graph","version":1,"nodes":[{"id":"gen","kind":{"type":"generator","generator":{"type":"fbm","seed":1,"frequency":3.0,"octaves":7,"lacunarity":2.0,"gain":0.5,"offset":0.0}}}],"connections":[]}"#,
    )
    .unwrap();
    let out = run(&["graph", "validate", "--file", &s(&bad), "--json"]);
    assert!(!out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["valid"], false);
    assert!(v["errors"][0]
        .as_str()
        .unwrap()
        .contains("exactly one output"));

    let out = run(&["graph", "validate", "--json"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("give a graph with"));
}

#[test]
fn brush_cli_tools_are_deterministic_and_keep_graph() {
    let dir = tempdir().unwrap();
    let graph_path = dir.path().join("graph.json");
    fs::write(&graph_path, simple_graph_json(7)).unwrap();
    let project = dir.path().join("project.terrane");
    run_ok(&[
        "graph",
        "run",
        "--file",
        &s(&graph_path),
        "--out",
        &s(&project),
        "--size",
        "64",
        "--json",
    ]);
    let before = run_json(&["info", "--in", &s(&project), "--json"]);

    let raised = dir.path().join("raised.terrane");
    let v = run_json(&[
        "brush",
        "--in",
        &s(&project),
        "--out",
        &s(&raised),
        "--tool",
        "raise",
        "--x",
        "0.5",
        "--y",
        "0.5",
        "--radius",
        "0.25",
        "--strength",
        "1.0",
        "--json",
    ]);
    assert!(v["brush"]["changed_cells"].as_u64().unwrap() > 10);
    assert!(v["brush"]["max_delta"].as_f64().unwrap() > 0.2);
    assert_eq!(v["graph_embedded"], true);
    let after = run_json(&["info", "--in", &s(&raised), "--json"]);
    assert_eq!(after["format_version"], 3);
    assert!(after["graph"]["nodes"].as_u64().unwrap() == 2);
    assert!(after["max"].as_f64().unwrap() > before["max"].as_f64().unwrap());

    // Same dab again gives the same file bytes.
    let again = dir.path().join("again.terrane");
    run_ok(&[
        "brush",
        "--in",
        &s(&project),
        "--out",
        &s(&again),
        "--tool",
        "raise",
        "--x",
        "0.5",
        "--y",
        "0.5",
        "--radius",
        "0.25",
        "--strength",
        "1.0",
        "--json",
    ]);
    assert_eq!(fs::read(&raised).unwrap(), fs::read(&again).unwrap());

    let flat = dir.path().join("flat.terrane");
    run_ok(&[
        "new",
        "--out",
        &s(&flat),
        "--size",
        "64",
        "--fill",
        "0.5",
        "--json",
    ]);
    let flat2 = dir.path().join("flat2.terrane");
    let v = run_json(&[
        "brush",
        "--in",
        &s(&flat),
        "--out",
        &s(&flat2),
        "--tool",
        "flatten",
        "--target",
        "0.3",
        "--radius",
        "0.4",
        "--strength",
        "1.0",
        "--json",
    ]);
    assert!(v["brush"]["changed_cells"].as_u64().unwrap() > 0);
    let info = run_json(&["info", "--in", &s(&flat2), "--json"]);
    assert!((info["mean"].as_f64().unwrap() - 0.5).abs() < 0.1);
    assert!(info["min"].as_f64().unwrap() < 0.5);

    let out = run(&[
        "brush",
        "--in",
        &s(&flat),
        "--out",
        &s(&flat2),
        "--tool",
        "melt",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown brush tool"));
}

#[test]
fn batch_runs_graph_and_brush_jobs() {
    let dir = tempdir().unwrap();
    let graph_path = dir.path().join("graph.json");
    fs::write(&graph_path, simple_graph_json(7)).unwrap();
    let project = dir.path().join("batch.terrane");
    let brushed = dir.path().join("brushed.terrane");
    let plan = dir.path().join("plan.json");
    let plan_json = serde_json::json!({
        "jobs": [
            {"cmd": "graph", "action": "run", "file": s(&graph_path), "out": s(&project), "size": 48},
            {"cmd": "brush", "in": s(&project), "out": s(&brushed), "tool": "smooth", "x": 0.5, "y": 0.5, "radius": 0.3, "strength": 0.8}
        ]
    });
    fs::write(&plan, serde_json::to_string(&plan_json).unwrap()).unwrap();
    let v = run_json(&["batch", "--file", &s(&plan), "--json"]);
    assert_eq!(v["count"], 2);
    assert_eq!(v["jobs"][0]["cmd"], "graph");
    assert_eq!(v["jobs"][0]["result"]["graph"]["nodes"], 2);
    assert_eq!(v["jobs"][1]["cmd"], "brush");
    assert!(
        v["jobs"][1]["result"]["brush"]["changed_cells"]
            .as_u64()
            .unwrap()
            > 0
    );
    let info = run_json(&["info", "--in", &s(&brushed), "--json"]);
    assert_eq!(info["graph"]["nodes"], 2);
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[test]
fn mask_generators_operations_paint_and_export() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("masks.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&project),
        "--generator",
        "fbm",
        "--size",
        "48",
        "--seed",
        "5",
    ]);

    for (i, kind) in ["slope", "height", "curvature", "flow", "wetness", "noise"]
        .iter()
        .enumerate()
    {
        let name = format!("m_{kind}");
        let v = run_json(&[
            "mask",
            "generate",
            "--in",
            &s(&project),
            "--name",
            &name,
            "--kind",
            kind,
            "--json",
        ]);
        assert_eq!(v["name"], name);
        assert_eq!(v["masks"], i + 1);
        let min = v["mask"]["min"].as_f64().unwrap();
        let max = v["mask"]["max"].as_f64().unwrap();
        assert!(min >= 0.0 && max <= 1.0, "{kind}: {min}..{max}");
        assert!(max > min, "{kind} mask should not be constant");
    }

    // Painted: paint a source mask, then generate a copy from it.
    let painted = run_json(&[
        "mask",
        "paint",
        "--in",
        &s(&project),
        "--name",
        "painted_src",
        "--x",
        "0.5",
        "--y",
        "0.5",
        "--radius",
        "0.35",
        "--strength",
        "1.0",
        "--json",
    ]);
    assert!(painted["paint"]["changed_cells"].as_u64().unwrap() > 20);
    assert!(painted["mask"]["max"].as_f64().unwrap() > 0.9);
    let copied = run_json(&[
        "mask",
        "generate",
        "--in",
        &s(&project),
        "--name",
        "painted_copy",
        "--kind",
        "painted",
        "--painted",
        "painted_src",
        "--json",
    ]);
    assert!(
        (copied["mask"]["max"].as_f64().unwrap() - painted["mask"]["max"].as_f64().unwrap()).abs()
            < 1e-6
    );

    let ops: Vec<Vec<&str>> = vec![
        vec![
            "--op", "combine", "--a", "m_slope", "--b", "m_noise", "--mode", "multiply",
            "--amount", "0.8",
        ],
        vec!["--op", "invert", "--a", "m_curvature"],
        vec!["--op", "blur", "--a", "m_slope", "--radius", "2"],
        vec!["--op", "erode", "--a", "m_noise", "--radius", "1"],
        vec!["--op", "dilate", "--a", "m_noise", "--radius", "1"],
        vec![
            "--op",
            "levels",
            "--a",
            "m_wetness",
            "--in-low",
            "0.2",
            "--in-high",
            "0.8",
            "--gamma",
            "1.2",
            "--out-low",
            "0.1",
            "--out-high",
            "0.9",
        ],
    ];
    for (i, extra) in ops.iter().enumerate() {
        let name = format!("op_{i}");
        let mut args = vec![
            "mask".to_string(),
            "op".into(),
            "--in".into(),
            s(&project),
            "--name".into(),
            name.clone(),
            "--json".into(),
        ];
        for e in extra {
            args.push((*e).to_string());
        }
        let refs: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
        let v = run_json(&refs);
        assert_eq!(v["mask"]["name"], name);
        let min = v["mask"]["min"].as_f64().unwrap();
        let max = v["mask"]["max"].as_f64().unwrap();
        assert!(min >= 0.0 && max <= 1.0, "{name}: {min}..{max}");
    }

    let list = run_json(&["mask", "list", "--in", &s(&project), "--json"]);
    assert_eq!(list["masks"].as_array().unwrap().len(), 14);

    let png = dir.path().join("slope.png");
    let exported = run_json(&[
        "mask",
        "export",
        "--in",
        &s(&project),
        "--name",
        "m_slope",
        "--out",
        &s(&png),
        "--json",
    ]);
    assert_eq!(exported["width"], 48);
    let data = fs::read(&png).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(data));
    let reader = dec.read_info().unwrap();
    assert_eq!(reader.info().color_type, png::ColorType::Grayscale);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    assert_eq!(reader.info().width, 48);

    let info = run_json(&["info", "--in", &s(&project), "--json"]);
    assert_eq!(info["format_version"], 3);
    assert_eq!(info["masks"].as_array().unwrap().len(), 14);

    // Unknown generator, op and mask are clean errors.
    let bad = run(&[
        "mask",
        "generate",
        "--in",
        &s(&project),
        "--name",
        "x",
        "--kind",
        "magic",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("unknown mask generator"));
    let bad = run(&[
        "mask",
        "op",
        "--in",
        &s(&project),
        "--name",
        "x",
        "--op",
        "invert",
        "--a",
        "nope",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("does not exist"));
}

#[test]
fn splat_assign_paint_list_and_export_pngs() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("splat.terrane");
    let out_dir = dir.path().join("splat-out");
    run_ok(&[
        "gen",
        "--out",
        &s(&project),
        "--generator",
        "fbm",
        "--size",
        "32",
        "--seed",
        "2",
    ]);
    run_ok(&[
        "mask",
        "generate",
        "--in",
        &s(&project),
        "--name",
        "noise",
        "--kind",
        "noise",
        "--json",
    ]);
    let assigned = run_json(&[
        "splat",
        "assign",
        "--in",
        &s(&project),
        "--material",
        "grass",
        "--mask",
        "noise",
        "--weight",
        "1.0",
        "--json",
    ]);
    assert_eq!(assigned["splat"]["materials"][0]["name"], "grass");
    assert_eq!(assigned["splat"]["bad_cells"], 0);
    let assigned = run_json(&[
        "splat",
        "assign",
        "--in",
        &s(&project),
        "--material",
        "rock",
        "--json",
    ]);
    assert_eq!(assigned["splat"]["materials"].as_array().unwrap().len(), 2);
    assert_eq!(assigned["splat"]["bad_cells"], 0);
    let painted = run_json(&[
        "splat",
        "paint",
        "--in",
        &s(&project),
        "--material",
        "sand",
        "--x",
        "0.5",
        "--y",
        "0.5",
        "--radius",
        "0.3",
        "--strength",
        "0.9",
        "--json",
    ]);
    assert!(painted["paint"]["changed_cells"].as_u64().unwrap() > 10);
    assert_eq!(painted["splat"]["bad_cells"], 0);

    let list = run_json(&["splat", "list", "--in", &s(&project), "--json"]);
    assert_eq!(list["splat"]["materials"].as_array().unwrap().len(), 3);
    assert_eq!(list["splat"]["bad_cells"], 0);

    let exported = run_json(&[
        "splat",
        "export",
        "--in",
        &s(&project),
        "--out-dir",
        &s(&out_dir),
        "--prefix",
        "mat",
        "--json",
    ]);
    assert_eq!(exported["files"].as_array().unwrap().len(), 4);
    for name in [
        "mat-grass.png",
        "mat-rock.png",
        "mat-sand.png",
        "mat-preview.png",
    ] {
        assert!(out_dir.join(name).exists(), "missing {name}");
    }
    let grass = fs::read(out_dir.join("mat-grass.png")).unwrap();
    let reader = png::Decoder::new(std::io::Cursor::new(grass))
        .read_info()
        .unwrap();
    assert_eq!(reader.info().color_type, png::ColorType::Grayscale);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let preview = fs::read(out_dir.join("mat-preview.png")).unwrap();
    let reader = png::Decoder::new(std::io::Cursor::new(preview))
        .read_info()
        .unwrap();
    assert_eq!(reader.info().color_type, png::ColorType::Rgb);
    assert_eq!(reader.info().width, 32);

    let info = run_json(&["info", "--in", &s(&project), "--json"]);
    assert_eq!(info["splat"]["materials"].as_array().unwrap().len(), 3);
    assert_eq!(info["format_version"], 3);

    let bad = run(&[
        "splat",
        "assign",
        "--in",
        &s(&project),
        "--material",
        "grass",
        "--mask",
        "missing",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("does not exist"));
}

#[test]
fn gen_erode_and_thermal_accept_mask_inputs() {
    let dir = tempdir().unwrap();
    let base = dir.path().join("base.terrane");
    let masked = dir.path().join("masked.terrane");
    let kept = dir.path().join("kept.terrane");
    let eroded = dir.path().join("eroded.terrane");
    let therm = dir.path().join("thermal.terrane");
    let mask_png = dir.path().join("keep.png");

    run_ok(&[
        "gen",
        "--out",
        &s(&base),
        "--size",
        "48",
        "--seed",
        "4",
        "--json",
    ]);
    run_ok(&[
        "mask",
        "paint",
        "--in",
        &s(&base),
        "--out",
        &s(&kept),
        "--name",
        "keep",
        "--x",
        "0.5",
        "--y",
        "0.5",
        "--radius",
        "0.5",
        "--strength",
        "1.0",
        "--json",
    ]);
    run_ok(&[
        "mask",
        "export",
        "--in",
        &s(&kept),
        "--name",
        "keep",
        "--out",
        &s(&mask_png),
        "--json",
    ]);

    // gen --mask-png limits where the generated terrain applies.
    run_ok(&[
        "gen",
        "--out",
        &s(&masked),
        "--size",
        "48",
        "--seed",
        "4",
        "--mask-png",
        &s(&mask_png),
        "--json",
    ]);
    let raw_a = dir.path().join("a.raw32");
    let raw_b = dir.path().join("b.raw32");
    run_ok(&[
        "export",
        "--in",
        &s(&base),
        "--out",
        &s(&raw_a),
        "--format",
        "raw32",
    ]);
    run_ok(&[
        "export",
        "--in",
        &s(&masked),
        "--out",
        &s(&raw_b),
        "--format",
        "raw32",
    ]);
    assert_ne!(fs::read(&raw_a).unwrap(), fs::read(&raw_b).unwrap());
    let info = run_json(&["info", "--in", &s(&masked), "--json"]);
    assert!(info["min"].as_f64().unwrap() >= 0.0);
    assert!(info["max"].as_f64().unwrap() <= 1.0);

    // Erode with a named project mask keeps the mask and graph in the project.
    let er = run_json(&[
        "erode",
        "--in",
        &s(&kept),
        "--out",
        &s(&eroded),
        "--droplets",
        "600",
        "--max-steps",
        "20",
        "--wave-size",
        "64",
        "--mask",
        "keep",
        "--json",
    ]);
    assert_eq!(er["mask"], "keep");
    assert_eq!(er["masks"], 1);
    let info = run_json(&["info", "--in", &s(&eroded), "--json"]);
    assert_eq!(info["masks"].as_array().unwrap().len(), 1);

    // Erode with a PNG mask path.
    run_ok(&[
        "erode",
        "--in",
        &s(&kept),
        "--out",
        &s(&eroded),
        "--droplets",
        "600",
        "--max-steps",
        "20",
        "--wave-size",
        "64",
        "--mask",
        &s(&mask_png),
        "--json",
    ]);

    // Thermal with a named mask.
    let th = run_json(&[
        "thermal",
        "--in",
        &s(&kept),
        "--out",
        &s(&therm),
        "--iterations",
        "5",
        "--mask",
        "keep",
        "--strata",
        "4",
        "--json",
    ]);
    assert_eq!(th["mask"], "keep");
    assert_eq!(th["masks"], 1);
    let info = run_json(&["info", "--in", &s(&therm), "--json"]);
    assert_eq!(info["masks"].as_array().unwrap().len(), 1);

    let bad = run(&[
        "erode",
        "--in",
        &s(&kept),
        "--out",
        &s(&eroded),
        "--mask",
        "nope",
        "--droplets",
        "10",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("does not exist"));
}

#[test]
fn v2_project_opens_and_rewrites_as_v3() {
    let dir = tempdir().unwrap();
    let v2 = dir.path().join("old-v2.terrane");
    let header = serde_json::json!({
        "format": "terrane",
        "width": 16,
        "height": 16,
        "channels": ["height"],
        "meta": {"name": "v2", "world_size_m": 100.0, "height_scale_m": 10.0, "sea_level_m": 0.0, "seed": 3}
    });
    let header_bytes = serde_json::to_vec(&header).unwrap();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"TERRANE\0");
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&header_bytes);
    for i in 0..256u32 {
        bytes.extend_from_slice(&(i as f32 / 1000.0).to_le_bytes());
    }
    let crc = crc32(&bytes);
    bytes.extend_from_slice(&crc.to_le_bytes());
    fs::write(&v2, &bytes).unwrap();

    let info = run_json(&["info", "--in", &s(&v2), "--json"]);
    assert_eq!(info["format_version"], 2);
    assert_eq!(info["width"], 16);

    // Any editing command rewrites the file as v3 and keeps the heights.
    let out = dir.path().join("new-v3.terrane");
    let painted = run_json(&[
        "mask",
        "paint",
        "--in",
        &s(&v2),
        "--out",
        &s(&out),
        "--name",
        "m",
        "--json",
    ]);
    assert_eq!(painted["masks"], 1);
    let info = run_json(&["info", "--in", &s(&out), "--json"]);
    assert_eq!(info["format_version"], 3);
    assert_eq!(info["width"], 16);
    assert_eq!(info["min"], 0.0);
    assert!((info["max"].as_f64().unwrap() - 0.255).abs() < 1e-5);
}

#[test]
fn batch_runs_mask_and_splat_jobs() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("batch.terrane");
    let out_dir = dir.path().join("splat");
    let plan = dir.path().join("plan.json");
    let plan_json = serde_json::json!({
        "jobs": [
            {"cmd": "gen", "out": s(&project), "size": 40, "seed": 6},
            {"cmd": "mask", "action": "generate", "in": s(&project), "name": "slope", "kind": "slope"},
            {"cmd": "mask", "action": "op", "in": s(&project), "name": "inv", "op": "invert", "a": "slope"},
            {"cmd": "splat", "action": "assign", "in": s(&project), "material": "rock", "mask": "inv"},
            {"cmd": "splat", "action": "paint", "in": s(&project), "material": "grass", "x": 0.5, "y": 0.5, "radius": 0.4},
            {"cmd": "splat", "action": "export", "in": s(&project), "out_dir": s(&out_dir), "prefix": "p"},
            {"cmd": "info", "in": s(&project)}
        ]
    });
    fs::write(&plan, serde_json::to_string(&plan_json).unwrap()).unwrap();
    let v = run_json(&["batch", "--file", &s(&plan), "--json"]);
    assert_eq!(v["count"], 7);
    assert_eq!(v["jobs"][1]["result"]["name"], "slope");
    assert_eq!(v["jobs"][2]["result"]["op"], "invert");
    assert_eq!(v["jobs"][6]["result"]["format_version"], 3);
    assert_eq!(v["jobs"][6]["result"]["masks"].as_array().unwrap().len(), 2);
    assert!(out_dir.join("p-rock.png").exists());
    assert!(out_dir.join("p-grass.png").exists());
    assert!(out_dir.join("p-preview.png").exists());
}
