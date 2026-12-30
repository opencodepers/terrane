# MCP server reference

Terrane includes a Model Context Protocol server so AI clients and editors can
drive terrain generation, erosion, node graphs, brush edits, masks, splats,
textures, the albedo layer stack, colour-map baking, river and road carving,
mesh objects, material layers, flat pads, glTF/GLB scenes, prompt-to-heightmap
plans, interchange exports, tiled builds and rendering without the CLI. There
are 61 tools.

Start it with either binary:

```bash
terrane mcp
# or
terrane-mcp
```

Both speak **newline-delimited JSON-RPC 2.0 over stdio**: one JSON object per
line on stdin, one JSON object per line on stdout. Nothing else is written to
stdout. The protocol version reported by `initialize` is `2024-11-05`.

- `initialize` returns server info (`terrane-mcp`, version `1.0.0`), protocol
  version and capabilities (`tools` only).
- `notifications/initialized` is accepted silently (no response for a
  notification without an `id`).
- `ping` returns an empty result object.
- `tools/list` returns sixty-one tools, each with a JSON input schema.
- `tools/call` takes `{"name": "...", "arguments": {...}}` and returns
  `content`: a `text` block with pretty JSON, plus for `terrane_render` and
  `terrane_tile_render` (when `mosaic` is given) an `image` block with base64
  PNG. Tool failures return `isError: true` with a
  text block describing the problem, so the model can correct its arguments.

Errors use JSON-RPC codes: `-32700` parse error, `-32600` invalid request,
`-32601` unknown method, `-32602` unknown tool, `-32603` internal error.

## Tools

Argument names are snake_case and match the CLI long flags. Only `required`
arguments must be present; everything else uses the documented default.

### terrane_list_presets

List terrain presets, erosion presets and prompt-friendly scene presets
(`prompt_presets`: `alpine-peaks`, `mountain-river`, `desert-dunes`,
`coastal-cliffs`, `rolling-road`, `volcanic-crater-lake`, `rolling-hills`,
`canyon`). Arguments: none.

### terrane_generate

Generate a heightfield from a generator or a preset, apply optional operations,
and save a `.terrane` file.

| Argument | Type | Meaning |
| --- | --- | --- |
| `out` | string, required | Output `.terrane` path |
| `preset` | `alpine`, `island`, `canyon`, `badlands`, `dunes` | Run a full preset |
| `generator` | `fbm`, `ridged`, `billow`, `domain_warp`, `island`, `terraces`, `gradient` | Generator (default `fbm`) |
| `size`, `width`, `height` | integer | Grid dimensions (16..8192) |
| `seed` | integer | Seed |
| `name` | string | Terrain name |
| `world_size_m`, `height_scale_m`, `sea_level_m` | number | Metadata |
| `frequency`, `octaves`, `lacunarity`, `gain`, `offset` | number/integer | Noise parameters |
| `warp_strength`, `warp_frequency`, `warp_octaves` | number/integer | Domain warp |
| `mask` | `radial`, `noise` | Island mask |
| `edge`, `falloff`, `threshold`, `softness`, `warp` | number | Island parameters |
| `steps`, `sharpness`, `wobble` | integer/number | Terraces |
| `angle_deg`, `start`, `end`, `curve` | number | Gradient |
| `operations` | array of objects | Ops: add, multiply, blend, min, max, clamp, curve, levels, invert, autolevel |

### terrane_erode

Run hydraulic erosion and store erosion, deposition, flow and wetness maps.

| Argument | Type | Meaning |
| --- | --- | --- |
| `input`, `output` | string, required | Input and output `.terrane` paths |
| `preset` | string | Erosion preset name |
| `droplets`, `seed`, `max_steps`, `wave_size` | integer | Droplet count and controls |
| `inertia`, `capacity`, `erosion_rate`, `deposition_rate`, `evaporation`, `gravity`, `min_slope`, `brush_radius` | number | Erosion parameters |
| `mask` | string | Stored mask layer name or grayscale mask PNG |
| `protect` | boolean | Protect rivers, roads, flat pads and the painted `protect` mask (1.1.0; pads and painted mask since 1.3.0); requires at least one enabled source |
| `protect_margin_m`, `protect_feather_m` | number | Protection corridor margin (default 0) and feather (default 12) in metres |

### terrane_thermal

Run thermal erosion (talus relaxation) with optional hardness.

| Argument | Type | Meaning |
| --- | --- | --- |
| `input`, `output` | string, required | Paths |
| `talus_angle_deg` | number | Talus angle in degrees (default 35) |
| `iterations` | integer | Iterations (default 40) |
| `rate` | number | Relaxation rate (default 0.5) |
| `hardness_png` | string | Grayscale hardness PNG matching the grid |
| `strata_layers` | integer | Procedural strata layers (1..512) |
| `mask` | string | Stored mask layer name or grayscale mask PNG |
| `protect`, `protect_margin_m`, `protect_feather_m` | boolean, number, number | Same protection corridor as `terrane_erode` (1.1.0) |

### terrane_migrate

