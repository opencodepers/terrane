use terrane_core::erosion::{
    erode_hydraulic, erode_hydraulic_masked, erode_thermal, erode_thermal_masked, ErosionParams,
    ThermalParams,
};
use terrane_core::format::{self, Project};
use terrane_core::generator::{FbmParams, Generator, Op, Operand};
use terrane_core::graph::{Connection, Endpoint, Node, NodeGraph, NodeKind};
use terrane_core::mask::{
    apply_mask_op_sized, blend_generated_with_mask, paint_mask, MaskCombine, MaskGenerator,
    MaskLayer, MaskOp, SplatMap,
};
use terrane_core::{Heightfield, Meta};

fn meta() -> Meta {
    Meta {
        name: "mask-test".into(),
        world_size_m: 1024.0,
        height_scale_m: 500.0,
        sea_level_m: 0.0,
        seed: 11,
    }
}

fn fbm(seed: u64) -> Generator {
    Generator::Fbm(FbmParams {
        seed,
        frequency: 3.0,
        octaves: 5,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    })
}

fn terrain(w: usize, h: usize) -> Heightfield {
    fbm(5).generate(w, h, meta()).unwrap()
}

fn bits(data: &[f32]) -> Vec<u32> {
    data.iter().map(|v| v.to_bits()).collect()
}

fn layer(name: &str, w: usize, h: usize, f: impl Fn(usize, usize) -> f32) -> MaskLayer {
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            data.push(f(x, y).clamp(0.0, 1.0));
        }
    }
    MaskLayer {
        name: name.into(),
        data,
    }
}

#[test]
fn mask_generators_cover_all_seven_kinds_and_are_deterministic() {
    let w = 48;
    let h = 40;
    let mut hf = terrain(w, h);
    let cells = w * h;
    let empty: Vec<MaskLayer> = Vec::new();

    let gens = [
        MaskGenerator::Slope {
            min_deg: 0.0,
            max_deg: 60.0,
        },
        MaskGenerator::Height {
            low: 0.2,
            high: 0.8,
        },
        MaskGenerator::Curvature { strength: 12.0 },
        MaskGenerator::Flow,
        MaskGenerator::Wetness { radius: 2 },
        MaskGenerator::Noise {
            seed: 7,
            frequency: 4.0,
            octaves: 4,
            lacunarity: 2.0,
            gain: 0.5,
            offset: 0.0,
        },
    ];
    for gen in gens {
        let a = gen.generate("m", Some(&hf), w, h, &meta(), &empty).unwrap();
        let b = gen.generate("m", Some(&hf), w, h, &meta(), &empty).unwrap();
        assert_eq!(a.data.len(), cells, "{}", gen.kind());
        assert_eq!(
            bits(&a.data),
            bits(&b.data),
            "{} not deterministic",
            gen.kind()
        );
        assert!(a.is_normalized(), "{} out of range", gen.kind());
        assert!(a.data.iter().all(|v| v.is_finite()));
        let (lo, hi) = a
            .data
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(l, u), &v| {
                (l.min(v), u.max(v))
            });
        assert!(hi > lo, "{} is constant", gen.kind());
    }

    let flat = Heightfield::new(w, h, 0.5, meta()).unwrap();
    let flat_slope = MaskGenerator::Slope {
        min_deg: 0.0,
        max_deg: 60.0,
    }
    .generate("flat", Some(&flat), w, h, &meta(), &empty)
    .unwrap();
    assert!(flat_slope.data.iter().all(|&v| v == 0.0));
    let mut ramp_hf = flat.clone();
    for y in 0..h {
        for x in 0..w {
            ramp_hf.data[y * w + x] = x as f32 / (w - 1) as f32;
        }
    }
    let ramp_slope = MaskGenerator::Slope {
        min_deg: 0.0,
        max_deg: 60.0,
    }
    .generate("ramp", Some(&ramp_hf), w, h, &meta(), &empty)
    .unwrap();
    assert!(ramp_slope.data.iter().any(|&v| v > 0.2));

    let hm = MaskGenerator::Height {
        low: 0.25,
        high: 0.75,
    }
    .generate("h", Some(&hf), w, h, &meta(), &empty)
    .unwrap();
    for (v, m) in hf.data.iter().zip(&hm.data) {
        let expected = ((v - 0.25) / 0.5).clamp(0.0, 1.0);
        assert!((m - expected).abs() < 1e-6);
    }

    let mut cone = flat.clone();
    cone.data[(h / 2) * w + w / 2] = 0.9;
    let curv = MaskGenerator::Curvature { strength: 10.0 }
        .generate("c", Some(&cone), w, h, &meta(), &empty)
        .unwrap();
    assert!(curv.data[(h / 2) * w + w / 2] > 0.9);
    assert!(curv.data[0] < 0.6);

    let flow_d8 = MaskGenerator::Flow
        .generate("f", Some(&hf), w, h, &meta(), &empty)
        .unwrap();
    let wet_d8 = MaskGenerator::Wetness { radius: 2 }
        .generate("w", Some(&hf), w, h, &meta(), &empty)
        .unwrap();
    assert!(flow_d8.data.iter().zip(&wet_d8.data).any(|(a, b)| a != b));
    let params = ErosionParams {
        droplets: 400,
        seed: 2,
        ..ErosionParams::default()
    };
    erode_hydraulic(&mut hf, &params).unwrap();
    let flow_maps = MaskGenerator::Flow
        .generate("f", Some(&hf), w, h, &meta(), &empty)
        .unwrap();
    let wet_maps = MaskGenerator::Wetness { radius: 2 }
        .generate("w", Some(&hf), w, h, &meta(), &empty)
        .unwrap();
    assert_eq!(flow_maps.data.len(), cells);
    assert!(wet_maps.data.iter().all(|&v| (0.0..=1.0).contains(&v)));

    let painted = layer("painted", w, h, |x, y| ((x + y) % 10) as f32 / 9.0);
    let gen = MaskGenerator::Painted {
        name: "painted".into(),
    };
    let got = gen
        .generate(
            "out",
            Some(&hf),
            w,
            h,
            &meta(),
            std::slice::from_ref(&painted),
        )
        .unwrap();
    assert_eq!(got.data, painted.data);
    let err = gen
        .generate("out", Some(&hf), w, h, &meta(), &[])
        .unwrap_err()
        .to_string();
    assert!(err.contains("does not exist"), "{err}");
}

