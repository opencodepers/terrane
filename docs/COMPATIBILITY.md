# Compatibility and stability policy

This document states what Terrane guarantees between releases, starting with
1.0.0. It applies to the Rust crates, the `.terrane` file format, the CLI and
the MCP server.

## Versioning

Terrane uses Semantic Versioning (`MAJOR.MINOR.PATCH`) for the workspace and
all five crates (`terrane-core`, `terrane-render`, `terrane-cli`,
`terrane-mcp`, `terrane-app`). All crates share one version and are released
together.

- **0.x releases (historical, 0.1.0 to 0.8.0):** minor versions could break
  Rust APIs when listed in `docs/CHANGELOG.md`. No more 0.x releases are
  planned.
- **1.0.0 and later (current):** the public Rust API of the five crates
  follows semver. Breaking changes require a major version. Additive changes
  (new types, functions, enum variants, new CLI flags, new MCP tools, new
  project header fields) are minor versions. The pre-1.0 API-break allowance
  no longer applies.

## Stability markers on public APIs

Public items in `terrane-core` fall into three groups:

- **Stable:** the `.terrane` format reader/writer (`format`), heightfield and
  metadata types, generators and operations, erosion and process operators,
  node graph schema, interchange writers, tile functions and the plugin ABI.
  These follow the rules above.
- **Stable with additive growth:** enums that may gain variants in a minor
  release (`NodeKind`, `ProcessParams`, `Op`, `Generator`, `MapKind`,
  `RasterFormat`). Downstream code should include a wildcard arm. Adding a
  variant is treated as an additive minor change; removing or renaming a
  variant requires a major release.
- **Internal / not yet stable:** modules marked `#[doc(hidden)]`, test helpers
  and the exact JSON field layout of diagnostic reports beyond the fields
  documented in `docs/SPEC.md`, `docs/CLI.md` and `docs/MCP.md`.

The CLI text output and the MCP JSON payloads are intended for humans and
tools. Documented fields are kept; new fields may be added in minor releases.
Consumers should ignore unknown fields.

## `.terrane` format compatibility promise

- The stable project format is **v2**: envelope version **7** (writers from
  1.5.0; envelope 6 files still load) with `schema_version: 2` in the JSON
  header. Terrane 1.6.0 reads envelopes **1 to 7** and writes envelope 7 /
  project schema v2 (the same format as 1.5.0; no envelope or schema change). The documented JSON schema is
  [FORMAT.md](FORMAT.md).
- **Stability promise:** Terrane 1.0.x and all later 1.x releases read and
  write project schema v2. An existing v2 file must never fail to load in a
  later 1.x release. A future schema version (v3) or envelope 7 would be a new
  documented version that still reads v1-v6 and states its migration in
  `docs/CHANGELOG.md`; writing a new schema would happen only in a new minor
  or major release with explicit migration notes.
- **Older files never break:** v1 (0.1), v2 (0.2), v3 (0.3), v4 (0.4) and v5
  (0.5-0.8) files load with all their data intact. They migrate one-way to
  envelope 7 / schema v2 automatically on the next save or immediately with
  `terrane migrate` / `terrane_migrate`. Terrane 1.0.0 does not write v1-v5
  files. Saved fixtures for v1-v5 are kept in
  `crates/terrane-core/tests/fixtures/` and tested on every run.
- **Additive fields:** unknown top-level header fields in a v2 file are
  accepted and preserved on load/save/migrate. This lets a newer v2 writer
  add optional metadata without breaking 1.0.0. Unknown channel names,
  unknown graph node types and fields that change existing payload semantics
  are not additive; they are rejected with clear errors until a newer schema
  version is defined.
- Terrane 1.6.0 keeps envelope 7, project schema v2, the header schema and the
  payload layout unchanged; `.tses` stays version 3. New export options
  (`--bake-layers`) change interchange files (EXR/TIFF extra channels), not
  `.terrane` or `.tses` project files.
- Terrane 1.5.0 bumps the `.terrane` envelope from 6 to 7 while keeping
  `schema_version: 2`, the header schema and the payload layout unchanged.
  The bump marks files whose browser masks and splat weights are saved in the
  project; envelope 1-6 files still load, and save/migrate one-way to envelope
  7. Browser `.tses` session containers move from version 2 to version 3 for
  the same reason; version 1 and version 2 files still load and migrate on the
  next save/export.
- Terrane 1.3.0 keeps envelope 6 and `schema_version: 2` unchanged. It adds
  additive top-level header fields `materials` (one `MaterialLayer` per splat
  material: colour, roughness, texture names, tiling, mute and automatic
  weight rules) and `pads` (`PadSpec` flat pads), additive serde-default
  `width_profile`/`depth_profile` fields on `RiverSpec`, a `gltf`
  `MeshObjectKind` variant with `{vertices, triangles}`, and a deterministic
  sediment map derived from the stored erosion/deposition/flow maps on load (no
  new channel). Older builds preserve unknown top-level header fields. The new
  enum variant follows the additive-growth policy: downstream code should keep
  a wildcard arm.
