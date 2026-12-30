use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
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
    assert!(
        text.contains(env!("CARGO_PKG_VERSION")),
        "version output: {text}"
    );
    assert!(text.contains("terrane"));
}

#[test]
fn help_lists_all_commands() {
    let out = run_ok(&["--help"]);
    let text = String::from_utf8_lossy(&out.stdout);
    for cmd in [
        "new", "gen", "erode", "thermal", "info", "migrate", "maps", "export", "render",
        "set-meta", "graph", "brush", "mask", "splat", "material", "pad", "texture", "albedo",
        "bake", "batch", "mcp", "presets", "prompt", "river", "road", "object", "tile", "process",
        "plugin",
    ] {
        assert!(text.contains(cmd), "help is missing command {cmd}");
    }
}

#[test]
fn presets_json_lists_five_terrain_and_erosion_presets() {
    let v = run_json(&["presets", "--json"]);
    assert_eq!(v["terrain_presets"].as_array().unwrap().len(), 5);
    assert_eq!(v["erosion_presets"].as_array().unwrap().len(), 5);
    assert_eq!(v["river_presets"].as_array().unwrap().len(), 2);
    assert_eq!(v["road_presets"].as_array().unwrap().len(), 2);
    assert_eq!(v["object_presets"].as_array().unwrap().len(), 3);
    let prompt = v["prompt_presets"].as_array().unwrap();
    assert_eq!(prompt.len(), 8);
    assert!(prompt.iter().any(|p| p["name"] == "mountain-river"));
    assert!(prompt.iter().any(|p| p["name"] == "volcanic-crater-lake"));
    assert!(v["river_presets"][0]["meander"].as_f64().unwrap() > 0.0);
    assert_eq!(v["road_presets"][0]["mode"], "both");
    assert_eq!(v["object_presets"][0]["kind"]["type"], "box");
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
    assert_eq!(v["files"].as_array().unwrap().len(), 9);
    for name in [
        "heightmap.png",
        "shaded.png",
        "colour.png",
        "normal.png",
        "flow.png",
        "erosion.png",
        "deposition.png",
        "wetness.png",
        "sediment.png",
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
    assert_eq!(v["files"].as_array().unwrap().len(), 4);
    assert_eq!(v["skipped"].as_array().unwrap().len(), 5);
    assert!(maps_dir.join("normal.png").exists());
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
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["schema_version"], 2);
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
    assert_eq!(after["format_version"], 7);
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
    assert_eq!(info["format_version"], 7);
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
    assert_eq!(info["format_version"], 7);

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
    assert_eq!(info["format_version"], 7);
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
    assert_eq!(v["jobs"][6]["result"]["format_version"], 7);
    assert_eq!(v["jobs"][6]["result"]["masks"].as_array().unwrap().len(), 2);
    assert!(out_dir.join("p-rock.png").exists());
    assert!(out_dir.join("p-grass.png").exists());
    assert!(out_dir.join("p-preview.png").exists());
}

fn png_sig(path: &Path) -> bool {
    let bytes = fs::read(path).unwrap_or_default();
    bytes.len() > 24 && &bytes[..8] == b"\x89PNG\r\n\x1a\n"
}

fn write_test_pngs(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let albedo = dir.join("albedo.png");
    let mut rgb = vec![0u8; 4 * 4 * 3];
    for y in 0..4 {
        for x in 0..4 {
            let i = (y * 4 + x) * 3;
            rgb[i] = if (x + y) % 2 == 0 { 200 } else { 40 };
            rgb[i + 1] = 120;
            rgb[i + 2] = 60;
        }
    }
    terrane_core::maps::write_rgb8(&albedo, 4, 4, &rgb).unwrap();
    let rough = dir.join("rough.png");
    terrane_core::maps::write_gray8(&rough, 4, 4, &[180u8; 16]).unwrap();
    let normal = dir.join("normal.png");
    let nrm = [128u8, 128, 255]
        .into_iter()
        .cycle()
        .take(4 * 4 * 3)
        .collect::<Vec<u8>>();
    terrane_core::maps::write_rgb8(&normal, 4, 4, &nrm).unwrap();
    (albedo, rough, normal)
}

#[test]
fn texture_import_list_replace_and_errors() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("tex.terrane");
    run_ok(&["gen", "--out", &s(&project), "--size", "32", "--seed", "3"]);
    let (albedo_png, _, _) = write_test_pngs(dir.path());

    let imported = run_json(&[
        "texture",
        "import",
        &s(&project),
        &s(&albedo_png),
        "--name",
        "rock",
        "--kind",
        "albedo",
        "--json",
    ]);
    assert_eq!(imported["texture"]["name"], "rock");
    assert_eq!(imported["texture"]["kind"], "albedo");
    assert_eq!(imported["texture"]["width"], 4);
    assert_eq!(imported["texture"]["height"], 4);
    assert_eq!(imported["replaced"], false);
    assert_eq!(imported["textures"].as_array().unwrap().len(), 1);
    assert_eq!(imported["output"], s(&project));

    let out = dir.path().join("copy.terrane");
    let flagged = run_json(&[
        "texture",
        "import",
        "--in",
        &s(&project),
        "--png",
        &s(&albedo_png),
        "--name",
        "rock",
        "--kind",
        "albedo",
        "--replace",
        "--out",
        &s(&out),
        "--json",
    ]);
    assert_eq!(flagged["replaced"], true);
    assert_eq!(flagged["output"], s(&out));

    let list = run_json(&["texture", "list", "--in", &s(&project), "--json"]);
    assert_eq!(list["count"], 1);
    assert_eq!(list["textures"][0]["kind"], "albedo");

    let bad = run(&[
        "texture",
        "import",
        &s(&project),
        &s(&albedo_png),
        "--name",
        "rock",
        "--kind",
        "albedo",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("already exists"));

    let bad_kind = run(&[
        "texture",
        "import",
        &s(&project),
        &s(&albedo_png),
        "--name",
        "other",
        "--kind",
        "bump",
    ]);
    assert!(!bad_kind.status.success());
    assert!(String::from_utf8_lossy(&bad_kind.stderr).contains("unknown texture kind"));

    let not_png = dir.path().join("not.png");
    fs::write(&not_png, b"not a png").unwrap();
    let bad_png = run(&[
        "texture",
        "import",
        &s(&project),
        &s(&not_png),
        "--name",
        "bad",
    ]);
    assert!(!bad_png.status.success());
    assert!(String::from_utf8_lossy(&bad_png.stderr).contains("PNG"));
}

#[test]
fn albedo_layers_cover_all_kinds_flags_and_remove() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("albedo.terrane");
    run_ok(&["gen", "--out", &s(&project), "--size", "32", "--seed", "4"]);
    run_ok(&[
        "mask",
        "generate",
        "--in",
        &s(&project),
        "--name",
        "noise",
        "--kind",
        "noise",
    ]);
    run_ok(&[
        "splat",
        "assign",
        "--in",
        &s(&project),
        "--material",
        "rock",
        "--mask",
        "noise",
    ]);
    let (albedo_png, rough_png, _) = write_test_pngs(dir.path());
    run_ok(&[
        "texture",
        "import",
        &s(&project),
        &s(&albedo_png),
        "--name",
        "rocktex",
        "--kind",
        "albedo",
    ]);
    run_ok(&[
        "texture",
        "import",
        &s(&project),
        &s(&rough_png),
        "--name",
        "roughtex",
        "--kind",
        "roughness",
    ]);

    let c = run_json(&[
        "albedo",
        "layer",
        "--in",
        &s(&project),
        "--name",
        "base",
        "--kind",
        "colour",
        "--color",
        "0.2,0.4,0.6",
        "--opacity",
        "0.8",
        "--blend",
        "overlay",
        "--mask",
        "noise",
        "--json",
    ]);
    assert_eq!(c["layer"]["kind"]["type"], "colour");
    assert!((c["layer"]["opacity"].as_f64().unwrap() - 0.8).abs() < 1e-6);
    assert_eq!(c["layer"]["blend"], "overlay");
    assert_eq!(c["layer"]["mask"]["type"], "mask");
    assert_eq!(c["replaced"], false);

    let sl = run_json(&[
        "albedo",
        "layer",
        "--in",
        &s(&project),
        "--name",
        "steep",
        "--kind",
        "slope",
        "--min-deg",
        "5",
        "--max-deg",
        "55",
        "--color",
        "1,0,0",
        "--splat-mask",
        "rock",
        "--json",
    ]);
    assert_eq!(sl["layer"]["kind"]["type"], "slope");
    assert_eq!(sl["layer"]["kind"]["min_deg"], 5.0);
    assert_eq!(sl["layer"]["mask"]["type"], "splat");
    assert_eq!(sl["layer"]["mask"]["material"], "rock");

    let hlayer = run_json(&[
        "albedo",
        "layer",
        "--in",
        &s(&project),
        "--name",
        "high",
        "--kind",
        "height",
        "--low",
        "0.2",
        "--high",
        "0.8",
        "--color",
        "0,1,0",
        "--disabled",
        "--json",
    ]);
    assert_eq!(hlayer["layer"]["kind"]["type"], "height");
    assert_eq!(hlayer["layer"]["enabled"], false);

    let n = run_json(&[
        "albedo",
        "layer",
        "--in",
        &s(&project),
        "--name",
        "mottle",
        "--kind",
        "noise",
        "--color-a",
        "0.1,0.1,0.1",
        "--color-b",
        "0.9,0.8,0.7",
        "--frequency",
        "3",
        "--octaves",
        "4",
        "--lacunarity",
        "2.1",
        "--gain",
        "0.45",
        "--seed",
        "9",
        "--json",
    ]);
    assert_eq!(n["layer"]["kind"]["type"], "noise");
    assert_eq!(n["layer"]["kind"]["frequency"], 3.0);
    assert_eq!(n["layer"]["kind"]["octaves"], 4);
    assert_eq!(n["layer"]["kind"]["seed"], 9);

    let sm = run_json(&[
        "albedo",
        "layer",
        "--in",
        &s(&project),
        "--name",
        "rockmask",
        "--kind",
        "splat-mask",
        "--material",
        "rock",
        "--color",
        "0.5,0.5,0.5",
        "--json",
    ]);
    assert_eq!(sm["layer"]["kind"]["type"], "splat_mask");
    assert_eq!(sm["layer"]["kind"]["material"], "rock");

    let tx = run_json(&[
        "albedo",
        "layer",
        "--in",
        &s(&project),
        "--name",
        "surface",
        "--kind",
        "texture",
        "--texture",
        "rocktex",
        "--tiling",
        "2",
        "--scale",
        "0.5",
        "--rotation",
        "30",
        "--planar",
        "--json",
    ]);
    assert_eq!(tx["layer"]["kind"]["type"], "texture");
    assert_eq!(tx["layer"]["kind"]["tiling"], 2.0);
    assert_eq!(tx["layer"]["kind"]["scale"], 0.5);
    assert_eq!(tx["layer"]["kind"]["rotation_deg"], 30.0);
    assert_eq!(tx["layer"]["kind"]["triplanar"], false);
    assert_eq!(tx["layers"].as_array().unwrap().len(), 6);
    assert_eq!(tx["project"], s(&project));

    let replaced = run_json(&[
        "albedo",
        "layer",
        "--in",
        &s(&project),
        "--name",
        "base",
        "--kind",
        "colour",
        "--color",
        "0.9,0.9,0.9",
        "--json",
    ]);
    assert_eq!(replaced["replaced"], true);
    assert_eq!(replaced["layers"].as_array().unwrap().len(), 6);

    let removed = run_json(&[
        "albedo",
        "layer",
        "--in",
        &s(&project),
        "--name",
        "high",
        "--remove",
        "--json",
    ]);
    assert_eq!(removed["removed"], "high");
    assert_eq!(removed["layers"].as_array().unwrap().len(), 5);

    let list = run_json(&["albedo", "list", "--in", &s(&project), "--json"]);
    assert_eq!(list["count"], 5);
    assert_eq!(list["layers"][0]["name"], "base");
    assert!((list["roughness"]["base"].as_f64().unwrap() - 0.55).abs() < 1e-6);
    assert_eq!(list["normal"]["strength"], 1.0);

    let bad_cases: Vec<(Vec<String>, &str)> = vec![
        (
            vec![
                "albedo".into(),
                "layer".into(),
                "--in".into(),
                s(&project),
                "--name".into(),
                "x".into(),
                "--kind".into(),
                "bump".into(),
            ],
            "unknown albedo layer kind",
        ),
        (
            vec![
                "albedo".into(),
                "layer".into(),
                "--in".into(),
                s(&project),
                "--name".into(),
                "x".into(),
                "--kind".into(),
                "colour".into(),
            ],
            "--color is required",
        ),
        (
            vec![
                "albedo".into(),
                "layer".into(),
                "--in".into(),
                s(&project),
                "--name".into(),
                "x".into(),
                "--kind".into(),
                "colour".into(),
                "--color".into(),
                "1,0,0".into(),
                "--mask".into(),
                "noise".into(),
                "--splat-mask".into(),
                "rock".into(),
            ],
            "not both",
        ),
        (
            vec![
                "albedo".into(),
                "layer".into(),
                "--in".into(),
                s(&project),
                "--name".into(),
                "x".into(),
                "--kind".into(),
                "colour".into(),
                "--color".into(),
                "1,0,0".into(),
                "--blend".into(),
                "divide".into(),
            ],
            "unknown blend mode",
        ),
        (
            vec![
                "albedo".into(),
                "layer".into(),
                "--in".into(),
                s(&project),
                "--name".into(),
                "x".into(),
                "--kind".into(),
                "splat-mask".into(),
                "--color".into(),
                "1,0,0".into(),
            ],
            "--material is required",
        ),
        (
            vec![
                "albedo".into(),
                "layer".into(),
                "--in".into(),
                s(&project),
                "--name".into(),
                "x".into(),
                "--kind".into(),
                "texture".into(),
                "--texture".into(),
                "roughtex".into(),
            ],
            "expected 'albedo'",
        ),
        (
            vec![
                "albedo".into(),
                "layer".into(),
                "--in".into(),
                s(&project),
                "--name".into(),
                "missing".into(),
                "--remove".into(),
            ],
            "does not exist",
        ),
        (
            vec![
                "albedo".into(),
                "layer".into(),
                "--in".into(),
                s(&project),
                "--name".into(),
                "x".into(),
                "--kind".into(),
                "colour".into(),
                "--color".into(),
                "1,0.5".into(),
            ],
            "needs three",
        ),
    ];
    for (args, needle) in bad_cases {
        let refs: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
        let out = run(&refs);
        assert!(!out.status.success(), "{args:?} should fail");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(needle), "{args:?}: {err}");
    }
}

