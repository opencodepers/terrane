# Terrane Spectrum 2 design audit

A visual audit of every Terrane screen in the web build (1440×900 desktop and
390×844 mobile, dark and light) after the Spectrum 2 rebuild, plus the desktop
app changes that could be checked from this machine. Images are in
`docs/measurements/`.

## Design-system turn, v1.3.2 (2026-12-28)

Second audit pass, run before any v1.4.0 feature work on both surfaces: the
merged Chrome-free web build at 1440×900 and 390×844, dark and light,
comfortable and compact; and the desktop app rendered through its real
offscreen wgpu path (`terrane-app --snapshot` / `--workbench`, lavapipe
Vulkan) at 1440×1140 and 1440×900, dark and light, comfortable and compact.
Images: `docs/measurements/before-*.png` (web before), `docs/measurements/
app-*.png` and `docs/measurements/workbench-*.png` (after).

### Defects found in the first pass and fixed this turn

| # | Defect (screen) | Cause | Fix in tokens / primitives | Evidence |
|---|---|---|---|---|
| 1 | Web graph node title and sub-label printed on top of each other and clipped at the card edge (all 5 nodes, desktop and mobile) | `drawGraph` drew a fixed 44 px card with title baseline and sub baseline 14 px apart, no measurement, no ellipsis | `node_card` geometry: 52 px card, reserved title row (baseline 19) and sub row (baseline 38), measured `fitSvgText` ellipsis in Source Sans 3 metrics, full text in `<title>` tooltip, `.s2-NodeCard` class on the SVG group | `before-desktop-dark-1440.png` → `app-desktop-1440-dark.png` |
| 2 | Banner "What works and what is missing" link had an 18 px hit height | Inline link with no minimum | `.s2-Link` + `.tw-banner-link { min-height: var(--t2-control-height-small) }` | web scan: no small targets |
| 3 | Status copy read "presets::preset" (a Rust path leaked into UI copy) | Copy text typed in `app.js` | Plain sentence; same wording as panel description | `app-desktop-1440-dark.png` |
| 4 | Mobile canvas hint clipped (381 > 374 px) and later hidden under the floating action bar | `white-space: nowrap` and fixed bottom offset | Wraps on phones and sits above the bar: `bottom: calc(var(--t2-control-height-large) + var(--t2-gap-l))` | `app-mobile-390-dark.png` |
| 5 | Gallery Switch / Checkbox specimens had 16 px hit targets | Bare inputs, no label row | Wrapped in `.s2-SwitchField` / `.s2-CheckboxField` label rows (full control-height row toggles); gallery scripted rows too | `gallery-desktop-1440.png`; scan clean |
| 6 | Web workbench header note pushed the page sideways at 390 px (665 > 390) | `.s2-PanelHeader-note { white-space: nowrap }` in a flex row | Narrow rule: header wraps, note wraps under the title | workbench mobile scan: no sideways scroll |
| 7 | `--t3-node-width` resolved to `control-height-large` (40 px); NodeCard specimens collapsed and wrapped letter by letter | Tier 3 map pointed at the wrong Tier 2 name | Tier 2 `node-width` from Tier 1 `size-1400` (240 px, both densities); Tier 3 `node-width` → `t2:node-width` | NodeCards in `workbench-*.png` |
| 8 | Desktop workbench: slider value "0.42" collided with the next slider's "Radius" label; picker/combobox had no specimen; dialog and split pane fell off the 1000 px snapshot | Two sliders in one 220 px row; workbench height fixed at 1000 | Three-row field specimen (slider + number field, slider + picker, disabled slider + open combobox); `section` heading primitive; snapshot 1440×1140 | `workbench-dark-comfortable.png`, `workbench-light-compact.png` |

### Defects carried from the 1.3.1 audit and fixed this turn (desktop)

