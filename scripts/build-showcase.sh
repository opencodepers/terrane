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

echo "[1/50] Alpine base terrain (1024x1024)"
"$BIN" gen --out "$WORK/alpine-before.terrane" \
  --generator fbm --frequency 2.6 --octaves 8 --lacunarity 2.0 --gain 0.5 \
  --size 1024 --seed 7 --name alpine \
  --world-size 4096 --height-scale 1150 --sea-level 69 \
  --ops '[{"op":"blend","layer":{"kind":"generator","generator":{"type":"ridged","seed":38,"frequency":3.2,"octaves":8,"lacunarity":2.1,"gain":0.52,"offset":0.0}},"amount":0.42},{"op":"curve","points":[[0.0,0.0],[0.3,0.24],[0.55,0.58],[0.78,0.86],[1.0,1.0]]},{"op":"autolevel","low_percentile":0.5,"high_percentile":99.5}]'

echo "[2/50] Erosion before render"
"$BIN" render --in "$WORK/alpine-before.terrane" --out "$OUT/erosion-before.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 205 --elevation 27 --zoom 1.04 \
  --sun-azimuth 295 --sun-altitude 26 --json

echo "[3/50] Hydraulic and thermal erosion"
cp "$WORK/alpine-before.terrane" "$WORK/alpine-after.terrane"
"$BIN" erode --in "$WORK/alpine-after.terrane" --out "$WORK/alpine-after.terrane" \
  --preset alpine --seed 7 --json
"$BIN" thermal --in "$WORK/alpine-after.terrane" --out "$WORK/alpine-after.terrane" \
  --talus 34 --iterations 24 --strata 9 --json

echo "[4/50] Erosion after render (same camera)"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/erosion-after.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 205 --elevation 27 --zoom 1.04 \
  --sun-azimuth 295 --sun-altitude 26 --json

echo "[5/50] Island colour render"
"$BIN" new --preset island --size 1024 --seed 7 --out "$WORK/island.terrane" --json
"$BIN" render --in "$WORK/island.terrane" --out "$OUT/colour.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 208 --elevation 28 --zoom 1.42 \
  --sun-azimuth 290 --sun-altitude 27 --json

echo "[6/50] Shaded relief render"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/shaded.png" \
  --mode shaded --width 1280 --height 800 \
  --azimuth 225 --elevation 25 --zoom 1.25 \
  --target-x 0.52 --target-z 0.47 --sun-azimuth 300 --sun-altitude 25 --json

echo "[7/50] Flow accumulation map"
"$BIN" new --preset island --size 768 --seed 7 --out "$WORK/island768.terrane" --json
mkdir -p "$WORK/maps"
"$BIN" maps --in "$WORK/island768.terrane" --out-dir "$WORK/maps" --maps flow --json
cp "$WORK/maps/flow.png" "$OUT/flow.png"

echo "[8/50] Close-up of eroded ridges"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/ridges-closeup.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 232 --elevation 23 --zoom 2.7 \
  --target-x 0.55 --target-z 0.45 --target-height 0.62 \
  --sun-azimuth 298 --sun-altitude 24 --json

echo "[9/50] Large overview, wireframe and masks/splats"
"$BIN" render --in "$WORK/island.terrane" --out "$OUT/overview-large.png" \
  --mode colour --width 1600 --height 900 \
  --azimuth 190 --elevation 33 --zoom 1.24 \
  --sun-azimuth 285 --sun-altitude 29 --json
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/wireframe.png" \
  --mode wireframe --width 1280 --height 800 \
  --azimuth 210 --elevation 30 --zoom 1.05 --wire-stride 4 \
  --sun-azimuth 295 --sun-altitude 28 --json

echo "[10/50] Mask previews and splat-weighted terrain data"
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

echo "[11/50] Import PNG textures, build the albedo stack and bake material channels"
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
"$BIN" info --in "$WORK/alpine-after.terrane" --json > "$WORK/alpine-info.json"
head -c 1200 "$WORK/alpine-info.json"; echo

