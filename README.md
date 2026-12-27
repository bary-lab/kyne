# kyne `v4.5`

[![CI](https://github.com/bary-lab/kyne/actions/workflows/ci.yml/badge.svg)](https://github.com/bary-lab/kyne/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/bary-lab/kyne)](https://github.com/bary-lab/kyne/releases/latest)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](./LICENSE)

**AI-Native Headless GPU Programmatic Video & Motion Graphics Engine — Written in Pure Rust.**

> **One binary. Zero Chromium. Zero Node. Zero Python. Zero FFmpeg required.**  
> **`1.20 MiB` CPU Lite (`51.6 fps`) · `2.62 MiB` Metal/Vulkan/DX12 GPU (`220.6 fps`) · Animated 8-Language `code_block` / `code_diff` (Typing Cursor + Spotlight + Diff) · True Two-Scene Cinema Transitions (`crossfade`/`wipe-left`/`wipe-up`/`slide-left`/`zoom-in`) · Pure-Rust Lottie JSON · 3D `.cube` Cinema LUTs · Native `--contact-sheet 3x2` · True SVG Morphing · Auto `@beat` Sync · 24-Bit+Alpha APNG · Native `.srt`/`.vtt` Captions · 180° Shutter Motion Blur · 1-Line Verified Installers · `< 1,000`-token DSL & Slim 5-Tool MCP**

English | [简体中文](./README_ZH.md) · [Benchmark Report](./BENCHMARK_REPORT.md) · [Competitor Analysis](./COMPETITOR_ANALYSIS.md) · [53-Release Iteration Log](./ITERATION_LOG.md)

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

## Ten Commercial-Grade 60fps Flagship Showcases

All ten 6.0-second (`360`-frame) 60fps commercial films below pass `kyne eval` (including WCAG 2.1 contrast) with **0 issues** and render full H.264 / HEVC + AAC MP4 faster than real-time (`60.6–191.8 fps`):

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

### 6. Live Video Compositing, Track Mattes, 2.5D Perspective & Flexbox — `60.6 fps` HEVC (`5.94 s` · `7.8 MB`)
> Unifies ALL `v3.1–v4.2` breakthroughs: Giant `"KYNE 4.2"` Typography Track Matte (`mask=ID`) with luminous cyan silhouette rim revealing live hardware-decoded 1080p60 3D video · floating 2.5D perspective-tilted (`rx`/`ry`/`persp`) video stage with VisionOS specular glare · zero-coordinate nested Flexbox (`row`/`col`) Bento HUD · dual simultaneous H.264 + HEVC 1080p60 video decode (`110.8 fps`) · live FFT equalizer driven by natively decoded MP4 AAC audio (`ExtAudioFile`) ([`examples/showcase_06_video_composite_3d.kyne`](./examples/showcase_06_video_composite_3d.kyne))

![Showcase 06: Live Video Compositing, Track Mattes, 2.5D Perspective & Flexbox Contact Sheet](./docs/assets/showcase_06_final.png)

### 7. `9:16` Vertical AI Shorts with Native `.srt` Word-Level Pill Captions & 180° Shutter Motion Blur (`v4.2` Showcase)
> One-line `subtitles "assets/demo_shorts.srt" style=pill accent=#38BDF8` auto-syncs bilingual CJK + Latin word-level active-word highlight pill captions (`pill`/`karaoke`/`cinema`/`boxed`, supporting `.srt`, `.vtt` inline timestamps, and Whisper JSON) · true 6-subframe `shutter=180` temporal motion blur on GPU (`fb_accum`) & CPU · 2.5D tilted frosted-glass telemetry stage · live 1024-pt FFT ring & spectrum console ([`examples/07_ai_shorts_srt_captions.kyne`](./examples/07_ai_shorts_srt_captions.kyne) · [`examples/assets/demo_shorts.srt`](./examples/assets/demo_shorts.srt))

![Showcase 07: 9:16 AI Shorts with Native SRT Word-Level Captions & 180° Shutter Motion Blur](./docs/assets/showcase_07_final.png)

### 8. True SVG Vector Path Morphing + Automatic `@beat` Sync & 24-Bit APNG (`v4.3` Showcase)
> Multi-stage cubic-Bézier SVG morphing (`morph_to` + `anim ID morph 0 -> 1` via exact De Casteljau subdivision & zero-twist winding alignment: Hexagon → AI Spark Star → Play Prism → 8-Point Crest) · zero-keyframe audio-reactive expressions (`react cam zoom @beat`, `react grade bloom @beat`, `react sat_l morph @bass`) driven by spectral-flux beat/BPM onset detection (`kyne analyze`) · pure-Rust 24-bit+Alpha APNG (`--format apng`) export across all 3 OSes ([`examples/08_svg_morph_beat_sync.kyne`](./examples/08_svg_morph_beat_sync.kyne))

![Showcase 08: SVG Vector Path Morphing & Automatic Audio Beat Sync Contact Sheet](./docs/assets/showcase_08_final.png)

### 9. Pure-Rust Lottie JSON + 3D Cinema `.cube` LUT + Native `--contact-sheet 3x2` (`v4.4` Showcase)
> Zero-dependency Bodymovin Lottie JSON importer (`lottie "assets/pulse_loader.lottie.json"` — `ty:4` shapes, Bezier `sh`, `rc`, `el`, `sr` polystars, parent null rigging, and cubic-Bézier `o`/`i` keyframe handles) · 17³ tetrahedral 3D Cinema LUT (`grade aces lut=teal-orange lut_strength=0.82`, plus `kodak`, `fuji`, `noir`, or any Adobe `.cube` file across both GPU WGSL and CPU) · beat-reactive frosted-glass telemetry cards & live FFT · storyboard contact sheet below rendered in `721 ms` with 1 native CLI flag (`kyne render ... --contact-sheet 3x2`) ([`examples/09_lottie_cinema_lut_reel.kyne`](./examples/09_lottie_cinema_lut_reel.kyne) · [`examples/assets/pulse_loader.lottie.json`](./examples/assets/pulse_loader.lottie.json))

![Showcase 09: Lottie JSON Vector Animation + Teal-Orange 3D Cinema LUT Storyboard](./docs/assets/showcase_09_final.png)

### 10. Animated 8-Language Syntax Code Typing, Spotlight, Refactor Diff & Cinema `wipe-left` Transition (`v4.5` Showcase)
> Zero-dependency 8-language syntax highlighter (Rust, Python, TypeScript/JS, Go, SQL, Bash, JSON, YAML) inside authentic macOS dark-glass terminal chrome (`code_block` / `code_diff`) · smooth character-by-character typing (`type_progress=0..1`) with blinking cyan cursor · line-focus spotlight (`focus_lines="4..6"`) dimming surrounding context · emerald `+` / coral `-` animated refactor diff · true two-scene GPU/CPU cinema `transition wipe-left 0.80s at 3.50s` sweeping cleanly into a live beat-reactive telemetry dashboard (`615 ms` storyboard via `--contact-sheet 3x2`) ([`examples/10_code_typing_transitions_reel.kyne`](./examples/10_code_typing_transitions_reel.kyne))

![Showcase 10: Animated Syntax Code Typing, Spotlight, Refactor Diff & Cinema Wipe-Left Transition](./docs/assets/showcase_10_final.png)

---

## Core Capabilities (`v4.5`)

| Subsystem | Implementation Highlights |
|---|---|
| **Two Extreme Tiers** | `kyne-lite` (`1.20 MiB`, pure CPU zero-GPU w/ L1-cached exact sRGB LUTs — `51.6 fps`) & `kyne` (`2.62 MiB`, unified `wgpu 30` Metal / Vulkan / DX12 compute shaders w/ Lavapipe/WARP fallback — `220.6 fps` end-to-end / `233.8 fps` pure GPU) |
| **Animated `code_block` & Transitions** | **Zero-dependency 8-Language Syntax Highlighter** (Rust, Python, TypeScript/JS, Go, SQL, Bash, JSON, YAML) with macOS terminal chrome, animated `type_progress` + blinking cursor, `focus_lines` spotlight dimming, and `code_diff` emerald `+` / coral `-` refactor highlighting; **True Two-Scene Cinema Transitions** (`transition crossfade\|wipe-left\|wipe-up\|slide-left\|zoom-in DURs at Ts`) composited cleanly across GPU & CPU |
| **Lottie JSON & 3D `.cube` LUTs** | **Zero-dependency Lottie (Bodymovin) JSON Importer (`lottie "anim.json"`)** supporting `ty:4` vector shape layers (`sh`/`rc`/`el`/`sr`/`fl`/`st`), parent nulls, and cubic-Bézier `o`/`i` keyframes on CPU & GPU; **Adobe `.cube` 3D LUT Parser + Tetrahedral Interpolation** + 4 cinema presets (`kodak`, `teal-orange`, `fuji`, `noir`) in WGSL & CPU (`< 1/255` parity) |
| **Native Storyboard & Installers** | **1-Command Storyboard Contact Sheet (`kyne render script.kyne --contact-sheet 3x2 -o preview.png`)** with crisp per-tile `F0030 0.50s` mono badges (zero Python); **1-Line SHA-256 Verified Installers** (`install.sh` for macOS arm64 / Linux x86_64, `install.ps1` for Windows x86_64) |
| **SVG Morphing & Beat-Sync** | **True Cubic-Bézier SVG Path Morphing (`morph_to`, `morph=0..1`)** with uniform De Casteljau subdivision & optimal closed-loop winding alignment; **Spectral-Flux Beat/BPM Analyzer (`kyne analyze`)** + zero-keyframe **`react <id> <prop> @beat\|@bass\|@energy`** modulation for camera zoom, bloom, scale, and morph |
| **Native Subtitles & AI Shorts** | Zero-dependency `.srt` (SubRip), `.vtt` (WebVTT + inline word timestamps), and Whisper JSON parser (`subtitles "f.srt" style=pill\|karaoke\|cinema\|boxed`) synthesizing bilingual CJK + Latin word-level active highlight pill captions with broadcast-safe contrast & spring pop-in |
| **Native Video & Audio Ingest** | Zero-FFmpeg hardware H.264/HEVC/ProRes video decoding (`video` directive via Apple `AVFoundation` `AVAssetReader` — `110.8 fps` dual 1080p60 stream!) + native MP3/M4A/AAC/FLAC/MP4 soundtrack decoding (`ExtAudioFile`) + beat/BPM onset analysis (`kyne analyze`) |
| **GPU Compositing, Shutter & 2.5D** | Linear-light HDR `f32` compositing, **true multi-subframe temporal shutter motion blur (`shutter=180`)** with dedicated lazy GPU `fb_accum` (0% regression at `shutter=0`), tight AABB workgroup scissoring, triple-buffered async NV12 readback, **After Effects Alpha Track Mattes (`mask=ID`)**, **2.5D Perspective Homography (`rx`/`ry`/`persp`)**, frosted glass & 2.4× anamorphic bloom, `mesh` aurora & `grid`, ACES/AgX |
| **Layout, Typography & Vector** | **Zero-Math Flexbox Auto-Layout (`row`/`col` with `gap`, `pad`, `align`, nested bottom-up resolution)**; analytical Spring & Cubic Bézier; Kinetic Typography (`stagger=char\|word\|mask`, glowing `karaoke`); AE SVG Trim Paths (`trim_start`/`trim_end` + `tip_glow=true`) + `poly`/`star`; optical CJK+Latin typography |
| **Pro Multi-Format Delivery** | Pure-Rust FastStart ISO-BMFF MP4 / QuickTime MOV muxer + native VideoToolbox **H.264 (`avc1`)**, **HEVC (`hvc1` — 30%–36% smaller)**, **Apple ProRes 4444 with 32-bit Straight Alpha (`.mov` / `ap4h` @ `266.2 fps`, `bg=transparent`)**, AudioToolbox AAC-LC, pure-Rust **24-bit+Alpha APNG (`--format apng` / `.apng`)**, **Animated GIF89a**, **PNG Sequences**, plus `--encoder ffmpeg` fallback |
| **Embedded Studio & AI Loop** | **Zero-Chromium Hot-Reload Timeline UI (`kyne studio script.kyne`)** embedded in the single binary (`+17 KiB`); `< 1,000`-token Kyne-Pipe DSL w/ cycle-safe `include` & `--aspect` smart auto-reframe; Slim 5-tool MCP (`< 1,000` tokens); 6-axis `eval --autofix` (incl. WCAG 2.1 contrast); RGB-SSIM `kyne diff` |

---

## Quick Start

### 1. One-Command Verified Install (macOS · Linux · Windows)

Automatically detects OS/arch, verifies `SHA256SUMS.txt` checksums from [GitHub Releases](https://github.com/bary-lab/kyne/releases/latest), and installs to `~/.local/bin`:

```bash
# macOS (Apple Silicon arm64) & Linux (x86_64) — GPU tier (`kyne`)
curl -fsSL https://raw.githubusercontent.com/bary-lab/kyne/main/install.sh | sh

# Zero-GPU ultra-light CPU tier (`kyne-lite`, 1.20 MiB)
curl -fsSL https://raw.githubusercontent.com/bary-lab/kyne/main/install.sh | sh -s -- --lite
```

```powershell
# Windows (x86_64 PowerShell) — GPU tier (`kyne.exe`)
irm https://raw.githubusercontent.com/bary-lab/kyne/main/install.ps1 | iex

# Windows — Zero-GPU ultra-light CPU tier (`kyne-lite.exe`)
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/bary-lab/kyne/main/install.ps1))) -Lite
```

### 2. Or Build Both Tiers from Source (`release-lite`)

```bash
# Ultra-light zero-GPU CPU tier (1.20 MiB)
cargo build --profile release-lite -p kyne-cli --no-default-features --bin kyne-lite

# Full wgpu (Metal / Vulkan / DX12) GPU tier (2.62 MiB)
cargo build --profile release-lite -p kyne-cli --bin kyne
```

### 3. Evaluate, Storyboard Contact Sheet, Render (H.264 / HEVC / APNG / GIF), Diff & Benchmark

```bash
# Deterministic 6-axis QC (including WCAG 2.1 contrast) + automatic repair
./target/release-lite/kyne eval examples/09_lottie_cinema_lut_reel.kyne --autofix

# Export a labeled 3x2 Storyboard Contact Sheet PNG in 1 CLI invocation (~720 ms!)
./target/release-lite/kyne render examples/09_lottie_cinema_lut_reel.kyne --contact-sheet 3x2 -o storyboard.png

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
└── kyne-cli      # Dual binaries (`kyne` & `kyne-lite`), Slim 5-tool MCP server, `analyze`, `--contact-sheet`, `bench`, `diff`, 35-test chaos suite
```

## Verification & Quality Gates

```bash
# Launch zero-Chromium live hot-reload interactive timeline UI (http://127.0.0.1:4173)
./target/release-lite/kyne studio examples/10_code_typing_transitions_reel.kyne

# Export transparent 24-bit+Alpha APNG (zero FFmpeg, works on macOS/Linux/Windows!)
./target/release-lite/kyne render overlay.kyne --format apng -o overlay.apng

# Analyze musical beats, BPM & spectral energy on any audio file or .kyne scene
./target/release-lite/kyne analyze examples/08_svg_morph_beat_sync.kyne --json

# Full workspace unit + 35 cross-platform chaos/CodeBlock/Transitions/Lottie/LUT/morph/beat/APNG/subtitles/shutter/MCP tests (82/82)
RUSTFLAGS="-D warnings" cargo test --workspace

# Zero-GPU `kyne-lite` tier tests (36/36)
RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features

# Zero-warning strict Clippy across all targets (GPU & Lite)
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p kyne-cli --no-default-features --all-targets -- -D warnings
```

## License

Dual-licensed under `MIT OR Apache-2.0`.
