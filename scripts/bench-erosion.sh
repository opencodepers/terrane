#!/usr/bin/env bash
# Measure the six extended process operators (fluvial, coastal, wind, glacial,
# snow, debris) and the example WASM plugin on 1024x1024 and 2048x2048 fBm
# terrain. Wall clock from the shell; each row includes loading the input and
# saving the output with its four maps.
# Usage: scripts/bench-erosion.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
PLUGIN="$ROOT/examples/plugins/terrain_terrace.wasm"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-bench-erosion.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

if [ ! -x "$BIN" ]; then
  echo "error: $BIN not found. Build it with: cargo build --release --locked" >&2
  exit 1
fi
if [ ! -f "$PLUGIN" ]; then
  echo "error: $PLUGIN not found" >&2
  exit 1
fi

TIMEFORMAT='%3R s'

for size in 1024 2048; do
  echo "== Prepare ${size}x${size} fBm terrain =="
  "$BIN" gen --out "$WORK/base-$size.terrane" --generator fbm --frequency 2.6 --octaves 8 \
    --size "$size" --seed 7 --name bench --world-size 4096 --height-scale 1150 --sea-level 69 --json >/dev/null
  ls -l "$WORK/base-$size.terrane"

  echo
  echo "== Extended process operators ${size}x${size} (default parameters, seed 7) =="
  for op in fluvial coastal wind glacial snow debris; do
    echo "-- $op --"
    time "$BIN" process "$op" --in "$WORK/base-$size.terrane" --out "$WORK/$op-$size.terrane" \
      --seed 7 --json > "$WORK/$op-$size.json"
    grep -E '"(operator|eroded_cells|deposited_cells|total_erosion|total_deposition|elapsed_ms)"' "$WORK/$op-$size.json"
    ls -l "$WORK/$op-$size.terrane"
  done

  echo
  echo "== Example WASM plugin terrain_terrace ${size}x${size} =="
  time "$BIN" plugin run --plugin "$PLUGIN" --in "$WORK/base-$size.terrane" \
    --out "$WORK/plugin-$size.terrane" --seed 7 --strength 1.0 --frequency 0.05 \
    --aux-a 6 --aux-b 0.02 --json > "$WORK/plugin-$size.json"
  grep -E '"(plugin|width|height|fuel_used|fuel_limit|mean_abs_change|elapsed_ms)"' "$WORK/plugin-$size.json"
  ls -l "$WORK/plugin-$size.terrane"
  echo
done
