# Plugins

Terrane 0.8.0 adds sandboxed WebAssembly plugin nodes. A plugin is a `.wasm`
(or `.wat`) module that transforms a heightfield in place. Plugins run inside
the pure-Rust [`wasmi`](https://crates.io/crates/wasmi) 0.46 interpreter, so
there is no JIT, no C toolchain and no platform-specific code, and the locked
offline build works on Linux, macOS and Windows.

## Sandbox and limits

- **No imports.** The module is instantiated with an empty linker. WASI,
  filesystem, network, clocks, randomness and host functions are not available.
  A module that declares any import is rejected at validation.
- **Memory limit: 64 MiB.** A `StoreLimits` cap traps any `memory.grow` beyond
  64 MiB.
- **Fuel limit: deterministic.** Each call gets
  `200,000 + 512 * width * height` fuel units, capped at `1,000,000,000`.
  Fuel is metered by `wasmi`, so the same module and input always consume the
  same fuel and an infinite loop traps instead of hanging.
- **Atomic failure.** A trap, a non-zero return status, a missing export, a
  bad ABI version or a non-finite output height rejects the run and leaves the
  heightfield unchanged. Errors are reported as `plugin rejected: ...`,
  `plugin trapped: ...`, `plugin returned error status N` or
  `plugin wrote a non-finite height ...`.
- **Determinism.** The plugin receives the seed and parameters explicitly; it
  has no clock or random source. The same input, parameters and seed give the
  same output.

Limits of the sandbox: `wasmi` is an interpreter with a memory and fuel cap,
not a formally verified isolation boundary. It is appropriate for trusted or
semi-trusted local plugins; do not run untrusted modules from strangers as a
security boundary. Fuel metering bounds CPU time but a plugin can still use
its full 64 MiB and the full fuel budget.

## ABI v1

A valid plugin module exports:

| Export | Signature | Meaning |
| --- | --- | --- |
| `memory` | memory | Linear memory; heights live here |
| `terrane_abi_version` | `() -> i32` | Must return `1` |
| `terrane_apply` | `(i32 width, i32 height, i64 seed, f32 strength, f32 frequency, f32 aux_a, f32 aux_b) -> i32` | Transform heights in place; return `0` on success |

The host writes `width * height` little-endian `f32` heights at memory offset
`0` (row-major, values in `0..=1`), calls `terrane_apply`, reads the same
region back and checks every value is finite. The plugin may grow memory up to
the limit. A non-zero return value is an error.

`PluginParams` are `seed` (u64), `strength`, `frequency`, `aux_a` and `aux_b`
(f32). Validation requires finite values, `strength` in `0..=100`, `frequency`
in `0..=1000` and `aux_a`/`aux_b` in `-1000..=1000`. Defaults: seed 1,
strength 1.0, frequency 0.05, aux 0.0.

## Example plugin

`examples/plugins/terrain_terrace.wat` is the readable source and
`examples/plugins/terrain_terrace.wasm` is the prebuilt 560-byte module. It
quantizes heights into terraces controlled by `strength`, `frequency`, `aux_a`
(step count) and `aux_b` (phase), with a small seed-driven offset.

Rebuild it with the `wat` crate:

```bash
cargo run -p terrane-core --example build_plugin -- \
  examples/plugins/terrain_terrace.wat examples/plugins/terrain_terrace.wasm
```

## CLI

```bash
terrane plugin list --dir examples/plugins --json
terrane plugin validate examples/plugins/terrain_terrace.wasm --json
terrane plugin run --plugin examples/plugins/terrain_terrace.wasm \
  --in alpine.terrane --out terraced.terrane \
  --strength 1.0 --frequency 0.05 --aux-a 6 --aux-b 0.02 --json
```

`plugin list` scans a folder for `.wasm` and `.wat` files and reports each
entry's validity, ABI version, size and error. `plugin validate` exits non-zero
for an invalid module. `plugin run` defaults `--seed` to the project metadata
seed and writes a normal `.terrane` v5 project.

## MCP

- `terrane_plugin_list` (`dir`, default `examples/plugins`)
- `terrane_plugin_validate` (`plugin`)
- `terrane_plugin_run` (`plugin`, `input`, `output`, optional `seed`,
  `strength`, `frequency`, `aux_a`, `aux_b`)

## Node graph

A plugin node has one `height` input and one `height` output. The plugin's
change (output minus input) is scaled by the optional `mask` input, so a mask
protects cells. The plugin path is resolved relative to the working directory
of the process.

```json
{
  "id": "plugin1",
  "kind": {
    "type": "plugin",
    "plugin": "examples/plugins/terrain_terrace.wasm",
    "params": {"seed": 3, "strength": 0.8, "frequency": 0.1, "aux_a": 6.0, "aux_b": 0.02}
  },
  "x": 200.0,
  "y": 0.0
}
```

The node is stored in the `.terrane` v5 graph header like any other node; the
format version does not change.

## Tests

`crates/terrane-core/tests/process_plugin.rs` covers the example plugin,
determinism, fuel reporting, hostile modules (imports, missing exports, wrong
ABI, infinite loop, memory growth, non-finite output, error status), plugin
nodes inside a graph and v5 save/load. CLI and MCP tests cover list, validate,
run and rejection of hostile modules.
