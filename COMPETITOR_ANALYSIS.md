# Competitive Landscape & Architectural Teardown — `kyne`

> Autonomous Phase 1 Research Report — Comparing Legacy Video Pipelines, Modern Browser-Based Motion Frameworks, and Existing Rust Video Engines.

## 1. Executive Summary

Programmatic video generation and motion graphics sit at an awkward fault line in 2026:

- **Legacy media tools** (`FFmpeg filter_complex`, `After Effects aerender`, `MoviePy`, `MLT / Shotcut`) were built for stream transcoding, desktop GUI artists, or sequential NLE track editing — never for AI agents, deterministic sub-second headless iteration, or clean programmatic motion design.
- **Modern web-stack engines** (`Remotion`, `Motion Canvas`, `Revideo`) unlocked component-driven animation and typography, but paid a massive architectural tax: bundling **Node.js + Headless Chromium + FFmpeg** (`600 MB – 2.5 GB` containers, `1–4 GB+` peak RAM per worker, multi-second cold starts, DOM/IPC serialization bottlenecks, and non-deterministic font/GPU drift).
- **Early Rust entrants** (`rust-motion`, `smelter`/`gpu-video`, `motion_canvas_rs`) proved native Rust can eliminate Chromium, yet still leave critical gaps: either real-time stream-mixing focus without offline cinema shaders & typography (`smelter`), heavy CPU-default rasterization without an integrated zero-bloat GPU post-FX/MP4 stack (`rust-motion`), or no AI-native `< 1,000`-token DSL + Slim MCP + deterministic quality-gate autofix loop.

**`kyne`** is architected from first principles in pure Rust to dominate across **four orthogonal axes simultaneously**:
1. **Extreme Footprint**: `kyne-lite` (`<= 1.5 MB`, zero-GPU pure-CPU) and `kyne` (`<= 5.0 MB`, `wgpu` Metal/Vulkan/DX12 GPU shaders + native hardware MP4/AAC) — **100× to 1,000× smaller** than Remotion/After Effects stacks.
2. **Blazing Speed & Low Memory**: Native Metal/Vulkan/DX12 WGSL compositing + direct hardware H.264/AAC encoding with zero Chromium IPC and `< 120 MB` RSS for 1080p60 workloads.
3. **Commercial Visual Craft**: Variable-font + CJK/Latin optical typography, full SVG vector engine, closed-form Spring physics & Cubic Bézier timelines, Dual-Kawase blur, anamorphic lens bloom, glassmorphism backdrop blur, shutter-angle motion blur, ACES/AgX cinema grading, dynamic data charts, and seamless `bary` 3D sequence compositing.
4. **AI-Native Closed Loop**: Complete declarative `Kyne-Pipe` DSL spec in `< 1,000` tokens, Slim 5-tool MCP stdio server in `< 1,000` tokens, and deterministic `kyne eval --autofix` visual/audio QC before burning render cycles.

---

## 2. Deep Teardown: Legacy Tools

### 2.1 FFmpeg (`filter_complex`)
- **Footprint & Memory**: `~70–100 MB` static binary (plus shared libs in Homebrew installs); very low streaming RAM (`30–150 MB`).
- **Rendering Speed**: Unmatched for raw codec transcoding, scaling, and simple linear filter chains; slows down drastically when abused as a motion-graphics compositor (evaluating per-frame `drawtext` / `geq` / `overlay` expressions on CPU).
- **DSL & AI Pain Points**:
  - **Filtergraph Explosion**: Expressing 15 animated cards, spring easing, masks, shadows, and ducked audio produces hundreds of lines of brittle `[v1][v2]overlay=x='...':y='...'[v3]` strings. One mismatched label or pixel format crashes with cryptic errors.
  - **No Scene Graph or Physics**: No native spring solver, no hierarchical parent-child transforms, no auto-layout or text wrapping, no SVG support, no data chart primitives.
- **Visual Shortcomings**: Aliased `drawtext` borders, crude flat drop shadows, no real rounded-rect antialiasing or squircles, no frosted glassmorphism backdrop blur, no true HDR anamorphic bloom or motion blur.

### 2.2 Adobe After Effects CLI (`aerender`)
- **Footprint & Memory**: `4–8 GB` installation + `50–500 GB` operational disk cache; routinely consumes `4–16 GB+` RAM per render instance.
- **Rendering Speed**: Slow cold start (`5–15 s` project load + plugin init); notoriously CPU-bound on many legacy effects despite Multi-Frame Rendering.
- **DSL & AI Pain Points**:
  - Closed binary `.aep` format (not LLM-authorable); automation relies on brittle ExtendScript JSX or rigid pre-authored templates.
  - Prohibitive commercial licensing and desktop OS constraints make elastic headless/cloud/agent automation impractical.
- **Visual Shortcomings**: Best-in-class manual VFX quality, *but* completely inaccessible to programmatic layout synthesis, automated data-viz updates, or zero-setup agent workflows.