Migrate a `.terrane` envelope 1-6 file to the stable project schema v2
(envelope 6). Arguments: `input` (required), `output` (optional; default
replaces `input` atomically). Returns `input`, `output` and `migration`
(`from_version`, `from_schema`, `to_version` = 6, `to_schema` = 2, `migrated`,
`preserved_extra_fields`). Running it on a current v2 file is safe and reports
`migrated: false`. Unknown additive top-level header fields are preserved.

### terrane_info

Report dimensions, metadata, height statistics, available maps, the format
version, masks, splat map, stored textures, albedo layers, rivers, roads and
mesh objects. Arguments: `input` (string, required). The result includes
`format_version`, `textures` (`name`, `kind`, `width`, `height`), `albedo`
(`layers`, `layer_count`, `roughness`, `normal`), `graph` (`nodes`,
`connections`, `output`) or `null`, `rivers` with `river_count`, `roads` with
`road_count`, and `objects` (kind, placement and mesh counts) with
`object_count`.

### terrane_set_meta

Change metadata in place, or write to `output` when given.

| Argument | Type | Meaning |
| --- | --- | --- |
| `input` | string, required | Input path |
| `output` | string | Optional output path |
| `name` | string | New name |
| `world_size_m`, `height_scale_m`, `sea_level_m` | number | New values |
| `seed` | integer | New seed |

### terrane_maps

Write 2D PNG maps.

| Argument | Type | Meaning |
| --- | --- | --- |
| `input`, `out_dir` | string, required | Input file and output directory |
| `maps` | array | Subset of `height`, `shaded`, `colour`, `normal`, `flow`, `erosion`, `deposition`, `wetness` |
| `normal_strength` | number | Normal-map strength `0..=16` (default 1.0, 1.1.0) |
| `grey` | boolean | Grayscale for derivative maps |

The default map list writes eight PNGs after erosion, including `normal.png`
(OpenGL-convention tangent-space normal map; flat ground is `128,128,255`).

### terrane_export

Export PNG16, PNG8, RAW16, RAW32, OBJ, binary STL, uncompressed OpenEXR
(`exr16` half float, `exr32` float), uncompressed classic TIFF (`tiff16`
unsigned 16-bit, `tiff32` float) or GeoTIFF-style georeferenced TIFF
(`geotiff16`, `geotiff32`). OBJ and STL exports include stored mesh objects in
the same file: the terrain comes first as `o terrain`, then one `o <name>`
group per object in world coordinates. The result includes `objects` (number of
stored objects included); raster formats add `channels`, `sample`,
`georeferenced`, `origin_x`, `origin_y`, `pixel_size_x` and `pixel_size_y`.
See [INTERCHANGE.md](INTERCHANGE.md) for headers and limits.

| Argument | Type | Meaning |
| --- | --- | --- |
| `input`, `output` | string, required | Paths |
| `format` | string, required | `png16`, `png8`, `raw16`, `raw32`, `obj`, `stl`, `exr16`, `exr32`, `tiff16`, `tiff32`, `geotiff16`, `geotiff32` |
| `map` | string | Map for `png8` and raster formats (`height` default for rasters); `normal` is supported in `png8`, EXR, TIFF and GeoTIFF (1.1.0) |
| `normal_strength` | number | Normal-map strength `0..=16` (default 1.0) for `--map normal` |
| `origin_x`, `origin_y` | number | GeoTIFF top-left tiepoint in metres (default 0) |
| `pixel_size` | number | GeoTIFF pixel size in metres (default `world_size_m / width`) |
| `stride` | integer | Mesh vertex stride |
| `max_vertices` | integer | Automatic stride limit (default 512) |
| `grey` | boolean | Grayscale for `png8` derivative maps |

### terrane_render

Render offscreen with wgpu and save a PNG, including stored mesh objects with
depth-correct compositing against the terrain. Works headless on llvmpipe. The
result includes `objects` (number of stored objects drawn).

| Argument | Type | Meaning |
| --- | --- | --- |
| `input`, `output` | string, required | Paths |
| `width`, `height` | integer | Image size (default 1280x800) |
| `mode` | `colour`, `shaded`, `wireframe` | Render mode |
| `azimuth`, `elevation`, `zoom` | number | Camera |
| `target_x`, `target_z`, `target_height` | number | Target |
| `fov` | number | Field of view |
| `sun_azimuth`, `sun_altitude` | number | Sun |
| `exaggeration`, `exposure`, `haze` | number | Look controls |
| `no_water` | boolean | Disable the sea plane |
| `wire_stride` | integer | Wireframe vertex stride |
| `backend` | `auto`, `vulkan`, `gl` | Renderer backend |

The result has a JSON text block (including `adapter`, `backend` and
`elapsed_ms`) and a second content block:
`{"type": "image", "mimeType": "image/png", "data": "<base64>"}`.

### terrane_graph_validate

Validate a node graph. Give exactly one source:

| Argument | Type | Meaning |
| --- | --- | --- |
| `graph` | object | Node graph JSON (`format: "terrane-graph"`, `version: 1`, `nodes`, `connections`) |
| `graph_path` | string | Path to a graph JSON file |
| `input` | string | `.terrane` project with an embedded graph |

The result is `{source, valid, nodes, connections, output, errors}`. An invalid
graph is a normal result with `valid: false` and messages in `errors`, not a
tool error. No source gives a tool error asking for `graph`, `graph_path` or
`input`.

### terrane_graph_run

