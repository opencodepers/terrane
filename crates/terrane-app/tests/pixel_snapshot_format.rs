//! Pixel snapshot format check for platforms without Xvfb + lavapipe.
//!
//! On Windows CI there is no reproducible Xvfb/lavapipe stack, so the real
//! window pixel comparison runs on Linux only (`window_pixel.rs`). This test
//! checks the committed window baseline `tests/golden/window-1440x900-dark.png`
//! at the byte level: PNG signature, IHDR width/height, 8-bit RGB colour type
//! 2, compression/filter 0, no interlace, a valid CRC for every chunk and an
//! IDAT stream that decodes to 1440x900 RGB. It proves the snapshot format
//! contract; it does not prove window pixel output on that platform.

use std::path::Path;

const WIDTH: u32 = 1440;
const HEIGHT: u32 = 900;
const GOLDEN_NAME: &str = "window-1440x900-dark.png";

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[test]
fn window_golden_has_the_expected_png_format() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(GOLDEN_NAME);
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    assert!(
        bytes.len() > 8 + 25 + 12 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a],
        "not a PNG file"
    );
    // Walk every chunk and verify its CRC.
    let mut off = 8usize;
    let mut saw_ihdr = false;
    let mut saw_idat = false;
    let mut saw_iend = false;
    while off + 12 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[off..off + 4].try_into().unwrap()) as usize;
        let kind = &bytes[off + 4..off + 8];
        let data = &bytes[off + 8..off + 8 + len];
        let crc_expected =
            u32::from_be_bytes(bytes[off + 8 + len..off + 12 + len].try_into().unwrap());
        let mut crc_input = Vec::with_capacity(4 + len);
        crc_input.extend_from_slice(kind);
        crc_input.extend_from_slice(data);
        assert_eq!(
            crc32(&crc_input),
            crc_expected,
            "bad CRC in {:?} chunk",
            String::from_utf8_lossy(kind)
        );
        match kind {
            b"IHDR" => {
                saw_ihdr = true;
                assert_eq!(len, 13, "IHDR length");
                assert_eq!(&data[0..4], &WIDTH.to_be_bytes(), "IHDR width");
                assert_eq!(&data[4..8], &HEIGHT.to_be_bytes(), "IHDR height");
                assert_eq!(data[8], 8, "bit depth must be 8");
                assert_eq!(data[9], 2, "colour type must be RGB (2)");
                assert_eq!(data[10], 0, "compression method");
                assert_eq!(data[11], 0, "filter method");
                assert_eq!(data[12], 0, "interlace method must be 0");
            }
            b"IDAT" => saw_idat = true,
            b"IEND" => saw_iend = true,
            _ => {}
        }
        off += 12 + len;
        if saw_iend {
            break;
        }
    }
    assert!(saw_ihdr && saw_idat && saw_iend, "missing IHDR/IDAT/IEND");
    assert_eq!(off, bytes.len(), "trailing bytes after IEND");

    // Decode the RGB pixels to prove the frame is complete.
    let file = std::fs::File::open(&path).expect("open png");
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().expect("png header");
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).expect("png frame");
    assert_eq!((info.width, info.height), (WIDTH, HEIGHT));
    assert_eq!(info.color_type, png::ColorType::Rgb);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    assert_eq!(info.buffer_size(), (WIDTH * HEIGHT * 3) as usize);
    assert!(
        buf[..info.buffer_size()].iter().any(|&v| v != 0),
        "frame is all black"
    );
}