#[test]
fn albedo_channels_clear_bake_and_export_options() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("bake.terrane");
    run_ok(&["gen", "--out", &s(&project), "--size", "32", "--seed", "5"]);
    let (albedo_png, rough_png, normal_png) = write_test_pngs(dir.path());
    run_ok(&[
        "texture",
        "import",
        &s(&project),
        &s(&albedo_png),
        "--name",
        "rock",
        "--kind",
        "albedo",
    ]);
    run_ok(&[
        "texture",
        "import",
        &s(&project),
        &s(&rough_png),
        "--name",
        "rough",
        "--kind",
        "roughness",
    ]);
    run_ok(&[
        "texture",
        "import",
        &s(&project),
        &s(&normal_png),
        "--name",
        "normal",
        "--kind",
        "normal",
    ]);
    run_ok(&[
        "albedo",
        "layer",
        "--in",
        &s(&project),
        "--name",
        "rock",
        "--kind",
        "texture",
        "--texture",
        "rock",
        "--json",
    ]);

    let r = run_json(&[
        "albedo",
        "roughness",
        "--in",
        &s(&project),
        "--base",
        "0.3",
        "--texture",
        "rough",
        "--strength",
        "0.7",
        "--json",
    ]);
    assert!((r["roughness"]["base"].as_f64().unwrap() - 0.3).abs() < 1e-6);
    assert!((r["roughness"]["strength"].as_f64().unwrap() - 0.7).abs() < 1e-6);
    assert_eq!(r["roughness"]["texture"]["texture"], "rough");

    let n = run_json(&[
        "albedo",
        "normal",
        "--in",
        &s(&project),
        "--texture",
        "normal",
        "--strength",
        "1.5",
        "--json",
    ]);
    assert_eq!(n["normal"]["strength"], 1.5);
    assert_eq!(n["normal"]["texture"]["texture"], "normal");

    let list = run_json(&["albedo", "list", "--in", &s(&project), "--json"]);
    assert!((list["roughness"]["base"].as_f64().unwrap() - 0.3).abs() < 1e-6);
    assert_eq!(list["normal"]["strength"], 1.5);

    let albedo_out = dir.path().join("bake.png");
    let rough_out = dir.path().join("bake-rough.png");
    let normal_out = dir.path().join("bake-normal.png");
    let baked = run_json(&[
        "bake",
        "--in",
        &s(&project),
        "--out",
        &s(&albedo_out),
        "--roughness",
        &s(&rough_out),
        "--normal",
        &s(&normal_out),
        "--json",
    ]);
    assert_eq!(baked["width"], 32);
    assert_eq!(baked["height"], 32);
    assert_eq!(baked["layers"], 1);
    assert_eq!(baked["albedo"], s(&albedo_out));
    assert_eq!(baked["roughness"], s(&rough_out));
    assert_eq!(baked["normal"], s(&normal_out));
    assert!(png_sig(&albedo_out));
    assert!(png_sig(&rough_out));
    assert!(png_sig(&normal_out));
    for path in [&albedo_out, &rough_out, &normal_out] {
        let reader = png::Decoder::new(std::io::Cursor::new(fs::read(path).unwrap()))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().width, 32);
        assert_eq!(reader.info().height, 32);
    }
    // Deterministic: a second bake writes identical bytes.
    let again = dir.path().join("bake2.png");
    run_ok(&["bake", "--in", &s(&project), "--out", &s(&again), "--json"]);
    assert_eq!(fs::read(&albedo_out).unwrap(), fs::read(&again).unwrap());
    // The texture layer gives the baked colour map content.
    let reader = png::Decoder::new(std::io::Cursor::new(fs::read(&albedo_out).unwrap()));
    let mut rdr = reader.read_info().unwrap();
    let mut buf = vec![0u8; rdr.output_buffer_size()];
    let info = rdr.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    assert!(buf[..info.buffer_size()]
        .chunks(3)
        .any(|p| p == [200, 120, 60]));

    // Existing export option: png8 --map albedo.
    let exported = dir.path().join("export-albedo.png");
    let ex = run_json(&[
        "export",
        "--in",
        &s(&project),
        "--out",
        &s(&exported),
        "--format",
        "png8",
        "--map",
        "albedo",
        "--json",
    ]);
    assert_eq!(ex["map"], "albedo");
    assert_eq!(fs::read(&exported).unwrap(), fs::read(&albedo_out).unwrap());

    // Existing maps command: explicit albedo plus default inclusion.
    let maps_dir = dir.path().join("maps");
    let maps = run_json(&[
        "maps",
        "--in",
        &s(&project),
        "--out-dir",
        &s(&maps_dir),
        "--maps",
        "albedo,colour",
        "--json",
    ]);
    assert_eq!(maps["files"].as_array().unwrap().len(), 2);
    assert!(maps_dir.join("albedo.png").exists());
    assert!(maps_dir.join("colour.png").exists());
    assert_eq!(
        fs::read(maps_dir.join("albedo.png")).unwrap(),
        fs::read(&albedo_out).unwrap()
    );
    let maps_default = dir.path().join("maps-default");
    let dm = run_json(&[
        "maps",
        "--in",
        &s(&project),
        "--out-dir",
        &s(&maps_default),
        "--json",
    ]);
    assert_eq!(dm["files"].as_array().unwrap().len(), 5);
    assert!(maps_default.join("albedo.png").exists());
    assert!(maps_default.join("normal.png").exists());

    // Info reports textures and albedo.
    let info = run_json(&["info", "--in", &s(&project), "--json"]);
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["textures"].as_array().unwrap().len(), 3);
    assert_eq!(info["albedo"]["layers"][0]["name"], "rock");
    assert_eq!(info["albedo"]["roughness"]["texture"]["texture"], "rough");
    assert_eq!(info["albedo"]["normal"]["strength"], 1.5);
    let text = run_ok(&["info", "--in", &s(&project)]);
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(text.contains(".terrane v7"));
    assert!(text.contains("Textures:"));
    assert!(text.contains("Albedo:"));

    // Channel errors.
    let both = run(&[
        "albedo",
        "roughness",
        "--in",
        &s(&project),
        "--texture",
        "rough",
        "--clear-texture",
    ]);
    assert!(!both.status.success());
    assert!(String::from_utf8_lossy(&both.stderr).contains("not both"));
    let wrong_kind = run(&[
        "albedo",
        "normal",
        "--in",
        &s(&project),
        "--texture",
        "rock",
    ]);
    assert!(!wrong_kind.status.success());
    assert!(String::from_utf8_lossy(&wrong_kind.stderr).contains("expected 'normal'"));
    let cleared_tex = run_json(&[
        "albedo",
        "roughness",
        "--in",
        &s(&project),
        "--clear-texture",
        "--json",
    ]);
    assert!(cleared_tex["roughness"]["texture"].is_null());

    // Clear layers, keeping channels; then clear --all resets channels.
    let cleared = run_json(&["albedo", "clear", "--in", &s(&project), "--json"]);
    assert_eq!(cleared["removed"], 1);
    assert_eq!(cleared["layers"], 0);
    let after = run_json(&["albedo", "list", "--in", &s(&project), "--json"]);
    assert!((after["roughness"]["base"].as_f64().unwrap() - 0.3).abs() < 1e-6);
    assert_eq!(after["normal"]["strength"], 1.5);
    let all = run_json(&["albedo", "clear", "--in", &s(&project), "--all", "--json"]);
    assert_eq!(all["channels_reset"], true);
    let after_all = run_json(&["albedo", "list", "--in", &s(&project), "--json"]);
    assert!((after_all["roughness"]["base"].as_f64().unwrap() - 0.55).abs() < 1e-6);
    assert!(after_all["normal"]["texture"].is_null());
}

#[test]
fn batch_runs_texture_albedo_and_bake_jobs() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("batch.terrane");
    let (albedo_png, rough_png, _) = write_test_pngs(dir.path());
    let bake_png = dir.path().join("batch-bake.png");
    let bake_n = dir.path().join("batch-bake-normal.png");
    let maps_dir = dir.path().join("maps");
    let plan = dir.path().join("plan.json");
    let plan_json = serde_json::json!({
        "jobs": [
            {"cmd": "gen", "out": s(&project), "size": 40, "seed": 6},
            {"cmd": "texture", "action": "import", "in": s(&project), "png": s(&albedo_png), "name": "rock", "kind": "albedo"},
            {"cmd": "texture", "action": "import", "in": s(&project), "png": s(&rough_png), "name": "rough", "kind": "roughness"},
            {"cmd": "albedo", "action": "layer", "in": s(&project), "name": "base", "kind": "colour", "color": "0.3,0.5,0.2"},
            {"cmd": "albedo", "action": "layer", "in": s(&project), "name": "surface", "kind": "texture", "texture": "rock"},
            {"cmd": "albedo", "action": "roughness", "in": s(&project), "base": 0.4, "texture": "rough", "strength": 0.6},
            {"cmd": "albedo", "action": "normal", "in": s(&project), "strength": 1.2},
            {"cmd": "albedo", "action": "list", "in": s(&project)},
            {"cmd": "bake", "in": s(&project), "out": s(&bake_png), "normal": s(&bake_n)},
            {"cmd": "maps", "in": s(&project), "out_dir": s(&maps_dir), "maps": "albedo"},
            {"cmd": "texture", "action": "list", "in": s(&project)},
            {"cmd": "albedo", "action": "clear", "in": s(&project)},
            {"cmd": "info", "in": s(&project)}
        ]
    });
    fs::write(&plan, serde_json::to_string(&plan_json).unwrap()).unwrap();
    let v = run_json(&["batch", "--file", &s(&plan), "--json"]);
    assert_eq!(v["count"], 13);
    assert_eq!(v["jobs"][1]["result"]["texture"]["name"], "rock");
    assert_eq!(v["jobs"][7]["result"]["count"], 2);
    assert_eq!(v["jobs"][8]["result"]["layers"], 2);
    assert_eq!(v["jobs"][10]["result"]["count"], 2);
    assert_eq!(v["jobs"][11]["result"]["removed"], 2);
    assert_eq!(v["jobs"][12]["result"]["format_version"], 7);
    assert!(png_sig(&bake_png));
    assert!(png_sig(&bake_n));
    assert!(maps_dir.join("albedo.png").exists());
    assert_eq!(
        fs::read(maps_dir.join("albedo.png")).unwrap(),
        fs::read(&bake_png).unwrap()
    );
}

