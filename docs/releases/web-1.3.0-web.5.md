# Terrane Web 1.3.0-web.5 — release note

Date: 2026-12-26. Live at <https://opencodepers.github.io/terrane/>.
Source: `web/` (no Rust source changed in this release). `terrane-core` stays
1.3.0 and the `.terrane` project format is unchanged.

## What changed

- **Memory plan measured at 2048² and corrected.** The stacks hold at most
  `undoLimit` snapshots in total (4 above 256²), so the worst case is current
  plus 4 map-bearing projects: 5 × 96 MiB = 480 MiB raw, plus a 128 MiB
  session encode copy = **608 MiB planned**. A browser test measured **674.6
  MiB** peak wasm linear memory with four map-bearing undo snapshots.
- **1,024 MiB budget and a clean 4096² refusal.** A grid request is priced
  from the plan before any core call; 4096² plans 2,048 MiB and is refused
  with a message, no allocation and the current terrain intact. Tested in the
  normal browser and under a capped JS heap (192 MiB reported limit).
- **Three IndexedDB save slots** with a slot picker, per-slot summaries, and a
  version 1 → version 2 migration of the old single record into slot 1.
- **`.tses` session export and import** through the worker's own validator.
- **Check:** 58/58.

## Memory plan (written before the test; corrected for the snapshot count)

Layers from `crates/terrane-core/src/heightfield.rs`:

- `Heightfield.data`: heights, `f32` per cell = **4 bytes/cell**.
- `Heightfield.maps`: `erosion`, `deposition`, `flow`, `wetness`, `sediment`,
  each `f32` per cell when erosion has run = 5 × 4 = **20 bytes/cell**; maps
  are empty before erosion. A `Heightfield` is **4 bytes/cell without maps**
  and **24 bytes/cell with all five maps**.
- Each undo/redo step is a full `Project` clone. Undo limit: 8 at 256² and
  below, 4 above. Undo moves a snapshot to redo and a new edit clears redo, so
  the stacks hold at most 4 snapshots at 2048² in total (the 1.3.0-web.4 plan
  assumed 8 plus current = 9, 864 MiB; that was conservative).
- `encode_project` writes heights plus four maps (sediment is re-derived):
  **4 bytes/cell** without maps, **20 bytes/cell** with maps. Session encode
  makes a temporary copy capped at 128 MiB.
- Planned worst case = 24 bytes/cell × cells × (1 + undoLimit) + 128 MiB.

| Grid | Cells | 5 projects with maps (raw) | + 128 MiB copy = planned | Measured wasm peak |
| --- | --- | --- | --- | --- |
| 1024×1024 | 1,048,576 | 120 MiB | 248 MiB | not measured in this release |
| 2048×2048 | 4,194,304 | 480 MiB | 608 MiB | **674.6 MiB** (707,330,048 bytes) |
| 4096×4096 | 16,777,216 | 1,920 MiB | 2,048 MiB | refused before allocation |

**Measured peak method:** a fresh page and worker restored the eroded 2048²
terrain with its maps and 0 undo steps (fresh wasm linear memory), then four
brush dabs filled the undo stack with four map-bearing snapshots. The worker
records `WebAssembly.Memory.buffer.byteLength` after every core call and
keeps the high-water mark: **674.6 MiB**, 66.6 MiB (+11%) above the 608 MiB
plan because of wasm allocator overhead and temporary copies. A standalone run
of the same path read 604.9 MiB. The JS heap was sampled at checkpoints with
`performance.memory` only (135.9 MiB in that run) and is not a tracked peak;
GPU buffers, the browser process and non-wasm memory are not counted.

**Refusal rule:** planned worst case > **1,024 MiB** → refuse before any core
call, show the message, allocate nothing, keep the current terrain. 2048²
plans 608 MiB (fits); 4096² plans 2,048 MiB (refused). `?grid=4096` or
`window.__terrane.requestGrid(4096)` shows it. The core's `MAX_GRID` also
stays 2048.

## Check results

