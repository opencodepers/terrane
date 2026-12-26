# Terrane Web 1.3.0-web.6 — release note

Date: 2026-12-26. Live at <https://opencodepers.github.io/terrane/>.
Source: `web/` and `crates/terrane-web/`. `terrane-core` stays 1.3.0 and the
`.terrane` project format is unchanged.

## What changed

- **Named save slots.** Slots have user-editable names; slots 1–3 exist by
  default ("Slot 1"–"Slot 3") and extra named slots can be created. The
  Project panel lists slots by name (grid, bytes, undo/redo, saved time), picks
  a slot by name, renames it, saves the current terrain as a new named slot,
  and deletes it. Names must be non-empty, 1–64 characters and unique; a
  duplicate or empty name is refused with a message and the slot keeps its
  name. Deleting a default slot clears it and restores its default name;
  deleting an extra slot removes it and switches to another existing slot.
- **Snapshots stored separately, so 2048×2048 with four undo snapshots is
  stored.** New ABI: `tw_session_plan` (prices the session before encoding),
  `tw_session_part` (encodes one snapshot: current terrain, undo[i] or
  redo[i]), and `tw_session_stage_begin` / `tw_session_stage_target` /
  `tw_session_stage_part` / `tw_session_commit` (validated part-by-part
  restore). Each snapshot is written to its own IndexedDB record under a new
  generation key; only after all parts are stored does one transaction switch
  the slot metadata to that generation and delete older generations. No
  combined ~400 MiB blob or copy is made.
- **512 MiB per-slot budget, priced before encoding.** `tw_session_plan`
  estimates each snapshot (heights plus four maps: 20 bytes/cell with maps,
  4 bytes/cell without, plus a 4 KiB header allowance). A session whose plan
  exceeds 512 MiB per slot is refused before any snapshot is encoded, with a
  message, and the last saved session in the slot stays intact. At 2048×2048,
  current terrain + four map-bearing undo snapshots plans 400 MiB and fits;
  four undo plus four redo (about 720 MiB) would be refused. The old 128 MiB
  cap that dropped oldest snapshots is gone from local slots.
- **No mixed sessions.** If an edit lands while snapshots are being written,
  the staged generation is removed, the previous saved session is untouched,
  and the save is retried after the edits settle.
- **Legacy records still load and migrate.** Version 1 `current` records and
  version 2 `slot-N` TSES records are moved/read as named slots with default
  names ("Slot 1"…), restored through the existing `tw_session_load`. New
  saves write the part format.
- **`.tses` export/import keeps its single-blob 128 MiB cap**
  (`MAX_SESSION_BYTES`). Only the export is a single blob; a 2048×2048 session
  with four map-bearing undo snapshots (about 400 MiB) is refused for export
  with a message, while it still saves to and restores from its local slot.
  Import still validates through `tw_session_load` and leaves terrain and
  slots untouched on bad or truncated files.
- **Checks:** 62/62.

## Memory plan and measured peak

The grid plan is unchanged and stays conservative: heights 4 B/cell; five
`f32` maps 20 B/cell; 24 B/cell with all maps; undo limit 8 at 256² and below,
4 above (stacks hold at most `undoLimit` snapshots in total); worst case =
24 B/cell × cells × (1 + undoLimit) + 128 MiB working allowance. At 2048×2048
that is 480 MiB raw + 128 MiB = **608 MiB planned**; at 4096×4096 it is
1,920 MiB + 128 MiB = **2,048 MiB planned** and refused by the 1,024 MiB grid
budget before any allocation. 4096×4096 and 8192×8192 stay closed.

Local persistence now stores snapshots one at a time, so the largest temporary
encode copy is one snapshot (80 MiB at 2048×2048) instead of a combined blob;
the 128 MiB working allowance in the grid plan is kept as a conservative upper
bound.

**Measured 2048×2048 peak (check run, 1.3.0-web.6):** a page reload gave a
fresh Web Worker with a high-water mark of
`WebAssembly.Memory.buffer.byteLength` sampled after every worker call. After
the reload restored the saved eroded 2048² session (2 undo snapshots), six
brush dabs pushed the two older height-only snapshots out of the 4-snapshot
undo stack, leaving **four map-bearing undo snapshots**. The peak wasm linear
memory was **675.1 MiB (707,854,336 bytes)**, 67.1 MiB above the 608 MiB plan
(wasm allocator overhead, one-snapshot encode copy, worker input/output
buffers), and below the 1,024 MiB budget. The save stored **419,431,640 bytes
= 83,886,328 current + 4 × 83,886,328 undo** snapshots (400.0 MiB), with
**0 dropped**; snapshot encode took 1,332 ms and IndexedDB writes 6,279 ms;
a reload restored all four undo snapshots from those records in 2,177 ms. JS
heap was sampled at checkpoints with `performance.memory` only (136.6 MiB in
that sample) and is not a tracked peak; GPU buffers, the browser process and
non-wasm memory are not counted.

