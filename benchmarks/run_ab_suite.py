#!/usr/bin/env python3
"""Fair Same-Machine A/B Benchmark Suite:
kyne (Metal GPU) & kyne-lite (CPU) vs FFmpeg (HW & libx264) vs MoviePy 2 vs Remotion 4.
Measures: Wall Time (s), 1080p60 FPS, Peak RSS (MB), Cold-Start (ms), and Runtime Disk Footprint (MB).
"""
import json
import os
import platform
import re
import subprocess
import sys
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BENCH = ROOT / "benchmarks"
OUT_DIR = BENCH / "out"
OUT_DIR.mkdir(parents=True, exist_ok=True)

KYNE = ROOT / "target/release-lite/kyne"
KYNE_LITE = ROOT / "target/release-lite/kyne-lite"
VENV_PY = BENCH / ".venv/bin/python"
SCENE_KYNE = BENCH / "scene_ab.kyne"
REMOTION_DIR = BENCH / "remotion-bench"

import imageio_ffmpeg
FFMPEG_BIN = Path(imageio_ffmpeg.get_ffmpeg_exe())


def dir_size_bytes(path: Path) -> int:
    if path.is_file():
        return path.stat().st_size
    total = 0
    for root, _, files in os.walk(path):
        for f in files:
            fp = os.path.join(root, f)
            try:
                if not os.path.islink(fp):
                    total += os.path.getsize(fp)
            except OSError:
                pass
    return total


def sample_tree_rss_kb(root_pid: int) -> int:
    """Sum RSS (in KB) of root_pid and all its descendant processes (crucial for Chromium/Remotion!)."""
    try:
        out = subprocess.check_output(["ps", "-axo", "pid=,ppid=,rss="], text=True)
    except Exception:
        return 0
    children = {}
    rss_map = {}
    for line in out.splitlines():
        parts = line.split()
        if len(parts) != 3:
            continue
        try:
            pid, ppid, rss = int(parts[0]), int(parts[1]), int(parts[2])
        except ValueError:
            continue
        children.setdefault(ppid, []).append(pid)
        rss_map[pid] = rss
    total = 0
    stack = [root_pid]
    seen = set()
    while stack:
        p = stack.pop()
        if p in seen:
            continue
        seen.add(p)
        total += rss_map.get(p, 0)
        stack.extend(children.get(p, []))
    return total


