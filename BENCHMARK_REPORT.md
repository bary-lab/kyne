# Kyne Same-Machine A/B Benchmark Report (`v2.11.0` / `v3.0.0`)

> **All measurements below were captured live on the exact same Apple M5 machine with zero synthetic extrapolation.**  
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
| **Runtime Disk Footprint** | Exact on-disk footprint required to execute: single binary for `kyne`/`kyne-lite`/`ffmpeg`, isolated `.venv` for MoviePy, isolated `node_modules` (including Chromium) for Remotion |

---

## 2. Head-to-Head Same-Machine Results (1080p @ 60fps, 180 Frames)

| Engine | Visual Fidelity on Scene | Median Wall Time | Throughput | Peak RSS | 1-Frame Cold Start | Disk Footprint |
|---|---|---:|---:|---:|---:|---:|
| **`kyne` (Metal GPU + VideoToolbox)** | **Full HDR: Glass Blur + Bloom + ACES + Radial Glows** | **`0.816 s`** | **`220.6 fps`** | **`224.5 MB`** | **`121.6 ms`** | **`2.41 MiB`** |
| **`kyne-lite` (Zero-GPU CPU + VT)** | **Full HDR: Glass Blur + Bloom + ACES + Radial Glows** | **`3.487 s`** | **`51.6 fps`** | **`575.1 MB`** | **`161.5 ms`** | **`1.01 MiB`** |
| **FFmpeg `filter_complex` (HW VT)** | Flat `drawbox` only (no rounded corners, no blur, no bloom, no glow) | `0.831 s` | `216.6 fps` | `113.1 MB` | `26.8 ms` | `49.66 MiB` |
| **FFmpeg `filter_complex` (`libx264`)** | Flat `drawbox` only (no rounded corners, no blur, no bloom, no glow) | `0.599 s` | `300.5 fps` | `611.9 MB` | `26.8 ms` | `49.66 MiB` |
| **MoviePy 2.1 (Python + Pillow)** | Flat ellipses + pre-cached static card (no glass blur, no HDR bloom) | `2.034 s` | `88.5 fps` | `876.3 MB` | `584.3 ms` | `112.65 MiB` |
| **Remotion 4 (Node + Chromium)** | CSS `backdrop-filter: blur(16px)` + CSS gradients | **`21.350 s`** | **`8.4 fps`** | **`2,680.9 MB`** | **`2,149.3 ms`** | **`915.05 MiB`** |

### Raw Multi-Run Consistency
- **`kyne` (Metal GPU)**: `[0.816 s, 0.816 s, 0.818 s]` — **`< 0.3%` variance!**
- **`kyne-lite` (Pure CPU)**: `[3.414 s, 3.487 s]` — **`1.89×` faster than `v1.11.0`** (`6.577 s -> 3.487 s`) thanks to O(1) L1-cached sRGB LUTs & alpha-skip fast paths!
- **`FFmpeg` (HW VT)**: `[0.825 s, 0.831 s, 0.833 s]`
- **`FFmpeg` (`libx264`)**: `[0.574 s, 0.599 s, 0.619 s]`
- **`MoviePy 2.1`**: `[1.851 s, 2.034 s, 2.061 s]`
- **`Remotion 4`**: `[20.278 s, 21.350 s]`

---

## 3. Headline Speedup & Efficiency Ratios

### `kyne` (Metal GPU, `2.41 MiB`) vs **Remotion 4** (Node + Chromium, `915 MiB`) — True Glassmorphism Parity
- **`26.2×` Faster End-to-End Rendering** (`0.816 s / 220.6 fps` vs `21.350 s / 8.4 fps`)
- **`11.9×` Lower Peak Memory** (`224.5 MB` vs `2,680.9 MB` multi-process Chromium tree)
- **`17.7×` Faster Cold Start** (`121.6 ms` vs `2,149.3 ms` Webpack bundle + browser launch)
- **`379.5×` Smaller Runtime Disk Footprint** (`2.41 MiB` single binary vs `915.05 MiB` Node + Chromium stack)

