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

echo "[1/16] Alpine base terrain (1024x1024)"
"$BIN" gen --out "$WORK/alpine-before.terrane" \
  --generator fbm --frequency 2.6 --octaves 8 --lacunarity 2.0 --gain 0.5 \
  --size 1024 --seed 7 --name alpine \
  --world-size 4096 --height-scale 1150 --sea-level 69 \
  --ops '[{"op":"blend","layer":{"kind":"generator","generator":{"type":"ridged","seed":38,"frequency":3.2,"octaves":8,"lacunarity":2.1,"gain":0.52,"offset":0.0}},"amount":0.42},{"op":"curve","points":[[0.0,0.0],[0.3,0.24],[0.55,0.58],[0.78,0.86],[1.0,1.0]]},{"op":"autolevel","low_percentile":0.5,"high_percentile":99.5}]'

echo "[2/16] Erosion before render"
"$BIN" render --in "$WORK/alpine-before.terrane" --out "$OUT/erosion-before.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 205 --elevation 27 --zoom 1.04 \
  --sun-azimuth 295 --sun-altitude 26 --json

echo "[3/16] Hydraulic and thermal erosion"
cp "$WORK/alpine-before.terrane" "$WORK/alpine-after.terrane"
"$BIN" erode --in "$WORK/alpine-after.terrane" --out "$WORK/alpine-after.terrane" \
  --preset alpine --seed 7 --json
"$BIN" thermal --in "$WORK/alpine-after.terrane" --out "$WORK/alpine-after.terrane" \
  --talus 34 --iterations 24 --strata 9 --json

echo "[4/16] Erosion after render (same camera)"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/erosion-after.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 205 --elevation 27 --zoom 1.04 \
  --sun-azimuth 295 --sun-altitude 26 --json

echo "[5/16] Island colour render"
"$BIN" new --preset island --size 1024 --seed 7 --out "$WORK/island.terrane" --json
"$BIN" render --in "$WORK/island.terrane" --out "$OUT/colour.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 208 --elevation 28 --zoom 1.42 \
  --sun-azimuth 290 --sun-altitude 27 --json

echo "[6/16] Shaded relief render"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/shaded.png" \
  --mode shaded --width 1280 --height 800 \
  --azimuth 225 --elevation 25 --zoom 1.25 \
  --target-x 0.52 --target-z 0.47 --sun-azimuth 300 --sun-altitude 25 --json

echo "[7/16] Flow accumulation map"
"$BIN" new --preset island --size 768 --seed 7 --out "$WORK/island768.terrane" --json
mkdir -p "$WORK/maps"
"$BIN" maps --in "$WORK/island768.terrane" --out-dir "$WORK/maps" --maps flow --json
cp "$WORK/maps/flow.png" "$OUT/flow.png"

echo "[8/16] Close-up of eroded ridges"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/ridges-closeup.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 232 --elevation 23 --zoom 2.7 \
  --target-x 0.55 --target-z 0.45 --target-height 0.62 \
  --sun-azimuth 298 --sun-altitude 24 --json

echo "[9/16] Large overview, wireframe and masks/splats"
"$BIN" render --in "$WORK/island.terrane" --out "$OUT/overview-large.png" \
  --mode colour --width 1600 --height 900 \
  --azimuth 190 --elevation 33 --zoom 1.24 \
  --sun-azimuth 285 --sun-altitude 29 --json
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/wireframe.png" \
  --mode wireframe --width 1280 --height 800 \
  --azimuth 210 --elevation 30 --zoom 1.05 --wire-stride 4 \
  --sun-azimuth 295 --sun-altitude 28 --json

echo "[10/16] Mask previews and splat-weighted terrain data"
"$BIN" mask generate --in "$WORK/alpine-after.terrane" --name slope --kind slope --min-deg 5 --max-deg 55 --json >/dev/null
"$BIN" mask generate --in "$WORK/alpine-after.terrane" --name flow --kind flow --json >/dev/null
"$BIN" mask generate --in "$WORK/alpine-after.terrane" --name wetness --kind wetness --radius 3 --json >/dev/null
"$BIN" mask generate --in "$WORK/alpine-after.terrane" --name snowline --kind height --low 0.62 --high 0.88 --json >/dev/null
for m in slope flow wetness snowline; do
  "$BIN" mask export --in "$WORK/alpine-after.terrane" --name "$m" --out "$OUT/mask-$m.png" --json >/dev/null
