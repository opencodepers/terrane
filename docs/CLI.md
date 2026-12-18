# CLI reference

The `terrane` binary is the command line front end to `terrane-core`,
`terrane-render` and `terrane-mcp`. Run `terrane --help` or
`terrane <command> --help` for the built-in help. Every command accepts `--json`
and prints one JSON object to stdout in that mode. Errors go to stderr and exit
with status 1.

```
terrane <COMMAND>

Commands:
  new       Create a new .terrane file (flat, or from a preset)
  gen       Generate a heightfield from a generator and operations
  erode     Run hydraulic erosion on a .terrane file
  thermal   Run thermal erosion (talus relaxation)
  info      Print information about a .terrane file
  maps      Write 2D map PNGs for a .terrane file
  export    Export PNG, RAW, OBJ or STL
  render    Render a .terrane file offscreen with wgpu
  set-meta  Change metadata of a .terrane file
  graph     Validate or run a node graph (validate, run)
  brush     Apply a brush dab to a heightfield
  mask      Generate, edit and export mask layers in a project
  splat     Assign material weights and export splat maps
  batch     Run a JSON file of jobs
  mcp       Run the built-in MCP server over stdio
  presets   List built-in terrain and erosion presets
```

There are 16 top-level commands; `graph`, `mask` and `splat` have subcommands.

## Common conventions

- Grid sizes: `--size N` sets a square grid; `--width` and `--height` override
  each side. Minimum 16, maximum 8192. Default 512.
- Presets: `alpine`, `island`, `canyon`, `badlands`, `dunes` (terrain presets
  for `new --preset` and `gen --preset`; erosion presets for `erode --preset`).
- Metadata flags where accepted: `--name`, `--world-size` (metres),
  `--height-scale` (metres), `--sea-level` (metres), `--seed`.
- `--json` prints machine-readable output for every command except `mcp`.
- Output from `render --json` includes `adapter`, `backend` and `elapsed_ms`.

## new

Create a flat or preset `.terrane` file.

```bash
terrane new --out island.terrane --preset island --size 1024 --seed 7 --json
terrane new --out flat.terrane --size 512 --fill 0.5
```

Flags: `--out` (required), `--preset`, `--size`, `--width`, `--height`,
`--seed`, `--name`, `--world-size`, `--height-scale`, `--sea-level`, `--fill`
(flat value, default 0.5), `--json`. A preset runs generation, hydraulic erosion
and thermal erosion in one step; seed defaults to 7 for presets and 1 for flat
files.

## gen

Generate a heightfield with one generator and optional operations. Does not run
erosion.

```bash
terrane gen --out hills.terrane --generator fbm --size 1024 --seed 7 --json
terrane gen --out hills.terrane --generator fbm --frequency 2.6 --octaves 8 \
  --ops-file ops.json --json
```

Flags: `--out` (required), `--preset` (runs a full preset instead),
`--generator` (`fbm`, `ridged`, `billow`, `domain_warp`, `island`, `terraces`,
`gradient`; default `fbm`), `--size`, `--width`, `--height`, `--seed`, `--name`,
`--world-size`, `--height-scale`, `--sea-level`, `--frequency`, `--octaves`,
`--lacunarity`, `--gain`, `--offset`, `--warp-strength`, `--warp-frequency`,
`--base-frequency`, `--base-octaves`, `--mask` (`radial` or `noise`), `--edge`,
`--falloff`, `--threshold`, `--softness`, `--warp`, `--steps`, `--sharpness`,
`--wobble`, `--angle-deg`, `--start`, `--end`, `--curve`, `--ops`, `--ops-file`,
`--mask-png PATH` (grayscale mask PNG used to blend the generated heights toward
0.5), `--json`.

Operations are a JSON array using `op` tags: `add`, `multiply`, `blend`, `min`,
`max`, `clamp`, `curve`, `levels`, `invert`, `autolevel`. Layer operands are
`{"kind":"generator","generator":{...}}` or `{"kind":"constant","value":0.5}`.
See [SPEC.md](SPEC.md) section 3 for every field.

## erode

Run hydraulic erosion in place and store erosion, deposition, flow and wetness
maps in the file.

```bash
terrane erode --in hills.terrane --out hills.terrane --preset alpine --json
terrane erode --in hills.terrane --out hills.terrane --droplets 150000 --seed 3 --json
```