#[test]
fn v3_project_opens_and_rewrites_as_v4_with_textures() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("old.terrane");
    run_ok(&["gen", "--out", &s(&project), "--size", "32", "--seed", "8"]);
    // The v4 file has no textures/albedo, so changing the version and CRC
    // yields a valid v3 file with the same payload.
    let orig = fs::read(&project).unwrap();
    let header_len = u32::from_le_bytes(orig[12..16].try_into().unwrap()) as usize;
    let mut header: Value = serde_json::from_slice(&orig[16..16 + header_len]).unwrap();
    header.as_object_mut().unwrap().remove("schema_version");
    let new_header = serde_json::to_vec(&header).unwrap();
    let payload_start = 16 + header_len;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&orig[..8]);
    bytes.extend_from_slice(&3u32.to_le_bytes());
    bytes.extend_from_slice(&(new_header.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&new_header);
    bytes.extend_from_slice(&orig[payload_start..orig.len() - 4]);
    let crc = crc32(&bytes);
    bytes.extend_from_slice(&crc.to_le_bytes());
    fs::write(&project, &bytes).unwrap();

    let before = run_json(&["info", "--in", &s(&project), "--json"]);
    assert_eq!(before["format_version"], 3);
    assert_eq!(before["textures"].as_array().unwrap().len(), 0);

    let (albedo_png, _, _) = write_test_pngs(dir.path());
    run_ok(&[
        "texture",
        "import",
        &s(&project),
        &s(&albedo_png),
        "--name",
        "rock",
        "--kind",
        "albedo",
    ]);
    run_ok(&[
        "albedo",
        "layer",
        "--in",
        &s(&project),
        "--name",
        "surface",
        "--kind",
        "texture",
        "--texture",
        "rock",
    ]);
    let after = run_json(&["info", "--in", &s(&project), "--json"]);
    assert_eq!(after["format_version"], 7);
    assert_eq!(after["textures"][0]["name"], "rock");
    assert_eq!(after["albedo"]["layers"][0]["name"], "surface");
    let baked = run_json(&[
        "bake",
        "--in",
        &s(&project),
        "--out",
        &s(&dir.path().join("v3-bake.png")),
        "--json",
    ]);
    assert_eq!(baked["layers"], 1);
}
#[test]
fn river_carve_list_replace_and_remove_with_mask() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("river.terrane");
    run_json(&["new", "--out", &s(&file), "--size", "64", "--json"]);

    let v = run_json(&[
        "river",
        "carve",
        "--in",
        &s(&file),
        "--name",
        "main",
        "--points",
        "0.05,0.5;0.95,0.5",
        "--width",
        "300",
        "--depth",
        "120",
        "--meander",
        "20",
        "--bank-falloff",
        "40",
        "--flow-detail",
        "0.6",
        "--mask",
        "river",
        "--json",
    ]);
    assert_eq!(v["command"], "river carve");
    assert_eq!(v["name"], "main");
    assert_eq!(v["mask"], "river");
    assert_eq!(v["rivers"], 1);
    assert_eq!(v["masks"], 1);
    assert_eq!(v["replaced"], false);
    assert!(v["carved_cells"].as_u64().unwrap() > 10);
    assert!(v["max_cut_m"].as_f64().unwrap() > 50.0);
    assert_eq!(v["report"]["name"], "main");
    assert!(v["report"]["mean_cut_m"].as_f64().unwrap() > 1.0);

    let info = run_json(&["info", "--in", &s(&file), "--json"]);
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["rivers"].as_array().unwrap().len(), 1);
    assert_eq!(info["rivers"][0]["name"], "main");
    assert_eq!(info["masks"].as_array().unwrap().len(), 1);
    assert!(info["min"].as_f64().unwrap() < 0.5);

    // A second river given as JSON points, without a mask.
    let v = run_json(&[
        "river",
        "carve",
        "--in",
        &s(&file),
        "--name",
        "trib",
        "--points",
        "[[0.5,0.1],[0.6,0.3],[0.5,0.9]]",
        "--width",
        "120",
        "--depth",
        "60",
        "--json",
    ]);
    assert_eq!(v["rivers"], 2);
    assert_eq!(v["masks"], 1);
    assert!(v["mask"].is_null());

    let list = run_json(&["river", "list", "--in", &s(&file), "--json"]);
    assert_eq!(list["count"], 2);
    assert_eq!(list["rivers"][0]["name"], "main");
    assert_eq!(list["rivers"][1]["name"], "trib");
    assert_eq!(list["rivers"][0]["points"], 2);

    // Same name replaces the stored spec.
    let v = run_json(&[
        "river",
        "carve",
        "--in",
        &s(&file),
        "--name",
        "main",
        "--points",
        "0.05,0.4;0.95,0.4",
        "--width",
        "260",
        "--depth",
        "100",
        "--json",
    ]);
    assert_eq!(v["rivers"], 2);
    assert_eq!(v["replaced"], true);

    let v = run_json(&[
        "river",
        "remove",
        "--in",
        &s(&file),
        "--name",
        "main",
        "--json",
    ]);
    assert_eq!(v["command"], "river remove");
    assert_eq!(v["rivers"], 1);
    let list = run_json(&["river", "list", "--in", &s(&file), "--json"]);
    assert_eq!(list["count"], 1);
    assert_eq!(list["rivers"][0]["name"], "trib");

    // Errors.
    let out = run(&["river", "remove", "--in", &s(&file), "--name", "missing"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not found"));
    let out = run(&[
        "river",
        "carve",
        "--in",
        &s(&file),
        "--name",
        "bad",
        "--points",
        "0.1,0.5;1.4,0.5",
        "--width",
        "100",
        "--depth",
        "20",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("outside"));
    let out = run(&[
        "river",
        "carve",
        "--in",
        &s(&file),
        "--name",
        "bad",
        "--points",
        "0.1,0.5",
        "--width",
        "100",
        "--depth",
        "20",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("at least 2"));
}

#[test]
fn road_carve_cut_fill_both_list_and_remove() {
    let dir = tempdir().unwrap();
    let seed = dir.path().join("hills.terrane");
    run_json(&[
        "gen",
        "--out",
        &s(&seed),
        "--generator",
        "fbm",
        "--size",
        "64",
        "--seed",
        "5",
        "--frequency",
        "2.0",
        "--json",
    ]);

    let both = dir.path().join("both.terrane");
    let v = run_json(&[
        "road",
        "carve",
        "--in",
        &s(&seed),
        "--out",
        &s(&both),
        "--name",
        "pass",
        "--points",
        "0.05,0.25;0.5,0.5;0.95,0.75",
        "--width",
        "150",
        "--shoulder",
        "20",
        "--mode",
        "both",
        "--max-cut-slope",
        "0.8",
        "--max-fill-slope",
        "0.8",
        "--crown",
        "0.1",
        "--smoothing",
        "30",
        "--mask",
        "road",
        "--json",
    ]);
    assert_eq!(v["command"], "road carve");
    assert_eq!(v["name"], "pass");
    assert_eq!(v["mode"], "both");
    assert_eq!(v["mask"], "road");
    assert_eq!(v["roads"], 1);
    assert_eq!(v["masks"], 1);
    assert!(v["changed_cells"].as_u64().unwrap() > 0);
    assert_eq!(
        v["cut_cells"].as_u64().unwrap() + v["fill_cells"].as_u64().unwrap(),
        v["changed_cells"].as_u64().unwrap()
    );

    let cut = dir.path().join("cut.terrane");
    let v = run_json(&[
        "road",
        "carve",
        "--in",
        &s(&seed),
        "--out",
        &s(&cut),
        "--name",
        "cut",
        "--points",
        "0.05,0.25;0.5,0.5;0.95,0.75",
        "--width",
        "150",
        "--mode",
        "cut",
        "--json",
    ]);
    assert!(v["cut_cells"].as_u64().unwrap() > 0);
    assert_eq!(v["fill_cells"], 0);
    assert!(v["report"]["max_cut_m"].as_f64().unwrap() > 0.0);

    let fill_seed = dir.path().join("flat.terrane");
    run_json(&["new", "--out", &s(&fill_seed), "--size", "48", "--json"]);
    let fill = dir.path().join("fill.terrane");
    let v = run_json(&[
        "road",
        "carve",
        "--in",
        &s(&fill_seed),
        "--out",
        &s(&fill),
        "--name",
        "causeway",
        "--points",
        "0.1,0.5;0.9,0.5",
        "--width",
        "120",
        "--mode",
        "fill",
        "--json",
    ]);
    assert!(v["fill_cells"].as_u64().unwrap() > 0);
    assert_eq!(v["cut_cells"], 0);
    assert!(v["report"]["max_fill_m"].as_f64().unwrap() > 0.0);

    let info = run_json(&["info", "--in", &s(&both), "--json"]);
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["roads"].as_array().unwrap().len(), 1);
    assert_eq!(info["roads"][0]["name"], "pass");
    assert_eq!(info["roads"][0]["mode"], "both");
    assert_eq!(info["masks"].as_array().unwrap().len(), 1);

    let list = run_json(&["road", "list", "--in", &s(&both), "--json"]);
    assert_eq!(list["count"], 1);
    assert_eq!(list["roads"][0]["shoulder"], 20.0);

    let v = run_json(&[
        "road",
        "remove",
        "--in",
        &s(&both),
        "--name",
        "pass",
        "--json",
    ]);
    assert_eq!(v["roads"], 0);
    let list = run_json(&["road", "list", "--in", &s(&both), "--json"]);
    assert_eq!(list["count"], 0);

    let out = run(&["road", "remove", "--in", &s(&both), "--name", "pass"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not found"));
    let out = run(&[
        "road",
        "carve",
        "--in",
        &s(&seed),
        "--name",
        "bad",
        "--points",
        "0.1,0.5;0.9,0.5",
        "--width",
        "100",
        "--mode",
        "sideways",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown road mode"));
}

#[test]
fn object_add_kinds_list_move_remove_and_errors() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("objects.terrane");
    run_json(&["new", "--out", &s(&file), "--size", "48", "--json"]);
    let obj_file = dir.path().join("tetra.obj");
    fs::write(
        &obj_file,
        "v 0 0 0\nv 8 0 0\nv 0 0 8\nv 0 8 0\nf 1 3 2\nf 1 2 4\nf 2 3 4\nf 3 1 4\n",
    )
    .unwrap();

    let box_v = run_json(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "crate",
        "--kind",
        "box",
        "--position",
        "0.25,0.3",
        "--width",
        "12",
        "--depth",
        "8",
        "--height",
        "6",
        "--rotation",
        "15",
        "--scale",
        "1.2",
        "--offset",
        "0.5",
        "--json",
    ]);
    assert_eq!(box_v["command"], "object add");
    assert_eq!(box_v["objects"], 1);
    assert_eq!(box_v["object"]["kind"]["type"], "box");
    assert_eq!(box_v["object"]["rotation_deg"], 15.0);
    assert!((box_v["object"]["scale"].as_f64().unwrap() - 1.2).abs() < 1e-6);
    assert_eq!(box_v["object"]["snap_to_terrain"], true);
    assert_eq!(box_v["object"]["offset_m"], 0.5);

    let cyl = run_json(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "tower",
        "--kind",
        "cylinder",
        "--position",
        "0.5,0.5",
        "--radius",
        "4",
        "--height",
        "20",
        "--segments",
        "12",
        "--json",
    ]);
    assert_eq!(cyl["objects"], 2);
    assert_eq!(cyl["object"]["kind"]["type"], "cylinder");
    assert_eq!(cyl["object"]["kind"]["segments"], 12);

    let cone = run_json(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "spire",
        "--kind",
        "cone",
        "--position",
        "0.7,0.6",
        "--radius",
        "6",
        "--height",
        "18",
        "--json",
    ]);
    assert_eq!(cone["objects"], 3);
    assert_eq!(cone["object"]["kind"]["type"], "cone");
    assert_eq!(cone["object"]["kind"]["segments"], 16);

    let imported = run_json(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "tetra",
        "--kind",
        "obj",
        "--position",
        "0.8,0.2",
        "--obj",
        &s(&obj_file),
        "--no-snap",
        "--json",
    ]);
    assert_eq!(imported["objects"], 4);
    assert_eq!(imported["object"]["kind"]["type"], "obj");
    assert_eq!(imported["object"]["kind"]["vertices"], 4);
    assert_eq!(imported["object"]["kind"]["triangles"], 4);
    assert_eq!(imported["object"]["snap_to_terrain"], false);

    let list = run_json(&["object", "list", "--in", &s(&file), "--json"]);
    assert_eq!(list["count"], 4);
    let names: Vec<&str> = list["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["crate", "tower", "spire", "tetra"]);

    let info = run_json(&["info", "--in", &s(&file), "--json"]);
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["objects"].as_array().unwrap().len(), 4);
    assert_eq!(info["objects"][3]["kind"]["triangles"], 4);

    let moved = run_json(&[
        "object",
        "move",
        "--in",
        &s(&file),
        "--name",
        "tower",
        "--position",
        "0.4,0.6",
        "--rotation",
        "45",
        "--offset",
        "2.5",
        "--no-snap",
        "--json",
    ]);
    assert_eq!(moved["command"], "object move");
    let pos = moved["object"]["position"].as_array().unwrap();
    assert!((pos[0].as_f64().unwrap() - 0.4).abs() < 1e-6);
    assert!((pos[1].as_f64().unwrap() - 0.6).abs() < 1e-6);
    assert_eq!(moved["object"]["rotation_deg"], 45.0);
    assert_eq!(moved["object"]["offset_m"], 2.5);
    assert_eq!(moved["object"]["snap_to_terrain"], false);
    assert_eq!(moved["object"]["scale"], 1.0);

    let moved = run_json(&[
        "object",
        "move",
        "--in",
        &s(&file),
        "--name",
        "tower",
        "--scale",
        "2",
        "--snap",
        "--json",
    ]);
    assert_eq!(moved["object"]["scale"], 2.0);
    assert_eq!(moved["object"]["snap_to_terrain"], true);
    let pos = moved["object"]["position"].as_array().unwrap();
    assert!((pos[0].as_f64().unwrap() - 0.4).abs() < 1e-6);
    assert!((pos[1].as_f64().unwrap() - 0.6).abs() < 1e-6);

    let removed = run_json(&[
        "object",
        "remove",
        "--in",
        &s(&file),
        "--name",
        "tetra",
        "--json",
    ]);
    assert_eq!(removed["objects"], 3);
    let list = run_json(&["object", "list", "--in", &s(&file), "--json"]);
    assert_eq!(list["count"], 3);

    // Errors: duplicate, missing fields, bad kind, bad position, unknown object.
    let out = run(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "tower",
        "--kind",
        "box",
        "--position",
        "0.5,0.5",
        "--width",
        "1",
        "--depth",
        "1",
        "--height",
        "1",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("already exists"));
    let out = run(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "half",
        "--kind",
        "box",
        "--position",
        "0.5,0.5",
        "--width",
        "1",
        "--height",
        "1",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--depth"));
    let out = run(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "blob",
        "--kind",
        "sphere",
        "--position",
        "0.5,0.5",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown object kind"));
    let out = run(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "far",
        "--kind",
        "cone",
        "--position",
        "1.2,0.5",
        "--radius",
        "1",
        "--height",
        "1",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("outside"));
    let out = run(&[
        "object",
        "move",
        "--in",
        &s(&file),
        "--name",
        "ghost",
        "--scale",
        "2",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not found"));
    let out = run(&["object", "remove", "--in", &s(&file), "--name", "ghost"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not found"));
}

#[test]
fn export_includes_objects_and_no_objects_flag_omits_them() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("export.terrane");
    run_json(&["new", "--out", &s(&file), "--size", "33", "--json"]);
    run_json(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "crate",
        "--kind",
        "box",
        "--position",
        "0.5,0.5",
        "--width",
        "20",
        "--depth",
        "20",
        "--height",
        "10",
        "--json",
    ]);

    let obj = dir.path().join("scene.obj");
    let v = run_json(&[
        "export",
        "--in",
        &s(&file),
        "--out",
        &s(&obj),
        "--format",
        "obj",
        "--stride",
        "2",
        "--json",
    ]);
    assert_eq!(v["objects"], 1);
    let text = fs::read_to_string(&obj).unwrap();
    assert!(text.contains("o terrain"));
    assert!(text.contains("o crate"));
    assert!(text.contains("# objects 12"));
    let faces_with = text.lines().filter(|l| l.starts_with("f ")).count();

    let plain = dir.path().join("plain.obj");
    let v = run_json(&[
        "export",
        "--in",
        &s(&file),
        "--out",
        &s(&plain),
        "--format",
        "obj",
        "--stride",
        "2",
        "--no-objects",
        "--json",
    ]);
    assert_eq!(v["objects"], 0);
    let plain_text = fs::read_to_string(&plain).unwrap();
    assert!(!plain_text.contains("o crate"));
    assert!(!plain_text.contains("# objects"));
    let faces_plain = plain_text.lines().filter(|l| l.starts_with("f ")).count();
    assert_eq!(faces_with, faces_plain + 12);

    let stl = dir.path().join("scene.stl");
    let v = run_json(&[
        "export",
        "--in",
        &s(&file),
        "--out",
        &s(&stl),
        "--format",
        "stl",
        "--stride",
        "2",
        "--json",
    ]);
    assert_eq!(v["objects"], 1);
    let with_len = fs::read(&stl).unwrap().len();
    let plain_stl = dir.path().join("plain.stl");
    run_json(&[
        "export",
        "--in",
        &s(&file),
        "--out",
        &s(&plain_stl),
        "--format",
        "stl",
        "--stride",
        "2",
        "--no-objects",
        "--json",
    ]);
    let plain_len = fs::read(&plain_stl).unwrap().len();
    assert_eq!(with_len, plain_len + 12 * 50);

    // A project without objects still reports zero and stays byte-stable.
    let empty = dir.path().join("empty.terrane");
    run_json(&["new", "--out", &s(&empty), "--size", "33", "--json"]);
    let empty_obj = dir.path().join("empty.obj");
    let v = run_json(&[
        "export",
        "--in",
        &s(&empty),
        "--out",
        &s(&empty_obj),
        "--format",
        "obj",
        "--stride",
        "2",
        "--json",
    ]);
    assert_eq!(v["objects"], 0);
}

#[test]
fn info_text_and_json_report_empty_v5_lists() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("empty.terrane");
    run_json(&["new", "--out", &s(&file), "--size", "32", "--json"]);
    let info = run_json(&["info", "--in", &s(&file), "--json"]);
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["rivers"].as_array().unwrap().len(), 0);
    assert_eq!(info["roads"].as_array().unwrap().len(), 0);
    assert_eq!(info["objects"].as_array().unwrap().len(), 0);
    let out = run_ok(&["info", "--in", &s(&file)]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Format:     .terrane v7"), "{text}");
    assert!(text.contains("Rivers:     none"), "{text}");
    assert!(text.contains("Roads:      none"), "{text}");
    assert!(text.contains("Objects:    none"), "{text}");
}

#[test]
fn batch_runs_river_road_and_object_jobs() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("batch-v5.terrane");
    let plan = dir.path().join("plan.json");
    let plan_json = serde_json::json!({
        "jobs": [
            {"cmd": "gen", "out": s(&project), "size": 48, "seed": 4},
            {"cmd": "river", "action": "carve", "in": s(&project), "name": "creek",
             "points": "0.1,0.3;0.5,0.5;0.9,0.7", "width": 160, "depth": 60, "mask": "creek_mask"},
            {"cmd": "road", "action": "carve", "in": s(&project), "name": "track",
             "points": "0.1,0.7;0.9,0.3", "width": 120, "mode": "fill"},
            {"cmd": "object", "action": "add", "in": s(&project), "name": "crate",
             "kind": "box", "position": "0.4,0.4", "width": 10, "depth": 8, "height": 6},
            {"cmd": "object", "action": "add", "in": s(&project), "name": "tower",
             "kind": "cylinder", "position": "0.6,0.5", "radius": 4, "height": 15},
            {"cmd": "object", "action": "move", "in": s(&project), "name": "crate",
             "position": "0.45,0.45", "rotation": 30},
            {"cmd": "info", "in": s(&project)}
        ]
    });
    fs::write(&plan, serde_json::to_string(&plan_json).unwrap()).unwrap();
    let v = run_json(&["batch", "--file", &s(&plan), "--json"]);
    assert_eq!(v["count"], 7);
    assert_eq!(v["jobs"][1]["result"]["command"], "river carve");
    assert_eq!(v["jobs"][2]["result"]["command"], "road carve");
    assert_eq!(v["jobs"][3]["result"]["command"], "object add");
    assert_eq!(v["jobs"][5]["result"]["command"], "object move");
    let info = &v["jobs"][6]["result"];
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["rivers"].as_array().unwrap().len(), 1);
    assert_eq!(info["roads"].as_array().unwrap().len(), 1);
    assert_eq!(info["objects"].as_array().unwrap().len(), 2);
    let pos = info["objects"][0]["position"].as_array().unwrap();
    assert!((pos[0].as_f64().unwrap() - 0.45).abs() < 1e-6);
    assert!((pos[1].as_f64().unwrap() - 0.45).abs() < 1e-6);
    let masks: Vec<&str> = info["masks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(masks, vec!["creek_mask"]);
}

fn read_http_request_test(stream: &mut std::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut header_end = None;
    let mut content_len = 0usize;
    loop {
        let n = stream.read(&mut tmp).unwrap();
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if header_end.is_none() {
            header_end = buf.windows(4).position(|w| w == b"\r\n\r\n");
            if let Some(i) = header_end {
                let headers = String::from_utf8_lossy(&buf[..i]).to_ascii_lowercase();
                for line in headers.lines() {
                    if let Some(v) = line.strip_prefix("content-length:") {
                        content_len = v.trim().parse().unwrap_or(0);
                    }
                }
            }
        }
        if let Some(i) = header_end {
            if buf.len() >= i + 4 + content_len {
                break;
            }
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

fn start_mock_openai(reply: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_http_request_test(&mut stream);
        let _ = tx.send(request);
        let content = serde_json::json!({
            "id": "mock",
            "object": "chat.completion",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": reply}}]
        })
        .to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            content.len(),
            content
        );
        stream.write_all(response.as_bytes()).unwrap();
    });
    (format!("http://127.0.0.1:{port}/v1/chat/completions"), rx)
}

#[test]
fn prompt_preview_offline_is_deterministic_and_writes_nothing() {
    let dir = tempdir().unwrap();
    let out = dir.path().join("should-not-exist.terrane");
    let args = [
        "prompt",
        "--text",
        "desert dunes",
        "--out",
        &s(&out),
        "--json",
    ];
    let a = run_json(&args);
    assert_eq!(a["applied"], false);
    assert_eq!(a["source"], "offline");
    assert!(a["model"].is_null());
    assert_eq!(a["preset"], "desert-dunes");
    let disclosure = a["disclosure"].as_str().unwrap();
    assert!(disclosure.contains("Offline keyword rules"), "{disclosure}");
    assert!(disclosure.contains("no network"), "{disclosure}");
    assert!(a["keywords"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k == "desert"));
    assert!(a["steps"].as_array().unwrap().len() >= 3);
    assert!(a["graph"]["nodes"].as_u64().unwrap() > 4);
    assert_eq!(a["prompt_plan"]["source"], "offline");
    assert!(!out.exists(), "preview must not write --out");
    let b = run_json(&args);
    assert_eq!(a, b, "preview JSON must be deterministic");

    let human = run_ok(&["prompt", "--text", "desert dunes"]);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.contains("Offline keyword rules"), "{text}");
    assert!(text.contains("Nothing was applied or written"), "{text}");
}

#[test]
fn prompt_apply_builds_valid_project_and_is_deterministic() {
    let dir = tempdir().unwrap();
    let f1 = dir.path().join("p1.terrane");
    let f2 = dir.path().join("p2.terrane");
    let p1 = s(&f1);
    let p2 = s(&f2);
    let base = [
        "prompt",
        "--text",
        "snowy mountain ridge with a river valley",
        "--seed",
        "7",
        "--size",
        "64",
        "--apply",
    ];
    let mut a1 = base.to_vec();
    a1.extend(["--out", &p1, "--json"]);
    let v1 = run_json(&a1);
    assert_eq!(v1["applied"], true);
    assert_eq!(v1["output"], s(&f1));
    assert_eq!(v1["width"], 64);
    assert_eq!(v1["height"], 64);
    assert_eq!(v1["source"], "offline");
    assert_eq!(v1["preset"], "mountain-river");
    assert_eq!(v1["plan"]["rivers"], 1);
    assert!(v1["plan"]["graph"]["nodes"].as_u64().unwrap() > 4);
    assert!(v1["elapsed_ms"].as_f64().unwrap() >= 0.0);
    let mut a2 = base.to_vec();
    a2.extend(["--out", &p2, "--json"]);
    let v2 = run_json(&a2);
    assert_eq!(v1["prompt_plan"], v2["prompt_plan"]);
    assert_eq!(fs::read(&f1).unwrap(), fs::read(&f2).unwrap());
    let p = terrane_core::format::load_project(&f1).unwrap();
    assert!(p.graph.is_some());
    assert_eq!(p.rivers.len(), 1);
    assert_eq!(p.roads.len(), 0);
    assert!(p.masks.iter().any(|m| m.name == "river"));
    let splat = p.splat.as_ref().unwrap();
    assert_eq!(splat.materials, vec!["grass", "rock", "snow"]);
    assert_eq!(p.albedo.layers.len(), 3);

    let info = run_json(&["info", "--in", &s(&f1), "--json"]);
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["rivers"].as_array().unwrap().len(), 1);
    assert_eq!(info["meta"]["seed"], 7);
}

#[test]
fn prompt_apply_without_out_fails_clearly() {
    let out = run(&["prompt", "--text", "desert dunes", "--apply"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("--out"), "{err}");
}

#[test]
fn prompt_model_path_uses_mock_local_server_and_discloses_it() {
    let reply = r#"{"preset":"mountain-river","seed":9,"rivers":[{"name":"river","points":[[0.1,0.2],[0.8,0.8]],"width":100,"depth":20}],"notes":"mock reply"}"#;
    let (endpoint, rx) = start_mock_openai(reply);
    let v = run_json(&[
        "prompt",
        "--text",
        "snowy mountain ridge with a river valley",
        "--model-endpoint",
        &endpoint,
        "--model",
        "mock-local",
        "--json",
    ]);
    let request = rx.recv().unwrap();
    assert!(request.starts_with("POST /v1/chat/completions HTTP/1.1"));
    assert!(!request.to_ascii_lowercase().contains("authorization:"));
    let body = request.split("\r\n\r\n").nth(1).unwrap();
    let sent: Value = serde_json::from_str(body).unwrap();
    assert_eq!(sent["model"], "mock-local");
    assert_eq!(
        sent["messages"][1]["content"],
        "snowy mountain ridge with a river valley"
    );

    assert_eq!(v["applied"], false);
    assert_eq!(v["source"], "model");
    assert_eq!(v["model"], "mock-local");
    assert_eq!(v["endpoint"], endpoint);
    let disclosure = v["disclosure"].as_str().unwrap();
    assert!(disclosure.contains("mock-local"), "{disclosure}");
    assert!(disclosure.contains(&endpoint), "{disclosure}");
    assert_eq!(v["preset"], "mountain-river");
    assert_eq!(v["seed"], 9);
    assert_eq!(v["rivers"], 1);
    assert!(v["steps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s.as_str().unwrap().contains("mock reply")));
}

#[test]
fn prompt_model_rejects_non_local_endpoints_fast() {
    let started = std::time::Instant::now();
    let out = run(&[
        "prompt",
        "--text",
        "desert dunes",
        "--model-endpoint",
        "http://192.0.2.1:8080/v1/chat/completions",
        "--json",
    ]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("not local"), "{err}");
    assert!(started.elapsed().as_secs() < 5);
}

#[test]
fn prompt_default_and_offline_flag_never_connect_to_a_configured_listener() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let endpoint = format!("http://127.0.0.1:{port}/v1/chat/completions");

    // Environment variables must not enable a model call.
    let out = terrane()
        .args(["prompt", "--text", "desert dunes", "--json"])
        .env("TERRANE_MODEL_ENDPOINT", &endpoint)
        .env("OPENAI_BASE_URL", &endpoint)
        .env("OPENAI_API_KEY", "must-not-be-used")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["source"], "offline");
    assert!(v["model"].is_null());

    // --offline skips a valid endpoint that was passed explicitly.
    let v = run_json(&[
        "prompt",
        "--text",
        "desert dunes",
        "--offline",
        "--model-endpoint",
        &endpoint,
        "--model",
        "mock",
        "--json",
    ]);
    assert_eq!(v["source"], "offline");
    assert!(v["model"].is_null());
    assert!(v["disclosure"]
        .as_str()
        .unwrap()
        .contains("Offline keyword rules"));

    std::thread::sleep(std::time::Duration::from_millis(80));
    match listener.accept() {
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
        other => panic!("unexpected network connection: {other:?}"),
    }
}

#[test]
fn batch_runs_prompt_preview_and_apply_jobs() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("prompt-batch.terrane");
    let plan = dir.path().join("plan.json");
    let plan_json = serde_json::json!({
        "jobs": [
            {"cmd": "prompt", "text": "desert dunes", "json": true},
            {"cmd": "prompt", "text": "rolling hills with a road over the pass", "size": 48,
             "seed": 3, "apply": true, "out": s(&project)},
            {"cmd": "info", "in": s(&project)}
        ]
    });
    fs::write(&plan, serde_json::to_string(&plan_json).unwrap()).unwrap();
    let v = run_json(&["batch", "--file", &s(&plan), "--json"]);
    assert_eq!(v["count"], 3);
    let preview = &v["jobs"][0]["result"];
    assert_eq!(preview["applied"], false);
    assert_eq!(preview["source"], "offline");
    assert_eq!(preview["preset"], "desert-dunes");
    let applied = &v["jobs"][1]["result"];
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["preset"], "rolling-road");
    assert_eq!(applied["output"], s(&project));
    let info = &v["jobs"][2]["result"];
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["roads"].as_array().unwrap().len(), 1);
    assert_eq!(info["meta"]["seed"], 3);
    assert!(project.exists());
}

