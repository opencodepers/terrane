use std::fs;
use std::io::Read;
use tempfile::tempdir;
use terrane_core::maps::{self, MapKind};
use terrane_core::mesh::{export_obj, export_stl, mesh_stride};
use terrane_core::{erode_hydraulic, ErosionParams, Heightfield, Maps, Meta, TerraneError};

fn meta() -> Meta {
    Meta {
        name: "maps".into(),
        world_size_m: 512.0,
        height_scale_m: 200.0,
        sea_level_m: 10.0,
        seed: 31,
    }
}

fn sample(w: usize, h: usize) -> Heightfield {
    let n = w * h;
    let data: Vec<f32> = (0..n)
        .map(|i| {
            let x = (i % w) as f32 / w as f32;
            let y = (i / w) as f32 / h as f32;
            0.5 + 0.25 * (x * 6.0).sin() * (y * 5.0).cos() + 0.2 * (x + y) * 0.5
        })
        .collect();
    let mut hf = Heightfield::from_data(w, h, data, meta()).unwrap();
    hf.maps = Maps {
        erosion: (0..n).map(|i| (i % 13) as f32 * 1e-4).collect(),
        deposition: (0..n).map(|i| (i % 11) as f32 * 1e-4).collect(),
        flow: (0..n).map(|i| if i % 7 == 0 { 5.0 } else { 0.0 }).collect(),
        wetness: (0..n).map(|i| (i % 10) as f32 / 10.0).collect(),
        sediment: Vec::new(),
    };
    hf.maps.sediment =
        terrane_core::sediment_map(&hf.maps.erosion, &hf.maps.deposition, &hf.maps.flow, n);
    hf
}

fn decode_png_info(path: &std::path::Path) -> (u32, u32, png::ColorType, png::BitDepth) {
    let data = fs::read(path).unwrap();
    let decoder = png::Decoder::new(std::io::Cursor::new(data));
    let reader = decoder.read_info().unwrap();
    let info = reader.info();
    (info.width, info.height, info.color_type, info.bit_depth)
}

#[test]
fn map_kind_parsing() {
    assert_eq!(MapKind::parse("height").unwrap(), MapKind::Height);
    assert_eq!(MapKind::parse("color").unwrap(), MapKind::Colour);
    assert_eq!(MapKind::parse("hillshade").unwrap(), MapKind::Shaded);
    assert_eq!(MapKind::parse("wet").unwrap(), MapKind::Wetness);
    assert!(MapKind::parse("bogus").is_err());
}

#[test]
fn height_u16_maps_endpoints() {
    let mut hf = Heightfield::new(16, 16, 0.0, meta()).unwrap();
    hf.data[0] = 0.0;
    hf.data[1] = 1.0;
    hf.data[2] = 0.5;
    let vals = maps::height_u16(&hf);
    assert_eq!(vals[0], 0);
    assert_eq!(vals[1], 65535);
    assert_eq!(vals[2], 32768);
}

#[test]
fn heightmap_png_is_16_bit_grayscale() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("height.png");
    let hf = sample(32, 24);
    maps::save_heightmap_png(&hf, &p).unwrap();
    let (w, h, color, depth) = decode_png_info(&p);
    assert_eq!((w, h), (32, 24));
    assert_eq!(color, png::ColorType::Grayscale);
    assert_eq!(depth, png::BitDepth::Sixteen);
}

#[test]
fn shaded_relief_is_deterministic_and_has_contrast() {
    let hf = sample(64, 64);
    let a = maps::shaded_relief(&hf, 315.0, 42.0, 1.0).unwrap();
    let b = maps::shaded_relief(&hf, 315.0, 42.0, 1.0).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.len(), 64 * 64);
    let min = *a.iter().min().unwrap();
    let max = *a.iter().max().unwrap();
    assert!(
        max - min > 40,
        "shaded relief contrast too low: {min}..{max}"
    );
}

#[test]
fn shaded_relief_light_direction_matters() {
    let hf = sample(64, 64);
    let a = maps::shaded_relief(&hf, 315.0, 42.0, 1.0).unwrap();
    let b = maps::shaded_relief(&hf, 135.0, 42.0, 1.0).unwrap();
    assert_ne!(a, b);
}

#[test]
fn colour_map_is_rgb_and_varied() {
    let hf = sample(64, 64);
    let a = maps::colour_map(&hf).unwrap();
    let b = maps::colour_map(&hf).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.len(), 64 * 64 * 3);
    let first = &a[..3];
    assert!(a.chunks(3).any(|px| px != first));
}

