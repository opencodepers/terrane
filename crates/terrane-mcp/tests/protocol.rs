use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use tempfile::tempdir;
use terrane_mcp::{
    call_tool, generator_from_args, handle_request, ops_from_args, tool_definitions,
};

fn rpc(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
}

fn tool_call(name: &str, args: Value) -> Value {
    let resp =
        handle_request(&rpc("tools/call", json!({"name": name, "arguments": args}))).unwrap();
    assert!(resp.get("error").is_none(), "unexpected RPC error: {resp}");
    resp["result"].clone()
}

fn tool_json(name: &str, args: Value) -> Value {
    let result = tool_call(name, args);
    assert_eq!(result["isError"], false, "tool failed: {result}");
    let text = result["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(text).unwrap()
}

fn gpu_available() -> bool {
    terrane_render::probe_adapter(terrane_render::RenderBackend::Vulkan).is_ok()
}

#[test]
fn initialize_returns_protocol_and_server_info() {
    let resp = handle_request(&rpc("initialize", json!({}))).unwrap();
    assert_eq!(resp["jsonrpc"], "2.0");
    assert_eq!(resp["id"], 1);
    assert_eq!(resp["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(resp["result"]["serverInfo"]["name"], "terrane");
    assert_eq!(
        resp["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    assert!(resp["result"]["capabilities"]["tools"].is_object());
}

#[test]
fn initialized_notification_gets_no_response() {
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert!(handle_request(&note).is_none());
}

#[test]
fn ping_returns_empty_object() {
    let resp = handle_request(&rpc("ping", json!({}))).unwrap();
    assert_eq!(resp["result"], json!({}));
}

#[test]
fn tools_list_contains_all_tools_with_schemas() {
    let resp = handle_request(&rpc("tools/list", json!({}))).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 61);
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for expected in [
        "terrane_list_presets",
        "terrane_generate",
        "terrane_erode",
        "terrane_thermal",
        "terrane_info",
        "terrane_set_meta",
        "terrane_maps",
        "terrane_export",
        "terrane_render",
        "terrane_tile_build",
        "terrane_tile_split",
        "terrane_tile_combine",
        "terrane_tile_render",
        "terrane_graph_validate",
        "terrane_graph_run",
        "terrane_brush",
        "terrane_mask_generate",
        "terrane_mask_op",
        "terrane_mask_paint",
        "terrane_splat_assign",
        "terrane_splat_paint",
        "terrane_splat_export",
        "terrane_texture_import",
        "terrane_texture_list",
        "terrane_albedo_layer",
        "terrane_albedo_list",
        "terrane_albedo_roughness",
        "terrane_albedo_normal",
        "terrane_albedo_clear",
        "terrane_bake",
        "terrane_river_carve",
        "terrane_river_list",
        "terrane_river_remove",
        "terrane_road_carve",
        "terrane_road_list",
        "terrane_road_remove",
        "terrane_object_add",
        "terrane_object_list",
        "terrane_object_move",
        "terrane_object_remove",
        "terrane_object_duplicate",
        "terrane_object_csg",
        "terrane_prompt_propose",
        "terrane_prompt_apply",
        "terrane_process",
        "terrane_plugin_list",
        "terrane_plugin_validate",
        "terrane_plugin_run",
        "terrane_material_list",
        "terrane_material_add",
        "terrane_material_remove",
        "terrane_material_move",
        "terrane_material_mute",
        "terrane_material_texture",
        "terrane_material_auto",
        "terrane_material_paint",
        "terrane_material_export",
        "terrane_pad_add",
        "terrane_pad_list",
        "terrane_pad_remove",
    ] {
        assert!(names.contains(&expected), "missing tool {expected}");
    }
    for t in tools {
        assert!(t["description"].as_str().unwrap().len() > 10);
        assert_eq!(t["inputSchema"]["type"], "object");
        assert!(t["inputSchema"]["properties"].is_object());
        assert!(t["inputSchema"]["required"].is_array());
    }
}

#[test]
fn tool_definitions_are_unique() {
    let defs = tool_definitions();
    let mut names: Vec<String> = defs
        .iter()
        .map(|d| d["name"].as_str().unwrap().to_string())
        .collect();
    let total = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), total);
}

#[test]
fn unknown_method_returns_minus_32601() {
    let resp = handle_request(&rpc("does/not/exist", json!({}))).unwrap();
    assert_eq!(resp["error"]["code"], -32601);
}

#[test]
fn missing_method_returns_minus_32600() {
    let resp = handle_request(&json!({"jsonrpc": "2.0", "id": 5})).unwrap();
    assert_eq!(resp["error"]["code"], -32600);
}

#[test]
fn unknown_tool_returns_tool_error() {
    let result = tool_call("terrane_nope", json!({}));
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("unknown tool"));
}

#[test]
fn list_presets_tool_returns_five_presets() {
    let v = tool_json("terrane_list_presets", json!({}));
    assert_eq!(v["terrain_presets"].as_array().unwrap().len(), 5);
    assert_eq!(v["erosion_presets"].as_array().unwrap().len(), 5);
    let prompt = v["prompt_presets"].as_array().unwrap();
    assert_eq!(prompt.len(), 8);
    let names: Vec<&str> = prompt.iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"mountain-river"));
    assert!(names.contains(&"volcanic-crater-lake"));
}

#[test]
fn generate_missing_out_is_clean_error() {
    let result = tool_call("terrane_generate", json!({"size": 32}));
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("missing required argument 'out'"));
}

#[test]
fn generate_with_bad_generator_is_clean_error() {
    let dir = tempdir().unwrap();
    let out = dir.path().join("x.terrane");
    let result = call_tool(
        "terrane_generate",
        &json!({"out": out, "generator": "volcano", "size": 32}),
    );
    assert!(result.is_err());
    assert!(result.unwrap_err().message.contains("unknown generator"));
}

#[test]
fn generate_info_and_meta_roundtrip() {
    let dir = tempdir().unwrap();
    let out = dir.path().join("g.terrane");
    let v = tool_json(
        "terrane_generate",
        json!({"out": out, "generator": "fbm", "size": 32, "seed": 9, "name": "mcp"}),
    );
    assert_eq!(v["width"], 32);
    let info = tool_json("terrane_info", json!({"input": out}));
    assert_eq!(info["meta"]["name"], "mcp");
    assert_eq!(info["meta"]["seed"], 9);
    assert_eq!(info["maps"]["flow"], false);

    let meta = tool_json(
        "terrane_set_meta",
        json!({"input": out, "name": "renamed", "world_size_m": 2048.0, "sea_level_m": 30.0}),
    );
    assert_eq!(meta["meta"]["name"], "renamed");
    let info = tool_json("terrane_info", json!({"input": out}));
    assert_eq!(info["meta"]["world_size_m"], 2048.0);
    assert_eq!(info["meta"]["sea_level_m"], 30.0);
}

#[test]
fn generate_with_operations_clamps_heights() {
    let dir = tempdir().unwrap();
    let out = dir.path().join("clamp.terrane");
    let v = tool_json(
        "terrane_generate",
        json!({
            "out": out,
            "generator": "fbm",
            "size": 32,
            "operations": [{"op": "clamp", "min": 0.0, "max": 0.3}]
        }),
    );
    assert!(v["max"].as_f64().unwrap() <= 0.30001);
}

#[test]
fn generate_island_with_explicit_dimensions() {
    let dir = tempdir().unwrap();
    let out = dir.path().join("island.terrane");
    let v = tool_json(
        "terrane_generate",
        json!({"out": out, "generator": "island", "width": 64, "height": 48, "seed": 3}),
    );
    assert_eq!(v["width"], 64);
    assert_eq!(v["height"], 48);
}

#[test]
fn generate_rejects_ops_with_preset() {
    let dir = tempdir().unwrap();
    let out = dir.path().join("p.terrane");
    let result = call_tool(
        "terrane_generate",
        &json!({"out": out, "preset": "alpine", "operations": []}),
    );
    assert!(result.is_err());
}

#[test]
fn erode_creates_maps_and_info_reports_them() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    let output = dir.path().join("out.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "generator": "fbm", "size": 48, "seed": 2}),
    );
    let v = tool_json(
        "terrane_erode",
        json!({"input": input, "output": output, "droplets": 1200, "max_steps": 24, "brush_radius": 1.5, "wave_size": 64}),
    );
    assert!(v["erosion"]["eroded_cells"].as_u64().unwrap() > 0);
    let info = tool_json("terrane_info", json!({"input": output}));
    assert_eq!(info["maps"]["flow"], true);
    assert_eq!(info["maps"]["wetness"], true);
}

#[test]
fn erode_missing_file_is_tool_error() {
    let result = tool_call(
        "terrane_erode",
        json!({"input": "/nonexistent/x.terrane", "output": "/tmp/y.terrane"}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("I/O error"));
}

#[test]
fn erode_invalid_parameter_message() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    let output = dir.path().join("out.terrane");
    tool_json("terrane_generate", json!({"out": input, "size": 32}));
    let result = tool_call(
        "terrane_erode",
        json!({"input": input, "output": output, "inertia": 2.0}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("inertia"));
}

#[test]
fn thermal_with_strata_and_hardness_png() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    let out1 = dir.path().join("t1.terrane");
    let out2 = dir.path().join("t2.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "generator": "ridged", "size": 32, "seed": 4}),
    );
    let v = tool_json(
        "terrane_thermal",
        json!({"input": input, "output": out1, "talus_angle_deg": 30.0, "iterations": 4, "strata_layers": 6}),
    );
    assert_eq!(v["thermal"]["used_hardness"], true);
    let gray = vec![128u8; 32 * 32];
    let png = dir.path().join("hard.png");
    terrane_core::maps::write_gray8(&png, 32, 32, &gray).unwrap();
    let v = tool_json(
        "terrane_thermal",
        json!({"input": input, "output": out2, "iterations": 2, "hardness_png": png}),
    );
    assert_eq!(v["thermal"]["used_hardness"], true);
    let bad = dir.path().join("bad.png");
    terrane_core::maps::write_gray8(&bad, 8, 8, &[0u8; 64]).unwrap();
    let result = tool_call(
        "terrane_thermal",
        json!({"input": input, "output": out2, "hardness_png": bad}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("32x32"));
}

#[test]
fn maps_skips_missing_and_errors_when_explicit() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    let out_dir = dir.path().join("maps");
    tool_json("terrane_generate", json!({"out": input, "size": 32}));
    let v = tool_json("terrane_maps", json!({"input": input, "out_dir": out_dir}));
    assert_eq!(v["files"].as_array().unwrap().len(), 4);
    assert_eq!(v["skipped"].as_array().unwrap().len(), 5);
    assert!(out_dir.join("normal.png").exists());
    let result = tool_call(
        "terrane_maps",
        json!({"input": input, "out_dir": out_dir, "maps": ["flow"]}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("hydraulic erosion"));
}

#[test]
fn maps_writes_all_eight_maps_after_erosion() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    let eroded = dir.path().join("er.terrane");
    let out_dir = dir.path().join("maps");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 48, "seed": 5}),
    );
    tool_json(
        "terrane_erode",
        json!({"input": input, "output": eroded, "droplets": 800, "max_steps": 20, "wave_size": 64}),
    );
    let v = tool_json("terrane_maps", json!({"input": eroded, "out_dir": out_dir}));
    let files = v["files"].as_array().unwrap();
    assert_eq!(files.len(), 9);
    assert!(files
        .iter()
        .any(|f| f.as_str().unwrap().ends_with("normal.png")));
    for f in files {
        let p = Path::new(f.as_str().unwrap());
        assert!(p.exists(), "missing {}", p.display());
    }
}

#[test]
fn export_all_formats() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    tool_json("terrane_generate", json!({"out": input, "size": 32}));
    for (format, file) in [
        ("png16", "h.png"),
        ("raw16", "h.r16"),
        ("raw32", "h.r32"),
        ("png8", "c.png"),
        ("obj", "m.obj"),
        ("stl", "m.stl"),
    ] {
        let out = dir.path().join(file);
        let mut args = json!({"input": input, "output": out, "format": format});
        if format == "png8" {
            args["map"] = json!("colour");
        }
        if format == "obj" || format == "stl" {
            args["stride"] = json!(2);
            args["max_vertices"] = json!(16);
        }
        let v = tool_json("terrane_export", args);
        assert!(v["bytes"].as_u64().unwrap() > 100, "{format} too small");
        assert!(out.exists());
    }
    let result = tool_call(
        "terrane_export",
        json!({"input": input, "output": dir.path().join("x"), "format": "tiff"}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("unknown export format"));
}

#[test]
fn render_tool_writes_image_when_gpu_available() {
    if !gpu_available() {
        eprintln!("skipping GPU test: no Vulkan adapter");
        return;
    }
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    let out = dir.path().join("r.png");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 32, "seed": 3}),
    );
    let result = tool_call(
        "terrane_render",
        json!({"input": input, "output": out, "width": 96, "height": 64}),
    );
    assert_eq!(result["isError"], false, "{result}");
    let content = result["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["mimeType"], "image/png");
    assert!(!content[1]["data"].as_str().unwrap().is_empty());
    tool_json(
        "terrane_object_add",
        json!({"input": input, "name": "marker", "kind": "box", "position": [0.5, 0.5], "width": 80.0, "height": 120.0}),
    );
    let result = tool_call(
        "terrane_render",
        json!({"input": input, "output": out, "width": 96, "height": 64}),
    );
    assert_eq!(result["isError"], false, "{result}");
    let content = result["content"].as_array().unwrap();
    let text: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text["objects"], 1);
    let result = tool_call(
        "terrane_render",
        json!({"input": input, "output": out, "width": 96, "height": 64}),
    );
    let content = result["content"].as_array().unwrap();
    let text: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text["width"], 96);
    assert!(out.exists());
    let result = tool_call(
        "terrane_render",
        json!({"input": input, "output": out, "mode": "hologram"}),
    );
    assert_eq!(result["isError"], true);
}