#[test]
fn mask_generators_validate_parameters() {
    assert!(MaskGenerator::Slope {
        min_deg: 60.0,
        max_deg: 10.0
    }
    .validate()
    .is_err());
    assert!(MaskGenerator::Height {
        low: 1.0,
        high: 1.0
    }
    .validate()
    .is_err());
    assert!(MaskGenerator::Curvature { strength: -1.0 }
        .validate()
        .is_err());
    assert!(MaskGenerator::Wetness { radius: 65 }.validate().is_err());
    assert!(MaskGenerator::Noise {
        seed: 1,
        frequency: 0.0,
        octaves: 3,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0
    }
    .validate()
    .is_err());
    assert!(MaskGenerator::Painted {
        name: String::new()
    }
    .validate()
    .is_err());
}

#[test]
fn mask_operations_cover_combine_invert_blur_erode_dilate_and_levels() {
    let w = 32;
    let h = 24;
    let a = MaskLayer::filled("a", w, h, 0.2);
    let b = MaskLayer::filled("b", w, h, 0.3);
    for (mode, expected) in [
        (MaskCombine::Add, 0.5),
        (MaskCombine::Multiply, 0.06),
        (MaskCombine::Min, 0.2),
        (MaskCombine::Max, 0.3),
        (MaskCombine::Subtract, 0.0),
        (MaskCombine::Screen, 0.44),
    ] {
        let out = apply_mask_op_sized(&a, &MaskOp::Combine { mode, amount: 1.0 }, Some(&b), w, h)
            .unwrap();
        assert!((out.data[0] - expected).abs() < 1e-5, "{mode:?}");
        assert!(out.data.iter().all(|v| (v - expected).abs() < 1e-5));
    }
    let half = apply_mask_op_sized(
        &a,
        &MaskOp::Combine {
            mode: MaskCombine::Max,
            amount: 0.5,
        },
        Some(&b),
        w,
        h,
    )
    .unwrap();
    assert!((half.data[0] - 0.25).abs() < 1e-6);

    let inv = apply_mask_op_sized(&a, &MaskOp::Invert, None, w, h).unwrap();
    assert!(inv.data.iter().all(|&v| (v - 0.8).abs() < 1e-6));

    let dot = layer(
        "dot",
        w,
        h,
        |x, y| if x == 16 && y == 12 { 1.0 } else { 0.0 },
    );
    let blurred = apply_mask_op_sized(&dot, &MaskOp::Blur { radius: 2 }, None, w, h).unwrap();
    assert!(blurred.data[12 * w + 16] < 1.0);
    assert!(blurred.data[12 * w + 17] > 0.0);
    assert!(blurred.data.iter().all(|&v| (0.0..=1.0).contains(&v)));
    assert_eq!(
        bits(
            &apply_mask_op_sized(&dot, &MaskOp::Blur { radius: 2 }, None, w, h)
                .unwrap()
                .data
        ),
        bits(&blurred.data)
    );

    let dilated = apply_mask_op_sized(&dot, &MaskOp::Dilate { radius: 2 }, None, w, h).unwrap();
    assert!(dilated.data[12 * w + 18] > 0.9);
    let eroded = apply_mask_op_sized(&dot, &MaskOp::Erode { radius: 2 }, None, w, h).unwrap();
    assert_eq!(eroded.data.iter().filter(|&&v| v > 0.0).count(), 0);

    let levels = apply_mask_op_sized(
        &a,
        &MaskOp::Levels {
            in_low: 0.0,
            in_high: 0.5,
            gamma: 2.0,
            out_low: 0.0,
            out_high: 1.0,
        },
        None,
        w,
        h,
    )
    .unwrap();
    assert!((levels.data[0] - 0.16).abs() < 1e-5);

    let err = apply_mask_op_sized(
        &a,
        &MaskOp::Combine {
            mode: MaskCombine::Add,
            amount: 1.0,
        },
        None,
        w,
        h,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("second mask"), "{err}");
    assert!(MaskOp::Blur { radius: 65 }.validate().is_err());
    assert!(MaskOp::Levels {
        in_low: 0.8,
        in_high: 0.2,
        gamma: 1.0,
        out_low: 0.0,
        out_high: 1.0
    }
    .validate()
    .is_err());
}

