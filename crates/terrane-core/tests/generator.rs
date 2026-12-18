use terrane_core::generator::{
    BillowParams, DomainWarpParams, FbmParams, Generator, GradientParams, IslandMask, IslandParams,
    Op, Operand, Pipeline, RidgedParams, TerracesParams,
};
use terrane_core::{generate, noise, Heightfield, Meta, TerraneError};

fn meta() -> Meta {
    Meta {
        name: "gen".into(),
        world_size_m: 1024.0,
        height_scale_m: 300.0,
        sea_level_m: 0.0,
        seed: 5,
    }
}

fn with_threads<T: Send>(n: usize, f: impl FnOnce() -> T + Send) -> T {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(n)
        .build()
        .unwrap();
    pool.install(f)
}

fn fbm() -> Generator {
    Generator::Fbm(FbmParams {
        seed: 11,
        frequency: 3.0,
        octaves: 6,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    })
}

fn ridged() -> Generator {
    Generator::Ridged(RidgedParams {
        seed: 12,
        frequency: 2.5,
        octaves: 6,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    })
}

fn billow() -> Generator {
    Generator::Billow(BillowParams {
        seed: 13,
        frequency: 3.0,
        octaves: 5,
        lacunarity: 2.0,
        gain: 0.5,
        offset: 0.0,
    })
}

fn warp() -> Generator {
    Generator::DomainWarp(DomainWarpParams {
        source: Box::new(fbm()),
        seed: 14,
        warp_strength: 0.1,
        warp_frequency: 2.0,
        warp_octaves: 4,
    })
}

fn island() -> Generator {
    Generator::Island(IslandParams {
        seed: 15,
        frequency: 2.4,
        octaves: 6,
        lacunarity: 2.0,
        gain: 0.5,
        warp: 0.08,
        mask: IslandMask::Radial {
            edge: 0.85,
            falloff: 1.2,
        },
        offset: 0.0,
    })
}

fn terraces() -> Generator {
    Generator::Terraces(TerracesParams {
        source: Box::new(fbm()),
        steps: 8,
        sharpness: 0.7,
        wobble: 0.1,
        seed: 16,
    })
}

fn gradient() -> Generator {
    Generator::Gradient(GradientParams {
        angle_deg: 45.0,
        start: 0.0,
        end: 1.0,
        curve: 1.0,
    })
}

fn all_generators() -> Vec<Generator> {
    vec![
        fbm(),
        ridged(),
        billow(),
        warp(),
        island(),
        terraces(),
        gradient(),
    ]
}

#[test]
fn perlin_noise_is_deterministic_and_bounded() {
    let a = noise::perlin2(1.234, 5.678, 99);
    let b = noise::perlin2(1.234, 5.678, 99);
    assert_eq!(a, b);
    assert!(a.abs() <= 1.05);
    let c = noise::perlin2(1.234, 5.678, 100);
    assert_ne!(a, c);
}

#[test]
fn fractal_sums_stay_in_range() {
    for i in 0..200 {
        let x = i as f32 * 0.37;
        let y = i as f32 * 0.11;
        let f = noise::fbm2(x, y, 7, 7, 2.0, 0.5);
        assert!((-1.0..=1.0).contains(&f));
        let r = noise::ridged2(x, y, 7, 7, 2.0, 0.5);
        assert!((0.0..=1.0).contains(&r));
        let b = noise::billow2(x, y, 7, 6, 2.0, 0.5);
        assert!((0.0..=1.0).contains(&b));
    }
}

#[test]
fn smoothstep_matches_endpoints() {
    assert_eq!(noise::smoothstep(0.0, 1.0, 0.0), 0.0);
    assert_eq!(noise::smoothstep(0.0, 1.0, 1.0), 1.0);
    assert!((noise::smoothstep(0.0, 1.0, 0.5) - 0.5).abs() < 1e-6);
}

