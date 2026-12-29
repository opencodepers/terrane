//! Heightfield and erosion export: real files, read back, sample ranges checked.
//!
//! PNG16 is decoded with the `png` crate (independent reader). EXR is decoded
//! with the test-side parser in `interchange.rs` because no independent EXR
//! decoder is available in this build environment; the bytes are checked
//! against the same layout the writer documents (uncompressed scanlines).

use std::fs;
use tempfile::tempdir;
use terrane_core::interchange::{
    f32_to_f16, import_heightfield, import_heightfield_bytes, raster_bytes, write_raster,
    RasterFormat,
};
use terrane_core::maps::{self, MapKind};
use terrane_core::{erode_hydraulic, ErosionParams, Heightfield};

fn grid(w: usize, h: usize) -> Heightfield {
    // Normalised height grid (0..1) so the half-float EXR range is in [0, 1].
    let data: Vec<f32> = (0..w * h)
        .map(|i| {
            let x = (i % w) as f32 / w as f32;
            let y = (i / w) as f32 / h as f32;
            0.45 + 0.35 * (x * 6.0 + 0.3).sin() * (y * 5.0 + 0.2).cos()
        })
        .collect();
    let meta = terrane_core::Meta {
        name: "export".into(),
        seed: 7,
        ..terrane_core::Meta::default()
    };
    Heightfield::from_data(w, h, data, meta).unwrap()
}

fn eroded(w: usize, h: usize) -> Heightfield {
    let mut hf = grid(w, h);
    let params = ErosionParams {
        droplets: 8_000,
        ..ErosionParams::default()
    };
    erode_hydraulic(&mut hf, &params).unwrap();
    hf
}

fn read_png16(path: &std::path::Path) -> (usize, usize, Vec<u16>) {
    let file = fs::File::open(path).unwrap();
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let info = reader.info();
    assert_eq!(info.width, 64);
    assert_eq!(info.height, 64);
    assert_eq!(info.bit_depth, png::BitDepth::Sixteen);
    assert_eq!(info.color_type, png::ColorType::Grayscale);
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let out = reader.next_frame(&mut buf).unwrap();
    let bytes = &buf[..out.buffer_size()];
    assert_eq!(bytes.len(), 64 * 64 * 2);
    // 16-bit PNG samples are big-endian on the wire.
    let samples: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    (64, 64, samples)
}

#[test]
fn png16_height_and_erosion_files_read_back_with_sample_range() {
    let hf = grid(64, 64);
    let eroded_hf = eroded(64, 64);
    let dir = tempdir().unwrap();

    let hp = dir.path().join("height16.png");
    maps::save_map_png16(&hf, MapKind::Height, &hp).unwrap();
    let (w, h, samples) = read_png16(&hp);
    assert_eq!(samples.len(), w * h);
    let lo = *samples.iter().min().unwrap();
    let hi = *samples.iter().max().unwrap();
    assert!(hi > lo, "height must span a range, got {lo}..{hi}");
    let data_lo = hf.data.iter().cloned().fold(f32::MAX, f32::min);
    let data_hi = hf.data.iter().cloned().fold(f32::MIN, f32::max);
    assert!((lo as i32 - (data_lo * 65535.0).round() as i32).abs() <= 1);
    assert!((hi as i32 - (data_hi * 65535.0).round() as i32).abs() <= 1);

    let ep = dir.path().join("erosion16.png");
    maps::save_map_png16(&eroded_hf, MapKind::Erosion, &ep).unwrap();
    let (_w, _h, samples) = read_png16(&ep);
    let lo = *samples.iter().min().unwrap();
    let hi = *samples.iter().max().unwrap();
    assert!(hi > 0, "erosion must contain non-zero samples");
    assert_eq!(lo, 0, "erosion normalises its low end to zero");

    // The in-memory encoder produces the same bytes as the path writer.
    let bytes = maps::map_gray16(&hf, MapKind::Height).unwrap();
    assert_eq!(
        maps::encode_gray16_be_png(64, 64, &bytes).unwrap(),
        fs::read(&hp).unwrap()
    );
}

