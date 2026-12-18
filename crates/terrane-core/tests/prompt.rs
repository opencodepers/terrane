use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use terrane_core::prompt::{
    offline_plan, plan_for, validate_local_endpoint, PromptPlan, PROMPT_PLAN_FORMAT,
};
use terrane_core::{format, presets};

fn bits(hf: &terrane_core::Heightfield) -> Vec<u32> {
    hf.data.iter().map(|v| v.to_bits()).collect()
}

fn plan_json(text: &str, seed: Option<u64>) -> PromptPlan {
    let plan = offline_plan(text, seed).unwrap();
    plan.validate().unwrap();
    plan
}

#[test]
fn offline_rules_map_the_example_descriptions() {
    let p = plan_json("snowy mountain ridge with a river valley", None);
    assert_eq!(p.source, "offline");
    assert_eq!(p.preset, "mountain-river");
    assert!(p.disclosure.contains("Offline keyword rules"));
    assert!(p.disclosure.contains("no network"));
    assert_eq!(p.rivers.len(), 1);
    assert!(p.roads.is_empty());
    assert!(p.keywords.iter().any(|k| k == "snowy"));
    assert!(p.keywords.iter().any(|k| k == "river"));
    assert_eq!(p.materials, vec!["grass", "rock", "snow"]);
    assert_eq!(p.meta.seed, 7);

    let p = plan_json("desert dunes", None);
    assert_eq!(p.preset, "desert-dunes");
    assert!(p.rivers.is_empty());
    assert!(p.roads.is_empty());
    assert_eq!(p.materials[0], "sand");
    assert!(p.meta.height_scale_m < 400.0);

    let p = plan_json("coastal cliffs with beach", None);
    assert_eq!(p.preset, "coastal-cliffs");
    assert!(p.materials.iter().any(|m| m == "sand"));
    assert!(p.meta.sea_level_m > 150.0);

    let p = plan_json("rolling hills with a road over the pass", None);
    assert_eq!(p.preset, "rolling-road");
    assert_eq!(p.roads.len(), 1);
    assert_eq!(p.roads[0].name, "road");
    assert!(p.rivers.is_empty());

    let p = plan_json("volcanic crater lake", None);
    assert_eq!(p.preset, "volcanic-crater-lake");
    assert!(p.materials.iter().any(|m| m == "ash"));
    assert!(p.meta.sea_level_m > 150.0);

    let p = plan_json("a deep canyon with a river and a watchtower", None);
    assert_eq!(p.preset, "canyon");
    assert_eq!(p.rivers.len(), 1);
    assert_eq!(p.objects.len(), 1);
    assert_eq!(p.objects[0].name, "watchtower");

    let p = plan_json("a quiet unknown landscape", None);
    assert_eq!(p.preset, "rolling-hills");
    assert_eq!(p.keywords, vec!["fallback:rolling-hills"]);
}

#[test]
fn prompt_presets_are_listed_and_build_deterministically() {
    let listed = presets::list_prompt();
    assert_eq!(listed.len(), presets::PROMPT_PRESET_NAMES.len());
    assert!(listed.iter().any(|p| p.name == "mountain-river"));
    assert!(listed.iter().any(|p| p.name == "volcanic-crater-lake"));
    for name in presets::PROMPT_PRESET_NAMES {
        let a = presets::prompt_preset(name, Some(11)).unwrap();
        let b = presets::prompt_preset(name, Some(11)).unwrap();
        assert_eq!(a.meta, b.meta);
        assert_eq!(a.pipeline, b.pipeline);
        assert_eq!(a.erosion, b.erosion);
        assert_eq!(a.thermal, b.thermal);
        assert!(a.erosion.is_some());
        assert!(a.thermal.is_some());
    }
}

