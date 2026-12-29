# Terrane web 1.3.0-web.13 (core 1.4.0) - 2026-12-29

- Grid ceiling raised to 4096×4096 (1 undo step; 896 MiB plan plus resident
  last-export buffer against the 1,024 MiB budget; 8192×8192 refused at
  3,200 MiB). Measured browser peaks in `docs/MEASUREMENTS.md`.
- 16-bit PNG and EXR download for height, erosion and the selected map
  (`tw_export_raster`); heightfield import from PNG16/8 and our EXR
  (`tw_import_heightmap`) through the Generate panel.
- Graph node cards use the desktop geometry and read density-aware type sizes
  from the tokens.
- Local wasm `terrane_web.wasm`: 1,525,604 bytes, sha256
  `1f8eb9129abf849955d3a40dc03d36210a9a26cda05aee8fc02d2ea730b9f3b6`.
- Live Pages build (<https://opencodepers.github.io/terrane/build.json>, commit
  `a7de84c`, built 2026-12-29T01:28:18Z): wasm **1,524,108 bytes**, sha256
  `d809bf1ee2ed54b8279ca70bd21dad281b5e1d4ffb40f9c745e800a42a26ed19`
  (the Pages toolchain builds its own wasm; local release was 1,525,604
  bytes, sha256 `1f8eb9129abf849955d3a40dc03d36210a9a26cda05aee8fc02d2ea730b9f3b6`).

**Not in the browser build:** node graph, masks/splat/material layers,
rivers/roads/pads/protect masks, mesh objects and CSG, extended erosion
processes, TIFF/GeoTIFF/RAW export, general OpenEXR/TIFF import, glTF/GLB
export or import, native file dialogs, prompt plans, CLI, MCP server and tile
render farm.
