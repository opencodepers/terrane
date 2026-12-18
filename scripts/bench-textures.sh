#!/usr/bin/env bash
# Texture import, albedo stack, bake and material render benchmarks on the
# current machine. Usage: scripts/bench-textures.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
APP="${TERRANE_APP_BIN:-$ROOT/target/release/terrane-app}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-bench-textures.XXXXXX")"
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
  printf "%-56s %8d ms\n" "$label" "$ms"
}

echo "Terrane texture, albedo and bake benchmarks"
echo "Binary: $($BIN --version)"
echo "Host:   $(hostname)"
echo "CPU:    $(lscpu | awk -F: '/^Model name/{gsub(/^ +/,"",$2); print $2}') ($(nproc) online CPUs)"
echo "RAM:    $(free -h | awk '/^Mem:/{print $2}')"
echo "Kernel: $(uname -srm)"
echo

echo "== Prepare 1024x1024 terrain with masks, splat and textures =="
"$BIN" gen --out "$WORK/base.terrane" --generator fbm --size 1024 --seed 7 --frequency 3 --octaves 8 --world-size 4096 --height-scale 1150 --json >/dev/null
"$BIN" erode --in "$WORK/base.terrane" --out "$WORK/tex.terrane" --droplets 150000 --seed 3 --json >/dev/null
"$BIN" mask generate --in "$WORK/tex.terrane" --name slope --kind slope --min-deg 5 --max-deg 55 --json >/dev/null
"$BIN" mask generate --in "$WORK/tex.terrane" --name wet --kind wetness --radius 3 --json >/dev/null
"$BIN" mask generate --in "$WORK/tex.terrane" --name snowline --kind height --low 0.65 --high 0.9 --json >/dev/null
"$BIN" splat assign --in "$WORK/tex.terrane" --material grass --weight 1.0 --json >/dev/null
"$BIN" splat assign --in "$WORK/tex.terrane" --material rock --mask slope --weight 0.9 --json >/dev/null
"$BIN" splat assign --in "$WORK/tex.terrane" --material snow --mask snowline --weight 1.0 --json >/dev/null
"$BIN" splat export --in "$WORK/tex.terrane" --out-dir "$WORK/splat" --prefix splat --json >/dev/null
"$BIN" mask export --in "$WORK/tex.terrane" --name slope --out "$WORK/slope.png" --json >/dev/null
"$BIN" render --in "$WORK/tex.terrane" --out "$WORK/source.png" --mode colour --width 512 --height 512 --json >/dev/null

echo
echo "== Texture import (PNG to RGBA8 stored in the project) =="
t0=$(now_ms)
"$BIN" texture import --in "$WORK/tex.terrane" --png "$WORK/splat/splat-preview.png" --name ground --kind albedo --json > "$WORK/import1.json"
t1=$(now_ms)
report "texture import albedo 1024x1024 (load + save project)" "$t0" "$t1"
t0=$(now_ms)
"$BIN" texture import --in "$WORK/tex.terrane" --png "$WORK/slope.png" --name rough --kind roughness --json > "$WORK/import2.json"
t1=$(now_ms)
report "texture import roughness 1024x1024 (load + save)" "$t0" "$t1"
t0=$(now_ms)
"$BIN" texture import --in "$WORK/tex.terrane" --png "$WORK/source.png" --name detail --kind albedo --json > "$WORK/import3.json"
t1=$(now_ms)
report "texture import albedo 512x512 (load + save)" "$t0" "$t1"

