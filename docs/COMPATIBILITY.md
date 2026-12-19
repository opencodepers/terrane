# Compatibility and stability policy

This document states what Terrane guarantees between releases, starting with
0.8.0. It applies to the Rust crates, the `.terrane` file format, the CLI and
the MCP server.

## Versioning

Terrane uses Semantic Versioning (`MAJOR.MINOR.PATCH`) for the workspace and
all five crates (`terrane-core`, `terrane-render`, `terrane-cli`,
`terrane-mcp`, `terrane-app`). All crates share one version and are released
together.

- **0.x releases (current):** minor versions may add features and may make
  breaking changes to Rust APIs when needed, but every breaking change is
  listed in `docs/CHANGELOG.md` with the reason and migration. Patch releases
  fix bugs and do not break documented behavior.
- **1.0.0 and later:** the public Rust API of `terrane-core` follows semver.
  Breaking changes require a major version. Additive changes (new types,
  functions, enum variants on non-exhaustive enums, new CLI flags, new MCP
  tools) are minor versions.

## Stability markers on public APIs

Public items in `terrane-core` fall into three groups:

- **Stable:** the `.terrane` format reader/writer (`format`), heightfield and
  metadata types, generators and operations, erosion and process operators,
  node graph schema, interchange writers, tile functions and the plugin ABI.
  These follow the rules above.
- **Stable with additive growth:** enums that may gain variants in a minor
  release (`NodeKind`, `ProcessParams`, `Op`, `Generator`, `MapKind`,
  `RasterFormat`). Downstream code should include a wildcard arm. Adding a
  variant is not treated as a breaking change before 1.0.0.
- **Internal / not yet stable:** modules marked `#[doc(hidden)]`, test helpers
  and the exact JSON field layout of diagnostic reports beyond the fields
  documented in `docs/SPEC.md`, `docs/CLI.md` and `docs/MCP.md`.

The CLI text output and the MCP JSON payloads are intended for humans and
tools. Documented fields are kept; new fields may be added in minor releases.
Consumers should ignore unknown fields.

## `.terrane` format compatibility promise

- The current format is **v5**. Terrane 0.8.0 reads v1, v2, v3, v4 and v5 and
  writes v5. The v5 payload (height, four erosion maps, masks, splat,
  textures, albedo, rivers, roads, objects and the optional graph header) is
  unchanged from 0.7.0.
- Any future format change (for example the planned v2 stable format at
  v1.0.0) must keep reading every older version and document the migration.
  A file written by an older Terrane must never fail to load in a newer
  Terrane.
- A file written by a newer Terrane may be rejected by an older Terrane with a
  clear "unknown version" error; older builds are not expected to read newer
  formats.
- The new process operators and plugin nodes add no payload channels. They
  store their parameters in the existing graph header, so v5 files remain
  readable by 0.7.0 as long as they do not contain the new node kinds (0.7.0
  rejects unknown graph node types with a clear error).
- Tile sets use a separate `terrane-tiles` v1 manifest, not a project format
  change.

## CLI backward compatibility

- Existing top-level commands and flags keep their names and meanings within a
  minor series. New commands (`process`, `plugin`) and new flags are additive.
- Removing or renaming a command or flag, or changing the meaning of an
  existing flag, requires a minor release before 1.0.0 and a major release
  after 1.0.0, and is listed in the changelog.
- Human-readable output may change wording; `--json` output keeps documented
  fields and may add fields.
- Exit codes: 0 on success, non-zero on error. Invalid input prints a clear
  message to stderr.

## MCP backward compatibility

- Existing tool names, required arguments and documented result fields are
  kept within a minor series. New tools and new optional arguments are
  additive (0.8.0 adds 4 tools, 46 total).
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
- Pre-1.0 Rust API breaks are possible in minor releases; they are always
  documented in the changelog.
