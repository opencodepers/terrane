# Spectrum 2 in Terrane

Terrane's web app and desktop app use Adobe Spectrum 2 (S2) design tokens and
S2 component specs. No colour, type size, spacing, radius or motion value is
typed by hand in the UI code; all of them come from one committed generator
that reads the official Adobe token package.

## Token source and version

| Item | Value |
| --- | --- |
| Token package | `@adobe/spectrum-tokens` **15.9.1** (Apache-2.0, pinned in `tools/spectrum2/package-lock.json`) |
| Motion source | `@react-spectrum/s2` **1.9.0** (the token package has no motion values; `@adobe/spectrum-wc` is still 2.0.0-beta.8 and is not used) |
| Generator | `tools/spectrum2/generate.mjs` (Node, no build step) |
| CSS output | `web/src/spectrum-tokens.css` (generated, never edited by hand) |
| Rust output | `crates/terrane-app/src/spectrum_tokens.rs` (generated, never edited by hand) |
| Tokens generated | **2736** custom properties / Rust constants: 707 colour roles with light and dark variants, 977 scale tokens with desktop and mobile variants, 1040 plain tokens (widths, radii, font families, weights, line heights), 5 easings, 7 durations |

Regenerate after a token bump:

```sh
cd tools/spectrum2 && npm ci
node generate.mjs          # writes both token files
node generate.mjs --check  # exits 1 when either file is stale (CI uses this)
```

What the CSS token layer contains:

- **Colour, light and dark** for all semantic sets: accent, neutral, negative,
  informative, notice, positive (background / subtle background / content),
  the gray scale `gray-25` … `gray-1000`, `background-base-color`,
  `background-layer-1-color`, `background-layer-2-color`,
  `background-elevated-color`, `disabled-background-color`,
  `disabled-content-color`, `disabled-border-color`, `focus-indicator-color`,
  `transparent-black-100…900`, `static-white-text-color`, `black`.
- **Scale, desktop and mobile**: `spacing-*`, `corner-radius-*`,
  `border-width-*`, `size-*`, `font-size-*`, `heading-size-*`, `body-size-*`,
  `detail-size-*`, `title-size-*`, `code-size-*`, `line-height-*`.
- **Plain tokens**: font families, weights, line-height factors, component
  sizes and the S2 easings and durations.

`html[data-theme="dark"]` / `html[data-theme="light"]` select the colour sets;
`@media (max-width: 767px)` selects the mobile scale. No S2 token is wrapped in
`light-dark()`: tokens that already carry a light and a dark value invert
through the theme attribute.

## Fonts

The S2 stack is declared once in `web/src/app.css`:

```css
--s2-font-family: "Adobe Clean", "Adobe Clean Spectrum VF", "Source Sans 3", "Inter",
  ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif;
```

- **Adobe Clean** is Adobe's licensed font. It is first in the stack and is used
  where the machine already has it. Terrane does **not** copy or bundle it.
- **Source Sans 3** and **Inter** are bundled, self-hosted and carry their SIL
  Open Font License files: `web/vendor/fonts/SourceSans3-latin-var.woff2`,
  `Inter-latin-var.woff2`, `SourceSans3-OFL.txt`, `Inter-OFL.txt`.
- **On a machine without Adobe Clean, Source Sans 3 draws the UI and Inter is
  the fallback.** That is the normal case for almost every visitor.
- The desktop app embeds Source Sans 3 Regular and SemiBold
  (`crates/terrane-app/assets/SourceSans3-*.ttf`, `SourceSans3-OFL.txt`) and
  rasterises them with `fontdue`; Inter stays in the assets folder as the
  fallback face (`Inter-LICENSE.txt`).

## Web controls and their S2 component

Every control in `web/index.html`, `web/gallery.html` and `web/src/app.js`
carries an S2 component class (`web/src/s2.css`). `check-spectrum2.mjs` fails
when an interactive element does not.