#[test]
fn tile_build_split_combine_cli_roundtrip() {
    let dir = tempdir().unwrap();
    let tiles = dir.path().join("tiles");
    let v = run_json(&[
        "tile",
        "build",
        "--out-dir",
        &s(&tiles),
        "--cols",
        "2",
        "--rows",
        "2",
        "--tile-size",
        "32",
        "--generator",
        "fbm",
        "--seed",
        "5",
        "--frequency",
        "2.5",
        "--octaves",
        "5",
        "--ops",
        r#"[{"op":"curve","points":[[0,0],[0.5,0.6],[1,1]]},{"op":"levels","in_low":0.1,"in_high":0.9,"gamma":1.0,"out_low":0.0,"out_high":1.0}]"#,
        "--json",
    ]);
    assert_eq!(v["tile_count"], 4);
    assert_eq!(v["world_width"], 64);
    assert_eq!(v["world_height"], 64);
    assert_eq!(v["cols"], 2);
    assert_eq!(v["rows"], 2);
    assert_eq!(v["peak_tile_bytes"], 32 * 32 * 4);
    assert_eq!(v["format"], "terrane-tiles");
    assert!(tiles.join("tiles.json").exists());
    for row in 0..2 {
        for col in 0..2 {
            assert!(tiles.join(format!("tile_r{row}_c{col}.terrane")).exists());
        }
    }
    let combined = dir.path().join("combined.terrane");
    let cv = run_json(&[
        "tile",
        "combine",
        "--in-dir",
        &s(&tiles),
        "--out",
        &s(&combined),
        "--json",
    ]);
    assert_eq!(cv["tile_count"], 4);
    assert_eq!(cv["width"], 64);
    assert_eq!(cv["height"], 64);
    assert_eq!(cv["has_maps"], false);
    let info = run_json(&["info", "--in", &s(&combined), "--json"]);
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["width"], 64);
    assert_eq!(info["height"], 64);

    let split_dir = dir.path().join("split");
    let sv = run_json(&[
        "tile",
        "split",
        "--in",
        &s(&combined),
        "--out-dir",
        &s(&split_dir),
        "--cols",
        "4",
        "--rows",
        "2",
        "--prefix",
        "part",
        "--json",
    ]);
    assert_eq!(sv["tile_count"], 8);
    assert_eq!(sv["tile_width"], 16);
    assert_eq!(sv["tile_height"], 32);
    assert_eq!(sv["has_maps"], false);
    assert!(split_dir.join("part_r1_c3.terrane").exists());
    let rejoined = dir.path().join("rejoined.terrane");
    run_json(&[
        "tile",
        "combine",
        "--in-dir",
        &s(&split_dir),
        "--out",
        &s(&rejoined),
        "--json",
    ]);
    // Heights survive split and combine byte for byte.
    let raw_a = dir.path().join("a.raw32");
    let raw_b = dir.path().join("b.raw32");
    run_json(&[
        "export",
        "--in",
        &s(&combined),
        "--out",
        &s(&raw_a),
        "--format",
        "raw32",
        "--json",
    ]);
    run_json(&[
        "export",
        "--in",
        &s(&rejoined),
        "--out",
        &s(&raw_b),
        "--format",
        "raw32",
        "--json",
    ]);
    assert_eq!(fs::read(&raw_a).unwrap(), fs::read(&raw_b).unwrap());

    // Split of a project with erosion maps keeps the maps in the tiles.
    let eroded = dir.path().join("eroded.terrane");
    run_json(&[
        "gen",
        "--out",
        &s(&eroded),
        "--generator",
        "fbm",
        "--size",
        "64",
        "--seed",
        "2",
        "--json",
    ]);
    run_json(&[
        "erode",
        "--in",
        &s(&eroded),
        "--out",
        &s(&eroded),
        "--droplets",
        "200",
        "--max-steps",
        "32",
        "--json",
    ]);
    let map_dir = dir.path().join("map-tiles");
    let mv = run_json(&[
        "tile",
        "split",
        "--in",
        &s(&eroded),
        "--out-dir",
        &s(&map_dir),
        "--cols",
        "2",
        "--rows",
        "2",
        "--json",
    ]);
    assert_eq!(mv["has_maps"], true);
    assert_eq!(mv["tile_count"], 4);
    let joined_map = dir.path().join("joined-map.terrane");
    let jv = run_json(&[
        "tile",
        "combine",
        "--in-dir",
        &s(&map_dir),
        "--out",
        &s(&joined_map),
        "--json",
    ]);
    assert_eq!(jv["has_maps"], true);
    let minfo = run_json(&["info", "--in", &s(&joined_map), "--json"]);
    assert_eq!(minfo["maps"]["erosion"], true);
    assert_eq!(minfo["width"], 64);
}

