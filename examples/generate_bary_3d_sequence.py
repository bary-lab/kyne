#!/usr/bin/env python3
"""Generate a 24-frame photorealistic 3D Swiss Chronometer turntable sequence using `bary-pro`
(strictly read-only invocation — never modifies the `bary` repository).
Output frames land in `examples/assets/bary_chronometer_seq/frame_XXXX.png` for `kyne` post-compositing.
"""
import math
import os
from pathlib import Path
import subprocess
import sys

REPO_ROOT = Path(__file__).resolve().parent.parent
BARY_BIN = os.environ.get(
    "BARY_BIN", str(REPO_ROOT.parent / "bary/dist/bary-pro/bary-pro")
)
OUT_DIR = str(REPO_ROOT / "examples/assets/bary_chronometer_seq")
SCRIPT_PATH = str(REPO_ROOT / "examples/assets/bary_chronometer_turntable.bary")


def main():
    os.makedirs(OUT_DIR, exist_ok=True)
    if not os.path.exists(BARY_BIN):
        print(f"error: bary-pro binary not found at {BARY_BIN}", file=sys.stderr)
        sys.exit(1)

    lines = [
        "clear()",
        '$floor    = plane(14.0, 14.0) | pos([0, -0.002, 0]) | mat("#101218", rough=0.30, clearcoat=0.30)',
        '$backdrop = fluted_wall(w=10.0, h=4.8, d=0.24, flutes=44) | pos([1.2, 0, -1.9]) | ground() | mat("travertine", rough=0.40)',
        '$plinth   = bevel_box(2.5, 0.24, 1.9, r=0.025) | ground() | mat("nero_marble", rough=0.14, clearcoat=0.35)',
        '$cradle   = bevel_box(1.20, 0.14, 1.20, r=0.02) | cut(cyl(r=0.45, h=0.26, segs=48)) | place(on="$plinth.top") | mat("brushed_titanium", rough=0.18)',
        '$bezel    = lathe(profile=[[0.45,0.0],[0.54,0.0],[0.58,0.04],[0.58,0.18],[0.54,0.22],[0.46,0.22],[0.45,0.18],[0.45,0.0]], segs=72, flutes=72, amp=0.008, y_min=0.04, y_max=0.18, cap=false) | place(on="$cradle.top") | mat("rose_gold", rough=0.11)',
        '$dial     = cyl(r=0.445, h=0.04, segs=64) | place(on="$cradle.top", dy=-0.02) | mat("geneva_stripes", rough=0.24)',
        '$gear     = gear(teeth=40, r=0.40, thick=0.05, spokes=5, bore=0.065) | place(on="$dial.top", gap=0.004) | mat("brushed_gold", rough=0.13)',
        '$spring   = spring(turns=5.0, r0=0.065, r1=0.23, h=0.0, wire=0.010) | place(on="$gear.top", gap=0.012) | mat("blued_steel")',
        '$hand_hr  = blade(len=0.30, bw=0.044, ridge=0.016) | place(on="$spring.top", gap=0.012) | rot([0, 38, 0]) | mat("blued_steel")',
        '$hand_min = blade(len=0.41, bw=0.034, ridge=0.014) | place(on="$hand_hr.top", gap=0.008) | rot([0, -52, 0]) | mat("chrome")',
        '$jewel    = sphere(r=0.046, segs=32, rings=16) | place(on="$hand_min.top", gap=0.001) | mat("ruby", color=[0.88, 0.02, 0.06], trans=0.35, rough=0.04, clearcoat=1.0)',
        '$marker   = bevel_box(0.055, 0.024, 0.022, r=0.003) | pos([0, 0.612, 0]) | mat("chrome", rough=0.08) | radial(12, r=0.505)',
        '$orb      = sphere(r=0.205, segs=48, rings=24) | place(on="$plinth.top", dx=-0.90, dz=0.40) | mat("sapphire")',
        '$accent   = gear(teeth=24, r=0.22, thick=0.048, spokes=4) | place(on="$plinth.top", dx=0.88, dz=0.26) | rot([0, 18, 0]) | mat("rose_gold")',
        'env("luxury_studio", exp=0.42, ambient=0.28, bloom=0.12)',
        'light("KeySoftbox",  pos=[-2.2, 3.0, 2.2], target=[0.0, 0.45, 0.0], size=[2.6, 2.0], color=[1.0, 0.95, 0.88], intensity=18.0, spread=95)',
        'light("FillCool",    pos=[2.8, 2.1, 1.9],  target=[0.0, 0.40, 0.0], size=[2.4, 1.8], color=[0.82, 0.92, 1.0], intensity=9.0,  spread=115)',
        'light("RimGold",     pos=[0.3, 2.5, -1.2], target=[0.0, 0.48, 0.0], size=[2.2, 1.0], color=[1.0, 0.88, 0.72], intensity=16.0, spread=80)',
    ]

    num_frames = 24
    # Smooth cinema dolly-arc sweep across the chronometer pedestal
    for i in range(num_frames):
        u = i / (num_frames - 1)
        # Ease-in-out sweep angle from -44 deg to +32 deg
        s = u * u * (3.0 - 2.0 * u)
        ang = math.radians(-42.0 + 74.0 * s)
        dist = 2.65 - 0.35 * math.sin(math.pi * s)
        cam_x = math.sin(ang) * dist
        cam_z = math.cos(ang) * dist
        cam_y = 1.62 - 0.24 * math.sin(math.pi * s)
        fov = 35.0 - 3.5 * s
        out_png = os.path.join(OUT_DIR, f"frame_{i:04d}.png")
        lines.append(
            f'cam(pos=[{cam_x:.4f}, {cam_y:.4f}, {cam_z:.4f}], target=[0.0, 0.38, 0.04], fov={fov:.2f})'
        )
        lines.append(f'render("{out_png}", w=1280, h=720, spp=32, bounces=6)')

    with open(SCRIPT_PATH, "w") as f:
        f.write("\n".join(lines) + "\n")

    print(f"Rendering {num_frames} photorealistic 3D frames via bary-pro (read-only)...")
    res = subprocess.run([BARY_BIN, "run", "-f", SCRIPT_PATH], check=False)
    if res.returncode != 0:
        sys.exit(res.returncode)
    print(f"Done! Rendered {num_frames} frames -> {OUT_DIR}")


if __name__ == "__main__":
    main()
