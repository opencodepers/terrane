use terrane_core::color::{
    bake_color, AlbedoConfig, AlbedoKind, AlbedoLayer, BlendMode, LayerMask, NormalConfig,
    RoughnessConfig, Texture, TextureKind, TextureRef,
};
use terrane_core::format::{self, Project};
use terrane_core::heightfield::{Heightfield, Maps, Meta};
use terrane_core::mask::{MaskLayer, SplatMap};

fn terrain(w: usize, h: usize) -> Heightfield {
    let meta = Meta {
        world_size_m: 1000.0,
        height_scale_m: 500.0,
        ..Meta::default()
    };
    let mut data = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            data[y * w + x] = 0.2 + 0.5 * (x as f32 / (w - 1) as f32);
        }
    }
    Heightfield {
        width: w,
        height: h,
        data,
        maps: Maps::default(),
        meta,
    }
}

fn solid_texture(name: &str, kind: TextureKind, rgba: [u8; 4]) -> Texture {
    let width = 4;
    let height = 4;
    let mut pixels = Vec::with_capacity(width * height * 4);
    for _ in 0..width * height {
        pixels.extend_from_slice(&rgba);
    }
    Texture {
        name: name.to_string(),
        kind,
        width,
        height,
        pixels,
    }
}

#[test]
fn texture_imports_png_and_samples_bilinear() {
    let dir = tempfile::tempdir().unwrap();
    let dir_path = dir.path();
    // 2x1 RGB PNG: red and blue.
    let mut rgb = vec![0u8; 2 * 3];
    rgb[0] = 255;
    rgb[5] = 255;
    let path = dir_path.join("two.png");
    terrane_core::maps::write_rgb8(&path, 2, 1, &rgb).unwrap();
    let tex = Texture::from_png(&path, "two", TextureKind::Albedo).unwrap();
    assert_eq!((tex.width, tex.height), (2, 1));
    assert_eq!(&tex.pixels[0..4], &[255, 0, 0, 255]);
    assert_eq!(&tex.pixels[4..8], &[0, 0, 255, 255]);
    // Wrapping sample across the seam gives a purple blend.
    let mid = tex.sample(0.25, 0.0);
    assert!((mid[0] - 0.5).abs() < 0.01, "{mid:?}");
    assert!((mid[2] - 0.5).abs() < 0.01, "{mid:?}");
    assert!(tex.sample(f32::NAN, 0.0)[0].is_finite());
    assert!(Texture::from_png(&path, "bad:name", TextureKind::Albedo).is_err());
    assert!(Texture::find(&[tex.clone()], "missing").is_err());
    let mut bad = tex.clone();
    bad.pixels.pop();
    assert!(bad.validate().is_err());
    assert!(TextureRef::new("two")
        .validate(&[tex], TextureKind::Normal)
        .is_err());
}

#[test]
fn texture_ref_rejects_bad_mapping_parameters() {
    let tex = solid_texture("t", TextureKind::Albedo, [100, 120, 140, 255]);
    for (tiling, scale, rot, tri) in [
        (0.0, 1.0, 0.0, true),
        (-1.0, 1.0, 0.0, true),
        (1.0, 0.0, 0.0, true),
        (1.0, 1.0, f32::NAN, true),
    ] {
        let r = TextureRef {
            texture: "t".into(),
            tiling,
            scale,
            rotation_deg: rot,
            triplanar: tri,
        };
        assert!(r.validate(&[tex.clone()], TextureKind::Albedo).is_err());
    }
    let mut ok = TextureRef::new("t");
    ok.tiling = 2.0;
    ok.scale = 0.5;
    ok.rotation_deg = 30.0;
    assert!(ok.validate(&[tex], TextureKind::Albedo).is_ok());
}

