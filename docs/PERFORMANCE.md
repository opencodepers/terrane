# Performance

Every number here was measured on the machine named in the table heading with
the release binary and the scripts in `scripts/`. Nothing is estimated or copied
from another machine. No speed is claimed for hardware that was not measured.

## v1.3.0 measurements (VM `0xjdles9ii`)

Measured 2026-12-21 with the **release** `terrane 1.3.0` binary on **Freebuff
cloud VM `0xjdles9ii`**: Intel Xeon E-2386G @ 3.50 GHz, 2 online vCPUs,
3.8 GiB RAM, Linux 7.0.0-38-generic x86_64, no display, no hardware GPU.
Command: `scripts/bench-materials.sh` (single runs on a shared VM, not
averages; wall times include process start, project load and save). Recorded
output: `examples/renders/materials-bench-vm.txt`.

| Task (Freebuff cloud VM `0xjdles9ii`, 2 vCPU Xeon E-2386G, 3.8 GiB RAM) | Wall time | Notes |
| --- | --- | --- |
| `material add` one layer (1024x1024 project incl. save) | 71-105 ms | five layers added; splat plane created and normalised |
| `material paint` one soft dab, 1024x1024 | 124 ms | incl. load and save |
| `material auto` from slope/height/curvature rules, 5 layers, 1024x1024 | 169 ms | incl. load and save |
| `material export` 5 layers, 1024x1024 | 1410 ms | 11 PNGs written: 5 weights, preview, 2 packed RGBA, albedo, roughness, combined normal (about 9.9 MB) |
| `maps --maps sediment` PNG8, 1024x1024 | 288 ms | derived sediment map, PNG8 |
| `maps --maps sediment --format png16`, 1024x1024 | 140 ms | 16-bit PNG |
| `pad add` flatten + protect, radius 260 m, falloff 120 m, 1024x1024 | 152 ms | incl. load and save |
| `river carve` protected across the pad, width 60 m, depth 18 m, 1024x1024 | 141 ms | incl. load and save |
| `river carve` GeoJSON path with width/depth profiles, width 30-45 m | 188 ms | incl. load and save |
| `export --format glb` whole scene, 1024x1024, stride 3 | 328 ms | 19,387,064 bytes; 116,964 vertices, 232,562 triangles, 10 images, 2 materials, 5 splat layers |
| `export --format gltf` whole scene (base64 data-URI buffer) | 356 ms | same scene |
| `object add --kind gltf` importing that GLB, 1024x1024 project | 53 ms | 116,964 vertices / 232,562 triangles; 12.6 MB saved project |

The benchmark's preparation step (hydraulic erosion, 1024x1024, 150,000
droplets) took 8412 ms on the same VM. Editor material/map snapshots run on
llvmpipe in the showcase; no hardware GPU timing exists.

## v1.2.0 measurements (VM `0xjdles9ii`)

Measured 2026-12-20 with the **release** `terrane 1.2.0` / `terrane-app 1.2.0`
binaries on **Freebuff cloud VM `0xjdles9ii`**: Intel Xeon E-2386G @ 3.50 GHz,
2 online vCPUs, 3.8 GiB RAM, Linux 7.0.0-38-generic x86_64, no display, no
hardware GPU. Editor snapshots ran on software Vulkan
`llvmpipe (LLVM 20.1.2, 256 bits)` (Mesa lavapipe). CLI rows are the median of
5 runs of the full command (process start, project load, CSG, save included);
the editor rows are the median of 3 `--snapshot` runs. This is a shared cloud
VM and the numbers are not a hardware claim.

| Task (Freebuff cloud VM `0xjdles9ii`, 2 vCPU Xeon E-2386G, 3.8 GiB RAM) | Median wall time | Runs / notes |
| --- | --- | --- |
| `object csg --op union` box (240x180x220 m, yaw 20) vs 64-segment cylinder (r 90, h 260), 512x512 project incl. save | 5.9 ms | 5.7-6.2 ms; 880 triangles, 503 vertices |
| `object csg --op subtract` same inputs | 5.1 ms | 5.0-5.4 ms |
| `object csg --op intersect` same inputs | 5.0 ms | 5.0-5.1 ms |
| `object csg --op subtract --b terrain` 1024x1024 project, 32-segment cylinder r 300 m offset -120 m | 20.2 ms | 17.3-20.8 ms; 17,536 covered and changed cells, max delta 120.0 m |
| `object csg --op union --b terrain` same project | 17.6 ms | 17.1-19.5 ms; 17,536 covered and changed cells, max delta 140.0 m |
| Editor `--snapshot` 1440x900, Objects panel, selected CSG mesh, Primer dark, llvmpipe | 845 ms | 804-977 ms; adapter `llvmpipe (LLVM 20.1.2, 256 bits)` |
| Editor `--snapshot` 1440x900, Objects panel, selected CSG mesh, Primer light, llvmpipe | 741 ms | 687-794 ms |

The mesh CSG timings are dominated by process start and project load/save at
this mesh size; the terrain CSG timings include a 1024x1024 heightfield load
and a ~4.2 MB save (changed cells 17,536, about 1.7% of the grid). No hardware
GPU timing exists yet.