Flags: `--in`, `--out` (required; may be the same path), `--preset`, `--droplets`,
`--inertia`, `--capacity`, `--erosion-rate`, `--deposition-rate`,
`--evaporation`, `--gravity`, `--min-slope`, `--brush-radius`, `--seed`,
`--max-steps`, `--wave-size`, `--mask NAME_OR_PNG` (stored project mask name or
grayscale mask PNG; limits where erosion and deposition apply), `--json`.
Explicit flags override the preset. Defaults match `ErosionParams` in
[SPEC.md](SPEC.md) section 4. `--wave-size` changes batching only and never
changes output with thread count. The command loads and saves the whole
project, so graph, masks and splat data are preserved.

## thermal

Run thermal erosion (talus relaxation) in place.

```bash
terrane thermal --in hills.terrane --out hills.terrane --talus 35 --iterations 40 --strata 9 --json
terrane thermal --in hills.terrane --out hills.terrane --hardness rock.png
```

Flags: `--in`, `--out` (required), `--talus` (degrees, default 35),
`--iterations` (default 40), `--rate` (default 0.5), `--hardness` (8-bit
grayscale PNG sized to the grid, or resampled), `--strata N` (procedural strata
layers, 1 to 512), `--mask NAME_OR_PNG` (stored project mask name or grayscale
mask PNG; limits thermal relaxation), `--json`. `--hardness` and `--strata` both give hard rock a
higher talus angle; use one at a time.

## info

Print grid size, metadata, height range, statistics and stored maps.

```bash
terrane info --in hills.terrane --json
```

Flags: `--in` (required), `--json`. The JSON includes `format_version` (`3`
for files written by this build; older files load as `1` or `2`), `masks`,
`splat` material summaries and, when the project embeds a node graph, `graph`
with `nodes`, `connections`, `output`, `evaluated_nodes` and `node_types`
counts. Plain text output prints the format version, mask/splat and graph
summaries.

## graph validate

Validate a node graph from a JSON file or from the graph embedded in a project.

```bash
terrane graph validate --file graph.json --json
terrane graph validate --in project.terrane --json
```

Flags: `--file graph.json` or `--in project.terrane` (one is required), `--json`.
The JSON result has `source`, `valid`, `nodes`, `connections`, `output` and
`errors` (array of messages). All nodes, ports, type matches, single-input and
cycle rules and the single output rule are checked; see [SPEC.md](SPEC.md)
section 2.1 for the schema. An invalid graph prints the report and exits 1.

## graph run

Evaluate a node graph with `terrane-core` and save a `.terrane` v3 project with
the graph embedded in the header.

```bash
terrane graph run --file graph.json --out alpine.terrane --size 512 \
  --name alpine --world-size 4096 --height-scale 1150 --sea-level 69 --seed 7 --json
terrane graph run --in alpine.terrane --out alpine2.terrane --json
```

Flags: `--file graph.json` or `--in project.terrane` (one is required), `--out`
(required), `--size`, `--width`, `--height`, `--name`, `--world-size`,
`--height-scale`, `--sea-level`, `--seed`, `--json`. Without `--in`, defaults
are 512x512 and name from the output file stem. With `--in`, the project size
and metadata are kept unless flags override them. The result includes `output`,
`width`, `height`, `meta`, `graph` (`nodes`, `connections`, `evaluated_nodes`,
`order`), `size_bytes` and `elapsed_ms`. Output is bit-identical to the
equivalent `gen`/`erode`/`thermal` pipeline for the same graph, grid and
metadata.

## brush

Apply one brush dab to a heightfield and save the result. Keeps any embedded
node graph.

```bash
terrane brush --in alpine.terrane --out brushed.terrane --tool raise \
  --x 0.5 --y 0.5 --radius 0.15 --strength 0.2 --json
terrane brush --in flat.terrane --out flat2.terrane --tool flatten --target 0.3 --json
```

Flags: `--in` and `--out` (required; may be the same path), `--tool` (`raise`,
`lower`, `smooth`, `flatten`; default `raise`), `--x`, `--y` (normalized
`0..=1`, default 0.5), `--radius` (fraction of the tile, default 0.15),
`--strength` (`0..=1`, default 0.2), `--target` (flatten target, default mean
under the brush), `--json`. The result has `output`, `width`, `height`,
`graph_embedded`, `brush` (`tool`, `affected_cells`, `changed_cells`,
`max_delta`, `mean_delta`), `size_bytes` and `elapsed_ms`. See [SPEC.md](SPEC.md)
section 2.2 for the brush formulas.

