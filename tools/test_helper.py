#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# Copyright (C) 2026 MOSSLS
"""mos_mir v1.0.0 comprehensive protocol, algorithm, visual, perf & E2E test suite.

Usage:
  python3 tools/test_helper.py [dist/effectcraft-helper-mos-mir]
"""

import array
import json
import math
import os
import queue
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib

try:
    from PIL import Image, ImageDraw
    HAS_PIL = True
except ImportError:
    HAS_PIL = False

PROTO = 1
EFFECT = "mos.mir"
HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT_DIR = os.path.join(HERE, "tests", "out")
EC_CLI = "/run/media/koggua/43B58C294509EAD9/ruanjian/EffectCraft/effectcraft-cli"


class Helper:
    def __init__(self, exe, env_extra=None):
        env = dict(os.environ)
        if env_extra:
            env.update(env_extra)
        self.proc = subprocess.Popen(
            [exe, "--effectcraft-helper"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
            env=env,
        )
        self.q = queue.Queue()
        self.stderr_lines = []
        threading.Thread(target=self._read_out, daemon=True).start()
        threading.Thread(target=self._read_err, daemon=True).start()

    def _read_out(self):
        for raw in self.proc.stdout:
            line = raw.decode("utf-8", "replace").strip()
            if not line:
                continue
            if line.startswith("@ec-helper "):
                line = line[len("@ec-helper "):]
            try:
                self.q.put(json.loads(line))
            except ValueError:
                self.q.put({"op": "@@raw", "line": line})

    def _read_err(self):
        for raw in self.proc.stderr:
            self.stderr_lines.append(raw.decode("utf-8", "replace").rstrip())

    def send(self, obj):
        self.proc.stdin.write((json.dumps(obj) + "\n").encode("utf-8"))
        self.proc.stdin.flush()

    def recv(self, timeout=30.0):
        return self.q.get(timeout=timeout)

    def close(self):
        try:
            self.send({"op": "shutdown"})
        except OSError:
            pass
        try:
            self.proc.stdin.close()
        except OSError:
            pass
        try:
            self.proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.proc.kill()


def make_params(w=640, h=360, **overrides):
    # Matches flat indices 0..46 (47 f64 slots) in helper/src/manifest.rs
    p = [
        48.0, 48.0, 1500.0, 1050.0,        # 0..3: vertices_x, vertices_y, size_x, size_y
        w * 0.5, h * 0.58, 0.0,            # 4..6: pos (point3: x/y in buffer px, z world)
        -65.0, 0.0, 0.0,                   # 7..9: rot_x, rot_y, rot_z
        0.0, 0.0,                          # 10..11: bend, twist
        165.0, 2.6, 4.0, 1.0,              # 12..15: amp, freq, octaves, ridge_mode (Ridged)
        0.35, 0.0, 0.0, 0.0, 42.0,         # 16..20: evol_speed, evol_offset, scroll_x, scroll_y, seed
        0.0, 1.4,                          # 21..22: draw_mode (Smooth), wireframe_thickness
        0.20, 0.60, 0.92, 1.0,             # 23..26: front_color
        0.16, 0.24, 0.42, 1.0,             # 27..30: back_color
        0.0,                               # 31: use_layer_texture
        130.0, 38.0, 55.0, 0.28, 18.0,     # 32..36: light_angle, elev, spec, roughness, ambient
        1.0, 750.0, 1800.0,                # 37..39: fog_enable, fog_near, fog_far
        0.04, 0.08, 0.16, 1.0,             # 40..43: fog_color
        50.0, 0.0, 100.0,                  # 44..46: camera_fov, blend_mode, mix
    ]
    idx = {
        "vertices_x": 0, "vertices_y": 1, "size_x": 2, "size_y": 3,
        "pos_x": 4, "pos_y": 5, "pos_z": 6,
        "rot_x": 7, "rot_y": 8, "rot_z": 9,
        "bend": 10, "twist": 11,
        "fractal_amplitude": 12, "fractal_frequency": 13, "fractal_octaves": 14,
        "ridge_mode": 15, "evolution_speed": 16, "evolution_offset": 17,
        "scroll_x": 18, "scroll_y": 19, "seed": 20,
        "draw_mode": 21, "wireframe_thickness": 22,
        "front_r": 23, "front_g": 24, "front_b": 25, "front_a": 26,
        "back_r": 27, "back_g": 28, "back_b": 29, "back_a": 30,
        "use_layer_texture": 31,
        "light_angle": 32, "light_elevation": 33, "specular": 34, "roughness": 35, "ambient": 36,
        "fog_enable": 37, "fog_near": 38, "fog_far": 39,
        "fog_r": 40, "fog_g": 41, "fog_b": 42, "fog_a": 43,
        "camera_fov": 44, "blend_mode": 45, "mix": 46,
    }
    for k, v in overrides.items():
        if k == "pos":
            p[4], p[5], p[6] = float(v[0]), float(v[1]), float(v[2])
        elif k == "front_color":
            p[23:27] = [float(c) for c in v]
        elif k == "back_color":
            p[27:31] = [float(c) for c in v]
        elif k == "fog_color":
            p[40:44] = [float(c) for c in v]
        else:
            p[idx[k]] = float(v)
    return p


def write_frame(fh, offset, floats):
    arr = array.array("f", floats)
    if sys.byteorder != "little":
        arr.byteswap()
    fh.seek(offset)
    fh.write(arr.tobytes())
    fh.flush()


def read_frame_bytes(fh, offset, n_floats):
    fh.seek(offset)
    return fh.read(n_floats * 4)


def bytes_to_floats(raw):
    arr = array.array("f")
    arr.frombytes(raw)
    if sys.byteorder != "little":
        arr.byteswap()
    return arr


def assert_all_finite(floats, label):
    for i, v in enumerate(floats):
        if not math.isfinite(v):
            raise AssertionError(f"Non-finite value {v} at index {i} in {label}")


def mean_abs_diff(a, b):
    n = len(a)
    return sum(abs(a[i] - b[i]) for i in range(n)) / max(n, 1)


def count_visible(floats):
    cnt = 0
    for i in range(3, len(floats), 4):
        if floats[i] > 0.01:
            cnt += 1
    return cnt


def save_png(path, w, h, premul_rgba, bg=(0.03, 0.06, 0.12)):
    rows = bytearray()
    for y in range(h):
        rows.append(0)
        row_off = y * w * 4
        for x in range(w):
            o = row_off + x * 4
            r, g, b, a = premul_rgba[o], premul_rgba[o + 1], premul_rgba[o + 2], premul_rgba[o + 3]
            a = max(0.0, min(1.0, a))
            inv = 1.0 - a
            cr = max(0.0, min(1.0, r + bg[0] * inv))
            cg = max(0.0, min(1.0, g + bg[1] * inv))
            cb = max(0.0, min(1.0, b + bg[2] * inv))
            rows.append(int(round(cr * 255)))
            rows.append(int(round(cg * 255)))
            rows.append(int(round(cb * 255)))
            rows.append(255)

    def chunk(tag, data):
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(rows), 6)) + chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(png)