## v1.1.0 measurements (new VM `0xjdles9ii`)

Measured 2026-12-20 with the **release** `terrane 1.1.0` / `terrane-app 1.1.0`
binaries on **Freebuff cloud VM `0xjdles9ii`**: Intel Xeon E-2386G @ 3.50 GHz,
2 online vCPUs, 3.8 GiB RAM, Linux 7.0.0-38-generic x86_64, no display, no
hardware GPU. Renders and editor snapshots ran on software Vulkan
`llvmpipe (LLVM 20.1.2, 256 bits)` (Mesa lavapipe). Single runs on a shared
VM; wall times include process start, load and save.

| Task (Freebuff cloud VM `0xjdles9ii`, 2 vCPU Xeon E-2386G, 3.8 GiB RAM) | Wall time | Binary timer / notes |
| --- | --- | --- |
| `maps --maps normal --normal-strength 2` 1024x1024 PNG (alpine after erosion) | 227 ms | 191 ms internal; 1,725,064 byte PNG |
| `export --format png8 --map normal --normal-strength 2` 1024x1024 | 223 ms | 187 ms internal |
| `export --format exr16 --map normal` 1024x1024 | 90 ms | 53 ms internal; 6.3 MB EXR |
| Default `maps` (8 PNG maps) 1024x1024 | 2,059 ms | 2,013 ms internal |
| `mask generate --kind protect --margin-m 2 --feather-m 12` 1024x1024 road project | 376 ms | 368 ms internal; max 1.0, mean 0.031 |
| `erode --droplets 40000 --max-steps 30 --brush-radius 2` 1024x1024 road project, no protection | 4,903 ms | 4,813 ms internal |
| Same with `--protect --protect-margin-m 2 --protect-feather-m 12` | 6,035 ms | 5,604 ms internal; includes building the protect mask |
| `object add --kind stl` ASCII obelisk (5 deduplicated vertices, 6 triangles), 1024x1024 incl. save | 19 ms | — |
| `render` 1440x900 colour with protected road, llvmpipe | 813 ms | 757 ms internal |
| Editor `--snapshot` 1440x900 with 4 objects, Primer dark theme, llvmpipe | 679 ms | 663 ms internal; adapter `llvmpipe (LLVM 20.1.2, 256 bits)` |
| Editor `--snapshot` 1440x900 with 4 objects, Primer light theme, llvmpipe | 658 ms | 640 ms internal |

The protected erosion row is slower than the unprotected row because both the
protect corridor mask build and the mask checks in every droplet wave are
included; the timing is a single run, not a speed claim against hardware GPUs
or other machines. No hardware GPU timing exists.

## Test machine

| Item | Value |
| --- | --- |
| VM | Freebuff cloud VM, host `tl9amwnysw` |
| CPU | AMD Ryzen 7 3800X 8-Core Processor, 2 online vCPUs (container limit) |
| RAM | 3.8 GiB |
| Kernel | Linux 7.0.0-38-generic x86_64 |
| Display | none (headless) |
| GPU | none; Mesa lavapipe software Vulkan |
| Renderer reported by wgpu | `llvmpipe (LLVM 20.1.2, 256 bits)`, backend Vulkan |
| Toolchain | Rust 1.88.0, release profile (thin LTO, codegen-units 1, panic abort) |
| Binary | `terrane 0.4.0` and `terrane-app 0.4.0` built on this VM for the 0.1.0-1.0.0 tables below. The **v1.1.0 table** was measured in a fresh session on a different Freebuff cloud VM: host `0xjdles9ii`, Intel Xeon E-2386G @ 3.50GHz (2 online vCPUs, 3.8 GiB RAM), Linux 7.0.0-38-generic x86_64, no display, no hardware GPU, Mesa lavapipe `llvmpipe (LLVM 20.1.2, 256 bits)` software Vulkan, `terrane 1.1.0` built on that VM. |

This is a shared cloud VM. Results are single runs from one session on
2026-12-18, not averages, and they vary with host load: an earlier full run in
the same session gave 8.7 s for the 1024 hydraulic erosion row and 906 ms for
the 1280x800 colour render, and the tables below report the later run with the
final binary (about 10 to 30 percent slower on those rows). `scripts/bench-all.sh`
reproduces them; timings are wall clock from the shell, and render and command
JSON times come from the binary's own timer.

## Generation

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no GPU**. Command: `scripts/bench-core.sh`.

| Task | Time | Notes |
| --- | --- | --- |
| Generate `domain_warp` 1024x1024 | 196 ms | includes save |
| Generate `domain_warp` 2048x2048 | 788 ms | includes save |
| `new` flat 4096x4096 | 116 ms | includes save |
| Generate `fbm` 4096x4096 | 1,797 ms | peak RSS 132 MB, file 67,109,051 bytes |

The 4096x4096 generation used `--generator fbm --frequency 3 --octaves 8`.
Memory was sampled from `/proc/<pid>/status` (`VmHWM`) every 50 ms. The file is
64 MiB of heights plus header and checksum. Generated with 2 threads.

