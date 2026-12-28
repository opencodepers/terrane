# Decisions

Short records of the choices behind Terrane. Entries D1 to D15 were written
for 0.1.0; D16 to D21 cover 0.2.0; D22 to D27 cover 0.3.0; D28 to D34 cover 0.4.0. Each entry says what
was decided and why.

## D1. Rust workspace with four crates, no editor in 0.1.0

`terrane-core` holds all data and CPU algorithms, `terrane-render` owns wgpu and
the shaders, `terrane-cli` provides the `terrane` binary and `terrane-mcp`
provides the MCP server library and `terrane-mcp` binary. No crate depends on a
window system. A future `terrane-app` editor will depend on core and render
without changing their public shapes, and the CLI/MCP can reuse the same core.

D1 was superseded in 0.2.0 by D16: the workspace now has a fifth crate,
`terrane-app`, which depends on core and render only.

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

## D16. Fifth crate `terrane-app` with a custom immediate-mode UI

The editor is a new workspace crate, `terrane-app`, using winit 0.30 for the
window and wgpu 0.20 for drawing. It depends on `terrane-core` and
`terrane-render`; no UI code lives in those crates. The UI is drawn by a small
custom immediate-mode renderer (one instanced quad pipeline in `ui.rs` with
solid, bitmap-font and scene-image modes) instead of egui or another toolkit.
This keeps the dependency tree small and deterministic, gives exact control
over the Meridian look and lets the same draw code render to a window or to an
offscreen texture for snapshots. Type is a built-in 5x7 bitmap font built into
a texture atlas; icons are drawn lines and shapes, with no emoji or typed glyph
icons.

## D17. `.terrane` version 2 embeds the node graph as JSON

Version 2 keeps the v1 preamble, payload layout and CRC32 unchanged and adds
one optional `graph` field to the JSON header. Readers accept v1 and v2; writers
always write v2. A version 1 file loads with `graph = None` and is rewritten as
v2 on the next save; in the editor it gets a minimal starter graph so the user
can re-run generation. The graph is validated on load and on save, so an
invalid graph never reaches disk. Keeping graph JSON in the header means the
existing single-pass payload code, maps, exports and all CLI/MCP commands keep
working on project files with no format branch. Section 2.1 of SPEC.md is the
schema.

## D18. One graph evaluator in `terrane-core::graph`

`NodeGraph::run` validates the graph, topologically orders only the output
node's ancestors, and evaluates each node with the same core functions as the
CLI: generators, `apply_op` (new, shared by `apply_ops` and graph operation
nodes), `erode_hydraulic` and `erode_thermal` with
`strata_hardness(seed + 41, N)`. Connected scalar/mask inputs override the
matching stored parameter before `apply_op`, and unconnected inputs keep the
stored value, so a graph with no overrides matches the equivalent `gen --ops`
pipeline bit for bit. Tests compare graph output bytes with CLI `gen` output
and editor evaluation with `NodeGraph::run`. The graph schema allows
unreachable nodes (so adding a node in the editor does not invalidate the
project); only the output ancestors are evaluated.

## D19. Brush edits in core, snapshot undo in the editor

Brush formulas live in `terrane-core::brush::apply_brush` so the editor, CLI,
MCP and batch share one deterministic implementation. A dab is a normalized
center, radius as a fraction of the tile, strength in `0..=1`, smoothstep
falloff, raise/lower capped at 0.25 per dab, 3x3 smooth and flatten to a target
or the weighted mean under the brush; output clamps to `[0, 1]` and erosion
maps are untouched. The editor uses snapshot undo/redo capped at 32 entries
(graph plus heightfield per snapshot) and records one step per drag via
`begin_drag`/`end_drag`, which keeps the implementation simple and exact
(heights restore bit for bit) at the cost of memory proportional to grid size
times history depth.

## D20. Realtime preview: reduced resolution while interacting, then refine

While orbiting or dragging, the viewport renders the terrain shader at reduced
preview resolution; when the pointer is idle the preview steps to a mid
resolution and then to full resolution. On the software Vulkan (llvmpipe) test
VM even the reduced frame is slow (see PERFORMANCE.md), so these numbers
describe CPU rasterisation only. `--bench-preview` measures interactive
(0.4 scale), mid (0.65) and full (1.0) frames through the same offscreen path
as the window, and `--snapshot` renders the full UI offscreen to PNG.

## D21. Windowed path tested under Xvfb in CI; still renders are offscreen

The editor cannot open a window on the headless build VM (no X server and no
sudo to install Xvfb), so its windowed event loop is exercised only in CI: the
workflow installs `xvfb` and runs `xvfb-run ... terrane-app --smoke --frames 3
--backend vulkan`, which opens the winit window on llvmpipe, renders frames,
applies a brush dab and an undo and exits with a JSON result. Showcase images
(`examples/renders/editor*.png`) come from the offscreen snapshot mode of the
release binary through `scripts/build-showcase.sh`, which uses the same layout
and draw code as the window. This is stated in PERFORMANCE.md: the editor was
run on one machine class and macOS/Windows windowed runs are unverified.

