# Interchange and tiles (v0.7.0)

Terrane 0.7.0 adds raster interchange exports and tiled builds. Everything in
this document is implemented in `terrane-core::interchange` and
`terrane-core::tile`, exposed by the CLI (`terrane export`, `terrane tile`) and
by MCP (`terrane_export`, `terrane_tile_*`). `.terrane` stays at format v5.

## Raster exports

All raster exports are written directly as bytes with no GPU and no external
library. They are uncompressed and deterministic.

| Format | Container | Samples | Maps |
| --- | --- | --- | --- |
| `exr16` | OpenEXR 2.0, scanline, `NO_COMPRESSION` | IEEE binary16 half float | height, shaded, colour, normal, flow, erosion, deposition, wetness |
| `exr32` | OpenEXR 2.0, scanline, `NO_COMPRESSION` | IEEE binary32 float | same as `exr16` |
| `tiff16` | Classic little-endian TIFF, one strip per row | 16-bit unsigned integer | height, shaded, colour, normal |
| `tiff32` | Classic little-endian TIFF, one strip per row | IEEE binary32 float | height, shaded, colour, normal, flow, erosion, deposition, wetness |
| `geotiff16` | `tiff16` plus GeoTIFF tags | 16-bit unsigned integer | height, shaded, colour, normal |
| `geotiff32` | `tiff32` plus GeoTIFF tags | IEEE binary32 float | height, shaded, colour, normal, flow, erosion, deposition, wetness |

Map values:

- `height`: normalized grid values `0..1`. Multiply by `height_scale_m` for
  metres. This matches `raw32` and the 16-bit PNG heightmap.
- `flow`, `erosion`, `deposition`, `wetness`: the raw stored float values.
  They need erosion maps; without them the export fails with a clear error.
- `shaded`, `colour`, `normal`: the 8-bit map values scaled to `0..1` in
  three channels (`R`, `G`, `B`). They are not recomputed at float precision.
- `normal` (1.1.0): OpenGL-convention tangent-space normal map (`R` east `+X`,
  `G` north `+Y`, `B` out `+Z`; flat terrain is `128,128,255`). CLI and MCP
  accept `--normal-strength` / `normal_strength` in `0..=16` (default 1.0)
  for PNG, EXR, TIFF and GeoTIFF exports; `0` gives a flat map.

### Baked mask and splat layers

`terrane export --bake-layers` (MCP `terrane_export` with `"bake_layers": true`)
on a height export writes mask and splat contents into the same file where the
container has channels:

- `exr16`, `exr32`, `tiff16`, `tiff32`, `geotiff16`, `geotiff32`: one extra
  channel per mask layer (`mask_<name>`, non-alphanumeric runs turned into `_`,
  duplicates suffixed `_2`, `_3`, ...) and per splat material
  (`splat_<material>`), after the `height` channel, in stored 0..1 weights.
  The JSON/CLI report lists the baked layers in `baked_layers` as
  `mask:<name>` and `splat:<material>` entries; the channel list is `height`
  followed by the derived `mask_*` / `splat_*` channel names.
- `png16`, `png8`, `raw16`, `raw32`: single-plane formats cannot store extra
  channels. They drop masks and splats and list the dropped layers in
  `dropped_layers`; the browser export panel also reports the dropped names in
  its status message. `--bake-layers` on these formats applies to the height
  map only.

The browser web build supports baking masks and splats into `exr16` (and
`exr32` through the same worker) only. It prices the combined export (working
f32 plane per channel plus output scanlines) against the same 1,024 MiB
resident budget as imports and mask operations before allocating anything, and
refuses with a message that states the parts of the resident plan when the
combined export would cross it. Desktop CLI/MCP exports are limited by host
memory; `--stride` does not apply to raster channels.

### OpenEXR details

- Magic `76 2f 31 01`, version field `2` (single-part scanline).
- Attributes: `channels` (`chlist`), `compression` (`0`, no compression),
  `dataWindow` and `displayWindow` (`box2i`), `lineOrder` (`0`), `pixelAspectRatio`,
  `screenWindowCenter`, `screenWindowWidth` and a `comments` string.
