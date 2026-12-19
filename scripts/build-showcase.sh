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

echo "[1/32] Alpine base terrain (1024x1024)"
"$BIN" gen --out "$WORK/alpine-before.terrane" \
  --generator fbm --frequency 2.6 --octaves 8 --lacunarity 2.0 --gain 0.5 \
  --size 1024 --seed 7 --name alpine \
  --world-size 4096 --height-scale 1150 --sea-level 69 \
  --ops '[{"op":"blend","layer":{"kind":"generator","generator":{"type":"ridged","seed":38,"frequency":3.2,"octaves":8,"lacunarity":2.1,"gain":0.52,"offset":0.0}},"amount":0.42},{"op":"curve","points":[[0.0,0.0],[0.3,0.24],[0.55,0.58],[0.78,0.86],[1.0,1.0]]},{"op":"autolevel","low_percentile":0.5,"high_percentile":99.5}]'

echo "[2/32] Erosion before render"
"$BIN" render --in "$WORK/alpine-before.terrane" --out "$OUT/erosion-before.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 205 --elevation 27 --zoom 1.04 \
  --sun-azimuth 295 --sun-altitude 26 --json

echo "[3/32] Hydraulic and thermal erosion"
cp "$WORK/alpine-before.terrane" "$WORK/alpine-after.terrane"
"$BIN" erode --in "$WORK/alpine-after.terrane" --out "$WORK/alpine-after.terrane" \
  --preset alpine --seed 7 --json
"$BIN" thermal --in "$WORK/alpine-after.terrane" --out "$WORK/alpine-after.terrane" \
  --talus 34 --iterations 24 --strata 9 --json

echo "[4/32] Erosion after render (same camera)"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/erosion-after.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 205 --elevation 27 --zoom 1.04 \
  --sun-azimuth 295 --sun-altitude 26 --json

echo "[5/32] Island colour render"
"$BIN" new --preset island --size 1024 --seed 7 --out "$WORK/island.terrane" --json
"$BIN" render --in "$WORK/island.terrane" --out "$OUT/colour.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 208 --elevation 28 --zoom 1.42 \
  --sun-azimuth 290 --sun-altitude 27 --json

echo "[6/32] Shaded relief render"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/shaded.png" \
  --mode shaded --width 1280 --height 800 \
  --azimuth 225 --elevation 25 --zoom 1.25 \
  --target-x 0.52 --target-z 0.47 --sun-azimuth 300 --sun-altitude 25 --json

echo "[7/32] Flow accumulation map"
"$BIN" new --preset island --size 768 --seed 7 --out "$WORK/island768.terrane" --json
mkdir -p "$WORK/maps"
"$BIN" maps --in "$WORK/island768.terrane" --out-dir "$WORK/maps" --maps flow --json
cp "$WORK/maps/flow.png" "$OUT/flow.png"

echo "[8/32] Close-up of eroded ridges"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/ridges-closeup.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 232 --elevation 23 --zoom 2.7 \
  --target-x 0.55 --target-z 0.45 --target-height 0.62 \
  --sun-azimuth 298 --sun-altitude 24 --json

echo "[9/32] Large overview, wireframe and masks/splats"
"$BIN" render --in "$WORK/island.terrane" --out "$OUT/overview-large.png" \
  --mode colour --width 1600 --height 900 \
  --azimuth 190 --elevation 33 --zoom 1.24 \
  --sun-azimuth 285 --sun-altitude 29 --json
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/wireframe.png" \
  --mode wireframe --width 1280 --height 800 \
  --azimuth 210 --elevation 30 --zoom 1.05 --wire-stride 4 \
  --sun-azimuth 295 --sun-altitude 28 --json

echo "[10/32] Mask previews and splat-weighted terrain data"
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

echo "[11/32] Import PNG textures, build the albedo stack and bake material channels"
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

echo "[12/32] Textured and colour-splatted terrain renders"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/textured-terrain.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 205 --elevation 27 --zoom 1.04 \
  --sun-azimuth 295 --sun-altitude 26 --json
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/textured-closeup.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 232 --elevation 23 --zoom 2.5 \
  --target-x 0.55 --target-z 0.45 --target-height 0.62 \
  --sun-azimuth 298 --sun-altitude 24 --json

echo "[13/32] Editor and node graph snapshots (offscreen llvmpipe)"
"$APP_BIN" --snapshot "$OUT/editor.png" \
  --width 1440 --height 900 --select op1 --tool raise --backend vulkan
