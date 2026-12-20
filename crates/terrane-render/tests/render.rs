use tempfile::tempdir;
use terrane_core::generator::{FbmParams, Generator};
use terrane_core::{
    erode_hydraulic, generate, ErosionParams, Heightfield, MeshObject, MeshObjectKind, Meta,
};
use terrane_render::live::{
    bbox_edges, bbox_min_max, bbox_wireframe, gizmo_lines, LiveTerrain, GIZMO_X_COLOR,
    GIZMO_Y_COLOR, GIZMO_Z_COLOR, SELECTION_OUTLINE_COLOR,
};
use terrane_render::{
    objects_from_meshes, probe_adapter, render_heightfield, render_to_png, MaterialMaps,
    RenderBackend, RenderError, RenderMode, RenderObject, RenderOptions,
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

fn material_maps(hf: &Heightfield, albedo: bool, roughness: bool, normal: bool) -> MaterialMaps {
    let cells = hf.cells();
    MaterialMaps {
        width: hf.width,
        height: hf.height,
        albedo: [200u8, 70, 40].repeat(cells),
        roughness: vec![0.1f32; cells],
        normal: [190u8, 150, 255].repeat(cells),
        has_albedo: albedo,
        has_roughness: roughness,
        has_normal: normal,
    }
}

#[test]
fn material_maps_validate_and_build_from_baked() {
    let hf = terrain();
    let maps = material_maps(&hf, true, true, true);
    maps.validate().unwrap();
    let baked = terrane_core::BakedColor {
        width: hf.width,
        height: hf.height,
        albedo: maps.albedo.clone(),
        roughness: maps.roughness.clone(),
        normal: maps.normal.clone(),
    };
    let built = MaterialMaps::from_baked(&baked, true, true, true).unwrap();
    assert_eq!(built, maps);
    assert_eq!(built.flags(), 7);
    let only_albedo = material_maps(&hf, true, false, false);
    assert_eq!(only_albedo.flags(), 1);

    let mut bad = maps.clone();
    bad.albedo.pop();
    assert!(bad.validate().is_err());
    let mut bad = maps.clone();
    bad.roughness[0] = f32::NAN;
    assert!(bad.validate().is_err());
    let mut bad = maps.clone();
    bad.roughness[0] = 1.5;
    assert!(bad.validate().is_err());
    let mut bad = maps.clone();
    bad.normal.pop();
    assert!(bad.validate().is_err());
    let mut bad = maps.clone();
    bad.width = 0;
    assert!(bad.validate().is_err());
    let mut bad = maps.clone();
    bad.has_roughness = false;
    bad.roughness.pop();
    assert!(bad.validate().is_err());
    // Absent channels may be left empty.
    let sparse = MaterialMaps {
        width: hf.width,
        height: hf.height,
        albedo: Vec::new(),
        roughness: Vec::new(),
        normal: Vec::new(),
        has_albedo: false,
        has_roughness: false,
        has_normal: false,
    };
    sparse.validate().unwrap();
}

#[test]
fn render_rejects_mismatched_material_maps_before_gpu() {
    let hf = terrain();
    let mut opts = small_opts(RenderMode::Colour);
    let mut maps = material_maps(&hf, true, true, true);
    maps.width = hf.width + 1;
    // Keep lengths consistent with the claimed dims so the grid check fires.
    let cells = maps.width * maps.height;
    maps.albedo = vec![128u8; cells * 3];
    maps.normal = vec![128u8; cells * 3];
    maps.roughness = vec![0.5; cells];
    opts.material = Some(maps);
    let err = render_heightfield(&hf, &opts).unwrap_err();
    assert!(matches!(err, RenderError::Invalid(_)), "{err}");
    assert!(err.to_string().contains("material maps are"), "{err}");

    let mut opts = small_opts(RenderMode::Colour);
    let mut maps = material_maps(&hf, true, false, false);
    maps.albedo.pop();
    opts.material = Some(maps);
    let err = render_heightfield(&hf, &opts).unwrap_err();
    assert!(matches!(err, RenderError::Invalid(_)), "{err}");
}

#[test]
fn material_channels_render_and_change_the_image() {
    if !gpu_available() {
        return;
    }
    let hf = terrain();
    let dir = tempdir().unwrap();
    let plain = render_heightfield(&hf, &small_opts(RenderMode::Colour)).unwrap();
    assert!(plain
        .rgba
        .chunks_exact(4)
        .any(|p| p[..3] != plain.rgba[..3]));

    // Full material: albedo, roughness and normal.
    let mut opts = small_opts(RenderMode::Colour);
    opts.material = Some(material_maps(&hf, true, true, true));
    let full = render_heightfield(&hf, &opts).unwrap();
    assert_ne!(full.rgba, plain.rgba, "material render should differ");
    let png = dir.path().join("material.png");
    render_to_png(&hf, &opts, &png).unwrap();
    let bytes = std::fs::read(&png).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");

    // Albedo alone changes colour.
    let mut opts = small_opts(RenderMode::Colour);
    opts.material = Some(material_maps(&hf, true, false, false));
    let albedo = render_heightfield(&hf, &opts).unwrap();
    assert_ne!(albedo.rgba, plain.rgba, "albedo should change render");

    // Roughness alone changes specular response.
    let mut opts = small_opts(RenderMode::Colour);
    opts.material = Some(material_maps(&hf, false, true, false));
    let rough = render_heightfield(&hf, &opts).unwrap();
    assert_ne!(rough.rgba, plain.rgba, "roughness should change render");

    // Normal alone changes lighting.
    let mut opts = small_opts(RenderMode::Colour);
    opts.material = Some(material_maps(&hf, false, false, true));
    let normal = render_heightfield(&hf, &opts).unwrap();
    assert_ne!(normal.rgba, plain.rgba, "normal map should change render");

    // Shaded mode accepts material maps too.
    let mut opts = small_opts(RenderMode::Shaded);
    opts.material = Some(material_maps(&hf, true, true, true));
    let shaded = render_heightfield(&hf, &opts).unwrap();
    assert_eq!(shaded.rgba.len(), plain.rgba.len());

    // Neutral material flags with no channels leaves the image unchanged.
    let mut opts = small_opts(RenderMode::Colour);
    opts.material = Some(material_maps(&hf, false, false, false));
    let neutral = render_heightfield(&hf, &opts).unwrap();
    assert_eq!(neutral.rgba, plain.rgba);
}

#[test]
fn object_validation_rejects_malformed_render_objects() {
    let tri = vec![[0u32, 1, 2]];
    let verts = vec![[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let good = RenderObject {
        name: "tri".into(),
        vertices: verts.clone(),
        triangles: tri.clone(),
        color: [0.8, 0.5, 0.2],
    };
    let opts = RenderOptions {
        objects: vec![good.clone()],
        ..RenderOptions::default()
    };
    opts.validate().unwrap();

    let bad_objects = vec![
        RenderObject {
            vertices: Vec::new(),
            ..good.clone()
        },
        RenderObject {
            triangles: Vec::new(),
            ..good.clone()
        },
        RenderObject {
            vertices: vec![[f32::NAN, 0.0, 0.0]],
            triangles: vec![[0, 0, 0]],
            ..good.clone()
        },
        RenderObject {
            color: [f32::INFINITY, 0.5, 0.5],
            ..good.clone()
        },
        RenderObject {
            triangles: vec![[0, 1, 9]],
            ..good.clone()
        },
    ];
    for (i, obj) in bad_objects.into_iter().enumerate() {
        let o = RenderOptions {
            objects: vec![obj],
            ..RenderOptions::default()
        };
        let err = o.validate().unwrap_err();
        assert!(
            matches!(err, terrane_core::TerraneError::Invalid(_)),
            "case {i}: {err}"
        );
    }
}

#[test]
fn objects_from_meshes_maps_project_objects_to_coloured_render_objects() {
    let hf = terrain();
    let objs = vec![
        MeshObject::new(
            "crate",
            MeshObjectKind::Box {
                width: 20.0,
                depth: 20.0,
                height: 12.0,
            },
            [0.5, 0.5],
        ),
        MeshObject::new(
            "cone",
            MeshObjectKind::Cone {
                radius: 8.0,
                height: 20.0,
                segments: 8,
            },
            [0.25, 0.25],
        ),
    ];
    let a = objects_from_meshes(&hf, &objs).unwrap();
    let b = objects_from_meshes(&hf, &objs).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.len(), 2);
    assert_eq!(a[0].name, "crate");
    assert_eq!(a[1].name, "cone");
    assert_eq!(a[0].triangles.len(), 12);
    assert_ne!(a[0].color, a[1].color);
    let opts = RenderOptions {
        objects: a,
        ..RenderOptions::default()
    };
    opts.validate().unwrap();

    // Empty scene gives an empty object list and empty input is fine.
    assert!(objects_from_meshes(&hf, &[]).unwrap().is_empty());
    let bad = vec![MeshObject::new(
        "bad",
        MeshObjectKind::Box {
            width: -1.0,
            depth: 1.0,
            height: 1.0,
        },
        [0.5, 0.5],
    )];
    assert!(objects_from_meshes(&hf, &bad).is_err());
}

#[test]
fn mesh_objects_render_visible_within_the_depth_tested_scene() {
    if !gpu_available() {
        return;
    }
    let hf = terrain();
    let obj = MeshObject::new(
        "block",
        MeshObjectKind::Box {
            width: 150.0,
            depth: 150.0,
            height: 220.0,
        },
        [0.5, 0.5],
    );
    let mut objs = objects_from_meshes(&hf, &[obj]).unwrap();
    // A saturated red block makes the composited pixels easy to identify.
    objs[0].color = [0.92, 0.08, 0.06];

    let mut base_opts = RenderOptions {
        width: 160,
        height: 120,
        mode: RenderMode::Colour,
        zoom: 1.2,
        ..RenderOptions::default()
    };
    let plain = render_heightfield(&hf, &base_opts).unwrap();
    base_opts.objects = objs.clone();
    let with_obj = render_heightfield(&hf, &base_opts).unwrap();
    assert_eq!(with_obj.width, 160);
    assert_eq!(with_obj.height, 120);
    assert_eq!(plain.rgba.len(), with_obj.rgba.len());

    let mut changed = 0usize;
    let mut same = 0usize;
    let red_count = |rgba: &[u8]| -> usize {
        rgba.chunks_exact(4)
            .filter(|p| p[0] > 110 && p[0] as u32 > p[1] as u32 * 2 + 30 && p[1] < 110)
            .count()
    };
    for (a, b) in plain
        .rgba
        .chunks_exact(4)
        .zip(with_obj.rgba.chunks_exact(4))
    {
        if a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 10) {
            changed += 1;
        } else {
            same += 1;
        }
    }
    assert!(
        changed > 150,
        "object should change visible pixels: {changed}"
    );
    assert!(
        same > 1000,
        "terrain outside the object should stay identical: {same}"
    );
    let red_plain = red_count(&plain.rgba);
    let red_obj = red_count(&with_obj.rgba);
    assert!(
        red_obj > red_plain + 80,
        "object colour should cover pixels: plain={red_plain} with={red_obj}"
    );

    // Shaded mode renders objects too and still succeeds.
    let mut shaded = base_opts.clone();
    shaded.mode = RenderMode::Shaded;
    let shaded_img = render_heightfield(&hf, &shaded).unwrap();
    assert_eq!(shaded_img.rgba.len(), plain.rgba.len());
    assert_ne!(shaded_img.rgba, with_obj.rgba);

    // Wireframe ignores objects and still renders.
    let mut wire = small_opts(RenderMode::Wireframe);
    wire.objects = objs;
    let wire_img = render_heightfield(&hf, &wire).unwrap();
    assert_eq!(wire_img.rgba.len(), 96 * 64 * 4);
}

#[test]
fn selection_bbox_and_gizmo_helpers_are_deterministic() {
    let verts = vec![[-10.0f32, 0.0, -4.0], [10.0, 0.0, 4.0], [2.0, 20.0, -1.0]];
    let (min, max) = bbox_min_max(&verts).unwrap();
    assert_eq!(min, [-10.0, 0.0, -4.0]);
    assert_eq!(max, [10.0, 20.0, 4.0]);
    assert!(bbox_min_max(&[]).is_none());
    assert!(bbox_min_max(&[[f32::NAN, 0.0, 0.0]]).is_none());

    let edges = bbox_edges(&verts);
    assert_eq!(edges.len(), 12);
    let wire = bbox_wireframe(&verts);
    assert_eq!(wire.len(), 24, "12 edges = 24 line-list vertices");
    assert_eq!(
        wire,
        bbox_wireframe(&verts),
        "wireframe must be deterministic"
    );
    // Every edge endpoint lies on the bbox corners.
    for p in &wire {
        for i in 0..3 {
            assert!(p[i] == min[i] || p[i] == max[i], "corner {p:?}");
        }
    }
    assert!(bbox_wireframe(&[]).is_empty());

    let gizmo = gizmo_lines(&verts);
    assert_eq!(gizmo.len(), 3);
    let origin = [0.0, 0.0, 0.0];
    // 12% of the largest extent (20 m) = 2.4 m.
    assert_eq!(gizmo[0].a, origin);
    assert_eq!(gizmo[1].a, origin);
    assert_eq!(gizmo[2].a, origin);
    let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-4);
    assert!(
        close(gizmo[0].b, [2.4, 0.0, 0.0]),
        "x axis {:?}",
        gizmo[0].b
    );
    assert!(
        close(gizmo[1].b, [0.0, 2.4, 0.0]),
        "y axis {:?}",
        gizmo[1].b
    );
    assert!(
        close(gizmo[2].b, [0.0, 0.0, 2.4]),
        "z axis {:?}",
        gizmo[2].b
    );
    assert_eq!(gizmo[0].color, GIZMO_X_COLOR);
    assert_eq!(gizmo[1].color, GIZMO_Y_COLOR);
    assert_eq!(gizmo[2].color, GIZMO_Z_COLOR);
    assert_ne!(GIZMO_X_COLOR, GIZMO_Y_COLOR);
    assert_ne!(GIZMO_Y_COLOR, GIZMO_Z_COLOR);
    assert_ne!(SELECTION_OUTLINE_COLOR, GIZMO_X_COLOR);
    assert!(gizmo_lines(&[]).is_empty());
}

