# Changelog

All notable changes to Terrane are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
Terrane uses [Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-18

First public release: **Heightfield core and erosion**.

### Added

- **Heightfields**: dense float32 grids from 16x16 up to 8192x8192, deterministic
  seeds, metadata (name, world size in metres, height scale, sea level, seed) and
  a native `.terrane` v1 file format: `TERRANE\0` magic, version, length-prefixed
  JSON header, little-endian f32 payload (height plus optional erosion,
  deposition, flow and wetness channels) and a CRC32 checksum. Older versions,
  unsupported channels, truncated payloads and checksum mismatches return clear
  errors instead of panics.
- **Procedural generators**: gradient fBm, ridged multifractal, billow, domain
  warp, island mask (radial or noise-based), terraces and gradient. All run on
  every CPU core and give bit-identical output for any thread count.
- **Operations**: add, multiply, blend, min, max, clamp, curve, levels, invert and
  autolevel, applied as a JSON pipeline (`--ops` or `--ops-file`).
- **Hydraulic erosion**: wave-batched droplet simulation with inertia, sediment
  capacity, erosion rate, deposition rate, evaporation, gravity, minimum slope,
  brush radius, seed, maximum steps and wave size. Turbulence is seeded per
  droplet; there is no grid-axis bias. Erosion, deposition, flow accumulation and
  wetness maps are stored in the `.terrane` file and exposed by CLI and MCP.
  Output is bit-identical for any thread count; `wave_size` only changes batching.
- **Thermal erosion**: talus-angle relaxation with optional rock hardness from a
  grayscale PNG or procedural strata layers, so hard beds show as cliffs and
  ledges.
- **Maps and exports**: 16-bit grayscale PNG heightmaps, 8-bit PNG maps for
  shaded relief, colour, flow, erosion, deposition and wetness (colour ramps by
  default, grayscale with `--grey`), RAW R16 and R32, OBJ and binary STL meshes
  with explicit vertex stride or automatic stride for large grids.
- **Offscreen renderer** (`terrane-render`, wgpu 0.20): hillshade lighting,
  raymarched terrain self-shadow, horizon-based ambient occlusion, elevation /
  slope / curvature materials (rock, grass, sand, snow, sediment, water), open
  sea for island terrains, wireframe mode, haze and exposure controls. Runs
  headless on Mesa lavapipe (llvmpipe) with no display.
- **CLI** (`terrane`): `new`, `gen`, `erode`, `thermal`, `info`, `maps`, `export`,
  `render`, `set-meta`, `batch`, `mcp` and `presets`, with `--json` output on every
  command, runnable presets (alpine, island, canyon, badlands, dunes) and clear
  error messages.
- **MCP server** (`terrane mcp` or `terrane-mcp`): newline-delimited JSON-RPC 2.0
  over stdio with `initialize`, `ping`, `tools/list` and `tools/call`. Nine tools
  with JSON input schemas cover presets, generation, hydraulic and thermal
  erosion, info, metadata, maps, export and rendering (render returns JSON plus a
  base64 PNG).
- **Tests**: 157 tests across the workspace (core determinism, format corruption,
  erosion and thermal sanity, maps and meshes, CLI, MCP protocol, renderer).
- **Showcase**: eight renders in `examples/renders` produced by
  `scripts/build-showcase.sh` with the release binary.
- **Benchmarks**: `scripts/bench-core.sh`, `scripts/bench-render.sh` and
  `scripts/bench-all.sh`, with results recorded in `docs/PERFORMANCE.md`.
- **Docs**: README, `docs/SPEC.md`, `docs/ROADMAP.md`, `docs/DECISIONS.md`,
  `docs/CLI.md`, `docs/MCP.md`, `docs/PERFORMANCE.md`, `docs/CONTRIBUTING.md` and
  `docs/BRAND.md` (Meridian palette).
- **CI and release workflows**: `ci.yml` (fmt, clippy, tests, headless render
  smoke), `release.yml` (Linux x86_64, macOS arm64 and Windows x86_64 archives,
  source archive, `.sha256` files, `SHA256SUMS.txt`, release notes extracted from
  this file) and a manual `showcase.yml`.

### Notes

- The interactive editor is not part of this release. It is planned for a later
  version; see `docs/ROADMAP.md`. The crate layout leaves room for a future
  `terrane-app` crate.
- Measured numbers come from a 2-vCPU cloud VM using llvmpipe (software Vulkan).
  Hardware GPU timing and the macOS and Windows binaries were not run on the
  build VM; see `docs/PERFORMANCE.md`.
- No prebuilt binaries were code-signed or notarised.

[0.1.0]: https://github.com/opencodepers/terrane/releases/tag/v0.1.0
