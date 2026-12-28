# Brand: Meridian

Terrane's visual identity is **Meridian**: deep ink and sea teals, a bright
teal accent, warm land colours and amber highlights. It is meant to feel like a
quiet instrument for reading landscapes: dark where the tool chrome sits, warm
and natural where the terrain sits, teal for water, data and interaction.

The palette is defined once in `crates/terrane-core/src/palette.rs` and used by
the renderer, map exports and documentation.

## Palette

| Name | Hex | RGB | Use |
| --- | --- | --- | --- |
| Ink | `#0B1620` | 11, 22, 32 | Dark background, wireframe backdrop, body text on light |
| Deep | `#0E3B43` | 14, 59, 67 | Deep water, dark panels |
| Sea | `#124E5C` | 18, 78, 92 | Sea water, secondary dark surfaces |
| Meridian | `#1FA7A0` | 31, 167, 160 | Primary accent, links, focus rings, brand teal |
| Shallow | `#4FB8B0` | 79, 184, 176 | Shallow water, hover states |
| Sand | `#E3D2A6` | 227, 210, 166 | Beaches, low gentle ground, warm neutral |
| Grass | `#7FA35C` | 127, 163, 92 | Meadows, gentle mid slopes |
| Forest | `#3F6B4B` | 63, 107, 75 | Forested slopes, dark green |
| Rock | `#817A6E` | 129, 122, 110 | Rock faces, neutral borders |
| Rock Dark | `#4B4742` | 75, 71, 66 | Shadowed cliffs, muted text on light |
| Snow | `#F4F6F8` | 244, 246, 248 | Snow and ice, light page background |
| Sediment | `#C49A6C` | 196, 154, 108 | Deposited sediment, silt |
| Erosion | `#B4553A` | 180, 85, 58 | Erosion scars, warnings on light backgrounds |
| Amber | `#E0A23C` | 224, 162, 60 | Highlights, warnings, sun-warmed accents |
| Flow | `#4FD1C5` | 79, 209, 197 | Flow lines, data highlights |
| Wet | `#2F6F80` | 47, 111, 128 | Wet ground, cool mid-tone |
| Wire | `#8BE9E0` | 139, 233, 224 | Wireframe lines |
| Paper | `#F7F4EE` | 247, 244, 238 | Document background, light panels |

`INK` through `WIRE` are the sixteen core colours in `palette::ALL`; `Paper` is
an extra light neutral for documents.

## Rules

1. **Teal is for water, flow and interaction.** Use Meridian, Shallow, Flow and
   Wet for water, flow maps and focus or link states. Do not tint land with the
   brand teal except through flow sheen and wetness, which come from real data.
2. **Land colours follow elevation, slope and curvature first.** Rock, grass,
   sand, snow and sediment are assigned from terrain properties; sediment and
   erosion tints come from the stored maps, never painted on arbitrarily.
3. **Amber is rare.** Use it for one highlighted value or warning at a time.
   Do not use it for large fills.
4. **Dark chrome, warm terrain.** Tool backgrounds use Ink, Deep and Sea. The
   terrain itself stays in natural warm land tones so it reads as landscape,
   not as UI.
5. **Wireframe is ink and wire.** The wireframe render is Ink background with
   Wire lines; no other accent is added.
6. **Data colours keep their meaning.** On every ramp and chart: flow is teal,
   erosion is rust, deposition is sediment, wetness is blue-teal, snow is the
   lightest value. Do not swap these between maps.
7. **Contrast.** Body text on Paper or Snow is Ink or Rock Dark. Light text on
   Ink is Snow. Do not put Rock or Grass text on Ink for small sizes.
8. **Maps use the same palette as renders.** `height` is grayscale; `shaded`
   uses the clay ramp (Ink shadow through warm clay to Snow); `colour` follows
   the render materials; `flow`, `erosion`, `deposition` and `wetness` use
   ramps built from Flow, Erosion, Sediment and Wet over dark tones.
9. **Names.** The product is "Terrane". Presets are lowercase words: alpine,
   island, canyon, badlands, dunes. File extension is `.terrane`; the crate and
   binary prefix is `terrane-` or `terrane`.
