//! Procedural generators and heightfield operations.
//!
//! Every generator evaluates a pure function of `(u, v, seed)` per cell. That
//! gives full multi-core scaling with bit-identical results for any thread count.

use crate::heightfield::{Heightfield, Meta};
use crate::noise::{billow2, fbm2, ridged2, smoothstep};
use crate::{Result, TerraneError};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// Parameters for gradient fBm noise.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FbmParams {
    /// Noise seed.
    pub seed: u64,
    /// Base frequency in cycles across the terrain.
    pub frequency: f32,
    /// Number of octaves (1 to 24).
    pub octaves: u32,
    /// Frequency multiplier per octave.
    pub lacunarity: f32,
    /// Amplitude multiplier per octave.
    pub gain: f32,
    /// Constant offset added after normalization.
    pub offset: f32,
}

impl Default for FbmParams {
    fn default() -> Self {
        FbmParams {
            seed: 1,
            frequency: 3.0,
            octaves: 7,
            lacunarity: 2.0,
            gain: 0.5,
            offset: 0.0,
        }
    }
}

/// Parameters for ridged multifractal noise.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RidgedParams {
    /// Noise seed.
    pub seed: u64,
    /// Base frequency in cycles across the terrain.
    pub frequency: f32,
    /// Number of octaves (1 to 24).
    pub octaves: u32,
    /// Frequency multiplier per octave.
    pub lacunarity: f32,
    /// Amplitude multiplier per octave.
    pub gain: f32,
    /// Constant offset added after normalization.
    pub offset: f32,
}

impl Default for RidgedParams {
    fn default() -> Self {
        RidgedParams {
            seed: 1,
            frequency: 2.5,
            octaves: 7,
            lacunarity: 2.0,
            gain: 0.5,
            offset: 0.0,
        }
    }
}

/// Parameters for billow noise.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BillowParams {
    /// Noise seed.
    pub seed: u64,
    /// Base frequency in cycles across the terrain.
    pub frequency: f32,
    /// Number of octaves (1 to 24).
    pub octaves: u32,
    /// Frequency multiplier per octave.
    pub lacunarity: f32,
    /// Amplitude multiplier per octave.
    pub gain: f32,
    /// Constant offset added after normalization.
    pub offset: f32,
}

impl Default for BillowParams {
    fn default() -> Self {
        BillowParams {
            seed: 1,
            frequency: 3.0,
            octaves: 6,
            lacunarity: 2.0,
            gain: 0.5,
            offset: 0.0,
        }
    }
}

/// Parameters for domain-warped noise.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DomainWarpParams {
    /// Source generator evaluated at warped coordinates.
    pub source: Box<Generator>,
    /// Warp noise seed.
    pub seed: u64,
    /// Warp displacement in normalized terrain units.
    pub warp_strength: f32,
    /// Warp noise frequency.
    pub warp_frequency: f32,
    /// Warp noise octaves.
    pub warp_octaves: u32,
}

impl Default for DomainWarpParams {
    fn default() -> Self {
        DomainWarpParams {
            source: Box::new(Generator::Fbm(FbmParams::default())),
            seed: 1,
            warp_strength: 0.09,
            warp_frequency: 2.0,
            warp_octaves: 4,
        }
    }
}

/// Shape of the island or continent mask.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IslandMask {
    /// Circular falloff. `edge` is the coast radius (0 to 1, corners are 1).
    Radial {
        /// Coast radius where the mask reaches zero.
        edge: f32,
        /// Mask exponent; higher values give steeper coasts.
        falloff: f32,
    },
    /// Continents from low-frequency noise.
    Noise {
        /// Mask threshold (0 to 1).
        threshold: f32,
        /// Transition softness around the threshold.
        softness: f32,
    },
}

impl Default for IslandMask {
    fn default() -> Self {
        IslandMask::Radial {
            edge: 0.66,
            falloff: 1.25,
        }
    }
}

/// Parameters for a continent or island generator.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct IslandParams {
    /// Noise seed.
    pub seed: u64,
    /// Terrain detail frequency.
    pub frequency: f32,
    /// Detail octaves.
    pub octaves: u32,
    /// Frequency multiplier per octave.
    pub lacunarity: f32,
    /// Amplitude multiplier per octave.
    pub gain: f32,
    /// Warp strength in normalized units.
    pub warp: f32,
    /// Mask shape.
    pub mask: IslandMask,
    /// Water added to land heights after masking.
    pub offset: f32,
}

impl Default for IslandParams {
    fn default() -> Self {
        IslandParams {
            seed: 1,
            frequency: 2.6,
            octaves: 7,
            lacunarity: 2.0,
            gain: 0.5,
            warp: 0.08,
            mask: IslandMask::default(),
            offset: 0.0,
        }
    }
}

/// Parameters for terracing.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TerracesParams {
    /// Source generator.
    pub source: Box<Generator>,
    /// Number of terrace steps.
    pub steps: u32,
    /// Edge sharpness from 0 (smooth) to 1 (steep risers, flat treads).
    pub sharpness: f32,
    /// Height wobble that keeps terraces from looking like a contour map.
    pub wobble: f32,
    /// Seed for the wobble noise.
    pub seed: u64,
}

