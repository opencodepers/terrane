#!/usr/bin/env bash
# Public hardware GPU performance suite for Terrane.
#
# Runs the key workloads (erosion ops, node graph evaluation, a render and a
# tile render farm) with whatever graphics adapter the machine has, records the
# adapter name and driver reported by wgpu, and prints a markdown table.
#
# Usage:
#   scripts/bench-gpu.sh [--size N] [--out FILE]
# Environment:
#   TERRANE_BIN      path to the terrane binary (default target/release/terrane)
#   TERRANE_GPU_SIZE grid size for erosion/graph rows (default 1024)
#   KEEP=1           keep the temporary folder (prints its path)
#
# The render rows are the only GPU rows: erosion, thermal, process and graph
# evaluation are CPU workloads. Run this on your own machine to publish real
# hardware numbers; the Terrane repository does not invent GPU results.
set -euo pipefail
export LC_ALL=C

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
SIZE="${TERRANE_GPU_SIZE:-1024}"
OUT=""
while [ $# -gt 0 ]; do
  case "$1" in
    --size) SIZE="${2:?--size needs a number}"; shift 2 ;;
    --out) OUT="${2:?--out needs a path}"; shift 2 ;;
    -h|--help) sed -n '2,18p' "$0"; exit 0 ;;
    *) echo "error: unknown argument '$1'" >&2; exit 2 ;;
  esac
done
if [ ! -x "$BIN" ]; then
  echo "error: $BIN not found; build it with: cargo build --release --locked -p terrane-cli" >&2
  exit 1
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-gpu-bench.XXXXXX")"
cleanup() {
  if [ "${KEEP:-0}" = "1" ]; then
    echo "work folder kept: $WORK"
  else
    rm -rf "$WORK"
  fi
}
trap cleanup EXIT

json_num() { grep -m1 "\"$2\"" "$1" | sed -E 's/.*: *(-?[0-9.eE+]+).*/\1/'; }
json_str() { grep -m1 "\"$2\"" "$1" | sed -E 's/.*: *"([^"]*)".*/\1/'; }
ms() { awk -v v="$1" 'BEGIN { if (v == "") v = 0; printf "%.1f ms", v }'; }
row() { REPORT="${REPORT}| $1 | $2 | $3 | $4 |"$'\n'; }

echo "Terrane GPU benchmark suite"
echo "binary: $("$BIN" --version)"
echo "workload size: ${SIZE}x${SIZE}"

OS="$(uname -srm 2>/dev/null || echo unknown)"
CPU="$( (grep -m1 'model name' /proc/cpuinfo 2>/dev/null | cut -d: -f2- | sed 's/^ *//') || sysctl -n machdep.cpu.brand_string 2>/dev/null || echo unknown)"
RAM="$( (awk '/MemTotal/ {printf "%.1f GiB", $2/1048576}' /proc/meminfo 2>/dev/null) || echo unknown)"

# Base terrain and a tiny probe render to record the wgpu adapter and driver.
"$BIN" gen --out "$WORK/base.terrane" --generator fbm --frequency 2.4 --octaves 6 \
  --size "$SIZE" --seed 7 --name gpu-suite --world-size 4096 --height-scale 1150 --json >/dev/null
"$BIN" render --in "$WORK/base.terrane" --out "$WORK/probe.png" --width 64 --height 64 --json > "$WORK/probe.json"
ADAPTER="$(json_str "$WORK/probe.json" adapter)"
BACKEND="$(json_str "$WORK/probe.json" backend)"
DRIVER="$(json_str "$WORK/probe.json" driver)"
DRIVER_INFO="$(json_str "$WORK/probe.json" driver_info)"
GPU_NOTE="$ADAPTER [$BACKEND], driver $DRIVER $DRIVER_INFO"

REPORT=""
row "Host" "-" "-" "OS: $OS; CPU: $CPU; RAM: $RAM"
row "Graphics adapter" "-" "-" "$GPU_NOTE"

# 1. Erosion operations (CPU).
"$BIN" erode --in "$WORK/base.terrane" --out "$WORK/eroded.terrane" --preset alpine --seed 7 --json > "$WORK/erode.json"
row "Hydraulic erosion (preset alpine)" "${SIZE}x${SIZE}" "$(ms "$(json_num "$WORK/erode.json" elapsed_ms)")" "CPU; load + save included"

"$BIN" thermal --in "$WORK/eroded.terrane" --out "$WORK/thermal.terrane" \
  --talus 35 --iterations 40 --strata 9 --json > "$WORK/thermal.json"
row "Thermal erosion (40 iterations, strata 9)" "${SIZE}x${SIZE}" "$(ms "$(json_num "$WORK/thermal.json" elapsed_ms)")" "CPU; load + save included"

"$BIN" process fluvial --in "$WORK/thermal.terrane" --out "$WORK/fluvial.terrane" \
  --iterations 16 --seed 7 --json > "$WORK/fluvial.json"
row "Process: fluvial erosion (16 iterations)" "${SIZE}x${SIZE}" "$(ms "$(json_num "$WORK/fluvial.json" elapsed_ms)")" "CPU; load + save included"

"$BIN" process debris --in "$WORK/fluvial.terrane" --out "$WORK/debris.terrane" \
  --iterations 8 --seed 7 --json > "$WORK/debris.json"
