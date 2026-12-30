# `.terrane` project format v2 (stable)

Terrane 1.0.0 makes the **project format v2** the stable `.terrane` format.
This page is the JSON schema for the header and the binary container layout.
The format is one file: a JSON header followed by a tightly packed float32 /
RGBA8 payload and a CRC32 checksum. Older v1-v5 files still open and are
migrated one-way to v2 on the next save (or immediately with
`terrane migrate` / `terrane_migrate`).

The envelope version written by Terrane 1.5.0 and 1.6.0 is **7**. Envelopes 6 and 7 add
`schema_version: 2` to the JSON header; envelope versions 1 to 5 are the same
container without that field. Do not confuse the envelope version in the
binary prefix (7) with the project schema version in the header (2).

Terrane 1.5.0 and 1.6.0 write envelope 7 so readers can tell a file whose masks and
splat weights were saved by the browser build (project masks and splat are
now written by web `.terrane` save and `.tses` snapshots too). Envelope 6
files load unchanged and migrate to envelope 7 on the next save; envelope 7
adds no new header fields or channels.

## Binary layout

All integers are little endian.

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 8 | magic `TERRANE\0` |
| 8 | 4 | envelope version (`7`; readers accept `1` to `7`) |
| 12 | 4 | JSON header byte length `H` |
| 16 | `H` | UTF-8 JSON header (schema below) |
| `16+H` | variable | float32 payload, channels in header order |
| ... | variable | raw RGBA8 pixels for each texture, in header order |
| end-4 | 4 | CRC32 (IEEE, `crc32fast`) of every byte before the checksum |

Payload size is `channels.len() * width * height * 4 + sum(texture.width *
texture.height * 4)`. There must be no trailing bytes after the checksum.

## Header JSON schema

Required fields are marked `*`. Optional fields are omitted when empty/default
in files written by Terrane, and older envelopes simply lack fields introduced
later. **Additive v2 rule:** readers ignore unknown top-level header fields and
preserve them when rewriting the project, so a newer v2 writer may add optional
fields without breaking Terrane 1.0.0. Unknown fields inside known nested
objects are not promised to round-trip; only the top-level header map is.

```json
{
  "format": "terrane",
  "schema_version": 2,
  "width": 512,
  "height": 512,
  "channels": ["height", "erosion", "deposition", "flow", "wetness", "mask:ridge"],
  "meta": {
    "name": "alpine",
    "world_size_m": 4096.0,
    "height_scale_m": 1150.0,
    "sea_level_m": 69.0,
    "seed": 7
  },
  "graph": { "format": "terrane-graph", "version": 1, "nodes": [], "connections": [] },
  "masks": ["ridge"],
  "splat": { "materials": ["grass", "rock", "sand", "snow"] },
  "textures": [{ "name": "ground", "kind": "albedo", "width": 512, "height": 512 }],
  "albedo": { "layers": [], "roughness": {}, "normal": {} },
  "rivers": [],
  "roads": [],
  "objects": [],
  "materials": [],
  "pads": []
}
```

### Top-level fields

