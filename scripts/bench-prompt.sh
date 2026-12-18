#!/usr/bin/env bash
# Measure prompt-to-heightmap timings: offline keyword proposals, offline
# apply (graph, erosion, carving, splat and albedo), and the mock local-model
# path. All timings are wall clock from the shell. The model path uses a
# loopback mock server (crates/terrane-core/examples/mock_local_model.rs); no
# real model is downloaded or run.
# Usage: scripts/bench-prompt.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${TERRANE_BIN:-$ROOT/target/release/terrane}"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/terrane-bench-prompt.XXXXXX")"
MOCK_PID=""
cleanup() {
  if [ -n "$MOCK_PID" ]; then kill "$MOCK_PID" 2>/dev/null || true; fi
  rm -rf "$WORK"
}
trap cleanup EXIT

if [ ! -x "$BIN" ]; then
  echo "error: $BIN not found. Build it with: cargo build --release --locked" >&2
  exit 1
fi

export PATH="$HOME/.cargo/bin:$PATH"
MOCK="$ROOT/target/release/examples/mock_local_model"
if [ ! -x "$MOCK" ]; then
  cargo build --release --locked -p terrane-core --example mock_local_model \
    --manifest-path "$ROOT/Cargo.toml" >/dev/null
fi

TIMEFORMAT='%3R s'

echo "== Offline proposal preview (no model, no network, preview writes nothing) =="
time "$BIN" prompt --text "snowy mountain ridge with a river valley" --seed 7 --json \
  > "$WORK/propose.json"
grep -E '"(source|preset|disclosure)"' "$WORK/propose.json" | head -3

echo
echo "== Offline apply 512x512: snowy mountain ridge with a river valley =="
time "$BIN" prompt --text "snowy mountain ridge with a river valley" --seed 7 \
  --apply --out "$WORK/mountain-512.terrane" --size 512 --json \
  > "$WORK/apply-mountain-512.json"
"$BIN" info --in "$WORK/mountain-512.terrane" --json > "$WORK/info-mountain-512.json"
ls -l "$WORK/mountain-512.terrane"
grep -E '"(elapsed_ms|width|height|rivers|materials)"' "$WORK/apply-mountain-512.json" | head -6

echo
echo "== Offline apply 1024x1024: snowy mountain ridge with a river valley =="
time "$BIN" prompt --text "snowy mountain ridge with a river valley" --seed 7 \
  --apply --out "$WORK/mountain-1024.terrane" --size 1024 --json \
  > "$WORK/apply-mountain-1024.json"
ls -l "$WORK/mountain-1024.terrane"
grep -E '"(elapsed_ms|width|height|rivers|materials)"' "$WORK/apply-mountain-1024.json" | head -6

echo
echo "== Offline apply 1024x1024: desert dunes =="
time "$BIN" prompt --text "desert dunes" --seed 7 \
  --apply --out "$WORK/dunes-1024.terrane" --size 1024 --json \
  > "$WORK/apply-dunes-1024.json"
ls -l "$WORK/dunes-1024.terrane"
grep -E '"(elapsed_ms|preset|materials)"' "$WORK/apply-dunes-1024.json" | head -4

echo
echo "== Offline apply 1024x1024: rolling hills with a road over the pass =="
time "$BIN" prompt --text "rolling hills with a road over the pass" --seed 7 \
  --apply --out "$WORK/road-1024.terrane" --size 1024 --json \
  > "$WORK/apply-road-1024.json"
ls -l "$WORK/road-1024.terrane"
grep -E '"(elapsed_ms|preset|roads)"' "$WORK/apply-road-1024.json" | head -4

echo
echo "== Deterministic repeat: apply mountain 512 again and compare bits =="
time "$BIN" prompt --text "snowy mountain ridge with a river valley" --seed 7 \
  --apply --out "$WORK/mountain-512-again.terrane" --size 512 --json >/dev/null
cmp "$WORK/mountain-512.terrane" "$WORK/mountain-512-again.terrane" && echo "byte-identical project files"

echo
echo "== Mock local model path (OpenAI-compatible loopback server, preview only) =="
MOCK_PORT=18093
"$MOCK" "$MOCK_PORT" > "$WORK/mock.log" 2>&1 &
MOCK_PID=$!
for _ in $(seq 1 50); do
  if (exec 3<>/dev/tcp/127.0.0.1/$MOCK_PORT) 2>/dev/null; then exec 3>&-; break; fi
  sleep 0.1
done
time "$BIN" prompt --text "snowy mountain ridge with a river valley" --seed 7 \
  --model-endpoint "http://127.0.0.1:$MOCK_PORT/v1/chat/completions" --model mock-local \
  --json > "$WORK/model-propose.json"
grep -E '"(source|model|preset|disclosure)"' "$WORK/model-propose.json" | head -5

echo
echo "== Mock local model path apply 512x512 =="
time "$BIN" prompt --text "snowy mountain ridge with a river valley" --seed 7 \
  --model-endpoint "http://127.0.0.1:$MOCK_PORT/v1/chat/completions" --model mock-local \
  --apply --out "$WORK/model-512.terrane" --size 512 --json > "$WORK/model-apply.json"
ls -l "$WORK/model-512.terrane"
grep -E '"(elapsed_ms|source|model)"' "$WORK/model-apply.json" | head -4

echo
echo "== Project info load (prompt-built 1024x1024 project with graph, mask, river, splat, albedo) =="
time "$BIN" info --in "$WORK/mountain-1024.terrane" --json > "$WORK/info-mountain-1024.json"
head -c 900 "$WORK/info-mountain-1024.json"; echo