## D22. `.terrane` version 3 stores masks and splat planes as payload channels

Version 3 keeps the v1/v2 preamble, JSON header, float32 payload and CRC32.
The JSON header gains optional `masks` (ordered names) and `splat`
(`{"materials": [...]}`) fields. Each mask is a float32 payload channel named
`mask:<name>` and each splat weight plane is a channel named `splat:<material>`,
written after height and the four erosion maps in header order. Float32 keeps
mask values exact across save/load and keeps the format one-pass and
little-endian; 8-bit quantisation happens only at PNG export. Readers accept
v1, v2 and v3; writers always write v3. A v1 or v2 file loads with no masks or
splat and rewrites cleanly as v3. Mask and material names must be non-empty,
unique and must not contain `:`. Channel and metadata consistency is validated
on load and save; mask/splat channels in a v1/v2 file are rejected.

## D23. Masks are normalized editable data in the project

A `MaskLayer` is a named grid of float32 values in `0..=1` with the same
width and height as the project heightfield. Masks live in `Project::masks` and
in the editor state, so they are editable data, not derived caches. The seven
generators are slope (angle in degrees mapped between `min_deg` and `max_deg`),
height (normalized height between `low` and `high`), curvature
(`0.5 + (h - mean8) * strength`), flow (stored flow map when present, else a
deterministic D8 accumulation normalized on a log scale), wetness (stored
wetness map when present, else blurred D8 flow), fBm noise in `0..=1`, and
painted (copies a stored layer by name). The six operations are combine
(add, multiply, min, max, subtract, screen with an amount), invert, box blur,
ero/morph and dilate (separable min/max filters), and levels. All are
parallel per cell or separable, so results are deterministic for any thread
count.

## D24. Mask inputs limit generators, operations and erosion

Mask grid ports use a new graph port type `mask_field`; the existing scalar
`mask` type is unchanged so v2 graphs still validate. Generator, operation,
hydraulic erosion and thermal erosion nodes gain an optional `mask` input.
A generator mask blends generated terrain toward 0.5: `0.5 + (h - 0.5) * m`, so
0 is neutral flat ground and 1 is the full generated value. An operation mask
blends between the input and the operation result: `before + (after - before) * m`.
A hydraulic mask multiplies erosion and deposition per cell (flow is still
recorded everywhere so flow/wetness maps stay complete). A thermal mask scales
the relaxation delta per cell. Direct CLI/MCP paths use the same
`erode_*_masked` and `apply_op` functions, so graph and CLI results are
bit-identical. Mask value 0 leaves heights unchanged; mask value 1 matches the
unmasked run.

## D25. Splat maps store normalized per-material weights

A `SplatMap` has ordered material names and one float32 weight plane per
material with the same grid size. Every cell normalizes so weights sum to 1;
an empty cell falls back to the first material. `assign_from_mask` blends or
replaces a material plane from a mask and normalizes; painting adds a soft dab
to one material and fades the others in proportion, then normalizes. Export
writes one 8-bit grayscale PNG per material (`round(weight * 255)`) plus a
combined 8-bit RGB preview using a fixed eight-colour material palette
(grass, sand, rock, snow, water, earth, moss, clay by plane index).

## D26. Mask and splat nodes in the node graph

The graph schema stays `terrane-graph` version 1 because all 0.2.0 fields and
node kinds remain valid. New node kinds are `mask_generator` (outputs
`mask_field`) and `mask_operation` (inputs `a`, plus `b` for combine).
Terrain-derived mask generators take an optional-required `height` input;
`painted` looks up the named layer from the project masks passed to
`NodeGraph::run_with_masks`. `NodeGraph::run` calls it with no masks so old
graphs behave unchanged. `terrane-app` evaluates with its stored masks, and
CLI/MCP `graph run` pass the project masks, keeping all paths deterministic.

## D27. Editor mask/splat view uses the terrain shader overlay

Mask and splat viewing reuses the existing terrain shader via an optional
overlay colour texture in `LiveTerrain::set_overlay`: mask view shades the
grayscale mask as albedo, splat view uses the weighted material preview
colours, and water is hidden in those views. Offline `terrace render` output
is unchanged. The editor has a compact `MASKS / SPLATS` panel with view,
mask, material and assign/generate/op buttons; tools Mask and Splat paint the
active layer with the same smooth dab falloff as terrain brushes, recorded as
one undo step per drag. The editor remains source-only in the prebuilt
archives, as in 0.2.0.

## D28. `.terrane` version 4 stores textures as RGBA8 after the float channels

