# Terrane

**A free, MIT, native terrain studio: procedural heightfields, hydraulic and thermal erosion plus fluvial, coastal, wind, glacial, snow and debris-flow processes, road and river carving with erosion protection, a normal-map generator, STL and OBJ mesh import, sandboxed WASM plugin nodes, editable masks, splat maps, PNG textures, an albedo colour layer stack, baked material channels, mesh objects with CSG (union, subtract and intersect between meshes and terrain) and native OS file dialogs, prompt-to-heightmap plans (offline keyword rules plus an optional local model), 16-bit/32-bit EXR, TIFF and GeoTIFF exports, tiled builds and a tile render farm, node graph, brush tools, an Adobe Spectrum 2 desktop editor with light/dark themes, material layers and weight thumbnails, a flow/sediment map viewer, flat-pad protection, OBJ/STL/glTF/GLB import, scene glTF/GLB export, maps, meshes and offscreen renders. Rust + wgpu, plus a free browser build in WebAssembly. No Python.**

[![CI](https://github.com/opencodepers/terrane/actions/workflows/ci.yml/badge.svg)](https://github.com/opencodepers/terrane/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/opencodepers/terrane)](https://github.com/opencodepers/terrane/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 1.88](https://img.shields.io/badge/rust-1.88-orange.svg)](rust-toolchain.toml)

![Prompt-built mountain ridge with a carved river valley](examples/renders/prompt-mountain-river.png)

## Try it in your browser

**Round 5 (v1.9.0) additions:** browser colour layer stack and PNG textures
with albedo, roughness and normal channel previews and core bake; RAW32
normal/auxiliary map export; multi-file glTF import from a picked folder or
ZIP; browser plugin nodes through the shared `terrane-core` sandbox; an
optional COOP/COEP threaded wasm erosion preview with automatic single-thread
fallback (stable Pages stays single-threaded). Measured figures and limits are
in `docs/measurements/v1.9.0-item{2..5}.md` and
[docs/releases/v1.9.0.md](docs/releases/v1.9.0.md).

**Round 4 (v1.8.0) additions:** browser node graph exposes every shared-core
node kind except plugin; material layers gain per-layer blend modes, a weight
brush and `.terrane` round trip; one-action game-engine texture set ZIP
(height, normal, AO, splat/mask and manifest.json); GPU erosion remains desktop
only (no hardware GPU in the test VM, evidence and CPU before/after in
`docs/measurements/v1.8.0-item3.md`); round-3 records renamed under
`docs/measurements/v1.8.0-round3-item*.md`
(`docs/measurements/v1.8.0-item{1..7}.md`). See
[docs/releases/v1.8.0.md](docs/releases/v1.8.0.md).

**Round 3 (browser additions):** material layers with the shared core
`auto_weights` rules and a committed cross-surface fixture
(`docs/measurements/v1.8.0-round3-item4.md`); an editable shared-core node graph
(add, remove, connect, evaluate, saved in `.terrane`/`.tses`;
`docs/measurements/v1.8.0-round3-item3.md`); 32-bit TIFF/GeoTIFF and RAW32 height
export plus single-file glTF/GLB import with committed fixtures and clear
refusals (`docs/measurements/v1.8.0-round3-item5.md`). Native desktop OS dialogs and
the desktop S2 panels/non-ASCII atlas were already shipped
(`docs/measurements/v1.8.0-round3-item{2,6}.md`).

**Live web app:** <https://opencodepers.github.io/terrane/> — free, no account,
no install. It runs this repository's own `terrane-core` 1.6.0 compiled to
WebAssembly and draws with WebGL 2 (WebGL 1 fallback with
`?gl=1`): the real generators, hydraulic, thermal and extended erosion
(fluvial, coastal, wind, glacial, snow, debris) with mask layers and protect
masks, brush edits with undo/redo, rivers and roads, masks and splat, folders
and tags over named browser-local slots with library metadata in `.tses`, map
layers, mesh views, rivers, roads and pad editing, mesh objects with CSG, stratification hardness, PNG/EXR/TIFF/GeoTIFF/RAW import, OBJ/STL import, PNG/EXR/TIFF/GeoTIFF16/RAW32 map/OBJ/STL/glTF/GLB export, multi-file glTF folder/ZIP import, colour/albedo stacks and PNG textures with channel previews, sandboxed plugin nodes and `.terrane` project save/open. A separate preview workflow builds a not-stable artifact for dispatches without touching the stable Pages deploy; an optional local COOP/COEP preview runs erosion on wasm threads with clean single-thread fallback (`docs/measurements/v1.9.0-item5.md`). Build steps and the honest missing list: [web/README.md](web/README.md).

![Terrane Web in the dark theme: the generation panel, the 3D terrain viewport and the status line with solver version, grid, renderer and limits](web/checks/desktop-dark-1440.png)

![Terrane Web on a phone in the light theme](web/checks/phone-light-390.png)

`node web/scripts/check-web.mjs` drives headless Chromium with real pointer,
keyboard and download events at 1440 and 390 px, dark and light, plus WebGL 1.
`node web/scripts/check-firefox.mjs` runs a separate Playwright Firefox check
whose result is recorded apart from Chromium in `web/checks/firefox.json`, and
`node web/scripts/check-webkit.mjs` runs Playwright WebKit (Linux, not Safari)
into `web/checks/webkit.json`. Platform coverage and untested cases are in
[docs/PLATFORMS.md](docs/PLATFORMS.md); the local-VM winit/Xvfb limit and the CI
substitute are in [docs/LOCAL_DEVELOPMENT.md](docs/LOCAL_DEVELOPMENT.md).
The Spectrum 2 workbench (every primitive, every state, dark and light,
comfortable and compact) is `web/workbench.html` on web and
`terrane-app --workbench OUT.png` on desktop; screenshots are in
[docs/measurements/](docs/measurements/). Screenshots and the JSON report are in
[web/checks/](web/checks/report.json). See
[docs/releases/web-1.3.0-web.1.md](docs/releases/web-1.3.0-web.1.md) for the
numbers from this machine. The browser build has no feature parity with the
desktop app: the wgpu renderer, GPU erosion, native OS dialogs, CLI and MCP
server are missing and listed in the app's Status dialog; node graph and plugin
nodes, material layers, colour/albedo stacks and textures, 32-bit
TIFF/GeoTIFF/RAW and RAW32 normal/auxiliary map export, single/multi-file glTF
import and the texture set ZIP are present (`docs/measurements/v1.8.0-item{2,4,5}.md`,
`docs/measurements/v1.9.0-item{2,3,4}.md`). The stable channel runs wasm on one
thread; an optional COOP/COEP preview runs erosion on 4 wasm threads with a
clean single-thread fallback (`docs/measurements/v1.9.0-item5.md`). The browser build has masks and splat maps saved in `.terrane`
and local slots, rivers, roads and pads with carved masks and pad flattening
saved in `.terrane`, mesh objects with terrain and mesh CSG saved in
`.terrane`/`.tses`, stratification hardness in thermal erosion through core
`strata_hardness`/`erode_thermal_masked`, mask layers and protect masks in
erosion, the six extended erosion processes, an erosion brush on the Terrain
view, baked mask/splat channels in EXR height exports, TIFF16 and GeoTIFF16
export, TIFF, GeoTIFF, RAW and EXR heightfield import, OBJ/STL mesh import,
glTF/GLB scene export, folders, tags
and `.tses` library metadata over its named slots, and separate Firefox and
Linux WebKit checks in CI; hardware GPU, Safari on macOS, iOS and a physical
phone are not tested; CI runs a Linux Playwright WebKit check (not Safari)
whose report is `web/checks/webkit.json`, and `docs/PLATFORMS.md` lists what
each CI job proves.


## What it is

Terrane is a terrain tool in the class of World Machine, Gaea and World Creator,
built as a native desktop editor, a command line program and a stdio MCP server
in one Rust workspace of five crates.

Version 1.6.0 is **Simulation brush, baked exports and save-slot transparency**: an Erode brush on the Terrain view whose edits share one undo stack and save path with path edits; height exports that bake mask and splat layers into EXR/TIFF/GeoTIFF channels where the format allows and report dropped layers for single-plane formats, with a pre-allocation refusal at the 1,024 MiB web ceiling; web slot cards that list mask and splat contents and persistent refusal alerts at large grids; a real-window Linux pixel check against the committed 1440×900 golden under a software rasterizer (not a GPU driver); desktop and web release 1.6.0.

Version 1.4.0 was **Heightfield and erosion export, larger grids, desktop window tests**.

Version 1.3.0 is **Material layers, protection and glTF scenes**:

- **Material layers and splat maps**: at least five material layers in the
  editor default (`grass`, `rock`, `sand`, `snow`, `dirt`), each with flat
  colour, roughness and optional stored colour, roughness and normal textures.
  Weight maps are stored as `splat:<name>` payload channels; automatic weights
  come from per-layer slope, height and curvature rules; the splat brush paints
  weight planes by hand in the viewport. The **Material layers** panel
  (`--materials-panel`, `--select-material NAME`) lists layers with live
  weight-map thumbnails and add, reorder, mute, delete, texture, auto and
  export actions (all undoable and saved). CLI `terrane material
  list|add|remove|move|mute|texture|auto|paint|export`; MCP `terrane_material_*`
  (nine tools). `terrane material export` writes per-layer weight PNGs, a
  combined preview, packed RGBA splat maps (four layers each), baked albedo,
  roughness and combined tangent-space normal map.
- **Erosion, hydrology and protection**: hydraulic and extended erosion store
  sediment as a deterministic derived map (`sediment_map`) alongside flow;
  `terrane maps --format png8|png16` writes scalar maps (including
  `sediment.png`) and the editor **Map viewer** panel (`--map-panel`,
  `--map-view NAME`) shows flow, sediment, erosion, deposition, wetness,
  normal, height and shaded maps and exports the visible one as PNG or 16-bit
  PNG. River carving accepts `--path-file` (JSON, GeoJSON LineString or CSV)
  and per-point `--width-profile`/`--depth-profile`. Flat pads (`terrane pad
  add|list|remove`, MCP `terrane_pad_*`) flatten a circular pad with falloff.
  Protection masks keep roads, rivers, pads and the hand-painted `protect` mask
  intact during erosion and carving; carving protects pads, the painted mask
  and the opposite feature type, and river/road carving protect by default
  (`--no-protect` disables). The editor adds a **Protect** tool with paint, pad
  and build-mask actions.
- **glTF and GLB scenes**: `.gltf`/`.glb` import as terrain mesh objects
  (`terrane object add --kind gltf --gltf FILE`, MCP, editor Import glTF).
  `terrane export --format gltf|glb` and editor Export glTF write the whole
  scene: terrain mesh and PBR material (baked albedo, roughness, combined
  normal), splat weight and packed splat PNG images, and every placed object
  as a node/mesh. Round-trip tests compare geometry and material maps. Docs:
  [docs/PARITY.md](docs/PARITY.md), [docs/FORMAT.md](docs/FORMAT.md),
  [docs/CLI.md](docs/CLI.md), [docs/MCP.md](docs/MCP.md).
- **Compatibility**: project schema v2 and envelope 6 are unchanged. Material
  layers and pads are additive top-level header fields (`materials`, `pads`);
  river profiles are additive serde defaults; the sediment map is derived on
  load and adds no channel. Older builds preserve unknown header fields.
- **Tests, CLI and MCP**: 425 tests (228 core, 67 CLI, 57 MCP, 19 render, 54
  app), fmt and clippy clean; 29 top-level CLI commands (`material`, `pad`
  added); 61 MCP tools (12 new); 74 showcase PNG renders including the Material
  layers panel, Map viewer, sediment map, protected pad and glTF round-trip.

Version 1.2.0 was **Mesh CSG, native file dialogs and live object editing**,
with BSP mesh CSG, terrain CSG, native OS file dialogs, live viewport objects,
selection outline and gizmo, and editable object transforms.

Version 1.1.0 was **Erosion guard, normal maps and STL import**, plus the
first full desktop UI (project schema v2 unchanged).

Version 1.0.0 was **Parity with the big tools**, the Terrane 1.0 milestone:

- **Stable project format v2 with migration**: `.terrane` project schema v2
  (written in envelope version 6 with `schema_version: 2`) is the stable
  format. The JSON schema is documented in [docs/FORMAT.md](docs/FORMAT.md),
  validation is strict (magic, CRC32, channel lists, finite values, graph,
  masks, splat, textures, albedo, rivers, roads, objects, schema version),
  unknown additive top-level header fields are ignored and preserved, and
  v1-v5 projects open and migrate one-way to v2 automatically on save or with
  `terrane migrate`. Saved compatibility fixtures for v1-v5 live in
  `crates/terrane-core/tests/fixtures/` and are tested on every run.
- **Full desktop editor in every archive**: Linux, macOS and Windows archives
  now contain `terrane-app` alongside `terrane` and `terrane-mcp`. The native
  editor has an orbit/pan/zoom viewport with live terrain preview, the node
  graph as a visual editor, every operator as a node (generator, tile,
  operation, erosion, thermal, process, plugin, scalar, mask, mask generator,
  mask operation, output), an editable parameter panel, brush tools, mask and
  splat editing, colour/texture layers, rivers, roads, mesh objects,
  undo/redo, open/save and **Render PNG** / **Export OBJ** buttons. It stays
  deterministic and headless-testable (`--smoke` under Xvfb, `--snapshot`,
  `--render-out`, `--export-obj`), and undo memory is bounded by a 256 MiB
  snapshot budget on large grids.
- **Packaging**: a Homebrew formula and a Scoop manifest are checked in under
  [`packaging/`](packaging/) with `scripts/update-packaging.sh` to refresh the
  version and real archive sha256 values on release. Every archive gets a
  per-file `.sha256`, `SHA256SUMS.txt`, and GitHub OIDC build provenance from
  `actions/attest-build-provenance` (no private key or signing secret).
  Checksums and provenance are verifiable; the Homebrew and Scoop installs
  themselves were **not run on a real Mac or Windows machine** in this
  repository.
- **Public hardware GPU performance suite**: `scripts/bench-gpu.sh` runs
  hydraulic/thermal/process erosion, node graph evaluation, a wgpu render and
  a tile render farm on whatever adapter the machine has, records the adapter
  and driver reported by wgpu, and prints a markdown table. The
  [PERFORMANCE.md](docs/PERFORMANCE.md) section explains usage. This VM has
  llvmpipe only, so the table recorded here is a **software-rasteriser** run;
  **no hardware GPU result has been measured yet** - those numbers must come
  from users running the script on their own GPUs.
- **CLI, MCP and batch**: new `terrane migrate` command (**27 top-level
  commands**) and `terrane_migrate` MCP tool (**47 tools**).
- **Tests and showcase (1.3.0)**: 425 tests (228 core, 67 CLI, 57 MCP, 19
  render, 54 app), fmt and clippy clean; 74 PNG showcase renders plus the
  recorded GPU-suite output `examples/renders/gpu-bench-vm.txt`, including
  the Material layers panel in dark and light, Map viewer flow and sediment,
  the sediment map, protected pad, glTF round-trip scene, mesh CSG, terrain
  CSG and the Objects panel, plus the normal map, protect mask, protected
  road, STL monument, light editor, full node set, Tile node panel,
  editor render path and migrated v5 project scenes.
- Still here from 0.8.0 to 0.1.0: the six extended erosion/surface processes,
  sandboxed WASM plugins, EXR/TIFF/GeoTIFF exports, tiled builds, split/combine
  and the tile render farm, prompt-to-heightmap plans, river and road carving,
  mesh objects, the albedo layer stack, PNG textures, baked material channels,
  editable masks and splat maps, the node graph, brush tools, dense float32
  heightfields (16x16 to 8192x8192), procedural generators, ten heightfield
  operations, hydraulic and thermal erosion with stored maps, PNG/RAW/OBJ/STL
  exports, and the wgpu offscreen renderer.

Not in Terrane 1.3.0: a hardware GPU benchmark (this VM has llvmpipe only),
GPU erosion, real-time fluid/smoke/fire volume simulation, vegetation or
object scattering, USD/FBX/Alembic interchange, instancing or animated meshes.
Mesh CSG is a metre-scale BSP solid solver, and terrain CSG is a vertical
column envelope rather than a general 3D boolean for overhangs. The native
file dialogs are unit-tested and built on all three platforms but were not
clicked on a real desktop from this VM; Shift-click or
`TERRANE_FILE_DIALOG=text` reaches the tested text-path fields. See the
[parity checklist](docs/PARITY.md) and [roadmap](docs/ROADMAP.md) for shipped
milestones through v1.3.0 and the honest known gaps.

## Editor quick start

Build the workspace from source with Rust 1.88.0 (pinned in
`rust-toolchain.toml`):

```bash
cargo build --release --locked
./target/release/terrane --version       # terrane 1.3.0
./target/release/terrane-app --version   # terrane-app 1.3.0
./target/release/terrane-app             # open the editor on the demo graph
```

The editor opens on a built-in nine-node alpine graph (fBm + ridged, blend,
curve, autolevel, a height mask limiting hydraulic erosion, thermal erosion,
output) at 512x512, with masks `highlands`, `slope`, `valley` and a five-material
splat map (`grass`, `rock`, `sand`, `snow`, `dirt`) whose Material layers panel
opens with five weight-map thumbnails.

- **Look and theme**: the editor uses the Adobe Spectrum 2 design system in
  native Rust: light and dark colour roles generated from
  `@adobe/spectrum-tokens` 15.9.1 (`tools/spectrum2/generate.mjs` writes
  `crates/terrane-app/src/spectrum_tokens.rs` and
  `web/src/spectrum-tokens.css`), S2 spacing, radii (4/8/10px), 1px borders,
  focus rings and inset rows, S2 desktop type sizes (12/14/18/20px) drawn
  with vendored Source Sans 3 (Inter as fallback; Adobe Clean first in the web
  stack where installed) and 47 real `@primer/octicons` SVG icons. Toggle the
  theme with the top-bar button or `Ctrl+Shift+T`; `--theme light|dark`
  selects it for snapshots and startup. The layout follows the mockup
  (left column 1/5, viewport 1/2, node graph 3/10, 48px top bar). The terrain
  viewport keeps the Meridian data colours. Details and the remaining
  desktop gaps: [docs/SPECTRUM2.md](docs/SPECTRUM2.md).
- **Viewport**: Orbit tool (1) drags to orbit; with any brush tool, left-drag
  paints and right-drag orbits. Shift+right-drag pans, the wheel zooms. Tools:
  Orbit, Raise, Lower, Smooth, Flatten, Erode (key E), Mask, Splat, River, Road,
  Object (keys 1 to 9 and 0); radius and strength sliders on the left. V cycles
  Terrain, Mask, Splat, Texture, River, Road and Objects views. The River and
  Road tools click points into the viewport; Enter or Finish carves, Backspace
  removes the last point and Esc cancels. The Object tool moves the selected
  object to the next viewport click.
- **Masks and splats**: the `MASKS / SPLATS` panel cycles view, active mask and
  active material; assigns the active material from the active mask; creates
  noise or height masks; creates a **Protect roads/rivers** mask from the
  stored river and road corridors; inverts or blurs a mask; and adds mask
  generator (including the Protect node) or mask operation nodes. Mask and splat painting use the same soft dab falloff as
  terrain brushes and are undoable.
- **Colour and textures**: the `COLOUR / TEXTURE` panel adds colour layers
  (cycling palette), cycles layer, blend and texture, adjusts opacity and
  roughness base, toggles and removes layers, and adds a texture layer from the
  stored albedo textures; edits are undoable. Load textures with
  `terrane texture import` first (the editor has no PNG file picker).
- **River and Road tools**: the left panel shows carve rows for width, depth,
  bed slope, meander, bank falloff and flow detail (river) or width, shoulder,
  mode, max cut/fill slope, crown and smoothing (road). Finishing carves with
  the same core calls as the CLI, stores the spec and a `river`/`road` mask,
  and is one undo step. River and Road views overlay the carved corridors.
- **Objects panel**: takes the full left column while open (floating mask and
  colour panels hide) and lists stored objects, adds box, cylinder or cone
  primitives, imports OBJ/STL with the native dialog (Shift-click for a path
  prompt), duplicates, places, removes, toggles snap, edits nine numeric
  transform fields (Pos X/Z, Offset Y, Rot X/Y/Z, Scale X/Y/Z; click, type,
  Enter/Tab commits, Esc cancels) and runs CSG against the terrain or another
  object (target selector plus Union, Subtract, Intersect). Mesh objects are
  drawn in the live 3D viewport with terrain occlusion; the selected object
  gets a bounding-box outline and RGB axis gizmo. The Objects view also shows
  footprint overlays.
- **Node graph**: click a node to select and edit it in the left panel (use
  `-` / `+` on parameter rows). Drag nodes to move them. Drag from an output
  port dot to an input port dot to connect; right-click a link to disconnect;
  Delete removes the selected node (the only Output node cannot be removed).
  Add nodes from the palette (Generator, Operation, Erosion, Thermal, Process,
  Plugin, Tile, Output, Scalar, Mask, Evaluate); press G or click Eval to
  evaluate. Process rows cycle fluvial/coastal/wind/glacial/snow/debris and
  adjust iterations and amount; Plugin rows adjust seed, strength and
  frequency; Tile rows adjust cols and rows. The Tile node evaluates a
  generator through the global-coordinate tile evaluator and stitches the
  tiles, matching the full-world generator bit for bit.
- **Render and export from the UI**: the top bar has **Render** (PNG, 1280x800,
  colour render with baked material and placed objects) and **Export** (OBJ,
  750,000-vertex budget) buttons; each opens the native save dialog
  (Shift-click for a path prompt) and reports the result in the status line.
  The same operations are available headless as `--render-out PATH` and
  `--export-obj PATH` (with `--max-vertices N`).
- **Files**: New (Ctrl+N), Open (Ctrl+O, `.terrane` v1 to v6; old files open
  and are written as project schema v2), Save (Ctrl+S), Clear (fills the active
  heightfield with 0.5, undoable), Undo (Ctrl+Z), Redo (Ctrl+Shift+Z or
  Ctrl+Y), Shade (M switches clay/colour), R resets the camera. Open and Save
  use the native file dialog; Save with an existing file path saves in place,
  and Shift-click opens the text-path fallback modal (also enabled by
  `TERRANE_FILE_DIALOG=text`). Undo keeps at most 32 steps and fewer on large
  grids so heightfield snapshots stay near a 256 MiB budget.
- **Headless modes**: `terrane-app --snapshot out.png --width 1440 --height 900
  --backend vulkan` renders the whole UI offscreen (works on llvmpipe with no
  display, or `--open project.terrane --view texture --colour-layer NAME`);
  add `--view terrain|mask|splat|texture|river|road|objects`, `--mask-name
  NAME`, `--material NAME`, `--colour-layer NAME`, `--objects-panel`,
  `--theme light|dark` (Spectrum 2 UI theme, default dark) and `--tool` to choose
  the state. Prompt panel flags: `--prompt-panel`,
  `--prompt TEXT` (offline proposal by default), `--prompt-seed N`, and
  explicit loopback `--prompt-model-endpoint URL` / `--prompt-model NAME`.
  `--bench-preview` measures
  the preview path and mask/splat painting; `--smoke --frames 3` opens the real
  window under an X server (or Xvfb), renders frames and tests a brush dab and
  undo. `--render-out out.png` and `--export-obj out.obj` run the editor's
  render/export path headless and print a JSON summary.

All three prebuilt archives (Linux, macOS, Windows) contain `terrane`,
`terrane-mcp` and `terrane-app`, plus `LICENSE` and `README.md`.
**Window interaction was tested under Xvfb only, not on a real display or
hardware GPU**; offscreen snapshots and renders ran on llvmpipe.

## Install

Prebuilt archives are on the [Releases page](https://github.com/opencodepers/terrane/releases/tag/v1.6.0):

| Platform | Asset | Contents |
| --- | --- | --- |
| Linux x86_64 | `terrane-v1.6.0-linux-x86_64.tar.gz` | CLI, MCP server, editor |
| macOS arm64 (Apple silicon) | `terrane-v1.6.0-macos-arm64.tar.gz` | CLI, MCP server, editor |
| Windows x86_64 | `terrane-v1.6.0-windows-x86_64.zip` | CLI, MCP server, editor |
| Source | `terrane-v1.6.0-source.tar.gz` | full Rust workspace |

Each archive has a `.sha256` file, and `terrane-v1.6.0-SHA256SUMS.txt` lists all
four. Check hashes, unpack, then check the binaries:

```bash
sha256sum -c terrane-v1.3.0-SHA256SUMS.txt
tar -xzf terrane-v1.3.0-linux-x86_64.tar.gz
./terrane-v1.3.0-linux-x86_64/terrane --version       # terrane 1.3.0
./terrane-v1.3.0-linux-x86_64/terrane-app --version   # terrane-app 1.3.0
./terrane-v1.3.0-linux-x86_64/terrane-app             # opens the editor
```

No admin rights and no runtime installer are needed. On Linux the renderer
needs a Vulkan or OpenGL driver; Mesa lavapipe is enough on a headless server
for offscreen rendering. The editor window needs a display and a wgpu adapter
(software Vulkan under Xvfb works; real displays and hardware GPUs were not
tested here).

**Verifiable build provenance.** `release.yml` requests `id-token: write` and
`attestations: write` and runs GitHub's `actions/attest-build-provenance` for
each platform archive and the source archive using GitHub OIDC. No private
key, GPG key or signing secret is stored in this repository. Verify an
archive you downloaded with the GitHub CLI:

```bash
gh attestation verify terrane-v1.3.0-linux-x86_64.tar.gz --repo opencodepers/terrane
sha256sum -c terrane-v1.3.0-linux-x86_64.tar.gz.sha256
```

**Homebrew (macOS arm64 and Linux x86_64):**

The formula is checked in at
[`packaging/homebrew/terrane.rb`](packaging/homebrew/terrane.rb). Homebrew taps
expect a `Formula/` directory and separate repositories are not created, so
the formula is installed directly from the repository checkout (after
cloning it):

```bash
brew install --formula ./packaging/homebrew/terrane.rb
```

**Scoop (Windows x86_64):**

The manifest is checked in at
[`packaging/scoop/terrane.json`](packaging/scoop/terrane.json). Scoop buckets
expect a top-level `bucket/` directory and separate repositories are not
created, so install the manifest directly from the raw repository URL:

```powershell
scoop install https://raw.githubusercontent.com/opencodepers/terrane/main/packaging/scoop/terrane.json
```

`scripts/update-packaging.sh VERSION` updates the formula version, URLs and
real archive sha256 hashes (and the Scoop version, URL, extract directory and
hash) from a local `dist/` folder or from the published GitHub release.

**Packaging limits (honest):** the formula and manifest hashes are filled
from the real v1.3.0 release assets by the update script after the release
workflow publishes them. Neither install command was run on a real Homebrew
(macOS/Linuxbrew) or Windows/Scoop machine in this repository. Use the
archives and checksums directly if `brew` or `scoop` reports a layout or
hash error, and report what you find.

## CLI quickstart

```bash
# Make a terrain, erode it and build masks from the result
terrane new --preset alpine --size 1024 --out alpine.terrane
terrane erode --in alpine.terrane --out alpine.terrane --preset alpine --seed 7
terrane mask generate --in alpine.terrane --name slope --kind slope --min-deg 5 --max-deg 55 --json
terrane mask generate --in alpine.terrane --name snowline --kind height --low 0.62 --high 0.88 --json
terrane mask op --in alpine.terrane --name rock --op combine --a slope --b snowline --mode screen --json
terrane mask paint --in alpine.terrane --name painted --x 0.5 --y 0.5 --radius 0.2 --strength 0.8 --json
terrane mask export --in alpine.terrane --name slope --out slope.png --json

# Assign material weights, paint them, and export 8-bit splat PNGs
terrane splat assign --in alpine.terrane --material grass --weight 1.0 --json
terrane splat assign --in alpine.terrane --material rock --mask slope --weight 0.9 --json
terrane splat assign --in alpine.terrane --material snow --mask snowline --weight 1.0 --json
terrane splat export --in alpine.terrane --out-dir splats --prefix splat --json

# Mask-limited erosion and thermal relaxation
terrane erode --in alpine.terrane --out alpine.terrane --droplets 150000 --mask painted --json
terrane thermal --in alpine.terrane --out alpine.terrane --talus 35 --strata 9 --mask slope --json

# Import PNG textures, build the albedo stack and bake material channels
terrane texture import --in alpine.terrane --png ground.png --name ground --kind albedo --json
terrane texture import --in alpine.terrane --png rough.png --name rough --kind roughness --json
terrane albedo layer --in alpine.terrane --name base --kind colour --color 0.22,0.34,0.18 --opacity 0.9 --json
terrane albedo layer --in alpine.terrane --name ground --kind texture --texture ground --tiling 2 --rotation 15 --opacity 0.55 --json
terrane albedo layer --in alpine.terrane --name rock --kind slope --min-deg 22 --max-deg 55 --color 0.45,0.42,0.38 --mask slope --json
terrane albedo layer --in alpine.terrane --name snow --kind height --low 0.68 --high 0.9 --color 0.93,0.95,0.98 --json
terrane albedo layer --in alpine.terrane --name mottle --kind noise --frequency 9 --color-a 0.12,0.16,0.1 --color-b 0.55,0.58,0.45 --blend overlay --mask wetness --json
terrane albedo roughness --in alpine.terrane --base 0.55 --texture rough --strength 0.6 --json
terrane bake --in alpine.terrane --out colour.png --roughness rough.png --normal normal.png --json
terrane render --in alpine.terrane --out albedo.png --mode colour --width 1440 --height 900 --json

# Carve a river and a road, then place mesh objects
terrane river carve --in alpine.terrane --name main \
  --points "0.06,0.28;0.3,0.42;0.54,0.38;0.76,0.58;0.94,0.74" \
  --width 95 --depth 38 --bed-slope 0.012 --meander 26 --bank-falloff 65 \
  --flow-detail 0.8 --mask river --json
terrane road carve --in alpine.terrane --name pass \
  --points "0.04,0.78;0.26,0.62;0.5,0.55;0.72,0.38;0.96,0.3" \
  --width 32 --shoulder 9 --mode both --max-cut-slope 0.9 --max-fill-slope 0.9 \
  --crown 0.12 --smoothing 34 --mask road --json
terrane road carve --in alpine.terrane --name track --points "0.1,0.7;0.9,0.3" \
  --width 20 --mode fill --json
terrane river list --in alpine.terrane --json
terrane road list --in alpine.terrane --json
terrane object add --in alpine.terrane --name lodge --kind box --position 0.43,0.52 \
  --width 28 --depth 18 --height 12 --rotation 25 --json
terrane object add --in alpine.terrane --name tower --kind cylinder --position 0.52,0.47 \
  --radius 5 --height 30 --segments 16 --json
terrane object add --in alpine.terrane --name beacon --kind cone --position 0.59,0.55 \
  --radius 9 --height 34 --json
terrane object add --in alpine.terrane --name shrine --kind obj --position 0.36,0.58 \
  --obj shrine.obj --scale 1.6 --json
terrane object list --in alpine.terrane --json
terrane object move --in alpine.terrane --name tower --position 0.5,0.5 --rotation 45 --json
terrane object remove --in alpine.terrane --name beacon --json

# v1.2.0: mesh transforms, duplicate and CSG between meshes and terrain
terrane object move --in alpine.terrane --name tower --rotation-x 12 --rotation-z -8 \
  --scale-x 1.2 --scale-y 1 --scale-z 0.9 --json
terrane object duplicate --in alpine.terrane --name tower --new-name tower_b --json
terrane object add --in alpine.terrane --name bore --kind cylinder --position 0.52,0.47 \
  --radius 3 --height 20 --segments 24 --json
terrane object csg --in alpine.terrane --op subtract --a tower --b bore --name tower_hollow --json
terrane object csg --in alpine.terrane --op union --a tower_hollow --b terrain --json
terrane object csg --in alpine.terrane --op intersect --a tower --b terrain --json

# v1.1.0: protect carved paths from erosion, normal maps, STL import
terrane mask generate --in alpine.terrane --name guard --kind protect --margin-m 2 --feather-m 12 --json
terrane erode --in alpine.terrane --out alpine.terrane --preset alpine --seed 7 --protect --json
terrane thermal --in alpine.terrane --out alpine.terrane --talus 34 --protect --protect-feather-m 16 --json
terrane process fluvial --in alpine.terrane --out alpine.terrane --iterations 24 --protect --json
terrane maps --in alpine.terrane --out-dir maps --maps normal --normal-strength 2.0 --json
terrane export --in alpine.terrane --out normal.png --format png8 --map normal --normal-strength 2.0 --json
terrane export --in alpine.terrane --out normal.exr --format exr16 --map normal --json
terrane object add --in alpine.terrane --name monument --kind stl --position 0.6,0.45 --stl monument.stl --json
terrane export --in alpine.terrane --out scene.obj --format obj --json    # terrain + objects
terrane export --in alpine.terrane --out terrain.stl --format stl --no-objects --json
terrane render --in alpine.terrane --out objects.png --mode colour --width 1440 --height 900 --json

# Prompt to heightmap: preview only, then apply
terrane prompt --text "snowy mountain ridge with a river valley" --json
terrane prompt --text "desert dunes" --seed 7 --apply --out dunes.terrane --size 1024 --json
terrane prompt --text "rolling hills with a road over the pass" \
  --apply --out road.terrane --size 1024 --json
# Optional local model: explicit loopback OpenAI-compatible endpoint only
terrane prompt --text "volcanic crater lake" \
  --model-endpoint http://127.0.0.1:8080/v1/chat/completions --model local-model --json
terrane prompt --text "volcanic crater lake" --offline --apply --out crater.terrane --json

# Node graph, info, export and render
terrane graph validate --file graph.json --json
terrane graph run --file graph.json --out graph.terrane --size 512 --json
terrane info --in graph.terrane --json          # format_version 6, schema_version 2, rivers, roads, objects, textures, albedo, masks, splat, graph summary
terrane migrate --in old.terrane --out migrated.terrane --json   # v1-v5 -> stable project schema v2
terrane brush --in graph.terrane --out brushed.terrane \
  --tool raise --x 0.5 --y 0.5 --radius 0.15 --strength 0.2 --json
terrane maps --in alpine.terrane --out-dir maps
terrane render --in alpine.terrane --out alpine.png --mode colour --width 1440 --height 900

# Interchange exports and tiles (0.7.0)
terrane export --in alpine.terrane --out alpine.exr --format exr32 --map height --json
terrane export --in alpine.terrane --out alpine-geo.tif --format geotiff32 --map height \
  --origin-x 500000 --origin-y 4200000 --pixel-size 4 --json
terrane tile build --out-dir tiles --cols 2 --rows 2 --tile-size 512 \
  --generator fbm --seed 21 --frequency 3.4 --octaves 8 --json
terrane tile combine --in-dir tiles --out tiled.terrane --json
terrane tile split --in tiled.terrane --out-dir parts --cols 4 --rows 4 --json
terrane tile render --in-dir tiles --out-dir renders --width 720 --height 450 \
  --jobs 2 --mosaic mosaic.png --json

# Extended erosion processes and sandboxed WASM plugins (0.8.0)
terrane process fluvial --in alpine.terrane --out fluvial.terrane --iterations 24 --mask painted --json
terrane process coastal --in alpine.terrane --out coastal.terrane --wave-azimuth-deg 270 --json
terrane process wind --in alpine.terrane --out wind.terrane --wind-azimuth-deg 270 --json
terrane process glacial --in alpine.terrane --out glacial.terrane --snowline 0.5 --json
terrane process snow --in alpine.terrane --out snow.terrane --snowfall 0.02 --json
terrane process debris --in alpine.terrane --out debris.terrane --initiation-angle-deg 32 --json
terrane plugin list --dir examples/plugins --json
terrane plugin validate examples/plugins/terrain_terrace.wasm --json
terrane plugin run --plugin examples/plugins/terrain_terrace.wasm \
  --in alpine.terrane --out terraced.terrane --strength 0.85 --frequency 0.004 \
  --aux-a 8 --aux-b 0.012 --json

# MCP server over stdio (61 tools)
terrane mcp
```

All commands accept `--json`. `terrane batch --file plan.json` runs a list of
jobs in one process, including `graph`, `brush`, `mask`, `splat`, `texture`,
`albedo`, `material`, `pad`, `river`, `road`, `object`, `prompt`, `tile`,
`process`, `plugin` and `bake` jobs. See
[docs/CLI.md](docs/CLI.md), [docs/MCP.md](docs/MCP.md),
[docs/PROMPT.md](docs/PROMPT.md), [docs/INTERCHANGE.md](docs/INTERCHANGE.md)
[docs/EROSION.md](docs/EROSION.md), [docs/PLUGINS.md](docs/PLUGINS.md),
[docs/COMPATIBILITY.md](docs/COMPATIBILITY.md) and [docs/SPEC.md](docs/SPEC.md)
for the erosion, plugin, compatibility and project schemas.

## Showcase

All 74 PNG images come from the release binaries through
[`scripts/build-showcase.sh`](scripts/build-showcase.sh). The editor images are
rendered by `terrane-app --snapshot` with the same layout and draw code as the
window. **Note (1.3.1):** the desktop showcase images below (`editor-*.png`)
were captured with the 1.3.0 build, before the Spectrum 2 theme and the mockup
layout; they were not re-captured in 1.3.1 because the build machine has no
Vulkan/GL runtime for the offscreen snapshot. `editor-rendered-export.png`
comes from `terrane-app --render-out`, and `gpu-bench-vm.txt` is the recorded
output of `scripts/bench-gpu.sh` on the 1.0.0 VM (llvmpipe only; no hardware
GPU result exists yet).

New in 1.3.0 (Material layers panel, Map viewer, sediment map, protected pad
and glTF round-trip):

| Material layers panel (dark) | Material layers panel (light) |
| --- | --- |
| ![Material layers dark](examples/renders/editor-materials-dark.png) | ![Material layers light](examples/renders/editor-materials-light.png) |

| Map viewer - flow | Map viewer - sediment |
| --- | --- |
| ![Map viewer flow](examples/renders/editor-map-flow.png) | ![Map viewer sediment](examples/renders/editor-map-sediment.png) |

| Sediment map | Protected pad |
| --- | --- |
| ![Sediment map](examples/renders/sediment-map.png) | ![Protected pad](examples/renders/protected-pad.png) |

| glTF/GLB round-trip scene |
| --- |
| ![glTF round-trip](examples/renders/gltf-roundtrip.png) |

New in 1.2.0 (mesh CSG, terrain CSG and the Objects panel with live viewport
objects, selection outline and gizmo in the 1.3.0 dark and light theme; not re-captured in 1.3.1):

| Mesh CSG result scene (subtract, union, duplicate) | Terrain CSG (subtract crater, union mesa) |
| --- | --- |
| ![Mesh CSG](examples/renders/csg-mesh.png) | ![Terrain CSG](examples/renders/csg-terrain.png) |

| Objects panel, CSG controls and selection outline (dark) | Objects panel, CSG controls and selection outline (light) |
| --- | --- |
| ![Objects panel dark](examples/renders/editor-objects-csg-dark.png) | ![Objects panel light](examples/renders/editor-objects-csg-light.png) |

New in 1.1.0 (normal map, protect mask, protected erosion, STL import and the
the 1.3.0 light theme; not re-captured in 1.3.1):

| Normal map (alpine after erosion, strength 2.0) | Protect mask from the carved road corridors |
| --- | --- |
| ![Normal map](examples/renders/normal-map.png) | ![Protect mask](examples/renders/mask-protect.png) |

| Road terrain eroded with `--protect` (carved corridor kept intact) | Imported ASCII STL obelisk rendered with the object scene |
| --- | --- |
| ![Protected road](examples/renders/protected-road.png) | ![STL monument](examples/renders/stl-monument.png) |

the 1.3.0 light theme (`terrane-app --snapshot --theme light`; not re-captured in 1.3.1):

![Editor light theme](examples/renders/editor-light.png)

New in 1.0.0 (full editor node set, Tile node, migrated project, UI render path):

| Editor with the full node set (Process, Plugin, Tile palette; plugin selected) | Editor Tile node selected (cols/rows parameters) |
| --- | --- |
| ![Editor full node set](examples/renders/editor-full-node-set.png) | ![Editor Tile node](examples/renders/editor-tile-node.png) |

| Migrated legacy v5 project (opened, migrated to schema v2, rendered) | Editor render/export path output (`--render-out`) |
| --- | --- |
| ![Migrated project](examples/renders/migrated-project.png) | ![Editor rendered export](examples/renders/editor-rendered-export.png) |

Tile node render (generator evaluated through the global-coordinate 2x2 tiled evaluator and stitched):

![Tile node render](examples/renders/tile-node-render.png)

Recorded GPU-suite output on this VM (software Vulkan llvmpipe, not a hardware GPU);
full output: [examples/renders/gpu-bench-vm.txt](examples/renders/gpu-bench-vm.txt).
**No hardware GPU result has been measured yet** - run `scripts/bench-gpu.sh`
on your own machine to get hardware numbers.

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


New in 0.8.0 (the six process operators and a plugin node graph):

| Fluvial stream-power erosion | Coastal wave erosion |
| --- | --- |
| ![Fluvial erosion](examples/renders/erosion-fluvial.png) | ![Coastal erosion](examples/renders/erosion-coastal.png) |

| Wind (aeolian) erosion | Glacial erosion |
| --- | --- |
| ![Wind erosion](examples/renders/erosion-wind.png) | ![Glacial erosion](examples/renders/erosion-glacial.png) |

| Snow accumulation | Debris flow |
| --- | --- |
| ![Snow accumulation](examples/renders/erosion-snow.png) | ![Debris flow](examples/renders/erosion-debris.png) |

Plugin node graph (fBm -> `terrain_terrace` WASM plugin -> output):

![Plugin terrace graph](examples/renders/plugin-terrace-graph.png)

From 0.7.0 (tiled build, tile render farm mosaic and georeferenced map preview):

| Tiled 2048x2048 world built as 2x2 tiles, combined and rendered | Tile render farm mosaic (2x2 tiles, 2 jobs) |
| --- | --- |
| ![Tiled world](examples/renders/tiled-world.png) | ![Tile mosaic](examples/renders/tiled-mosaic.png) |

GeoTIFF-style export preview (shaded map of the same tiled world; the GeoTIFF
height file itself is written by `terrane export --format geotiff32`):

![GeoTIFF map preview](examples/renders/geotiff-map-preview.png)

New in 0.6.0 (prompt-built scenes and the editor Prompt panel):

| Prompt: snowy mountain ridge with a river valley | Prompt: desert dunes |
| --- | --- |
| ![Prompt mountain and river](examples/renders/prompt-mountain-river.png) | ![Prompt desert dunes](examples/renders/prompt-desert-dunes.png) |

| Prompt: rolling hills with a road over the pass | Editor Prompt panel (offline proposal) |
| --- | --- |
| ![Prompt road over the pass](examples/renders/prompt-road-pass.png) | ![Editor prompt panel](examples/renders/editor-prompt.png) |

From 0.5.0:

| River-carved landscape | Road over a hill |
| --- | --- |
| ![River-carved landscape](examples/renders/river-carved.png) | ![Road over a hill](examples/renders/road-over-hill.png) |

| Terrain with mesh objects | Object render close-up |
| --- | --- |
| ![Terrain with mesh objects](examples/renders/objects-terrain.png) | ![Editor objects panel](examples/renders/editor-objects.png) |

| Editor River tool and view | Editor Road tool and view |
| --- | --- |
| ![Editor river view](examples/renders/editor-river.png) | ![Editor road view](examples/renders/editor-road.png) |

Carved corridor masks exported from the project:

| River mask | Road mask |
| --- | --- |
| ![River mask](examples/renders/mask-river.png) | ![Road mask](examples/renders/mask-road.png) |

From 0.4.0:

| Textured and colour-splatted terrain | Textured close-up |
| --- | --- |
| ![Textured terrain](examples/renders/textured-terrain.png) | ![Textured close-up](examples/renders/textured-closeup.png) |

| Baked colour map (grid resolution) | Baked roughness map |
| --- | --- |
| ![Baked colour map](examples/renders/bake-colour.png) | ![Baked roughness map](examples/renders/bake-roughness.png) |

| Editor Texture view with colour/texture panel | Editor Terrain view with material channels |
| --- | --- |
| ![Editor texture view](examples/renders/editor-texture.png) | ![Editor textured terrain](examples/renders/editor-textured.png) |

| Editor with mask/splat panel (splat view) | Editor in mask view |
| --- | --- |
| ![Editor splat view](examples/renders/editor-splat.png) | ![Editor mask view](examples/renders/editor-mask.png) |

| Splat-weighted 3D terrain | Combined splat preview |
| --- | --- |
| ![Splat-weighted terrain](examples/renders/splat-terrain.png) | ![Splat preview](examples/renders/splat-preview.png) |

Mask previews (8-bit grayscale PNGs exported from the project masks):

| Slope mask | Flow mask | Wetness mask | Snowline height mask |
| --- | --- | --- | --- |
| ![Slope mask](examples/renders/mask-slope.png) | ![Flow mask](examples/renders/mask-flow.png) | ![Wetness mask](examples/renders/mask-wetness.png) | ![Snowline mask](examples/renders/mask-snowline.png) |

Splat material planes (8-bit grayscale, weights per cell):

| Grass | Rock | Snow |
| --- | --- | --- |
| ![Grass plane](examples/renders/splat-grass.png) | ![Rock plane](examples/renders/splat-rock.png) | ![Snow plane](examples/renders/splat-snow.png) |

Earlier renders are kept: the default editor and node graph views, erosion
before/after, shaded relief, ridge close-up, island colour, large overview,
flow map and wireframe:

| Editor | Erosion node selected | Minimum size |
| --- | --- | --- |
| ![Editor](examples/renders/editor.png) | ![Editor graph](examples/renders/editor-graph.png) | ![Editor minimum](examples/renders/editor-min.png) |

| Before erosion | After hydraulic and thermal erosion |
| --- | --- |
| ![Before](examples/renders/erosion-before.png) | ![After](examples/renders/erosion-after.png) |

| Shaded relief | Ridge close-up |
| --- | --- |
| ![Shaded relief](examples/renders/shaded.png) | ![Ridges](examples/renders/ridges-closeup.png) |

| Large overview | Flow accumulation map |
| --- | --- |
| ![Overview](examples/renders/overview-large.png) | ![Flow](examples/renders/flow.png) |

![Island colour](examples/renders/colour.png)
![Wireframe](examples/renders/wireframe.png)

## Measured numbers

Terrane 1.1.0 was measured on the **Freebuff cloud VM `0xjdles9ii`**: 2 online
vCPUs of an Intel Xeon E-2386G @ 3.50 GHz, 3.8 GiB RAM, Linux
7.0.0-38-generic x86_64, no display, no hardware GPU. Editor snapshots ran on
**llvmpipe (LLVM 20.1.2, 256 bits)**, Mesa's software Vulkan driver. Release
build, single runs; a shared VM adds run-to-run noise. Full tables and caveats
are in [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

v1.1.0 features (new VM `0xjdles9ii`, release binary, wall time includes
process start, load and save; renders and snapshots on llvmpipe):

| Task (Freebuff cloud VM `0xjdles9ii`: 2 vCPU Xeon E-2386G, 3.8 GiB RAM) | Time |
| --- | --- |
| `maps --maps normal --normal-strength 2` 1024x1024 PNG | 227 ms (191 ms internal; 1.7 MB PNG) |
| `export --format png8 --map normal --normal-strength 2` 1024x1024 | 223 ms |
| `export --format exr16 --map normal` 1024x1024 | 90 ms (6.3 MB EXR) |
| Default `maps` (8 PNG maps) 1024x1024 | 2,059 ms |
| `mask generate --kind protect --margin-m 2 --feather-m 12` 1024x1024 road project | 376 ms |
| `erode --droplets 40000 --max-steps 30 --brush-radius 2` 1024x1024 road project, no protection | 4,903 ms |
| Same with `--protect --protect-margin-m 2 --protect-feather-m 12` | 6,035 ms (includes building the protect mask) |
| `object add --kind stl` ASCII obelisk (5 vertices, 6 triangles), 1024x1024 incl. save | 19 ms |
| `render` 1440x900 colour with protected road, llvmpipe | 813 ms |
| Editor `--snapshot` 1440x900 with 4 objects, dark / light theme (1.3.0 run), llvmpipe | 679 ms / 658 ms wall |

Earlier releases (0.1.0 to 1.0.0) were measured on the **Freebuff cloud VM
`tl9amwnysw`**: 2 online vCPUs of an AMD Ryzen 7 3800X, 3.8 GiB RAM, Linux
7.0.0-38-generic x86_64, no display, llvmpipe software Vulkan. Release build,
single runs; a shared VM adds run-to-run noise.

Prompt to heightmap (0.6.0, same VM, offline rules and mock loopback model; no render involved):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM) | Time |
| --- | --- |
| Offline proposal preview (mountain + river) / mock local-model preview | 3 ms / 3 ms wall |
| Offline apply 512x512, mountain + river (9.4 MB project) | 3,846 ms wall (JSON 3,817.84 ms) |
| Offline apply 1024x1024: mountain + river / desert dunes / rolling hills + road | 20.7 s / 21.5 s / 25.9 s wall |
| Mock local-model apply 512x512 | 3,186 ms wall |
| Deterministic repeat 512x512 | 3.2 s, byte-identical project files |
| `info` load prompt-built 1024x1024 project (37.8 MB) | 87 ms |

Extended erosion processes and plugins (0.8.0, same VM, release binary; fBm terrain, defaults, seed 7, each row includes load and save with maps):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM) | 1024x1024 | 2048x2048 |
| --- | --- | --- |
| `process fluvial` | 3.40 s | 17.21 s |
| `process coastal` | 0.70 s | 3.04 s |
| `process wind` | 0.56 s | 2.29 s |
| `process glacial` | 2.38 s | 13.65 s |
| `process snow` | 3.03 s | 16.28 s |
| `process debris` | 2.99 s | 17.08 s |
| `plugin run terrain_terrace.wasm` | 0.145 s (37.7M fuel) | 0.517 s (151.0M fuel) |

Interchange and tiles (0.7.0, same VM, release binary; renders on llvmpipe):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM) | Time |
| --- | --- |
| Export 1024x1024 height: `exr16` / `exr32` / `tiff16` / `tiff32` / `geotiff32` | 61 / 89 / 112 / 60 / 61 ms wall |
| Export 1024x1024 raw flow: `exr32` / `tiff32` | 54 / 58 ms wall |
| `tile build` 4096x4096 as 4x4 tiles of 1024 (16 tiles, 65 MiB) | 6.95 s wall, peak RSS 31 MiB |
| `tile combine` 16 tiles into one 4096x4096 project (67.1 MB) | 287 ms wall, peak RSS 203 MiB |
| `tile split` 4096x4096 into 4x4 tiles | 590 ms wall, peak RSS 143 MiB |
| `tile render` 2x2 tiles of 512 at 720x450, `--jobs 1` / `--jobs 2` (llvmpipe) | 1.65 s / 1.48 s wall |

Carving, mesh objects and object renders (0.5.0, same VM, 1024x1024 base):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM, llvmpipe) | Time |
| --- | --- |
| River carve 1024x1024, main channel with mask (13,515 cells, max cut 116.7 m) | 685 ms |
| River carve 1024x1024, tributary with mask (8,903 cells) | 351 ms |
| Road carve 1024x1024, both mode with mask (18,679 cells: 9,246 cut, 9,433 fill) | 2,786 ms |
| Road carve 1024x1024, fill-only causeway with mask (7,806 cells) | 1,345 ms |
| Mesh object add box / cylinder / cone / imported OBJ (each incl. save) | 60 / 60 / 57 / 86 ms |
| Object list / move watchtower | 32 / 59 ms |
| Scene export OBJ / STL with 4 objects, 1024x1024 `--max-vertices 512` | 209 / 57 ms |
| Colour render 1280x800 with 4 mesh objects (llvmpipe) | 1,923 ms |
| Info load v5 project with 3 masks and 4 objects (16.8 MB) | 42 ms |



