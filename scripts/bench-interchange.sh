#!/usr/bin/env bash
# Measure interchange exports (EXR, TIFF, GeoTIFF) and tiled build / split /
# combine / render farm timings. Wall clock from the shell; render farm needs
# a working wgpu adapter (llvmpipe is fine) and is skipped if none is present.
# Usage: scripts/bench-interchange.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-bench-interchange.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

if [ ! -x "$BIN" ]; then
  echo "error: $BIN not found. Build it with: cargo build --release --locked" >&2
  exit 1
fi

TIMEFORMAT='%3R s'

echo "== Prepare 1024x1024 eroded project (for height and derivative map exports) =="
"$BIN" gen --out "$WORK/base.terrane" --generator fbm --frequency 2.6 --octaves 8 \
  --size 1024 --seed 7 --name bench --world-size 4096 --height-scale 1150 --sea-level 69 --json >/dev/null
"$BIN" erode --in "$WORK/base.terrane" --out "$WORK/base.terrane" --preset alpine --seed 7 --json >/dev/null
ls -l "$WORK/base.terrane"

echo
echo "== Raster exports 1024x1024 =="
for spec in "exr16 height" "exr32 height" "tiff16 height" "tiff32 height" "geotiff32 height" "exr32 flow" "tiff32 flow"; do
  set -- $spec
  fmt="$1"; map="$2"
  out="$WORK/out-$fmt-$map.bin"
  extra=""
  if [ "$fmt" = "geotiff32" ]; then
    extra="--origin-x 500000 --origin-y 4200000 --pixel-size 4"
  fi
  echo "-- $fmt $map --"
  # shellcheck disable=SC2086
  time "$BIN" export --in "$WORK/base.terrane" --out "$out" --format "$fmt" --map "$map" $extra --json \
    > "$WORK/export.json"
  grep -E '"(format|map|channels|sample|georeferenced|bytes|elapsed_ms)"' "$WORK/export.json"
  ls -l "$out"
done

echo
echo "== Tile build 4096x4096 as 4x4 tiles of 1024 (fbm + ridged + curve) =="
OPS='[{"op":"blend","layer":{"kind":"generator","generator":{"type":"ridged","seed":44,"frequency":4.2,"octaves":7,"lacunarity":2.1,"gain":0.52,"offset":0.0}},"amount":0.38},{"op":"curve","points":[[0.0,0.0],[0.3,0.22],[0.55,0.55],[0.78,0.84],[1.0,1.0]]}]'
if command -v /usr/bin/time >/dev/null 2>&1; then
  /usr/bin/time -v "$BIN" tile build --out-dir "$WORK/tiles4096" --cols 4 --rows 4 --tile-size 1024 \
    --generator fbm --seed 21 --frequency 3.4 --octaves 8 --lacunarity 2.0 --gain 0.5 \
    --name "Bench 4096" --world-size 8192 --height-scale 1500 --sea-level 0 --ops "$OPS" --json \
    > "$WORK/build4096.json" 2> "$WORK/time4096.txt"
  grep -E "Elapsed \(wall clock\)|Maximum resident set size" "$WORK/time4096.txt"
else
  time "$BIN" tile build --out-dir "$WORK/tiles4096" --cols 4 --rows 4 --tile-size 1024 \
    --generator fbm --seed 21 --frequency 3.4 --octaves 8 --lacunarity 2.0 --gain 0.5 \
    --name "Bench 4096" --world-size 8192 --height-scale 1500 --sea-level 0 --ops "$OPS" --json \
    > "$WORK/build4096.json"
fi
grep -E '"(tile_count|world_width|world_height|peak_tile_bytes|elapsed_ms)"' "$WORK/build4096.json"
du -sh "$WORK/tiles4096"
ls -l "$WORK/tiles4096/tile_r0_c0.terrane" "$WORK/tiles4096/tiles.json"

echo
echo "== Combine 4096x4096 tiles into one project =="
time "$BIN" tile combine --in-dir "$WORK/tiles4096" --out "$WORK/world4096.terrane" --json > "$WORK/combine4096.json"
grep -E '"(width|height|tile_count|bytes|elapsed_ms)"' "$WORK/combine4096.json"
ls -l "$WORK/world4096.terrane"

echo
echo "== Split 4096x4096 project into 4x4 tiles =="
time "$BIN" tile split --in "$WORK/world4096.terrane" --out-dir "$WORK/split4096" --cols 4 --rows 4 --json > "$WORK/split4096.json"
grep -E '"(tile_count|tile_width|tile_height|elapsed_ms)"' "$WORK/split4096.json"
du -sh "$WORK/split4096"

echo
echo "== Tile render farm 2x2 tiles of 512 at 720x450 (llvmpipe if available) =="
"$BIN" tile build --out-dir "$WORK/tiles2" --cols 2 --rows 2 --tile-size 512 \
  --generator fbm --seed 21 --frequency 3.4 --octaves 8 --name "Bench farm" --world-size 4096 --height-scale 900 --json >/dev/null
for jobs in 1 2; do
  echo "-- jobs $jobs --"
  if time "$BIN" tile render --in-dir "$WORK/tiles2" --out-dir "$WORK/farm-$jobs" \
    --width 720 --height 450 --mode colour --jobs "$jobs" --force \
    --mosaic "$WORK/mosaic-$jobs.png" --json > "$WORK/farm-$jobs.json" 2> "$WORK/farm-$jobs.err"; then
    grep -E '"(rendered|skipped|failed|jobs|adapter|backend|elapsed_ms)"' "$WORK/farm-$jobs.json"
    ls -l "$WORK/mosaic-$jobs.png"
  else
    echo "render farm skipped (no usable wgpu adapter): $(head -1 "$WORK/farm-$jobs.err")"
    break
  fi
done