The header gains two optional fields: `textures` (ordered list of `name`,
`kind`, `width`, `height`) and `albedo` (`AlbedoConfig` with `layers`,
`roughness` and `normal`). The payload keeps the v3 float32 channel layout and
then appends each texture's raw RGBA8 pixels in header order (`width * height *
4` bytes each). RGBA8 keeps the format simple, lossless for PNG imports and
trivially checksummed; the cost is size (uncompressed textures). Readers 0.4.0
accept versions 1 to 4; writers always write version 4. Files without textures
or albedo are byte-compatible with v3 apart from the version number. The
`albedo` key is omitted when the stack is empty and has no channel textures,
and `textures` is omitted when empty, so plain projects stay small. Headers in
v3 or older files that contain `textures` or `albedo` are rejected.

## D29. Textures are generic RGBA8 with a channel kind

A `Texture` has `name`, `kind` (`albedo`, `roughness`, `normal`), `width`,
`height` and RGBA8 `pixels`. `Texture::from_png` accepts 8/16-bit gray, gray
alpha, RGB, RGBA and palette PNGs through the `png` crate with `EXPAND`
transformations; 16-bit samples use their high byte. Names must be unique and
must not contain `:`. A `TextureRef` adds `tiling`, `scale`, `rotation_deg` and
`triplanar`; references are validated against the stored kind so an albedo
layer cannot sample a roughness texture. Textures are baked into the project
rather than linked by path, so projects stay portable and deterministic.

## D30. Texture sampling: repeat wrapping, rotation, triplanar weights

For a cell at normalized tile coordinates `(u, v)`, frequency is
`tiling * scale`; coordinates are centred at 0.5, scaled, rotated by
`rotation_deg`, shifted back and sampled bilinearly with repeat wrapping
(texel edges clamp within the tile). Planar mode uses `(u, v)`. Triplanar mode
blends the top projection (`u, v`) with two side projections that use the same
horizontal coordinate and `1 - y_norm` vertically, where `y_norm` is height in
metres divided by world size. Weights are `|n|^4` of the cell normal
(normalized), so flat ground is top-projected and steep faces use the side
projection. This is a weighted colour blend, not a tangent-space normal
reconstruction.

## D31. Albedo stack blending and layer masks

Layers run bottom to top. Each layer produces a colour and a coverage value:
coverage is 1 for colour/noise/texture layers, the normalized slope or height
ramp between the layer bounds, the splat material weight for splat-mask
layers, and the lookup value for an optional layer mask (`mask` layer name or
`splat` material weight). Alpha is `opacity * coverage * layer_mask`. Blend
modes: `normal` (replace), `multiply`, `add`, `screen` and `overlay` (per
channel, using the destination to choose the overlay branch), then linear
mix by alpha and clamp to `0..=1`. Without a splat map the base colour is a
neutral `(0.55, 0.53, 0.50)`; with a splat map the base is the normalized
material colour preview, so a project with only a splat map still bakes a
sensible colour map. Disabled layers remain in the stack and are skipped.

## D32. Material channels: baked maps and renderer blending

`RoughnessConfig` has `base` (default 0.55), optional roughness texture
reference and `strength` (default 0.5): the sampled texture luminance deviates
from 0.5 and is scaled by strength, then added to the base. `NormalConfig` has
an optional normal texture and `strength` (default 1.0); the baked normal is
`0.5 + (sample - 0.5) * strength`, flat `(128, 128, 255)` when no texture is
present. Baking computes all three channels per cell in parallel with rayon;
each cell is independent so output is identical for any thread count. The
renderer takes an optional `MaterialMaps` grid (albedo RGB8, roughness f32,
normal RGB8, with per-channel presence flags). When present, colour mode uses
baked albedo as the base surface colour, roughness scales specular strength and
power, and a present normal map perturbs the shading normal; without material
data the shader path is unchanged. Albedo is stored and sampled as sRGB-like
8-bit colour, consistent with the existing land materials.

## D33. Bake output: separate channel PNGs and the existing maps/export paths

`bake` writes the albedo colour map to `--out` and optional roughness/normal
PNGs to `--roughness` and `--normal`. `BakedColor::export_png(dir, prefix)`
writes `<prefix>-albedo.png`, `<prefix>-roughness.png` and
`<prefix>-normal.png` (8-bit RGB for albedo and normal, 8-bit grayscale for
roughness). To fit the existing export options, `maps --maps albedo` (aliases
`baked`, `material`) writes `albedo.png`, and the default map list includes
`albedo.png` when the project has albedo layers or a splat map; `export
--format png8 --map albedo` writes the same colour map. Projects without
albedo or splat keep the old default maps.

## D34. Editor colour/texture support reuses panels, overlay and undo snapshots

The `COLOUR / TEXTURE` panel sits below `MASKS / SPLATS` in the viewport with
Meridian-outlined buttons: add colour layer (cycling palette), cycle layer,
cycle blend, opacity -/+, enable/disable, remove, add texture layer from the
first stored albedo texture, cycle the active texture layer's texture, and
roughness base -/+. All edits go through the existing snapshot-based undo
stack (`record()`) and are saved in format v4. Texture view (key V) overlays
the baked albedo colour map through the same `LiveTerrain::set_overlay` path as
mask and splat views. Terrain and Shaded views upload `MaterialMaps` to
`LiveTerrain::set_material` only when the project has albedo layers, textures
or non-default channel settings, so old projects render unchanged. Snapshot
mode adds `--colour-layer NAME`; the editor has no file picker for PNGs, so
textures are imported with the CLI or MCP and opened from the project.

## D35. Rivers are one-way cuts from the first point height

A river bed is defined relative to the terrain height at the first path point,
minus `depth` and minus `bed_slope * s` along the resampled arc length, plus
deterministic flow-aligned fBm ripples controlled by `flow_detail`. Meander is
lateral fBm offset in metres before resampling. Inside the half width the
channel reaches the bed; over `bank_falloff` metres outside it a smoothstep
blend returns to the existing terrain. Rivers only ever cut, so a river can
never raise a ridge or fill a valley, and carving is per-cell deterministic.
Several rivers are carved in list order into the same heightfield. The mask is
produced only when a name is supplied: `1` in the channel, fading over the
banks, matching the carve weight. Stored specs keep disabled rivers in the
project; carving them produces a zero report.

## D36. Roads use a smoothed centreline, a crowned surface and exact mode clamps

Roads sample the terrain height along the path, smooth that profile with a
triangular moving average over `smoothing` metres (`0` disables), and apply a
parabolic crown across `width`. Shoulders blend the crowned surface to the
natural terrain over `shoulder` metres. Outside the shoulder, cut fills by
`max_cut_slope` and fill raises by `max_fill_slope` metres per metre of run.
The `cut` and `fill` modes are enforced with an exact clamp against the
natural height, so `cut` can never raise a cell and `fill` can never lower
one; `both` does either. The road mask is `1` on the surface and fades across
the shoulder. Like rivers, carving accumulates on the current heightfield and
`remove` deletes only the stored spec.

## D37. Format v5 is a header-only extension; OBJ meshes are embedded

Version 5 keeps the v4 payload bytes, channels and texture data unchanged and
adds optional `rivers`, `roads` and `objects` arrays to the JSON header.
Readers accept versions 1 to 5 and rewrite older files as v5; headers older
than v5 that contain the new arrays are rejected, and all new fields are
validated on read and write (unique names, points in `0..=1`, positive sizes
and slopes, valid mesh indices and finite coordinates). OBJ objects embed
their parsed vertices and triangles in the header so a project is
self-contained and needs no external mesh file. Imported OBJ data is limited
to 200,000 vertices and 400,000 triangles.

## D38. Objects share the terrain pass through fragment depth

The terrain shader ray-marches the heightfield, so ordinary depth-buffer
compositing is not available for free. The shader now writes perspective
fragment depth for the hit surface (`near = world * 0.01`, `far = world * 30`,
sky = 1.0) and the terrain pass uses a `Depth32Float` attachment (compare
always, write on). Mesh objects draw in the same pass after the terrain with
depth compare less and write on, using centred render coordinates from
`terrane_core::render_meshes` and flat face normals lit by the same sun and
ambient terms. This keeps object occlusion correct without a second scene
pass. Wireframe mode and the editor's live preview do not draw objects; the
editor shows footprints in its Objects view, and `terrane render` plus the
editor snapshots use the full path. OBJ scene export writes `o terrain` then
one `o <name>` group per object with world coordinates; STL appends object
triangles to the same binary mesh. The CLI, MCP and editor use the scene
export by default and keep terrain-only helpers for callers that need them.

## D39. Editor carving and object edits reuse the snapshot undo stack

The River and Road tools collect viewport points into a draft polyline and
only modify the project on Finish (Enter or button): one snapshot records the
heightfield, masks, specs and object list, then `carve_rivers`/`carve_roads`
runs with the selected settings, the spec replaces any same-name spec, and the
`river`/`road` mask replaces any same-name mask. Cancel and Undo point edit
only the draft and add no undo step. The Objects panel edits position,
rotation, scale, offset, snap and membership through `record()` snapshots, and
the Object tool moves the selected object on a viewport click. River, Road
and Objects views reuse the `LiveTerrain` overlay path: stored masks when
present, otherwise a non-destructive carve preview for corridor views, and
`object_footprint_mask` for object footprints. Snapshot flags were extended
with `--view river|road|objects`, `--tool river|road|object` and
`--objects-panel`.

## D40. Offline prompt rules are the default; model use is explicit and loopback-only

`terrane prompt`, MCP `terrane_prompt_propose`/`apply`, batch jobs and the
editor Prompt panel use deterministic offline keyword rules unless the caller
explicitly passes a loopback OpenAI-compatible endpoint. Endpoints are never
read from environment variables, no endpoint is stored in the repository, no
API key is read or sent, and the HTTP client is a small `std::net::TcpStream`
POST in `terrane-core::prompt` with no TLS or redirect support. The endpoint
parser accepts only `http://` with host `localhost`, a loopback IP or `[::1]`,
so a model call cannot leave the machine. `--offline` (or `offline: true`) wins
when an endpoint is also present. A test sets common model environment
variables for a child process and proves zero connections reach a local
listener on the default path.

