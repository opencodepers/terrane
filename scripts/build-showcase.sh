#!/usr/bin/env bash
# Build the showcase renders in examples/renders with the release binary.
# Usage: scripts/build-showcase.sh
# Set TERRANE_BIN to use a different binary. Work files go to a temp folder.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
APP_BIN="${TERRANE_APP_BIN:-$ROOT/target/release/terrane-app}"
OUT="$ROOT/examples/renders"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-showcase.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

if [ ! -x "$BIN" ]; then
  echo "error: $BIN not found. Build it with: cargo build --release --locked" >&2
  exit 1
fi
if [ ! -x "$APP_BIN" ]; then
  echo "error: $APP_BIN not found. Build it with: cargo build --release --locked" >&2
  exit 1
fi

mkdir -p "$OUT"
"$BIN" --version

echo "[1/10] Alpine base terrain (1024x1024)"
"$BIN" gen --out "$WORK/alpine-before.terrane" \
  --generator fbm --frequency 2.6 --octaves 8 --lacunarity 2.0 --gain 0.5 \
  --size 1024 --seed 7 --name alpine \
  --world-size 4096 --height-scale 1150 --sea-level 69 \
  --ops '[{"op":"blend","layer":{"kind":"generator","generator":{"type":"ridged","seed":38,"frequency":3.2,"octaves":8,"lacunarity":2.1,"gain":0.52,"offset":0.0}},"amount":0.42},{"op":"curve","points":[[0.0,0.0],[0.3,0.24],[0.55,0.58],[0.78,0.86],[1.0,1.0]]},{"op":"autolevel","low_percentile":0.5,"high_percentile":99.5}]'

echo "[2/10] Erosion before render"
"$BIN" render --in "$WORK/alpine-before.terrane" --out "$OUT/erosion-before.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 205 --elevation 27 --zoom 1.04 \
  --sun-azimuth 295 --sun-altitude 26 --json

echo "[3/10] Hydraulic and thermal erosion"
cp "$WORK/alpine-before.terrane" "$WORK/alpine-after.terrane"
"$BIN" erode --in "$WORK/alpine-after.terrane" --out "$WORK/alpine-after.terrane" \
  --preset alpine --seed 7 --json
"$BIN" thermal --in "$WORK/alpine-after.terrane" --out "$WORK/alpine-after.terrane" \
  --talus 34 --iterations 24 --strata 9 --json

echo "[4/10] Erosion after render (same camera)"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/erosion-after.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 205 --elevation 27 --zoom 1.04 \
  --sun-azimuth 295 --sun-altitude 26 --json

echo "[5/10] Island colour render"
"$BIN" new --preset island --size 1024 --seed 7 --out "$WORK/island.terrane" --json
"$BIN" render --in "$WORK/island.terrane" --out "$OUT/colour.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 208 --elevation 28 --zoom 1.42 \
  --sun-azimuth 290 --sun-altitude 27 --json

echo "[6/10] Shaded relief render"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/shaded.png" \
  --mode shaded --width 1280 --height 800 \
  --azimuth 225 --elevation 25 --zoom 1.25 \
  --target-x 0.52 --target-z 0.47 --sun-azimuth 300 --sun-altitude 25 --json

echo "[7/10] Flow accumulation map"
"$BIN" new --preset island --size 768 --seed 7 --out "$WORK/island768.terrane" --json
mkdir -p "$WORK/maps"
"$BIN" maps --in "$WORK/island768.terrane" --out-dir "$WORK/maps" --maps flow --json
cp "$WORK/maps/flow.png" "$OUT/flow.png"

echo "[8/10] Close-up of eroded ridges"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/ridges-closeup.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 232 --elevation 23 --zoom 2.7 \
  --target-x 0.55 --target-z 0.45 --target-height 0.62 \
  --sun-azimuth 298 --sun-altitude 24 --json

echo "[9/10] Large overview, wireframe and maps"
"$BIN" render --in "$WORK/island.terrane" --out "$OUT/overview-large.png" \
  --mode colour --width 1600 --height 900 \
  --azimuth 190 --elevation 33 --zoom 1.24 \
  --sun-azimuth 285 --sun-altitude 29 --json
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/wireframe.png" \
  --mode wireframe --width 1280 --height 800 \
  --azimuth 210 --elevation 30 --zoom 1.05 --wire-stride 4 \
  --sun-azimuth 295 --sun-altitude 28 --json

echo "[10/10] Editor and node graph snapshots (offscreen llvmpipe)"
"$APP_BIN" --snapshot "$OUT/editor.png" \
  --width 1440 --height 900 --select op1 --tool raise --backend vulkan
"$APP_BIN" --snapshot "$OUT/editor-graph.png" \
  --width 1440 --height 900 --select ero1 --tool flatten --backend vulkan
"$APP_BIN" --snapshot "$OUT/editor-min.png" \
  --width 960 --height 640 --select thm1 --tool smooth --backend vulkan

ls -la "$OUT"