echo "[12/50] Textured and colour-splatted terrain renders"
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/textured-terrain.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 205 --elevation 27 --zoom 1.04 \
  --sun-azimuth 295 --sun-altitude 26 --json
"$BIN" render --in "$WORK/alpine-after.terrane" --out "$OUT/textured-closeup.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 232 --elevation 23 --zoom 2.5 \
  --target-x 0.55 --target-z 0.45 --target-height 0.62 \
  --sun-azimuth 298 --sun-altitude 24 --json

echo "[13/50] Editor and node graph snapshots (offscreen llvmpipe)"
"$APP_BIN" --snapshot "$OUT/editor.png" \
  --width 1440 --height 900 --select op1 --tool raise --backend vulkan
"$APP_BIN" --snapshot "$OUT/editor-graph.png" \
  --width 1440 --height 900 --select ero1 --tool flatten --backend vulkan
"$APP_BIN" --snapshot "$OUT/editor-min.png" \
  --width 960 --height 640 --select thm1 --tool smooth --backend vulkan

echo "[14/50] Editor mask view and mask/splat panel"
"$APP_BIN" --snapshot "$OUT/editor-mask.png" \
  --width 1440 --height 900 --select msk1 --tool mask --view mask --mask-name highlands --backend vulkan

echo "[15/50] Editor splat view with the mask/splat panel"
"$APP_BIN" --snapshot "$OUT/editor-splat.png" \
  --width 1440 --height 900 --select op1 --tool splat --view splat --material rock --backend vulkan

echo "[16/50] Splat-weighted 3D terrain and texture/colour editor views"
"$APP_BIN" --snapshot "$OUT/splat-terrain.png" \
  --width 1440 --height 900 --select ero1 --tool splat --view splat --material snow --backend vulkan
"$APP_BIN" --open "$WORK/alpine-after.terrane" --snapshot "$OUT/editor-texture.png" \
  --width 1440 --height 900 --view texture --colour-layer ground --backend vulkan
"$APP_BIN" --open "$WORK/alpine-after.terrane" --snapshot "$OUT/editor-textured.png" \
  --width 1440 --height 900 --view terrain --colour-layer snow --backend vulkan

echo "[17/50] River carving, road over hill and mesh objects"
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

echo "[18/50] Terrain with mesh objects (box, cylinder, cone and imported OBJ)"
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

echo "[19/50] Editor river, road and objects views (offscreen llvmpipe)"
"$APP_BIN" --open "$WORK/river.terrane" --snapshot "$OUT/editor-river.png" \
  --width 1440 --height 900 --tool river --view river --backend vulkan
"$APP_BIN" --open "$WORK/road.terrane" --snapshot "$OUT/editor-road.png" \
  --width 1440 --height 900 --tool road --view road --backend vulkan
"$APP_BIN" --open "$WORK/objects.terrane" --snapshot "$OUT/editor-objects.png" \
  --width 1440 --height 900 --tool object --view objects --objects-panel --backend vulkan

echo "[20/50] Prompt-built mountain and river, desert dunes and road over the pass"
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

echo "[21/50] Editor Prompt panel proposal snapshot (offline, unapplied)"
"$APP_BIN" --snapshot "$OUT/editor-prompt.png" \
  --width 1440 --height 900 \
  --prompt "snowy mountain ridge with a river valley" --prompt-seed 7 --backend vulkan

echo "[22/50] Prompt-built project info"
"$BIN" info --in "$WORK/prompt-mountain.terrane" --json > "$WORK/prompt-info.json"
head -c 700 "$WORK/prompt-info.json"; echo

echo "[23/50] Tiled build of a 2048x2048 world (2x2 tiles of 1024) and combined render"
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

echo "[24/50] Tile render farm (2x2 tiles, 2 jobs) and stitched mosaic"
"$BIN" tile render --in-dir "$WORK/tiles" --out-dir "$WORK/tile-renders" \
  --width 720 --height 450 --mode colour --jobs 2 \
  --azimuth 218 --elevation 52 --zoom 1.0 \
  --sun-azimuth 296 --sun-altitude 30 --exaggeration 0.8 \
  --mosaic "$OUT/tiled-mosaic.png" --json

