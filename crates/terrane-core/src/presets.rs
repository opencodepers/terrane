//! Built-in runnable presets.
//!
//! Each preset is a complete recipe: generator pipeline, hydraulic erosion and
//! thermal erosion. Seeds are deterministic and can be overridden.

use crate::erosion::{ErosionParams, ThermalParams};
use crate::generator::{
    BillowParams, DomainWarpParams, FbmParams, Generator, GradientParams, IslandMask, IslandParams,
    Op, Operand, Pipeline, RidgedParams, TerracesParams,
};
use crate::heightfield::{Heightfield, Meta};
use crate::{Result, TerraneError};

/// One preset recipe.
#[derive(Clone, Debug)]
pub struct Preset {
    /// Short preset name.
    pub name: &'static str,
    /// One-line description.
    pub description: &'static str,
    /// Generator pipeline.
    pub pipeline: Pipeline,
    /// Hydraulic erosion parameters, when the preset erodes.
    pub erosion: Option<ErosionParams>,
    /// Thermal erosion parameters, when the preset relaxes slopes.
    pub thermal: Option<ThermalParams>,
    /// Default metadata (height scale, sea level, world size, name).
    pub meta: Meta,
}

/// Names of all built-in terrain presets.
pub const PRESET_NAMES: [&str; 5] = ["alpine", "island", "canyon", "badlands", "dunes"];

/// Names of prompt-friendly scene presets used by the offline prompt rules.
pub const PROMPT_PRESET_NAMES: [&str; 8] = [
    "alpine-peaks",
    "mountain-river",
    "desert-dunes",
    "coastal-cliffs",
    "rolling-road",
    "volcanic-crater-lake",
    "rolling-hills",
    "canyon",
];

/// Names of built-in erosion setting presets.
pub const EROSION_PRESET_NAMES: [&str; 5] = ["alpine", "island", "canyon", "badlands", "dunes"];

fn const_layer(value: f32) -> Operand {
    Operand::Constant { value }
}

fn gen_layer(generator: Generator) -> Operand {
    Operand::Generator { generator }
}

fn fbm(seed: u64, frequency: f32, octaves: u32, offset: f32) -> Generator {
    Generator::Fbm(FbmParams {
        seed,
        frequency,
        octaves,
        lacunarity: 2.0,
        gain: 0.5,
        offset,
    })
}

fn ridged(seed: u64, frequency: f32, octaves: u32) -> Generator {
    Generator::Ridged(RidgedParams {
        seed,
        frequency,
        octaves,
        lacunarity: 2.1,
        gain: 0.52,
        offset: 0.0,
    })
}

fn warp(source: Generator, seed: u64, strength: f32) -> Generator {
    Generator::DomainWarp(DomainWarpParams {
        source: Box::new(source),
        seed,
        warp_strength: strength,
        warp_frequency: 2.0,
        warp_octaves: 4,
    })
}

fn terraces(source: Generator, seed: u64, steps: u32, sharpness: f32) -> Generator {
    Generator::Terraces(TerracesParams {
        source: Box::new(source),
        steps,
        sharpness,
        wobble: 0.14,
        seed,
    })
}