- Channel order is alphabetical (`B`, `G`, `R` for RGB; `Y` for single channel; baked height exports use `height`, `mask_*`, `splat_*`, sorted alphabetically as the channel list requires).
- One scanline per chunk, absolute 64-bit offset table, 4-byte aligned chunk
  starts. Pixel types are `1` (HALF) for `exr16` and `2` (FLOAT) for `exr32`.
- Half conversion rounds to nearest even, handles subnormals, overflow to
  infinity and NaN.

### TIFF and GeoTIFF details

- Classic TIFF (`II`, 42), little-endian, uncompressed, one row per strip,
  chunky planar configuration.
- Tags: 256 ImageWidth, 257 ImageLength, 258 BitsPerSample, 259 Compression
  (1), 262 PhotometricInterpretation (1 gray, 2 RGB), 270 ImageDescription,
  273 StripOffsets, 277 SamplesPerPixel, 278 RowsPerStrip, 279 StripByteCounts,
  284 PlanarConfiguration (1), 338 ExtraSamples (0 unspecified for baked layer
  channels), 339 SampleFormat (1 unsigned or 3 IEEE float). BitsPerSample and
  SampleFormat are arrays of SamplesPerPixel entries; baked height exports set
  PhotometricInterpretation to 1 with one sample per channel.
- GeoTIFF adds 33550 ModelPixelScaleTag (`pixel_size_x`, `pixel_size_y`, 0),
  33922 ModelTiepointTag (`0, 0, 0, origin_x, origin_y, 0`), 34735
  GeoKeyDirectoryTag and 34737 GeoAsciiParamsTag.
- GeoKeyDirectoryTag version 1.1.0 with keys: 1024 GTModelTypeGeoKey = 1
  (projected), 1025 GTRasterTypeGeoKey = 1 (PixelIsArea), 3072
  ProjectedCSTypeGeoKey = 32767 (user-defined), 3076 ProjLinearUnitsGeoKey =
  9001 (metre), 1026 GTCitationGeoKey pointing at the citation string.
- Default pixel size is `world_size_m / width` in X and `world_size_m / height`
  in Y. `--pixel-size` sets both. The top-left tiepoint is `(origin_x, origin_y)`
  in metres; raster rows run south, as the GeoTIFF model requires.

### Limits

- Only uncompressed scanline OpenEXR is written. Tiled EXR, multi-part EXR,
  compression (ZIP, PIZ, DWAA) and deep data are not written.
- Only uncompressed classic TIFF is written. BigTIFF (over 4 GiB), LZW/Deflate
  compression, tiles and multi-page files are not written.
- GeoTIFF uses a user-defined projected CRS in metres. Arbitrary EPSG codes,
  datum shifts and vertical CRS tags are not written.
- `tiff16` and `geotiff16` are unsigned 16-bit, not half float. They support
  height, shaded, colour and normal maps only; raw derivative floats need
  `tiff32` or `geotiff32`.
- EXR and TIFF files are limited by memory and the 8192x8192 heightfield limit;
  classic TIFF offsets are 32-bit.

### Verification

`crates/terrane-core/tests/interchange.rs` contains independent parsers for
OpenEXR and TIFF/GeoTIFF. They read the magic, version, attributes, offset
table, scanline chunks, IFD entries, tags and sample bytes, decode half and
float samples, and compare values with the source heightfield and maps. The
tests cover `exr16`, `exr32`, RGB EXR, `tiff16`, `tiff32`, RGB TIFF,
`geotiff16`, `geotiff32`, geo tags and error cases, and the 1.1.0 normal-map
exports (`normal` map in EXR, TIFF and GeoTIFF). CLI and MCP tests check the
same formats through the public commands.

No external image viewer, GIS tool or EXR tool was installed in the build VM
(`identify`, `tiffinfo`, `exrheader` and similar tools were not present), so no
third-party application was used to open these files. Compatibility with
specific applications is therefore not claimed from a test. The files follow
the published OpenEXR 2.0 scanline and classic TIFF 6.0 / GeoTIFF 1.1 layouts
listed above.