impl Default for TerracesParams {
    fn default() -> Self {
        TerracesParams {
            source: Box::new(Generator::Fbm(FbmParams::default())),
            steps: 12,
            sharpness: 0.6,
            wobble: 0.12,
            seed: 1,
        }
    }
}

/// Parameters for a directional gradient.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GradientParams {
    /// Direction in degrees; 0 points along +u, 90 along +v.
    pub angle_deg: f32,
    /// Value at the low end.
    pub start: f32,
    /// Value at the high end.
    pub end: f32,
    /// Power curve applied to the ramp.
    pub curve: f32,
}

impl Default for GradientParams {
    fn default() -> Self {
        GradientParams {
            angle_deg: 45.0,
            start: 0.0,
            end: 1.0,
            curve: 1.0,
        }
    }
}

/// A procedural heightfield generator.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Generator {
    /// Gradient fBm noise.
    Fbm(FbmParams),
    /// Ridged multifractal noise.
    Ridged(RidgedParams),
    /// Billow noise.
    Billow(BillowParams),
    /// Domain-warped source generator.
    DomainWarp(DomainWarpParams),
    /// Continent or island mask layered with noise.
    Island(IslandParams),
    /// Terraced source generator.
    Terraces(TerracesParams),
    /// Directional gradient.
    Gradient(GradientParams),
}

impl Default for Generator {
    fn default() -> Self {
        Generator::Fbm(FbmParams::default())
    }
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

impl Generator {
    /// Variant name used in CLI and JSON.
    pub fn kind(&self) -> &'static str {
        match self {
            Generator::Fbm(_) => "fbm",
            Generator::Ridged(_) => "ridged",
            Generator::Billow(_) => "billow",
            Generator::DomainWarp(_) => "domain_warp",
            Generator::Island(_) => "island",
            Generator::Terraces(_) => "terraces",
            Generator::Gradient(_) => "gradient",
        }
    }

    /// Validate all parameters.
    pub fn validate(&self) -> Result<()> {
        let check_frac = |seed: u64, frequency: f32, octaves: u32, lacunarity: f32, gain: f32| {
            let _ = seed;
            if !frequency.is_finite() || frequency <= 0.0 {
                return Err(TerraneError::Invalid(format!(
                    "frequency must be positive, got {frequency}"
                )));
            }
            if octaves == 0 || octaves > 24 {
                return Err(TerraneError::Invalid(format!(
                    "octaves must be between 1 and 24, got {octaves}"
                )));
            }
            if !lacunarity.is_finite() || lacunarity <= 1.0 {
                return Err(TerraneError::Invalid(format!(
                    "lacunarity must be greater than 1, got {lacunarity}"
                )));
            }
            if !gain.is_finite() || !(0.0..=1.0).contains(&gain) {
                return Err(TerraneError::Invalid(format!(
                    "gain must be between 0 and 1, got {gain}"
                )));
            }
            Ok(())
        };
        match self {
            Generator::Fbm(p) => {
                check_frac(p.seed, p.frequency, p.octaves, p.lacunarity, p.gain)?;
                if !p.offset.is_finite() {
                    return Err(TerraneError::Invalid("offset must be finite".to_string()));
                }
            }
            Generator::Ridged(p) => {
                check_frac(p.seed, p.frequency, p.octaves, p.lacunarity, p.gain)?;
                if !p.offset.is_finite() {
                    return Err(TerraneError::Invalid("offset must be finite".to_string()));
                }
            }
            Generator::Billow(p) => {
                check_frac(p.seed, p.frequency, p.octaves, p.lacunarity, p.gain)?;
                if !p.offset.is_finite() {
                    return Err(TerraneError::Invalid("offset must be finite".to_string()));
                }
            }
            Generator::DomainWarp(p) => {
                p.source.validate()?;
                if !p.warp_strength.is_finite() || p.warp_strength < 0.0 {
                    return Err(TerraneError::Invalid(format!(
                        "warp_strength must be zero or positive, got {}",
                        p.warp_strength
                    )));
                }
                if !p.warp_frequency.is_finite() || p.warp_frequency <= 0.0 {
                    return Err(TerraneError::Invalid(format!(
                        "warp_frequency must be positive, got {}",
                        p.warp_frequency
                    )));
                }
                if p.warp_octaves == 0 || p.warp_octaves > 12 {
                    return Err(TerraneError::Invalid(format!(
                        "warp_octaves must be between 1 and 12, got {}",
                        p.warp_octaves
                    )));
                }
            }
            Generator::Island(p) => {
                check_frac(p.seed, p.frequency, p.octaves, p.lacunarity, p.gain)?;
                if !p.warp.is_finite() || p.warp < 0.0 {
                    return Err(TerraneError::Invalid(format!(
                        "warp must be zero or positive, got {}",
                        p.warp
                    )));
                }
                match &p.mask {
                    IslandMask::Radial { edge, falloff } => {
                        if !edge.is_finite() || *edge <= 0.0 || *edge > 1.5 {
                            return Err(TerraneError::Invalid(format!(
                                "island edge must be in (0, 1.5], got {edge}"
                            )));
                        }
                        if !falloff.is_finite() || *falloff <= 0.0 {
                            return Err(TerraneError::Invalid(format!(
                                "island falloff must be positive, got {falloff}"
                            )));
                        }
                    }
                    IslandMask::Noise {
                        threshold,
                        softness,
                    } => {
                        if !threshold.is_finite() || !(0.0..=1.0).contains(threshold) {
                            return Err(TerraneError::Invalid(format!(
                                "noise mask threshold must be between 0 and 1, got {threshold}"
                            )));
                        }
                        if !softness.is_finite() || *softness <= 0.0 {
                            return Err(TerraneError::Invalid(format!(
                                "noise mask softness must be positive, got {softness}"
                            )));
                        }
                    }
                }
            }
            Generator::Terraces(p) => {
                p.source.validate()?;
                if p.steps == 0 || p.steps > 512 {
                    return Err(TerraneError::Invalid(format!(
                        "terrace steps must be between 1 and 512, got {}",
                        p.steps
                    )));
                }
                if !p.sharpness.is_finite() || !(0.0..=1.0).contains(&p.sharpness) {
                    return Err(TerraneError::Invalid(format!(
                        "terrace sharpness must be between 0 and 1, got {}",
                        p.sharpness
                    )));
                }
                if !p.wobble.is_finite() || p.wobble < 0.0 {
                    return Err(TerraneError::Invalid(format!(
                        "terrace wobble must be zero or positive, got {}",
                        p.wobble
                    )));
                }
            }
            Generator::Gradient(p) => {
                if !p.angle_deg.is_finite() {
                    return Err(TerraneError::Invalid(
                        "gradient angle must be finite".to_string(),
                    ));
                }
                if !p.start.is_finite() || !p.end.is_finite() {
                    return Err(TerraneError::Invalid(
                        "gradient start and end must be finite".to_string(),
                    ));
                }
                if !p.curve.is_finite() || p.curve <= 0.0 {
                    return Err(TerraneError::Invalid(format!(
                        "gradient curve must be positive, got {}",
                        p.curve
                    )));
                }
            }
        }
        Ok(())
    }