Evaluate a node graph and save a project schema v2 file with the graph embedded.
Takes `graph`, `graph_path` or `input` as above, plus:

| Argument | Type | Meaning |
| --- | --- | --- |
| `out` | string, required | Output `.terrane` path |
| `size`, `width`, `height` | integer | Grid dimensions (default: input project size, or 512) |
| `name` | string | Terrain name |
| `world_size_m`, `height_scale_m`, `sea_level_m` | number | Metadata |
| `seed` | integer | Metadata seed |

The result includes `output`, `width`, `height`, `meta`, `graph` (`nodes`,
`connections`, `evaluated_nodes`, `order`), `size_bytes` and `elapsed_ms`.

### terrane_brush

Apply one brush dab and save the result; keeps an embedded graph.

| Argument | Type | Meaning |
| --- | --- | --- |
| `input`, `output` | string, required | Input and output `.terrane` paths |
| `tool` | `raise`, `lower`, `smooth`, `flatten`, `erode` | Brush tool (default `raise`); `erode` runs a local erosion simulation and writes the erosion and deposition maps |
| `x`, `y` | number | Normalized center, 0..1 (default 0.5) |
| `radius` | number | Fraction of the tile, > 0 and <= 1 (default 0.15) |
| `strength` | number | 0..1 (default 0.2) |
| `target` | number | Flatten target 0..1 (default mean under the brush) |

The result includes `stroke`, `brush` (`tool`, `affected_cells`,
`changed_cells`, `max_delta`, `mean_delta`), `graph_embedded`, `size_bytes`
and `elapsed_ms`.

### terrane_mask_generate

Generate a mask layer from the project terrain, noise or a stored painted mask
and save it in the project (project schema v2 / envelope 6; older v1 to v5 files are upgraded).

| Argument | Type | Meaning |
| --- | --- | --- |
| `in`, `out` | string | Input project; `out` defaults to `in` |
| `name` | string, required | Mask layer to create or replace |
| `type` | string, required | `slope`, `height`, `curvature`, `flow`, `wetness`, `noise`, `painted`, `protect` |
| `min_deg`, `max_deg`, `low`, `high`, `strength`, `radius` | number/integer | Generator parameters |
| `seed`, `frequency`, `octaves`, `lacunarity`, `gain`, `offset` | number/integer | Noise parameters |
| `painted` | string | Source mask name for `painted` |
| `margin_m`, `feather_m` | number | Protection corridor margin (default 0) and feather (default 12) metres for `protect` (1.1.0), which needs an enabled stored river or road |

The result has `output`, `width`, `height`, `name`, `type`, `mask` stats
(`name`, `min`, `max`, `mean`), `mask_count` and `masks`.

### terrane_mask_op

Apply a mask operation and store the result as `name`.

| Argument | Type | Meaning |
| --- | --- | --- |
| `in`, `out` | string | Input project; `out` defaults to `in` |
| `name` | string, required | Result mask layer |
| `op` | string, required | `combine`, `invert`, `blur`, `erode`, `dilate`, `levels` |
| `a`, `b` | string | Input masks; `b` required for `combine` |
| `mode`, `amount`, `radius`, `in_low`, `in_high`, `gamma`, `out_low`, `out_high` | string/number/integer | Operation parameters |

The result includes `output`, `width`, `height`, `name`, `op`, `inputs`,
`mask` stats, `mask_count` and `masks`.

### terrane_mask_paint

Paint one soft dab into a stored mask (created as zeros when missing).

| Argument | Type | Meaning |
| --- | --- | --- |
| `in`, `out` | string | Input project; `out` defaults to `in` |
| `name` | string, required | Mask layer |
| `x`, `y`, `radius`, `strength`, `value` | number | Dab controls; defaults 0.5/0.5/0.15/0.2/1.0 |

The result includes `paint` (`affected_cells`, `changed_cells`, `max_delta`,
`mean_delta`), `mask` stats and `masks`.

### terrane_splat_assign

Assign a material weight from a mask or a constant and normalize weights per
cell.

| Argument | Type | Meaning |
| --- | --- | --- |
| `in`, `out` | string | Input project; `out` defaults to `in` |
| `material` | string, required | Material (added when missing) |
| `mask` | string | Stored mask name; omit for a constant fill |
| `weight` | number | Weight multiplier (default 1.0) |
| `replace` | boolean | Replace instead of add (default false) |

The result includes `splat` with `materials`, `planes` and per-material stats
(`name`, `min`, `max`, `mean`).

### terrane_splat_paint

Paint one soft dab into a material weight plane and normalize.

| Argument | Type | Meaning |
| --- | --- | --- |
| `in`, `out` | string | Input project; `out` defaults to `in` |
| `material` | string, required | Material name |
| `x`, `y`, `radius`, `strength` | number | Dab controls with the same defaults as mask paint |

The result includes `paint` and updated `splat` stats.

### terrane_splat_export

Export every material weight plane and the combined preview as 8-bit PNGs.

| Argument | Type | Meaning |
| --- | --- | --- |
| `in` | string, required | Input project |
| `out_dir` | string, required | Output directory |
| `prefix` | string | File prefix (default `splat`) |

The result lists `files` (`<prefix>-<material>.png` for each plane and
`<prefix>-preview.png`), `materials`, `planes` and `preview`.