row "Process: debris flow (8 iterations)" "${SIZE}x${SIZE}" "$(ms "$(json_num "$WORK/debris.json" elapsed_ms)")" "CPU; load + save included"

# 2. Node graph evaluation (CPU).
cat > "$WORK/graph.json" <<EOF
{
  "format": "terrane-graph",
  "version": 1,
  "nodes": [
    {"id": "gen1", "kind": {"type": "generator", "generator": {"type": "fbm", "seed": 7, "frequency": 2.4, "octaves": 7, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}}, "x": 16.0, "y": 12.0},
    {"id": "ero1", "kind": {"type": "erosion", "params": {"droplets": 20000, "inertia": 0.08, "capacity": 2.5, "erosion_rate": 0.25, "deposition_rate": 0.3, "evaporation": 0.02, "gravity": 4.0, "min_slope": 0.001, "brush_radius": 2.0, "seed": 7, "max_steps": 64, "wave_size": 512}}, "x": 204.0, "y": 12.0},
    {"id": "proc1", "kind": {"type": "process", "params": {"operator": "fluvial", "iterations": 6, "precipitation": 1.0, "erodibility": 0.04, "m": 0.5, "n": 1.0, "dt": 1.0, "deposition_rate": 0.25, "max_incision": 0.02, "seed": 7}}, "x": 392.0, "y": 12.0},
    {"id": "thm1", "kind": {"type": "thermal", "params": {"talus_angle_deg": 34.0, "iterations": 8, "rate": 0.5}, "strata": 9}, "x": 580.0, "y": 12.0},
    {"id": "out1", "kind": {"type": "output"}, "x": 768.0, "y": 12.0}
  ],
  "connections": [
    {"from": {"node": "gen1", "port": "height"}, "to": {"node": "ero1", "port": "height"}},
    {"from": {"node": "ero1", "port": "height"}, "to": {"node": "proc1", "port": "height"}},
    {"from": {"node": "proc1", "port": "height"}, "to": {"node": "thm1", "port": "height"}},
    {"from": {"node": "thm1", "port": "height"}, "to": {"node": "out1", "port": "height"}}
  ]
}
EOF
"$BIN" graph run --file "$WORK/graph.json" --out "$WORK/graph.terrane" --size "$SIZE" \
  --name gpu-graph --world-size 4096 --height-scale 1150 --seed 7 --json > "$WORK/graph-run.json"
row "Node graph evaluation (fBm -> hydraulic -> fluvial -> thermal)" "${SIZE}x${SIZE}" "$(ms "$(json_num "$WORK/graph-run.json" elapsed_ms)")" "CPU; 5 nodes; includes save"

# 3. Offscreen render (GPU/wgpu).
"$BIN" render --in "$WORK/fluvial.terrane" --out "$WORK/render.png" --mode colour \
  --width 1280 --height 800 --azimuth 205 --elevation 28 --zoom 1.05 \
  --sun-azimuth 295 --sun-altitude 26 --json > "$WORK/render.json"
R_ADAPTER="$(json_str "$WORK/render.json" adapter)"
R_BACKEND="$(json_str "$WORK/render.json" backend)"
R_DRIVER="$(json_str "$WORK/render.json" driver)"
row "Offscreen render (colour, 1280x800)" "1280x800" "$(ms "$(json_num "$WORK/render.json" elapsed_ms)")" "wgpu: $R_ADAPTER [$R_BACKEND], driver $R_DRIVER"

# 4. Tile render farm (GPU/wgpu): 2x2 tiles of 512, rendered at 720x450 each.
"$BIN" tile build --out-dir "$WORK/tiles" --cols 2 --rows 2 --tile-size 512 \
  --generator fbm --seed 7 --name gpu-tiles --world-size 4096 --height-scale 1150 --json > "$WORK/tile-build.json"
"$BIN" tile render --in-dir "$WORK/tiles" --out-dir "$WORK/farm" --width 720 --height 450 \
  --jobs 2 --mode colour --json > "$WORK/tile-render.json"
row "Tile render farm (2x2 tiles, 720x450, 2 jobs)" "2x2 tiles" "$(ms "$(json_num "$WORK/tile-render.json" elapsed_ms)")" "wgpu: $(json_str "$WORK/tile-render.json" adapter) [$(json_str "$WORK/tile-render.json" backend)]; $(json_num "$WORK/tile-render.json" rendered) tiles rendered"

echo
echo "| Workload | Grid / output | Time | Adapter / notes |"
echo "| --- | --- | --- | --- |"
printf "%s" "$REPORT"
echo
echo "Timing notes: erosion, process and graph rows use the binary's own elapsed_ms (load + compute + save)."
echo "Render and tile farm rows use the wgpu elapsed_ms reported by terrane. These are single runs, not averages."
echo "If the adapter above is llvmpipe/lavapipe or another software rasteriser, these are CPU numbers, not hardware GPU results."

if [ -n "$OUT" ]; then
  {
    echo "# Terrane GPU benchmark output"
    echo
    echo "| Workload | Grid / output | Time | Adapter / notes |"
    echo "| --- | --- | --- | --- |"
    printf "%s" "$REPORT"
    echo
  } > "$OUT"
  echo "saved table to $OUT"
fi