#[test]
fn offline_plan_is_deterministic_and_serializable() {
    let text = "snowy mountain ridge with a river valley and a cabin";
    let a = offline_plan(text, Some(42)).unwrap();
    let b = offline_plan(text, Some(42)).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.format, PROMPT_PLAN_FORMAT);
    assert_eq!(a.seed, 42);
    assert_eq!(a.meta.seed, 42);
    assert_eq!(a.objects.len(), 1);
    let json = serde_json::to_string(&a).unwrap();
    let back: PromptPlan = serde_json::from_str(&json).unwrap();
    assert_eq!(a, back);
    back.validate().unwrap();

    let different = offline_plan(text, Some(43)).unwrap();
    assert_ne!(a.graph, different.graph);
    assert_ne!(a.meta, different.meta);
}

#[test]
fn offline_plan_rejects_empty_text() {
    assert!(offline_plan("   ", None).is_err());
    assert!(offline_plan("", Some(1)).is_err());
}

#[test]
fn apply_builds_project_with_graph_carves_splats_albedo_and_objects() {
    let plan = offline_plan(
        "snowy mountain ridge with a river valley, a road and a watchtower",
        Some(7),
    )
    .unwrap();
    let project = plan.apply(64, 48).unwrap();
    assert_eq!(project.heightfield.width, 64);
    assert_eq!(project.heightfield.height, 48);
    assert_eq!(project.graph.as_ref(), Some(&plan.graph));
    assert_eq!(project.rivers.len(), 1);
    assert_eq!(project.roads.len(), 1);
    assert!(project.masks.iter().any(|m| m.name == "river"));
    assert!(project.masks.iter().any(|m| m.name == "road"));
    let splat = project.splat.as_ref().unwrap();
    assert_eq!(splat.materials, vec!["grass", "rock", "snow"]);
    assert_eq!(splat.weights.len(), 3);
    let cells = 64 * 48;
    for i in 0..cells {
        let sum: f32 = splat.weights.iter().map(|w| w[i]).sum();
        assert!((sum - 1.0).abs() < 1e-4);
    }
    assert_eq!(project.albedo.layers.len(), 3);
    assert_eq!(project.objects.len(), 1);
    assert!(project.heightfield.maps.erosion.len() == cells);

    // Only the graph (no carve) gives different heights.
    let graph_only = plan
        .graph
        .run(64, 48, plan.meta.clone())
        .unwrap()
        .heightfield;
    assert_ne!(bits(&project.heightfield), bits(&graph_only));

    // Applying twice gives bit-identical output.
    let again = plan.apply(64, 48).unwrap();
    assert_eq!(bits(&project.heightfield), bits(&again.heightfield));
    assert_eq!(project.splat, again.splat);
    assert_eq!(project.masks, again.masks);
    assert_eq!(project.albedo, again.albedo);
    assert_eq!(project.objects, again.objects);

    // The result is a valid v5 project that loads back unchanged.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prompt.terrane");
    format::save_project(&path, &project).unwrap();
    let loaded = format::load_project(&path).unwrap();
    assert_eq!(loaded.graph, project.graph);
    assert_eq!(loaded.rivers, project.rivers);
    assert_eq!(loaded.roads, project.roads);
    assert_eq!(loaded.objects, project.objects);
    assert_eq!(loaded.splat, project.splat);
    assert_eq!(bits(&loaded.heightfield), bits(&project.heightfield));
}

#[test]
fn desert_and_volcanic_plans_apply_without_rivers_or_roads() {
    let desert = offline_plan("desert dunes", Some(7))
        .unwrap()
        .apply(48, 48)
        .unwrap();
    assert_eq!(
        desert.splat.as_ref().unwrap().materials,
        vec!["sand", "rock"]
    );
    assert!(desert.rivers.is_empty());
    assert!(desert.roads.is_empty());

    let volcano = offline_plan("volcanic crater lake", Some(7))
        .unwrap()
        .apply(48, 48)
        .unwrap();
    assert_eq!(
        volcano.splat.as_ref().unwrap().materials,
        vec!["ash", "rock", "snow"]
    );
    assert!(volcano.masks.is_empty());
}

