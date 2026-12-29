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

## Web: generation (terrane-core 1.4.0 in a fresh page, custom generator)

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