#[test]
fn helper_parsers_reject_bad_arguments() {
    assert!(generator_from_args(&json!({"frequency": "fast"})).is_err());
    assert!(generator_from_args(&json!({"octaves": -1})).is_err());
    assert!(generator_from_args(&json!({"generator": "island", "mask": "square"})).is_err());
    let err =
        ops_from_args(&json!({"operations": [{"op": "clamp", "min": 1, "max": 0}]})).unwrap_err();
    assert!(err.contains("clamp"));
    assert!(ops_from_args(&json!({"operations": "nope"})).is_err());
}

#[test]
fn helpers_accept_valid_generators_and_ops() {
    let g = generator_from_args(&json!({"generator": "terraces", "steps": 9})).unwrap();
    assert_eq!(g.kind(), "terraces");
    let ops = ops_from_args(&json!({"operations": [{"op": "invert"}]})).unwrap();
    assert_eq!(ops.len(), 1);
}

fn run_binary_session(input: &str) -> (String, String, bool) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_terrane-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.success(),
    )
}

#[test]
fn binary_session_over_stdio() {
    let dir = tempdir().unwrap();
    let out_file = dir.path().join("s.terrane");
    let input = format!(
        "{}\n{}\n{}\n{}\n{}\n",
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "terrane_list_presets", "arguments": {}}}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "terrane_generate", "arguments": {"out": out_file, "size": 32}}}),
    );
    let (stdout, stderr, ok) = run_binary_session(&input);
    assert!(ok, "server exited with error: {stderr}");
    let lines: Vec<Value> = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 4, "notification must not get a response");
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[1]["id"], 2);
    assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 61);
    assert_eq!(lines[2]["result"]["isError"], false);
    assert_eq!(lines[3]["result"]["isError"], false);
    assert!(out_file.exists());
}

#[test]
fn binary_reports_parse_errors() {
    let (stdout, _stderr, ok) = run_binary_session("this is not json\n");
    assert!(ok);
    let v: Value = serde_json::from_str(stdout.lines().next().unwrap()).unwrap();
    assert_eq!(v["error"]["code"], -32700);
}

fn simple_graph_value() -> Value {
    json!({
        "format": "terrane-graph",
        "version": 1,
        "nodes": [
            {"id": "gen", "kind": {"type": "generator", "generator": {"type": "fbm", "seed": 7, "frequency": 2.6, "octaves": 6, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}}, "x": 0.0, "y": 0.0},
            {"id": "out", "kind": {"type": "output"}, "x": 180.0, "y": 0.0}
        ],
        "connections": [
            {"from": {"node": "gen", "port": "height"}, "to": {"node": "out", "port": "height"}}
        ]
    })
}

#[test]
fn graph_validate_tool_reports_valid_and_invalid_graphs() {
    let v = tool_json(
        "terrane_graph_validate",
        json!({"graph": simple_graph_value()}),
    );
    assert_eq!(v["valid"], true);
    assert_eq!(v["nodes"], 2);
    assert_eq!(v["connections"], 1);
    assert_eq!(v["output"], "out");
    assert_eq!(v["errors"].as_array().unwrap().len(), 0);

    let bad = json!({"format": "terrane-graph", "version": 1, "nodes": [], "connections": []});
    let v = tool_json("terrane_graph_validate", json!({"graph": bad}));
    assert_eq!(v["valid"], false);
    assert!(v["errors"][0]
        .as_str()
        .unwrap()
        .contains("exactly one output"));

    let result = tool_call("terrane_graph_validate", json!({}));
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("give 'graph'"));
}

#[test]
fn graph_run_tool_saves_project_and_validate_reads_it() {
    let dir = tempdir().unwrap();
    let out = dir.path().join("mcp-graph.terrane");
    let graph_path = dir.path().join("g.json");
    std::fs::write(
        &graph_path,
        serde_json::to_string(&simple_graph_value()).unwrap(),
    )
    .unwrap();
    let v = tool_json(
        "terrane_graph_run",
        json!({
            "graph_path": graph_path,
            "out": out,
            "size": 64,
            "name": "mcp graph",
            "world_size_m": 2048.0,
            "height_scale_m": 600.0,
            "sea_level_m": 12.0,
            "seed": 5
        }),
    );
    assert_eq!(v["output"], out.display().to_string());
    assert_eq!(v["width"], 64);
    assert_eq!(v["meta"]["name"], "mcp graph");
    assert_eq!(v["meta"]["world_size_m"], 2048.0);
    assert_eq!(v["graph"]["nodes"], 2);
    assert_eq!(v["graph"]["evaluated_nodes"], 2);
    assert_eq!(v["graph"]["order"], json!(["gen", "out"]));

    let info = tool_json("terrane_info", json!({"input": out}));
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["schema_version"], 2);
    assert_eq!(info["graph"]["nodes"], 2);
    assert_eq!(info["graph"]["output"], "out");

    let val = tool_json("terrane_graph_validate", json!({"input": out}));
    assert_eq!(val["valid"], true);

    // Re-running from the project input uses its size and metadata.
    let rerun = dir.path().join("rerun.terrane");
    let v2 = tool_json("terrane_graph_run", json!({"input": out, "out": rerun}));
    assert_eq!(v2["width"], 64);
    assert_eq!(v2["meta"]["name"], "mcp graph");

    let result = tool_call("terrane_graph_run", json!({"graph": simple_graph_value()}));
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("missing required argument 'out'"));
}

#[test]
fn brush_tool_modifies_heightfield_and_keeps_embedded_graph() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("p.terrane");
    tool_json(
        "terrane_graph_run",
        json!({"graph": simple_graph_value(), "out": project, "size": 64}),
    );
    let before = tool_json("terrane_info", json!({"input": project}));
    let brushed = dir.path().join("brushed.terrane");
    let v = tool_json(
        "terrane_brush",
        json!({
            "input": project,
            "output": brushed,
            "tool": "raise",
            "x": 0.5,
            "y": 0.5,
            "radius": 0.25,
            "strength": 1.0
        }),
    );
    assert!(v["brush"]["changed_cells"].as_u64().unwrap() > 10);
    assert!(v["brush"]["max_delta"].as_f64().unwrap() > 0.2);
    assert_eq!(v["graph_embedded"], true);
    let after = tool_json("terrane_info", json!({"input": brushed}));
    assert_eq!(after["format_version"], 7);
    assert_eq!(after["graph"]["nodes"], 2);
    assert!(after["max"].as_f64().unwrap() > before["max"].as_f64().unwrap());

    let flat = dir.path().join("flat.terrane");
    tool_json("terrane_generate", json!({"out": flat, "size": 32}));
    let flat_out = dir.path().join("flat_out.terrane");
    let v = tool_json(
        "terrane_brush",
        json!({
            "input": flat,
            "output": flat_out,
            "tool": "flatten",
            "target": 0.25,
            "radius": 0.4,
            "strength": 1.0
        }),
    );
    assert_eq!(v["brush"]["tool"], "flatten");
    assert!(v["brush"]["changed_cells"].as_u64().unwrap() > 0);

    let result = tool_call(
        "terrane_brush",
        json!({"input": flat, "output": flat_out, "tool": "melt"}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("unknown brush tool"));
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn write_v2_project(path: &Path, size: usize) {
    let cells = size * size;
    let data: Vec<f32> = (0..cells)
        .map(|i| 0.5 + 0.25 * ((i % size) as f32 / size as f32))
        .collect();
    let header = json!({
        "format": "terrane",
        "width": size,
        "height": size,
        "channels": ["height"],
        "meta": {
            "name": "v2 project",
            "world_size_m": 1024.0,
            "height_scale_m": 300.0,
            "sea_level_m": 0.0,
            "seed": 4
        }
    });
    let header_bytes = serde_json::to_vec(&header).unwrap();
    let mut buf = Vec::new();
    buf.extend_from_slice(b"TERRANE\0");
    buf.extend_from_slice(&2u32.to_le_bytes());
    buf.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(&header_bytes);
    for v in &data {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    let crc = crc32_ieee(&buf);
    buf.extend_from_slice(&crc.to_le_bytes());
    std::fs::write(path, buf).unwrap();
}

#[test]
fn mask_tools_generate_operations_and_paint() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("masks.terrane");
    tool_json("terrane_generate", json!({"out": project, "size": 48}));

    let v = tool_json(
        "terrane_mask_generate",
        json!({"in": project, "name": "slope", "type": "slope", "min_deg": 0.0, "max_deg": 60.0}),
    );
    assert_eq!(v["name"], "slope");
    assert_eq!(v["type"], "slope");
    assert_eq!(v["mask_count"], 1);
    assert_eq!(v["mask"]["cells"], 48 * 48);
    assert!(v["mask"]["max"].as_f64().unwrap() <= 1.0);
    assert!(v["mask"]["min"].as_f64().unwrap() >= 0.0);

    let v = tool_json(
        "terrane_mask_generate",
        json!({"in": project, "name": "noise", "type": "noise", "seed": 3, "frequency": 2.0, "octaves": 3}),
    );
    assert_eq!(v["mask_count"], 2);
    assert!(v["mask"]["max"].as_f64().unwrap() > 0.5);

    let v = tool_json(
        "terrane_mask_paint",
        json!({"in": project, "name": "painted", "x": 0.5, "y": 0.5, "radius": 0.25, "strength": 1.0, "value": 1.0}),
    );
    assert!(v["paint"]["changed_cells"].as_u64().unwrap() > 10);
    assert_eq!(v["mask_count"], 3);
    assert!(v["mask"]["max"].as_f64().unwrap() > 0.9);

    let v = tool_json(
        "terrane_mask_generate",
        json!({"in": project, "name": "copy", "type": "painted", "painted": "painted"}),
    );
    assert_eq!(v["type"], "painted");
    assert!(v["mask"]["max"].as_f64().unwrap() > 0.9);

    let v = tool_json(
        "terrane_mask_op",
        json!({"in": project, "name": "inv", "op": "invert", "a": "slope"}),
    );
    assert_eq!(v["op"], "invert");
    assert_eq!(v["mask_count"], 5);

    let v = tool_json(
        "terrane_mask_op",
        json!({"in": project, "name": "both", "op": "combine", "a": "noise", "b": "inv", "mode": "multiply", "amount": 1.0}),
    );
    assert_eq!(v["op"], "combine");
    assert_eq!(v["mask_count"], 6);

    for (name, op, extra) in [
        ("blurred", "blur", json!({"radius": 2})),
        ("eroded", "erode", json!({"radius": 1})),
        ("dilated", "dilate", json!({"radius": 1})),
        (
            "lev",
            "levels",
            json!({"in_low": 0.1, "in_high": 0.9, "gamma": 1.5, "out_low": 0.05, "out_high": 0.95}),
        ),
    ] {
        let mut args = json!({"in": project, "name": name, "op": op, "a": "noise"});
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        let v = tool_json("terrane_mask_op", args);
        assert_eq!(v["op"], op);
        assert!(v["mask"]["max"].as_f64().unwrap() <= 1.0);
    }

    let info = tool_json("terrane_info", json!({"input": project}));
    assert_eq!(info["format_version"], 7);
    let masks = info["masks"].as_array().unwrap();
    assert_eq!(masks.len(), 10);
    assert!(masks.iter().any(|m| m == "painted"));
    assert!(masks.iter().any(|m| m == "both"));

    let saved = terrane_core::format::load_project(&project).unwrap();
    assert_eq!(saved.masks.len(), 10);
    assert_eq!(saved.heightfield.width, 48);
    let painted = saved.masks.iter().find(|m| m.name == "painted").unwrap();
    assert!(painted.data.iter().all(|v| (0.0..=1.0).contains(v)));

    // Error cases.
    for (tool, args, needle) in [
        (
            "terrane_mask_generate",
            json!({"in": project, "name": "x", "type": "bogus"}),
            "unknown mask type",
        ),
        (
            "terrane_mask_generate",
            json!({"in": project, "name": "x", "type": "painted"}),
            "needs a 'painted' argument",
        ),
        (
            "terrane_mask_generate",
            json!({"in": project, "name": "x", "type": "noise", "octaves": 99}),
            "between 1 and 24",
        ),
        (
            "terrane_mask_op",
            json!({"in": project, "name": "x", "op": "invert", "a": "missing"}),
            "does not exist",
        ),
        (
            "terrane_mask_op",
            json!({"in": project, "name": "x", "op": "combine", "a": "noise"}),
            "missing required argument 'b'",
        ),
        (
            "terrane_mask_op",
            json!({"in": project, "name": "x", "op": "blur", "a": "noise", "radius": 99}),
            "at most 64",
        ),
    ] {
        let result = tool_call(tool, args);
        assert_eq!(result["isError"], true, "expected error: {result}");
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(needle), "expected '{needle}' in '{text}'");
    }
}