#[test]
fn paint_mask_writes_soft_dab_and_respects_parameters() {
    let w = 64;
    let h = 64;
    let mut m = MaskLayer::filled("paint", w, h, 0.0);
    let report = paint_mask(&mut m, w, h, 0.5, 0.5, 0.2, 1.0, Some(1.0)).unwrap();
    assert!(report.affected_cells > 0);
    assert_eq!(report.changed_cells, report.affected_cells);
    assert!(report.max_delta > 0.9);
    assert!(m.data[32 * w + 32] > 0.9);
    assert_eq!(m.data[0], 0.0);
    paint_mask(&mut m, w, h, 0.5, 0.5, 0.2, 1.0, Some(0.0)).unwrap();
    assert!(m.data[32 * w + 32] < 0.01);
    assert!(paint_mask(&mut m, w, h, 1.2, 0.5, 0.2, 1.0, None).is_err());
    assert!(paint_mask(&mut m, w, h, 0.5, 0.5, 0.0, 1.0, None).is_err());
    assert!(paint_mask(&mut m, w, h, 0.5, 0.5, 0.2, 2.0, None).is_err());
}

#[test]
fn mask_inputs_limit_generator_operation_hydraulic_and_thermal() {
    let w = 48;
    let h = 40;
    let base = terrain(w, h);
    let cells = w * h;
    let zeros = vec![0.0f32; cells];
    let ones = vec![1.0f32; cells];

    let mut hf = base.clone();
    blend_generated_with_mask(&mut hf, &zeros).unwrap();
    assert!(hf.data.iter().all(|&v| v == 0.5));
    let mut hf2 = base.clone();
    blend_generated_with_mask(&mut hf2, &ones).unwrap();
    assert_eq!(bits(&hf2.data), bits(&base.data));

    let op = Op::Add {
        layer: Operand::Constant { value: 0.25 },
        scale: 1.0,
    };
    let mut masked_zero = base.clone();
    let inputs = terrane_core::OpInputs {
        mask: Some(&zeros),
        ..terrane_core::OpInputs::default()
    };
    terrane_core::apply_op(&mut masked_zero, &op, &inputs).unwrap();
    assert_eq!(bits(&masked_zero.data), bits(&base.data));
    let mut masked_one = base.clone();
    let inputs = terrane_core::OpInputs {
        mask: Some(&ones),
        ..terrane_core::OpInputs::default()
    };
    terrane_core::apply_op(&mut masked_one, &op, &inputs).unwrap();
    let mut unmasked = base.clone();
    terrane_core::apply_op(&mut unmasked, &op, &terrane_core::OpInputs::default()).unwrap();
    assert_eq!(bits(&masked_one.data), bits(&unmasked.data));

    let params = ErosionParams {
        droplets: 300,
        seed: 3,
        ..ErosionParams::default()
    };
    let mut zero_ero = base.clone();
    let report = erode_hydraulic_masked(&mut zero_ero, &params, Some(&zeros)).unwrap();
    assert_eq!(bits(&zero_ero.data), bits(&base.data));
    assert_eq!(report.eroded_cells, 0);
    assert_eq!(report.deposited_cells, 0);
    assert_eq!(zero_ero.maps.flow.len(), cells);
    let mut one_ero = base.clone();
    let one_report = erode_hydraulic_masked(&mut one_ero, &params, Some(&ones)).unwrap();
    let mut full_hf = base.clone();
    let full = erode_hydraulic(&mut full_hf, &params).unwrap();
    assert_eq!(bits(&one_ero.data), bits(&full_hf.data));
    assert_eq!(one_report.eroded_cells, full.eroded_cells);

    let half_mask: Vec<f32> = (0..cells)
        .map(|i| if i % 2 == 0 { 1.0 } else { 0.0 })
        .collect();
    let mut half_ero = base.clone();
    let half_report = erode_hydraulic_masked(&mut half_ero, &params, Some(&half_mask)).unwrap();
    assert!(half_report.eroded_cells > 0);
    assert!(half_report.eroded_cells < full.eroded_cells);

    let tparams = ThermalParams {
        talus_angle_deg: 30.0,
        iterations: 6,
        rate: 0.5,
    };
    let mut zero_thm = base.clone();
    erode_thermal_masked(&mut zero_thm, &tparams, None, Some(&zeros)).unwrap();
    assert_eq!(bits(&zero_thm.data), bits(&base.data));
    let mut one_thm = base.clone();
    erode_thermal_masked(&mut one_thm, &tparams, None, Some(&ones)).unwrap();
    let mut full_thm = base.clone();
    erode_thermal(&mut full_thm, &tparams, None).unwrap();
    assert_eq!(bits(&one_thm.data), bits(&full_thm.data));
    assert!(bits(&one_thm.data) != bits(&base.data));

    let mut bad = base.clone();
    assert!(erode_hydraulic_masked(&mut bad, &params, Some(&[0.5; 3])).is_err());
    assert!(erode_thermal_masked(&mut bad, &tparams, None, Some(&[0.5; 3])).is_err());
    assert!(blend_generated_with_mask(&mut bad, &[0.5; 3]).is_err());
}