## D41. A prompt proposal is a validated plan, not a silent edit

`PromptPlan` carries the text, seed, source, disclosure, preset, metadata,
typed graph, rivers, roads, objects, splat materials, splats, albedo layers and
steps. CLI, MCP and batch preview by default and write nothing; applying is a
separate explicit path. The editor stores a proposal in `prompt_plan` without
touching the document; Accept applies it as one undo snapshot, Edit advances
the seed and re-proposes, Reject clears it. Every path calls the same core plan
builder and `PromptPlan::apply`, in the order graph, rivers, roads, splat and
albedo, objects, so CLI, batch, MCP and editor give bit-identical projects.

## D42. The model reply schema has two shapes

A local model replies with one JSON object: either `preset` (one of the eight
prompt presets) with optional seed, metadata overrides, rivers, roads, objects,
materials, splats, albedo layers and notes, or a full `terrane-graph` v1 plus
optional rivers, roads, objects and materials. Both are parsed with serde and
validated with the same core validators as offline plans. Connection errors,
non-2xx responses, invalid JSON, unknown presets and invalid plans are returned
as clear errors; Terrane does not silently substitute an offline plan. The
model path was tested against loopback mocks only; no real model is bundled,
downloaded or quality-measured.

## D43. Prompt presets live beside terrain presets, and format stays v5

