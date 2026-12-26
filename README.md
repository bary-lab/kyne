# kyne `v3.0`

**AI-Native Headless GPU Programmatic Video & Motion Graphics Engine — Written in Pure Rust.**

> **One binary. Zero Chromium. Zero Node. Zero Python. Zero FFmpeg required.**  
> **`1.01 MiB` CPU Lite (`51.6 fps`) · `2.41 MiB` Metal/Vulkan/DX12 GPU (`220.6 fps`) · Native H.264 / HEVC / GIF89a · `< 1,000`-token DSL & Slim 5-Tool MCP**

English | [简体中文](./README_ZH.md) · [Benchmark Report](./BENCHMARK_REPORT.md) · [Competitor Analysis](./COMPETITOR_ANALYSIS.md) · [38-Release Iteration Log](./ITERATION_LOG.md)

![Kyne vs Legacy & Browser Stacks — Apple M5 Same-Machine Benchmarks](./docs/assets/ab_benchmark_charts.png)

---

## Why `kyne`?

Legacy programmatic video stacks force an ugly tradeoff:
- **Browser engines** (Remotion, Motion Canvas, Revideo) ship **`500–900+ MB`** of Node + Headless Chromium, burn **`2.6+ GB` RAM**, take **`1.8–4.0s`** just to launch, and struggle to break `10 fps` at 1080p60 with glassmorphism.
- **FFmpeg `filter_complex`** is fast for transcoding, but its arcane filtergraph strings break LLMs and lack native SDF rounded cards, spring physics, frosted-glass blur, mesh auroras, SVG trim paths, kinetic typography, dynamic charts, or filmic HDR grading.
- **Python / MoviePy** runs single-core CPU rasterization inside a `110+ MB` runtime with no GPU shaders, no FFT audio reactivity, and no broadcast autofix QC.

**`kyne`** collapses the entire motion-graphics, GPU shader, 1024-pt FFT audio-reactive, multi-track DSP, and hardware H.264/HEVC/GIF89a encoding pipeline into **a single native Rust binary** designed from day one for both **human motion designers** and **autonomous AI agents**.

---

## Same-Machine Verified Benchmarks (Apple M5 · 1080p @ 60fps · 180 Frames)

Measured live on Apple M5 (10-core CPU / 10-core Metal GPU, 24 GB RAM), warmed median of 2–3 runs, with full process-tree RSS polling ([reproducible harness](./benchmarks/run_ab_suite.py) · [full report](./BENCHMARK_REPORT.md)):

| Engine | Visual Fidelity | Median Wall (180f) | Throughput | Peak RSS | 1-Frame Cold Start | Runtime Footprint |
|---|---|---:|---:|---:|---:|---:|
| **`kyne` (Metal GPU + VideoToolbox)** | **Full HDR: Glass Blur + Bloom + ACES + Radial Glows** | **`0.816 s`** | **`220.6 fps`** | **`224.5 MB`** | **`121.6 ms`** | **`2.41 MiB`** |
| **`kyne-lite` (Zero-GPU CPU + VT)** | **Full HDR: Glass Blur + Bloom + ACES + Radial Glows** | **`3.487 s`** | **`51.6 fps`** | **`575.1 MB`** | **`161.5 ms`** | **`1.01 MiB`** |
| **FFmpeg `filter_complex` (HW VT)** | Flat `drawbox` only (no rounded cards, blur, glow, bloom) | `0.831 s` | `216.6 fps` | `113.1 MB` | `26.8 ms` | `49.66 MiB` |
| **FFmpeg `filter_complex` (`libx264`)** | Flat `drawbox` only (no rounded cards, blur, glow, bloom) | `0.599 s` | `300.5 fps` | `611.9 MB` | `26.8 ms` | `49.66 MiB` |
| **MoviePy 2.1 (Python + Pillow)** | Flat ovals + pre-cached card (no glass blur, no bloom) | `2.034 s` | `88.5 fps` | `876.3 MB` | `584.3 ms` | `112.65 MiB` |
| **Remotion 4 (Node + Chromium)** | CSS `backdrop-filter: blur(16px)` + gradients | `21.350 s` | `8.4 fps` | `2,680.9 MB` | `2,149.3 ms` | `915.05 MiB` |

- **vs Remotion 4 (Chromium Glass)**: **`26.2×` faster**, **`11.9×` less RAM**, **`17.7×` faster cold start**, **`379.5×` smaller footprint**.
- **Even `kyne-lite` (`1.01 MiB`, zero GPU)** is **`6.12×` faster**, **`4.66×` less RAM**, **`13.3×` faster cold start**, and **`906×` smaller** than Remotion 4!
- **Cross-tier visual parity (`kyne diff`)**: `kyne-lite` CPU matches `kyne` Metal GPU at **`39.9–40.9 dB PSNR` (`0.97–0.993 RGB SSIM`)** across full 1080p/9:16 commercial scenes.