## Tiled builds

A tile set is a folder with `tiles.json` and tile `.terrane` v5 files named
`<prefix>_r<row>_c<col>.terrane`.

```bash
terrane tile build --out-dir tiles --cols 4 --rows 4 --tile-size 1024 \
  --generator fbm --seed 21 --frequency 3.4 --octaves 8 \
  --name "Big world" --world-size 8192 --height-scale 1500 \
  --ops '[{"op":"curve","points":[[0,0],[0.5,0.6],[1,1]]}]' --json
terrane tile combine --in-dir tiles --out world.terrane --json
terrane tile split --in world.terrane --out-dir parts --cols 4 --rows 4 --json
```

How seamless borders work:

- `Pipeline::tiled_heightfield` evaluates the base generator, generator
  operands and operations at global world coordinates. A cell at global
  `(gx, gy)` uses `u = gx / (world_width - 1)` and `v = gy / (world_height - 1)`,
  with `aspect_y = world_height / world_width`, exactly like a full-world run.
- Without `AutoLevel`, the combined tiles are bit-identical to
  `Pipeline::run` on the full world. The tests check every seam pair against
  the full grid and check that the cross-seam step equals the full-grid step.
- `AutoLevel` needs global percentiles. Tiled builds compute them once from a
  deterministic global sample of at most 128x128 points and use the same
  low/high values for every tile. Tiles match each other at borders, but a
  single full-world run may stretch slightly differently because it uses all
  cells for percentiles.
- Tiled builds write one tile at a time, so peak memory is one tile
  (`tile_width * tile_height * 4` bytes for the heightfield plus file buffers),
  not the whole world.
- Tiled builds do not run erosion. Erosion is non-local and would need halo
  exchange; run erosion on a combined project or per tile with the
  understanding that tile borders are not seamless after independent erosion.
- Total world width and height are capped at 8192 samples, the `.terrane` v5
  limit, so a tile set can always be combined back into one project. Each tile
  must be at least 16x16 samples. Example maximum: 8x8 tiles of 1024 samples =
  8192x8192 (64 tiles, 256 MiB combined heightfield, 4 MiB per tile).
- `tile split` requires width and height to divide evenly by `cols` and `rows`.
  It copies heights and all four erosion maps exactly. It does not split the
  graph, masks, splat map, textures, albedo layers, rivers, roads or objects.
- `tile combine` validates the manifest, tile sizes and map presence, then
  stitches heights and maps in row-major order. Mixed map presence is rejected.
- `tiles.json` has `format: "terrane-tiles"`, `version: 1`, layout fields,
  shared `meta` and a row-major `tiles` list.

## Render farm

```bash
terrane tile render --in-dir tiles --out-dir renders --width 720 --height 450 \
  --mode colour --jobs 2 --mosaic mosaic.png --json
```

- Resumable: a tile whose PNG already exists in `--out-dir` is skipped unless
  `--force` is given. `render-manifest.json` is rewritten after each tile with
  `rendered`, `skipped`, `failed` counts and per-tile status.
- Parallel where real: `--jobs N` (1 to 64) runs N OS threads, each loading one
  tile and creating its own wgpu instance. On llvmpipe the workers share CPU
  cores; on a hardware GPU they share the device. `--jobs 1` renders in the
  calling thread.
- Each tile is rendered with its own heightfield. `world_size_m` is scaled by
  `tile_width / world_width` so slopes match the combined world render (exact
  for square worlds; `Meta` stores one square world size).
- `--mosaic out.png` stitches all tile PNGs into one PNG. Images must have the
  same pixel size; the mosaic is `cols * width` by `rows * height`.
- Limits: this is a single-machine farm. There is no queue across machines, no
  distributed scheduler, no partial-tile resume (a tile is rendered whole), and
  no automatic retry. A failed tile is reported and the command exits non-zero.
  Tile rendering uses the heightfield only; stored objects and material maps
  are not in tile files.

## CLI and MCP summary

- `terrane export --format exr16|exr32|tiff16|tiff32|geotiff16|geotiff32`
  with `--map`, and `--origin-x`, `--origin-y`, `--pixel-size` for GeoTIFF.