## Hydraulic erosion

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no GPU**. Command: `scripts/bench-core.sh`. Base terrain is fBm
1024 or 2048; erosion uses all other parameters at their defaults except the
seed (`3`) and the droplet counts below. Each row includes loading the input
and saving the output with its four maps.

| Task | Time |
| --- | --- |
| Hydraulic erosion 1024x1024, 150,000 droplets | 11,407 ms |
| Hydraulic erosion 2048x2048, 300,000 droplets | 54,731 ms |

## Thermal erosion

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no GPU**. Command: `scripts/bench-core.sh`. Talus 35 degrees,
40 iterations, 9 procedural strata layers, on the eroded terrains above.

| Task | Time |
| --- | --- |
| Thermal erosion 1024x1024, 40 iterations, strata | 1,330 ms |
| Thermal erosion 2048x2048, 40 iterations, strata | 5,191 ms |

## Save and load

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no GPU**. Command: `scripts/bench-core.sh`. Files contain height,
erosion, deposition, flow and wetness (five f32 channels). Load was measured
with `terrane info --json`; save with `terrane thermal --iterations 0` (load,
no thermal change, CRC32, save).

| Task | Load | Save |
| --- | --- | --- |
| 1024x1024 with 4 maps | 31 ms | 56 ms |
| 2048x2048 with 4 maps | 122 ms | 232 ms |

A 2048x2048 file with maps is 83,886,220 bytes on disk (5 channels of f32 plus
header); loading validates the CRC32 over the whole file.

## Maps and meshes

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no GPU**. Command: `scripts/bench-core.sh`.

| Task | Time | Output |
| --- | --- | --- |
| Maps export 1024x1024, 7 PNG maps | 2,142 ms | 7 PNGs |
| Maps export 2048x2048, 7 PNG maps | 8,308 ms | 7 PNGs |
| OBJ export 1024x1024, `--max-vertices 512` (stride 3) | 223 ms | 16,444,345 bytes |
| STL export 1024x1024, `--max-vertices 512` (stride 3) | 45 ms | 11,628,184 bytes |

## Offscreen render

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no hardware GPU**. Command: `scripts/bench-render.sh`. Adapter
reported by wgpu: `llvmpipe (LLVM 20.1.2, 256 bits)`, Vulkan backend (Mesa
lavapipe software rasteriser). Input: `island` preset, 1024x1024, default
camera and sun. Time is the binary's `elapsed_ms` for the whole render
(adapter/device setup, draw, readback and PNG encode).

| Mode | Resolution | Time | Adapter |
| --- | --- | --- | --- |
| colour | 1280x800 | 1,132.5 ms | llvmpipe (LLVM 20.1.2, 256 bits), Vulkan |
| shaded | 1280x800 | 1,209.8 ms | llvmpipe (LLVM 20.1.2, 256 bits), Vulkan |
| wireframe | 1280x800 | 122.5 ms | llvmpipe (LLVM 20.1.2, 256 bits), Vulkan |
| colour | 1920x1080 | 1,676.0 ms | llvmpipe (LLVM 20.1.2, 256 bits), Vulkan |

**Hardware GPU timing is unverified.** These are CPU software-rasteriser
numbers and must not be read as GPU performance. The full-colour shader marches
self-shadow rays, horizon ambient occlusion (12 directions) and water per pixel,
so it costs more than the wireframe path on a CPU rasteriser.

## Editor, node graph and brush (v0.2.0)

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no display, no hardware GPU**. Command:
`scripts/bench-editor.sh`. Adapter reported by wgpu:
`llvmpipe (LLVM 20.1.2, 256 bits)`, Vulkan backend (Mesa lavapipe software
rasteriser). Release build. These are CPU software-rasteriser numbers for one
VM class; they are **not** hardware GPU timings and the editor was not run on a
physical GPU.

Preview benchmark (`terrane-app --bench-preview --width 1440 --height 900
--frames 5 --backend vulkan`, viewport 728x852): the default eight-node alpine
graph (512x512, 30,000-droplet hydraulic erosion, 12 thermal iterations with
strata 9) is evaluated once, then frames are rendered offscreen through the
same `LiveTerrain` + UI path as the window.

| Task | Time |
| --- | --- |
| Graph evaluation in editor (8 nodes, 512x512, includes 30k erosion) | 1,560 ms |
| Interactive frame at 0.4 preview scale (5 frames, average) | 82.3 ms |
| Interactive frame, first frame (includes first draw / warm-up) | 160.5 ms |
| Interactive frames after warm-up (4 frames) | 56.4 to 78.4 ms |
| Refine step at 0.65 scale | 139.2 ms |
| Refine to full 1.0 scale | 286.0 ms |
| Offscreen editor snapshot 1440x900 (process wall time) | 2.32 s |
| Offscreen editor snapshot 960x640 (process wall time) | 2.14 s |

CLI graph and brush paths (default eight-node alpine graph, 512x512):

| Task | Time | Notes |
| --- | --- | --- |
| `terrane graph run` 8 nodes, 512x512 | 1,766 ms | includes evaluation, save; JSON `elapsed_ms` 1,758.7 (evaluation only) |
| `terrane graph run --in` re-run from project | 1,589 ms | includes load, evaluation, save |
| `terrane brush` one raise dab, 512x512 | 23 ms | 18,464 affected cells, 18,450 changed; JSON `elapsed_ms` 1.64 ms, the rest is load/save of 5.2 MB |
| Maximum raise delta, strength 0.2 | 0.04999 | normalized height units (strength * 0.25 at the centre) |
| Mean raise delta | 0.01501 | normalized height units |