    /// Apply a base seed to this generator and all nested generators.
    pub fn set_seed(&mut self, seed: u64) {
        match self {
            Generator::Fbm(p) => p.seed = seed,
            Generator::Ridged(p) => p.seed = seed,
            Generator::Billow(p) => p.seed = seed,
            Generator::DomainWarp(p) => {
                p.seed = seed;
                p.source.set_seed(seed.wrapping_add(0x51A7));
            }
            Generator::Island(p) => p.seed = seed,
            Generator::Terraces(p) => {
                p.seed = seed.wrapping_add(0x7E22);
                p.source.set_seed(seed);
            }
            Generator::Gradient(_) => {}
        }
    }

    /// Evaluate the generator at normalized coordinates `(u, v)`.
    ///
    /// `aspect_y` is `height / width` so features stay round on non-square grids.
    pub fn eval(&self, u: f32, v: f32, aspect_y: f32) -> f32 {
        let y = v * aspect_y;
        match self {
            Generator::Fbm(p) => {
                let n = fbm2(
                    u * p.frequency + 17.3,
                    y * p.frequency + 9.1,
                    p.seed,
                    p.octaves,
                    p.lacunarity,
                    p.gain,
                );
                clamp01(0.5 + 0.5 * n + p.offset)
            }
            Generator::Ridged(p) => {
                let n = ridged2(
                    u * p.frequency + 11.7,
                    y * p.frequency + 3.9,
                    p.seed,
                    p.octaves,
                    p.lacunarity,
                    p.gain,
                );
                clamp01(n + p.offset)
            }
            Generator::Billow(p) => {
                let n = billow2(
                    u * p.frequency + 7.7,
                    y * p.frequency + 5.3,
                    p.seed,
                    p.octaves,
                    p.lacunarity,
                    p.gain,
                );
                clamp01(n + p.offset)
            }
            Generator::DomainWarp(p) => {
                let wx = fbm2(
                    u * p.warp_frequency + 3.7,
                    y * p.warp_frequency + 1.3,
                    p.seed ^ 0xA5A5_5A5A,
                    p.warp_octaves,
                    2.0,
                    0.5,
                );
                let wy = fbm2(
                    u * p.warp_frequency + 8.1,
                    y * p.warp_frequency + 6.4,
                    p.seed ^ 0x5A5A_A5A5,
                    p.warp_octaves,
                    2.0,
                    0.5,
                );
                let u2 = u + wx * p.warp_strength;
                let v2 = v + wy * p.warp_strength;
                p.source.eval(u2, v2, aspect_y)
            }
            Generator::Island(p) => {
                let wx = fbm2(
                    u * 2.0 + 1.7,
                    y * 2.0 + 4.2,
                    p.seed ^ 0x1357_9BDF,
                    4,
                    2.0,
                    0.5,
                );
                let wy = fbm2(
                    u * 2.0 + 6.3,
                    y * 2.0 + 2.8,
                    p.seed ^ 0x2468_ACE0,
                    4,
                    2.0,
                    0.5,
                );
                let u2 = u + wx * p.warp;
                let v2 = v + wy * p.warp;
                let y2 = v2 * aspect_y;
                let base = clamp01(
                    0.5 + 0.5
                        * fbm2(
                            u2 * p.frequency + 4.1,
                            y2 * p.frequency + 2.2,
                            p.seed,
                            p.octaves,
                            p.lacunarity,
                            p.gain,
                        ),
                );
                let ridge = ridged2(
                    u2 * p.frequency * 1.35 + 9.4,
                    y2 * p.frequency * 1.35 + 7.6,
                    p.seed.wrapping_add(0x77),
                    p.octaves.clamp(2, 10),
                    p.lacunarity,
                    p.gain,
                );
                let detail = 0.58 * base + 0.42 * ridge;
                let mask = match &p.mask {
                    IslandMask::Radial { edge, falloff } => {
                        let dx = 2.0 * u - 1.0;
                        let dy = 2.0 * v - 1.0;
                        let r = ((dx * dx + dy * dy) * 0.5).sqrt();
                        let m = 1.0 - smoothstep(*edge - 0.42, *edge, r);
                        m.powf(*falloff)
                    }
                    IslandMask::Noise {
                        threshold,
                        softness,
                    } => {
                        let n = 0.5
                            + 0.5
                                * fbm2(
                                    u * 1.5 + 12.3,
                                    y * 1.5 + 4.9,
                                    p.seed.wrapping_add(0x99),
                                    5,
                                    2.0,
                                    0.5,
                                );
                        smoothstep(*threshold - *softness, *threshold + *softness, n)
                    }
                };
                clamp01(mask * (0.1 + 0.9 * detail) + p.offset)
            }
            Generator::Terraces(p) => {
                let base = p.source.eval(u, v, aspect_y);
                let wob = if p.wobble > 0.0 {
                    fbm2(u * 5.0 + 2.1, y * 5.0 + 7.7, p.seed, 3, 2.0, 0.5)
                        * (p.wobble / p.steps as f32)
                } else {
                    0.0
                };
                let t = clamp01(base + wob);
                let q = t * p.steps as f32;
                let f = q.floor();
                let frac = q - f;
                let k = (1.0 - 0.9 * p.sharpness).clamp(0.05, 1.0);
                let curved = smoothstep(0.5 - 0.5 * k, 0.5 + 0.5 * k, frac);
                clamp01((f + curved) / p.steps as f32)
            }
            Generator::Gradient(p) => {
                let a = p.angle_deg.to_radians();
                let t = (0.5 + (u - 0.5) * a.cos() + (v - 0.5) * a.sin()).clamp(0.0, 1.0);
                let t = if (p.curve - 1.0).abs() < 1e-6 {
                    t
                } else {
                    t.powf(p.curve)
                };
                p.start + (p.end - p.start) * t
            }
        }
    }

