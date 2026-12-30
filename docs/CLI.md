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
  migrate   Migrate a .terrane file (v1-v5) to the stable project schema v2
  maps      Write 2D map PNGs for a .terrane file
  export    Export PNG, RAW, OBJ, STL, glTF, GLB, EXR, TIFF or GeoTIFF
  render    Render a .terrane file offscreen with wgpu
  set-meta  Change metadata of a .terrane file
  graph     Validate or run a node graph (validate, run)
  brush     Apply a brush dab to a heightfield
  mask      Generate, edit and export mask layers in a project
  splat     Assign material weights and export splat maps
  material  Manage material layers: colour, roughness, textures, automatic weights and exports
  pad       Flatten and protect flat pads
  texture   Import and list PNG textures in a project
  albedo    Edit the albedo colour layer stack and material channels
  river     Carve and manage rivers in a project (carve, list, remove)
  road      Carve and manage roads in a project (carve, list, remove)
  object    Place, list, move, duplicate, remove and CSG mesh objects (add, list, move, duplicate, remove, csg)
  process   Run extended erosion and surface processes (fluvial, coastal, wind, glacial, snow, debris)
  plugin    List, validate and run sandboxed WASM plugin nodes (list, validate, run)
  bake      Bake colour, roughness and normal maps at grid resolution
  batch     Run a JSON file of jobs
  mcp       Run the built-in MCP server over stdio
  presets   List built-in terrain, erosion, prompt, river, road and object presets
  prompt    Turn a text description into a proposed heightmap plan (offline rules or a local model)
  tile      Build, split, combine and render tiled terrain sets (build, split, combine, render)