| Terrane control | S2 component | Classes | States / sizes / notes |
| --- | --- | --- | --- |
| Primary action (Generate, Run erosion…) | Button, primary | `.s2-Button.s2-Button--primary` | default, hover, down, keyboard focus ring, disabled; M/L; fill `neutral-background-color-default`, label `gray-25` |
| Secondary action (Open, Save, Undo, toolbar…) | Button, secondary | `.s2-Button.s2-Button--secondary` (or default `.s2-Button`) | `gray-100` fill, `gray-200` hover, `gray-300` down, `gray-300` border, focus ring, disabled |
| Quiet / toolbar icon-only button | Button, quiet + ActionButton | `.s2-Button.s2-Button--quiet`, `.s2-ActionButton` | transparent, `neutral-subtle-background` hover, square ActionButton (S 24px, M 32px) |
| Accent action (links-like button) | Button, accent | `.s2-Button.s2-Button--accent` | `accent-background-color-default` |
| Destructive action | Button, negative | `.s2-Button.s2-Button--negative` | `negative-background-color-default` / hover / down |
| Outlined button (gallery) | Button, outline | `.s2-Button.s2-Button--outline` | border + neutral fill |
| Floating viewport bar | Button secondary / ActionButton + quiet | `.tw-floatbar .s2-Button` | Generate is primary M with icon; undo/redo/reset are ActionButtons |
| Layer cards (left column) | Card (selectable) | `.s2-Card`, `.s2-Card-thumbnail`, `.s2-Card-body`, `.s2-Card-title`, `.s2-Card-detail` | default, hover, selected (`selected` class, `gray-100` on layer fill), keyboard focus ring; thumbnail square on the left, title + two detail lines on the right |
| Layer search | SearchField | `.s2-SearchField` (wraps `.s2-TextField`) | field label, placeholder, focus ring, disabled |
| Text inputs (project name, seed, node filter, header fields) | TextField | `.s2-TextField` | label, hint, focus border `focus-indicator-color`, invalid, disabled |
| Numeric inputs (seed, amount, iterations…) | NumberField | `.s2-NumberField` (step buttons `.s2-NumberField-step` + `.s2-TextField`) | step up/down, focus ring, disabled |
| Dropdowns (source, grid size, generator, map layer, material…) | Picker | `.s2-Picker` | native select styled to the S2 field at 32px; focus ring, invalid, disabled |
| View tabs (Terrain / Map / Mesh) | Tabs | `.s2-Tabs`, `.s2-Tab` | selected underline in `neutral-content-color-default`, hover, focus ring, keyboard arrows; S (32px) |
| On/off options (Wireframe, Auto-rotate…) | Switch | `.s2-Switch` (button role=switch) | track `gray-300` → `accent-background-color-default`, thumb white, focus ring, disabled |
| Checkbox options | Checkbox | `.s2-Checkbox` | unchecked, checked accent, focus ring, disabled; gallery shows all states |
| Sliders (Erosion strength, Brush size, Opacity…) | Slider | `.s2-Slider` (track, fill, thumb) | track `gray-300`, fill `accent-background-color-default`, thumb with focus ring, disabled; no hand-styled range inputs remain |
| Sections in panels (Terrain source, Grid and seed…) | Section / Disclosure | `.s2-Section`, `.s2-Section-header`, `.s2-Section-note` | header 12px semibold uppercase overline, note |
| Params panel rows | Field | `.s2-Field`, `.s2-Field-row`, `.s2-Field-head`, `.s2-Field-label`, `.s2-Field-hint`, `.s2-Field-controls` | label + hint on one row, controls below |
| Tooltips | Tooltip | `.s2-Tooltip` (`role=tooltip` via `aria-describedby`) | appears on hover/focus of disabled desktop-only buttons and toolbar actions |
| Status messages in panels (banner, errors) | InlineAlert + StatusLight | `.s2-InlineAlert`, `.s2-StatusLight` (`--info`, `--notice`, `--negative`), `.s2-StatusLight-dot` | ready, notice (WebGL 1, limit), error |
| Toasts (copy, save confirmations) | Toast | `.s2-Toast` | pill, auto-dismiss, `aria-live=polite` |
| Dialog (status/info modal) | Dialog + CloseButton | `.s2-Dialog`, `.s2-Dialog-header`, `.s2-Dialog-title`, `.s2-Dialog-body`, `.s2-CloseButton` | backdrop `transparent-black-600`, elevated layer-2 surface, large radius, Esc / close |
| Links (What works and what is missing) | Link | `.s2-Link` | accent content colour, focus ring |
| Dividers | Divider | `.s2-Divider` | `gray-300` |
| Scrollbars | S2 scrollbar | `.s2-scroll` | thin thumb `gray-400`, hover `gray-500`, track transparent |
| Focus ring | S2 focus indicator | `.s2-FocusRing` / `:focus-visible` global rule | 2px `focus-indicator-color` outline, 2px offset, applies to every control |
| Node graph nodes | Card-like node button | `.tw-node.s2-Card` (button with `.s2-FocusRing` on focus) | selected node gets accent focus ring; read-only in the browser |
| Layer graph zoom / fit / centre | ActionButton, quiet, S | `.s2-ActionButton.s2-ActionButton--S.s2-Button--quiet` | +, −, fit, theme |