Prompt-friendly presets (`presets::prompt_preset`, listed under
`PROMPT_PRESET_NAMES` and `prompt_presets`) reuse the existing generators,
operations and erosion code, but are separate from the five terrain presets so
existing `presets` shapes stay compatible. They are converted to a typed node
graph by `terrane-core::prompt` so accepted projects remain editable. The
format is unchanged at v5: a plan is an input recipe, and the applied project
is a normal v5 project with graph, masks, splat, albedo, rivers, roads and
objects. No v6 file format is needed.

## D44. Interchange rasters are written directly, uncompressed, with no GPU

EXR, TIFF and GeoTIFF exports are written by `terrane-core::interchange` as
plain bytes. No image library, GPU or external tool is involved. Only
uncompressed scanline OpenEXR (half or float) and uncompressed classic TIFF
(unsigned 16-bit or float32) are written; BigTIFF, compression, tiled EXR and
arbitrary EPSG codes are out of scope for v0.7.0. `tiff16`/`geotiff16` are
unsigned 16-bit and reject raw derivative maps instead of silently clamping
them. Height is exported as normalized grid values, consistent with `raw32`.
GeoTIFF uses a user-defined projected CRS in metres with real
ModelPixelScaleTag, ModelTiepointTag, GeoKeyDirectoryTag and GeoAsciiParamsTag
entries. Independent parser tests in `tests/interchange.rs` verify headers and
sample values. No external viewer was available in the VM, so no third-party
application compatibility is claimed from a test.

## D45. Tiled builds evaluate the pipeline at global coordinates

`Pipeline::tiled_heightfield` evaluates generators, generator operands and
operations at global world coordinates instead of per-tile normalized
coordinates. Without `AutoLevel` the combined tiles are bit-identical to the
full-world pipeline, which proves seamless borders. `AutoLevel` uses a shared
deterministic global sample of at most 128x128 points for its percentiles so
tiles still match at borders; a single full-world run may differ slightly.
Tiled builds stream one tile at a time (peak memory one tile), do not run
erosion, and cap the total world at 8192x8192 so a set can always be combined
into a `.terrane` v5 project. Format stays v5; tile sets use a separate
`terrane-tiles` v1 manifest (`tiles.json`).

## D46. Split and combine copy heights and maps exactly; other project data stays out

`tile split` requires even division and copies height values and all four
erosion maps byte for byte into tile `.terrane` v5 files. `tile combine`
validates the manifest, sizes and map presence before stitching. Graph, masks,
splat, textures, albedo, rivers, roads and objects are not split; they remain
on the combined project. This keeps tile files small and makes split/combine a
lossless operation for the heightfield and maps only.

## D47. Render farm is resumable and thread-parallel on one machine

`terrane tile render` and MCP `terrane_tile_render` share
`terrane-render::render_tile_farm`. Existing PNGs are skipped unless `force`
is set, `render-manifest.json` is updated after each tile, and `jobs` OS
threads each load one tile and create one wgpu instance. An optional mosaic
PNG stitches equal-size tile renders. Tile rendering scales `world_size_m` by
`tile_width / world_width` so slopes match the combined world. This is a
single-machine farm: no cross-machine queue, no partial-tile resume and no
automatic retry. A failed tile is reported and the command exits non-zero.

## D48. Six separate process operators share the four existing maps

The v0.8.0 erosion suite lives in `terrane-core::erosion_extra` as six typed
operators (`fluvial`, `coastal`, `wind`, `glacial`, `snow`, `debris`) with
their own parameter structs and validation, exposed together through
`ProcessParams` and a graph `process` node. They write into the existing
`erosion`, `deposition`, `flow` and `wetness` maps, normalized to `0..=1`, so
the `.terrane` v5 payload, maps export and interchange code need no new
channels. Each operator is a deterministic, seeded CPU algorithm with an
optional mask; none reuses the droplet hydraulic or thermal code. Fluvial uses
D8 flow accumulation and a stream-power law instead of droplets; coastal, wind,
glacial, snow and debris each model a different transport process. The limits
(single wave/wind direction, discharge-field glacier, depth-added snow,
single-phase debris) are documented in `docs/EROSION.md`.

