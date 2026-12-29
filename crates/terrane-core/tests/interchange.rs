use std::collections::HashMap;
use std::fs;
use tempfile::tempdir;
use terrane_core::interchange::{
    f16_to_f32, f32_to_f16, raster_bytes, write_raster, GeoRef, RasterFormat,
};
use terrane_core::maps::{self, MapKind};
use terrane_core::{Heightfield, Maps, Meta, TerraneError};

fn test_hf(w: usize, h: usize) -> Heightfield {
    let meta = Meta {
        name: "interchange test".into(),
        world_size_m: 2000.0,
        height_scale_m: 500.0,
        sea_level_m: 10.0,
        seed: 3,
    };
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / (w - 1) as f32;
            let v = y as f32 / (h - 1) as f32;
            data.push(
                (0.5 + 0.45 * (u * 3.1 + v * 2.3).sin() * (u * 5.0 - v).cos()).clamp(0.0, 1.0),
            );
        }
    }
    let mut hf = Heightfield::from_data(w, h, data, meta).unwrap();
    let cells = w * h;
    hf.maps = Maps {
        erosion: (0..cells).map(|i| (i % 17) as f32 * 0.001).collect(),
        deposition: (0..cells).map(|i| (i % 11) as f32 * 0.0005).collect(),
        flow: (0..cells).map(|i| ((i % 23) as f32) * 2.5).collect(),
        wetness: (0..cells).map(|i| (i % 7) as f32 / 7.0).collect(),
        sediment: Vec::new(),
    };
    hf.maps.sediment =
        terrane_core::sediment_map(&hf.maps.erosion, &hf.maps.deposition, &hf.maps.flow, cells);
    hf
}

fn check_half_conversion() {
    for v in [
        0.0f32,
        -0.0,
        1.0,
        -1.0,
        0.5,
        0.25,
        0.333_333_34,
        65504.0,
        1e-5,
        1e-7,
    ] {
        let h = f32_to_f16(v);
        let back = f16_to_f32(h);
        let tol = (v.abs() * 1e-3).max(1e-6);
        assert!(
            (back - v).abs() <= tol,
            "half roundtrip {v} -> {h:#06x} -> {back}"
        );
    }
    let inf = f32_to_f16(f32::INFINITY);
    assert_eq!(inf & 0x7c00, 0x7c00);
    assert_eq!(inf & 0x03ff, 0);
    assert_eq!(f16_to_f32(f32_to_f16(1.5)), 1.5);
    assert_eq!(f16_to_f32(f32_to_f16(-2.25)), -2.25);
}

struct Exr {
    attrs: HashMap<String, Vec<u8>>,
    channels: Vec<(String, i32)>,
    width: usize,
    height: usize,
    compression: u8,
    planes: HashMap<String, Vec<f32>>,
}