def run_timed(cmd, cwd=None, env=None):
    """Run command via `/usr/bin/time -l` while sampling full process-tree RSS every 50ms."""
    full_cmd = ["/usr/bin/time", "-l"] + [str(c) for c in cmd]
    t0 = time.perf_counter()
    proc = subprocess.Popen(
        full_cmd,
        cwd=str(cwd) if cwd else None,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    peak_tree_kb = 0
    stop_flag = threading.Event()

    def monitor():
        nonlocal peak_tree_kb
        while not stop_flag.is_set():
            if proc.poll() is not None:
                break
            rss = sample_tree_rss_kb(proc.pid)
            if rss > peak_tree_kb:
                peak_tree_kb = rss
            time.sleep(0.05)

    t_mon = threading.Thread(target=monitor, daemon=True)
    t_mon.start()
    stdout, stderr = proc.communicate()
    elapsed = time.perf_counter() - t0
    stop_flag.set()
    t_mon.join(timeout=1.0)

    if proc.returncode != 0:
        raise RuntimeError(f"Command failed ({proc.returncode}): {cmd}\nSTDOUT:\n{stdout}\nSTDERR:\n{stderr}")

    # macOS `/usr/bin/time -l` reports `maximum resident set size` in bytes!
    m = re.search(r"(\d+)\s+maximum resident set size", stderr)
    rusage_mb = (int(m.group(1)) / (1024 * 1024)) if m else 0.0
    tree_mb = peak_tree_kb / 1024.0
    peak_rss_mb = max(rusage_mb, tree_mb)
    return {
        "wall_s": round(elapsed, 3),
        "rusage_mb": round(rusage_mb, 1),
        "tree_rss_mb": round(tree_mb, 1),
        "peak_rss_mb": round(peak_rss_mb, 1),
        "stderr_tail": stderr.strip().splitlines()[-5:],
    }


def measure_cold_start_ms(cmd, cwd=None):
    # Warm OS Mach-O Gatekeeper/dyld cache once with a quick no-op, then measure real 1-frame cold start
    t0 = time.perf_counter()
    subprocess.run([str(c) for c in cmd], cwd=str(cwd) if cwd else None, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return round((time.perf_counter() - t0) * 1000.0, 1)


def main():
    # Touch freshly-built Mach-O binaries once (--version) so macOS AMFI first-launch scan doesn't skew cold-start
    for b in (KYNE, KYNE_LITE):
        subprocess.run([str(b), "--version"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    subprocess.run([str(FFMPEG_BIN), "-version"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    print("=== Measuring Runtime Disk Footprints ===")
    footprints = {
        "kyne_gpu": round(dir_size_bytes(KYNE) / (1024 * 1024), 3),
        "kyne_lite": round(dir_size_bytes(KYNE_LITE) / (1024 * 1024), 3),
        "ffmpeg_static": round(dir_size_bytes(FFMPEG_BIN) / (1024 * 1024), 2),
        "moviepy_venv": round(dir_size_bytes(BENCH / ".venv") / (1024 * 1024), 2),
        "remotion_stack": round(dir_size_bytes(REMOTION_DIR / "node_modules") / (1024 * 1024), 2),
    }
    print(json.dumps(footprints, indent=2))

    # Measure 1-frame cold start (CLI launch -> first 1080p PNG frame written to disk!)
    print("\n=== Measuring 1-Frame 1080p Cold Start (ms) ===")
    cold_starts = {}
    cold_starts["kyne_gpu"] = measure_cold_start_ms(
        [KYNE, "render", SCENE_KYNE, "--frame", "90", "-o", OUT_DIR / "cold_kyne.png"], cwd=ROOT
    )
    cold_starts["kyne_lite"] = measure_cold_start_ms(
        [KYNE_LITE, "render", SCENE_KYNE, "--frame", "90", "-o", OUT_DIR / "cold_kyne_lite.png"], cwd=ROOT
    )
    cold_starts["ffmpeg_hw"] = measure_cold_start_ms(
        [FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=c=#080D1B:s=1920x1080:d=0.02", "-frames:v", "1", OUT_DIR / "cold_ffmpeg.png"],
        cwd=ROOT,
    )
    cold_starts["moviepy"] = measure_cold_start_ms(
        [VENV_PY, "-c", "import moviepy, PIL, numpy; from PIL import Image; Image.new('RGB',(1920,1080),(8,13,27)).save('benchmarks/out/cold_moviepy.png')"],
        cwd=ROOT,
    )
    cold_starts["remotion"] = measure_cold_start_ms(
        [
            "npx", "remotion", "still", "src/index.tsx", "BenchScene",
            str(OUT_DIR / "cold_remotion.png"), "--frame=90", "--log=error",
            "--browser-executable=/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "--chrome-mode=chrome-for-testing",
        ],
        cwd=REMOTION_DIR,
    )
    print(json.dumps(cold_starts, indent=2))

    # Run full 180-frame 1080p @ 60fps MP4 benchmarks
    benchmarks = []

    def bench_one(key, label, cmd, out_mp4, footprint_mb, cold_ms, cwd=ROOT, runs=3):
        print(f"\n>>> Running {label} ({runs} runs, taking median) ...")
        samples = []
        for r in range(runs):
            samples.append(run_timed(cmd, cwd=cwd))
        samples.sort(key=lambda s: s["wall_s"])
        res = samples[len(samples) // 2]
        fps = round(180.0 / max(res["wall_s"], 1e-4), 1)
        mp4_kb = round(Path(out_mp4).stat().st_size / 1024.0, 1)
        entry = {
            "key": key,
            "label": label,
            "wall_s": res["wall_s"],
            "all_wall_s": [s["wall_s"] for s in samples],
            "fps": fps,
            "peak_rss_mb": res["peak_rss_mb"],
            "rusage_mb": res["rusage_mb"],
            "tree_rss_mb": res["tree_rss_mb"],
            "cold_start_ms": cold_ms,
            "footprint_mb": footprint_mb,
            "mp4_kb": mp4_kb,
            "mp4_path": str(out_mp4),
        }
        print(f"    median wall={entry['wall_s']}s (runs={entry['all_wall_s']}) | fps={entry['fps']} | peak_rss={entry['peak_rss_mb']} MB | cold={cold_ms}ms | footprint={footprint_mb} MB | mp4={mp4_kb} KB")
        benchmarks.append(entry)

    bench_one(
        "kyne_gpu",
        "Kyne (Metal GPU + VideoToolbox)",
        [KYNE, "render", SCENE_KYNE, "-o", OUT_DIR / "ab_kyne_gpu.mp4"],
        OUT_DIR / "ab_kyne_gpu.mp4",
        footprints["kyne_gpu"],
        cold_starts["kyne_gpu"],
    )
    bench_one(
        "kyne_lite",
        "Kyne Lite (Pure CPU + VideoToolbox)",
        [KYNE_LITE, "render", SCENE_KYNE, "-o", OUT_DIR / "ab_kyne_lite.mp4"],
        OUT_DIR / "ab_kyne_lite.mp4",
        footprints["kyne_lite"],
        cold_starts["kyne_lite"],
        runs=2,
    )
    bench_one(
        "ffmpeg_hw",
        "FFmpeg filter_complex (VideoToolbox HW)",
        [VENV_PY, BENCH / "bench_ffmpeg.py", OUT_DIR / "ab_ffmpeg_hw.mp4", "h264_videotoolbox"],
        OUT_DIR / "ab_ffmpeg_hw.mp4",
        footprints["ffmpeg_static"],
        cold_starts["ffmpeg_hw"],
    )
    bench_one(
        "ffmpeg_x264",
        "FFmpeg filter_complex (libx264 fast)",
        [VENV_PY, BENCH / "bench_ffmpeg.py", OUT_DIR / "ab_ffmpeg_x264.mp4", "libx264"],
        OUT_DIR / "ab_ffmpeg_x264.mp4",
        footprints["ffmpeg_static"],
        cold_starts["ffmpeg_hw"],
    )
    bench_one(
        "moviepy",
        "MoviePy 2.1 (Python + Pillow + FFmpeg)",
        [VENV_PY, BENCH / "bench_moviepy.py", OUT_DIR / "ab_moviepy.mp4"],
        OUT_DIR / "ab_moviepy.mp4",
        footprints["moviepy_venv"],
        cold_starts["moviepy"],
    )
    bench_one(
        "remotion",
        "Remotion 4 (Node + React + Chromium)",
        [
            "npx", "remotion", "render", "src/index.tsx", "BenchScene",
            str(OUT_DIR / "ab_remotion.mp4"),
            "--codec=h264", "--pixel-format=yuv420p", "--log=error",
            "--browser-executable=/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "--chrome-mode=chrome-for-testing",
        ],
        OUT_DIR / "ab_remotion.mp4",
        footprints["remotion_stack"],
        cold_starts["remotion"],
        cwd=REMOTION_DIR,
        runs=2,
    )

    hw_chip = subprocess.check_output(["sysctl", "-n", "machdep.cpu.brand_string"], text=True).strip()
    mem_gb = round(int(subprocess.check_output(["sysctl", "-n", "hw.memsize"], text=True).strip()) / (1024**3))
    report = {
        "machine": {
            "chip": hw_chip,
            "ram_gb": mem_gb,
            "os": f"macOS {platform.mac_ver()[0]} ({platform.machine()})",
            "scene": "1920x1080 @ 60fps, 3.0s (180 frames), H.264 MP4 + AAC audio",
        },
        "footprints_mb": footprints,
        "cold_starts_ms": cold_starts,
        "results": benchmarks,
    }
    res_path = BENCH / "results.json"
    res_path.write_text(json.dumps(report, indent=2))
    print(f"\nSaved benchmark report -> {res_path}")


if __name__ == "__main__":
    main()