```

There are 29 top-level commands; `graph`, `mask`, `splat`, `material`, `pad`,
`texture`, `albedo`, `river`, `road`, `object`, `tile`, `process` and `plugin`
have subcommands. Files are written in the stable `.terrane` project schema v2
(envelope version 6 with `schema_version: 2`); v1 to v5 files still load and
are rewritten as schema v2 on save or with `terrane migrate`. See
[FORMAT.md](FORMAT.md) for the JSON schema.

## Common conventions

- Grid sizes: `--size N` sets a square grid; `--width` and `--height` override
  each side. Minimum 16, maximum 8192. Default 512.
- Presets: `alpine`, `island`, `canyon`, `badlands`, `dunes` (terrain presets
  for `new --preset` and `gen --preset`; erosion presets for `erode --preset`).
- Metadata flags where accepted: `--name`, `--world-size` (metres),
  `--height-scale` (metres), `--sea-level` (metres), `--seed`.
- `--json` prints machine-readable output for every command except `mcp`.
- Output from `render --json` includes `adapter`, `backend`, `driver`,
  `driver_info` and `elapsed_ms`.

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
grayscale mask PNG; limits where erosion and deposition apply), `--protect`
(keep rivers, roads, flat pads and the painted `protect` mask intact), `--protect-margin-m`
(default 0) and `--protect-feather-m` (default 12) for the protection corridor,
`--json`. `--protect` requires at least one enabled river, road, pad or
`protect` mask; when used together with `--mask`, the effective mask is
`base * (1 - protect)`. Since 1.3.0 the protection mask covers pads and the
painted `protect` mask as well as river and road corridors.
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
mask PNG; limits thermal relaxation), `--protect`, `--protect-margin-m` and
`--protect-feather-m` (protect stored river and road corridors; 1.1.0),
`--json`. `--hardness` and `--strata` both give hard rock a
higher talus angle; use one at a time.

## info

Print grid size, metadata, height range, statistics and stored maps.

```bash
terrane info --in hills.terrane --json
```

Flags: `--in` (required), `--json`. The JSON includes `format_version` (`6`
for files written by this build; older v1 to v5 files load and rewrite as
schema v2), `schema_version` (`2`, or `null` for an older file not yet
migrated), `masks`, `splat` material summaries, `textures` (name, kind, width,
height), `albedo` (`layers`, `roughness`, `normal`), `rivers`, `roads` and
`objects` summaries and, when the project embeds a node graph, `graph` with
`nodes`, `connections`, `output`, `evaluated_nodes` and `node_types` counts
(including `tile`, `process` and `plugin`). Plain text output prints the
format version and schema version, mask/splat/texture/albedo, river, road,
object and graph summaries.

## migrate

Migrate a `.terrane` file from envelope 1-5 to the stable project schema v2
(envelope 6). The migration is one-way and uses the same strict validation as
a normal load; unknown additive top-level v2 header fields are preserved.

```bash
terrane migrate --in old.terrane --out migrated.terrane --json
terrane migrate --in old.terrane --json          # atomically replace old.terrane
```

Flags: `--in` (required), `--out` (optional; defaults to in-place rewrite via a
sibling temporary file and rename), `--json`. The JSON result has `input`,
`output` and `migration` (`from_version`, `from_schema`, `to_version` = 6,
`to_schema` = 2, `migrated`, `preserved_extra_fields`). Running it on a current
schema v2 file is safe and reports `migrated: false`.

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

Evaluate a node graph with `terrane-core` and save a project schema v2 file
with the graph embedded in the header.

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
`lower`, `smooth`, `flatten`, `erode`; default `raise`), `--x`, `--y` (normalized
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

- `generate`: `--name NAME --kind slope|height|curvature|flow|wetness|noise|painted|protect`.
  Parameters: `--min-deg`, `--max-deg`, `--low`, `--high`, `--strength`,
  `--radius`, `--seed`, `--frequency`, `--octaves`, `--lacunarity`, `--gain`,
  `--offset`, `--painted NAME` (source layer for `painted`), and for `protect`
  (1.1.0) `--margin-m` (default 0) and `--feather-m` (default 12). `protect`
  builds the road and river protection corridor from the stored paths; it
  needs at least one enabled river or road.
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

## material

Manage material layers: colour, roughness, stored colour/roughness/normal
textures, tiling, mute flag, automatic slope/height/curvature weight rules and
exports. Weight planes live in the existing `splat:<name>` channels; layers are
stored in the additive top-level `materials` header field. `--out` defaults to
`--in` for edits.

```bash
terrane material list --in hills.terrane --json
terrane material add --in hills.terrane --name dirt --json
terrane material texture --in hills.terrane --name rock --kind albedo --texture rock
terrane material texture --in hills.terrane --name rock --kind roughness --texture rough
terrane material texture --in hills.terrane --name rock --kind normal --texture bump
terrane material move --in hills.terrane --name dirt --up --json
terrane material mute --in hills.terrane --name dirt --muted --json
terrane material auto --in hills.terrane --json
terrane material paint --in hills.terrane --name rock --x 0.5 --y 0.4 --radius 0.15 --strength 0.6 --json
terrane material export --in hills.terrane --out-dir material-maps --prefix material --json
terrane material remove --in hills.terrane --name dirt --json
```

- `list`: layers with colour, roughness, texture names, mute flag, tiling,
  slope/height/curvature rules and weight-plane statistics.
- `add` / `remove`: add or remove a layer and its weight plane (at least one
  material must remain; removing renormalises the splat).
- `move`: `--to INDEX` (0 is first), or `--up` / `--down`.
- `mute`: `--muted` (default) or `--unmute`. Muted layers get zero automatic
  weight and are skipped when baking.
- `texture`: `--kind albedo|roughness|normal --texture NAME` attaches an
  imported stored texture of the matching kind; `--texture -` clears it.
- `auto`: recompute weights from every layer's slope/height/curvature rules
  (normalised per cell; muted layers get 0).
- `paint`: soft dab into one weight plane (`--x`, `--y`, `--radius`,
  `--strength`).
- `export`: writes `<prefix>-<layer>.png` weight PNGs, `<prefix>-preview.png`,
  `<prefix>-packed-<n>.png` packed RGBA splat maps (four layers each),
  `<prefix>-albedo.png`, `<prefix>-roughness.png` and `<prefix>-normal.png`
  (combined tangent-space normal map). Default prefix `material`.

## pad

Flatten a circular flat pad into the terrain and protect it from erosion and
carving. Pads are stored in the additive top-level `pads` header field.

```bash
terrane pad add --in hills.terrane --name camp --x 0.45 --y 0.5 --radius-m 120 --falloff-m 40 --json
terrane pad list --in hills.terrane --json
terrane pad remove --in hills.terrane --name camp --json
```

- `add`: `--name`, `--x`, `--y` (normalized tile coordinates), `--radius-m`
  (flat radius), `--falloff-m` (blend falloff outside the flat radius, default
  10), `--height-m` (absolute target height in metres; default is the terrain
  height at the centre). An existing pad with the same name is replaced.
- `list`: stored pads with centre, radii, target height and mean height delta.
- `remove`: removes the stored pad; the terrain is not restored.

## texture

Import PNG images into a project and list the stored textures. Textures are
stored as RGBA8 inside the project schema v2 file and keep the project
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
`shaded`, `colour`, `normal`, `albedo` (aliases `baked`, `material`), `flow`,
`erosion`, `deposition`, `wetness`, `sediment`; default all), `--format`
(`png8` default, or `png16` for 16-bit scalar maps; 1.3.0), `--normal-strength`
(`0..=16`, default 1.0; 1.1.0), `--grey` (grayscale for derivative maps
instead of colour ramps), `--json`. Files are named `heightmap.png`,
`shaded.png`, `colour.png`, `normal.png`, `albedo.png`, `flow.png`,
`erosion.png`, `deposition.png`, `wetness.png`, `sediment.png`. The default map
list is nine maps (plus `albedo.png` when the project has albedo layers or a
splat map) and includes `normal.png` since 1.1.0 and `sediment.png` since
1.3.0. Flow, erosion, deposition, wetness and sediment need a prior hydraulic
erosion run; when `--maps` is explicit the command fails with a message saying
so, and with the default list the unavailable maps are skipped and listed.
Sediment is derived deterministically from erosion, deposition and flow (no
extra payload channel). With `--format png16`, scalar maps (including normal)
are written as 16-bit PNGs. The normal map is OpenGL-convention tangent space:
flat ground is `128,128,255`, red is east `+X`, green is north `+Y`.

## export

Export the heightfield to PNG, RAW, OBJ, STL, OpenEXR, TIFF or GeoTIFF.

```bash
terrane export --in hills.terrane --out hills.png --format png16 --json
terrane export --in hills.terrane --out hills.r32 --format raw32 --json
terrane export --in hills.terrane --out flow.png --format png8 --map flow --json
terrane export --in hills.terrane --out albedo.png --format png8 --map albedo --json
terrane export --in hills.terrane --out hills.obj --format obj --max-vertices 512 --json
terrane export --in hills.terrane --out plain.obj --format obj --no-objects --json
terrane export --in hills.terrane --out hills.exr --format exr32 --map height --json
terrane export --in hills.terrane --out hills16.exr --format exr16 --map height --json
terrane export --in hills.terrane --out hills.tif --format tiff32 --map height --json
terrane export --in hills.terrane --out hills-geo.tif --format geotiff32 --map height \
  --origin-x 500000 --origin-y 4200000 --pixel-size 4 --json