10. **No stock imagery.** Hero images in the README and releases come from the
    renderer with the release binary and the showcase script. If an image is not
    reproducible by `scripts/build-showcase.sh`, it is not a Terrane image.

## Editor look (v0.2.0)

`terrane-app` follows the Gouge / OpenEmber editor style with the Meridian
palette, built from the same colours in `crates/terrane-app/src/ui.rs`.

- **Dark chrome, warm terrain.** Panels use Ink (`#0B1620`), Deep and Sea;
  hairlines and secondary buttons use Rock Dark. The 3D viewport keeps the
  natural terrain colours from the renderer.
- **Type.** One built-in 5x7 bitmap font, drawn from a generated glyph atlas at
  integer scales: 1x for labels, 2x for titles. No web fonts, no system font
  dependency and no typed glyphs or emoji as icons.
- **Icons are drawn.** Tool, file and node icons are lines, rectangles and
  circles placed by the immediate-mode UI (`ui.rs`): arrows for raise/lower,
  waves for smooth, a level bar for flatten, an orbit ring for the camera, and
  a colored port dot per socket type.
- **Port colours.** Heightfield ports are Meridian teal (`#1FA7A0`), scalar
  ports Amber (`#E0A23C`), mask ports Flow (`#4FD1C5`). The same colours are
  used on the node, on links and in the legend so data type reads at a glance.
- **Selection and focus.** The active tool or node uses Sea fill with a
  Meridian outline; hover uses Shallow. Undo/redo and unsaved state are shown
  with text labels, not colour alone.
- **Layout.** Three regions: a 292 px left tool and parameter panel, the
  viewport, and a 420 px node graph on the right, with a 48 px top bar. The
  window minimum is 960x640; panels never overlap at that size and the default
  eight-node graph fits the graph canvas without panning.
- **Images.** Editor screenshots in `examples/renders` (`editor.png`,
  `editor-graph.png`, `editor-min.png`, `editor-mask.png`, `editor-splat.png`,
  `editor-texture.png`, `editor-textured.png`, `splat-terrain.png`) come from
  the offscreen snapshot mode of the release binary through
  `scripts/build-showcase.sh`, so they are reproducible on a headless machine
  with llvmpipe.

## Editor look (v0.3.0)

Masks and splats extend the Meridian look without new accent colours.

- **Mask view** renders the active mask as a neutral grayscale albedo over the
  terrain, so slope, flow, wetness, curvature and painted masks read as data,
  not decoration. Water is hidden in mask view.
- **Splat view** uses the fixed eight-colour material palette (grass, sand,
  rock, snow, water, earth, moss, clay) shared by the editor overlay and the
  exported `<prefix>-preview.png`; the colours are weighted by material weight
  per cell and shaded by the terrain shader. Water is hidden in splat view.
- **`MASKS / SPLATS` panel** sits in the viewport with Meridian-outlined
  buttons for view cycle, mask cycle, material cycle, assign material, new
  noise/height mask, invert/blur mask and add mask generator/operation nodes.
  It uses the same Ink/Deep/Sea surfaces, Rock Dark hairlines and Meridian
  focus outline as the rest of the editor; mask ports use Flow and mask fields
  use the same teal family as heightfield ports.
- **Mask and splat planes** exported as PNG are grayscale 8-bit data images;
  only the combined preview uses material colours. Mask previews in
  `examples/renders` (`mask-*.png`) are grayscale.

## Editor look (v0.5.0)

Colour layers and textures extend the same panel family.

- **`COLOUR / TEXTURE` panel** sits below `MASKS / SPLATS` in the viewport with
  the same Ink/Deep/Sea surfaces, Rock Dark hairlines and Meridian-outlined
  buttons: add colour layer (cycling palette), layer cycle, blend cycle,
  opacity -/+, enable/disable, remove, add texture layer, cycle texture and
  roughness -/+. The active colour layer name is shown in the status bar.
- **Texture view** shows the baked albedo colour map as an overlay on the
  terrain, like mask and splat views; water is hidden. Terrain and Shaded views
  use baked material channels on the terrain shader when the project has them.
- **Texture renders** (`textured-terrain.png`, `textured-closeup.png`) use the
  normal terrain renderer with baked material channels; the albedo and
  roughness bakes (`bake-colour.png`, `bake-roughness.png`) are grid-resolution
  8-bit PNGs written by `terrane bake`.