### Side-by-Side Visual A/B Comparison (Actual Decoded MP4 Frames at `t = 1.50s`)

![Same-Machine Side-by-Side A/B Visual Comparison](./docs/assets/ab_visual_comparison.png)

---

## Five Commercial-Grade 60fps Flagship Showcases

All five 6.0-second (`360`-frame) 60fps commercial films below pass `kyne eval` (including WCAG 2.1 contrast) with **0 issues** and render full H.264 / HEVC + AAC MP4 at **`105–192 fps`** (**`1.8×–3.2×` faster than real-time**):

### 1. Apple / Linear Product Launch Film — `160.7 fps` HEVC (`2.24 s` · `6.2 MB`) / `155.0 fps` H.264
> 3 acts · 5 VisionOS frosted-glass cards with top-edge specular rim bevels · SVG marks · precomputed bokeh particles · zoom-blur transitions · ACES + quarter-res HDR bloom · 8-track procedural sound design ([`examples/showcase_01_product_launch.kyne`](./examples/showcase_01_product_launch.kyne))

![Showcase 01: Apple / Linear Product Launch Contact Sheet](./docs/assets/showcase_01_final.png)

### 2. Dynamic Data-Visualization Race & Telemetry Dashboard — `191.8 fps` HEVC (`1.88 s` · `5.1 MB`) / `208.2 fps` Pure GPU
> Synchronized `bar_race` (smooth continuous pairwise-sigmoid rank overtaking) + `kpi` counter + `area` sparkline · optical CJK+Latin mixed typography & tabular numerals · multi-core parallel chart rasterization ([`examples/showcase_02_data_race.kyne`](./examples/showcase_02_data_race.kyne))

![Showcase 02: Dynamic Data-Viz Engine Race Contact Sheet](./docs/assets/showcase_02_final.png)

### 3. Cinema 2.39:1 3D Post-Compositing (`bary` × `kyne`) — `161.6 fps` HEVC (`2.23 s` · `7.4 MB`) / `181.7 fps` Pure GPU
> Seamless ingestion of photorealistic 38.6k-triangle 3D path-traced frame sequences from [`bary`](../bary) · GPU bilinear sub-frame 60fps interpolation · AgX filmic grade · 2.4× anamorphic lens bloom · bilingual IMAX cinema subtitles · orchestral synth score ([`examples/showcase_03_bary_cinema.kyne`](./examples/showcase_03_bary_cinema.kyne))

![Showcase 03: Bary 3D + Kyne Cinema Post-Compositing Contact Sheet](./docs/assets/showcase_03_final.png)

### 4. `9:16` Vertical Audio-Reactive Viral Short (`1080×1920 @ 60fps`) — `109.3 fps` H.264 / `105.2 fps` HEVC (`7.7 MB`) + GIF89a
> 4-point domain-warped organic `mesh` aurora · dot-matrix `grid` · real-time 1024-pt Radix-2 FFT 360° symmetric `ring` & mirrored spectrum `bars` · word-staggered (`stagger=word`) & baseline-masked (`stagger=mask`) bilingual kinetic typography · word-by-word glowing `karaoke` captions synced to a 14-track 48 kHz soundtrack ([`examples/showcase_04_vertical_short.kyne`](./examples/showcase_04_vertical_short.kyne))

![Showcase 04: 9:16 Vertical Audio-Reactive Short Contact Sheet](./docs/assets/showcase_04_final.png)

### 5. Stripe / Vercel Technical Architecture Launch Film — `151.1 fps` HEVC (`2.38 s` · `7.4 MB`) / `171.3 fps` Pure GPU
> Architectural blueprint `grid style=lines` transitioning into a scrolling 3D vanishing-horizon `grid style=perspective` floor · live oscilloscope `audio_viz wave` · procedural `poly`/`star` stage emblems · After Effects-grade SVG Trim Paths (`trim_start`/`trim_end` + glowing `tip_glow=true` fiber-optic laser beads) · curved AI autofix feedback loop ([`examples/showcase_05_tech_architecture.kyne`](./examples/showcase_05_tech_architecture.kyne))

![Showcase 05: Tech Architecture Trim-Path Launch Film Contact Sheet](./docs/assets/showcase_05_final.png)

---

## Core Capabilities (`v3.0`)