#[test]
fn erosion_map_ramps_and_gray_work() {
    let hf = sample(32, 32);
    for kind in [
        MapKind::Flow,
        MapKind::Erosion,
        MapKind::Deposition,
        MapKind::Wetness,
    ] {
        let gray = maps::map_gray(&hf, kind).unwrap();
        assert_eq!(gray.len(), 32 * 32);
        assert!(gray.iter().any(|&v| v > 0));
        let rgb = maps::map_rgb(&hf, kind).unwrap();
        assert_eq!(rgb.len(), 32 * 32 * 3);
        assert!(rgb.iter().any(|&v| v > 0));
    }
}

#[test]
fn missing_maps_give_clear_error() {
    let hf = Heightfield::new(16, 16, 0.5, meta()).unwrap();
    let err = maps::map_rgb(&hf, MapKind::Flow).unwrap_err();
    assert!(matches!(err, TerraneError::MissingMaps(_)));
    assert!(err.to_string().contains("hydraulic erosion"));
    assert!(maps::map_gray(&hf, MapKind::Erosion).is_err());
}

#[test]
fn save_map_png_writes_expected_formats() {
    let dir = tempdir().unwrap();
    let hf = sample(32, 32);
    let p = dir.path().join("shaded.png");
    maps::save_map_png(&hf, MapKind::Shaded, &p, false).unwrap();
    let (_, _, color, depth) = decode_png_info(&p);
    assert_eq!(color, png::ColorType::Grayscale);
    assert_eq!(depth, png::BitDepth::Eight);

    let p = dir.path().join("colour.png");
    maps::save_map_png(&hf, MapKind::Colour, &p, false).unwrap();
    let (_, _, color, depth) = decode_png_info(&p);
    assert_eq!(color, png::ColorType::Rgb);
    assert_eq!(depth, png::BitDepth::Eight);

    let p = dir.path().join("flow_rgb.png");
    maps::save_map_png(&hf, MapKind::Flow, &p, true).unwrap();
    assert_eq!(decode_png_info(&p).2, png::ColorType::Rgb);

    let p = dir.path().join("flow_gray.png");
    maps::save_map_png(&hf, MapKind::Flow, &p, false).unwrap();
    assert_eq!(decode_png_info(&p).2, png::ColorType::Grayscale);
}

#[test]
fn raw16_and_raw32_have_expected_sizes_and_values() {
    let dir = tempdir().unwrap();
    let hf = sample(16, 16);
    let r16 = dir.path().join("h.raw");
    maps::save_raw16(&r16, &hf).unwrap();
    let b16 = fs::read(&r16).unwrap();
    assert_eq!(b16.len(), 16 * 16 * 2);
    let first = u16::from_le_bytes([b16[0], b16[1]]);
    assert_eq!(first, maps::height_u16(&hf)[0]);

    let r32 = dir.path().join("h32.raw");
    maps::save_raw32(&r32, &hf).unwrap();
    let b32 = fs::read(&r32).unwrap();
    assert_eq!(b32.len(), 16 * 16 * 4);
    let v = f32::from_le_bytes([b32[0], b32[1], b32[2], b32[3]]);
    assert_eq!(v, hf.data[0]);
}

#[test]
fn load_hardness_png_roundtrip_and_size_check() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("hard.png");
    let gray: Vec<u8> = (0..32 * 32).map(|i| (i % 256) as u8).collect();
    maps::write_gray8(&p, 32, 32, &gray).unwrap();
    let loaded = maps::load_hardness_png(&p, 32, 32).unwrap();
    assert_eq!(loaded.len(), 32 * 32);
    assert!((loaded[0] - 0.0).abs() < 1e-6);
    assert!((loaded[255] - 1.0).abs() < 1e-6);
    let err = maps::load_hardness_png(&p, 64, 64).unwrap_err();
    assert!(err.to_string().contains("32x32"));
}

#[test]
fn png_writers_validate_buffer_lengths() {
    let dir = tempdir().unwrap();
    let p = dir.path().join("bad.png");
    assert!(maps::write_gray8(&p, 8, 8, &[0u8; 10]).is_err());
    assert!(maps::write_rgb8(&p, 8, 8, &[0u8; 10]).is_err());
    assert!(maps::write_gray16_be(&p, 8, 8, &[0u8; 10]).is_err());
}