echo "[25/50] GeoTIFF export and shaded map preview of the tiled world"
"$BIN" export --in "$WORK/tiled-world.terrane" --out "$WORK/tiled-world-geo.tiff" \
  --format geotiff32 --map height --origin-x 500000 --origin-y 4200000 --pixel-size 4 --json
"$BIN" export --in "$WORK/tiled-world.terrane" --out "$WORK/tiled-world-height.exr" \
  --format exr32 --map height --json
mkdir -p "$WORK/geo-maps"
"$BIN" maps --in "$WORK/tiled-world.terrane" --out-dir "$WORK/geo-maps" --maps shaded --json >/dev/null
cp "$WORK/geo-maps/shaded.png" "$OUT/geotiff-map-preview.png"
"$BIN" info --in "$WORK/tiled-world.terrane" --json > "$WORK/tiled-info.json"
head -c 700 "$WORK/tiled-info.json"; echo

echo "[26/50] Fluvial stream-power erosion (D8 flow accumulation and incision)"
"$BIN" gen --out "$WORK/fluvial-base.terrane" --generator fbm --frequency 2.4 --octaves 8 \
  --seed 31 --size 1024 --name fluvial-landscape --world-size 4096 --height-scale 1400 \
  --sea-level 0 --json >/dev/null
"$BIN" process fluvial --in "$WORK/fluvial-base.terrane" --out "$WORK/fluvial.terrane" \
  --iterations 24 --seed 31 --json >/dev/null
"$BIN" render --in "$WORK/fluvial.terrane" --out "$OUT/erosion-fluvial.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 222 --elevation 34 --zoom 1.05 \
  --sun-azimuth 294 --sun-altitude 27 --exaggeration 0.85 --json

echo "[27/50] Coastal wave erosion (fetch, shoaling and shoreline attack)"
"$BIN" gen --out "$WORK/coastal-base.terrane" --generator fbm --frequency 1.8 --octaves 7 \
  --seed 41 --size 1024 --name coastal-landscape --world-size 4096 --height-scale 600 \
  --sea-level 210 --json >/dev/null
"$BIN" process coastal --in "$WORK/coastal-base.terrane" --out "$WORK/coastal.terrane" \
  --iterations 16 --sea-level 0.35 --wave-azimuth-deg 270 --wave-height-m 8 --seed 41 --json >/dev/null
"$BIN" render --in "$WORK/coastal.terrane" --out "$OUT/erosion-coastal.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 214 --elevation 28 --zoom 1.05 \
  --sun-azimuth 288 --sun-altitude 24 --exaggeration 0.9 --json

echo "[28/50] Wind (aeolian) erosion with downwind saltation"
"$BIN" gen --out "$WORK/wind-base.terrane" --generator fbm --frequency 2.8 --octaves 8 \
  --seed 51 --size 1024 --name wind-landscape --world-size 4096 --height-scale 700 \
  --sea-level 0 --json >/dev/null
"$BIN" process wind --in "$WORK/wind-base.terrane" --out "$WORK/wind.terrane" \
  --iterations 24 --wind-azimuth-deg 270 --strength 0.5 --seed 51 --json >/dev/null
"$BIN" render --in "$WORK/wind.terrane" --out "$OUT/erosion-wind.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 228 --elevation 30 --zoom 1.1 \
  --sun-azimuth 300 --sun-altitude 26 --exaggeration 0.9 --json

echo "[29/50] Glacial erosion (ice discharge, abrasion, plucking and till)"
"$BIN" gen --out "$WORK/glacial-base.terrane" --generator fbm --frequency 2.2 --octaves 8 \
  --seed 61 --size 1024 --name glacial-landscape --world-size 4096 --height-scale 1600 \
  --sea-level 0 --json >/dev/null
"$BIN" process glacial --in "$WORK/glacial-base.terrane" --out "$WORK/glacial.terrane" \
  --iterations 24 --snowline 0.45 --seed 61 --json >/dev/null