#[test]
fn export_exr_tiff_geotiff_cli_formats() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    run_json(&[
        "gen",
        "--out",
        &s(&input),
        "--generator",
        "ridged",
        "--size",
        "32",
        "--seed",
        "4",
        "--world-size",
        "2000",
        "--height-scale",
        "600",
        "--json",
    ]);
    let cases = [
        ("exr16", "height.exr", "height", 1, "float16"),
        ("exr32", "height32.exr", "height", 1, "float32"),
        ("tiff16", "height16.tiff", "height", 1, "uint16"),
        ("tiff32", "height32.tiff", "height", 1, "float32"),
        ("geotiff16", "geo16.tiff", "height", 1, "uint16"),
        ("geotiff32", "geo32.tiff", "height", 1, "float32"),
    ];
    for (fmt, name, map, channels, sample) in cases {
        let out = dir.path().join(name);
        let mut args = vec![
            "export".to_string(),
            "--in".into(),
            s(&input),
            "--out".into(),
            s(&out),
            "--format".into(),
            fmt.into(),
            "--map".into(),
            map.into(),
            "--json".into(),
        ];
        if fmt.starts_with("geotiff") {
            args.extend([
                "--origin-x".into(),
                "500000".into(),
                "--origin-y".into(),
                "4200000".into(),
                "--pixel-size".into(),
                "10".into(),
            ]);
        }
        let argrefs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let v = run_json(&argrefs);
        assert_eq!(v["channels"], channels, "{fmt}");
        assert_eq!(v["sample"], sample, "{fmt}");
        let bytes = fs::read(&out).unwrap();
        assert!(bytes.len() > 100, "{fmt}");
        if fmt.starts_with("exr") {
            assert_eq!(&bytes[..4], &[0x76, 0x2f, 0x31, 0x01], "{fmt} magic");
        } else {
            assert_eq!(&bytes[..4], &[b'I', b'I', 42, 0], "{fmt} TIFF header");
        }
        if fmt.starts_with("geotiff") {
            assert_eq!(v["georeferenced"], true);
            assert_eq!(v["origin_x"], 500000.0);
            assert_eq!(v["origin_y"], 4200000.0);
            assert_eq!(v["pixel_size"], 10.0);
        } else {
            assert_eq!(v["georeferenced"], false);
        }
    }
    // Baked mask and splat layers become extra channels in EXR/TIFF/GeoTIFF.
    let with_layers = dir.path().join("layers.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&with_layers),
        "--generator",
        "fbm",
        "--size",
        "32",
        "--seed",
        "4",
    ]);
    run_ok(&[
        "mask",
        "paint",
        "--in",
        &s(&with_layers),
        "--name",
        "wet_zone",
        "--x",
        "0.5",
        "--y",
        "0.5",
        "--radius",
        "0.3",
        "--strength",
        "1",
        "--json",
    ]);
    run_ok(&[
        "splat",
        "assign",
        "--in",
        &s(&with_layers),
        "--material",
        "grass",
        "--mask",
        "wet_zone",
        "--json",
    ]);
    for (fmt, name, want_sample) in [
        ("exr16", "baked.exr", "float16"),
        ("exr32", "baked32.exr", "float32"),
        ("tiff16", "baked.tiff", "uint16"),
        ("tiff32", "baked32.tiff", "float32"),
        ("geotiff32", "baked-geo.tiff", "float32"),
    ] {
        let out = dir.path().join(name);
        let v = run_json(&[
            "export",
            "--in",
            &s(&with_layers),
            "--out",
            &s(&out),
            "--format",
            fmt,
            "--bake-layers",
            "--json",
        ]);
        assert_eq!(v["channels"], 3, "{fmt}");
        assert_eq!(v["sample"], want_sample, "{fmt}");
        assert_eq!(v["map"], "height", "{fmt}");
        let baked: Vec<&str> = v["baked_layers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap())
            .collect();
        assert_eq!(baked, vec!["mask:wet_zone", "splat:grass"], "{fmt}");
        assert_eq!(v["dropped_layers"].as_array().unwrap().len(), 0, "{fmt}");
        let bytes = fs::read(&out).unwrap();
        assert!(bytes.windows(13).any(|w| w == b"mask_wet_zone"), "{fmt}");
        assert!(bytes.windows(11).any(|w| w == b"splat_grass"), "{fmt}");
    }
    // Single-plane formats drop layers and report them instead of failing.
    for (fmt, name) in [("png16", "baked.png"), ("raw16", "baked.raw")] {
        let out = dir.path().join(name);
        let v = run_json(&[
            "export",
            "--in",
            &s(&with_layers),
            "--out",
            &s(&out),
            "--format",
            fmt,
            "--bake-layers",
            "--json",
        ]);
        let dropped: Vec<&str> = v["dropped_layers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap())
            .collect();
        assert_eq!(dropped, vec!["mask:wet_zone", "splat:grass"], "{fmt}");
        assert_eq!(v["baked_layers"].as_array().unwrap().len(), 0, "{fmt}");
        assert!(fs::read(&out).unwrap().len() > 100, "{fmt}");
    }
    // RGB colour map in EXR and float TIFF.
    let colour = run_json(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&dir.path().join("colour.exr")),
        "--format",
        "exr32",
        "--map",
        "colour",
        "--json",
    ]);
    assert_eq!(colour["channels"], 3);
    assert_eq!(colour["map"], "colour");
    let tiff_rgb = run_json(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&dir.path().join("colour.tif")),
        "--format",
        "tiff32",
        "--map",
        "colour",
        "--json",
    ]);
    assert_eq!(tiff_rgb["channels"], 3);
    // Derivative maps need erosion maps; 16-bit TIFF does not carry raw floats.
    let flow = dir.path().join("flow.exr");
    let out = run(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&flow),
        "--format",
        "exr32",
        "--map",
        "flow",
        "--json",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("hydraulic erosion"));
    let out = run(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&dir.path().join("flow16.tif")),
        "--format",
        "tiff16",
        "--map",
        "flow",
    ]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs tiff32"));
}

