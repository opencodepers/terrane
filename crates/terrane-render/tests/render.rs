use tempfile::tempdir;
use terrane_core::generator::{FbmParams, Generator};
use terrane_core::{erode_hydraulic, generate, ErosionParams, Heightfield, Meta};
use terrane_render::{
    probe_adapter, render_heightfield, render_to_png, RenderBackend, RenderError, RenderMode,
    RenderOptions,
};

fn meta() -> Meta {
    Meta {
        name: "render".into(),
        world_size_m: 1024.0,
        height_scale_m: 300.0,
        sea_level_m: 10.0,
        seed: 17,
    }
}

fn terrain() -> Heightfield {
    let gen = Generator::Fbm(FbmParams {
        seed: 4,
        frequency: 3.0,
        octaves: 6,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    });
    generate(&gen, &[], 48, 48, meta()).unwrap()
}

fn gpu_available() -> bool {
    match probe_adapter(RenderBackend::Vulkan) {
        Ok(_) => true,
        Err(_) => {
            if std::env::var("TERRANE_TEST_GPU").is_ok() {
                panic!("TERRANE_TEST_GPU is set but no Vulkan adapter is available");
            }
            eprintln!("skipping GPU test: no Vulkan adapter");
            false
        }
    }
}

fn small_opts(mode: RenderMode) -> RenderOptions {
    RenderOptions {
        width: 96,
        height: 64,
        mode,
        backend: RenderBackend::Auto,
        ..RenderOptions::default()
    }
}

#[test]
fn default_options_are_valid() {
    RenderOptions::default().validate().unwrap();
}

#[test]
fn options_validation_rejects_bad_values() {
    let bad: Vec<RenderOptions> = vec![
        RenderOptions {
            width: 8,
            ..RenderOptions::default()
        },
        RenderOptions {
            height: 50000,
            ..RenderOptions::default()
        },
        RenderOptions {
            elevation: 95.0,
            ..RenderOptions::default()
        },
        RenderOptions {
            fov_deg: 200.0,
            ..RenderOptions::default()
        },
        RenderOptions {
            zoom: 0.0,
            ..RenderOptions::default()
        },
        RenderOptions {
            exaggeration: 0.0,
            ..RenderOptions::default()
        },
        RenderOptions {
            exposure: -1.0,
            ..RenderOptions::default()
        },
        RenderOptions {
            haze: 2.0,
            ..RenderOptions::default()
        },
        RenderOptions {
            target_x: 1.5,
            ..RenderOptions::default()
        },
        RenderOptions {
            sun_altitude: 0.0,
            ..RenderOptions::default()
        },
        RenderOptions {
            wire_stride: Some(0),
            ..RenderOptions::default()
        },
    ];
    for o in bad {
        assert!(o.validate().is_err(), "{o:?}");
    }
}

#[test]
fn render_error_display_is_clear() {
    let e = RenderError::Invalid("bad".into());
    assert!(e.to_string().contains("invalid render option"));
    let e = RenderError::NoAdapter("none".into());
    assert!(e.to_string().contains("no usable graphics adapter"));
}

#[test]
fn render_rejects_invalid_options_before_gpu() {
    let hf = terrain();
    let mut opts = small_opts(RenderMode::Colour);
    opts.haze = 5.0;
    let err = render_heightfield(&hf, &opts).unwrap_err();
    assert!(matches!(err, RenderError::Invalid(_)));
}

#[test]
fn probe_adapter_reports_name_when_gpu_available() {
    if !gpu_available() {
        return;
    }
    let (name, backend) = probe_adapter(RenderBackend::Vulkan).unwrap();
    assert!(!name.is_empty());
    assert!(backend.contains("Vulkan"));
}

#[test]
fn colour_render_produces_rgba_image() {
    if !gpu_available() {
        return;
    }
    let hf = terrain();
    let img = render_heightfield(&hf, &small_opts(RenderMode::Colour)).unwrap();
    assert_eq!(img.width, 96);
    assert_eq!(img.height, 64);
    assert_eq!(img.rgba.len(), 96 * 64 * 4);
    assert!(img.rgba.chunks_exact(4).all(|p| p[3] == 255));
    assert!(!img.adapter.is_empty());
    assert!(!img.backend.is_empty());
    let first = &img.rgba[..3];
    assert!(img.rgba.chunks_exact(4).any(|p| &p[..3] != first));
}

#[test]
fn shaded_and_colour_renders_differ() {
    if !gpu_available() {
        return;
    }
    let hf = terrain();
    let a = render_heightfield(&hf, &small_opts(RenderMode::Colour)).unwrap();
    let b = render_heightfield(&hf, &small_opts(RenderMode::Shaded)).unwrap();
    assert_ne!(a.rgba, b.rgba);
}

#[test]
fn wireframe_render_produces_image() {
    if !gpu_available() {
        return;
    }
    let hf = terrain();
    let mut opts = small_opts(RenderMode::Wireframe);
    opts.wire_stride = Some(2);
    let img = render_heightfield(&hf, &opts).unwrap();
    assert_eq!(img.rgba.len(), 96 * 64 * 4);
    let bg = &img.rgba[..3];
    let distinct = img.rgba.chunks_exact(4).filter(|p| &p[..3] != bg).count();
    assert!(distinct > 50, "wireframe should draw visible lines");
}

#[test]
fn render_with_erosion_maps_succeeds() {
    if !gpu_available() {
        return;
    }
    let mut hf = terrain();
    let params = ErosionParams {
        droplets: 1200,
        max_steps: 30,
        wave_size: 64,
        seed: 2,
        ..ErosionParams::default()
    };
    erode_hydraulic(&mut hf, &params).unwrap();
    let img = render_heightfield(&hf, &small_opts(RenderMode::Colour)).unwrap();
    assert_eq!(img.rgba.len(), 96 * 64 * 4);
}

#[test]
fn render_to_png_writes_valid_png() {
    if !gpu_available() {
        return;
    }
    let dir = tempdir().unwrap();
    let path = dir.path().join("out.png");
    let hf = terrain();
    let img = render_to_png(&hf, &small_opts(RenderMode::Colour), &path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let reader = decoder.read_info().unwrap();
    assert_eq!(reader.info().width, img.width);
    assert_eq!(reader.info().height, img.height);
    assert_eq!(reader.info().color_type, png::ColorType::Rgb);
}

#[test]
fn camera_and_sun_settings_change_the_image() {
    if !gpu_available() {
        return;
    }
    let hf = terrain();
    let a = render_heightfield(&hf, &small_opts(RenderMode::Colour)).unwrap();
    let mut o = small_opts(RenderMode::Colour);
    o.azimuth = 40.0;
    let b = render_heightfield(&hf, &o).unwrap();
    assert_ne!(a.rgba, b.rgba);
    let mut o = small_opts(RenderMode::Colour);
    o.sun_azimuth = 30.0;
    let c = render_heightfield(&hf, &o).unwrap();
    assert_ne!(a.rgba, c.rgba);
}