#[test]
fn splat_tools_assign_paint_and_export() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("splat.terrane");
    tool_json("terrane_generate", json!({"out": project, "size": 40}));
    tool_json(
        "terrane_mask_generate",
        json!({"in": project, "name": "slope", "type": "slope", "min_deg": 0.0, "max_deg": 5.0}),
    );
    tool_json(
        "terrane_mask_generate",
        json!({"in": project, "name": "low", "type": "height", "low": 0.0, "high": 0.7}),
    );

    let v = tool_json(
        "terrane_splat_assign",
        json!({"in": project, "material": "grass", "mask": "low", "weight": 1.0, "replace": true}),
    );
    assert_eq!(v["splat"]["materials"], json!(["grass"]));
    assert_eq!(v["splat"]["stats"][0]["dominant_cells"], 40 * 40);

    let v = tool_json(
        "terrane_splat_assign",
        json!({"in": project, "material": "rock", "mask": "slope", "weight": 1.0}),
    );
    assert_eq!(v["splat"]["materials"], json!(["grass", "rock"]));
    let rock_dom = v["splat"]["stats"][1]["dominant_cells"].as_u64().unwrap();
    assert!(rock_dom > 0, "rock should win on steep cells: {v}");

    let v = tool_json(
        "terrane_splat_paint",
        json!({"in": project, "material": "snow", "x": 0.5, "y": 0.5, "radius": 0.25, "strength": 1.0}),
    );
    assert!(v["paint"]["changed_cells"].as_u64().unwrap() > 0);
    assert_eq!(v["splat"]["materials"], json!(["grass", "rock", "snow"]));
    let snow_max = v["splat"]["stats"][2]["max"].as_f64().unwrap();
    assert!(snow_max > 0.4, "snow dab should raise center weight: {v}");
    let snow_mean = v["splat"]["stats"][2]["mean"].as_f64().unwrap();
    assert!(snow_mean > 0.0, "snow mean should be positive: {v}");

    let saved = terrane_core::format::load_project(&project).unwrap();
    let splat = saved.splat.as_ref().unwrap();
    assert_eq!(splat.materials, vec!["grass", "rock", "snow"]);
    assert_eq!(splat.weights.len(), 3);
    for i in 0..40 * 40 {
        let sum: f32 = splat.weights.iter().map(|p| p[i]).sum();
        assert!((sum - 1.0).abs() < 1e-4, "cell {i} sums to {sum}");
    }

    let out_dir = dir.path().join("png");
    let v = tool_json(
        "terrane_splat_export",
        json!({"in": project, "out_dir": out_dir, "prefix": "demo"}),
    );
    assert_eq!(v["materials"], json!(["grass", "rock", "snow"]));
    let files = v["files"].as_array().unwrap();
    assert_eq!(files.len(), 4);
    for f in files {
        let p = Path::new(f.as_str().unwrap());
        assert!(p.exists(), "missing export {}", p.display());
        let bytes = std::fs::read(p).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    }
    assert!(files[0].as_str().unwrap().ends_with("demo-grass.png"));
    assert!(files[3].as_str().unwrap().ends_with("demo-preview.png"));

    // Replace mode overwrites a material plane.
    let v = tool_json(
        "terrane_splat_assign",
        json!({"in": project, "material": "sand", "weight": 1.0, "replace": true}),
    );
    assert_eq!(
        v["splat"]["materials"],
        json!(["grass", "rock", "snow", "sand"])
    );

    // Error cases.
    for (tool, args, needle) in [
        (
            "terrane_splat_assign",
            json!({"in": project, "material": "grass", "mask": "nope"}),
            "does not exist",
        ),
        (
            "terrane_splat_paint",
            json!({"in": project, "material": "grass", "radius": 0.0}),
            "radius",
        ),
        (
            "terrane_splat_export",
            json!({"in": dir.path().join("plain.terrane"), "out_dir": out_dir}),
            "no splat map",
        ),
        (
            "terrane_mask_generate",
            json!({"in": project}),
            "missing required argument 'name'",
        ),
    ] {
        if tool == "terrane_splat_export" {
            let plain = dir.path().join("plain.terrane");
            tool_json("terrane_generate", json!({"out": plain, "size": 32}));
        }
        let result = tool_call(tool, args);
        assert_eq!(result["isError"], true, "expected error: {result}");
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(needle), "expected '{needle}' in '{text}'");
    }
}

#[test]
fn mask_and_splat_tools_upgrade_v2_projects_and_preserve_heightfield() {
    let dir = tempdir().unwrap();
    let v2 = dir.path().join("old-v2.terrane");
    write_v2_project(&v2, 32);
    let info_before = tool_json("terrane_info", json!({"input": v2}));
    assert_eq!(info_before["format_version"], 2);

    let out = dir.path().join("new-v3.terrane");
    let v = tool_json(
        "terrane_mask_generate",
        json!({"in": v2, "out": out, "name": "slope", "type": "slope"}),
    );
    assert_eq!(v["width"], 32);
    let info = tool_json("terrane_info", json!({"input": out}));
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["masks"], json!(["slope"]));
    assert_eq!(info["mean"], info_before["mean"]);
    assert_eq!(info["min"], info_before["min"]);
    assert_eq!(info["max"], info_before["max"]);

    let v = tool_json(
        "terrane_splat_assign",
        json!({"in": out, "material": "grass", "mask": "slope"}),
    );
    assert_eq!(v["splat"]["materials"], json!(["grass"]));
    let info = tool_json("terrane_info", json!({"input": out}));
    assert_eq!(info["splat"]["materials"], json!(["grass"]));
    assert_eq!(info["mean"], info_before["mean"]);
}

fn make_png(path: &Path, w: usize, h: usize, rgb: [u8; 3]) {
    let mut data = Vec::with_capacity(w * h * 3);
    for i in 0..w * h {
        let shift = (i % 4) as u8;
        data.push(rgb[0].saturating_sub(shift * 10));
        data.push(rgb[1].saturating_add(shift * 5));
        data.push(rgb[2].saturating_sub(shift * 3));
    }
    terrane_core::maps::write_rgb8(path, w, h, &data).unwrap();
}

#[test]
fn texture_and_albedo_tools_bake_colour_maps_deterministically() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("paint.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": project, "size": 32, "seed": 4}),
    );
    let albedo_png = dir.path().join("rock.png");
    let roughness_png = dir.path().join("rough.png");
    let normal_png = dir.path().join("normal.png");
    make_png(&albedo_png, 4, 4, [180, 120, 70]);
    make_png(&roughness_png, 4, 4, [160, 160, 160]);
    make_png(&normal_png, 4, 4, [200, 128, 255]);

    let v = tool_json(
        "terrane_texture_import",
        json!({"project": project, "png": albedo_png, "name": "rock", "kind": "albedo"}),
    );
    assert_eq!(v["texture"]["name"], "rock");
    assert_eq!(v["texture"]["kind"], "albedo");
    assert_eq!(v["texture"]["width"], 4);
    assert_eq!(v["textures"].as_array().unwrap().len(), 1);

    // Duplicate is rejected unless replace is set.
    let result = tool_call(
        "terrane_texture_import",
        json!({"project": project, "png": albedo_png, "name": "rock", "kind": "albedo"}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("already exists"));
    let v = tool_json(
        "terrane_texture_import",
        json!({"project": project, "png": albedo_png, "name": "rock", "kind": "albedo", "replace": true}),
    );
    assert_eq!(v["textures"].as_array().unwrap().len(), 1);

    tool_json(
        "terrane_texture_import",
        json!({"project": project, "png": roughness_png, "name": "rock-rough", "kind": "roughness"}),
    );
    tool_json(
        "terrane_texture_import",
        json!({"project": project, "png": normal_png, "name": "rock-normal", "kind": "normal"}),
    );
    let list = tool_json("terrane_texture_list", json!({"project": project}));
    let textures = list["textures"].as_array().unwrap();
    assert_eq!(textures.len(), 3);
    assert!(textures.iter().any(|t| t["kind"] == "normal"));

    // Mask and splat for layer masks.
    tool_json(
        "terrane_mask_generate",
        json!({"in": project, "name": "slope", "type": "slope"}),
    );
    tool_json(
        "terrane_splat_assign",
        json!({"in": project, "material": "rock", "weight": 0.5}),
    );

    // Every albedo layer kind.
    tool_json(
        "terrane_albedo_layer",
        json!({"project": project, "name": "base", "kind": "colour", "color": [0.3, 0.4, 0.2]}),
    );
    tool_json(
        "terrane_albedo_layer",
        json!({"project": project, "name": "slope", "kind": "slope", "min_deg": 5.0, "max_deg": 45.0, "color": [0.5, 0.45, 0.4], "blend": "multiply", "opacity": 0.8}),
    );
    tool_json(
        "terrane_albedo_layer",
        json!({"project": project, "name": "height", "kind": "height", "low": 0.1, "high": 0.9, "color": [0.6, 0.6, 0.5], "mask": "slope"}),
    );
    tool_json(
        "terrane_albedo_layer",
        json!({"project": project, "name": "noise", "kind": "noise", "seed": 3, "frequency": 2.0, "octaves": 3, "color_a": [0.2, 0.2, 0.2], "color_b": [0.8, 0.8, 0.8], "blend": "overlay", "opacity": 0.4}),
    );
    tool_json(
        "terrane_albedo_layer",
        json!({"project": project, "name": "splat", "kind": "splat_mask", "material": "rock", "color": [0.7, 0.6, 0.5], "splat_mask": "rock", "blend": "screen"}),
    );
    let v = tool_json(
        "terrane_albedo_layer",
        json!({"project": project, "name": "tile", "kind": "texture", "texture": "rock", "tiling": 2.0, "scale": 1.0, "rotation_deg": 30.0, "triplanar": true, "opacity": 0.5, "blend": "add"}),
    );
    assert_eq!(v["layer"]["name"], "tile");
    assert_eq!(v["layer"]["kind"]["type"], "texture");
    assert_eq!(v["layers"].as_array().unwrap().len(), 6);
    // Replacing a layer keeps its position.
    let v = tool_json(
        "terrane_albedo_layer",
        json!({"project": project, "name": "base", "kind": "colour", "color": [0.25, 0.35, 0.2]}),
    );
    assert_eq!(v["layers"].as_array().unwrap().len(), 6);
    assert_eq!(v["layers"][0]["name"], "base");

    let list = tool_json("terrane_albedo_list", json!({"project": project}));
    assert_eq!(list["layers"].as_array().unwrap().len(), 6);
    assert_eq!(list["layer_count"], 6);
    assert_eq!(list["normal"]["strength"], 1.0);

    // Roughness and normal channels.
    let v = tool_json(
        "terrane_albedo_roughness",
        json!({"project": project, "base": 0.45, "texture": "rock-rough", "tiling": 2.0, "strength": 0.4}),
    );
    assert!((v["roughness"]["base"].as_f64().unwrap() - 0.45).abs() < 1e-5);
    assert_eq!(v["roughness"]["texture"]["texture"], "rock-rough");
    let v = tool_json(
        "terrane_albedo_normal",
        json!({"project": project, "texture": "rock-normal", "strength": 0.75}),
    );
    assert!((v["normal"]["strength"].as_f64().unwrap() - 0.75).abs() < 1e-5);
    assert_eq!(v["normal"]["texture"]["texture"], "rock-normal");

    let info = tool_json("terrane_info", json!({"input": project}));
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["textures"].as_array().unwrap().len(), 3);
    assert_eq!(info["albedo"]["layer_count"], 6);
    assert!((info["albedo"]["roughness"]["base"].as_f64().unwrap() - 0.45).abs() < 1e-5);
    assert_eq!(
        info["albedo"]["normal"]["texture"]["texture"],
        "rock-normal"
    );

    // Bake twice; outputs are byte-identical.
    let a1 = dir.path().join("a1.png");
    let r1 = dir.path().join("r1.png");
    let n1 = dir.path().join("n1.png");
    let a2 = dir.path().join("a2.png");
    let v1 = tool_json(
        "terrane_bake",
        json!({"project": project, "out": a1, "roughness": r1, "normal": n1}),
    );
    assert_eq!(v1["width"], 32);
    assert_eq!(v1["height"], 32);
    assert_eq!(v1["layers"], 6);
    assert_eq!(v1["roughness"], r1.display().to_string());
    let v2 = tool_json("terrane_bake", json!({"project": project, "out": a2}));
    assert_eq!(v2["roughness"], Value::Null);
    for p in [&a1, &r1, &n1, &a2] {
        let bytes = std::fs::read(p).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert!(bytes.len() > 50);
    }
    assert_eq!(std::fs::read(&a1).unwrap(), std::fs::read(&a2).unwrap());

    // Remove a layer, clear textures and layers.
    let v = tool_json(
        "terrane_albedo_layer",
        json!({"project": project, "name": "noise", "remove": true}),
    );
    assert_eq!(v["layers"].as_array().unwrap().len(), 5);
    let v = tool_json(
        "terrane_albedo_roughness",
        json!({"project": project, "clear_texture": true, "base": 0.6}),
    );
    assert!(v["roughness"].get("texture").is_none());
    let v = tool_json(
        "terrane_albedo_normal",
        json!({"project": project, "clear_texture": true}),
    );
    assert!(v["normal"].get("texture").is_none());
    let v = tool_json(
        "terrane_albedo_clear",
        json!({"project": project, "all": true}),
    );
    assert_eq!(v["cleared_layers"], 5);
    assert_eq!(v["layers"].as_array().unwrap().len(), 0);
    assert!((v["roughness"]["base"].as_f64().unwrap() - 0.55).abs() < 1e-5);
    assert_eq!(v["normal"]["strength"], 1.0);
}

