# Terrane Web 1.3.0-web.4 — release note

Date: 2026-12-26. Live at <https://opencodepers.github.io/terrane/>.
Source: `web/`, ABI crate `crates/terrane-web/`. `terrane-core` stays 1.3.0
and the `.terrane` project format is unchanged.

## What changed

- **IndexedDB persistence:** the worker serializes the current terrain plus
  the undo and redo stacks into one `TSES` blob (`tw_session_save`), the page
  stores it in IndexedDB, and `tw_session_load` validates and restores it on
  reload. The Project panel shows the stored bytes and lets the user clear the
  save; quota and validation errors are shown, not swallowed.
- **Memory plan and higher grid:** the plan below was written first in
  `web/README.md`; `MAX_GRID` then rose from 1024 to 2048. 4096×4096 is not
  shipped.
- **Worker input cap:** raised from 64 MiB to 256 MiB so a 128 MiB session can
  be read; the page rejects larger inputs.
- **Checks:** 49/49, adding IndexedDB reload checks (256² and 2048²) and
  2048² generate/view/map/brush/erosion/save/reload/cap-drop checks.

## Memory plan (written before raising the ceiling)

Layers from `crates/terrane-core/src/heightfield.rs`:

- `Heightfield.data`: heights, `f32` per cell = **4 bytes/cell**.
- `Heightfield.maps`: `erosion`, `deposition`, `flow`, `wetness`, `sediment`,
  each `f32` per cell when erosion has run = 5 × 4 = **20 bytes/cell**; maps
  are empty before erosion. A `Heightfield` is **4 bytes/cell without maps**
  and **24 bytes/cell with all five maps**.
- Each undo/redo step is a full `Project` clone (one `Heightfield`, with the
  maps it held when taken). Undo limit: 8 steps at 256×256 and below, 4 above.
- `encode_project` writes heights plus four maps (sediment is re-derived):
  **4 bytes/cell** without maps, **20 bytes/cell** with maps.
- Main-thread copies: height `Float32Array` 4 bytes/cell, map RGBA 4 bytes/cell,
  stride-limited WebGL mesh about 2 MB together (independent of grid size).

Worst case is current terrain plus all undo and redo steps (9 snapshots), each
holding all five maps in memory:

| Grid | Cells | Heights only | All 5 maps | Project with maps in memory | Encoded snapshot with maps | Worst case, 9 snapshots with maps | Typical generate + 4 brush undo (5 height-only snapshots) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1024×1024 | 1,048,576 | 4 MiB | 20 MiB | 24 MiB | 20 MiB | 216 MiB | 20 MiB |
| 2048×2048 | 4,194,304 | 16 MiB | 80 MiB | 96 MiB | 80 MiB | 864 MiB | 80 MiB |
| 4096×4096 | 16,777,216 | 64 MiB | 320 MiB | 384 MiB | 320 MiB | 3.4 GiB | 320 MiB |

(MiB = 1,048,576 bytes; raw array bytes, allocator and encoding copies add
overhead.)

Decision: ceiling **2048×2048**. The normal path fits easily; the 2048×2048
worst case (864 MiB plus erosion working buffers and encoding copies) is the
documented risk on low-memory devices. 4096×4096 is not shipped: one
map-bearing project is 384 MiB, the 9-snapshot worst case is 3.4 GiB, and
wasm32 memory plus erosion/encoding copies exceed a safe browser budget.

Session cap: **128 MiB** (`134,217,728` bytes). Current terrain always kept;
undo snapshots kept newest first, oldest dropped and counted; redo kept nearest
first. A 2048² terrain after erosion with two height-only undo snapshots is
112 MiB and fits (117,441,340 bytes measured); a further undo snapshot carries
maps (80 MiB), so the cap keeps the 80 MiB current terrain, drops the 3 older
snapshots and reports it (83,886,474 bytes measured).

## Measured in the browser check (headless Chromium, SwiftShader)

- Local release wasm: **1,243,053 bytes** (1,214 KB), SHA-256
  `76232e105f3789024ae800979d5e60e19b65d019b03edafde977221458e6840d`.
  Live Pages build: 1,369,947 bytes, SHA-256
  `1b7524606e49d003a23ba4e011bbb5441347b1621a0fec4383b26b4a60f8089f`.
- 256² persistence (alpine seed 7, erosion + brush, 2 undo snapshots):
  2,884,438 bytes stored; encode 10.2 ms, IndexedDB put 14.6 ms; reload restore
  59.3 ms; undo after reload restored the erosion state (height sum 32,245.90
  → 31,015.34).
- 512² alpine seed 7, 20,000 droplets, 64 max steps, wave 512, brush 3,
  thermal 12 (same settings as 1.3.0-web.2/web.3): 683 ms worker wall, 41
  progress updates, 43 animation frames, 113 ms longest main-thread gap; one
  blocking worker call 782.4 ms. 1.3.0-web.3 measured 768.9 ms; erosion code
  did not change, so the difference is run-to-run variation. **Worker result:
  the freeze is gone, wall time unchanged.**
- 4,000 droplets + 4 thermal iterations at 256²: 108.3 ms.
- 1024²: generation 1,211 ms; map raster 4,194,304 bytes.
- 2048² (alpine seed 7): generation 5,059 ms; map raster 16,777,216 bytes;
  brush dab 4,101 ms; 2,000 droplets + 2 thermal iterations 2,716 ms; save
  117,441,340 bytes (112 MiB, 2 undo kept, 0 dropped) in 544 ms encode + 1,395 ms
  IndexedDB put; reload restore 977 ms. After one more brush dab: save
  83,886,474 bytes (80 MiB, 0 undo kept, 3 oldest dropped) in 447 ms encode +
  862 ms IndexedDB put; reload restore 552 ms.
- PNG map 165,488 bytes (256×256); OBJ 9,030,913 bytes; STL 6,502,584 bytes
  (130,050 triangles); project 1,310,966 bytes.

These timings are from this check machine; the page prints its own step times
for the viewer's machine. No frame-rate claim is made.

## Limits

- One local save slot per browser profile (indexedDB `terrane-web` /
  `sessions` / `current`), capped at 128 MiB; no project library, no sync
  between browsers or devices. Private mode or a full quota shows a "Local save
  failed" error.
- Grid ceiling 2048×2048. 2048² with map-bearing undo snapshots can reach
  864 MiB (plan above); the check's 2048² path stays near 112 MiB stored and
  does not test the 864 MiB worst case.
- Erosion stays single-threaded in one Web Worker (no wasm threads; the
  freeze is gone, wall time unchanged). Thermal erosion is one core call.
- `.terrane` files hold heightfield and erosion maps; desktop-only features
  and formats stay desktop-only (see `web/README.md`).
- Not tested: hardware GPU, Firefox, Safari, iOS, physical phone.
