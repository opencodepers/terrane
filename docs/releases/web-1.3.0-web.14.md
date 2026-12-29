# Terrane web 1.3.0-web.14 (core 1.4.0) - 2026-12-29

Browser feature turn. All facts below are from this turn's runs;
`docs/MEASUREMENTS.md` records the environment and the measured numbers.

- **Masks and splat maps in the browser:** mask layers from `terrane-core`
  generators (slope, height, curvature, flow, wetness, noise, painted) with
  invert, blur, erode, dilate, levels and combine operations and painted dabs;
  splat weights per material (grass, rock, sand, snow; add material, assign
  from mask or whole field, weight, replace switch, paint dab); 8-bit PNG splat
  export (RGB8 preview and grayscale8 material plane). Over-budget mask and
  splat operations are refused before allocation against the 1,024 MiB
  resident plan. Masks and splat are session state and are not saved in
  `.terrane` or `.tses`.
- **Rivers and roads in the browser:** polyline editing (click to add a point,
  drag to move, delete point/path), river width, depth, bed slope, meander
  noise, meander frequency and bank falloff; road width, shoulder, cut/fill
  mode, max cut slope, max fill slope and crown; carving through `carve_rivers`
  / `carve_roads` as one undoable edit; carved-river and road masks; paths and
  parameters survive `.terrane` save and open.
- **Project library:** folders and tags over the named local save slots,
  search and filter by name and tag, rename, move between folders, delete
  inside a folder; old slot records load unfiled with no tags; the 512 MiB
  per-slot budget is unchanged.
- **Browser evidence:** `web/scripts/check-firefox.mjs` runs a real Playwright
  Firefox check with its own report `web/checks/firefox.json` and screenshots,
  recorded separately from Chromium. CI result on this turn (GitHub
  ubuntu-24.04 runner, Playwright Firefox 162.0.1 headed under Xvfb, llvmpipe
  software GL): 15/15 checks passed. The local build VM could not create a
  WebGL context in Firefox, so that pass is CI evidence only.
- **Still not in the browser:** node graph, material layers, colour stacks,
  textures, pads, protect masks, mesh objects with CSG, extended erosion
  processes, plugins, TIFF/GeoTIFF/RAW/glTF export, OBJ/STL/glTF import, native
  file dialogs, CLI, MCP server, persistence of browser masks/splat in
  `.terrane`, and sync between browsers or devices.
- **Evidence on final main `c5203a6` (CI, ubuntu-24.04):** Chromium check
  123/123 (`web-checks` artifact, `report.json`); Firefox check 15/15
  (`firefox-checks` artifact, `firefox.json`); desktop window pixel baseline
  passed.
- **Live Pages build** (<https://opencodepers.github.io/terrane/build.json>,
  commit `c5203a6`, built 2026-12-29T04:37:47Z): version **1.3.0-web.14**,
  core 1.4.0, wasm **1,794,741 bytes**, sha256
  `e365dfcc4d062926b4a091da278e6e74e7b7016e397bd1d9d798ca61ddbf13fa`.
- **Not tested:** a hardware GPU, Safari, iOS or a physical phone. This VM has
  no hardware GPU, no Mac, no real phone and no Safari.
