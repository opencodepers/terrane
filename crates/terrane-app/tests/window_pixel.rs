//! Real-window pixel baseline under Xvfb.
//!
//! Starts the actual winit window (`terrane-app --pixel-snapshot`), waits for
//! the window to open at 1440x900 and present a few frames, then compares the
//! frame against the committed golden `tests/golden/window-1440x900-dark.png`
//! with a small tolerance for software-renderer anti-aliasing. On a mismatch
//! the actual frame and a diff image are written to `target/window-pixel/`
//! (or `TERRANE_WINDOW_PIXEL_DIR`) and the test fails.
//!
//! A display is required (CI runs this under `xvfb-run` with
//! `TERRANE_REQUIRE_DISPLAY=1`). On a machine without a display the test
//! skips with a message, unless `TERRANE_REQUIRE_DISPLAY=1` is set, so the
//! normal `cargo test --workspace` run does not need X11.
//!
//! Regenerate the golden from a CI artifact (or a machine with X11 + Xvfb):
//! copy the uploaded `actual.png` to `crates/terrane-app/tests/golden/`
//! `window-1440x900-dark.png`.

use std::path::{Path, PathBuf};
use std::process::Command;

const WIDTH: u32 = 1440;
const HEIGHT: u32 = 900;
const GOLDEN_NAME: &str = "window-1440x900-dark.png";

fn decode(path: &Path) -> (u32, u32, Vec<u8>) {
    let file = std::fs::File::open(path).expect("open png");
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().expect("png header");
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).expect("png frame");
    let channels = info.color_type.samples();
    let mut rgb = Vec::with_capacity((info.width * info.height * 3) as usize);
    for px in buf[..info.buffer_size()].chunks_exact(channels) {
        rgb.extend_from_slice(&px[..3]);
    }
    (info.width, info.height, rgb)
}

fn write_diff(path: &Path, width: u32, height: u32, golden: &[u8], actual: &[u8]) {
    let mut out = Vec::with_capacity((width * height * 3) as usize);
    for (a, b) in golden.chunks_exact(3).zip(actual.chunks_exact(3)) {
        let d = (a[0] as i32 - b[0] as i32)
            .abs()
            .max((a[1] as i32 - b[1] as i32).abs())
            .max((a[2] as i32 - b[2] as i32).abs());
        if d > 24 {
            out.extend_from_slice(&[255, 0, 0]);
        } else {
            let g = ((a[0] as u32 + a[1] as u32 + a[2] as u32) / 9) as u8;
            out.extend_from_slice(&[g, g, g]);
        }
    }
    let file = std::fs::File::create(path).expect("create diff png");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("diff header");
    writer.write_image_data(&out).expect("diff data");
    writer.finish().expect("diff finish");
}

fn artifact_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("TERRANE_WINDOW_PIXEL_DIR") {
        return PathBuf::from(dir);
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("target/window-pixel")
}

#[test]
fn window_frame_matches_golden() {
    let has_display = std::env::var("DISPLAY")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
        || std::env::var("WAYLAND_DISPLAY")
            .map(|v| !v.is_empty())
            .unwrap_or(false);
    let required = std::env::var("TERRANE_REQUIRE_DISPLAY").as_deref() == Ok("1");
    if !has_display && !required {
        eprintln!("skip window pixel baseline: no DISPLAY or WAYLAND_DISPLAY");
        return;
    }

    let artifacts = artifact_dir();
    std::fs::create_dir_all(&artifacts).expect("create artifact dir");
    let actual_path = artifacts.join("actual.png");
    let _ = std::fs::remove_file(&actual_path);
    let bin = env!("CARGO_BIN_EXE_terrane-app");
    let output = Command::new(bin)
        .args(["--pixel-snapshot", actual_path.to_str().unwrap()])
        .args(["--width", &WIDTH.to_string()])
        .args(["--height", &HEIGHT.to_string()])
        .args(["--backend", "vulkan", "--theme", "dark", "--frames", "4"])
        .output()
        .expect("run terrane-app");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let log = format!("{stdout}\n{stderr}");
    if !output.status.success() || !actual_path.exists() {
        let _ = std::fs::write(
            artifacts.join("compare.txt"),
            format!("window run failed:\n{log}"),
        );
        panic!(
            "window pixel run failed (exit {:?}):\n{log}",
            output.status.code()
        );
    }

    let golden = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(GOLDEN_NAME);
    if !golden.exists() {
        let _ = std::fs::write(
            artifacts.join("compare.txt"),
            format!(
                "missing golden {}\nactual frame saved to {}\nrun output:\n{log}",
                golden.display(),
                actual_path.display()
            ),
        );
        panic!(
            "window pixel baseline: missing golden {}. The actual frame from the real winit \
             window is at {} (CI uploads it as the window-pixel artifact); commit it as the \
             golden after inspecting it.",
            golden.display(),
            actual_path.display()
        );
    }
    let _ = std::fs::copy(&golden, artifacts.join("golden.png"));

    let (gw, gh, gpx) = decode(&golden);
    let (w, h, px) = decode(&actual_path);
    let mut report = format!(
        "window {w}x{h} (requested {WIDTH}x{HEIGHT}), golden {gw}x{gh}\nrun output:\n{log}\n"
    );

    if (gw, gh) != (w, h) {
        write_diff(&artifacts.join("diff.png"), gw.min(w), gh.min(h), &gpx, &px);
        let _ = std::fs::write(artifacts.join("compare.txt"), &report);
        panic!(
            "window size changed from {gw}x{gh} (golden) to {w}x{h} (real winit window): {report}"
        );
    }

    let mut sum = 0u64;
    let mut bad = 0u64;
    let pixels = (w * h) as u64;
    for (a, b) in gpx.chunks_exact(3).zip(px.chunks_exact(3)) {
        let d = (a[0] as i32 - b[0] as i32)
            .abs()
            .max((a[1] as i32 - b[1] as i32).abs())
            .max((a[2] as i32 - b[2] as i32).abs());
        sum += d as u64;
        if d > 24 {
            bad += 1;
        }
    }
    let mean = sum as f64 / pixels as f64;
    let frac = bad as f64 / pixels as f64;
    report.push_str(&format!(
        "mean channel diff {mean:.3}, changed pixels {:.2}%\n",
        frac * 100.0
    ));
    write_diff(&artifacts.join("diff.png"), w, h, &gpx, &px);
    let _ = std::fs::write(artifacts.join("compare.txt"), &report);
    eprintln!("{report}");
    assert!(
        mean < 3.0 && frac < 0.02,
        "window pixel baseline differs from golden (mean {mean:.3}, changed {:.2}%). \
         Inspect target/window-pixel/actual.png and diff.png; if the change is intended, \
         replace crates/terrane-app/tests/golden/{GOLDEN_NAME} with actual.png.\n{report}",
        frac * 100.0
    );
}