done
"$BIN" splat assign --in "$WORK/alpine-after.terrane" --material grass --weight 1.0 --json >/dev/null
"$BIN" splat assign --in "$WORK/alpine-after.terrane" --material rock --mask slope --weight 0.9 --json >/dev/null
"$BIN" splat assign --in "$WORK/alpine-after.terrane" --material snow --mask snowline --weight 1.0 --json >/dev/null
"$BIN" splat export --in "$WORK/alpine-after.terrane" --out-dir "$WORK/splat" --prefix splat --json >/dev/null
cp "$WORK/splat"/splat-*.png "$OUT/"

echo "[11/16] Import PNG textures, build the albedo stack and bake material channels"
"$BIN" texture import --in "$WORK/alpine-after.terrane" --png "$WORK/splat/splat-preview.png" --name ground --kind albedo --json >/dev/null
"$BIN" texture import --in "$WORK/alpine-after.terrane" --png "$OUT/mask-slope.png" --name rough --kind roughness --json >/dev/null
"$BIN" albedo layer --in "$WORK/alpine-after.terrane" --name base --kind colour --color 0.22,0.34,0.18 --opacity 0.9 --json >/dev/null
"$BIN" albedo layer --in "$WORK/alpine-after.terrane" --name ground --kind texture --texture ground --tiling 2 --scale 1 --rotation 15 --opacity 0.55 --json >/dev/null
"$BIN" albedo layer --in "$WORK/alpine-after.terrane" --name grass --kind splat-mask --material grass --color 0.24,0.42,0.18 --opacity 0.55 --json >/dev/null
"$BIN" albedo layer --in "$WORK/alpine-after.terrane" --name rock --kind slope --min-deg 22 --max-deg 55 --color 0.45,0.42,0.38 --mask slope --opacity 0.9 --json >/dev/null
"$BIN" albedo layer --in "$WORK/alpine-after.terrane" --name snow --kind height --low 0.68 --high 0.9 --color 0.93,0.95,0.98 --json >/dev/null
"$BIN" albedo layer --in "$WORK/alpine-after.terrane" --name mottle --kind noise --frequency 9 --octaves 6 --lacunarity 2 --gain 0.5 --color-a 0.12,0.16,0.1 --color-b 0.55,0.58,0.45 --opacity 0.35 --blend overlay --mask wetness --json >/dev/null
"$BIN" albedo roughness --in "$WORK/alpine-after.terrane" --base 0.55 --texture rough --strength 0.6 --json >/dev/null
"$BIN" albedo list --in "$WORK/alpine-after.terrane" --json
"$BIN" bake --in "$WORK/alpine-after.terrane" --out "$OUT/bake-colour.png" --roughness "$OUT/bake-roughness.png" --json
"$BIN" info --in "$WORK/alpine-after.terrane" --json | head -c 1200; echo

echo "[12/16] Textured and colour-splatted terrain renders"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/textured-terrain.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 205 --elevation 27 --zoom 1.04 \
  --sun-azimuth 295 --sun-altitude 26 --json
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/textured-closeup.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 232 --elevation 23 --zoom 2.5 \
  --target-x 0.55 --target-z 0.45 --target-height 0.62 \
  --sun-azimuth 298 --sun-altitude 24 --json

echo "[13/16] Editor and node graph snapshots (offscreen llvmpipe)"
"$APP_BIN" --snapshot "$OUT/editor.png" \
  --width 1440 --height 900 --select op1 --tool raise --backend vulkan
"$APP_BIN" --snapshot "$OUT/editor-graph.png" \
  --width 1440 --height 900 --select ero1 --tool flatten --backend vulkan
"$APP_BIN" --snapshot "$OUT/editor-min.png" \
  --width 960 --height 640 --select thm1 --tool smooth --backend vulkan

echo "[14/16] Editor mask view and mask/splat panel"
"$APP_BIN" --snapshot "$OUT/editor-mask.png" \
  --width 1440 --height 900 --select msk1 --tool mask --view mask --mask-name highlands --backend vulkan

echo "[15/16] Editor splat view with the mask/splat panel"
"$APP_BIN" --snapshot "$OUT/editor-splat.png" \
  --width 1440 --height 900 --select op1 --tool splat --view splat --material rock --backend vulkan

echo "[16/16] Splat-weighted 3D terrain and texture/colour editor views"
"$APP_BIN" --snapshot "$OUT/splat-terrain.png" \
  --width 1440 --height 900 --select ero1 --tool splat --view splat --material snow --backend vulkan
"$APP_BIN" --open "$WORK/alpine-after.terrane" --snapshot "$OUT/editor-texture.png" \
  --width 1440 --height 900 --view texture --colour-layer ground --backend vulkan
"$APP_BIN" --open "$WORK/alpine-after.terrane" --snapshot "$OUT/editor-textured.png" \
  --width 1440 --height 900 --view terrain --colour-layer snow --backend vulkan

ls -la "$OUT"
