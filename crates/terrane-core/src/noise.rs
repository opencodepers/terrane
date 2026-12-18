//! Deterministic hash, gradient noise and fractal sums.
//!
//! The functions are pure and depend only on their arguments. That makes every
//! generator trivially parallel and bit-identical for any thread count.

/// SplitMix64 finalizer. Fast, stateless, good avalanche.
#[inline]
pub fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Hash two integer coordinates and a seed.
#[inline]
pub fn hash2(seed: u64, x: i32, y: i32) -> u64 {
    let a = (x as u32 as u64) << 32 | (y as u32 as u64);
    mix64(seed ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

/// Uniform float in `[0, 1)` from a seed, droplet index and stream id.
#[inline]
pub fn rand_f32(seed: u64, index: u64, stream: u64) -> f32 {
    let bits = mix64(
        seed ^ index.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ stream.wrapping_mul(0xD1B5_4A32_D192_ED03),
    );
    ((bits >> 40) as f32) / ((1u32 << 24) as f32)
}

const GRAD: [(f32, f32); 16] = [
    (1.0, 0.0),
    (0.923_879_5, 0.382_683_43),
    (0.707_106_77, 0.707_106_77),
    (0.382_683_43, 0.923_879_5),
    (0.0, 1.0),
    (-0.382_683_43, 0.923_879_5),
    (-0.707_106_77, 0.707_106_77),
    (-0.923_879_5, 0.382_683_43),
    (-1.0, 0.0),
    (-0.923_879_5, -0.382_683_43),
    (-0.707_106_77, -0.707_106_77),
    (-0.382_683_43, -0.923_879_5),
    (0.0, -1.0),
    (0.382_683_43, -0.923_879_5),
    (0.707_106_77, -0.707_106_77),
    (0.923_879_5, -0.382_683_43),
];

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn dot_grad(hash: u64, x: f32, y: f32) -> f32 {
    let (gx, gy) = GRAD[(hash & 15) as usize];
    gx * x + gy * y
}

/// 2D gradient (Perlin) noise in roughly `[-1, 1]`.
pub fn perlin2(x: f32, y: f32, seed: u64) -> f32 {
    let xi = x.floor();
    let yi = y.floor();
    let xf = x - xi;
    let yf = y - yi;
    let ix = xi as i32;
    let iy = yi as i32;
    let u = fade(xf);
    let v = fade(yf);

    let n00 = dot_grad(hash2(seed, ix, iy), xf, yf);
    let n10 = dot_grad(hash2(seed, ix + 1, iy), xf - 1.0, yf);
    let n01 = dot_grad(hash2(seed, ix, iy + 1), xf, yf - 1.0);
    let n11 = dot_grad(hash2(seed, ix + 1, iy + 1), xf - 1.0, yf - 1.0);

    let nx0 = n00 + u * (n10 - n00);
    let nx1 = n01 + u * (n11 - n01);
    (nx0 + v * (nx1 - nx0)) * std::f32::consts::SQRT_2
}

/// Fractal Brownian motion in roughly `[-1, 1]`.
pub fn fbm2(x: f32, y: f32, seed: u64, octaves: u32, lacunarity: f32, gain: f32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 1.0f32;
    let mut norm = 0.0f32;
    let mut freq = 1.0f32;
    for i in 0..octaves {
        let s = seed.wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        sum += amp * perlin2(x * freq + 13.7 * i as f32, y * freq - 7.3 * i as f32, s);
        norm += amp;
        amp *= gain;
        freq *= lacunarity;
    }
    if norm > 0.0 {
        (sum / norm).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Ridged multifractal in `[0, 1]`. Sharp ridges with weighted octaves.
pub fn ridged2(x: f32, y: f32, seed: u64, octaves: u32, lacunarity: f32, gain: f32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 1.0f32;
    let mut norm = 0.0f32;
    let mut freq = 1.0f32;
    let mut weight = 1.0f32;
    for i in 0..octaves {
        let s = seed.wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let n = perlin2(x * freq + 5.1 * i as f32, y * freq + 9.7 * i as f32, s);
        let ridge = 1.0 - n.abs();
        let mut signal = ridge * ridge * weight;
        signal *= amp;
        weight = (signal * 2.0).clamp(0.0, 1.0);
        sum += signal;
        norm += amp;
        amp *= gain;
        freq *= lacunarity;
    }
    if norm > 0.0 {
        (sum / norm).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Billow noise in `[0, 1]`: puffy lobes built from absolute gradient noise.
pub fn billow2(x: f32, y: f32, seed: u64, octaves: u32, lacunarity: f32, gain: f32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 1.0f32;
    let mut norm = 0.0f32;
    let mut freq = 1.0f32;
    for i in 0..octaves {
        let s = seed.wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let n = perlin2(x * freq - 4.3 * i as f32, y * freq + 2.9 * i as f32, s);
        sum += amp * n.abs();
        norm += amp;
        amp *= gain;
        freq *= lacunarity;
    }
    if norm > 0.0 {
        (sum / norm).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Smooth step between `edge0` and `edge1`.
#[inline]
pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() < 1e-12 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