#[test]
fn every_generator_stays_normalized_and_varies() {
    for g in all_generators() {
        let hf = g.generate(64, 48, meta()).unwrap();
        let (min, max) = hf.min_max();
        assert!(
            min >= 0.0 && max <= 1.0,
            "{:?} range {min}..{max}",
            g.kind()
        );
        assert!(
            max - min > 0.02,
            "{} produced a flat field ({min}..{max})",
            g.kind()
        );
    }
}

#[test]
fn same_seed_same_result_and_different_seed_differs() {
    for g in all_generators() {
        let a = g.generate(64, 64, meta()).unwrap();
        let b = g.generate(64, 64, meta()).unwrap();
        assert_eq!(a.data, b.data, "{} not deterministic", g.kind());
        let mut other = g.clone();
        other.set_seed(999);
        let c = other.generate(64, 64, meta()).unwrap();
        if !matches!(g, Generator::Gradient(_)) {
            assert_ne!(a.data, c.data, "{} ignored seed", g.kind());
        }
    }
}

#[test]
fn all_generators_are_identical_across_thread_counts() {
    let pipeline = Pipeline {
        generator: warp(),
        operations: vec![
            Op::Blend {
                layer: Operand::Generator {
                    generator: ridged(),
                },
                amount: 0.4,
            },
            Op::Curve {
                points: vec![[0.0, 0.0], [0.5, 0.62], [1.0, 0.95]],
            },
            Op::AutoLevel {
                low_percentile: 0.5,
                high_percentile: 99.5,
            },
        ],
    };
    let a = with_threads(1, || pipeline.run(96, 96, meta()).unwrap());
    let b = with_threads(2, || pipeline.run(96, 96, meta()).unwrap());
    let c = with_threads(4, || pipeline.run(96, 96, meta()).unwrap());
    assert_eq!(a.data, b.data);
    assert_eq!(a.data, c.data);
}

#[test]
fn generator_serde_roundtrip() {
    for g in all_generators() {
        let text = serde_json::to_string(&g).unwrap();
        let back: Generator = serde_json::from_str(&text).unwrap();
        assert_eq!(g, back, "serde roundtrip failed for {}", g.kind());
    }
}

#[test]
fn pipeline_serde_roundtrip() {
    let pipeline = Pipeline {
        generator: fbm(),
        operations: vec![
            Op::Add {
                layer: Operand::Constant { value: 0.1 },
                scale: 1.0,
            },
            Op::Clamp { min: 0.0, max: 1.0 },
        ],
    };
    let text = serde_json::to_string(&pipeline).unwrap();
    let back: Pipeline = serde_json::from_str(&text).unwrap();
    assert_eq!(pipeline, back);
}

#[test]
fn island_radial_mask_is_low_at_corners_and_high_inside() {
    let hf = island().generate(64, 64, meta()).unwrap();
    assert!(hf.get(0, 0) < 0.08);
    assert!(hf.get(63, 63) < 0.08);
    let center = hf.get(32, 32);
    let mean_inside = hf.data[20 * 64 + 20..20 * 64 + 44].iter().sum::<f32>() / 24.0;
    assert!(center > 0.15 || mean_inside > 0.2);
}

#[test]
fn island_noise_mask_is_deterministic() {
    let g = Generator::Island(IslandParams {
        seed: 3,
        mask: IslandMask::Noise {
            threshold: 0.5,
            softness: 0.15,
        },
        ..IslandParams::default()
    });
    let a = g.generate(64, 64, meta()).unwrap();
    let b = g.generate(64, 64, meta()).unwrap();
    assert_eq!(a.data, b.data);
    assert!(a.min_max().1 > 0.1);
}

