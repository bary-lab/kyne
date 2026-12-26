# Kyne Same-Machine A/B Benchmark Report

> **All measurements below were captured live on the exact same machine with zero synthetic extrapolation.**  
> Reproducible harness: [`benchmarks/run_ab_suite.py`](./benchmarks/run_ab_suite.py) · Raw data: [`benchmarks/results.json`](./benchmarks/results.json)

![Kyne vs Legacy & Browser Stacks — Apple M5 Benchmark Charts](./docs/assets/ab_benchmark_charts.png)

---

## 1. Test Environment & Methodology

| Parameter | Specification |
|---|---|
| **Machine** | Apple Silicon **Apple M5** (10-core CPU / 10-core Metal GPU, **24 GB** unified RAM) |
| **OS** | macOS 26.3 (`Darwin 25.3.0 arm64`) |
| **Target Scene** | `1920×1080 @ 60fps`, `3.0s` (**180 frames**), H.264 High/Main MP4 + 48 kHz stereo AAC audio |
| **Visual Workload** | Deep radial gradient background, two animated studio light washes, centered frosted-glass title card (`backdrop_blur=16`, rounded corners, specular border, drop shadow), bold gradient headline + mono pill + subtitle, animated `0% -> 100%` progress bar, synchronized 48 kHz stereo audio |
| **Timing & Memory** | Warmed median of 2–3 full end-to-end CLI runs wrapped in `/usr/bin/time -l` **plus** 50 ms live process-tree RSS polling (`ps -axo pid,ppid,rss`) so Chromium's multi-process memory tree is measured honestly |
| **1-Frame Cold Start** | Wall-clock time from process launch to writing a single `1920×1080` PNG frame (`frame 90`) to disk |
| **Runtime Disk Footprint** | Exact on-disk footprint required to execute: single binary for `kyne`/`kyne-lite`/`ffmpeg`, isolated `.venv` for MoviePy, isolated `node_modules` (including Chromium Headless Shell) for Remotion |

---

## 2. Head-to-Head Same-Machine Results (1080p @ 60fps, 180 Frames)

| Engine | Visual Fidelity on Scene | Median Wall Time | Throughput | Peak RSS | 1-Frame Cold Start | Disk Footprint |
|---|---|---:|---:|---:|---:|---:|
| **`kyne` (Metal GPU + VideoToolbox)** | **Full HDR: Glass Blur + Bloom + ACES + Radial Glows** | **`0.816 s`** | **`220.6 fps`** | **`222.7 MB`** | **`133.5 ms`** | **`2.33 MiB`** |
| **`kyne-lite` (Zero-GPU CPU + VT)** | **Full HDR: Glass Blur + Bloom + ACES + Radial Glows** | **`6.577 s`** | **`27.4 fps`** | **`611.2 MB`** | **`228.0 ms`** | **`0.95 MiB`** |
| **FFmpeg `filter_complex` (HW VT)** | Flat `drawbox` only (no rounded corners, no blur, no bloom, no glow) | `0.829 s` | `217.1 fps` | `115.6 MB` | `27.5 ms` | `49.66 MiB` |
| **FFmpeg `filter_complex` (`libx264`)** | Flat `drawbox` only (no rounded corners, no blur, no bloom, no glow) | `0.772 s` | `233.2 fps` | `612.7 MB` | `27.5 ms` | `49.66 MiB` |
| **MoviePy 2.1 (Python + Pillow)** | Flat ellipses + pre-cached static card (no glass blur, no HDR bloom) | `2.162 s` | `83.3 fps` | `900.9 MB` | `129.5 ms` | `112.65 MiB` |
| **Remotion 4 (Node + Chromium)** | CSS `backdrop-filter: blur(16px)` + CSS gradients | **`18.974 s`** | **`9.5 fps`** | **`2,614.4 MB`** | **`1,796.1 ms`** | **`915.05 MiB`** |

### Raw Multi-Run Consistency
- **`kyne` (Metal GPU)**: `[0.814 s, 0.816 s, 0.820 s]` — `< 0.7%` variance
- **`kyne-lite` (Pure CPU)**: `[6.255 s, 6.577 s]`
- **`FFmpeg` (HW VT)**: `[0.824 s, 0.829 s, 0.832 s]`
- **`FFmpeg` (`libx264`)**: `[0.772 s, 0.772 s, 0.778 s]`
- **`MoviePy 2.1`**: `[2.147 s, 2.162 s, 2.170 s]`
- **`Remotion 4`**: `[18.763 s, 18.974 s]`

---

## 3. Headline Speedup & Efficiency Ratios

### `kyne` (Metal GPU, `2.33 MiB`) vs **Remotion 4** (Node + Chromium, `915 MiB`) — True Glassmorphism Parity
- **`23.3×` Faster End-to-End Rendering** (`0.816 s / 220.6 fps` vs `18.974 s / 9.5 fps`)
- **`11.7×` Lower Peak Memory** (`222.7 MB` vs `2,614.4 MB` multi-process Chromium tree)
- **`13.5×` Faster Cold Start** (`133.5 ms` vs `1,796.1 ms` Webpack bundle + browser launch)
- **`392.6×` Smaller Runtime Disk Footprint** (`2.33 MiB` single binary vs `915.05 MiB` Node + Chromium stack)

