# Terrane Web 1.3.0-web.11

Released 2026-12-28 at <https://opencodepers.github.io/terrane/>, tag
`web-v1.3.0-web.11`. Source in `web/`, generator in `tools/spectrum2/`.
`terrane-core` moves to 1.3.1 with the workspace version; the `.tes` version 2
format is unchanged, the 512 MiB per-slot budget, the 1,024 MiB grid budget and the 4096²/8192² limits are unchanged.

## What changed

- **Spectrum 2:** the generated token layer (`@adobe/spectrum-tokens` 15.9.1,
  2736 tokens, light and dark, desktop and mobile scales) replaces Primer.
  Every control is an S2 component with default/hover/down/focus/disabled
  states and S2 motion; see `docs/SPECTRUM2.md`.
- **Fonts:** Adobe Clean → Source Sans 3 → Inter; Source Sans 3 and Inter are
  self-hosted with their OFL files (Noto removed). Source Sans 3 draws where
  Adobe Clean is not installed.
- **Layout:** top toolbar, left column (filter, layer cards, parameters,
  two-column action grid), centre viewport with floating bar and hint, right
  node-graph panel, thin status bar; on phones the columns stack in a normal
  scrolling page.
- **Gallery and checks:** `web/gallery.html` shows every component dark and
  light side by side. `web/scripts/check-spectrum2.mjs` enforces generated
  tokens, no hard-coded colours/sizes/spacing and S2 classes on controls.
- **Audit:** `docs/DESIGN_AUDIT.md`.

## Sizes

- Local release wasm: **1,400,723 bytes** (1,367.9 KB).
- Live Pages wasm: **1,399,483 bytes** (1,366.7 KB), SHA-256
  `8cb756e7a72997984dfed550a9fa64ff6ebb51a3277b1fccfb0fa3bd96273d9b`
  (`https://opencodepers.github.io/terrane/build.json`, version 1.3.0-web.11,
  core 1.3.1, commit 173a2e6).
