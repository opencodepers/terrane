# Terrane specification (v1.2.0)

This document describes what Terrane 1.2.0 stores, computes and guarantees. It
matches the code in `crates/terrane-core`, `crates/terrane-render`,
`crates/terrane-cli`, `crates/terrane-mcp` and `crates/terrane-app`.

## 1. Heightfield model

A heightfield is a dense grid of `width * height` `f32` values in `[0, 1]`.
Row `y` runs from `0` to `height - 1`, column `x` from `0` to `width - 1`; the
origin is the north-west corner in texture terms and the data is row-major.
Resolution per side is limited to `16..=8192` (`MIN_RESOLUTION`,
`MAX_RESOLUTION`). Non-finite values are rejected.

Metadata (`Meta`):

| Field | Type | Meaning |
| --- | --- | --- |
| `name` | string | Human name, non-empty |
| `world_size_m` | f32 | Width and depth of the terrain in metres, positive |
| `height_scale_m` | f32 | Height of normalized value 1.0 in metres, positive |
| `sea_level_m` | f32 | Sea level in metres, `0..=height_scale_m` |
| `seed` | u64 | Seed recorded for the pipeline |

World position of a cell is `(x / (width - 1) * world_size_m, h * height_scale_m,
y / (height - 1) * world_size_m)`.

Erosion maps (`Maps`) are optional per-cell `f32` arrays with the same shape:
`erosion`, `deposition`, `flow` and `wetness`, each in `[0, 1]`.

## 2. `.terrane` file format, versions 1 to 6 (project schema v2)

All integers are little-endian. Layout:

| Offset | Size | Content |
| --- | --- | --- |
| 0 | 8 | Magic `TERRANE\0` |
| 8 | 4 | `u32` envelope version (`1` to `6`) |
| 12 | 4 | `u32` header length in bytes |
| 16 | N | UTF-8 JSON header |
| 16+N | P | `f32` payload, channels in header order, then raw texture RGBA8 bytes in `textures` order |
| 16+N+P | 4 | CRC32 of every byte from offset 0 to the end of the payload |

Version 1 is the 0.1.0 format. Version 2 (0.2.0) has the same preamble, payload
and checksum, and adds one optional header field, `graph`, holding the node
graph as a JSON object (section 2.1). Version 3 (0.3.0) keeps the same layout
and adds optional `masks` and `splat` metadata plus float32 payload channels
named `mask:<name>` and `splat:<material>` (section 2.3). Version 4 (0.4.0)
keeps the v3 float32 channels and appends raw RGBA8 bytes for each texture in
`textures` order after them, with optional `textures` and `albedo` header
fields (section 2.4). Version 5 (0.5.0) keeps the v4 payload and adds optional
`rivers`, `roads` and `objects` arrays to the JSON header (sections 2.5 and
2.6). Version 6 (1.0.0) is the stable **project format v2**: same payload and
fields as v5 plus `schema_version: 2` in the header, strict schema validation,
and preservation of unknown additive top-level header fields. Readers accept
envelopes 1 to 6; writers always write envelope 6 / schema v2. A v1-v5 file
opens unchanged and is rewritten as envelope 6 / schema v2 on the next save,
or immediately with `terrane migrate` / `terrane_migrate`. Version 7 and newer
are rejected with a clear "newer" error; version 0 and older are rejected as
"older". [FORMAT.md](FORMAT.md) is the complete project schema v2 reference.

Header JSON for schema v2 (envelope 6) with a graph, masks, a splat map, one
texture and an albedo layer:

```json
{
  "format": "terrane",
  "schema_version": 2,
  "width": 1024,
  "height": 1024,
  "channels": ["height", "erosion", "deposition", "flow", "wetness"],
  "meta": {
    "name": "alpine",
    "world_size_m": 4096.0,
    "height_scale_m": 1150.0,
    "sea_level_m": 69.0,
    "seed": 7
  },
  "graph": {
    "format": "terrane-graph",
    "version": 1,
    "nodes": [],
    "connections": []
  },
  "masks": ["ridge", "valley"],
  "splat": {"materials": ["grass", "rock"]},
  "textures": [{"name": "rock", "kind": "albedo", "width": 256, "height": 256}],
  "albedo": {
    "layers": [
      {"name": "rock", "kind": {"type": "texture", "texture": "rock", "tiling": 2.0, "scale": 1.0, "rotation_deg": 15.0, "triplanar": true}, "opacity": 1.0, "blend": "normal", "enabled": true}
    ],
    "roughness": {"base": 0.55, "strength": 0.5},
    "normal": {"strength": 1.0}
  }
}
```

Example channel list for that header: `["height", "erosion", "deposition",
"flow", "wetness", "mask:ridge", "mask:valley", "splat:grass",
"splat:rock"]`, followed by `256 * 256 * 4` bytes of RGBA8 pixels for `rock`.

- `schema_version` is required in envelope 6 and must be `2`; envelopes 1-5
  must not contain it. Unknown top-level header fields are ignored and
  preserved when the project is rewritten.
- `channels` starts with `height`, then either no erosion maps or all four in
  the order `erosion`, `deposition`, `flow`, `wetness`, then zero or more
  `mask:<name>` channels in `masks` order, then zero or more
  `splat:<material>` channels in `splat.materials` order.
- `height` is the normalized heightfield; `erosion`, `deposition`, `flow` and
  `wetness` come from the last hydraulic erosion run.
- `graph` is optional in version 2 and 3. Version 1 files never contain it.
- `masks` is optional in version 3. Each listed mask name has one float32
  channel `mask:<name>` with `width * height` values in `0..=1`; names must be
  non-empty, unique and must not contain `:`.
- `splat` is optional in version 3. `splat.materials` is a non-empty list of
  unique names; each has one float32 channel `splat:<material>` with
  `width * height` weights normalized so each cell sums to 1.
- Version 1 and 2 files never contain mask or splat channels; such channels
  in an older version are rejected.
- `textures` is optional in version 4: ordered list of `{name, kind, width,
  height}` with `kind` in `albedo`, `roughness`, `normal`; names are non-empty,
  unique per project and must not contain `:`; dimensions must be positive.
  Each texture has `width * height * 4` RGBA8 bytes after the float channels in
  header order.
- `albedo` is optional in version 4: `AlbedoConfig` (section 2.4). It is
  omitted when there are no layers and no channel textures. Texture layers and
  channel texture references must name an existing texture of the matching
  kind; layer masks must name an existing mask or splat material; layer names
  must be unique. Headers in version 3 or older containing `textures` or
  `albedo` are rejected.
- Files are written buffers-first in one pass (`format::save`,
  `save_with_graph`, `save_project`), and loaded with one read and one checksum
  pass (`format::load`, `load_project`, `parse_project`). Loading or saving a
  file whose embedded graph fails validation returns an "invalid node graph"
  error and writes nothing.
- `rivers` is optional in version 5: ordered list of river specs. Names are
  non-empty, must not contain `:` and are unique; `points` is a polyline of at
  least two `[x, y]` pairs in `0..=1` tile coordinates. Fields: `width` > 0
  and `depth` > 0 in metres, `bed_slope` >= 0 (default 0.01), `meander` >= 0
  (default 0), `meander_frequency` > 0 (default 2 cycles per 1000 m),
  `meander_seed` (default 1), `bank_falloff` >= 0 (default 25),
  `flow_detail` in `0..=1` (default 0.5), `enabled` (default true).
- `roads` is optional in version 5: ordered list of road specs with the same
  name and point rules. Fields: `width` > 0, `shoulder` >= 0 (default 6),
  `mode` in `cut`, `fill`, `both` (default `both`), `max_cut_slope` > 0 and
  `max_fill_slope` > 0 (default 1, metres per metre), `crown` >= 0 (default
  0.08 m), `smoothing` >= 0 (default 30 m, 0 disables), `enabled` (default
  true).
- `objects` is optional in version 5: ordered list of mesh objects with unique
  names (non-empty, no `:`), `position` in `0..=1` tile coordinates, yaw
  `rotation_deg` (default 0), pitch `rotation_x_deg` (default 0, 1.2.0), roll
  `rotation_z_deg` (default 0, 1.2.0), `scale` > 0 (default 1), per-axis
  multipliers `scale_x`, `scale_y`, `scale_z` (default 1, 1.2.0),
  `snap_to_terrain` (default true), `offset_m` (default 0) and `kind`, a
  tagged object:
  `{"type": "box", "width", "depth", "height"}`,
  `{"type": "cylinder", "radius", "height", "segments"}`,
  `{"type": "cone", "radius", "height", "segments"}` (segments 3 to 256) or
  `{"type": "obj", "vertices": [[x,y,z],...], "triangles": [[a,b,c],...]}` or
  `{"type": "stl", "vertices": [[x,y,z],...], "triangles": [[a,b,c],...]}`
  with at most 200,000 vertices and 400,000 triangles. OBJ and STL vertices
  and triangles are embedded in the header; STL is imported from binary or
  ASCII files (1.1.0).
- Headers in version 4 or older containing `rivers`, `roads` or `objects` are
  rejected. Payload channels and texture bytes are unchanged from v4.

Error cases (all return `TerraneError::Format` with a plain message):

- file shorter than 16 bytes or wrong magic;
- unknown version (for example `4` from a newer build, or `0`);
- header length that does not fit the file, invalid UTF-8 or invalid JSON;
- missing or unknown channel names, duplicate channels, non-square zero size;
- payload length different from `width * height * channels * 4`;
- non-finite height or map values, metadata that fails validation;
- invalid embedded graph;
- duplicate or malformed mask/splat names, missing or extra mask/splat
  channels, or splat channels without `splat` metadata;
