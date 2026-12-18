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
  texture   Import and list PNG textures in a project
  albedo    Edit the albedo colour layer stack and material channels
  bake      Bake colour, roughness and normal maps at grid resolution
  batch     Run a JSON file of jobs
  mcp       Run the built-in MCP server over stdio
  presets   List built-in terrain and erosion presets
```

There are 19 top-level commands; `graph`, `mask`, `splat`, `texture` and
`albedo` have subcommands.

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

Flags: `--in` (required), `--json`. The JSON includes `format_version` (`4`
for files written by this build; older v1, v2 and v3 files load and rewrite as
v4), `masks`, `splat` material summaries, `textures` (name, kind, width,
height), `albedo` (`layers`, `roughness`, `normal`) and, when the project
embeds a node graph, `graph` with `nodes`, `connections`, `output`,
`evaluated_nodes` and `node_types` counts. Plain text output prints the format
version, mask/splat/texture/albedo and graph summaries.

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

Evaluate a node graph with `terrane-core` and save a `.terrane` v4 project with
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
path), preserving graph, masks, splat, texture and albedo data.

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

## texture

Import PNG images into a project and list the stored textures. Textures are
stored as RGBA8 inside the `.terrane` v4 file and keep the project
deterministic.

```bash
terrane texture import hills.terrane rock.png --name rock --kind albedo --json
terrane texture import --in hills.terrane --png rough.png --name rough --kind roughness --out copy.terrane --json
terrane texture list --in hills.terrane --json
```

- `import`: `<PROJECT> <PNG>` positional or `--in` and `--png`; requires
  `--name NAME` and `--kind albedo|roughness|normal` (default `albedo`).
  `--out` defaults to `--in`. A duplicate name is an error unless `--replace`
  is given. JSON: `input`, `output`, `project`, `texture` (`name`, `kind`,
  `width`, `height`), `replaced`, `textures`, `elapsed_ms`.
- `list`: JSON: `input`, `count`, `textures` (`name`, `kind`, `width`,
  `height`).

## albedo

Edit the albedo layer stack and the roughness and normal channels. `--out`
defaults to `--in` for edits. Layers are stored bottom to top; adding a layer
with an existing name replaces it in place. Validation runs on save.

```bash
terrane albedo layer --in hills.terrane --name grass --kind colour --color 0.25,0.45,0.2 --opacity 0.9 --json
terrane albedo layer --in hills.terrane --name rock --kind slope --min-deg 25 --max-deg 55 --color 0.45,0.42,0.4 --splat-mask rock --json
terrane albedo layer --in hills.terrane --name snow --kind height --low 0.72 --high 0.9 --color 0.92,0.94,0.97 --json
terrane albedo layer --in hills.terrane --name mottle --kind noise --frequency 6 --color-a 0.2,0.25,0.15 --color-b 0.35,0.4,0.25 --mask grass --json
terrane albedo layer --in hills.terrane --name rocktex --kind texture --texture rock --tiling 2 --scale 1 --rotation 15 --json
terrane albedo layer --in hills.terrane --name old --remove --json
terrane albedo roughness --in hills.terrane --base 0.6 --texture rough --strength 0.5 --json
terrane albedo normal --in hills.terrane --texture normal --strength 1.2 --json
terrane albedo list --in hills.terrane --json
terrane albedo clear --in hills.terrane --all --json
```

- `layer`: `--name NAME`, `--kind colour|slope|height|noise|splat-mask|texture`,
  `--remove` to delete the named layer. Flags by kind: colour uses `--color`;
  slope uses `--color`, optional `--min-deg` (default 0) and `--max-deg`
  (default 60); height uses `--color`, optional `--low` (default 0) and
  `--high` (default 1); noise uses optional `--color-a` (default 0,0,0),
  `--color-b` (default 1,1,1), `--seed`, `--frequency`, `--octaves`,
  `--lacunarity`, `--gain`; splat-mask uses `--material` and `--color`;
  texture uses `--texture`, optional `--tiling`, `--scale`, `--rotation`
  (degrees) and `--planar` (disable triplanar projection). Colours are
  comma-separated `r,g,b` in 0..1. Common flags: `--opacity` (0..1, default 1),
  `--blend normal|multiply|add|screen|overlay`, `--mask MASK` or
  `--splat-mask MATERIAL` (scale the layer opacity), `--disabled` (keep the
  layer but skip it in bakes). JSON: `input`, `output`, `project`, `replaced`
  (or `removed`), `layer`, `layers`, `elapsed_ms`.
- `roughness`: `--base` (0..1, default 0.55), `--texture NAME` (must be a
  roughness texture), `--clear-texture`, `--strength` (0..4, default 0.5).
- `normal`: `--texture NAME` (must be a normal texture), `--clear-texture`,
  `--strength` (0..4, default 1.0).
- `list`: JSON with `layers`, `roughness` and `normal`.
- `clear`: removes all layers; `--all` also resets roughness and normal to
  their defaults.

## bake

Bake the layer stack and material channels at grid resolution. The colour map
is written to `--out` as an 8-bit RGB PNG; optional `--roughness` and
`--normal` paths write an 8-bit grayscale PNG and an 8-bit RGB tangent-space
normal map. Output is deterministic for any thread count.

```bash
terrane bake --in hills.terrane --out colour.png --roughness rough.png --normal normal.png --json
```

JSON: `input`, `output`, `width`, `height`, `albedo`, `roughness` (path or
null), `normal` (path or null), `layers`, `bytes`, `elapsed_ms`.

## maps

Write 2D PNG maps to a directory.

```bash
terrane maps --in hills.terrane --out-dir maps --maps height,shaded,colour,albedo,flow --json
```

Flags: `--in`, `--out-dir` (required), `--maps` (comma-separated: `height`,
`shaded`, `colour`, `albedo` (aliases `baked`, `material`), `flow`, `erosion`,
`deposition`, `wetness`; default all), `--grey` (grayscale for derivative maps
instead of colour ramps), `--json`. Files are named `heightmap.png`,
`shaded.png`, `colour.png`, `albedo.png`, `flow.png`, `erosion.png`,
`deposition.png`, `wetness.png`. The default map list includes `albedo.png`
when the project has albedo layers or a splat map. Flow, erosion, deposition
and wetness need a prior hydraulic erosion run; otherwise the command fails
with a message saying so.

## export

Export the heightfield to PNG, RAW, OBJ or STL.

```bash
terrane export --in hills.terrane --out hills.png --format png16 --json
terrane export --in hills.terrane --out hills.r32 --format raw32 --json
terrane export --in hills.terrane --out flow.png --format png8 --map flow --json
terrane export --in hills.terrane --out albedo.png --format png8 --map albedo --json
terrane export --in hills.terrane --out hills.obj --format obj --max-vertices 512 --json
```

Flags: `--in`, `--out`, `--format` (required; `png16`, `png8`, `raw16`, `raw32`,
`obj`, `stl`), `--map` (for `png8`: `height`, `shaded`, `colour`, `albedo`,
`flow`, `erosion`, `deposition`, `wetness`; `albedo` writes the baked colour
map), `--stride` (mesh vertex stride), `--grey`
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

`graph`, `brush`, `mask`, `splat`, `texture` and `albedo` jobs use the same
argument names as their flags. A graph job needs `"action": "validate"` or
`"action": "run"`; mask, splat, texture and albedo jobs need `"action"`
matching their subcommand (`generate`, `op`, `paint`, `export`, `list`,
`assign`, `import`, `layer`, `roughness`, `normal`, `clear`), for example
`{"cmd":"mask","action":"generate","in":"work/base.terrane","name":"slope","kind":"slope"}`,
`{"cmd":"splat","action":"assign","in":"work/base.terrane","material":"rock","mask":"slope"}`,
`{"cmd":"texture","action":"import","in":"work/base.terrane","png":"rock.png","name":"rock","kind":"albedo"}`
and
`{"cmd":"albedo","action":"layer","in":"work/base.terrane","name":"rock","kind":"texture","texture":"rock"}`.
Top-level `bake` jobs take `in`, `out` and optional `roughness` and `normal`.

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