| Defect | Fix | Evidence |
|---|---|---|
| Top bar compact buttons clipped ("Sh…", "Pr…", "Re…", "Ex…") | `primitives::button` with measured label, adaptive padding, truncation with tooltip; compact width drops labels to icon-only with tooltips | `app-dark-1440.png` |
| Buttons not S2 pill (rectangular radius) | `--t3-button-radius` (pill) and `--t3-button-height` per density, focus ring on every state | `workbench-*.png` |
| No focus rings on desktop controls | `focus_ring` from `--t2-focus-ring`, `--t2-focus-width`, `--t2-focus-gap` in button, icon button, text/number field, slider, switch, checkbox, tabs, segmented, cards, node card, disclosure | workbench focus column |
| Node graph legend overlapped the Output node | Canvas height reserves a 24 px legend strip (`--t2-row-height`); nodes clamp inside the canvas | `app-dark-1440.png` |
| Nodes clipped at the canvas edge | `node_rect` clamps x/y into the canvas rect | `app-dark-1440.png` |
| Sliders 8 px hit height; "Node graph" heading collided with the Strength slider | Slider rows are 32 px (`--t3-slider-row`); label row reserved in `slider` primitive | `workbench-*.png` |
| Top bar had the old file-info block | `project_block` primitive (project name over detail `{}x{} v{} undo {} redo {}`) | `app-dark-1440.png` |
| No desktop snapshot tests | `workbench_snapshot.rs`: six goldens (workbench × 4, app dark/light 1440) on the real offscreen wgpu path, tolerance mean < 3.0 and changed pixels < 2% | `cargo test -p terrane-app --locked --test workbench_snapshot` |

### Still open, listed plainly