"$BIN" render --in "$WORK/glacial.terrane" --out "$OUT/erosion-glacial.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 218 --elevation 33 --zoom 1.05 \
  --sun-azimuth 296 --sun-altitude 28 --exaggeration 0.85 --json

echo "[30/50] Snow accumulation (snowfall, wind redistribution and avalanches)"
"$BIN" gen --out "$WORK/snow-base.terrane" --generator fbm --frequency 1.8 --octaves 6 \
  --seed 71 --size 1024 --name snow-landscape --world-size 4096 --height-scale 1500 \
  --sea-level 0 --json >/dev/null
"$BIN" process snow --in "$WORK/snow-base.terrane" --out "$WORK/snow.terrane" \
  --iterations 4 --snowline 0.32 --snowfall 0.03 --wind-strength 0.0 --avalanche-angle-deg 60 --seed 71 --json >/dev/null
"$BIN" render --in "$WORK/snow.terrane" --out "$OUT/erosion-snow.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 224 --elevation 32 --zoom 1.05 \
  --sun-azimuth 292 --sun-altitude 26 --exaggeration 0.85 --json

echo "[31/50] Debris flow (entrainment, yield strength and fan deposition)"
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

echo "[32/50] Plugin node graph (fBm -> terrain_terrace WASM plugin -> output)"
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

echo "[33/50] Editor snapshot with the full v1.0.0 node set (all node kinds, plugin selected)"
cat > "$WORK/full-node-graph.json" <<EOF
{
  "format": "terrane-graph",
  "version": 1,
  "nodes": [
    {"id": "gen1", "kind": {"type": "generator", "generator": {"type": "fbm", "seed": 7, "frequency": 2.4, "octaves": 7, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}}, "x": 12.0, "y": 8.0},
    {"id": "op1", "kind": {"type": "operation", "op": {"op": "blend", "layer": {"kind": "generator", "generator": {"type": "ridged", "seed": 38, "frequency": 3.2, "octaves": 7, "lacunarity": 2.1, "gain": 0.52, "offset": 0.0}}, "amount": 0.35}}, "x": 172.0, "y": 8.0},
    {"id": "ero1", "kind": {"type": "erosion"}, "x": 12.0, "y": 92.0},
    {"id": "thm1", "kind": {"type": "thermal", "strata": 9}, "x": 172.0, "y": 92.0},
    {"id": "proc1", "kind": {"type": "process", "params": {"operator": "fluvial", "iterations": 8, "precipitation": 1.0, "erodibility": 0.04, "m": 0.5, "n": 1.0, "dt": 1.0, "deposition_rate": 0.25, "max_incision": 0.02, "seed": 7}}, "x": 12.0, "y": 176.0},
    {"id": "plugin1", "kind": {"type": "plugin", "plugin": "$ROOT/examples/plugins/terrain_terrace.wasm", "params": {"seed": 7, "strength": 0.7, "frequency": 0.006, "aux_a": 7.0, "aux_b": 0.012}}, "x": 172.0, "y": 176.0},
    {"id": "out1", "kind": {"type": "output"}, "x": 12.0, "y": 260.0},
    {"id": "tile1", "kind": {"type": "tile", "generator": {"type": "fbm", "seed": 21, "frequency": 3.0, "octaves": 6, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}, "cols": 2, "rows": 2}, "x": 172.0, "y": 260.0},
    {"id": "scalar1", "kind": {"type": "scalar", "value": 0.5}, "x": 12.0, "y": 344.0},
    {"id": "mask1", "kind": {"type": "mask", "value": 0.5}, "x": 172.0, "y": 344.0},
    {"id": "mgen1", "kind": {"type": "mask_generator", "generator": {"type": "slope", "min_deg": 5.0, "max_deg": 55.0}}, "x": 12.0, "y": 428.0},
    {"id": "mop1", "kind": {"type": "mask_operation", "op": {"op": "invert"}}, "x": 172.0, "y": 428.0}
  ],
  "connections": [
    {"from": {"node": "gen1", "port": "height"}, "to": {"node": "op1", "port": "height"}},
    {"from": {"node": "op1", "port": "height"}, "to": {"node": "ero1", "port": "height"}},
    {"from": {"node": "ero1", "port": "height"}, "to": {"node": "thm1", "port": "height"}},
    {"from": {"node": "thm1", "port": "height"}, "to": {"node": "proc1", "port": "height"}},
    {"from": {"node": "proc1", "port": "height"}, "to": {"node": "plugin1", "port": "height"}},
    {"from": {"node": "plugin1", "port": "height"}, "to": {"node": "out1", "port": "height"}}
  ]
}
EOF
"$BIN" graph validate --file "$WORK/full-node-graph.json" --json > "$WORK/full-node-validate.json"
"$BIN" graph run --file "$WORK/full-node-graph.json" --out "$WORK/full-node.terrane" \
  --size 512 --name full-node-set --world-size 4096 --height-scale 1150 --seed 7 --json > "$WORK/full-node-run.json"
