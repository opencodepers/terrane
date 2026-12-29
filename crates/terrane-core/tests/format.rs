use tempfile::tempdir;
use terrane_core::format::{self, parse, save, FORMAT_VERSION, MAGIC};
use terrane_core::{Heightfield, Maps, Meta, TerraneError};

fn sample(w: usize, h: usize, maps: bool) -> Heightfield {
    let meta = Meta {
        name: "roundtrip".into(),
        world_size_m: 2048.0,
        height_scale_m: 500.0,
        sea_level_m: 50.0,
        seed: 99,
    };
    let n = w * h;
    let data: Vec<f32> = (0..n)
        .map(|i| ((i as f32) * 0.001).sin() * 0.5 + 0.5)
        .collect();
    let mut hf = Heightfield::from_data(w, h, data, meta).unwrap();
    if maps {
        hf.maps = Maps {
            erosion: (0..n).map(|i| i as f32 * 1e-5).collect(),
            deposition: (0..n).map(|i| i as f32 * 2e-5).collect(),
            flow: (0..n).map(|i| (i % 17) as f32).collect(),
            wetness: (0..n).map(|i| (i % 11) as f32 / 11.0).collect(),
            sediment: Vec::new(),
        };
        hf.maps.sediment =
            terrane_core::sediment_map(&hf.maps.erosion, &hf.maps.deposition, &hf.maps.flow, n);
    }
    hf
}

fn bytes_of(hf: &Heightfield) -> Vec<u8> {
    let dir = tempdir().unwrap();
    let p = dir.path().join("x.terrane");
    save(&p, hf).unwrap();
    std::fs::read(&p).unwrap()
}

fn push_header(buf: &mut Vec<u8>, header: &str, version: u32) {
    buf.extend_from_slice(MAGIC);
    buf.extend_from_slice(&version.to_le_bytes());
    buf.extend_from_slice(&(header.len() as u32).to_le_bytes());
    buf.extend_from_slice(header.as_bytes());
}

fn with_checksum(mut buf: Vec<u8>) -> Vec<u8> {
    let crc = crc32fast::hash(&buf);
    buf.extend_from_slice(&crc.to_le_bytes());
    buf
}

#[test]
fn save_and_load_roundtrip_without_maps() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.terrane");
    let hf = sample(64, 48, false);
    save(&path, &hf).unwrap();
    let loaded = format::load(&path).unwrap();
    assert_eq!(loaded.width, 64);
    assert_eq!(loaded.height, 48);
    assert_eq!(loaded.data, hf.data);
    assert_eq!(loaded.meta, hf.meta);
    assert!(loaded.maps.is_empty());
}

#[test]
fn save_and_load_roundtrip_with_maps() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("b.terrane");
    let hf = sample(64, 64, true);
    save(&path, &hf).unwrap();
    let loaded = format::load(&path).unwrap();
    assert_eq!(loaded.data, hf.data);
    assert_eq!(loaded.maps, hf.maps);
    assert!(!loaded.maps.is_empty());
}

#[test]
fn file_layout_has_magic_version_json_and_payload() {
    let hf = sample(16, 16, false);
    let bytes = bytes_of(&hf);
    assert_eq!(&bytes[..8], MAGIC);
    assert_eq!(
        u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
        FORMAT_VERSION
    );
    let header_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let header: serde_json::Value = serde_json::from_slice(&bytes[16..16 + header_len]).unwrap();
    assert_eq!(header["format"], "terrane");
    assert_eq!(header["channels"][0], "height");
    let expected_len = 16 + header_len + 16 * 16 * 4 + 4;
    assert_eq!(bytes.len(), expected_len);
}

#[test]
fn save_is_byte_deterministic() {
    let hf = sample(64, 64, true);
    assert_eq!(bytes_of(&hf), bytes_of(&hf));
}

#[test]
fn save_overwrites_existing_file() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("x.terrane");
    save(&p, &sample(64, 64, true)).unwrap();
    let small = sample(32, 32, false);
    save(&p, &small).unwrap();
    assert_eq!(format::load(&p).unwrap().width, 32);
}

#[test]
fn rejects_bad_magic() {
    let mut b = bytes_of(&sample(16, 16, false));
    b[0] = b'X';
    let err = parse(&b).unwrap_err();
    assert!(matches!(err, TerraneError::Format(_)));
    assert!(err.to_string().contains("not a Terrane file"));
}

#[test]
fn rejects_short_file() {
    let err = parse(b"TER").unwrap_err();
    assert!(err.to_string().contains("too short"));
    let err = parse(b"TERRANE\0").unwrap_err();
    assert!(err.to_string().contains("truncated"));
}

#[test]
fn rejects_older_version_with_clear_message() {
    let mut b = bytes_of(&sample(16, 16, false));
    b[8..12].copy_from_slice(&0u32.to_le_bytes());
    let err = parse(&b).unwrap_err();
    assert!(err.to_string().contains("version 0"));
    assert!(err.to_string().contains("older"));
}

#[test]
fn rejects_newer_version_with_clear_message() {
    let mut b = bytes_of(&sample(16, 16, false));
    b[8..12].copy_from_slice(&(FORMAT_VERSION + 1).to_le_bytes());
    let err = parse(&b).unwrap_err();
    assert!(err
        .to_string()
        .contains(&format!("version {}", FORMAT_VERSION + 1)));
    assert!(err.to_string().contains("newer"));
}

#[test]
fn rejects_truncated_payload() {
    let mut b = bytes_of(&sample(16, 16, false));
    b.truncate(b.len() - 20);
    let err = parse(&b).unwrap_err();
    assert!(err.to_string().contains("truncated"));
}