    /// Generate a heightfield of `width` x `height` samples.
    pub fn generate(&self, width: usize, height: usize, meta: Meta) -> Result<Heightfield> {
        self.validate()?;
        Heightfield::validate_size(width, height)?;
        meta.validate()?;
        let aspect_y = height as f32 / width as f32;
        let mut data = vec![0.0f32; width * height];
        data.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
            let v = if height > 1 {
                y as f32 / (height - 1) as f32
            } else {
                0.5
            };
            for (x, cell) in row.iter_mut().enumerate() {
                let u = if width > 1 {
                    x as f32 / (width - 1) as f32
                } else {
                    0.5
                };
                *cell = self.eval(u, v, aspect_y);
            }
        });
        Heightfield::from_data(width, height, data, meta)
    }
}

/// Second operand for a heightfield operation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operand {
    /// A constant value everywhere.
    Constant {
        /// The constant.
        value: f32,
    },
    /// A freshly generated layer with the same grid size.
    Generator {
        /// Generator for the layer.
        generator: Generator,
    },
}

impl Operand {
    /// Evaluate the operand into a full grid.
    pub fn field(&self, width: usize, height: usize, _meta: &Meta) -> Result<Vec<f32>> {
        match self {
            Operand::Constant { value } => {
                if !value.is_finite() {
                    return Err(TerraneError::Invalid(
                        "constant operand must be finite".to_string(),
                    ));
                }
                Ok(vec![*value; width * height])
            }
            Operand::Generator { generator } => {
                generator.validate()?;
                let aspect_y = height as f32 / width as f32;
                let mut data = vec![0.0f32; width * height];
                data.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
                    let v = if height > 1 {
                        y as f32 / (height - 1) as f32
                    } else {
                        0.5
                    };
                    for (x, cell) in row.iter_mut().enumerate() {
                        let u = if width > 1 {
                            x as f32 / (width - 1) as f32
                        } else {
                            0.5
                        };
                        *cell = generator.eval(u, v, aspect_y);
                    }
                });
                Ok(data)
            }
        }
    }
}

