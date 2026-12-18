# Decisions

Short records of the choices behind Terrane 0.1.0. Each entry says what was
decided and why.

## D1. Rust workspace with four crates, no editor in 0.1.0

`terrane-core` holds all data and CPU algorithms, `terrane-render` owns wgpu and
the shaders, `terrane-cli` provides the `terrane` binary and `terrane-mcp`
provides the MCP server library and `terrane-mcp` binary. No crate depends on a
window system. A future `terrane-app` editor will depend on core and render
without changing their public shapes, and the CLI/MCP can reuse the same core.

## D2. Normalized float32 heights with separate metric metadata

Heights are stored in `[0, 1]` and converted to metres only at the edges
(meshes, renders, metadata display). This keeps erosion, noise and operations
resolution-independent and makes the file format compact and stable. World
size, height scale and sea level live in metadata and can be changed with
`set-meta` without touching the grid.

## D3. Custom `.terrane` format, not a container of PNG/TIFF

A dense float32 grid needs no compression to load fast; 2048x2048 with five
channels loads in about 0.13 s including a full CRC32 pass on the test VM. The
format is a fixed 16-byte preamble, a JSON header and one little-endian payload
so that a reader in another language is simple to write. Version is explicit;
unknown versions and corrupt files return specific `file format error` messages.
CRC32 is checked over header and payload.

## D4. Bit-identical results for any thread count

Generators, operations, thermal erosion, maps and meshes write each output cell
independently from inputs, so thread count cannot change values or rounding.
Hydraulic erosion is trickier because droplets read each other's height
changes. It uses waves: all droplets in a wave read a snapshot of height,
erosion and deposition in parallel and produce sparse deltas; deltas are then
applied in strict droplet order on the main thread. Result is independent of
thread count. `wave_size` changes the batch size and is documented as part of
the parameters, not as a thread setting.

Thread-count determinism is checked in tests with 1, 2 and 4 threads and byte
comparison of outputs. Cross-platform last-bit determinism is not claimed because
libm functions can differ between platforms.

## D5. Wave-batched droplets instead of a lock-free grid

Lock-free or atomic accumulation over a shared grid is faster at low droplet
counts but makes results depend on thread scheduling. Wave batching keeps a
deterministic order, scales on all cores for the droplet simulation, and costs
one snapshot copy per wave. At 1024 and 2048 measured here, it is fast enough
for interactive-style batch work (8.7 s for 150k droplets at 1024).

## D6. Erosion maps stored in the file

Erosion, deposition, flow and wetness are computed during the run and saved as
four extra f32 channels. This makes `maps`, `export` and `render` able to tint
materials (sediment, scars, wetness, flow) without re-running erosion. The cost
is file size (5x height data when maps exist); files without erosion stay at one
channel.

## D7. wgpu 0.20 pinned, Vulkan/Metal/DX12 first, GL fallback

wgpu 0.20.1 with wgpu-hal is pinned in the lockfile for reproducible builds. The
original renderer tried GL first; on a headless Linux machine without EGL that
path panicked inside wgpu before a surface even existed. `auto` now tries native
backends (Vulkan, Metal, DX12) first and only then GL. `--backend gl` remains as
an explicit fallback for machines that need it. The renderer draws to an
offscreen texture and reads it back, so it needs no window or display server;
this was verified on llvmpipe Vulkan.

## D8. Full-screen raymarch for terrain instead of a triangle mesh

Rendering the heightfield in a fragment shader with bilinear height sampling
avoids tessellation, handles arbitrary resolution without vertex buffers, and
lets self-shadow, horizon AO and water depth sample the same heightfield. Cost
is per-pixel marching; on llvmpipe this is still about 0.9 s for 1280x800. The
wireframe mode uses the same camera with a procedural grid line shader instead
of a large line vertex buffer.

## D9. Open sea for island terrains, tile water otherwise

A sea plane clipped to the terrain tile shows a visible square edge in renders.
When more than 75% of the border cells are at or below sea level, the terrain is
treated as an island and the water plane is extended far past the tile so the
sea runs to the horizon (depth clamps to the edge cells, which are under water).
Closed terrains keep tile-clipped water to avoid flooding heights at the border.
The UI and API do not expose this as a separate switch in 0.1.0.

## D10. Presets are ordinary pipelines

Presets (`alpine`, `island`, `canyon`, `badlands`, `dunes`) are plain Rust data
in `terrane-core::presets`: generator, operation and erosion parameters, not
special-case code. `terrane presets --json` prints the exact parameters, so
preset output can be reproduced and modified with normal commands.

## D11. MCP tools map one-to-one to CLI commands

Each tool takes a flat JSON argument object with snake_case names matching CLI
long flags (`world_size_m`, `droplets`, `max_vertices`), validates types and
ranges, and calls the same core functions as the CLI. `terrane_render` returns
JSON text plus an image content block with base64 PNG. This keeps CLI, MCP and
batch behavior identical and makes the protocol test suite also cover argument
validation.

## D12. Tests run without a GPU by default, CI forces GPU checks

GPU render tests skip when no Vulkan adapter is available so contributors can
run `cargo test` on any machine. Setting `TERRANE_TEST_GPU=1` turns a missing
adapter into a failure; CI installs Mesa lavapipe and sets it, so the renderer
is always exercised in CI. On this release's VM all GPU tests ran on llvmpipe
Vulkan.

## D13. Benchmarks are scripts, numbers are recorded with the VM

`scripts/bench-core.sh`, `scripts/bench-render.sh` and `scripts/bench-all.sh`
print host, CPU, core count, RAM and the adapter string. `docs/PERFORMANCE.md`
names the VM in every table heading and separates measured facts from things
that were not measured (hardware GPU timing, macOS/Windows runtime, 8192 grids).

## D14. CI on Linux, release binaries on native runners

`ci.yml` runs fmt, clippy (`-D warnings`), tests with lavapipe and a headless
render smoke test on ubuntu-24.04. `release.yml` builds each platform on its
native runner (ubuntu-22.04 for older glibc, macos-14 arm64, windows-2022),
uploads archives as artifacts, and a final job builds the source archive from
the tag, writes `.sha256` files and `SHA256SUMS.txt`, extracts release notes
from `docs/CHANGELOG.md` with `awk` and uploads all nine assets with `gh`.
Release notes are never typed separately. The job is idempotent: it edits an
existing release if one was created first from the GitHub UI.

## D15. MIT license, no telemetry, no paste hosts

Terrane is MIT licensed with no network calls in any crate. Build and release
notes stay in the repository and GitHub release; nothing is sent to paste bins.
