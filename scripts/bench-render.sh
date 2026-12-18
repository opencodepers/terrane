#!/usr/bin/env bash
# Offscreen renderer benchmarks (wgpu, headless). Reports the adapter so the
# number can never be mistaken for hardware GPU timing.
# Usage: scripts/bench-render.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-render-bench.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

if [ ! -x "$BIN" ]; then
  echo "error: $BIN not found. Build it with: cargo build --release --locked" >&2
  exit 1
fi

echo "Terrane render benchmarks"
echo "Binary: $($BIN --version)"
echo "Host:   $(hostname)"
echo "CPU:    $(lscpu 2>/dev/null | awk -F: '/^Model name/{gsub(/^ +/,"",$2); print $2}') ($(nproc) online CPUs)"
echo "RAM:    $(free -h 2>/dev/null | awk '/^Mem:/{print $2}')"
echo

"$BIN" new --preset island --size 1024 --seed 7 --out "$WORK/island.terrane" --json >/dev/null

for spec in \
  "colour 1280 800" \
  "shaded 1280 800" \
  "wireframe 1280 800" \
  "colour 1920 1080"; do
  set -- $spec
  mode="$1"; width="$2"; height="$3"
  json="$("$BIN" render --in "$WORK/island.terrane" --out "$WORK/${mode}-${width}x${height}.png" \
    --mode "$mode" --width "$width" --height "$height" --json)"
  ms="$(printf '%s' "$json" | sed -n 's/.*"elapsed_ms": \([0-9.]*\).*/\1/p')"
  adapter="$(printf '%s' "$json" | sed -n 's/.*"adapter": "\([^"]*\)".*/\1/p')"
  backend="$(printf '%s' "$json" | sed -n 's/.*"backend": "\([^"]*\)".*/\1/p')"
  printf "%-10s %4sx%-4s %8.1f ms   adapter=%s backend=%s\n" "$mode" "$width" "$height" "$ms" "$adapter" "$backend"
done
ls -la "$WORK"/*.png | awk '{print $9": "$5" bytes"}'
