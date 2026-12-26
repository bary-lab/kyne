# kyne

**AI-Native Headless GPU Programmatic Video & Motion Graphics Engine — Written in Pure Rust.**

> **One binary. Zero Chromium. Zero Node. Zero Python. Zero FFmpeg required.**  
> **`969 KiB` CPU Lite · `2.33 MiB` Metal/Vulkan/DX12 GPU · `220.6 fps` 1080p60 · `< 1,000`-token DSL & Slim 5-Tool MCP**

English | [简体中文](./README_ZH.md) · [Benchmark Report](./BENCHMARK_REPORT.md) · [Competitor Analysis](./COMPETITOR_ANALYSIS.md) · [Iteration Log](./ITERATION_LOG.md)

![Kyne vs Legacy & Browser Stacks — Apple M5 Same-Machine Benchmarks](./docs/assets/ab_benchmark_charts.png)

---

## Why `kyne`?

Legacy programmatic video stacks force an ugly tradeoff:
- **Browser engines** (Remotion, Motion Canvas, Revideo) ship **`500–900+ MB`** of Node + Headless Chromium, burn **`2.6+ GB` RAM**, take **`1.8–4.0s`** just to launch, and struggle to break `10 fps` at 1080p60 with glassmorphism.
- **FFmpeg `filter_complex`** is fast for transcoding, but its arcane filtergraph strings break LLMs and lack native SDF rounded cards, spring physics, frosted-glass blur, CJK/Latin typography, dynamic charts, or filmic HDR grading.
- **Python / MoviePy** runs single-core CPU rasterization inside a `110+ MB` runtime with no GPU shaders or broadcast autofix QC.

**`kyne`** collapses the entire motion-graphics, compositing, audio DSP, and hardware MP4 encoding pipeline into **a single native Rust binary** designed from day one for both **human motion designers** and **autonomous AI agents**.

---

## Same-Machine Verified Benchmarks (Apple M5 · 1080p @ 60fps · 180 Frames)

Measured live on Apple M5 (10-core CPU / 10-core Metal GPU, 24 GB RAM), warmed median of 2–3 runs, with full process-tree RSS polling ([reproducible harness](./benchmarks/run_ab_suite.py) · [full report](./BENCHMARK_REPORT.md)):

| Engine | Visual Fidelity | Median Wall (180f) | Throughput | Peak RSS | 1-Frame Cold Start | Runtime Footprint |
|---|---|---:|---:|---:|---:|---:|
| **`kyne` (Metal GPU + VideoToolbox)** | **Full HDR: Glass Blur + Bloom + ACES + Radial Glows** | **`0.816 s`** | **`220.6 fps`** | **`222.7 MB`** | **`133.5 ms`** | **`2.33 MiB`** |
| **`kyne-lite` (Zero-GPU CPU + VT)** | **Full HDR: Glass Blur + Bloom + ACES + Radial Glows** | **`6.577 s`** | **`27.4 fps`** | **`611.2 MB`** | **`228.0 ms`** | **`0.95 MiB`** |
| **FFmpeg `filter_complex` (HW VT)** | Flat `drawbox` only (no rounded cards, blur, glow, bloom) | `0.829 s` | `217.1 fps` | `115.6 MB` | `27.5 ms` | `49.66 MiB` |
| **FFmpeg `filter_complex` (`libx264`)** | Flat `drawbox` only (no rounded cards, blur, glow, bloom) | `0.772 s` | `233.2 fps` | `612.7 MB` | `27.5 ms` | `49.66 MiB` |
| **MoviePy 2.1 (Python + Pillow)** | Flat ovals + pre-cached card (no glass blur, no bloom) | `2.162 s` | `83.3 fps` | `900.9 MB` | `129.5 ms` | `112.65 MiB` |
| **Remotion 4 (Node + Chromium)** | CSS `backdrop-filter: blur(16px)` + gradients | `18.974 s` | `9.5 fps` | `2,614.4 MB` | `1,796.1 ms` | `915.05 MiB` |

- **vs Remotion 4 (Chromium Glass)**: **`23.3×` faster**, **`11.7×` less RAM**, **`13.5×` faster cold start**, **`392.6×` smaller footprint**.
- **Even `kyne-lite` (`969 KiB`, zero GPU)** is **`2.88×` faster**, **`4.28×` less RAM**, and **`967×` smaller** than Remotion 4.

### Side-by-Side Visual A/B Comparison (Actual Decoded MP4 Frames at `t = 1.50s`)

![Same-Machine Side-by-Side A/B Visual Comparison](./docs/assets/ab_visual_comparison.png)

---

## Flagship 1080p @ 60fps Commercial Showcases

All three 6.0-second (`360`-frame) 1080p60 commercial films below pass `kyne eval` with **0 issues** and render full H.264 + AAC MP4 faster than real-time:

