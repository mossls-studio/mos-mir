// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! Pure-Rust procedural 3D fractal mesh / terrain software renderer (Mir 3 replica).
//!
//! Strictly decoupled from EffectCraft protocol, serde, IO, and localization layers.
//! Uses deterministic horizontal-band-binned Z-buffered rasterization parallelized via
//! `std::thread::scope` with zero data races, zero lock contention during rasterization,
//! and zero `unsafe` code.

use crate::noise::{sample_displacement, RidgeMode};
use std::sync::Mutex;
use std::thread;

const BAND_H: usize = 16;
const Z_NEAR: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawMode {
    SmoothShaded = 0,
    LowPolyFlat = 1,
    Wireframe = 2,
    PointCloud = 3,
}

impl DrawMode {
    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::LowPolyFlat,
            2 => Self::Wireframe,
            3 => Self::PointCloud,
            _ => Self::SmoothShaded,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendMode {
    OverOriginal = 0,
    Replace = 1,
    Add = 2,
}

impl BlendMode {
    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::Replace,
            2 => Self::Add,
            _ => Self::OverOriginal,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Params {
    pub vertices_x: usize,
    pub vertices_y: usize,
    pub size_x: f32,
    pub size_y: f32,
    /// `pos_x`, `pos_y` are in buffer pixels (relative to `origin`); `pos_z` is world units.
    pub pos: [f32; 3],
    pub rot_x_deg: f32,
    pub rot_y_deg: f32,
    pub rot_z_deg: f32,
    pub bend_deg: f32,
    pub twist_deg: f32,

    pub fractal_amplitude: f32,
    pub fractal_frequency: f32,
    pub fractal_octaves: u32,
    pub ridge_mode: RidgeMode,
    pub evolution_speed: f32,
    pub evolution_offset: f32,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub seed: u32,

    pub draw_mode: DrawMode,
    pub wireframe_thickness: f32,
    pub front_color: [f32; 4],
    pub back_color: [f32; 4],
    pub use_layer_texture: bool,

    pub light_angle_deg: f32,
    pub light_elevation_deg: f32,
    pub specular: f32,
    pub roughness: f32,
    pub ambient: f32,

    pub fog_enable: bool,
    pub fog_near: f32,
    pub fog_far: f32,
    pub fog_color: [f32; 4],

    pub camera_fov_deg: f32,
    pub blend_mode: BlendMode,
    pub mix: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            vertices_x: 48,
            vertices_y: 48,
            size_x: 1500.0,
            size_y: 1050.0,
            pos: [960.0, 626.4, 0.0],
            rot_x_deg: -65.0,
            rot_y_deg: 0.0,
            rot_z_deg: 0.0,
            bend_deg: 0.0,
            twist_deg: 0.0,

            fractal_amplitude: 165.0,
            fractal_frequency: 2.6,
            fractal_octaves: 4,
            ridge_mode: RidgeMode::Ridged,
            evolution_speed: 0.35,
            evolution_offset: 0.0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            seed: 42,

            draw_mode: DrawMode::SmoothShaded,
            wireframe_thickness: 1.4,
            front_color: [0.20, 0.60, 0.92, 1.0],
            back_color: [0.16, 0.24, 0.42, 1.0],
            use_layer_texture: false,

            light_angle_deg: 130.0,
            light_elevation_deg: 38.0,
            specular: 55.0,
            roughness: 0.28,
            ambient: 18.0,

            fog_enable: true,
            fog_near: 750.0,
            fog_far: 1800.0,
            fog_color: [0.04, 0.08, 0.16, 1.0],

            camera_fov_deg: 50.0,
            blend_mode: BlendMode::OverOriginal,
            mix: 100.0,
        }
    }
}

pub fn padding(_p: &Params, _scale: f64) -> u32 {
    0
}

#[inline]
fn sanitize(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

#[inline]
fn sanitize_rgb(v: f32) -> f32 {
    if v.is_finite() {
        v.max(0.0)
    } else {
        0.0
    }
}

#[inline]
fn sanitize_alpha(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len_sq = dot3(v, v);
    if len_sq > 1e-12 && len_sq.is_finite() {
        let inv = 1.0 / len_sq.sqrt();
        [v[0] * inv, v[1] * inv, v[2] * inv]
    } else {
        [0.0, 0.0, -1.0]
    }
}

#[inline]
fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let d = e1 - e0;
    if d.abs() < 1e-6 {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / d).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Copy)]
struct Vert {
    /// Camera-space position in world units (+X right, +Y down, +Z away from camera).
    pos: [f32; 3],
    /// Camera-space unit normal.
    normal: [f32; 3],
    /// Mesh UV in `[0, 1]`.
    uv: [f32; 2],
}

#[inline]
fn lerp_vert(a: Vert, b: Vert, t: f32) -> Vert {
    Vert {
        pos: [
            lerp_f32(a.pos[0], b.pos[0], t),
            lerp_f32(a.pos[1], b.pos[1], t),
            lerp_f32(a.pos[2], b.pos[2], t),
        ],
        normal: normalize3([
            lerp_f32(a.normal[0], b.normal[0], t),
            lerp_f32(a.normal[1], b.normal[1], t),
            lerp_f32(a.normal[2], b.normal[2], t),
        ]),
        uv: [lerp_f32(a.uv[0], b.uv[0], t), lerp_f32(a.uv[1], b.uv[1], t)],
    }
}