#[test]
fn endpoint_validation_allows_only_loopback_http() {
    for ok in [
        "http://localhost:8080/v1/chat/completions",
        "http://127.0.0.1:1234/v1/chat/completions",
        "http://127.0.0.2/v1/chat/completions",
        "http://[::1]:8080/v1/chat/completions",
    ] {
        validate_local_endpoint(ok).unwrap_or_else(|e| panic!("{ok}: {e}"));
    }
    for bad in [
        "https://localhost:8080/v1/chat/completions",
        "http://example.com/v1/chat/completions",
        "http://192.168.1.10:8080/v1/chat/completions",
        "http://0.0.0.0:8080/v1/chat/completions",
        "http://localhost@example.com/v1/chat/completions",
        "http://127.0.0.1.evil.com/v1/chat/completions",
        "",
        "localhost:8080",
    ] {
        assert!(
            validate_local_endpoint(bad).is_err(),
            "{bad} should be rejected"
        );
    }
}

#[test]
fn offline_defaults_do_not_open_any_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let _endpoint_unused = format!("http://127.0.0.1:{port}/v1/chat/completions");

    let plan = offline_plan("snowy mountain ridge with a river valley", None).unwrap();
    assert_eq!(plan.source, "offline");
    // plan_for with no endpoint and offline=false still uses rules only.
    let plan2 = plan_for("desert dunes", None, false, None, None).unwrap();
    assert_eq!(plan2.source, "offline");
    // offline=true forces rules even when an endpoint is supplied.
    let plan3 = plan_for(
        "volcanic crater lake",
        None,
        true,
        Some(&format!("http://127.0.0.1:{port}/v1/chat/completions")),
        Some("mock"),
    )
    .unwrap();
    assert_eq!(plan3.source, "offline");
    thread::sleep(std::time::Duration::from_millis(80));
    match listener.accept() {
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
        other => panic!("unexpected connection on loopback listener: {other:?}"),
    }
}

fn mock_server(reply_content: &'static str) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_http_request(&mut stream);
        let _ = tx.send(request);
        let content = serde_json::json!({
            "id": "mock",
            "object": "chat.completion",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": reply_content}}]
        })
        .to_string();
        write_http_response(&mut stream, 200, "OK", &content);
    });
    (format!("http://127.0.0.1:{port}/v1/chat/completions"), rx)
}

fn read_http_request(stream: &mut TcpStream) -> String {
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

fn write_http_response(stream: &mut TcpStream, status: u16, reason: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).unwrap();
    stream.flush().unwrap();
}

#[test]
fn model_plan_uses_mock_local_server_and_discloses_model() {
    let reply = r#"{"preset":"mountain-river","seed":21,"height_scale_m":1750,"rivers":[{"name":"river","points":[[0.1,0.2],[0.8,0.8]],"width":100,"depth":20}],"notes":"mock note"}"#;
    let (endpoint, rx) = mock_server(reply);
    let plan = terrane_core::model_plan(
        "snowy mountain ridge with a river valley",
        None,
        &endpoint,
        Some("mock-local-model"),
    )
    .unwrap();
    let request = rx.recv().unwrap();
    assert!(request.starts_with("POST /v1/chat/completions HTTP/1.1"));
    assert!(!request.to_ascii_lowercase().contains("authorization:"));
    let body = request.split("\r\n\r\n").nth(1).unwrap();
    let sent: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(sent["model"], "mock-local-model");
    assert_eq!(sent["temperature"], 0);
    assert_eq!(sent["stream"], false);
    assert!(sent["messages"][1]["content"]
        .as_str()
        .unwrap()
        .contains("snowy mountain ridge"));

    assert_eq!(plan.source, "model");
    assert_eq!(plan.model.as_deref(), Some("mock-local-model"));
    assert_eq!(plan.endpoint.as_deref(), Some(endpoint.as_str()));
    assert!(plan.disclosure.contains("mock-local-model"));
    assert!(plan.disclosure.contains(&endpoint));
    assert_eq!(plan.seed, 21);
    assert_eq!(plan.meta.height_scale_m, 1750.0);
    assert_eq!(plan.preset, "mountain-river");
    assert_eq!(plan.rivers.len(), 1);
    assert_eq!(plan.rivers[0].width, 100.0);
    assert!(plan.steps.iter().any(|s| s.contains("mock note")));
    plan.validate().unwrap();
    // Model plans apply through the same deterministic path.
    let project = plan.apply(48, 48).unwrap();
    assert_eq!(project.graph.as_ref(), Some(&plan.graph));
    assert_eq!(project.rivers.len(), 1);
}