Textures, albedo layers and bake (0.4.0, same VM, 1024x1024):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM, llvmpipe) | Time |
| --- | --- |
| Texture import 1024x1024 albedo / roughness, 512x512 albedo (incl. save) | 162 / 175 / 166 ms |
| Albedo layer colour / texture / splat-mask / slope / height / noise | 164 / 172 / 199 / 610 / 244 / 217 ms |
| Albedo roughness with texture / normal channel setting | 222 / 197 ms |
| Bake albedo + roughness + normal 1024x1024 PNG (six layers, three textures) | 781 ms |
| Bake albedo only / `maps --maps albedo` | 753 / 730 ms |
| Colour render 1280x800 with baked material channels (llvmpipe) | 1,390 ms |

Masks, splats and masked erosion (0.3.0, same VM, 1024x1024):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM, llvmpipe) | Time |
| --- | --- |
| Mask generate slope / height / curvature (each saves project) | 98 / 101 / 131 ms |
| Mask generate flow / wetness / noise / painted | 163 / 126 / 195 / 210 ms |
| Mask op combine / invert / blur / erode / dilate / levels | 180 / 185 / 221 / 218 / 279 / 250 ms |
| Mask paint one dab, mask export 8-bit PNG | 175 / 203 ms |
| Hydraulic erosion with height mask, 150k droplets | 12,252 ms |
| Thermal erosion with noise mask, 40 iterations, strata 9 | 1,369 ms |
| Splat assign grass / rock / snow | 299 / 321 / 320 ms |
| Splat export 3 planes + combined preview (4 PNG8) | 563 ms |
| Editor mask paint average per dab (10 dabs total 3.09 ms) | 0.31 ms |
| Editor splat paint average per dab (10 dabs total 28.09 ms) | 2.81 ms |
| Editor graph evaluation, 9 nodes, 512x512, masked 30k erosion | 2,031 ms |
| Editor interactive preview frame after warm-up (1440x900, 0.4 scale) | 68.3 to 80.4 ms |
| Editor refine to full resolution frame | 318.6 ms |