/// Erosion parameters for a named erosion preset.
pub fn erosion_preset(name: &str, seed: u64) -> Result<ErosionParams> {
    let p = match name.to_ascii_lowercase().as_str() {
        "alpine" => ErosionParams {
            droplets: 260_000,
            inertia: 0.06,
            capacity: 2.6,
            erosion_rate: 0.28,
            deposition_rate: 0.3,
            evaporation: 0.02,
            gravity: 4.0,
            min_slope: 0.0008,
            brush_radius: 2.0,
            seed,
            max_steps: 72,
            wave_size: 512,
        },
        "island" => ErosionParams {
            droplets: 320_000,
            inertia: 0.1,
            capacity: 2.2,
            erosion_rate: 0.24,
            deposition_rate: 0.34,
            evaporation: 0.025,
            gravity: 3.5,
            min_slope: 0.0005,
            brush_radius: 2.0,
            seed,
            max_steps: 80,
            wave_size: 512,
        },
        "canyon" => ErosionParams {
            droplets: 200_000,
            inertia: 0.2,
            capacity: 3.2,
            erosion_rate: 0.32,
            deposition_rate: 0.24,
            evaporation: 0.015,
            gravity: 5.0,
            min_slope: 0.0008,
            brush_radius: 1.5,
            seed,
            max_steps: 96,
            wave_size: 512,
        },
        "badlands" => ErosionParams {
            droplets: 220_000,
            inertia: 0.12,
            capacity: 2.8,
            erosion_rate: 0.3,
            deposition_rate: 0.28,
            evaporation: 0.02,
            gravity: 4.5,
            min_slope: 0.0008,
            brush_radius: 1.75,
            seed,
            max_steps: 80,
            wave_size: 512,
        },
        "dunes" => ErosionParams {
            droplets: 80_000,
            inertia: 0.35,
            capacity: 1.4,
            erosion_rate: 0.12,
            deposition_rate: 0.45,
            evaporation: 0.03,
            gravity: 2.5,
            min_slope: 0.0004,
            brush_radius: 3.0,
            seed,
            max_steps: 48,
            wave_size: 512,
        },
        other => {
            return Err(TerraneError::Invalid(format!(
                "unknown erosion preset '{other}' (choose {})",
                EROSION_PRESET_NAMES.join(", ")
            )))
        }
    };
    p.validate()?;
    Ok(p)
}