### terrane_texture_import

Import a PNG texture into the project as RGBA8 pixels. The PNG is decoded once
and stored in the `.terrane` project schema v2 payload, so no external file is needed later.

| Argument | Type | Meaning |
| --- | --- | --- |
| `project` | string, required | Input `.terrane` path |
| `png` | string, required | Source PNG (6..16384 px per side) |
| `name` | string, required | Unique texture name, no `:` |
| `kind` | `albedo`, `roughness`, `normal` | Material channel the texture supplies |
| `out` | string | Output path; defaults to `project` |
| `replace` | boolean | Overwrite an existing texture with the same name |

The result has `project`, `output`, `width`, `height`, `texture` (`name`,
`kind`, `width`, `height`) and `textures` (all stored textures). Importing a
name that already exists fails unless `replace` is true.

### terrane_texture_list

List stored textures. Arguments: `project` (string, required). The result is
`{project, textures}`.

### terrane_albedo_layer

Add, replace (same name, keeps its position) or remove a layer in the albedo
stack. Layers combine bottom to top during baking.

| Argument | Type | Meaning |
| --- | --- | --- |
| `project`, `out` | string | Input project; `out` defaults to `project` |
| `name` | string, required | Layer name |
| `kind` | `colour`, `slope`, `height`, `noise`, `splat_mask`, `texture` | Layer source (omit with `remove: true`) |
| `remove` | boolean | Remove the named layer |
| `color` | [r, g, b] | sRGB colour in 0..1 for colour, slope, height, splat_mask |
| `color_a`, `color_b` | [r, g, b] | Noise colours |
| `min_deg`, `max_deg` | number | Slope range in degrees (default 0..60) |
| `low`, `high` | number | Height range (default 0..1) |
| `material` | string | Splat material for `splat_mask` |
| `texture` | string | Stored albedo texture for `texture` layers |
| `tiling`, `scale`, `rotation_deg`, `triplanar` | number/boolean | Texture mapping (defaults 1, 1, 0, true) |
| `seed`, `frequency`, `octaves`, `lacunarity`, `gain` | integer/number | Noise parameters |
| `opacity` | number | 0..1 (default 1) |
| `blend` | `normal`, `multiply`, `add`, `screen`, `overlay` | Blend mode (default normal) |
| `mask` | string | Stored mask name that scales opacity |
| `splat_mask` | string | Splat material whose weight scales opacity |
| `enabled` | boolean | Disabled layers are skipped during bake (default true) |

The result has `project`, `output`, `width`, `height`, `layer` and `layers`.
`remove: true` returns `removed`, `layer: null` and the remaining `layers`.
Invalid references (missing mask, texture, splat material, or a texture of the
wrong kind) are rejected before saving.

### terrane_albedo_list

List the albedo stack and material channel settings. Arguments: `project`.
The result is `{project, layers, layer_count, roughness, normal, textures}`.

### terrane_albedo_roughness

Set the roughness channel.

| Argument | Type | Meaning |
| --- | --- | --- |
| `project`, `out` | string | Input project; `out` defaults to `project` |
| `base` | number | Constant roughness 0..1 (default 0.55) |
| `texture` | string | Stored roughness texture |
| `tiling`, `scale`, `rotation_deg`, `triplanar` | number/boolean | Texture mapping |
| `strength` | number | Texture modulation strength 0..4 (default 0.5) |
| `clear_texture` | boolean | Remove the roughness texture |

The result has `project`, `output`, `width`, `height` and `roughness`.

### terrane_albedo_normal

Set the normal map channel.

| Argument | Type | Meaning |
| --- | --- | --- |
| `project`, `out` | string | Input project; `out` defaults to `project` |
| `texture` | string | Stored normal texture |
| `tiling`, `scale`, `rotation_deg`, `triplanar` | number/boolean | Texture mapping |
| `strength` | number | Normal strength 0..4 (default 1) |
| `clear_texture` | boolean | Remove the normal texture |

The result has `project`, `output`, `width`, `height` and `normal`.

### terrane_albedo_clear

Clear the albedo layer stack. Arguments: `project`, `out` (optional) and
`all` (boolean, also reset roughness and normal settings to defaults). The
result has `cleared_layers`, `all`, `layers`, `roughness` and `normal`.

### terrane_bake

Deterministically bake the albedo stack and material channels at grid
resolution. The same project always produces byte-identical PNGs.

| Argument | Type | Meaning |
| --- | --- | --- |
| `project` | string, required | Input `.terrane` path |
| `out` | string, required | Albedo (colour map) PNG output path |
| `roughness` | string | Optional roughness grayscale PNG output path |
| `normal` | string | Optional normal map RGB PNG output path |

The result has `project`, `width`, `height`, `albedo`, `roughness`, `normal`
and `layers`. The project file is not modified.

### terrane_river_carve

Carve a river channel into the project heightfield and store the river spec in
project schema v2. Rivers only cut: a flat-bottomed bed starts at the terrain height
at the first point, drops downstream by `bed_slope` per metre, gets
flow-aligned bed detail and blends out through smooth banks. Deterministic and
repeatable. `input` and `output` follow the edit-tool convention (`output`
defaults to `input`).