The preview strategy is reduced resolution (0.4 scale) while orbiting or
dragging, then a refine step at 0.65 and a full-resolution frame when idle. On
llvmpipe a 0.4-scale frame is still about 60 ms, so interaction is usable but
not smooth on this software rasteriser; on a hardware GPU this cost was not
measured. Snapshot images in `examples/renders/editor*.png` come from the
offscreen snapshot mode on llvmpipe, which is reliable on this headless VM.

The windowed path (`--smoke --frames 3`, real winit window under Xvfb) is run in
GitHub Actions CI on ubuntu-24.04 with lavapipe. It could not be run on the
build VM itself (no X server and no root to install Xvfb), so its timing is not
recorded here and the editor was run on one machine class only.

## Masks, splats and masked erosion (v0.3.0)

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no display, no hardware GPU**. Command:
`scripts/bench-masks.sh`. Release build of `terrane 0.3.0` and
`terrane-app 0.3.0`, single runs on 2026-12-18. The adapter reported by wgpu for
the editor rows is `llvmpipe (LLVM 20.1.2, 256 bits)`, Vulkan backend (Mesa
lavapipe software rasteriser). Every row is wall time from the shell around the
whole command, so it includes loading and saving the project unless noted; JSON
internal timings are shown where useful. These are CPU software-rasteriser
numbers for one VM class and **not** hardware GPU timings.

Base: fBm 1024x1024 (frequency 3, octaves 8, seed 7) with hydraulic erosion
(150,000 droplets, seed 3) run first; that preparation took 12,988 ms and its
four erosion maps are stored in the project.

### Mask generators (1024x1024, each saves the project)

| Task | Time |
| --- | --- |
| Mask generate `slope` (`min_deg` 0, `max_deg` 60) | 98 ms |
| Mask generate `height` (`low` 0.2, `high` 0.8) | 101 ms |
| Mask generate `curvature` (`strength` 8) | 131 ms |
| Mask generate `flow` (stored erosion flow map) | 163 ms |
| Mask generate `wetness` (`radius` 3, stored map) | 126 ms |
| Mask generate `noise` (seed 5, frequency 4, 5 octaves) | 195 ms |
| Mask paint one dab (center 0.5/0.5, radius 0.2, strength 0.8) | 175 ms |
| Mask generate `painted` (copy stored layer) | 210 ms |

### Mask operations (1024x1024, each saves the project)

| Task | Time |
| --- | --- |
| Mask op `combine` multiply (slope x noise, amount 1.0) | 180 ms |
| Mask op `invert` (slope) | 185 ms |
| Mask op `blur` radius 3 (flow) | 221 ms |
| Mask op `erode` radius 2 (noise) | 218 ms |
| Mask op `dilate` radius 2 (noise) | 279 ms |
| Mask op `levels` (height, inputs 0.1..0.9, gamma 1.2) | 250 ms |
| Mask export `flow` 1024x1024 8-bit PNG | 203 ms |

### Masked erosion (1024x1024)

| Task | Time | JSON `elapsed_ms` | Notes |
| --- | --- | --- | --- |
| Hydraulic erosion, 150,000 droplets, height mask | 12,252 ms | 12,168.96 | 981,341 eroded cells, 977,739 deposited cells, 293 waves |
| Thermal erosion, 40 iterations, strata 9, noise mask | 1,369 ms | 1,190.74 | 259,149 cells moved on the last iteration |

The unmasked hydraulic run used to prepare the base took 12,988 ms in the same
session; the masked run uses a height mask (`low` 0.35, `high` 0.75) and is not
slower in this single run (differences are within shared-VM noise). Both runs
use the same 150,000 droplets and seed 3.

### Splat maps (1024x1024)

| Task | Time | Output |
| --- | --- | --- |
| Splat assign `grass` constant | 299 ms | one material plane |
| Splat assign `rock` from slope mask (weight 0.9) | 321 ms | normalized 2 planes |
| Splat assign `snow` from height mask (weight 1.0) | 320 ms | normalized 3 planes |
| Splat export 3 planes + combined preview (4 PNG8) | 563 ms | grass 673,150 B, rock 673,028 B, snow 40,495 B, preview 900,528 B |

### Editor mask and splat painting (llvmpipe, 1440x900)

`terrane-app --bench-preview --width 1440 --height 900 --frames 5 --backend
vulkan` on the v0.3.0 default project (9-node graph, 512x512, three masks and a
four-material splat):

| Task | Time |
| --- | --- |
| Graph evaluation (9 nodes, 512x512, height-masked 30k-droplet erosion) | 2,031.1 ms |
| Interactive frame at 0.4 preview scale, first frame | 465.1 ms |
| Interactive frames after warm-up (4 frames) | 68.3 to 80.4 ms |
| Interactive average across 5 frames (includes first-frame warm-up) | 150.9 ms |
| Refine step at 0.65 scale | 148.2 ms |
| Refine to full 1.0 scale | 318.6 ms |
| Mask paint 10 dabs total | 3.09 ms |
| Mask paint average per dab | 0.31 ms |
| Splat paint 10 dabs total | 28.09 ms |
| Splat paint average per dab | 2.81 ms |

