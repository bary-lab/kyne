#!/usr/bin/env python3
"""Fair A/B Benchmark — FFmpeg filter_complex equivalent of scene_ab.kyne (1080p60, 3.0s = 180 frames)."""
import os
import subprocess
import sys
import imageio_ffmpeg

OUT = sys.argv[1] if len(sys.argv) > 1 else "benchmarks/out/ab_ffmpeg.mp4"
CODEC = sys.argv[2] if len(sys.argv) > 2 else "libx264"
FFMPEG = imageio_ffmpeg.get_ffmpeg_exe()

font_path = "/System/Library/Fonts/HelveticaNeue.ttc"
if not os.path.exists(font_path):
    font_path = "/System/Library/Fonts/Helvetica.ttc"

# Note: FFmpeg filter_complex cannot do true SDF rounded-corner glassmorphism or backdrop blur natively
# without heavy geq per-pixel expressions — this uses FFmpeg's fastest native drawbox + drawtext + overlay filters
# plus synthesized stereo sine audio for a maximally favorable FFmpeg speed baseline!
fc = (
    "color=c=#080D1B:s=1920x1080:r=60:d=3.0,"
    "drawbox=x=350:y=280:w=1220:h=520:color=#0B1124@0.92:t=fill,"
    "drawbox=x=350:y=280:w=1220:h=520:color=#818CF8@0.65:t=2,"
    "drawbox=x=750:y=343:w=420:h=44:color=#6366F1@0.22:t=fill,"
    "drawbox=x=750:y=343:w=420:h=44:color=#818CF8@0.55:t=2,"
    f"drawtext=fontfile='{font_path}':text='SAME-MACHINE 1080P60 A/B BENCH':fontcolor=#C7D2FE:fontsize=17:x=(w-text_w)/2:y=356,"
    f"drawtext=fontfile='{font_path}':text='Programmatic Video at 60fps':fontcolor=#F8FAFC:fontsize=74:x=(w-text_w)/2:y=452,"
    f"drawtext=fontfile='{font_path}':text='FFmpeg filter_complex (drawbox + drawtext)':fontcolor=#94A3B8:fontsize=28:x=(w-text_w)/2:y=562,"
    "drawbox=x=490:y=673:w=940:h=18:color=#1E293B:t=fill,"
    "drawbox=x=490:y=673:w='max(18,min(940,940*t/3.0))':h=18:color=#4F82F6:t=fill,"
    "fade=t=in:st=0:d=0.45[v];"
    "sine=frequency=130.81:sample_rate=48000:duration=3.0,volume=0.14,afade=t=in:st=0:d=0.25,afade=t=out:st=2.55:d=0.45[a]"
)

cmd = [
    FFMPEG, "-y", "-hide_banner", "-loglevel", "error",
    "-filter_complex", fc,
    "-map", "[v]", "-map", "[a]",
    "-c:v", CODEC,
]
if CODEC == "libx264":
    cmd += ["-preset", "fast", "-crf", "20"]
else:
    cmd += ["-b:v", "8M"]
cmd += ["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", OUT]

subprocess.run(cmd, check=True)