| Argument | Type | Meaning |
| --- | --- | --- |
| `input` | string, required | Input `.terrane` project |
| `output` | string | Output path (default: in place) |
| `name` | string, required | Unique river name; replaces an existing river with the same name |
| `points` | array of `[x, y]` or string `"x,y;x,y"` | Polyline in normalized tile coordinates `0..=1` |
| `width` | number, required | Channel width in metres at the bank top |
| `depth` | number, required | Carve depth in metres below the bed start line |
| `bed_slope` | number | Downstream grade in metres per metre (default 0.01) |
| `meander` | number | Meander lateral amplitude in metres (default 0, off) |
| `meander_frequency` | number | Meander cycles per 1000 m (default 2) |
| `meander_seed` | integer | Meander noise seed (default 1) |
| `bank_falloff` | number | Bank blend width outside the channel in metres (default 25) |
| `flow_detail` | number | Flow-aligned bed ripple strength `0..=1` (default 0.5) |
| `mask` | string | Optional mask layer name for the carved corridor (stored in project masks, replaces same name) |
| `enabled` | boolean | Store the river disabled without carving when `false` (default `true`) |

The result has `output`, `width`, `height`, `river`, `report` (`name`,
`carved_cells`, `max_cut_m`, `mean_cut_m`), `mask`, `river_count`,
`mask_count` and `rivers`.

### terrane_river_list

List rivers and mask names. Arguments: `input` (required). The result has
`input`, `rivers` (full specs), `count` and `masks`.

### terrane_river_remove

Remove a stored river spec by name without changing the heightfield. Arguments:
`input` (required), `name` (required), `output` (optional, default in place).
The result has `removed` and `river_count`.

### terrane_road_carve

Carve a road along a polyline into the project heightfield and store the road
spec in project schema v2. Smooths the centreline profile along the path, lays a
crowned road surface across `width`, blends shoulders and applies cut/fill side
slopes limited by `max_cut_slope` and `max_fill_slope`. Deterministic and
repeatable. `output` defaults to `input`.

| Argument | Type | Meaning |
| --- | --- | --- |
| `input` | string, required | Input `.terrane` project |
| `output` | string | Output path (default: in place) |
| `name` | string, required | Unique road name; replaces an existing road with the same name |
| `points` | array of `[x, y]` or string `"x,y;x,y"` | Polyline in normalized tile coordinates `0..=1` |
| `width` | number, required | Road surface width in metres |
| `shoulder` | number | Shoulder blend width in metres (default 6) |
| `mode` | `cut`, `fill`, `both` | Cut and fill mode (default `both`) |
| `max_cut_slope` | number | Maximum cut slope, rise over run (default 1) |
| `max_fill_slope` | number | Maximum fill slope, rise over run (default 1) |
| `crown` | number | Crown height at the road centre in metres (default 0.08) |
| `smoothing` | number | Centreline profile smoothing distance in metres (default 30; 0 disables) |
| `mask` | string | Optional mask layer name for the road corridor (stored in project masks, replaces same name) |
| `enabled` | boolean | Store the road disabled without carving when `false` (default `true`) |

The result has `output`, `width`, `height`, `road`, `mode`, `report` (`name`,
`changed_cells`, `cut_cells`, `fill_cells`, `max_cut_m`, `max_fill_m`), `mask`,
`road_count`, `mask_count` and `roads`.

### terrane_road_list

List roads and mask names. Arguments: `input` (required). The result has
`input`, `roads` (full specs), `count` and `masks`.

### terrane_road_remove

Remove a stored road spec by name without changing the heightfield. Arguments:
`input` (required), `name` (required), `output` (optional, default in place).
The result has `removed` and `road_count`.

### terrane_object_add

Place a mesh object on the terrain and store it in the `.terrane` project schema v2 file.
Position is normalized `0..=1` tile coordinates; the base snaps to the terrain
height at that position unless `snap_to_terrain` is `false`. Objects are drawn
by `terrane_render` and included in OBJ/STL exports. `output` defaults to
`input`.

| Argument | Type | Meaning |
| --- | --- | --- |
| `input` | string, required | Input `.terrane` project |
| `output` | string | Output path (default: in place) |
| `name` | string, required | Unique object name (must not contain `:`) |
| `kind` | `box`, `cylinder`, `cone`, `obj`, `stl` | Object shape |
| `position` | `[x, y]` or string `"x,y"` | Normalized placement on the terrain |
| `width`, `depth` | number | Box dimensions in metres (default 10 each) |
| `height` | number | Box/cylinder/cone height in metres (default 10 box, 12 cylinder/cone) |
| `radius` | number | Cylinder/cone radius in metres (default 5) |
| `segments` | integer | Cylinder/cone radial segments 3..256 (default 16) |
| `obj_path` | string | Wavefront OBJ file for kind `obj` (vertices and triangles are embedded) |
| `stl_path` | string | Binary or ASCII STL file for kind `stl` (vertices deduplicated and embedded; alias `stl`; 1.1.0) |
| `rotation` | number | Yaw around Y in degrees (default 0) |
| `rotation_x_deg` (alias `rotation_x`) | number | Pitch around X in degrees (default 0, 1.2.0) |
| `rotation_z_deg` (alias `rotation_z`) | number | Roll around Z in degrees (default 0, 1.2.0) |
| `scale` | number | Uniform scale (default 1) |
| `scale_x`, `scale_y`, `scale_z` | number | Per-axis scale multipliers on top of `scale` (default 1, 1.2.0) |
| `offset` | number | Extra vertical offset in metres after snapping (default 0) |
| `snap_to_terrain` | boolean | Snap base to terrain height (default `true`) |