## D49. The plugin runtime is pure-Rust wasmi with no imports

A WASM plugin path was required without breaking the locked offline build.
`wasmi` 0.46 is a pure-Rust interpreter that builds on all three targets with
no C toolchain, no JIT and no platform-specific code. Modules are instantiated
with an empty linker, so they cannot import WASI, the filesystem, clocks,
randomness or the network. Determinism and safety come from two explicit
limits: a 64 MiB `StoreLimits` memory cap with `trap_on_grow_failure`, and a
fuel budget of `200,000 + 512 * width * height` capped at 1,000,000,000. A
trap, error status, missing export, wrong ABI or non-finite output rejects the
run and leaves the heightfield unchanged. `wasmi` 2.0.6 was tried first and
overflowed the stack on loops of about 2000 iterations instead of trapping on
fuel; 0.46.0 traps correctly, which is why 0.46.0 is pinned and the workspace
minimum Rust version is 1.83. The sandbox is an interpreter with limits, not a
formally verified security boundary; `docs/PLUGINS.md` says so.

## D50. Plugin ABI v1 passes heights in the module's linear memory

The ABI is deliberately small: `terrane_abi_version() -> 1`,
`terrane_apply(width, height, seed, strength, frequency, aux_a, aux_b) -> i32`
and an exported `memory`. The host writes row-major little-endian f32 heights
at offset 0, calls the function and reads the same region back. Five scalar
parameters cover most custom operators without a complex parameter encoding;
`aux_a` and `aux_b` are free for plugin-specific use. The example
`terrain_terrace.wat` is readable WAT with a prebuilt 560-byte `.wasm` and a
small `wat`-based build example. A plugin node stores its path and params in
the v5 graph header; the path is resolved relative to the process working
directory.

## D51. Compatibility is a documented policy, not a format change

`docs/COMPATIBILITY.md` records semver rules, stability markers on public
APIs, the `.terrane` v1 to v5 loading promise, CLI and MCP backward
compatibility, and the plugin ABI contract. It is intentionally a policy
document: 0.8.0 keeps `.terrane` at v5 and keeps every existing command and
tool, so no migration or format bump is needed. Pre-1.0 minor releases can
still break Rust APIs when listed in the changelog; 1.0.0 introduces the
stable format v2 and the full editor. Enums that may gain variants in a minor
release are marked as additive growth, so downstream code should use wildcard
arms.

## D52. Showcase renders use gentler scenes for snow and debris flow

The default high-frequency fBm terrain plus strong snow wind or debris
entrainment produced noisy or flattened renders that hid the process. The
showcase uses smooth, lower-frequency terrain, no snow wind for the snow scene
(so the snow layer is coherent instead of per-cell noisy), and gentle debris
parameters so scars and fans stay visible. Snowfall supply now uses a smooth
seed-dependent variation instead of per-cell hash jitter; the seed still
changes wind gusts and the supply phase. All showcase renders come from the
release binary through `scripts/build-showcase.sh`.

## D53. Project format v2 is envelope 6 with schema_version 2

The old envelope version numbers (1-5) each marked a payload/header addition,
so the stable project format v2 could not reuse "v2" without an ambiguity:
`.terrane` v2 files from 0.2.0 have no masks, splat, textures, albedo, rivers,
roads or objects. The stable schema is therefore versioned twice on purpose:
the binary envelope is **6** and the JSON header carries `schema_version: 2`.
Envelope 6 requires `schema_version: 2`; envelopes 1-5 must not contain it.
Old files keep loading and are rewritten as envelope 6 / schema v2 on save or
with `terrane migrate`. Unknown top-level header fields are captured with
`serde(flatten)` and written back on save/migrate, giving forward-compatible
additive fields without accepting unknown channels or graph node types.
`docs/FORMAT.md` is the schema reference. Saved v1-v5 fixtures and tests live
in `crates/terrane-core/tests/fixtures/` and `format_v2.rs`.

## D54. The Tile node reuses the global-coordinate tile evaluator

Instead of inventing a second tiling algorithm for the editor, `NodeKind::Tile`
constructs a `Pipeline` from its generator, calls
`Pipeline::tiled_heightfield` for each tile and stitches with
`combine_heightfield_tiles`. This makes the node's output bit-identical to the
full-world generator without `AutoLevel`, and gives the editor the v0.7.0 tile
path as a real graph node. The node rejects grids that do not divide evenly
and tiles smaller than 16x16 instead of silently changing the output size. It
is generator-only (no operations) because operations belong to separate graph
nodes; `cols` and `rows` default to 2 for forward-compatible JSON.

## D55. Editor Render and Export reuse the headless core, not canvas pixels

The UI's Render button calls `terrane_render::render_to_png` on the current
heightfield with the same baked material and object conversion as `terrane
render`; Export calls `terrane_core::mesh::export_obj[_scene]` with a
750,000-vertex budget. The same methods are exposed as `terrane-app
--render-out` and `--export-obj`, so tests and showcase renders exercise the
exact code path the buttons call, without a display. Rendering from the UI is
therefore deterministic for a given project, size and adapter, and it does not
depend on the live preview's reduced-resolution frames.

