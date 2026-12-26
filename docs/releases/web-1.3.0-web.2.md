# Terrane Web 1.3.0-web.2 — 2026-12-26

Tag: `web-v1.3.0-web.2` · Live app: <https://opencodepers.github.io/terrane/>

Terrane Web now runs every `terrane-core` call in a Web Worker and accepts
grids up to 1024×1024. Desktop crate versions and the `.terrane` format are
unchanged.

## What changed

- **Web Worker** — `web/src/engine-worker.js` loads `terrane_web.wasm` and
  serves `meta` plus every engine method; results come back as Promises through
  `web/src/engine-client.js`. Brush strokes are serialized in a paint chain;
  undo/redo flush pending paint before running. The busy label shows truthful
  elapsed seconds and "running in Web Worker"; there is no progress percentage.
- **Grid ceiling** — `terrane-web` `MAX_GRID` is 1024 (was 512); the page's
  Grid size select offers 64–1024. Local release build: 1,208,375 bytes
  (1,180 KB), SHA-256
  `096ebb82b7b18d3a2ad6edd892bd1633bffb216641581a446782df78dd9389e5`.
  `cargo test -p terrane-web` passes.
- **Checks and docs** — `check-web.mjs` now runs 36 checks: worker ownership,
  512×512 erosion responsiveness (rAF frames and longest gap), input during a
  run, 1024×1024 generation, 3D view and map raster. New screenshots
  `desktop-worker-512-1440.png` and `desktop-1024-1440.png`.

## Before and after (same grid and seed)

Same machine, headless Chromium with SwiftShader, alpine preset, 512×512, seed
7, 20,000 droplets, max steps 64, wave 512, brush radius 3, thermal 12
iterations, seed 7. "Gap" is the longest gap between `requestAnimationFrame`
callbacks on the main thread during the run.

| | Main thread (1.3.0-web.1) | Web Worker (1.3.0-web.2) |
| --- | --- | --- |
| Generate wall | 245.6 ms | 359.6 ms (first call includes worker/wasm startup) |
| Generate frames / gap | 4 / 294.8 ms | 28 / 39.5 ms |
| Erosion wall | 6,847.8 ms | 5,536.9 ms |
| Erosion frames / gap | 7 / 6,908.3 ms | 338 / 45.2 ms |
| Erosion output | max 1.2059505, mean 0.47320527 | max 1.2059505, mean 0.47320527 (identical) |

In the final browser check run the same 512×512 erosion took 6,074 ms wall with
367 frames and a 64 ms longest gap; 1024×1024 generation took 967 ms and its
map raster was 4,194,304 bytes.

Wall time moves with machine load; the worker does not add cores, so no speedup
is claimed. The freeze is gone: the page renders and accepts input during the
run.

## Limits

- Grids are capped at 1024×1024 in the browser (the core supports 8192×8192).
  Erosion is still single-threaded wasm; threads would need a wasm build change.
- No progress percentage: the core does not report partial progress.
- Brush, undo history and generated terrain live in memory only; undo keeps 8
  steps.
- Hardware GPU, Firefox, Safari, iOS and physical phones are untested.
