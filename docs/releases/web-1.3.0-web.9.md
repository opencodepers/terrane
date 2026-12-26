# Terrane Web 1.3.0-web.9

Released 2026-12-26 at <https://opencodepers.github.io/terrane/>, tag
`web-v1.3.0-web.9`. Source in `web/` and `crates/terrane-web/`.
`terrane-core` stays 1.3.0, the `.tses` version 2 format is unchanged and the
wasm is unchanged (no Rust change). The 512 MiB per-slot budget, the
pre-flight refusals, the 1,024 MiB grid budget and the closed 4096²/8192²
limits are unchanged.

## What changed

- **The quoted `.tses` import figure is now the fresh-worker import peak:**
  **579.6 MiB (607,715,328 bytes)** in this check run. The same-worker
  export-then-import stress case (996.3 MiB, 1,044,709,376 bytes, 27.7 MiB
  under the 1,024 MiB grid budget) is still recorded and clearly labelled as
  a stress case, not the quoted import number.
- **Which number a user will actually see:** the page creates its engine (a
  Web Worker) once when the page loads (`const enginePromise =
  createEngine()` in `web/src/app.js`) and does not recycle it. A user who
  opens or reloads the page and then imports a `.tses` file gets a new worker
  with empty wasm memory and sees the **fresh-worker** figure (579.6 MiB in
  this run). A user who exports a `.tses` file and then imports it in the same
  tab without reloading reuses the worker that ran the export and held the
  old 2048² session, and can reach the **same-worker** figure (996.3 MiB).
  The two differ because wasm linear memory only grows — it is never given
  back to the browser — so the same worker keeps the high-water mark left by
  the export and the old session while it stages the new one, while a fresh
  worker starts empty.
- **Checks:** browser check **69/69**. One check line added: the fresh-worker
  import is the quoted `.tses` import figure, below the same-worker
  export-then-import stress case and inside the 1,024 MiB budget. The
  same-worker check text now names it the export-then-import stress case;
  the fresh-worker and same-worker peaks both stay in `web/checks/report.json`
  (`numbers.sessionExport2048.quotedImport = "freshWorkerImport"`).
- **Docs:** `web/README.md`, `docs/CHANGELOG.md` and `docs/ROADMAP.md` now
  quote the fresh-worker import as the import number, keep the stored-slot
  peak separate, and state which number a user sees and why.

## Measured in the check

All peak wasm figures are the high-water mark of
`WebAssembly.Memory.buffer.byteLength`, sampled after every worker call in
headless Chromium with SwiftShader (software GL). Wall times are `Date.now()`
around the UI action; the page timing in brackets is `performance.now()`
around the worker staging.

- **2048×2048 `.tses` export:** current + four map-bearing undo snapshots,
  419,431,822 bytes = header 170 bytes + 83,886,328 current + 4 × 83,886,328
  undo parts (0 dropped); export **5,851 ms** wall (page worker encode
  1,526 ms); peak wasm **594.8 MiB (623,640,576 bytes)**.
- **2048×2048 `.tses` import, fresh worker (quoted import figure):** new
  browser context, new worker, empty IndexedDB; restored 2048×2048 with
  **4 undo / 0 redo**, height sum 2,063,462.79 (saved 2,063,462.79); import +
  restore + resave **13,024 ms** wall (page staging 8,483 ms); stored
  419,431,640 bytes; peak wasm **579.6 MiB (607,715,328 bytes)**, inside the
  1,024 MiB grid budget.
- **2048×2048 `.tses` import, same worker that ran the export (stress
  case):** restored 2048×2048 with 4 undo / 0 redo, height sum 2,063,462.79
  (before import 2,052,268.49); import + restore + resave **4,574 ms** wall
  (page staging 1,863 ms); stored back 419,431,640 bytes; peak wasm
  **996.3 MiB (1,044,709,376 bytes)**, inside the 1,024 MiB budget (was
  1,044.5 MiB / 1,095,237,632 bytes in 1.3.0-web.7).