### `kyne-lite` (Zero-GPU CPU, `0.95 MiB`) vs **Remotion 4**
- **`2.88×` Faster** (`27.4 fps` vs `9.5 fps`) with **zero GPU**
- **`4.28×` Lower Peak Memory** (`611.2 MB` vs `2,614.4 MB`)
- **`7.88×` Faster Cold Start** (`228.0 ms` vs `1,796.1 ms`)
- **`967.3×` Smaller Disk Footprint** (`0.946 MiB` vs `915.05 MiB`)

### `kyne` (Metal GPU) vs **MoviePy 2.1** & **FFmpeg `filter_complex`**
- **vs MoviePy 2.1**: **`2.65×` faster** (`220.6 fps` vs `83.3 fps`), **`4.05×` less RAM** (`222.7 MB` vs `900.9 MB`), and **`48.3×` smaller footprint** (`2.33 MiB` vs `112.65 MiB`) — even while MoviePy ran **without** glass backdrop blur, HDR bloom, or ACES tone mapping.
- **vs FFmpeg `filter_complex` (HW VT)**: **`kyne` Metal GPU is slightly faster (`0.816 s` vs `0.829 s`)** and **`21.3×` smaller (`2.33 MiB` vs `49.66 MiB`)** while rendering full VisionOS frosted-glass blur, SDF rounded rectangles, specular bevel highlights, animated radial studio light washes, HDR bloom, and ACES filmic grading — whereas FFmpeg's native `drawbox` pipeline cannot render rounded corners, radial glow washes, or glass blur without slow per-pixel `geq` expressions (and `drawbox` `w=` didn't animate per-frame).

---

## 4. Side-by-Side Visual A/B Comparison (Actual Decoded MP4 Frames at `t = 1.50s`)

Every quadrant below is an actual frame decoded from each engine's encoded H.264 MP4 output at `t = 1.50s` via macOS `AVAssetImageGenerator`, composited directly by `kyne`:

![Same-Machine Side-by-Side A/B Visual Comparison](./docs/assets/ab_visual_comparison.png)

### Visual Takeaways
1. **`kyne` (Top-Left)** delivers deeper obsidian contrast, luminous studio radial washes, silky quarter-res VisionOS frosted-glass blur, subtle top-edge specular card bevels, and razor-sharp analytical vector typography — matching and exceeding Remotion's browser rendering at **`23.3×` the speed** and **`1/393` the footprint**.
2. **`Remotion 4` (Top-Right)** produces clean CSS glassmorphism, but pays a massive latency, memory (`2.6 GB`), and deployment (`915 MB`) tax for bundling React + spinning up Headless Chromium.
3. **`MoviePy 2.1` (Bottom-Left)** exhibits hard unblurred background circles, softer Pillow typography, and no HDR bloom/glass blur — yet still consumes `901 MB` RAM and runs `2.65×` slower than `kyne`.
4. **`FFmpeg filter_complex` (Bottom-Right)** is fast for raw transcoding, but visually limited to sharp 90° flat boxes (`drawbox`) with no native spring choreography, glassmorphism, or filmic HDR grading.

---

## 5. Production Flagship 1080p @ 60fps Commercial Showcases (360 Frames / 6.0s Each)

Beyond synthetic A/B benchmarks, here are `kyne`'s measured full 6.0-second (`360`-frame) 1080p60 H.264 + AAC MP4 production render speeds on Apple M5:

| Flagship Commercial Showcase | Complexity | Full MP4+AAC Wall Time | Throughput | Pure GPU Render | Peak RSS |
|---|---|---:|---:|---:|---:|
| **01 · Apple/Linear Product Launch** | 3 acts, 5 VisionOS glass cards, SVG logo, bokeh particles, zoom-blur transitions, ACES + HDR bloom, 8 audio tracks | **`3.07 s`** | **`117.3 fps`** | `124.9 fps` (`8.01 ms/f`) | `225.4 MB` |
| **02 · Live Data-Viz Engine Race** | 3 simultaneous animated charts (`bar_race` + `kpi` + `area`), smooth rank overtaking, CJK+Latin tabular typography, 4 audio tracks | **`3.83 s`** | **`93.9 fps`** | `96.6 fps` (`10.35 ms/f`) | `172.5 MB` |
| **03 · `bary` 3D Cinema Post (2.39:1)** | 38.6k-triangle `bary-pro` 3D Swiss Chronometer orbit sequence (60fps sub-frame blended), 2.4× anamorphic bloom, AgX grade, bilingual cinema subtitles, orchestral score | **`2.77 s`** | **`130.0 fps`** | `130.9 fps` (`7.64 ms/f`) | `397.8 MB` |

---

## 6. Reproducing These Benchmarks Locally

```bash
# 1. Build both tiers in release-lite
cargo build --profile release-lite -p kyne-cli --no-default-features --bin kyne-lite
cargo build --profile release-lite -p kyne-cli --bin kyne

# 2. Quick built-in telemetry on any .kyne pipeline
./target/release-lite/kyne bench examples/showcase_01_product_launch.kyne

# 3. Run the full 6-engine same-machine A/B suite
./benchmarks/.venv/bin/python benchmarks/run_ab_suite.py
```