Earlier measured tables on the same VM (0.1.0 and 0.2.0):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM, llvmpipe) | Time |
| --- | --- |
| Generate domain warp 1024x1024 | 0.20 s |
| Generate domain warp 2048x2048 | 0.79 s |
| Generate fBm 4096x4096 (peak RSS 132 MB) | 1.80 s |
| Hydraulic erosion 1024x1024, 150,000 droplets (unmasked) | 11.41 s |
| Hydraulic erosion 2048x2048, 300,000 droplets | 54.73 s |
| Thermal erosion 1024x1024, 40 iterations + strata | 1.33 s |
| Save / load 2048x2048 with 4 maps | 0.23 s / 0.12 s |
| Export 7 PNG maps 2048x2048 | 8.31 s |
| Render 1280x800 colour (llvmpipe) | 1.13 s |
| Render 1920x1080 colour (llvmpipe) | 1.68 s |
| Render 1280x800 wireframe (llvmpipe) | 0.12 s |
| `terrane graph run` 8 nodes, 512x512 (0.2.0 default graph) | 1,766 ms |
| `terrane brush` one raise dab, 512x512 | 23 ms |

Hardware GPU timing (render or editor) has **not** been measured.

## Limits and honest notes

- **Editor: one window, verified by Xvfb smoke only.** The editor was built
  and run on the headless VM through its offscreen snapshot and preview paths
  (llvmpipe Vulkan). The windowed path is exercised only by the CI smoke test
  under Xvfb (`terrane-app --smoke --frames 3 --backend vulkan`). It has not
  been tried by hand on a desktop, on a physical GPU, or on macOS/Windows. On
  llvmpipe a reduced preview frame takes about 70 to 80 ms after warm-up, so
  interaction is usable but not smooth on software rendering.
