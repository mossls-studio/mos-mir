# mos_mir / mos_mir

EffectCraft 外部效果辅助程序（`mos.mir`，分类 `MOS 3D / MOS 3D`）。

- 对应 AE 原插件：Mir 3 (`rg Mir`)
- 状态：**v1.0.0 已实现（纯 Rust 3D 软件光栅化渲染器 + Helper Protocol v1 外部助手 + 测试脚本）**
- 许可：Apache-2.0（见 `LICENSE`）

## 已知兼容性说明

- 当前版本 EffectCraft 的 `point3` 参数扁平化会原样传递归一化默认值（例如 `[0.5, 0.58, 0.0]`），与文档 `docs_plugins.md` 所述“x, y 以缓冲像素传入”存在差异；`manifest.rs` 对 `|x|, |y| <= 2.0` 的输入做了兼容映射（同时支持归一化坐标与缓冲像素坐标）。

## 核心特性

- **纯 Rust 并行软件光栅化**（`helper/src/engine.rs`、`helper/src/noise.rs`）：零 `serde_json` / `std::io` / `lang` 依赖，基于 `std::thread::scope` 的确定性水平条带分桶（`BAND_H = 16`）Z-buffer 渲染，无锁竞争、无数据竞争、零 `unsafe`。
- **完整几何与变形**：可调网格细分（`vertices_x` / `vertices_y`，`8..160`）、尺寸（`size_x` / `size_y`，与分辨率/预览缩放无关的相对世界单位）、`point3` 位置（X/Y 遵循缓冲像素，Z 为深度）、三轴旋转（`rot_z → rot_x → rot_y` 转盘式直观顺序）、`bend` 柱面弯曲与 `twist` 轴向扭转。
- **确定性 3D 分形起伏**：种子化 3D 梯度噪声支持 `Smooth FBM`（平滑 FBM）、`Ridged Mountains`（山脊脉络）、`Waves`（波浪起伏）三种地形模式，以及演变速度/偏移与 X/Y 滚动。
- **四种绘制模式**：`Smooth Shaded`（平滑着色）、`Low-Poly Flat`（低多边形平直晶面）、`Wireframe`（抗锯齿三角化线框）、`Point Cloud`（透视近大远小抗锯齿点阵）。
- **材质、光照与雾效**：双面正/背面着色、透视校正图层纹理贴图（`use_layer_texture`）、Blinn-Phong 高光与粗糙度映射 + 菲涅尔边缘 sheen、平滑大气雾（`fog_near` / `fog_far` / `fog_color`）。
- **近平面裁剪与合成安全**：严格 Sutherland-Hodgman 近平面（`z >= z_near`）三角形与线段裁剪，避免近景顶点翻转/爆炸；输出遵守 EffectCraft 预乘 Alpha 合成规则（`Over Original` / `Replace` / `Add`），`mix = 0%` 为位级恒等输出。

## 参数概览（36 个参数，47 个 `flat` 槽位）

| 分组 | 主要参数 |
|---|---|
| 几何 / Geometry | `vertices_x`, `vertices_y`, `size_x`, `size_y`, `pos` (`point3`), `rot_x/y/z`, `bend`, `twist` |
| 分形起伏 / Fractal | `fractal_amplitude`, `fractal_frequency`, `fractal_octaves`, `ridge_mode`, `evolution_speed`, `evolution_offset`, `scroll_x/y`, `seed` |
| 渲染与材质 / Rendering & Material | `draw_mode`, `wireframe_thickness`, `front_color`, `back_color`, `use_layer_texture` |
| 光照 / Lighting | `light_angle`, `light_elevation`, `specular`, `roughness`, `ambient` |
| 大气雾 / Atmospheric Fog | `fog_enable`, `fog_near`, `fog_far`, `fog_color` |
| 摄像机与输出 / Camera & Output | `camera_fov`, `blend_mode`, `mix` |

## 目录结构

```text
mos_mir/
  helper/
    Cargo.toml
    Cargo.lock
    src/
      main.rs      # Helper Protocol v1 协议壳
      manifest.rs  # API 2 Manifest 与 flat 参数解码
      engine.rs    # 纯 Rust 3D 光栅化渲染引擎
      noise.rs     # 纯 Rust 确定性 3D 分形噪声
      lang.rs      # mos-suite.json 中英本地化
      i18n.json    # 中英文案表
  tools/
    test_helper.py # 协议、功能、性能、样张与 effectcraft-cli 端到端测试
  tests/           # 测试输出目录（tests/out/ 不入库）
```

## 构建与测试

```bash
# 单元测试
cargo test --manifest-path helper/Cargo.toml --offline

# Release 构建
cargo build --release --manifest-path helper/Cargo.toml --offline
cp helper/target/release/effectcraft-helper-mos-mir dist/effectcraft-helper-mos-mir
chmod +x dist/effectcraft-helper-mos-mir

# 协议 + 视觉样张 + 1080p 性能 + effectcraft-cli 端到端验证
python3 tools/test_helper.py dist/effectcraft-helper-mos-mir
```