"$APP_BIN" --snapshot "$OUT/editor-graph.png" \
  --width 1440 --height 900 --select ero1 --tool flatten --backend vulkan
"$APP_BIN" --snapshot "$OUT/editor-min.png" \
  --width 960 --height 640 --select thm1 --tool smooth --backend vulkan

echo "[14/32] Editor mask view and mask/splat panel"
"$APP_BIN" --snapshot "$OUT/editor-mask.png" \
  --width 1440 --height 900 --select msk1 --tool mask --view mask --mask-name highlands --backend vulkan

echo "[15/32] Editor splat view with the mask/splat panel"
"$APP_BIN" --snapshot "$OUT/editor-splat.png" \
  --width 1440 --height 900 --select op1 --tool splat --view splat --material rock --backend vulkan

echo "[16/32] Splat-weighted 3D terrain and texture/colour editor views"
"$APP_BIN" --snapshot "$OUT/splat-terrain.png" \
  --width 1440 --height 900 --select ero1 --tool splat --view splat --material snow --backend vulkan
"$APP_BIN" --open "$WORK/alpine-after.terrane" --snapshot "$OUT/editor-texture.png" \
  --width 1440 --height 900 --view texture --colour-layer ground --backend vulkan
"$APP_BIN" --open "$WORK/alpine-after.terrane" --snapshot "$OUT/editor-textured.png" \
  --width 1440 --height 900 --view terrain --colour-layer snow --backend vulkan

echo "[17/32] River carving, road over hill and mesh objects"
"$BIN" gen --out "$WORK/river.terrane" --generator fbm --frequency 1.7 --octaves 6 \
  --seed 11 --size 1024 --name river-landscape --world-size 4096 --height-scale 170 \
  --sea-level 0 --json >/dev/null
"$BIN" river carve --in "$WORK/river.terrane" --name main \
  --points "0.08,0.32;0.28,0.45;0.5,0.42;0.72,0.55;0.93,0.68" \
  --width 140 --depth 9 --bed-slope 0.004 --meander 32 --meander-frequency 1.6 \
  --bank-falloff 220 --flow-detail 0.55 --mask river --json >/dev/null
"$BIN" gen --out "$WORK/road.terrane" --generator fbm --frequency 2.0 --octaves 7 \
  --seed 17 --size 1024 --name road-landscape --world-size 4096 --height-scale 360 \
  --sea-level 0 --json >/dev/null
"$BIN" road carve --in "$WORK/road.terrane" --name pass \
  --points "0.05,0.74;0.24,0.6;0.48,0.54;0.72,0.38;0.95,0.28" \
  --width 64 --shoulder 20 --mode both --max-cut-slope 1.2 --max-fill-slope 1.2 \
  --crown 0.25 --smoothing 36 --mask road --json >/dev/null
"$BIN" mask export --in "$WORK/river.terrane" --name river --out "$OUT/mask-river.png" --json >/dev/null
"$BIN" mask export --in "$WORK/road.terrane" --name road --out "$OUT/mask-road.png" --json >/dev/null
"$BIN" render --in "$WORK/river.terrane" --out "$OUT/river-carved.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 205 --elevation 30 --zoom 1.3 \
  --target-x 0.5 --target-z 0.48 --sun-azimuth 292 --sun-altitude 25 --json
"$BIN" render --in "$WORK/road.terrane" --out "$OUT/road-over-hill.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 235 --elevation 26 --zoom 1.65 \
  --target-x 0.52 --target-z 0.5 --sun-azimuth 300 --sun-altitude 24 --json

echo "[18/32] Terrain with mesh objects (box, cylinder, cone and imported OBJ)"
"$BIN" gen --out "$WORK/objects.terrane" --generator fbm --frequency 2.2 --octaves 8 \
  --seed 23 --size 1024 --name objects-landscape --world-size 4096 --height-scale 700 \
  --sea-level 0 --json >/dev/null
cat > "$WORK/shrine.obj" <<'OBJ'
# four-sided shrine obelisk
v -1 0 -1
v 1 0 -1
v 1 0 1
v -1 0 1
v -0.6 8 -0.6
v 0.6 8 -0.6
v 0.6 8 0.6
v -0.6 8 0.6
v 0 11 0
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
"$BIN" object add --in "$WORK/objects.terrane" --name lodge --kind box \
  --position "0.43,0.52" --width 170 --depth 110 --height 70 --rotation 25 --json >/dev/null