```

Flags: `--in`, `--out`, `--format` (required; `png16`, `png8`, `raw16`, `raw32`,
`obj`, `stl`, `gltf`, `glb`, `exr16`, `exr32`, `tiff16`, `tiff32`, `geotiff16`,
`geotiff32`),
`--map` (for `png8` and raster formats: `height`, `shaded`, `colour`, `normal`,
`albedo`, `flow`, `erosion`, `deposition`, `wetness`; `albedo` writes the baked
colour map; raster formats default to `height`), `--normal-strength`
(`0..=16`, default 1.0, applies to `--map normal`; 1.1.0), `--origin-x`, `--origin-y` (GeoTIFF
top-left tiepoint in metres, default 0), `--pixel-size` (GeoTIFF pixel size in
metres, default `world_size_m / width`), `--stride` (mesh vertex stride),
`--grey` (grayscale for `png8` derivative maps), `--max-vertices` (default 512,
chooses the stride when `--stride` is absent), `--no-objects` (omit stored mesh
objects from OBJ/STL), `--json`.

Formats: `png16` writes a 16-bit grayscale PNG; `raw16` writes little-endian
`u16` samples; `raw32` writes little-endian `f32`; `obj` writes a text mesh;
`stl` writes binary STL. Mesh heights are scaled by `height_scale_m`. By default
`obj` and `stl` exports include the terrain plus every stored mesh object in
world coordinates: OBJ adds one `o <name>` group per object with face normals,
STL appends its triangles. The JSON result reports the number of included
objects in `objects`.

Raster formats write uncompressed scanline OpenEXR (`exr16` half float,
`exr32` float) or uncompressed classic TIFF (`tiff16` unsigned 16-bit,
`tiff32` float), with optional GeoTIFF tags (`geotiff16`, `geotiff32`). Height
is normalized `0..1`; derivative maps are raw stored floats and need erosion
maps; shaded, colour and normal are 8-bit values scaled to `0..1` in RGB.
`tiff16` and `geotiff16` support height, shaded, colour and normal only. The JSON result adds
`channels`, `sample`, `georeferenced`, `origin_x`, `origin_y` and `pixel_size`
for raster formats. See [INTERCHANGE.md](INTERCHANGE.md) for headers and limits.

Notes (1.3.0): `png8`/`png16` with `--map sediment` write the derived
sediment map (`--map` accepts `height`, `shaded`, `colour`, `normal`, `albedo`,
`flow`, `erosion`, `deposition`, `wetness`, `sediment`). `--format gltf` and
`--format glb` export the whole scene as glTF 2.0: terrain mesh (POSITION,
NORMAL, TEXCOORD_0, indices) with a PBR terrain material (baked albedo,
roughness packed in G/B with metallic 0, combined tangent-space normal),
every splat weight PNG and packed splat PNG as named images, and every placed
object as its own node and mesh. `.gltf` uses a base64 data-URI buffer; `.glb`
uses a binary chunk. `extras.terrane` records the splat and packed texture
references and the JSON result reports `terrain_vertices`, `terrain_triangles`,
`objects`, `images`, `materials` and `bytes`.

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

Stored mesh objects are passed to the offscreen renderer and composited with
the terrain using per-pixel depth, so they appear at their snapped positions.
The JSON result contains `output`, `width`, `height`, `mode`, `objects`,
`elapsed_ms`, `adapter` and `backend`.

## set-meta

Change metadata. Overwrites the input unless `--out` is given.

```bash
terrane set-meta --in hills.terrane --name "Alpine range" --sea-level 120 --json
```

Flags: `--in`, `--out`, `--name`, `--world-size`, `--height-scale`,
`--sea-level`, `--seed`, `--json`. With no metadata flag it reports the current
metadata.

## river

Carve a river channel into the project heightfield and manage stored river
specs.

```bash
terrane river carve --in hills.terrane --name main --points "0.05,0.2;0.5,0.45;0.95,0.85" \
  --width 140 --depth 28 --bed-slope 0.012 --meander 35 --bank-falloff 30 --flow-detail 0.6 \
  --mask river --json