- duplicate or malformed texture names, zero texture size, missing albedo
  texture/mask/splat references, duplicate albedo layer names, or texture or
  albedo metadata in a file older than version 4;
- CRC32 mismatch.

### 2.1 Node graph schema

The graph is stored in the header under `"graph"` and is also accepted by
`terrane graph validate/run`, batch `graph` jobs and the MCP graph tools.

```json
{
  "format": "terrane-graph",
  "version": 1,
  "nodes": [
    {"id": "gen1", "kind": {"type": "generator", "generator": {"type": "fbm", "seed": 7, "frequency": 2.6, "octaves": 8, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}}, "x": 16.0, "y": 12.0},
    {"id": "op1", "kind": {"type": "operation", "op": {"op": "blend", "layer": {"kind": "constant", "value": 0.5}, "amount": 0.42}}, "x": 204.0, "y": 50.0},
    {"id": "out1", "kind": {"type": "output"}, "x": 204.0, "y": 500.0}
  ],
  "connections": [
    {"from": {"node": "gen1", "port": "height"}, "to": {"node": "op1", "port": "height"}},
    {"from": {"node": "op1", "port": "height"}, "to": {"node": "out1", "port": "height"}}
  ]
}
```

- `format` must be `"terrane-graph"`, `version` must be `1`.
- `nodes`: each node has a unique non-empty `id`, a `kind` object tagged by
  `type`, and finite canvas coordinates `x`, `y` (used only by the editor).
- `connections`: `from.node`/`from.port` must be an output port of the source
  node and `to.node`/`to.port` an input port of the target node; port types
  must match; a node cannot connect to itself; each input takes at most one
  connection; the graph must be acyclic (checked with Kahn's algorithm).
- Exactly one `output` node is required. Nodes not reachable from the output
  are allowed and are not evaluated, so adding a node in the editor does not
  invalidate the graph.

Node kinds and ports:

| `type` | Parameters | Inputs | Outputs |
| --- | --- | --- | --- |
| `generator` | `generator`: any generator object from section 3 (with its seed) | `mask` (mask_field, optional) | `height` (heightfield) |
| `tile` | `generator`: any generator object from section 3; `cols`, `rows`: integers `1..=16` (default `2` when omitted). Output equals the full-world generator: the grid dimensions must divide evenly into the tile counts and each tile must be at least 16x16 | none | `height` (heightfield) |
| `process` | `params`: `ProcessParams` tagged by `operator` (section 10.1) | `height` (heightfield), `mask` (mask_field, optional) | `height` (heightfield) |
| `plugin` | `plugin`: path to a `.wasm`/`.wat` file; `params`: `PluginParams` (section 10.2) | `height` (heightfield), `mask` (mask_field, optional) | `height` (heightfield) |
| `scalar` | `value` (finite number) | none | `value` (scalar) |
| `mask` | `value` (number in `0..=1`) | none | `value` (mask) |
| `operation` | `op`: any operation object from section 3 (`add`, `multiply`, `blend`, `min`, `max`, `clamp`, `curve`, `levels`, `invert`, `autolevel`) | `height` (heightfield), `mask` (mask_field, optional) plus, by op: `add`/`multiply` add `layer` (heightfield) and `scale` (scalar); `blend` adds `layer` (heightfield) and `amount` (mask); `min`/`max` add `layer` (heightfield); `clamp` adds `min` (mask) and `max` (mask) | `height` (heightfield) |
| `erosion` | `params`: `ErosionParams` from section 4 (optional, defaults apply when omitted) | `height` (heightfield), `mask` (mask_field, optional) | `height` (heightfield) plus the four erosion maps |
| `thermal` | `params`: `ThermalParams` from section 5 (optional), `strata`: optional layer count `1..=512` | `height` (heightfield), `mask` (mask_field, optional) | `height` (heightfield) |
| `mask_generator` | `generator`: a mask generator object from section 2.3 | `height` (heightfield) for slope, height, curvature, flow and wetness; none for noise, painted and protect | `mask` (mask_field) |
| `mask_operation` | `op`: a mask operation object from section 2.3 | `a` (mask_field); `combine` also needs `b` (mask_field) | `mask` (mask_field) |
| `output` | none | `height` (heightfield) | none |

Port types are `heightfield`, `scalar`, `mask` and `mask_field`. `scalar` and
`mask` are single numeric inputs; `mask` is restricted to `0..=1`. `mask_field`
is a full grid mask in `0..=1` and is accepted by the `mask` inputs above.
Graph schema version stays `1` because all 0.2.0 graphs remain valid.

Evaluation (`NodeGraph::run`):

1. Validate the graph, grid size and metadata.
2. Topologically order the ancestors of the output node; other nodes are
   skipped. The order is deterministic (node declaration order breaks ties).
3. A `generator` node evaluates its generator at the graph grid size with the
   metadata passed to the run. A connected `scalar` or `mask` input overrides
   the matching field of the node's stored parameters (`scale` for add and
   multiply, `amount` for blend, `min` and `max` for clamp); an unconnected
   input keeps the stored value. Connected `layer` inputs replace the stored
   layer operand. This is the same `apply_op` function the CLI pipeline uses,
   so a graph with no port overrides gives the same bits as the equivalent
   `gen --ops` pipeline.
4. `erosion` runs `erode_hydraulic_masked` with its parameters and optional
   `mask` input and stores the maps in its output; the maps of the output
   node's producer become the project maps. `thermal` runs
   `erode_thermal_masked`; with `strata: N` it builds hardness with
   `strata_hardness(seed + 41, N)`, matching `terrane thermal --strata N`.
   A `tile` node builds a `Pipeline` from its generator, calls
   `Pipeline::tiled_heightfield` for every tile in row-major order and stitches
   the tiles with `tile::combine_heightfield_tiles`; without `AutoLevel` the
   result is bit-identical to `Pipeline::run` on the full grid. `process` and
   `plugin` run through `ProcessParams::apply_masked` and `apply_plugin`
   (section 10). `mask_generator` evaluates its generator (section 2.3); `mask_operation`
   applies its mask op to `a` (and `b` for `combine`). A generator node with a
   `mask` input blends its result as `0.5 + (h - 0.5) * m`; an operation node
   with a `mask` input blends `before + (after - before) * m`. Painted mask
   generators read the project masks passed to `NodeGraph::run_with_masks`.
5. The output node's input heightfield and maps become the result.

Only nodes that feed the output are evaluated, and evaluation uses the same
`terrane-core` functions as the CLI, MCP and editor. A graph run in the editor,
CLI or MCP therefore produces bit-identical heights for the same graph, grid
size and metadata on the same build and platform.

## 2.2 Brush tools

`terrane-core::brush::apply_brush` applies one brush dab to a heightfield in
place. The stroke fields are `tool` (`raise`, `lower`, `smooth`, `flatten`,
`erode`), `x` and `y` in normalized `0..=1` terrain coordinates (`0,0` is the north-west
corner), `radius` as a fraction of the tile (`0 < radius <= 1`), `strength` in
`0..=1`, and optional `target` in `0..=1` for `flatten`.

For each cell inside the brush ellipse, `d` is the normalized distance from the
center (`dx = (x - cx) / (radius * (w - 1))`, similarly for y), the falloff is
`smoothstep(1 - d)` and the weight is `falloff * strength`. Cells with
`d >= 1` or zero weight are untouched. Then:

- `raise`: `h + weight * 0.25`
- `lower`: `h - weight * 0.25`
- `smooth`: move toward the 3x3 neighbourhood average of the pre-stroke
  heightfield by `weight`
- `flatten`: move toward `target`, or toward the weighted mean height under the
  brush when `target` is absent, by `weight`

`erode` runs six deterministic passes inside the footprint: each cell with a
lower 4-neighbour inside the footprint moves `diff * weight * 0.2` of its
height to the lowest neighbour; removed material is added to `maps.erosion`
and received material to `maps.deposition` (both created when missing and
never cleared, so repeated dabs accumulate).

Results clamp to `[0, 1]`. The tool returns a `BrushReport` with `tool`,
`affected_cells`, `changed_cells`, `max_delta` and `mean_delta`. Brush edits
are deterministic and never modify the node graph. `raise`, `lower`, `smooth`
and `flatten` leave erosion maps untouched; `erode` writes the erosion and
deposition maps and changes heights only inside the brush footprint. In the
editor, one mouse drag is one undoable edit; each CLI or MCP call is one dab.
The desktop Tools panel lists Orbit, Raise, Lower, Smooth, Flatten, Erode
(key E), Mask, Splat, River, Road, Object and Protect; the browser Brush panel
offers Raise, Lower, Smooth, Flatten and Erode (simulation).

## 2.3 Mask layers and splat maps

A `MaskLayer` is `{name, data}` where `data` is a row-major `Vec<f32>` with
`width * height` values in `0..=1`. Mask names are non-empty, unique and made
of characters other than `:`. Masks are editable project data stored in
`Project::masks` and in the editor; they are not recomputed on load.

Mask generator objects are tagged by `type`:

| `type` | Fields | Output |
| --- | --- | --- |
| `slope` | `min_deg` (default 0), `max_deg` (default 60); `0 <= min_deg < max_deg <= 90` | Surface angle in degrees mapped linearly to `0..=1` between the two angles, using metric world and height scales |
| `height` | `low` (default 0), `high` (default 1); `low < high` | `(h - low) / (high - low)` clamped to `0..=1` |
| `curvature` | `strength` (default 8, 0..=1000) | `clamp(0.5 + (h - mean_of_8_neighbours) * strength, 0, 1)` |
| `flow` | none | Stored flow map normalized with a log ramp when present; otherwise deterministic D8 flow accumulation (one unit per cell, steepest lower neighbour, high-to-low order), normalized on `ln(1 + 9t) / ln(10)` at the 99.5th percentile |
| `wetness` | `radius` (default 3, 0..=64) | Stored wetness map when present; otherwise the D8 flow mask blurred by the separable box blur |
| `noise` | `seed` (default 1), `frequency` (default 4), `octaves` (1..=24, default 5), `lacunarity` (> 1, default 2), `gain` (0..=1, default 0.5), `offset` (default 0) | fBm noise mapped to `0.5 + 0.5 * n + offset`, clamped to `0..=1` |
| `painted` | `name` of a stored mask layer | Copy of that layer; missing layer is an error |
| `protect` | `margin_m` (default 0, >= 0), `feather_m` (default 12, >= 0) | Erosion protection corridor (1.1.0): 1 inside each enabled river corridor (half `width` + `bank_falloff`) and road corridor (half `width` + `shoulder`), widened by `margin_m` and fading to 0 over `feather_m`; needs project rivers and roads context (`run_with_context`), empty context gives all zeros |

Mask operation objects are tagged by `op`:

| `op` | Fields | Effect |
| --- | --- | --- |
| `combine` | `mode`: `add`, `multiply`, `min`, `max`, `subtract`, `screen`; `amount` (default 1, 0..=1); inputs `a` and `b` | `z` from the mode on `a` and `b`, clamped to `0..=1`; result `a + (z - a) * amount` |
| `invert` | none | `1 - a` |
| `blur` | `radius` (0..=64, 0 does nothing) | Separable box blur over a square window |
| `erode` | `radius` (0..=64) | Separable minimum filter (shrinks bright areas) |
| `dilate` | `radius` (0..=64) | Separable maximum filter (grows bright areas) |
| `levels` | `in_low < in_high`, `gamma > 0`, `out_low`, `out_high` | Remap input range, apply gamma, map to output range and clamp |

Painting a mask applies one soft dab in normalized coordinates: the same
`smoothstep(1 - d / radius) * strength` falloff as terrain brushes, moving each
covered cell toward `value` (default 1.0). The report has `affected_cells`,
`changed_cells`, `max_delta` and `mean_delta`.

A `SplatMap` is `{materials: [names...], weights: [[f32; cells]...]}`. Material
names are non-empty, unique and made of characters other than `:`. Every cell
is normalized so weights sum to 1 (empty cells go to material 0).
`assign_from_mask` adds `mask * weight` to one material plane (or replaces the
material when `replace` is set) and normalizes; painting a splat dab moves one
plane toward 1, scales the other planes by `1 - new_weight` and normalizes.
PNG export writes one 8-bit grayscale PNG per material with value
`round(weight * 255)`, plus `<prefix>-preview.png`, an 8-bit RGB weighted sum of
the fixed material palette.

Mask inputs in the graph and CLI have these meanings: generator mask
`0.5 + (h - 0.5) * m`; operation mask `before + (after - before) * m`;
hydraulic erosion multiplies erosion and deposition per cell by `m` while flow
still records everywhere; thermal erosion multiplies the relaxation delta per
cell by `m`. Mask value 0 leaves heights unchanged and mask value 1 matches the
unmasked result.

## 2.4 Textures, albedo layers and bake

A `Texture` is `{name, kind, width, height, pixels}` with `pixels` RGBA8,
row-major, length `width * height * 4`. PNG import accepts 8 and 16-bit gray,
gray-alpha, RGB, RGBA and palette PNGs through the `png` crate (`EXPAND`
transformations); 16-bit samples use their high byte. `TextureRef` is
`{texture, tiling, scale, rotation_deg, triplanar}` with `tiling > 0`,
`scale > 0` and finite rotation; defaults are `1`, `1`, `0`, `true`.

Texture sampling for grid cell `(x, y)` uses tile coordinates
`u = x / (width - 1)`, `v = y / (height - 1)` (0.5 when a side is 1), frequency
`tiling * scale`, rotation by `rotation_deg` about `(0.5, 0.5)`, bilinear
filtering with repeat wrapping across tile edges and clamp within a texel.
Planar projection samples `(u, v)`. Triplanar projection blends the top
projection with two side projections using `1 - y_norm` vertically, where
`y_norm = h * height_scale_m / world_size_m`, weighted by `|n|^4` of the cell
normal from central height differences (top weight is `|n_y|^4`).

An `AlbedoConfig` is `{layers, roughness, normal}`:

- `layers`: ordered bottom to top, each `{name, kind, opacity, blend, mask?,
  enabled}`. `opacity` is in `0..=1` (default 1), `blend` is `normal`,
  `multiply`, `add`, `screen` or `overlay` (default `normal`), `enabled`
  defaults to true, `mask` is optional and is either `{"type":"mask","name":N}`
  or `{"type":"splat","material":M}`.
- Layer kinds (`kind` is tagged by `type`):

| `type` | Fields | Colour and coverage |
| --- | --- | --- |
| `colour` | `color: [r,g,b]` in `0..=1` | colour, coverage 1 |
| `slope` | `min_deg` (0), `max_deg` (60), `color`; `0 <= min_deg < max_deg <= 90` | colour, coverage `clamp((slope_deg - min_deg) / (max_deg - min_deg), 0, 1)` |
| `height` | `low` (0), `high` (1), `color`; `low < high` | colour, coverage `clamp((h - low) / (high - low), 0, 1)` |
| `noise` | `seed` (1), `frequency` (4), `octaves` (1..=24, 5), `lacunarity` (> 1, 2), `gain` (0..=1, 0.5), `color_a`, `color_b` | colour `mix(color_a, color_b, 0.5 + 0.5 * fbm2(...))`, coverage 1 |
| `splat_mask` | `material` (must exist in the splat map), `color` | colour, coverage = splat weight of `material` |
| `texture` | `texture` (must be an `albedo` texture), `tiling`, `scale`, `rotation_deg`, `triplanar` | sampled RGB, coverage 1 |

- Each layer's alpha is `opacity * coverage * layer_mask_value` (layer mask
  defaults to 1). `normal` replaces the destination; `multiply`, `add`,
  `screen` and `overlay` compute the blend with the destination, then the
  result is mixed linearly by alpha and clamped to `0..=1`.
- Base colour before layers: normalized splat material preview colours when a
  splat map exists, otherwise `(0.55, 0.53, 0.50)`.
- `roughness`: `{base (0.55), texture?: TextureRef, strength (0.5)}` where
  `texture` must be a `roughness` texture and strength is `0..=4`. Result:
  `clamp(base + (luma(sample) - 0.5) * strength, 0, 1)` with
  `luma = 0.2126 r + 0.7152 g + 0.0722 b`.
- `normal`: `{texture?: TextureRef, strength (1.0)}` where `texture` must be a
  `normal` texture and strength is `0..=4`. Result per channel:
  `clamp(0.5 + (sample - 0.5) * strength, 0, 1)`; flat `(128,128,255)` when no
  texture is present.

`bake_color(heightfield, masks, splat, textures, config)` returns a
`BakedColor { width, height, albedo: RGB8, roughness: f32, normal: RGB8 }` at
grid resolution. Each cell is independent, computed in parallel with rayon,
so bakes are identical for any thread count. PNG export writes 8-bit RGB for
albedo and normal and 8-bit grayscale for roughness.

## 2.4a Material layers (1.3.0)

A `MaterialLayer` is `{name, colour: [r,g,b] (u8), roughness (0..=1, default
0.8), colour_texture?, roughness_texture?, normal_texture?, muted (default
false), slope_min_deg (0), slope_max_deg (60/90), height_min (0), height_max
(1), curvature_min (-1), curvature_max (1), tiling (1)}`. Layers match splat
materials one-to-one: each layer's weight plane is the existing payload channel
`splat:<name>`, and the layer metadata is stored in the additive top-level
`materials` header field. On load, missing layers are synthesised from the
splat materials (`default_material_layers`), with sensible slope/height rules
for `grass`, `rock`, `sand`, `snow`/`ice`, `dirt`/`soil`, and `forest`/`moss`.
Texture references must name stored textures of the matching kind (`albedo`,
`roughness`, `normal`).

`auto_weights(hf, layers)` computes slope in degrees from central differences
(world size and height scale applied), curvature in `-1..=1`
(`(h - neighbour average) * 24`, clamped) and height (`h` normalized `0..=1`).
Each rule is a smooth band (`smoothstep` at the edges: 6 degrees slope,
0.06 height, 0.12 curvature); a layer's weight is the product of the three
bands, muted layers get zero. Every cell is normalised to sum 1; when the sum
is zero the first unmuted layer takes 1. `apply_auto_weights(project)` stores
the result as the splat map (creating it when missing).

`export_material_maps` writes `<prefix>-<layer>.png` 8-bit grayscale weight
maps, `<prefix>-preview.png`, `<prefix>-packed-<n>.png` packed RGBA maps (four
layer planes in R,G,B,A), `<prefix>-albedo.png` (weighted flat colours and
colour textures, multiplied by splat weights), `<prefix>-roughness.png`
(weighted flat roughness and roughness textures) and `<prefix>-normal.png`
(terrain normal perturbed by each layer's stored normal texture and weighted
per cell).

## 2.5 River and road carving

Carving is in `terrane-core::carve`, deterministic and sequential per cell.
Each enabled river is carved in list order, then each enabled road; disabled
specs stay stored and produce a zero report. All distances are metres.