"$BIN" object add --in "$WORK/objects.terrane" --name watchtower --kind cylinder \
  --position "0.50,0.47" --radius 20 --height 150 --segments 16 --json >/dev/null
"$BIN" object add --in "$WORK/objects.terrane" --name beacon --kind cone \
  --position "0.56,0.55" --radius 42 --height 170 --segments 14 --json >/dev/null
"$BIN" object add --in "$WORK/objects.terrane" --name shrine --kind obj \
  --position "0.37,0.57" --obj "$WORK/shrine.obj" --scale 14 --rotation 15 --json >/dev/null
"$BIN" export --in "$WORK/objects.terrane" --out "$WORK/objects-scene.obj" --format obj \
  --max-vertices 512 --json >/dev/null
"$BIN" export --in "$WORK/objects.terrane" --out "$WORK/objects-scene.stl" --format stl \
  --max-vertices 512 --json >/dev/null
"$BIN" render --in "$WORK/objects.terrane" --out "$OUT/objects-terrain.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 205 --elevation 26 --zoom 3.2 \
  --target-x 0.47 --target-z 0.52 --sun-azimuth 295 --sun-altitude 26 --json

echo "[19/32] Editor river, road and objects views (offscreen llvmpipe)"
"$APP_BIN" --open "$WORK/river.terrane" --snapshot "$OUT/editor-river.png" \
  --width 1440 --height 900 --tool river --view river --backend vulkan
"$APP_BIN" --open "$WORK/road.terrane" --snapshot "$OUT/editor-road.png" \
  --width 1440 --height 900 --tool road --view road --backend vulkan
"$APP_BIN" --open "$WORK/objects.terrane" --snapshot "$OUT/editor-objects.png" \
  --width 1440 --height 900 --tool object --view objects --objects-panel --backend vulkan

echo "[20/32] Prompt-built mountain and river, desert dunes and road over the pass"
"$BIN" prompt --text "snowy mountain ridge with a river valley" --seed 7 \
  --apply --out "$WORK/prompt-mountain.terrane" --size 1024 --json >/dev/null
"$BIN" prompt --text "desert dunes" --seed 7 \
  --apply --out "$WORK/prompt-dunes.terrane" --size 1024 --json >/dev/null
"$BIN" prompt --text "rolling hills with a road over the pass" --seed 7 \
  --apply --out "$WORK/prompt-road.terrane" --size 1024 --json >/dev/null
"$BIN" render --in "$WORK/prompt-mountain.terrane" --out "$OUT/prompt-mountain-river.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 245 --elevation 40 --zoom 1.05 \
  --target-x 0.5 --target-z 0.5 --sun-azimuth 300 --sun-altitude 32 \
  --exaggeration 0.55 --json
"$BIN" render --in "$WORK/prompt-dunes.terrane" --out "$OUT/prompt-desert-dunes.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 220 --elevation 30 --zoom 2.1 \
  --target-x 0.52 --target-z 0.48 --sun-azimuth 300 --sun-altitude 26 --json
"$BIN" render --in "$WORK/prompt-road.terrane" --out "$OUT/prompt-road-pass.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 234 --elevation 38 --zoom 1.75 \
  --target-x 0.52 --target-z 0.48 --sun-azimuth 300 --sun-altitude 30 \
  --exaggeration 0.6 --json

echo "[21/32] Editor Prompt panel proposal snapshot (offline, unapplied)"
"$APP_BIN" --snapshot "$OUT/editor-prompt.png" \
  --width 1440 --height 900 \
  --prompt "snowy mountain ridge with a river valley" --prompt-seed 7 --backend vulkan

echo "[22/32] Prompt-built project info"
"$BIN" info --in "$WORK/prompt-mountain.terrane" --json | head -c 700; echo

echo "[23/32] Tiled build of a 2048x2048 world (2x2 tiles of 1024) and combined render"
"$BIN" tile build --out-dir "$WORK/tiles" --cols 2 --rows 2 --tile-size 1024 \
  --generator fbm --seed 21 --frequency 3.4 --octaves 8 --lacunarity 2.0 --gain 0.5 \
  --name "Tiled highlands" --world-size 8192 --height-scale 1500 --sea-level 0 \
  --ops '[{"op":"blend","layer":{"kind":"generator","generator":{"type":"ridged","seed":44,"frequency":4.2,"octaves":7,"lacunarity":2.1,"gain":0.52,"offset":0.0}},"amount":0.38},{"op":"curve","points":[[0.0,0.0],[0.3,0.22],[0.55,0.55],[0.78,0.84],[1.0,1.0]]}]' \
  --json > "$WORK/tile-build.json"