- **Mesh objects and carving limits.** Mesh objects are boxes, cylinders,
  cones and imported OBJ or STL meshes (binary and ASCII STL, up to 200,000
  vertices and 400,000 triangles, shared vertices deduplicated). There is no
  constructive solid geometry (subtract/union), no object material or texture
  editing, no per-object delete inside the renderer, and the editor's live 3D
  viewport does not draw object geometry (its Objects view shows footprints;
  use `terrane render`, the Objects panel and the offscreen snapshots instead).
  Wireframe renders do not draw objects. River and road carving are one-pass
  heightfield edits: carving again accumulates on the already carved terrain,
  and `remove` deletes only the stored spec (it does not restore terrain).
  Erosion protection (1.1.0) keeps the carved corridor intact through a
  `protect` mask built from the stored paths (`--protect` or mask generator);
  it does not undo an existing carve, and an explicit mask combined with it
  becomes `base * (1 - protect)`. Carving stores at most one combined mask per
  call.
- **Interchange limits.** EXR and TIFF exports are uncompressed only: scanline
  OpenEXR (half or float) and classic TIFF (unsigned 16-bit or float32, one
  strip per row). There is no EXR/TIFF compression, no tiled EXR, no BigTIFF
  and no arbitrary EPSG code (GeoTIFF uses a user-defined projected CRS in
  metres). `tiff16`/`geotiff16` are unsigned 16-bit and support height, shaded,
  colour and normal only. Shaded and colour rasters come from the 8-bit maps scaled
  to `0..1`, not recomputed at float precision. No external viewer, GIS tool
  or EXR tool was installed in the VM, so files were verified with independent
  parser tests only; third-party application compatibility was not tested.