#[test]
fn exr16_height_and_erosion_files_and_bytes_have_expected_range() {
    let flat = grid(64, 64);
    let eroded_hf = eroded(64, 64);
    let dir = tempdir().unwrap();
    for (kind, name) in [
        (MapKind::Height, "height16.exr"),
        (MapKind::Erosion, "erosion16.exr"),
    ] {
        let hf = if kind == MapKind::Height {
            &flat
        } else {
            &eroded_hf
        };
        let bytes = raster_bytes(hf, RasterFormat::Exr16, kind).unwrap();
        assert_eq!(&bytes[0..4], &[0x76, 0x2f, 0x31, 0x01], "EXR magic");
        let path = dir.path().join(name);
        write_raster(&path, hf, RasterFormat::Exr16, kind, None).unwrap();
        let on_disk = fs::read(&path).unwrap();
        assert_eq!(bytes, on_disk);
        // Parse: magic(4) version(4) then attributes until 0, then offsets.
        let mut p = 8usize;
        loop {
            let name_start = p;
            while bytes[p] != 0 {
                p += 1;
            }
            if p == name_start {
                p += 1;
                break;
            }
            p += 1; // name NUL
            while bytes[p] != 0 {
                p += 1;
            }
            p += 1; // type NUL
            let size = i32::from_le_bytes(bytes[p..p + 4].try_into().unwrap()) as usize;
            p += 4 + size;
        }
        let mut offsets = Vec::new();
        for _ in 0..64 {
            offsets.push(u64::from_le_bytes(bytes[p..p + 8].try_into().unwrap()) as usize);
            p += 8;
        }
        let mut samples: Vec<f32> = Vec::with_capacity(64 * 64);
        for off in offsets {
            let y = i32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
            let row = i32::from_le_bytes(bytes[off + 4..off + 8].try_into().unwrap()) as usize;
            assert!((0..64).contains(&y));
            assert_eq!(row, 64 * 2);
            for x in 0..64 {
                let bits = u16::from_le_bytes(
                    bytes[off + 8 + x * 2..off + 10 + x * 2].try_into().unwrap(),
                );
                samples.push(terrane_core::interchange::f16_to_f32(bits));
            }
        }
        assert_eq!(samples.len(), 64 * 64);
        if let Some((i, v)) = samples.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            panic!(
                "{name}: non-finite sample at {i}: {v}; data max {} data[0] {} data[1] {}",
                hf.data.iter().cloned().fold(f32::MIN, f32::max),
                hf.data[0],
                hf.data[1]
            );
        }
        let lo = samples.iter().cloned().fold(f32::MAX, f32::min);
        let hi = samples.iter().cloned().fold(f32::MIN, f32::max);
        assert!(lo >= 0.0, "{name}: negative sample {lo}");
        if kind == MapKind::Height {
            let data_hi = hf.data.iter().cloned().fold(f32::MIN, f32::max);
            assert!((hi - data_hi).abs() < 0.01, "{name}: max {hi} vs {data_hi}");
            let first = samples[0];
            assert_eq!(f32_to_f16(first), f32_to_f16(hf.data[0]));
        } else {
            assert!(hi > 0.0, "erosion EXR must contain non-zero samples");
            let raw_hi = hf.maps.erosion.iter().cloned().fold(f32::MIN, f32::max);
            assert!((hi - raw_hi).abs() <= raw_hi * 0.01 + 1e-4);
        }
    }
}

fn encode_png_gray(w: u32, h: u32, depth: png::BitDepth, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(depth);
        let mut writer = enc.write_header().unwrap();
        writer.write_image_data(data).unwrap();
    }
    out
}