| Subsystem | Implementation Highlights |
|---|---|
| **Two Extreme Tiers** | `kyne-lite` (`1.01 MiB`, pure CPU zero-GPU w/ L1-cached exact sRGB LUTs — `51.6 fps`) & `kyne` (`2.41 MiB`, unified `wgpu 30` Metal / Vulkan / DX12 compute shaders — `220.6 fps`) |
| **GPU Shader Pipeline** | Linear-light HDR `f32` compositing, tight bounding-box workgroup scissoring, triple-buffered async readback + zero-alloc NV12 ring, quarter-res VisionOS frosted-glass blur & anamorphic HDR bloom, 4-point organic `mesh` aurora & `dots`/`lines`/`perspective` `grid` shaders, precomputed GPU particles, GPU-native bilinear 3D sequence blending, GPU-direct BT.709 NV12 packing, ACES & AgX tone mapping |
| **Kinetic Motion & Vector** | Analytical closed-form Spring physics, exact Newton-Raphson Cubic Bézier, cycle-safe `Affine2D` parent-child hierarchy, shutter-angle motion blur; **Kinetic Typography** (`stagger=char\|word\|mask`, word-by-word glowing `karaoke` + `highlight`, additive optical `glow`); **After Effects SVG Trim Paths** (`trim_start`/`trim_end` + luminous `tip_glow=true`) + procedural `poly`/`star` shapes; analytical scanline rasterizer, optical CJK+Latin typography, full zero-dep SVG |
| **Audio-Reactive FFT & DSP** | Zero-dep 1024-pt Hann-windowed Radix-2 Cooley-Tukey FFT (`audio_viz`: `bars`, `wave`, 360° `ring` driven by the real 48 kHz mix), 8 procedural motion-design synths, WAV resampling, Biquad LP/HP EQ, broadcast soft-knee limiter |
| **Pro Multi-Format Delivery** | Pure-Rust FastStart ISO-BMFF MP4 muxer + native macOS VideoToolbox **H.264 (`avc1`) & HEVC/H.265 (`hvc1`/`hvcC` — 30%–36% smaller)** + AudioToolbox AAC-LC FFI, zero-dep pure-Rust **Animated GIF89a** (Median-Cut 256-color palette + Floyd-Steinberg dither + LZW), **PNG Frame Sequence** export (`-o dir/f_%04d.png`), plus optional `--encoder ffmpeg` fallback |
| **Modular DSL & Auto-Reframe** | `< 1,000`-token Kyne-Pipe `.kyne` DSL & JSON IR, cycle-safe `include "brand.kyne"` file composition sharing `let` variables, and one-flag **`--aspect 9:16\|1:1\|4:5\|16:9\|21:9`** smart auto-reframing (full-bleed backdrop cover + centered foreground scaling) |
| **AI-Native Closed Loop** | Slim 5-tool MCP stdio JSON-RPC 2.0 server (`< 1,000` tokens total schema), deterministic 6-axis `eval --autofix` QC (black frames, silent audio, text/pill/safe-area/overlap clipping, A/V sync drift, overexposure, **WCAG 2.1 contrast ratio**), and **`kyne diff`** perceptual visual regression (`PSNR`, RGB 3-channel `SSIM`, `MAE`, heatmap diff PNG) |

---

## Quick Start

### 1. Build Both Tiers (`release-lite`)

```bash
# Ultra-light zero-GPU CPU tier (1.01 MiB)
cargo build --profile release-lite -p kyne-cli --no-default-features --bin kyne-lite

# Full wgpu (Metal / Vulkan / DX12) GPU tier (2.41 MiB)
cargo build --profile release-lite -p kyne-cli --bin kyne
```

### 2. Evaluate, Preview, Render (H.264 / HEVC / GIF / Reframe), Diff & Benchmark

```bash
# Deterministic 6-axis QC (including WCAG 2.1 contrast) + automatic repair
./target/release-lite/kyne eval examples/showcase_04_vertical_short.kyne --autofix

# Export a 6-frame visual Contact Sheet PNG (in ~180–300 ms!)
./target/release-lite/kyne preview examples/showcase_05_tech_architecture.kyne -o sheet.png --cols 3 --rows 2

# Render FastStart H.264 or 35%-smaller native HEVC/H.265 + AAC MP4 (zero FFmpeg needed!)
./target/release-lite/kyne render examples/showcase_01_product_launch.kyne --codec hevc -o launch_hevc.mp4

# Export zero-dependency pure-Rust Animated GIF89a or PNG Frame Sequence
./target/release-lite/kyne render examples/showcase_04_vertical_short.kyne -o preview.gif --gif-fps 15 --gif-w 360
./target/release-lite/kyne render examples/showcase_05_tech_architecture.kyne --aspect 9:16 -o reframe_shorts.mp4

# Perceptual visual regression diff (PSNR, RGB SSIM, MAE + amplified heatmap PNG)
./target/release-lite/kyne diff v1.kyne v2.kyne --frame 150 -o diff_heatmap.png

# Built-in telemetry benchmark (FPS, cold start, Peak RSS, binary size)
./target/release-lite/kyne bench examples/showcase_02_data_race.kyne

# Print the entire < 1,000-token Kyne-Pipe DSL reference for LLM prompting
./target/release-lite/kyne spec
```