#[test]
fn albedo_stack_blends_colour_and_masked_layers() {
    let w = 16;
    let h = 16;
    let hf = terrain(w, h);
    let masks = vec![MaskLayer::filled("half", w, h, 0.5)];
    let mut config = AlbedoConfig::default();
    let mut red = AlbedoLayer::new(
        "red",
        AlbedoKind::Colour {
            color: [1.0, 0.0, 0.0],
        },
    );
    red.opacity = 0.8;
    let mut blue = AlbedoLayer::new(
        "blue",
        AlbedoKind::Colour {
            color: [0.0, 0.0, 1.0],
        },
    );
    blue.blend = BlendMode::Normal;
    blue.mask = Some(LayerMask::Mask {
        name: "half".into(),
    });
    let mut off = AlbedoLayer::new(
        "off",
        AlbedoKind::Colour {
            color: [0.0, 1.0, 0.0],
        },
    );
    off.enabled = false;
    config.layers = vec![red, blue, off];
    let baked = bake_color(&hf, &masks, None, &[], &config).unwrap();
    assert_eq!(baked.albedo.len(), w * h * 3);
    let px = |i: usize| {
        [
            baked.albedo[i * 3],
            baked.albedo[i * 3 + 1],
            baked.albedo[i * 3 + 2],
        ]
    };
    // Base grey (0.55) blended 80% with red, then 50% blue.
    let expected_r = (0.55 + (1.0 - 0.55) * 0.8) * 0.5;
    let expected_g = 0.53 * 0.2 * 0.5;
    let after_blue = 0.50 * 0.2;
    let expected_b = after_blue + (1.0 - after_blue) * 0.5;
    let p = px(0);
    assert!((p[0] as f32 / 255.0 - expected_r).abs() < 0.01, "{p:?}");
    assert!((p[1] as f32 / 255.0 - expected_g).abs() < 0.01, "{p:?}");
    assert!((p[2] as f32 / 255.0 - expected_b).abs() < 0.01, "{p:?}");
}

#[test]
fn albedo_generators_and_blend_modes_work() {
    let w = 16;
    let h = 16;
    let hf = terrain(w, h);
    let cells = w * h;
    // Slope layer: flat low slopes masked out, text height layer covers half.
    let config = AlbedoConfig {
        layers: vec![
            AlbedoLayer::new(
                "base",
                AlbedoKind::Colour {
                    color: [0.5, 0.5, 0.5],
                },
            ),
            AlbedoLayer::new(
                "height",
                AlbedoKind::Height {
                    low: 0.2,
                    high: 0.7,
                    color: [0.2, 0.8, 0.2],
                },
            ),
            AlbedoLayer::new(
                "noise",
                AlbedoKind::Noise {
                    seed: 7,
                    frequency: 3.0,
                    octaves: 4,
                    lacunarity: 2.0,
                    gain: 0.5,
                    color_a: [0.0, 0.0, 0.0],
                    color_b: [1.0, 1.0, 1.0],
                },
            ),
            AlbedoLayer::new(
                "slope",
                AlbedoKind::Slope {
                    min_deg: 0.0,
                    max_deg: 1.0,
                    color: [1.0, 0.0, 0.0],
                },
            ),
        ],
        ..Default::default()
    };
    let baked = bake_color(&hf, &[], None, &[], &config).unwrap();
    let again = bake_color(&hf, &[], None, &[], &config).unwrap();
    assert_eq!(baked, again);
    // Height 0.2 -> green fully on the left; noise layer sits on top at full opacity,
    // so the final colour is the noise grey. Use a config without noise for height.
    let height_only = AlbedoConfig {
        layers: vec![
            AlbedoLayer::new(
                "base",
                AlbedoKind::Colour {
                    color: [0.0, 0.0, 0.0],
                },
            ),
            AlbedoLayer::new(
                "height",
                AlbedoKind::Height {
                    low: 0.2,
                    high: 0.7,
                    color: [0.0, 1.0, 0.0],
                },
            ),
        ],
        ..Default::default()
    };
    let b = bake_color(&hf, &[], None, &[], &height_only).unwrap();
    assert_eq!(&b.albedo[0..3], &[0, 0, 0]);
    let last = (cells - 1) * 3;
    assert_eq!(&b.albedo[last..last + 3], &[0, 255, 0]);

    // Slope layer: gradient terrain is steeper than 10 degrees near the top
    // end, so it gets full red there.
    let flat = Heightfield {
        data: vec![0.5; cells],
        ..terrain(w, h)
    };
    let slope_cfg = AlbedoConfig {
        layers: vec![AlbedoLayer::new(
            "slope",
            AlbedoKind::Slope {
                min_deg: 0.0,
                max_deg: 10.0,
                color: [1.0, 0.0, 0.0],
            },
        )],
        ..Default::default()
    };
    // Flat ground has slope 0 -> weight 0; steep ground is fully covered.
    let s = bake_color(&hf, &[], None, &[], &slope_cfg).unwrap();
    assert_eq!(
        &s.albedo[(cells - 1) * 3..(cells - 1) * 3 + 3],
        &[255, 0, 0]
    );

    // Blend modes on a 0.5 base.
    for (mode, src, expect_r) in [
        (BlendMode::Multiply, 0.5f32, 0.25f32),
        (BlendMode::Screen, 0.5, 0.75),
        (BlendMode::Overlay, 0.5, 0.5),
        (BlendMode::Add, 1.0, 1.0),
        (BlendMode::Normal, 1.0, 1.0),
    ] {
        let mut l = AlbedoLayer::new(
            "top",
            AlbedoKind::Colour {
                color: [src, src, src],
            },
        );
        l.blend = mode;
        let cfg = AlbedoConfig {
            layers: vec![
                AlbedoLayer::new(
                    "base",
                    AlbedoKind::Colour {
                        color: [0.5, 0.5, 0.5],
                    },
                ),
                l,
            ],
            ..Default::default()
        };
        let out = bake_color(&flat, &[], None, &[], &cfg).unwrap();
        let v = out.albedo[0] as f32 / 255.0;
        assert!((v - expect_r).abs() < 0.01, "{mode:?}: {v}");
    }
}