terrane river list --in hills.terrane --json
terrane river remove --in hills.terrane --name main --json
```

`river carve` flags: `--in`, `--out` (default overwrite input), `--name`
(replaces a stored river with the same name), `--points` (`"x,y;x,y"` pairs,
whitespace-separated pairs, or JSON `[[x,y],...]`; at least two points inside
`0..=1`) or `--path-file FILE` (JSON `[[x,y],...]`, GeoJSON LineString or CSV
`x,y` lines; 1.3.0), `--width` (full channel width, metres), `--depth`
(metres), `--width-profile` / `--depth-profile` (comma-separated per-point
values in metres, one per path point; 1.3.0), `--protect-margin-m` (default 0),
`--protect-feather-m` (default 12) and `--no-protect` (carving protects pads,
the painted `protect` mask and existing roads by default; 1.3.0),
`--bed-slope` (metres per metre, default 0.01), `--meander` (lateral amplitude,
metres, default 0), `--meander-frequency` (cycles per 1000 m, default 2),
`--meander-seed` (default 1), `--bank-falloff` (metres, default 25),
`--flow-detail` (0..1 bed ripple strength, default 0.5), `--mask NAME`
(adds or replaces a stored mask layer for the carved corridor; omit for no
mask), `--json`. The supplied spec is carved once into the current
heightfield and stored in `rivers`; carving never raises terrain. The JSON
result includes `command`, `name`, `replaced`, `report` (`carved_cells`,
`max_cut_m`, `mean_cut_m`), `carved_cells`, `max_cut_m`, `mask`, `rivers` and
`masks`.

`river list` prints stored river specs. `river remove` removes a stored spec
only; the terrain stays carved. Both take `--in` and `--json` (`remove` also
takes `--out`).

## road

Carve a crowned road with shoulders and cut/fill slopes, and manage stored
road specs.

```bash
terrane road carve --in hills.terrane --name pass --points "0.04,0.7;0.35,0.5;0.7,0.4;0.96,0.25" \
  --width 16 --shoulder 8 --mode both --max-cut-slope 1.0 --max-fill-slope 1.0 \
  --crown 0.08 --smoothing 30 --mask road --json
terrane road list --in hills.terrane --json
terrane road remove --in hills.terrane --name pass --json
```

`road carve` flags: `--in`, `--out` (default overwrite input), `--name`
(replaces a stored road with the same name), `--points` (same syntax as
`river carve`) or `--path-file`, `--width` (surface width, metres),
`--protect-margin-m`, `--protect-feather-m`, `--no-protect` (protects pads,
the painted `protect` mask and existing rivers by default; 1.3.0), `--shoulder` (metres,
default 6), `--mode` (`cut`, `fill` or `both`; default `both`), `--max-cut-slope`
and `--max-fill-slope` (rise per run, default 1), `--crown` (centre crown,
metres, default 0.08), `--smoothing` (path profile smoothing distance, metres,
default 30, 0 disables), `--mask NAME` (optional road mask), `--json`. `cut`
only lowers terrain and `fill` only raises it. The JSON result includes
`command`, `name`, `replaced`, `report` (`changed_cells`, `cut_cells`,
`fill_cells`, `max_cut_m`, `max_fill_m`), `changed_cells`, `cut_cells`,
`fill_cells`, `mode`, `mask`, `roads` and `masks`.

`road list` prints stored road specs. `road remove` removes a stored spec only;
the terrain stays carved.

## object

Place, list, move and remove mesh objects stored in the project.

```bash
terrane object add --in scene.terrane --name crate --kind box --position 0.4,0.5 \
  --width 12 --depth 8 --height 6 --rotation 20 --scale 1.2 --json
