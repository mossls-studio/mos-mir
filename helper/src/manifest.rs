// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 MOSSLS

//! EffectCraft plug-in API 2 manifest and flat parameter decoder for `mos.mir`.

use crate::engine::{BlendMode, DrawMode, Params};
use crate::noise::RidgeMode;

pub const EFFECT_ID: &str = "mos.mir";

// Flat parameter indices (47 f64 slots total, 0..=46)
pub const I_VERTICES_X: usize = 0;
pub const I_VERTICES_Y: usize = 1;
pub const I_SIZE_X: usize = 2;
pub const I_SIZE_Y: usize = 3;
pub const I_POS_X: usize = 4;
pub const I_POS_Y: usize = 5;
pub const I_POS_Z: usize = 6;
pub const I_ROT_X: usize = 7;
pub const I_ROT_Y: usize = 8;
pub const I_ROT_Z: usize = 9;
pub const I_BEND: usize = 10;
pub const I_TWIST: usize = 11;

pub const I_FRACTAL_AMP: usize = 12;
pub const I_FRACTAL_FREQ: usize = 13;
pub const I_FRACTAL_OCTAVES: usize = 14;
pub const I_RIDGE_MODE: usize = 15;
pub const I_EVOL_SPEED: usize = 16;
pub const I_EVOL_OFFSET: usize = 17;
pub const I_SCROLL_X: usize = 18;
pub const I_SCROLL_Y: usize = 19;
pub const I_SEED: usize = 20;

pub const I_DRAW_MODE: usize = 21;
pub const I_WIRE_THICK: usize = 22;
pub const I_FRONT_R: usize = 23;
pub const I_FRONT_G: usize = 24;
pub const I_FRONT_B: usize = 25;
pub const I_FRONT_A: usize = 26;
pub const I_BACK_R: usize = 27;
pub const I_BACK_G: usize = 28;
pub const I_BACK_B: usize = 29;
pub const I_BACK_A: usize = 30;
pub const I_USE_LAYER_TEX: usize = 31;

pub const I_LIGHT_ANGLE: usize = 32;
pub const I_LIGHT_ELEV: usize = 33;
pub const I_SPECULAR: usize = 34;
pub const I_ROUGHNESS: usize = 35;
pub const I_AMBIENT: usize = 36;

pub const I_FOG_ENABLE: usize = 37;
pub const I_FOG_NEAR: usize = 38;
pub const I_FOG_FAR: usize = 39;
pub const I_FOG_R: usize = 40;
pub const I_FOG_G: usize = 41;
pub const I_FOG_B: usize = 42;
pub const I_FOG_A: usize = 43;

pub const I_CAMERA_FOV: usize = 44;
pub const I_BLEND_MODE: usize = 45;
pub const I_MIX: usize = 46;

#[cfg(test)]
pub const FLAT_LEN: usize = 47;

