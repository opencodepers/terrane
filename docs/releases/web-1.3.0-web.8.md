# Terrane Web 1.3.0-web.8

Released 2026-12-26 at <https://opencodepers.github.io/terrane/>, tag
`web-v1.3.0-web.8`. Source in `web/` and `crates/terrane-web/`.
`terrane-core` stays 1.3.0 and the `.terrane` project format is unchanged.

## What changed

The `.tses` import peak was 1,044.5 MiB after a 2048² export in the same
worker, over the 1,024 MiB grid budget. This release frees each staged part as
it stages. The `.tses` version 2 part-based format, the 512 MiB per-slot
budget (priced before start, over budget refused) and the closed 4096²/8192²
limits are unchanged.

- **Worker (`crates/terrane-web/src/lib.rs`):** `tw_session_stage_begin`
  releases input/output buffers left from an export or local save;
  `tw_session_stage_target` and `tw_session_stage_part` take the input buffer
  (`std::mem::take`) so each part's encoded copy is freed as soon as it is
  parsed. A staged snapshot drops its derived sediment map while it waits;
  `tw_session_commit` swaps the old terrain and stacks out first and then
  rebuilds `maps.sediment` from erosion/deposition/flow. `tw_session_part`
  drops the previous encoded part before encoding the next one, and
  `tw_session_load` takes its input instead of cloning it.
- **Page (`web/src/app.js`, `web/src/engine-client.js`):** `sessionStagePart`
  transfers each snapshot buffer to the worker instead of cloning it; the
  version 2 import path and `stageRecord` drop the page's reference to each
  part as soon as it is staged.
- **Checks:** browser check **68/68**. The same-worker 2048² `.tses` import
  check now also asserts the 1,024 MiB budget, and a new check imports the
  same file into a fresh worker (new browser context, empty IndexedDB).
  `cargo test -p terrane-web` 6 tests (new test: staged parts drop the derived
  sediment map, commit restores it exactly and the input copy is released).
  `cargo fmt --check` and `cargo clippy --locked -p terrane-web --all-targets
  --no-deps -- -D warnings` pass.

## Measured in the check

All peak wasm figures are the high-water mark of
`WebAssembly.Memory.buffer.byteLength`, sampled after every worker call in
headless Chromium with SwiftShader (software GL).

- **2048×2048 `.tses` export:** current + four map-bearing undo snapshots,
  419,431,822 bytes = header 170 bytes + 83,886,328 current + 4 × 83,886,328
  undo parts (0 dropped); export 3,873 ms wall (page worker encode 1,296 ms);
  peak wasm **594.8 MiB (623,640,576 bytes)**.
- **2048×2048 `.tses` import, same worker that ran the export:** restored
  2048×2048 with **4 undo / 0 redo**, height sum 2,063,462.79 (saved
  2,063,462.79; before import 2,052,268.49), stored back **419,431,640
  bytes**; import + restore + resave **3,957 ms** wall (page staging
  1,640 ms); peak wasm **996.3 MiB (1,044,709,376 bytes)**, inside the
  1,024 MiB budget (was 1,044.5 MiB / 1,095,237,632 bytes in 1.3.0-web.7).
- **2048×2048 `.tses` import, fresh worker:** new browser context (empty
  IndexedDB, new worker), restored 2048×2048 with 4 undo / 0 redo and the
  same height sum in **5,173 ms** wall (page staging 1,818 ms), stored
  419,431,640 bytes; peak wasm **579.6 MiB (607,715,328 bytes)**.
- **2048×2048 stored-slot memory test, same procedure:** peak wasm **610.8 MiB
  (640,483,328 bytes)** with current + four map-bearing undo snapshots; stored
  419,431,640 bytes (0 dropped); snapshot encode 1,326.1 ms, IndexedDB writes
  4,872.4 ms, reload restored all four undo snapshots in 1,303.3 ms; JS heap
  checkpoint sample 350.1 MiB (not a tracked peak). 1.3.0-web.6 and 1.3.0-web.7
  measured 675.1 MiB with the same procedure.
- **256² `.tses`:** export 524,846 bytes (header 134 bytes + 262,350 current +
  262,350 undo); import restored 256×256 with 1 undo (524,700 bytes stored);
  an old version 1 single-blob copy (524,846 bytes) imported through
  `tw_session_load` in 60 ms; bad and truncated files were refused with the
  terrain intact.
- **Refusals:** over-budget export header (566,231,040 bytes) refused before
  encoding — "session export refused: 566231040 bytes needed (current + 4 undo
  + 0 redo snapshots), above the 512 MiB .tses export budget"; over-budget
  import header (566,231,227 bytes) refused before any part was read — "saved
  session needs 566,231,227 bytes, above the 512 MiB .tses export budget;
  nothing was loaded"; 4096×4096 refused by the memory plan before allocation.
- **Named slots (unchanged tests):** 'Alpine ridge' (slot 1) 524,700 bytes,
  'Island' (slot 2) 65,743 bytes, reload restored 'Island', picking by name
  restored 'Alpine ridge' in 74.2 ms, new slot 4 'Alpine copy' survived a
  reload, deleting it switched to 'Alpine ridge', legacy v1 record migrated to
  'Slot 1' with the same height sum.
- **Worker, 512×512, same settings:** 557.6 ms worker wall, 41 progress
  updates, 38 animation frames, 49.9 ms longest main-thread gap; one blocking
  worker call 529.5 ms. Erosion code is unchanged since 1.3.0-web.4, so the
  spread across runs is run-to-run variation. **No thread speedup is claimed.
  Worker result: the freeze is gone, wall time unchanged.**
- **Rust:** `cargo test -p terrane-web` 6 tests pass; `cargo fmt --check`
  passes; `cargo clippy --locked -p terrane-web --all-targets --no-deps -- -D
  warnings` passes (running clippy with dependencies also lints
  `terrane-core` and hits pre-existing lints there, not changed here).

## Limits

- 4096×4096 and 8192×8192 stay closed (1,024 MiB grid budget).
- The same-worker `.tses` import peak is 996.3 MiB in this run, 27.7 MiB under
  the 1,024 MiB grid budget; it is a measured high-water mark, not a hard cap.
- A version 2 `.tses` file must fit the 512 MiB per-slot budget as a whole and
  is refused before start if it does not.
- Full project library (folders/tags) and sync between browsers/devices are
  not in the browser build; named slots stay in one browser profile.
- Wasm threads are not set up (needs nightly `-Z build-std` + `rust-src` and
  COOP/COEP headers; GitHub Pages cannot send them).

## Sizes

- Local release wasm: **1,270,518 bytes** (1,241 KB), SHA-256
  `b71986451903d460b915856162d922e137df72fedafb3f5abbef36fcd38be645`.
- Live Pages build: **1,399,483 bytes**, SHA-256 `5f4c081af3db3be59dfd0c2bf67156d594141722a462c640bc9f92237a28f415` (CI Pages
  toolchain; it builds a larger wasm than the local release build above).