terrane object add --in scene.terrane --name tower --kind cylinder --position 0.55,0.45 \
  --radius 4 --height 22 --segments 16 --json
terrane object add --in scene.terrane --name spire --kind cone --position 0.65,0.6 \
  --radius 7 --height 26 --json
terrane object add --in scene.terrane --name shrine --kind obj --position 0.3,0.7 \
  --obj shrine.obj --no-snap --offset 1.5 --json
terrane object add --in scene.terrane --name monument --kind stl --position 0.5,0.5 \
  --stl monument.stl --scale 2 --json
terrane object list --in scene.terrane --json
terrane object move --in scene.terrane --name tower --position 0.5,0.5 --rotation 45 --no-snap --json
terrane object remove --in scene.terrane --name spire --json

# 1.2.0: extended transforms, duplicate and CSG
terrane object move --in scene.terrane --name tower --rotation-x 12 --rotation-z -8 \
  --scale-x 1.2 --scale-y 1 --scale-z 0.9 --json
terrane object duplicate --in scene.terrane --name tower --new-name tower_b --json
terrane object csg --in scene.terrane --op union --a tower --b tower_b --name towers --json
terrane object csg --in scene.terrane --op subtract --a towers --b terrain --json
```

Kinds are `box` (`--width`, `--depth`, `--height`), `cylinder` and `cone`
(`--radius`, `--height`, optional `--segments` default 16), `obj` (Wavefront
OBJ file via `--obj`), `stl` (binary or ASCII STL file via `--stl`, 1.1.0;
vertices deduplicated, at most 200,000 vertices and 400,000 triangles) and
`gltf` (`.gltf` 2.0 or `.glb` file via `--gltf`, 1.3.0; node transforms baked,
buffers from data URIs, external files, BIN chunks or embedded GLB data).
Vertices and triangles are embedded in the project for `obj`, `stl` and `gltf`.
Common flags: `--in`, `--out` (default overwrite input), `--name` (unique for
`add`), `--position "x,y"` in normalized `0..=1` tile coordinates,
`--rotation` (yaw degrees, default 0), `--scale` (default 1), `--offset`
(metres after snapping, default 0), `--no-snap` (keep the base at y = 0
instead of snapping to terrain; snapping is on by default), `--json`.

`object add` and `object move` accept the additive transform flags
`--rotation-x` (pitch around X, degrees), `--rotation-z` (roll around Z,
degrees), `--scale-x`, `--scale-y` and `--scale-z` (per-axis multipliers on top
of uniform `--scale`); rotation order is Y then X then Z. `object move` takes
`--name` and any of `--position`, `--rotation`, `--rotation-x`,
`--rotation-z`, `--scale`, `--scale-x`, `--scale-y`, `--scale-z`, `--offset`,
`--snap`, `--no-snap`; omitted fields stay unchanged. Summaries include all
transform fields plus `vertices` and `triangles` for `obj`/`stl`/`gltf` objects.

`object duplicate --in FILE [--out FILE] --name NAME [--new-name NEW] [--json]`
copies an object with its shape and transform under the default unique name
`<name>_copy` (or `<name>_copy_2`, ... when taken; `--new-name` must be free and
differ from the source). JSON: `command`, `source`, `object`, `objects`.

`object csg --in FILE [--out FILE] --op union|subtract|intersect --a NAME --b NAME|terrain [--name RESULT] [--json]`
combines two mesh objects into a new `obj` object (inputs kept; default result
name `<a>_<op>_<b>`, numeric suffix if taken; `--name` must differ from the
inputs and be free) or combines mesh A with the terrain heightfield when `--b
terrain`. Mesh CSG limits: 20,000 triangles per input, 200,000 output vertices
and 400,000 output triangles. Terrain CSG applies a vertical-column envelope
(union raises covered cells to the mesh top, subtract lowers them to the mesh
bottom, intersect clamps inside the footprint and flattens outside) and errors
when no cell is covered. JSON: `command`, `op`, `target` (`object` or
`terrain`), `a`, `b`, `result` (mesh target) or `object` + `report`
(`covered_cells`, `changed_cells`, `max_delta_m`, terrain target), `objects`,
`output` and project summary fields. `object list` and `object remove` take
`--in` and `--json` (`remove` also takes `--out`). Stored objects are rendered
by `render` and included by default in OBJ/STL `export`.

## prompt

Turn a text description into a proposed heightmap plan. By default the
command only prints the proposal (the graph and its parameters); it writes no
files and applies nothing until you pass `--apply --out PATH`.

```bash
terrane prompt --text "snowy mountain ridge with a river valley" --json
terrane prompt --text "desert dunes" --seed 12 --size 512 --apply --out dunes.terrane --json
terrane prompt --text "rolling hills with a road over the pass" --offline --json
```

Flags: `--text` (required), `--seed` (default 7), `--offline` (force offline
keyword rules), `--model-endpoint URL`, `--model NAME`, `--apply`, `--out PATH`
(required with `--apply`), `--size` (default 512), `--width`, `--height`,
`--json`.

Two paths exist:

- **Offline keyword rules** (default): deterministic keyword rules map the
description to one of the prompt presets (`alpine-peaks`, `mountain-river`,
`desert-dunes`, `coastal-cliffs`, `rolling-road`, `volcanic-crater-lake`,
`rolling-hills`, `canyon`), build a node graph from generators, operations,
hydraulic and thermal erosion, and add carved rivers, a carved road, splat
materials, albedo layers and optional mesh objects (for example a watchtower,
lighthouse or cabin). The same text and seed always give the same plan and the
same project. This path uses no model and makes no network call.
- **Local model** (`--model-endpoint`): explicitly enable an
  OpenAI-compatible local server such as llama.cpp (`llama-server`) or Ollama
  (`POST /v1/chat/completions`), for example:
  `terrane prompt --text "coastal cliffs with beach" --model-endpoint http://127.0.0.1:8080/v1/chat/completions --model local-model --json`.
  Only loopback `http://` URLs (`localhost`, `127.0.0.1` and `[::1]`) are
  accepted; LAN hosts, remote hosts and `https://` are rejected before any
  connection. The model is used only when `--model-endpoint` is passed on the
  command line. No endpoint, API key or model is read from the environment,
  no defaults are set and no `Authorization` header is sent. `--offline`
  forces the keyword rules even when an endpoint is passed.

