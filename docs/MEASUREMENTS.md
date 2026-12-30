# Measurements

Measured numbers for the v1.4.0 memory plan and the grid ceiling. Every figure
below comes from a run on this machine; nothing is estimated unless marked
"plan" or "budget".

## Machine and build

- Machine: Freebuff cloud VM, Linux x86_64 (Ubuntu 24.04), 2 vCPU, 3.8 GiB RAM.
- Desktop/CLI: `terrane` debug build (`cargo build -p terrane-cli --locked`),
  measured with Python `resource.getrusage(RUSAGE_CHILDREN).ru_maxrss` around
  one child process per size (peak resident set size, RSS).
- Web: release wasm (`terrane_web.wasm`, 1,525,604 bytes, built
  `--release --target wasm32-unknown-unknown --locked`) in headless Chromium
  (Playwright, SwiftShader software GL), peak wasm linear memory read from
  `WebAssembly.Memory.buffer.byteLength` after every worker call ("peak wasm").
- The 1,024 MiB resident ceiling applies to the browser build. The desktop app
  and CLI are not capped by it; their numbers are recorded for reference.

## Desktop / CLI: `terrane gen --generator gradient --size N`

| Grid | Cells | Peak RSS (debug build) | Heightfield raw (f32) | Wall time |
|---|---:|---:|---:|---:|
| 512x512 | 262,144 | 19.4 MiB | 1.0 MiB | 0.05 s |
| 1024x1024 | 1,048,576 | 28.6 MiB | 4.0 MiB | 0.27 s |
| 2048x2048 | 4,194,304 | 64.5 MiB | 16.0 MiB | 0.95 s |
| 4096x4096 | 16,777,216 | 208.5 MiB | 64.0 MiB | 2.77 s |

The `.terrane` files written were 1,048,777 / 4,194,508 / 16,777,420 /
67,109,068 bytes for 512 / 1024 / 2048 / 4096. The 4096 generation works in
the CLI without touching the browser budget because the CLI has no undo stack,
session copy or wasm copy in memory.

## Web: generation (terrane-core 1.5.0 in a fresh page, custom generator)

| Grid | Peak wasm | Wasm time | Wall time | Notes |
|---|---:|---:|---:|---|
| 1024x1024 | 5.9 MiB | 196 ms | 0.8 s | fresh page, default 256 opening terrain |
| 2048x2048 | 17.9 MiB | 904 ms | 1.3 s | fresh page |
| 4096x4096 | 65.9 MiB (69,140,480 bytes) | 3,145-3,441 ms | 3.8 s | fresh page, two runs |
| 4096x4096 | 130.0 MiB (136,314,880 bytes) | 2,952 ms | run 3 | second 4096 generate in the same page (two terrain copies alive) |

Height export at the ceiling: a 4096x4096 height 16-bit PNG
(`terrane-height-16bit.png`, 13,138,680 bytes) was exported in 3,812 ms; the
last-export buffer stayed resident (`lastExportBytes` 13,138,680) and the
peak wasm memory did not change (130.0 MiB). The 4096 page reported no
console errors.

## Web: written memory plan (24 bytes/cell with all maps)

`plan = cells x 24 B x (1 + undo limit) + 128 MiB session copy + last export buffer`

| Grid | Undo limit | Terrain + undo | Session copy | Plan | 1,024 MiB ceiling |
|---|---:|---:|---:|---:|---|
| 256x256 | 8 | 27 MiB | 128 MiB | 155 MiB | fits |
| 2048x2048 | 4 | 480 MiB | 128 MiB | 608 MiB + last export | fits (measured peak 610.8 MiB stored-slot run in 1.3.0-web.10) |
| 4096x4096 | 1 | 768 MiB | 128 MiB | 896 MiB + last export (<= 128 MiB) | fits |
| 8192x8192 | 1 | 3,072 MiB | 128 MiB | 3,200 MiB + last export | refused before allocation |

The import/session/project guards add the resident last-export buffer to the
plan, so a large export still in memory can refuse a 2048 or 4096 import.
The 4096 worst case with all maps and one full undo snapshot (768 MiB) was
not exercised in the browser: the measured runs above cover generation (65.9
and 130.0 MiB) and a 16-bit height export (13.1 MiB buffer). Erosion maps at
4096 were not run in the browser.

## Earlier 2048x2048 browser numbers (1.3.0-web.10, kept for continuity)

Export peak 594.8 MiB (595 MiB), fresh import 579.6 MiB (607,715,328 bytes),
export-then-import 996.3 MiB (1,044,709,376 bytes), stored session
419,431,640 bytes, stored-slot peak wasm 610.8 MiB (640,483,328 bytes). See
`web/README.md` for the method.


