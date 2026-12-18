# Terrane

**A free, MIT, native terrain studio: procedural heightfields, erosion, maps, meshes and offscreen renders. Rust + wgpu. No web wrapper, no Python.**

[![CI](https://github.com/opencodepers/terrane/actions/workflows/ci.yml/badge.svg)](https://github.com/opencodepers/terrane/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/opencodepers/terrane)](https://github.com/opencodepers/terrane/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 1.88](https://img.shields.io/badge/rust-1.88-orange.svg)](rust-toolchain.toml)

![Island colour render](examples/renders/colour.png)

## What it is

Terrane is a terrain tool in the class of World Machine, Gaea and World Creator,
built as a native command line program and a stdio MCP server. It is also a
Rust workspace that a desktop editor can sit on later.

Version 0.1.0 is **Heightfield core and erosion**:

- Dense float32 heightfields from 16x16 up to 8192x8192 with a fast native
  `.terrane` v1 file format (JSON header, binary payload, CRC32 checksum).
- Procedural generators: fBm, ridged multifractal, billow, domain warp, island,
  terraces and gradient, with ten operations to combine them.
- Hydraulic erosion with dendritic channels, sediment transport and deposition,
  plus stored erosion, deposition, flow and wetness maps.
- Thermal erosion with talus angle and optional rock hardness (PNG or procedural
  strata) for cliffs and ledges.
- Maps and exports: 16-bit PNG heightmap, 8-bit shaded/colour/flow/erosion/
  deposition/wetness PNGs, RAW16, RAW32, OBJ and binary STL with vertex stride.
- A wgpu offscreen renderer: hillshade, raymarched self-shadow, horizon ambient
  occlusion, elevation/slope/curvature materials, water, haze and wireframe. It
  works headless on llvmpipe with no display.
- A CLI with JSON output and an MCP server with nine tools for every main
  operation.

The interactive editor is **not** in 0.1.0. It is first on the
[roadmap](docs/ROADMAP.md).

## Install

Prebuilt archives are on the [Releases page](https://github.com/opencodepers/terrane/releases/tag/v0.1.0):

| Platform | Asset |
| --- | --- |
| Linux x86_64 | `terrane-v0.1.0-linux-x86_64.tar.gz` |
| macOS arm64 (Apple silicon) | `terrane-v0.1.0-macos-arm64.tar.gz` |
| Windows x86_64 | `terrane-v0.1.0-windows-x86_64.zip` |
| Source | `terrane-v0.1.0-source.tar.gz` |

Each archive has a `.sha256` file and `terrane-v0.1.0-SHA256SUMS.txt` lists all
four. Unpack, then check the binary:

```bash
tar -xzf terrane-v0.1.0-linux-x86_64.tar.gz
./terrane-v0.1.0-linux-x86_64/terrane --version   # terrane 0.1.0
```

The archives contain `terrane` and `terrane-mcp` (plus `LICENSE` and this
README). No admin rights and no runtime installer are needed. On Linux the
renderer needs a Vulkan or OpenGL driver; Mesa lavapipe is enough on a headless
server.

Build from source with Rust 1.88.0 (pinned in `rust-toolchain.toml`):

```bash
cargo build --release --locked
./target/release/terrane --version
```

## Quickstart

```bash
# Make a preset terrain (generator, hydraulic erosion, thermal erosion)
terrane new --preset alpine --size 1024 --out alpine.terrane

# Or generate and erode step by step
terrane gen --out hills.terrane --generator fbm --size 1024 --seed 7 \
  --ops '[{"op":"blend","layer":{"kind":"generator","generator":{"type":"ridged","seed":38,"frequency":3.2,"octaves":8}},"amount":0.45}]'
terrane erode --in hills.terrane --out hills.terrane --droplets 150000 --seed 3
terrane thermal --in hills.terrane --out hills.terrane --talus 35 --strata 9

# Inspect, export maps and a mesh, render a PNG
terrane info --in hills.terrane --json
terrane maps --in hills.terrane --out-dir maps
terrane export --in hills.terrane --out hill.obj --format obj --max-vertices 512
terrane render --in hills.terrane --out hills.png --mode colour --width 1440 --height 900

# MCP server over stdio
terrane mcp
```

All commands accept `--json`. `terrane batch --file plan.json` runs a list of
jobs in one process. See [docs/CLI.md](docs/CLI.md) and [docs/MCP.md](docs/MCP.md).

## Showcase

All images come from the release binary through
[`scripts/build-showcase.sh`](scripts/build-showcase.sh). Erosion before/after
uses the same terrain, camera, sun and exposure:

| Before erosion | After hydraulic and thermal erosion |
| --- | --- |
| ![Before](examples/renders/erosion-before.png) | ![After](examples/renders/erosion-after.png) |

| Shaded relief | Ridge close-up |
| --- | --- |
| ![Shaded relief](examples/renders/shaded.png) | ![Ridges](examples/renders/ridges-closeup.png) |

| Large overview | Flow accumulation map |
| --- | --- |
| ![Overview](examples/renders/overview-large.png) | ![Flow](examples/renders/flow.png) |

![Wireframe](examples/renders/wireframe.png)

## Measured numbers

Measured on the **Freebuff cloud VM `tl9amwnysw`**: 2 online vCPUs of an
AMD Ryzen 7 3800X, 3.8 GiB RAM, Linux 7.0.0-38-generic x86_64, no display.
Renders ran on **llvmpipe (LLVM 20.1.2, 256 bits)**, Mesa's software Vulkan
driver. Release build, single run per row; a shared VM adds about 10 to 30
percent run-to-run noise on the slower rows. Full tables and caveats are in
[docs/PERFORMANCE.md](docs/PERFORMANCE.md).

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM, llvmpipe) | Time |
| --- | --- |
| Generate domain warp 1024x1024 | 0.20 s |
| Generate domain warp 2048x2048 | 0.79 s |
| Generate fBm 4096x4096 (peak RSS 132 MB) | 1.80 s |
| Hydraulic erosion 1024x1024, 150,000 droplets | 11.41 s |
| Hydraulic erosion 2048x2048, 300,000 droplets | 54.73 s |
| Thermal erosion 1024x1024, 40 iterations + strata | 1.33 s |
| Save / load 2048x2048 with 4 maps | 0.23 s / 0.12 s |
| Export 7 PNG maps 2048x2048 | 8.31 s |
| Render 1280x800 colour (llvmpipe) | 1.13 s |
| Render 1920x1080 colour (llvmpipe) | 1.68 s |
| Render 1280x800 wireframe (llvmpipe) | 0.12 s |

Hardware GPU render timing has **not** been measured.

## Limits and honest notes

- **No editor yet.** 0.1.0 is CLI, libraries and MCP. Interactive editing, node
  graphs, masks and splat maps are planned (see [ROADMAP](docs/ROADMAP.md)).
- **CPU only.** All generation and erosion run on the CPU. The renderer uses
  wgpu; it was tested on llvmpipe (Vulkan software) and not on real GPU hardware
  in this release's build environment.
- **Platforms.** The Linux archive was unpacked and run on this VM
  (`terrane --version` prints `terrane 0.1.0`). The macOS arm64 and Windows
  x86_64 archives are built by GitHub Actions runners and were not executed on
  this VM, so they are unverified at runtime. Binaries are not code-signed or
  notarised.
- **Determinism.** Same seed and parameters give bit-identical results for any
  thread count on the same build and platform. Cross-platform bit-identity is not
  claimed because libm `sin`/`cos`/`pow` can differ in the last bit between
  platforms.
- **Grid size.** 16 to 8192 per side. 4096x4096 was generated and measured;
  8192x8192 is accepted by the format and code but was not benchmarked.
- **Water plane.** Island presets (most of the border below sea level) draw an
  open sea to the horizon. Closed terrains draw water only inside the tile.
- **Benchmarks** are single runs on a shared cloud VM, not averages with error
  bars. They describe this VM, not your hardware.
- **Meshes.** OBJ and STL use a vertex stride; for large grids pick
  `--max-vertices` or `--stride` deliberately so the mesh stays manageable.

## Documentation

- [docs/SPEC.md](docs/SPEC.md) - formats, algorithms, outputs and guarantees
- [docs/ROADMAP.md](docs/ROADMAP.md) - what ships next, up to v1.0.0
- [docs/CHANGELOG.md](docs/CHANGELOG.md) - release notes for 0.1.0
- [docs/DECISIONS.md](docs/DECISIONS.md) - design choices and why
- [docs/CLI.md](docs/CLI.md) - every command and flag
- [docs/MCP.md](docs/MCP.md) - MCP protocol and tool reference
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md) - benchmark method and full results
- [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) - build, test and style rules
- [docs/BRAND.md](docs/BRAND.md) - Meridian palette and brand rules

## License

MIT. See [LICENSE](LICENSE).