The JSON output always includes `source` (`offline` or `model`), `model`,
`endpoint`, `disclosure` (a plain sentence that says whether offline rules or
a named local model were used), `preset`, `keywords`, `steps`, graph counts
and the full proposed `prompt_plan`. With `--apply` it also includes the
saved `output`, `width`, `height`, `masks`, `splat_materials`, `size_bytes`,
`applied: true` and `elapsed_ms`.

The local model is asked for one JSON object: either a `preset` name with
optional seed, metadata, rivers, roads, objects, materials, splats and albedo
layers, or a full `graph` object (`terrane-graph` version 1) plus optional
carve extras. The reply is validated and applied through the same
`PromptPlan::apply` path as the offline fallback. If the server is not
running, returns an HTTP error or returns invalid JSON, the command exits 1
with a clear message; use `--offline` to build a plan without a model. The
model path was tested against a local mock OpenAI server, not against real
model weights in the release VM.

## tile

Build, split, combine and render tiled terrain sets. A tile set is a folder with
`tiles.json` (`format: "terrane-tiles"`, `version: 1`) and tile `.terrane`
project schema v2
files. See [INTERCHANGE.md](INTERCHANGE.md) for the manifest and limits.

```bash
terrane tile build --out-dir tiles --cols 2 --rows 2 --tile-size 1024 \
  --generator fbm --seed 21 --frequency 3.4 --octaves 8 \
  --name "Tiled world" --world-size 8192 --height-scale 1500 \
  --ops '[{"op":"curve","points":[[0,0],[0.5,0.6],[1,1]]}]' --json
terrane tile combine --in-dir tiles --out world.terrane --json
terrane tile split --in world.terrane --out-dir parts --cols 4 --rows 4 --json
terrane tile render --in-dir tiles --out-dir renders --width 720 --height 450 \
  --mode colour --jobs 2 --mosaic mosaic.png --json
```

### tile build

