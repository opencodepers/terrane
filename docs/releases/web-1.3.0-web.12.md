# Terrane Web 1.3.0-web.12

Released 2026-12-28 at <https://opencodepers.github.io/terrane/>, tag
`web-v1.3.0-web.12`. Source in `web/`, generator in `tools/spectrum2/`.
`terrane-core` moves to 1.3.2 with the workspace version; save formats,
budgets and limits are unchanged.

## What changed

- Generated token layer now carries Tier 2 semantic tokens (47 colour roles,
  36 sizes, compact density) and Tier 3 component tokens (79) from the same
  pinned JSON; the desktop Rust token file is generated from the same source.
- New web primitives in `web/src/s2.css`: segmented control, combobox,
  disclosure, split pane, table, badge, list, status bar, toolbar, panel
  header, node card, switch/checkbox label rows, section.
- `web/workbench.html`: every primitive in every state, dark and light,
  comfortable and compact.
- App: graph node cards use measured truncation in reserved rows with
  tooltips; density toggle in the top bar (persisted); banner link hit height;
  status copy fix; mobile canvas hint wraps and sits above the floating bar;
  workbench link in the status dialog.
- Checks: `check-spectrum2.mjs` adds tier, desktop token-use, workbench
  coverage and golden checks.

## Sizes

- Local release wasm bytes and SHA-256 are recorded in the release notes at
  publish time; the wasm is unchanged by this release except the core version
  string.