#[test]
fn live_terrain_draws_objects_and_selected_outline() {
    if !gpu_available() {
        return;
    }
    let hf = terrain();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..Default::default()
    });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: None,
        force_fallback_adapter: false,
    }))
    .unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(
        &wgpu::DeviceDescriptor {
            label: Some("live-test"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        },
        None,
    ))
    .unwrap();
    let width = 128u32;
    let height = 96u32;
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("live target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut live = LiveTerrain::new(&device, &queue, &hf, format).unwrap();
    assert!(
        pollster::block_on(device.pop_error_scope()).is_none(),
        "live pipeline validation"
    );

    let read = |device: &wgpu::Device, queue: &wgpu::Queue, mut encoder: wgpu::CommandEncoder| {
        let bytes_per_row = width * 4;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("live readback"),
            size: (bytes_per_row * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &readback,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::Maintain::Wait);
        let data = slice.get_mapped_range().to_vec();
        readback.unmap();
        data
    };

    let mut opts = RenderOptions {
        width,
        height,
        mode: RenderMode::Colour,
        ..RenderOptions::default()
    };
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    live.render(&device, &queue, &mut enc, &view, width, height, &opts, &hf);
    assert!(
        pollster::block_on(device.pop_error_scope()).is_none(),
        "live render validation"
    );
    let baseline = read(&device, &queue, enc);

    let obj = MeshObject::new(
        "block",
        MeshObjectKind::Box {
            width: 240.0,
            depth: 240.0,
            height: 300.0,
        },
        [0.5, 0.5],
    );
    let mut objs = objects_from_meshes(&hf, &[obj]).unwrap();
    objs[0].color = [0.92, 0.08, 0.06];
    opts.objects = objs;
    opts.selected_object = Some("block".to_string());
    opts.show_water = false;
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    live.render(&device, &queue, &mut enc, &view, width, height, &opts, &hf);
    assert!(
        pollster::block_on(device.pop_error_scope()).is_none(),
        "object render validation"
    );
    let with_obj = read(&device, &queue, enc);

    let red = |rgba: &[u8]| -> usize {
        rgba.chunks_exact(4)
            .filter(|p| p[0] > 130 && p[0] > p[1] + 25 && p[0] > p[2] + 20)
            .count()
    };
    let outline = |rgba: &[u8], base: &[u8]| -> usize {
        rgba.chunks_exact(4)
            .zip(base.chunks_exact(4))
            .filter(|(p, a)| {
                p[2] > 120
                    && p[2] as i32 > p[0] as i32 + 30
                    && p[..3].iter().zip(&a[..3]).any(|(x, y)| x.abs_diff(*y) > 15)
            })
            .count()
    };
    let changed = baseline
        .chunks_exact(4)
        .zip(with_obj.chunks_exact(4))
        .filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 10))
        .count();
    assert!(changed > 150, "object should change live pixels: {changed}");
    assert!(
        red(&with_obj) > red(&baseline) + 80,
        "red object pixels: before={} after={}",
        red(&baseline),
        red(&with_obj)
    );
    let outline_px = outline(&with_obj, &baseline);
    assert!(
        outline_px > 30,
        "selection outline pixels over the object: {outline_px}"
    );

    // Deselecting removes the outline lines but keeps the object.
    opts.selected_object = None;
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    live.render(&device, &queue, &mut enc, &view, width, height, &opts, &hf);
    let unselected = read(&device, &queue, enc);
    let unselected_outline = outline(&unselected, &baseline);
    assert!(
        unselected_outline < outline_px / 4,
        "outline should disappear when deselected: selected={outline_px} unselected={unselected_outline}"
    );
    assert_ne!(unselected, with_obj);
}