fn parse_exr(bytes: &[u8]) -> Exr {
    assert_eq!(&bytes[0..4], &[0x76, 0x2f, 0x31, 0x01], "EXR magic");
    assert_eq!(
        u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
        2,
        "EXR version"
    );
    let mut pos = 8usize;
    let mut attrs = HashMap::new();
    while bytes[pos] != 0 {
        let end = pos + bytes[pos..].iter().position(|&b| b == 0).unwrap();
        let name = String::from_utf8(bytes[pos..end].to_vec()).unwrap();
        pos = end + 1;
        let end = pos + bytes[pos..].iter().position(|&b| b == 0).unwrap();
        let typ = String::from_utf8(bytes[pos..end].to_vec()).unwrap();
        pos = end + 1;
        let size = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        let data = bytes[pos..pos + size].to_vec();
        pos += size;
        if name == "channels" {
            assert_eq!(typ, "chlist");
        }
        attrs.insert(name, data);
    }
    pos += 1;
    // Channel list.
    let chdata = &attrs["channels"];
    let mut cpos = 0usize;
    let mut channels = Vec::new();
    while chdata[cpos] != 0 {
        let end = cpos + chdata[cpos..].iter().position(|&b| b == 0).unwrap();
        let name = String::from_utf8(chdata[cpos..end].to_vec()).unwrap();
        cpos = end + 1;
        let ptype = i32::from_le_bytes(chdata[cpos..cpos + 4].try_into().unwrap());
        cpos += 4;
        assert_eq!(chdata[cpos], 0);
        assert_eq!(&chdata[cpos + 1..cpos + 4], &[0, 0, 0]);
        cpos += 4;
        let xs = i32::from_le_bytes(chdata[cpos..cpos + 4].try_into().unwrap());
        let ys = i32::from_le_bytes(chdata[cpos + 4..cpos + 8].try_into().unwrap());
        assert_eq!((xs, ys), (1, 1));
        cpos += 8;
        channels.push((name, ptype));
    }
    assert_eq!(cpos + 1, chdata.len());
    let window = &attrs["dataWindow"];
    let read_i32 = |i: usize| i32::from_le_bytes(window[i * 4..i * 4 + 4].try_into().unwrap());
    assert_eq!(read_i32(0), 0);
    assert_eq!(read_i32(1), 0);
    let width = (read_i32(2) + 1) as usize;
    let height = (read_i32(3) + 1) as usize;
    assert_eq!(attrs["displayWindow"].as_slice(), window.as_slice());
    let compression = attrs["compression"][0];
    let mut offsets = Vec::with_capacity(height);
    for _ in 0..height {
        offsets.push(u64::from_le_bytes(bytes[pos..pos + 8].try_into().unwrap()) as usize);
        pos += 8;
    }
    let bps = |ptype: i32| match ptype {
        1 => 2usize,
        2 => 4,
        other => panic!("bad pixel type {other}"),
    };
    let row_bytes: usize = width * channels.iter().map(|(_, t)| bps(*t)).sum::<usize>();
    let mut planes: HashMap<String, Vec<f32>> = channels
        .iter()
        .map(|(n, _)| (n.clone(), Vec::with_capacity(width * height)))
        .collect();
    for (i, &off) in offsets.iter().enumerate() {
        assert!(off >= pos, "offset table and scanlines overlap");
        assert_eq!(off % 4, 0, "EXR scanline offsets are 4-byte aligned");
        assert_eq!(
            i32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()) as usize,
            i
        );
        let size = i32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap()) as usize;
        assert_eq!(size, row_bytes);
        assert!(off + 8 + size <= bytes.len());
        let mut p = off + 8;
        for (name, ptype) in &channels {
            for _ in 0..width {
                let v = match ptype {
                    1 => {
                        let bits = u16::from_le_bytes(bytes[p..p + 2].try_into().unwrap());
                        p += 2;
                        // Independent half decode.
                        let sign = if bits & 0x8000 != 0 { -1.0f32 } else { 1.0 };
                        let exp = ((bits >> 10) & 0x1f) as i32;
                        let mant = (bits & 0x3ff) as f32 / 1024.0;
                        sign * if exp == 0 {
                            mant * 2.0f32.powi(-14)
                        } else if exp == 31 {
                            if mant == 0.0 {
                                f32::INFINITY
                            } else {
                                f32::NAN
                            }
                        } else {
                            (1.0 + mant) * 2.0f32.powi(exp - 15)
                        }
                    }
                    2 => {
                        let v = f32::from_le_bytes(bytes[p..p + 4].try_into().unwrap());
                        p += 4;
                        v
                    }
                    _ => unreachable!(),
                };
                planes.get_mut(name).unwrap().push(v);
            }
        }
        assert_eq!(p, off + 8 + size);
    }
    let max_off = offsets.iter().copied().max().unwrap();
    let end = max_off + 8 + row_bytes;
    assert!(
        end <= bytes.len() && bytes.len() - end < 4,
        "trailing padding"
    );
    for o in &offsets {
        assert!(
            (*o + 8 + row_bytes) % 4 == 0,
            "scanline chunk starts are 4-byte aligned"
        );
    }
    Exr {
        attrs,
        channels,
        width,
        height,
        compression,
        planes,
    }
}