#[test]
fn heightfield_import_roundtrips_png16_exr16_exr32_and_png8() {
    let hf = eroded(64, 64);
    let dir = tempdir().unwrap();

    // PNG16 round-trip: samples match clamp(h)*65535 within one step, and
    // exporting the imported heightfield again gives identical bytes.
    let p1 = dir.path().join("h16.png");
    maps::save_map_png16(&hf, MapKind::Height, &p1).unwrap();
    let imp = import_heightfield(&p1).unwrap();
    assert_eq!((imp.width, imp.height), (64, 64));
    let mut max_png = 0.0f32;
    for (a, b) in imp.data.iter().zip(hf.data.iter()) {
        let expected = (b.clamp(0.0, 1.0) * 65535.0).round() / 65535.0;
        max_png = max_png.max((a - expected).abs());
    }
    assert!(
        max_png <= 1.0 / 65535.0 + 1e-6,
        "PNG16 round-trip error {max_png}"
    );
    let p2 = dir.path().join("h16-again.png");
    maps::save_map_png16(&imp, MapKind::Height, &p2).unwrap();
    assert_eq!(fs::read(&p1).unwrap(), fs::read(&p2).unwrap());

    // EXR16 round-trip.
    let e16 = dir.path().join("h16.exr");
    write_raster(&e16, &hf, RasterFormat::Exr16, MapKind::Height, None).unwrap();
    let imp16 = import_heightfield(&e16).unwrap();
    assert_eq!((imp16.width, imp16.height), (64, 64));
    // Half-float has ~11 bits of mantissa: compare relative to the stored
    // height (erosion can leave heights far above 1 on this grid).
    let max16 = imp16
        .data
        .iter()
        .zip(hf.data.iter())
        .map(|(a, b)| (a - b).abs() / b.abs().max(1.0))
        .fold(0.0f32, f32::max);
    assert!(max16 < 1e-3, "EXR16 import relative error {max16}");
    let again = raster_bytes(&imp16, RasterFormat::Exr16, MapKind::Height).unwrap();
    assert_eq!(again, fs::read(&e16).unwrap());

    // EXR32 round-trip.
    let e32 = dir.path().join("h32.exr");
    write_raster(&e32, &hf, RasterFormat::Exr32, MapKind::Height, None).unwrap();
    let imp32 = import_heightfield(&e32).unwrap();
    let max32 = imp32
        .data
        .iter()
        .zip(hf.data.iter())
        .map(|(a, b)| (a - b).abs() / b.abs().max(1.0))
        .fold(0.0f32, f32::max);
    assert!(max32 < 1e-6, "EXR32 import relative error {max32}");

    // 8-bit grayscale PNG: v/255.
    let raw: Vec<u8> = (0..64 * 64).map(|i| (i % 256) as u8).collect();
    let png8 = encode_png_gray(64, 64, png::BitDepth::Eight, &raw);
    let imp8 = import_heightfield_bytes(&png8).unwrap();
    assert_eq!((imp8.width, imp8.height), (64, 64));
    for (i, a) in imp8.data.iter().enumerate() {
        let expected = raw[i] as f32 / 255.0;
        assert!(
            (a - expected).abs() < 1e-6,
            "PNG8 sample {i}: {a} vs {expected}"
        );
    }
}

#[test]
fn heightfield_import_rejects_bad_input() {
    let hf = grid(64, 64);
    // RGB PNG is refused (not a heightfield).
    let mut rgb_png = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut rgb_png, 64, 64);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        let rgb = vec![128u8; 64 * 64 * 3];
        w.write_image_data(&rgb).unwrap();
    }
    let err = import_heightfield_bytes(&rgb_png).unwrap_err().to_string();
    assert!(err.contains("grayscale"), "unexpected RGB error: {err}");

    // Garbage and truncated files.
    let err = import_heightfield_bytes(b"not a heightfield")
        .unwrap_err()
        .to_string();
    assert!(err.contains("unrecognized"), "unexpected error: {err}");
    let exr = raster_bytes(&hf, RasterFormat::Exr16, MapKind::Height).unwrap();
    let err = import_heightfield_bytes(&exr[..exr.len() / 2]).unwrap_err();
    assert!(
        err.to_string().contains("truncated") || err.to_string().contains("EXR"),
        "{err}"
    );

    // A compressed EXR is refused with a clear message.
    let mut compressed = exr.clone();
    let tag = b"compression\0compression\0";
    let pos = compressed
        .windows(tag.len())
        .position(|w| w == tag)
        .expect("compression attribute present");
    let value_at = pos + tag.len() + 4;
    assert_eq!(compressed[value_at], 0);
    compressed[value_at] = 3; // ZIP
    let err = import_heightfield_bytes(&compressed)
        .unwrap_err()
        .to_string();
    assert!(err.contains("compression"), "unexpected error: {err}");

    // Too-small grids are refused by the heightfield size rules.
    let tiny_raw = vec![0u8; 4 * 4 * 2];
    let tiny = encode_png_gray(4, 4, png::BitDepth::Sixteen, &tiny_raw);
    let err = import_heightfield_bytes(&tiny).unwrap_err().to_string();
    assert!(err.contains("too small"), "unexpected error: {err}");
}