## mask

Generate, combine, paint and export editable mask layers. Every mask subcommand
takes `--in project.terrane` and saves the project to `--out` (default: the input
path), preserving graph, masks and splat data.

```bash
terrane mask generate --in hills.terrane --name slope --kind slope --min-deg 5 --max-deg 55 --json
terrane mask generate --in hills.terrane --name ridge --kind noise --seed 5 --frequency 4 --json
terrane mask op --in hills.terrane --name rock --op combine --a slope --b ridge --mode multiply --json
terrane mask op --in hills.terrane --name soft --op blur --a rock --radius 3 --json
terrane mask paint --in hills.terrane --name painted --x 0.5 --y 0.5 --radius 0.2 --strength 0.8 --json
terrane mask export --in hills.terrane --name slope --out slope.png --json
terrane mask list --in hills.terrane --json
```

- `generate`: `--name NAME --kind slope|height|curvature|flow|wetness|noise|painted`.
  Parameters: `--min-deg`, `--max-deg`, `--low`, `--high`, `--strength`,
  `--radius`, `--seed`, `--frequency`, `--octaves`, `--lacunarity`, `--gain`,
  `--offset`, `--painted NAME` (source layer for `painted`).
- `op`: `--name NAME --op combine|invert|blur|erode|dilate|levels --a MASK`
  plus `--b MASK` for `combine`, and parameters `--mode add|multiply|min|max|subtract|screen`,
  `--amount`, `--radius`, `--in-low`, `--in-high`, `--gamma`, `--out-low`,
  `--out-high`.
- `paint`: `--name MASK` (created if missing), `--x`, `--y`, `--radius`,
  `--strength`, `--value` (default 1.0).
- `export`: `--name MASK --out mask.png` writes an 8-bit grayscale PNG.
- `list`: lists mask names with `min`, `max` and `mean`.

## splat

Assign and paint material weights, and export splat maps. `--out` defaults to
`--in` for edits.

```bash
terrane splat assign --in hills.terrane --material grass --weight 1.0 --json
terrane splat assign --in hills.terrane --material rock --mask slope --weight 0.9 --json
terrane splat paint --in hills.terrane --material snow --x 0.5 --y 0.3 --radius 0.2 --strength 0.8 --json
terrane splat export --in hills.terrane --out-dir splats --prefix splat --json
terrane splat list --in hills.terrane --json
```

- `assign`: `--material NAME` (added if missing), optional `--mask MASK` and
  `--weight` (default 1.0), `--replace` to replace instead of add, then
  normalizes all weights per cell.
- `paint`: `--material NAME`, `--x`, `--y`, `--radius`, `--strength`.
- `export`: writes `<prefix>-<material>.png` (8-bit grayscale plane) for every
  material plus `<prefix>-preview.png` (8-bit RGB combined preview). Default
  prefix `splat`.
- `list`: lists materials and plane statistics.

## maps

Write 2D PNG maps to a directory.

```bash
terrane maps --in hills.terrane --out-dir maps --maps height,shaded,colour,flow --json
```

Flags: `--in`, `--out-dir` (required), `--maps` (comma-separated: `height`,
`shaded`, `colour`, `flow`, `erosion`, `deposition`, `wetness`; default all),
`--grey` (grayscale for derivative maps instead of colour ramps), `--json`.
Files are named `heightmap.png`, `shaded.png`, `colour.png`, `flow.png`,
`erosion.png`, `deposition.png`, `wetness.png`. Flow, erosion, deposition and
wetness need a prior hydraulic erosion run; otherwise the command fails with a
message saying so.

## export

Export the heightfield to PNG, RAW, OBJ or STL.

```bash
terrane export --in hills.terrane --out hills.png --format png16 --json
terrane export --in hills.terrane --out hills.r32 --format raw32 --json
terrane export --in hills.terrane --out flow.png --format png8 --map flow --json
terrane export --in hills.terrane --out hills.obj --format obj --max-vertices 512 --json
```