### 2.3 MoviePy (Python + NumPy + Pillow/ImageMagick + FFmpeg)
- **Footprint & Memory**: `~100–150 MB` Python environment + `~80 MB` FFmpeg + ImageMagick; moderate-to-high RAM (`300 MB – 2 GB`) due to uncompressed NumPy arrays copied across Python/C boundaries.
- **Rendering Speed**: **Severely bottlenecked** by Python's GIL, per-frame NumPy allocation, Pillow CPU rasterization, and subprocess pipe serialization to FFmpeg — complex 1080p60 motion graphics frequently render at `3–15 fps` (0.05×–0.25× real-time).
- **DSL & AI Pain Points**: Imperative Python scripts break easily across MoviePy v1 vs v2 API rewrites (`set_position` vs `with_position`, `subclip` vs `subclipped`). No built-in scene QC or safe-area verification.
- **Visual Shortcomings**: Text rendering requires ImageMagick/Pillow hacks with poor CJK/Latin baseline alignment, weak subpixel animation (integer pixel snapping jitter), no hardware bloom/blur/motion-blur shaders.

### 2.4 MLT Framework / Shotcut (`melt` + MLT XML)
- **Footprint & Memory**: `~150–350 MB` with Qt/FFmpeg/Frei0r/Movit plugins; `200–800 MB` RAM.
- **Rendering Speed**: Moderate; primarily CPU-based Frei0r filters (OpenGL Movit backend is fragile headlessly).
- **DSL & AI Pain Points**: Verbose, deeply nested XML (`<tractor>`, `<playlist>`, `<entry>`, `<transition>`) designed for NLE track persistence, not human or LLM authoring. High hallucination rate when LLMs write MLT XML from scratch.
- **Visual Shortcomings**: Dated 2000s-era Frei0r effects; lacks modern UI/editorial motion aesthetics (Apple/Linear glass cards, crisp vector SVG, spring physics, dynamic charts).

---

## 3. Deep Teardown: Modern Competitors & Rust Ecosystem

### 3.1 Remotion (React + Node.js + Headless Chromium + FFmpeg)
- **Footprint & Memory**: `600 MB – 1.0 GB` compressed Docker image (`1.5 – 2.5 GB` uncompressed: Node + Chrome Headless Shell `~350 MB` + FFmpeg `~80 MB` + Pango/Cairo/fonts). Peak RAM **`1 – 4 GB+`** when spinning multiple Chromium tabs for `--concurrency`.
- **Rendering Speed**: Cold start `2–6 s` (esbuild/webpack bundle + Chromium launch). Frame capture requires React reconciliation → Blink layout → Skia rasterization → CDP/PNG/JPEG IPC transport → FFmpeg re-encode. Complex 1080p60 scenes with CSS `backdrop-filter: blur()` or shadows often crawl to `8–30 fps`.
- **DSL & AI Pain Points**: Requires full Node/npm project scaffolding (`package.json`, `tsconfig.json`, `Root.tsx`, compositions). LLMs frequently break CSS layout overflow, React hydration/delayRender deadlocks, or forget font loading. No deterministic built-in visual/audio autofix QC gate.
- **Visual Shortcomings**: Great CSS/HTML typography, *but* CSS `filter: blur()` & `backdrop-filter` suffer banding and severe slowdowns; no true linear-light HDR bloom, ACES/AgX cinema grading, temporal shutter motion blur, or native 3D AOV/sequence post-compositing.

### 3.2 Motion Canvas & Revideo (TypeScript Generators + HTML5 Canvas + Playwright/Headless Chrome)
- **Footprint & Memory**: `500 MB – 1.5 GB` (Node + Vite + Playwright/Chromium + FFmpeg); `500 MB – 2 GB` RAM.
- **Rendering Speed**: Faster than heavy DOM trees for pure 2D vector diagrams, yet still pays headless browser startup, single-threaded JS generator stepping, canvas readback, and FFmpeg piping.
- **DSL & AI Pain Points**: Imperative `yield*` generator coroutines are elegant for human explainer-video authors, but notoriously hard for LLMs to reason about globally (seeking to arbitrary frame $t$ requires stepping from frame 0; partial edits ripple timing across all subsequent yields).
- **Visual Shortcomings**: 2D Canvas lacks true HDR floating-point glow/bloom, anamorphic streaks, cinema color pipelines, and high-throughput 3D film compositing.