"$BIN" tile combine --in-dir "$WORK/tiles" --out "$WORK/tiled-world.terrane" --json > "$WORK/tile-combine.json"
"$BIN" render --in "$WORK/tiled-world.terrane" --out "$OUT/tiled-world.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 218 --elevation 33 --zoom 1.06 \
  --sun-azimuth 296 --sun-altitude 28 --exaggeration 0.8 --json

echo "[24/32] Tile render farm (2x2 tiles, 2 jobs) and stitched mosaic"
"$BIN" tile render --in-dir "$WORK/tiles" --out-dir "$WORK/tile-renders" \
  --width 720 --height 450 --mode colour --jobs 2 \
  --azimuth 218 --elevation 52 --zoom 1.0 \
  --sun-azimuth 296 --sun-altitude 30 --exaggeration 0.8 \
  --mosaic "$OUT/tiled-mosaic.png" --json

echo "[25/32] GeoTIFF export and shaded map preview of the tiled world"
"$BIN" export --in "$WORK/tiled-world.terrane" --out "$WORK/tiled-world-geo.tiff" \
  --format geotiff32 --map height --origin-x 500000 --origin-y 4200000 --pixel-size 4 --json
"$BIN" export --in "$WORK/tiled-world.terrane" --out "$WORK/tiled-world-height.exr" \
  --format exr32 --map height --json
mkdir -p "$WORK/geo-maps"
"$BIN" maps --in "$WORK/tiled-world.terrane" --out-dir "$WORK/geo-maps" --maps shaded --json >/dev/null
cp "$WORK/geo-maps/shaded.png" "$OUT/geotiff-map-preview.png"
"$BIN" info --in "$WORK/tiled-world.terrane" --json | head -c 700; echo

echo "[26/32] Fluvial stream-power erosion (D8 flow accumulation and incision)"
"$BIN" gen --out "$WORK/fluvial-base.terrane" --generator fbm --frequency 2.4 --octaves 8 \
  --seed 31 --size 1024 --name fluvial-landscape --world-size 4096 --height-scale 1400 \
  --sea-level 0 --json >/dev/null
"$BIN" process fluvial --in "$WORK/fluvial-base.terrane" --out "$WORK/fluvial.terrane" \
  --iterations 24 --seed 31 --json >/dev/null
"$BIN" render --in "$WORK/fluvial.terrane" --out "$OUT/erosion-fluvial.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 222 --elevation 34 --zoom 1.05 \
  --sun-azimuth 294 --sun-altitude 27 --exaggeration 0.85 --json

echo "[27/32] Coastal wave erosion (fetch, shoaling and shoreline attack)"
"$BIN" gen --out "$WORK/coastal-base.terrane" --generator fbm --frequency 1.8 --octaves 7 \
  --seed 41 --size 1024 --name coastal-landscape --world-size 4096 --height-scale 600 \
  --sea-level 210 --json >/dev/null
"$BIN" process coastal --in "$WORK/coastal-base.terrane" --out "$WORK/coastal.terrane" \
  --iterations 16 --sea-level 0.35 --wave-azimuth-deg 270 --wave-height-m 8 --seed 41 --json >/dev/null
"$BIN" render --in "$WORK/coastal.terrane" --out "$OUT/erosion-coastal.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 214 --elevation 28 --zoom 1.05 \
  --sun-azimuth 288 --sun-altitude 24 --exaggeration 0.9 --json

echo "[28/32] Wind (aeolian) erosion with downwind saltation"
"$BIN" gen --out "$WORK/wind-base.terrane" --generator fbm --frequency 2.8 --octaves 8 \
  --seed 51 --size 1024 --name wind-landscape --world-size 4096 --height-scale 700 \
  --sea-level 0 --json >/dev/null
"$BIN" process wind --in "$WORK/wind-base.terrane" --out "$WORK/wind.terrane" \
  --iterations 24 --wind-azimuth-deg 270 --strength 0.5 --seed 51 --json >/dev/null
"$BIN" render --in "$WORK/wind.terrane" --out "$OUT/erosion-wind.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 228 --elevation 30 --zoom 1.1 \
  --sun-azimuth 300 --sun-altitude 26 --exaggeration 0.9 --json