#[test]
fn tile_render_farm_cli_resumes_parallel_and_mosaics() {
    if !gpu_available() {
        eprintln!("skipping GPU test: no Vulkan adapter");
        return;
    }
    let dir = tempdir().unwrap();
    let tiles = dir.path().join("tiles");
    run_json(&[
        "tile",
        "build",
        "--out-dir",
        &s(&tiles),
        "--cols",
        "2",
        "--rows",
        "2",
        "--tile-size",
        "16",
        "--generator",
        "fbm",
        "--seed",
        "3",
        "--frequency",
        "2.0",
        "--octaves",
        "4",
        "--json",
    ]);
    let renders = dir.path().join("renders");
    let mosaic = dir.path().join("mosaic.png");
    let v = run_json(&[
        "tile",
        "render",
        "--in-dir",
        &s(&tiles),
        "--out-dir",
        &s(&renders),
        "--width",
        "64",
        "--height",
        "40",
        "--mode",
        "shaded",
        "--jobs",
        "1",
        "--mosaic",
        &s(&mosaic),
        "--json",
    ]);
    assert_eq!(v["rendered"], 4);
    assert_eq!(v["skipped"], 0);
    assert_eq!(v["failed"], 0);
    assert_eq!(v["tiles"].as_array().unwrap().len(), 4);
    assert_eq!(v["tiles"][0]["status"], "rendered");
    assert!(renders.join("render-manifest.json").exists());
    assert!(renders.join("tile_r1_c1.png").exists());
    let png = fs::read(&mosaic).unwrap();
    assert_eq!(&png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    // Mosaic is 2x2 tiles of 64x40 pixels = 128x80.
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
    assert_eq!((width, height), (128, 80));
    // Resume skips existing PNGs.
    let v2 = run_json(&[
        "tile",
        "render",
        "--in-dir",
        &s(&tiles),
        "--out-dir",
        &s(&renders),
        "--width",
        "64",
        "--height",
        "40",
        "--mode",
        "shaded",
        "--json",
    ]);
    assert_eq!(v2["rendered"], 0);
    assert_eq!(v2["skipped"], 4);
    assert_eq!(v2["failed"], 0);
    // Force re-render with two worker threads and a fresh mosaic.
    let mosaic2 = dir.path().join("mosaic2.png");
    let v3 = run_json(&[
        "tile",
        "render",
        "--in-dir",
        &s(&tiles),
        "--out-dir",
        &s(&renders),
        "--width",
        "64",
        "--height",
        "40",
        "--mode",
        "shaded",
        "--jobs",
        "2",
        "--force",
        "--mosaic",
        &s(&mosaic2),
        "--json",
    ]);
    assert_eq!(v3["rendered"], 4);
    assert_eq!(v3["skipped"], 0);
    assert_eq!(v3["failed"], 0);
    assert_eq!(v3["jobs"], 2);
    assert!(mosaic2.exists());
    assert!(!v3["adapter"].as_str().unwrap().is_empty());
}

fn repo_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn process_cli_runs_all_operators_deterministically() {
    let dir = tempdir().unwrap();
    let base = dir.path().join("base.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&base),
        "--generator",
        "fbm",
        "--size",
        "32",
        "--seed",
        "9",
    ]);
    for op in ["fluvial", "coastal", "wind", "glacial", "snow", "debris"] {
        let out = dir.path().join(format!("{op}.terrane"));
        let v = run_json(&[
            "process",
            op,
            "--in",
            &s(&base),
            "--out",
            &s(&out),
            "--iterations",
            "3",
            "--json",
        ]);
        assert_eq!(v["process"]["operator"], op, "{op}: {v}");
        assert!(out.exists());
        let info = run_json(&["info", "--in", &s(&out), "--json"]);
        assert_eq!(info["format_version"], 7);
        assert_eq!(info["maps"]["erosion"], true);
    }
    // Same seed and input give byte-identical output.
    let a = dir.path().join("f1.terrane");
    let b = dir.path().join("f2.terrane");
    run_ok(&[
        "process",
        "fluvial",
        "--in",
        &s(&base),
        "--out",
        &s(&a),
        "--iterations",
        "3",
        "--seed",
        "4",
    ]);
    run_ok(&[
        "process",
        "fluvial",
        "--in",
        &s(&base),
        "--out",
        &s(&b),
        "--iterations",
        "3",
        "--seed",
        "4",
    ]);
    assert_eq!(fs::read(&a).unwrap(), fs::read(&b).unwrap());
    // Invalid parameter is rejected.
    let bad = run(&[
        "process",
        "fluvial",
        "--in",
        &s(&base),
        "--out",
        &s(&dir.path().join("bad.terrane")),
        "--iterations",
        "0",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("invalid input"));
}

#[test]
fn plugin_cli_lists_validates_runs_and_rejects_hostile_modules() {
    let dir = tempdir().unwrap();
    let root = repo_root();
    let plugin_dir = root.join("examples/plugins");
    let plugin = plugin_dir.join("terrain_terrace.wasm");
    let list = run_json(&["plugin", "list", "--dir", &s(&plugin_dir), "--json"]);
    assert!(list["count"].as_u64().unwrap() >= 1);
    assert!(list["valid"].as_u64().unwrap() >= 1);
    assert!(list["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["name"] == "terrain_terrace" && p["valid"] == true));
    let info = run_json(&["plugin", "validate", &s(&plugin), "--json"]);
    assert_eq!(info["valid"], true);
    assert_eq!(info["abi_version"], 1);
    let base = dir.path().join("base.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&base),
        "--generator",
        "fbm",
        "--size",
        "32",
        "--seed",
        "2",
    ]);
    let out = dir.path().join("plugged.terrane");
    let v = run_json(&[
        "plugin",
        "run",
        "--plugin",
        &s(&plugin),
        "--in",
        &s(&base),
        "--out",
        &s(&out),
        "--strength",
        "0.5",
        "--frequency",
        "0.1",
        "--json",
    ]);
    assert_eq!(v["plugin"]["plugin"], "terrain_terrace");
    assert!(v["plugin"]["fuel_used"].as_u64().unwrap() > 0);
    let info = run_json(&["info", "--in", &s(&out), "--json"]);
    assert_eq!(info["format_version"], 7);
    // A module missing required exports is rejected.
    let missing = dir.path().join("missing.wat");
    fs::write(
        &missing,
        "(module (func (export \"terrane_abi_version\") (result i32) i32.const 1))",
    )
    .unwrap();
    let bad = run(&["plugin", "validate", &s(&missing), "--json"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("plugin rejected"));
    // An infinite loop traps on the fuel limit and leaves the output unwritten.
    let hostile = dir.path().join("hostile.wat");
    fs::write(&hostile, "(module (memory (export \"memory\") 1) (func (export \"terrane_abi_version\") (result i32) i32.const 1) (func (export \"terrane_apply\") (param i32 i32 i64 f32 f32 f32 f32) (result i32) (loop $l (br $l)) i32.const 0))").unwrap();
    let trapped = run(&[
        "plugin",
        "run",
        "--plugin",
        &s(&hostile),
        "--in",
        &s(&base),
        "--out",
        &s(&dir.path().join("hostile.terrane")),
        "--json",
    ]);
    assert!(!trapped.status.success());
    let err = String::from_utf8_lossy(&trapped.stderr);
    assert!(
        err.contains("plugin trapped") || err.contains("fuel"),
        "stderr: {err}"
    );
    assert!(!dir.path().join("hostile.terrane").exists());
}

#[test]
fn migrate_upgrades_v1_v5_fixtures_to_schema_v2_and_reports_schema() {
    let dir = tempdir().unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../terrane-core/tests/fixtures");
    for version in 1..=5u32 {
        let src = fixtures.join(format!("v{version}.terrane"));
        let copy = dir.path().join(format!("legacy-v{version}.terrane"));
        fs::copy(&src, &copy).unwrap();
        let before = run_json(&["info", "--in", &s(&copy), "--json"]);
        assert_eq!(before["format_version"], version);
        assert!(before["schema_version"].is_null(), "v{version}");
        let report = run_json(&["migrate", "--in", &s(&copy), "--json"]);
        assert_eq!(report["migration"]["from_version"], version);
        assert!(report["migration"]["from_schema"].is_null());
        assert_eq!(report["migration"]["to_version"], 7);
        assert_eq!(report["migration"]["to_schema"], 2);
        assert_eq!(report["migration"]["migrated"], true);
        assert_eq!(report["migration"]["preserved_extra_fields"], 0);
        let after = run_json(&["info", "--in", &s(&copy), "--json"]);
        assert_eq!(after["format_version"], 7);
        assert_eq!(after["schema_version"], 2);
        assert_eq!(after["width"], before["width"]);
        assert_eq!(after["height"], before["height"]);
        assert_eq!(after["meta"], before["meta"]);
        assert_eq!(after["masks"], before["masks"]);
        // A second migration is a no-op report; --out writes a separate file.
        let out = dir.path().join(format!("copy-v{version}.terrane"));
        let second = run_json(&["migrate", "--in", &s(&copy), "--out", &s(&out), "--json"]);
        assert_eq!(second["migration"]["migrated"], false);
        assert_eq!(second["migration"]["from_version"], 7);
        assert_eq!(second["migration"]["from_schema"], 2);
        assert_eq!(
            run_json(&["info", "--in", &s(&out), "--json"])["schema_version"],
            2
        );
    }
    // Plain text output for a migrated file states both versions.
    let text = run_ok(&["info", "--in", &s(&dir.path().join("legacy-v2.terrane"))]);
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(text.contains(".terrane v7 (project schema v2)"), "{text}");
    let migrated = run_ok(&[
        "migrate",
        "--in",
        &s(&dir.path().join("legacy-v2.terrane")),
        "--json",
    ]);
    assert!(String::from_utf8_lossy(&migrated.stdout).contains("preserved_extra_fields"));
}

fn cube_stl_bytes(size: f32) -> Vec<u8> {
    let v = [
        [0.0f32, 0.0, 0.0],
        [size, 0.0, 0.0],
        [size, size, 0.0],
        [0.0, size, 0.0],
        [0.0, 0.0, size],
        [size, 0.0, size],
        [size, size, size],
        [0.0, size, size],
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
    bytes[..12].copy_from_slice(b"terrane cube");
    bytes.extend_from_slice(&12u32.to_le_bytes());
    for t in tris {
        bytes.extend_from_slice(&[0u8; 12]);
        for idx in t {
            for c in v[idx] {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&[0u8; 2]);
    }
    bytes
}

#[test]
fn protect_mask_and_protected_erosion_on_road() {
    let dir = tempdir().unwrap();
    let base = dir.path().join("base.terrane");
    run_json(&[
        "gen",
        "--out",
        &s(&base),
        "--generator",
        "fbm",
        "--size",
        "64",
        "--seed",
        "7",
        "--frequency",
        "2.5",
        "--json",
    ]);
    // --protect without a stored river or road is a clear error.
    let missing = run(&[
        "erode",
        "--in",
        &s(&base),
        "--out",
        &s(&dir.path().join("nope.terrane")),
        "--droplets",
        "100",
        "--protect",
    ]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("river or road"));

    let carved = dir.path().join("carved.terrane");
    run_json(&[
        "road",
        "carve",
        "--in",
        &s(&base),
        "--out",
        &s(&carved),
        "--name",
        "trail",
        "--points",
        "0.1,0.5;0.5,0.5;0.9,0.5",
        "--width",
        "120",
        "--mode",
        "both",
        "--json",
    ]);
    let guarded = dir.path().join("guarded.terrane");
    let v = run_json(&[
        "mask",
        "generate",
        "--in",
        &s(&carved),
        "--out",
        &s(&guarded),
        "--name",
        "guard",
        "--kind",
        "protect",
        "--margin-m",
        "4",
        "--feather-m",
        "10",
        "--json",
    ]);
    assert_eq!(v["kind"], "protect");
    let project = terrane_core::format::load_project(&guarded).unwrap();
    let guard = project
        .masks
        .iter()
        .find(|m| m.name == "guard")
        .unwrap()
        .clone();
    assert_eq!(guard.data[32 * 64 + 32], 1.0);
    assert_eq!(guard.data[0], 0.0);
    let before = project.heightfield.data.clone();

    let eroded = dir.path().join("eroded.terrane");
    let v = run_json(&[
        "erode",
        "--in",
        &s(&guarded),
        "--out",
        &s(&eroded),
        "--droplets",
        "5000",
        "--max-steps",
        "30",
        "--brush-radius",
        "1.5",
        "--wave-size",
        "64",
        "--seed",
        "4",
        "--protect",
        "--protect-margin-m",
        "4",
        "--protect-feather-m",
        "10",
        "--json",
    ]);
    assert_eq!(v["protect"], true);
    let after = terrane_core::format::load_project(&eroded)
        .unwrap()
        .heightfield
        .data;
    let mut protected_changed = 0;
    let mut other_changed = 0;
    for (i, &g) in guard.data.iter().enumerate() {
        if g == 1.0 {
            if after[i] != before[i] {
                protected_changed += 1;
            }
        } else if after[i] != before[i] {
            other_changed += 1;
        }
    }
    assert_eq!(protected_changed, 0);
    assert!(other_changed > 0);

    let thermal = dir.path().join("thermal.terrane");
    let v = run_json(&[
        "thermal",
        "--in",
        &s(&guarded),
        "--out",
        &s(&thermal),
        "--iterations",
        "20",
        "--protect",
        "--json",
    ]);
    assert_eq!(v["protect"], true);
    let tdata = terrane_core::format::load_project(&thermal)
        .unwrap()
        .heightfield
        .data;
    for (i, &g) in guard.data.iter().enumerate() {
        if g == 1.0 {
            assert_eq!(tdata[i], before[i], "thermal moved protected cell {i}");
        }
    }

    let processed = dir.path().join("fluvial.terrane");
    let v = run_json(&[
        "process",
        "fluvial",
        "--in",
        &s(&guarded),
        "--out",
        &s(&processed),
        "--iterations",
        "3",
        "--protect",
        "--json",
    ]);
    assert_eq!(v["protect"], true);
    let pdata = terrane_core::format::load_project(&processed)
        .unwrap()
        .heightfield
        .data;
    let moved = guard
        .data
        .iter()
        .enumerate()
        .filter(|(i, &g)| g == 1.0 && pdata[*i] != before[*i])
        .count();
    assert_eq!(moved, 0, "process fluvial eroded protected cells");
}

#[test]
fn normal_map_generates_and_exports_with_strength() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    run_json(&[
        "gen",
        "--out",
        &s(&input),
        "--generator",
        "fbm",
        "--size",
        "48",
        "--seed",
        "3",
        "--json",
    ]);
    let maps_dir = dir.path().join("maps");
    let v = run_json(&[
        "maps",
        "--in",
        &s(&input),
        "--out-dir",
        &s(&maps_dir),
        "--maps",
        "normal",
        "--normal-strength",
        "2.0",
        "--json",
    ]);
    assert_eq!(v["files"].as_array().unwrap().len(), 1);
    assert_eq!(
        v["files"][0].as_str().unwrap(),
        s(&maps_dir.join("normal.png"))
    );
    let n_png = maps_dir.join("normal.png");
    let bytes = fs::read(&n_png).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let maps_default = dir.path().join("maps1");
    run_json(&[
        "maps",
        "--in",
        &s(&input),
        "--out-dir",
        &s(&maps_default),
        "--maps",
        "normal",
        "--json",
    ]);
    assert_ne!(bytes, fs::read(maps_default.join("normal.png")).unwrap());

    let exp = dir.path().join("n-export.png");
    let v = run_json(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&exp),
        "--format",
        "png8",
        "--map",
        "normal",
        "--normal-strength",
        "3.0",
        "--json",
    ]);
    assert_eq!(v["map"], "normal");
    let dec = png::Decoder::new(std::io::Cursor::new(fs::read(&exp).unwrap()));
    let reader = dec.read_info().unwrap();
    assert_eq!(reader.info().color_type, png::ColorType::Rgb);

    let exr = dir.path().join("n.exr");
    let v = run_json(&[
        "export",
        "--in",
        &s(&input),
        "--out",
        &s(&exr),
        "--format",
        "exr16",
        "--map",
        "normal",
        "--json",
    ]);
    assert_eq!(v["map"], "normal");
    assert_eq!(v["channels"], 3);

    let bad = run(&[
        "maps",
        "--in",
        &s(&input),
        "--out-dir",
        &s(&dir.path().join("bad")),
        "--maps",
        "normal",
        "--normal-strength",
        "99",
    ]);
    assert!(!bad.status.success());
    let err = String::from_utf8_lossy(&bad.stderr);
    assert!(
        err.contains("normal_strength") || err.contains("strength"),
        "{err}"
    );
}

#[test]
fn object_add_imports_binary_and_ascii_stl() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("scene.terrane");
    run_json(&["new", "--out", &s(&file), "--size", "48", "--json"]);
    let stl = dir.path().join("monument.stl");
    fs::write(&stl, cube_stl_bytes(4.0)).unwrap();
    let v = run_json(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "monument",
        "--kind",
        "stl",
        "--stl",
        &s(&stl),
        "--position",
        "0.5,0.5",
        "--json",
    ]);
    assert_eq!(v["object"]["kind"]["type"], "stl");
    assert_eq!(v["object"]["kind"]["vertices"], 8);
    assert_eq!(v["object"]["kind"]["triangles"], 12);
    assert_eq!(v["objects"], 1);

    let ascii = dir.path().join("tent.stl");
    fs::write(
        &ascii,
        "solid tent\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 4 0 0\nvertex 0 4 0\nendloop\nendfacet\nendsolid tent\n",
    )
    .unwrap();
    let v = run_json(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "tent",
        "--kind",
        "stl",
        "--position",
        "0.3,0.3",
        "--stl",
        &s(&ascii),
        "--json",
    ]);
    assert_eq!(v["object"]["kind"]["vertices"], 3);
    assert_eq!(v["object"]["kind"]["triangles"], 1);
    assert_eq!(v["objects"], 2);

    let info = run_json(&["info", "--in", &s(&file), "--json"]);
    assert_eq!(info["objects"].as_array().unwrap().len(), 2);
    assert_eq!(info["objects"][0]["kind"]["type"], "stl");

    let missing = run(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "broken",
        "--kind",
        "stl",
        "--position",
        "0.5,0.5",
    ]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("--stl"));
    let corrupt = dir.path().join("bad.stl");
    fs::write(&corrupt, b"solid x\nendsolid x\n").unwrap();
    let bad = run(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "broken",
        "--kind",
        "stl",
        "--position",
        "0.5,0.5",
        "--stl",
        &s(&corrupt),
    ]);
    assert!(!bad.status.success());
    let err = String::from_utf8_lossy(&bad.stderr).to_string();
    assert!(err.contains("no facets"), "{err}");
}