pub fn manifest() -> serde_json::Value {
    serde_json::json!({
        "api": 2,
        "id": EFFECT_ID,
        "name": "mos_mir",
        "category": "MOS 3D",
        "version": "1.0.0",
        "author": "MOSSLS",
        "description": "程序化 3D 分形网格与地形软件渲染器（Mir 3 复刻）：支持平滑着色、低多边形平直、抗锯齿线框与点阵模式，内置弯曲/扭转变形、图层纹理透视贴图、双面光照、高光与大气雾。",
        "params": [
            // Geometry (0..=11)
            {"id": "vertices_x", "name": "X 顶点数", "group": "几何", "type": "slider", "default": 48, "min": 8, "max": 160, "integer": true},
            {"id": "vertices_y", "name": "Y 顶点数", "group": "几何", "type": "slider", "default": 48, "min": 8, "max": 160, "integer": true},
            {"id": "size_x", "name": "宽度", "group": "几何", "type": "slider", "default": 1500, "min": 10, "max": 8000, "sliderMin": 100, "sliderMax": 3000, "decimals": 1},
            {"id": "size_y", "name": "长度", "group": "几何", "type": "slider", "default": 1050, "min": 10, "max": 8000, "sliderMin": 100, "sliderMax": 3000, "decimals": 1},
            {"id": "pos", "name": "位置", "group": "几何", "type": "point3", "default": [0.5, 0.58, 0.0]},
            {"id": "rot_x", "name": "X 旋转", "group": "几何", "type": "angle", "default": -65},
            {"id": "rot_y", "name": "Y 旋转", "group": "几何", "type": "angle", "default": 0},
            {"id": "rot_z", "name": "Z 旋转", "group": "几何", "type": "angle", "default": 0},
            {"id": "bend", "name": "弯曲度", "group": "几何", "type": "slider", "default": 0, "min": -360, "max": 360, "sliderMin": -180, "sliderMax": 180, "decimals": 1},
            {"id": "twist", "name": "扭转度", "group": "几何", "type": "slider", "default": 0, "min": -720, "max": 720, "sliderMin": -360, "sliderMax": 360, "decimals": 1},

            // Fractal Displacement (12..=20)
            {"id": "fractal_amplitude", "name": "分形振幅", "group": "分形起伏", "type": "slider", "default": 165, "min": 0, "max": 2000, "sliderMin": 0, "sliderMax": 500, "decimals": 1},
            {"id": "fractal_frequency", "name": "分形频率", "group": "分形起伏", "type": "slider", "default": 2.6, "min": 0.05, "max": 20.0, "sliderMin": 0.1, "sliderMax": 8.0, "decimals": 2},
            {"id": "fractal_octaves", "name": "分形倍频程", "group": "分形起伏", "type": "slider", "default": 4, "min": 1, "max": 6, "integer": true},
            {"id": "ridge_mode", "name": "地形模式", "group": "分形起伏", "type": "popup", "options": ["平滑 FBM", "山脊脉络", "波浪起伏"], "default": 1},
            {"id": "evolution_speed", "name": "演变速度", "group": "分形起伏", "type": "slider", "default": 0.35, "min": -10.0, "max": 10.0, "sliderMin": -3.0, "sliderMax": 3.0, "decimals": 2},
            {"id": "evolution_offset", "name": "演变偏移", "group": "分形起伏", "type": "slider", "default": 0.0, "min": -1000.0, "max": 1000.0, "sliderMin": -20.0, "sliderMax": 20.0, "decimals": 2},
            {"id": "scroll_x", "name": "X 滚动", "group": "分形起伏", "type": "slider", "default": 0.0, "min": -1000.0, "max": 1000.0, "sliderMin": -10.0, "sliderMax": 10.0, "decimals": 2},
            {"id": "scroll_y", "name": "Y 滚动", "group": "分形起伏", "type": "slider", "default": 0.0, "min": -1000.0, "max": 1000.0, "sliderMin": -10.0, "sliderMax": 10.0, "decimals": 2},
            {"id": "seed", "name": "随机种子", "group": "分形起伏", "type": "slider", "default": 42, "min": 0, "max": 9999, "sliderMin": 0, "sliderMax": 999, "integer": true},

            // Rendering & Material (21..=31)
            {"id": "draw_mode", "name": "绘制模式", "group": "渲染与材质", "type": "popup", "options": ["平滑着色", "低多边形平直", "线框", "点阵"], "default": 0},
            {"id": "wireframe_thickness", "name": "线框/点大小 px", "group": "渲染与材质", "type": "slider", "default": 1.4, "min": 0.25, "max": 20.0, "sliderMin": 0.5, "sliderMax": 8.0, "decimals": 2},
            {"id": "front_color", "name": "正面颜色", "group": "渲染与材质", "type": "color", "default": [0.20, 0.60, 0.92, 1.0]},
            {"id": "back_color", "name": "背面颜色", "group": "渲染与材质", "type": "color", "default": [0.16, 0.24, 0.42, 1.0]},
            {"id": "use_layer_texture", "name": "使用图层纹理", "group": "渲染与材质", "type": "checkbox", "default": false},

            // Lighting (32..=36)
            {"id": "light_angle", "name": "光照方位角", "group": "光照", "type": "angle", "default": 130},
            {"id": "light_elevation", "name": "光照仰角", "group": "光照", "type": "slider", "default": 38, "min": -89, "max": 89, "decimals": 1},
            {"id": "specular", "name": "高光强度 %", "group": "光照", "type": "slider", "default": 55, "min": 0, "max": 200, "sliderMin": 0, "sliderMax": 100, "decimals": 1},
            {"id": "roughness", "name": "粗糙度", "group": "光照", "type": "slider", "default": 0.28, "min": 0.02, "max": 1.0, "decimals": 2},
            {"id": "ambient", "name": "环境光 %", "group": "光照", "type": "slider", "default": 18, "min": 0, "max": 100, "decimals": 1},

            // Atmospheric Fog (37..=43)
            {"id": "fog_enable", "name": "启用雾效", "group": "大气雾", "type": "checkbox", "default": true},
            {"id": "fog_near", "name": "雾起始距离", "group": "大气雾", "type": "slider", "default": 750, "min": 0, "max": 10000, "sliderMin": 0, "sliderMax": 3000, "decimals": 1},
            {"id": "fog_far", "name": "雾结束距离", "group": "大气雾", "type": "slider", "default": 1800, "min": 1, "max": 20000, "sliderMin": 100, "sliderMax": 5000, "decimals": 1},
            {"id": "fog_color", "name": "雾颜色", "group": "大气雾", "type": "color", "default": [0.04, 0.08, 0.16, 1.0]},

            // Camera & Output (44..=46)
            {"id": "camera_fov", "name": "摄像机视场角", "group": "摄像机与输出", "type": "slider", "default": 50, "min": 10, "max": 140, "sliderMin": 20, "sliderMax": 100, "decimals": 1},
            {"id": "blend_mode", "name": "混合模式", "group": "摄像机与输出", "type": "popup", "options": ["叠加到原图层", "仅显示网格", "相加 (Add)"], "default": 0},
            {"id": "mix", "name": "总体混合 %", "group": "摄像机与输出", "type": "slider", "default": 100, "min": 0, "max": 100, "decimals": 1}
        ]
    })
}

