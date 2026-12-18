#!/usr/bin/env bash
# Run all Terrane benchmarks (core + render).
# Usage: scripts/bench-all.sh
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bash "$ROOT/scripts/bench-core.sh"
echo
bash "$ROOT/scripts/bench-render.sh"