## Check results

- **2048² with live undo and redo:** generation 4,535 ms; one brush dab
  2,717 ms; 2,000 droplets + 2 thermal iterations 1,368 ms; session save
  117,441,176 bytes (83,886,328 current + 2 × 16,777,424 undo snapshots),
  0 dropped, encode 720 ms, IndexedDB writes 2,768 ms; reload restored
  2048×2048 with 2 undo in 825 ms.
- **2048² with four map-bearing undo snapshots:** peak wasm **675.1 MiB**
  (707,854,336 bytes); stored **419,431,640 bytes** (83,886,328 current +
  4 × 83,886,328 undo), **0 dropped**; encode 1,332 ms, IndexedDB writes
  6,279 ms; reload restored 4 undo in 2,177 ms. A second reload confirmed
  the same 419,431,640 bytes and 4 undo snapshots.
- **4096² refusal:** unchanged; plan 2,048 MiB > 1,024 MiB budget, refused in
  the normal browser and under `--js-flags=--max-old-space-size=96`
  (`?grid=4096`, reported `jsHeapSizeLimit` 192 MiB), grid and heights intact,
  small grid still generates.
- **Named slots:** 'Alpine ridge' (slot 1) held a 256² terrain with 1 undo
  step (524,700 bytes); 'Island' (slot 2) held a 128² island (65,743 bytes).
  Reload restored the active slot by name ('Island', 128×128); picking
  'Alpine ridge' by name restored 256×256 and its undo step in 149 ms (undo
  worked, sum 31,191.69 → 31,017.94). A duplicate name ("Island") was refused
  with "a slot named 'Island' already exists (slot 2)" and the slot kept its
  name.
- **Export/import:** export produced `terrane-session-slot1-256x256.tses`
  (524,846 bytes, `TSES` magic; 146 bytes more than slot 1's 524,700 stored
  snapshot bytes because the single blob adds its own prefix and JSON
  header); importing it into 'Island' restored 256×256 with 1 undo
  (524,700 bytes stored). Garbage and truncated files were refused with
  "not a Terrane session blob" and "header is truncated"; terrain and slots
  stayed intact.
- **New slot and delete:** saving the current terrain as new slot 4
  'Alpine copy' stored 524,700 bytes (256×256, 1 undo), a reload picked it by
  name, deleting it removed it and switched to 'Alpine ridge' (256×256), and
  a reload restored 'Alpine ridge'.
- **Legacy migration:** a version 1 `current` TSES record (524,846 bytes) was
  moved to slot 1 named 'Slot 1' and restored as 256×256 with 1 undo and the
  same height sum (31,191.6864).
- **256² persistence:** 2,884,282 bytes (2 undo snapshots), encode 21.0 ms,
  IndexedDB writes 30.2 ms, reload restore 126.7 ms.
- **512² worker run** (20,000 droplets, 64 max steps, wave 512, brush 3,
  thermal 12, seed 7; erosion code unchanged): 725.2 ms worker wall, 41
  progress updates, 49 animation frames, 71.4 ms longest main-thread gap; one
  blocking worker call 636.6 ms. **No thread speedup is claimed. Worker
  result: the freeze is gone, wall time unchanged.**

These timings are from this check machine (headless Chromium, SwiftShader);
the page prints its own timings and wasm peak for the viewer's machine. No
frame-rate claim is made.

## Sizes

- Local release wasm: **1,259,385 bytes** (1,230 KB), SHA-256
  `961aff167dc6b68597f65e8a6abe9b171f37af2893b2a292cc5aff2498481fed`.
- Live Pages build for 1.3.0-web.6: **1,390,404 bytes**, SHA-256
  `1e08d9e09f88438c5630c18225e181b0730e7b288352a597f65b712cc12c0449` (CI Pages toolchain; it builds a larger wasm than the local release
  build above).

## Limits

- Named slots live in one browser profile (IndexedDB `terrane-web`); there is
  no full project library with folders/tags and no sync between browsers or
  devices. Slots 1–3 are always listed; extra named slots are created from
  the current terrain. Each slot has a 512 MiB budget (priced before encoding;
  an over-budget session is refused and the last saved session is kept).
- `.tses` export/import is one blob capped at 128 MiB, so a 2048² session with
  several map-bearing undo snapshots cannot be exported as `.tses` even though
  its local slot stores it.
- The memory peak counts wasm linear memory only (high-water mark); JS heap is
  a checkpoint sample, and GPU buffers and browser overhead are not counted.
- 4096² and 8192² stay closed: 4096² plans 2,048 MiB and is refused before
  allocation by the 1,024 MiB grid budget.
- Erosion stays single-threaded in one Web Worker (no wasm threads; the
  freeze is gone, wall time unchanged).
- `.terrane` files hold heightfield and erosion maps; desktop-only features
  and formats stay desktop-only (see `web/README.md`).
- Not tested: hardware GPU, Firefox, Safari, iOS, physical phone.
