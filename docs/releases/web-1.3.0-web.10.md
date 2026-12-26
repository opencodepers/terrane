# Terrane Web 1.3.0-web.10

Released 2026-12-26 at <https://opencodepers.github.io/terrane/>, tag
`web-v1.3.0-web.10`. Source in `web/` and `crates/terrane-web/`.
`terrane-core` stays 1.3.0, the `.tses` version 2 format is unchanged and the
wasm is unchanged (no Rust change). The 512 MiB per-slot budget, the
pre-flight refusals, the 1,024 MiB grid budget and the closed 4096²/8192²
limits are unchanged.

## What changed

- **Deliberate worker recycle:** the Web Worker used to be created once when
  the page loaded and never replaced, so after a 2048² session export its wasm
  linear memory stayed at its high-water mark for the rest of the page's life.
  Now, when a large session operation (export session or import session)
  finishes and the engine is idle, the page drops the worker, starts a new one
  (fresh wasm linear memory) and re-imports the current terrain and undo/redo
  stacks through the same part-based path as `.tses` import
  (`tw_session_plan` / `tw_session_part` / `sessionStagePart` /
  `sessionCommit`). After an export the parts already fetched for the file are
  reused, so no snapshot is encoded twice; after an import the old worker
  encodes the parts again. Undo/redo counts, the current slot record and the
  page state survive; a pending autosave is flushed first. The page reports
  the whole-session peak and the current worker's peak separately, and shows
  the recycle count in the Wasm memory line. `window.__terrane.recycle(reason)`
  is the test hook.
- **Quoted numbers:** the **import figure** is the fresh-worker peak,
  **579.6 MiB (607,715,328 bytes)**. The **honest same-session figure** is the
  recycled worker's import peak, **996.3 MiB (1,044,709,376 bytes)** (import
  then recycle then import). Recycling does **not** lower the import peak: the
  live 514.7 MiB session stays resident while the incoming 419 MiB session is
  staged. It lowers idle memory afterwards: after an export 594.8 → 514.7 MiB
  (80.1 MiB), after an import 996.3 → 514.7 MiB (481.6 MiB), at a cost of
  about 1.8–3.5 s per 2048² large operation.
- **Plainly about cost:** the import recycle is worth its cost when more work
  follows in the same tab (it returns 481.6 MiB of headroom); the export
  recycle returns only 80.1 MiB for 1.8–3.2 s and is marginal; if the tab is
  closed right after the operation, the recycle is not worth its cost at all.
  It is kept after both operations because one deterministic rule covers both,
  and it never changes the terrain, undo/redo, slot records or the quoted
  import figure.
- **Checks:** browser check **72/72**. The 2048² `.tses` block checks all four
  cases: export recycle, export then import on the recycled worker, import
  recycle, import then recycle then import, and fresh-worker import as the
  quoted import figure. The stored-slot test case is unchanged in procedure.
- **Docs:** `web/README.md`, `docs/CHANGELOG.md` and `docs/ROADMAP.md` record
  the recycle, the four cases, why the numbers differ, and the cost verdict.

## Measured in the check

All peak wasm figures are the high-water mark of
`WebAssembly.Memory.buffer.byteLength`, sampled after every worker call in
headless Chromium with SwiftShader (software GL). Wall times are `Date.now()`
around the UI action; the page timing in brackets is `performance.now()`
around the worker staging. The VM was under parallel load during this run, so
wall times are higher than on an idle VM; an earlier run in this release
measured export recycle 1,776.5 ms and import recycle 1,887.9 ms for the same
memory drops.

- **2048×2048 `.tses` export:** current + four map-bearing undo snapshots,
  419,431,822 bytes = header 170 bytes + 83,886,328 current + 4 × 83,886,328
  undo parts (0 dropped); export **8,569 ms** wall (page worker encode
  1,089 ms); peak wasm **594.8 MiB (623,640,576 bytes)**.
- **Export recycle:** **3,186.6 ms** (parts reused, stage+commit 3,183 ms);
  worker memory **594.8 → 514.7 MiB (623,640,576 → 539,688,960 bytes)**;
  terrain sum 2,063,462.79 unchanged, **4 undo / 0 redo** kept, slot record
  419,431,640 bytes unchanged.
