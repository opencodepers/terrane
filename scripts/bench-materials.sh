#!/usr/bin/env bash
# Material layer, sediment map, pad protection and glTF export benchmarks.
# Usage: scripts/bench-materials.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-bench-materials.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

if [ ! -x "$BIN" ]; then
  echo "error: $BIN not found. Build it with: cargo build --release --locked" >&2
  exit 1
fi

now_ms() { date +%s%N; }
report() {
  local label="$1" start="$2" end="$3"
  local ms=$(( (end - start) / 1000000 ))
  printf "%-58s %8d ms\n" "$label" "$ms"
}

echo "Terrane material, sediment, protection and glTF benchmarks"
echo "Binary: $($BIN --version)"
echo "Host:   $(hostname)"
echo "CPU:    $(lscpu | awk -F: '/^Model name/{gsub(/^ +/,"",$2); print $2}') ($(nproc) online CPUs)"
echo "RAM:    $(free -h | awk '/^Mem:/{print $2}')"
echo "Kernel: $(uname -srm)"
echo

echo "== Prepare 1024x1024 terrain with erosion maps (150000 droplets) =="
"$BIN" gen --out "$WORK/base.terrane" --generator fbm --size 1024 --seed 7 --frequency 3 --octaves 8 --json >/dev/null
t0=$(now_ms)
"$BIN" erode --in "$WORK/base.terrane" --out "$WORK/eroded.terrane" --droplets 150000 --seed 3 --json >/dev/null
t1=$(now_ms)
report "hydraulic erosion 1024x1024, 150000 droplets" "$t0" "$t1"
cp "$WORK/eroded.terrane" "$WORK/materials.terrane"

echo
echo "== Material layers (1024x1024, each edit saves the project) =="
for name in grass rock sand snow dirt; do
  t0=$(now_ms)
  "$BIN" material add --in "$WORK/materials.terrane" --out "$WORK/materials.terrane" --name "$name" --json >/dev/null
  t1=$(now_ms)
  report "material add $name" "$t0" "$t1"
done
t0=$(now_ms)
"$BIN" material paint --in "$WORK/materials.terrane" --out "$WORK/materials.terrane" --name rock --x 0.5 --y 0.5 --radius 0.15 --strength 0.6 --json >/dev/null
t1=$(now_ms)
report "material paint one dab 1024x1024" "$t0" "$t1"
t0=$(now_ms)
"$BIN" material auto --in "$WORK/materials.terrane" --out "$WORK/materials.terrane" --json >/dev/null
t1=$(now_ms)
report "material auto weights (5 layers, slope/height/curvature)" "$t0" "$t1"
t0=$(now_ms)
"$BIN" material export --in "$WORK/materials.terrane" --out-dir "$WORK/maps" --prefix material --json > "$WORK/material-export.json"
t1=$(now_ms)
report "material export (5 weights, preview, 2 packed, albedo, rough, normal)" "$t0" "$t1"
ls -la "$WORK/maps" | awk 'NR>1 {print "  "$9": "$5" bytes"}'

echo
echo "== Sediment and 16-bit maps (1024x1024) =="
t0=$(now_ms)
"$BIN" maps --in "$WORK/materials.terrane" --out-dir "$WORK/maps8" --maps sediment --json >/dev/null
t1=$(now_ms)
report "maps sediment PNG8 1024x1024" "$t0" "$t1"
t0=$(now_ms)
"$BIN" maps --in "$WORK/materials.terrane" --out-dir "$WORK/maps16" --maps sediment --format png16 --json >/dev/null
t1=$(now_ms)
report "maps sediment PNG16 1024x1024" "$t0" "$t1"

echo
echo "== Flat pad and protected carving (1024x1024) =="
cp "$WORK/materials.terrane" "$WORK/pads.terrane"
t0=$(now_ms)
"$BIN" pad add --in "$WORK/pads.terrane" --out "$WORK/pads.terrane" --name camp --x 0.5 --y 0.5 --radius-m 260 --falloff-m 120 --json >/dev/null
t1=$(now_ms)
report "pad add flatten and protect (radius 260 m, falloff 120 m)" "$t0" "$t1"
t0=$(now_ms)
"$BIN" river carve --in "$WORK/pads.terrane" --out "$WORK/pads.terrane" --name main --points "0.1,0.5;0.9,0.5" --width 60 --depth 18 --json >/dev/null
t1=$(now_ms)
report "river carve protected (pad skipped)" "$t0" "$t1"
cat > "$WORK/path.geojson" <<'EOF'
{"type":"LineString","coordinates":[[0.1,0.7],[0.5,0.65],[0.9,0.7]]}
EOF
t0=$(now_ms)
"$BIN" river carve --in "$WORK/pads.terrane" --out "$WORK/pads.terrane" --name tributary --path-file "$WORK/path.geojson" --width 30 --depth 10 --width-profile 30,45,30 --depth-profile 6,12,6 --json >/dev/null
t1=$(now_ms)
report "river carve GeoJSON path with width/depth profiles" "$t0" "$t1"

echo
echo "== glTF scene export and import (1024x1024) =="
t0=$(now_ms)
"$BIN" export --in "$WORK/pads.terrane" --out "$WORK/scene.glb" --format glb --json > "$WORK/glb-export.json"
t1=$(now_ms)
report "export GLB whole scene (terrain, PBR maps, splats, objects)" "$t0" "$t1"
echo "  export report: $(cat "$WORK/glb-export.json")"
t0=$(now_ms)
"$BIN" export --in "$WORK/pads.terrane" --out "$WORK/scene.gltf" --format gltf --json > "$WORK/gltf-export.json"
t1=$(now_ms)
report "export glTF whole scene (data-URI buffer)" "$t0" "$t1"
"$BIN" new --out "$WORK/import.terrane" --size 1024 --seed 1 --world-size 4096 --height-scale 1150 --fill 0.5 --json >/dev/null
t0=$(now_ms)
"$BIN" object add --in "$WORK/import.terrane" --out "$WORK/import.terrane" --name scene --kind gltf --gltf "$WORK/scene.glb" --position 0.5,0.5 --no-snap --json > "$WORK/import.json"
t1=$(now_ms)
report "object add imported GLB scene (terrain mesh as object)" "$t0" "$t1"
echo "  import report: $(cat "$WORK/import.json")"