- **Tiled build limits.** Tiled builds evaluate generators and operations at
  global coordinates and do not run erosion; erosion is non-local and would
  need halo exchange. Total world is capped at 8192x8192 so a set can always
  be combined into a project schema v2 file, and each tile is at least 16x16. `AutoLevel`
  uses a shared 128x128 global sample, so tiles match at borders but a single
  full-world run may stretch slightly differently. Split/combine copies heights
  and erosion maps only; graph, masks, splat, textures, albedo, rivers, roads
  and objects stay out of tiles. The render farm is single-machine: no
  cross-machine queue, no partial-tile resume and no automatic retry.
- **Erosion suite limits.** Fluvial uses D8 flow routing and a priority-flood
  depression fill; coastal and wind use one wave or wind direction per run
  (no refraction, diffraction, longshore drift or grain-size classes); glacial
  is a D8 ice-discharge field, not an ice-sheet model; snow is depth added to
  heights (not a separate material) and wind or avalanches can move it below
  the snowline; debris flow is single-phase and depth-averaged. All six are
  deterministic approximations, not research-grade geophysical models. See
  `docs/EROSION.md`.
- **Plugin limits.** Plugins run in the `wasmi` interpreter with no imports,
  64 MiB memory and a deterministic fuel cap. This is an interpreter sandbox,
  not a formally verified security boundary; treat plugins like local code
  from a trusted source. A trapped or invalid plugin leaves the heightfield
  unchanged.