Sizing follows S2: controls are 32px (M) high on desktop and 44px (L) on
mobile via `size-*` tokens; buttons are pill radius (see the note on
`corner-radius-full` in `web/src/s2.css`); fields, cards, popovers and the
graph use `corner-radius-medium-default` (8px); dialogs use
`corner-radius-large-default` (10px).

Motion uses the S2 durations and easings generated from `@react-spectrum/s2`:
130/150/200/300 ms and `cubic-bezier(0.45, 0, 0.4, 1)`.

## Checks that enforce it

`web/scripts/check-spectrum2.mjs` (run in CI before the browser checks):

1. Runs `tools/spectrum2/generate.mjs --check`: both generated token files must
   match the pinned token package byte for byte.
2. Scans every hand-written web source (`web/index.html`, `gallery.html`,
   `app.css`, `s2.css`, `gallery.css`, `app.js`, `check-spectrum2.mjs` and the
   four `web/scripts/*.mjs`): fails on any hex, `rgb()`, `rgba()`, `hsl()` or
   named colour literal outside the token file.
3. Fails on any `px`, `rem` or `pt` length in `font-size`, `padding`, `margin`,
   `gap`, `width`, `height`, `border-radius`, `outline`, `top/left/right/bottom`
   outside the token file (media-query breakpoints are allowed; the five local
   helper variables are whitelisted and documented in the script).
4. Fails when any `var(--s2-*)` used in CSS/JS does not exist in the generated
   token file.
5. Fails when an interactive control (`button`, `a[href]`, `input`, `select`,
   `textarea`, `[role=switch]`, `[role=tab]`, `[contenteditable]`) has no S2
   component class, including controls built in `app.js` templates.
6. Fails when the font stack does not put Adobe Clean before Source Sans 3
   before Inter, or when an OFL file is missing, or when Adobe Clean font files
   are present in the repository.

`web/scripts/check-web.mjs` then runs the full functional browser suite at
1440×900 and 390×844, dark and light, and scans the layout for sideways
scrolling and clipped text.

## S2 components not used yet

Terrane has no matching control for these S2 components, so they are not in
the UI or the gallery:

- **ComboBox / Autocomplete** — the node graph filter and layer filter are
  plain `SearchField`; there is no suggestion list.
- **DatePicker / Calendar / DateRangePicker / TimeField** — no dates in the
  editor.
- **ColorArea / ColorSlider / ColorSwatch / ColorWheel / ColorField** — the
  material and colour panels use pickers and sliders over numeric channels, not
  an S2 colour picker.
- **TagGroup / Tag / Tabs (vertical)** — Terrane has no tag model or side tab
  bar.
- **TreeView / ListView / TableView / GridList / Menu / MenuTrigger /
  ContextualHelp / Popover (general)** — the layer column is a list of Cards
  and the graph is a custom canvas; there is no table or tree view. The only
  popover-like surface is the native Picker dropdown.
- **Accordion (multi) / DisclosureGroup** — panels use a single Section header;
  nothing collapses more than one level.
- **Breadcrumbs / Pagination / ProgressCircle / Meter / RangeSlider** —
  erosion progress is text in the status line, not an S2 progress component.
- **IllustratedMessage / EmptyState** — the layer filter empty state is plain
  text in the list.
- **AvatarGroup / Badge / CardView / Image / Thumbnail (as separate
  component)** — no users, media library or card grid; layer thumbnails are
  part of the Card.
- **DropZone / FileTrigger (as S2 components)** — files are chosen through
  hidden native file inputs styled as S2 Buttons.
- **Infinite silence / skeleton loaders** — generation shows a busy label on
  the button, not an S2 skeleton.

## Desktop app

The desktop app is **not egui**: it is a winit + wgpu immediate-mode renderer
(`crates/terrane-app/src/ui.rs`) with its own text atlas (`font.rs`), icons
(`icons.rs`) and theme (`theme.rs`). No official Spectrum 2 crate for egui
exists, and egui_kittest is not applicable to this codebase, so:

- `tools/spectrum2/generate.mjs` also writes
  `crates/terrane-app/src/spectrum_tokens.rs` (2736 constants, same token
  values).
- `crates/terrane-app/src/theme.rs` maps every `Theme` role to one S2 semantic
  token (light and dark statics) and takes spacing, border widths, radii, type
  sizes, line height and motion from S2 global tokens on the desktop scale.
  All Primer colours, radii, fonts and type sizes are gone. The 707 colour
  roles keep their old field names so the chrome code reads S2 roles everywhere.