| Field | Type | Required | Rules |
| --- | --- | --- | --- |
| `format` | string | yes | Exactly `"terrane"`. |
| `schema_version` | integer | in envelopes 6 and 7 | Exactly `2`. Envelopes 6 and 7 without it, or with another value, are rejected; envelopes 1-5 must not contain it. |
| `width`, `height` | integer | yes | Both `>= 16` and `<= 8192`; `width * height` must not overflow. |
| `channels` | array of string | yes | Starts with `"height"`. Core channels are `height`, `erosion`, `deposition`, `flow`, `wetness`; the four maps must appear together. Mask channels are `"mask:<name>"`, splat planes are `"splat:<material>"`. No duplicates, no unknown names. Channel order defines payload order. |
| `meta` | object | yes | `name` string, `world_size_m >= 1`, `height_scale_m >= 1`, `sea_level_m` finite, `seed` unsigned 64-bit. |
| `graph` | object | no | Node graph (`terrane-graph` v1); validated on load and save. |
| `masks` | array of string | no | Mask layer names, unique, non-empty, no `:`. Each name needs a matching `mask:<name>` channel and vice versa. Written by browser mask operations since 1.5.0. |
| `splat` | object | no | `{ "materials": [string, ...] }` with at least one unique, non-empty material name without `:`. Each material needs a matching `splat:<material>` channel and vice versa. Written by browser splat operations since 1.5.0. |
| `textures` | array of object | no (v4+) | `{ "name": string, "kind": "albedo" \| "roughness" \| "normal", "width": int >= 1, "height": int >= 1 }`; unique non-empty names without `:`; raw RGBA8 pixels follow the float payload in this order. |
| `albedo` | object | no (v4+) | Albedo layer stack plus `roughness` and `normal` channel settings; schema in [SPEC.md](SPEC.md) section 2.4. Validated against stored textures, masks and splat. |
| `rivers` | array of object | no (v5+) | `RiverSpec` list, schema in [SPEC.md](SPEC.md) section 2.5; unique names, paths with at least 2 points in `0..=1`, positive width and depth. |
| `roads` | array of object | no (v5+) | `RoadSpec` list, schema in [SPEC.md](SPEC.md) section 2.5; unique names, paths with at least 2 points, positive width. |
| `objects` | array of object | no (v5+) | `MeshObject` list, schema in [SPEC.md](SPEC.md) section 2.6; unique names, finite positions, valid primitive, embedded OBJ mesh, embedded STL mesh (`"type": "stl"`, 1.1.0) or embedded glTF/GLB mesh (`"type": "gltf"`, 1.3.0); optional additive transform fields `rotation_x_deg`, `rotation_z_deg`, `scale_x`, `scale_y`, `scale_z` (1.2.0). |
| `materials` | array of object | no (1.3.0 additive) | `MaterialLayer` list, schema in [SPEC.md](SPEC.md) section 2.4a; unique names matching splat materials; colour, roughness, optional stored colour/roughness/normal texture names, tiling, mute flag and slope/height/curvature rules. Missing layers are synthesised from the splat materials on load; older builds ignore and preserve the field. |
| `pads` | array of object | no (1.3.0 additive) | `PadSpec` list (`name`, `center: [x, y]`, `radius_m`, `falloff_m`, `height_m`); unique names, finite values, positive radii; stored by `terrane pad add`. Older builds ignore and preserve the field. |
| any other key | any JSON | no | Unknown additive top-level fields are ignored on load and preserved on save/migrate. |

### Channel and payload validation

- `height` is the first channel and is always present. Erosion maps are all
  present or all absent.
- Masks require envelope >= 3; textures and albedo require >= 4; rivers, roads
  and objects require >= 5. Put differently, an old envelope cannot smuggle in
  newer fields: the header is validated against the envelope version that
  declared it.
- Every float32 in every channel must be finite; NaN and infinity are rejected.
- Erosion maps: `erosion`, `deposition`, `flow`, `wetness` in that order. The
  sediment map is not a channel: it is derived deterministically from the three
  stored maps (`erosion`, `deposition`, `flow`) on load and when erosion runs
  (1.3.0), so the payload layout is unchanged.
- Mask planes follow with `mask:<name>` in the order of the `masks` array.
- Splat planes follow in the order of `splat.materials`.
- Texture pixels are raw RGBA8, four bytes per pixel, row-major, in the order
  of the `textures` array.
- The CRC32 covers magic, envelope version, header length, header bytes,
  payload bytes and texture bytes, and excludes only the checksum itself.

### Embedded node graph (`terrane-graph` v1)

```json
{
  "format": "terrane-graph",
  "version": 1,
  "nodes": [
    { "id": "gen1", "kind": { "type": "generator", "generator": { "type": "fbm", "seed": 7, "frequency": 2.6, "octaves": 8, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0 } }, "x": 16.0, "y": 12.0 },
    { "id": "tile1", "kind": { "type": "tile", "generator": { "type": "fbm", "seed": 7, "frequency": 2.6, "octaves": 8, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0 }, "cols": 2, "rows": 2 }, "x": 16.0, "y": 108.0 },
    { "id": "plugin1", "kind": { "type": "plugin", "plugin": "examples/plugins/terrain_terrace.wasm", "params": { "seed": 7, "strength": 0.85, "frequency": 0.004, "aux_a": 8.0, "aux_b": 0.012 } }, "x": 204.0, "y": 50.0 },
    { "id": "out1", "kind": { "type": "output" }, "x": 204.0, "y": 500.0 }
  ],
  "connections": [
    { "from": { "node": "gen1", "port": "height" }, "to": { "node": "plugin1", "port": "height" } },
    { "from": { "node": "plugin1", "port": "height" }, "to": { "node": "out1", "port": "height" } }
  ]
}
```

Node `kind.type` values: `generator`, `tile` (`cols`, `rows` 1..=16, default 2;
outputs a heightfield equal to the full-world generator), `scalar`, `mask`,
`operation`, `erosion`, `thermal`, `process` (`params.operator` is `fluvial`,
`coastal`, `wind`, `glacial`, `snow` or `debris`), `plugin` (path to `.wasm` or
`.wat`), `mask_generator` (generator types `slope`, `height`, `curvature`,
`flow`, `wetness`, `noise`, `painted`, and `protect` with `margin_m` and
`feather_m` since 1.1.0), `mask_operation` and `output`. Exactly one `output`
node is required. Connections must reference existing ports with matching
types (`heightfield`, `scalar`, `mask`, `mask_field`), at most one connection
per input, and no cycles. Full node parameter schemas are in
[SPEC.md](SPEC.md) section 2.1.