#[test]
fn albedo_and_texture_tools_reject_bad_arguments() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("plain.terrane");
    tool_json("terrane_generate", json!({"out": project, "size": 32}));
    let png = dir.path().join("t.png");
    make_png(&png, 2, 2, [128, 128, 128]);
    let out_dir = dir.path().join("out");
    for (tool, args, needle) in [
        (
            "terrane_texture_list",
            json!({}),
            "missing required argument 'project'",
        ),
        (
            "terrane_texture_import",
            json!({"project": project, "png": png, "name": "t", "kind": "bump"}),
            "unknown texture kind",
        ),
        (
            "terrane_texture_import",
            json!({"project": project, "png": dir.path().join("nope.png"), "name": "t", "kind": "albedo"}),
            "I/O error",
        ),
        (
            "terrane_texture_import",
            json!({"project": project, "png": png, "name": "bad:name", "kind": "albedo"}),
            "must not contain ':'",
        ),
        (
            "terrane_albedo_layer",
            json!({"project": project, "name": "x", "kind": "noise", "frequency": 0.0}),
            "frequency",
        ),
        (
            "terrane_albedo_layer",
            json!({"project": project, "name": "x"}),
            "missing required argument 'kind'",
        ),
        (
            "terrane_albedo_layer",
            json!({"project": project, "name": "x", "kind": "sticker"}),
            "unknown albedo layer kind",
        ),
        (
            "terrane_albedo_layer",
            json!({"project": project, "name": "x", "kind": "colour", "color": [1.0, 0.0]}),
            "three numbers",
        ),
        (
            "terrane_albedo_layer",
            json!({"project": project, "name": "x", "kind": "colour", "blend": "divide"}),
            "unknown blend mode",
        ),
        (
            "terrane_albedo_layer",
            json!({"project": project, "name": "x", "kind": "colour", "opacity": 2.0}),
            "opacity",
        ),
        (
            "terrane_albedo_layer",
            json!({"project": project, "name": "x", "kind": "colour", "mask": "nope"}),
            "missing mask",
        ),
        (
            "terrane_albedo_layer",
            json!({"project": project, "name": "x", "kind": "splat_mask", "material": "rock", "color": [1.0, 0.0, 0.0]}),
            "needs a splat map",
        ),
        (
            "terrane_albedo_layer",
            json!({"project": project, "name": "x", "kind": "texture", "texture": "nope"}),
            "does not exist",
        ),
        (
            "terrane_albedo_layer",
            json!({"project": project, "name": "gone", "remove": true}),
            "does not exist",
        ),
        (
            "terrane_albedo_roughness",
            json!({"project": project, "texture": "nope"}),
            "does not exist",
        ),
        (
            "terrane_albedo_normal",
            json!({"project": project, "texture": "nope"}),
            "does not exist",
        ),
        (
            "terrane_bake",
            json!({"project": project}),
            "missing required argument 'out'",
        ),
        (
            "terrane_bake",
            json!({"project": dir.path().join("missing.terrane"), "out": out_dir}),
            "I/O error",
        ),
    ] {
        let result = tool_call(tool, args);
        assert_eq!(result["isError"], true, "{tool}: expected error {result}");
        let text = result["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains(needle),
            "{tool}: expected '{needle}' in '{text}'"
        );
    }
    // Kind mismatch: roughness texture used as albedo layer.
    tool_json(
        "terrane_texture_import",
        json!({"project": project, "png": png, "name": "r", "kind": "roughness"}),
    );
    let result = tool_call(
        "terrane_albedo_layer",
        json!({"project": project, "name": "x", "kind": "texture", "texture": "r"}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("expected 'albedo'"));
}

#[test]
fn v3_projects_open_and_rewrite_as_v4_through_albedo_tools() {
    let dir = tempdir().unwrap();
    let fresh = dir.path().join("fresh.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": fresh, "size": 32, "seed": 2}),
    );
    let orig = std::fs::read(&fresh).unwrap();
    let header_len = u32::from_le_bytes(orig[12..16].try_into().unwrap()) as usize;
    let mut header: serde_json::Value = serde_json::from_slice(&orig[16..16 + header_len]).unwrap();
    header.as_object_mut().unwrap().remove("schema_version");
    let new_header = serde_json::to_vec(&header).unwrap();
    let payload_start = 16 + header_len;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&orig[..8]);
    bytes.extend_from_slice(&3u32.to_le_bytes());
    bytes.extend_from_slice(&(new_header.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&new_header);
    bytes.extend_from_slice(&orig[payload_start..orig.len() - 4]);
    let crc = crc32_ieee(&bytes);
    bytes.extend_from_slice(&crc.to_le_bytes());
    let v3 = dir.path().join("old-v3.terrane");
    std::fs::write(&v3, &bytes).unwrap();

    let before = tool_json("terrane_info", json!({"input": v3}));
    assert_eq!(before["format_version"], 3);
    assert!(before["textures"].as_array().unwrap().is_empty());
    assert_eq!(before["albedo"]["layer_count"], 0);

    let out = dir.path().join("new-v4.terrane");
    let png = dir.path().join("c.png");
    make_png(&png, 2, 2, [200, 80, 40]);
    tool_json(
        "terrane_texture_import",
        json!({"project": v3, "out": out, "png": png, "name": "c", "kind": "albedo"}),
    );
    let after = tool_json("terrane_info", json!({"input": out}));
    assert_eq!(after["format_version"], 7);
    assert_eq!(after["width"], 32);
    assert_eq!(after["mean"], before["mean"]);
    assert_eq!(after["min"], before["min"]);
    assert_eq!(after["max"], before["max"]);
    assert_eq!(after["textures"].as_array().unwrap().len(), 1);
    assert_eq!(after["textures"][0]["name"], "c");
}

#[test]
fn river_tools_carve_list_remove_and_are_deterministic() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 48, "seed": 4}),
    );
    let before = tool_json("terrane_info", json!({"input": input}));
    let args = json!({
        "input": input,
        "name": "main",
        "points": "0.1,0.5;0.9,0.5",
        "width": 90.0,
        "depth": 14.0,
        "bed_slope": 0.02,
        "meander": 15.0,
        "flow_detail": 0.6,
        "meander_seed": 9,
        "mask": "river",
    });
    let v = tool_json("terrane_river_carve", args.clone());
    assert_eq!(v["river"], "main");
    assert_eq!(v["mask"], "river");
    assert_eq!(v["river_count"], 1);
    assert_eq!(v["mask_count"], 1);
    assert!(v["report"]["carved_cells"].as_u64().unwrap() > 10);
    assert!(v["report"]["max_cut_m"].as_f64().unwrap() > 0.0);

    let info = tool_json("terrane_info", json!({"input": input}));
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["river_count"], 1);
    assert_eq!(info["rivers"][0]["name"], "main");
    assert!((info["rivers"][0]["points"][0][0].as_f64().unwrap() - 0.1).abs() < 1e-5);
    assert!((info["rivers"][0]["points"][0][1].as_f64().unwrap() - 0.5).abs() < 1e-5);
    assert_ne!(info["mean"], before["mean"]);
    assert!(info["masks"].as_array().unwrap().contains(&json!("river")));

    // Deterministic: the same spec on a copy produces identical heights.
    let copy = dir.path().join("copy.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": copy, "size": 48, "seed": 4}),
    );
    let mut args2 = args.clone();
    args2["input"] = json!(copy);
    args2["output"] = json!(dir.path().join("copy-out.terrane"));
    tool_json("terrane_river_carve", args2);
    let a = terrane_core::format::load(&input).unwrap();
    let b = terrane_core::format::load(&dir.path().join("copy-out.terrane")).unwrap();
    assert_eq!(a.data, b.data);

    // Point arrays are accepted too, and a second river is appended.
    let v2 = tool_json(
        "terrane_river_carve",
        json!({"input": input, "name": "tributary", "points": [[0.5, 0.1], [0.5, 0.9]], "width": 40.0, "depth": 6.0}),
    );
    assert_eq!(v2["river_count"], 2);

    let list = tool_json("terrane_river_list", json!({"input": input}));
    assert_eq!(list["count"], 2);
    assert_eq!(list["rivers"][1]["name"], "tributary");
    assert!(list["masks"].as_array().unwrap().contains(&json!("river")));

    let carved = tool_json("terrane_info", json!({"input": input}));
    let removed = tool_json(
        "terrane_river_remove",
        json!({"input": input, "name": "main"}),
    );
    assert_eq!(removed["river_count"], 1);
    let after = tool_json("terrane_info", json!({"input": input}));
    assert_eq!(after["river_count"], 1);
    assert_eq!(after["rivers"][0]["name"], "tributary");
    assert_eq!(after["mean"], carved["mean"]);

    for (args, needle) in [
        (
            json!({"input": input, "name": "bad", "points": "0.5,0.5", "width": 20.0, "depth": 5.0}),
            "at least two",
        ),
        (
            json!({"input": input, "points": "0.1,0.5;0.9,0.5", "width": 20.0, "depth": 5.0}),
            "name",
        ),
        (
            json!({"input": input, "name": "bad", "points": "0.1,0.5;0.9,0.5", "width": 20.0, "depth": 5.0, "mask": "bad:name"}),
            "mask",
        ),
        (
            json!({"input": input, "name": "bad", "points": [[0.1, 0.5], [2.0, 0.5]], "width": 20.0, "depth": 5.0}),
            "outside",
        ),
    ] {
        let r = tool_call("terrane_river_carve", args);
        assert_eq!(r["isError"], true, "expected error: {r}");
        let text = r["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(needle), "expected '{needle}' in '{text}'");
    }
    let r = tool_call(
        "terrane_river_remove",
        json!({"input": input, "name": "nope"}),
    );
    assert_eq!(r["isError"], true);
    assert!(r["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("not found"));
}

#[test]
fn road_tools_carve_modes_list_and_remove() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 64, "seed": 11}),
    );
    let cut = tool_json(
        "terrane_road_carve",
        json!({"input": input, "name": "cut-only", "points": "0.05,0.5;0.95,0.45", "width": 60.0, "shoulder": 8.0, "mode": "cut", "max_cut_slope": 0.8, "smoothing": 40.0, "mask": "road"}),
    );
    assert_eq!(cut["road"], "cut-only");
    assert_eq!(cut["mode"], "cut");
    assert_eq!(cut["report"]["fill_cells"], 0);
    assert!(cut["report"]["cut_cells"].as_u64().unwrap() > 5);
    assert_eq!(cut["road_count"], 1);
    let info = tool_json("terrane_info", json!({"input": input}));
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["road_count"], 1);
    assert_eq!(info["roads"][0]["name"], "cut-only");
    assert_eq!(info["roads"][0]["mode"], "cut");
    assert!(info["masks"].as_array().unwrap().contains(&json!("road")));

    let fill_in = dir.path().join("fill.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": fill_in, "size": 64, "seed": 11}),
    );
    let fill = tool_json(
        "terrane_road_carve",
        json!({"input": fill_in, "name": "fill-only", "points": [[0.05, 0.5], [0.95, 0.45]], "width": 60.0, "mode": "fill", "crown": 0.2}),
    );
    assert_eq!(fill["mode"], "fill");
    assert_eq!(fill["report"]["cut_cells"], 0);
    assert!(fill["report"]["fill_cells"].as_u64().unwrap() > 0);
    let list = tool_json("terrane_road_list", json!({"input": fill_in}));
    assert_eq!(list["count"], 1);
    assert_eq!(list["roads"][0]["mode"], "fill");

    let removed = tool_json(
        "terrane_road_remove",
        json!({"input": input, "name": "cut-only"}),
    );
    assert_eq!(removed["road_count"], 0);
    assert_eq!(
        tool_json("terrane_road_list", json!({"input": input}))["count"],
        0
    );

    for (args, needle) in [
        (
            json!({"input": input, "name": "x", "points": "0.1,0.5;0.9,0.5", "width": 20.0, "mode": "tunnel"}),
            "unknown road mode",
        ),
        (
            json!({"input": input, "name": "x", "points": "0.1,0.5;0.9,0.5", "width": -3.0}),
            "width",
        ),
        (
            json!({"input": input, "points": "0.1,0.5;0.9,0.5", "width": 20.0}),
            "name",
        ),
    ] {
        let r = tool_call("terrane_road_carve", args);
        assert_eq!(r["isError"], true, "expected error: {r}");
        let text = r["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(needle), "expected '{needle}' in '{text}'");
    }
    let r = tool_call(
        "terrane_road_remove",
        json!({"input": input, "name": "missing"}),
    );
    assert_eq!(r["isError"], true);
}