## D56. Editor undo memory is bounded by a byte budget, not just a step cap

The editor snapshots the full project state for undo. A fixed 32-step cap was
unbounded in practice on large grids: 4096x4096 with four maps is about 335 MB
per snapshot. `undo_limit` estimates snapshot bytes from the grid, masks and
splat planes and keeps the stack near a 256 MiB budget (clamped to 1..=32
steps). Small 512x512 projects keep the full 32 steps; 1024x1024 keeps about
12, 2048x2048 about 3 and 4096x4096 one. The live heightfield itself remains
dense and bounded by the 8192x8192 format limit; this is an undo-memory bound,
not a claim that the editor can hold unlimited grids.

## D57. Packaging uses GitHub OIDC attestation, never a private key

Release archives are built in GitHub Actions. Instead of storing a signing
key, the build job requests `id-token: write` and `attestations: write` and
runs `actions/attest-build-provenance@v2` on each platform archive; the release
job attests the source archive. Users verify with `gh attestation verify`.
Homebrew and Scoop files are generated by `scripts/update-packaging.sh` from
the real published archive sha256 values, because those hashes cannot be known
before CI builds the archives. The formula and manifest are checked in and
updated in a post-release commit on main; neither install was run on a real
Mac, Linuxbrew or Windows machine, and no separate tap/bucket repository is
created (the repository rule forbids that).

## D58. The GPU benchmark suite is a public script, not a stored hardware claim

The VM has no hardware GPU, only llvmpipe/lavapipe software Vulkan. Inventing
or extrapolating hardware GPU numbers would be dishonest, so
`scripts/bench-gpu.sh` is shipped for users to run on their own machines and
records the adapter, backend and driver that wgpu actually reports
(`RenderedImage` gained `driver` and `driver_info` for this). The suite covers
CPU erosion/process/graph workloads plus the two wgpu workloads (render and
tile render farm) and prints a markdown table. The repository records the
honest VM llvmpipe run, labels it as software rasterisation and states that
no hardware GPU result has been measured yet.

## D59. Build provenance is not code signing, and package managers are not pre-verified

`actions/attest-build-provenance` proves which workflow and commit built an
archive; it does not replace Apple notarisation or Windows Authenticode. The
release notes and README say this explicitly. Homebrew and Scoop are provided
under `packaging/` with install commands, but because no Mac/Linuxbrew or
Windows machine was available in this workspace, neither install is claimed to
have been tested. The known limits stay visible in README, ROADMAP,
COMPATIBILITY and CHANGELOG `[1.0.0]`.

## D60. Protection is a corridor mask, not a second erosion solver

Road and river protection reuses the existing mask input on every erosion and
process operator instead of adding solver-specific skip logic. `protect.rs`
builds a smooth corridor mask from the stored path geometry using the same
polyline distance and widths as carving (river half width plus bank falloff,
road half width plus shoulder, plus `margin_m`, faded over `feather_m`). When
an explicit mask is also present the effective mask is `base * (1 - protect)`.
A zero mask value is a hard guarantee: every operator scales erosion,
deposition, till, snow and debris deposit at the receiving cell, and debris
passes sediment through protected cells. The graph gets the paths through
`run_with_context`; the mask generator itself needs no heightfield to describe
the corridor, so it can sit next to an erosion node without an extra wire.

## D61. Normal maps use OpenGL tangent space and 8-bit PNG precision

`MapKind::Normal` generates tangent-space normals with `T` east, `B` north and
`N` up, the OpenGL convention used by most DCC and game engines (+Y up, flat
`128,128,255`). Strength (0..=16, default 1.0) scales the height gradient so
artists can tune intensity without a second remap pass. Output is 8-bit RGB,
matching the existing PNG map writers and the raster writers' documented
"8-bit maps scaled to 0..1" rule for shaded and colour; EXR/TIFF/GeoTIFF
support was added to the existing allowlists. The default `terrane maps` list
now has eight maps including `normal.png`.

## D62. STL import is an embedded mesh kind next to OBJ, not a separate asset store

STL files become `MeshObjectKind::Stl { vertices, triangles }` with the same
shape and limits as OBJ (200,000 vertices, 400,000 triangles). Binary and
ASCII are auto-detected; identical vertex positions are merged so binary files
with per-facet vertices still produce a compact indexed mesh. Keeping the kind
inside the existing `objects` array leaves project schema v2 and envelope 6
unchanged, so v1.1.0 stays format-compatible with v1.0.0. The Primer UI uses
real `@primer/octicons` SVG paths and vendored Inter TTFs rather than adding a
webview or system font dependency; light and dark themes are two token tables
over one drawing layer, selected by a runtime `ThemeMode`.

## D63. Mesh CSG uses a BSP solid solver, terrain CSG uses a column envelope