- **2048×2048 stored-slot memory test, same procedure:** peak wasm **610.8 MiB
  (640,483,328 bytes)** with current + four map-bearing undo snapshots
  (separate from the `.tses` import figure); stored 419,431,640 bytes =
  83,886,328 current + 4 × 83,886,328 undo, 0 dropped; snapshot encode
  1,061.1 ms, IndexedDB writes 5,750.4 ms, reload restored all four undo
  snapshots in 1,259 ms; JS heap checkpoint sample 233.4 MiB (not a tracked
  peak).
- **256×256 `.tses`:** export 524,846 bytes (header 134 bytes + 262,350
  current + 262,350 undo); import restored 256×256 with 1 undo (524,700 bytes
  stored); an old version 1 single-blob copy (524,846 bytes) imported through
  `tw_session_load` in 10 ms; bad and truncated files were refused with the
  terrain intact.
- **Named slots:** 'Alpine ridge' (slot 1) 524,700 bytes, 'Island' (slot 2)
  65,743 bytes; reload restored 'Island'; picking 'Alpine ridge' by name
  restored it in 92.4 ms; new slot 4 'Alpine copy' 524,700 bytes survived a
  reload; deleting it switched to 'Alpine ridge'; legacy v1 record migrated
  to 'Slot 1' (524,846 bytes) with the same height sum.
- **Refusals:** over-budget export header (566,231,040 bytes) refused before
  encoding — "session export refused: 566231040 bytes needed (current + 4 undo
  + 0 redo snapshots), above the 512 MiB .tses export budget"; over-budget
  import header (566,231,227 bytes) refused before any part was read — "saved
  session needs 566,231,227 bytes, above the 512 MiB .tses export budget;
  nothing was loaded"; 4096×4096 refused by the memory plan before allocation
  (2,048 MiB > 1,024 MiB budget), current terrain unchanged; 4096² under a
  capped JS heap refused cleanly with the page alive.
- **Worker, 512×512, same settings:** 802.2 ms worker wall, 41 progress
  updates, 54 animation frames, 68.8 ms longest main-thread gap; one blocking
  worker call 824.4 ms. Erosion code is unchanged since 1.3.0-web.4, so the
  spread across runs is run-to-run variation. **No thread speedup is claimed.
  Worker result: the freeze is gone, wall time unchanged.**
- **Rust:** no Rust changed in this release; `cargo fmt --check` passes.

## Limits

- 4096×4096 and 8192×8192 stay closed (1,024 MiB grid budget).
- The same-worker `.tses` import peak is 996.3 MiB in this run, 27.7 MiB under
  the 1,024 MiB grid budget; it is a measured high-water mark, not a hard cap.
  Importing in the same tab immediately after an export is the heavier path;
  the quoted import figure is the fresh-worker peak (579.6 MiB).
- A version 2 `.tses` file must fit the 512 MiB per-slot budget as a whole and
  is refused before start if it does not.
- Full project library (folders/tags) and sync between browsers/devices are
  not in the browser build; named slots stay in one browser profile.
- Wasm threads are not set up (needs nightly `-Z build-std` + `rust-src` and
  COOP/COEP headers; GitHub Pages cannot send them).

## Sizes

- Local release wasm: **1,270,518 bytes** (1,241 KB), SHA-256
  `b71986451903d460b915856162d922e137df72fedafb3f5abbef36fcd38be645`
  (unchanged; no Rust change).
- Live Pages build: **1,399,483 bytes** (1,367 KB), SHA-256
  `5f4c081af3db3be59dfd0c2bf67156d594141722a462c640bc9f92237a28f415` (CI
  Pages toolchain; builds a larger wasm than the local release build).

## Check command

`cd web && node scripts/check-web.mjs` (headless Chromium, SwiftShader):
**69/69 checks pass**, report in `web/checks/report.json`.
