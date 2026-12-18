#!/usr/bin/env bash
# Mask, splat and masked-erosion benchmarks on the current machine.
# Usage: scripts/bench-masks.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
APP="${TERRANE_APP_BIN:-$ROOT/target/release/terrane-app}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-bench-masks.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

for f in "$BIN" "$APP"; do
  if [ ! -x "$f" ]; then
    echo "error: $f not found. Build it with: cargo build --release --locked" >&2
    exit 1
  fi
done

now_ms() { date +%s%N; }
report() {
  local label="$1" start="$2" end="$3"
  local ms=$(( (end - start) / 1000000 ))
  printf "%-52s %8d ms\n" "$label" "$ms"
}
json_ms() {
  sed -n 's/.*"elapsed_ms": \([0-9.]*\).*/\1/p' | head -1
}

echo "Terrane mask and splat benchmarks"
echo "Binary: $($BIN --version)"
echo "Host:   $(hostname)"
echo "CPU:    $(lscpu | awk -F: '/^Model name/{gsub(/^ +/,"",$2); print $2}') ($(nproc) online CPUs)"
echo "RAM:    $(free -h | awk '/^Mem:/{print $2}')"
echo "Kernel: $(uname -srm)"
echo

echo "== Prepare 1024x1024 terrain with erosion maps =="
"$BIN" gen --out "$WORK/base.terrane" --generator fbm --size 1024 --seed 7 --frequency 3 --octaves 8 --json >/dev/null
t0=$(now_ms); "$BIN" erode --in "$WORK/base.terrane" --out "$WORK/eroded.terrane" --droplets 150000 --seed 3 --json >/dev/null; t1=$(now_ms)
report "hydraulic erosion 1024x1024, 150000 droplets" "$t0" "$t1"
cp "$WORK/eroded.terrane" "$WORK/masks.terrane"

echo
echo "== Mask generators (1024x1024, each saves the project) =="
for kind in slope height curvature flow wetness noise; do
  t0=$(now_ms)
  extra=()
  case "$kind" in
    slope) extra=(--min-deg 0 --max-deg 60) ;;
    height) extra=(--low 0.2 --high 0.8) ;;
    curvature) extra=(--strength 8.0) ;;
    wetness) extra=(--radius 3) ;;
    noise) extra=(--seed 5 --frequency 4 --octaves 5) ;;
  esac
  "$BIN" mask generate --in "$WORK/masks.terrane" --out "$WORK/masks.terrane" --name "m_$kind" --kind "$kind" "${extra[@]}" --json > "$WORK/gen-$kind.json"
  t1=$(now_ms)
  report "mask generate $kind" "$t0" "$t1"
done
t0=$(now_ms)
"$BIN" mask paint --in "$WORK/masks.terrane" --out "$WORK/masks.terrane" --name painted --x 0.5 --y 0.5 --radius 0.2 --strength 0.8 --json >/dev/null
t1=$(now_ms)
report "mask paint one dab 1024x1024" "$t0" "$t1"
t0=$(now_ms)
"$BIN" mask generate --in "$WORK/masks.terrane" --out "$WORK/masks.terrane" --name m_painted --kind painted --painted painted --json > "$WORK/gen-painted.json"
t1=$(now_ms)
report "mask generate painted (copy stored layer)" "$t0" "$t1"