The graph-evaluation row is higher than the 0.2.0 row (1,560 ms for 8 nodes)
because the default project now has 9 nodes and evaluates a height mask feeding
hydraulic erosion. Mask and splat paint numbers are CPU brush updates from the
offscreen benchmark path; they do not include GPU upload or display frame time.
Showcase snapshots (1440x900) took about 3.2 s process wall time each on this
session (for example `splat-terrain.png` reported `elapsed_ms` 3,213.9 ms apart
from process start-up).

## Textures, albedo layers and bake (v0.4.0)

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no GPU**. Command: `scripts/bench-textures.sh`, release build of
`terrane 0.4.0` and `terrane-app 0.4.0`, single runs on 2026-12-18. Base: fBm
1024x1024 (seed 7, frequency 3, 8 octaves, world 4096 m, height scale 1150 m)
eroded with 150,000 droplets (seed 3), masks `slope`, `wet` and `snowline`, a
three-material splat map and three imported PNG textures (three 1024x1024
textures plus the merged project file is 55,576,268 bytes). Each CLI row
includes loading the project and saving it again unless noted.

### Texture import (load PNG, store RGBA8 in project, save)

| Task | Time |
| --- | --- |
| Import albedo texture 1024x1024 | 162 ms |
| Import roughness texture 1024x1024 | 175 ms |
| Import albedo texture 512x512 | 166 ms |

### Albedo stack and channel edits (1024x1024, each saves the project)

| Task | Time |
| --- | --- |
| Layer `colour` | 164 ms |
| Layer `texture` (triplanar, tiling 2, rotation 15 degrees) | 172 ms |
| Layer `splat_mask` (grass) | 199 ms |
| Layer `slope` (masked by `slope`) | 610 ms |
| Layer `height` | 244 ms |
| Layer `noise` (overlay blend, masked by `wet`) | 217 ms |
| Roughness channel with roughness texture | 222 ms |
| Normal channel setting | 197 ms |

The masked slope layer is slower because the CLI validates the complete stack
and serializes the 55 MB project with its three textures.

### Colour-map bake (1024x1024, six-layer stack, three textures)

| Task | Time | Output |
| --- | --- | --- |
| `bake` albedo + roughness + normal PNG | 781 ms | albedo 1,144,304 B, roughness 686,549 B, normal 5,202 B (JSON `elapsed_ms` 774.83) |
| `bake` albedo only | 753 ms | albedo PNG |
| `maps --maps albedo` | 730 ms | `albedo.png` |
| Deterministic repeat | same bytes | two bakes produced identical albedo PNG bytes (`cmp`) |
| `info` load project with 3 textures and stack | 113 ms | 55,576,268 B project file |

### Material render and editor preview (llvmpipe)

| Task | Time | Notes |
| --- | --- | --- |
| `render --mode colour` 1280x800 with baked albedo, roughness and normal | 1,390 ms wall | JSON `elapsed_ms` 947.42, `material: true`, adapter `llvmpipe (LLVM 20.1.2, 256 bits)`, backend Vulkan |
| Editor `--bench-preview` 1440x900, 5 frames, default 512x512 project | 82.7 ms interactive frame average | frames 153.4, 62.0, 65.1, 61.5, 71.6 ms; graph evaluation 1,704.0 ms; refine 0.65 scale 147.1 ms; full scale 282.0 ms |
| Editor mask paint average per dab / 10 dabs | 0.29 ms / 2.86 ms | CPU brush update, no GPU upload |
| Editor splat paint average per dab / 10 dabs | 3.00 ms / 30.00 ms | CPU brush update, no GPU upload |

The editor preview benchmark runs the built-in default project (no stored
textures); the Texture view and material-channel path were exercised by the
showcase snapshots (`editor-texture.png`, `editor-textured.png`), not timed as
a separate editor table. The material render includes baking (947 ms) and PNG
write inside its 1,390 ms wall time.

## River and road carving, mesh objects and object renders (v0.5.0)

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no GPU**. Command: `scripts/bench-carve.sh`, release build of
`terrane 0.5.0` and `terrane-app 0.5.0`, single runs on 2026-12-18. Base: fBm
1024x1024 (seed 7, frequency 2.6, 8 octaves, world 4096 m, height scale 1150 m)
generated in 121 ms (4,194,496-byte file). Each CLI row includes loading the
project and saving it again unless noted, so later rows include the stored
masks, rivers, roads and four objects (the final project file is
16,779,312 bytes). Render ran on `llvmpipe (LLVM 20.1.2, 256 bits)`, Vulkan
backend (Mesa lavapipe).

### Carving