#[inline]
fn get_f32(flat: &[f64], idx: usize, default: f32) -> f32 {
    flat.get(idx)
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| v as f32)
        .unwrap_or(default)
}

#[inline]
fn get_i32(flat: &[f64], idx: usize, default: i32) -> i32 {
    flat.get(idx)
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| v.round() as i32)
        .unwrap_or(default)
}

pub fn parse_params(
    flat: &[f64],
    _texts: &[String],
    origin: [f64; 2],
    layer_size: [f64; 2],
    scale: f64,
) -> Params {
    let sc = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let lw = if layer_size[0].is_finite() && layer_size[0] > 0.0 {
        layer_size[0]
    } else {
        1920.0
    };
    let lh = if layer_size[1].is_finite() && layer_size[1] > 0.0 {
        layer_size[1]
    } else {
        1080.0
    };
    let def_px = (origin[0] + lw * sc * 0.5) as f32;
    let def_py = (origin[1] + lh * sc * 0.58) as f32;

    let raw_px = get_f32(flat, I_POS_X, def_px);
    let raw_py = get_f32(flat, I_POS_Y, def_py);
    // Compatibility guard: EffectCraft's current vec3/point3 flattener sends default
    // normalized fractions (e.g. [0.5, 0.58]) verbatim instead of multiplying into
    // buffer pixels as documented in docs_plugins.md. Support both normalized [-2, 2]
    // and buffer-pixel coordinates transparently.
    let (pos_x, pos_y) = if raw_px.abs() <= 2.0 && raw_py.abs() <= 2.0 {
        (
            origin[0] as f32 + raw_px * (lw * sc) as f32,
            origin[1] as f32 + raw_py * (lh * sc) as f32,
        )
    } else {
        (raw_px, raw_py)
    };

    Params {
        vertices_x: get_i32(flat, I_VERTICES_X, 48).clamp(8, 160) as usize,
        vertices_y: get_i32(flat, I_VERTICES_Y, 48).clamp(8, 160) as usize,
        size_x: get_f32(flat, I_SIZE_X, 1500.0).clamp(10.0, 8000.0),
        size_y: get_f32(flat, I_SIZE_Y, 1050.0).clamp(10.0, 8000.0),
        pos: [pos_x, pos_y, get_f32(flat, I_POS_Z, 0.0)],
        rot_x_deg: get_f32(flat, I_ROT_X, -65.0),
        rot_y_deg: get_f32(flat, I_ROT_Y, 0.0),
        rot_z_deg: get_f32(flat, I_ROT_Z, 0.0),
        bend_deg: get_f32(flat, I_BEND, 0.0).clamp(-360.0, 360.0),
        twist_deg: get_f32(flat, I_TWIST, 0.0).clamp(-720.0, 720.0),

        fractal_amplitude: get_f32(flat, I_FRACTAL_AMP, 165.0).clamp(0.0, 2000.0),
        fractal_frequency: get_f32(flat, I_FRACTAL_FREQ, 2.6).clamp(0.05, 20.0),
        fractal_octaves: get_i32(flat, I_FRACTAL_OCTAVES, 4).clamp(1, 6) as u32,
        ridge_mode: RidgeMode::from_index(get_i32(flat, I_RIDGE_MODE, 1)),
        evolution_speed: get_f32(flat, I_EVOL_SPEED, 0.35).clamp(-10.0, 10.0),
        evolution_offset: get_f32(flat, I_EVOL_OFFSET, 0.0).clamp(-1000.0, 1000.0),
        scroll_x: get_f32(flat, I_SCROLL_X, 0.0).clamp(-1000.0, 1000.0),
        scroll_y: get_f32(flat, I_SCROLL_Y, 0.0).clamp(-1000.0, 1000.0),
        seed: get_i32(flat, I_SEED, 42).clamp(0, 9999) as u32,

        draw_mode: DrawMode::from_index(get_i32(flat, I_DRAW_MODE, 0)),
        wireframe_thickness: get_f32(flat, I_WIRE_THICK, 1.4).clamp(0.25, 20.0),
        front_color: [
            get_f32(flat, I_FRONT_R, 0.20),
            get_f32(flat, I_FRONT_G, 0.60),
            get_f32(flat, I_FRONT_B, 0.92),
            get_f32(flat, I_FRONT_A, 1.0),
        ],
        back_color: [
            get_f32(flat, I_BACK_R, 0.16),
            get_f32(flat, I_BACK_G, 0.24),
            get_f32(flat, I_BACK_B, 0.42),
            get_f32(flat, I_BACK_A, 1.0),
        ],
        use_layer_texture: get_f32(flat, I_USE_LAYER_TEX, 0.0) >= 0.5,

        light_angle_deg: get_f32(flat, I_LIGHT_ANGLE, 130.0),
        light_elevation_deg: get_f32(flat, I_LIGHT_ELEV, 38.0).clamp(-89.0, 89.0),
        specular: get_f32(flat, I_SPECULAR, 55.0).clamp(0.0, 200.0),
        roughness: get_f32(flat, I_ROUGHNESS, 0.28).clamp(0.02, 1.0),
        ambient: get_f32(flat, I_AMBIENT, 18.0).clamp(0.0, 100.0),

        fog_enable: get_f32(flat, I_FOG_ENABLE, 1.0) >= 0.5,
        fog_near: get_f32(flat, I_FOG_NEAR, 750.0).clamp(0.0, 10_000.0),
        fog_far: get_f32(flat, I_FOG_FAR, 1800.0).clamp(1.0, 20_000.0),
        fog_color: [
            get_f32(flat, I_FOG_R, 0.04),
            get_f32(flat, I_FOG_G, 0.08),
            get_f32(flat, I_FOG_B, 0.16),
            get_f32(flat, I_FOG_A, 1.0),
        ],

        camera_fov_deg: get_f32(flat, I_CAMERA_FOV, 50.0).clamp(10.0, 140.0),
        blend_mode: BlendMode::from_index(get_i32(flat, I_BLEND_MODE, 0)),
        mix: get_f32(flat, I_MIX, 100.0).clamp(0.0, 100.0),
    }
}