## Compatibility and migration

| Envelope | Introduced | Read by 1.0.0 | Written by 1.0.0 |
| --- | --- | --- | --- |
| 1 | 0.1 | yes | no (`migrate`) |
| 2 | 0.2 (graph) | yes | no (`migrate`) |
| 3 | 0.3 (masks, splat) | yes | no (`migrate`) |
| 4 | 0.4 (textures, albedo) | yes | no (`migrate`) |
| 5 | 0.5 (rivers, roads, objects) / 0.8 (process, plugin nodes) | yes | no (`migrate`) |
| 6 | 1.0 (project schema v2); 1.1-1.4 add additively to the same format | yes | no (`migrate`) |
| 7 | 1.5.0 (web masks/splat saved; same schema v2 and layout) | yes | **yes** |

- **Open**: `format::load_project` / `format::load` read envelopes 1 to 7. An
  older file opens with all its data intact; a v1 file has no graph, so the
  editor adds a starter graph while keeping the loaded heightfield until the
  user evaluates.
- **Automatic upgrade**: saving any opened older project, or calling
  `terrane migrate`, writes envelope 7 / `schema_version: 2`. Migration is
  one-way; Terrane 1.0.0 does not write v1-v5 files.
- **Strict validation**: malformed JSON, wrong magic, truncated payload,
  trailing bytes, CRC mismatch, bad channel lists, non-finite values, invalid
  graph, masks/splat/texture/albedo/river/road/object metadata, envelope-6
  schema errors and fields that are too new for the envelope are rejected with
  a `file format error:` message.
- **Compatibility fixtures**: `crates/terrane-core/tests/fixtures/v1.terrane`
  to `v5.terrane` are saved files from each earlier envelope; `format_v2` tests
  load each one, verify its payload, migrate it and check the v2 header.
  `v5-alpine.terrane` is a larger saved v5 project (256x256 terrain with a
  graph) used for the showcase migration render.
- **Forward compatibility (additive fields)**: unknown top-level header fields
  are accepted and preserved. Unknown channel names, unknown node types and
  fields that change the meaning of existing data are *not* additive and are
  rejected until a newer schema version is defined.
- **Stability promise**: Terrane 1.0.x and later 1.x releases read project
  schema v2 and write schema v2. Envelope 7 (1.5.0) keeps schema v2 and the
  layout; it marks files written with the browser masks/splat persistence. A
  future schema v3 or envelope 8 would be a new documented version that still
  reads v1-v7; see [COMPATIBILITY.md](COMPATIBILITY.md).
- **Terrane 1.1.0** keeps envelope 6 and `schema_version: 2` unchanged. It adds
  the `stl` mesh object kind (same embedded `vertices`/`triangles` shape and
  limits as `obj`) and the `protect` mask generator (`margin_m`, `feather_m`),
  both inside existing fields, so v1.0.0 files load in 1.1.0 and 1.1.0 files
  without those additions load in 1.0.0.
- **Terrane 1.6.0** keeps envelope 7, `schema_version: 2` and the payload layout unchanged (no `.terrane` format change).
- **Terrane 1.5.0** bumps the envelope to 7 and keeps `schema_version: 2`.
  Masks and splat maps created in the browser panel are written into the
  project (`masks` + `mask:<name>` channels, `splat` + `splat:<material>`
  channels) by `.terrane` save and by `.tses` version 3 snapshots. Envelope 1-6
  files without masks open with empty masks/splat and save as envelope 7.
- **Terrane 1.2.0** keeps envelope 6 and `schema_version: 2` unchanged. Mesh
  objects gain five additive fields with serde defaults: `rotation_x_deg` (0),
  `rotation_z_deg` (0), `scale_x` (1), `scale_y` (1) and `scale_z` (1). Files
  saved by 1.2.0 without non-default transforms are byte-compatible with 1.1.0;
  files with the new fields load in 1.2.0 and older builds ignore the unknown
  object fields. CSG and `object duplicate` add no format fields; CSG results
  are ordinary `obj` mesh objects and terrain CSG changes only height cells.

## CLI and MCP

```bash
terrane migrate --in old.terrane --out migrated.terrane --json
terrane migrate --in old.terrane --json          # rewrite in place (atomic replace)
terrane info --in project.terrane --json         # shows format_version 7 and schema_version 2
```

MCP tool `terrane_migrate` takes `input` and optional `output` and returns a
migration report: `from_version`, `from_schema`, `to_version`, `to_schema`,
`migrated` and `preserved_extra_fields`.