- **Compatibility limits.** Project format v2 is stable from 1.0.0:
  `.terrane` v1 to v6 all load and envelope 6 / project schema v2 is written,
  as promised in `docs/COMPATIBILITY.md`. Unknown additive top-level header
  fields are preserved; unknown channels and unknown graph node types are
  rejected. Rust APIs follow semver from 1.0.0; CLI and MCP are additive.
- **Prompt limits.** The offline path is deterministic keyword matching over a
  small fixed vocabulary (see `docs/PROMPT.md`). It is not language
  understanding: unknown descriptions fall back to `rolling-hills`, and plans
  use fixed river/road paths, fixed object positions and conservative
  parameter choices. The local model path was tested against mock loopback
  OpenAI-compatible servers only; no real llama.cpp or Ollama model was
  downloaded or run in this VM, so live model behaviour and reply quality are
  unverified. The endpoint must be plain `http://` on loopback and is never
  read from environment variables; there is no bundled model, no API key
  handling, no HTTPS and no cloud call. The editor Prompt panel was verified by
  unit tests, snapshot argument tests, the Xvfb smoke test and the offscreen
  `editor-prompt.png` snapshot, not by hand in a desktop window.
- **Current limits.** Mesh CSG (union, subtract, intersect) shipped for the
  desktop and browser through shared core code (v1.7.1 item 3); native OS
  file dialogs shipped in v1.2.0 (`rfd`; text-path modals remain as fallback
  with Shift-click or `TERRANE_FILE_DIALOG=text`). Normal maps are generated
  (OpenGL convention, `MapKind::Normal`) as well as imported or baked;
  roughness maps are imported PNGs and bakes, and triplanar blending is a
  weighted blend, not a full tangent-space normal reconstruction.
  Textures are stored uncompressed in `.terrane` files. The editor panels are
  mouse-only for cycling and actions; graph parameter rows have no scrolling,
  so long lists show the rows that fit above the status line at the 960x640
  minimum.
