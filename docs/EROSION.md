# Erosion and surface processes

Terrane has two original erosion operators and six extended deterministic
process operators. All eight run in `terrane-core` on the CPU, take a seed, are
available in the node graph, the `.terrane` project, the CLI, batch jobs and
MCP, and write their fields into the four existing maps (`erosion`,
`deposition`, `flow`, `wetness`) so the `.terrane` v5 payload does not change.

Every operator validates its parameters and an optional mask (a stored mask
layer or a grayscale PNG in the CLI/MCP). A mask value of 0 protects a cell and
1 applies the full process. All operators are deterministic for a given input,
parameter set and seed, independent of thread count. Since 1.1.0 the mask is
honoured at the receiving cell as well: deposition, till, snow and debris that
would land on a protected cell is scaled to zero (debris passes through), so a
fully protected cell's height never changes.

## Protecting roads, rivers and pads (1.1.0, extended in 1.3.0)

Carved rivers and roads resist later erosion through a `protect` corridor mask
built from the stored path geometry. Since 1.3.0 the erosion protection mask
also covers flat pads (`pads` header field), the stored mask named `protect`
(hand-painted in the editor Protect tool or `terrane mask paint`), and river
corridors use the maximum river width including `width_profile`. Carving uses a
separate protection mask that covers pads, the painted `protect` mask and the
opposite carved feature type (roads when carving rivers, rivers when carving
roads) and never the feature being carved; `--no-protect` disables it.

- **River corridor**: half the river `width` (or profile maximum) plus
  `bank_falloff`, with the same polyline distance used by carving. Disabled
  rivers are skipped.
- **Road corridor**: half the road `width` plus `shoulder`, using the road
  centreline. Disabled roads are skipped.
- **Flat pads**: the pad radius plus `falloff_m`. Pad flattening happens when
  `terrane pad add` or the editor Add pad action runs; the pad is then
  protected.
- **Painted mask**: the stored mask layer named `protect` (0..1 per cell).
- **Margin and feather**: `margin_m` (default 0) widens every corridor and
  `feather_m` (default 12 m) sets the distance over which the mask fades from 1
  at the corridor edge to 0. The mask is 1 in the core, smoothsteps in the
  feather band, and 0 outside; with the default margin and feather the corridor
  core is fully protected and the transition is soft.
- **Combining with a mask**: when an explicit mask is also given, the effective
  mask is `base * (1 - protect)`, so the carved corridor is removed from the
  allowed-erosion area.

Usage:

```bash
# Build and store the mask, or use --protect directly
terrane mask generate --in road.terrane --name guard --kind protect --margin-m 2 --feather-m 12 --json
terrane erode --in road.terrane --out road.terrane --droplets 150000 --protect --json
terrane thermal --in road.terrane --out road.terrane --iterations 40 --protect --json
terrane process fluvial --in road.terrane --out road.terrane --protect --protect-margin-m 2 --json
```

`--protect-margin-m` and `--protect-feather-m` apply to `erode`, `thermal` and
all six `process` operators; `--protect` requires at least one enabled stored
river, road, pad or `protect` mask and fails with a clear message otherwise. `protect` is also a
mask generator kind (CLI, MCP, graph node) with `margin_m` and `feather_m`.
MCP tools accept `protect`, `protect_margin_m` and `protect_feather_m` on
`terrane_erode`, `terrane_thermal` and `terrane_process`. In the editor the
`Protect roads/rivers` action in the Masks panel creates a protect mask from
the stored paths. Protected cells keep their exact heights through hydraulic,
thermal and all six process operators, while unprotected cells still erode;
this is covered by `crates/terrane-core/tests/protect.rs`, CLI, MCP and editor
tests.

## Original operators

- **Hydraulic erosion** (`terrane erode`, MCP `terrane_erode`, graph node
  `erosion`): particle droplets that carry sediment downhill, deposit on low
  slopes and fill pits. Parameters include droplets, max steps, inertia,
  capacity, erosion and deposition rates, evaporation and gravity.
- **Thermal erosion** (`terrane thermal`, MCP `terrane_thermal`, graph node
  `thermal`): talus relaxation with optional procedural strata hardness and
  iterations.

## Extended process operators (0.8.0)

CLI: `terrane process <operator> --in IN --out OUT [--mask MASK] [--seed N]
[--json]` plus operator flags. MCP: `terrane_process` with `operator` and the
same parameter names. Graph node: `{"type": "process", "params": {"operator":
"...", ...}}`. All parameters have defaults; `--seed` defaults to the project
metadata seed.

### Fluvial (`fluvial`)

Stream-power erosion with channelized flow, different from the droplet
hydraulic operator:

1. Priority-flood depression filling gives every cell an outlet.
2. D8 receivers route flow downhill; flow accumulation sums upstream area.
3. Stream power `K * A^m * S^n * dt` incises cells, capped by `max_incision`.
4. A fraction (`deposition_rate`) of detached material is redeposited on low
   slopes.

Parameters: `iterations` (16), `precipitation` (1.0), `erodibility` (0.04),
`m` (0.5), `n` (1.0), `dt` (1.0), `deposition_rate` (0.25), `max_incision`
(0.02), `seed`.

Limits: D8 flow has eight directions, so channels follow grid directions; the
depression fill is a single priority-flood pass per iteration, not a full
sub-grid hydraulic solver.

### Coastal / wave (`coastal`)

Waves travel along `wave_azimuth_deg` toward the coast:

1. Fetch is measured upwind across water cells below `sea_level`.
2. Wave energy grows with fetch and `wave_height_m`, then shoals in shallow
   water.
3. Energy attacks land cells within wave reach, capped by `max_erosion`.
4. Detached material is deposited on adjacent lower or submerged cells.

Parameters: `iterations` (12), `sea_level` (0.35 normalized grid height),
`wave_azimuth_deg` (270), `wave_height_m` (4.0), `wave_power` (0.6),
`max_erosion` (0.02), `seed`.

Limits: one wave direction per run (run again with another azimuth for a wave
climate); no refraction, diffraction or longshore drift solver.

### Wind / aeolian (`wind`)

1. Upwind exposure along `wind_azimuth_deg` sets entrainment on exposed cells.
2. Entrained material saltates downwind by `saltation_length` cells using
   bilinear distribution.
3. Deposition occurs where transport capacity drops.

Parameters: `iterations` (16), `wind_azimuth_deg` (270), `strength` (0.35),
`saltation_length` (2.5 cells), `max_erosion` (0.015), `seed`.

Limits: one wind direction per run; no grain-size classes or vegetation.

### Glacial (`glacial`)

1. Ice accumulates above `snowline` and routes downhill by D8 ice discharge.
2. Abrasion (`abrasion_rate`) and plucking (`plucking_rate`) erode bedrock in
   proportion to ice discharge and slope, capped by `max_erosion`.
3. Sediment is routed with the ice and deposited at the terminus.

Parameters: `iterations` (16), `snowline` (0.5), `accumulation_rate` (0.12),
`abrasion_rate` (0.5), `plucking_rate` (0.25), `max_erosion` (0.02), `seed`.

Limits: no ice thickness or basal sliding model; the glacier is a discharge
field, not a full ice-sheet simulation.

### Snow accumulation (`snow`)

1. Snowfall adds snow depth above `snowline`.
2. Wind (`wind_azimuth_deg`, `wind_strength`) scours and redistributes snow on
   exposed cells.
3. Avalanche relaxation moves snow down slopes steeper than
   `avalanche_angle_deg`.
4. Snow depth is added to the heightfield, so heights never decrease.

Parameters: `iterations` (10), `snowline` (0.45), `snowfall` (0.02),
`wind_azimuth_deg` (270), `wind_strength` (0.2), `avalanche_angle_deg` (38),
`seed`.

Limits: snow is a depth added to heights, not a separate material layer; wind
and avalanches can move snow below the snowline.

### Debris flow (`debris`)

1. Cells steeper than `initiation_angle_deg` entrain material, capped by
   `max_entrainment`.
2. Material moves downslope at `flow_rate`; `yield_strength` raises the
   effective stopping angle above `deposition_angle_deg`.
3. Material deposits on slopes below the stopping angle or at
   `deposition_rate` above it.

Parameters: `iterations` (16), `initiation_angle_deg` (32),
`deposition_angle_deg` (12), `yield_strength` (0.3), `flow_rate` (0.35),
`entrainment` (0.6), `deposition_rate` (0.35), `max_entrainment` (0.02),
`seed`.

Limits: a depth-averaged single-phase flow, not a two-phase mud/debris model;
no channel confinement beyond the grid slope.

## Invariants tested

`crates/terrane-core/tests/process_plugin.rs` checks determinism, seed
sensitivity, mask protection, parameter validation, mass conservation for
coastal, wind, glacial and debris flow, monotonic non-decreasing heights for
snow, and v5 project and graph round trips for all six operators.
`crates/terrane-core/tests/protect.rs` checks the protect corridor geometry,
feather, margin, disabled paths, mask combination, graph context evaluation,
and that zero-mask cells stay unchanged in hydraulic, thermal and all six
process operators. CLI and MCP tests run every operator end to end and check
byte-identical output for the same seed, plus `--protect` flows.

## Benchmarks

`scripts/bench-erosion.sh` measures all six operators on 1024x1024 and
2048x2048 fBm terrain with the release binary. It is wired into
`scripts/bench-all.sh`; measured numbers are in [PERFORMANCE.md](PERFORMANCE.md).