#[test]
fn splat_map_assign_paint_normalizes_and_exports_8bit_pngs() {
    let w = 32;
    let h = 24;
    let cells = w * h;
    let mut splat = SplatMap::new(vec!["grass".into(), "rock".into()], cells);
    assert_eq!(splat.weights[0], vec![1.0; cells]);
    assert!(splat.weights[1].iter().all(|&v| v == 0.0));

    let mask = layer("rock", w, h, |x, _| if x < w / 2 { 1.0 } else { 0.0 });
    splat
        .assign_from_mask("rock", Some(&mask.data), 0.8, false)
        .unwrap();
    splat.validate(cells).unwrap();
    for i in 0..cells {
        let sum: f32 = splat.weights.iter().map(|p| p[i]).sum();
        assert!((sum - 1.0).abs() < 1e-5);
    }
    let rock = splat.plane_u8("rock").unwrap();
    assert!(rock[0] > 100);
    assert_eq!(rock[w - 1], 0);

    splat.add_material("snow", cells).unwrap();
    let report = splat.paint("snow", w, h, 0.5, 0.5, 0.25, 1.0).unwrap();
    assert!(report.changed_cells > 0);
    splat.validate(cells).unwrap();
    for i in 0..cells {
        let sum: f32 = splat.weights.iter().map(|p| p[i]).sum();
        assert!((sum - 1.0).abs() < 1e-5);
    }
    let snow = splat.plane_u8("snow").unwrap();
    assert!(snow[12 * w + 16] > 200);

    let preview = splat.preview_rgb(cells).unwrap();
    assert_eq!(preview.len(), cells * 3);
    assert!(preview.iter().any(|&v| v > 0));

    let dir = tempfile::tempdir().unwrap();
    let files = splat.export_png(w, h, dir.path(), "terrane").unwrap();
    assert_eq!(files.len(), 4);
    let names: Vec<String> = files
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        names,
        vec![
            "terrane-grass.png",
            "terrane-rock.png",
            "terrane-snow.png",
            "terrane-preview.png"
        ]
    );
    for f in &files {
        let bytes = std::fs::read(f).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert!(bytes.len() > 20);
    }

    assert!(splat.material_index("lava").is_err());
    assert!(splat.add_material("grass", cells).is_err());
    assert!(SplatMap::new(vec![], cells).validate(cells).is_err());
    assert!(SplatMap::new(vec!["a".into()], 3).validate(cells).is_err());
}