/// A heightfield operation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// Add a layer scaled by `scale`.
    Add {
        /// Layer to add.
        layer: Operand,
        /// Multiplier applied to the layer.
        scale: f32,
    },
    /// Multiply by a layer scaled by `scale`.
    Multiply {
        /// Layer to multiply by.
        layer: Operand,
        /// Multiplier applied to the layer before multiplying.
        scale: f32,
    },
    /// Linear blend toward a layer.
    Blend {
        /// Layer to blend toward.
        layer: Operand,
        /// Blend amount, 0 keeps the input, 1 takes the layer.
        amount: f32,
    },
    /// Element-wise minimum with a layer.
    Min {
        /// Layer to compare with.
        layer: Operand,
    },
    /// Element-wise maximum with a layer.
    Max {
        /// Layer to compare with.
        layer: Operand,
    },
    /// Clamp heights into `[min, max]`.
    Clamp {
        /// Lower bound.
        min: f32,
        /// Upper bound.
        max: f32,
    },
    /// Smooth curve through control points.
    Curve {
        /// Control points `[x, y]`, sorted by x, at least two.
        points: Vec<[f32; 2]>,
    },
    /// Levels: input range, gamma and output range.
    Levels {
        /// Input black point.
        in_low: f32,
        /// Input white point.
        in_high: f32,
        /// Gamma exponent (1 is linear).
        gamma: f32,
        /// Output black point.
        out_low: f32,
        /// Output white point.
        out_high: f32,
    },
    /// Invert heights around 0.5 within `[0, 1]`.
    Invert,
    /// Stretch the height range to `[0, 1]` using percentiles.
    #[serde(alias = "autolevel")]
    AutoLevel {
        /// Low percentile (0 to 100).
        low_percentile: f32,
        /// High percentile (0 to 100).
        high_percentile: f32,
    },
}

impl Op {
    /// Validate parameters that do not depend on the grid.
    pub fn validate(&self) -> Result<()> {
        match self {
            Op::Add { layer, scale } | Op::Multiply { layer, scale } => {
                if !scale.is_finite() {
                    return Err(TerraneError::Invalid("scale must be finite".to_string()));
                }
                validate_operand(layer)
            }
            Op::Blend { layer, amount } => {
                if !amount.is_finite() {
                    return Err(TerraneError::Invalid("amount must be finite".to_string()));
                }
                validate_operand(layer)
            }
            Op::Min { layer } | Op::Max { layer } => validate_operand(layer),
            Op::Clamp { min, max } => {
                if !min.is_finite() || !max.is_finite() {
                    return Err(TerraneError::Invalid(
                        "clamp bounds must be finite".to_string(),
                    ));
                }
                if min > max {
                    return Err(TerraneError::Invalid(format!(
                        "clamp min ({min}) is greater than max ({max})"
                    )));
                }
                Ok(())
            }
            Op::Curve { points } => {
                if points.len() < 2 {
                    return Err(TerraneError::Invalid(
                        "curve needs at least two control points".to_string(),
                    ));
                }
                for (i, p) in points.iter().enumerate() {
                    if !p[0].is_finite() || !p[1].is_finite() {
                        return Err(TerraneError::Invalid(format!(
                            "curve point {i} is not finite"
                        )));
                    }
                    if i > 0 && p[0] <= points[i - 1][0] {
                        return Err(TerraneError::Invalid(
                            "curve control points must have strictly increasing x".to_string(),
                        ));
                    }
                }
                Ok(())
            }
            Op::Levels {
                in_low,
                in_high,
                gamma,
                out_low,
                out_high,
            } => {
                if [in_low, in_high, gamma, out_low, out_high]
                    .iter()
                    .any(|v| !v.is_finite())
                {
                    return Err(TerraneError::Invalid(
                        "levels values must be finite".to_string(),
                    ));
                }
                if in_low >= in_high {
                    return Err(TerraneError::Invalid(format!(
                        "levels in_low ({in_low}) must be less than in_high ({in_high})"
                    )));
                }
                if *gamma <= 0.0 {
                    return Err(TerraneError::Invalid(format!(
                        "levels gamma must be positive, got {gamma}"
                    )));
                }
                Ok(())
            }
            Op::Invert => Ok(()),
            Op::AutoLevel {
                low_percentile,
                high_percentile,
            } => {
                if !low_percentile.is_finite()
                    || !high_percentile.is_finite()
                    || *low_percentile < 0.0
                    || *high_percentile > 100.0
                    || low_percentile >= high_percentile
                {
                    return Err(TerraneError::Invalid(format!(
                        "autolevel percentiles must satisfy 0 <= low < high <= 100, got {low_percentile} and {high_percentile}"
                    )));
                }
                Ok(())
            }
        }
    }
}

fn validate_operand(layer: &Operand) -> Result<()> {
    match layer {
        Operand::Constant { value } => {
            if !value.is_finite() {
                Err(TerraneError::Invalid(
                    "constant operand must be finite".to_string(),
                ))
            } else {
                Ok(())
            }
        }
        Operand::Generator { generator } => generator.validate(),
    }
}

/// Apply curve interpolation at `x`.
fn eval_curve(points: &[[f32; 2]], x: f32) -> f32 {
    if x <= points[0][0] {
        return points[0][1];
    }
    let last = points[points.len() - 1];
    if x >= last[0] {
        return last[1];
    }
    for seg in points.windows(2) {
        let (x0, y0) = (seg[0][0], seg[0][1]);
        let (x1, y1) = (seg[1][0], seg[1][1]);
        if x <= x1 {
            let t = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0);
            let s = t * t * (3.0 - 2.0 * t);
            return y0 + (y1 - y0) * s;
        }
    }
    last[1]
}