#[test]
fn object_tools_add_list_move_remove_and_export_scene() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 32, "seed": 5}),
    );
    let obj_file = dir.path().join("tetra.obj");
    std::fs::write(
        &obj_file,
        "v 0 0 0\nv 8 0 0\nv 0 0 8\nv 0 8 0\nf 1 3 2\nf 1 2 4\nf 2 3 4\nf 3 1 4\n",
    )
    .unwrap();

    let box_v = tool_json(
        "terrane_object_add",
        json!({"input": input, "name": "crate", "kind": "box", "position": [0.25, 0.3], "width": 40.0, "depth": 20.0, "height": 15.0}),
    );
    assert_eq!(box_v["object"]["kind"]["type"], "box");
    assert_eq!(box_v["object_count"], 1);
    let cyl_v = tool_json(
        "terrane_object_add",
        json!({"input": input, "name": "tower", "kind": "cylinder", "position": "0.5,0.5", "radius": 6.0, "height": 30.0, "segments": 12, "rotation": 30.0, "scale": 1.5}),
    );
    assert_eq!(cyl_v["object"]["kind"]["type"], "cylinder");
    assert_eq!(cyl_v["object"]["kind"]["segments"], 12);
    let cone_v = tool_json(
        "terrane_object_add",
        json!({"input": input, "name": "peak", "kind": "cone", "position": [0.75, 0.7], "radius": 9.0, "height": 22.0, "segments": 8, "offset": 2.0, "snap_to_terrain": false}),
    );
    assert_eq!(cone_v["object"]["kind"]["type"], "cone");
    assert_eq!(cone_v["object"]["snap_to_terrain"], false);
    let obj_v = tool_json(
        "terrane_object_add",
        json!({"input": input, "name": "tetra", "kind": "obj", "position": [0.4, 0.6], "obj_path": obj_file}),
    );
    assert_eq!(obj_v["object"]["kind"]["type"], "obj");
    assert_eq!(obj_v["object"]["vertices"], 4);
    assert_eq!(obj_v["object"]["triangles"], 4);
    assert_eq!(obj_v["object_count"], 4);

    let list = tool_json("terrane_object_list", json!({"input": input}));
    assert_eq!(list["count"], 4);
    let names: Vec<&str> = list["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["crate", "tower", "peak", "tetra"]);
    let info = tool_json("terrane_info", json!({"input": input}));
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["object_count"], 4);
    assert_eq!(info["objects"][3]["kind"]["type"], "obj");

    let moved = tool_json(
        "terrane_object_move",
        json!({"input": input, "name": "crate", "position": "0.6,0.2", "rotation": 45.0, "scale": 2.0, "offset": 3.0}),
    );
    assert!((moved["object"]["position"][0].as_f64().unwrap() - 0.6).abs() < 1e-5);
    assert!((moved["object"]["position"][1].as_f64().unwrap() - 0.2).abs() < 1e-5);
    assert_eq!(moved["object"]["rotation_deg"], 45.0);
    assert_eq!(moved["object"]["scale"], 2.0);
    assert_eq!(moved["object"]["offset_m"], 3.0);
    assert_eq!(moved["object"]["snap_to_terrain"], true);
    let moved2 = tool_json(
        "terrane_object_move",
        json!({"input": input, "name": "tower", "snap_to_terrain": false, "scale": 0.5}),
    );
    assert_eq!(moved2["object"]["snap_to_terrain"], false);
    assert_eq!(moved2["object"]["scale"], 0.5);
    assert_eq!(moved2["object"]["position"], json!([0.5, 0.5]));

    // OBJ and STL exports include the stored objects in one scene.
    let obj_out = dir.path().join("scene.obj");
    let obj_exp = tool_json(
        "terrane_export",
        json!({"input": input, "output": obj_out, "format": "obj", "stride": 4, "max_vertices": 64}),
    );
    assert_eq!(obj_exp["objects"], 4);
    let text = std::fs::read_to_string(&obj_out).unwrap();
    assert!(text.contains("o terrain"));
    assert!(text.contains("o crate"));
    assert!(text.contains("o tower"));
    assert!(text.contains("o peak"));
    assert!(text.contains("o tetra"));
    assert!(text.contains("# objects 80"));
    let stl_out = dir.path().join("scene.stl");
    let stl_exp = tool_json(
        "terrane_export",
        json!({"input": input, "output": stl_out, "format": "stl", "stride": 4, "max_vertices": 64}),
    );
    assert_eq!(stl_exp["objects"], 4);
    let stl_bytes = std::fs::read(&stl_out).unwrap();
    let stl_tris = u32::from_le_bytes(stl_bytes[80..84].try_into().unwrap());
    assert!(stl_tris >= 80);

    let removed = tool_json(
        "terrane_object_remove",
        json!({"input": input, "name": "tetra"}),
    );
    assert_eq!(removed["object_count"], 3);
    let list = tool_json("terrane_object_list", json!({"input": input}));
    assert_eq!(list["count"], 3);
    assert!(!list["objects"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["name"] == "tetra"));

    for (tool, args, needle) in [
        (
            "terrane_object_add",
            json!({"input": input, "name": "crate", "kind": "box", "position": [0.5, 0.5]}),
            "already exists",
        ),
        (
            "terrane_object_add",
            json!({"input": input, "name": "x", "kind": "sphere", "position": [0.5, 0.5]}),
            "unknown object kind",
        ),
        (
            "terrane_object_add",
            json!({"input": input, "name": "x", "kind": "obj", "position": [0.5, 0.5]}),
            "obj_path",
        ),
        (
            "terrane_object_add",
            json!({"input": input, "name": "bad:name", "kind": "box", "position": [0.5, 0.5]}),
            "must not contain ':'",
        ),
        (
            "terrane_object_add",
            json!({"input": input, "name": "x", "kind": "box", "position": [1.5, 0.5]}),
            "outside",
        ),
        (
            "terrane_object_move",
            json!({"input": input, "name": "nope", "scale": 2.0}),
            "not found",
        ),
        (
            "terrane_object_move",
            json!({"input": input, "name": "crate"}),
            "at least one",
        ),
        (
            "terrane_object_move",
            json!({"input": input, "name": "crate", "scale": 0.0}),
            "scale",
        ),
        (
            "terrane_object_remove",
            json!({"input": input, "name": "nope"}),
            "not found",
        ),
    ] {
        let r = tool_call(tool, args);
        assert_eq!(r["isError"], true, "{tool}: expected error {r}");
        let text = r["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains(needle),
            "{tool}: expected '{needle}' in '{text}'"
        );
    }
}

fn read_mock_request(stream: &mut TcpStream) -> String {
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

fn mock_model_reply(content: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = read_mock_request(&mut stream);
        let body = serde_json::json!({
            "choices": [{"index": 0, "message": {"role": "assistant", "content": content}}]
        })
        .to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(response.as_bytes()).unwrap();
    });
    format!("http://127.0.0.1:{port}/v1/chat/completions")
}

#[test]
fn prompt_propose_offline_is_deterministic_preview_only() {
    let dir = tempdir().unwrap();
    let before: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    let args = json!({"text": "snowy mountain ridge with a river valley"});
    let a = tool_json("terrane_prompt_propose", args.clone());
    let b = tool_json("terrane_prompt_propose", args);
    assert_eq!(a, b);
    assert_eq!(a["source"], "offline");
    assert_eq!(a["preset"], "mountain-river");
    assert_eq!(a["format"], "terrane-prompt");
    assert_eq!(a["rivers"].as_array().unwrap().len(), 1);
    assert!(a["model"].is_null());
    assert!(a["endpoint"].is_null());
    let disclosure = a["disclosure"].as_str().unwrap();
    assert!(disclosure.contains("Offline keyword rules"));
    assert!(disclosure.contains("no network"));
    assert!(a["steps"].as_array().unwrap().len() >= 4);
    assert!(a["graph"]["nodes"].as_array().unwrap().len() >= 6);
    assert_eq!(a["materials"], json!(["grass", "rock", "snow"]));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), before.len());
}

#[test]
fn prompt_propose_uses_mock_local_model_and_discloses_it() {
    let reply = r#"{"preset":"desert-dunes","seed":33,"notes":"mock model choice"}"#;
    let endpoint = mock_model_reply(reply);
    let v = tool_json(
        "terrane_prompt_propose",
        json!({"text": "a sandy place", "model_endpoint": endpoint, "model": "mock-mcp-model"}),
    );
    assert_eq!(v["source"], "model");
    assert_eq!(v["model"], "mock-mcp-model");
    assert_eq!(v["endpoint"], endpoint);
    assert_eq!(v["preset"], "desert-dunes");
    assert_eq!(v["seed"], 33);
    assert!(v["steps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s.as_str().unwrap().contains("mock model choice")));
    let disclosure = v["disclosure"].as_str().unwrap();
    assert!(disclosure.contains("mock-mcp-model"));
    assert!(disclosure.contains(&endpoint));

    // A non-local endpoint is rejected clearly.
    let r = tool_call(
        "terrane_prompt_propose",
        json!({"text": "desert dunes", "model_endpoint": "http://192.0.2.5:8080/v1/chat/completions"}),
    );
    assert_eq!(r["isError"], true);
    let text = r["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("not local"), "{text}");

    // offline=true forces rules even with an endpoint supplied.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let v = tool_json(
        "terrane_prompt_propose",
        json!({"text": "desert dunes", "offline": true, "model_endpoint": format!("http://127.0.0.1:{port}/v1/chat/completions")}),
    );
    assert_eq!(v["source"], "offline");
    assert!(matches!(
        listener.accept(),
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock
    ));
}

#[test]
fn prompt_propose_default_never_touches_the_network() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let _ = listener.local_addr().unwrap();
    let v = tool_json("terrane_prompt_propose", json!({"text": "desert dunes"}));
    assert_eq!(v["source"], "offline");
    thread::sleep(std::time::Duration::from_millis(80));
    assert!(matches!(
        listener.accept(),
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock
    ));
}

#[test]
fn prompt_apply_builds_project_and_is_deterministic() {
    let dir = tempdir().unwrap();
    let a = dir.path().join("a.terrane");
    let b = dir.path().join("b.terrane");
    let args = json!({
        "text": "snowy mountain ridge with a river valley",
        "out": a,
        "size": 48,
        "seed": 9
    });
    let va = tool_json("terrane_prompt_apply", args.clone());
    assert_eq!(va["output"], json!(a));
    assert_eq!(va["source"], "offline");
    assert!(va["disclosure"].as_str().unwrap().contains("Offline"));
    assert_eq!(va["preset"], "mountain-river");
    assert_eq!(va["width"], 48);
    assert_eq!(va["river_count"], 1);
    assert_eq!(va["mask_count"], 1);
    assert_eq!(va["materials"], json!(["grass", "rock", "snow"]));
    assert_eq!(va["albedo_layers"], 3);
    assert!(va["graph"]["nodes"].as_u64().unwrap() > 4);
    let pa = terrane_core::load_project(&a).unwrap();
    assert_eq!(
        pa.graph.as_ref().unwrap().nodes.len() as u64,
        va["graph"]["nodes"].as_u64().unwrap()
    );
    assert_eq!(
        pa.graph.as_ref().unwrap().connections.len() as u64,
        va["graph"]["connections"].as_u64().unwrap()
    );
    assert_eq!(pa.rivers.len(), 1);
    assert!(pa.masks.iter().any(|m| m.name == "river"));
    assert!(pa.splat.is_some());
    assert_eq!(pa.albedo.layers.len(), 3);

    let mut args_b = args.clone();
    args_b["out"] = json!(b);
    tool_json("terrane_prompt_apply", args_b);
    let pb = terrane_core::load_project(&b).unwrap();
    let bits =
        |hf: &terrane_core::Heightfield| hf.data.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&pa.heightfield), bits(&pb.heightfield));
    assert_eq!(pa.splat, pb.splat);
    assert_eq!(pa.graph, pb.graph);

    // Desert dunes has no rivers or masks.
    let desert = dir.path().join("desert.terrane");
    let vd = tool_json(
        "terrane_prompt_apply",
        json!({"text": "desert dunes", "out": desert, "size": 32}),
    );
    assert_eq!(vd["river_count"], 0);
    assert_eq!(vd["mask_count"], 0);
    assert_eq!(vd["materials"], json!(["sand", "rock"]));
    let pd = terrane_core::load_project(&desert).unwrap();
    assert_eq!(pd.splat.unwrap().materials, vec!["sand", "rock"]);

    // Applying from a mock local model works through the same path.
    let reply = r#"{"preset":"rolling-road","seed":4}"#;
    let endpoint = mock_model_reply(reply);
    let model_out = dir.path().join("model.terrane");
    let vm = tool_json(
        "terrane_prompt_apply",
        json!({"text": "a pleasant drive", "out": model_out, "size": 32, "model_endpoint": endpoint, "model": "mock-apply"}),
    );
    assert_eq!(vm["source"], "model");
    assert_eq!(vm["preset"], "rolling-road");
    assert_eq!(vm["road_count"], 1);
    assert!(vm["disclosure"].as_str().unwrap().contains("mock-apply"));

    // Missing out and empty text are clean errors.
    let r = tool_call("terrane_prompt_apply", json!({"text": "desert dunes"}));
    assert_eq!(r["isError"], true);
    assert!(r["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("missing required argument 'out'"));
    let r = tool_call(
        "terrane_prompt_apply",
        json!({"text": "  ", "out": dir.path().join("x.terrane")}),
    );
    assert_eq!(r["isError"], true);
    assert!(r["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("must not be empty"));
}

#[test]
fn export_raster_interchange_formats_via_mcp() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 32, "seed": 4, "world_size_m": 2000.0}),
    );
    for (format, name, map, channels, sample) in [
        ("exr16", "h16.exr", "height", 1, "float16"),
        ("exr32", "h32.exr", "height", 1, "float32"),
        ("tiff16", "h16.tif", "height", 1, "uint16"),
        ("tiff32", "h32.tif", "height", 1, "float32"),
        ("geotiff16", "geo16.tif", "height", 1, "uint16"),
        ("geotiff32", "geo32.tif", "height", 1, "float32"),
    ] {
        let out = dir.path().join(name);
        let mut args = json!({"input": input, "output": out, "format": format, "map": map});
        if format.starts_with("geotiff") {
            args["origin_x"] = json!(500000.0);
            args["origin_y"] = json!(4200000.0);
            args["pixel_size"] = json!(10.0);
        }
        let v = tool_json("terrane_export", args);
        assert_eq!(v["channels"], channels, "{format}");
        assert_eq!(v["sample"], sample, "{format}");
        assert_eq!(
            v["georeferenced"],
            format.starts_with("geotiff"),
            "{format}"
        );
        assert!(v["bytes"].as_u64().unwrap() > 100, "{format}");
        let bytes = std::fs::read(&out).unwrap();
        if format.starts_with("exr") {
            assert_eq!(&bytes[..4], &[0x76, 0x2f, 0x31, 0x01], "{format} magic");
        } else {
            assert_eq!(&bytes[..4], &[b'I', b'I', 42, 0], "{format} header");
        }
        if format.starts_with("geotiff") {
            assert_eq!(v["origin_x"], 500000.0);
            assert_eq!(v["origin_y"], 4200000.0);
            assert_eq!(v["pixel_size_x"], 10.0);
            assert_eq!(v["pixel_size_y"], 10.0);
        }
    }
    // RGB colour map in EXR and TIFF float32.
    let colour = tool_json(
        "terrane_export",
        json!({"input": input, "output": dir.path().join("c.exr"), "format": "exr32", "map": "colour"}),
    );
    assert_eq!(colour["channels"], 3);
    assert_eq!(colour["map"], "colour");
    let rgb = tool_json(
        "terrane_export",
        json!({"input": input, "output": dir.path().join("c.tif"), "format": "tiff32", "map": "colour"}),
    );
    assert_eq!(rgb["channels"], 3);
    // Derivative map needs erosion maps; 16-bit TIFF rejects raw derivative floats.
    let result = tool_call(
        "terrane_export",
        json!({"input": input, "output": dir.path().join("flow.exr"), "format": "exr32", "map": "flow"}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("hydraulic erosion"));
    let result = tool_call(
        "terrane_export",
        json!({"input": input, "output": dir.path().join("flow16.tif"), "format": "tiff16", "map": "flow"}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("needs tiff32"));
}

#[test]
fn tile_build_split_combine_tools_roundtrip() {
    let dir = tempdir().unwrap();
    let tiles = dir.path().join("tiles");
    let v = tool_json(
        "terrane_tile_build",
        json!({
            "out_dir": tiles,
            "cols": 2, "rows": 2, "tile_width": 32, "tile_height": 32,
            "generator": "fbm", "seed": 8, "frequency": 2.4, "octaves": 5,
            "operations": [{"op": "curve", "points": [[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]]}],
            "name": "mcp tiles", "world_size_m": 2048.0
        }),
    );
    assert_eq!(v["tile_count"], 4);
    assert_eq!(v["world_width"], 64);
    assert_eq!(v["world_height"], 64);
    assert_eq!(v["format"], "terrane-tiles");
    assert_eq!(v["version"], 1);
    assert!(tiles.join("tiles.json").exists());
    assert!(tiles.join("tile_r0_c1.terrane").exists());
    let combined = dir.path().join("combined.terrane");
    let c = tool_json(
        "terrane_tile_combine",
        json!({"input_dir": tiles, "output": combined}),
    );
    assert_eq!(c["width"], 64);
    assert_eq!(c["height"], 64);
    assert_eq!(c["tile_count"], 4);
    assert_eq!(c["has_maps"], false);
    let info = tool_json("terrane_info", json!({"input": combined}));
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["width"], 64);
    assert_eq!(info["meta"]["name"], "mcp tiles");

    let split = dir.path().join("split");
    let s = tool_json(
        "terrane_tile_split",
        json!({"input": combined, "out_dir": split, "cols": 4, "rows": 2, "prefix": "p"}),
    );
    assert_eq!(s["tile_count"], 8);
    assert_eq!(s["tile_width"], 16);
    assert_eq!(s["tile_height"], 32);
    assert!(split.join("p_r1_c3.terrane").exists());
    let rejoined = dir.path().join("rejoined.terrane");
    tool_json(
        "terrane_tile_combine",
        json!({"input_dir": split, "output": rejoined}),
    );
    let info2 = tool_json("terrane_info", json!({"input": rejoined}));
    assert_eq!(info2["width"], 64);
    assert_eq!(info2["height"], 64);
    // Non-divisible split fails with a clear message.
    let result = tool_call(
        "terrane_tile_split",
        json!({"input": combined, "out_dir": dir.path().join("bad"), "cols": 3, "rows": 2}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("does not divide evenly"));
    // Bad layout fails too.
    let result = tool_call(
        "terrane_tile_build",
        json!({"out_dir": dir.path().join("bad2"), "cols": 9, "rows": 1, "tile_width": 1024, "tile_height": 1024}),
    );
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("too large"));
}