#[test]
fn splat_mask_layers_and_masks_apply() {
    let w = 16;
    let h = 16;
    let hf = terrain(w, h);
    let cells = w * h;
    let mut splat = SplatMap::new(vec!["rock".into(), "grass".into()], cells);
    for x in 0..w {
        for y in 0..h {
            let i = y * w + x;
            splat.weights[0][i] = if x < w / 2 { 1.0 } else { 0.0 };
            splat.weights[1][i] = 1.0 - splat.weights[0][i];
        }
    }
    let mut rock = AlbedoLayer::new(
        "rock",
        AlbedoKind::SplatMask {
            material: "rock".into(),
            color: [0.9, 0.1, 0.1],
        },
    );
    rock.mask = Some(LayerMask::Splat {
        material: "grass".into(),
    });
    let cfg = AlbedoConfig {
        layers: vec![rock],
        ..Default::default()
    };
    let out = bake_color(&hf, &[], Some(&splat), &[], &cfg).unwrap();
    // Left: rock weight 1 but grass mask 0 -> base splat preview colour.
    // Right: rock weight 0 -> base.
    let base: Vec<u8> = SplatMap::material_colour(0).to_vec();
    assert_eq!(&out.albedo[0..3], &base[..]);
    let right = (w / 2) * 3;
    let base_grass: Vec<u8> = SplatMap::material_colour(1).to_vec();
    assert_eq!(&out.albedo[right..right + 3], &base_grass[..]);
    // Without layer mask, left cells are red.
    let cfg2 = AlbedoConfig {
        layers: vec![AlbedoLayer::new(
            "rock",
            AlbedoKind::SplatMask {
                material: "rock".into(),
                color: [0.9, 0.1, 0.1],
            },
        )],
        ..Default::default()
    };
    let out2 = bake_color(&hf, &[], Some(&splat), &[], &cfg2).unwrap();
    assert_eq!(out2.albedo[0], 230);
    // Missing material is rejected.
    let bad = AlbedoConfig {
        layers: vec![AlbedoLayer::new(
            "x",
            AlbedoKind::SplatMask {
                material: "lava".into(),
                color: [1.0, 0.0, 0.0],
            },
        )],
        ..Default::default()
    };
    assert!(bake_color(&hf, &[], Some(&splat), &[], &bad).is_err());
}

fn texture_layer(name: &str, tex: &str, triplanar: bool) -> AlbedoLayer {
    AlbedoLayer::new(
        name,
        AlbedoKind::Texture {
            texture: tex.into(),
            tiling: 2.0,
            scale: 1.0,
            rotation_deg: 45.0,
            triplanar,
        },
    )
}

