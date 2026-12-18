//! Tiny loopback OpenAI-compatible mock server for testing and benchmarks.
//!
//! Usage: `mock_local_model [PORT]` (default 18080). It answers every
//! `POST /v1/chat/completions` with a fixed JSON plan reply choosing the
//! `mountain-river` preset and a river. It never leaves 127.0.0.1.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

fn main() {
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(18080);
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind loopback mock server");
    let reply = r#"{"preset":"mountain-river","seed":7,"height_scale_m":1700,"rivers":[{"name":"river","points":[[0.06,0.2],[0.3,0.4],[0.56,0.52],[0.94,0.88]],"width":120,"depth":24,"bed_slope":0.008,"meander":40,"meander_frequency":2,"meander_seed":1,"bank_falloff":70,"flow_detail":0.55,"enabled":true}],"notes":"mock local model reply"}"#;
    let content = serde_json::json!({
        "id": "chatcmpl-mock",
        "object": "chat.completion",
        "model": "mock-local",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": reply}, "finish_reason": "stop"}]
    })
    .to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        content.len(),
        content
    );
    for stream in listener.incoming().flatten() {
        handle(stream, &response);
    }
}

fn handle(mut stream: TcpStream, response: &str) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut header_end = None;
    let mut content_len = 0usize;
    loop {
        let Ok(n) = stream.read(&mut tmp) else {
            return;
        };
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
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}