#[test]
fn model_plan_accepts_a_full_graph_reply_and_posts_chunked() {
    let base = offline_plan("desert dunes", Some(5)).unwrap();
    let reply = serde_json::json!({
        "graph": base.graph,
        "seed": 5,
        "height_scale_m": 333.0,
        "materials": ["sand"],
        "notes": "graph reply"
    })
    .to_string();
    let reply_static: &'static str = Box::leak(reply.into_boxed_str());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = read_http_request(&mut stream);
        let content = serde_json::json!({
            "choices": [{"message": {"role": "assistant", "content": reply_static}}]
        })
        .to_string();
        let chunked = format!("{:x}\r\n{}\r\n0\r\n\r\n", content.len(), content);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{chunked}"
        );
        stream.write_all(response.as_bytes()).unwrap();
    });
    let endpoint = format!("http://127.0.0.1:{port}/v1/chat/completions");
    let plan = terrane_core::model_plan("desert dunes", None, &endpoint, None).unwrap();
    assert_eq!(plan.preset, "custom-graph");
    assert_eq!(plan.meta.height_scale_m, 333.0);
    assert_eq!(plan.meta.seed, 5);
    assert_eq!(plan.meta.world_size_m, 4096.0);
    assert_eq!(plan.materials, vec!["sand"]);
    assert_eq!(plan.graph, base.graph);
    assert!(plan.disclosure.contains("local-model"));
    assert_eq!(
        plan.apply(32, 32).unwrap().splat.unwrap().materials,
        vec!["sand"]
    );
}

#[test]
fn model_errors_are_clear_for_bad_http_bad_json_and_remote_hosts() {
    // HTTP error.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = read_http_request(&mut stream);
        write_http_response(&mut stream, 500, "Internal Server Error", "model failed");
    });
    let endpoint = format!("http://127.0.0.1:{port}/v1/chat/completions");
    let err = terrane_core::model_plan("desert dunes", None, &endpoint, None).unwrap_err();
    assert!(format!("{err}").contains("HTTP 500"));

    // Non-JSON model content.
    let (endpoint, _rx) = mock_server("this is not json");
    let err = terrane_core::model_plan("desert dunes", None, &endpoint, None).unwrap_err();
    assert!(format!("{err}").contains("valid Terrane prompt JSON"));

    // Unknown preset.
    let (endpoint, _rx) = mock_server(r#"{"preset":"not-a-preset"}"#);
    let err = terrane_core::model_plan("desert dunes", None, &endpoint, None).unwrap_err();
    assert!(format!("{err}").contains("unknown preset"));

    // Remote host never connects.
    let err = terrane_core::model_plan(
        "desert dunes",
        None,
        "http://192.0.2.1:8080/v1/chat/completions",
        None,
    )
    .unwrap_err();
    assert!(format!("{err}").contains("not local"));

    // Unreachable loopback port gives an actionable error.
    let dead = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_port = dead.local_addr().unwrap().port();
    drop(dead);
    let err = terrane_core::model_plan(
        "desert dunes",
        None,
        &format!("http://127.0.0.1:{dead_port}/v1/chat/completions"),
        None,
    )
    .unwrap_err();
    assert!(format!("{err}").contains("cannot connect to local model"));
    assert!(format!("{err}").contains("--offline"));
}