"$APP_BIN" --open "$WORK/full-node.terrane" --snapshot "$OUT/editor-full-node-set.png" \
  --width 1280 --height 800 --select plugin1

echo "[34/50] Editor snapshot with the Tile node selected"
"$APP_BIN" --open "$WORK/full-node.terrane" --snapshot "$OUT/editor-tile-node.png" \
  --width 1280 --height 800 --select tile1

echo "[35/50] Migrated v5 project (terrane migrate) rendered"
cp "$ROOT/crates/terrane-core/tests/fixtures/v5-alpine.terrane" "$WORK/alpine-v5.terrane"
"$BIN" migrate --in "$WORK/alpine-v5.terrane" --out "$WORK/alpine-migrated.terrane" --json
"$BIN" render --in "$WORK/alpine-migrated.terrane" --out "$OUT/migrated-project.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 214 --elevation 30 --zoom 1.12 \
  --sun-azimuth 294 --sun-altitude 27 --exaggeration 0.9 --json

echo "[36/50] Editor headless render and OBJ export (same path as the Render/Export buttons)"
"$APP_BIN" --open "$WORK/full-node.terrane" --render-out "$OUT/editor-rendered-export.png" \
  --width 1280 --height 800
"$APP_BIN" --open "$WORK/full-node.terrane" --export-obj "$WORK/editor-export.obj" --max-vertices 60000
wc -l "$WORK/editor-export.obj"

echo "[37/50] Tile node graph (fBm tile 2x2 -> output) rendered"
cat > "$WORK/tile-node-graph.json" <<EOF
{
  "format": "terrane-graph",
  "version": 1,
  "nodes": [
    {"id": "tile1", "kind": {"type": "tile", "generator": {"type": "fbm", "seed": 21, "frequency": 3.0, "octaves": 7, "lacunarity": 2.0, "gain": 0.5, "offset": 0.0}, "cols": 2, "rows": 2}, "x": 16.0, "y": 12.0},
    {"id": "out1", "kind": {"type": "output"}, "x": 240.0, "y": 12.0}
  ],
  "connections": [
    {"from": {"node": "tile1", "port": "height"}, "to": {"node": "out1", "port": "height"}}
  ]
}
EOF
"$BIN" graph validate --file "$WORK/tile-node-graph.json" --json > "$WORK/tile-node-validate.json"
"$BIN" graph run --file "$WORK/tile-node-graph.json" --out "$WORK/tile-node.terrane" \
  --size 512 --name tile-node --world-size 4096 --height-scale 1150 --seed 21 --json > "$WORK/tile-node-run.json"
"$BIN" render --in "$WORK/tile-node.terrane" --out "$OUT/tile-node-render.png" \
  --mode colour --width 1280 --height 800 \
  --azimuth 218 --elevation 31 --zoom 1.05 \
  --sun-azimuth 296 --sun-altitude 27 --exaggeration 0.85 --json

echo "[38/50] Normal-map generator (alpine after erosion, strength 2.0) and protect mask"
mkdir -p "$WORK/v110-maps"
"$BIN" maps --in "$WORK/alpine-after.terrane" --out-dir "$WORK/v110-maps" --maps normal --normal-strength 2.0 --json >/dev/null
cp "$WORK/v110-maps/normal.png" "$OUT/normal-map.png"
"$BIN" mask generate --in "$WORK/road.terrane" --name protect --kind protect --margin-m 2 --feather-m 12 --json >/dev/null
"$BIN" mask export --in "$WORK/road.terrane" --name protect --out "$OUT/mask-protect.png" --json >/dev/null

