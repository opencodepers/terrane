#!/usr/bin/env bash
# Measure the editor's offscreen preview path and the graph/brush CLI paths on
# the current machine. Software Vulkan (llvmpipe) is expected on the VM.
# Usage: scripts/bench-editor.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP="${TERRANE_APP_BIN:-$ROOT/target/release/terrane-app}"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-bench-editor.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

for f in "$APP" "$BIN"; do
  if [ ! -x "$f" ]; then
    echo "error: $f not found. Build it with: cargo build --release --locked" >&2
    exit 1
  fi
done

TIMEFORMAT='%3R s'

echo "== Editor preview (offscreen, 1440x900, 5 interactive frames) =="
"$APP" --bench-preview --width 1440 --height 900 --frames 5 --backend vulkan "$@"

echo
echo "== Offscreen editor snapshot 1440x900 =="
time "$APP" --snapshot "$WORK/editor.png" --width 1440 --height 900 --select op1 --tool raise --backend vulkan >/dev/null

echo "== Offscreen editor snapshot 960x640 =="
time "$APP" --snapshot "$WORK/editor-min.png" --width 960 --height 640 --select op1 --tool raise --backend vulkan >/dev/null

echo
echo "== Default demo graph (8 nodes, 512x512) via CLI =="
cat > "$WORK/graph.json" <<'JSON'
{
  "format": "terrane-graph",
  "version": 1,
  "nodes": [
    {"id": "gen1", "kind": {"type": "generator", "generator": {"type": "fbm", "seed": 7, "frequency": 2.6, "octaves": 8, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}}, "x": 16.0, "y": 12.0},
    {"id": "gen2", "kind": {"type": "generator", "generator": {"type": "ridged", "seed": 38, "frequency": 3.2, "octaves": 8, "lacunarity": 2.1, "gain": 0.52, "offset": 0.0}}, "x": 16.0, "y": 108.0},
    {"id": "op1", "kind": {"type": "operation", "op": {"op": "blend", "layer": {"kind": "constant", "value": 0.5}, "amount": 0.42}}, "x": 204.0, "y": 50.0},
    {"id": "op2", "kind": {"type": "operation", "op": {"op": "curve", "points": [[0.0, 0.0], [0.3, 0.24], [0.55, 0.58], [0.78, 0.86], [1.0, 1.0]]}}, "x": 204.0, "y": 162.0},
    {"id": "op3", "kind": {"type": "operation", "op": {"op": "autolevel", "low_percentile": 0.5, "high_percentile": 99.5}}, "x": 204.0, "y": 264.0},
    {"id": "ero1", "kind": {"type": "erosion", "params": {"droplets": 30000, "inertia": 0.08, "capacity": 2.5, "erosion_rate": 0.25, "deposition_rate": 0.3, "evaporation": 0.02, "gravity": 4.0, "min_slope": 0.001, "brush_radius": 2.0, "seed": 7, "max_steps": 64, "wave_size": 512}}, "x": 16.0, "y": 356.0},
    {"id": "thm1", "kind": {"type": "thermal", "params": {"talus_angle_deg": 34.0, "iterations": 12, "rate": 0.5}, "strata": 9}, "x": 16.0, "y": 452.0},
    {"id": "out1", "kind": {"type": "output"}, "x": 204.0, "y": 500.0}
  ],
  "connections": [
    {"from": {"node": "gen1", "port": "height"}, "to": {"node": "op1", "port": "height"}},
    {"from": {"node": "gen2", "port": "height"}, "to": {"node": "op1", "port": "layer"}},
    {"from": {"node": "op1", "port": "height"}, "to": {"node": "op2", "port": "height"}},
    {"from": {"node": "op2", "port": "height"}, "to": {"node": "op3", "port": "height"}},
    {"from": {"node": "op3", "port": "height"}, "to": {"node": "ero1", "port": "height"}},
    {"from": {"node": "ero1", "port": "height"}, "to": {"node": "thm1", "port": "height"}},
    {"from": {"node": "thm1", "port": "height"}, "to": {"node": "out1", "port": "height"}}
  ]
}
JSON
time "$BIN" graph run --file "$WORK/graph.json" --out "$WORK/alpine.terrane" --size 512 --name alpine --world-size 4096 --height-scale 1150 --sea-level 69 --seed 7 --json > "$WORK/graph-run.json"
time "$BIN" graph run --in "$WORK/alpine.terrane" --out "$WORK/alpine2.terrane" --json > "$WORK/graph-run2.json"

echo
echo "== Brush dab raise on 512x512 (radius 0.15, strength 0.2) =="
time "$BIN" brush --in "$WORK/alpine.terrane" --out "$WORK/brushed.terrane" --tool raise --x 0.5 --y 0.5 --radius 0.15 --strength 0.2 --json

echo
echo "== CLI graph run JSON =="
cat "$WORK/graph-run.json"