- **River**: the path is resampled at about `max(0.175 * width, world/1024)`
  metres, with lateral meander offset `fbm2` amplitude `meander` at
  `meander_frequency` cycles per 1000 m. The bed elevation at arc length `s`
  is `start_height - bed_slope * s - depth`, where `start_height` is the
  bilinear terrain height at the first point. Flow-aligned fBm ripples add up
  to `0.16 * depth * flow_detail` along the bed. Inside the half width the
  channel lowers to the bed; over `bank_falloff` metres outside it a smoothstep
  weight blends back to the existing terrain. Rivers only cut: a cell never
  rises. `carve_rivers` returns per-river `carved_cells`, `max_cut_m` and
  `mean_cut_m` plus an optional combined mask (`1` inside the channel, fading
  across the banks) named by the caller. The mask is only returned when a name
  is given; the CLI, MCP and editor store it as a mask layer.
- **Road**: the path is resampled at about `max(0.25 * width, world/1024)`
  metres. The centreline profile is the terrain height at each sample, then
  smoothed by a triangular weighted moving average over `smoothing` metres
  (`0` disables). Across the road (`d <= width/2`) the target is the profile
  plus `crown * (1 - (2d/width)^2)`; over `shoulder` metres outside it the
  target blends smoothly to the terrain. Outside the shoulder, cut fills by a
  side slope of `max_cut_slope` or `max_fill_slope` metres per metre of run.
  Modes are enforced exactly: `cut` never raises, `fill` never lowers, `both`
  does both. `carve_roads` returns per-road `changed_cells`, `cut_cells`,
  `fill_cells`, `max_cut_m`, `max_fill_m` and an optional combined road mask
  (`1` on the road surface, fading over the shoulder).
- The CLI, MCP and editor store each carved spec in `project.rivers` /
  `project.roads` (replacing an entry with the same name), carve the supplied
  spec once into the current heightfield, and store the mask layer when a mask
  name is given.
- River paths can be imported from a file (`parse_river_path`): a JSON
  `[[x,y],...]` array, a GeoJSON `LineString` or CSV `x,y` lines. `RiverSpec`
  gains additive serde-default `width_profile` and `depth_profile` vectors
  (metres per path point); when non-empty, carving interpolates the profile
  value along the resampled path instead of the constant `width`/`depth`.
  Profiles must contain finite positive values; a length that differs from the
  path point count is resampled over the path. `max_width()` uses the profile
  maximum for protection corridors.
- **Flat pads (1.3.0)**: `PadSpec { name, center: [x,y], radius_m, falloff_m
  (default 10), height_m? }` in the additive top-level `pads` header field.
  `flatten_pads` sets every cell within `radius_m` of the centre to the target
  height (the terrain height at the centre when `height_m` is `None`) and
  blends smoothly back to the original terrain over `falloff_m` metres outside.
