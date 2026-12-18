# MCP server reference

Terrane includes a Model Context Protocol server so AI clients and editors can
drive terrain generation, erosion, node graphs, brush edits, masks, splats,
export and rendering without the CLI. There are 18 tools.

Start it with either binary:

```bash
terrane mcp
# or
terrane-mcp
```

Both speak **newline-delimited JSON-RPC 2.0 over stdio**: one JSON object per
line on stdin, one JSON object per line on stdout. Nothing else is written to
stdout. The protocol version reported by `initialize` is `2024-11-05`.

- `initialize` returns server info (`terrane-mcp`, version `0.3.0`), protocol
  version and capabilities (`tools` only).
- `notifications/initialized` is accepted silently (no response for a
  notification without an `id`).
- `ping` returns an empty result object.
- `tools/list` returns eighteen tools, each with a JSON input schema and
  `additionalProperties: false`.
- `tools/call` takes `{"name": "...", "arguments": {...}}` and returns
  `content`: a `text` block with pretty JSON, plus for `terrane_render` an
  `image` block with base64 PNG. Tool failures return `isError: true` with a
  text block describing the problem, so the model can correct its arguments.

Errors use JSON-RPC codes: `-32700` parse error, `-32600` invalid request,
`-32601` unknown method, `-32602` unknown tool, `-32603` internal error.

## Tools

Argument names are snake_case and match the CLI long flags. Only `required`
arguments must be present; everything else uses the documented default.

### terrane_list_presets

List terrain presets and erosion presets. Arguments: none.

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

### terrane_info

Report dimensions, metadata, height statistics, available maps and the format
version. Arguments: `input` (string, required). The result includes
`format_version` and `graph` (`nodes`, `connections`, `output`) or `null` when
no graph is embedded.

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
| `maps` | array | Subset of `height`, `shaded`, `colour`, `flow`, `erosion`, `deposition`, `wetness` |
| `grey` | boolean | Grayscale for derivative maps |

### terrane_export

Export PNG16, PNG8, RAW16, RAW32, OBJ or binary STL.

| Argument | Type | Meaning |
| --- | --- | --- |
| `input`, `output` | string, required | Paths |
| `format` | string, required | `png16`, `png8`, `raw16`, `raw32`, `obj`, `stl` |
| `map` | string | Map for `png8` |
| `stride` | integer | Mesh vertex stride |
| `max_vertices` | integer | Automatic stride limit (default 512) |
| `grey` | boolean | Grayscale for `png8` derivative maps |

### terrane_render

Render offscreen with wgpu and save a PNG. Works headless on llvmpipe.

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

Evaluate a node graph and save a `.terrane` v3 project with the graph embedded.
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
| `tool` | `raise`, `lower`, `smooth`, `flatten` | Brush tool (default `raise`) |
| `x`, `y` | number | Normalized center, 0..1 (default 0.5) |
| `radius` | number | Fraction of the tile, > 0 and <= 1 (default 0.15) |
| `strength` | number | 0..1 (default 0.2) |
| `target` | number | Flatten target 0..1 (default mean under the brush) |

The result includes `stroke`, `brush` (`tool`, `affected_cells`,
`changed_cells`, `max_delta`, `mean_delta`), `graph_embedded`, `size_bytes`
and `elapsed_ms`.

### terrane_mask_generate

Generate a mask layer from the project terrain, noise or a stored painted mask
and save it in the project (`format_version` 3).

| Argument | Type | Meaning |
| --- | --- | --- |
| `in`, `out` | string | Input project; `out` defaults to `in` |
| `name` | string, required | Mask layer to create or replace |
| `type` | string, required | `slope`, `height`, `curvature`, `flow`, `wetness`, `noise`, `painted` |
| `min_deg`, `max_deg`, `low`, `high`, `strength`, `radius` | number/integer | Generator parameters |
| `seed`, `frequency`, `octaves`, `lacunarity`, `gain`, `offset` | number/integer | Noise parameters |
| `painted` | string | Source mask name for `painted` |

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

## Validation and errors

Each tool checks argument types, required fields, enum values and numeric ranges
before doing work. Examples of error text returned with `isError: true`:

- `missing required argument 'out'`
- `argument 'size' must be a non-negative integer`
- `invalid argument: 'size' must be between 16 and 8192`
- `file format error: CRC32 checksum mismatch ...`
- `map 'flow' is not available: run hydraulic erosion first ...`

The protocol test suite (`crates/terrane-mcp/tests/protocol.rs`, 33 tests)
covers initialization, ping, tool listing and schemas for all 18 tools, every
tool's happy path, graph validation and execution, brush edits, mask and splat
tools, v2 to v3 project upgrades, bad arguments, unknown tools and methods,
parse errors and notifications.