- **Strict validation:** magic, envelope version, header length, JSON syntax,
  schema version, grid size, channel list and order, finite values, graph
  validity, masks/splat/texture/albedo/river/road/object metadata, payload
  length, trailing bytes and CRC32 are all validated. Envelope-6 files missing
  `schema_version` or carrying a different schema version are rejected.
- Tile sets use a separate `terrane-tiles` v1 manifest and tile files in the
  current project format; `render-manifest.json` is a separate
  `terrane-tile-renders` v1 manifest. Neither changes the project schema.
- The process, plugin and tile node kinds store their parameters in the graph
  header and add no payload channels; they remain valid in project schema v2.
- Terrane 1.2.0 keeps envelope 6 and `schema_version: 2` unchanged. Mesh
  objects gain additive serde-default fields `rotation_x_deg`, `rotation_z_deg`,
  `scale_x`, `scale_y` and `scale_z`; files without non-default transforms stay
  byte-compatible with 1.1.0 and older builds ignore the unknown fields. CSG
  results are ordinary `obj` mesh objects and terrain CSG changes only height
  cells, so no new channels or kinds were added.
- Terrane 1.1.0 keeps envelope 6 and `schema_version: 2` unchanged. It adds the
  `stl` mesh object kind, the `protect` mask generator, and a `normal` map in
  CLI/MCP exports; all are additive within existing fields and flags, so 1.0.0
  projects load in 1.1.0 and 1.1.0 projects that do not use the new kinds load
  in 1.0.0. `terrane maps` now includes `normal.png` by default.

## CLI backward compatibility

- Existing top-level commands and flags keep their names and meanings within
  the 1.x series. New commands (`process`, `plugin`, `migrate`) and new flags
  are additive. 1.0.0 has 27 top-level commands; 1.1.0 adds no top-level
  commands and adds `--protect`, `--protect-margin-m`, `--protect-feather-m`,
  `--normal-strength`, `--stl` and the `protect` mask kind plus `stl` object
  kind. 1.2.0 keeps 27 top-level commands, adds `object duplicate` and
  `object csg` subcommands, and adds `--rotation-x`, `--rotation-z`,
  `--scale-x`, `--scale-y`, `--scale-z` to `object add`/`object move`.
- Removing or renaming a command or flag, or changing the meaning of an
  existing flag, requires a major release and is listed in the changelog.
- Human-readable output may change wording; `--json` output keeps documented
  fields and may add fields.
- Exit codes: 0 on success, non-zero on error. Invalid input prints a clear
  message to stderr.

## MCP backward compatibility

- Existing tool names, required arguments and documented result fields are
  kept within the 1.x series. New tools and new optional arguments are
  additive (1.0.0 adds `terrane_migrate`, 47 tools total; 1.1.0 keeps 47 tools
  and adds optional `protect`, `protect_margin_m`, `protect_feather_m`,
  `normal_strength` and `stl_path` arguments plus `protect` mask and `stl`
  object kinds; 1.2.0 adds `terrane_object_duplicate` and `terrane_object_csg`
  for 49 tools total, plus optional rotation/scale arguments on
  `terrane_object_add` and `terrane_object_move`; 1.3.0 adds top-level
  `material` and `pad` commands, nine `terrane_material_*` tools and
  `terrane_pad_add`/`list`/`remove` for 61 tools total, `maps --format
  png8|png16`, `export --format gltf|glb`, `object add --kind gltf --gltf`,
  `river carve --path-file/--width-profile/--depth-profile`, `--no-protect`
  on river/road carving and `--protect` covering pads and the painted
  `protect` mask).
- Unknown arguments are rejected or ignored as documented per tool; consumers
  should ignore unknown result fields.
- The JSON-RPC protocol version (`2024-11-05`) and stdio transport stay
  unchanged.

## Plugin ABI compatibility

- ABI v1 is identified by `terrane_abi_version() -> 1`. A module that returns
  another version is rejected with a clear error.
- Future ABI versions will be additive where possible; the host will keep
  accepting ABI v1 modules or document the migration in `docs/PLUGINS.md`.
- The sandbox limits (no imports, 64 MiB memory, deterministic fuel) are part
  of the contract and will not be weakened in a minor release.

## What is not promised

- Performance numbers are measurements on one named VM, not guarantees.
- The exact set of generated showcase renders and benchmark scripts may change.
- Internal module layout and private functions are not stable.
- Rust API breaks are not expected in 1.x; if one is unavoidable it requires
  a major version and is documented in the changelog.
- Packaging formulas, manifests and GPU measurements are not verified on
  hardware or operating systems the project has not run them on; the README
  and PERFORMANCE.md state exactly what was measured and where.