#[test]
fn gradient_follows_angle_and_curve() {
    let g = Generator::Gradient(GradientParams {
        angle_deg: 0.0,
        start: 0.1,
        end: 0.9,
        curve: 1.0,
    });
    let hf = g.generate(64, 16, meta()).unwrap();
    assert!((hf.get(0, 4) - 0.1).abs() < 1e-4);
    assert!((hf.get(63, 4) - 0.9).abs() < 1e-4);
    let g2 = Generator::Gradient(GradientParams {
        angle_deg: 90.0,
        start: 0.0,
        end: 1.0,
        curve: 1.0,
    });
    let hf2 = g2.generate(16, 64, meta()).unwrap();
    assert!((hf2.get(8, 0) - 0.0).abs() < 1e-4);
    assert!((hf2.get(8, 63) - 1.0).abs() < 1e-4);
}

#[test]
fn domain_warp_changes_the_source_field() {
    let base = fbm().generate(64, 64, meta()).unwrap();
    let warped = warp().generate(64, 64, meta()).unwrap();
    assert_ne!(base.data, warped.data);
}

#[test]
fn terraces_changes_the_source_field() {
    let base = fbm().generate(64, 64, meta()).unwrap();
    let ter = terraces().generate(64, 64, meta()).unwrap();
    assert_ne!(base.data, ter.data);
    assert!(ter.min_max().1 <= 1.0);
}

#[test]
fn generator_validation_rejects_bad_parameters() {
    let bad = vec![
        Generator::Fbm(FbmParams {
            frequency: 0.0,
            ..FbmParams::default()
        }),
        Generator::Fbm(FbmParams {
            octaves: 0,
            ..FbmParams::default()
        }),
        Generator::Fbm(FbmParams {
            octaves: 25,
            ..FbmParams::default()
        }),
        Generator::Ridged(RidgedParams {
            lacunarity: 1.0,
            ..RidgedParams::default()
        }),
        Generator::Billow(BillowParams {
            gain: 1.5,
            ..BillowParams::default()
        }),
        Generator::DomainWarp(DomainWarpParams {
            warp_strength: -0.1,
            ..DomainWarpParams::default()
        }),
        Generator::Island(IslandParams {
            warp: -1.0,
            ..IslandParams::default()
        }),
        Generator::Island(IslandParams {
            mask: IslandMask::Radial {
                edge: 0.0,
                falloff: 1.0,
            },
            ..IslandParams::default()
        }),
        Generator::Island(IslandParams {
            mask: IslandMask::Noise {
                threshold: 1.5,
                softness: 0.1,
            },
            ..IslandParams::default()
        }),
        Generator::Terraces(TerracesParams {
            steps: 0,
            ..TerracesParams::default()
        }),
        Generator::Terraces(TerracesParams {
            sharpness: 1.5,
            ..TerracesParams::default()
        }),
        Generator::Gradient(GradientParams {
            curve: 0.0,
            ..GradientParams::default()
        }),
    ];
    for g in bad {
        let err = g.validate().unwrap_err();
        assert!(matches!(err, TerraneError::Invalid(_)), "{g:?}");
    }
}

#[test]
fn add_multiply_min_max_ops_work() {
    let mut hf = Heightfield::new(16, 16, 0.5, meta()).unwrap();
    let ops = vec![
        Op::Add {
            layer: Operand::Constant { value: 0.2 },
            scale: 1.0,
        },
        Op::Multiply {
            layer: Operand::Constant { value: 2.0 },
            scale: 1.0,
        },
    ];
    terrane_core::apply_ops(&mut hf, &ops).unwrap();
    assert!((hf.data[0] - 1.4).abs() < 1e-6);

    let mut hf2 = Heightfield::new(16, 16, 0.5, meta()).unwrap();
    terrane_core::apply_ops(
        &mut hf2,
        &[
            Op::Min {
                layer: Operand::Constant { value: 0.3 },
            },
            Op::Max {
                layer: Operand::Constant { value: 0.1 },
            },
        ],
    )
    .unwrap();
    assert!((hf2.data[0] - 0.3).abs() < 1e-6);
}