/// Clip a triangle against `pos.z >= Z_NEAR` (Sutherland-Hodgman).
/// Writes 0, 3, or 6 vertices (0, 1, or 2 triangles) into `out`.
fn clip_triangle(v0: Vert, v1: Vert, v2: Vert, out: &mut [Vert; 6]) -> usize {
    let input = [v0, v1, v2];
    let mut poly = [v0; 4];
    let mut count = 0usize;

    for i in 0..3 {
        let cur = input[i];
        let prev = input[(i + 2) % 3];
        let cur_in = cur.pos[2] >= Z_NEAR;
        let prev_in = prev.pos[2] >= Z_NEAR;

        if cur_in != prev_in {
            let dz = cur.pos[2] - prev.pos[2];
            let t = if dz.abs() > 1e-6 {
                ((Z_NEAR - prev.pos[2]) / dz).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut iv = lerp_vert(prev, cur, t);
            iv.pos[2] = Z_NEAR;
            poly[count] = iv;
            count += 1;
        }
        if cur_in {
            poly[count] = cur;
            count += 1;
        }
    }

    match count {
        3 => {
            out[0] = poly[0];
            out[1] = poly[1];
            out[2] = poly[2];
            3
        }
        4 => {
            out[0] = poly[0];
            out[1] = poly[1];
            out[2] = poly[2];
            out[3] = poly[0];
            out[4] = poly[2];
            out[5] = poly[3];
            6
        }
        _ => 0,
    }
}

/// Clip a line segment against `pos.z >= Z_NEAR`.
fn clip_segment(mut a: Vert, mut b: Vert) -> Option<(Vert, Vert)> {
    let a_in = a.pos[2] >= Z_NEAR;
    let b_in = b.pos[2] >= Z_NEAR;
    if !a_in && !b_in {
        return None;
    }
    if !a_in {
        let dz = b.pos[2] - a.pos[2];
        let t = if dz.abs() > 1e-6 {
            ((Z_NEAR - a.pos[2]) / dz).clamp(0.0, 1.0)
        } else {
            0.0
        };
        a = lerp_vert(a, b, t);
        a.pos[2] = Z_NEAR;
    } else if !b_in {
        let dz = a.pos[2] - b.pos[2];
        let t = if dz.abs() > 1e-6 {
            ((Z_NEAR - b.pos[2]) / dz).clamp(0.0, 1.0)
        } else {
            0.0
        };
        b = lerp_vert(b, a, t);
        b.pos[2] = Z_NEAR;
    }
    Some((a, b))
}

#[derive(Clone, Copy)]
struct TriPrim {
    sx: [f32; 3],
    sy: [f32; 3],
    inv_z: [f32; 3],
    /// Camera-space position divided by z (for perspective-correct V and fog).
    px_z: [f32; 3],
    py_z: [f32; 3],
    /// Camera-space normal divided by z.
    nx_z: [f32; 3],
    ny_z: [f32; 3],
    nz_z: [f32; 3],
    /// Mesh UV divided by z.
    u_z: [f32; 3],
    v_z: [f32; 3],
    inv_area: f32,
    is_front: bool,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
}

#[derive(Clone, Copy)]
struct SegPrim {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    inv_z0: f32,
    inv_z1: f32,
    c0: [f32; 3],
    c1: [f32; 3],
    alpha: f32,
    half_w: f32,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
}

#[derive(Clone, Copy)]
struct PointPrim {
    cx: f32,
    cy: f32,
    z: f32,
    rad: f32,
    color: [f32; 3],
    alpha: f32,
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
}

struct ShadeCtx<'a> {
    light_dir: [f32; 3],
    front_rgb: [f32; 3],
    front_a: f32,
    back_rgb: [f32; 3],
    back_a: f32,
    specular: f32,
    roughness: f32,
    shininess: f32,
    spec_scale: f32,
    ambient: f32,
    fog_enable: bool,
    fog_near: f32,
    fog_far: f32,
    fog_rgb: [f32; 3],
    use_tex: bool,
    tex_buf: Option<&'a [f32]>,
    width: usize,
    height: usize,
    layer_origin_x: f32,
    layer_origin_y: f32,
    layer_w_buf: f32,
    layer_h_buf: f32,
}

impl<'a> ShadeCtx<'a> {
    #[inline]
    fn sample_texture(&self, u: f32, v: f32) -> ([f32; 3], f32) {
        let Some(tex) = self.tex_buf else {
            return ([0.0, 0.0, 0.0], 0.0);
        };
        let w = self.width;
        let h = self.height;
        if w == 0 || h == 0 {
            return ([0.0, 0.0, 0.0], 0.0);
        }
        let fx = (self.layer_origin_x + u.clamp(0.0, 1.0) * (self.layer_w_buf - 1.0).max(0.0))
            .clamp(0.0, (w - 1) as f32);
        let fy = (self.layer_origin_y + v.clamp(0.0, 1.0) * (self.layer_h_buf - 1.0).max(0.0))
            .clamp(0.0, (h - 1) as f32);

        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;

        let load = |x: usize, y: usize| -> [f32; 4] {
            let o = (y * w + x) * 4;
            let a = sanitize_alpha(tex[o + 3]);
            let r = sanitize_rgb(tex[o]);
            let g = sanitize_rgb(tex[o + 1]);
            let b = sanitize_rgb(tex[o + 2]);
            [r, g, b, a]
        };

        let p00 = load(x0, y0);
        let p10 = load(x1, y0);
        let p01 = load(x0, y1);
        let p11 = load(x1, y1);

        let w00 = (1.0 - tx) * (1.0 - ty);
        let w10 = tx * (1.0 - ty);
        let w01 = (1.0 - tx) * ty;
        let w11 = tx * ty;

        // Bilinearly filter premultiplied RGBA, then safely unpremultiply so edges don't bleed black
        let pr = p00[0] * w00 + p10[0] * w10 + p01[0] * w01 + p11[0] * w11;
        let pg = p00[1] * w00 + p10[1] * w10 + p01[1] * w01 + p11[1] * w11;
        let pb = p00[2] * w00 + p10[2] * w10 + p01[2] * w01 + p11[2] * w11;
        let a = (p00[3] * w00 + p10[3] * w10 + p01[3] * w01 + p11[3] * w11).clamp(0.0, 1.0);

        if a > 1e-5 {
            let inv = 1.0 / a;
            ([pr * inv, pg * inv, pb * inv], a)
        } else {
            ([0.0, 0.0, 0.0], 0.0)
        }
    }

    #[inline]
    fn shade_surface(
        &self,
        cam_pos: [f32; 3],
        raw_normal: [f32; 3],
        uv: [f32; 2],
        is_front: bool,
        smooth_sided: bool,
    ) -> [f32; 4] {
        let mut n = normalize3(raw_normal);
        let v = normalize3([-cam_pos[0], -cam_pos[1], -cam_pos[2]]);
        let raw_ndotv = dot3(n, v);
        // Trust geometric winding (`is_front`) for side selection so central-difference
        // vertex normals on sharp ridged crests never flip a front slope to dark `back_color`.
        let base_rgb = if is_front {
            self.front_rgb
        } else {
            self.back_rgb
        };
        let alpha = if is_front { self.front_a } else { self.back_a };
        let albedo = if self.use_tex {
            let (tex_rgb, ta) = self.sample_texture(uv[0], uv[1]);
            [
                lerp_f32(base_rgb[0], tex_rgb[0], ta),
                lerp_f32(base_rgb[1], tex_rgb[1], ta),
                lerp_f32(base_rgb[2], tex_rgb[2], ta),
            ]
        } else {
            base_rgb
        };

        let ndotv = if is_front {
            if smooth_sided && raw_ndotv < 0.0 {
                // Keep grazing smoothed normal on the viewer's hemisphere without inverting Y
                n = normalize3([n[0] - v[0] * raw_ndotv, n[1] - v[1] * raw_ndotv, n[2] - v[2] * raw_ndotv]);
                0.0
            } else {
                raw_ndotv.max(0.0)
            }
        } else {
            if raw_ndotv < 0.0 {
                n = [-n[0], -n[1], -n[2]];
            }
            raw_ndotv.abs()
        };

        let ndotl = dot3(n, self.light_dir).max(0.0);
        let hemi = ((-n[1]) * 0.5 + 0.5) * 0.10;
        let diff = self.ambient * 0.85 + hemi + ndotl * (0.82 - self.ambient * 0.35).max(0.20);

        let h = normalize3([
            self.light_dir[0] + v[0],
            self.light_dir[1] + v[1],
            self.light_dir[2] + v[2],
        ]);
        let ndoth = dot3(n, h).max(0.0);
        let spec = if self.specular > 0.0 && ndotl > 0.0 {
            ndoth.powf(self.shininess) * self.spec_scale
        } else {
            0.0
        };
        let fresnel = (1.0 - ndotv.clamp(0.0, 1.0)).powf(3.0) * 0.12 * (1.0 - self.roughness * 0.5);

        let mut r = albedo[0] * diff + spec * 1.00 + fresnel * (0.45 + 0.55 * albedo[0]);
        let mut g = albedo[1] * diff + spec * 0.98 + fresnel * (0.55 + 0.45 * albedo[1]);
        let mut b = albedo[2] * diff + spec * 0.95 + fresnel * (0.65 + 0.35 * albedo[2]);

        if self.fog_enable {
            let f = smoothstep(self.fog_near, self.fog_far, cam_pos[2]);
            r = lerp_f32(r, self.fog_rgb[0], f);
            g = lerp_f32(g, self.fog_rgb[1], f);
            b = lerp_f32(b, self.fog_rgb[2], f);
        }

        let r = sanitize_rgb(r);
        let g = sanitize_rgb(g);
        let b = sanitize_rgb(b);
        [r * alpha, g * alpha, b * alpha, alpha]
    }