- `font.rs` embeds Source Sans 3 Regular/SemiBold and its glyph sizes follow S2
  (12 / 14 / 18 / 20).
- `layout()` in `main.rs` follows the mockup proportions: left column 20%,
  centre viewport 50%, right node-graph column 30%, 48px top bar, clamped at the
  960px minimum window (260 / 400 / 300) so panels never overlap.
- Rust tests assert the S2 light/dark roles, the S2 scale values and the
  mockup layout proportions (`spectrum2_roles_match_tokens_in_both_themes`,
  `spacing_radius_and_type_follow_spectrum2_scale`,
  `spectrum2_layout_matches_mockup_proportions`).

Since 1.3.2 the desktop chrome primitives live in
`crates/terrane-app/src/primitives.rs`: button, icon button, tabs, segmented
control, slider, number field, text field, picker, combobox, switch, checkbox,
tooltip, section, disclosure, split pane, table, badge, toast, dialog,
scrollable list (layer card), status item, toolbar, panel header, node card,
project block and the workbench specimen. The top bar, project block, graph
panel header, node cards, node geometry, legend strip, sliders and actions all
come from these primitives; `main.rs` keeps only layout and hit testing. The
workbench is `terrane-app --workbench OUT.png --theme dark|light --density
comfortable|compact` at 1440×1140 and `web/workbench.html` (four panes, same
primitives by name).

What is **not** yet on primitives: the older desktop panels (materials,
objects, maps, export dialogs, masks) in `editor.rs`/`main.rs` still draw with
the original immediate-mode code on S2 tokens, and the desktop text atlas is
ASCII-only.

## Token tiers (1.3.2)

Generated by `tools/spectrum2/generate.mjs` from pinned `@adobe/spectrum-tokens`
15.9.1 (motion from `@react-spectrum/s2` 1.9.0) into
`web/src/spectrum-tokens.css` and `crates/terrane-app/src/spectrum_tokens.rs`:

- **Tier 1** — 707 colour roles × light/dark, 977 scale tokens × desktop/mobile,
  1040 plain tokens, 5 easings, 7 durations (the original 2736 custom
  properties).
- **Tier 2** — 47 semantic colour roles (`--t2-surface-*`, `--t2-ink-*`,
  `--t2-border-*`, `--t2-focus-*`, `--t2-overlay-*`), 36 sizes (control
  heights, gaps, pads, radii, borders, focus, slider/switch/checkbox, list
  row, type sizes, node width) and 2 plain line-heights. Comfortable is the
  default; `[data-density="compact"]` on `html` (web) or `Density::Compact`
  (desktop) switches the density sizes. `prefers-reduced-motion: reduce`
  zeroes the duration tokens.
- **Tier 3** — 79 component tokens (`--t3-button-*`, `--t3-field-*`,
  `--t3-tab-*`, `--t3-node-*`, `--t3-table-*`, `--t3-toast-*`, ...), each
  mapped to a Tier 2 name (so density and theme flow through) or a Tier 1
  token.

Light and dark are selected only by tokens (`[data-color-mode]` on web,
`ThemeMode` on desktop); no component CSS or Rust primitive contains a colour
literal. All 24 primitives in the order are present in both
`web/src/workbench.js` and `primitives.rs`/`workbench()`, dark and light,
comfortable and compact. `web/src/s2.css` carries the matching web components
with the same names (`s2-Button`, `s2-ActionButton`, `s2-Tab`,
`s2-SegmentedControl`, `s2-Slider`, `s2-NumberField`, `s2-TextField`,
`s2-Picker`, `s2-Combobox`, `s2-Switch`, `s2-Checkbox`, `s2-Tooltip`,
`s2-Section`, `s2-Disclosure`, `s2-SplitPane`, `s2-Table`, `s2-Badge`,
`s2-Toast`, `s2-Dialog`, `s2-List`, `s2-StatusBar`, `s2-Toolbar`,
`s2-PanelHeader`, `s2-NodeCard`).

## Workbench and snapshots

- Desktop specimen: `terrane-app --snapshot OUT.png --width 1440 --height 1140 --workbench --theme dark|light --density comfortable|compact`; images `docs/measurements/workbench-{dark,light}-{comfortable,compact}.png`.
- Web specimen: `web/workbench.html` (four panes in one page; `?mode=&density=` filters in scripts); images `docs/measurements/workbench-web-{mode}-{density}.png` and `workbench-web-mobile-390-dark-comfortable.png`.
- Snapshot tests: `crates/terrane-app/tests/workbench_snapshot.rs` renders six cases through the real offscreen wgpu path (`workbench-{dark,light}-{comfortable,compact}` at 1440×1140, `app-{dark,light}-1440` at 1440×900) and compares against `crates/terrane-app/tests/golden/` (mean channel diff < 3.0, changed pixels < 2%). egui_kittest does not apply: the desktop app is winit + wgpu, not egui. CI runs the test with `TERRANE_REQUIRE_GPU=1` on lavapipe (`mesa-vulkan-drivers`), so a missing adapter or a layout break fails the job.