#[test]
fn v2_files_open_without_masks_and_rewrite_as_v3_with_masks_and_splat() {
    let mut h2 = terrain(32, 24);
    let cells = h2.cells();
    h2.maps.erosion = vec![0.1; cells];
    h2.maps.deposition = vec![0.2; cells];
    h2.maps.flow = vec![0.3; cells];
    h2.maps.wetness = vec![0.4; cells];
    h2.maps.sediment =
        terrane_core::sediment_map(&h2.maps.erosion, &h2.maps.deposition, &h2.maps.flow, cells);
    let dir = tempfile::tempdir().unwrap();
    let v3_path = dir.path().join("tmp.terrane");
    format::save_with_graph(&v3_path, &h2, None).unwrap();
    let orig = std::fs::read(&v3_path).unwrap();
    let header_len = u32::from_le_bytes(orig[12..16].try_into().unwrap()) as usize;
    let mut header: serde_json::Value = serde_json::from_slice(&orig[16..16 + header_len]).unwrap();
    assert!(header.get("masks").is_none());
    assert!(header.get("splat").is_none());
    header.as_object_mut().unwrap().remove("schema_version");
    let new_header = serde_json::to_vec(&header).unwrap();
    let payload_start = 16 + header_len;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&orig[..8]);
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&(new_header.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&new_header);
    bytes.extend_from_slice(&orig[payload_start..orig.len() - 4]);
    let crc = crc32fast::hash(&bytes);
    bytes.extend_from_slice(&crc.to_le_bytes());
    let v2_path = dir.path().join("old-v2.terrane");
    std::fs::write(&v2_path, &bytes).unwrap();

    let mut project = format::load_project(&v2_path).unwrap();
    assert!(project.masks.is_empty());
    assert!(project.splat.is_none());
    assert_eq!(project.heightfield, h2);

    let plain_out = dir.path().join("plain-v3.terrane");
    terrane_core::ensure_materials(&mut project);
    format::save_project(&plain_out, &project).unwrap();
    let (version, header) = format::read_header(&plain_out).unwrap();
    assert_eq!(version, terrane_core::format::FORMAT_VERSION);
    assert!(header.get("masks").is_none());
    assert!(header.get("splat").is_none());
    assert_eq!(format::load_project(&plain_out).unwrap(), project);

    project
        .masks
        .push(layer("ridge", 32, 24, |x, y| ((x + y) % 7) as f32 / 6.0));
    project
        .masks
        .push(MaskLayer::filled("valley", 32, 24, 0.25));
    let mut splat = SplatMap::new(vec!["grass".into(), "rock".into()], cells);
    splat
        .assign_from_mask("rock", Some(&project.masks[0].data), 1.0, false)
        .unwrap();
    project.splat = Some(splat);
    project.materials =
        terrane_core::default_material_layers(&project.splat.as_ref().unwrap().materials);
    let out = dir.path().join("new-v3.terrane");
    format::save_project(&out, &project).unwrap();
    let (version, header) = format::read_header(&out).unwrap();
    assert_eq!(version, terrane_core::format::FORMAT_VERSION);
    assert_eq!(header["masks"], serde_json::json!(["ridge", "valley"]));
    assert_eq!(
        header["splat"]["materials"],
        serde_json::json!(["grass", "rock"])
    );
    assert_eq!(header["channels"][5], "mask:ridge");
    assert_eq!(header["channels"][6], "mask:valley");
    assert_eq!(header["channels"][7], "splat:grass");
    assert_eq!(header["channels"][8], "splat:rock");
    let loaded = format::load_project(&out).unwrap();
    assert_eq!(loaded, project);
    let loaded_hf = format::load(&out).unwrap();
    assert_eq!(loaded_hf.data, project.heightfield.data);
    assert_eq!(loaded_hf.maps.erosion, project.heightfield.maps.erosion);
    assert_eq!(
        loaded_hf.maps.deposition,
        project.heightfield.maps.deposition
    );
    assert_eq!(loaded_hf.maps.flow, project.heightfield.maps.flow);
    assert_eq!(loaded_hf.maps.wetness, project.heightfield.maps.wetness);
    assert_eq!(loaded_hf.maps.sediment, project.heightfield.maps.sediment);
    let out2 = dir.path().join("new-v3-again.terrane");
    format::save_project(&out2, &project).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(&out2).unwrap());
}