echo "[29/32] Glacial erosion (ice discharge, abrasion, plucking and till)"
"$BIN" gen --out "$WORK/glacial-base.terrane" --generator fbm --frequency 2.2 --octaves 8 \
  --seed 61 --size 1024 --name glacial-landscape --world-size 4096 --height-scale 1600 \
  --sea-level 0 --json >/dev/null
"$BIN" process glacial --in "$WORK/glacial-base.terrane" --out "$WORK/glacial.terrane" \
  --iterations 24 --snowline 0.45 --seed 61 --json >/dev/null
"$BIN" render --in "$WORK/glacial.terrane" --out "$OUT/erosion-glacial.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 218 --elevation 33 --zoom 1.05 \
  --sun-azimuth 296 --sun-altitude 28 --exaggeration 0.85 --json

echo "[30/32] Snow accumulation (snowfall, wind redistribution and avalanches)"
"$BIN" gen --out "$WORK/snow-base.terrane" --generator fbm --frequency 1.8 --octaves 6 \
  --seed 71 --size 1024 --name snow-landscape --world-size 4096 --height-scale 1500 \
  --sea-level 0 --json >/dev/null
"$BIN" process snow --in "$WORK/snow-base.terrane" --out "$WORK/snow.terrane" \
  --iterations 4 --snowline 0.32 --snowfall 0.03 --wind-strength 0.0 --avalanche-angle-deg 60 --seed 71 --json >/dev/null
"$BIN" render --in "$WORK/snow.terrane" --out "$OUT/erosion-snow.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 224 --elevation 32 --zoom 1.05 \
  --sun-azimuth 292 --sun-altitude 26 --exaggeration 0.85 --json

echo "[31/32] Debris flow (entrainment, yield strength and fan deposition)"
"$BIN" gen --out "$WORK/debris-base.terrane" --generator fbm --frequency 1.6 --octaves 6 \
  --seed 81 --size 1024 --name debris-landscape --world-size 4096 --height-scale 1600 \
  --sea-level 0 --json >/dev/null
"$BIN" process debris --in "$WORK/debris-base.terrane" --out "$WORK/debris.terrane" \
  --iterations 3 --initiation-angle-deg 44 --deposition-angle-deg 18 --flow-rate 0.18 \
  --entrainment 0.25 --max-entrainment 0.004 --seed 81 --json >/dev/null
"$BIN" render --in "$WORK/debris.terrane" --out "$OUT/erosion-debris.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 226 --elevation 31 --zoom 1.1 \
  --sun-azimuth 298 --sun-altitude 25 --exaggeration 0.9 --json

echo "[32/32] Plugin node graph (fBm -> terrain_terrace WASM plugin -> output)"
cat > "$WORK/plugin-graph.json" <<EOF
{
  "format": "terrane-graph",
  "version": 1,
  "nodes": [
    {"id": "gen1", "kind": {"type": "generator", "generator": {"type": "fbm", "seed": 7, "frequency": 2.4, "octaves": 8, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}}, "x": 16.0, "y": 12.0},
    {"id": "plugin1", "kind": {"type": "plugin", "plugin": "$ROOT/examples/plugins/terrain_terrace.wasm", "params": {"seed": 7, "strength": 0.85, "frequency": 0.004, "aux_a": 8.0, "aux_b": 0.012}}, "x": 204.0, "y": 50.0},
    {"id": "out1", "kind": {"type": "output"}, "x": 400.0, "y": 50.0}
  ],
  "connections": [
    {"from": {"node": "gen1", "port": "height"}, "to": {"node": "plugin1", "port": "height"}},
    {"from": {"node": "plugin1", "port": "height"}, "to": {"node": "out1", "port": "height"}}
  ]
}
EOF
"$BIN" graph validate --file "$WORK/plugin-graph.json" --json > "$WORK/plugin-graph-validate.json"
"$BIN" graph run --file "$WORK/plugin-graph.json" --out "$WORK/plugin-graph.terrane" \
  --size 1024 --name plugin-terrace --world-size 4096 --height-scale 900 --seed 7 --json > "$WORK/plugin-graph-run.json"
"$BIN" render --in "$WORK/plugin-graph.terrane" --out "$OUT/plugin-terrace-graph.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 220 --elevation 32 --zoom 1.05 \
  --sun-azimuth 296 --sun-altitude 27 --exaggeration 0.85 --json


ls -la "$OUT"