| Task (1024x1024) | Wall time | Details |
| --- | --- | --- |
| `river carve` main (width 90 m, depth 30 m, meander 20 m, mask `river`) | 685 ms | 13,515 cells carved, max cut 116.67 m, mean cut 37.18 m; file 8,389,081 B |
| `river carve` tributary (width 45 m, depth 18 m, meander 8 m, mask `river`) | 351 ms | 8,903 cells carved, max cut 100.54 m, mean cut 36.96 m; file 8,389,299 B |
| `road carve` pass (width 28 m, shoulder 8 m, mode both, mask `road`) | 2,786 ms | 18,679 cells changed (9,246 cut, 9,433 fill), max cut 20.39 m, max fill 19.49 m; file 12,583,844 B |
| `road carve` causeway (width 24 m, mode fill, mask `road-fill`) | 1,345 ms | 7,806 cells filled, 0 cut, max fill 90.62 m; file 16,778,358 B |

### Mesh objects and scene export

| Task | Wall time | Details |
| --- | --- | --- |
| `object add` box / cylinder / cone / imported OBJ | 60 / 60 / 57 / 86 ms | each loads and saves the 16.8 MB project with embedded OBJ |
| `object list` | 32 ms | four objects |
| `object move` watchtower (position, rotation) | 59 ms | load, update, save |
| `export --format obj --max-vertices 512` with 4 objects | 209 ms | stride 3, 16,455,480 B, JSON `elapsed_ms` 176.53; OBJ has `o terrain` plus 4 object groups |
| `export --format stl --max-vertices 512` with 4 objects | 57 ms | 11,633,884 B, JSON `elapsed_ms` 12.65; 36 object triangles added |
| `info` load project v5 with 3 masks and 4 objects | 42 ms | 16,779,312 B project |

### Object render (llvmpipe)

| Task | Time | Adapter |
| --- | --- | --- |
| `render --mode colour` 1280x800 with 4 mesh objects (box, cylinder, cone, OBJ) | 1,923 ms wall (JSON `elapsed_ms` 1,877.88) | `llvmpipe (LLVM 20.1.2, 256 bits)`, Vulkan |

This is one CPU software-rasteriser run. No hardware GPU timing was measured,
and the 2048x2048 and larger grid cases were not benchmarked for carving,
object export or object rendering.

## Prompt to heightmap (v0.6.0)

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no GPU**. Command: `scripts/bench-prompt.sh`, release build of
`terrane 0.6.0`, single runs on 2026-12-18. Offline proposal uses the keyword
rules with no model and no network; applying runs graph evaluation (generators,
operations, hydraulic erosion with 100k to 180k droplets and thermal erosion),
then river or road carving, splat masks and albedo layers, and saves the v5
project. Wall time is from the shell and includes process start-up; JSON time
is the binary's own `elapsed_ms`. No render ran in this table, so llvmpipe is
not involved. The mock local model is the loopback server in
`crates/terrane-core/examples/mock_local_model.rs`; no real model ran.

| Task | Wall time | JSON `elapsed_ms` | Details |
| --- | --- | --- | --- |
| Offline proposal preview (`snowy mountain ridge with a river valley`) | 3 ms | n/a | writes nothing; 7-node graph proposal |
| Offline apply 512x512, mountain + river | 3,846 ms | 3,817.84 | river carved, 3 splat materials, 3 albedo layers; file 9,440,468 B |
| Offline apply 512x512 repeat (determinism check) | 3,190 ms | n/a | two project files are byte-identical (`cmp`) |
| Offline apply 1024x1024, mountain + river | 20,738 ms | 20,584.15 | river carved, mask stored; file 37,752,022 B |
| Offline apply 1024x1024, desert dunes | 21,485 ms | 21,380.73 | sand/rock splat; file 29,363,021 B |
| Offline apply 1024x1024, rolling hills + road | 25,885 ms | 25,726.70 | road carved, mask stored; file 37,751,996 B |
| Mock local model preview (loopback OpenAI-compatible server) | 3 ms | n/a | `source: model`, model `mock-local`, disclosure names model and endpoint |
| Mock local model apply 512x512, mountain + river | 3,186 ms | 3,154.28 | same apply cost as offline; file 9,440,468 B |
| `info` load prompt-built 1024x1024 project (graph, mask, river, splat, albedo) | 87 ms | n/a | 37,752,022 B project |

The offline preview and mock model preview both round to 3 ms wall in the
shell, which is dominated by process start-up; they only build and print the
plan. Most apply time is hydraulic erosion and the thermal pass in the graph,
as in the other tables on this VM. The model path was not run against a real
llama.cpp or Ollama server, so no real-model latency is reported.

## Interchange and tiles (v0.7.0)

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no hardware GPU**. Command: `scripts/bench-interchange.sh`,
release build of `terrane 0.7.0`, single runs on 2026-12-19. Raster exports
ran without a GPU. The render farm ran on Mesa lavapipe (`llvmpipe (LLVM
20.1.2, 256 bits)`, Vulkan). Wall time is from the shell and includes process
start-up; JSON time is the binary's own `elapsed_ms`. Peak memory is the
process `VmHWM` sampled from `/proc/<pid>/status` every 20 ms.

Base project for raster exports: 1024x1024 fBm with alpine hydraulic erosion
(20,971,747 B project with erosion, deposition, flow and wetness maps).