- `terrane tile build|split|combine|render`.
- MCP: `terrane_export` (extended formats), `terrane_tile_build`,
  `terrane_tile_split`, `terrane_tile_combine`, `terrane_tile_render`.


## glTF and GLB scenes (1.3.0)

`terrane export --format gltf|glb` (MCP `terrane_export` with `format:
"gltf"|"glb"`, editor Export glTF) writes the whole project as a static glTF
2.0 scene: terrain mesh with POSITION/NORMAL/TEXCOORD_0/indices and a PBR
material (baked albedo, roughness in G/B with metallic 0, combined normal),
every splat weight PNG and packed splat PNG as named images, and every placed
object as its own node and mesh. `.gltf` stores the buffer as a base64
data-URI; `.glb` uses a binary chunk. `extras.terrane` records the terrain
mesh/material indices, image names and splat/packed texture refs. Import
(`terrane object add --kind gltf --gltf FILE`, MCP `kind: "gltf"|"glb"` with
`gltf_path`, editor Import glTF) reads `.gltf`/`.glb` buffers from data URIs,
external files, BIN chunks or embedded GLB data, honours accessor byte strides
(0 = tightly packed) and bakes node transforms. Imported materials and
animations are ignored. Limits: static scene only (no cameras, lights, skins
or animations); imported meshes share the 200,000 vertex / 400,000 triangle
cap of OBJ/STL.


### Browser RAW32 maps and multi-file glTF (v1.9.0)

- The browser Export panel `Download RAW32 map` exports the map layer picked
  in the PNG section as headerless little-endian float32 samples. `height` and
  the scalar auxiliary maps (`flow`, `erosion`, `deposition`, `wetness`,
  `sediment`) write one channel per cell; `normal`, `shaded` and `colour` write
  three interleaved channels R,G,B per cell (normal/shaded/colour values are
  the shared core map values scaled to `0..1`, the same as PNG/EXR). Height
  RAW32 is unchanged. Auxiliary maps without erosion maps are refused with
  "run hydraulic erosion first". The export is priced against the 1,024 MiB
  resident plan before allocation.
- Multi-file glTF import reads external buffers and external images (PNG,
  JPEG or WebP) in the browser from a picked folder (`Import glTF folder`, one
  `.gltf` plus files under its folder) or a picked ZIP (`Import glTF ZIP`).
  `terrane-core::gltf::parse_gltf_with_loader` and `parse_glb_with_loader`
  share the parsing path with desktop; desktop `parse_gltf`/`load_gltf_file`
  keep reading from the file's directory and now also validate external and
  embedded images. Browser folder paths and ZIP names are relative to the main
  `.gltf`; external image data is read and checked for PNG/JPEG/WebP magic and
  optional `mimeType`, then materials stay ignored (meshes only). Imported
  images and buffers count toward the 64 MiB total import limit.
- Clear refusals for multi-file glTF:
  - missing external buffer or image: `cannot read glTF buffer/image N 'uri': file 'uri' is not in the picked folder or ZIP` (objects stay as they were);
  - image bytes that are not PNG/JPEG/WebP, or do not match `mimeType`;
  - absolute paths, drive/scheme URIs, backslashes and `..` path traversal in a
    glTF URI or ZIP entry name: `must be a relative path...` or `contains path
    traversal ('..') and is refused`;
  - malformed data URI or bad base64; glTF buffer truncated or over 256 MiB;
    image over 64 MiB;
  - ZIP with no `.gltf` (or read error): `no .gltf file was found...`;
    encrypted entry (`is encrypted and cannot be read`); ZIP64 archive/entry
    (`not supported`); unsupported compression method other than stored or
    deflate; deflate without `DecompressionStream`; CRC32 mismatch; entry over
    64 MiB or archive expanding over 64 MiB; ZIP over 64 MiB; damaged central
    directory/local header; truncated archive; missing main `.gltf`.
  - single-file `.gltf`/`.glb` import stays unchanged, and a single external
    reference without picked files is refused with the same clear missing-file
    message. OBJ/STL stays unchanged.