#[test]
fn object_duplicate_transform_flags_and_csg_mesh_and_terrain() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("csg.terrane");
    run_json(&["new", "--out", &s(&file), "--size", "48", "--json"]);

    let added = run_json(&[
        "object",
        "add",
        "--in",
        &s(&file),
        "--name",
        "keep",
        "--kind",
        "box",
        "--position",
        "0.45,0.5",
        "--width",
        "800",
        "--depth",
        "800",
        "--height",
        "500",
        "--no-snap",
        "--offset",
        "100",
        "--json",
    ]);
    assert_eq!(added["object"]["rotation_x_deg"], 0.0);
    assert_eq!(added["object"]["rotation_z_deg"], 0.0);
    assert_eq!(added["object"]["scale_x"], 1.0);
    assert_eq!(added["object"]["scale_y"], 1.0);
    assert_eq!(added["object"]["scale_z"], 1.0);

    let moved = run_json(&[
        "object",
        "move",
        "--in",
        &s(&file),
        "--name",
        "keep",
        "--rotation-x",
        "10",
        "--rotation-z",
        "5",
        "--scale-x",
        "1.2",
        "--scale-y",
        "1.1",
        "--scale-z",
        "0.9",
        "--json",
    ]);
    assert_eq!(moved["object"]["rotation_x_deg"], 10.0);
    assert_eq!(moved["object"]["rotation_z_deg"], 5.0);
    assert!((moved["object"]["scale_x"].as_f64().unwrap() - 1.2).abs() < 1e-5);
    assert!((moved["object"]["scale_y"].as_f64().unwrap() - 1.1).abs() < 1e-5);
    assert!((moved["object"]["scale_z"].as_f64().unwrap() - 0.9).abs() < 1e-5);

    let dup = run_json(&[
        "object",
        "duplicate",
        "--in",
        &s(&file),
        "--name",
        "keep",
        "--json",
    ]);
    assert_eq!(dup["command"], "object duplicate");
    assert_eq!(dup["source"], "keep");
    assert_eq!(dup["object"]["name"], "keep_copy");
    assert_eq!(dup["objects"], 2);
    assert_eq!(dup["object"]["rotation_x_deg"], 10.0);
    let dup2 = run_json(&[
        "object",
        "duplicate",
        "--in",
        &s(&file),
        "--name",
        "keep",
        "--json",
    ]);
    assert_eq!(dup2["object"]["name"], "keep_copy2");
    assert_eq!(dup2["objects"], 3);

    let moved_copy = run_json(&[
        "object",
        "move",
        "--in",
        &s(&file),
        "--name",
        "keep_copy",
        "--position",
        "0.6,0.5",
        "--rotation",
        "25",
        "--json",
    ]);
    assert_eq!(moved_copy["object"]["rotation_deg"], 25.0);

    let merged = run_json(&[
        "object",
        "csg",
        "--in",
        &s(&file),
        "--op",
        "union",
        "--a",
        "keep",
        "--b",
        "keep_copy",
        "--name",
        "merged",
        "--json",
    ]);
    assert_eq!(merged["command"], "object csg");
    assert_eq!(merged["op"], "union");
    assert_eq!(merged["target"], "object");
    assert_eq!(merged["result"]["name"], "merged");
    assert_eq!(merged["result"]["kind"]["type"], "obj");
    assert!(merged["result"]["kind"]["vertices"].as_u64().unwrap() > 8);
    assert!(merged["result"]["kind"]["triangles"].as_u64().unwrap() > 12);
    assert_eq!(merged["objects"], 4);

    let carved = run_json(&[
        "object",
        "csg",
        "--in",
        &s(&file),
        "--op",
        "subtract",
        "--a",
        "keep",
        "--b",
        "keep_copy",
        "--name",
        "carved",
        "--json",
    ]);
    assert_eq!(carved["op"], "subtract");
    assert_eq!(carved["objects"], 5);
    let listed = run_json(&["object", "list", "--in", &s(&file), "--json"]);
    let names: Vec<&str> = listed["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"merged") && names.contains(&"carved"));

    // Terrain CSG: subtract the tall keep box from the heightfield. The first
    // pass changes cells; a second identical pass is stable.
    let first = run_json(&[
        "object",
        "csg",
        "--in",
        &s(&file),
        "--op",
        "subtract",
        "--a",
        "keep",
        "--b",
        "terrain",
        "--json",
    ]);
    assert_eq!(first["target"], "terrain");
    assert_eq!(first["op"], "subtract");
    assert!(first["report"]["covered_cells"].as_u64().unwrap() > 0);
    assert!(first["report"]["changed_cells"].as_u64().unwrap() > 0);
    assert!(first["report"]["max_delta_m"].as_f64().unwrap() > 0.0);
    assert_eq!(first["objects"], 5);
    let second = run_json(&[
        "object",
        "csg",
        "--in",
        &s(&file),
        "--op",
        "subtract",
        "--a",
        "keep",
        "--b",
        "terrain",
        "--json",
    ]);
    assert!(second["report"]["covered_cells"].as_u64().unwrap() > 0);
    assert_eq!(second["report"]["changed_cells"], 0);

    // Errors: bad op, missing object, duplicate new name collision.
    let bad_op = run(&[
        "object",
        "csg",
        "--in",
        &s(&file),
        "--op",
        "explode",
        "--a",
        "keep",
        "--b",
        "terrain",
    ]);
    assert!(!bad_op.status.success());
    assert!(String::from_utf8_lossy(&bad_op.stderr).contains("unknown CSG op"));
    let missing = run(&[
        "object",
        "csg",
        "--in",
        &s(&file),
        "--op",
        "union",
        "--a",
        "keep",
        "--b",
        "nope",
    ]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("not found"));
    let taken = run(&[
        "object",
        "duplicate",
        "--in",
        &s(&file),
        "--name",
        "keep",
        "--new-name",
        "merged",
    ]);
    assert!(!taken.status.success());
    assert!(String::from_utf8_lossy(&taken.stderr).contains("already exists"));
}
#[test]
fn material_layers_lifecycle_auto_paint_texture_and_export() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("mats.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&project),
        "--generator",
        "fbm",
        "--size",
        "32",
        "--seed",
        "11",
    ]);
    for name in ["grass", "rock", "sand", "snow", "dirt"] {
        let v = run_json(&[
            "material",
            "add",
            "--in",
            &s(&project),
            "--name",
            name,
            "--json",
        ]);
        assert_eq!(v["command"], "material add");
    }
    let list = run_json(&["material", "list", "--in", &s(&project), "--json"]);
    assert_eq!(list["count"], 5);
    assert_eq!(list["layers"][0]["name"], "grass");
    assert_eq!(list["layers"][4]["name"], "dirt");
    assert_eq!(list["weights"].as_array().unwrap().len(), 5);

    let auto = run_json(&["material", "auto", "--in", &s(&project), "--json"]);
    assert_eq!(auto["materials"], 5);
    let means: Vec<f64> = auto["weights"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["mean"].as_f64().unwrap())
        .collect();
    assert!(means.iter().all(|m| *m >= 0.0));
    assert!(means.iter().sum::<f64>() > 0.99 && means.iter().sum::<f64>() < 5.01);
    assert!(auto["weights"][0]["mean"].as_f64().unwrap() > 0.0);

    let painted = run_json(&[
        "material",
        "paint",
        "--in",
        &s(&project),
        "--name",
        "dirt",
        "--x",
        "0.5",
        "--y",
        "0.5",
        "--radius",
        "0.3",
        "--strength",
        "1.0",
        "--json",
    ]);
    assert!(painted["paint"]["changed_cells"].as_u64().unwrap() > 0);

    let (albedo_png, rough_png, _) = write_test_pngs(dir.path());
    run_ok(&[
        "texture",
        "import",
        "--in",
        &s(&project),
        "--png",
        &s(&albedo_png),
        "--name",
        "rock-colour",
        "--kind",
        "albedo",
    ]);
    run_ok(&[
        "texture",
        "import",
        "--in",
        &s(&project),
        "--png",
        &s(&rough_png),
        "--name",
        "rock-rough",
        "--kind",
        "roughness",
    ]);
    let tex = run_json(&[
        "material",
        "texture",
        "--in",
        &s(&project),
        "--name",
        "rock",
        "--kind",
        "albedo",
        "--texture",
        "rock-colour",
        "--json",
    ]);
    assert_eq!(tex["layer"]["colour_texture"], "rock-colour");
    run_json(&[
        "material",
        "texture",
        "--in",
        &s(&project),
        "--name",
        "rock",
        "--kind",
        "roughness",
        "--texture",
        "rock-rough",
        "--json",
    ]);

    let muted = run_json(&[
        "material",
        "mute",
        "--in",
        &s(&project),
        "--name",
        "dirt",
        "--json",
    ]);
    assert_eq!(muted["muted"], true);
    let auto = run_json(&["material", "auto", "--in", &s(&project), "--json"]);
    assert_eq!(auto["weights"][4]["mean"].as_f64().unwrap(), 0.0);
    run_json(&[
        "material",
        "mute",
        "--in",
        &s(&project),
        "--name",
        "dirt",
        "--unmute",
        "--json",
    ]);
    let moved = run_json(&[
        "material",
        "move",
        "--in",
        &s(&project),
        "--name",
        "dirt",
        "--to",
        "1",
        "--json",
    ]);
    assert_eq!(moved["to"], 1);
    assert_eq!(moved["layers"][1]["name"], "dirt");
    let up = run_json(&[
        "material",
        "move",
        "--in",
        &s(&project),
        "--name",
        "dirt",
        "--up",
        "--json",
    ]);
    assert_eq!(up["to"], 0);
    let down = run_json(&[
        "material",
        "move",
        "--in",
        &s(&project),
        "--name",
        "dirt",
        "--down",
        "--json",
    ]);
    assert_eq!(down["to"], 1);

    let out_dir = dir.path().join("mat-export");
    let exported = run_json(&[
        "material",
        "export",
        "--in",
        &s(&project),
        "--out-dir",
        &s(&out_dir),
        "--prefix",
        "mat",
        "--json",
    ]);
    // 5 weight maps + preview + 2 packed RGBA maps + albedo + roughness + normal.
    assert_eq!(exported["files"].as_array().unwrap().len(), 11);
    assert_eq!(exported["packed"].as_array().unwrap().len(), 2);
    for name in [
        "mat-grass.png",
        "mat-rock.png",
        "mat-sand.png",
        "mat-snow.png",
        "mat-dirt.png",
        "mat-preview.png",
        "mat-packed-0.png",
        "mat-packed-1.png",
        "mat-albedo.png",
        "mat-roughness.png",
        "mat-normal.png",
    ] {
        let p = out_dir.join(name);
        assert!(png_sig(&p), "missing or bad PNG {}", p.display());
    }
    let packed = fs::read(out_dir.join("mat-packed-0.png")).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(packed));
    let reader = dec.read_info().unwrap();
    assert_eq!(reader.info().color_type, png::ColorType::Rgba);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);
    let albedo = fs::read(out_dir.join("mat-albedo.png")).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(albedo));
    let reader = dec.read_info().unwrap();
    assert_eq!(reader.info().color_type, png::ColorType::Rgb);
    let normal = fs::read(out_dir.join("mat-normal.png")).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(normal));
    let reader = dec.read_info().unwrap();
    assert_eq!(reader.info().color_type, png::ColorType::Rgb);

    let removed = run_json(&[
        "material",
        "remove",
        "--in",
        &s(&project),
        "--name",
        "sand",
        "--json",
    ]);
    assert_eq!(removed["materials"], 4);
    let info = run_json(&["info", "--in", &s(&project), "--json"]);
    assert_eq!(info["materials"]["count"], 4);
    assert_eq!(info["splat"]["materials"].as_array().unwrap().len(), 4);

    let bad = run(&["material", "remove", "--in", &s(&project), "--name", "nope"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("does not exist"));
}

#[test]
fn pad_flatten_list_remove_and_protection_from_carving() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("pads.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&project),
        "--generator",
        "fbm",
        "--size",
        "32",
        "--seed",
        "4",
    ]);
    let added = run_json(&[
        "pad",
        "add",
        "--in",
        &s(&project),
        "--name",
        "yard",
        "--x",
        "0.5",
        "--y",
        "0.5",
        "--radius-m",
        "420",
        "--falloff-m",
        "60",
        "--height-m",
        "10",
        "--json",
    ]);
    assert_eq!(added["name"], "yard");
    assert_eq!(added["pads"], 1);
    assert!(added["changed_cells"].as_u64().unwrap() > 0);
    let list = run_json(&["pad", "list", "--in", &s(&project), "--json"]);
    assert_eq!(list["count"], 1);
    assert_eq!(list["pads"][0]["height_m"], 10.0);
    let info = run_json(&["info", "--in", &s(&project), "--json"]);
    assert_eq!(info["pads"][0]["name"], "yard");

    let loaded = terrane_core::format::load_project(&project).unwrap();
    let w = loaded.heightfield.width;
    let center_h = loaded.heightfield.height_m(16, 16);
    assert!((center_h - 10.0).abs() < 1.0, "centre height {center_h}");

    let protected_project = dir.path().join("protected.terrane");
    fs::copy(&project, &protected_project).unwrap();
    run_json(&[
        "river",
        "carve",
        "--in",
        &s(&protected_project),
        "--name",
        "cut",
        "--points",
        "0.1,0.5;0.9,0.5",
        "--width",
        "400",
        "--depth",
        "3000",
        "--bank-falloff",
        "20",
        "--json",
    ]);
    let after_protected = terrane_core::format::load_project(&protected_project).unwrap();
    let protected_center = after_protected.heightfield.height_m(16, 16);
    assert!(
        (protected_center - 10.0).abs() < 1.0,
        "protected centre changed to {protected_center}"
    );

    let unprotected_project = dir.path().join("unprotected.terrane");
    fs::copy(&project, &unprotected_project).unwrap();
    let raw = run_json(&[
        "river",
        "carve",
        "--in",
        &s(&unprotected_project),
        "--name",
        "cut",
        "--points",
        "0.1,0.5;0.9,0.5",
        "--width",
        "400",
        "--depth",
        "3000",
        "--bank-falloff",
        "20",
        "--no-protect",
        "--json",
    ]);
    assert_eq!(raw["protect"], false);
    let after_raw = terrane_core::format::load_project(&unprotected_project).unwrap();
    let raw_center = after_raw.heightfield.height_m(16, 16);
    assert!(
        raw_center < 9.0,
        "unprotected centre should be cut, is {raw_center}"
    );

    let eroded_project = dir.path().join("protected-eroded.terrane");
    let eroded = run_json(&[
        "erode",
        "--in",
        &s(&protected_project),
        "--out",
        &s(&eroded_project),
        "--protect",
        "--droplets",
        "2000",
        "--json",
    ]);
    assert_eq!(eroded["protect"], true);
    let after_erode = terrane_core::format::load_project(&eroded_project).unwrap();
    assert!((after_erode.heightfield.height_m(16, 16) - protected_center).abs() < 0.01);

    let painted_project = dir.path().join("painted.terrane");
    fs::copy(&protected_project, &painted_project).unwrap();
    run_ok(&[
        "mask",
        "paint",
        "--in",
        &s(&painted_project),
        "--name",
        "protect",
        "--x",
        "0.5",
        "--y",
        "0.25",
        "--radius",
        "0.25",
        "--strength",
        "1.0",
    ]);
    let before = terrane_core::format::load_project(&painted_project).unwrap();
    let cell = 8 * w + 16;
    let h_before = before.heightfield.data[cell];
    run_json(&[
        "river",
        "carve",
        "--in",
        &s(&painted_project),
        "--name",
        "vertical",
        "--points",
        "0.5,0.05;0.5,0.45",
        "--width",
        "160",
        "--depth",
        "35",
        "--bank-falloff",
        "20",
        "--json",
    ]);
    let after = terrane_core::format::load_project(&painted_project).unwrap();
    assert!((after.heightfield.data[cell] - h_before).abs() < 1e-4);

    let removed = run_json(&[
        "pad",
        "remove",
        "--in",
        &s(&project),
        "--name",
        "yard",
        "--json",
    ]);
    assert_eq!(removed["pads"], 0);
    let after_remove = terrane_core::format::load_project(&project).unwrap();
    assert_eq!(after_remove.pads.len(), 0);
    assert!((after_remove.heightfield.height_m(16, 16) - 10.0).abs() < 2.0);
}

#[test]
fn river_path_file_profiles_and_validation() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("river.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&project),
        "--generator",
        "fbm",
        "--size",
        "32",
        "--seed",
        "8",
    ]);
    let csv = dir.path().join("path.csv");
    fs::write(&csv, "# x,y\n0.1,0.2\n0.4,0.45\n0.8,0.8\n").unwrap();
    let carved = run_json(&[
        "river",
        "carve",
        "--in",
        &s(&project),
        "--name",
        "imported",
        "--path-file",
        &s(&csv),
        "--width",
        "100",
        "--depth",
        "25",
        "--width-profile",
        "60,100,140",
        "--depth-profile",
        "10,25,40",
        "--json",
    ]);
    assert!(carved["carved_cells"].as_u64().unwrap() > 0);
    assert_eq!(carved["width_profile"], 3);
    assert_eq!(carved["depth_profile"], 3);
    let list = run_json(&["river", "list", "--in", &s(&project), "--json"]);
    assert_eq!(
        list["rivers"][0]["width_profile"],
        serde_json::json!([60.0, 100.0, 140.0])
    );
    assert_eq!(
        list["rivers"][0]["depth_profile"],
        serde_json::json!([10.0, 25.0, 40.0])
    );

    let geojson = dir.path().join("path.geojson");
    fs::write(
        &geojson,
        r#"{"type":"Feature","geometry":{"type":"LineString","coordinates":[[0.2,0.2],[0.6,0.7]]}}"#,
    )
    .unwrap();
    let v = run_json(&[
        "river",
        "carve",
        "--in",
        &s(&project),
        "--name",
        "geo",
        "--path-file",
        &s(&geojson),
        "--width",
        "70",
        "--depth",
        "15",
        "--json",
    ]);
    assert!(v["carved_cells"].as_u64().unwrap() > 0);

    let bad = run(&[
        "river",
        "carve",
        "--in",
        &s(&project),
        "--name",
        "bad",
        "--path-file",
        &s(&csv),
        "--width",
        "100",
        "--depth",
        "25",
        "--width-profile",
        "60,100",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("width_profile"));
    let both = run(&[
        "river",
        "carve",
        "--in",
        &s(&project),
        "--name",
        "both",
        "--points",
        "0.1,0.1;0.9,0.9",
        "--path-file",
        &s(&csv),
        "--width",
        "100",
        "--depth",
        "25",
    ]);
    assert!(!both.status.success());
}

