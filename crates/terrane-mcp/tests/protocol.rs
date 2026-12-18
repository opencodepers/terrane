use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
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
    assert_eq!(tools.len(), 9);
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
    assert_eq!(v["files"].as_array().unwrap().len(), 3);
    assert_eq!(v["skipped"].as_array().unwrap().len(), 4);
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
fn maps_writes_all_seven_maps_after_erosion() {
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
    assert_eq!(files.len(), 7);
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
    assert_eq!(lines[1]["result"]["tools"].as_array().unwrap().len(), 9);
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