/// Build a named terrain preset. `seed` overrides the default seed when set.
pub fn preset(name: &str, seed: Option<u64>) -> Result<Preset> {
    let mut meta = Meta {
        name: name.to_string(),
        world_size_m: 4096.0,
        height_scale_m: 900.0,
        sea_level_m: 0.0,
        seed: seed.unwrap_or(7),
    };
    let (pipeline, erosion, thermal, thermal_seed) = match name.to_ascii_lowercase().as_str() {
        "alpine" => {
            let s = meta.seed;
            let base = warp(fbm(s, 2.6, 8, 0.0), s, 0.09);
            let ridges = warp(ridged(s.wrapping_add(31), 3.2, 8), s, 0.06);
            let pipeline = Pipeline {
                generator: base,
                operations: vec![
                    Op::Blend {
                        layer: gen_layer(ridges),
                        amount: 0.42,
                    },
                    Op::Curve {
                        points: vec![
                            [0.0, 0.0],
                            [0.3, 0.24],
                            [0.55, 0.58],
                            [0.78, 0.86],
                            [1.0, 1.0],
                        ],
                    },
                    Op::AutoLevel {
                        low_percentile: 0.5,
                        high_percentile: 99.5,
                    },
                ],
            };
            meta.height_scale_m = 1150.0;
            meta.sea_level_m = 0.06 * meta.height_scale_m;
            (
                pipeline,
                Some(erosion_preset("alpine", s)?),
                Some(ThermalParams {
                    talus_angle_deg: 34.0,
                    iterations: 24,
                    rate: 0.5,
                }),
                Some(s.wrapping_add(99)),
            )
        }
        "island" => {
            let s = meta.seed;
            let island = Generator::Island(IslandParams {
                seed: s,
                frequency: 2.4,
                octaves: 8,
                lacunarity: 2.0,
                gain: 0.52,
                warp: 0.1,
                mask: IslandMask::Radial {
                    edge: 0.67,
                    falloff: 1.2,
                },
                offset: 0.0,
            });
            let pipeline = Pipeline {
                generator: warp(island, s.wrapping_add(5), 0.05),
                operations: vec![
                    Op::Curve {
                        points: vec![
                            [0.0, 0.0],
                            [0.25, 0.18],
                            [0.5, 0.5],
                            [0.8, 0.86],
                            [1.0, 1.0],
                        ],
                    },
                    Op::AutoLevel {
                        low_percentile: 0.2,
                        high_percentile: 99.8,
                    },
                ],
            };
            meta.height_scale_m = 950.0;
            meta.sea_level_m = 0.24 * meta.height_scale_m;
            (
                pipeline,
                Some(erosion_preset("island", s)?),
                Some(ThermalParams {
                    talus_angle_deg: 33.0,
                    iterations: 18,
                    rate: 0.5,
                }),
                Some(s.wrapping_add(77)),
            )
        }
        "canyon" => {
            let s = meta.seed;
            let base = warp(ridged(s, 2.2, 8), s, 0.12);
            let plateau = terraces(
                Generator::Fbm(FbmParams {
                    seed: s.wrapping_add(13),
                    frequency: 1.6,
                    octaves: 6,
                    lacunarity: 2.0,
                    gain: 0.5,
                    offset: 0.0,
                }),
                s,
                7,
                0.75,
            );
            let pipeline = Pipeline {
                generator: base,
                operations: vec![
                    Op::Blend {
                        layer: gen_layer(plateau),
                        amount: 0.35,
                    },
                    Op::Curve {
                        points: vec![[0.0, 0.0], [0.35, 0.28], [0.65, 0.68], [1.0, 1.0]],
                    },
                    Op::AutoLevel {
                        low_percentile: 0.5,
                        high_percentile: 99.5,
                    },
                ],
            };
            meta.height_scale_m = 1050.0;
            meta.sea_level_m = 0.05 * meta.height_scale_m;
            (
                pipeline,
                Some(erosion_preset("canyon", s)?),
                Some(ThermalParams {
                    talus_angle_deg: 38.0,
                    iterations: 32,
                    rate: 0.5,
                }),
                Some(s.wrapping_add(123)),
            )
        }
        "badlands" => {
            let s = meta.seed;
            let base = warp(fbm(s, 3.0, 8, 0.0), s, 0.1);
            let terraced = terraces(
                warp(ridged(s.wrapping_add(21), 2.8, 7), s, 0.08),
                s,
                11,
                0.72,
            );
            let pipeline = Pipeline {
                generator: base,
                operations: vec![
                    Op::Blend {
                        layer: gen_layer(terraced),
                        amount: 0.55,
                    },
                    Op::Curve {
                        points: vec![[0.0, 0.0], [0.35, 0.3], [0.7, 0.72], [1.0, 1.0]],
                    },
                    Op::AutoLevel {
                        low_percentile: 0.5,
                        high_percentile: 99.5,
                    },
                ],
            };
            meta.height_scale_m = 700.0;
            meta.sea_level_m = 0.02 * meta.height_scale_m;
            (
                pipeline,
                Some(erosion_preset("badlands", s)?),
                Some(ThermalParams {
                    talus_angle_deg: 30.0,
                    iterations: 40,
                    rate: 0.5,
                }),
                Some(s.wrapping_add(211)),
            )
        }
        "dunes" => {
            let s = meta.seed;
            let base = Generator::Billow(BillowParams {
                seed: s,
                frequency: 2.2,
                octaves: 6,
                lacunarity: 2.05,
                gain: 0.48,
                offset: 0.0,
            });
            let wave = warp(
                Generator::Gradient(GradientParams {
                    angle_deg: 30.0,
                    start: 0.0,
                    end: 1.0,
                    curve: 1.6,
                }),
                s,
                0.2,
            );
            let pipeline = Pipeline {
                generator: base,
                operations: vec![
                    Op::Multiply {
                        layer: gen_layer(wave),
                        scale: 0.35,
                    },
                    Op::Add {
                        layer: const_layer(0.3),
                        scale: 1.0,
                    },
                    Op::Curve {
                        points: vec![[0.0, 0.05], [0.4, 0.28], [0.7, 0.72], [1.0, 0.98]],
                    },
                    Op::AutoLevel {
                        low_percentile: 1.0,
                        high_percentile: 99.0,
                    },
                ],
            };
            meta.height_scale_m = 260.0;
            meta.sea_level_m = 0.0;
            (
                pipeline,
                Some(erosion_preset("dunes", s)?),
                Some(ThermalParams {
                    talus_angle_deg: 28.0,
                    iterations: 60,
                    rate: 0.55,
                }),
                Some(s.wrapping_add(301)),
            )
        }
        other => {
            return Err(TerraneError::Invalid(format!(
                "unknown preset '{other}' (choose {})",
                PRESET_NAMES.join(", ")
            )))
        }
    };
    let mut pipeline = pipeline;
    if let Some(s) = seed {
        pipeline.generator.set_seed(s);
        for op in &mut pipeline.operations {
            let layer = match op {
                Op::Add { layer, .. }
                | Op::Multiply { layer, .. }
                | Op::Blend { layer, .. }
                | Op::Min { layer }
                | Op::Max { layer } => layer,
                _ => continue,
            };
            if let Operand::Generator { generator } = layer {
                generator.set_seed(s);
            }
        }
    }
    let thermal = thermal.map(|mut t| {
        let _ = thermal_seed;
        t.rate = t.rate.clamp(0.0, 1.0);
        t
    });
    Ok(Preset {
        name: match name.to_ascii_lowercase().as_str() {
            "alpine" => "alpine",
            "island" => "island",
            "canyon" => "canyon",
            "badlands" => "badlands",
            "dunes" => "dunes",
            _ => "custom",
        },
        description: match name.to_ascii_lowercase().as_str() {
            "alpine" => "Warped fBm and ridged ranges with eroded valleys and snowy peaks",
            "island" => "Radial island with warped coasts, beaches, rivers and a sea",
            "canyon" => "Ridged plateau cut by deep rivers and terraced rock",
            "badlands" => "Terraced, strongly eroded hills with sharp gullies",
            "dunes" => "Soft billow dunes shaped by wind gradient",
            _ => "Custom terrain",
        },
        pipeline,
        erosion,
        thermal,
        meta,
    })
}