The result has `output`, `width`, `height`, `object` (summary with `name`,
`kind`, `position`, `rotation_deg`, `rotation_x_deg`, `rotation_z_deg`,
`scale`, `scale_x`, `scale_y`, `scale_z`, `snap_to_terrain`, `offset_m`,
`vertices`, `triangles`) and `object_count`.

### terrane_object_list

List stored mesh objects with kind, placement, vertex and triangle counts.
Arguments: `input` (required). The result has `input`, `objects` and `count`.

### terrane_object_move

Update the placement of a stored object; only the given fields change.
Arguments: `input` (required), `name` (required), optional `output`, and at
least one of `position`, `rotation`, `rotation_x_deg` (`rotation_x`),
`rotation_z_deg` (`rotation_z`), `scale`, `scale_x`, `scale_y`, `scale_z`,
`offset` or `snap_to_terrain`. The result has `object` (updated summary) and
`object_count`.

### terrane_object_remove

Remove a stored object by name. Arguments: `input` (required), `name`
(required), `output` (optional, default in place). The result has `removed`
and `object_count`.

### terrane_object_duplicate (1.2.0)

Duplicate a stored object with its shape and transform under a new unique
name. Arguments: `input` (required), `name` (required), `new_name` (optional;
defaults to `<name>_copy` with a numeric suffix when taken; must differ from
the source and be free), `output` (optional). The result has `source`,
`object` (new summary) and `object_count`.

### terrane_object_csg (1.2.0)

Apply union, subtract or intersect between two mesh objects, or between one
mesh object and the terrain heightfield. Arguments: `input` (required), `op`
(`union`, `subtract` or `intersect`), `a` (first mesh object name), `b`
(second mesh object name, or `terrain`), `name` (optional result name for a
mesh-mesh result; default `<a>_<op>_<b>`, must differ from the inputs and be
free) and `output` (optional). Mesh-mesh keeps both inputs and adds the result
as a new `obj` mesh object (limits: 20,000 input triangles per mesh, 200,000
output vertices, 400,000 output triangles); terrain CSG edits only the
heightfield (union raises covered cells to the mesh top, subtract lowers them
to the mesh bottom, intersect clamps inside the footprint and flattens
outside; an empty footprint is an error). The result has `op`, `target`
(`object` or `terrain`), `a`, `b`, `object_count`, plus `result` (mesh target)
or `object` and `report` with `covered_cells`, `changed_cells` and
`max_delta_m` (terrain target).

### terrane_prompt_propose

Turn a text description into a preview prompt plan: preset, node graph,
rivers, roads, mesh objects, splat materials, albedo layers and steps. This
is preview only: it writes no files and applies nothing. The result includes
`source` (`offline` or `model`), `disclosure`, `keywords`, `preset`, `meta`,
`graph`, `rivers`, `roads`, `objects`, `materials`, `splats`,
`albedo_layers` and `steps`.

Offline keyword rules are the default. They need no model and make no network
call. A local model is used only when `model_endpoint` is explicitly given
and `offline` is not `true`. The endpoint must be a loopback `http://` URL
(`localhost`, `127.0.0.1` or `::1`), for example an OpenAI-compatible server
such as llama.cpp or Ollama. Other hosts and `https://` are rejected. No API
keys are used and no environment variables are read. The same text, seed and
endpoint reply always give the same plan.

| Argument | Type | Meaning |
| --- | --- | --- |
| `text` | string, required | Terrain description |
| `seed` | integer | Seed for procedural choices (default 7) |
| `offline` | boolean | Force keyword rules even when `model_endpoint` is given |
| `model_endpoint` | string | Optional loopback OpenAI-compatible chat completions URL; supplying it enables the local model |
| `model` | string | Model name sent to the local server (default `local-model`) |

### terrane_prompt_apply

Build a prompt plan and apply it deterministically in one call: evaluate the
node graph, carve rivers and roads, create the splat map and albedo layers,
place mesh objects and save a project schema v2 file with the graph embedded.
It takes the same `text`, `seed`, `offline`, `model_endpoint` and `model`
arguments as `terrane_prompt_propose`, plus:

| Argument | Type | Meaning |
| --- | --- | --- |
| `out` | string, required | Output `.terrane` project schema v2 path |
| `size`, `width`, `height` | integer | Grid dimensions (default 512) |

The result includes `output`, `width`, `height`, `meta`, `disclosure`,
`source`, `model`, `endpoint`, `preset`, `seed`, `keywords`, `steps`,
`graph` (`nodes`, `connections`), `river_count`, `road_count`,
`object_count`, `materials`, `albedo_layers`, `mask_count`, `masks` and
`elapsed_ms`. Applying the same arguments twice gives bit-identical output.

### terrane_tile_build