echo "[39/50] Protected erosion: road terrain eroded with --protect keeps the carved road corridor"
cp "$WORK/road.terrane" "$WORK/road-protected.terrane"
"$BIN" erode --in "$WORK/road-protected.terrane" --out "$WORK/road-protected.terrane" \
  --droplets 40000 --max-steps 30 --brush-radius 2 --seed 7 \
  --protect --protect-margin-m 2 --protect-feather-m 12 --json >/dev/null
"$BIN" render --in "$WORK/road-protected.terrane" --out "$OUT/protected-road.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 235 --elevation 26 --zoom 1.65 \
  --target-x 0.52 --target-z 0.5 --sun-azimuth 300 --sun-altitude 24 --json

echo "[40/50] STL import: ASCII obelisk mesh placed on terrain and rendered"
cat > "$WORK/obelisk.stl" <<'STL'
solid obelisk
facet normal 0 -0.6 0.8
outer loop
vertex -1.5 0 1.5
vertex 1.5 0 1.5
vertex 0 12 0
endloop
endfacet
facet normal 0.6 0 0.8
outer loop
vertex 1.5 0 1.5
vertex 1.5 0 -1.5
vertex 0 12 0
endloop
endfacet
facet normal 0 0.6 0.8
outer loop
vertex 1.5 0 -1.5
vertex -1.5 0 -1.5
vertex 0 12 0
endloop
endfacet
facet normal -0.6 0 0.8
outer loop
vertex -1.5 0 -1.5
vertex -1.5 0 1.5
vertex 0 12 0
endloop
endfacet
facet normal 0 -1 0
outer loop
vertex -1.5 0 -1.5
vertex 1.5 0 -1.5
vertex 1.5 0 1.5
endloop
endfacet
facet normal 0 -1 0
outer loop
vertex -1.5 0 -1.5
vertex 1.5 0 1.5
vertex -1.5 0 1.5
endloop
endfacet
endsolid obelisk
STL
"$BIN" object add --in "$WORK/objects.terrane" --name obelisk --kind stl \
  --position "0.60,0.44" --stl "$WORK/obelisk.stl" --scale 20 --rotation 20 --json >/dev/null
"$BIN" render --in "$WORK/objects.terrane" --out "$OUT/stl-monument.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 205 --elevation 26 --zoom 2.9 \
  --target-x 0.52 --target-z 0.49 --sun-azimuth 295 --sun-altitude 26 --json

echo "[41/50] Editor Primer light theme snapshot (--theme light)"
"$APP_BIN" --open "$WORK/alpine-after.terrane" --snapshot "$OUT/editor-light.png" \
  --width 1440 --height 900 --view terrain --colour-layer snow --theme light --backend vulkan

echo "[42/50] Public GPU benchmark suite output on this VM (llvmpipe)"
"$BIN" tile build --out-dir "$WORK/bench-tiles" --cols 2 --rows 2 --tile-size 256 \
  --generator fbm --seed 7 --name gpu-tiles --world-size 4096 --height-scale 1150 --json >/dev/null
scripts/bench-gpu.sh --size 1024 --out "$OUT/gpu-bench-vm.txt"

echo "[43/50] Mesh CSG (union, subtract, duplicate) and terrain CSG (subtract crater, union mesa)"
"$BIN" new --out "$WORK/csg.terrane" --size 1024 --world-size 4096 --height-scale 300 \
  --fill 0.5 --seed 1 --name csg-studio --json >/dev/null
"$BIN" object add --in "$WORK/csg.terrane" --name block --kind box \
  --position "0.40,0.50" --width 260 --depth 200 --height 260 --rotation 15 --json >/dev/null
"$BIN" object add --in "$WORK/csg.terrane" --name bore --kind cylinder \
  --position "0.40,0.50" --radius 80 --height 300 --segments 24 --json >/dev/null