fn percentile_sorted(sorted: &[f32], pct: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let t = (pct / 100.0).clamp(0.0, 1.0) * (sorted.len() - 1) as f32;
    let lo = t.floor() as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    let f = t - lo as f32;
    sorted[lo] + (sorted[hi] - sorted[lo]) * f
}

/// Optional input overrides for one operation, used by node graphs.
///
/// Connected heightfield layers replace the op's built-in [`Operand`]; scalar
/// and mask overrides replace the numeric fields of the matching ops. When an
/// override is `None` the value stored in the [`Op`] is used, so a plain
/// pipeline and a node graph with the same parameters give identical results.
#[derive(Clone, Copy, Debug, Default)]
pub struct OpInputs<'a> {
    /// Heightfield layer connected to the `layer` port.
    pub layer: Option<&'a [f32]>,
    /// Scalar connected to the `scale` port.
    pub scale: Option<f32>,
    /// Mask value connected to the `amount` port.
    pub amount: Option<f32>,
    /// Mask value connected to the `min` port.
    pub clamp_min: Option<f32>,
    /// Mask value connected to the `max` port.
    pub clamp_max: Option<f32>,
    /// Grid mask connected to the `mask` port; blends the result from the
    /// original heightfield (0 keeps the input, 1 takes the operation result).
    pub mask: Option<&'a [f32]>,
}

/// Apply one operation to a heightfield with optional port overrides.
pub fn apply_op(hf: &mut Heightfield, op: &Op, inputs: &OpInputs<'_>) -> Result<()> {
    op.validate()?;
    let cells = hf.cells();
    if let Some(layer) = inputs.layer {
        if layer.len() != cells {
            return Err(TerraneError::Invalid(format!(
                "connected layer has {} values, expected {cells}",
                layer.len()
            )));
        }
        if layer.iter().any(|v| !v.is_finite()) {
            return Err(TerraneError::Invalid(
                "connected layer contains non-finite values".to_string(),
            ));
        }
    }
    for (name, value) in [
        ("scale", inputs.scale),
        ("amount", inputs.amount),
        ("min", inputs.clamp_min),
        ("max", inputs.clamp_max),
    ] {
        if let Some(v) = value {
            if !v.is_finite() {
                return Err(TerraneError::Invalid(format!(
                    "connected '{name}' value must be finite, got {v}"
                )));
            }
        }
    }
    if let (Some(lo), Some(hi)) = (inputs.clamp_min, inputs.clamp_max) {
        if lo > hi {
            return Err(TerraneError::Invalid(format!(
                "connected clamp min ({lo}) is greater than max ({hi})"
            )));
        }
    }
    if let Some(mask) = inputs.mask {
        if mask.len() != cells {
            return Err(TerraneError::Invalid(format!(
                "connected mask has {} values, expected {cells}",
                mask.len()
            )));
        }
        if let Some((i, v)) = mask.iter().enumerate().find(|(_, v)| !v.is_finite()) {
            return Err(TerraneError::Invalid(format!(
                "connected mask value at index {i} is not finite ({v})"
            )));
        }
    }
    let before = inputs.mask.map(|_| hf.data.clone());
    match op {
        Op::Add { layer, scale } => {
            let scale = inputs.scale.unwrap_or(*scale);
            let generated = if inputs.layer.is_none() {
                Some(layer.field(hf.width, hf.height, &hf.meta)?)
            } else {
                None
            };
            let field = inputs
                .layer
                .unwrap_or_else(|| generated.as_deref().unwrap());
            hf.data
                .par_iter_mut()
                .zip(field.par_iter())
                .for_each(|(h, l)| *h += l * scale);
        }
        Op::Multiply { layer, scale } => {
            let scale = inputs.scale.unwrap_or(*scale);
            let generated = if inputs.layer.is_none() {
                Some(layer.field(hf.width, hf.height, &hf.meta)?)
            } else {
                None
            };
            let field = inputs
                .layer
                .unwrap_or_else(|| generated.as_deref().unwrap());
            hf.data
                .par_iter_mut()
                .zip(field.par_iter())
                .for_each(|(h, l)| *h *= l * scale);
        }
        Op::Blend { layer, amount } => {
            let a = inputs.amount.unwrap_or(*amount).clamp(0.0, 1.0);
            let generated = if inputs.layer.is_none() {
                Some(layer.field(hf.width, hf.height, &hf.meta)?)
            } else {
                None
            };
            let field = inputs
                .layer
                .unwrap_or_else(|| generated.as_deref().unwrap());
            hf.data
                .par_iter_mut()
                .zip(field.par_iter())
                .for_each(|(h, l)| *h = *h * (1.0 - a) + l * a);
        }
        Op::Min { layer } => {
            let generated = if inputs.layer.is_none() {
                Some(layer.field(hf.width, hf.height, &hf.meta)?)
            } else {
                None
            };
            let field = inputs
                .layer
                .unwrap_or_else(|| generated.as_deref().unwrap());
            hf.data
                .par_iter_mut()
                .zip(field.par_iter())
                .for_each(|(h, l)| *h = h.min(*l));
        }
        Op::Max { layer } => {
            let generated = if inputs.layer.is_none() {
                Some(layer.field(hf.width, hf.height, &hf.meta)?)
            } else {
                None
            };
            let field = inputs
                .layer
                .unwrap_or_else(|| generated.as_deref().unwrap());
            hf.data
                .par_iter_mut()
                .zip(field.par_iter())
                .for_each(|(h, l)| *h = h.max(*l));
        }
        Op::Clamp { min, max } => {
            let min = inputs.clamp_min.unwrap_or(*min);
            let max = inputs.clamp_max.unwrap_or(*max);
            if min > max {
                return Err(TerraneError::Invalid(format!(
                    "clamp min ({min}) is greater than max ({max})"
                )));
            }
            hf.data.par_iter_mut().for_each(|h| *h = h.clamp(min, max));
        }
        Op::Curve { points } => {
            let pts = points.clone();
            hf.data
                .par_iter_mut()
                .for_each(|h| *h = eval_curve(&pts, *h));
        }
        Op::Levels {
            in_low,
            in_high,
            gamma,
            out_low,
            out_high,
        } => {
            let span = in_high - in_low;
            hf.data.par_iter_mut().for_each(|h| {
                let t = ((*h - in_low) / span).clamp(0.0, 1.0);
                let t = t.powf(*gamma);
                *h = out_low + (out_high - out_low) * t;
            });
        }
        Op::Invert => {
            hf.data
                .par_iter_mut()
                .for_each(|h| *h = 1.0 - h.clamp(0.0, 1.0));
        }
        Op::AutoLevel {
            low_percentile,
            high_percentile,
        } => {
            let mut sorted = hf.data.clone();
            sorted.sort_unstable_by(f32::total_cmp);
            let lo = percentile_sorted(&sorted, *low_percentile);
            let hi = percentile_sorted(&sorted, *high_percentile);
            let span = hi - lo;
            if span > 1e-9 {
                hf.data.par_iter_mut().for_each(|h| {
                    *h = ((*h - lo) / span).clamp(0.0, 1.0);
                });
            }
        }
    }
    if hf.data.len() != cells {
        return Err(TerraneError::Invalid(
            "internal error: grid size changed during operations".to_string(),
        ));
    }
    if let (Some(before), Some(mask)) = (before, inputs.mask) {
        hf.data
            .par_iter_mut()
            .zip(before.par_iter())
            .zip(mask.par_iter())
            .for_each(|((h, b), m)| {
                let m = m.clamp(0.0, 1.0);
                *h = *b + (*h - *b) * m;
            });
    }
    Ok(())
}