- **Editor testing limit.** The windowed editor (`terrane-app`) was built and
  tested on Linux under Xvfb only: the `--smoke` run and offscreen snapshots /
  renders (llvmpipe). The v1.3.0 Material layers panel, Map viewer, Protect tool, flat pads,
  glTF import/export and v1.2.0 Objects panel, transform fields, CSG controls,
  selection outline, live viewport objects and the light/dark theme were verified by
  unit tests, synthetic GPU tests and 1440x900 snapshots in both themes; the native OS file dialogs, theme toggle and click-to-edit fields
  were not clicked by hand in a desktop window. It was **not**
  interacted with on a real display or on a hardware GPU. Orbit/pan/zoom
  viewport code, node palette actions, parameter edits, brush, mask, splat,
  river, road, object and undo/redo paths are covered by headless unit tests
  and Xvfb smoke; manual desktop use on macOS and Windows is unverified. Undo snapshots are bounded near 256 MiB (at most 32 steps,
  fewer on large grids), while the live heightfield plus maps and masks are
  still dense float32 arrays; 8192x8192 is accepted by the format but not
  benchmarked in the editor.
- **Packaging limits.** `packaging/homebrew/terrane.rb` and
  `packaging/scoop/terrane.json` are checked in with real sha256 values for the
  published v1.3.0 archives, updated by `scripts/update-packaging.sh`; the
  formula and manifest were not installed on a real Mac, Linuxbrew or Windows
  machine here. Package managers' tap/bucket layouts are not published as
  separate repositories; see `Install`. Release archives carry GitHub OIDC
  build provenance and sha256 checksums, not Apple notarisation or Windows
  Authenticode code signatures.