---

## AI-Native Slim MCP Server (5 Tools · `< 1,000` Tokens)

Drop `kyne mcp` directly into Claude Code, Cursor, or Antigravity:

```json
{
  "mcpServers": {
    "kyne": {
      "command": "/path/to/kyne/target/release-lite/kyne",
      "args": ["mcp"]
    }
  }
}
```

Exposed tools (total `tools/list` JSON schema strictly `< 1,000` tokens, verified by unit test):
1. `kyne_spec` — returns the compact `< 1,000`-token Kyne-Pipe DSL spec.
2. `kyne_eval` — runs deterministic 6-axis QC (`black_frame`, `silent_audio`, `text_clip`/`pill_overflow`/`overlap`, `av_sync_drift`, `overexposure`, `low_contrast`) with optional `autofix: true`.
3. `kyne_preview` — renders a multi-frame Contact Sheet PNG for multimodal visual verification.
4. `kyne_render` — encodes final MP4 (H.264/HEVC + AAC), Animated GIF89a, PNG/sequence, or WAV audio.
5. `kyne_inspect` — inspects canvas/layer/sequence/encoder metadata without rendering.

---

## Seamless 3D Cinema Pipeline (`bary` → `kyne`)

`kyne`'s `seq` directive ingests natural-sorted PNG frame sequences (such as path-traced 3D renders from `bary-pro`) directly onto GPU with sub-frame bilinear temporal blending:

```text
seq chrono dir="examples/assets/bary_chronometer_seq" fps=4.0 x=960 y=540 w=1920 h=1080 fit=cover
grade agx exp=1.06 contrast=1.08 sat=1.06 vig=0.34 grain=0.010 chroma=0.0016 bloom=0.38:0.72:2.4 letterbox=2.39
```

See [`examples/generate_bary_3d_sequence.py`](./examples/generate_bary_3d_sequence.py) for a read-only workflow generating a 24-frame Swiss Chronometer 3D orbit sequence with `bary-pro` and compositing it at **`161.6 fps` HEVC (`181.7 fps` pure GPU)** in `kyne`.

---

## Workspace Architecture (7 Acyclic Rust 2024 Crates)

```
crates/
├── kyne-core     # Scene IR, Kyne-Pipe DSL + cycle-safe `include`, smart `reframe`, <1k spec, Spring/Bézier, L1 sRGB LUTs
├── kyne-vector   # Analytical scanline rasterizer, Trim Paths, multi-weight CJK+Latin font engine, zero-dep SVG
├── kyne-audio    # 48 kHz f32 DSP mixer, 1024-pt Radix-2 FFT, 8 synths, Biquad EQ, broadcast limiter, WAV I/O
├── kyne-cpu      # Linear HDR CPU compositor, mesh/grid/karaoke/audio_viz, quarter-res glass/bloom, charts, WCAG eval --autofix
├── kyne-gpu      # Optional wgpu 30 compute compositor (Metal/Vulkan/DX12), tight scissor, triple-buffered NV12 pack
├── kyne-encode   # Pure-Rust FastStart ISO-BMFF MP4 (H.264/HEVC) + pure-Rust GIF89a + Apple VT/AT FFI + FFmpeg fallback
└── kyne-cli      # Dual binaries (`kyne` & `kyne-lite`), Slim 5-tool MCP server, `bench`, RGB-SSIM `diff`, 11-test chaos suite
```

## Verification & Quality Gates

```bash
# Full workspace unit + 11 adversarial chaos/feature/MCP/reframe/parity tests (39/39)
RUSTFLAGS="-D warnings" cargo test --workspace

# Zero-GPU `kyne-lite` tier tests (12/12)
RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features

# Zero-warning strict Clippy across all targets
cargo clippy --workspace --all-targets -- -D warnings
```

## License

Dual-licensed under `MIT OR Apache-2.0`.