/// Apply a list of operations to a heightfield in order.
pub fn apply_ops(hf: &mut Heightfield, ops: &[Op]) -> Result<()> {
    for op in ops {
        apply_op(hf, op, &OpInputs::default())?;
    }
    Ok(())
}

/// A generator plus a list of operations.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pipeline {
    /// Base generator.
    pub generator: Generator,
    /// Operations applied in order.
    #[serde(default)]
    pub operations: Vec<Op>,
}

impl Pipeline {
    /// Validate the whole pipeline.
    pub fn validate(&self) -> Result<()> {
        self.generator.validate()?;
        for op in &self.operations {
            op.validate()?;
        }
        Ok(())
    }

    /// Run the pipeline, producing a heightfield with the given metadata.
    pub fn run(&self, width: usize, height: usize, meta: Meta) -> Result<Heightfield> {
        self.validate()?;
        let mut hf = self.generator.generate(width, height, meta)?;
        apply_ops(&mut hf, &self.operations)?;
        Ok(hf)
    }

    /// Evaluate a rectangular tile of a larger world.
    ///
    /// Coordinates are global samples in a `total_w` by `total_h` world, so
    /// adjacent tiles meet without cracks. Generator layers and operations are
    /// evaluated at the same global normalized coordinates as a full-world
    /// run. Without `AutoLevel` the combined tiles are bit-identical to
    /// [`Pipeline::run`] on the full world. `AutoLevel` uses a deterministic
    /// global sample of at most 128x128 points for its percentiles, shared by
    /// every tile; tiles still match each other at the borders, but a single
    /// full-world run may stretch slightly differently.
    #[allow(clippy::too_many_arguments)]
    pub fn tiled_heightfield(
        &self,
        total_w: usize,
        total_h: usize,
        tile_x: usize,
        tile_y: usize,
        tile_w: usize,
        tile_h: usize,
        meta: Meta,
    ) -> Result<Heightfield> {
        self.validate()?;
        Heightfield::validate_size(total_w, total_h)?;
        Heightfield::validate_size(tile_w, tile_h)?;
        meta.validate()?;
        if tile_x + tile_w > total_w || tile_y + tile_h > total_h {
            return Err(TerraneError::Invalid(format!(
                "tile {tile_w}x{tile_h} at ({tile_x},{tile_y}) lies outside the {total_w}x{total_h} world"
            )));
        }
        let mut points = Vec::with_capacity(tile_w * tile_h);
        for y in tile_y..tile_y + tile_h {
            for x in tile_x..tile_x + tile_w {
                points.push((x, y));
            }
        }
        let mut cache: Vec<Option<(f32, f32)>> = vec![None; self.operations.len()];
        let values =
            self.eval_global_points(total_w, total_h, &points, self.operations.len(), &mut cache)?;
        Heightfield::from_data(tile_w, tile_h, values, meta)
    }