River, road and object views extend the same palette:

- **River view** draws carved river corridors in bright cyan-blue
  (`rgb(50, 140, 235)` scaled by mask value), **Road view** draws road
  corridors in warm amber (`rgb(235, 175, 50)` scaled by mask value), and
  **Objects view** draws object footprints in warm orange (`rgb(255, 150, 40)`
  scaled by footprint value). Draft river and road polylines are drawn over
  the viewport in cyan and amber.
- **Objects panel** replaces the node list in the left panel while active
  (Ink/Deep surfaces, Sea active rows, Rock Dark hairlines, Meridian-outlined
  action buttons), with compact paired action buttons for add, import, place,
  remove, snap, rotation, scale and offset.
- **Carve parameters** use the same compact `-` / `+` rows as the graph
  parameters in the left panel, with Finish, Undo point and Cancel actions.

## Editor look (v0.6.0)

The Prompt panel follows the same surfaces and typography.

- **Prompt panel** replaces the left-panel palette area when opened from the
  top-bar `Prompt` button. It uses Ink/Deep surfaces, Sea buttons, Meridian
  outlines for primary actions and the compact `-` / `+` seed stepper, with
  Snow text and Shallow secondary text. The panel states that nothing is
  applied until Accept.
- **Disclosure line** names the source in plain words: `OFFLINE KEYWORD RULES
  (NO MODEL, NO NETWORK)` for offline plans, or the local model name and
  loopback endpoint for explicitly enabled model plans.
- **Proposal details** list the preset, seed, matched keywords, node and
  connection counts and every wrapped step. The `editor-prompt.png` showcase
  snapshot shows an unapplied offline mountain-and-river proposal.

## Editor look (v1.3.1): Adobe Spectrum 2

Terrane 1.3.1 replaces the Primer theme with Adobe Spectrum 2 on desktop and
web. See [SPECTRUM2.md](SPECTRUM2.md) and [DESIGN_AUDIT.md](DESIGN_AUDIT.md).

- **Tokens.** `tools/spectrum2/generate.mjs` reads the pinned
  `@adobe/spectrum-tokens` 15.9.1 JSON and writes `web/src/spectrum-tokens.css`
  (2736 custom properties) and `crates/terrane-app/src/spectrum_tokens.rs`
  (2736 constants). `crates/terrane-app/src/theme.rs` maps every role to one S2
  light/dark semantic token; spacing, radii, type sizes, line height and motion
  come from S2 global tokens.
- **Web components.** Every control is an S2 component: Button, ActionButton,
  Slider, NumberField, TextField, SearchField, Picker, Tabs, Switch, Checkbox,
  Tooltip, Card, Section, InlineAlert, StatusLight, Toast, Dialog,
  CloseButton, Link, Divider, scrollbar and focus ring (full table in
  SPECTRUM2.md). The layout follows 25tonsna's mockup.
- **Fonts.** Stack: Adobe Clean (licensed, not bundled) → Source Sans 3 →
  Inter. Source Sans 3 and Inter are self-hosted with their OFL files; Source
  Sans 3 draws on machines without Adobe Clean.
- **Desktop.** The winit + wgpu editor draws with the generated S2 tokens and
  Source Sans 3; its widget geometry is not yet rebuilt to S2 component specs
  (listed in SPECTRUM2.md). The desktop showcase snapshots were not
  re-captured in 1.3.1.
- **Checks.** `web/scripts/check-spectrum2.mjs` fails on stale token files,
  hard-coded colours/sizes/spacing and unstyled interactive controls.

## Editor look (v1.1.0): GitHub Primer (replaced in 1.3.1)

Terrane 1.1.0 replaces the hand-rolled editor chrome with GitHub Primer while
keeping the Meridian palette for terrain, maps and renders.