#[test]
fn texture_layers_and_material_channels_bake_deterministically() {
    let w = 16;
    let h = 16;
    let hf = terrain(w, h);
    let albedo = solid_texture("rock-albedo", TextureKind::Albedo, [200, 100, 50, 255]);
    let rough_tex = solid_texture("rock-rough", TextureKind::Roughness, [204, 204, 204, 255]);
    let normal_tex = solid_texture("rock-normal", TextureKind::Normal, [200, 120, 255, 255]);
    let textures = vec![albedo, rough_tex, normal_tex];
    let config = AlbedoConfig {
        layers: vec![
            texture_layer("planar", "rock-albedo", false),
            AlbedoLayer::new(
                "nested",
                AlbedoKind::Texture {
                    texture: "rock-albedo".into(),
                    tiling: 1.0,
                    scale: 2.0,
                    rotation_deg: 0.0,
                    triplanar: true,
                },
            ),
        ],
        roughness: RoughnessConfig {
            base: 0.4,
            texture: Some(TextureRef::new("rock-rough")),
            strength: 0.5,
        },
        normal: NormalConfig {
            texture: Some(TextureRef::new("rock-normal")),
            strength: 1.0,
        },
    };
    let out = bake_color(&hf, &[], None, &textures, &config).unwrap();
    assert_eq!(&out.albedo[0..3], &[200, 100, 50]);
    assert_eq!(out.albedo.len(), w * h * 3);
    assert_eq!(out.roughness.len(), w * h);
    for r in &out.roughness {
        // lum = 0.8; base + (0.8 - 0.5) * 0.5 = 0.55
        assert!((*r - 0.55).abs() < 0.01, "{r}");
    }
    assert_eq!(&out.normal[0..3], &[200, 120, 255]);
    let again = bake_color(&hf, &[], None, &textures, &config).unwrap();
    assert_eq!(out, again);

    // Wrong kind in layer is rejected.
    let wrong = AlbedoConfig {
        layers: vec![texture_layer("bad", "rock-rough", true)],
        ..Default::default()
    };
    assert!(bake_color(&hf, &[], None, &textures, &wrong).is_err());
    // Missing roughness texture is rejected.
    let bad_channel = AlbedoConfig {
        roughness: RoughnessConfig {
            texture: Some(TextureRef::new("nope")),
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(bake_color(&hf, &[], None, &textures, &bad_channel).is_err());
    // Roughness without texture is the flat base; normal defaults to flat.
    let plain = bake_color(&hf, &[], None, &[], &AlbedoConfig::default()).unwrap();
    assert!((plain.roughness[0] - 0.55).abs() < 1e-6);
    assert_eq!(&plain.normal[0..3], &[128, 128, 255]);
}

#[test]
fn baked_maps_export_as_png() {
    let hf = terrain(16, 16);
    let out = bake_color(&hf, &[], None, &[], &AlbedoConfig::default()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let paths = out.export_png(dir.path(), "mat").unwrap();
    assert_eq!(paths.len(), 3);
    for p in &paths {
        let bytes = std::fs::read(p).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    }
    assert!(paths[0].ends_with("mat-albedo.png"));
    assert!(paths[1].ends_with("mat-roughness.png"));
    assert!(paths[2].ends_with("mat-normal.png"));
    assert_eq!(out.roughness_u8().len(), 16 * 16);
}

#[test]
fn validation_rejects_bad_layers() {
    let w = 8;
    let h = 16;
    let textures = vec![solid_texture("t", TextureKind::Albedo, [1, 2, 3, 255])];
    let masks = vec![MaskLayer::filled("m", w, h, 1.0)];
    let mut cfg = AlbedoConfig::default();
    let mut l = AlbedoLayer::new(
        "a",
        AlbedoKind::Colour {
            color: [1.0, 0.0, 0.0],
        },
    );
    l.opacity = 1.5;
    cfg.layers.push(l.clone());
    assert!(cfg.validate(&textures, &masks, None).is_err());
    l.opacity = 1.0;
    cfg.layers = vec![l.clone(), l.clone()];
    assert!(cfg.validate(&textures, &masks, None).is_err());
    l.mask = Some(LayerMask::Mask {
        name: "nope".into(),
    });
    cfg.layers = vec![l.clone()];
    assert!(cfg.validate(&textures, &masks, None).is_err());
    l.mask = Some(LayerMask::Splat {
        material: "rock".into(),
    });
    cfg.layers = vec![l.clone()];
    assert!(cfg.validate(&textures, &masks, None).is_err());
    l.mask = Some(LayerMask::Mask { name: "m".into() });
    cfg.layers = vec![l];
    assert!(cfg.validate(&textures, &masks, None).is_ok());
    let bad_noise = AlbedoLayer::new(
        "n",
        AlbedoKind::Noise {
            seed: 1,
            frequency: 0.0,
            octaves: 4,
            lacunarity: 2.0,
            gain: 0.5,
            color_a: [0.0; 3],
            color_b: [1.0; 3],
        },
    );
    cfg.layers = vec![bad_noise];
    assert!(cfg.validate(&textures, &masks, None).is_err());
    let bad_height = AlbedoLayer::new(
        "h",
        AlbedoKind::Height {
            low: 0.8,
            high: 0.2,
            color: [1.0; 3],
        },
    );
    cfg.layers = vec![bad_height];
    assert!(cfg.validate(&textures, &masks, None).is_err());
    let bad_slope = AlbedoLayer::new(
        "s",
        AlbedoKind::Slope {
            min_deg: 70.0,
            max_deg: 20.0,
            color: [1.0; 3],
        },
    );
    cfg.layers = vec![bad_slope];
    assert!(cfg.validate(&textures, &masks, None).is_err());
}

#[test]
fn v4_saves_textures_and_albedo_and_rewrites_old_versions() {
    let w = 16;
    let h = 16;
    let hf = terrain(w, h);
    let cells = w * h;
    let mut project = Project::new(hf.clone());
    project.masks.push(MaskLayer::filled("ridge", w, h, 0.5));
    let mut splat = SplatMap::new(vec!["rock".into()], cells);
    splat.weights[0] = vec![0.5; cells];
    project.splat = Some(splat);
    project.textures.push(solid_texture(
        "tile",
        TextureKind::Albedo,
        [10, 20, 30, 255],
    ));
    project.albedo.layers.push(AlbedoLayer::new(
        "tile",
        AlbedoKind::Texture {
            texture: "tile".into(),
            tiling: 3.0,
            scale: 1.0,
            rotation_deg: 15.0,
            triplanar: true,
        },
    ));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v4.terrane");
    if !project.heightfield.maps.is_empty() {
        let cells = project.heightfield.cells();
        project.heightfield.maps.sediment = terrane_core::sediment_map(
            &project.heightfield.maps.erosion,
            &project.heightfield.maps.deposition,
            &project.heightfield.maps.flow,
            cells,
        );
    }
    terrane_core::ensure_materials(&mut project);
    format::save_project(&path, &project).unwrap();
    let (version, header) = format::read_header(&path).unwrap();
    assert_eq!(version, terrane_core::format::FORMAT_VERSION);
    assert_eq!(header["textures"][0]["name"], "tile");
    assert_eq!(header["textures"][0]["kind"], "albedo");
    assert_eq!(header["albedo"]["layers"][0]["name"], "tile");
    let loaded = format::load_project(&path).unwrap();
    assert_eq!(loaded, project);

    // Strip the v4 fields to make a valid v3 file, then check it opens and
    // rewrites as v4.
    let bytes = std::fs::read(&path).unwrap();
    let header_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut hv: serde_json::Value = serde_json::from_slice(&bytes[16..16 + header_len]).unwrap();
    hv.as_object_mut().unwrap().remove("textures");
    hv.as_object_mut().unwrap().remove("albedo");
    hv.as_object_mut().unwrap().remove("schema_version");
    let new_header = serde_json::to_vec(&hv).unwrap();
    let payload_start = 16 + header_len;
    let tex_bytes = project.textures[0].pixels.len();
    let payload_end = bytes.len() - 4 - tex_bytes;
    let mut out = Vec::new();
    out.extend_from_slice(&bytes[..8]);
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&(new_header.len() as u32).to_le_bytes());
    out.extend_from_slice(&new_header);
    out.extend_from_slice(&bytes[payload_start..payload_end]);
    let crc = crc32fast::hash(&out);
    out.extend_from_slice(&crc.to_le_bytes());
    let v3_path = dir.path().join("old-v3.terrane");
    std::fs::write(&v3_path, &out).unwrap();
    let old = format::load_project(&v3_path).unwrap();
    assert_eq!(old.heightfield.data, hf.data);
    assert_eq!(old.heightfield.maps.sediment, hf.maps.sediment);
    assert_eq!(old.masks.len(), 1);
    assert!(old.textures.is_empty());
    assert!(old.albedo.is_empty());
    let rewritten = dir.path().join("rewritten.terrane");
    format::save_project(&rewritten, &old).unwrap();
    let (v, hdr) = format::read_header(&rewritten).unwrap();
    assert_eq!(v, terrane_core::format::FORMAT_VERSION);
    assert!(hdr.get("textures").is_none());
    assert!(hdr.get("albedo").is_none());
    assert_eq!(format::load_project(&rewritten).unwrap(), old);

    // Broken texture metadata and albedo references fail cleanly.
    let mut bad = project.clone();
    bad.albedo.layers[0] = AlbedoLayer::new(
        "tile",
        AlbedoKind::Texture {
            texture: "missing".into(),
            tiling: 1.0,
            scale: 1.0,
            rotation_deg: 0.0,
            triplanar: true,
        },
    );
    let bad_path = dir.path().join("bad.terrane");
    assert!(format::save_project(&bad_path, &bad).is_err());
    let mut dup = project.clone();
    dup.textures.push(dup.textures[0].clone());
    assert!(format::save_project(&bad_path, &dup).is_err());
}