Build a seamless tile set from a generator pipeline: writes tile `.terrane` project schema v2
files (heightfield only, no erosion) and `tiles.json`. Tiles are evaluated at
global world coordinates so borders have no cracks; total world size is capped
at 8192x8192 and peak memory is one tile. Arguments: `out_dir` (required),
`cols`, `rows`, `tile_size`, `tile_width`, `tile_height`, `prefix`, and the
same generator, metadata and `operations` arguments as `terrane_generate`.
Returns `out_dir`, `manifest`, `format`, `version`, `cols`, `rows`,
`tile_width`, `tile_height`, `world_width`, `world_height`, `tile_count`,
`tiles`, `meta` and `peak_tile_bytes`.

### terrane_tile_split

Split a `.terrane` project schema v2 file into a tile set folder with `tiles.json`.
Arguments: `input`, `out_dir` (required), `cols` (default 2), `rows` (default
2), `prefix` (default `tile`). Width and height must divide evenly by `cols`
and `rows`; each tile must be at least 16x16. Heights and erosion maps are
copied exactly; graph, masks, splat, textures, albedo, rivers, roads and
objects are not split. Returns the manifest fields, `tile_count`, `has_maps`
and `tiles`.

### terrane_tile_combine

Combine a tile set folder into one project schema v2 file. Arguments:
`input_dir`, `output` (required). Validates the manifest, tile sizes and map
presence, stitches heights and maps row-major and returns the saved project
report with `tile_count`, `world_width`, `world_height` and `has_maps`.

### terrane_tile_render

Render every tile in a tile set folder to PNG with wgpu offscreen rendering.
Arguments: `input_dir`, `out_dir` (required), the same render arguments as
`terrane_render` (`width`, `height`, `mode`, camera, sun, look controls,
`backend`), plus `jobs` (default 1, 1 to 64 OS threads), `force` (boolean) and
`mosaic` (path for a stitched PNG). Existing PNGs are skipped unless `force` is
true; `render-manifest.json` is updated after each tile. Returns the farm
report (`rendered`, `skipped`, `failed`, `tiles`, `mosaic`, `elapsed_ms`,
`adapter`, `backend`, `errors`) and, when `mosaic` is given, the mosaic PNG as
an image content block. This is a single-machine farm: no cross-machine queue,
no partial-tile resume and no automatic retry.

## Example session

```bash
printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"demo","version":"1.0"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"terrane_generate","arguments":{"out":"/tmp/demo.terrane","generator":"fbm","size":128,"seed":7,"operations":[{"op":"invert"}]}}}' \
  '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"terrane_info","arguments":{"input":"/tmp/demo.terrane"}}}' \
  | terrane mcp
```

## Extended processes and plugins (0.8.0)

### terrane_process

Run one of six extended deterministic processes on a `.terrane` project schema v2 file.
Required arguments: `input`, `output`, `operator` (`fluvial`, `coastal`,
`wind`, `glacial`, `snow`, `debris`). Optional: `mask` (stored mask layer
name or grayscale PNG path), `protect`, `protect_margin_m`, `protect_feather_m`
(protect rivers, roads, flat pads and the painted `protect` mask; 1.1.0, extended 1.3.0), `seed` (default: project
metadata seed), `iterations`, and the operator parameters with the same names as the CLI long
flags in snake_case (`precipitation`, `erodibility`, `m`, `n`, `dt`,
`deposition_rate`, `max_incision`, `sea_level`, `wave_azimuth_deg`,
`wave_height_m`, `wave_power`, `max_erosion`, `wind_azimuth_deg`, `strength`,
`saltation_length`, `snowline`, `accumulation_rate`, `abrasion_rate`,
`plucking_rate`, `snowfall`, `wind_strength`, `avalanche_angle_deg`,
`initiation_angle_deg`, `deposition_angle_deg`, `yield_strength`, `flow_rate`,
`entrainment`, `max_entrainment`). The result adds `process` (`operator`,
`eroded_cells`, `deposited_cells`, `total_erosion`, `total_deposition`),
`params`, `mask` and `protect` to the usual project report. `.terrane` project schema v2 is kept and all
four maps are stored. Unknown operators return a clear error. Parameters and
limits are in [EROSION.md](EROSION.md).

### terrane_plugin_list

List and validate `.wasm` and `.wat` plugins in a folder. Argument: `dir`
(optional, default `examples/plugins`). Returns `dir`, `count`, `valid` and
`plugins` (`name`, `path`, `size_bytes`, `valid`, `abi_version`, `error`).

### terrane_plugin_validate

Validate one plugin file against ABI v1. Argument: `plugin` (required).
Returns the plugin info; an invalid plugin returns `isError: true` with
`plugin rejected: ...`.

### terrane_plugin_run

Run a plugin on a `.terrane` project schema v2 heightfield. Required: `plugin`, `input`,
`output`. Optional: `seed` (default: project metadata seed), `strength`
(1.0), `frequency` (0.05), `aux_a` (0.0), `aux_b` (0.0). Returns `plugin`
(`plugin`, `width`, `height`, `fuel_used`, `fuel_limit`, `mean_abs_change`)
and `params`. The plugin runs with no imports, 64 MiB memory and a
deterministic fuel limit; a trap, non-zero status or non-finite output returns
`isError: true` and leaves the output unwritten. ABI and limits are in
[PLUGINS.md](PLUGINS.md).