echo
echo "== Albedo stack edits (1024x1024, each saves the project) =="
run_layer() {
  local label="$1"; shift
  local t0=$(now_ms)
  "$BIN" albedo layer --in "$WORK/tex.terrane" "$@" --json >/dev/null
  local t1=$(now_ms)
  report "$label" "$t0" "$t1"
}
run_layer "albedo layer colour" --name base --kind colour --color 0.22,0.34,0.18 --opacity 0.9
run_layer "albedo layer texture (triplanar, tiling 2, rotation 15)" --name ground --kind texture --texture ground --tiling 2 --scale 1 --rotation 15 --opacity 0.55
run_layer "albedo layer splat-mask (grass)" --name grass --kind splat-mask --material grass --color 0.24,0.42,0.18 --opacity 0.55
run_layer "albedo layer slope (masked)" --name rock --kind slope --min-deg 22 --max-deg 55 --color 0.45,0.42,0.38 --mask slope --opacity 0.9
run_layer "albedo layer height" --name snow --kind height --low 0.68 --high 0.9 --color 0.93,0.95,0.98
run_layer "albedo layer noise (overlay, masked)" --name mottle --kind noise --frequency 9 --octaves 6 --color-a 0.12,0.16,0.1 --color-b 0.55,0.58,0.45 --opacity 0.35 --blend overlay --mask wet
t0=$(now_ms)
"$BIN" albedo roughness --in "$WORK/tex.terrane" --base 0.55 --texture rough --strength 0.6 --json >/dev/null
t1=$(now_ms)
report "albedo roughness channel with texture" "$t0" "$t1"
t0=$(now_ms)
"$BIN" albedo normal --in "$WORK/tex.terrane" --strength 1.0 --json >/dev/null
t1=$(now_ms)
report "albedo normal channel setting" "$t0" "$t1"

echo
echo "== Colour-map bake (grid resolution) =="
t0=$(now_ms)
"$BIN" bake --in "$WORK/tex.terrane" --out "$WORK/bake-albedo.png" --roughness "$WORK/bake-rough.png" --normal "$WORK/bake-normal.png" --json > "$WORK/bake.json"
t1=$(now_ms)
report "bake albedo + roughness + normal 1024x1024 PNG" "$t0" "$t1"
t0=$(now_ms)
"$BIN" bake --in "$WORK/tex.terrane" --out "$WORK/bake-albedo2.png" --json >/dev/null
t1=$(now_ms)
report "bake albedo only 1024x1024 PNG" "$t0" "$t1"
if cmp -s "$WORK/bake-albedo.png" "$WORK/bake-albedo2.png"; then
  echo "  deterministic: two bakes produced identical albedo bytes"
else
  echo "  ERROR: bake output differs between runs" >&2
  exit 1
fi
t0=$(now_ms)
"$BIN" maps --in "$WORK/tex.terrane" --out-dir "$WORK/maps" --maps albedo --json >/dev/null
t1=$(now_ms)
report "maps --maps albedo 1024x1024 PNG (bake + save)" "$t0" "$t1"
ls -la "$WORK/bake-albedo.png" "$WORK/bake-rough.png" "$WORK/bake-normal.png" | awk 'NR>1 {print "  "$9": "$5" bytes"}'
echo "  bake report: $(cat "$WORK/bake.json")"

echo
echo "== Save/load v4 with textures and albedo =="
t0=$(now_ms); "$BIN" info --in "$WORK/tex.terrane" --json >/dev/null; t1=$(now_ms)
report "info (load project with 3 textures + stack)" "$t0" "$t1"
ls -la "$WORK/tex.terrane" | awk '{print "  project file: "$5" bytes"}'

echo
echo "== Material renders (llvmpipe, 1280x800) =="
t0=$(now_ms)
"$BIN" render --in "$WORK/tex.terrane" --out "$WORK/textured.png" --mode colour --width 1280 --height 800 --azimuth 205 --elevation 27 --zoom 1.04 --sun-azimuth 295 --sun-altitude 26 --json > "$WORK/render.json"
t1=$(now_ms)
report "colour render 1280x800 with baked material channels" "$t0" "$t1"
echo "  render report: $(cat "$WORK/render.json")"

echo
echo "== Editor texture view and material preview (llvmpipe, 1440x900) =="
"$APP" --bench-preview --width 1440 --height 900 --frames 5 --backend vulkan | tee "$WORK/editor-bench.txt"
grep -E 'avg_frame|refine|graph_eval|material|bake' "$WORK/editor-bench.txt" || true
