# Terrane Web 1.3.0-web.3

Release date: 2026-12-26. Tag: `web-v1.3.0-web.3`.
Live: <https://opencodepers.github.io/terrane/>

Desktop crate versions and the `.terrane` format are unchanged.
`terrane-core` gains an incremental hydraulic erosion API; the web page shows
real progress counted by the core. Wasm threads were not set up here (see
below); grids above 1024×1024 stay closed with the memory maths written down.

## Wasm threads: not set up, stated plainly

- Stable `wasm32-unknown-unknown` has no atomics/shared-memory std; a threaded
  build needs nightly with `-Z build-std` and the `rust-src` component. Only
  stable and 1.88.0 toolchains are installed here and `rust-src` is not.
- Even with a threaded module, wasm threads need `SharedArrayBuffer`, which
  browsers only expose to cross-origin-isolated pages (`COOP: same-origin` +
  `COEP: require-corp`). GitHub Pages cannot set response headers, so the live
  site at <https://opencodepers.github.io/terrane/> could not use the threaded
  build. No worker pool or shared-memory build is claimed.

## Added: real progress from the core

- **`terrane-core` (`erosion.rs`):** new `HydraulicErosion::new(&hf, &params,
  mask)`, `advance(&mut hf, max_waves) -> ErosionProgress`, `progress()` and
  `finish(hf) -> ErosionReport`, plus `ErosionProgress { droplets_done,
  droplets_total, waves_done, waves_total, finished }`. `erode_hydraulic` and
  `erode_hydraulic_masked` now delegate to it, so one call and wave-by-wave
  calls produce the same heights and maps (test
  `crates/terrane-core/tests/progress.rs`). `finish` refuses an unfinished run.
- **ABI (`terrane-web`):** `tw_erode_begin`, `tw_erode_step` (`{"waves": N}`)
  and `tw_erode_finish`; the existing `tw_erode` stays as the one-call path.
- **Worker / page:** `engine-worker.js` runs `erodeChunked`: one wave per core
  call, posting the core's progress JSON after each wave; `engine-client.js`
  forwards progress messages. The busy label shows
  `hydraulic 2,048 / 20,000 droplets (10%) · 0.1 s elapsed · running in Web
  Worker` while waves run and `thermal erosion` while the thermal pass runs.
  Progress is counts of finished droplets and waves from the core, not a
  spinner; thermal iterations are one core call and are not itemised.

## Fixed: droplet count in hydraulic erosion

`erode_hydraulic_masked` looped `while done < cells_f` instead of
`while done < droplets`: it simulated one droplet per grid cell (262,144 at
512²) whatever `droplets` said, while reporting `droplets` in the report. It
now simulates exactly `ErosionParams::droplets` droplets in
`ceil(droplets / wave_size)` waves as documented. This changes the terrain
slightly for the same input (fewer droplets now really run) and explains most
of the wall-time change below.

## Timings (same grid, seed and droplet count as last time)

512×512 alpine, seed 7, 20,000 droplets, max steps 64, wave size 512, brush
radius 3, thermal 12 iterations, headless Chromium + SwiftShader:

| | 1.3.0-web.2 | 1.3.0-web.3 |
| --- | --- | --- |
| Erosion wall (worker) | 5,537–6,074 ms | 768.9 ms (41 core progress updates, 52 animation frames, longest main-thread gap 76 ms) |
| Same run, one blocking worker call | — | 663.2 ms |
| Hydraulic report | droplets 20,000, waves 40 | droplets 20,000, waves 40 |
| Max erosion / mean | 1.2059505 / 0.47320527 | 0.1357293 / 0.47329417 |

The wall-clock number moved a lot (about 7–8× faster), and the cause is the
fixed droplet loop, not new parallelism or faster arithmetic: the 20,000
droplets now run instead of 262,144. The chunked path itself costs about
106 ms more than one blocking call (40 extra worker round-trips inside the
same measured wall time). The maps differ slightly from 1.3.0-web.2 because
fewer droplets ran. A 4,000-droplet + 4-iteration test now takes 111.5 ms.
No wasm thread speedup is claimed.

## Memory maths for grids above 1024 (not enabled)

At 2048×2048 = 4,194,304 cells, one `f32` grid is 16 MiB. Live state is the
heightfield (16 MiB) plus its five maps (erosion, deposition, flow, wetness,
sediment: 80 MiB), the incremental run buffers (erosion, deposition, flow:
48 MiB), the undo snapshots (a cloned `Project`: ~96 MiB each; the limit is 4
steps above 256², so up to ~384 MiB), and generation/map scratch and rasters
(tens of MiB). The peak is roughly 0.5–0.6 GiB for 2048². At 4096² every
figure is 4× larger: about 2.2–2.6 GiB peak, close to the practical
browser wasm heap and more than this VM's comfortable budget, and the 3D
texture/raster upload also quadruples. Raising the ceiling needs a memory
plan and a browser test that was not done here, so `MAX_GRID` stays 1024.

## Checks

37/37 checks in `web/scripts/check-web.mjs` (headless Chromium, 1440 and
390 px, dark and light, `?gl=1`). New check: the progress log from the worker
has 41 entries, is monotonic, starts at 0 / 20,000 droplets and ends at
20,000 / 20,000 in 40 / 40 waves, with thermal pending; the 512² run keeps
the page animating (52 frames, longest gap 76 ms) and the theme button works
during erosion. `cargo test -p terrane-core --test progress --test masks
--test v13` passes.
