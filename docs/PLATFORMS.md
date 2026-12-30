# Platforms: what runs and what is untested

This page states exactly where Terrane is built and tested, and which platform
cases remain untested. A platform that is not run here is not claimed to work.

## What CI runs

| Job | Runner | What it proves |
| --- | --- | --- |
| Spectrum 2 tokens and checks | `ubuntu-latest` | Generated token tiers are current and web UI uses S2 components |
| fmt, clippy, test, headless render, windowed smoke | `ubuntu-24.04` | Workspace formatting, clippy, all Rust tests, offscreen desktop snapshots (lavapipe software Vulkan), CLI render and the `terrane-app --smoke` window under Xvfb |
| Window pixel baseline (Xvfb) | `ubuntu-24.04` | The real winit window frame at 1440×900 matches `window-1440x900-dark.png` under Xvfb with xkb-data and lavapipe (llvmpipe LLVM 20.1.2, renderer format Bgra8UnormSrgb). This job uses a software rasterizer (Mesa lavapipe/llvmpipe), not a GPU driver; it proves the window creation, render and framebuffer readback path against the committed golden under that rasterizer, not hardware GPU behaviour. |
| Web app (WASM core + browser check) | `ubuntu-latest` | WASM build, 154 Chromium checks (including 1000→1440 window resize redraw at 1x and 2x DPR), separate Firefox check (Firefox 162.0.1 headed under Xvfb, llvmpipe, 15/15), separate WebKit check (Playwright WebKit 27.2 Linux headed under Xvfb, 12/12; not Safari) |
| Windows desktop (build, tests, pixel snapshot format) | `windows-latest` | Desktop binaries build on Windows, the CPU-only desktop unit tests pass, and the committed window pixel baseline passes the PNG format check (signature, 1440×900, 8-bit RGB, chunk CRCs, full decode) |
| Release | tags `v*` / release published | Archives build for Linux x86_64, macOS arm64 and Windows x86_64; only the Linux archive is unpacked and smoke-run in the release job |

## Windows desktop job

The `Windows desktop (build, tests, pixel snapshot format)` job runs on
`windows-latest`:

- `cargo build --locked -p terrane-app -p terrane-cli -p terrane-mcp`
- `cargo test -p terrane-app --locked --bin terrane-app -- --skip
  editor_render_png_writes_a_png_and_is_deterministic` (CPU-only layout, flags,
  panel geometry, font coverage and Spectrum 2 layout tests; the one editor
  render test needs a wgpu adapter and runs on the Linux check job)
- `cargo test -p terrane-app --locked --test pixel_snapshot_format` (checks the
  committed `window-1440x900-dark.png` baseline: PNG signature, IHDR 1440×900,
  8-bit RGB colour type 2, compression/filter/interlace 0, every chunk CRC,
  IEND with no trailing bytes, and a full RGB decode)

The Windows job checks the snapshot **format**, not live window pixels. There
is no reproducible Xvfb + lavapipe stack on the Windows runner, so the live
window pixel comparison stays Linux-only. The `window_pixel` and
`workbench_snapshot` integration tests are not run on Windows: they need a
display and a wgpu adapter and skip or fail without one.

## Untested cases (not claimed)

These cases are **not** run by any CI job and are not claimed to work:

- **macOS** (arm64): release archives are built by the release workflow, but
  no test, app run or archive smoke run happens on macOS. The macOS archive is
  only inspected for file names.
- **Windows desktop GUI**: binaries are built and CPU unit tests run, but the
  native window, GPU rendering, native file dialogs and pixel output are not
  run on Windows.
- **iOS**: not built and not tested.
- **A real phone / mobile browser**: not tested. Browser checks use desktop
  viewports (including a 390 px narrow layout) in desktop browser engines.
- **Hardware GPU**: no hardware GPU was used for any test or measurement.
  Desktop rendering, including the real-window `window-pixel` job under Xvfb,
  uses Mesa lavapipe (llvmpipe), a software rasterizer and not a GPU driver;
  browser checks use SwiftShader (Chromium) or Mesa llvmpipe (Firefox under
  Xvfb).
- **Safari / WebKit**: tracked by the WebKit browser check, which writes
  `web/checks/webkit.json`; when WebKit cannot start or has no WebGL on the
  runner it is reported as a named untested case, not a pass.
- **Local VM winit under Xvfb**: the Linux build VM cannot run the winit
  window (missing `/usr/share/X11/xkb`, no root to install `xkb-data`); the CI
  `window-pixel` job on `ubuntu-24.04` is the substitute.

## CI triggers

CI runs on pull requests and pushes to `main` only when code can change:
`Cargo.toml`, `Cargo.lock`, `crates/**`, `web/**`, `tools/**`, `scripts/**`
and `.github/workflows/**`. Documentation-only changes (`**.md`, `docs/**`,
`design.md`, `LICENSE`) do not trigger CI. Manual runs use
`workflow_dispatch`. Pages still builds only on `main` pushes that touch web,
core, wasm or workflow paths.