## Material layers, pads and glTF (1.3.0)

### terrane_material_list

List material layers of a project: `colour`, `roughness`, colour/roughness/normal
texture names, `muted`, slope/height/curvature weight rules, `tiling` and
weight-plane statistics. Arguments: `in`.

### terrane_material_add

Add a material layer and its weight plane (creates the splat map when missing).
Arguments: `in`, `out` (optional), `name` (unique, no `:`).

### terrane_material_remove

Remove a material layer and its weight plane; at least one material must
remain. Arguments: `in`, `out` (optional), `name`.

### terrane_material_move

Move a layer and its weight plane to a 0-based index. Arguments: `in`, `out`
(optional), `name`, `to`.

### terrane_material_mute

Mute or unmute a layer (muted layers get zero automatic weight and are skipped
when baking). Arguments: `in`, `out` (optional), `name`, `muted` (boolean).

### terrane_material_texture

Attach or clear a stored texture on a layer. Arguments: `in`, `out` (optional),
`name`, `kind` (`albedo`, `roughness` or `normal`), `texture` (stored texture
name, or `null`/omitted to clear). The texture must already be imported with
`terrane_texture_import` and have the matching kind.

### terrane_material_auto

Generate splat weights automatically from every layer's slope/height/curvature
rules and store them (normalised per cell). Arguments: `in`, `out` (optional).

### terrane_material_paint

Paint a soft dab into one material weight plane with the splat brush (weights
normalised across all materials). Arguments: `in`, `out` (optional),
`material`, `x`, `y`, `radius`, `strength`.

### terrane_material_export

Export material maps. Arguments: `in`, `out_dir`, `prefix` (default
`material`). Writes `<prefix>-<layer>.png` weight PNGs, `<prefix>-preview.png`,
`<prefix>-packed-<n>.png` packed RGBA splat maps (four layers per image),
`<prefix>-albedo.png`, `<prefix>-roughness.png` and `<prefix>-normal.png`
(combined tangent-space normal map). Result lists the written `files`.

### terrane_pad_add

Flatten a circular flat pad into the terrain and store it; pads are protected
from erosion and later carving. Arguments: `in`, `out` (optional), `name`,
`x`, `y`, `radius_m`, `falloff_m` (default 10), `height_m` (optional absolute
target height in metres; default terrain height at the centre).

### terrane_pad_list

List stored flat pads. Arguments: `in`.

### terrane_pad_remove

Remove a stored flat pad by name; the heightfield is not restored. Arguments:
`in`, `out` (optional), `name`.

### Material, pad and glTF arguments on existing tools (1.3.0)

- `terrane_maps` accepts `sediment` in `maps` and `bits: 16` to write scalar
  maps (height, shaded, flow, erosion, deposition, wetness, sediment) as 16-bit
  grayscale PNGs.
- `terrane_export` accepts `format: "gltf"` and `"glb"` for whole-scene glTF
  2.0 export (terrain mesh, baked PBR material, splat weight and packed splat
  images, placed objects), and `map: "sediment"` for raster formats.
- `terrane_river_carve` accepts `path_file` (JSON, GeoJSON LineString or CSV),
  `width_profile` and `depth_profile` arrays plus `protect_margin_m`,
  `protect_feather_m` and `no_protect`; `terrane_road_carve` accepts the same
  protection arguments. Carving protects pads, the painted `protect` mask and
  the opposite feature type by default.
- `terrane_erode`, `terrane_thermal` and `terrane_process` protection covers
  rivers, roads, flat pads and the painted `protect` mask.
- `terrane_object_add` accepts `kind: "gltf"` or `"glb"` with `gltf_path` to a
  `.gltf` 2.0 or `.glb` file; node transforms are baked into the mesh.

## Validation and errors

Each tool checks argument types, required fields, enum values and numeric ranges
before doing work. Examples of error text returned with `isError: true`:

- `missing required argument 'out'`
- `argument 'size' must be a non-negative integer`
- `invalid argument: 'size' must be between 16 and 8192`
- `file format error: CRC32 checksum mismatch ...`
- `map 'flow' is not available: run hydraulic erosion first ...`

The protocol test suite (`crates/terrane-mcp/tests/protocol.rs`, 57 tests)
covers initialization, ping, tool listing and schemas for all 61 tools, every
tool's happy path, graph validation and execution, brush edits, mask, splat,
texture and albedo tools, river and road carving with masks, mesh object add,
list, move, remove, OBJ import and scene export, deterministic colour-map
bake, prompt propose/apply offline rules, mock local model replies, loopback
rejection, default-off network checks, deterministic apply, v2/v3/v4/v5 to schema v2
project upgrades and migration and bad arguments, unknown tools and methods, parse errors and
notifications. Limits: the MCP server does not expose the interactive editor
or EXR/TIFF textures; material channels reach rendered images through the
bake and the renderer, and renders on this VM use llvmpipe. Material layers,
pads and glTF export are exposed through the tools above; the editor Material
layers panel, Map viewer and Protect tool are editor-only. The model path was
tested against a mock local HTTP server, not a real local LLM. The process
and plugin tools were tested end to end including hostile plugin rejection;
the `wasmi` sandbox is an interpreter with memory and fuel limits, not a
formally verified security boundary.