Flags: `--in`, `--out`, `--format` (required; `png16`, `png8`, `raw16`, `raw32`,
`obj`, `stl`), `--map` (for `png8`: `height`, `shaded`, `colour`, `flow`,
`erosion`, `deposition`, `wetness`), `--stride` (mesh vertex stride), `--grey`
(grayscale for `png8` derivative maps), `--max-vertices` (default 512, chooses
the stride when `--stride` is absent), `--json`.

Formats: `png16` writes a 16-bit grayscale PNG; `raw16` writes little-endian
`u16` samples; `raw32` writes little-endian `f32`; `obj` writes a text mesh;
`stl` writes binary STL. Mesh heights are scaled by `height_scale_m`.

## render

Render offscreen with wgpu and write a PNG. Works with no display on Mesa
lavapipe (Vulkan).

```bash
terrane render --in hills.terrane --out hills.png --mode colour \
  --width 1440 --height 900 --azimuth 205 --elevation 28 --zoom 1.2 --json
```

Flags: `--in`, `--out` (required), `--width` (default 1280), `--height`
(default 800), `--mode` (`colour`, `shaded`, `wireframe`; default `colour`),
`--azimuth` (compass direction the camera looks toward, default 205),
`--elevation` (default 30), `--zoom` (default 1), `--target-x`, `--target-z`
(normalized target, default 0.5), `--target-height`, `--fov` (default 40),
`--sun-azimuth` (default 295), `--sun-altitude` (default 30), `--exaggeration`
(default 1), `--no-water`, `--wire-stride`, `--exposure` (default 1), `--haze`
(0 to 1, default 0.35), `--backend` (`auto`, `vulkan`, `gl`; default `auto`),
`--json`.

The JSON result contains `output`, `width`, `height`, `mode`, `elapsed_ms`,
`adapter` and `backend`.

## set-meta

Change metadata. Overwrites the input unless `--out` is given.

```bash
terrane set-meta --in hills.terrane --name "Alpine range" --sea-level 120 --json
```

Flags: `--in`, `--out`, `--name`, `--world-size`, `--height-scale`,
`--sea-level`, `--seed`, `--json`. With no metadata flag it reports the current
metadata.

## batch

Run a list of jobs in one process. Job argument keys are the long flags with
dashes replaced by underscores.

```json
{
  "jobs": [
    {"cmd": "gen", "out": "work/base.terrane", "generator": "fbm", "size": 512, "seed": 7},
    {"cmd": "erode", "in": "work/base.terrane", "out": "work/base.terrane", "preset": "alpine"},
    {"cmd": "thermal", "in": "work/base.terrane", "out": "work/base.terrane", "strata": 9},
    {"cmd": "render", "in": "work/base.terrane", "out": "work/base.png", "mode": "colour"}
  ]
}
```

```bash
terrane batch --file plan.json --json
```

Flags: `--file` (required), `--json`. Jobs run in order and stop at the first
failure with the job index and command in the error. `batch` and `mcp` cannot be
nested. The JSON result has `file`, `count` and `jobs` (each with `index`,
`cmd`, `result`).

`graph`, `brush`, `mask` and `splat` jobs use the same argument names as their
flags. A graph job needs `"action": "validate"` or `"action": "run"`; mask
and splat jobs need `"action"` matching their subcommand (`generate`, `op`,
`paint`, `export`, `list`, `assign`), for example
`{"cmd":"mask","action":"generate","in":"work/base.terrane","name":"slope","kind":"slope"}`
and `{"cmd":"splat","action":"assign","in":"work/base.terrane","material":"rock","mask":"slope"}`.

```json
{
  "jobs": [
    {"cmd": "graph", "action": "run", "file": "graph.json", "out": "work/graph.terrane", "size": 512},
    {"cmd": "brush", "in": "work/graph.terrane", "out": "work/brushed.terrane", "tool": "raise", "x": 0.5, "y": 0.5}
  ]
}
```

## presets

List terrain and erosion presets with their full parameters.

```bash
terrane presets --json
```

Flags: `--json`.

## mcp

Start the built-in MCP server on stdin and stdout. It has no flags other than
`--help`; logs are kept off stdout so the stream stays valid JSON-RPC. See
[MCP.md](MCP.md).

## Exit codes

- `0`: success.
- `1`: any error (invalid input, missing file, corrupt file, render failure).
  The message starts with `error: ` on stderr.