def make_checker_texture(w, h):
    buf = [0.0] * (w * h * 4)
    for y in range(h):
        v = y / max(h - 1, 1)
        for x in range(w):
            u = x / max(w - 1, 1)
            cell = ((int(u * 8) + int(v * 6)) % 2) == 0
            if cell:
                r, g, b = 0.95 * (1.0 - 0.5 * u), 0.25 + 0.65 * v, 0.20 + 0.70 * u
            else:
                r, g, b = 0.12 + 0.25 * u, 0.18 + 0.18 * v, 0.28 + 0.18 * (1.0 - u)
            o = (y * w + x) * 4
            buf[o], buf[o + 1], buf[o + 2], buf[o + 3] = r, g, b, 1.0
    return buf


def make_dark_bg(w, h):
    buf = [0.0] * (w * h * 4)
    for y in range(h):
        t = y / max(h - 1, 1)
        for x in range(w):
            o = (y * w + x) * 4
            buf[o] = 0.03 + 0.03 * t
            buf[o + 1] = 0.05 + 0.06 * t
            buf[o + 2] = 0.11 + 0.08 * t
            buf[o + 3] = 1.0
    return buf


def test_manifests(exe, frames_path):
    manifests = {}
    for lang_code in ("zh", "en"):
        h = Helper(exe, {"MOS_LANG": lang_code})
        h.send({"op": "hello", "version": PROTO, "frames": frames_path})
        rep = h.recv()
        assert rep["op"] == "hello" and rep["name"] == "mos_mir", rep
        assert rep["version"] == PROTO, rep

        h.send({"op": "ping"})
        assert h.recv()["op"] == "pong"

        h.send({"op": "describe"})
        desc = h.recv()
        assert desc["op"] == "effects" and len(desc["effects"]) == 1, desc
        eff = desc["effects"][0]
        assert eff["padding"] is False, f"expected padding=false, got {eff['padding']}"
        m = eff["manifest"]
        assert m["api"] == 2 and m["id"] == EFFECT and m["category"] == "MOS 3D" and m["name"] == "mos_mir", m

        flat_slots = 0
        for p in m["params"]:
            t = p["type"]
            if t == "slider":
                assert p["min"] <= p["default"] <= p["max"], p
                if "sliderMin" in p and "sliderMax" in p:
                    assert p["sliderMin"] <= p["sliderMax"], p
                flat_slots += 1
            elif t in ("angle", "checkbox", "layer"):
                flat_slots += 1
            elif t == "popup":
                assert 0 <= p["default"] < len(p["options"]), p
                flat_slots += 1
            elif t == "point":
                assert len(p["default"]) == 2, p
                flat_slots += 2
            elif t == "point3":
                assert len(p["default"]) == 3, p
                flat_slots += 3
            elif t == "color":
                assert len(p["default"]) == 4, p
                flat_slots += 4
            elif t in ("text", "hidden"):
                pass
            else:
                raise AssertionError(f"Unknown param type: {t}")
        assert flat_slots == 47, f"expected 47 flat slots, got {flat_slots}"
        manifests[lang_code] = m
        h.close()

    zh_p = {p["id"]: p for p in manifests["zh"]["params"]}
    en_p = {p["id"]: p for p in manifests["en"]["params"]}
    assert list(zh_p.keys()) == list(en_p.keys())
    for pid in zh_p:
        assert zh_p[pid]["type"] == en_p[pid]["type"]
        if zh_p[pid]["type"] == "popup":
            assert len(zh_p[pid]["options"]) == len(en_p[pid]["options"]), pid
            assert zh_p[pid]["options"] != en_p[pid]["options"], pid
        assert "group" in zh_p[pid] and "group" in en_p[pid]
        assert zh_p[pid]["group"] != "" and en_p[pid]["group"] != ""

    print(f"[OK] zh/en manifest valid: {len(zh_p)} params, 47 flat slots, point + pos_z valid, padding=false")