Note: the list in this v1.3.2 section is historical. The first two items were
fixed in v1.4.0 (PR #5): the desktop materials, objects, maps, export dialog
and mask panels draw through `primitives::*` (`main.rs`), and the desktop text
atlas has a non-ASCII glyph set (`font.rs` `EXTRA_CHARS`, hollow-box
placeholder and `every_ui_string_literal_has_a_glyph`), with before/after
captures `panel-before-*.png` / `panel-*.png` below and in `assets/`
(`panel-before-{materials,objects,map}-dark.png`, `panel-{materials,objects,map}-dark.png`,
`panel-map-compact.png`, `panel-objects-min-960x640.png`,
`panel-export-dialog-dark.png`).

- Old desktop panels in `main.rs` / `editor.rs`: **shipped in v1.4.0 (PR #5)**,
  see "Interface and export turn, v1.4.0" below.
- Desktop text atlas ASCII-only: **shipped in v1.4.0 (PR #5)**, see the same
  section.
- The desktop app itself still uses its old select drawing; `picker`,
  `combobox` and `section` exist as primitives and in the workbench, but no
  desktop panel calls them yet (v1.4.0 moved the panels listed above onto
  shared panel/frame/field/button/list primitives; a picker rewrite is not
  claimed).
- Desktop workbench: the "Empty state and loading state" caption is drawn
  below the specimens (cosmetic order), and the workbench is a fixed 1440×1140
  specimen, not a live interactive screen.
- Web SVG node truncation uses a fixed 12 px Source Sans 3 measurement; it does
  not change with density (the card height does not either in the SVG graph).
- No hardware GPU (lavapipe / SwiftShader only), no Mac, no real phones; mobile
  is emulated at 390×844 in Chromium only. Adobe Clean is not installed, so
  screenshots show Source Sans 3.

Method: the app and the gallery were driven in headless Chromium (Playwright)
with the real wasm core, at 1440×900 and 390×844, in dark and light; each
state was screenshotted and compared against the S2 component specs and the
mockup (`terrane-layout.png`). The automated layout scan in
`web/scripts/check-web.mjs` (sideways scroll, clipped text) ran on every page
pass. Desktop was checked by reading code and by Rust unit tests only (see
"What was not checked").

## Layout: what changed and why

The mockup replaces the old toolbar and panel arrangement. Both web and
desktop now use the same five regions in the same order.

| Region | Share | Why it is there |
| --- | --- | --- |
| Top toolbar | 48px tall | Left: workspace icon buttons (theme, code, docs). Then the tool row New, Open, Save, Clear, Undo, Redo, Shade, Eval, Prompt, Materials, Map, Render, Export, Light in the order of the work: file → edit → view/analysis → generation → output. Right: a small project block (name, version · commit) with two small icon buttons (theme, info). Desktop-only tools are disabled with S2 Tooltips saying "Desktop app only", so the web page never offers a control it cannot fulfil. |
| Left column | 20% (288px at 1440) | Search first, then the layer cards (the five editing steps Generate, Erosion, Brush, Views and maps, Export), then the selected step's parameters, then a two-column grid of the common actions. It is the "what am I editing" column: pick a step, tune it, act. The action grid is at the bottom so it sits next to the status bar and under the user's hand after tuning. |
| Centre viewport | 50% (720px at 1440) | Terrain is the primary content, so it gets the largest region. The Terrain/Map/Mesh tabs sit at its top-left; the camera hint and the floating action bar (Reset view, Generate, undo, redo) sit at the bottom centre where the eye already rests. The hint line is under the bar. Zoom +/− and fit are on the right edge of the viewport. |
| Right column | 30% (432px at 1440) | Node-graph panel: header field (search nodes) and small buttons top right (settings, fit), the graph canvas with nodes joined by wires, and a bottom row of small buttons (−, +, fit) with the read-only note on the right. The graph is a secondary but wide surface; 30% fits node titles without covering the terrain. |
| Status bar | thin, bottom | Left: runtime, grid, backend, save state and timing in small detail-size fields; right: limits and what the browser supports. It is the last row, full width, so long engine text never pushes the panels. |

Why a fixed five-region shell instead of collapsible docks: the same shell is
drawn by the wgpu desktop renderer and the web layout, and the mockup fixes the
proportions. At widths under 768px the regions stack (viewport first, then
layers, then graph) because a three-column workspace is unusable on a phone.

Reasons for smaller choices:

- Layer cards have a square thumbnail, a title and two detail lines exactly as
  the mockup, because the detail lines are how a user tells Generate from
  Erosion at a glance without opening the panel.
- The top toolbar's tool buttons show an icon and a short label. Icon-only was
  tried in the old build and failed: Save and Export, Shade and Eval were not
  distinguishable. The three workspace buttons on the far left stay icon-only
  because they are not part of the tool flow.
- The theme toggle and info button live in the project block (top right), not
  in the tool row, so the tool row reads as the mockup's sequence of tools and
  the project block reads as "about this project".
- The banner line under the toolbar shows readiness and the "What works and
  what is missing" link; errors and notices use the same line with an S2
  StatusLight dot instead of a modal, except the status dialog which is an S2
  Dialog.

## Findings and fixes

### Web

| # | Finding (before) | Fix | Evidence |
| --- | --- | --- | --- |
| W1 | Primer stylesheet and Primer primitives (`web/vendor/primer*.css`) drove every colour and control; the UI looked like GitHub, not Spectrum 2. | Deleted the Primer CSS. Added the generated S2 token layer and rewrote every control as an S2 component in `web/src/s2.css`; `check-spectrum2.mjs` forbids hard-coded values and unstyled controls. | `before-desktop-dark-1440.png` → `after-desktop-dark-1440.png`; `before-desktop-light-1440.png` → `after-desktop-light-1440.png`; `before-mobile-dark-390.png` → `after-mobile-dark-390.png`; `before-mobile-light-390.png` → `after-mobile-light-390.png` |
| W2 | Fonts were Noto Sans / Noto Sans Mono, not the S2 stack. | Removed Noto. Declared Adobe Clean → Source Sans 3 → Inter; bundled Source Sans 3 and Inter with OFL files; Source Sans 3 draws on machines without Adobe Clean. | After images (type is Source Sans 3 in the headless run) |
| W3 | Buttons, switches, toasts and slider thumbs were rectangular: the token `corner-radius-full` is the unitless ratio `0.5`, so `border-radius: var(--s2-corner-radius-full)` was invalid CSS and fell back to 0. | Added one documented alias `--s2-radius-pill: var(--s2-spacing-700)` (48px) and used it for pills. Whitelisted it in the checker and documented why. All S2 pills are now round. | `gallery-desktop-1440.png` (Button, Switch, Toast, Slider thumb round) |
| W4 | Toolbar: the "Light" tool button was clipped at 1440px ("Li…"), because padding was 8px per side plus an icon gap. | Reduced tool-row padding to `spacing-75` and gap to `spacing-25`. All 14 tools are fully readable at 1440 and 1024. | `after-desktop-dark-1440.png`, `after-desktop-light-1440.png` |
| W5 | Left column: layer-card detail lines were ellipsised mid-word ("…wetness…", "…raise, lower, smooth, fla…") and the grid-size hint was cut ("runs…"). The layout scan flagged both as clipped text. | Removed ellipsis clipping from card details, field hints, banner text and status fields; shortened the default card detail copy; hints wrap to a second line. | `after-desktop-light-1440.png` |
| W6 | Mobile (390px): only the banner, toolbar, viewport, filter field and graph were visible; layer cards, parameters, action grid and status bar collapsed to zero height because the columns were flex children of a 100vh box with overflow hidden. | Mobile layout is now a normal scrolling document: columns stack viewport → layers → graph, panels are unclipped, status bar wraps. Full-page height grows to the content. | `after-mobile-dark-390.png`, `after-mobile-light-390.png` |
| W7 | Status line text (limits) was one long clipped nowrap line. | Status fields wrap on mobile and on desktop the two limit sentences wrap naturally; nothing is cut. | After images |
| W8 | Graph nodes were plain boxes with no focus state, and the graph toolbar buttons were hand-styled. | Nodes are S2 Cards with a focus ring on selection; graph buttons are quiet S2 ActionButtons (S). | `after-desktop-dark-1440.png` graph |
| W9 | Light theme: several dark-theme roles were reused (e.g. focus and selected rings too pale on layer-1), so states were hard to see in light. | Re-mapped roles to the S2 light tokens: selected card `gray-100` over layer 1, accent focus ring `focus-indicator-color` light, `neutral-content` text; contrast checked on every capture. | `after-desktop-light-1440.png`, gallery light half |
| W10 | Gallery: no S2 proof page existed. | Added `web/gallery.html`: every component in dark and light side by side with token count/version; mobile stacks dark over light. | `gallery-desktop-1440.png`, `gallery-mobile-390.png` |

States checked in the gallery and the app (dark and light): default, hover
(captured on toolbar and cards in earlier passes), down, keyboard focus ring
(shown on the "Focus ring (Tab)" button and on the focused node), disabled
(Undo/Redo and the desktop-only tools), invalid field, selected tab, checked
and unchecked switch/checkbox, slider at two positions, tooltip on disabled
tools, toast, dialog and backdrop, inline alert (info/notice/negative).

Responsive widths checked: 1440×900 and 390×844 (screenshots), plus the
browser suite's 1024 and 2048 viewports for the layout scan.

### Desktop

| # | Finding (before) | Fix | Verified |
| --- | --- | --- | --- |
| D1 | `theme.rs` was a port of `@primer/primitives` 9.1.1: 60 colour roles, Primer radii/type/spacing, Inter embedded. | Rewrote `theme.rs` on the generated `spectrum_tokens.rs`: every role is one S2 light/dark semantic token; spacing, border width, radii, type sizes, line-height factor and motion come from S2 global tokens on the desktop scale. Removed the Primer tests and wording. | Rust unit tests `spectrum2_roles_match_tokens_in_both_themes`, `spacing_radius_and_type_follow_spectrum2_scale` |
| D2 | Text was Inter at Primer sizes 12/14/16/20. | `font.rs` embeds Source Sans 3 Regular/SemiBold and builds the atlas at S2 sizes 12/14/18/20. | `cargo check -p terrane-app --tests` + `embedded_font_covers_printable_ascii` |
| D3 | Layout: left column fixed 292px, right fixed 420px, so at 1440 the viewport was 728px but the columns did not match the mockup proportions. | `layout()` uses the mockup split: left 20%, viewport 50%, right 30%, with clamps at 260/300 for the 960px minimum window (260 / 400 / 300) and at 420/620 for very wide windows. | Rust test `spectrum2_layout_matches_mockup_proportions` at 1440, 960 and 1920 |
| D4 | Help text and status messages said "Primer". | Changed to "Spectrum 2". | Grep of `crates/terrane-app/src` |

Still open on desktop, listed honestly rather than claimed as done: the
widgets in `main.rs` are still drawn by the original immediate-mode functions;
they take S2 colours, radii and type through `theme.rs`, but their anatomy is
not yet rebuilt to the S2 component specs (pill buttons, S2 switch/slider/field
shapes, focus rings on every desktop control), and the desktop top bar keeps
its existing file-info block rather than the mockup's project block with two
small buttons.

## What was not checked

- **Desktop rendering**: this VM has no Vulkan/GL runtime libraries and no root
  to install them, so `terrane-app --snapshot` could not run. The desktop app
  was compiled (`cargo check -p terrane-app --tests`) and unit-tested, but no
  desktop screenshot was taken and the README desktop screenshots were **not**
  refreshed in this turn. The desktop visual result is unverified.
- **egui_kittest snapshots**: the desktop app is winit + wgpu, not egui, so
  egui_kittest does not apply; the Rust layout/token unit tests above are the
  desktop regression guard. Snapshot image tests on the existing offscreen path
  still need a machine with a GPU or software Vulkan.
- **Hardware**: no hardware GPU (headless Chromium used SwiftShader/ANGLE
  software GL), no Mac, no real phones. Mobile was emulated at 390×844 in
  Chromium only (no touch input, no Safari/iOS).
- **Adobe Clean**: not licensed here, so every screenshot shows Source Sans 3,
  not Adobe Clean. The "Adobe Clean first" branch of the stack was checked by
  the checker reading the declared stack, not visually.

## Interface and export turn, v1.4.0 (2026-12-29)

Audit pass on the desktop panels that were still on immediate-mode drawing,
run before and after the rewrite with `terrane-app --snapshot` (lavapipe
Vulkan, 1440×900, dark; plus light and compact variants) and checked against
the workbench and snapshot goldens. Web was re-checked at 1440×900 and
390×844, dark and light, by `web/scripts/check-web.mjs`.

### Defects found and fixed this turn

| # | Defect (screen) | Cause | Fix | Evidence |
|---|---|---|---|---|
| 1 | Material layers rows overlapped (selected row collided with the next row) | Row height/pitch used ad-hoc constants smaller than the content | Measured `thumb_card` rows with pitch from `Metrics` (gap + row height); list scroll clamp kept | `panel-before-materials-dark.png` → `panel-materials-dark.png` |
| 2 | Material stats showed cryptic abbreviations ("c flat r flat rough 0.80") | Single compressed line | Two detail lines with plain words (`rough 0.80 · colour flat · roughness flat`, `slope 0..30 deg · height 0..0.58`), measured ellipsis, full text in tooltip | `panel-materials-dark.png` |
| 3 | Materials, Objects, Masks/Colour and Map panels used hand-drawn headers and frames instead of the shared panel header/dialog/docked surfaces | Immediate-mode drawing | `sidebar_frame` / `floating_frame` with shared `panel_header`; Objects rows are `list_item`; empty states use `empty_state`; fields use `field_label` + `text_field`; buttons use the shared button primitive | `panel-{materials,map,objects,mask}-dark.png` |
| 4 | Map viewer preview was a square-ish ad-hoc frame with no rounded token edge; export row lacked EXR and import entries | Old draw code | Rounded preview frame from tokens; export row PNG / PNG16 / EXR / Import in the shared grid; missing-maps notice is a token pill | `panel-map-dark.png`, `panel-map-compact.png` |
| 5 | Export dialogs drew their own rounded rectangles and a bare text field with no label | Old modal drawing | `path_dialog` on `dialog_frame` with "File path" `field_label`, focused `text_field` and keyboard hint | `panel-export-dialog-dark.png` |
| 6 | Desktop strings with "·", "×", "—" rendered as "?" (ASCII-only atlas) | Atlas built codes 32..126 only; `glyph()` substituted "?" | Non-ASCII glyph set in `font.rs` (middle dot, multiplication sign, em/en dash, ellipsis, arrows, bullet, degree, quotes, math marks), hollow-box placeholder only for truly missing glyphs, test walks every UI string literal | `cargo test -p terrane-app --locked --bin terrane-app font::tests` |
| 7 | Web graph nodes truncated with fixed 12 px metrics and a 122 px card, so compact and comfortable matched neither the desktop card nor each other when density changed spacing | `fitSvgText` fixed font string; no token read | Node card uses the desktop geometry (156×52, pad `--t2-gap-l`, gap `--t2-gap-s`) and reads `--t3-node-title-font` / `--t3-node-sub-font` at draw time; graph redraws on density toggle | `check-web.mjs` layout scan + `web/src/app.js` `graphMetrics()` |
| 8 | Objects panel squeezed its action grid at the 960×640 minimum height | Comfortable control heights only | `panel_metrics` switches to compact control metrics below 720 px window height; layout test `panels_fit_without_overlap_at_min_and_default_sizes` | `panel-objects-min-960x640.png` |

Still open on desktop, listed plainly: the top bar, tools/palette column,
sliders, Prompt panel and graph node/edge drawing still use their existing
token-based drawing rather than the shared primitives; the path-dialog close
icon is drawn but not clickable (modals are keyboard-only); an interactive
winit window pixel baseline under Xvfb is still open (see `docs/ROADMAP.md`).

## Browser feature turn, v1.7.0 (2026-12-31)

No desktop UI code changed in this round; the desktop design-audit item was
already shipped in v1.4.0 (PR #5), so it was swapped for browser extended
erosion processes. The browser additions (mask layers and protect masks in
erosion, six core extended processes, TIFF/GeoTIFF/RAW import, glTF/GLB export,
`.tses` library metadata) use the existing Spectrum 2 primitives and tokens;
the Erosion panel adds one section ("Extended processes") built from the same
select, slider and button primitives, and the Masks/Generate/Export panels keep
their existing anchors. Evidence: `web/scripts/check-web.mjs` (new checks in
the erosion-masks and interchange sections, `report.json`) and
`docs/measurements/v1.7.0-item{2,3,4,5}.md`.

Not verified this round: no new desktop before/after captures were taken (the
v1.4.0 `panel-*.png` captures were read, not re-shot); no hardware GPU, Mac,
Safari, Firefox on desktop, or phone was available; mobile layout at 390×844
runs in Chromium headless only.


## Browser feature turn, v1.5.0 (2026-12-29)

Three new web panels (Masks and splat, Rivers and roads, Project library) were
built on the existing Spectrum 2 primitives and tokens, with no hard-coded
colours and no generated-token edits. Each has a workbench case in all four
panes (dark and light, comfortable and compact), screenshots in
`docs/measurements/`, and Chromium checks at 1440×900 and 960×640 in dark and
light (no sideways scroll, no clipped text). Desktop UI was not changed this
turn; the 11 existing desktop goldens and the new window pixel golden stay
current in CI. Hardware GPU, Safari, iOS and real phones were not viewed.

### Defects found and fixed this turn

| # | Defect (screen) | Cause | Fix | Evidence |
|---|---|---|---|---|
| 1 | Status bar, About list and Export notes said masks, splat maps, rivers and roads were desktop only | Text written before the browser features existed | Status/limits/About/Export text now names browser masks and splat as session state, rivers and roads with carved masks saved in `.terrane`, folders and tags, and keeps only the real remaining gaps | `web/scripts/check-web.mjs` status checks, `web/README.md` |
| 2 | Status dialog "Not tested" line claimed Firefox untested while CI now runs a separate Firefox check | Text written before the Firefox step existed | Status dialog names hardware GPU, Safari, iOS and a physical phone as untested and points to the separate `web/checks/firefox.json` result | Status dialog check in `check-web.mjs` and `check-firefox.mjs` |
| 3 | 4096² mask budget check timed out in CI (no refusal observed), and a previewed mask operation at the budget edge could store a layer the page never saw | The check assumed a 64 MiB resident last-export buffer, so it expected the first mask generate to be refused; a fresh CI worker has no export buffer, so the first 64 MiB layer plus its 1 MiB preview fits at 961 MiB and the next is refused. Also, mask create/generate/op guarded the 64 MiB layer alone, stored it at exactly 1,024 MiB, then failed the 1 MiB preview guard after allocation | terrane-web prices layer + preview in one guard before allocation (65 MiB new allocation for a mask at 4096², 257 MiB for splat assign) with host test `preview_is_priced_with_the_mask_layer_before_allocation`; check-web observes whether one mask fits (64 MiB held), then asserts the exact refusal arithmetic before allocation (mask: 1,025 MiB resident, 65 MiB new allocation; splat map init: 1,216 MiB with one mask held, 256 MiB new allocation) | `crates/terrane-web/src/lib.rs`, `web/scripts/check-web.mjs`, CI run on `82411d4` |
| 4 | Rivers and roads panel had no snap control for pointer points, and a 1-point path still showed an enabled Carve button | Pointer editing added without a snap option or a draft guard | Added a Spectrum 2 `s2-Switch` "Snap points to the 1/64 grid" (token row style, no raw colours), points text now shows "draft (needs 2 points to carve)" and "snap 1/64", and Carve is disabled for a path with fewer than 2 points. Workbench `data-wb-case="paths"` specimen updated with the switch and draft text; screenshots `docs/measurements/workbench-paths-{dark,light}-{comfortable,compact}.png` refreshed and checked at 1:1 in dark comfortable: no clipping, no overlap, switch row aligned with the field grid | `web/src/paths.js`, `web/src/workbench.js`, `web/scripts/check-web.mjs` Terrain view pointer section, refreshed workbench screenshots |
| 5 | Brush panel offered only raise, lower, smooth and flatten; no erosion/simulation brush on the Terrain view | The core `apply_brush` had no erosion tool, so the browser brush could not run local erosion or write erosion/deposition layers | Added `BrushTool::Erode` (deterministic local erosion passes inside the brush footprint, accumulating into `maps.erosion` and `maps.deposition`), a desktop Erode tool (key E) and an "Erode (simulation)" option in the web Brush panel; each drag is one undo step in the shared history stack and is saved through the same `.terrane`/session path as path edits. Workbench `data-wb-case="brush-erode"` specimen added; `crates/terrane-core/tests/brush.rs` and `web/scripts/check-web.mjs` Erosion brush section assert heights, maps, undo/redo, shared path-edit history and saved `.terrane` round trip | `crates/terrane-core/src/brush.rs`, `crates/terrane-core/tests/brush.rs`, `web/src/app.js`, `web/src/workbench.js`, `web/scripts/check-web.mjs` |

## Post-release web fix, viewport resize (v1.6.0, 2026-12-30)

No new control or desktop surface; desktop goldens and web workbench cases
are unchanged.

| # | Defect (screen) | Cause | Fix | Evidence |
|---|---|---|---|---|
| 1 | 3D viewport went black after a window resize from about 1000 px wide to 1440×900 while the status line still showed the terrain; a 1 px light line crossed the viewport in the black capture | `resizeCanvas()` reassigned `canvas.width`/`height` (clears the WebGL buffer) and set the viewport but did not draw, and the `ResizeObserver`/`window` resize handlers only called it. `.tw-canvas-wrap` used `--s2-gray-1000`, which is white in dark mode, as the backdrop under the canvas | `fitCanvas()` resizes the buffer to `round(CSS size × min(DPR, 2))` and returns whether it changed; `resizeCanvas()` draws one frame when it changed; `draw()` calls `fitCanvas()` directly. `state.draws` and `__terrane.frameNow()` expose the draw count and a no-draw readback. `.tw-canvas-wrap` background changed to static `var(--s2-black)` (matches the dark viewport clear colour in both themes). A 1440×900 DOM probe found no horizontal panel border or gap across the canvas at mid-height | Local headless Chromium SwiftShader: old code readback mean 0, bright 0 after resize; fixed code draws 3 → 4, readback mean 62.68, bright 8,783 at 1x and mean 62.70, bright 8,622 at 2x; buffers 694×767 and 1388×1534 match CSS × DPR. Regression section in `web/scripts/check-web.mjs`; screenshots `docs/measurements/web-resize-before-black-1440.png` and `docs/measurements/web-resize-after-1440.png` (local headless Chromium; CI `web/checks/desktop-resize-1440.png`) |


## Browser feature turn, v1.7.1 (2026-12-31)

Item 2 of the v1.7.1 brief (desktop design debt: remaining immediate-mode
materials, objects, maps and export panels onto S2 primitives; non-ASCII text
atlas; before/after captures under `assets/`; glyph test failing on the old
atlas) was already shipped in v1.4.0, PR #5. Its evidence remains the
`assets/` before/after captures and the `font.rs` glyph test recorded in the
v1.4.0 design-audit entries above; no desktop UI code changed this round and no
new desktop captures were taken. In round 2 the v1.4.0 before/after captures
were copied into `assets/` (PR #42, merged as `b9bc4ff`) so the evidence sits
beside the other captures. Per the round rule, item 2 was swapped for browser
stratification hardness (`docs/measurements/v1.7.1-item2.md`).

Browser UI added this round: Objects and CSG panel, pads on the paths panel
and map overlay, stratum hardness controls in the Erosion panel, TIFF16 and
GeoTIFF16 export buttons and Import OBJ or STL. `src/objects.js` was added to
the Spectrum 2 scan file list; `node web/scripts/check-spectrum2.mjs` passes.
The same CI web job still runs the window-resize redraw check and the Erode
brush undo check after the new sections; both passed. New panels have no
dedicated workbench screenshot goldens yet; the owner can check them by eye at
1440 and 390 px in the preview artifact. No hardware GPU/Mac/Safari/Firefox/
phone check was done here (software rendering only).


## Round 3, v1.7.2 (2027-01-01)

- Desktop design debt (item 2) was already fixed in v1.4.0, PR #5: panels on
  S2 primitives, non-ASCII atlas, before/after captures in `assets/` and the
  glyph tests in `font.rs`. No new captures were needed.
- Browser Material layers panel follows the S2 list/field/button/alert
  primitives and shows digest, layer rules and weight means; it is covered by
  `check-web.mjs` and `check-spectrum2.mjs`, with no dedicated workbench
  golden yet.
- Browser Node graph panel edits the shared core graph; the right-column SVG
  now draws the real core nodes and links, and keeps the desktop card geometry
  and density-aware text fit. Workbench singleton goldens still cover the
  right-column graph cards.
- See `docs/measurements/v1.8.0-round3-item{1..6}.md`.


## Round 4, v1.8.0 (2027-01-01)

- Browser Node graph panel adds the remaining core node kinds in its select
  (tile, operation, erosion, thermal, process, mask generator, mask operation,
  mask, scalar, output) and plugin stays a clear refusal; shared S2 select and
  button primitives unchanged, `check-spectrum2.mjs` passes.
- Browser Material layers panel adds per-layer blend selects and a Paint weight
  brush that drags on the terrain/map canvas; controls use the S2 field/button
  primitives and are covered by `check-web.mjs`; no dedicated workbench golden
  was added for the new controls (owner eye-check at 1440 and 390 px).
- Browser Export panel adds one `Download texture set ZIP` button using the
  existing S2 button primitive; the download filename and manifest are covered
  by `check-web.mjs`.
- Desktop UI code did not change this round; desktop design debt remains as
  recorded in v1.4.0/v1.7.1. No new desktop captures were taken.
- Measurement filenames: round-3 records now live at
  `docs/measurements/v1.8.0-round3-item{1..6}.md`; round-4 records at
  `docs/measurements/v1.8.0-item{1..7}.md`.


## Round 5, v1.9.0 item 2: colour and textures panel

- Browser left-rail `Colour and textures` panel added on the S2 list, picker,
  slider, number field, switch and button primitives: stack rows with
  opacity/blend/enabled controls, add-layer kind picker (colour, slope, height,
  noise, splat mask, texture), PNG texture import with kind/name, mapping
  fields for tiling/scale/rotation/triplanar, channel selects and channel
  preview buttons.
- Workbench case `colour-stack` added to `web/src/workbench.js` (all four
  panes) and `node web/scripts/check-spectrum2.mjs` passes.
- Fresh captures: `docs/measurements/colour-panel-1440-dark.png`,
  `colour-panel-1440-light.png`, `colour-panel-390-dark.png`,
  `colour-panel-390-light.png`. The 390 captures scroll the panel into view;
  a layout scan at 390 px is part of `check-web.mjs`.
- Defect found while capturing: the theme toggle tooltip stayed open over the
  status line in early screenshots; captures now move the pointer away before
  the shot. No product UI change was needed.
- Desktop UI code did not change in this item; desktop workbench goldens remain
  current and CI checks them. No hardware-GPU visual check was done here.


## Round 5, v1.9.0 item 3: RAW32 map and glTF folder/ZIP controls

- The Generate panel adds `Import glTF folder` and `Import glTF ZIP` file
  fields/buttons; the Export panel adds the `RAW32 map` picker and
  `Download RAW32 map` button. All use existing S2 button, field, picker and
  inline alert primitives.
- Workbench case `interchange-maps` added to `web/src/workbench.js` (all four
  panes) with the map picker, RAW32 button, both glTF file fields, import
  buttons, imported alert and refused alert.
- Fresh captures: `docs/measurements/interchange-workbench-1440-{dark,light}.png`
  and `interchange-workbench-390-{dark,light}.png` (workbench specimen
  captured in headless Chromium at 1440×900 and 390×844). The 390 layout wraps
  the fields and keeps buttons and alerts readable with no clipping.
- No product UI defect was found in the captures. Desktop UI code did not
  change; desktop workbench goldens remain current and CI checks them. No
  hardware-GPU or physical-phone visual check was done here.


## Round 5, v1.9.0 item 4: browser plugin nodes

- Browser Node graph panel adds the `Plugin (sandboxed WASM)` kind, a Plugin
  file picker accepting `.wasm`/`.wat`, a loaded-plugin picker showing byte
  size and ABI version, and a session-only note. Controls use the existing S2
  field, picker, button and inline alert primitives.
- Workbench case `graph-plugin` added to `web/src/workbench.js` (all four
  panes) with the file field, loaded-plugin picker, plugin node row, loaded and
  refused alerts.
- Fresh captures: `docs/measurements/plugin-panel-1440-{dark,light}.png` and
  `plugin-panel-390-{dark,light}.png`, captured by `check-web.mjs`. At 390 px
  the layout scan reports scroll width 390/390 and no clipped or overflowing
  controls; the capture now scrolls the plugin file field into view after each
  theme change.
- No product UI defect was found in the captures. Desktop UI code did not
  change; desktop workbench goldens remain current and CI checks them. No
  hardware-GPU or physical-phone visual check was done here.