- **2048×2048 `.tses` import, fresh worker (quoted import figure):** new
  browser context, new worker, empty IndexedDB; restored 2048×2048 with
  **4 undo / 0 redo**, height sum 2,063,462.79; import + restore + resave
  **5,920 ms** wall (page staging 2,521 ms); stored 419,431,640 bytes; peak
  wasm **579.6 MiB (607,715,328 bytes)**, inside the 1,024 MiB grid budget.
- **2048×2048 `.tses` import, export then import on the recycled worker:**
  restored 2048×2048 with 4 undo / 0 redo, height sum 2,063,462.79 (before
  import 2,052,268.49); **5,473 ms** wall (page staging 2,816 ms); stored back
  419,431,640 bytes; worker peak wasm **996.3 MiB (1,044,709,376 bytes)**,
  inside the 1,024 MiB budget. The following import recycle took **3,501.2 ms**
  (encode 970.2 ms, stage 2,530.2 ms) and dropped it to **514.7 MiB**.
- **2048×2048 `.tses` import then recycle then import (honest same-session
  figure):** second import **2,498 ms**, worker peak wasm **996.3 MiB
  (1,044,709,376 bytes)**; following recycle **3,065.2 ms** (encode 1,049.7 ms,
  stage 2,015.0 ms) to 514.7 MiB; 4 undo / 0 redo, height sum 2,063,462.79.
- **2048×2048 stored-slot memory test, same procedure:** peak wasm **610.8 MiB
  (640,483,328 bytes)** with current + four map-bearing undo snapshots
  (separate from the `.tses` import figure); stored 419,431,640 bytes =
  83,886,328 current + 4 × 83,886,328 undo, 0 dropped; snapshot encode
  1,460 ms, IndexedDB writes 7,780.6 ms, reload restored all four undo
  snapshots in 2,001.7 ms; JS heap checkpoint sample 136.7 MiB (not a tracked
  peak).
- **256×256 `.tses`:** export 524,846 bytes (header 134 bytes + 262,350
  current + 262,350 undo); import restored 256×256 with 1 undo (524,700 bytes
  stored); an old version 1 single-blob copy (524,846 bytes) imported through
  `tw_session_load` in 117 ms; bad and truncated files were refused with the
  terrain intact.
- **Named slots:** 'Alpine ridge' (slot 1) 524,700 bytes, 'Island' (slot 2)
  65,743 bytes; reload restored 'Island'; picking 'Alpine ridge' by name
  restored it in 183.9 ms; new slot 4 'Alpine copy' 524,700 bytes survived a
  reload; deleting it switched to 'Alpine ridge'; legacy v1 record migrated
  to 'Slot 1' (524,846 bytes) with the same height sum. The 256² slot flow
  runs after the recycles, so it also shows slot save, switch, reload and
  delete still work on a recycled worker.
- **Refusals:** over-budget export header (566,231,040 bytes) refused before
  encoding — "session export refused: 566231040 bytes needed (current + 4 undo
  + 0 redo snapshots), above the 512 MiB .tses export budget"; over-budget
  import header (566,231,227 bytes) refused before any part was read — "saved
  session needs 566,231,227 bytes, above the 512 MiB .tses export budget;
  nothing was loaded"; 4096×4096 refused by the memory plan before allocation
  (2,048 MiB > 1,024 MiB budget), current terrain unchanged; 4096² under a
  capped JS heap refused cleanly with the page alive.
- **Worker, 512×512, same settings:** 1,952.6 ms worker wall, 41 progress
  updates, 115 animation frames, 157 ms longest main-thread gap; one blocking
  worker call 1,119.2 ms (VM under parallel load; an earlier run in this
  release measured 625 ms wall, 43 frames, 66 ms gap and a 540.1 ms one-call
  run). Erosion code is unchanged since 1.3.0-web.4, so the spread across runs
  is run-to-run variation. **No thread speedup is claimed. Worker result: the
  freeze is gone, wall time unchanged.**
- **Rust:** no Rust changed in this release; `cargo fmt --check` passes.

## Limits

- 4096×4096 and 8192×8192 stay closed (1,024 MiB grid budget).
- The same-session `.tses` import peak is 996.3 MiB in this run, 27.7 MiB under
  the 1,024 MiB grid budget; it is a measured high-water mark, not a hard cap.
  It applies on a live session (fresh worker or recycled worker); only a fresh
  page with no live session sees 579.6 MiB. The recycle does not lower it.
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
**72/72 checks pass**, report in `web/checks/report.json`.