- **Tokens.** `crates/terrane-app/src/theme.rs` ports the `@primer/primitives`
  9.1.1 functional roles for dark and light themes: `canvas.default`,
  `canvas.inset`, `canvas.subtle`, `canvas.overlay`, `fg.default`, `fg.muted`,
  `fg.onEmphasis`, `fg.accent`, `fg.success`, `fg.attention`, `fg.danger`,
  `border.default`, `border.muted`, `border.emphasis`, `border.accent*` and
  the accent/success/attention/danger emphasis fills, plus action and control
  states. Spacing uses Primer's 4px grid (`4, 8, 12, 16, 24`), borders are
  1px hairlines (`BORDER_THIN`) or 2px focus rings (`BORDER_THICK`), and radii
  follow Primer's small/medium/large scale.
- **Components.** Every panel and widget is drawn as a Primer component:
  canvas and inset panel surfaces, 1px borders, rounded buttons in default,
  primary (green emphasis) and danger styles, quiet icon buttons, accent focus
  outlines on selected tools, nodes and rows, inset list rows and subtle
  header labels. The top bar, left parameter/tool panel, viewport overlays
  (Masks/Splats, Colour/Texture, carve rows), Objects panel, Prompt panel,
  node graph canvas and status bar all use the same theme.
- **Light/dark toggle.** A working theme toggle button sits in the top bar
  (sun/moon Octicon) and on `Ctrl+Shift+T`; `terrane-app --theme light|dark`
  selects the theme for snapshots and startup, and the editor state keeps
  `theme` (default dark) in undo-independent UI state. The terrain viewport
  keeps its Meridian data colours; only the chrome switches.
- **Type.** Inter 4.1 regular and semibold TTFs are vendored under
  `crates/terrane-app/assets/` (with `Inter-LICENSE.txt`, SIL OFL 1.1) and
  rasterised at 12, 14, 16 and 20px through `fontdue`. No system font, web
  font or bitmap glyph set is used.
- **Icons.** 47 real `@primer/octicons` 19.11.0 16px SVG paths are embedded in
  `crates/terrane-app/src/icons.rs`, parsed, supersampled and rasterised into
  an R8 atlas bound as a texture. Tools, file actions, node kinds, panel
  buttons, the theme toggle and status icons all draw Octicons; there are no
  typed glyphs or emoji as icons.
- **Snapshots (1.1.0 era, Primer; not re-captured in 1.3.1).** `editor.png`, `editor-graph.png`, `editor-min.png`,
  `editor-mask.png`, `editor-splat.png`, `editor-texture.png`,
  `editor-textured.png`, `editor-river.png`, `editor-road.png`,
  `editor-objects.png`, `editor-prompt.png`, `editor-full-node-set.png`,
  `editor-tile-node.png` and `splat-terrain.png` are re-rendered in the Primer
dark theme; `editor-light.png` shows the Primer light theme.

## Objects panel and CSG (v1.2.0)

The Objects panel takes the full left column while open (floating mask and
colour overlay panels hide) so objects, the selection outline and the RGB axis
gizmo stay visible. It is built from the same Primer components: a 16px
`package` Octicon header with a total count, a selectable object list
(accent-muted selected row with an accent-muted border), a two-column grid of
default buttons with Octicons (`package`, `database`, `triangle-up`, `upload`,
`copy`, `pencil`, `screen-full`, `trash`, `sync`), an inline **Name** field with a **Rename** button, a transform section with three columns
of labelled inset numeric fields (focus border is the Primer accent),
a CSG section with an `arrow-switch` target selector and three buttons
(**Union**, **Subtract**, **Intersect**), a full-width **Close objects**
button with an `x` Octicon, and the usual status dot/line. All spacing is on
the 4px grid, radii use the existing 4/6/12px Primer scale, and both light and
dark roles come from `theme.rs`; `copy` was added as the 47th real Octicon.
Shell-image rendering in the viewport stays the Meridian terrain palette; the
selection outline and axis gizmo use Primer accent/red/green/blue roles.
Snapshots: `editor-objects-csg-dark.png` and `editor-objects-csg-light.png`.

## Interchange and tiles (v0.7.0)

Version 0.7.0 adds no new editor controls, so the editor look is unchanged
from v0.6.0. The new showcase images follow the same Meridian palette:
`tiled-world.png` and `tiled-mosaic.png` use the colour terrain palette with
the sea plane, and `geotiff-map-preview.png` is the 8-bit shaded relief map of
the tiled world. Raster exports and tile manifests are data files and carry no
brand colours.