### 1. Apple / Linear Product Launch Film — `117.3 fps` (`3.07 s` full 360f MP4+AAC)
> 3 acts · 5 VisionOS frosted-glass cards with top-edge specular rim bevels · SVG marks · bokeh particles · zoom-blur transitions · ACES + quarter-res HDR bloom · 8-track procedural sound design ([`examples/showcase_01_product_launch.kyne`](./examples/showcase_01_product_launch.kyne))

![Showcase 01: Apple / Linear Product Launch Contact Sheet](./docs/assets/showcase_01_final.png)

### 2. Dynamic Data-Visualization Race & Telemetry Dashboard — `93.9 fps` (`3.83 s` full 360f MP4+AAC)
> Synchronized `bar_race` (smooth continuous pairwise-sigmoid rank overtaking) + `kpi` counter + `area` sparkline · optical CJK+Latin mixed typography & tabular numerals · multi-core parallel chart rasterization ([`examples/showcase_02_data_race.kyne`](./examples/showcase_02_data_race.kyne))

![Showcase 02: Dynamic Data-Viz Engine Race Contact Sheet](./docs/assets/showcase_02_final.png)

### 3. Cinema 2.39:1 3D Post-Compositing (`bary` × `kyne`) — `130.0 fps` (`2.77 s` full 360f MP4+AAC)
> Seamless ingestion of photorealistic 38.6k-triangle 3D path-traced frame sequences from [`bary`](../bary) · GPU bilinear sub-frame 60fps interpolation · AgX filmic grade · 2.4× anamorphic lens bloom · bilingual IMAX cinema subtitles · orchestral synth score ([`examples/showcase_03_bary_cinema.kyne`](./examples/showcase_03_bary_cinema.kyne))

![Showcase 03: Bary 3D + Kyne Cinema Post-Compositing Contact Sheet](./docs/assets/showcase_03_final.png)

---

## Core Capabilities

| Subsystem | Implementation Highlights |
|---|---|
| **Two Extreme Tiers** | `kyne-lite` (`969 KiB`, pure CPU SIMD-friendly Rust, zero GPU) & `kyne` (`2.33 MiB`, unified `wgpu 30` Metal / Vulkan / DX12 compute shaders) |
| **GPU Shader Pipeline** | Linear-light HDR `f32` compositing, tight bounding-box workgroup scissoring, quarter-res VisionOS frosted-glass blur & anamorphic HDR bloom, GPU-native bilinear 3D sequence blending, GPU-direct BT.709 NV12 packing, ACES & AgX tone mapping, perceptual sRGB film grain + triangular dithering |
| **Motion & Choreography** | Analytical closed-form Spring physics (under/critically/overdamped), exact Newton-Raphson Cubic Bézier, cycle-safe `Affine2D` parent-child hierarchy, camera rig (zoom/pan/rotate/shake), shutter-angle multi-sample motion blur, 1-token `enter`/`exit` choreography |
| **Typography & Vector** | Exact analytical area-coverage scanline rasterizer, `ttf-parser` multi-weight `.ttc`/variable-font discovery, optical CJK+Latin `0.14em` hair-spacing, Kinsoku line wrapping, tabular numerals, 4-subpixel glyph & layout LRU caches, zero-dep full SVG parser (including W3C F.6.5–F.6.6 elliptical arcs) |
| **Data Visualization** | Built-in editorial animated `bar_race`, `line`, `area`, `donut`, and `kpi` charts with rank badges and live legends |
| **Audio DSP & MP4** | 48 kHz stereo `f32` mixer, 8 procedural motion-design synths (`sub_hit`, `whoosh`, `chime`, `click`, `pad`, `pulse`, `riser`, `arp`), WAV resampling, Biquad LP/HP EQ, broadcast soft-knee limiter, pure-Rust FastStart ISO-BMFF MP4 muxer + direct macOS VideoToolbox H.264 & AudioToolbox AAC-LC FFI (with optional `--encoder ffmpeg` fallback) |
| **AI-Native Closed Loop** | `< 1,000`-token Kyne-Pipe `.kyne` DSL & JSON IR, Slim 5-tool MCP stdio JSON-RPC 2.0 server (`< 1,000` tokens total schema), deterministic `eval --autofix` QC catching & repairing black frames, silent audio, text/pill/safe-area/overlap clipping, A/V sync drift, and overexposure |

---

## Quick Start

### 1. Build Both Tiers (`release-lite`)

```bash
# Ultra-light zero-GPU CPU tier (969 KiB)
cargo build --profile release-lite -p kyne-cli --no-default-features --bin kyne-lite

# Full wgpu (Metal / Vulkan / DX12) GPU tier (2.33 MiB)
cargo build --profile release-lite -p kyne-cli --bin kyne
```

### 2. Write a 12-Line `.kyne` Motion-Graphics Script