echo
echo "== Mask operations (1024x1024, each saves the project) =="
run_op() {
  local label="$1"; shift
  local t0=$(now_ms)
  "$BIN" mask op --in "$WORK/masks.terrane" --out "$WORK/masks.terrane" "$@" --json > "$WORK/op.json"
  local t1=$(now_ms)
  report "$label" "$t0" "$t1"
}
run_op "mask op combine multiply (slope x noise)" --name combined --op combine --a m_slope --b m_noise --mode multiply --amount 1.0
run_op "mask op invert (slope)" --name inverted --op invert --a m_slope
run_op "mask op blur radius 3 (flow)" --name blurred --op blur --a m_flow --radius 3
run_op "mask op erode radius 2 (noise)" --name eroded --op erode --a m_noise --radius 2
run_op "mask op dilate radius 2 (noise)" --name dilated --op dilate --a m_noise --radius 2
run_op "mask op levels (height)" --name leveled --op levels --a m_height --in-low 0.1 --in-high 0.9 --gamma 1.2 --out-low 0.0 --out-high 1.0
t0=$(now_ms); "$BIN" mask export --in "$WORK/masks.terrane" --name m_flow --out "$WORK/mask-flow.png" --json >/dev/null; t1=$(now_ms)
report "mask export flow 1024x1024 PNG8" "$t0" "$t1"

echo
echo "== Masked erosion (1024x1024, 150000 droplets / 40 iterations) =="
cp "$WORK/eroded.terrane" "$WORK/ero-masked.terrane"
"$BIN" mask generate --in "$WORK/ero-masked.terrane" --name ero_mask --kind height --low 0.35 --high 0.75 --json >/dev/null
t0=$(now_ms); "$BIN" erode --in "$WORK/ero-masked.terrane" --out "$WORK/ero-masked.terrane" --droplets 150000 --seed 3 --mask ero_mask --json > "$WORK/erode-masked.json"; t1=$(now_ms)
report "hydraulic erosion with height mask (150k droplets)" "$t0" "$t1"
cp "$WORK/eroded.terrane" "$WORK/thm-masked.terrane"
"$BIN" mask generate --in "$WORK/thm-masked.terrane" --name thm_mask --kind noise --seed 9 --frequency 3 --octaves 4 --json >/dev/null
t0=$(now_ms); "$BIN" thermal --in "$WORK/thm-masked.terrane" --out "$WORK/thm-masked.terrane" --talus 35 --iterations 40 --strata 9 --mask thm_mask --json > "$WORK/thermal-masked.json"; t1=$(now_ms)
report "thermal erosion with noise mask (40 iterations)" "$t0" "$t1"
echo "  hydraulic masked report: $(cat "$WORK/erode-masked.json")"
echo "  thermal masked report:   $(cat "$WORK/thermal-masked.json")"

echo
echo "== Splat assign and export =="
"$BIN" mask generate --in "$WORK/masks.terrane" --name snowline --kind height --low 0.62 --high 0.85 --json >/dev/null
t0=$(now_ms); "$BIN" splat assign --in "$WORK/masks.terrane" --material grass --weight 1.0 --json >/dev/null; t1=$(now_ms)
report "splat assign grass (constant)" "$t0" "$t1"
t0=$(now_ms); "$BIN" splat assign --in "$WORK/masks.terrane" --material rock --mask m_slope --weight 0.9 --json >/dev/null; t1=$(now_ms)
report "splat assign rock from slope mask" "$t0" "$t1"
t0=$(now_ms); "$BIN" splat assign --in "$WORK/masks.terrane" --material snow --mask snowline --weight 1.0 --json >/dev/null; t1=$(now_ms)
report "splat assign snow from height mask" "$t0" "$t1"
t0=$(now_ms); "$BIN" splat export --in "$WORK/masks.terrane" --out-dir "$WORK/splat" --prefix splat --json > "$WORK/splat-export.json"; t1=$(now_ms)
report "splat export 3 planes + preview 1024x1024 PNG8" "$t0" "$t1"
echo "  splat export files: $(sed -n 's/.*"files": \[\(.*\)\],.*/\1/p' "$WORK/splat-export.json" | head -1)"
ls -la "$WORK/splat" | awk 'NR>1 {print "  "$9": "$5" bytes"}'

echo
echo "== Editor mask and splat painting (llvmpipe, 1440x900) =="
"$APP" --bench-preview --width 1440 --height 900 --frames 5 --backend vulkan | tee "$WORK/editor-bench.txt"
grep -E 'mask_paint|splat_paint|graph_eval|avg_frame|refine' "$WORK/editor-bench.txt" || true