#[test]
fn tile_render_tool_resumes_and_writes_mosaic_when_gpu_available() {
    if !gpu_available() {
        eprintln!("skipping GPU test: no Vulkan adapter");
        return;
    }
    let dir = tempdir().unwrap();
    let tiles = dir.path().join("tiles");
    tool_json(
        "terrane_tile_build",
        json!({"out_dir": tiles, "cols": 2, "rows": 2, "tile_width": 16, "tile_height": 16, "seed": 2, "frequency": 2.0, "octaves": 4}),
    );
    let renders = dir.path().join("renders");
    let mosaic = dir.path().join("mosaic.png");
    let v = tool_json(
        "terrane_tile_render",
        json!({
            "input_dir": tiles, "out_dir": renders, "width": 64, "height": 40,
            "mode": "shaded", "jobs": 1, "mosaic": mosaic
        }),
    );
    assert_eq!(v["rendered"], 4);
    assert_eq!(v["skipped"], 0);
    assert_eq!(v["failed"], 0);
    assert_eq!(v["tiles"].as_array().unwrap().len(), 4);
    assert_eq!(v["tiles"][0]["status"], "rendered");
    assert!(renders.join("render-manifest.json").exists());
    assert!(renders.join("tile_r1_c0.png").exists());
    assert!(mosaic.exists());
    let png = std::fs::read(&mosaic).unwrap();
    assert_eq!(&png[..4], &[137, 80, 78, 71]);
    // Resume skips existing tiles.
    let v2 = tool_json(
        "terrane_tile_render",
        json!({"input_dir": tiles, "out_dir": renders, "width": 64, "height": 40, "mode": "shaded"}),
    );
    assert_eq!(v2["rendered"], 0);
    assert_eq!(v2["skipped"], 4);
    assert_eq!(v2["failed"], 0);
    // Result includes the mosaic PNG as image content when mosaic is requested.
    let result = tool_call(
        "terrane_tile_render",
        json!({"input_dir": tiles, "out_dir": renders, "width": 64, "height": 40, "mode": "shaded", "mosaic": mosaic}),
    );
    assert_eq!(result["isError"], false);
    assert!(result["content"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["type"] == "image" && c["mimeType"] == "image/png"));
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
fn process_tool_runs_all_operators_and_rejects_bad_operator() {
    let dir = tempdir().unwrap();
    let base = dir.path().join("base.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": base, "generator": "fbm", "size": 32, "seed": 5}),
    );
    for op in ["fluvial", "coastal", "wind", "glacial", "snow", "debris"] {
        let out = dir.path().join(format!("{op}.terrane"));
        let v = tool_json(
            "terrane_process",
            json!({"input": base, "output": out, "operator": op, "iterations": 3}),
        );
        assert_eq!(v["process"]["operator"], op, "{op}: {v}");
        assert_eq!(v["has_erosion_maps"], true);
        assert!(out.exists());
        let info = tool_json("terrane_info", json!({"input": out}));
        assert_eq!(info["format_version"], 7);
    }
    let bad = tool_call(
        "terrane_process",
        json!({"input": base, "output": dir.path().join("bad.terrane"), "operator": "lava"}),
    );
    assert_eq!(bad["isError"], true);
    assert!(bad["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("unknown process operator"));
}

#[test]
fn plugin_tools_list_validate_run_and_reject_hostile_modules() {
    let dir = tempdir().unwrap();
    let root = repo_root();
    let plugin_dir = root.join("examples/plugins");
    let plugin = plugin_dir.join("terrain_terrace.wasm");
    let list = tool_json("terrane_plugin_list", json!({"dir": plugin_dir}));
    assert!(list["count"].as_u64().unwrap() >= 1);
    assert!(list["valid"].as_u64().unwrap() >= 1);
    assert!(list["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["name"] == "terrain_terrace" && p["valid"] == true));
    let info = tool_json("terrane_plugin_validate", json!({"plugin": plugin}));
    assert_eq!(info["valid"], true);
    assert_eq!(info["abi_version"], 1);
    let base = dir.path().join("base.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": base, "generator": "fbm", "size": 32, "seed": 2}),
    );
    let out = dir.path().join("plugged.terrane");
    let v = tool_json(
        "terrane_plugin_run",
        json!({"plugin": plugin, "input": base, "output": out, "strength": 0.5, "frequency": 0.1}),
    );
    assert_eq!(v["plugin"]["plugin"], "terrain_terrace");
    assert!(v["plugin"]["fuel_used"].as_u64().unwrap() > 0);
    let info = tool_json("terrane_info", json!({"input": out}));
    assert_eq!(info["format_version"], 7);
    let missing = dir.path().join("missing.wat");
    std::fs::write(
        &missing,
        "(module (func (export \"terrane_abi_version\") (result i32) i32.const 1))",
    )
    .unwrap();
    let bad = tool_call("terrane_plugin_validate", json!({"plugin": missing}));
    assert_eq!(bad["isError"], true);
    assert!(bad["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("plugin rejected"));
    let hostile = dir.path().join("hostile.wat");
    std::fs::write(&hostile, "(module (memory (export \"memory\") 1) (func (export \"terrane_abi_version\") (result i32) i32.const 1) (func (export \"terrane_apply\") (param i32 i32 i64 f32 f32 f32 f32) (result i32) (loop $l (br $l)) i32.const 0))").unwrap();
    let trapped = tool_call(
        "terrane_plugin_run",
        json!({"plugin": hostile, "input": base, "output": dir.path().join("hostile.terrane")}),
    );
    assert_eq!(trapped["isError"], true);
    let err = trapped["content"][0]["text"].as_str().unwrap();
    assert!(
        err.contains("plugin trapped") || err.contains("fuel"),
        "error: {err}"
    );
    assert!(!dir.path().join("hostile.terrane").exists());
}

#[test]
fn migrate_tool_upgrades_legacy_fixture_and_info_reports_schema() {
    let dir = tempdir().unwrap();
    let src =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../terrane-core/tests/fixtures/v4.terrane");
    let copy = dir.path().join("legacy-v4.terrane");
    std::fs::copy(&src, &copy).unwrap();
    let before = tool_json("terrane_info", json!({"input": copy}));
    assert_eq!(before["format_version"], 4);
    assert!(before["schema_version"].is_null());
    assert_eq!(before["masks"], json!(["ridge"]));

    let out = dir.path().join("migrated-v4.terrane");
    let report = tool_json("terrane_migrate", json!({"input": copy, "output": out}));
    assert_eq!(report["migration"]["from_version"], 4);
    assert!(report["migration"]["from_schema"].is_null());
    assert_eq!(report["migration"]["to_version"], 7);
    assert_eq!(report["migration"]["to_schema"], 2);
    assert_eq!(report["migration"]["migrated"], true);
    let after = tool_json("terrane_info", json!({"input": out}));
    assert_eq!(after["format_version"], 7);
    assert_eq!(after["schema_version"], 2);
    assert_eq!(after["width"], before["width"]);
    assert_eq!(after["masks"], before["masks"]);
    assert_eq!(after["graph"], before["graph"]);

    // In-place migration keeps the input path and a second run reports a no-op.
    let in_place = tool_json("terrane_migrate", json!({"input": out}));
    assert_eq!(in_place["migration"]["migrated"], false);
    assert_eq!(in_place["migration"]["from_schema"], 2);
    let again = tool_json("terrane_info", json!({"input": out}));
    assert_eq!(again["schema_version"], 2);

    // Validation errors surface as tool errors with the format message.
    let bad = dir.path().join("bad.terrane");
    std::fs::write(&bad, b"not a terrane file").unwrap();
    let err = tool_call("terrane_migrate", json!({"input": bad}));
    assert_eq!(err["isError"], true);
    assert!(err["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("bad magic"));
}

fn mcp_cube_stl(size: f32) -> Vec<u8> {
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
fn protect_mask_and_protected_erosion_via_tools() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 48, "seed": 6}),
    );
    let err = tool_call(
        "terrane_erode",
        json!({"input": input, "output": dir.path().join("bad.terrane"), "droplets": 100, "protect": true}),
    );
    assert_eq!(err["isError"], true);
    assert!(err["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("river or road"));

    let carved = dir.path().join("carved.terrane");
    std::fs::copy(&input, &carved).unwrap();
    let road = tool_json(
        "terrane_road_carve",
        json!({"input": carved, "name": "trail", "points": "0.1,0.5;0.9,0.5", "width": 150.0}),
    );
    assert_eq!(road["road"], "trail");
    let generated = tool_json(
        "terrane_mask_generate",
        json!({"in": carved, "name": "guard", "type": "protect", "margin_m": 4.0, "feather_m": 10.0}),
    );
    assert_eq!(generated["type"], "protect");
    let project = terrane_core::format::load_project(&carved).unwrap();
    let guard = project
        .masks
        .iter()
        .find(|m| m.name == "guard")
        .unwrap()
        .clone();
    assert_eq!(guard.data[24 * 48 + 24], 1.0);
    assert_eq!(guard.data[0], 0.0);
    let before = project.heightfield.data.clone();

    let eroded = dir.path().join("eroded.terrane");
    let v = tool_json(
        "terrane_erode",
        json!({"input": carved, "output": eroded, "droplets": 3000, "max_steps": 25, "brush_radius": 1.5, "wave_size": 64, "protect": true, "protect_margin_m": 4.0, "protect_feather_m": 10.0}),
    );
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
    let v = tool_json(
        "terrane_thermal",
        json!({"input": carved, "output": thermal, "iterations": 10, "protect": true}),
    );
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

    let processed = dir.path().join("process.terrane");
    let v = tool_json(
        "terrane_process",
        json!({"input": carved, "output": processed, "operator": "fluvial", "iterations": 3, "protect": true}),
    );
    assert_eq!(v["protect"], true);
    let bad = tool_call(
        "terrane_mask_generate",
        json!({"in": carved, "name": "bad", "type": "protect", "margin_m": -5.0}),
    );
    assert_eq!(bad["isError"], true);
}

#[test]
fn normal_map_tools_generate_and_export_with_strength() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 48, "seed": 3}),
    );
    let out_dir = dir.path().join("maps");
    let v = tool_json(
        "terrane_maps",
        json!({"input": input, "out_dir": out_dir, "maps": ["normal"], "normal_strength": 2.5}),
    );
    let files = v["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    let normal = out_dir.join("normal.png");
    assert!(normal.exists());
    let strong = std::fs::read(&normal).unwrap();
    let flat_dir = dir.path().join("maps-flat");
    tool_json(
        "terrane_maps",
        json!({"input": input, "out_dir": flat_dir, "maps": ["normal"], "normal_strength": 0.0}),
    );
    assert_ne!(strong, std::fs::read(flat_dir.join("normal.png")).unwrap());

    let exp = dir.path().join("normal-export.png");
    let v = tool_json(
        "terrane_export",
        json!({"input": input, "output": exp, "format": "png8", "map": "normal", "normal_strength": 1.5}),
    );
    assert_eq!(v["map"], "normal");
    assert!(exp.exists());
    let exr = dir.path().join("normal.exr");
    let v = tool_json(
        "terrane_export",
        json!({"input": input, "output": exr, "format": "exr16", "map": "normal"}),
    );
    assert_eq!(v["map"], "normal");
    assert_eq!(v["channels"], 3);
    let bad = tool_call(
        "terrane_maps",
        json!({"input": input, "out_dir": dir.path().join("bad"), "maps": ["normal"], "normal_strength": 99.0}),
    );
    assert_eq!(bad["isError"], true);
}

#[test]
fn object_add_imports_stl_via_tool() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 48, "seed": 5}),
    );
    let stl = dir.path().join("monument.stl");
    std::fs::write(&stl, mcp_cube_stl(4.0)).unwrap();
    let v = tool_json(
        "terrane_object_add",
        json!({"input": input, "name": "monument", "kind": "stl", "stl_path": stl, "position": [0.5, 0.5]}),
    );
    assert_eq!(v["object"]["kind"]["type"], "stl");
    assert_eq!(v["object"]["vertices"], 8);
    assert_eq!(v["object"]["triangles"], 12);
    assert_eq!(v["object_count"], 1);
    let info = tool_json("terrane_info", json!({"input": input}));
    assert_eq!(info["objects"][0]["kind"]["type"], "stl");

    let err = tool_call(
        "terrane_object_add",
        json!({"input": input, "name": "missing", "kind": "stl", "position": [0.5, 0.5]}),
    );
    assert_eq!(err["isError"], true);
    assert!(
        err["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("stl_path"),
        "{err}"
    );
    let corrupt = dir.path().join("bad.stl");
    std::fs::write(&corrupt, b"solid x\nendsolid x\n").unwrap();
    let err = tool_call(
        "terrane_object_add",
        json!({"input": input, "name": "bad", "kind": "stl", "position": [0.5, 0.5], "stl_path": corrupt}),
    );
    assert_eq!(err["isError"], true);
    assert!(
        err["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("no facets"),
        "{err}"
    );
}

#[test]
fn object_duplicate_transform_args_and_csg_tools() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("csg.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 32, "seed": 5}),
    );

    let a = tool_json(
        "terrane_object_add",
        json!({"input": input, "name": "block", "kind": "box", "position": [0.45, 0.5],
               "width": 700.0, "depth": 700.0, "height": 400.0, "snap_to_terrain": false,
               "offset": 80.0}),
    );
    assert_eq!(a["object"]["rotation_x_deg"], 0.0);
    assert_eq!(a["object"]["scale_z"], 1.0);

    let moved = tool_json(
        "terrane_object_move",
        json!({"input": input, "name": "block", "rotation_x": 12.0, "rotation_z": -8.0,
               "scale_x": 1.1, "scale_y": 0.9, "scale_z": 1.2}),
    );
    assert_eq!(moved["object"]["rotation_x_deg"], 12.0);
    assert_eq!(moved["object"]["rotation_z_deg"], -8.0);
    assert!((moved["object"]["scale_x"].as_f64().unwrap() - 1.1).abs() < 1e-5);
    assert!((moved["object"]["scale_y"].as_f64().unwrap() - 0.9).abs() < 1e-5);
    assert!((moved["object"]["scale_z"].as_f64().unwrap() - 1.2).abs() < 1e-5);

    let dup = tool_json(
        "terrane_object_duplicate",
        json!({"input": input, "name": "block"}),
    );
    assert_eq!(dup["source"], "block");
    assert_eq!(dup["object"]["name"], "block_copy");
    assert_eq!(dup["object"]["rotation_x_deg"], 12.0);
    assert_eq!(dup["object_count"], 2);
    let dup2 = tool_json(
        "terrane_object_duplicate",
        json!({"input": input, "name": "block"}),
    );
    assert_eq!(dup2["object"]["name"], "block_copy2");
    assert_eq!(dup2["object_count"], 3);

    tool_json(
        "terrane_object_move",
        json!({"input": input, "name": "block_copy", "position": [0.6, 0.5], "rotation": 20.0}),
    );

    let union = tool_json(
        "terrane_object_csg",
        json!({"input": input, "op": "union", "a": "block", "b": "block_copy", "name": "merged"}),
    );
    assert_eq!(union["op"], "union");
    assert_eq!(union["target"], "object");
    assert_eq!(union["result"]["name"], "merged");
    assert_eq!(union["result"]["kind"]["type"], "obj");
    assert!(union["result"]["kind"]["triangles"].as_u64().unwrap() > 12);
    assert_eq!(union["object_count"], 4);

    let intersect = tool_json(
        "terrane_object_csg",
        json!({"input": input, "op": "intersect", "a": "block", "b": "block_copy"}),
    );
    assert_eq!(intersect["target"], "object");
    assert_eq!(intersect["result"]["name"], "block_intersect_block_copy");
    assert_eq!(intersect["object_count"], 5);

    let first = tool_json(
        "terrane_object_csg",
        json!({"input": input, "op": "subtract", "a": "block", "b": "terrain"}),
    );
    assert_eq!(first["target"], "terrain");
    assert_eq!(first["op"], "subtract");
    assert!(first["report"]["covered_cells"].as_u64().unwrap() > 0);
    assert!(first["report"]["changed_cells"].as_u64().unwrap() > 0);
    assert!(first["report"]["max_delta_m"].as_f64().unwrap() > 0.0);
    assert_eq!(first["object_count"], 5);
    let second = tool_json(
        "terrane_object_csg",
        json!({"input": input, "op": "subtract", "a": "block", "b": "terrain"}),
    );
    assert!(second["report"]["covered_cells"].as_u64().unwrap() > 0);
    assert_eq!(second["report"]["changed_cells"], 0);

    for (args, needle) in [
        (
            json!({"input": input, "op": "explode", "a": "block", "b": "terrain"}),
            "unknown CSG op",
        ),
        (
            json!({"input": input, "op": "union", "a": "block", "b": "missing"}),
            "not found",
        ),
        (
            json!({"input": input, "op": "union", "a": "block", "b": "block_copy", "name": "merged"}),
            "already exists",
        ),
    ] {
        let r = tool_call("terrane_object_csg", args);
        assert_eq!(r["isError"], true, "expected error: {r}");
        let text = r["content"][0]["text"].as_str().unwrap();
        assert!(text.contains(needle), "expected '{needle}' in '{text}'");
    }
}

