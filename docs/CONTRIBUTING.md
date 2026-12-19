# Contributing

Thanks for helping Terrane. This page covers the build, the checks that must
pass and the style rules.

## Toolchain

Rust **1.88.0** is pinned in `rust-toolchain.toml`. Install it with
[rustup](https://rustup.rs), then `rustup component add rustfmt clippy`.
Dependencies are pinned in `Cargo.lock`; always pass `--locked` and do not
upgrade crates in a feature pull request.

## Build and run

```bash
cargo build --release --locked
./target/release/terrane --version
./target/release/terrane-app --version
./target/release/terrane new --preset alpine --size 256 --out /tmp/demo.terrane
./target/release/terrane render --in /tmp/demo.terrane --out /tmp/demo.png
# Editor: run with a display, or render the UI offscreen with llvmpipe
./target/release/terrane-app --open /tmp/demo.terrane
./target/release/terrane-app --snapshot /tmp/editor.png --width 1440 --height 900 --backend vulkan
```

### Headless rendering on Linux

`terrane render` uses wgpu. On a machine with no display, install a Vulkan
software driver (Mesa lavapipe, package `mesa-vulkan-drivers` on Debian and
Ubuntu). The renderer picks Vulkan first automatically.

```bash
sudo apt-get install -y mesa-vulkan-drivers libvulkan1
```

For local tests on a machine with lavapipe installed somewhere unusual, point
Vulkan at the ICD, for example:

```bash
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json
```

GPU render tests skip when no Vulkan adapter is found, so core and CLI work on
any machine. Set `TERRANE_TEST_GPU=1` to make a missing adapter a failure; CI
does this. The editor's own unit tests (project, graph edits, undo/redo, brush,
layout, font) need no display. The windowed smoke (`terrane-app --smoke`) needs
an X server; CI runs it under `xvfb-run`. To try it locally:

```bash
sudo apt-get install -y xvfb
VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json \
  xvfb-run -a ./target/release/terrane-app --smoke --frames 3 --backend vulkan
```

## Checks before you open a pull request

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

With a Vulkan driver present, also run the headless render tests:

```bash
TERRANE_TEST_GPU=1 cargo test -p terrane-render --locked
```

CI runs exactly these checks plus a headless render smoke test and a windowed
editor smoke test under Xvfb on `ubuntu-24.04`.

## Style

- Rust 2021 edition, `rustfmt` default formatting, `clippy -D warnings` clean
  for all targets including tests.
- Public items have short doc comments. Errors are plain sentences that say
  what was wrong and how to fix it.
- Algorithms that run in parallel must write disjoint cells or apply results in
  a fixed order, so output does not depend on thread count. Add a determinism
  test when you add such an algorithm.
- No panics on bad user input. Validate parameters (`validate()` methods,
  `TerraneError::Invalid`) and test the error path.
- No network calls by default, no telemetry, no global mutable state. The only
  network code is the explicit loopback-only model client in
  `terrane-core::prompt`; never add default endpoints, environment-variable
  model settings or API keys.
- Keep crate boundaries: data and CPU algorithms in `terrane-core`, GPU and
  shaders in `terrane-render`, command wiring in `terrane-cli`, MCP tool
  schemas and dispatch in `terrane-mcp`, and window/UI, editor state and
  immediate-mode drawing in `terrane-app`. `terrane-app` depends on core and
  render only; do not put UI logic in them. Graph evaluation must go through
  `terrane-core::graph` so the editor, CLI and MCP stay bit-for-bit identical.

## Tests (351 tests in 1.0.0)

- Core tests live in `crates/terrane-core/tests/` and cover heightfields,
  file format v1 to v6 corruption, schema v2 strict validation, additive-field
  preservation, v1-v5 fixture loading/migration and project round trips, Tile
  node graph evaluation, texture import
  and sampling, albedo layers and blend modes, material channels and
  deterministic bake, river and road carving, mesh objects and scene export,
  generator and
  process and plugin operators (determinism, masks, mass conservation,
  monotonic snow, hostile plugin rejection, plugin graph round trips),
  operation rules, erosion determinism across thread counts, thermal erosion
  and hardness, map sanity, mesh geometry, node graph validation/evaluation,
  brush tools, every mask generator and operation, mask inputs on generator,
  operation, hydraulic and thermal erosion, splat normalization and 8-bit PNG
  export, prompt preset graphs, offline keyword mapping, plan validation and
  apply determinism, model reply parsing against a mock loopback server and
  loopback-only endpoint validation, v2 to v3, v3 to v4, v4 to v5 and v5 to
  schema v2 round trips.
- CLI tests in `crates/terrane-cli/tests/cli.rs` run the built binary end to end.
- MCP tests in `crates/terrane-mcp/tests/protocol.rs` start the server and send
  JSON-RPC lines.
- Render tests in `crates/terrane-render/tests/render.rs` check options,
  backend selection and PNG output when a Vulkan adapter is present.
- Editor tests live in `crates/terrane-app/src/editor.rs` and `main.rs`
  (headless state: graph edits, undo/redo, brush, mask and splat editing,
  colour and texture layers with undo, river and road tools, objects panel,
  River/Road/Objects views, masked erosion, Prompt panel propose/accept/edit/
  reject with undo/redo, prompt snapshot flags, project schema v2 save/reopen,
  full palette/parameter rows, undo memory budget, headless OBJ export and
  editor render, layout and font) and run with plain `cargo test --workspace`.
- Add a test for every new behavior and every fixed bug. Keep tests fast; use
  small grids (64, 96, 128) except where resolution is the point.

## Documentation and benchmarks

- Document new commands, flags, tools and file fields in `docs/CLI.md`,
  `docs/MCP.md`, `docs/SPEC.md` and (for project header fields)
  `docs/FORMAT.md`. Update `packaging/` with `scripts/update-packaging.sh`
  after a release publishes new archives.
- Add user-visible changes to `docs/CHANGELOG.md` under an `Unreleased` heading.
  Release notes are extracted from that file by the release workflow, so keep
  the `## [version]` section readable on its own.
- Performance claims need a measurement. Add or update a script in `scripts/`
  (`bench-masks.sh` covers mask generators, ops, masked erosion, splat export
  and editor mask/splat painting; `bench-prompt.sh` covers offline proposal,
  offline apply and the mock local-model path) and record the number with the machine name
  in `docs/PERFORMANCE.md`. Do not write a time you did not measure.

## License

By contributing you agree that your contributions are licensed under the MIT
license in `LICENSE`.