#[test]
fn png16_flow_and_sediment_maps_and_maps_format_flag() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("hydro.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&project),
        "--generator",
        "fbm",
        "--size",
        "32",
        "--seed",
        "5",
    ]);
    let eroded_project = dir.path().join("hydro-eroded.terrane");
    run_ok(&[
        "erode",
        "--in",
        &s(&project),
        "--out",
        &s(&eroded_project),
        "--droplets",
        "3000",
    ]);
    let project = eroded_project;
    let info = run_json(&["info", "--in", &s(&project), "--json"]);
    assert_eq!(info["maps"]["sediment"], true);
    assert_eq!(info["maps"]["flow"], true);

    for map in ["flow", "sediment"] {
        let out = dir.path().join(format!("{map}-16.png"));
        let v = run_json(&[
            "export",
            "--in",
            &s(&project),
            "--out",
            &s(&out),
            "--format",
            "png16",
            "--map",
            map,
            "--json",
        ]);
        assert_eq!(v["map"], map);
        let bytes = fs::read(&out).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let dec = png::Decoder::new(std::io::Cursor::new(bytes));
        let reader = dec.read_info().unwrap();
        assert_eq!(reader.info().color_type, png::ColorType::Grayscale);
        assert_eq!(reader.info().bit_depth, png::BitDepth::Sixteen);
    }
    let out8 = dir.path().join("sediment.png");
    run_json(&[
        "export",
        "--in",
        &s(&project),
        "--out",
        &s(&out8),
        "--format",
        "png8",
        "--map",
        "sediment",
        "--grey",
        "--json",
    ]);
    let bytes = fs::read(&out8).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(bytes));
    let reader = dec.read_info().unwrap();
    assert_eq!(reader.info().color_type, png::ColorType::Grayscale);
    assert_eq!(reader.info().bit_depth, png::BitDepth::Eight);

    let maps_dir = dir.path().join("maps16");
    let v = run_json(&[
        "maps",
        "--in",
        &s(&project),
        "--out-dir",
        &s(&maps_dir),
        "--maps",
        "flow,sediment",
        "--format",
        "png16",
        "--json",
    ]);
    assert_eq!(v["files"].as_array().unwrap().len(), 2);
    for name in ["flow.png", "sediment.png"] {
        let bytes = fs::read(maps_dir.join(name)).unwrap();
        let dec = png::Decoder::new(std::io::Cursor::new(bytes));
        let reader = dec.read_info().unwrap();
        assert_eq!(reader.info().bit_depth, png::BitDepth::Sixteen, "{name}");
    }
    let bad = run(&[
        "export",
        "--in",
        &s(&project),
        "--out",
        &s(&dir.path().join("bad.png")),
        "--format",
        "png16",
        "--map",
        "colour",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("16-bit"));
}

#[test]
fn gltf_and_glb_scene_export_and_object_import() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("scene.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&project),
        "--generator",
        "fbm",
        "--size",
        "32",
        "--seed",
        "6",
    ]);
    for name in ["grass", "rock", "sand", "snow"] {
        run_json(&[
            "material",
            "add",
            "--in",
            &s(&project),
            "--name",
            name,
            "--json",
        ]);
    }
    run_json(&["material", "auto", "--in", &s(&project), "--json"]);
    run_json(&[
        "object",
        "add",
        "--in",
        &s(&project),
        "--name",
        "box1",
        "--kind",
        "box",
        "--position",
        "0.5,0.5",
        "--width",
        "10",
        "--depth",
        "10",
        "--height",
        "8",
        "--json",
    ]);
    let glb = dir.path().join("scene.glb");
    let v = run_json(&[
        "export",
        "--in",
        &s(&project),
        "--out",
        &s(&glb),
        "--format",
        "glb",
        "--stride",
        "4",
        "--json",
    ]);
    assert_eq!(v["format"], "glb");
    assert_eq!(v["scene"]["format"], "glb");
    assert_eq!(v["scene"]["objects"], 1);
    assert_eq!(v["scene"]["splat_layers"], 4);
    assert_eq!(v["scene"]["images"], 3 + 4 + 1);
    assert!(v["scene"]["terrain_vertices"].as_u64().unwrap() > 0);
    let bytes = fs::read(&glb).unwrap();
    assert_eq!(&bytes[..4], b"glTF");
    assert_eq!(bytes.len() as u64, v["bytes"].as_u64().unwrap());

    let gltf = dir.path().join("scene.gltf");
    let v2 = run_json(&[
        "export",
        "--in",
        &s(&project),
        "--out",
        &s(&gltf),
        "--format",
        "gltf",
        "--stride",
        "4",
        "--json",
    ]);
    assert_eq!(v2["scene"]["format"], "gltf");
    let json: Value = serde_json::from_slice(&fs::read(&gltf).unwrap()).unwrap();
    assert_eq!(json["asset"]["version"], "2.0");
    let images = json["images"].as_array().unwrap();
    assert!(images.iter().any(|i| i["name"] == "terrain-albedo"));
    assert!(images.iter().any(|i| i["name"] == "terrain-normal"));
    assert!(images.iter().any(|i| i["name"] == "splat-grass"));
    assert!(images.iter().any(|i| i["name"]
        .as_str()
        .unwrap_or("")
        .starts_with("splat-packed-")));
    let mats = json["materials"].as_array().unwrap();
    assert_eq!(mats[0]["name"], "terrain");
    assert!(mats[0]["pbrMetallicRoughness"]["baseColorTexture"]["index"].is_u64());
    assert!(mats[0]["normalTexture"]["index"].is_u64());
    assert_eq!(json["meshes"].as_array().unwrap().len(), 2);
    assert_eq!(json["nodes"].as_array().unwrap().len(), 2);
    assert!(json["buffers"][0]["uri"]
        .as_str()
        .unwrap()
        .starts_with("data:application/octet-stream;base64,"));

    let import_gltf = dir.path().join("box-only.gltf");
    let import_glb = dir.path().join("box-only.glb");
    let mut one = json.clone();
    let box_mesh = json["meshes"][1].clone();
    one["meshes"] = serde_json::json!([box_mesh]);
    one["nodes"] = serde_json::json!([{"name": "box1", "mesh": 0}]);
    one["scenes"][0]["nodes"] = serde_json::json!([0]);
    let one_text = serde_json::to_string(&one).unwrap();
    fs::write(&import_gltf, &one_text).unwrap();
    let imported = run_json(&[
        "object",
        "add",
        "--in",
        &s(&project),
        "--name",
        "imported-gltf",
        "--kind",
        "gltf",
        "--gltf",
        &s(&import_gltf),
        "--position",
        "0.3,0.3",
        "--json",
    ]);
    assert_eq!(imported["object"]["kind"]["type"], "gltf");
    assert_eq!(imported["object"]["kind"]["triangles"], 12);
    assert_eq!(imported["object"]["kind"]["vertices"], 24);

    let mut minimal = one.clone();
    let bin_uri = minimal["buffers"][0]["uri"].as_str().unwrap().to_string();
    let b64 = bin_uri.split(',').nth(1).unwrap();
    let mut bin = Vec::new();
    let table: Vec<u8> =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".to_vec();
    let mut acc = 0u32;
    let mut bits = 0u32;
    for c in b64.bytes() {
        if c == b'=' {
            break;
        }
        let v = table.iter().position(|&t| t == c).unwrap() as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bin.push(((acc >> bits) & 0xff) as u8);
        }
    }
    minimal["buffers"][0].as_object_mut().unwrap().remove("uri");
    minimal["buffers"][0]["byteLength"] = serde_json::json!(bin.len());
    let mut jb = serde_json::to_vec(&minimal).unwrap();
    while jb.len() % 4 != 0 {
        jb.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + jb.len() + 8 + bin.len();
    let mut glb_bytes = Vec::new();
    glb_bytes.extend_from_slice(b"glTF");
    glb_bytes.extend_from_slice(&2u32.to_le_bytes());
    glb_bytes.extend_from_slice(&(total as u32).to_le_bytes());
    glb_bytes.extend_from_slice(&(jb.len() as u32).to_le_bytes());
    glb_bytes.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
    glb_bytes.extend_from_slice(&jb);
    glb_bytes.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb_bytes.extend_from_slice(&0x004E4942u32.to_le_bytes());
    glb_bytes.extend_from_slice(&bin);
    fs::write(&import_glb, &glb_bytes).unwrap();
    let imported_glb = run_json(&[
        "object",
        "add",
        "--in",
        &s(&project),
        "--name",
        "imported-glb",
        "--kind",
        "glb",
        "--gltf",
        &s(&import_glb),
        "--position",
        "0.7,0.7",
        "--json",
    ]);
    assert_eq!(imported_glb["object"]["kind"]["type"], "gltf");
    assert_eq!(imported_glb["object"]["kind"]["triangles"], 12);

    let bad = run(&[
        "object",
        "add",
        "--in",
        &s(&project),
        "--name",
        "bad",
        "--kind",
        "gltf",
        "--position",
        "0.5,0.5",
    ]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("--gltf"));
}

#[test]
fn export_png16_and_exr16_height_and_erosion_files_read_back() {
    let dir = tempdir().unwrap();
    let base = dir.path().join("base.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&base),
        "--generator",
        "fbm",
        "--size",
        "48",
        "--seed",
        "5",
    ]);
    let eroded = dir.path().join("eroded.terrane");
    run_ok(&[
        "erode",
        "--in",
        &s(&base),
        "--out",
        &s(&eroded),
        "--droplets",
        "3000",
    ]);
    for map in ["height", "erosion"] {
        let png_path = dir.path().join(format!("{map}-16.png"));
        let v = run_json(&[
            "export",
            "--in",
            &s(&eroded),
            "--out",
            &s(&png_path),
            "--format",
            "png16",
            "--map",
            map,
            "--json",
        ]);
        assert_eq!(v["map"], map);
        assert_eq!(v["format"], "png16");
        let mut decoder =
            png::Decoder::new(std::io::BufReader::new(fs::File::open(&png_path).unwrap()));
        decoder.set_transformations(png::Transformations::EXPAND);
        let mut reader = decoder.read_info().unwrap();
        assert_eq!(reader.info().bit_depth, png::BitDepth::Sixteen, "{map}");
        assert_eq!(reader.info().color_type, png::ColorType::Grayscale, "{map}");
        assert_eq!((reader.info().width, reader.info().height), (48, 48));
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let out = reader.next_frame(&mut buf).unwrap();
        let samples: Vec<u16> = buf[..out.buffer_size()]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(samples.len(), 48 * 48);
        let lo = *samples.iter().min().unwrap();
        let hi = *samples.iter().max().unwrap();
        assert!(lo <= hi, "{map}: {lo}..{hi}");
        if map == "height" {
            assert!(hi > lo, "height must span a range");
        } else {
            assert!(hi > 0, "erosion must contain non-zero samples");
        }

        let exr_path = dir.path().join(format!("{map}-16.exr"));
        let v = run_json(&[
            "export",
            "--in",
            &s(&eroded),
            "--out",
            &s(&exr_path),
            "--format",
            "exr16",
            "--map",
            map,
            "--json",
        ]);
        assert_eq!(v["map"], map);
        assert_eq!(v["channels"], 1);
        assert_eq!(v["sample"], "float16");
        let bytes = fs::read(&exr_path).unwrap();
        assert_eq!(&bytes[0..4], &[0x76, 0x2f, 0x31, 0x01], "EXR magic ({map})");
        assert!(bytes.len() > 48 * 48 * 2, "EXR too small ({map})");
    }
}

fn png16_samples(path: &std::path::Path) -> Vec<u16> {
    let mut decoder = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).unwrap()));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    assert_eq!(reader.info().bit_depth, png::BitDepth::Sixteen);
    assert_eq!(reader.info().color_type, png::ColorType::Grayscale);
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let out = reader.next_frame(&mut buf).unwrap();
    buf[..out.buffer_size()]
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect()
}

#[test]
fn heightmap_import_roundtrips_height_export_png16_and_exr16() {
    let dir = tempdir().unwrap();
    let base = dir.path().join("base.terrane");
    run_ok(&[
        "gen",
        "--out",
        &s(&base),
        "--generator",
        "fbm",
        "--size",
        "48",
        "--seed",
        "5",
    ]);
    let h_png = dir.path().join("height.png");
    // Export the height surface as 16-bit PNG and as 16-bit EXR.
    for (fmt, out, name) in [
        ("png16", &h_png, "height-16"),
        ("exr16", &dir.path().join("height.exr"), "height-exr"),
    ] {
        run_ok(&[
            "export",
            "--in",
            &s(&base),
            "--out",
            &s(out),
            "--format",
            fmt,
            "--map",
            "height",
        ]);
        let _ = name;
    }
    let h_exr = dir.path().join("height.exr");

    // Import the PNG16 heightmap back into a project.
    let from_png = dir.path().join("from-png.terrane");
    let v = run_json(&[
        "heightmap-import",
        "--file",
        &s(&h_png),
        "--out",
        &s(&from_png),
        "--name",
        "roundtrip",
        "--json",
    ]);
    assert_eq!(v["format"], "png");
    assert_eq!(v["width"], 48);
    assert_eq!(v["height"], 48);
    assert_eq!(v["meta"]["name"], "roundtrip");

    // Exporting the imported project again gives the same PNG16 bytes.
    let again = dir.path().join("height-again.png");
    run_ok(&[
        "export",
        "--in",
        &s(&from_png),
        "--out",
        &s(&again),
        "--format",
        "png16",
        "--map",
        "height",
    ]);
    assert_eq!(fs::read(&h_png).unwrap(), fs::read(&again).unwrap());

    // EXR16 import: same dimensions and samples within half-float rounding.
    let from_exr = dir.path().join("from-exr.terrane");
    let v = run_json(&[
        "heightmap-import",
        "--file",
        &s(&h_exr),
        "--out",
        &s(&from_exr),
        "--json",
    ]);
    assert_eq!(v["format"], "exr");
    assert_eq!(
        (v["width"].as_u64(), v["height"].as_u64()),
        (Some(48), Some(48))
    );
    let exr_png = dir.path().join("height-from-exr.png");
    run_ok(&[
        "export",
        "--in",
        &s(&from_exr),
        "--out",
        &s(&exr_png),
        "--format",
        "png16",
        "--map",
        "height",
    ]);
    let a = png16_samples(&h_png);
    let b = png16_samples(&exr_png);
    assert_eq!(a.len(), 48 * 48);
    let max_diff = a
        .iter()
        .zip(b.iter())
        .map(|(x, y)| (*x as i32 - *y as i32).abs())
        .max()
        .unwrap();
    // Half-float rounding: one half step near 1.0 is 32 16-bit PNG steps.
    assert!(max_diff <= 64, "EXR16->PNG16 sample difference {max_diff}");

    // Non-heightfield input is refused with a non-zero exit and a message.
    let junk = dir.path().join("junk.png");
    fs::write(&junk, b"not a heightfield").unwrap();
    let out = terrane()
        .args([
            "heightmap-import",
            "--file",
            &s(&junk),
            "--out",
            &s(&dir.path().join("x.terrane")),
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let msg = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        msg.contains("unrecognized heightfield"),
        "unexpected message: {msg}"
    );
}