#[test]
fn exr_headers_and_float32_roundtrip() {
    check_half_conversion();
    let hf = test_hf(19, 17);
    let dir = tempdir().unwrap();
    let path = dir.path().join("height.exr");
    let info = write_raster(&path, &hf, RasterFormat::Exr32, MapKind::Height, None).unwrap();
    assert_eq!(
        (info.channels, info.sample, info.width, info.height),
        (1, "float32", 19, 17)
    );
    let bytes = fs::read(&path).unwrap();
    assert_eq!(info.bytes, bytes.len() as u64);
    let exr = parse_exr(&bytes);
    assert_eq!(exr.compression, 0, "NO_COMPRESSION");
    assert_eq!(exr.channels, vec![("Y".to_string(), 2)]);
    assert_eq!((exr.width, exr.height), (19, 17));
    assert_eq!(exr.attrs["lineOrder"], [0]);
    assert_eq!(exr.attrs["pixelAspectRatio"], 1.0f32.to_le_bytes());
    assert_eq!(exr.attrs["screenWindowWidth"], 1.0f32.to_le_bytes());
    let y = &exr.planes["Y"];
    for (a, b) in y.iter().zip(hf.data.iter()) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
    // Derivative map exports its raw float values, not a normalized copy.
    let flow_path = dir.path().join("flow.exr");
    write_raster(&flow_path, &hf, RasterFormat::Exr32, MapKind::Flow, None).unwrap();
    let flow = parse_exr(&fs::read(&flow_path).unwrap());
    for (a, b) in flow.planes["Y"].iter().zip(hf.maps.flow.iter()) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

#[test]
fn exr16_writes_half_samples() {
    let hf = test_hf(18, 16);
    let dir = tempdir().unwrap();
    let path = dir.path().join("height16.exr");
    let info = write_raster(&path, &hf, RasterFormat::Exr16, MapKind::Height, None).unwrap();
    assert_eq!((info.sample, info.channels), ("float16", 1));
    let exr = parse_exr(&fs::read(&path).unwrap());
    assert_eq!(exr.channels, vec![("Y".to_string(), 1)]);
    let y = &exr.planes["Y"];
    for (a, b) in y.iter().zip(hf.data.iter()) {
        assert!((a - b).abs() <= 1e-3, "half sample {a} vs {b}");
    }
}

#[test]
fn exr_rgb_colour_channels_are_sorted_alphabetically() {
    let hf = test_hf(16, 16);
    let dir = tempdir().unwrap();
    let path = dir.path().join("colour.exr");
    write_raster(&path, &hf, RasterFormat::Exr32, MapKind::Colour, None).unwrap();
    let exr = parse_exr(&fs::read(&path).unwrap());
    let names: Vec<&str> = exr.channels.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, vec!["B", "G", "R"]);
    let rgb = maps::colour_map(&hf).unwrap();
    for i in 0..hf.cells() {
        assert!((exr.planes["R"][i] - rgb[i * 3] as f32 / 255.0).abs() < 1e-6);
        assert!((exr.planes["G"][i] - rgb[i * 3 + 1] as f32 / 255.0).abs() < 1e-6);
        assert!((exr.planes["B"][i] - rgb[i * 3 + 2] as f32 / 255.0).abs() < 1e-6);
    }
}

type Ifd = HashMap<u16, (u16, u32, Vec<u8>)>;

struct Tiff {
    ifd: Ifd,
    width: usize,
    height: usize,
    samples: usize,
    bits: Vec<u16>,
    sample_format: Vec<u16>,
    strip: Vec<u8>,
}

fn parse_tiff(bytes: &[u8]) -> Tiff {
    assert_eq!(&bytes[0..2], b"II", "little-endian TIFF");
    assert_eq!(u16::from_le_bytes(bytes[2..4].try_into().unwrap()), 42);
    let ifd_off = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes(bytes[ifd_off..ifd_off + 2].try_into().unwrap()) as usize;
    let size_of = |typ: u16| match typ {
        2 => 1usize,
        3 => 2,
        4 => 4,
        12 => 8,
        other => panic!("unexpected TIFF type {other}"),
    };
    let mut ifd = HashMap::new();
    let mut prev_tag = 0u16;
    for i in 0..count {
        let b = ifd_off + 2 + i * 12;
        let tag = u16::from_le_bytes(bytes[b..b + 2].try_into().unwrap());
        assert!(tag > prev_tag, "IFD tags are sorted");
        prev_tag = tag;
        let typ = u16::from_le_bytes(bytes[b + 2..b + 4].try_into().unwrap());
        let n = u32::from_le_bytes(bytes[b + 4..b + 8].try_into().unwrap());
        let total = n as usize * size_of(typ);
        let data = if total <= 4 {
            bytes[b + 8..b + 8 + total].to_vec()
        } else {
            let offset = u32::from_le_bytes(bytes[b + 8..b + 12].try_into().unwrap()) as usize;
            assert!(offset + total <= bytes.len());
            bytes[offset..offset + total].to_vec()
        };
        ifd.insert(tag, (typ, n, data));
    }
    let shorts = |tag: u16| -> Vec<u16> {
        let (typ, _, data) = &ifd[&tag];
        assert_eq!(*typ, 3, "tag {tag} is SHORT");
        data.chunks_exact(2)
            .map(|c| u16::from_le_bytes(c.try_into().unwrap()))
            .collect()
    };
    let long = |tag: u16| -> u32 {
        let (typ, n, data) = &ifd[&tag];
        assert_eq!((*typ, *n), (4, 1), "tag {tag} is LONG");
        u32::from_le_bytes(data[..4].try_into().unwrap())
    };
    let width = long(256) as usize;
    let height = long(257) as usize;
    let samples = shorts(277)[0] as usize;
    let bits = shorts(258);
    let sample_format = shorts(339);
    let strip_off = long(273) as usize;
    let strip_len = long(279) as usize;
    assert_eq!(long(278) as usize, height, "one row per strip");
    assert_eq!(shorts(259)[0], 1, "uncompressed");
    assert_eq!(shorts(284)[0], 1, "chunky");
    let strip = bytes[strip_off..strip_off + strip_len].to_vec();
    assert_eq!(
        strip.len(),
        width * height * samples * (bits[0] as usize / 8)
    );
    Tiff {
        ifd,
        width,
        height,
        samples,
        bits,
        sample_format,
        strip,
    }
}