Flags: `--out-dir` (required), `--cols` (default 2), `--rows` (default 2),
`--tile-size` (default 512), `--tile-width`, `--tile-height`, `--prefix`
(default `tile`), `--generator` (default `fbm`), `--seed`, `--name`,
`--world-size`, `--height-scale`, `--sea-level`, `--frequency`, `--octaves`,
`--lacunarity`, `--gain`, `--offset`, `--warp-strength`, `--warp-frequency`,
`--ops`, `--ops-file`, `--json`. Tiles are evaluated at global world
coordinates, so borders are seamless; without `AutoLevel` the combined tiles
are bit-identical to a full-world `gen`. Total world is capped at 8192x8192 and
peak memory is one tile. Tiled builds do not run erosion. The JSON result has
`out_dir`, `manifest`, `format`, `version`, `cols`, `rows`, `tile_width`,
`tile_height`, `world_width`, `world_height`, `tile_count`, `tiles`, `meta`,
`peak_tile_bytes`, `generator` and `elapsed_ms`.

### tile split

Flags: `--in` (required), `--out-dir` (required), `--cols` (default 2),
`--rows` (default 2), `--prefix` (default `tile`), `--json`. Width and height
must divide evenly; each tile must be at least 16x16. Heights and erosion maps
are copied exactly; graph, masks, splat, textures, albedo, rivers, roads and
objects are not split.

### tile combine

Flags: `--in-dir` (required), `--out` (required), `--json`. Validates the
manifest, tile sizes and map presence, stitches row-major and saves a
project schema v2 file.

### tile render

Flags: `--in-dir`, `--out-dir` (required), `--width` (default 1280), `--height`
(default 800), `--mode`, `--azimuth`, `--elevation`, `--zoom`, `--target-x`,
`--target-z`, `--sun-azimuth`, `--sun-altitude`, `--exaggeration`, `--no-water`,
`--exposure`, `--haze`, `--backend`, `--jobs` (default 1, 1 to 64 OS threads),
`--force` (re-render existing PNGs), `--mosaic PATH` (stitched PNG), `--json`.
Existing PNGs are skipped unless `--force` is given; `render-manifest.json` is
updated after each tile. The JSON result has `format`, `version`, `width`,
`height`, `jobs`, `adapter`, `backend`, `rendered`, `skipped`, `failed`,
`tiles`, `mosaic`, `elapsed_ms` and `errors`.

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

`graph`, `brush`, `mask`, `splat`, `texture`, `albedo`, `river`, `road` and
`object` jobs use the same argument names as their flags. A graph job needs
`"action": "validate"` or `"action": "run"`; mask, splat, texture, albedo,
river, road and object jobs need `"action"` matching their subcommand
(`generate`, `op`, `paint`, `export`, `list`, `assign`, `import`, `layer`,
`roughness`, `normal`, `clear`, `carve`, `remove`, `add`, `move`), for example
`{"cmd":"mask","action":"generate","in":"work/base.terrane","name":"slope","kind":"slope"}`,
`{"cmd":"splat","action":"assign","in":"work/base.terrane","material":"rock","mask":"slope"}`,
`{"cmd":"texture","action":"import","in":"work/base.terrane","png":"rock.png","name":"rock","kind":"albedo"}`
and
`{"cmd":"albedo","action":"layer","in":"work/base.terrane","name":"rock","kind":"texture","texture":"rock"}`.
Top-level `bake` jobs take `in`, `out` and optional `roughness` and `normal`.
`prompt` jobs have no `action`; give `text` plus optional `seed`, `offline`,
`model_endpoint`, `model`, `apply`, `out`, `size`, `width`, `height`.

```json
{
  "jobs": [
    {"cmd": "prompt", "text": "desert dunes", "json": true},
    {"cmd": "prompt", "text": "snowy mountain ridge with a river valley", "seed": 7, "size": 512, "apply": true, "out": "work/river.terrane"}
  ]
}
```
Carve and object jobs accept the same fields, for example
`{"cmd":"river","action":"carve","in":"work/base.terrane","name":"creek","points":"0.1,0.3;0.9,0.7","width":160,"depth":60,"mask":"creek_mask"}`,
`{"cmd":"road","action":"carve","in":"work/base.terrane","name":"track","points":"0.1,0.7;0.9,0.3","width":120,"mode":"fill"}`
and
`{"cmd":"object","action":"add","in":"work/base.terrane","name":"crate","kind":"box","position":"0.4,0.4","width":10,"depth":8,"height":6}`.

```json
{
  "jobs": [
    {"cmd": "graph", "action": "run", "file": "graph.json", "out": "work/graph.terrane", "size": 512},
    {"cmd": "brush", "in": "work/graph.terrane", "out": "work/brushed.terrane", "tool": "raise", "x": 0.5, "y": 0.5}
  ]
}
```

## process

Run one of the six extended deterministic process operators on a `.terrane`
project. All flags have defaults; `--seed` defaults to the project metadata
seed; `--mask` takes a stored mask layer name or a grayscale mask PNG.