#[test]
fn sun_direction_is_unit_and_shaped() {
    let l = maps::sun_direction(315.0, 45.0);
    let len = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt();
    assert!((len - 1.0).abs() < 1e-5);
    assert!(l[1] > 0.7);
    assert!(l[0] < 0.0);
}

#[test]
fn mesh_stride_picks_reasonable_values() {
    assert_eq!(mesh_stride(64, 64, 512), 1);
    assert_eq!(mesh_stride(4096, 4096, 512), 9);
    assert!(mesh_stride(4096, 4096, 512) > 1);
    assert_eq!(mesh_stride(1024, 1024, 2), 1023);
}

#[test]
fn obj_export_has_expected_counts_and_positive_normals() {
    let dir = tempdir().unwrap();
    let hf = sample(32, 24);
    let p = dir.path().join("m.obj");
    export_obj(&hf, &p, 1).unwrap();
    let text = fs::read_to_string(&p).unwrap();
    let v_count = text.lines().filter(|l| l.starts_with("v ")).count();
    let vn_count = text.lines().filter(|l| l.starts_with("vn ")).count();
    let f_count = text.lines().filter(|l| l.starts_with("f ")).count();
    assert_eq!(v_count, 32 * 24);
    assert_eq!(vn_count, 32 * 24);
    assert_eq!(f_count, 2 * 31 * 23);
    let first_vn = text.lines().find(|l| l.starts_with("vn ")).unwrap();
    let ny: f32 = first_vn.split_whitespace().nth(2).unwrap().parse().unwrap();
    assert!(ny > 0.0);
}

#[test]
fn obj_stride_reduces_vertex_count_and_includes_last_edge() {
    let dir = tempdir().unwrap();
    let hf = sample(33, 33);
    let p = dir.path().join("m.obj");
    export_obj(&hf, &p, 2).unwrap();
    let text = fs::read_to_string(&p).unwrap();
    let v_count = text.lines().filter(|l| l.starts_with("v ")).count();
    // 0,2,...,32 plus 32 already included => 17 columns and 17 rows.
    assert_eq!(v_count, 17 * 17);
}

#[test]
fn obj_stride_zero_is_rejected() {
    let dir = tempdir().unwrap();
    let hf = sample(16, 16);
    let p = dir.path().join("m.obj");
    let err = export_obj(&hf, &p, 0).unwrap_err();
    assert!(err.to_string().contains("stride"));
}

#[test]
fn stl_export_writes_binary_triangles_with_valid_normals() {
    let dir = tempdir().unwrap();
    let hf = Heightfield::new(16, 16, 0.5, meta()).unwrap();
    let p = dir.path().join("m.stl");
    export_stl(&hf, &p, 1).unwrap();
    let bytes = fs::read(&p).unwrap();
    let tris = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]);
    assert_eq!(tris, 2 * 15 * 15);
    assert_eq!(bytes.len() as u32, 84 + tris * 50);
    let nx = f32::from_le_bytes([bytes[84], bytes[85], bytes[86], bytes[87]]);
    let ny = f32::from_le_bytes([bytes[88], bytes[89], bytes[90], bytes[91]]);
    let nz = f32::from_le_bytes([bytes[92], bytes[93], bytes[94], bytes[95]]);
    assert!(
        ny > 0.99,
        "flat surface normal should point up: {nx},{ny},{nz}"
    );
}

#[test]
fn stl_stride_zero_is_rejected() {
    let dir = tempdir().unwrap();
    let hf = sample(16, 16);
    let p = dir.path().join("m.stl");
    assert!(export_stl(&hf, &p, 0).is_err());
}

#[test]
fn full_pipeline_maps_after_erosion_all_render() {
    let mut hf = sample(48, 48);
    let params = ErosionParams {
        droplets: 1500,
        max_steps: 30,
        wave_size: 64,
        seed: 5,
        ..ErosionParams::default()
    };
    erode_hydraulic(&mut hf, &params).unwrap();
    let dir = tempdir().unwrap();
    for kind in [
        MapKind::Height,
        MapKind::Shaded,
        MapKind::Colour,
        MapKind::Flow,
        MapKind::Erosion,
        MapKind::Deposition,
        MapKind::Wetness,
    ] {
        let p = dir.path().join(format!("{}.png", kind.name()));
        maps::save_map_png(&hf, kind, &p, true).unwrap();
        let mut f = fs::File::open(&p).unwrap();
        let mut sig = [0u8; 8];
        f.read_exact(&mut sig).unwrap();
        assert_eq!(&sig, b"\x89PNG\r\n\x1a\n");
    }
}