fn tiff_u16(t: &Tiff) -> Vec<u16> {
    t.strip
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

fn tiff_f32(t: &Tiff) -> Vec<f32> {
    t.strip
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

#[test]
fn tiff16_height_roundtrip() {
    let hf = test_hf(16, 16);
    let dir = tempdir().unwrap();
    let path = dir.path().join("height.tiff");
    let info = write_raster(&path, &hf, RasterFormat::Tiff16, MapKind::Height, None).unwrap();
    assert_eq!(
        (info.channels, info.sample, info.georeferenced),
        (1, "uint16", false)
    );
    let t = parse_tiff(&fs::read(&path).unwrap());
    assert_eq!((t.width, t.height, t.samples), (16, 16, 1));
    assert_eq!(t.bits, vec![16]);
    assert_eq!(t.sample_format, vec![1]);
    let vals = tiff_u16(&t);
    let expected: Vec<u16> = hf
        .data
        .iter()
        .map(|h| (h.clamp(0.0, 1.0) * 65535.0).round() as u16)
        .collect();
    assert_eq!(vals, expected);
    assert!(!t.ifd.contains_key(&33550), "plain TIFF has no geo tags");
}

#[test]
fn tiff32_float_height_and_derivative_roundtrip() {
    let hf = test_hf(17, 16);
    let dir = tempdir().unwrap();
    let path = dir.path().join("height.tif");
    let info = write_raster(&path, &hf, RasterFormat::Tiff32, MapKind::Height, None).unwrap();
    assert_eq!((info.channels, info.sample), (1, "float32"));
    let t = parse_tiff(&fs::read(&path).unwrap());
    assert_eq!(t.bits, vec![32]);
    assert_eq!(t.sample_format, vec![3], "IEEE float");
    let v = tiff_f32(&t);
    for (a, b) in v.iter().zip(hf.data.iter()) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
    let flow_path = dir.path().join("flow.tif");
    write_raster(&flow_path, &hf, RasterFormat::Tiff32, MapKind::Flow, None).unwrap();
    let flow = parse_tiff(&fs::read(&flow_path).unwrap());
    let fv = tiff_f32(&flow);
    for (a, b) in fv.iter().zip(hf.maps.flow.iter()) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

#[test]
fn tiff32_rgb_colour_map_roundtrip() {
    let hf = test_hf(18, 16);
    let dir = tempdir().unwrap();
    let path = dir.path().join("colour.tif");
    let info = write_raster(&path, &hf, RasterFormat::Tiff32, MapKind::Colour, None).unwrap();
    assert_eq!((info.channels, info.sample), (3, "float32"));
    let t = parse_tiff(&fs::read(&path).unwrap());
    assert_eq!(t.samples, 3);
    assert_eq!(t.bits, vec![32, 32, 32]);
    assert_eq!(t.sample_format, vec![3, 3, 3]);
    assert_eq!(shorts_photometric(&t), 2);
    let rgb = maps::colour_map(&hf).unwrap();
    let vals = tiff_f32(&t);
    assert_eq!(vals.len(), hf.cells() * 3);
    for i in 0..hf.cells() * 3 {
        assert!((vals[i] - rgb[i] as f32 / 255.0).abs() < 1e-6);
    }
}

fn shorts_photometric(t: &Tiff) -> u16 {
    let (_, _, data) = &t.ifd[&262];
    u16::from_le_bytes(data[..2].try_into().unwrap())
}

#[test]
fn geotiff_tags_scale_tiepoint_geokeys_and_values() {
    let hf = test_hf(20, 16);
    let dir = tempdir().unwrap();
    let path = dir.path().join("height-geo.tiff");
    let geo = GeoRef::from_heightfield(&hf, 500_000.0, 4_200_000.0, None).unwrap();
    assert_eq!(geo.pixel_size_x, 100.0);
    assert_eq!(geo.pixel_size_y, 125.0, "world_size / height");
    let info = write_raster(
        &path,
        &hf,
        RasterFormat::GeoTiff32,
        MapKind::Height,
        Some(geo.clone()),
    )
    .unwrap();
    assert!(info.georeferenced);
    let t = parse_tiff(&fs::read(&path).unwrap());
    assert_eq!(t.bits, vec![32]);
    assert_eq!(t.sample_format, vec![3]);
    let v = tiff_f32(&t);
    for (a, b) in v.iter().zip(hf.data.iter()) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
    let (typ, n, data) = &t.ifd[&33550];
    assert_eq!((*typ, *n), (12, 3), "ModelPixelScaleTag is 3 DOUBLEs");
    let scale: Vec<f64> = data
        .chunks_exact(8)
        .map(|c| f64::from_le_bytes(c.try_into().unwrap()))
        .collect();
    assert_eq!(scale, vec![100.0, 125.0, 0.0]);
    let (typ, n, data) = &t.ifd[&33922];
    assert_eq!((*typ, *n), (12, 6), "ModelTiepointTag is 6 DOUBLEs");
    let tie: Vec<f64> = data
        .chunks_exact(8)
        .map(|c| f64::from_le_bytes(c.try_into().unwrap()))
        .collect();
    assert_eq!(tie, vec![0.0, 0.0, 0.0, 500_000.0, 4_200_000.0, 0.0]);
    let (typ, n, data) = &t.ifd[&34735];
    assert_eq!(*typ, 3);
    let keys: Vec<u16> = data
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes(c.try_into().unwrap()))
        .collect();
    assert_eq!(keys[0], 1);
    assert_eq!(keys[1], 1);
    assert_eq!(keys[2], 0);
    let nkeys = keys[3] as usize;
    assert_eq!(nkeys, 5);
    assert_eq!(keys.len(), 4 + nkeys * 4);
    assert_eq!(*n, keys.len() as u32);
    let key = |id: u16| -> (u16, u16) {
        for k in 0..nkeys {
            let b = 4 + k * 4;
            if keys[b] == id {
                return (keys[b + 1], keys[b + 3]);
            }
        }
        panic!("geo key {id} missing");
    };
    assert_eq!(key(1024), (0, 1), "projected model type");
    assert_eq!(key(1025), (0, 1), "PixelIsArea");
    assert_eq!(key(3072), (0, 32767), "user-defined projection");
    assert_eq!(key(3076), (0, 9001), "metres");
    let (loc, value) = key(1026);
    assert_eq!(loc, 34737, "citation lives in GeoAsciiParamsTag");
    assert_eq!(value as usize, 0);
    let (typ, _, data) = &t.ifd[&34737];
    assert_eq!(*typ, 2);
    let citation = String::from_utf8_lossy(data);
    assert!(citation.starts_with("Terrane local metres: interchange test|"));
    // 16-bit GeoTIFF height keeps unsigned values and geo tags.
    let p16 = dir.path().join("height-geo16.tiff");
    write_raster(
        &p16,
        &hf,
        RasterFormat::GeoTiff16,
        MapKind::Height,
        Some(geo),
    )
    .unwrap();
    let t16 = parse_tiff(&fs::read(&p16).unwrap());
    assert_eq!(t16.bits, vec![16]);
    assert_eq!(t16.sample_format, vec![1]);
    assert!(t16.ifd.contains_key(&33550));
    assert!(t16.ifd.contains_key(&33922));
    assert!(t16.ifd.contains_key(&34735));
}

#[test]
fn raster_errors_are_clear() {
    let hf = test_hf(16, 16);
    let dir = tempdir().unwrap();
    let p = dir.path().join("x.bin");
    assert!(matches!(
        RasterFormat::parse("bmp"),
        Err(TerraneError::Invalid(_))
    ));
    // No maps present: derivative exports must not silently write zeros.
    let mut flat = Heightfield::new(16, 16, 0.4, hf.meta.clone()).unwrap();
    let err = write_raster(&p, &flat, RasterFormat::Exr32, MapKind::Flow, None).unwrap_err();
    assert!(matches!(err, TerraneError::MissingMaps(_)), "{err}");
    // 16-bit TIFF cannot hold raw derivative floats.
    let err = write_raster(&p, &hf, RasterFormat::Tiff16, MapKind::Flow, None).unwrap_err();
    assert!(matches!(err, TerraneError::Invalid(_)), "{err}");
    // GeoTIFF requires georeferencing when called directly.
    let err = write_raster(&p, &hf, RasterFormat::GeoTiff32, MapKind::Height, None).unwrap_err();
    assert!(matches!(err, TerraneError::Invalid(_)), "{err}");
    let err = GeoRef::from_heightfield(&hf, 0.0, 0.0, Some(0.0)).unwrap_err();
    assert!(matches!(err, TerraneError::Invalid(_)));
    flat.maps = Maps::default();
    let err = write_raster(&p, &flat, RasterFormat::Tiff32, MapKind::Erosion, None).unwrap_err();
    assert!(matches!(err, TerraneError::MissingMaps(_)));
}

#[test]
fn raster_bytes_matches_write_raster_for_height_and_erosion() {
    // Even width keeps the test-side EXR parser's row-end alignment check valid.
    let hf = test_hf(24, 19);
    let dir = tempdir().unwrap();
    for (format, file) in [
        (RasterFormat::Exr16, "h16.exr"),
        (RasterFormat::Exr32, "h32.exr"),
    ] {
        let bytes = raster_bytes(&hf, format, MapKind::Height).unwrap();
        assert_eq!(&bytes[0..4], &[0x76, 0x2f, 0x31, 0x01], "EXR magic");
        let path = dir.path().join(file);
        let info = write_raster(&path, &hf, format, MapKind::Height, None).unwrap();
        let on_disk = fs::read(&path).unwrap();
        assert_eq!(bytes, on_disk, "in-memory and file EXR must be identical");
        assert_eq!(info.bytes, bytes.len() as u64);
        let exr = parse_exr(&bytes);
        assert_eq!((exr.width, exr.height), (24, 19));
        assert_eq!(exr.planes["Y"].len(), 24 * 19);
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for v in &exr.planes["Y"] {
            assert!(v.is_finite());
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        assert!(lo >= 0.0 && hi <= 1.0, "height range {lo}..{hi}");
        assert!(hi - lo > 0.1, "height spans a real range");
        for (a, b) in exr.planes["Y"].iter().zip(hf.data.iter()) {
            if format == RasterFormat::Exr16 {
                assert_eq!(f32_to_f16(*a), f32_to_f16(*b));
            } else {
                assert_eq!(a.to_bits(), b.to_bits());
            }
        }
    }
    for format in [RasterFormat::Exr16, RasterFormat::Exr32] {
        let bytes = raster_bytes(&hf, format, MapKind::Erosion).unwrap();
        let exr = parse_exr(&bytes);
        let y = &exr.planes["Y"];
        assert_eq!(y.len(), 24 * 19);
        let lo = y.iter().cloned().fold(f32::MAX, f32::min);
        let hi = y.iter().cloned().fold(f32::MIN, f32::max);
        assert!(lo >= 0.0, "erosion samples must be non-negative");
        assert!(hi > 0.0, "erosion must contain non-zero samples");
    }
    // TIFF without georeferencing works in memory as well and matches the file.
    let bytes = raster_bytes(&hf, RasterFormat::Tiff16, MapKind::Height).unwrap();
    let path = dir.path().join("h.tif");
    write_raster(&path, &hf, RasterFormat::Tiff16, MapKind::Height, None).unwrap();
    assert_eq!(bytes, fs::read(&path).unwrap());
}

#[test]
fn raster_bytes_refuses_geotiff_and_tiff16_derivatives() {
    let hf = test_hf(16, 16);
    let err = raster_bytes(&hf, RasterFormat::GeoTiff16, MapKind::Height).unwrap_err();
    assert!(matches!(err, TerraneError::Invalid(_)), "{err}");
    let err = raster_bytes(&hf, RasterFormat::Tiff16, MapKind::Erosion).unwrap_err();
    assert!(matches!(err, TerraneError::Invalid(_)), "{err}");
    let mut flat = Heightfield::new(16, 16, 0.4, hf.meta.clone()).unwrap();
    flat.maps = Maps::default();
    let err = raster_bytes(&flat, RasterFormat::Exr16, MapKind::Erosion).unwrap_err();
    assert!(matches!(err, TerraneError::MissingMaps(_)), "{err}");
}