Mesh-vs-mesh CSG is a csg.js-style BSP plane-splitting solver on world-space
triangles rather than a general polygon clipping library or an external mesh
kernel. It keeps the workspace pure Rust with no new heavy dependency, returns
a deterministic `obj` mesh and handles arbitrary concave triangle soups. The
trade-off is a 1 mm plane epsilon (`1e-3 m`): good for metre-scale terrain
props, but coplanar faces within that tolerance are merged and meshes with
sub-millimetre features are out of scope. Limits (20,000 triangles per input,
200,000 output vertices, 400,000 output triangles) keep the BSP bounded.
Terrain CSG is deliberately not a 3D boolean: heightfields cannot store
overhangs, so mesh vs terrain uses a vertical-column envelope (union max,
subtract min, intersect clamp; flatten outside for intersect). That matches
what a heightfield can represent and makes undo a plain heightfield snapshot.

## D64. Extended object transforms stay additive, and scale fields show totals

`rotation_x_deg`, `rotation_z_deg`, `scale_x`, `scale_y` and `scale_z` were
added to `MeshObject` with serde defaults 0/0/1/1/1. Old project files load
without migration and old builds ignore the fields, keeping project schema v2
and envelope 6 unchanged. The Objects panel edits per-axis scale as the total
multiplier (`scale * scale_axis`); typing a total divides by the uniform
`scale` so the existing uniform-scale actions and the numbers stay consistent.
`Duplicate`, `Rename` and both CSG operations record one editor snapshot, so
undo/redo restores objects and heights together. Rename rejects empty,
duplicate and `:` names, updates the selection and the CSG target, and keeps
the edit open on error.

## D65. Native OS dialogs use rfd 0.17.2 with a visible text-path fallback

`rfd` 0.17.2 was chosen over newer 0.18 because the workspace pins Rust 1.88
and rfd 0.18 requires Rust 1.92. The editor enables only the `xdg-portal`
feature on Linux (no GTK or Wayland client dependency) and uses the native
Windows/macOS dialogs on those targets. Native dialogs are called only from
UI event handlers, never from headless tests or snapshots. Shift-click on any
file action and the `TERRANE_FILE_DIALOG=text` environment variable open the
old text-path modals, so the editor stays usable on systems without a desktop
portal and the fallback is covered by tests.

## D66. Live viewport objects use a height-texture occlusion test, not a depth buffer

The live viewport's terrain is a fullscreen raymarch pass with no depth buffer.
Mesh objects are drawn after it in the same pass with a shader that samples the
existing height texture and discards fragments below the terrain surface; the
selected object's bounding box and RGB axis gizmo are drawn with a line-list
pipeline that skips occlusion so a buried object remains selectable from the
list. Object vertex and line buffers are cached by comparing the object list
and selection name, so static frames rebuild nothing. This keeps the existing
terrain pipeline intact and gives viewport object renders consistent with the
offline depth-tested renderer at the selected-object level.


## D67. Material layers live in an additive header field and reuse splat planes

Material layers add colour, roughness, texture references, tiling, mute and
automatic weight rules, but the per-cell weights already have a home in the
`splat:<name>` payload channels. Storing the layer definitions in the additive
top-level `materials` header field keeps envelope 6, project schema v2 and the
payload layout unchanged; older builds preserve the field, and projects
without it get default layers synthesised from their splat materials on load.
Weight planes are never duplicated. Automatic weights are a pure function of
the heightfield and the layer rules, so they are deterministic for any thread
count; muted layers are excluded from both automatic weights and baking.

## D68. Sediment is derived, pads and protection are additive

The sediment map is not stored as a channel: it is a deterministic function of
the already stored erosion, deposition and flow maps and is re-derived on load.
This keeps files compatible and avoids stale data. Flat pads are stored in an
additive top-level `pads` field with `center`, `radius_m`, `falloff_m` and an
optional absolute `height_m`; flattening writes heights once and removal does
not restore them, matching how river and road specs behave on removal.
Protection combines every contributor with a max before margin/feather, and
carving protection deliberately excludes the feature being carved so a river
or road can still cut its own channel; `--no-protect` keeps the old raw-carve
behaviour available.

## D69. glTF import bakes node transforms; export embeds a self-contained scene

Imported glTF/GLB geometry is flattened into the same `{vertices, triangles}`
`gltf` object kind as OBJ/STL, with node transforms baked into positions.
Materials, cameras, animations and skins in imported files are ignored because
Terrane mesh objects are static terrain props with one object material.
Export writes a static glTF 2.0 scene (`.gltf` with a base64 data-URI buffer,
`.glb` with a binary chunk) containing the terrain mesh and a PBR material
whose textures are the baked albedo, combined normal and packed roughness, plus
named splat weight PNGs and packed splat PNGs, and one node/mesh per placed
object. `extras.terrane` records the terrain mesh/material and texture
references so tools can find the splat maps again.


## Visual quality guide (2026-12-28)

The root `design.md` formalises the current Spectrum 2 token and primitive requirements and the visual audit workflow. It preserves the existing desktop/web architecture and does not bypass the design-system gate in `AGENTS.md`.