"$BIN" object csg --in "$WORK/csg.terrane" --op subtract --a block --b bore \
  --name block_cut --json >/dev/null
"$BIN" object remove --in "$WORK/csg.terrane" --name block --json >/dev/null
"$BIN" object remove --in "$WORK/csg.terrane" --name bore --json >/dev/null
"$BIN" object add --in "$WORK/csg.terrane" --name pillar --kind cylinder \
  --position "0.57,0.50" --radius 90 --height 240 --segments 24 --json >/dev/null
"$BIN" object add --in "$WORK/csg.terrane" --name cap --kind box \
  --position "0.57,0.50" --width 230 --depth 230 --height 80 --json >/dev/null
"$BIN" object csg --in "$WORK/csg.terrane" --op union --a pillar --b cap \
  --name pillar_cap --json >/dev/null
"$BIN" object remove --in "$WORK/csg.terrane" --name pillar --json >/dev/null
"$BIN" object remove --in "$WORK/csg.terrane" --name cap --json >/dev/null
"$BIN" object add --in "$WORK/csg.terrane" --name spire --kind cone \
  --position "0.48,0.57" --radius 70 --height 220 --segments 20 --json >/dev/null
"$BIN" object duplicate --in "$WORK/csg.terrane" --name spire --new-name spire_twin --json >/dev/null
"$BIN" object move --in "$WORK/csg.terrane" --name spire_twin --position "0.64,0.57" \
  --rotation-z 0 --scale-x 1.2 --json >/dev/null
"$BIN" render --in "$WORK/csg.terrane" --out "$OUT/csg-mesh.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 205 --elevation 28 --zoom 3.0 \
  --target-x 0.51 --target-z 0.52 --sun-azimuth 295 --sun-altitude 28 --json
cp "$WORK/alpine-after.terrane" "$WORK/terrain-csg.terrane"
"$BIN" object add --in "$WORK/terrain-csg.terrane" --name crater --kind cylinder \
  --position "0.42,0.52" --radius 170 --height 320 --segments 28 --json >/dev/null
"$BIN" object move --in "$WORK/terrain-csg.terrane" --name crater --offset=-130 --json >/dev/null
"$BIN" object csg --in "$WORK/terrain-csg.terrane" --op subtract --a crater --b terrain --json >/dev/null
"$BIN" object remove --in "$WORK/terrain-csg.terrane" --name crater --json >/dev/null
"$BIN" object add --in "$WORK/terrain-csg.terrane" --name mesa --kind box \
  --position "0.60,0.47" --width 520 --depth 420 --height 380 --rotation 20 --json >/dev/null
"$BIN" object move --in "$WORK/terrain-csg.terrane" --name mesa --offset=-40 --json >/dev/null
"$BIN" object csg --in "$WORK/terrain-csg.terrane" --op union --a mesa --b terrain --json >/dev/null
"$BIN" render --in "$WORK/terrain-csg.terrane" --out "$OUT/csg-terrain.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 218 --elevation 32 --zoom 1.35 \
  --target-x 0.52 --target-z 0.5 --sun-azimuth 296 --sun-altitude 27 --json

echo "[44/50] Objects panel and live viewport objects with selection outline (Primer dark)"
"$APP_BIN" --open "$WORK/csg.terrane" --snapshot "$OUT/editor-objects-csg-dark.png" \
  --width 1440 --height 900 --objects-panel --select-object pillar_cap --view terrain --backend vulkan

echo "[45/50] Objects panel and live viewport objects with selection outline (Primer light)"
"$APP_BIN" --open "$WORK/csg.terrane" --snapshot "$OUT/editor-objects-csg-light.png" \
  --width 1440 --height 900 --objects-panel --select-object pillar_cap --theme light --view terrain --backend vulkan