    #[inline]
    fn shade_emissive_vertex(&self, cam_pos: [f32; 3], raw_normal: [f32; 3], uv: [f32; 2], is_front: bool) -> [f32; 3] {
        let base_rgb = if is_front {
            self.front_rgb
        } else {
            self.back_rgb
        };
        let albedo = if self.use_tex {
            let (tex_rgb, ta) = self.sample_texture(uv[0], uv[1]);
            [
                lerp_f32(base_rgb[0], tex_rgb[0], ta),
                lerp_f32(base_rgb[1], tex_rgb[1], ta),
                lerp_f32(base_rgb[2], tex_rgb[2], ta),
            ]
        } else {
            base_rgb
        };
        let mut n = normalize3(raw_normal);
        let v = normalize3([-cam_pos[0], -cam_pos[1], -cam_pos[2]]);
        if dot3(n, v) < 0.0 {
            n = [-n[0], -n[1], -n[2]];
        }
        let ndotl = dot3(n, self.light_dir).max(0.0);
        // Keep wireframe & point clouds luminous even on shadow facets
        let lum = (self.ambient + 0.42).min(0.95) + ndotl * 0.55;
        let mut r = albedo[0] * lum;
        let mut g = albedo[1] * lum;
        let mut b = albedo[2] * lum;
        if self.fog_enable {
            let f = smoothstep(self.fog_near, self.fog_far, cam_pos[2]);
            r = lerp_f32(r, self.fog_rgb[0], f);
            g = lerp_f32(g, self.fog_rgb[1], f);
            b = lerp_f32(b, self.fog_rgb[2], f);
        }
        [sanitize_rgb(r), sanitize_rgb(g), sanitize_rgb(b)]
    }
}

#[inline]
fn edge_fn(ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32) -> f32 {
    (px - ax) * (by - ay) - (py - ay) * (bx - ax)
}

#[inline]
fn is_top_left(ax: f32, ay: f32, bx: f32, by: f32) -> bool {
    // Clockwise positive edge_fn in +X right / +Y down screen space:
    // left edges go downward (dy > 0); top edges go left (dy == 0, dx < 0).
    let dy = by - ay;
    let dx = bx - ax;
    dy > 0.0 || (dy == 0.0 && dx < 0.0)
}

#[inline]
fn blend_aa_pixel(
    zbuf: &mut [f32],
    rgba: &mut [f32],
    idx: usize,
    z: f32,
    sr: f32,
    sg: f32,
    sb: f32,
    sa: f32,
) {
    if sa <= 1e-4 {
        return;
    }
    let o = idx * 4;
    let dz = zbuf[idx];
    let da = rgba[o + 3];
    if da <= 1e-5 {
        zbuf[idx] = z;
        rgba[o] = sr * sa;
        rgba[o + 1] = sg * sa;
        rgba[o + 2] = sb * sa;
        rgba[o + 3] = sa;
    } else if z <= dz {
        // Closer fragment composites over existing pixel
        let inv = 1.0 - sa;
        rgba[o] = sr * sa + rgba[o] * inv;
        rgba[o + 1] = sg * sa + rgba[o + 1] * inv;
        rgba[o + 2] = sb * sa + rgba[o + 2] * inv;
        rgba[o + 3] = sa + da * inv;
        if sa >= 0.35 {
            zbuf[idx] = z;
        }
    } else if da < 0.999 {
        // Behind an anti-aliased edge: composite under existing pixel
        let inv = 1.0 - da;
        rgba[o] += sr * sa * inv;
        rgba[o + 1] += sg * sa * inv;
        rgba[o + 2] += sb * sa * inv;
        rgba[o + 3] = (da + sa * inv).min(1.0);
    }
}

#[inline]
fn composite_pixel(dst: &mut [f32], src: [f32; 4], mode: BlendMode, mix_t: f32) {
    let oa = sanitize_alpha(dst[3]);
    let or = sanitize_rgb(dst[0]);
    let og = sanitize_rgb(dst[1]);
    let ob = sanitize_rgb(dst[2]);

    let ma = sanitize_alpha(src[3]);
    let mr = sanitize_rgb(src[0]);
    let mg = sanitize_rgb(src[1]);
    let mb = sanitize_rgb(src[2]);

    let (rr, rg, rb, ra) = match mode {
        BlendMode::OverOriginal => {
            let inv = 1.0 - ma;
            (mr + or * inv, mg + og * inv, mb + ob * inv, ma + oa * inv)
        }
        BlendMode::Replace => (mr, mg, mb, ma),
        BlendMode::Add => {
            let na = (oa + ma * (1.0 - oa)).clamp(0.0, 1.0);
            // Guarantee non-zero alpha whenever mesh contributes RGB (EffectCraft compositor rule)
            let safe_a = if na <= 0.0 && (mr + mg + mb) > 1e-6 {
                ma.max(1e-3)
            } else {
                na
            };
            (or + mr, og + mg, ob + mb, safe_a)
        }
    };

    if mix_t >= 1.0 {
        dst[0] = sanitize_rgb(rr);
        dst[1] = sanitize_rgb(rg);
        dst[2] = sanitize_rgb(rb);
        dst[3] = sanitize_alpha(ra);
    } else {
        dst[0] = sanitize_rgb(or + (rr - or) * mix_t);
        dst[1] = sanitize_rgb(og + (rg - og) * mix_t);
        dst[2] = sanitize_rgb(ob + (rb - ob) * mix_t);
        dst[3] = sanitize_alpha(oa + (ra - oa) * mix_t);
    }
}

