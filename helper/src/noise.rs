// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! Pure-Rust deterministic 3D gradient noise and fractal displacement generators.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RidgeMode {
    SmoothFbm = 0,
    Ridged = 1,
    Waves = 2,
}

impl RidgeMode {
    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::Ridged,
            2 => Self::Waves,
            _ => Self::SmoothFbm,
        }
    }
}

#[inline]
fn hash3(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = (x as u32)
        .wrapping_mul(0x27d4_eb2d)
        .wrapping_add((y as u32).wrapping_mul(0x1656_67b1))
        .wrapping_add((z as u32).wrapping_mul(0x9e37_79b9))
        .wrapping_add(seed.wrapping_mul(0x85eb_ca6b));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    h
}

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn grad3(hash: u32, x: f32, y: f32, z: f32) -> f32 {
    // 16-entry classic improved Perlin gradient selection
    match hash & 15 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x + z,
        5 => -x + z,
        6 => x - z,
        7 => -x - z,
        8 => y + z,
        9 => -y + z,
        10 => y - z,
        11 => -y - z,
        12 => x + y,
        13 => -x + y,
        14 => -y + z,
        _ => -y - z,
    }
}

/// Smooth deterministic 3D gradient noise returning roughly `[-1.0, 1.0]`.
#[inline]
pub fn noise3(x: f32, y: f32, z: f32, seed: u32) -> f32 {
    let xf = x.floor();
    let yf = y.floor();
    let zf = z.floor();

    let ix = xf as i32;
    let iy = yf as i32;
    let iz = zf as i32;

    let fx = x - xf;
    let fy = y - yf;
    let fz = z - zf;

    let u = fade(fx);
    let v = fade(fy);
    let w = fade(fz);

    let g000 = grad3(hash3(ix, iy, iz, seed), fx, fy, fz);
    let g100 = grad3(hash3(ix + 1, iy, iz, seed), fx - 1.0, fy, fz);
    let g010 = grad3(hash3(ix, iy + 1, iz, seed), fx, fy - 1.0, fz);
    let g110 = grad3(hash3(ix + 1, iy + 1, iz, seed), fx - 1.0, fy - 1.0, fz);

    let g001 = grad3(hash3(ix, iy, iz + 1, seed), fx, fy, fz - 1.0);
    let g101 = grad3(hash3(ix + 1, iy, iz + 1, seed), fx - 1.0, fy, fz - 1.0);
    let g011 = grad3(hash3(ix, iy + 1, iz + 1, seed), fx, fy - 1.0, fz - 1.0);
    let g111 = grad3(
        hash3(ix + 1, iy + 1, iz + 1, seed),
        fx - 1.0,
        fy - 1.0,
        fz - 1.0,
    );

    let x00 = lerp(g000, g100, u);
    let x10 = lerp(g010, g110, u);
    let x01 = lerp(g001, g101, u);
    let x11 = lerp(g011, g111, u);

    let y0 = lerp(x00, x10, v);
    let y1 = lerp(x01, x11, v);

    lerp(y0, y1, w)
}

#[inline]
fn seed_unit(seed: u32, idx: u32) -> f32 {
    let h = hash3(idx as i32, (idx as i32).wrapping_mul(31), 17, seed);
    (h & 0x00ff_ffff) as f32 / (0x0100_0000 as f32)
}