#[test]
fn format_rejects_invalid_mask_and_splat_metadata() {
    let hf = terrain(16, 16);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.terrane");

    let mut project = Project::new(hf.clone());
    project.masks = vec![
        MaskLayer::filled("same", 16, 16, 0.1),
        MaskLayer::filled("same", 16, 16, 0.2),
    ];
    let err = format::save_project(&path, &project)
        .unwrap_err()
        .to_string();
    assert!(err.contains("duplicate mask"), "{err}");
    let mut project = Project::new(hf.clone());
    project.masks = vec![MaskLayer::filled("bad:name", 16, 16, 0.1)];
    assert!(format::save_project(&path, &project).is_err());
    let mut project = Project::new(hf.clone());
    project.masks = vec![MaskLayer::filled("ok", 16, 16, 0.1)];
    project.masks[0].data[0] = f32::NAN;
    assert!(format::save_project(&path, &project).is_err());

    let mut b = Vec::new();
    let header = serde_json::json!({
        "format": "terrane", "width": 16, "height": 16,
        "channels": ["height", "mask:x"],
        "masks": ["x"],
        "meta": hf.meta
    });
    let hb = serde_json::to_vec(&header).unwrap();
    b.extend_from_slice(b"TERRANE\0");
    b.extend_from_slice(&2u32.to_le_bytes());
    b.extend_from_slice(&(hb.len() as u32).to_le_bytes());
    b.extend_from_slice(&hb);
    b.extend_from_slice(&vec![0u8; 16 * 16 * 4 * 2]);
    let crc = crc32fast::hash(&b);
    b.extend_from_slice(&crc.to_le_bytes());
    let err = format::parse_project(&b).unwrap_err().to_string();
    assert!(err.contains("not valid in a version 2"), "{err}");
}

