#!/usr/bin/env python3
"""Fair A/B Benchmark — MoviePy 2.x + Pillow/NumPy equivalent of scene_ab.kyne (1080p60, 3.0s = 180 frames)."""
import math
import os
import sys
import numpy as np
from PIL import Image, ImageDraw, ImageFont
from moviepy import VideoClip, AudioArrayClip

W, H = 1920, 1080
FPS = 60
DUR = 3.0
OUT = sys.argv[1] if len(sys.argv) > 1 else "benchmarks/out/ab_moviepy.mp4"

# Precompute dark radial midnight background once (fair optimization matching real MoviePy usage)
yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
dist = np.sqrt(((xx - W * 0.5) / (W * 0.65)) ** 2 + ((yy - H * 0.5) / (H * 0.65)) ** 2)
dist = np.clip(dist, 0.0, 1.0)
c0 = np.array([15.0, 23.0, 42.0], dtype=np.float32)
c1 = np.array([4.0, 6.0, 12.0], dtype=np.float32)
BASE_BG = (c0 * (1.0 - dist[..., None]) + c1 * dist[..., None]).astype(np.uint8)

# Load system HelveticaNeue/Menlo if available
def load_font(paths, size):
    for p in paths:
        if os.path.exists(p):
            try:
                return ImageFont.truetype(p, size)
            except Exception:
                pass
    return ImageFont.load_default()

FONT_BOLD = load_font(["/System/Library/Fonts/HelveticaNeue.ttc", "/System/Library/Fonts/Helvetica.ttc"], 74)
FONT_SUB = load_font(["/System/Library/Fonts/HelveticaNeue.ttc", "/System/Library/Fonts/Helvetica.ttc"], 28)
FONT_MONO = load_font(["/System/Library/Fonts/Menlo.ttc", "/System/Library/Fonts/Courier.ttc"], 16)

# Pre-render static card overlay RGBA (composited each frame with entry scale/fade + live bar)
CARD_OVERLAY = Image.new("RGBA", (W, H), (0, 0, 0, 0))
cd = ImageDraw.Draw(CARD_OVERLAY)
cd.rounded_rectangle([350, 280, 1570, 800], radius=32, fill=(11, 17, 36, 224), outline=(129, 140, 248, 120), width=2)
cd.rounded_rectangle([750, 343, 1170, 387], radius=22, fill=(99, 102, 241, 45), outline=(129, 140, 248, 140), width=2)
cd.text((960, 365), "SAME-MACHINE 1080P60 A/B BENCH", font=FONT_MONO, fill=(199, 210, 254, 255), anchor="mm")
cd.text((960, 488), "Programmatic Video at 60fps", font=FONT_BOLD, fill=(248, 250, 252, 255), anchor="mm")
cd.text((960, 576), "MoviePy 2.x · Python + Pillow + NumPy + FFmpeg", font=FONT_SUB, fill=(148, 163, 184, 255), anchor="mm")
cd.rounded_rectangle([490, 673, 1430, 691], radius=9, fill=(30, 41, 59, 255))

def make_frame(t: float) -> np.ndarray:
    img = Image.fromarray(BASE_BG, mode="RGB").convert("RGBA")
    # Animated ambient light washes
    gx1 = int(480 + 440 * 0.5 * (1.0 - math.cos(math.pi * t / DUR)))
    gx2 = int(1440 - 400 * 0.5 * (1.0 - math.cos(math.pi * t / DUR)))
    glow = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse([gx1 - 320, 320 - 320, gx1 + 320, 320 + 320], fill=(99, 102, 241, 36))
    gd.ellipse([gx2 - 320, 760 - 320, gx2 + 320, 760 + 320], fill=(14, 165, 233, 30))
    img = Image.alpha_composite(img, glow)

    # Card entry opacity + dynamic progress bar
    alpha = min(1.0, t / 0.55)
    card = CARD_OVERLAY.copy()
    draw = ImageDraw.Draw(card)
    prog = max(0.02, min(1.0, t / DUR))
    bw = int(940 * prog)
    draw.rounded_rectangle([490, 673, 490 + bw, 691], radius=9, fill=(79, 130, 246, 255))
    if alpha < 0.999:
        a = card.getchannel("A").point(lambda p: int(p * alpha))
        card.putalpha(a)
    img = Image.alpha_composite(img, card)
    return np.asarray(img.convert("RGB"))

# Synthesize matching 3.0s 48kHz stereo audio pad + chime
sr = 48000
n_samples = int(sr * DUR)
tt = np.linspace(0.0, DUR, n_samples, endpoint=False, dtype=np.float32)
env = np.minimum(1.0, tt / 0.25) * np.minimum(1.0, (DUR - tt) / 0.45)
pad = 0.14 * env * (np.sin(2.0 * np.pi * 130.81 * tt) + 0.5 * np.sin(2.0 * np.pi * 196.0 * tt))
chime_mask = np.maximum(0.0, tt - 0.3)
chime = np.where(tt >= 0.3, 0.20 * np.exp(-3.0 * chime_mask) * np.sin(2.0 * np.pi * 523.25 * chime_mask), 0.0)
stereo = np.stack([pad + chime, pad + chime], axis=1).astype(np.float32)

video = VideoClip(make_frame, duration=DUR)
audio = AudioArrayClip(stereo, fps=sr)
video = video.with_audio(audio)
video.write_videofile(
    OUT,
    fps=FPS,
    codec="libx264",
    audio_codec="aac",
    preset="fast",
    logger=None,
)