/// Evaluate fractal displacement height in roughly `[-1.0, 1.0]` (or `[0.0, ~1.2]` for ridged,
/// centered around `0.0` so mean terrain sits cleanly at `pos`).
#[inline]
pub fn sample_displacement(
    u: f32,
    v: f32,
    freq: f32,
    octaves: u32,
    evolution: f32,
    scroll_x: f32,
    scroll_y: f32,
    seed: u32,
    mode: RidgeMode,
) -> f32 {
    let oct = octaves.clamp(1, 6);
    let f = freq.max(0.01);
    let mut sx = (u + scroll_x) * f;
    let mut sy = (v + scroll_y) * f;
    let sz = evolution;

    match mode {
        RidgeMode::SmoothFbm => {
            let mut sum = 0.0f32;
            let mut amp = 0.5f32;
            let mut norm = 0.0f32;
            let mut oz = sz;
            for i in 0..oct {
                let n = noise3(sx, sy, oz, seed.wrapping_add(i.wrapping_mul(1013)));
                sum += n * amp;
                norm += amp;
                // Rotate domain each octave to reduce axis-aligned artifacts
                let nx = sx * 0.80 - sy * 0.60;
                let ny = sx * 0.60 + sy * 0.80;
                sx = nx * 2.03 + 11.7;
                sy = ny * 2.03 - 7.3;
                oz = oz * 1.15 + 3.1;
                amp *= 0.5;
            }
            if norm > 0.0 {
                sum / norm * 1.35
            } else {
                0.0
            }
        }
        RidgeMode::Ridged => {
            let mut sum = 0.0f32;
            let mut amp = 0.55f32;
            let mut weight = 1.0f32;
            let mut norm = 0.0f32;
            let mut oz = sz;
            for i in 0..oct {
                let n = noise3(sx, sy, oz, seed.wrapping_add(i.wrapping_mul(1997)));
                let mut sig = 1.0 - n.abs();
                sig = sig.max(0.0);
                sig *= sig;
                sig *= weight;
                weight = (sig * 1.85).clamp(0.1, 1.0);
                sum += sig * amp;
                norm += amp;
                let nx = sx * 0.78 + sy * 0.62;
                let ny = -sx * 0.62 + sy * 0.78;
                sx = nx * 2.08 + 5.9;
                sy = ny * 2.08 + 13.1;
                oz = oz * 1.12 - 2.7;
                amp *= 0.5;
            }
            let h = if norm > 0.0 { sum / norm } else { 0.0 };
            (h - 0.35) * 1.65
        }
        RidgeMode::Waves => {
            let tau = std::f32::consts::TAU;
            let px = (u + scroll_x) * f;
            let py = (v + scroll_y) * f;
            let warp = noise3(px * 0.45, py * 0.45, sz * 0.4, seed.wrapping_add(77)) * 0.65;
            let mut sum = 0.0f32;
            let mut norm = 0.0f32;
            let n_waves = (oct + 2).clamp(3, 8);
            for i in 0..n_waves {
                let angle = seed_unit(seed, i * 3) * tau + (i as f32) * 1.12;
                let (sa, ca) = angle.sin_cos();
                let wl = 1.0 + (i as f32) * 0.58 + seed_unit(seed, i * 3 + 1) * 0.35;
                let amp = 1.0 / (1.0 + (i as f32) * 0.65);
                let speed = (0.9 + (i as f32) * 0.35) * if i % 2 == 0 { 1.0 } else { -1.0 };
                let phase = seed_unit(seed, i * 3 + 2) * tau;
                let arg = (px * ca + py * sa) * wl * 2.4 + sz * speed * 1.8 + warp + phase;
                // Slightly peaked trochoidal-style wave profile
                let s = arg.sin();
                let crested = s + 0.22 * (s * s - 0.5);
                sum += crested * amp;
                norm += amp;
            }
            if norm > 0.0 {
                sum / norm * 0.95
            } else {
                0.0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_deterministic_and_finite() {
        let a = noise3(1.23, -4.56, 0.78, 42);
        let b = noise3(1.23, -4.56, 0.78, 42);
        let c = noise3(1.23, -4.56, 0.78, 43);
        assert_eq!(a.to_bits(), b.to_bits());
        assert_ne!(a.to_bits(), c.to_bits());
        assert!(a.is_finite() && a.abs() <= 1.5);
    }

    #[test]
    fn all_ridge_modes_finite_and_distinct() {
        let fbm = sample_displacement(0.17, -0.23, 2.6, 4, 0.5, 0.0, 0.0, 42, RidgeMode::SmoothFbm);
        let rid = sample_displacement(0.17, -0.23, 2.6, 4, 0.5, 0.0, 0.0, 42, RidgeMode::Ridged);
        let wav = sample_displacement(0.17, -0.23, 2.6, 4, 0.5, 0.0, 0.0, 42, RidgeMode::Waves);
        assert!(fbm.is_finite() && rid.is_finite() && wav.is_finite());
        assert!((fbm - rid).abs() > 1e-4);
        assert!((fbm - wav).abs() > 1e-4);
    }
}
