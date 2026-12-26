# Terrane Web 1.3.0-web.7 — release note

Date: 2026-12-26. Live at <https://opencodepers.github.io/terrane/>.
Source: `web/` and `crates/terrane-web/`. `terrane-core` stays 1.3.0 and the
`.terrane` project format is unchanged.

## What changed

- **`.tses` export is part-based (format version 2).** The old export was one
  blob capped at 128 MiB, so a 2048×2048 session with four map-bearing undo
  snapshots (about 400 MiB) was refused. A version 2 `.tses` file is:
  - 12-byte prefix: `TSES` magic, u32 little-endian version `2`, u32
    little-endian header length;
  - JSON header: `version` (2), `grid`, `current` byte length, `undo` and
    `redo` byte-length lists, `bytes` (whole file), `droppedUndo` = 0,
    `droppedRedo` = 0, `undoLimit`;
  - the snapshot parts one after another: current, `undo[0..]`, `redo[0..]`.

  The page encodes each part one at a time with `tw_session_part` and writes
  the file as a Blob; new ABI `tw_session_container_header` builds the prefix
  and header from the part byte lengths. No combined 400 MiB copy is built in
  the worker.
- **The 512 MiB per-slot budget still applies, priced before start.** Export
  calls `tw_session_plan` first; a session over 512 MiB is refused before any
  snapshot is encoded with "session export refused: … above the 512 MiB
  .tses export budget" and nothing is downloaded. `tw_session_container_header`
  enforces the same limit. Import parses the header and refuses an over-budget
  file before reading any part ("saved session needs … bytes, above the
  512 MiB .tses export budget; nothing was loaded").
- **Version 1 single-blob files still read.** Old `.tses` files and old stored
  records go through `tw_session_load` exactly as before (128 MiB cap,
  `MAX_SESSION_BYTES`). `decode_session` reads both versions;
  `tw_session_save` still writes version 1 for old records and tests.
- **Part-by-part import.** For version 2 the page checks the header first
  (magic, version, header, part lengths, trailing bytes, byte count, no
  dropped snapshots, budget), then slices each snapshot from the file and
  stages it with `tw_session_stage_begin`/`target`/`part`; only
  `tw_session_commit` replaces terrain and undo/redo stacks. A staged stack
  above the grid's undo limit is refused, not trimmed. Bad, truncated,
  over-budget or corrupt files leave the terrain and slots untouched and
  release staged snapshots.
- **UI:** Export session downloads `terrane-session-slot<N>-<W>x<H>.tses`
  (version 2) and reports bytes, snapshot count and time. Import session
  accepts version 2 part-based files and old version 1 single-blob files, and
  says which format it read. The Project panel and Status dialog state the
  format and limits.
- **Checks:** browser check **67/67**; `cargo test -p terrane-web` **5 tests**
  (new Rust test covers version 2 round-trip, old version 1 reading, budget
  and snapshot-limit refusals, corrupt/trailing/dropped/mismatched
  containers).

## Format versions

| Version | Layout | Cap | Read | Written |
| --- | --- | --- | --- | --- |
| 1 | `TSES` + u32 1 + header length + header + current + undo + redo in one blob | 128 MiB (`MAX_SESSION_BYTES`) | yes (`tw_session_load`, legacy records) | only `tw_session_save` (old records, tests) |
| 2 | `TSES` + u32 2 + header length + header + current + undo[0..] + redo[0..] as separate parts | 512 MiB (`SESSION_BUDGET_BYTES`), priced before encoding | yes (page staged import; `decode_session` too) | yes (`exportSession`) |

Neither format drops snapshots silently: version 2 carries `droppedUndo`/
`droppedRedo` = 0 and refuses a file marked otherwise; a version 1 file keeps
its old cap-and-oldest-drop behaviour, and migrated records report the drop
count.

## Memory plan and measured peak

The grid plan is unchanged: heights 4 B/cell; five `f32` maps 20 B/cell;
24 B/cell with all maps; undo limit 8 at 256² and below, 4 above; worst case =
24 B/cell × cells × (1 + undoLimit) + 128 MiB working allowance. At 2048×2048
that is 480 MiB raw + 128 MiB = **608 MiB planned**; at 4096×4096 it is
1,920 MiB + 128 MiB = **2,048 MiB planned** and refused by the 1,024 MiB grid
budget before any allocation. 4096×4096 and 8192×8192 stay closed.

**Measured 2048×2048 `.tses` export/import (check run, 1.3.0-web.7):**

- Export: the session with current + four map-bearing undo snapshots
  (400.0 MiB of stored snapshots) exported as **419,431,822 bytes** = header
  170 bytes + 83,886,328 current + 4 × 83,886,328 undo parts, 0 dropped.
  Export took **3,878 ms** wall (page worker encode timing 1,650 ms); peak
  wasm linear memory after the export was **723.3 MiB (758,382,592 bytes)**
  (`WebAssembly.Memory.buffer.byteLength` high-water, sampled after every
  worker call).
- Import: over a one-step-undone session (height sum 2,052,268.49) the file
  was staged part by part and restored 2048×2048 with **4 undo / 0 redo**,
  maps and the saved height sum 2,063,462.79; import + restore + resave took
  **4,657 ms** wall (page staging timing 2,147 ms) and stored **419,431,640
  bytes** back into the slot. Peak wasm after the import was **1,044.5 MiB
  (1,095,237,632 bytes)** in the same worker that had already run the export
  and held the 2048² session. That is above the 1,024 MiB grid budget; it is
  stated plainly. The grid budget is a plan check before grid allocation, not
  a hard wasm cap.
- JS heap is sampled at checkpoints with `performance.memory` only and is not
  a tracked peak; GPU buffers, the browser process and non-wasm memory are
  not counted.

## Check results

- **2048² `.tses` export:** `terrane-session-slot1-2048x2048.tses`,
  419,431,822 bytes = header 170 bytes + 83,886,328 current + 4 × 83,886,328
  undo parts, 0 dropped; export 3,878 ms (page: "in 1650 ms"); peak wasm
  723.3 MiB (758,382,592 bytes).
- **2048² `.tses` import:** restored 2048×2048 with 4 undo / 0 redo, height
  sum 2,063,462.79 (before import 2,052,268.49), 419,431,822 bytes read and
  419,431,640 bytes stored back; import + restore + resave 4,657 ms (page:
  "in 2147 ms"); peak wasm 1,044.5 MiB (1,095,237,632 bytes).
- **2048² budget refusals:** export header with current 100 MiB + 4 × 110 MiB
  (566,231,040 bytes) → "session export refused: 566231040 bytes needed
  (current + 4 undo + 0 redo snapshots), above the 512 MiB .tses export
  budget"; import header listing 566,231,227 bytes → "Session import failed:
  saved session needs 566,231,227 bytes, above the 512 MiB .tses export
  budget; nothing was loaded"; terrain stayed 256×256.
- **256² `.tses`:** export `terrane-session-slot1-256x256.tses`, 524,846
  bytes (header 134 bytes + 262,350 current + 262,350 undo); import into
  'Island' restored 256×256 with 1 undo (height sum 31,191.69, 524,700 bytes
  stored); an old version 1 single-blob copy (524,846 bytes) imported in
  63 ms ("old single-blob TSES v1"); a garbage file and a truncated file were
  refused with "not a Terrane session blob" and "header is truncated"; an
  over-budget version 2 header file was refused with "saved session needs
  566,231,227 bytes, above the 512 MiB .tses export budget; nothing was
  loaded"; terrain stayed 256×256 each time; a legacy `current` v1 TSES record
  migrated to slot 1 'Slot 1' and restored 256×256 with 1 undo.
- **Named slots (unchanged tests):** 'Alpine ridge' (slot 1) 256² + 1 undo,
  524,700 bytes; 'Island' (slot 2) 128², 65,743 bytes; reload restored
  'Island'; picking 'Alpine ridge' by name restored 256×256 and undo worked in
  73.6 ms; duplicate name refused; new slot 4 'Alpine copy' 524,700 bytes
  restored by name after reload; deleting it switched to 'Alpine ridge' and
  reload restored that slot.
- **2048² memory test, same procedure as 1.3.0-web.6:** peak wasm linear
  memory **675.1 MiB** (707,854,336 bytes) with current + four map-bearing
  undo snapshots; stored **419,431,640 bytes** = 83,886,328 current +
  4 × 83,886,328 undo, 0 dropped; snapshot encode 1,303.7 ms, IndexedDB
  writes 4,789.8 ms, reload restored all four undo snapshots in 2,421.3 ms;
  JS heap checkpoint sample 268.1 MiB. (1.3.0-web.6 measured 675.1 MiB,
  encode 1,332 ms, IDB 6,279 ms, restore 2,177 ms.)
- **4096²** stays closed: plans 2,048 MiB > 1,024 MiB budget, refused before
  allocation in the normal browser and under a capped JS heap, terrain
  intact.
- **512² worker run** (20,000 droplets, 64 max steps, wave 512, brush 3,
  thermal 12, seed 7; erosion code unchanged since 1.3.0-web.4): 678.6 ms
  worker wall, 41 progress updates, 46 animation frames, 70.3 ms longest
  main-thread gap; one blocking call 598.2 ms. **No thread speedup is
  claimed. Worker result: the freeze is gone, wall time unchanged.**
- **Rust:** `cargo test -p terrane-web` 5 tests pass; `cargo fmt --check`
  passes; `cargo clippy --locked -p terrane-web --all-targets --no-deps --
  -D warnings` passes (running clippy with dependencies also lints
  `terrane-core` and hits pre-existing lints there, not changed here).
- **Sizes:** see below.

### Not done, stated plainly

- 4096×4096 and 8192×8192 stay closed (1,024 MiB grid budget).
- A version 2 `.tses` file must fit the 512 MiB per-slot budget as a whole;
  over budget is refused before any snapshot is encoded.
- Peak wasm memory during the `.tses` import measured 1,044.5 MiB in the
  check worker, above the 1,024 MiB grid budget; it is a measured high-water
  mark, not a hard cap.
- Full project library (folders/tags) and sync between browsers/devices are
  not in the browser build; named slots stay in one browser profile.
- Wasm threads are not set up (needs nightly `-Z build-std` + `rust-src` and
  COOP/COEP headers; GitHub Pages cannot send them).

### Sizes

- Local release wasm: **1,269,414 bytes** (1,240 KB), SHA-256
  `655d537b7f01afee7b4d8fb28fb8ffaff1b79e6ca28ef7639f4a869b7314701e`.
- Live Pages build: **1,398,693 bytes**, SHA-256
  `200de116398febc4b680f977570d9ebccfdc73962919c8dca582caf7051d20fe` (CI Pages toolchain; it builds a larger wasm than the local release
  build above).