- **2048² memory test:** peak wasm **674.6 MiB** (707,330,048 bytes), 4
  map-bearing undo snapshots, stored **83,886,474 bytes** (4 oldest undo
  dropped by the 128 MiB cap), JS heap checkpoint sample 135.9 MiB.
- **4096² normal browser:** refused (plan 2,048 MiB > 1,024 MiB budget); grid
  stayed 2048×2048, height sum 2,052,269.83 unchanged.
- **4096² capped JS heap:** Chromium launched with
  `--js-flags=--max-old-space-size=96` (reported `jsHeapSizeLimit` 192 MiB,
  heap used 4.3 MiB); `?grid=4096` refused, page alive, grid stayed 256×256,
  then generated 128×128; zero console errors. 4096² was not allocated to see
  it die; the refusal is a pre-flight plan check.
- **Slots:** slot 1 = 256² terrain with 1 undo step (524,846 bytes); slot 2 =
  128² island (65,881 bytes). Reload restored active slot 2 (128×128);
  switching to slot 1 restored 256×256 and its undo step in 103 ms; undo
  worked (sum 31,191.69 → 31,017.94).
- **Export/import:** export produced `terrane-session-slot1-256x256.tses`
  (524,846 bytes, `TSES` magic); importing it into slot 2 restored 256×256
  with 1 undo and saved slot 2 as 524,846 bytes. A garbage file and a
  truncated file were refused ("not a Terrane session blob", "header is
  truncated") with the terrain intact.
- **2048² path:** generation 6,631 ms; brush dab 3,975 ms; 2,000 droplets + 2
  thermal iterations 2,667 ms; session 117,441,340 bytes (encode 609 ms, put
  891 ms, restore 1,124 ms); cap-drop 83,886,474 bytes (3 dropped, encode
  575 ms, put 1,065 ms, restore 955 ms).
- **256² session:** 2,884,438 bytes (encode 7.8 ms, put 15.6 ms, restore
  194.6 ms).
- **512² worker run** (20,000 droplets, 64 max steps, wave 512, brush 3,
  thermal 12, seed 7): 808 ms worker wall, 41 progress updates, 57 frames,
  332 ms longest main-thread gap; one blocking worker call 758 ms. Erosion code
  is unchanged (683 ms in the 1.3.0-web.4 run; 683–808 ms is run-to-run
  variation). **Worker result: the freeze is gone, wall time unchanged.**

These timings are from this check machine; the page prints its own timings
and wasm peak for the viewer's machine. No frame-rate claim is made.

## Sizes

- Local release wasm: **1,243,053 bytes**, SHA-256
  `76232e105f3789024ae800979d5e60e19b65d019b03edafde977221458e6840d` (same wasm
  binary as 1.3.0-web.4; no Rust source changed).
- Live Pages build for 1.3.0-web.5: **1,369,947 bytes**, SHA-256
  `1b7524606e49d003a23ba4e011bbb5441347b1621a0fec4383b26b4a60f8089f` (same wasm binary as 1.3.0-web.4).

## Limits

- Three numbered save slots per browser profile, 128 MiB each; no named
  project library and no sync between browsers or devices. Export/import moves
  one slot as a `.tses` file.
- The memory peak counts wasm linear memory only (high-water mark); JS heap is
  a checkpoint sample, and GPU buffers and browser overhead are not counted.
  The 2048² path in the check stores 80 MiB after the cap drop and does not
  produce a session that keeps all four map-bearing snapshots (the 128 MiB cap
  drops them); the measured wasm peak covers the in-memory snapshots.
- 4096² is refused by the pre-flight plan; it was not attempted under the
  capped heap. 4096² and 8192² stay closed.
- Erosion stays single-threaded in one Web Worker (no wasm threads; the
  freeze is gone, wall time unchanged).
- `.terrane` files hold heightfield and erosion maps; desktop-only features
  and formats stay desktop-only (see `web/README.md`).
- Not tested: hardware GPU, Firefox, Safari, iOS, physical phone.