```bash
terrane process fluvial --in alpine.terrane --out fluvial.terrane --iterations 24 --mask painted --json
terrane process coastal --in alpine.terrane --out coastal.terrane --wave-azimuth-deg 270 --json
terrane process wind --in alpine.terrane --out wind.terrane --strength 0.5 --json
terrane process glacial --in alpine.terrane --out glacial.terrane --snowline 0.5 --json
terrane process snow --in alpine.terrane --out snow.terrane --snowfall 0.02 --json
terrane process debris --in alpine.terrane --out debris.terrane --initiation-angle-deg 32 --json
```

Each subcommand accepts `--in`, `--out`, `--mask`, `--protect`,
`--protect-margin-m` (default 0), `--protect-feather-m` (default 12), `--seed`,
`--json` and its operator flags. `--protect` protects stored river and road
corridors and requires at least one enabled path; with `--mask` the effective
mask is `base * (1 - protect)`. `fluvial` (`--iterations`, `--precipitation`, `--erodibility`,
`--m`, `--n`, `--dt`, `--deposition-rate`, `--max-incision`); `coastal`
(`--iterations`, `--sea-level`, `--wave-azimuth-deg`, `--wave-height-m`,
`--wave-power`, `--max-erosion`); `wind` (`--iterations`, `--wind-azimuth-deg`,
`--strength`, `--saltation-length`, `--max-erosion`); `glacial`
(`--iterations`, `--snowline`, `--accumulation-rate`, `--abrasion-rate`,
`--plucking-rate`, `--max-erosion`); `snow` (`--iterations`, `--snowline`,
`--snowfall`, `--wind-azimuth-deg`, `--wind-strength`, `--avalanche-angle-deg`);
`debris` (`--iterations`, `--initiation-angle-deg`, `--deposition-angle-deg`,
`--yield-strength`, `--flow-rate`, `--entrainment`, `--deposition-rate`,
`--max-entrainment`). The JSON result adds `process` (`operator`,
`eroded_cells`, `deposited_cells`, `total_erosion`, `total_deposition`),
`params`, `mask` and `elapsed_ms` to the usual save report. Parameters and
limits are listed in [EROSION.md](EROSION.md).

## plugin

List, validate and run sandboxed WebAssembly plugins.

```bash
terrane plugin list --dir examples/plugins --json
terrane plugin validate examples/plugins/terrain_terrace.wasm --json
terrane plugin run --plugin examples/plugins/terrain_terrace.wasm \
  --in alpine.terrane --out terraced.terrane --strength 0.85 --frequency 0.004 \
  --aux-a 8 --aux-b 0.012 --seed 7 --json
```

`plugin list` scans a folder for `.wasm` and `.wat` files and returns `dir`,
`count`, `valid` and `plugins` (`name`, `path`, `size_bytes`, `valid`,
`abi_version`, `error`). `plugin validate` prints the plugin info or exits
non-zero with `plugin rejected: ...`. `plugin run` accepts `--seed`
(default: project metadata seed), `--strength` (1.0), `--frequency` (0.05),
`--aux-a` (0.0), `--aux-b` (0.0) and returns `plugin` (`plugin`, `width`,
`height`, `fuel_used`, `fuel_limit`, `mean_abs_change`) plus `params` and
`elapsed_ms`. A trap, error status or non-finite output exits non-zero and
writes nothing. ABI and limits are in [PLUGINS.md](PLUGINS.md).

Batch jobs use `{"cmd": "process", "action": "fluvial", "in": ..., "out": ...}`
and `{"cmd": "plugin", "action": "run", "plugin": ..., "in": ..., "out": ...}`
(also `action: "list"` and `action: "validate"`).

## presets

List terrain, erosion, prompt, river, road and object presets with their full
parameters.

```bash
terrane presets --json
```

Flags: `--json`. The JSON has `terrain_presets` (five presets),
`erosion_presets` (five presets), `prompt_presets` (the eight prompt-friendly
scene presets `alpine-peaks`, `mountain-river`, `desert-dunes`,
`coastal-cliffs`, `rolling-road`, `volcanic-crater-lake`, `rolling-hills` and
`canyon`), `river_presets` (`alpine-river`, `valley-creek`), `road_presets`
(`hill-road`, `ridge-track`) and `object_presets` (`cabin`, `watchtower`,
`spire`). The river, road and object entries are ready-to-use example specs
for the carve and object commands.

## mcp

Start the built-in MCP server on stdin and stdout. It has no flags other than
`--help`; logs are kept off stdout so the stream stays valid JSON-RPC. See
[MCP.md](MCP.md).

## Exit codes

- `0`: success.
- `1`: any error (invalid input, missing file, corrupt file, render failure).
  The message starts with `error: ` on stderr.