#[test]
fn material_tools_add_list_move_mute_texture_auto_paint_and_export() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("materials.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": project, "size": 48, "seed": 11}),
    );
    // Add five material layers.
    let mut index = 0;
    for name in ["grass", "rock", "sand", "snow", "dirt"] {
        let v = tool_json("terrane_material_add", json!({"in": project, "name": name}));
        assert_eq!(v["index"], index);
        assert_eq!(v["count"], index + 1);
        index += 1;
    }
    assert_eq!(index, 5);
    let listed = tool_json("terrane_material_list", json!({"in": project}));
    assert_eq!(listed["count"], 5);
    let layers = listed["layers"].as_array().unwrap();
    assert_eq!(layers.len(), 5);
    assert_eq!(layers[1]["name"], "rock");
    assert_eq!(layers[1]["colour"], json!([196, 176, 132]));
    assert!(layers[0]["weight"]["mean"].as_f64().unwrap() > 0.0);

    // Textures on the grass layer.
    let albedo_png = dir.path().join("grass-colour.png");
    let roughness_png = dir.path().join("grass-rough.png");
    let normal_png = dir.path().join("grass-normal.png");
    make_png(&albedo_png, 8, 8, [90, 150, 70]);
    make_png(&roughness_png, 8, 8, [170, 170, 170]);
    make_png(&normal_png, 8, 8, [140, 128, 250]);
    for (name, png, kind) in [
        ("grass-colour", &albedo_png, "albedo"),
        ("grass-rough", &roughness_png, "roughness"),
        ("grass-normal", &normal_png, "normal"),
    ] {
        tool_json(
            "terrane_texture_import",
            json!({"project": project, "png": png, "name": name, "kind": kind}),
        );
    }
    let v = tool_json(
        "terrane_material_texture",
        json!({"in": project, "name": "grass", "kind": "albedo", "texture": "grass-colour"}),
    );
    assert_eq!(v["layer"]["colour_texture"], "grass-colour");
    let v = tool_json(
        "terrane_material_texture",
        json!({"in": project, "name": "grass", "kind": "roughness", "texture": "grass-rough"}),
    );
    assert_eq!(v["layer"]["roughness_texture"], "grass-rough");
    let v = tool_json(
        "terrane_material_texture",
        json!({"in": project, "name": "grass", "kind": "normal", "texture": "grass-normal"}),
    );
    assert_eq!(v["layer"]["normal_texture"], "grass-normal");
    // Wrong texture kind is rejected and null clears a texture.
    let bad = tool_call(
        "terrane_material_texture",
        json!({"in": project, "name": "grass", "kind": "albedo", "texture": "grass-rough"}),
    );
    assert_eq!(bad["isError"], true);
    assert!(bad["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("expected"));
    let v = tool_json(
        "terrane_material_texture",
        json!({"in": project, "name": "grass", "kind": "normal", "texture": null}),
    );
    assert!(v["layer"]["normal_texture"].is_null());

    // Mute dirt, then automatic weights: dirt stays at zero, grass/rock/snow vary.
    let v = tool_json(
        "terrane_material_mute",
        json!({"in": project, "name": "dirt", "muted": true}),
    );
    assert_eq!(v["layer"]["muted"], true);
    let auto = tool_json("terrane_material_auto", json!({"in": project}));
    assert_eq!(auto["auto_weights"], true);
    let stats = auto["splat"]["stats"].as_array().unwrap();
    assert_eq!(stats.len(), 5);
    assert_eq!(stats[4]["material"], "dirt");
    assert_eq!(stats[4]["mean"].as_f64().unwrap(), 0.0);
    assert!(stats[0]["mean"].as_f64().unwrap() > 0.0);
    assert!(stats[1]["mean"].as_f64().unwrap() > 0.0);
    assert!(stats[3]["mean"].as_f64().unwrap() > 0.0);

    // Reorder: move dirt to the front, reject out-of-range moves.
    let moved = tool_json(
        "terrane_material_move",
        json!({"in": project, "name": "dirt", "to": 0}),
    );
    assert_eq!(moved["from"], 4);
    assert_eq!(moved["to"], 0);
    assert_eq!(moved["materials"][0], "dirt");
    let bad = tool_call(
        "terrane_material_move",
        json!({"in": project, "name": "dirt", "to": 9}),
    );
    assert_eq!(bad["isError"], true);

    // Paint rock strongly at the centre after moving it back to index 1.
    tool_json(
        "terrane_material_move",
        json!({"in": project, "name": "dirt", "to": 4}),
    );
    let painted = tool_json(
        "terrane_material_paint",
        json!({"in": project, "material": "rock", "x": 0.5, "y": 0.5, "radius": 0.2, "strength": 1.0}),
    );
    assert!(painted["splat"]["stats"][1]["max"].as_f64().unwrap() > 0.9);

    // Export all material deliverables.
    let out_dir = dir.path().join("mat-out");
    let exported = tool_json(
        "terrane_material_export",
        json!({"in": project, "out_dir": out_dir, "prefix": "mat"}),
    );
    let files = exported["files"].as_array().unwrap();
    // 5 weight maps + preview + 2 packed maps + albedo + roughness + normal.
    assert_eq!(files.len(), 11);
    assert_eq!(exported["weights"].as_array().unwrap().len(), 5);
    assert_eq!(exported["packed"].as_array().unwrap().len(), 2);
    assert!(exported["preview"]
        .as_str()
        .unwrap()
        .ends_with("mat-preview.png"));
    assert!(exported["albedo"]
        .as_str()
        .unwrap()
        .ends_with("mat-albedo.png"));
    assert!(exported["roughness"]
        .as_str()
        .unwrap()
        .ends_with("mat-roughness.png"));
    assert!(exported["normal"]
        .as_str()
        .unwrap()
        .ends_with("mat-normal.png"));
    for f in files {
        assert!(Path::new(f.as_str().unwrap()).exists(), "missing {f}");
    }
    let (w, h, rgba) =
        terrane_core::maps::load_png_rgba(&dir.path().join("mat-out/mat-packed-0.png")).unwrap();
    assert_eq!((w, h), (48, 48));
    assert_eq!(rgba.len(), 48 * 48 * 4);
    let (_, _, normal) =
        terrane_core::maps::load_png_rgba(&dir.path().join("mat-out/mat-normal.png")).unwrap();
    assert_eq!(normal.len(), 48 * 48 * 4);
    let (_, _, weight) =
        terrane_core::maps::load_png_rgba(&dir.path().join("mat-out/mat-rock.png")).unwrap();
    assert_eq!(weight.len(), 48 * 48 * 4);

    // Remove two layers and reject removing a missing one.
    tool_json(
        "terrane_material_remove",
        json!({"in": project, "name": "dirt"}),
    );
    tool_json(
        "terrane_material_remove",
        json!({"in": project, "name": "sand"}),
    );
    let listed = tool_json("terrane_material_list", json!({"in": project}));
    assert_eq!(listed["count"], 3);
    let bad = tool_call(
        "terrane_material_remove",
        json!({"in": project, "name": "missing"}),
    );
    assert_eq!(bad["isError"], true);
}

#[test]
fn pads_river_path_profiles_and_carve_protection_via_tools() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("protect.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": project, "size": 64, "seed": 3}),
    );
    let added = tool_json(
        "terrane_pad_add",
        json!({"in": project, "name": "pad", "x": 0.5, "y": 0.5, "radius_m": 300.0, "falloff_m": 80.0, "height_m": 520.0}),
    );
    assert!(added["changed_cells"].as_u64().unwrap() > 0);
    assert_eq!(added["pad_count"], 1);
    assert_eq!(added["pad"]["height_m"], 520.0);
    let listed = tool_json("terrane_pad_list", json!({"in": project}));
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["pads"][0]["name"], "pad");

    // The heightfield inside the flat radius is flat at the target height.
    let before = terrane_core::format::load_project(&project).unwrap();
    let world = before.heightfield.meta.world_size_m;
    let hs = before.heightfield.meta.height_scale_m;
    let centre_height = before.heightfield.get(32, 32) * hs;
    assert!(
        (centre_height - 520.0).abs() < 1.0,
        "pad height {centre_height}"
    );
    assert!((before.heightfield.get(31, 33) - before.heightfield.get(32, 32)).abs() < 1e-4);

    // A road carved straight through the pad must not move any cell inside it.
    tool_json(
        "terrane_road_carve",
        json!({"in": project, "name": "cross", "points": "0.1,0.5;0.9,0.5", "width": 50.0, "mode": "cut"}),
    );
    let after_road = terrane_core::format::load_project(&project).unwrap();
    let cells = after_road.heightfield.width;
    let cell_m = world / (cells - 1) as f32;
    let mut checked = 0;
    for y in 0..cells {
        for x in 0..cells {
            let dx = x as f32 * cell_m - 0.5 * world;
            let dy = y as f32 * cell_m - 0.5 * world;
            if (dx * dx + dy * dy).sqrt() <= 250.0 {
                let i = y * cells + x;
                assert_eq!(
                    after_road.heightfield.data[i], before.heightfield.data[i],
                    "pad cell ({x},{y}) changed by protected road carve"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0);

    // Import a river path from a JSON file with per-point width and depth profiles.
    let path_file = dir.path().join("river.json");
    std::fs::write(&path_file, r#"[[0.15, 0.2], [0.5, 0.35], [0.85, 0.25]]"#).unwrap();
    let river = tool_json(
        "terrane_river_carve",
        json!({
            "input": project, "name": "r",
            "path_file": path_file,
            "width": 60.0, "depth": 12.0,
            "width_profile": [30.0, 70.0, 40.0],
            "depth_profile": [6.0, 16.0, 8.0],
        }),
    );
    assert_eq!(river["protection"]["enabled"], true);
    let stored = terrane_core::format::load_project(&project).unwrap();
    assert_eq!(stored.rivers.len(), 1);
    assert_eq!(stored.rivers[0].width_profile, vec![30.0, 70.0, 40.0]);
    assert_eq!(stored.rivers[0].depth_profile, vec![6.0, 16.0, 8.0]);
    assert!(river["report"]["carved_cells"].as_u64().unwrap() > 0);

    // A painted protect mask blocks carving through it.
    let painted = tool_json(
        "terrane_mask_paint",
        json!({"in": project, "name": "protect", "x": 0.5079365, "y": 0.7619048, "radius": 0.12, "strength": 1.0, "mode": "max"}),
    );
    assert_eq!(painted["name"], "protect");
    let before_river = terrane_core::format::load_project(&project).unwrap();
    let protect_layer = before_river
        .masks
        .iter()
        .find(|m| m.name == "protect")
        .unwrap();
    let max_cell = protect_layer
        .data
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap())
        .map(|(i, _)| i)
        .unwrap();
    assert!(protect_layer.data[max_cell] > 0.95);
    tool_json(
        "terrane_river_carve",
        json!({"input": project, "name": "r2", "points": "0.2,0.7619048;0.8,0.7619048", "width": 140.0, "depth": 200.0}),
    );
    let after_river = terrane_core::format::load_project(&project).unwrap();
    assert_eq!(
        after_river.heightfield.data[max_cell], before_river.heightfield.data[max_cell],
        "painted protect cell changed by carve"
    );
    // no_protect disables the guard.
    let before_free = terrane_core::format::load_project(&project).unwrap();
    tool_json(
        "terrane_river_carve",
        json!({"input": project, "name": "r3", "points": "0.2,0.7619048;0.8,0.7619048", "width": 140.0, "depth": 200.0, "no_protect": true}),
    );
    let after_free = terrane_core::format::load_project(&project).unwrap();
    assert_ne!(
        after_free.heightfield.data[max_cell], before_free.heightfield.data[max_cell],
        "no_protect carve should cut the painted cell"
    );

    let removed = tool_json("terrane_pad_remove", json!({"in": project, "name": "pad"}));
    assert_eq!(removed["pad_count"], 0);
    let bad = tool_call("terrane_pad_remove", json!({"in": project, "name": "pad"}));
    assert_eq!(bad["isError"], true);
}

#[test]
fn maps_and_export_16bit_sediment_and_flow_pngs() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    let eroded = dir.path().join("eroded.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 32, "seed": 9}),
    );
    tool_json(
        "terrane_erode",
        json!({"input": input, "output": eroded, "droplets": 600, "max_steps": 20, "wave_size": 64}),
    );
    let out16 = dir.path().join("maps16");
    let v = tool_json(
        "terrane_maps",
        json!({"input": eroded, "out_dir": out16, "maps": ["flow", "sediment", "erosion"], "bits": 16, "grey": true}),
    );
    assert_eq!(v["bits"], 16);
    let files = v["files"].as_array().unwrap();
    assert_eq!(files.len(), 3);
    for name in ["flow.png", "sediment.png", "erosion.png"] {
        let bytes = std::fs::read(out16.join(name)).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        // IHDR: bit depth at byte 24, colour type at byte 25.
        assert_eq!(bytes[24], 16, "{name} bit depth");
        assert_eq!(bytes[25], 0, "{name} grayscale");
    }
    let bad = tool_call(
        "terrane_maps",
        json!({"input": eroded, "out_dir": out16, "maps": ["colour"], "bits": 16}),
    );
    assert_eq!(bad["isError"], true);
    let bad = tool_call(
        "terrane_maps",
        json!({"input": eroded, "out_dir": out16, "bits": 12}),
    );
    assert_eq!(bad["isError"], true);

    let flow16 = dir.path().join("flow16.png");
    let v = tool_json(
        "terrane_export",
        json!({"input": eroded, "output": flow16, "format": "png16", "map": "flow"}),
    );
    assert_eq!(v["map"], "flow");
    assert_eq!(std::fs::read(&flow16).unwrap()[24], 16);
    let sediment16 = dir.path().join("sediment16.png");
    let v = tool_json(
        "terrane_export",
        json!({"input": eroded, "output": sediment16, "format": "png16", "map": "sediment"}),
    );
    assert_eq!(v["map"], "sediment");
    assert_eq!(std::fs::read(&sediment16).unwrap()[24], 16);
    let sediment8 = dir.path().join("sediment8.png");
    let v = tool_json(
        "terrane_export",
        json!({"input": eroded, "output": sediment8, "format": "png8", "map": "sediment", "grey": true}),
    );
    assert_eq!(v["map"], "sediment");
    assert_eq!(std::fs::read(&sediment8).unwrap()[24], 8);
    assert!(flow16.exists() && sediment16.exists() && sediment8.exists());

    let info = tool_json("terrane_info", json!({"input": eroded}));
    assert_eq!(info["maps"]["sediment"], true);
    assert_eq!(info["maps"]["flow"], true);
    assert_eq!(info["materials"].as_array().unwrap().len(), 0);
    assert_eq!(info["pads"].as_array().unwrap().len(), 0);
    assert_eq!(info["format_version"], 7);
    assert_eq!(info["schema_version"], 2);
}

#[test]
fn gltf_and_glb_export_scene_and_object_import_tools() {
    let dir = tempdir().unwrap();
    let project = dir.path().join("scene.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": project, "size": 48, "seed": 6}),
    );
    tool_json(
        "terrane_object_add",
        json!({"input": project, "name": "block", "kind": "box", "position": "0.5,0.5", "width": 30.0, "depth": 20.0, "height": 25.0}),
    );
    // Add two material layers so the export embeds splat weight and packed maps.
    tool_json(
        "terrane_material_add",
        json!({"in": project, "name": "grass"}),
    );
    tool_json(
        "terrane_material_add",
        json!({"in": project, "name": "rock"}),
    );
    tool_json("terrane_material_auto", json!({"in": project}));

    let glb = dir.path().join("scene.glb");
    let v = tool_json(
        "terrane_export",
        json!({"input": project, "output": glb, "format": "glb", "stride": 1}),
    );
    assert_eq!(v["format"], "glb");
    assert_eq!(v["objects"], 1);
    assert_eq!(v["splat_layers"], 2);
    // 2 weight maps + 1 packed map + albedo + roughness + normal.
    assert_eq!(v["images"], 6);
    assert_eq!(v["materials"], 2);
    assert!(v["terrain_vertices"].as_u64().unwrap() >= 48 * 48);
    assert_eq!(v["terrain_triangles"], 47 * 47 * 2);
    let bytes = std::fs::read(&glb).unwrap();
    assert_eq!(&bytes[..4], b"glTF");
    assert_eq!(bytes.len() as u64, v["bytes"].as_u64().unwrap());

    let gltf = dir.path().join("scene.gltf");
    let v = tool_json(
        "terrane_export",
        json!({"input": project, "output": gltf, "format": "gltf", "stride": 2}),
    );
    assert_eq!(v["format"], "gltf");
    assert_eq!(v["objects"], 1);
    let doc: Value = serde_json::from_slice(&std::fs::read(&gltf).unwrap()).unwrap();
    assert_eq!(doc["asset"]["version"], "2.0");
    let images: Vec<&str> = doc["images"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    for expected in [
        "terrain-albedo",
        "terrain-roughness",
        "terrain-normal",
        "splat-grass",
        "splat-rock",
        "splat-packed-0",
    ] {
        assert!(
            images.contains(&expected),
            "missing image {expected} in {images:?}"
        );
    }
    assert_eq!(doc["materials"][0]["name"], "terrain");
    assert!(doc["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"].is_object());
    assert!(doc["materials"][0]["normalTexture"].is_object());
    let splat = doc["materials"][0]["extras"]["terrane"]["splat"]
        .as_array()
        .unwrap();
    assert_eq!(splat.len(), 2);
    assert_eq!(splat[0]["material"], "grass");
    assert!(doc["meshes"].as_array().unwrap().len() >= 2);
    assert!(doc["buffers"][0]["uri"]
        .as_str()
        .unwrap()
        .starts_with("data:application/octet-stream;base64,"));

    // Import the exported GLB back as a mesh object placed against the terrain.
    let added = tool_json(
        "terrane_object_add",
        json!({"input": project, "name": "imported", "kind": "gltf", "gltf_path": glb, "position": "0.3,0.7"}),
    );
    assert_eq!(added["object"]["kind"]["type"], "gltf");
    assert_eq!(added["object"]["triangles"], 12 + 47 * 47 * 2);
    assert_eq!(added["object_count"], 2);
    let listed = tool_json("terrane_object_list", json!({"input": project}));
    assert_eq!(listed["count"], 2);
    assert_eq!(listed["objects"][1]["kind"]["type"], "gltf");
    let bad = tool_call(
        "terrane_object_add",
        json!({"input": project, "name": "missing", "kind": "gltf", "gltf_path": dir.path().join("nope.glb"), "position": "0.5,0.5"}),
    );
    assert_eq!(bad["isError"], true);
    let bad_json = dir.path().join("bad.gltf");
    std::fs::write(&bad_json, r#"{"asset": {"version": "2.0"}, "meshes": []}"#).unwrap();
    let bad = tool_call(
        "terrane_object_add",
        json!({"input": project, "name": "bad", "kind": "gltf", "gltf_path": bad_json, "position": "0.5,0.5"}),
    );
    assert_eq!(bad["isError"], true);
    assert!(bad["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("no triangle"));
}

#[test]
fn export_png16_and_exr16_height_and_erosion_via_mcp() {
    let dir = tempdir().unwrap();
    let input = dir.path().join("in.terrane");
    tool_json(
        "terrane_generate",
        json!({"out": input, "size": 32, "seed": 7}),
    );
    let eroded = dir.path().join("eroded.terrane");
    tool_json(
        "terrane_erode",
        json!({"input": input, "output": eroded, "droplets": 2000}),
    );
    for format in ["png16", "exr16"] {
        for map in ["height", "erosion"] {
            let ext = if format == "png16" { "png" } else { "exr" };
            let out = dir.path().join(format!("{map}.{ext}"));
            let v = tool_json(
                "terrane_export",
                json!({"input": eroded, "output": out, "format": format, "map": map}),
            );
            assert_eq!(v["map"], map, "{format} {map}");
            assert!(v["bytes"].as_u64().unwrap() > 100, "{format} {map}");
            let bytes = std::fs::read(&out).unwrap();
            if format == "png16" {
                assert_eq!(
                    &bytes[0..8],
                    &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
                );
                assert_eq!(bytes[24], 16, "bit depth ({map})");
                assert_eq!(bytes[25], 0, "grayscale ({map})");
            } else {
                assert_eq!(&bytes[0..4], &[0x76, 0x2f, 0x31, 0x01], "EXR magic ({map})");
            }
        }
    }
}