### 3.3 Existing Rust Projects (`rust-motion`, `smelter` / `gpu-video`, `motion_canvas_rs`)
- **`rust-motion`**: Validates browser-free Rust deterministic rendering (`tiny-skia` CPU default + optional `wgpu`), but carries larger multi-runtime/scripting surface (Rhai/Python/WASM bridges), lacks a sub-1.5 MB ultra-lite + sub-5 MB GPU dual-tier discipline, lacks cinema HDR bloom/AgX/ACES + `bary` 3D post-compositing, and lacks a `< 1,000`-token AI DSL + Slim MCP + deterministic `eval --autofix` QC loop.
- **`smelter` & `gpu-video`**: Excellent Rust + WGSL live real-time video mixer (WebRTC/HLS), optimized for live broadcast mixing rather than standalone offline motion-graphics design, kinetic typography, spring data-viz, or single-binary AI agent workflows.
- **`motion_canvas_rs` / `vello`**: Experimental early-stage prototypes lacking complete production audio mixing, MP4/AAC encoding, CJK/Latin typography, data charts, and AI quality gates.

---

## 4. Competitive Matrix & `kyne` Target Positioning

| Dimension | FFmpeg `filter_complex` | After Effects (`aerender`) | MoviePy | Remotion | Revideo / Motion Canvas | **`kyne-lite` (CPU)** | **`kyne` (GPU Full)** |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Runtime Footprint** | ~80 MB | 4–8 GB (+cache) | ~180 MB | 1.5–2.5 GB | 0.8–1.5 GB | **`<= 1.5 MB`** | **`<= 5.0 MB`** |
| **External Runtime** | Native C | Adobe CC GUI | Python+FFmpeg | Node+Chromium+FFmpeg | Node+Playwright+FFmpeg | **Zero** | **Zero** |
| **Cold Start** | ~30 ms | 5,000–15,000 ms | 400–1,200 ms | 2,500–6,000 ms | 1,500–4,000 ms | **`< 15 ms`** | **`< 80 ms`** |
| **1080p60 Peak RAM** | 60–180 MB | 4–16 GB | 400–1,500 MB | 1,200–4,000 MB | 600–2,000 MB | **`< 100 MB`** | **`< 180 MB`** |
| **Spring & Bezier Motion** | Manual expr | Native | Manual math | JS helpers | Native (`yield*`) | **Native closed-form** | **Native closed-form** |
| **CJK + Latin Variable Font** | Basic `drawtext` | Full | Fragile | Browser DOM | Browser Canvas | **Native optical mix** | **Native optical mix** |
| **GPU HDR Bloom & Motion Blur** | Slow CPU | Heavy | No | CSS hack (slow) | Limited | **CPU Linear-Light** | **WGSL Metal/VK/DX12** |
| **Multi-Track Audio + MP4** | Native | Native | Via FFmpeg | Via FFmpeg | Via FFmpeg | **Native DSP + MP4** | **Native DSP + HW MP4** |
| **AI Spec Size** | Unbounded | Closed `.aep` | Unbounded | Multi-file TSX | Multi-file TS | **`< 1,000` tokens** | **`< 1,000` tokens** |
| **MCP + Deterministic Autofix** | None | None | None | None | None | **5-tool MCP + Autofix** | **5-tool MCP + Autofix** |
| **3D Sequence Post (`bary`)** | Raw overlay | EXR/PNG | Slow | Slow `<img>` | Slow | **Native seq + grade** | **Native HDR + Bloom** |

---

## 5. Key Architectural Decisions Derived from Research

1. **Pure-Rust Analytical Vector + Variable-Font/TTC Typography (`ttf-parser` + Exact Scanline Coverage)**: Avoids Chromium, Pango, Cairo, Skia, and HarfBuzz bloat (~100 MB saved), while achieving razor-sharp anti-aliasing, variable-font weights (`SFNS.ttf`), seamless CJK fallback (`PingFang.ttc` / `Hiragino Sans GB.ttc`), optical baseline alignment, and full SVG path rendering inside `< 150 KB` of compiled code.
2. **True Linear-Light Premultiplied Compositing & HDR Post-FX**: Both CPU (`kyne-lite`) and WGSL GPU (`kyne`) composite in linear light with premultiplied alpha, eliminating dark fringes around semi-transparent text/glows and enabling physically credible Dual-Kawase blur, anamorphic horizontal bloom, glassmorphism, motion blur, and ACES/AgX filmic tone mapping.
3. **Zero-Bloat Standalone MP4 Output**: A pure-Rust ISO-BMFF faststart MP4 muxer paired with direct macOS VideoToolbox H.264 + AudioToolbox AAC C FFI delivers hardware-accelerated 1080p60 MP4+AAC encoding with **0 external crates and 0 external binaries**, plus an optional `--encoder ffmpeg` pipe backend for Linux/custom codecs.
4. **Compact Declarative `Kyne-Pipe` DSL (`< 1,000` tokens)**: Eliminates FFmpeg filtergraph fragility, Remotion multi-file boilerplate, and Motion Canvas imperative seek hazards. Every frame $t$ is a pure, parallelizable function of the declarative scene graph, making frame rendering embarrassingly parallel across CPU cores and GPU queues AND enabling instant deterministic static/frame QC (`kyne eval --autofix`).