- **Protection masks (1.3.0)**: `project_protect_mask(hf, rivers, roads, pads,
  masks, margin_m, feather_m)` builds the erosion protection mask from river
  and road corridors (using each river's `max_width()`), flat pads and the
  stored mask named `"protect"`; `project_carve_protect_mask(..., carving_rivers)`
  protects pads, the painted `"protect"` mask and the opposite feature type
  (roads when carving rivers, rivers when carving roads), never the feature
  being carved. `protect_mask_full` takes the max of each contributor and
  applies `margin_m`/`feather_m`; `combine_with_mask(base, protect)` yields
  `base * (1 - protect)`. River and road carving call the protected variants by
  default; `--no-protect` / `no_protect` disables that, and `--protect` on
  erosion/process commands enables the full erosion protection mask.

## 2.6 Mesh objects and scene export

Mesh objects are local meshes with the base centre at the origin, +Y up and
metres before scaling. Box: 24 vertices and 12 triangles. Cylinder: `segments`
side quads plus a triangle fan for each cap. Cone: `segments` side triangles
and a base fan. OBJ import (`parse_obj`, `load_obj_file`) reads `v` and `f`
faces (tokens `v`, `v/vt`, `v//vn`, `v/vt/vn`, negative indices, polygons
fanned into triangles), embeds vertices and triangles, and rejects malformed
indices, non-finite coordinates and oversized meshes. STL import (1.1.0,
`parse_stl`, `load_stl_file`) reads binary STL (80-byte header, triangle count,
50 bytes per facet) and ASCII STL (`solid`/`facet normal`/`outer loop`/
`vertex`/`endloop`/`endfacet`) and merges identical vertex positions so shared
corners are stored once. Both reject truncated files, missing facets,
non-finite coordinates, wrong vertex counts and meshes above 200,000 vertices
or 400,000 triangles with clear `invalid input:` messages. glTF 2.0 import
(1.3.0, `load_gltf_file`, `parse_gltf`/`parse_glb`) reads `.gltf` JSON and
`.glb` binary containers, buffers from base64 data URIs, external files, GLB
BIN chunks or embedded GLB data, accessors with `byteOffset`/`byteStride`
(stride 0 means tightly packed) and node hierarchy transforms (baked into
vertex positions); the result is `MeshObjectKind::Gltf { vertices, triangles }`.

World placement: scale locally by `scale * (scale_x, scale_y, scale_z)`, rotate
around Y by yaw `rotation_deg`, then around X by pitch `rotation_x_deg`, then
around Z by roll `rotation_z_deg` (Euler order Y then X then Z), then
translate. The base Y is the bilinear terrain height at `position` times
`height_scale_m` when `snap_to_terrain` is true (else 0), plus `offset_m`. Export coordinates put the terrain north-west corner at the origin
(x and z from 0 to `world_size_m`); renderer coordinates centre the terrain on
the origin (x and z from `-world/2` to `world/2`).

`export_obj_scene` writes `o terrain` first, then one `o <name>` group per
object with world vertices, face normals and `f a//n` faces. `export_stl_scene`
writes the terrain triangles then all object triangles in one binary STL.
`export_obj` / `export_stl` remain terrain-only wrappers. `object_footprint_mask`
returns a per-cell footprint overlay (`1` inside each object's bounding radius,
fading to 0 at the radius) used by the editor Objects view. CLI `export`
includes stored objects by default (`--no-objects` omits them).

`export_gltf_scene` / `export_glb_scene` (1.3.0, `terrane-core::gltf`) write a
self-contained static glTF 2.0 scene: the terrain mesh (POSITION, NORMAL,
TEXCOORD_0, indices) with a PBR terrain material (baked albedo, roughness in
G/B with metallic 0, combined tangent-space normal), every per-layer splat
weight PNG and packed splat PNG as named images, and every placed object as
its own node and mesh with an object material. `.gltf` embeds the buffer as a
base64 data URI; `.glb` uses a binary chunk. `extras.terrane` records the
terrain mesh/material indices, image names and texture references, and
`GltfExportReport` returns stride, vertex/triangle/object/image/material counts
and bytes. Import rejects malformed JSON/chunks, missing buffers, non-finite
values and meshes above 200,000 vertices or 400,000 triangles; materials and
animations in imported files are ignored.

### CSG (1.2.0)

Two CSG entry points are provided by `terrane-core::csg`:

- **Mesh vs mesh** (`csg_mesh_objects`, `CsgOp::{Union, Subtract, Intersect}`):
  both objects are evaluated to world-space triangles with `build_world`, then
  combined with a deterministic BSP solid solver (csg.js style: build BSP trees
  from both solids, clip A by B and B by A for union/intersect, invert and clip
  for subtract, drop coplanar helpers during the final clip, and merge the
  remaining polygons). Plane classification uses a 1 mm epsilon (`1e-3 m`) in
  world space so nearly coplanar triangles on curved primitives stay stable.
  Limits: 20,000 input triangles per object, 200,000 output vertices and
  400,000 output triangles. The operation rejects the same object twice,
  non-finite/degenerate geometry and outputs over the limits. A successful
  result is a new object with kind `obj`, identity transform, position
  `[0.5, 0.5]`, `snap_to_terrain = false` and the given unique name (created
  with `MeshObject::from_world_mesh`); the inputs are not modified.
- **Mesh vs terrain** (`csg_terrain_heightfield`): a vertical-column envelope
  over every cell whose centre lies inside the object's world XZ footprint
  (mesh triangles projected onto XZ, sampled edge/surface bounds). Inside the
  footprint, union sets `h' = max(h, top)` (top of the mesh column), subtract
  sets `h' = min(h, bottom)` (bottom of the mesh column) and intersect clamps
  `h` to `[bottom, top]`; outside the footprint union/subtract leave heights
  unchanged while intersect flattens covered-outside cells to 0 (sea level).
  Coverage uses the heightfield's physical cell size; heights are converted
  through `height_scale_m`. The report contains `op`, `covered_cells`,
  `changed_cells` and `max_delta_m`. A footprint that covers no cells is an
  error; an operation that changes nothing is an allowed no-op
  (`changed_cells = 0`).

Both operations are deterministic for the same input and are exposed as one
undo step in the editor, `terrane object csg` in the CLI and
`terrane_object_csg` over MCP. With `--b terrain`, terrain CSG edits only the
heightfield and leaves the object stored. Mesh CSG result names default to
`<a>_<op>_<b>` and add a numeric suffix when taken.

## 2.7 Prompt plans (`terrane-core::prompt`)

A prompt plan (`format: "terrane-prompt"`, `version: 1`) is a validated
proposal built from a text description. It stores `text`, `seed`, `source`
(`offline` or `model`), optional `model` and loopback `endpoint`, a plain
`disclosure` sentence, matched `keywords`, `preset`, `meta`, a typed `graph`,
`rivers`, `roads`, `objects`, `materials`, mask-weighted `splats`,
`albedo_layers` and human-readable `steps`. Format stays project schema v2; a plan is not a
project file and adds no `.terrane` fields.

Offline rules are deterministic whole-word matches over a fixed vocabulary.
They score eight prompt presets (`alpine-peaks`, `mountain-river`,
`desert-dunes`, `coastal-cliffs`, `rolling-road`, `volcanic-crater-lake`,
`rolling-hills`, `canyon`) and add a river for river/stream/valley words, a road
for road/pass words and a cylinder or box object for tower/lighthouse/cabin
words. No network or model is used. Model plans are built only when a loopback
`http://` endpoint (`localhost`, `127.0.0.0/8` or `[::1]`) is passed
explicitly; no environment variable or API key is read. The HTTP client is a
minimal `std::net::TcpStream` POST to `/v1/chat/completions` (or the given
path). The model replies with a preset choice plus parameters or a full
`terrane-graph`; replies are parsed and validated. Errors are returned, not
silently replaced. Offline plans require the model and endpoint fields to be
absent; model plans require them to be present.

`PromptPlan::apply(width, height)` runs the same core functions as manual
editing in a fixed order: evaluate the graph (generators, operations, hydraulic
and thermal erosion), carve rivers in listed order with one mask per river,
carve roads with one mask per road, build the normalized splat map from mask
generators, set the albedo layers and validate them, then validate and attach
the objects. Applying the same plan at the same size is bit-identical. Nothing
is written until the CLI `--apply`, MCP `terrane_prompt_apply`, batch apply or
editor Accept path is used.

## 2.8 Interchange rasters and tile sets (`terrane-core::interchange`, `terrane-core::tile`)

Raster exports are written directly as bytes with no GPU and no external
library. Formats:

| Format | Container | Samples | Notes |
| --- | --- | --- | --- |
| `exr16` | OpenEXR 2.0, scanline, NO_COMPRESSION | IEEE binary16 half float | 1 channel `Y` or 3 channels `B`,`G`,`R` sorted alphabetically |
| `exr32` | OpenEXR 2.0, scanline, NO_COMPRESSION | IEEE binary32 float | Same channel layout |
| `tiff16` | Classic little-endian TIFF, one strip per row | 16-bit unsigned integer | Height, shaded, colour and normal maps |
| `tiff32` | Classic little-endian TIFF, one strip per row | IEEE binary32 float | Height, shaded, colour, normal and derivative maps |
| `geotiff16` | `tiff16` plus GeoTIFF tags | 16-bit unsigned integer | Height, shaded, colour and normal maps |
| `geotiff32` | `tiff32` plus GeoTIFF tags | IEEE binary32 float | Height, shaded, colour, normal and derivative maps |

Normal map (1.1.0): `maps::normal_map(hf, strength)` computes a tangent-space
normal per cell from central height differences with tangent `T` east (`+X`,
red) and bitangent `B` north (`+Y`, green): `n = normalize(-dhdx * s, 1,
-dhdz * s)` where `s = strength` (`0..=16`, default 1.0). A flat cell encodes
to `128,128,255`; a surface rising to the east tilts west so red is below 128.
Values are stored as 8-bit RGB. `MapKind::Normal` accepts `normal`, `normalmap`
and `normal_map`; CLI and MCP use `--normal-strength` / `normal_strength`.

Map channels: `height` is the normalized grid value (`0..1`, multiply by
`height_scale_m` for metres); `flow`, `erosion`, `deposition` and `wetness`
are the raw stored float values and require erosion maps; `shaded` and
`colour` are the 8-bit map values scaled to `0..1` in three channels; `normal`
(1.1.0) is the tangent-space normal map as RGB values in `0..1`. EXR
headers include `channels`, `compression` (0), `dataWindow`, `displayWindow`,
`lineOrder` (0), `pixelAspectRatio`, `screenWindowCenter`, `screenWindowWidth`
and a `comments` string. Scanline chunks are 4-byte aligned and the offset
table is absolute. TIFF tags: 256, 257, 258, 259 (1), 262, 270, 273, 277, 278
(one row per strip), 279, 284 (1) and 339 (1 unsigned or 3 float). GeoTIFF
adds 33550 ModelPixelScaleTag (`pixel_size_x`, `pixel_size_y`, 0), 33922
ModelTiepointTag (`0,0,0, origin_x, origin_y, 0`), 34735 GeoKeyDirectoryTag
(version 1.1.0, keys 1024=1 projected, 1025=1 PixelIsArea, 3072=32767
user-defined, 3076=9001 metres, 1026 citation) and 34737 GeoAsciiParamsTag.
Default pixel size is `world_size_m / width` (X) and `world_size_m / height`
(Y). Only uncompressed scanline EXR and uncompressed classic TIFF are written;
BigTIFF, tiled EXR, compression and arbitrary EPSG codes are not.

A tile set is a folder with `tiles.json` (`format: "terrane-tiles"`,
`version: 1`) and tile files in the current project format (envelope 6 /
schema v2) named `<prefix>_r<row>_c<col>.terrane`.
The manifest stores `cols`, `rows`, `tile_width`, `tile_height`, `world_width`,
`world_height`, `meta` and a row-major `tiles` list with `row`, `col`, `file`,
`width`, `height` and `has_maps`. Total world width and height are capped at
8192 samples so a set can always be combined into one project schema v2 file; each tile is
at least 16x16. `Pipeline::tiled_heightfield` evaluates the generator and
operations at global world coordinates. Without `AutoLevel` the combined tiles
are bit-identical to `Pipeline::run` on the full world. `AutoLevel` computes
its percentiles from a deterministic global sample of at most 128x128 points
shared by every tile, so tiles match each other at borders but a single
full-world run may stretch slightly differently. Tiled builds write one tile at
a time (peak memory one tile) and do not run erosion. `tile split` requires
width and height to divide evenly and copies heights and erosion maps exactly;
`tile combine` stitches row-major and rejects mismatched sizes or mixed map
presence. Graph, masks, splat, textures, albedo, rivers, roads and objects are
not split. `tile render` writes `render-manifest.json` (`format:
"terrane-tile-renders"`, `version: 1`), skips existing PNGs unless `force` is
set, uses `jobs` OS threads (1..=64) each with its own wgpu instance, scales
each tile's `world_size_m` by `tile_width / world_width` for rendering, and can
stitch a mosaic PNG. The project format stays schema v2.

## 3. Generators

All generators take the grid dimensions, the seed and parameters; output is
normalized to `[0, 1]`. Noise is gradient noise with a seeded hash and a
specified number of octaves, lacunarity and gain. Parallel loops write disjoint
cells and each cell depends only on its coordinates, seed and parameters, so the
result is bit-identical for every thread count.

| Generator | Parameters | Output |
| --- | --- | --- |
| `fbm` | frequency, octaves, lacunarity, gain, offset | Gradient fBm noise |
| `ridged` | frequency, octaves, lacunarity, gain, offset | Ridged multifractal with sharp ridges |
| `billow` | frequency, octaves, lacunarity, gain, offset | Billowed (absolute-value) noise |
| `domain_warp` | base (frequency, octaves, lacunarity, gain), warp strength, warp frequency, warp octaves | Source noise sampled through a domain warp |
| `island` | mask `radial` (`edge`, `falloff`) or `noise` (`threshold`, `softness`), warp, frequency, octaves, lacunarity, gain, offset | Masked noisy terrain; radial mask is zero at the border |
| `terraces` | steps, sharpness, wobble, base frequency, base octaves | Stepped terraces with slight wobble |
| `gradient` | angle in degrees, start, end, curve | Linear ramp along a direction with a power curve |

Defaults differ per generator: fBm uses frequency 3.0, 7 octaves, lacunarity 2.0,
gain 0.5, offset 0.0; ridged uses frequency 2.5; billow uses 6 octaves; domain warp
uses warp frequency 2.0 and 4 warp octaves. `terrane presets --json` and the CLI
help list the parameters; out-of-range values are rejected with a clear message.

### Operations

Operations form a pipeline. Each operation runs on the current heightfield in
order. Ops and operands are JSON objects:

```json
[
  {"op": "blend", "layer": {"kind": "generator", "generator": {"type": "ridged", "seed": 38, "frequency": 3.2, "octaves": 8}}, "amount": 0.42},
  {"op": "curve", "points": [[0.0, 0.0], [0.3, 0.24], [0.55, 0.58], [0.78, 0.86], [1.0, 1.0]]},
  {"op": "autolevel", "low_percentile": 0.5, "high_percentile": 99.5}
]
```

| `op` | Fields | Effect |
| --- | --- | --- |
| `add` | `layer`, `scale` | `h + layer * scale` |
| `multiply` | `layer`, `scale` | `h * (layer * scale)` |
| `blend` | `layer`, `amount` | `h + (layer - h) * amount` |
| `min` | `layer` | `min(h, layer)` |
| `max` | `layer` | `max(h, layer)` |
| `clamp` | `min`, `max` | Clamp to `[min, max]` |
| `curve` | `points`: sorted `[x, y]` pairs, at least two | Smooth interpolation through the points |
| `levels` | `in_low`, `in_high`, `gamma`, `out_low`, `out_high` | Remap input range, apply gamma, map to output range |
| `invert` | none | `1 - h` |
| `autolevel` | `low_percentile`, `high_percentile` | Stretch the percentile range to `[0, 1]` |

A `layer` operand is either `{"kind": "constant", "value": v}` or
`{"kind": "generator", "generator": {...}}`. Generated layers use the same
dimensions and seed rules as the base generator. Results are clamped to
`[0, 1]` after each step. Validation rejects unknown fields, bad ranges and
curves with fewer than two points or unsorted x values.

## 4. Hydraulic erosion

`erode_hydraulic` runs droplets on the heightfield and writes the four maps.

Parameters (`ErosionParams`), with defaults:

| Parameter | Default | Range | Meaning |
| --- | --- | --- | --- |
| `droplets` | 150000 | 1..=50,000,000 | Droplet count (iterations) |
| `inertia` | 0.08 | 0..=1 | Direction memory of a droplet |
| `capacity` | 2.5 | > 0 | Sediment capacity factor |
| `erosion_rate` | 0.25 | 0..=1 | Fraction of unused capacity eroded |
| `deposition_rate` | 0.3 | 0..=1 | Fraction of excess sediment deposited |
| `evaporation` | 0.02 | 0..=1 | Water loss per step |
| `gravity` | 4.0 | > 0 | Downhill force factor |
| `min_slope` | 0.001 | >= 0 | Slope floor for capacity |
| `brush_radius` | 2.0 | 0.5..=32 | Erosion brush radius in cells |
| `seed` | 1 | u64 | Droplet spawn seed |
| `max_steps` | 64 | 1..=4096 | Maximum steps per droplet |
| `wave_size` | 512 | 1..=100000 | Droplets per parallel wave (batching only) |

Algorithm, per droplet:

1. Spawn at a seeded random position inside the grid with water `1.0`, speed
   `1.0` and no sediment. The random stream is derived from
   `(seed, droplet_index)` only, so the start position is independent of threads.
2. Read the height and gradient with bilinear interpolation (no cell grid in the
   gradient, which avoids axis bias). Update the direction as
   `dir = dir * inertia - gradient * (1 - inertia)` and normalize it; if the
   direction has no length, stop.
3. If the next position leaves the inner grid, stop. Let `dh` be the height
   change to the next position and `slope = max(-dh, min_slope)`. Capacity is
   `slope * speed * water * capacity`.
   - If `sediment > capacity` or the droplet goes uphill (`dh > 0`), deposit:
     uphill it drops `min(sediment, dh)` to fill the pit, otherwise the fraction
     `(sediment - capacity) * deposition_rate`. The amount is recorded in the
     deposition map with a smooth brush and removed from sediment.
   - Otherwise it erodes `(capacity - sediment) * erosion_rate` with the same
     brush and adds that amount to sediment. Erosion is clamped so a cell is
     never cut below zero.
4. Add the passing water to the flow map with a bilinear splat.
   Update `speed = sqrt(speed^2 + max(-dh, 0) * gravity)` capped at 20,
   multiply water by `1 - evaporation`, move, and stop when water drops below
   0.01 or after `max_steps`. Any sediment left at the end is deposited at the
   stop position.

Droplets are processed in waves of `wave_size`. A wave reads height, erosion and
deposition snapshots in parallel and records sparse per-droplet deltas. Deltas
are then applied in strict droplet order. Because each droplet's deltas depend
only on the shared snapshot, the result is bit-identical for any thread count.
Changing `wave_size` changes batching and slightly changes the interaction
between droplets in the same wave, so keep it fixed when comparing runs.

After all waves, maps are derived: erosion and deposition are per-cell totals
normalized by their maximum; flow is accumulated passing water normalized by
its 99.5th percentile and clamped to `[0, 1]`; wetness is a 3x3 blur of
normalized flow and deposition combined as `0.8 * flow + 0.6 * deposition`,
normalized by its 99.5th percentile.

## 5. Thermal erosion

`erode_thermal` relaxes slopes above the talus angle. Parameters: `talus_angle_deg`
(default 35), `iterations` (default 40, maximum 10,000), `rate` (default 0.5,
0..=1) and an optional per-cell rock hardness map in `[0, 1]` with the same
dimensions as the heightfield. Hard cells have a higher effective talus angle
and move less material, so hard beds stand out as cliffs and ledges.

Hardness comes from `--hardness` (8-bit grayscale PNG, resampled to grid size
if needed) or `--strata N`, which builds a deterministic hardness map with N
wavy horizontal layers driven by elevation, a warp and fine noise
(`strata_hardness`).

Each iteration, every cell compares its height with its four neighbours. When
the slope exceeds the effective talus limit, a share of the excess moves from
the higher neighbour to the lower one. The per-cell updates are accumulated in
parallel and applied in a fixed order. `iterations` is limited to 10,000 and
strata layers to 1..=512. Output is deterministic for any thread count.

## 6. Maps and exports

`maps` and `export` write:

| Output | Format | Notes |
| --- | --- | --- |
| Heightmap PNG (`png16`, map `height`) | 16-bit grayscale PNG, big-endian samples as PNG requires | `round(h * 65535)` |
| 8-bit PNG maps (`png8` or `maps`) | 8-bit PNG | Shaded, colour, albedo (baked colour map), normal, flow, erosion, deposition, wetness, sediment; height as 8-bit in `maps` |
| 16-bit PNG maps (`maps --format png16`) | 16-bit grayscale PNG | Height, shaded and scalar derivative maps (flow, erosion, deposition, wetness, sediment), 1.3.0 |
| `raw16` | Little-endian `u16` per cell, no header, 65535 = 100% | `round(h * 65535)` |
| `raw32` | Little-endian `f32` per cell, no header | Raw normalized heights |
| `obj` | Wavefront OBJ text | terrain as `o terrain`, then one `o <name>` group per stored mesh object; `v` and `vn` per vertex, triangles as `f a//a b//b c//c`; world units in metres |
| `stl` | Binary STL | 80-byte header, triangle count, facets with normals; terrain triangles followed by all mesh-object triangles |

Map files written by `terrane maps` are named `heightmap.png`, `shaded.png`,
`colour.png`, `normal.png`, `albedo.png`, `flow.png`, `erosion.png`,
`deposition.png`, `wetness.png`, `sediment.png`. `albedo.png` is the baked colour map; `--maps albedo` (aliases
`baked`, `material`) selects it and the default list includes it when the
project has albedo layers or a splat map. `export --format png8 --map albedo`
writes the same map.

Flow, erosion, deposition, wetness and sediment require a hydraulic erosion
run; asking for them explicitly before that returns a clear error telling you
to run hydraulic erosion (the default list skips unavailable maps). Sediment
is derived deterministically from erosion, deposition and flow (`sediment_map`)
and is never stored as a channel. glTF/GLB scene export is described in
section 2.6.
`--grey` writes derivative PNG maps as grayscale instead of colour ramps.

Meshes use a vertex stride: only every `stride`-th row and column becomes a
vertex. `mesh_stride(width, height, max_vertices)` picks
`ceil((max_side - 1) / (max_vertices - 1))`, minimum 1, where `max_side` is the
larger grid dimension (`max_vertices` defaults to 512). `--stride N` sets it
explicitly; invalid strides (0 or too large) are rejected. Vertex heights are
`h * height_scale_m` metres; x and z span `world_size_m`. Stored mesh objects
are appended to OBJ and STL scene exports in world coordinates; `--no-objects`
keeps the terrain-only export.

## 7. Offscreen renderer (`terrane-render`)

`render_heightfield` builds a wgpu 0.20 device and renders a full-screen
triangle with a WGSL fragment shader into an offscreen texture; `render_to_png`
reads the texture back and encodes PNG.

Camera: orbit around a target on the terrain. `azimuth` is the compass direction
the camera looks toward (default 205 degrees, looking north-north-east),
`elevation` is the camera angle above the horizon (default 30), `zoom` 1 fits
the whole tile and values above 2 are close-ups, `target_x` / `target_z` are
normalized positions, `target_height` lifts the target, `fov` is the vertical
field of view (default 40 degrees). `sun_azimuth` (default 295) and
`sun_altitude` (default 30) place the sun. `exaggeration` scales heights,
`exposure` scales brightness, `haze` (0..1) adds distance haze.

Shading:

- Height, normal, erosion, deposition, flow and wetness are sampled with
  bilinear filtering from the heightfield and its maps.
- Hillshade: N·L with warm sun and cool sky fill.
- Self-shadow: the ray from the surface toward the sun is marched through the
  heightfield with a growing step and an early exit when the heightfield clears
  the ray. A soft penumbra widens with distance.
- Ambient occlusion: horizon-based; twelve azimuth directions each march for the
  highest occlusion angle, and the sky is scaled by the open horizon fraction.
- Materials in colour mode come from elevation, slope, curvature and maps:
  rock (grey-brown on steep faces, darker in scars), grass (green on gentle
  mid slopes), sand (beaches and low gentle ground), snow (high, gentle or
  shaded faces), sediment (warm tint from the deposition map), erosion scars
  (rust tint from the erosion map), wet darkening and a faint flow sheen.
- Water: a sea plane at `sea_level_m` with depth-based colour from turquoise
  shallows to deep teal (Meridian palette), ripple normals, Fresnel sky
  reflection, sun glint, shore foam and the same terrain self-shadow with a
  softer factor. When most of the border is below sea level the plane extends
  far past the tile (open sea); otherwise it is clipped to the tile and fades
  into the horizon sky at the edges. `--no-water` disables it.
- `shaded` mode ignores materials and shows a single warm clay ramp with a
  contour line every few percent of height, plus sun, shadow and AO.
- `wireframe` mode draws mesh lines with a vertex stride from the same camera
  and lighting on an ink background.
- Background is a vertical sky gradient with a sun glow where the view
  direction nears the sun.

Material channels: `RenderOptions.material` is an optional `MaterialMaps`
grid (albedo RGB8, roughness f32, normal RGB8, presence flags). When present,
colour mode uses baked albedo as the surface colour, roughness scales specular
strength and power (`1 - 0.85 * rough` and specular power `mix(96, 8, rough)`),
and a present normal map perturbs the shading normal (0.5 neutral leaves it
unchanged). Without material data the shader output is unchanged.

Mesh objects: `RenderOptions.objects` is a list of `RenderObject` (name,
centred world vertices, triangles, base colour); `objects_from_meshes` builds
the list from stored `MeshObject`s with a deterministic palette. The terrain
shader writes perspective fragment depth for the ray-marched hit (`near =
world * 0.01`, `far = world * 30`, sky = 1.0) into a `Depth32Float` attachment
(compare always, write on). Objects draw in the same render pass with depth
compare less, depth write on and cull off in `object.wgsl`, shaded with flat
face normals from the same sun and sky/ground ambient, haze, ACES tone map and
gamma. Wireframe mode does not draw objects.

Backends: `auto` tries Vulkan, Metal and DX12 first, then OpenGL. The native
backend was chosen because the headless GL path can panic without EGL; `gl` is
kept as an explicit fallback. On this release's VM the renderer ran on Mesa
lavapipe (`llvmpipe (LLVM 20.1.2, 256 bits)`, Vulkan) with no display.

## 8. CLI, MCP and batches

The CLI (`terrane`) has 29 top-level commands: `new`, `gen`, `erode`, `thermal`,
`info`, `migrate`, `maps`, `export`, `render`, `set-meta`, `graph` (with
subcommands `validate` and `run`), `brush`, `mask` (with `generate`, `op`,
`paint`, `export`, `list`), `splat` (with `assign`, `paint`, `export`, `list`),
`material` (with `list`, `add`, `remove`, `move`, `mute`, `texture`, `auto`,
`paint`, `export`), `pad` (with `add`, `list`, `remove`),
`texture` (with `import`, `list`), `albedo` (with `layer`, `list`, `roughness`,
`normal`, `clear`), `river` (with `carve`, `list`, `remove`), `road` (with
`carve`, `list`, `remove`), `object` (with `add`, `list`, `move`, `remove`),
`bake`, `batch`, `mcp`, `prompt`, `tile` (with `build`, `split`, `combine`,
`render`), `process` (with `fluvial`, `coastal`, `wind`, `glacial`, `snow`,
`debris`), `plugin` (with `list`, `validate`, `run`) and `presets`. See
[CLI.md](CLI.md), [PROMPT.md](PROMPT.md) and [INTERCHANGE.md](INTERCHANGE.md).

`terrane graph validate (--file graph.json | --in project.terrane)` prints a
validation report; it exits 1 and lists every error when the graph is invalid.
`terrane graph run` evaluates a graph from a JSON file or from a project's
embedded graph and saves a project schema v2 file with the graph embedded.
`terrane migrate --in FILE [--out FILE] [--json]` reads envelope 1-6, validates
it and writes envelope 6 / schema v2; without `--out` it atomically replaces
the input and reports whether migration was needed.
`terrane brush` applies one dab to a project and saves it, keeping any embedded
graph, masks, splat, texture, albedo, river, road and object data. `terrane
mask` and `terrane splat` edit project masks and splat weights; `terrane
texture` imports PNG textures and lists them; `terrane albedo` edits the colour
layer stack and the roughness/normal channels; `terrane river` / `terrane road`
carve channels and roads and list or remove specs; `terrane material` manages
material layers, automatic weights and material exports; `terrane pad`
flattens and protects flat pads; `terrane object` adds (box, cylinder, cone,
OBJ, STL, glTF/GLB), lists, moves or removes mesh objects; `terrane bake`
writes the colour map and optional roughness/normal PNGs; `terrane prompt`
previews or applies a prompt plan (`--text`, `--seed`, `--offline`,
`--model-endpoint`, `--model`, `--apply`, `--out`, `--size`/`--width`/`--height`,
`--json`), previewing and writing nothing unless `--apply --out` is given.
`terrane export --format exr16|exr32|tiff16|tiff32|geotiff16|geotiff32` writes
interchange rasters (`--map`, and `--origin-x`, `--origin-y`, `--pixel-size`
for GeoTIFF), `--format gltf|glb` writes the whole glTF 2.0 scene, and
`--map sediment` selects the derived sediment map; `terrane maps --format
png8|png16` writes 8-bit or 16-bit scalar maps including `sediment.png`; `terrane tile build|split|combine|render` builds, splits, combines
and renders tile sets.
`gen --mask-png PATH`, `erode --mask NAME_OR_PNG` and
`thermal --mask NAME_OR_PNG` apply mask inputs. `info --json` reports
`format_version` (6), `schema_version` (2, or `null` for an older file),
`masks`, `splat`, `textures`, `albedo` (`layers`,
`roughness`, `normal`), `rivers`, `roads` and `objects` summaries and a `graph`
summary (`nodes`, `connections`, `output`, `evaluated_nodes`, `node_types`)
when present.

`batch --file plan.json` runs `{"jobs": [{"cmd": "...", ...}]}` one job at a time
in a single process. Argument names are the long flags with dashes replaced by
underscores (`--max-vertices` becomes `max_vertices`, `--out-dir` becomes
`out_dir`). `batch` and `mcp` cannot be nested.

The MCP server (`terrane mcp` or `terrane-mcp`) speaks newline-delimited
JSON-RPC 2.0 over stdio with protocol version `2024-11-05`. It has 61 tools:
`terrane_list_presets`, `terrane_generate`, `terrane_erode`, `terrane_thermal`,
`terrane_info`, `terrane_migrate`, `terrane_set_meta`, `terrane_maps`, `terrane_export`,
`terrane_render`, `terrane_graph_validate`, `terrane_graph_run`, `terrane_brush`,
`terrane_mask_generate`, `terrane_mask_op`, `terrane_mask_paint`,
`terrane_splat_assign`, `terrane_splat_paint`, `terrane_splat_export`,
`terrane_texture_import`, `terrane_texture_list`, `terrane_albedo_layer`,
`terrane_albedo_list`, `terrane_albedo_roughness`, `terrane_albedo_normal`,
`terrane_albedo_clear`, `terrane_river_carve`, `terrane_river_list`,
`terrane_river_remove`, `terrane_road_carve`, `terrane_road_list`,
`terrane_road_remove`, `terrane_object_add`, `terrane_object_list`,
`terrane_object_move`, `terrane_object_remove`, `terrane_bake`,
`terrane_prompt_propose` (preview only, no writes), `terrane_prompt_apply`,
`terrane_tile_build`, `terrane_tile_split`, `terrane_tile_combine`,
`terrane_tile_render`, `terrane_process`, `terrane_plugin_list`,
`terrane_plugin_validate`, `terrane_plugin_run`, `terrane_object_duplicate`,
`terrane_object_csg`, and the 1.3.0 tools `terrane_material_list`,
`terrane_material_add`, `terrane_material_remove`, `terrane_material_move`,
`terrane_material_mute`, `terrane_material_texture`, `terrane_material_auto`,
`terrane_material_paint`, `terrane_material_export`, `terrane_pad_add`,
`terrane_pad_list` and `terrane_pad_remove` (61 tools total). See
[MCP.md](MCP.md).

## 8.1 Editor application (`terrane-app`)

`terrane-app` is a native winit 0.30 + wgpu 0.20 desktop editor. It is built
and shipped in the Linux, macOS and Windows release archives alongside
`terrane` and `terrane-mcp`, and adds no UI logic to the other crates. Window
interaction was tested under Xvfb only, not on a real display or hardware GPU.

- **Layout**: 48 px top bar, left tool/parameter panel (up to 292 px), terrain
  viewport with compact `MASKS / SPLATS` and `COLOUR / TEXTURE` panels, and right node graph panel
  (up to 420 px, wider fraction on narrow windows). Minimum window is 960x640;
  the default is 1440x900. Panels never overlap at the minimum size and the
  default graph fits the graph canvas there.
- **Viewport**: orbit camera (drag with Orbit, right-drag pan, wheel zoom),
  live shaded preview drawn by `terrane-render::LiveTerrain` with the same
  terrain shader as `terrane render`, and brush tools raise, lower, smooth,
  flatten, Erode, Mask and Splat applied at the cursor with an on-screen brush ring.
  Tools are keys 1 to 7; V cycles Terrain, Mask, Splat and Texture views.
  Mask view shades the active mask as grayscale albedo; splat view shades
  weighted material preview colours; Texture view shows the baked albedo colour
  map; water is hidden in overlay views. Terrain and Shaded views use baked
  material channels when the project has them. One drag is one undo step.
- **Node graph**: generator, tile, scalar, mask, operation, erosion, thermal,
  process, plugin, mask_generator, mask_operation and output nodes drawn with
  typed port dots and bezier links. Add from the 11-entry palette (Generator,
  Operation, Erosion, Thermal, Process, Plugin, Tile, Output, Scalar, Mask,
  Evaluate), drag to move, click an input/output port to connect
  (type-checked), right-click a link to disconnect, delete removes a node, and
  parameter rows cycle or step values and re-evaluate. Process rows edit
  operator/iterations/amount; Plugin rows edit seed/strength/frequency; Tile
  rows cycle the generator and edit cols/rows. Undo/redo covers graph edits,
  node moves, brush, mask and splat edits and Clear.
- **Masks and splats**: the panel shows and cycles the view mode, active mask
  and active material; it can assign the active material from the active mask,
  create noise/height masks, invert or blur a mask, and add mask generator or
  mask operation nodes. Mask and splat edits are stored in the project and
  included in undo snapshots.
- **River and Road tools**: `RIVER` and `ROAD` tools click points into the
  viewport (Enter or Finish carves, Backspace removes the last point, Esc
  cancels); parameter rows adjust width, depth, bed slope, meander, bank
  falloff and flow detail (river) or width, shoulder, mode, max cut/fill slope,
  crown and smoothing (road). Finishing carves with the same core calls as the
  CLI, stores the spec and a `river`/`road` mask, and records one undo step.
- **Objects panel**: lists stored objects, selects one, adds box, cylinder or
  cone primitives, imports an OBJ file by path, removes, toggles snap, and
  adjusts rotation, scale and offset. The Object tool (`--tool object`) moves
  the selected object to the next viewport click. All edits are undoable.
- **Views**: keys/buttons cycle Terrain, Mask, Splat, Texture, River, Road and
  Objects views; River and Road views show carved corridors (stored mask or a
  non-destructive carve preview), Objects view shows footprint overlays.
- **Project**: open/save `.terrane` project schema v2 (envelope 6) with graph,
  masks, splat, textures, albedo, rivers, roads and objects embedded. Version
  1 to 5 files open with their data intact and are rewritten as schema v2 on
  the next save; v1 gets a minimal starter graph. Save validates the project
  first. Clear fills the active heightfield with 0.5 and clears maps
  (undoable). Top-bar **Render** writes a 1280x800 PNG through
  `terrane_render::render_to_png` with baked material and placed objects;
  **Export** writes an OBJ through `terrane_core::mesh` with a 750,000-vertex
  budget. Both open a path prompt and report success or failure in the status
  line.
- **Colour and textures**: the `COLOUR / TEXTURE` panel adds colour layers
  (cycling palette), cycles layer, blend mode and active layer texture,
  adjusts opacity and roughness base, toggles and removes layers, and adds a
  texture layer from the first stored albedo texture. Colour layer and texture
  edits are in the undo stack. Textures are imported with the CLI or MCP and
  opened from the project (no PNG file picker in the editor).
- **Realtime preview**: interactive frames (orbit or brush drag) render the
  terrain shader at a reduced preview resolution; when input stops, the preview
  steps up to a mid resolution and then to full resolution over a few frames.
  `--bench-preview` measures the same offscreen path.
- **Headless modes**: `--snapshot PATH` renders the whole UI offscreen to PNG
  with wgpu (works with llvmpipe, no display); `--render-out PATH` and
  `--export-obj PATH` (with `--max-vertices N`) run the editor's render/export
  methods without a window and print a JSON summary; `--bench-preview`
  measures interactive, mid and full preview frames plus mask and splat
  painting; `--smoke --frames N` opens the real window, renders frames,
  applies a brush dab and an undo, checks them, and prints a JSON result before
  exiting.
  `--view terrain|mask|splat|texture|river|road|objects`, `--mask-name NAME`,
  `--material NAME`, `--colour-layer NAME`, `--objects-panel` and `--tool`
  (including `river`, `road`, `object`) choose the snapshot state.
  `--backend auto|vulkan|gl` selects the wgpu backend. `--prompt-panel` opens
  the Prompt panel; `--prompt TEXT` also proposes a plan (offline by default),
  with `--prompt-seed N` and optional explicit loopback
  `--prompt-model-endpoint URL` / `--prompt-model NAME`. `--version` prints
  `terrane-app 1.0.0`.
- **Prompt panel**: the top-bar `Prompt` button opens a panel in the left
  area. Type a description, use seed `-`/`+` or Enter/Propose to build a
  proposal without changing the document. The panel shows source, disclosure,
  preset, seed, keywords, counts and every step. Accept applies the plan as one
  undo step (redo works); Edit (new seed) proposes again with the next seed;
  Reject/Esc clears the proposal. Model endpoints are explicit, loopback-only
  and never read from the environment.
- **Undo/redo**: snapshot-based, shared by graph, brush, mask, splat, prompt
  apply, carving and object edits; one `begin_drag`/`end_drag` records at most
  one step. The stack keeps at most 32 steps and fewer on large grids so the
  estimated heightfield/mask/splat snapshot bytes stay near a 256 MiB budget
  (about 12 steps at 1024x1024, 3 at 2048x2048 and 1 at 4096x4096 with no
  masks or splat).

## 9. Determinism and errors

- Every random value derives from an explicit seed via an integer hash; no
  global random state and no thread-local random state is used. Albedo bakes,
  texture sampling, colour-map export, river/road carving and mesh-object
  placement are deterministic for any thread count.
- Generators, operations, mask generators and operations, splat normalization
  and export, thermal erosion, maps and mesh export are deterministic for any
  thread count. Hydraulic erosion is deterministic for any thread count at a
  fixed `wave_size`; masked erosion uses the same wave order.
- Determinism is guaranteed for the same binary on the same platform. Math
  functions such as `sin`, `cos`, `pow` and `atan2` can differ in the last bit
  between platforms, so cross-platform bit-identity is not claimed. Tests
  compare rounded or tolerance-based values where such functions are involved.
- Errors are plain messages: `invalid input: ...`, `I/O error: ...`,
  `file format error: ...`, `PNG error: ...` and a specific message for missing
  erosion maps. CLI errors exit with status 1 and print to stderr.

## 10. Extended processes, plugins, tiles and compatibility (v0.8.0 to v1.0.0)

The `.terrane` payload and header channels are unchanged from v5; project
schema v2 (envelope 6) adds `schema_version: 2` to the header and the strict
validation, additive-field and migration rules in section 2 and
[FORMAT.md](FORMAT.md). Process, plugin and tile nodes store their parameters
in the graph header. Details and limits are in `docs/EROSION.md`,
`docs/PLUGINS.md` and `docs/COMPATIBILITY.md`.

### 10.1 Process node kind

`NodeKind::Process { params: ProcessParams }` has one `height` input (optional
`mask` input) and one `height` output. `ProcessParams` is tagged by `operator`:

| Operator | Parameters (defaults) | Fields written |
| --- | --- | --- |
| `fluvial` | `iterations` 16, `precipitation` 1.0, `erodibility` 0.04, `m` 0.5, `n` 1.0, `dt` 1.0, `deposition_rate` 0.25, `max_incision` 0.02, `seed` | erosion, deposition, flow, wetness |
| `coastal` | `iterations` 12, `sea_level` 0.35, `wave_azimuth_deg` 270, `wave_height_m` 4.0, `wave_power` 0.6, `max_erosion` 0.02, `seed` | erosion, deposition, flow, wetness |
| `wind` | `iterations` 16, `wind_azimuth_deg` 270, `strength` 0.35, `saltation_length` 2.5, `max_erosion` 0.015, `seed` | erosion, deposition, flow, wetness |
| `glacial` | `iterations` 16, `snowline` 0.5, `accumulation_rate` 0.12, `abrasion_rate` 0.5, `plucking_rate` 0.25, `max_erosion` 0.02, `seed` | erosion, deposition, flow, wetness |
| `snow` | `iterations` 10, `snowline` 0.45, `snowfall` 0.02, `wind_azimuth_deg` 270, `wind_strength` 0.2, `avalanche_angle_deg` 38, `seed` | erosion, deposition, flow, wetness |
| `debris` | `iterations` 16, `initiation_angle_deg` 32, `deposition_angle_deg` 12, `yield_strength` 0.3, `flow_rate` 0.35, `entrainment` 0.6, `deposition_rate` 0.35, `max_entrainment` 0.02, `seed` | erosion, deposition, flow, wetness |

Each operator validates its parameters and an optional mask in `0..=1`; mask 0
protects a cell. Since 1.1.0 every operator also scales deposition and snow
accumulation by the mask at the receiving cell, and debris flow passes
sediment through fully protected cells, so a zero mask leaves the cell height
unchanged even when unprotected upstream cells deliver material. The 1.1.0
`protect` mask generator builds this mask from stored river and road corridors
(combined with an explicit mask as `base * (1 - protect)`); the graph uses
`NodeGraph::run_with_context` to supply project rivers and roads to
`mask_generator` nodes. All four maps are normalized to `0..=1`;
`ProcessReport` returns `operator`, `eroded_cells`, `deposited_cells`,
`total_erosion` and `total_deposition`.

### 10.2 Plugin node kind and ABI v1

`NodeKind::Plugin { plugin: String, params: PluginParams }` has one `height`
input (optional `mask` input) and one `height` output. The plugin's delta
(output minus input) is scaled by the mask. `PluginParams` fields are `seed`
(u64), `strength`, `frequency`, `aux_a`, `aux_b` (finite f32; `strength`
0..=100, `frequency` 0..=1000, aux -1000..=1000; defaults 1, 1.0, 0.05, 0, 0).

A valid ABI v1 module exports `memory`, `terrane_abi_version() -> i32` (= 1)
and `terrane_apply(i32 width, i32 height, i64 seed, f32 strength, f32
frequency, f32 aux_a, f32 aux_b) -> i32`. Heights are little-endian f32 at
memory offset 0, row-major `width * height`, transformed in place. Modules
with imports are rejected. Limits: 64 MiB memory, fuel
`200,000 + 512 * width * height` capped at 1,000,000,000, no network or
filesystem. Any trap, non-zero status or non-finite output leaves the
heightfield unchanged.

### 10.3 Stability markers and compatibility

The public `terrane-core` items documented here are stable or grow additively
in minor releases; enums that may gain variants are `NodeKind`,
`ProcessParams`, `Op`, `Generator`, `MapKind` and `RasterFormat`. `.terrane`
v1 to v6 all load and envelope 6 / project schema v2 is written; project
format v2 is promised stable for 1.x releases. CLI commands, flags and
documented JSON fields are kept within the 1.x series, and MCP tool names,
required arguments and documented result fields are kept. The full policy is
in `docs/COMPATIBILITY.md`.
