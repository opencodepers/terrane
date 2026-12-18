# Terrane specification (v0.1.0)

This document describes what Terrane 0.1.0 stores, computes and guarantees. It
matches the code in `crates/terrane-core`, `crates/terrane-render`,
`crates/terrane-cli` and `crates/terrane-mcp`.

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

## 2. `.terrane` file format, version 1

All integers are little-endian. Layout:

| Offset | Size | Content |
| --- | --- | --- |
| 0 | 8 | Magic `TERRANE\0` |
| 8 | 4 | `u32` format version (`1`) |
| 12 | 4 | `u32` header length in bytes |
| 16 | N | UTF-8 JSON header |
| 16+N | P | `f32` payload, channels in header order |
| 16+N+P | 4 | CRC32 of every byte from offset 0 to the end of the payload |

Header JSON:

```json
{
  "format": "terrane",
  "width": 1024,
  "height": 1024,
  "channels": ["height", "erosion", "deposition", "flow", "wetness"],
  "meta": {
    "name": "alpine",
    "world_size_m": 4096.0,
    "height_scale_m": 1150.0,
    "sea_level_m": 69.0,
    "seed": 7
  }
}
```

- `channels` is `["height"]` or all five channels in that exact order.
- `height` is the normalized heightfield; `erosion`, `deposition`, `flow` and
  `wetness` come from the last hydraulic erosion run.
- Files are written buffers-first in one pass (`format::save`), and loaded with
  one read and one checksum pass (`format::load`).

Error cases (all return `TerraneError::Format` with a plain message):

- file shorter than 16 bytes or wrong magic;
- unknown version (for example `2` from a newer build, or `0`);
- header length that does not fit the file, invalid UTF-8 or invalid JSON;
- missing or unknown channel names, duplicate channels, non-square zero size;
- payload length different from `width * height * channels * 4`;
- non-finite height or map values, metadata that fails validation;
- CRC32 mismatch.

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
| 8-bit PNG maps (`png8` or `maps`) | 8-bit PNG | Shaded, colour, flow, erosion, deposition, wetness; height as 8-bit in `maps` |
| `raw16` | Little-endian `u16` per cell, no header, 65535 = 100% | `round(h * 65535)` |
| `raw32` | Little-endian `f32` per cell, no header | Raw normalized heights |
| `obj` | Wavefront OBJ text | `v` and `vn` per vertex, triangles as `f a//a b//b c//c`; world units in metres |
| `stl` | Binary STL | 80-byte header, triangle count, facets with normals |

Map files written by `terrane maps` are named `heightmap.png`, `shaded.png`,
`colour.png`, `flow.png`, `erosion.png`, `deposition.png`, `wetness.png`.

Flow, erosion, deposition and wetness require a hydraulic erosion run; asking
for them before that returns a clear error telling you to run hydraulic erosion.
`--grey` writes derivative PNG maps as grayscale instead of colour ramps.

Meshes use a vertex stride: only every `stride`-th row and column becomes a
vertex. `mesh_stride(width, height, max_vertices)` picks
`ceil((max_side - 1) / (max_vertices - 1))`, minimum 1, where `max_side` is the
larger grid dimension (`max_vertices` defaults to 512). `--stride N` sets it
explicitly; invalid strides (0 or too large) are rejected. Vertex heights are
`h * height_scale_m` metres; x and z span `world_size_m`.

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

Backends: `auto` tries Vulkan, Metal and DX12 first, then OpenGL. The native
backend was chosen because the headless GL path can panic without EGL; `gl` is
kept as an explicit fallback. On this release's VM the renderer ran on Mesa
lavapipe (`llvmpipe (LLVM 20.1.2, 256 bits)`, Vulkan) with no display.

## 8. CLI, MCP and batches

The CLI (`terrane`) exposes `new`, `gen`, `erode`, `thermal`, `info`, `maps`,
`export`, `render`, `set-meta`, `batch`, `mcp` and `presets`. See
[CLI.md](CLI.md).

`batch --file plan.json` runs `{"jobs": [{"cmd": "...", ...}]}` one job at a time
in a single process. Argument names are the long flags with dashes replaced by
underscores (`--max-vertices` becomes `max_vertices`, `--out-dir` becomes
`out_dir`). `batch` and `mcp` cannot be nested.

The MCP server (`terrane mcp` or `terrane-mcp`) speaks newline-delimited
JSON-RPC 2.0 over stdio with protocol version `2024-11-05`. See [MCP.md](MCP.md).

## 9. Determinism and errors

- Every random value derives from an explicit seed via an integer hash; no
  global random state and no thread-local random state is used.
- Generators, operations, thermal erosion, maps and mesh export are
  deterministic for any thread count. Hydraulic erosion is deterministic for any
  thread count at a fixed `wave_size`.
- Determinism is guaranteed for the same binary on the same platform. Math
  functions such as `sin`, `cos`, `pow` and `atan2` can differ in the last bit
  between platforms, so cross-platform bit-identity is not claimed. Tests
  compare rounded or tolerance-based values where such functions are involved.
- Errors are plain messages: `invalid input: ...`, `I/O error: ...`,
  `file format error: ...`, `PNG error: ...` and a specific message for missing
  erosion maps. CLI errors exit with status 1 and print to stderr.