#[test]
fn graph_mask_generators_and_operations_limit_erosion_bit_for_bit() {
    let w = 40;
    let h = 32;
    let m = meta();
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new(
            "gen",
            NodeKind::Generator {
                generator: fbm(m.seed),
            },
            0.0,
            0.0,
        ),
        Node::new(
            "mask",
            NodeKind::MaskGenerator {
                generator: MaskGenerator::Height {
                    low: 0.3,
                    high: 0.7,
                },
            },
            0.0,
            80.0,
        ),
        Node::new(
            "inv",
            NodeKind::MaskOperation {
                op: MaskOp::Combine {
                    mode: MaskCombine::Screen,
                    amount: 1.0,
                },
            },
            160.0,
            80.0,
        ),
        Node::new(
            "ero",
            NodeKind::Erosion {
                params: ErosionParams {
                    droplets: 250,
                    seed: 4,
                    ..ErosionParams::default()
                },
            },
            320.0,
            0.0,
        ),
        Node::new("out", NodeKind::Output, 480.0, 0.0),
    ];
    for (from, fp, to, tp) in [
        ("gen", "height", "mask", "height"),
        ("mask", "mask", "inv", "a"),
        ("mask", "mask", "inv", "b"),
        ("gen", "height", "ero", "height"),
        ("inv", "mask", "ero", "mask"),
        ("ero", "height", "out", "height"),
    ] {
        g.connections.push(Connection::new(
            Endpoint::new(from, fp),
            Endpoint::new(to, tp),
        ));
    }
    g.validate().unwrap();
    let out = g.run(w, h, m.clone()).unwrap();
    let out2 = g.run(w, h, m.clone()).unwrap();
    assert_eq!(bits(&out.heightfield.data), bits(&out2.heightfield.data));

    let mask = MaskGenerator::Height {
        low: 0.3,
        high: 0.7,
    }
    .generate(
        "m",
        Some(&fbm(m.seed).generate(w, h, m.clone()).unwrap()),
        w,
        h,
        &m,
        &[],
    )
    .unwrap();
    let screened = apply_mask_op_sized(
        &mask,
        &MaskOp::Combine {
            mode: MaskCombine::Screen,
            amount: 1.0,
        },
        Some(&mask),
        w,
        h,
    )
    .unwrap();
    let mut direct = fbm(m.seed).generate(w, h, m.clone()).unwrap();
    erode_hydraulic_masked(
        &mut direct,
        &ErosionParams {
            droplets: 250,
            seed: 4,
            ..ErosionParams::default()
        },
        Some(&screened.data),
    )
    .unwrap();
    assert_eq!(bits(&out.heightfield.data), bits(&direct.data));
    assert_eq!(out.evaluated_nodes, 5);
    assert_eq!(out.order, vec!["gen", "mask", "inv", "ero", "out"]);
}

#[test]
fn graph_operation_mask_and_painted_mask_generator_work() {
    let w = 32;
    let h = 24;
    let m = meta();
    let painted = layer("painted", w, h, |x, _| x as f32 / (w - 1) as f32);
    let mut g = NodeGraph::new();
    g.nodes = vec![
        Node::new("gen", NodeKind::Generator { generator: fbm(9) }, 0.0, 0.0),
        Node::new(
            "painted",
            NodeKind::MaskGenerator {
                generator: MaskGenerator::Painted {
                    name: "painted".into(),
                },
            },
            0.0,
            80.0,
        ),
        Node::new(
            "add",
            NodeKind::Operation {
                op: Op::Add {
                    layer: Operand::Constant { value: 0.2 },
                    scale: 1.0,
                },
            },
            160.0,
            0.0,
        ),
        Node::new("out", NodeKind::Output, 320.0, 0.0),
    ];
    for (from, fp, to, tp) in [
        ("gen", "height", "add", "height"),
        ("painted", "mask", "add", "mask"),
        ("add", "height", "out", "height"),
    ] {
        g.connections.push(Connection::new(
            Endpoint::new(from, fp),
            Endpoint::new(to, tp),
        ));
    }
    g.validate().unwrap();
    let out = g
        .run_with_masks(w, h, m.clone(), std::slice::from_ref(&painted))
        .unwrap();
    let base = fbm(9).generate(w, h, m).unwrap();
    for i in 0..w * h {
        let expected = base.data[i] + 0.2 * painted.data[i];
        assert!((out.heightfield.data[i] - expected).abs() < 1e-6);
    }
    let err = g.run(w, h, meta()).unwrap_err().to_string();
    assert!(err.contains("does not exist"), "{err}");

    // A heightfield output cannot connect to a mask field input.
    let mut bad = g.clone();
    bad.connections.push(Connection::new(
        Endpoint::new("gen", "height"),
        Endpoint::new("painted", "height"),
    ));
    let err = bad.validate().unwrap_err().to_string();
    assert!(
        err.contains("no input port") || err.contains("type mismatch"),
        "{err}"
    );
}
