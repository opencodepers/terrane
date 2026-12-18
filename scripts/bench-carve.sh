#!/usr/bin/env bash
# Measure river and road carving, mesh objects, object-aware mesh export and
# object rendering on the current machine. Software Vulkan (llvmpipe) is
# expected on the VM. All timings are wall clock from the shell unless noted.
# Usage: scripts/bench-carve.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-bench-carve.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

if [ ! -x "$BIN" ]; then
  echo "error: $BIN not found. Build it with: cargo build --release --locked" >&2
  exit 1
fi

TIMEFORMAT='%3R s'

echo "== Base terrain: fBm 1024x1024, frequency 2.6, 8 octaves, seed 7 =="
time "$BIN" gen --out "$WORK/base.terrane" --generator fbm --frequency 2.6 --octaves 8 \
  --seed 7 --size 1024 --name carve-bench --world-size 4096 --height-scale 1150 \
  --sea-level 0 --json > "$WORK/base.json"
ls -l "$WORK/base.terrane"

cp "$WORK/base.terrane" "$WORK/carve.terrane"
echo
echo "== River carve 1024x1024 (width 90 m, depth 30 m, meander 20 m, mask river) =="
time "$BIN" river carve --in "$WORK/carve.terrane" --name main \
  --points "0.05,0.25;0.3,0.42;0.55,0.38;0.78,0.62;0.95,0.78" \
  --width 90 --depth 30 --bed-slope 0.012 --meander 20 --bank-falloff 60 \
  --flow-detail 0.7 --mask river --json | tee "$WORK/river.json"

echo
echo "== River carve repeat (replace same river, accumulates on current terrain) =="
time "$BIN" river carve --in "$WORK/carve.terrane" --name tributary \
  --points "0.15,0.85;0.35,0.6;0.55,0.38" --width 45 --depth 18 --meander 8 \
  --bank-falloff 30 --mask river --json | tee "$WORK/river2.json"

echo
echo "== Road carve 1024x1024 (width 28 m, shoulder 8 m, mode both, mask road) =="
time "$BIN" road carve --in "$WORK/carve.terrane" --name pass \
  --points "0.04,0.72;0.28,0.52;0.52,0.48;0.74,0.3;0.96,0.2" \
  --width 28 --shoulder 8 --mode both --max-cut-slope 1.0 --max-fill-slope 1.0 \
  --crown 0.1 --smoothing 30 --mask road --json | tee "$WORK/road.json"

echo
echo "== Road carve fill-only 1024x1024 (width 24 m, mask road-fill) =="
time "$BIN" road carve --in "$WORK/carve.terrane" --name causeway \
  --points "0.08,0.5;0.9,0.52" --width 24 --shoulder 6 --mode fill \
  --max-cut-slope 1.0 --max-fill-slope 0.8 --smoothing 20 --mask road-fill \
  --json | tee "$WORK/road2.json"

echo
echo "== Mesh objects: add box, cylinder, cone and imported OBJ =="
cat > "$WORK/obelisk.obj" <<'OBJ'
# four-sided obelisk
v -1 0 -1
v 1 0 -1
v 1 0 1
v -1 0 1
v -0.65 9 -0.65
v 0.65 9 -0.65
v 0.65 9 0.65
v -0.65 9 0.65
v 0 12 0
f 1 2 3 4
f 1 2 6 5
f 2 3 7 6
f 3 4 8 7
f 4 1 5 8
f 5 6 9
f 6 7 9
f 7 8 9
f 8 5 9
OBJ
time "$BIN" object add --in "$WORK/carve.terrane" --name cabin --kind box \
  --position "0.4,0.45" --width 16 --depth 12 --height 9 --rotation 25 \
  --json | tee "$WORK/object-box.json"
time "$BIN" object add --in "$WORK/carve.terrane" --name watchtower --kind cylinder \
  --position "0.52,0.42" --radius 4 --height 26 --segments 16 --json \
  | tee "$WORK/object-cylinder.json"
time "$BIN" object add --in "$WORK/carve.terrane" --name spire --kind cone \
  --position "0.61,0.55" --radius 8 --height 30 --segments 12 --json \
  | tee "$WORK/object-cone.json"
time "$BIN" object add --in "$WORK/carve.terrane" --name obelisk --kind obj \
  --position "0.34,0.58" --obj "$WORK/obelisk.obj" --scale 1.4 --rotation 15 \
  --json | tee "$WORK/object-obj.json"

echo
echo "== Object list and move =="
time "$BIN" object list --in "$WORK/carve.terrane" --json | tee "$WORK/object-list.json"
time "$BIN" object move --in "$WORK/carve.terrane" --name watchtower \
  --position "0.54,0.43" --rotation 45 --json | tee "$WORK/object-move.json"

echo
echo "== Scene export with objects (1024x1024, --max-vertices 512) =="
time "$BIN" export --in "$WORK/carve.terrane" --out "$WORK/scene.obj" --format obj \
  --max-vertices 512 --json | tee "$WORK/export-obj.json"
time "$BIN" export --in "$WORK/carve.terrane" --out "$WORK/scene.stl" --format stl \
  --max-vertices 512 --json | tee "$WORK/export-stl.json"
ls -l "$WORK/scene.obj" "$WORK/scene.stl"
grep -c '^o ' "$WORK/scene.obj"

echo
echo "== Object render 1280x800 colour (llvmpipe software Vulkan) =="
time "$BIN" render --in "$WORK/carve.terrane" --out "$WORK/objects.png" \
  --mode colour --width 1280 --height 800 --azimuth 205 --elevation 28 \
  --zoom 1.5 --target-x 0.48 --target-z 0.48 --sun-azimuth 295 \
  --sun-altitude 27 --json | tee "$WORK/render.json"

echo
echo "== Project info load (v5 with rivers, roads, masks and four objects) =="
time "$BIN" info --in "$WORK/carve.terrane" --json > "$WORK/info.json"
ls -l "$WORK/carve.terrane"
head -c 1200 "$WORK/info.json"; echo