| Raster export, 1024x1024 | Wall time | JSON `elapsed_ms` | File size |
| --- | --- | --- | --- |
| `exr16` height (half float) | 61 ms | 18.15 | 2,113,944 B |
| `exr32` height (float) | 89 ms | 23.19 | 4,211,092 B |
| `tiff16` height (unsigned 16-bit) | 112 ms | 17.08 | 2,097,466 B |
| `tiff32` height (float) | 60 ms | 15.90 | 4,194,620 B |
| `geotiff32` height (float, geo tags) | 61 ms | 15.37 | 4,194,909 B |
| `exr32` flow (raw derivative float) | 54 ms | 10.65 | 4,211,088 B |
| `tiff32` flow (raw derivative float) | 58 ms | 14.50 | 4,194,618 B |

Tiled build, split and combine (4096x4096 world as 4x4 tiles of 1024, fBm +
ridged blend + curve):

| Task | Wall time | JSON `elapsed_ms` | Details |
| --- | --- | --- | --- |
| `tile build` 4096x4096, 16 tiles of 1024 | 6,948 ms | 6,943.60 | 16 tile files, 65 MiB folder, 4,194,496 B per tile, `tiles.json` 2,690 B; peak RSS 31,748 KiB |
| `tile combine` 16 tiles into one project | 287 ms | 272.99 | 67,109,056 B project; peak RSS 207,748 KiB |
| `tile split` 4096x4096 into 4x4 tiles | 590 ms | 579.50 | 16 tiles, 65 MiB folder; peak RSS 146,100 KiB |

The tile build peak RSS (about 31 MiB) is close to the process baseline plus
one 4 MiB tile and file buffers; the whole 4096x4096 world (64 MiB of float32
heights) is never held in memory. Combine and split do hold the whole world
plus tiles, so their peak RSS is about 203 MiB and 143 MiB.

Render farm, 2x2 tiles of 512, 720x450 colour render per tile, llvmpipe:

| Task | Wall time | JSON `elapsed_ms` | Details |
| --- | --- | --- | --- |
| `tile render --jobs 1` | 1,651 ms | 1,642.55 | 4 rendered, 0 skipped, 0 failed; mosaic 1,380,466 B |
| `tile render --jobs 2` | 1,482 ms | 1,476.51 | 4 rendered, 0 skipped, 0 failed; mosaic 1,380,466 B |

Two jobs on llvmpipe gave only a small gain (about 10 percent) for four small
tiles because each worker creates its own wgpu instance and llvmpipe already
uses the available CPU threads inside one render. The gain depends on tile
count, tile size and driver; no speedup is claimed for hardware GPUs.

## What is not measured

- Any hardware GPU (NVIDIA, AMD, Intel, Apple) render, editor or tile render
  farm time.
- macOS arm64 and Windows x86_64 run time; those binaries were built in CI but
  not executed on this VM.
- 8192x8192 grids (accepted by format and code, not benchmarked). Tiled builds
  were measured at 4096x4096; an 8192x8192 tiled build was not timed.
- Opening EXR, TIFF or GeoTIFF files in third-party viewers or GIS tools; no
  such tool was installed in the VM, so only the independent parser tests
  verify the files.
- Erosion on 4096x4096 (generation and memory were measured at 4096, erosion
  was measured at 1024 and 2048 only).
- Mask generators, mask ops, masked erosion and splat export at 2048x2048 or
  larger; those tables measure 1024x1024 only.
- Texture import, albedo layers, material-channel bake and textured renders at
  2048x2048 or larger; those tables measure 1024x1024 output (1280x800 render)
  only.
- Triplanar versus planar sampling speed separately, and normal-map shading
  with an imported normal texture (no normal-map generator exists in 0.4.0).
- Interactive editor frame rate on hardware GPUs, and windowed editor timing on
  the VM (the windowed smoke test runs only in CI under Xvfb).
- Windows and macOS windowed editor runs; the editor is source-only in the
  archives and its windowed path was verified by the Xvfb smoke test only.
- Carving, mesh-object export and object rendering at 2048x2048 or larger;
  those tables measure a 1024x1024 base and a 1280x800 render only.
- Object rendering on a hardware GPU, and the live editor viewport with mesh
  objects (the editor shows footprints in its Objects view; object renders use
  `terrane render` and the offscreen snapshots).
- Any real local model latency or reply quality for prompt-to-heightmap: the
  model path was measured only against the loopback mock server. Large model
  responses, prompt tokens per second and GPU-offloaded model inference were
  not measured.
- Prompt apply at 2048x2048 or larger; the prompt table covers preview and
  512x512 and 1024x1024 apply only.
- The editor Prompt panel as an interactive window; its offscreen snapshot and
  Xvfb smoke test exist, but no frame timing was measured with the panel open.
- Not built in 0.6.0 and therefore not measured: constructive solid geometry
  (subtract/union) for mesh objects, erosion masks for roads and rivers,
  EXR/TIFF exports, a normal-map generator and STL import.

