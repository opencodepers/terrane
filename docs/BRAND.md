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