/// Build and run a preset end to end (pipeline, hydraulic erosion, thermal).
pub fn run_preset(
    name: &str,
    width: usize,
    height: usize,
    seed: Option<u64>,
) -> Result<Heightfield> {
    let p = preset(name, seed)?;
    let mut hf = p.pipeline.run(width, height, p.meta)?;
    if let Some(er) = &p.erosion {
        crate::erosion::erode_hydraulic(&mut hf, er)?;
    }
    if let Some(th) = &p.thermal {
        let hardness =
            if name.eq_ignore_ascii_case("badlands") || name.eq_ignore_ascii_case("canyon") {
                Some(crate::erosion::strata_hardness(
                    &hf,
                    9,
                    hf.meta.seed.wrapping_add(41),
                )?)
            } else {
                None
            };
        crate::erosion::erode_thermal(&mut hf, th, hardness.as_deref())?;
    }
    Ok(hf)
}

/// All preset descriptions for listing.
pub fn list() -> Vec<Preset> {
    PRESET_NAMES
        .iter()
        .filter_map(|n| preset(n, None).ok())
        .collect()
}

/// Build a prompt-friendly scene preset used by offline keyword rules.
///
/// These presets reuse the same generators, operations and erosion code as
/// the terrain presets. Seeds are deterministic and can be overridden.
pub fn prompt_preset(name: &str, seed: Option<u64>) -> Result<Preset> {
    let s = seed.unwrap_or(7);
    let mut p = match name.to_ascii_lowercase().as_str() {
        "alpine-peaks" => {
            let mut p = preset("alpine", seed)?;
            p.name = "alpine-peaks";
            p.description = "High snowy peaks: warped fBm and ridged ranges with eroded valleys";
            p.meta.name = "alpine-peaks".to_string();
            p.meta.height_scale_m = 1500.0;
            p.meta.sea_level_m = 0.05 * p.meta.height_scale_m;
            p
        }
        "mountain-river" => {
            let mut p = preset("alpine", seed)?;
            p.name = "mountain-river";
            p.description = "Snowy mountain ridge with a broad eroded valley for a carved river";
            p.meta.name = "mountain-river".to_string();
            p.meta.height_scale_m = 1650.0;
            p.meta.sea_level_m = 0.04 * p.meta.height_scale_m;
            if let Some(er) = &mut p.erosion {
                er.droplets = 180_000;
                er.inertia = 0.08;
            }
            p
        }
        "desert-dunes" => {
            let mut p = preset("dunes", seed)?;
            p.name = "desert-dunes";
            p.description = "Wind-shaped desert dunes from billow noise and a directional gradient";
            p.meta.name = "desert-dunes".to_string();
            p.meta.height_scale_m = 320.0;
            p
        }
        "coastal-cliffs" => {
            let meta = Meta {
                name: "coastal-cliffs".to_string(),
                world_size_m: 4096.0,
                height_scale_m: 900.0,
                sea_level_m: 0.27 * 900.0,
                seed: s,
            };
            let island = Generator::Island(IslandParams {
                seed: s,
                frequency: 2.2,
                octaves: 8,
                lacunarity: 2.0,
                gain: 0.52,
                warp: 0.08,
                mask: IslandMask::Radial {
                    edge: 0.64,
                    falloff: 1.65,
                },
                offset: 0.0,
            });
            let cliffs = warp(ridged(s.wrapping_add(41), 3.0, 7), s, 0.07);
            let pipeline = Pipeline {
                generator: warp(island, s.wrapping_add(5), 0.05),
                operations: vec![
                    Op::Blend {
                        layer: gen_layer(cliffs),
                        amount: 0.22,
                    },
                    Op::Curve {
                        points: vec![
                            [0.0, 0.0],
                            [0.28, 0.16],
                            [0.5, 0.46],
                            [0.78, 0.84],
                            [1.0, 1.0],
                        ],
                    },
                    Op::AutoLevel {
                        low_percentile: 0.2,
                        high_percentile: 99.8,
                    },
                ],
            };
            let mut erosion = erosion_preset("island", s)?;
            erosion.droplets = 180_000;
            Preset {
                name: "coastal-cliffs",
                description: "Steep coastal cliffs and a sandy beach around a sea-edged island",
                pipeline,
                erosion: Some(erosion),
                thermal: Some(ThermalParams {
                    talus_angle_deg: 35.0,
                    iterations: 22,
                    rate: 0.5,
                }),
                meta,
            }
        }
        "rolling-road" => {
            let base = warp(fbm(s, 1.7, 7, 0.0), s, 0.07);
            let hills = warp(ridged(s.wrapping_add(17), 2.0, 5), s, 0.05);
            let pipeline = Pipeline {
                generator: base,
                operations: vec![
                    Op::Blend {
                        layer: gen_layer(hills),
                        amount: 0.22,
                    },
                    Op::Curve {
                        points: vec![
                            [0.0, 0.02],
                            [0.32, 0.22],
                            [0.62, 0.58],
                            [0.86, 0.88],
                            [1.0, 1.0],
                        ],
                    },
                    Op::AutoLevel {
                        low_percentile: 0.5,
                        high_percentile: 99.5,
                    },
                ],
            };
            let mut erosion = erosion_preset("island", s)?;
            erosion.droplets = 120_000;
            Preset {
                name: "rolling-road",
                description: "Gentle rolling hills and a broad pass for a carved road",
                pipeline,
                erosion: Some(erosion),
                thermal: Some(ThermalParams {
                    talus_angle_deg: 31.0,
                    iterations: 20,
                    rate: 0.5,
                }),
                meta: Meta {
                    name: "rolling-road".to_string(),
                    world_size_m: 4096.0,
                    height_scale_m: 430.0,
                    sea_level_m: 0.0,
                    seed: s,
                },
            }
        }
        "volcanic-crater-lake" => {
            let island = Generator::Island(IslandParams {
                seed: s,
                frequency: 2.1,
                octaves: 7,
                lacunarity: 2.0,
                gain: 0.52,
                warp: 0.05,
                mask: IslandMask::Radial {
                    edge: 0.61,
                    falloff: 1.5,
                },
                offset: 0.0,
            });
            let rim = warp(ridged(s.wrapping_add(53), 2.7, 6), s, 0.05);
            let pipeline = Pipeline {
                generator: island,
                operations: vec![
                    Op::Invert,
                    Op::Blend {
                        layer: gen_layer(rim),
                        amount: 0.26,
                    },
                    Op::Curve {
                        points: vec![
                            [0.0, 0.03],
                            [0.3, 0.14],
                            [0.56, 0.34],
                            [0.8, 0.68],
                            [1.0, 0.96],
                        ],
                    },
                    Op::AutoLevel {
                        low_percentile: 0.3,
                        high_percentile: 99.7,
                    },
                ],
            };
            let mut erosion = erosion_preset("alpine", s)?;
            erosion.droplets = 140_000;
            erosion.inertia = 0.14;
            Preset {
                name: "volcanic-crater-lake",
                description: "Volcanic caldera rim around a deep crater lake",
                pipeline,
                erosion: Some(erosion),
                thermal: Some(ThermalParams {
                    talus_angle_deg: 33.0,
                    iterations: 24,
                    rate: 0.5,
                }),
                meta: Meta {
                    name: "volcanic-crater-lake".to_string(),
                    world_size_m: 4096.0,
                    height_scale_m: 950.0,
                    sea_level_m: 0.27 * 950.0,
                    seed: s,
                },
            }
        }
        "rolling-hills" => {
            let base = warp(fbm(s, 1.9, 7, 0.0), s, 0.08);
            let streets = warp(ridged(s.wrapping_add(23), 2.3, 5), s, 0.05);
            let pipeline = Pipeline {
                generator: base,
                operations: vec![
                    Op::Blend {
                        layer: gen_layer(streets),
                        amount: 0.18,
                    },
                    Op::Curve {
                        points: vec![
                            [0.0, 0.02],
                            [0.35, 0.24],
                            [0.64, 0.58],
                            [0.85, 0.86],
                            [1.0, 1.0],
                        ],
                    },
                    Op::AutoLevel {
                        low_percentile: 0.5,
                        high_percentile: 99.5,
                    },
                ],
            };
            let mut erosion = erosion_preset("island", s)?;
            erosion.droplets = 140_000;
            Preset {
                name: "rolling-hills",
                description: "Soft rolling green hills with shallow eroded valleys",
                pipeline,
                erosion: Some(erosion),
                thermal: Some(ThermalParams {
                    talus_angle_deg: 31.0,
                    iterations: 18,
                    rate: 0.5,
                }),
                meta: Meta {
                    name: "rolling-hills".to_string(),
                    world_size_m: 4096.0,
                    height_scale_m: 480.0,
                    sea_level_m: 0.0,
                    seed: s,
                },
            }
        }
        "canyon" => {
            let mut p = preset("canyon", seed)?;
            p.name = "canyon";
            p.description = "Terraced canyon plateau cut by sharp gorges";
            p.meta.name = "canyon".to_string();
            p
        }
        other => {
            return Err(TerraneError::Invalid(format!(
                "unknown prompt preset '{other}' (choose {})",
                PROMPT_PRESET_NAMES.join(", ")
            )))
        }
    };
    p.meta.seed = s;
    Ok(p)
}

/// All prompt-friendly preset descriptions for listing.
pub fn list_prompt() -> Vec<Preset> {
    PROMPT_PRESET_NAMES
        .iter()
        .filter_map(|n| prompt_preset(n, None).ok())
        .collect()
}