#[allow(dead_code)]
pub fn padding_from_flat(_flat: &[f64], _scale: f64) -> u32 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_flat_slots_and_ranges_are_valid() {
        let m = manifest();
        assert_eq!(m["api"], 2);
        let params = m["params"].as_array().unwrap();
        let mut slots = 0usize;
        for p in params {
            match p["type"].as_str().unwrap() {
                "slider" => {
                    let min = p["min"].as_f64().unwrap();
                    let def = p["default"].as_f64().unwrap();
                    let max = p["max"].as_f64().unwrap();
                    assert!(min <= def && def <= max, "bad slider range in {}", p["id"]);
                    if let (Some(smin), Some(smax)) =
                        (p.get("sliderMin").and_then(|v| v.as_f64()), p.get("sliderMax").and_then(|v| v.as_f64()))
                    {
                        assert!(smin <= smax, "bad sliderMin/Max in {}", p["id"]);
                    }
                    slots += 1;
                }
                "angle" | "checkbox" => slots += 1,
                "popup" => {
                    let opts = p["options"].as_array().unwrap();
                    let def = p["default"].as_u64().unwrap() as usize;
                    assert!(def < opts.len(), "bad popup default in {}", p["id"]);
                    slots += 1;
                }
                "point" => slots += 2,
                "point3" => {
                    assert_eq!(p["default"].as_array().unwrap().len(), 3);
                    slots += 3;
                }
                "color" => {
                    assert_eq!(p["default"].as_array().unwrap().len(), 4);
                    slots += 4;
                }
                "layer" => slots += 1,
                "text" | "hidden" => {}
                other => panic!("unexpected type: {other}"),
            }
        }
        assert_eq!(slots, FLAT_LEN);
    }

    #[test]
    fn point3_supports_normalized_and_buffer_pixels() {
        let mut flat = vec![0.0f64; FLAT_LEN];
        flat[I_POS_X] = 0.5;
        flat[I_POS_Y] = 0.58;
        let p_norm = parse_params(&flat, &[], [0.0, 0.0], [640.0, 360.0], 1.0);
        assert!((p_norm.pos[0] - 320.0).abs() < 1e-4);
        assert!((p_norm.pos[1] - 208.8).abs() < 1e-4);

        flat[I_POS_X] = 320.0;
        flat[I_POS_Y] = 208.8;
        let p_px = parse_params(&flat, &[], [0.0, 0.0], [640.0, 360.0], 1.0);
        assert!((p_px.pos[0] - 320.0).abs() < 1e-4);
        assert!((p_px.pos[1] - 208.8).abs() < 1e-4);
    }
}
