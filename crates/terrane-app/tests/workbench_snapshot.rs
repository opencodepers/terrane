//! Image snapshot tests for the desktop workbench and the main editor window.
//!
//! Each case renders one PNG through the real offscreen wgpu path
//! (`terrane-app --snapshot` or `--workbench`) and compares it against the
//! committed golden in `tests/golden/` with a small tolerance for driver
//! anti-aliasing. A layout break (an overlapping label, a clipped control, a
//! moved panel) changes many pixels and fails the test.
//!
//! The desktop app is winit + wgpu, not egui, so egui_kittest does not apply;
//! this is the equivalent guard on the app's own offscreen path.
//!
//! Requirements: a Vulkan adapter (lavapipe is enough). On a machine without
//! one the test skips, unless `TERRANE_REQUIRE_GPU=1` is set (CI sets it).
//! Regenerate the goldens with `TERRANE_UPDATE_SNAPSHOTS=1 cargo test -p
//! terrane-app --test workbench_snapshot -- --test-threads=1`.

use std::path::{Path, PathBuf};
use std::process::Command;

struct Case {
    name: &'static str,
    args: &'static [&'static str],
    width: u32,
    height: u32,
}

const CASES: &[Case] = &[
    Case {
        name: "workbench-dark-comfortable",
        args: &["--workbench", "--theme", "dark", "--density", "comfortable"],
        width: 1440,
        height: 1560,
    },
    Case {
        name: "workbench-light-comfortable",
        args: &[
            "--workbench",
            "--theme",
            "light",
            "--density",
            "comfortable",
        ],
        width: 1440,
        height: 1560,
    },
    Case {
        name: "workbench-dark-compact",
        args: &["--workbench", "--theme", "dark", "--density", "compact"],
        width: 1440,
        height: 1560,
    },
    Case {
        name: "workbench-light-compact",
        args: &["--workbench", "--theme", "light", "--density", "compact"],
        width: 1440,
        height: 1560,
    },
    Case {
        name: "panel-materials-dark",
        args: &["--materials-panel"],
        width: 1440,
        height: 900,
    },
    Case {
        name: "panel-map-dark",
        args: &["--map-panel", "--map-view", "erosion"],
        width: 1440,
        height: 900,
    },
    Case {
        name: "panel-objects-dark",
        args: &["--objects-panel"],
        width: 1440,
        height: 900,
    },
    Case {
        name: "panel-mask-dark",
        args: &["--tool", "mask", "--view", "mask"],
        width: 1440,
        height: 900,
    },
    Case {
        name: "panel-export-dialog-dark",
        args: &["--modal", "export-map-exr"],
        width: 1440,
        height: 900,
    },
    Case {
        name: "app-dark-1440",
        args: &["--theme", "dark"],
        width: 1440,
        height: 900,
    },
    Case {
        name: "app-light-1440",
        args: &["--theme", "light"],
        width: 1440,
        height: 900,
    },
];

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

fn golden_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{name}.png"))
}

#[test]
fn workbench_and_editor_snapshots_match_goldens() {
    let update = std::env::var("TERRANE_UPDATE_SNAPSHOTS").as_deref() == Ok("1");
    let require_gpu = std::env::var("TERRANE_REQUIRE_GPU").as_deref() == Ok("1");
    let bin = env!("CARGO_BIN_EXE_terrane-app");
    let tmp = tempfile::tempdir().expect("tempdir");
    for case in CASES {
        let out = tmp.path().join(format!("{}.png", case.name));
        let output = Command::new(bin)
            .args(["--snapshot", out.to_str().unwrap()])
            .args(["--width", &case.width.to_string()])
            .args(["--height", &case.height.to_string()])
            .args(["--backend", "vulkan"])
            .args(case.args)
            .output()
            .expect("run terrane-app");
        let log = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if !output.status.success() {
            if log.contains("no usable graphics adapter") && !require_gpu {
                eprintln!("skip {}: no Vulkan adapter on this machine", case.name);
                continue;
            }
            panic!("{}: snapshot failed:\n{log}", case.name);
        }
        assert!(out.exists(), "{}: snapshot not written", case.name);
        let golden = golden_path(case.name);
        if update {
            std::fs::create_dir_all(golden.parent().unwrap()).unwrap();
            std::fs::copy(&out, &golden).unwrap();
            continue;
        }
        assert!(
            golden.exists(),
            "{}: missing golden {}. Regenerate with TERRANE_UPDATE_SNAPSHOTS=1",
            case.name,
            golden.display()
        );
        let (gw, gh, gpx) = decode(&golden);
        let (w, h, px) = decode(&out);
        assert_eq!(
            (gw, gh),
            (w, h),
            "{}: size changed from {gw}x{gh} to {w}x{h}",
            case.name
        );
        assert_eq!(gpx.len(), px.len());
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
        eprintln!(
            "{}: mean channel diff {:.3}, changed pixels {:.2}%",
            case.name,
            mean,
            frac * 100.0
        );
        assert!(
            mean < 3.0 && frac < 0.02,
            "{}: snapshot differs from golden (mean {:.3}, changed {:.2}%). \
             A layout or visual regression changed this screen; inspect it, and if \
             the change is intended regenerate with TERRANE_UPDATE_SNAPSHOTS=1",
            case.name,
            mean,
            frac * 100.0
        );
    }
}
