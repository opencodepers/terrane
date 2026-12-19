#!/usr/bin/env bash
# Run all Terrane benchmarks (core, render, editor, masks/splats, textures, carving/objects, prompt, interchange and extended erosion/plugins).
# Usage: scripts/bench-all.sh
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bash "$ROOT/scripts/bench-core.sh"
echo
bash "$ROOT/scripts/bench-render.sh"
echo
bash "$ROOT/scripts/bench-editor.sh"
echo
bash "$ROOT/scripts/bench-masks.sh"
echo
bash "$ROOT/scripts/bench-textures.sh"
echo
bash "$ROOT/scripts/bench-carve.sh"
echo
bash "$ROOT/scripts/bench-prompt.sh"
echo
bash "$ROOT/scripts/bench-interchange.sh"
echo
bash "$ROOT/scripts/bench-erosion.sh"