## v1.5.0 turn (2026-12-29): browser evidence and mask budget

Measured in this turn's runs only.

- **Browser checks (local VM, headless Chromium, SwiftShader software GL,**
  **Linux x86_64, 2 vCPU):** the full `web/scripts/check-web.mjs` run on the
  mask/splat branch passed 98/98 checks (before the library merge). The
  final integrated run on main `c5203a6` (GitHub ubuntu-24.04 CI runner,
  headless Chromium with SwiftShader software GL) passed 123/123 checks;
  report `web/checks/report.json` in the `web-checks` CI artifact.
- **Masks and splat at the 4096×4096 ceiling (CI, GitHub ubuntu-24.04 runner,
  headless Chromium, SwiftShader software GL, run on `90a8f26`):** the
  resident plan is 768 MiB terrain + undo + 128 MiB session copy = 896 MiB
  without an export buffer. The guard prices a mask layer together with its
  1 MiB downsampled preview: 65 MiB new allocation at 4096². On a fresh
  worker one mask layer fits at 961 MiB (observed: masks big1, 67,108,864
  bytes held); the next mask generate is refused before allocation with
  "mask generate refused: about 1025 MiB resident (768 MiB terrain + undo at
  16777216 cells, 128 MiB session copy, 0 MiB last export buffer, 64 MiB masks
  and splat held, 65 MiB new allocation), above the 1024 MiB browser budget.
  Nothing was allocated." With a 64 MiB resident last-export buffer the first
  mask is refused at the same 1,025 MiB figure. With one mask held, splat
  assign with no splat map yet refuses the 256 MiB four-material splat map
  allocation first: "splat assign refused: about 1216 MiB resident (768 MiB
  terrain + undo at 16777216 cells, 128 MiB session copy, 0 MiB last export
  buffer, 64 MiB masks and splat held, 256 MiB new allocation), above the
  1024 MiB browser budget. Nothing was allocated." Held masks stayed at one
  layer and no splat map was created by any refused call. The full Web app
  job passed on `82411d4` (123/123 Chromium checks).
- **Final v1.5.0 web job (CI, GitHub ubuntu-24.04 runner, PR #20 head
  `4ef5dc0`, headless Chromium with SwiftShader software GL):** passed
  133/133 checks (`web/checks/report.json` in the `web-checks` artifact), plus
  Chromium path-edit checks, the 4096² local-save refusal with a mask layer
  (`session_plan` now prices aux bytes and the encode working copy), Firefox
  15/15 and WebKit 12/12 in the same job.
- **Splat PNG export at 256×256 (same run):** RGB8 preview 71,636 bytes
  (IHDR 256×256, depth 8, colour 2); grayscale8 rock plane 42,527 bytes
  (IHDR 256×256, depth 8, colour 0).
- **Firefox (CI, GitHub ubuntu-24.04 runner, software GL):** Playwright
  Firefox 162.0.1, headed under Xvfb with `LIBGL_ALWAYS_SOFTWARE=1`;
  WebGL 2.0 renderer "llvmpipe, or similar"; 15/15 checks passed
  (`web/checks/firefox.json`, artifact `firefox-checks`, run on `6e4162f`).
  Local build VM: Firefox 162.0.1 launched headless, but no WebGL context
  could be created, so 3 of 15 checks (WebGL context, terrain pixels, flow map
  pixels) failed locally; the Firefox pass is CI evidence only.
- **Desktop window pixel baseline (CI, GitHub ubuntu-24.04 runner, software**
  **Vulkan):** real winit window at 1440×900, adapter "llvmpipe (LLVM 20.1.2,
  256 bits)", backend Vulkan, surface format Bgra8UnormSrgb, 4 frames
  presented; golden `crates/terrane-app/tests/golden/window-1440x900-dark.png`
  is 1440×900 RGB PNG of 558,232 bytes, captured by the first CI run and
  then matched by the compare job on commit `c0c973b`. The local build VM
  cannot run winit under Xvfb (no `/usr/share/X11/xkb`, no root).

## v1.5.0 evidence (CI, 2026-12-29)

- **CI ubuntu-24.04 / ubuntu-latest, software rendering:** the Web app job on
  PR #19 ran Chromium (SwiftShader software GL), Firefox 162.0.1 headed under
  Xvfb with llvmpipe (15/15 checks, `web/checks/firefox.json`) and Playwright
  WebKit 27.2 headed under Xvfb on Linux (not Safari; WebGL 2.0 reported as
  "Apple GPU", 12/12 checks, `web/checks/webkit.json`). The Linux window pixel
  job compares the real winit window on lavapipe/llvmpipe. Exact Chromium
  count for the final release commit is recorded in `docs/releases/v1.5.0.md`
  and `web/checks/report.json` in the web-checks artifact.