echo "[46/50] Material layers panel with weight thumbnails (Primer dark and light)"
cp "$WORK/alpine-after.terrane" "$WORK/materials.terrane"
"$BIN" material add --in "$WORK/materials.terrane" --name sand --json >/dev/null
"$BIN" material add --in "$WORK/materials.terrane" --name dirt --json >/dev/null
"$BIN" material texture --in "$WORK/materials.terrane" --name rock --kind albedo --texture ground --json >/dev/null
"$BIN" material texture --in "$WORK/materials.terrane" --name grass --kind roughness --texture rough --json >/dev/null
"$BIN" material auto --in "$WORK/materials.terrane" --json >/dev/null
"$BIN" material export --in "$WORK/materials.terrane" --out-dir "$WORK/material-maps" --prefix material --json >/dev/null
cp "$WORK/material-maps/material-albedo.png" "$OUT/material-albedo.png"
cp "$WORK/material-maps/material-normal.png" "$OUT/material-normal.png"
"$APP_BIN" --open "$WORK/materials.terrane" --snapshot "$OUT/editor-materials-dark.png" \
  --width 1440 --height 900 --materials-panel --select-material rock --view terrain --backend vulkan
"$APP_BIN" --open "$WORK/materials.terrane" --snapshot "$OUT/editor-materials-light.png" \
  --width 1440 --height 900 --materials-panel --select-material rock --theme light --view terrain --backend vulkan

echo "[47/50] Map viewer panel: flow and sediment views and 16-bit export"
"$APP_BIN" --open "$WORK/alpine-after.terrane" --snapshot "$OUT/editor-map-flow.png" \
  --width 1440 --height 900 --map-panel --map-view flow --view terrain --backend vulkan
"$APP_BIN" --open "$WORK/alpine-after.terrane" --snapshot "$OUT/editor-map-sediment.png" \
  --width 1440 --height 900 --map-panel --map-view sediment --view terrain --backend vulkan

echo "[48/50] Sediment map PNG8 and PNG16 maps output"
mkdir -p "$WORK/v130-maps8" "$WORK/v130-maps16"
"$BIN" maps --in "$WORK/alpine-after.terrane" --out-dir "$WORK/v130-maps8" --maps sediment,flow --json >/dev/null
"$BIN" maps --in "$WORK/alpine-after.terrane" --out-dir "$WORK/v130-maps16" --maps sediment --format png16 --json >/dev/null
cp "$WORK/v130-maps8/sediment.png" "$OUT/sediment-map.png"
cp "$WORK/v130-maps16/sediment.png" "$OUT/sediment-map-16.png"

echo "[49/50] Flat pad protection with a river carved across it (pad centre stays flat)"
cp "$WORK/alpine-after.terrane" "$WORK/pad.terrane"
"$BIN" pad add --in "$WORK/pad.terrane" --name camp --x 0.5 --y 0.5 --radius-m 260 --falloff-m 120 --json >/dev/null
"$BIN" river carve --in "$WORK/pad.terrane" --name main --points "0.1,0.5;0.9,0.5" --width 60 --depth 18 --json >/dev/null
"$BIN" render --in "$WORK/pad.terrane" --out "$OUT/protected-pad.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 218 --elevation 28 --zoom 2.5 \
  --target-x 0.5 --target-z 0.5 --sun-azimuth 296 --sun-altitude 26 --json

echo "[50/50] glTF/GLB whole-scene export re-imported as an object (round-trip render)"
"$BIN" export --in "$WORK/materials.terrane" --out "$WORK/scene.glb" --format glb --json >/dev/null
"$BIN" new --out "$WORK/gltf-scene.terrane" --size 512 --seed 1 --world-size 4096 --height-scale 1150 --fill 0.0 --name gltf-scene --json >/dev/null
"$BIN" object add --in "$WORK/gltf-scene.terrane" --name imported --kind gltf --gltf "$WORK/scene.glb" --position 0.5,0.5 --no-snap --json >/dev/null
"$BIN" render --in "$WORK/gltf-scene.terrane" --out "$OUT/gltf-roundtrip.png" \
  --mode colour --width 1440 --height 900 \
  --azimuth 205 --elevation 27 --zoom 1.05 \
  --target-x 0.5 --target-z 0.5 --sun-azimuth 295 --sun-altitude 26 --json

ls -la "$OUT"