- **GPU benchmark limits.** `scripts/bench-gpu.sh` is public and runs on any
  adapter wgpu exposes. This VM only has llvmpipe software Vulkan, so the
  numbers recorded in `docs/PERFORMANCE.md` and
  `examples/renders/gpu-bench-vm.txt` are CPU-rasteriser numbers. **No
  hardware GPU result has been measured yet**; hardware numbers must be
  produced by users on their own machines.
- **Platforms.** The Linux archive was unpacked and run on this VM
  (`terrane --version` prints `terrane 1.3.0`, and `terrane-app --version`
  prints `terrane-app 1.3.0`). The macOS arm64 and Windows x86_64 archives are
  built by GitHub Actions runners and were not executed on this VM, so their
  binaries and editor are unverified at runtime. Binaries are not code-signed
  or notarised (they do have GitHub build provenance attestations). The
  prebuilt archives contain `terrane`, `terrane-mcp` and `terrane-app`.
- **Determinism.** Same seed, parameters, masks and graph give bit-identical
  results for any thread count on the same build and platform. The editor, CLI
  and MCP share one graph evaluator, one brush implementation and one mask/splat
  core; albedo bakes, texture sampling and colour-map export are also
  deterministic for any thread count. Cross-platform bit-identity is not
  claimed because libm `sin`/`cos`/`pow`/`atan` can differ in the last bit
  between platforms.
- **Grid size, masks and textures.** 16 to 8192 per side. Masks and splat
  planes are the same grid size as the heightfield and add one float32 channel
  each to the project file. Textures are stored at their imported PNG size as
  RGBA8 pixels (three 1024x1024 textures make a 1024 project roughly 55 MB).
  Bakes run at grid resolution. 4096x4096 generation was measured; 8192x8192 is
  accepted by the format and code but was not benchmarked. Mask, splat,
  texture and bake benchmarks measure 1024x1024; editor demo runs at 512x512.
- **Water plane.** Island presets (most of the border below sea level) draw an
  open sea to the horizon. Closed terrains draw water only inside the tile.
  Mask and splat views hide water.
- **Benchmarks** are single runs on a shared cloud VM, not averages with error
  bars. They describe this VM, not your hardware.
- **Meshes.** OBJ and STL use a vertex stride; for large grids pick
  `--max-vertices` or `--stride` deliberately so the mesh stays manageable.

## Documentation

- [docs/EROSION.md](docs/EROSION.md) - all erosion and surface process operators, parameters, invariants and limits
- [docs/PLUGINS.md](docs/PLUGINS.md) - sandboxed WASM plugin ABI v1, limits, CLI, MCP and graph usage
- [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md) - semver, `.terrane` format, CLI, MCP and plugin compatibility policy
- [docs/SPEC.md](docs/SPEC.md) - formats (v1 to v6, project schema v2), prompt plans, interchange rasters, tile sets, carving, mesh object, texture, albedo, mask and splat schema, graph schema, brush formulas, algorithms and guarantees
- [docs/INTERCHANGE.md](docs/INTERCHANGE.md) - EXR/TIFF/GeoTIFF headers and limits, tiled builds, split/combine and the render farm
- [docs/PROMPT.md](docs/PROMPT.md) - prompt rules, presets, local model setup, disclosure and proposal schema
- [web/README.md](web/README.md) - the browser build: what works, what is missing, build, serve and check
- [docs/releases/web-1.3.0-web.1.md](docs/releases/web-1.3.0-web.1.md) - Terrane Web 1.3.0-web.1 release notes (tag `web-v1.3.0`)
- [docs/ROADMAP.md](docs/ROADMAP.md) - what shipped, through the v1.3.0 milestone and the web build
- [docs/PARITY.md](docs/PARITY.md) - honest big-tool and EmberGen-style parity checklist with evidence and known gaps
- [docs/FORMAT.md](docs/FORMAT.md) - stable `.terrane` project format v2 JSON schema, binary layout, validation and v1-v5 migration
- [docs/CHANGELOG.md](docs/CHANGELOG.md) - release notes for 1.3.0, 1.2.0, 1.1.0, 1.0.0, 0.8.0, 0.7.0, 0.6.0, 0.5.0, 0.4.0, 0.3.0, 0.2.0 and 0.1.0
- [docs/releases/v1.3.0.md](docs/releases/v1.3.0.md) - v1.3.0 release notes (mirrors the GitHub Release body)
- [docs/DECISIONS.md](docs/DECISIONS.md) - design choices and why
- [docs/CLI.md](docs/CLI.md) - every command and flag
- [docs/MCP.md](docs/MCP.md) - MCP protocol and all 61 tools
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md) - benchmark method, full results and the public hardware GPU suite (`scripts/bench-gpu.sh`)
- [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) - build, test and style rules
- [docs/BRAND.md](docs/BRAND.md) - Meridian palette, editor look and brand rules

## License

MIT. See [LICENSE](LICENSE).
