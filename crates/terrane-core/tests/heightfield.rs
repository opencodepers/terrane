use terrane_core::{Heightfield, Meta, TerraneError, MAX_RESOLUTION, MIN_RESOLUTION};

fn meta() -> Meta {
    Meta {
        name: "test".into(),
        world_size_m: 1000.0,
        height_scale_m: 200.0,
        sea_level_m: 20.0,
        seed: 42,
    }
}

#[test]
fn new_heightfield_has_expected_shape() {
    let hf = Heightfield::new(64, 32, 0.5, meta()).unwrap();
    assert_eq!(hf.width, 64);
    assert_eq!(hf.height, 32);
    assert_eq!(hf.data.len(), 64 * 32);
    assert!(hf.data.iter().all(|&v| v == 0.5));
    assert!(hf.maps.is_empty());
}

#[test]
fn sizes_below_minimum_are_rejected() {
    let err = Heightfield::new(MIN_RESOLUTION - 1, 64, 0.0, meta()).unwrap_err();
    assert!(matches!(err, TerraneError::Invalid(_)));
    assert!(err.to_string().contains("too small"));
}

#[test]
fn sizes_above_maximum_are_rejected() {
    let err = Heightfield::new(MAX_RESOLUTION + 1, 64, 0.0, meta()).unwrap_err();
    assert!(err.to_string().contains("too large"));
}

#[test]
fn supported_sizes_include_4096() {
    Heightfield::validate_size(64, 64).unwrap();
    Heightfield::validate_size(4096, 4096).unwrap();
}

#[test]
fn meta_validation_rejects_bad_values() {
    let mut m = meta();
    m.world_size_m = 0.0;
    assert!(m.validate().is_err());
    let mut m = meta();
    m.height_scale_m = -1.0;
    assert!(m.validate().is_err());
    let mut m = meta();
    m.sea_level_m = f32::NAN;
    assert!(m.validate().is_err());
    let mut m = meta();
    m.name = String::new();
    assert!(m.validate().is_err());
}

#[test]
fn meta_sea_level_is_normalized() {
    let m = meta();
    assert!((m.sea_level() - 0.1).abs() < 1e-6);
}

#[test]
fn from_data_rejects_wrong_length() {
    let err = Heightfield::from_data(64, 64, vec![0.0; 10], meta()).unwrap_err();
    assert!(err.to_string().contains("expected 4096"));
}

#[test]
fn from_data_rejects_non_finite() {
    let mut data = vec![0.0f32; 64 * 64];
    data[17] = f32::NAN;
    let err = Heightfield::from_data(64, 64, data, meta()).unwrap_err();
    assert!(err.to_string().contains("not finite"));
}

#[test]
fn get_clamps_coordinates() {
    let mut hf = Heightfield::new(64, 64, 0.0, meta()).unwrap();
    let idx = hf.idx(63, 63);
    hf.data[idx] = 0.9;
    assert_eq!(hf.get(1000, 1000), 0.9);
    assert_eq!(hf.height_m(63, 63), 180.0);
}

#[test]
fn stats_report_range_and_mean() {
    let mut hf = Heightfield::new(64, 64, 0.0, meta()).unwrap();
    hf.data[0] = 0.2;
    hf.data[1] = 0.8;
    let s = hf.stats();
    assert_eq!(s.width, 64);
    assert_eq!(s.height, 64);
    assert!((s.min - 0.0).abs() < 1e-6);
    assert!((s.max - 0.8).abs() < 1e-6);
    assert!(s.mean > 0.0 && s.mean < 0.01);
    assert!(!s.has_erosion_maps);
}

#[test]
fn clamp01_and_normalize_work() {
    let mut hf = Heightfield::new(64, 64, 0.0, meta()).unwrap();
    hf.data[0] = -2.0;
    hf.data[1] = 3.0;
    hf.data[2] = 1.0;
    let mut c = hf.clone();
    c.clamp01();
    assert_eq!(c.data[0], 0.0);
    assert_eq!(c.data[1], 1.0);
    hf.normalize();
    assert!((hf.data[1] - 1.0).abs() < 1e-6);
    assert!((hf.data[0] - 0.0).abs() < 1e-6);
    assert!((hf.data[2] - 0.6).abs() < 1e-6);
}

#[test]
fn normalize_constant_field_sets_midpoint() {
    let mut hf = Heightfield::new(64, 64, 0.3, meta()).unwrap();
    hf.normalize();
    assert!(hf.data.iter().all(|&v| v == 0.5));
}

#[test]
fn validate_detects_bad_maps() {
    let mut hf = Heightfield::new(64, 64, 0.0, meta()).unwrap();
    hf.maps.erosion = vec![0.0; 3];
    let err = hf.validate().unwrap_err();
    assert!(err.to_string().contains("map 'erosion'"));
}