    /// Evaluate the pipeline up to `upto` operations at global sample indices.
    fn eval_global_points(
        &self,
        total_w: usize,
        total_h: usize,
        points: &[(usize, usize)],
        upto: usize,
        cache: &mut Vec<Option<(f32, f32)>>,
    ) -> Result<Vec<f32>> {
        let aspect_y = total_h as f32 / total_w as f32;
        let coord = |idx: usize, n: usize| -> f32 {
            if n > 1 {
                idx as f32 / (n - 1) as f32
            } else {
                0.5
            }
        };
        let eval_generator = |g: &Generator, pts: &[(usize, usize)]| -> Result<Vec<f32>> {
            g.validate()?;
            Ok(pts
                .iter()
                .map(|&(gx, gy)| g.eval(coord(gx, total_w), coord(gy, total_h), aspect_y))
                .collect())
        };
        let eval_operand = |op: &Operand, pts: &[(usize, usize)]| -> Result<Vec<f32>> {
            match op {
                Operand::Constant { value } => {
                    if !value.is_finite() {
                        return Err(TerraneError::Invalid(
                            "constant operand must be finite".to_string(),
                        ));
                    }
                    Ok(vec![*value; pts.len()])
                }
                Operand::Generator { generator } => eval_generator(generator, pts),
            }
        };
        let mut data = eval_generator(&self.generator, points)?;
        for (idx, op) in self.operations.iter().take(upto).enumerate() {
            op.validate()?;
            match op {
                Op::Add { layer, scale } => {
                    let field = eval_operand(layer, points)?;
                    for (h, l) in data.iter_mut().zip(field.iter()) {
                        *h += l * scale;
                    }
                }
                Op::Multiply { layer, scale } => {
                    let field = eval_operand(layer, points)?;
                    for (h, l) in data.iter_mut().zip(field.iter()) {
                        *h *= l * scale;
                    }
                }
                Op::Blend { layer, amount } => {
                    let a = amount.clamp(0.0, 1.0);
                    let field = eval_operand(layer, points)?;
                    for (h, l) in data.iter_mut().zip(field.iter()) {
                        *h = *h * (1.0 - a) + l * a;
                    }
                }
                Op::Min { layer } => {
                    let field = eval_operand(layer, points)?;
                    for (h, l) in data.iter_mut().zip(field.iter()) {
                        *h = h.min(*l);
                    }
                }
                Op::Max { layer } => {
                    let field = eval_operand(layer, points)?;
                    for (h, l) in data.iter_mut().zip(field.iter()) {
                        *h = h.max(*l);
                    }
                }
                Op::Clamp { min, max } => {
                    if min > max {
                        return Err(TerraneError::Invalid(format!(
                            "clamp min ({min}) is greater than max ({max})"
                        )));
                    }
                    for h in data.iter_mut() {
                        *h = h.clamp(*min, *max);
                    }
                }
                Op::Curve { points: ctrl } => {
                    for h in data.iter_mut() {
                        *h = eval_curve(ctrl, *h);
                    }
                }
                Op::Levels {
                    in_low,
                    in_high,
                    gamma,
                    out_low,
                    out_high,
                } => {
                    let span = in_high - in_low;
                    for h in data.iter_mut() {
                        let t = ((*h - in_low) / span).clamp(0.0, 1.0);
                        let t = t.powf(*gamma);
                        *h = out_low + (out_high - out_low) * t;
                    }
                }
                Op::Invert => {
                    for h in data.iter_mut() {
                        *h = 1.0 - h.clamp(0.0, 1.0);
                    }
                }
                Op::AutoLevel {
                    low_percentile,
                    high_percentile,
                } => {
                    let (lo, hi) = match cache[idx] {
                        Some(v) => v,
                        None => {
                            let sw = total_w.min(128);
                            let sh = total_h.min(128);
                            let mut sample = Vec::with_capacity(sw * sh);
                            for sy in 0..sh {
                                let gy = if sh > 1 {
                                    sy * (total_h - 1) / (sh - 1)
                                } else {
                                    0
                                };
                                for sx in 0..sw {
                                    let gx = if sw > 1 {
                                        sx * (total_w - 1) / (sw - 1)
                                    } else {
                                        0
                                    };
                                    sample.push((gx, gy));
                                }
                            }
                            let mut vals =
                                self.eval_global_points(total_w, total_h, &sample, idx, cache)?;
                            vals.sort_unstable_by(f32::total_cmp);
                            let lo = percentile_sorted(&vals, *low_percentile);
                            let hi = percentile_sorted(&vals, *high_percentile);
                            cache[idx] = Some((lo, hi));
                            (lo, hi)
                        }
                    };
                    let span = hi - lo;
                    if span > 1e-9 {
                        for h in data.iter_mut() {
                            *h = ((*h - lo) / span).clamp(0.0, 1.0);
                        }
                    }
                }
            }
        }
        Ok(data)
    }
}

/// Generate a heightfield from a generator and operations.
pub fn generate(
    generator: &Generator,
    operations: &[Op],
    width: usize,
    height: usize,
    meta: Meta,
) -> Result<Heightfield> {
    Pipeline {
        generator: generator.clone(),
        operations: operations.to_vec(),
    }
    .run(width, height, meta)
}