- **Windows desktop job (`windows-latest`):** builds `terrane-app`,
  `terrane-cli`, `terrane-mcp`, runs the CPU-only `terrane-app` unit tests
  (the one GPU offscreen render test is skipped and stays in the Linux job),
  validates the committed window snapshot PNG format with
  `crates/terrane-app/tests/pixel_snapshot_format.rs` (1440×900 RGB8, CRCs,
  full decode) and prints `--version`. It does not compare window pixels on
  Windows; no GUI interaction or hardware GPU was run there.
- **Platform cases not tested:** macOS app/tests, iOS, a real phone, a
  hardware GPU, Safari on macOS/iOS, and real Windows GUI interaction. See
  `docs/PLATFORMS.md`.
- **Local VM winit/Xvfb:** the unprivileged chat VM has no
  `/usr/share/X11/xkb` and no root to install `xkb-data`, so libxkbcommon
  cannot start a winit window under Xvfb; the CI `Window pixel baseline
  (Xvfb)` job is the substitute (details in `docs/LOCAL_DEVELOPMENT.md`).


## v1.6.0 turn (2026-12-30)

Measured in this turn's runs only.

- **Feature CI run 52681114070 (head `527f6a2`, items 2, 3 and 4 combined),
  GitHub ubuntu-24.04 runner, software rendering:** Chromium 161.0.8219.4
  passed 146/146 checks (`web-checks` artifact `report.json`); Firefox 162.0.1
  headed under Xvfb with llvmpipe passed 15/15 (`firefox-checks`,
  `firefox.json`); Playwright WebKit 27.2 on Linux headed under Xvfb passed
  12/12 (`webkit-checks`, `webkit.json`, `untested: false`; not Safari).
- **Erosion brush feature run 52677529259 (head `9ec36a8`):** all jobs green;
  core brush tests 6 passed, wasm/workspace checks green, browser check
  included the erosion height sum-of-squares change/undo/redo/save assertions.
- **Save-slot feature run 52679756549 (head `c10f271`):** all jobs green;
  Chromium 144/144, Firefox 15/15, WebKit 12/12.
- **Local checks in this turn (unprivileged chat VM):**
  `cargo test -p terrane-web --locked` 14/14 passed; `node
  web/scripts/check-spectrum2.mjs` passed; `node web/scripts/check-library.mjs`
  20/20 checks passed. Local Playwright Chromium cannot start in this VM (missing
  system libs, no root), so browser counts above are CI evidence only.

- **Final v1.6.0 release CI (run 52683981545 on release PR head `5f3da74` and
  run 52685108757 on main merge commit `1eda5b5`):** all jobs green; Chromium
  161.0.8219.4 146/146, Firefox 162.0.1 headed under Xvfb with llvmpipe 15/15,
  Playwright WebKit 27.2 on Linux headed under Xvfb 12/12 (`untested: false`,
  not Safari), Linux real-window pixel compare under Xvfb/lavapipe, Windows
  desktop build/CPU tests/PNG format check, headless snapshots and windowed
  smoke.
- **Release workflow run 52685128030 (tag `v1.6.0`, commit `1eda5b5`):**
  completed success: `Build linux-x86_64`, `Build macos-arm64`,
  `Build windows-x86_64`, and `Checksums, notes and release assets`.
- **Live Pages `build.json` after release deploy (measured 2026-12-30):**
  version `1.6.0`, coreVersion `1.6.0`, commit `1eda5b5`, wasmBytes 1,838,722,
  sha256 `497b5f09e24a441e0eea2faa4da43a51fd706424e87aa68d27a42711324d4a84`,
  builtAt `2026-12-30T05:15:27.196Z`; Pages run 52685108769 succeeded.
- **Disk before/after cleanup (measured 2026-12-30 in the chat VM):**
  `/workspace` before: 16,797,093,888 bytes total, 7,116,304,384 used,
  9,664,012,288 available (43%; `df -h`: 16G / 6.7G used / 9.1G avail).
  Removed: `cargo clean` (7,014 files, 4.8 GiB), `target`,
  `web/node_modules` (19M), `tools/spectrum2/node_modules` (164M), `web/dist`
  (2.6M), `~/.cache/ms-playwright` (722M), temporary logs. After: 1,323,343,872
  used, 15,456,972,800 available (8%; `df -h`: 16G / 1.3G used / 15G avail);
  workspace content 97M. Committed evidence, docs and goldens kept.