```text
canvas 1920x1080 @60 dur=3.0 bg=radial(#0F172A,#04060C)
grade aces exp=1.06 contrast=1.05 sat=1.08 vig=0.20 bloom=0.26:0.76:1.4

circle glow x=960 y=460 r=520 fill=radial(#6366F144,#04060C00) blend=screen
rect card x=960 y=540 w=1080 h=420 r=32 fill=#0B1124D8 stroke=#818CF866:1.6 backdrop_blur=18 shadow=0:24:60:#000000AA enter=scale_pop:0.55
text title "Hello from Kyne 2.0" x=960 y=500 size=82 weight=700 fill=linear(90,#FFFFFF,#C7D2FE) tracking=-2.5 enter=slide_up:0.60
text sub "纯 Rust · 无头 GPU · 220 fps 1080p60" x=960 y=596 size=32 weight=500 fill=#94A3B8 enter=fade:0.55

audio pad synth=pad freq=130.81 t=0 dur=3.0 vol=-15db fade=0.25:0.45 lowpass=1400
audio hit synth=chime freq=523.25 t=0.3 dur=1.2 vol=-10db
```

### 3. Evaluate, Preview, Render & Benchmark

```bash
# Deterministic QC check + automatic deterministic repair
./target/release-lite/kyne eval examples/showcase_01_product_launch.kyne --autofix

# Export a 6-frame visual Contact Sheet PNG (in ~260 ms!)
./target/release-lite/kyne preview examples/showcase_01_product_launch.kyne -o sheet.png --cols 3 --rows 2 --tile-w 640

# Render 1080p @ 60fps FastStart H.264 + AAC MP4 (zero FFmpeg needed on macOS!)
./target/release-lite/kyne render examples/showcase_01_product_launch.kyne -o launch.mp4

# Built-in telemetry benchmark (FPS, cold start, Peak RSS, binary size)
./target/release-lite/kyne bench examples/showcase_01_product_launch.kyne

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
2. `kyne_eval` — runs deterministic 5-axis QC (`black_frame`, `silent_audio`, `text_clip`/`pill_overflow`/`overlap`, `av_sync_drift`, `overexposure`) with optional `autofix: true`.
3. `kyne_preview` — renders a multi-frame Contact Sheet PNG for multimodal visual verification.
4. `kyne_render` — encodes final MP4 (with AAC audio), PNG frame, or WAV audio.
5. `kyne_inspect` — inspects canvas/layer/sequence/encoder metadata without rendering.

---

## Seamless 3D Cinema Pipeline (`bary` → `kyne`)

`kyne`'s `seq` directive ingests natural-sorted PNG frame sequences (such as path-traced 3D renders from `bary-pro`) directly onto GPU with sub-frame bilinear temporal blending:

```text
seq chrono dir="examples/assets/bary_chronometer_seq" fps=4.0 x=960 y=540 w=1920 h=1080 fit=cover
grade agx exp=1.06 contrast=1.08 sat=1.06 vig=0.34 grain=0.010 chroma=0.0016 bloom=0.38:0.72:2.4 letterbox=2.39
```

See [`examples/generate_bary_3d_sequence.py`](./examples/generate_bary_3d_sequence.py) for a read-only workflow generating a 24-frame Swiss Chronometer 3D orbit sequence with `bary-pro` and compositing it at `130 fps` in `kyne`.

---

## Workspace Architecture (7 Acyclic Rust 2024 Crates)

```
crates/
├── kyne-core     # Scene IR, Kyne-Pipe DSL parser + sanitizer, <1k spec, analytical Spring & Bézier
├── kyne-vector   # Analytical scanline rasterizer, multi-weight CJK+Latin font engine, zero-dep SVG
├── kyne-audio    # 48 kHz f32 DSP mixer, 8 procedural synths, Biquad EQ, broadcast limiter, WAV I/O
├── kyne-cpu      # Linear HDR CPU compositor, quarter-res glass/bloom, editorial charts, eval --autofix
├── kyne-gpu      # Optional wgpu 30 compute compositor (Metal/Vulkan/DX12), tight scissor + NV12 pack
├── kyne-encode   # Pure-Rust FastStart ISO-BMFF MP4 muxer + Apple VideoToolbox/AudioToolbox FFI + FFmpeg fallback
└── kyne-cli      # Dual binaries (`kyne` & `kyne-lite`), Slim 5-tool MCP server, `bench`, chaos test suite
```

## Verification & Quality Gates

```bash
# Full workspace unit + adversarial chaos + MCP stdio fuzz + CPU/GPU parity tests (31/31)
RUSTFLAGS="-D warnings" cargo test --workspace

# Zero-GPU `kyne-lite` tier tests (8/8)
RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features

# Zero-warning strict Clippy across all targets
cargo clippy --workspace --all-targets -- -D warnings
```

## License

Dual-licensed under `MIT OR Apache-2.0`.