## Extended erosion processes and plugins

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no GPU**. Command: `scripts/bench-erosion.sh`. Base terrain is
fBm (frequency 2.6, 8 octaves, seed 7); each operator uses its default
parameters with seed 7. Each row is wall clock from the shell and includes
loading the input and saving the output with its four maps; the binary's own
`elapsed_ms` is in the same table. Single runs in one session on a shared VM.
The plugin row is `terrane plugin run` with `examples/plugins/terrain_terrace.wasm`
(strength 1.0, frequency 0.05, aux_a 6, aux_b 0.02); its 1024 row uses
37,748,788 fuel of 537,070,912 and its 2048 row uses 150,994,996 of
1,000,000,000.

| Task (VM `tl9amwnysw`, 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM, llvmpipe not used) | 1024x1024 wall (JSON ms) | 2048x2048 wall (JSON ms) |
| --- | --- | --- |
| `process fluvial` | 3.398 s (3,365 ms) | 17.211 s (16,987 ms) |
| `process coastal` | 0.697 s (651 ms) | 3.041 s (2,821 ms) |
| `process wind` | 0.562 s (504 ms) | 2.286 s (2,038 ms) |
| `process glacial` | 2.377 s (2,318 ms) | 13.649 s (13,407 ms) |
| `process snow` | 3.027 s (2,763 ms) | 16.279 s (15,981 ms) |
| `process debris` | 2.992 s (2,930 ms) | 17.082 s (16,840 ms) |
| `plugin run terrain_terrace.wasm` | 0.145 s (122 ms) | 0.517 s (450 ms) |

Output project sizes: 1024x1024 with four maps is 20,971,747 bytes; the
plugin run writes height only (4,194,491 bytes). The plugin runs in the
`wasmi` interpreter on the CPU; no GPU is involved. These are software
numbers for one VM class, not hardware GPU timings.



## Public hardware GPU performance suite

`scripts/bench-gpu.sh` is the public benchmark for users to run on their own
machine. It needs a built release CLI:

```bash
cargo build --release --locked -p terrane-cli
scripts/bench-gpu.sh                    # 1024x1024 CPU/graph grid, default workloads
scripts/bench-gpu.sh --size 2048 --out gpu-bench.txt
```

The script runs hydraulic erosion (alpine preset), thermal erosion with
strata, the fluvial and debris process operators, a five-node graph evaluation
(fBm -> hydraulic -> fluvial -> thermal), one 1280x800 colour render and a 2x2
tile render farm (720x450 per tile, 2 jobs). It records the wgpu adapter,
backend and driver reported by Terrane, as well as the host OS, CPU and RAM,
and prints a markdown table. `TERRANE_BIN` selects another binary; `KEEP=1`
keeps the temporary work folder. Only the render and tile-farm rows use wgpu;
erosion, process and graph evaluation are CPU workloads. The JSON `driver` and
`driver_info` fields come from the wgpu adapter info and are also printed by
`terrane render --json`.

**No hardware GPU result has been measured yet.** This repository was built on
a VM with no GPU, so the only recorded run uses Mesa llvmpipe (software Vulkan
on the CPU). Hardware GPU numbers must be produced by users running the script
on their own hardware; do not treat the table below as a hardware GPU result.

VM: **Freebuff cloud VM `tl9amwnysw` - 2 vCPU AMD Ryzen 7 3800X, 3.8 GiB RAM,
Linux x86_64, no GPU**. Command: `scripts/bench-gpu.sh --size 1024 --out
examples/renders/gpu-bench-vm.txt` (single runs in one session on a shared VM,
not averages). Recorded output:

| Workload | Grid / output | Time | Adapter / notes |
| --- | --- | --- | --- |
| Host | - | - | OS: Linux 7.0.0-38-generic x86_64; CPU: AMD Ryzen 7 3800X 8-Core Processor; RAM: 3.8 GiB |
| Graphics adapter | - | - | llvmpipe (LLVM 20.1.2, 256 bits) [Vulkan], driver llvmpipe Mesa 25.2.8-0ubuntu0.24.04.5 (LLVM 20.1.2) |
| Hydraulic erosion (preset alpine) | 1024x1024 | 15300.8 ms | CPU; load + save included |
| Thermal erosion (40 iterations, strata 9) | 1024x1024 | 1211.4 ms | CPU; load + save included |
| Process: fluvial erosion (16 iterations) | 1024x1024 | 3587.8 ms | CPU; load + save included |
| Process: debris flow (8 iterations) | 1024x1024 | 1285.8 ms | CPU; load + save included |
| Node graph evaluation (fBm -> hydraulic -> fluvial -> thermal) | 1024x1024 | 17727.6 ms | CPU; 5 nodes; includes save |
| Offscreen render (colour, 1280x800) | 1280x800 | 1107.8 ms | wgpu: llvmpipe (LLVM 20.1.2, 256 bits) [Vulkan], driver llvmpipe |
| Tile render farm (2x2 tiles, 720x450, 2 jobs) | 2x2 tiles | 1194.9 ms | wgpu: llvmpipe (LLVM 20.1.2, 256 bits) [Vulkan]; 4 tiles rendered |

The adapter is `llvmpipe (LLVM 20.1.2, 256 bits)`, backend Vulkan, driver
llvmpipe, Mesa 25.2.8-0ubuntu0.24.04.5. These are software-rasteriser numbers
for one VM class, not hardware GPU timings.