def render_call(h, fh, w, h_px, input_buf, params, t=0.0, scale=1.0, origin=(0.0, 0.0), layer_size=None):
    if layer_size is None:
        layer_size = [float(w) / scale, float(h_px) / scale]
    write_frame(fh, 0, input_buf)
    h.send({
        "op": "render",
        "effect": EFFECT,
        "instance": 1,
        "time": t,
        "frame": {
            "offset": 0,
            "width": w,
            "height": h_px,
            "origin": list(origin),
            "scale": scale,
        },
        "layer_size": layer_size,
        "flat": params,
    })
    rep = h.recv()
    assert rep["op"] == "done", rep
    raw = read_frame_bytes(fh, 0, w * h_px * 4)
    return raw, bytes_to_floats(raw)


def test_features_and_visuals(exe, frames_path):
    os.makedirs(OUT_DIR, exist_ok=True)
    h = Helper(exe, {"MOS_LANG": "zh"})
    h.send({"op": "hello", "version": PROTO, "frames": frames_path})
    assert h.recv()["op"] == "hello"
    h.send({"op": "describe"})
    h.recv()

    w, hh = 640, 360
    zero_bg = [0.0] * (w * hh * 4)
    dark_bg = make_dark_bg(w, hh)
    checker = make_checker_texture(w, hh)
    saved_tiles = []

    with open(frames_path, "r+b") as fh:
        # 1. mix=0 bit-exact identity
        noisy = [math.sin(i * 0.13) * 0.5 + 0.5 for i in range(w * hh * 4)]
        noisy_bytes = array.array("f", noisy)
        if sys.byteorder != "little":
            noisy_bytes.byteswap()
        raw_m0, fl_m0 = render_call(h, fh, w, hh, noisy, make_params(w, hh, mix=0.0))
        assert raw_m0 == noisy_bytes.tobytes(), "mix=0 must be bit-exact identity"
        print("[OK] mix=0 bit-exact identity verified")

        # 2. Multi-time determinism (0.0, 0.5, 1.5 distinct; scrubbing back to 0.5 bit-exact)
        _, f0 = render_call(h, fh, w, hh, zero_bg, make_params(w, hh), t=0.0)
        r05a, f05a = render_call(h, fh, w, hh, zero_bg, make_params(w, hh), t=0.5)
        _, f15 = render_call(h, fh, w, hh, zero_bg, make_params(w, hh), t=1.5)
        r05b, _ = render_call(h, fh, w, hh, zero_bg, make_params(w, hh), t=0.5)
        assert mean_abs_diff(f0, f05a) > 0.005, "t=0.0 and t=0.5 should differ"
        assert mean_abs_diff(f05a, f15) > 0.005, "t=0.5 and t=1.5 should differ"
        assert r05a == r05b, "scrubbing back to t=0.5 must be bit-exact"
        print("[OK] Multi-time evolution & scrub determinism verified")

        # 3. All 4 draw modes
        draw_modes = [
            (0, "01_smooth_ridged", "Smooth / Ridged"),
            (1, "02_lowpoly_ridged", "Low-Poly Flat"),
            (2, "03_wireframe", "Wireframe"),
            (3, "04_pointcloud", "Point Cloud"),
        ]
        mode_bufs = {}
        for dm, fname, label in draw_modes:
            extra = {"draw_mode": dm}
            if dm == 1:
                extra.update(vertices_x=32, vertices_y=28, specular=70.0, roughness=0.22)
            elif dm == 2:
                extra.update(vertices_x=40, vertices_y=36, wireframe_thickness=1.2,
                             front_color=[0.20, 0.90, 1.0, 1.0], fog_color=[0.02, 0.06, 0.14, 1.0])
            elif dm == 3:
                extra.update(vertices_x=44, vertices_y=38, wireframe_thickness=1.5,
                             front_color=[0.95, 0.55, 0.18, 1.0], fog_color=[0.04, 0.03, 0.08, 1.0])
            _, fl = render_call(h, fh, w, hh, zero_bg, make_params(w, hh, **extra), t=0.4)
            assert_all_finite(fl, fname)
            vis = count_visible(fl)
            assert vis > 500, f"{fname}: only {vis} visible pixels"
            mode_bufs[dm] = fl
            p_out = os.path.join(OUT_DIR, f"{fname}.png")
            save_png(p_out, w, hh, fl)
            saved_tiles.append((label, p_out))
        assert mean_abs_diff(mode_bufs[0], mode_bufs[1]) > 0.002
        assert mean_abs_diff(mode_bufs[0], mode_bufs[2]) > 0.02
        assert mean_abs_diff(mode_bufs[2], mode_bufs[3]) > 0.02
        print("[OK] All 4 draw modes verified (smooth, low-poly flat, wireframe, point cloud)")

        # 4. All 3 ridge modes
        ridge_bufs = {}
        for rm, fname, label in [
            (0, "05_ridge_smooth_fbm", "Ridge: Smooth FBM"),
            (1, "06_ridge_mountains", "Ridge: Ridged Mtns"),
            (2, "07_ridge_waves", "Ridge: Waves"),
        ]:
            _, fl = render_call(h, fh, w, hh, zero_bg, make_params(w, hh, ridge_mode=rm, draw_mode=0), t=0.4)
            assert_all_finite(fl, fname)
            ridge_bufs[rm] = fl
            p_out = os.path.join(OUT_DIR, f"{fname}.png")
            save_png(p_out, w, hh, fl)
            saved_tiles.append((label, p_out))
        assert mean_abs_diff(ridge_bufs[0], ridge_bufs[1]) > 0.01
        assert mean_abs_diff(ridge_bufs[0], ridge_bufs[2]) > 0.01
        assert mean_abs_diff(ridge_bufs[1], ridge_bufs[2]) > 0.01
        print("[OK] All 3 ridge modes verified (Smooth FBM, Ridged, Waves)")

        # 5. Bend & Twist
        _, fl_flat_island = render_call(
            h, fh, w, hh, zero_bg,
            make_params(w, hh, size_x=900, size_y=700, pos_z=220, rot_x=-48, bend=0, twist=0),
            t=0.2,
        )
        _, fl_bt = render_call(
            h, fh, w, hh, zero_bg,
            make_params(w, hh, size_x=900, size_y=700, pos_z=220, rot_x=-48, bend=130, twist=160,
                        back_color=[0.90, 0.32, 0.52, 1.0]),
            t=0.2,
        )
        assert_all_finite(fl_bt, "bend_twist")
        assert mean_abs_diff(fl_flat_island, fl_bt) > 0.04
        p_bt = os.path.join(OUT_DIR, "08_bend_twist.png")
        save_png(p_bt, w, hh, fl_bt)
        saved_tiles.append(("Bend + Twist", p_bt))
        print("[OK] Bend & Twist deformation verified")

        # 6. use_layer_texture perspective-correct mapping
        _, fl_notex = render_call(h, fh, w, hh, checker, make_params(w, hh, use_layer_texture=0, blend_mode=1), t=0.2)
        _, fl_tex = render_call(h, fh, w, hh, checker, make_params(w, hh, use_layer_texture=1, blend_mode=1), t=0.2)
        assert_all_finite(fl_tex, "layer_texture")
        assert mean_abs_diff(fl_notex, fl_tex) > 0.05
        p_tex = os.path.join(OUT_DIR, "09_layer_texture.png")
        save_png(p_tex, w, hh, fl_tex)
        saved_tiles.append(("Layer Texture UV", p_tex))
        print("[OK] Perspective-correct layer texture mapping verified")

        # 7. Fog enable vs disable
        _, fl_fog_on = render_call(
            h, fh, w, hh, zero_bg,
            make_params(w, hh, fog_enable=1, fog_near=650, fog_far=1550, fog_color=[0.95, 0.45, 0.25, 1.0]),
            t=0.4,
        )
        _, fl_fog_off = render_call(
            h, fh, w, hh, zero_bg,
            make_params(w, hh, fog_enable=0, fog_near=650, fog_far=1550, fog_color=[0.95, 0.45, 0.25, 1.0]),
            t=0.4,
        )
        assert mean_abs_diff(fl_fog_on, fl_fog_off) > 0.03
        p_fog = os.path.join(OUT_DIR, "10_sunset_fog.png")
        save_png(p_fog, w, hh, fl_fog_on, bg=(0.18, 0.07, 0.08))
        saved_tiles.append(("Atmospheric Fog", p_fog))
        print("[OK] Atmospheric fog on/off verified")

        # 8. Blend modes (Over Original, Replace, Add) + alpha>0 rule
        _, fl_over = render_call(h, fh, w, hh, dark_bg, make_params(w, hh, blend_mode=0), t=0.4)
        _, fl_repl = render_call(h, fh, w, hh, dark_bg, make_params(w, hh, blend_mode=1), t=0.4)
        _, fl_add_transp = render_call(h, fh, w, hh, zero_bg, make_params(w, hh, blend_mode=2), t=0.4)
        _, fl_add_bg = render_call(h, fh, w, hh, dark_bg, make_params(w, hh, blend_mode=2), t=0.4)
        assert mean_abs_diff(fl_over, fl_repl) > 0.01
        assert mean_abs_diff(fl_over, fl_add_bg) > 0.01
        # Compositor rule: no pixel with RGB > 0 may have alpha == 0
        bad_alpha = 0
        for o in range(0, len(fl_add_transp), 4):
            rgb_sum = fl_add_transp[o] + fl_add_transp[o + 1] + fl_add_transp[o + 2]
            if rgb_sum > 1e-4 and fl_add_transp[o + 3] <= 0.0:
                bad_alpha += 1
        assert bad_alpha == 0, f"Add mode produced {bad_alpha} pixels with RGB>0 and alpha==0"
        assert count_visible(fl_add_transp) > 500
        p_add = os.path.join(OUT_DIR, "11_blend_add.png")
        save_png(p_add, w, hh, fl_add_bg)
        saved_tiles.append(("Blend: Add", p_add))
        print("[OK] Blend modes (Over / Replace / Add) & non-zero premul alpha verified")

        # 9. NaN/Inf input + camera near-plane clipping stress test
        nan_buf = list(zero_bg)
        for idx_n in range(0, 400, 4):
            nan_buf[idx_n] = float("nan")
            nan_buf[idx_n + 1] = float("inf")
            nan_buf[idx_n + 2] = float("-inf")
            nan_buf[idx_n + 3] = float("nan")
        _, fl_clip = render_call(
            h, fh, w, hh, nan_buf,
            make_params(w, hh, pos_z=-1020.0, rot_x=-70.0, blend_mode=1),
            t=0.3,
        )
        assert_all_finite(fl_clip, "nan_inf_near_clip")
        p_clip = os.path.join(OUT_DIR, "12_near_plane_clip.png")
        save_png(p_clip, w, hh, fl_clip)
        saved_tiles.append(("Near-Plane Clip", p_clip))
        print("[OK] NaN/Inf sanitization & near-plane clipping stress test verified")

        # 10. 1080p performance benchmark
        w1080, h1080 = 1920, 1080
        bg1080 = [0.0] * (w1080 * h1080 * 4)
        for label, extra in [
            ("1080p Smooth 48x48", {"vertices_x": 48, "vertices_y": 48, "draw_mode": 0}),
            ("1080p Smooth 96x96", {"vertices_x": 96, "vertices_y": 96, "draw_mode": 0}),
            ("1080p Wireframe 64x64", {"vertices_x": 64, "vertices_y": 64, "draw_mode": 2}),
            ("1080p PointCloud 80x80", {"vertices_x": 80, "vertices_y": 80, "draw_mode": 3}),
        ]:
            t0 = time.perf_counter()
            _, fl_hd = render_call(h, fh, w1080, h1080, bg1080, make_params(w1080, h1080, **extra), t=0.4)
            ms = (time.perf_counter() - t0) * 1000.0
            assert_all_finite(fl_hd, label)
            print(f"[PERF] {label}: {ms:.1f} ms")
            if label == "1080p Smooth 96x96":
                save_png(os.path.join(OUT_DIR, "1080p_hero.png"), w1080, h1080, fl_hd)

    h.close()

    # Build contact sheet if Pillow available
    if HAS_PIL and saved_tiles:
        cols, rows = 4, 3
        tw, th = 320, 180
        sheet = Image.new("RGB", (cols * tw, rows * th), (12, 16, 24))
        draw = ImageDraw.Draw(sheet)
        for idx, (label, path) in enumerate(saved_tiles[: cols * rows]):
            im = Image.open(path).convert("RGB").resize((tw, th), Image.Resampling.LANCZOS)
            cx = (idx % cols) * tw
            cy = (idx // cols) * th
            sheet.paste(im, (cx, cy))
            draw.rectangle([cx + 4, cy + 4, cx + 150, cy + 22], fill=(0, 0, 0))
            draw.text((cx + 8, cy + 7), label, fill=(235, 245, 255))
        cs_path = os.path.join(OUT_DIR, "contact_sheet.png")
        sheet.save(cs_path)
        print(f"[OK] Contact sheet saved: {cs_path}")


def test_effectcraft_e2e(exe):
    if not os.path.exists(EC_CLI):
        print(f"[SKIP] Missing EffectCraft CLI at {EC_CLI}")
        return

    os.makedirs(OUT_DIR, exist_ok=True)
    out_prefix = os.path.join(OUT_DIR, "e2e_mir")
    out_expected = f"{out_prefix}_00000.png"
    for p in (out_prefix + ".png", out_expected):
        if os.path.exists(p):
            os.remove(p)

    env = dict(os.environ)
    env["EFFECTCRAFT_HELPERS"] = "1"
    env["EFFECTCRAFT_HELPER_PATH"] = os.path.abspath(exe)

    cmds = [
        {"command": "comp.new", "params": {"name": "MirTest", "width": 640, "height": 360, "frameRate": 25, "duration": 2.0, "background": [0.02, 0.04, 0.09]}},
        {"command": "layer.newSolid", "params": {"name": "MirLayer", "color": [0.0, 0.0, 0.0], "width": 640, "height": 360}},
        {"command": "effect.apply", "params": {"effect": EFFECT}},
        {"command": "renderQueue.add", "params": {"comp": "MirTest", "format": "png", "timeSpan": "custom", "start": 0.0, "end": 0.04, "output": out_prefix}},
        {"command": "renderQueue.render", "params": {"wait": True}},
    ]
    proc = subprocess.run(
        [EC_CLI, "run", "--commands", "-"],
        input=json.dumps(cmds).encode("utf-8"),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=env,
        timeout=90,
    )
    stdout = proc.stdout.decode("utf-8", "replace")
    stderr = proc.stderr.decode("utf-8", "replace")
    assert proc.returncode == 0, f"effectcraft-cli failed ({proc.returncode}):\nSTDOUT: {stdout}\nSTDERR: {stderr}"

    actual_png = out_expected if os.path.exists(out_expected) else (out_prefix + ".png")
    assert os.path.exists(actual_png) and os.path.getsize(actual_png) > 1000, (
        f"Expected rendered PNG missing or tiny: {actual_png}\nSTDOUT: {stdout}\nSTDERR: {stderr}"
    )

    if HAS_PIL:
        im = Image.open(actual_png).convert("RGB")
        extrema = im.getextrema()
        max_span = max(hi - lo for (lo, hi) in extrema)
        assert max_span > 25, f"E2E rendered image looks flat/blank: extrema={extrema}"
        center_px = im.getpixel((im.width // 2, int(im.height * 0.62)))
        assert sum(center_px) > 60, f"E2E terrain missed center (point3 scaling bug?): center_px={center_px}"
        print(f"[OK] effectcraft-cli E2E render OK: {actual_png} ({os.path.getsize(actual_png)} bytes, span={max_span}, center={center_px})")
    else:
        print(f"[OK] effectcraft-cli E2E render OK: {actual_png} ({os.path.getsize(actual_png)} bytes)")


def main():
    exe = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "dist", "effectcraft-helper-mos-mir")
    assert os.path.exists(exe), f"Helper binary not found: {exe}"

    with tempfile.NamedTemporaryFile(delete=False) as tf:
        frames_path = tf.name
    try:
        test_manifests(exe, frames_path)
        test_features_and_visuals(exe, frames_path)
    finally:
        if os.path.exists(frames_path):
            os.remove(frames_path)

    test_effectcraft_e2e(exe)
    print("\nALL TESTS PASSED!")


if __name__ == "__main__":
    main()