#[test]
fn blend_op_uses_generator_layer() {
    let mut hf = Heightfield::new(32, 32, 0.2, meta()).unwrap();
    let ops = vec![Op::Blend {
        layer: Operand::Generator { generator: fbm() },
        amount: 0.5,
    }];
    terrane_core::apply_ops(&mut hf, &ops).unwrap();
    let gen = fbm().generate(32, 32, meta()).unwrap();
    for i in 0..hf.data.len() {
        let expected = 0.2 * 0.5 + gen.data[i] * 0.5;
        assert!((hf.data[i] - expected).abs() < 1e-6);
    }
}

#[test]
fn clamp_curve_levels_invert_autolevel_work() {
    let mut hf = Heightfield::new(16, 16, 0.5, meta()).unwrap();
    terrane_core::apply_ops(&mut hf, &[Op::Clamp { min: 0.2, max: 0.4 }]).unwrap();
    assert_eq!(hf.data[0], 0.4);

    let mut hf = Heightfield::new(16, 16, 0.5, meta()).unwrap();
    terrane_core::apply_ops(
        &mut hf,
        &[Op::Curve {
            points: vec![[0.0, 0.0], [0.5, 0.2], [1.0, 1.0]],
        }],
    )
    .unwrap();
    assert!((hf.data[0] - 0.2).abs() < 1e-6);

    let mut hf = Heightfield::new(16, 16, 0.25, meta()).unwrap();
    terrane_core::apply_ops(
        &mut hf,
        &[Op::Levels {
            in_low: 0.25,
            in_high: 0.75,
            gamma: 1.0,
            out_low: 0.0,
            out_high: 1.0,
        }],
    )
    .unwrap();
    assert!((hf.data[0] - 0.0).abs() < 1e-6);

    let mut hf = Heightfield::new(16, 16, 0.2, meta()).unwrap();
    terrane_core::apply_ops(&mut hf, &[Op::Invert]).unwrap();
    assert!((hf.data[0] - 0.8).abs() < 1e-6);

    let mut hf = Heightfield::new(16, 16, 0.0, meta()).unwrap();
    for y in 0..16 {
        for x in 0..16 {
            let i = y * 16 + x;
            hf.data[i] = 0.2 + 0.6 * (i as f32 / 255.0);
        }
    }
    terrane_core::apply_ops(
        &mut hf,
        &[Op::AutoLevel {
            low_percentile: 0.0,
            high_percentile: 100.0,
        }],
    )
    .unwrap();
    assert!(hf.min_max().0.abs() < 1e-5);
    assert!((hf.min_max().1 - 1.0).abs() < 1e-5);
}

#[test]
fn op_validation_rejects_bad_values() {
    let bad = vec![
        Op::Clamp { min: 1.0, max: 0.0 },
        Op::Curve {
            points: vec![[0.0, 0.0]],
        },
        Op::Curve {
            points: vec![[0.5, 0.0], [0.5, 1.0]],
        },
        Op::Levels {
            in_low: 1.0,
            in_high: 0.5,
            gamma: 1.0,
            out_low: 0.0,
            out_high: 1.0,
        },
        Op::Levels {
            in_low: 0.0,
            in_high: 1.0,
            gamma: 0.0,
            out_low: 0.0,
            out_high: 1.0,
        },
        Op::AutoLevel {
            low_percentile: 80.0,
            high_percentile: 20.0,
        },
        Op::Add {
            layer: Operand::Constant { value: f32::NAN },
            scale: 1.0,
        },
    ];
    for op in bad {
        assert!(op.validate().is_err(), "{op:?}");
    }
}

#[test]
fn generate_function_combines_generator_and_ops() {
    let hf = generate(&fbm(), &[Op::Invert], 32, 32, meta()).unwrap();
    let base = fbm().generate(32, 32, meta()).unwrap();
    assert!((hf.data[0] - (1.0 - base.data[0])).abs() < 1e-6);
}