#[test]
fn rejects_checksum_mismatch() {
    let mut b = bytes_of(&sample(16, 16, false));
    let n = b.len();
    b[n - 8] ^= 0xFF;
    let err = parse(&b).unwrap_err();
    assert!(err.to_string().contains("checksum mismatch"));
}

#[test]
fn rejects_trailing_bytes() {
    let mut b = bytes_of(&sample(16, 16, false));
    b.push(0);
    let err = parse(&b).unwrap_err();
    assert!(err.to_string().contains("trailing bytes"));
}

#[test]
fn rejects_malformed_json_header() {
    let mut b = Vec::new();
    push_header(&mut b, "{not json", FORMAT_VERSION);
    b.extend_from_slice(&[0u8; 4]);
    let err = parse(&b).unwrap_err();
    assert!(err.to_string().contains("malformed JSON header"));
}

#[test]
fn rejects_unknown_channel() {
    let header = r#"{"format":"terrane","schema_version":2,"width":16,"height":16,"channels":["height","bogus"],"meta":{"name":"x","world_size_m":1.0,"height_scale_m":1.0,"sea_level_m":0.0,"seed":1}}"#;
    let mut b = Vec::new();
    push_header(&mut b, header, FORMAT_VERSION);
    b.extend_from_slice(&vec![0u8; 16 * 16 * 4 * 2 + 4]);
    let err = parse(&b).unwrap_err();
    assert!(err.to_string().contains("unknown channel 'bogus'"));
}

#[test]
fn rejects_partial_maps_channel_set() {
    let header = r#"{"format":"terrane","schema_version":2,"width":16,"height":16,"channels":["height","erosion"],"meta":{"name":"x","world_size_m":1.0,"height_scale_m":1.0,"sea_level_m":0.0,"seed":1}}"#;
    let mut b = Vec::new();
    push_header(&mut b, header, FORMAT_VERSION);
    b.extend_from_slice(&vec![0u8; 16 * 16 * 4 * 2 + 4]);
    let err = parse(&b).unwrap_err();
    assert!(err.to_string().contains("stored together"));
}

#[test]
fn rejects_header_without_height_first() {
    let header = r#"{"format":"terrane","schema_version":2,"width":16,"height":16,"channels":["erosion"],"meta":{"name":"x","world_size_m":1.0,"height_scale_m":1.0,"sea_level_m":0.0,"seed":1}}"#;
    let mut b = Vec::new();
    push_header(&mut b, header, FORMAT_VERSION);
    b.extend_from_slice(&vec![0u8; 16 * 16 * 4 + 4]);
    let err = parse(&b).unwrap_err();
    assert!(err.to_string().contains("height"));
}

#[test]
fn rejects_duplicate_channel() {
    let header = r#"{"format":"terrane","schema_version":2,"width":16,"height":16,"channels":["height","height"],"meta":{"name":"x","world_size_m":1.0,"height_scale_m":1.0,"sea_level_m":0.0,"seed":1}}"#;
    let mut b = Vec::new();
    push_header(&mut b, header, FORMAT_VERSION);
    b.extend_from_slice(&vec![0u8; 16 * 16 * 4 * 2 + 4]);
    let err = parse(&b).unwrap_err();
    assert!(err.to_string().contains("duplicate"));
}

#[test]
fn rejects_wrong_header_format_field() {
    let header = r#"{"format":"other","width":16,"height":16,"channels":["height"],"meta":{"name":"x","world_size_m":1.0,"height_scale_m":1.0,"sea_level_m":0.0,"seed":1}}"#;
    let mut b = Vec::new();
    push_header(&mut b, header, FORMAT_VERSION);
    b.extend_from_slice(&vec![0u8; 16 * 16 * 4 + 4]);
    let err = parse(&b).unwrap_err();
    assert!(err.to_string().contains("unexpected header format"));
}

#[test]
fn accepts_valid_handcrafted_file() {
    let header = r#"{"format":"terrane","schema_version":2,"width":16,"height":16,"channels":["height"],"meta":{"name":"hand","world_size_m":10.0,"height_scale_m":5.0,"sea_level_m":0.0,"seed":7}}"#;
    let mut b = Vec::new();
    push_header(&mut b, header, FORMAT_VERSION);
    for i in 0..256u32 {
        b.extend_from_slice(&(i as f32 / 1000.0).to_le_bytes());
    }
    let b = with_checksum(b);
    let hf = parse(&b).unwrap();
    assert_eq!(hf.width, 16);
    assert_eq!(hf.meta.name, "hand");
    assert!((hf.data[10] - 0.01).abs() < 1e-6);
}

#[test]
fn read_header_returns_version_and_json() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("h.terrane");
    save(&p, &sample(16, 16, false)).unwrap();
    let (version, header) = format::read_header(&p).unwrap();
    assert_eq!(version, FORMAT_VERSION);
    assert_eq!(header["width"], 16);
}

#[test]
fn load_missing_file_is_io_error() {
    let err = format::load(std::path::Path::new("/nonexistent/nope.terrane")).unwrap_err();
    assert!(matches!(err, TerraneError::Io(_)));
}

#[test]
fn rejects_non_finite_payload_values() {
    let header = r#"{"format":"terrane","schema_version":2,"width":16,"height":16,"channels":["height"],"meta":{"name":"nan","world_size_m":10.0,"height_scale_m":5.0,"sea_level_m":0.0,"seed":7}}"#;
    let mut b = Vec::new();
    push_header(&mut b, header, FORMAT_VERSION);
    b.extend_from_slice(&f32::NAN.to_le_bytes());
    b.extend_from_slice(&vec![0u8; 256 * 4 - 4]);
    let b = with_checksum(b);
    let err = parse(&b).unwrap_err();
    assert!(err.to_string().contains("non-finite"));
}
