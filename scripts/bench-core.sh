#!/usr/bin/env bash
# Core benchmarks: generation, hydraulic erosion, thermal erosion, save/load,
# map export and a 4096x4096 generation + memory run.
# Usage: scripts/bench-core.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-bench.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

if [ ! -x "$BIN" ]; then
  echo "error: $BIN not found. Build it with: cargo build --release --locked" >&2
  exit 1
fi

echo "Terrane core benchmarks"
echo "Binary: $($BIN --version)"
echo "Host:   $(hostname)"
echo "CPU:    $(lscpu | awk -F: '/^Model name/{gsub(/^ +/,"",$2); print $2}') ($(nproc) online CPUs)"
echo "RAM:    $(free -h | awk '/^Mem:/{print $2}')"
echo "Kernel: $(uname -srm)"
echo

now_ms() { date +%s%N; }
report() {
  local label="$1" start="$2" end="$3"
  local ms=$(( (end - start) / 1000000 ))
  printf "%-46s %8d ms\n" "$label" "$ms"
}

echo "== Generation =="
t0=$(now_ms); "$BIN" gen --out "$WORK/gen1024.terrane" --generator domain_warp --size 1024 --seed 7 --json >/dev/null; t1=$(now_ms)
report "generate domain_warp 1024x1024" "$t0" "$t1"
t0=$(now_ms); "$BIN" gen --out "$WORK/gen2048.terrane" --generator domain_warp --size 2048 --seed 7 --json >/dev/null; t1=$(now_ms)
report "generate domain_warp 2048x2048" "$t0" "$t1"
t0=$(now_ms); "$BIN" new --out "$WORK/flat4096.terrane" --size 4096 --seed 1 --json >/dev/null; t1=$(now_ms)
report "new flat 4096x4096" "$t0" "$t1"
t0=$(now_ms)
"$BIN" gen --out "$WORK/gen4096.terrane" --generator fbm --frequency 3 --octaves 8 --size 4096 --seed 7 --json >/dev/null &
pid=$!
peak=0
while kill -0 "$pid" 2>/dev/null; do
  v=$(awk '/VmHWM/{print $2}' "/proc/$pid/status" 2>/dev/null || true)
  if [ -n "${v:-}" ] && [ "$v" -gt "$peak" ]; then peak="$v"; fi
  sleep 0.05
done
wait "$pid"
t1=$(now_ms)
report "generate fbm 4096x4096" "$t0" "$t1"
echo "  gen fbm 4096x4096 peak RSS: $((peak / 1024)) MB (VmHWM sampled), file $(stat -c %s "$WORK/gen4096.terrane" 2>/dev/null || echo '?') bytes"

echo
echo "== Hydraulic erosion =="
"$BIN" gen --out "$WORK/e1024.terrane" --generator fbm --size 1024 --seed 7 --frequency 3 --octaves 8 --json >/dev/null
t0=$(now_ms); "$BIN" erode --in "$WORK/e1024.terrane" --out "$WORK/e1024.terrane" --droplets 150000 --seed 3 --json >/dev/null; t1=$(now_ms)
report "hydraulic erosion 1024x1024, 150000 droplets" "$t0" "$t1"
"$BIN" gen --out "$WORK/e2048.terrane" --generator fbm --size 2048 --seed 7 --frequency 3 --octaves 8 --json >/dev/null
t0=$(now_ms); "$BIN" erode --in "$WORK/e2048.terrane" --out "$WORK/e2048.terrane" --droplets 300000 --seed 3 --json >/dev/null; t1=$(now_ms)
report "hydraulic erosion 2048x2048, 300000 droplets" "$t0" "$t1"

echo
echo "== Thermal erosion =="
t0=$(now_ms); "$BIN" thermal --in "$WORK/e1024.terrane" --out "$WORK/e1024.terrane" --talus 35 --iterations 40 --strata 9 --json >/dev/null; t1=$(now_ms)
report "thermal erosion 1024x1024, 40 iterations, strata" "$t0" "$t1"
t0=$(now_ms); "$BIN" thermal --in "$WORK/e2048.terrane" --out "$WORK/e2048.terrane" --talus 35 --iterations 40 --strata 9 --json >/dev/null; t1=$(now_ms)
report "thermal erosion 2048x2048, 40 iterations, strata" "$t0" "$t1"

echo
echo "== Save and load (.terrane with maps) =="
t0=$(now_ms); "$BIN" info --in "$WORK/e1024.terrane" --json >/dev/null; t1=$(now_ms)
report "load 1024x1024 with 4 maps" "$t0" "$t1"
t0=$(now_ms); "$BIN" thermal --in "$WORK/e1024.terrane" --out "$WORK/copy1024.terrane" --iterations 0 --json >/dev/null; t1=$(now_ms)
report "save 1024x1024 with 4 maps" "$t0" "$t1"
t0=$(now_ms); "$BIN" info --in "$WORK/e2048.terrane" --json >/dev/null; t1=$(now_ms)
report "load 2048x2048 with 4 maps" "$t0" "$t1"
t0=$(now_ms); "$BIN" thermal --in "$WORK/e2048.terrane" --out "$WORK/copy2048.terrane" --iterations 0 --json >/dev/null; t1=$(now_ms)
report "save 2048x2048 with 4 maps" "$t0" "$t1"

echo
echo "== Map and mesh export =="
mkdir -p "$WORK/maps"
t0=$(now_ms); "$BIN" maps --in "$WORK/e1024.terrane" --out-dir "$WORK/maps" --json >/dev/null; t1=$(now_ms)
report "maps export 1024x1024, 7 PNG maps" "$t0" "$t1"
t0=$(now_ms); "$BIN" maps --in "$WORK/e2048.terrane" --out-dir "$WORK/maps2048" --json >/dev/null; t1=$(now_ms)
report "maps export 2048x2048, 7 PNG maps" "$t0" "$t1"
t0=$(now_ms); "$BIN" export --in "$WORK/e1024.terrane" --out "$WORK/mesh.obj" --format obj --max-vertices 512 --json >/dev/null; t1=$(now_ms)
report "OBJ export 1024x1024, stride auto (max 512)" "$t0" "$t1"
t0=$(now_ms); "$BIN" export --in "$WORK/e1024.terrane" --out "$WORK/mesh.stl" --format stl --max-vertices 512 --json >/dev/null; t1=$(now_ms)
report "STL export 1024x1024, stride auto (max 512)" "$t0" "$t1"
ls -la "$WORK/mesh.obj" "$WORK/mesh.stl" | awk '{print $9": "$5" bytes"}'