### `kyne-lite` (Zero-GPU CPU, `1.01 MiB`) vs **Remotion 4**
- **`6.12×` Faster** (`51.6 fps` vs `8.4 fps`) with **zero GPU**
- **`4.66×` Lower Peak Memory** (`575.1 MB` vs `2,680.9 MB`)
- **`13.3×` Faster Cold Start** (`161.5 ms` vs `2,149.3 ms`)
- **`906.0×` Smaller Disk Footprint** (`1.01 MiB` vs `915.05 MiB`)

### `kyne` (Metal GPU) vs **MoviePy 2.1** & **FFmpeg `filter_complex`**
- **vs MoviePy 2.1**: **`2.49×` faster** (`220.6 fps` vs `88.5 fps`), **`3.90×` less RAM** (`224.5 MB` vs `876.3 MB`), **`4.80×` faster cold start**, and **`46.7×` smaller footprint** (`2.41 MiB` vs `112.65 MiB`) — even while MoviePy ran **without** glass backdrop blur, HDR bloom, or ACES tone mapping.
- **vs FFmpeg `filter_complex` (HW VT)**: **`kyne` Metal GPU is faster (`0.816 s` vs `0.831 s`)** and **`20.6×` smaller (`2.41 MiB` vs `49.66 MiB`)** while rendering full VisionOS frosted-glass blur, SDF rounded rectangles, specular bevel highlights, animated radial studio light washes, HDR bloom, and ACES filmic grading — whereas FFmpeg's native `drawbox` pipeline cannot render rounded corners, radial glow washes, or glass blur without slow per-pixel `geq` expressions.

---

## 4. Side-by-Side Visual A/B Comparison (Actual Decoded MP4 Frames at `t = 1.50s`)

Every quadrant below is an actual frame decoded from each engine's encoded H.264 MP4 output at `t = 1.50s` via macOS `AVAssetImageGenerator`, composited directly by `kyne`:

![Same-Machine Side-by-Side A/B Visual Comparison](./docs/assets/ab_visual_comparison.png)

### Visual Takeaways
1. **`kyne` (Top-Left)** delivers deeper obsidian contrast, luminous studio radial washes, silky quarter-res VisionOS frosted-glass blur, subtle top-edge specular card bevels, and razor-sharp analytical vector typography — matching and exceeding Remotion's browser rendering at **`26.2×` the speed** and **`1/380` the footprint**.
2. **`Remotion 4` (Top-Right)** produces clean CSS glassmorphism, but pays a massive latency (`21.35 s`), memory (`2.68 GB`), and deployment (`915 MB`) tax for bundling React + spinning up Headless Chromium.
3. **`MoviePy 2.1` (Bottom-Left)** exhibits hard unblurred background circles, softer Pillow typography, and no HDR bloom/glass blur — yet still consumes `876 MB` RAM and runs `2.49×` slower than `kyne`.
4. **`FFmpeg filter_complex` (Bottom-Right)** is fast for raw transcoding, but visually limited to sharp 90° flat boxes (`drawbox`) with no native spring choreography, glassmorphism, or filmic HDR grading.

---

## 5. Production Flagship 60fps Commercial Showcases (All 5 Flagships · H.264 & HEVC/H.265 · 360 Frames / 6.0s Each)

Beyond synthetic A/B benchmarks, here are `kyne`'s measured full 6.0-second (`360`-frame) 60fps H.264 + AAC and **native VideoToolbox HEVC/H.265 (`hvc1`/`hvcC`) + AAC** production render speeds on Apple M5:

| Flagship Commercial Showcase | Resolution & Complexity | H.264 MP4+AAC | HEVC / H.265 MP4+AAC | Pure GPU (`kyne bench`) | Peak RSS |
|---|---|---:|---:|---:|---:|
| **01 · Apple/Linear Product Launch** | `1920×1080 @60` · 3 acts, 5 VisionOS glass cards, SVG logo, precomputed bokeh, zoom-blur, ACES + HDR bloom, 8 audio tracks | **`2.32 s`** (`155.0 fps`, `8.8 MB`) | **`2.24 s`** (**`160.7 fps`**, **`6.2 MB`**, `-30%`) | **`163.9 fps`** (`6.10 ms/f`) | `230.0 MB` |
| **02 · Live Data-Viz Engine Race** | `1920×1080 @60` · 3 simultaneous animated charts (`bar_race` + `kpi` + `area`), CJK+Latin tabular typography, 4 audio tracks | **`1.91 s`** (`188.7 fps`, `7.8 MB`) | **`1.88 s`** (**`191.8 fps`**, **`5.1 MB`**, `-35%`) | **`208.2 fps`** (`4.80 ms/f`) | `173.6 MB` |
| **03 · `bary` 3D Cinema Post (2.39:1)** | `1920×1080 @60` · 38.6k-triangle `bary-pro` 3D Swiss Chronometer orbit sequence (60fps sub-frame blended), 2.4× anamorphic bloom, AgX grade, bilingual cinema subtitles | **`2.24 s`** (`161.0 fps`, `11 MB`) | **`2.23 s`** (**`161.6 fps`**, **`7.4 MB`**, `-33%`) | **`181.7 fps`** (`5.50 ms/f`) | `435.1 MB` |
| **04 · 9:16 Vertical Audio-Reactive Short** | `1080×1920 @60` · 4-pt `mesh` aurora, dot `grid`, 360° 1024-pt FFT `ring` + mirrored `bars`, `stagger=word`/`mask`, glowing `karaoke` captions, 14-track 48 kHz soundtrack | **`3.29 s`** (**`109.3 fps`**, `12 MB`) | **`3.42 s`** (`105.2 fps`, **`7.7 MB`**, `-36%`) | **`137.4 fps`** (`7.28 ms/f`) | `342.6 MB` |
| **05 · Tech Architecture Launch Film** | `1920×1080 @60` · Architectural `lines` + 3D `perspective` floor `grid`, oscilloscope `wave`, procedural `poly`/`star` nodes, glowing SVG `trim` + `tip_glow` fiber-optic pipelines | **`2.40 s`** (`150.3 fps`, `11 MB`) | **`2.38 s`** (**`151.1 fps`**, **`7.4 MB`**, `-33%`) | **`171.3 fps`** (`5.84 ms/f`) | `293.4 MB` |
| **06 · Live Video + Matte + 2.5D + Flexbox (`v4.0`)** | `1920×1080 @60` · Live hardware H.264+HEVC decode (`video`), MP4 AAC decode (`ExtAudioFile`), Typography Track Mattes, 2.5D perspective video tilt + specular glare, zero-math Flexbox HUD | **`7.36 s`** (`48.9 fps`, `12 MB`) | **`5.94 s`** (**`60.6 fps`**, **`7.8 MB`**, `-35%`) | `110.8 fps` (dual 1080p60 video decode) | `380 MB` |
| **ProRes 4444 Alpha Lower-Third (`.mov`)** | `1920×1080 @60` (120f) · `bg=transparent` 32-bit straight alpha broadcast overlay -> VideoToolbox `ap4h` | — | **`0.45 s` (`266.2 fps`, ProRes 4444 α)** | — | `180 MB` |

---

## 6. Reproducing These Benchmarks Locally

```bash
# 1. Build both tiers in release-lite
cargo build --profile release-lite -p kyne-cli --no-default-features --bin kyne-lite
cargo build --profile release-lite -p kyne-cli --bin kyne

# 2. Quick built-in telemetry on any .kyne pipeline
./target/release-lite/kyne bench examples/showcase_01_product_launch.kyne

# 3. Export H.264, HEVC/H.265, or pure-Rust GIF89a
./target/release-lite/kyne render examples/showcase_04_vertical_short.kyne --codec hevc -o short_hevc.mp4
./target/release-lite/kyne render examples/showcase_04_vertical_short.kyne -o short.gif --gif-fps 15 --gif-w 360

# 4. Run the full 6-engine same-machine A/B suite
./benchmarks/.venv/bin/python benchmarks/run_ab_suite.py
```