pub fn render(
    buf: &mut [f32],
    width: usize,
    height: usize,
    origin: [f64; 2],
    layer_size: [f64; 2],
    scale: f64,
    time: f64,
    p: &Params,
) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Ok(());
    }
    let expected = width
        .checked_mul(height)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "frame dimensions overflow".to_string())?;
    if buf.len() < expected {
        return Err(format!("buffer too small: {} < {}", buf.len(), expected));
    }

    let mix_t = (sanitize(p.mix) * 0.01).clamp(0.0, 1.0);
    if mix_t <= 0.0 {
        // Bit-exact identity when mix is 0%
        return Ok(());
    }

    let scale_f = if scale.is_finite() && scale > 0.0 {
        scale as f32
    } else {
        1.0
    };
    let lw_buf = (if layer_size[0].is_finite() && layer_size[0] > 0.0 {
        layer_size[0] as f32
    } else {
        width as f32 / scale_f
    }) * scale_f;
    let lh_buf = (if layer_size[1].is_finite() && layer_size[1] > 0.0 {
        layer_size[1] as f32
    } else {
        height as f32 / scale_f
    }) * scale_f;

    let orig_x = if origin[0].is_finite() {
        origin[0] as f32
    } else {
        0.0
    };
    let orig_y = if origin[1].is_finite() {
        origin[1] as f32
    } else {
        0.0
    };

    let vp_cx = orig_x + lw_buf * 0.5;
    let vp_cy = orig_y + lh_buf * 0.5;

    // Resolution-independent world unit: 1000 world units = layer width
    let world_to_buf = (lw_buf / 1000.0).max(1e-4);
    let fov_deg = sanitize(p.camera_fov_deg).clamp(10.0, 140.0);
    let half_fov_rad = (fov_deg * 0.5).to_radians();
    let focal_world = 500.0 / half_fov_rad.tan().max(1e-4);
    let focal_buf = focal_world * world_to_buf;

    let vx = p.vertices_x.clamp(8, 160);
    let vy = p.vertices_y.clamp(8, 160);
    let size_x = sanitize(p.size_x).clamp(1.0, 20_000.0);
    let size_y = sanitize(p.size_y).clamp(1.0, 20_000.0);
    let amp = sanitize(p.fractal_amplitude).max(0.0);
    let freq = sanitize(p.fractal_frequency).clamp(0.05, 40.0);
    let oct = p.fractal_octaves.clamp(1, 6);
    let time_f = if time.is_finite() { time as f32 } else { 0.0 };
    let evolution = time_f * sanitize(p.evolution_speed) + sanitize(p.evolution_offset);
    let scroll_x = sanitize(p.scroll_x);
    let scroll_y = sanitize(p.scroll_y);
    let bend_rad = sanitize(p.bend_deg).clamp(-720.0, 720.0).to_radians();
    let twist_rad = sanitize(p.twist_deg).clamp(-1440.0, 1440.0).to_radians();

    let (srx, crx) = sanitize(p.rot_x_deg).to_radians().sin_cos();
    let (sry, cry) = sanitize(p.rot_y_deg).to_radians().sin_cos();
    let (srz, crz) = sanitize(p.rot_z_deg).to_radians().sin_cos();

    let tx = (sanitize(p.pos[0]) - vp_cx) / world_to_buf;
    let ty = (sanitize(p.pos[1]) - vp_cy) / world_to_buf;
    let tz = focal_world + sanitize(p.pos[2]);

    // Precompute combined rotation matrix M = Ry * Rx * Rz (in row-major 3x3)
    // Apply Rz first (spin terrain map), then Rx (tilt horizon), then Ry (turntable yaw)
    let rotate_point = |x: f32, y: f32, z: f32| -> [f32; 3] {
        // Rz
        let x1 = x * crz - y * srz;
        let y1 = x * srz + y * crz;
        let z1 = z;
        // Rx
        let x2 = x1;
        let y2 = y1 * crx - z1 * srx;
        let z2 = y1 * srx + z1 * crx;
        // Ry
        let x3 = x2 * cry + z2 * sry;
        let y3 = y2;
        let z3 = -x2 * sry + z2 * cry;
        [x3, y3, z3]
    };

    // Optional snapshot of input layer when texture mapping is enabled
    let tex_copy: Option<Vec<f32>> = if p.use_layer_texture {
        Some(buf[..expected].to_vec())
    } else {
        None
    };

    // Stage 1: Generate displaced & transformed grid vertices in parallel rows
    let n_verts = vx * vy;
    let mut cam_pos = vec![[0.0f32; 3]; n_verts];
    let inv_vx = 1.0 / (vx - 1) as f32;
    let inv_vy = 1.0 / (vy - 1) as f32;
    let ridge_mode = p.ridge_mode;
    let seed = p.seed;

    let n_workers = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(16)
        .max(1);

    let rows_per_chunk = (vy + n_workers - 1) / n_workers;
    thread::scope(|scope| {
        for (chunk_idx, row_slice) in cam_pos.chunks_mut(rows_per_chunk * vx).enumerate() {
            let j_start = chunk_idx * rows_per_chunk;
            scope.spawn(move || {
                let n_rows = row_slice.len() / vx;
                for r in 0..n_rows {
                    let j = j_start + r;
                    let v = j as f32 * inv_vy;
                    let v_centered = v - 0.5;
                    let base_y = v_centered * size_y;
                    let out_row = &mut row_slice[r * vx..(r + 1) * vx];
                    for i in 0..vx {
                        let u = i as f32 * inv_vx;
                        let u_centered = u - 0.5;
                        let mut x = u_centered * size_x;
                        let mut y = base_y;
                        let h = sample_displacement(
                            u_centered,
                            v_centered,
                            freq,
                            oct,
                            evolution,
                            scroll_x,
                            scroll_y,
                            seed,
                            ridge_mode,
                        );
                        // Positive height displaces toward -Z (upward when tilted by negative rot_x)
                        let mut z = -h * amp;

                        // Twist around X axis along u
                        if twist_rad.abs() > 1e-5 {
                            let (st, ct) = (u_centered * twist_rad).sin_cos();
                            let ty2 = y * ct - z * st;
                            let tz2 = y * st + z * ct;
                            y = ty2;
                            z = tz2;
                        }

                        // Bend smoothly around cylinder parallel to Y axis
                        if bend_rad.abs() > 1e-4 {
                            let rad = size_x / bend_rad;
                            let phi = u_centered * bend_rad;
                            let (sp, cp) = phi.sin_cos();
                            let rr = rad - z;
                            x = rr * sp;
                            z = rad - rr * cp;
                        }

                        let rp = rotate_point(x, y, z);
                        out_row[i] = [rp[0] + tx, rp[1] + ty, rp[2] + tz];
                    }
                }
            });
        }
    });

    // Stage 2: Smooth vertex normals via central finite differences (pointing toward -Z before rot)
    let mut vert_normals = vec![[0.0f32, 0.0, -1.0]; n_verts];
    if p.draw_mode != DrawMode::LowPolyFlat {
        for j in 0..vy {
            let jm = j.saturating_sub(1);
            let jp = (j + 1).min(vy - 1);
            for i in 0..vx {
                let im = i.saturating_sub(1);
                let ip = (i + 1).min(vx - 1);
                let du = sub3(cam_pos[j * vx + ip], cam_pos[j * vx + im]);
                let dv = sub3(cam_pos[jp * vx + i], cam_pos[jm * vx + i]);
                // dv (+Y down) x du (+X right) = (0, 0, -1) front normal
                vert_normals[j * vx + i] = normalize3(cross3(dv, du));
            }
        }
    }

    // Build shading context
    let el = sanitize(p.light_elevation_deg).clamp(-89.0, 89.0).to_radians();
    let az = sanitize(p.light_angle_deg).to_radians();
    let light_dir = normalize3([az.cos() * el.cos(), -el.sin(), -az.sin() * el.cos()]);
    let roughness = sanitize(p.roughness).clamp(0.02, 1.0);
    let shininess = (2.0 / (roughness * roughness) - 2.0).clamp(2.0, 512.0);
    let specular = (sanitize(p.specular) * 0.01).clamp(0.0, 4.0);
    let spec_scale = specular * (0.28 + 0.52 * (1.0 - roughness));
    let fog_near = sanitize(p.fog_near).max(0.0);
    let fog_far = sanitize(p.fog_far).max(fog_near + 1.0);

    let shade = ShadeCtx {
        light_dir,
        front_rgb: [
            sanitize_rgb(p.front_color[0]),
            sanitize_rgb(p.front_color[1]),
            sanitize_rgb(p.front_color[2]),
        ],
        front_a: sanitize_alpha(p.front_color[3]),
        back_rgb: [
            sanitize_rgb(p.back_color[0]),
            sanitize_rgb(p.back_color[1]),
            sanitize_rgb(p.back_color[2]),
        ],
        back_a: sanitize_alpha(p.back_color[3]),
        specular,
        roughness,
        shininess,
        spec_scale,
        ambient: (sanitize(p.ambient) * 0.01).clamp(0.0, 1.0),
        fog_enable: p.fog_enable,
        fog_near,
        fog_far,
        fog_rgb: [
            sanitize_rgb(p.fog_color[0]),
            sanitize_rgb(p.fog_color[1]),
            sanitize_rgb(p.fog_color[2]),
        ],
        use_tex: p.use_layer_texture,
        tex_buf: tex_copy.as_deref(),
        width,
        height,
        layer_origin_x: orig_x,
        layer_origin_y: orig_y,
        layer_w_buf: lw_buf,
        layer_h_buf: lh_buf,
    };

    let n_bands = (height + BAND_H - 1) / BAND_H;
    let w_i32 = width as i32;
    let h_i32 = height as i32;
    let blend_mode = p.blend_mode;

    let make_vert = |i: usize, j: usize| -> Vert {
        let idx = j * vx + i;
        Vert {
            pos: cam_pos[idx],
            normal: vert_normals[idx],
            uv: [i as f32 * inv_vx, j as f32 * inv_vy],
        }
    };

    match p.draw_mode {
        DrawMode::SmoothShaded | DrawMode::LowPolyFlat => {
            let flat = p.draw_mode == DrawMode::LowPolyFlat;
            let mut tris: Vec<TriPrim> = Vec::with_capacity((vx - 1) * (vy - 1) * 2);
            let mut bins: Vec<Vec<u32>> = vec![Vec::new(); n_bands];
            let mut clipped = [Vert {
                pos: [0.0; 3],
                normal: [0.0, 0.0, -1.0],
                uv: [0.0; 2],
            }; 6];

            let mut push_tri = |mut v0: Vert, mut v1: Vert, mut v2: Vert| {
                // Fast reject entirely behind near plane
                if v0.pos[2] < Z_NEAR && v1.pos[2] < Z_NEAR && v2.pos[2] < Z_NEAR {
                    return;
                }
                let face_n = normalize3(cross3(sub3(v2.pos, v0.pos), sub3(v1.pos, v0.pos)));
                let cx = (v0.pos[0] + v1.pos[0] + v2.pos[0]) * (1.0 / 3.0);
                let cy = (v0.pos[1] + v1.pos[1] + v2.pos[1]) * (1.0 / 3.0);
                let cz = (v0.pos[2] + v1.pos[2] + v2.pos[2]) * (1.0 / 3.0);
                let is_front = dot3(face_n, [-cx, -cy, -cz]) >= 0.0;

                if flat {
                    v0.normal = face_n;
                    v1.normal = face_n;
                    v2.normal = face_n;
                }

                let nv = if v0.pos[2] >= Z_NEAR && v1.pos[2] >= Z_NEAR && v2.pos[2] >= Z_NEAR {
                    clipped[0] = v0;
                    clipped[1] = v1;
                    clipped[2] = v2;
                    3
                } else {
                    clip_triangle(v0, v1, v2, &mut clipped)
                };

                for t_off in (0..nv).step_by(3) {
                    let a = clipped[t_off];
                    let mut b = clipped[t_off + 1];
                    let mut c = clipped[t_off + 2];

                    let iza = 1.0 / a.pos[2];
                    let izb_orig = 1.0 / b.pos[2];
                    let izc_orig = 1.0 / c.pos[2];

                    let sx0 = vp_cx + a.pos[0] * focal_buf * iza;
                    let sy0 = vp_cy + a.pos[1] * focal_buf * iza;
                    let mut sx1 = vp_cx + b.pos[0] * focal_buf * izb_orig;
                    let mut sy1 = vp_cy + b.pos[1] * focal_buf * izb_orig;
                    let mut sx2 = vp_cx + c.pos[0] * focal_buf * izc_orig;
                    let mut sy2 = vp_cy + c.pos[1] * focal_buf * izc_orig;

                    if !(sx0.is_finite()
                        && sy0.is_finite()
                        && sx1.is_finite()
                        && sy1.is_finite()
                        && sx2.is_finite()
                        && sy2.is_finite())
                    {
                        continue;
                    }

                    let min_xf = sx0.min(sx1).min(sx2);
                    let max_xf = sx0.max(sx1).max(sx2);
                    let min_yf = sy0.min(sy1).min(sy2);
                    let max_yf = sy0.max(sy1).max(sy2);

                    if max_xf < 0.0 || min_xf >= w_i32 as f32 || max_yf < 0.0 || min_yf >= h_i32 as f32
                    {
                        continue;
                    }

                    let mut area = edge_fn(sx0, sy0, sx1, sy1, sx2, sy2);
                    if area.abs() < 1e-4 {
                        continue;
                    }

                    // Ensure positive signed area for consistent top-left fill rule
                    let (mut izb, mut izc) = (izb_orig, izc_orig);
                    if area < 0.0 {
                        std::mem::swap(&mut b, &mut c);
                        std::mem::swap(&mut sx1, &mut sx2);
                        std::mem::swap(&mut sy1, &mut sy2);
                        std::mem::swap(&mut izb, &mut izc);
                        area = -area;
                    }

                    let min_x = (min_xf.floor() as i32).clamp(0, w_i32 - 1);
                    let max_x = (max_xf.ceil() as i32).clamp(0, w_i32 - 1);
                    let min_y = (min_yf.floor() as i32).clamp(0, h_i32 - 1);
                    let max_y = (max_yf.ceil() as i32).clamp(0, h_i32 - 1);
                    if min_x > max_x || min_y > max_y {
                        continue;
                    }

                    let idx = tris.len() as u32;
                    tris.push(TriPrim {
                        sx: [sx0, sx1, sx2],
                        sy: [sy0, sy1, sy2],
                        inv_z: [iza, izb, izc],
                        px_z: [a.pos[0] * iza, b.pos[0] * izb, c.pos[0] * izc],
                        py_z: [a.pos[1] * iza, b.pos[1] * izb, c.pos[1] * izc],
                        nx_z: [a.normal[0] * iza, b.normal[0] * izb, c.normal[0] * izc],
                        ny_z: [a.normal[1] * iza, b.normal[1] * izb, c.normal[1] * izc],
                        nz_z: [a.normal[2] * iza, b.normal[2] * izb, c.normal[2] * izc],
                        u_z: [a.uv[0] * iza, b.uv[0] * izb, c.uv[0] * izc],
                        v_z: [a.uv[1] * iza, b.uv[1] * izb, c.uv[1] * izc],
                        inv_area: 1.0 / area,
                        is_front,
                        min_x,
                        max_x,
                        min_y,
                        max_y,
                    });

                    let b0 = (min_y as usize) / BAND_H;
                    let b1 = ((max_y as usize) / BAND_H).min(n_bands - 1);
                    for bin in &mut bins[b0..=b1] {
                        bin.push(idx);
                    }
                }
            };

            for j in 0..(vy - 1) {
                for i in 0..(vx - 1) {
                    let v00 = make_vert(i, j);
                    let v10 = make_vert(i + 1, j);
                    let v01 = make_vert(i, j + 1);
                    let v11 = make_vert(i + 1, j + 1);
                    push_tri(v00, v10, v01);
                    push_tri(v10, v11, v01);
                }
            }

            let tris_ref = &tris;
            let bins_ref = &bins;
            let shade_ref = &shade;
            let band_stride = BAND_H * width * 4;
            let work = Mutex::new(buf[..expected].chunks_mut(band_stride).enumerate());

            thread::scope(|scope| {
                for _ in 0..n_workers.min(n_bands) {
                    scope.spawn(|| {
                        let mut zbuf = vec![f32::INFINITY; width * BAND_H];
                        loop {
                            let next = {
                                let Ok(mut guard) = work.lock() else {
                                    break;
                                };
                                guard.next()
                            };
                            let Some((band_idx, band_slice)) = next else {
                                break;
                            };
                            let y_start = band_idx * BAND_H;
                            let band_rows = band_slice.len() / (width * 4);
                            let y_end = y_start + band_rows - 1;
                            let list = &bins_ref[band_idx];

                            if list.is_empty() {
                                if blend_mode == BlendMode::Replace {
                                    for px in band_slice.chunks_exact_mut(4) {
                                        composite_pixel(px, [0.0; 4], BlendMode::Replace, mix_t);
                                    }
                                }
                                continue;
                            }

                            let n_px = width * band_rows;
                            zbuf[..n_px].fill(f32::INFINITY);
                            let mut rgba = vec![0.0f32; n_px * 4];

                            for &ti in list {
                                let t = &tris_ref[ti as usize];
                                let ty0 = t.min_y.max(y_start as i32);
                                let ty1 = t.max_y.min(y_end as i32);
                                if ty0 > ty1 {
                                    continue;
                                }

                                let (x0, y0) = (t.sx[0], t.sy[0]);
                                let (x1, y1) = (t.sx[1], t.sy[1]);
                                let (x2, y2) = (t.sx[2], t.sy[2]);

                                let tl0 = is_top_left(x1, y1, x2, y2);
                                let tl1 = is_top_left(x2, y2, x0, y0);
                                let tl2 = is_top_left(x0, y0, x1, y1);

                                let dw0_dx = y2 - y1;
                                let dw1_dx = y0 - y2;
                                let dw2_dx = y1 - y0;
                                let dw0_dy = -(x2 - x1);
                                let dw1_dy = -(x0 - x2);
                                let dw2_dy = -(x1 - x0);

                                let px_start = t.min_x as f32 + 0.5;
                                let py_start = ty0 as f32 + 0.5;

                                let mut row_w0 = edge_fn(x1, y1, x2, y2, px_start, py_start);
                                let mut row_w1 = edge_fn(x2, y2, x0, y0, px_start, py_start);
                                let mut row_w2 = edge_fn(x0, y0, x1, y1, px_start, py_start);

                                for y in ty0..=ty1 {
                                    let local_y = (y as usize) - y_start;
                                    let mut w0 = row_w0;
                                    let mut w1 = row_w1;
                                    let mut w2 = row_w2;

                                    for x in t.min_x..=t.max_x {
                                        let in0 = if tl0 { w0 >= 0.0 } else { w0 > 0.0 };
                                        let in1 = if tl1 { w1 >= 0.0 } else { w1 > 0.0 };
                                        let in2 = if tl2 { w2 >= 0.0 } else { w2 > 0.0 };
                                        if in0 && in1 && in2 {
                                            let b0 = w0 * t.inv_area;
                                            let b1 = w1 * t.inv_area;
                                            let b2 = w2 * t.inv_area;
                                            let inv_z = b0 * t.inv_z[0]
                                                + b1 * t.inv_z[1]
                                                + b2 * t.inv_z[2];
                                            if inv_z > 1e-8 && inv_z.is_finite() {
                                                let z = 1.0 / inv_z;
                                                let p_idx = local_y * width + x as usize;
                                                if z < zbuf[p_idx] {
                                                    zbuf[p_idx] = z;
                                                    let cam_p = [
                                                        (b0 * t.px_z[0]
                                                            + b1 * t.px_z[1]
                                                            + b2 * t.px_z[2])
                                                            * z,
                                                        (b0 * t.py_z[0]
                                                            + b1 * t.py_z[1]
                                                            + b2 * t.py_z[2])
                                                            * z,
                                                        z,
                                                    ];
                                                    let n = [
                                                        b0 * t.nx_z[0]
                                                            + b1 * t.nx_z[1]
                                                            + b2 * t.nx_z[2],
                                                        b0 * t.ny_z[0]
                                                            + b1 * t.ny_z[1]
                                                            + b2 * t.ny_z[2],
                                                        b0 * t.nz_z[0]
                                                            + b1 * t.nz_z[1]
                                                            + b2 * t.nz_z[2],
                                                    ];
                                                    let uv = [
                                                        (b0 * t.u_z[0]
                                                            + b1 * t.u_z[1]
                                                            + b2 * t.u_z[2])
                                                            * z,
                                                        (b0 * t.v_z[0]
                                                            + b1 * t.v_z[1]
                                                            + b2 * t.v_z[2])
                                                            * z,
                                                    ];
                                                    let c = shade_ref.shade_surface(
                                                        cam_p,
                                                        n,
                                                        uv,
                                                        t.is_front,
                                                        !flat,
                                                    );
                                                    let o = p_idx * 4;
                                                    rgba[o] = c[0];
                                                    rgba[o + 1] = c[1];
                                                    rgba[o + 2] = c[2];
                                                    rgba[o + 3] = c[3];
                                                }
                                            }
                                        }
                                        w0 += dw0_dx;
                                        w1 += dw1_dx;
                                        w2 += dw2_dx;
                                    }

                                    row_w0 += dw0_dy;
                                    row_w1 += dw1_dy;
                                    row_w2 += dw2_dy;
                                }
                            }

                            for i in 0..n_px {
                                let o = i * 4;
                                if rgba[o + 3] > 0.0 || blend_mode == BlendMode::Replace {
                                    composite_pixel(
                                        &mut band_slice[o..o + 4],
                                        [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]],
                                        blend_mode,
                                        mix_t,
                                    );
                                }
                            }
                        }
                    });
                }
            });
        }
        DrawMode::Wireframe => {
            let half_w = (sanitize(p.wireframe_thickness).clamp(0.25, 20.0) * scale_f * 0.5).max(0.25);
            let eff_hw = half_w.max(0.5);
            let line_peak = (half_w / eff_hw).min(1.0);
            let pad = eff_hw + 1.0;

            let mut segs: Vec<SegPrim> = Vec::with_capacity(vx * vy * 3);
            let mut bins: Vec<Vec<u32>> = vec![Vec::new(); n_bands];

            let mut push_seg = |va: Vert, vb: Vert| {
                let Some((ca, cb)) = clip_segment(va, vb) else {
                    return;
                };
                let iz0 = 1.0 / ca.pos[2];
                let iz1 = 1.0 / cb.pos[2];
                let x0 = vp_cx + ca.pos[0] * focal_buf * iz0;
                let y0 = vp_cy + ca.pos[1] * focal_buf * iz0;
                let x1 = vp_cx + cb.pos[0] * focal_buf * iz1;
                let y1 = vp_cy + cb.pos[1] * focal_buf * iz1;
                if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
                    return;
                }
                let min_xf = x0.min(x1) - pad;
                let max_xf = x0.max(x1) + pad;
                let min_yf = y0.min(y1) - pad;
                let max_yf = y0.max(y1) + pad;
                if max_xf < 0.0 || min_xf >= w_i32 as f32 || max_yf < 0.0 || min_yf >= h_i32 as f32
                {
                    return;
                }
                let min_x = (min_xf.floor() as i32).clamp(0, w_i32 - 1);
                let max_x = (max_xf.ceil() as i32).clamp(0, w_i32 - 1);
                let min_y = (min_yf.floor() as i32).clamp(0, h_i32 - 1);
                let max_y = (max_yf.ceil() as i32).clamp(0, h_i32 - 1);

                let mid_n = normalize3([
                    ca.normal[0] + cb.normal[0],
                    ca.normal[1] + cb.normal[1],
                    ca.normal[2] + cb.normal[2],
                ]);
                let mid_p = [
                    (ca.pos[0] + cb.pos[0]) * 0.5,
                    (ca.pos[1] + cb.pos[1]) * 0.5,
                    (ca.pos[2] + cb.pos[2]) * 0.5,
                ];
                let is_front = dot3(mid_n, [-mid_p[0], -mid_p[1], -mid_p[2]]) >= 0.0;
                let c0 = shade.shade_emissive_vertex(ca.pos, ca.normal, ca.uv, is_front);
                let c1 = shade.shade_emissive_vertex(cb.pos, cb.normal, cb.uv, is_front);
                let alpha = (if is_front { shade.front_a } else { shade.back_a }) * line_peak;

                let idx = segs.len() as u32;
                segs.push(SegPrim {
                    x0,
                    y0,
                    x1,
                    y1,
                    inv_z0: iz0,
                    inv_z1: iz1,
                    c0,
                    c1,
                    alpha,
                    half_w: eff_hw,
                    min_x,
                    max_x,
                    min_y,
                    max_y,
                });

                let b0 = (min_y as usize) / BAND_H;
                let b1 = ((max_y as usize) / BAND_H).min(n_bands - 1);
                for bin in &mut bins[b0..=b1] {
                    bin.push(idx);
                }
            };

            for j in 0..vy {
                for i in 0..vx {
                    let v00 = make_vert(i, j);
                    if i + 1 < vx {
                        push_seg(v00, make_vert(i + 1, j));
                    }
                    if j + 1 < vy {
                        push_seg(v00, make_vert(i, j + 1));
                    }
                    if i + 1 < vx && j + 1 < vy {
                        // Triangulated diagonal matching (i+1,j)->(i,j+1)
                        push_seg(make_vert(i + 1, j), make_vert(i, j + 1));
                    }
                }
            }

            let segs_ref = &segs;
            let bins_ref = &bins;
            let band_stride = BAND_H * width * 4;
            let work = Mutex::new(buf[..expected].chunks_mut(band_stride).enumerate());

            thread::scope(|scope| {
                for _ in 0..n_workers.min(n_bands) {
                    scope.spawn(|| {
                        let mut zbuf = vec![f32::INFINITY; width * BAND_H];
                        loop {
                            let next = {
                                let Ok(mut guard) = work.lock() else {
                                    break;
                                };
                                guard.next()
                            };
                            let Some((band_idx, band_slice)) = next else {
                                break;
                            };
                            let y_start = band_idx * BAND_H;
                            let band_rows = band_slice.len() / (width * 4);
                            let y_end = y_start + band_rows - 1;
                            let list = &bins_ref[band_idx];
                            if list.is_empty() {
                                if blend_mode == BlendMode::Replace {
                                    for px in band_slice.chunks_exact_mut(4) {
                                        composite_pixel(px, [0.0; 4], BlendMode::Replace, mix_t);
                                    }
                                }
                                continue;
                            }
                            let n_px = width * band_rows;
                            zbuf[..n_px].fill(f32::INFINITY);
                            let mut rgba = vec![0.0f32; n_px * 4];

                            for &si in list {
                                let s = &segs_ref[si as usize];
                                let ty0 = s.min_y.max(y_start as i32);
                                let ty1 = s.max_y.min(y_end as i32);
                                let dx = s.x1 - s.x0;
                                let dy = s.y1 - s.y0;
                                let len_sq = dx * dx + dy * dy;
                                let inv_len_sq = if len_sq > 1e-6 { 1.0 / len_sq } else { 0.0 };

                                for y in ty0..=ty1 {
                                    let py = y as f32 + 0.5;
                                    let local_y = (y as usize) - y_start;
                                    for x in s.min_x..=s.max_x {
                                        let px = x as f32 + 0.5;
                                        let t = (((px - s.x0) * dx + (py - s.y0) * dy) * inv_len_sq)
                                            .clamp(0.0, 1.0);
                                        let cx = s.x0 + dx * t;
                                        let cy = s.y0 + dy * t;
                                        let dist = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
                                        if dist > s.half_w + 0.85 {
                                            continue;
                                        }
                                        let cov = 1.0 - smoothstep(s.half_w - 0.65, s.half_w + 0.85, dist);
                                        let sa = cov * s.alpha;
                                        if sa <= 1e-4 {
                                            continue;
                                        }
                                        let inv_z = lerp_f32(s.inv_z0, s.inv_z1, t);
                                        let z = if inv_z > 1e-8 { 1.0 / inv_z } else { continue };
                                        let sr = lerp_f32(s.c0[0], s.c1[0], t);
                                        let sg = lerp_f32(s.c0[1], s.c1[1], t);
                                        let sb = lerp_f32(s.c0[2], s.c1[2], t);
                                        blend_aa_pixel(
                                            &mut zbuf,
                                            &mut rgba,
                                            local_y * width + x as usize,
                                            z,
                                            sr,
                                            sg,
                                            sb,
                                            sa,
                                        );
                                    }
                                }
                            }

                            for i in 0..n_px {
                                let o = i * 4;
                                if rgba[o + 3] > 0.0 || blend_mode == BlendMode::Replace {
                                    composite_pixel(
                                        &mut band_slice[o..o + 4],
                                        [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]],
                                        blend_mode,
                                        mix_t,
                                    );
                                }
                            }
                        }
                    });
                }
            });
        }
        DrawMode::PointCloud => {
            let base_rad = sanitize(p.wireframe_thickness).clamp(0.25, 20.0) * scale_f * 1.45;
            let mut pts: Vec<PointPrim> = Vec::with_capacity(n_verts);
            let mut bins: Vec<Vec<u32>> = vec![Vec::new(); n_bands];

            for j in 0..vy {
                for i in 0..vx {
                    let v = make_vert(i, j);
                    if v.pos[2] < Z_NEAR {
                        continue;
                    }
                    let iz = 1.0 / v.pos[2];
                    let cx = vp_cx + v.pos[0] * focal_buf * iz;
                    let cy = vp_cy + v.pos[1] * focal_buf * iz;
                    if !(cx.is_finite() && cy.is_finite()) {
                        continue;
                    }
                    let rad = (base_rad * focal_world * iz).clamp(0.65, 36.0);
                    let pad = rad + 1.0;
                    if cx + pad < 0.0
                        || cx - pad >= w_i32 as f32
                        || cy + pad < 0.0
                        || cy - pad >= h_i32 as f32
                    {
                        continue;
                    }
                    let min_x = ((cx - pad).floor() as i32).clamp(0, w_i32 - 1);
                    let max_x = ((cx + pad).ceil() as i32).clamp(0, w_i32 - 1);
                    let min_y = ((cy - pad).floor() as i32).clamp(0, h_i32 - 1);
                    let max_y = ((cy + pad).ceil() as i32).clamp(0, h_i32 - 1);

                    let is_front = dot3(v.normal, [-v.pos[0], -v.pos[1], -v.pos[2]]) >= 0.0;
                    let color = shade.shade_emissive_vertex(v.pos, v.normal, v.uv, is_front);
                    let alpha = if is_front { shade.front_a } else { shade.back_a };

                    let idx = pts.len() as u32;
                    pts.push(PointPrim {
                        cx,
                        cy,
                        z: v.pos[2],
                        rad,
                        color,
                        alpha,
                        min_x,
                        max_x,
                        min_y,
                        max_y,
                    });

                    let b0 = (min_y as usize) / BAND_H;
                    let b1 = ((max_y as usize) / BAND_H).min(n_bands - 1);
                    for bin in &mut bins[b0..=b1] {
                        bin.push(idx);
                    }
                }
            }

            let pts_ref = &pts;
            let bins_ref = &bins;
            let band_stride = BAND_H * width * 4;
            let work = Mutex::new(buf[..expected].chunks_mut(band_stride).enumerate());

            thread::scope(|scope| {
                for _ in 0..n_workers.min(n_bands) {
                    scope.spawn(|| {
                        let mut zbuf = vec![f32::INFINITY; width * BAND_H];
                        loop {
                            let next = {
                                let Ok(mut guard) = work.lock() else {
                                    break;
                                };
                                guard.next()
                            };
                            let Some((band_idx, band_slice)) = next else {
                                break;
                            };
                            let y_start = band_idx * BAND_H;
                            let band_rows = band_slice.len() / (width * 4);
                            let y_end = y_start + band_rows - 1;
                            let list = &bins_ref[band_idx];
                            if list.is_empty() {
                                if blend_mode == BlendMode::Replace {
                                    for px in band_slice.chunks_exact_mut(4) {
                                        composite_pixel(px, [0.0; 4], BlendMode::Replace, mix_t);
                                    }
                                }
                                continue;
                            }
                            let n_px = width * band_rows;
                            zbuf[..n_px].fill(f32::INFINITY);
                            let mut rgba = vec![0.0f32; n_px * 4];

                            for &pi in list {
                                let pt = &pts_ref[pi as usize];
                                let ty0 = pt.min_y.max(y_start as i32);
                                let ty1 = pt.max_y.min(y_end as i32);
                                let outer = pt.rad + 0.85;
                                let inner = (pt.rad - 0.65).max(0.0);
                                let outer_sq = outer * outer;
                                for y in ty0..=ty1 {
                                    let dy = y as f32 + 0.5 - pt.cy;
                                    let local_y = (y as usize) - y_start;
                                    for x in pt.min_x..=pt.max_x {
                                        let dx = x as f32 + 0.5 - pt.cx;
                                        let d2 = dx * dx + dy * dy;
                                        if d2 > outer_sq {
                                            continue;
                                        }
                                        let dist = d2.sqrt();
                                        let cov = 1.0 - smoothstep(inner, outer, dist);
                                        let sa = cov * pt.alpha;
                                        blend_aa_pixel(
                                            &mut zbuf,
                                            &mut rgba,
                                            local_y * width + x as usize,
                                            pt.z,
                                            pt.color[0],
                                            pt.color[1],
                                            pt.color[2],
                                            sa,
                                        );
                                    }
                                }
                            }

                            for i in 0..n_px {
                                let o = i * 4;
                                if rgba[o + 3] > 0.0 || blend_mode == BlendMode::Replace {
                                    composite_pixel(
                                        &mut band_slice[o..o + 4],
                                        [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]],
                                        blend_mode,
                                        mix_t,
                                    );
                                }
                            }
                        }
                    });
                }
            });
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_params(w: usize, h: usize) -> Params {
        let mut p = Params::default();
        p.pos = [w as f32 * 0.5, h as f32 * 0.58, 0.0];
        p
    }

    fn count_nonzero_alpha(buf: &[f32]) -> usize {
        buf.chunks_exact(4).filter(|px| px[3] > 0.01).count()
    }

    #[test]
    fn mix_zero_is_bit_exact_identity() {
        let (w, h) = (64, 48);
        let orig: Vec<f32> = (0..w * h * 4).map(|i| (i as f32 * 0.0013).sin()).collect();
        let mut buf = orig.clone();
        let mut p = test_params(w, h);
        p.mix = 0.0;
        render(&mut buf, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &p).unwrap();
        for (a, b) in orig.iter().zip(buf.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    #[test]
    fn all_draw_modes_and_ridge_modes_render_cleanly() {
        let (w, h) = (160, 90);
        for mode in [
            DrawMode::SmoothShaded,
            DrawMode::LowPolyFlat,
            DrawMode::Wireframe,
            DrawMode::PointCloud,
        ] {
            for ridge in [RidgeMode::SmoothFbm, RidgeMode::Ridged, RidgeMode::Waves] {
                let mut buf = vec![0.0f32; w * h * 4];
                let mut p = test_params(w, h);
                p.vertices_x = 24;
                p.vertices_y = 24;
                p.draw_mode = mode;
                p.ridge_mode = ridge;
                render(&mut buf, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.25, &p).unwrap();
                assert!(buf.iter().all(|v| v.is_finite()), "non-finite in {mode:?}/{ridge:?}");
                assert!(
                    count_nonzero_alpha(&buf) > 50,
                    "expected visible mesh in {mode:?}/{ridge:?}"
                );
            }
        }
    }

    #[test]
    fn near_plane_clipping_survives_camera_inside_mesh() {
        let (w, h) = (160, 90);
        let mut buf = vec![0.0f32; w * h * 4];
        let mut p = test_params(w, h);
        // Push mesh straight across camera plane (z = -focal_world)
        p.pos = [w as f32 * 0.5, h as f32 * 0.5, -1050.0];
        p.vertices_x = 20;
        p.vertices_y = 20;
        for mode in [
            DrawMode::SmoothShaded,
            DrawMode::Wireframe,
            DrawMode::PointCloud,
        ] {
            p.draw_mode = mode;
            render(&mut buf, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &p).unwrap();
            assert!(buf.iter().all(|v| v.is_finite()));
        }
    }

    #[test]
    fn determinism_across_scrubbing() {
        let (w, h) = (160, 90);
        let p = test_params(w, h);
        let mut b1 = vec![0.0f32; w * h * 4];
        let mut b2 = vec![0.0f32; w * h * 4];
        let mut b3 = vec![0.0f32; w * h * 4];
        render(&mut b1, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.5, &p).unwrap();
        render(&mut b2, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 1.7, &p).unwrap();
        render(&mut b3, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.5, &p).unwrap();
        assert_ne!(b1, b2);
        for (a, b) in b1.iter().zip(b3.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    #[test]
    fn nan_inf_input_sanitized_in_blend() {
        let (w, h) = (64, 48);
        let mut buf = vec![0.0f32; w * h * 4];
        buf[0] = f32::NAN;
        buf[1] = f32::INFINITY;
        buf[2] = f32::NEG_INFINITY;
        buf[3] = f32::NAN;
        let mut p = test_params(w, h);
        p.draw_mode = DrawMode::SmoothShaded;
        p.blend_mode = BlendMode::Replace;
        render(&mut buf, w, h, [0.0, 0.0], [w as f64, h as f64], 1.0, 0.0, &p).unwrap();
        assert!(buf.iter().all(|v| v.is_finite()));
    }
}