## Proof gallery

- `web/gallery.html` — every S2 component in dark and light side by side
  (desktop) and stacked (mobile), with the token version and count on the page.
- `docs/measurements/gallery-desktop-1440.png`,
  `docs/measurements/gallery-mobile-390.png`.
- `docs/DESIGN_AUDIT.md` — audit findings, fixes and before/after images.

## v1.4.0 additions

Desktop primitives added in `crates/terrane-app/src/primitives.rs` for the
converted panels: `sidebar_frame` (docked panel surface + shared
`panel_header`), `floating_frame` (elevated rounded panel + shared header),
`list_item` (single-line measured row with selected/hover fills), `thumb_card`
(thumbnail + reserved measured text lines), `empty_state` (dashed well with
centred measured text), `field_label` (label row shared by text/number fields)
and `path_dialog` (backdrop + `dialog_frame` + label + focused `text_field` +
keyboard hint). The workbench has a new "Panels and dialogs" specimen and the
snapshot suite covers the converted panels (`panel-materials-dark`,
`panel-map-dark`, `panel-objects-dark`, `panel-mask-dark`,
`panel-export-dialog-dark`). Web keeps the `s2-*` classes already listed above;
the graph node card now reads its type sizes from the Tier 3 tokens at draw
time.


## v1.5.0 additions

No new primitive, component class or generated token was added. The three new
web surfaces use the existing S2 primitives and tokens only:

- **Masks and splat panel** (panel id `masks`): Card-layer rail entry, Button,
  Picker, Slider + NumberField, Switch, TextField, InlineAlert, Section notes
  and Badge list rows. Workbench case `masks-splat` in all four panes;
  screenshots `docs/measurements/web-masks-splat-{dark,light,compact}-1440.png`;
  panel screenshot `web/checks/masks-panel-960x640-dark.png`.
- **Rivers and roads panel** (panel id `paths`, new files `web/src/paths.js`,
  `web/src/paths.css` added to the Spectrum 2 scan): Button, Picker, Slider +
  NumberField, InlineAlert, Section notes, Card-layer entry. Workbench case
  "Rivers and roads path editor" in all four panes; screenshots
  `docs/measurements/workbench-paths-{dark,light}-{comfortable,compact}.png`.
- **Project library panel** (panel id `library`, new file `web/src/library.js`
  added to the Spectrum 2 scan): Card, TextField, SearchField, Picker, Button,
  ActionButton, Badge, InlineAlert; workbench CSS classes `wb-lib-*`. Workbench
  case "Project library: folder rows, tag chips, slot cards, search and filter,
  empty state" in all four panes; screenshots
  `docs/measurements/workbench-web-library-{dark,light}-{comfortable,compact}.png`.
- `check-spectrum2.mjs` scans both new JS files and still requires the 11
  desktop goldens.

## v1.5.0 additions

- Rivers and roads panel (panel id `paths`): new S2 `s2-Switch` "Snap points
  to the 1/64 grid", draft text ("draft (needs 2 points to carve)") and
  Carve disabled under 2 points; workbench case "Rivers and roads path editor"
  refreshed in all four panes (`docs/measurements/workbench-paths-{dark,light}-{comfortable,compact}.png`)
  and recorded in `docs/DESIGN_AUDIT.md` row 4.
- Status dialog "Not tested" line names Linux Playwright WebKit as reported
  separately in `web/checks/webkit.json` and keeps hardware GPU, macOS Safari,
  iOS and a physical phone as untested. `node web/scripts/check-spectrum2.mjs`
  passes on the final release branch; generated token files were not edited.

## v1.6.0 additions

- Web save-slot cards show mask layers and splat materials as S2 `Badge`
  elements (`.tw-lib-slot-layers`, `.tw-slot-layer-mask`,
  `.tw-slot-layer-splat`) using Spectrum 2 tokens and primitives; large-grid
  save refusals use S2 `InlineAlert` elements `#persist-refusal` (Local save
  panel) and `#lib-persist-refusal` (Project library panel). Export panel adds
  an S2 switch `#export-bake-layers`. `node web/scripts/check-spectrum2.mjs`
  passes on the final release branch.
