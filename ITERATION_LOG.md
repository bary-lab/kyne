# `kyne` — Autonomous Evolution & Iteration Log

> Continuous local version log tracking architecture, binary footprints (`kyne-lite <= 1.5 MB`, `kyne <= 5.0 MB`), render speed, visual QC inspections, and next-round weaknesses to eliminate.

---

## `v0.1.0` — Core Workspace, `Kyne-Pipe` DSL (`< 1,000` Tokens) & Linear-Light CPU Compositor
- **Changes**:
  - Completed competitive landscape teardown in [`COMPETITOR_ANALYSIS.md`](./COMPETITOR_ANALYSIS.md).
  - Bootstrapped 6-crate acyclic Rust 2024 workspace (`kyne-core`, `kyne-vector`, `kyne-audio`, `kyne-cpu`, `kyne-encode`, `kyne-cli`).
  - Implemented `Kyne-Pipe` `.kyne` declarative DSL parser + JSON Scene IR + `< 1,000`-token `KYNE_SPEC` (verified by unit test).
  - Built linear-light premultiplied HDR `FrameBuffer`, exact SDF anti-aliased rounded rects/circles/lines, linear & radial gradients, analytical soft shadows, 3-pass separable Gaussian blur, PNG I/O, Contact Sheet mosaic generator, and `std::thread::scope` parallel frame renderer.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **6/6 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - Binary Size (`release-lite` arm64): **`kyne-lite` = `637 KiB` (`652,688 B`)** (budget `<= 1.5 MB`).
- **Next-Round Weaknesses to Eliminate (`v0.2.0`)**:
  - Layers are static — no animation evaluation yet. Need analytical closed-form Spring physics, exact Cubic Bézier solver, keyframe interpolation, `enter`/`exit` choreography, hierarchical parent-child 2D affine transforms, and camera rig transforms.

---

## `v0.2.0` — Analytical Spring Physics, Exact Cubic Bézier, Affine Hierarchy & Motion Blur
- **Changes**:
  - Implemented analytical closed-form damped harmonic oscillator (`eval_spring_analytical`, supporting underdamped/critically-damped/overdamped springs with zero integration drift).
  - Implemented Newton-Raphson + bisection exact Cubic Bézier timing solver (`eval_cubic_bezier`) plus full easing suite (`OutExpo`, `OutBack`, `InOutSine`, etc.).
  - Implemented cycle-safe hierarchical parent-child `Affine2D` transforms, camera rig (zoom/pan/rotation/harmonic micro-shake), animated grade tracks, and 1-line `enter`/`exit` choreography (`fade`, `slide_*`, `scale_pop`, `blur_in`).
  - Upgraded CPU compositor to inverse-mapped rotated/scaled SDF shapes, frosted glassmorphism `backdrop_blur`, animated progress arcs, deterministic ambient bokeh `particles`, and shutter-angle multi-sample temporal motion blur.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **10/10 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - Binary Size (`release-lite` arm64): **`kyne-lite` = `654 KiB` (`669,552 B`)** (+16.5 KiB vs v0.1.0, budget `<= 1.5 MB`).
- **Next-Round Weaknesses to Eliminate (`v0.3.0`)**:
  - Text layers are parsed but not yet rendered! Need an exact analytical area-coverage vector rasterizer + `ttf-parser` variable-font & `.ttc` typography engine with crisp CJK+Latin optical mixed layout, kerning, word wrap, tabular numerals, and glyph bitmap LRU cache.

---

## `v0.3.0` — Analytical Area-Coverage Rasterizer & Optical CJK+Latin Typography Engine
- **Changes**:
  - Built exact analytical area-coverage scanline rasterizer (`kyne-vector::raster`) with adaptive quadratic/cubic Bézier flattening (`0.1px` tolerance), NonZero & EvenOdd winding rules, and capsule-based stroke expansion.
  - Built multi-weight font discovery & `ttf-parser` layout engine (`kyne-vector::fonts`) supporting `.ttc` weight matching (`HelveticaNeue.ttc`, `Menlo.ttc`, `PingFang.ttc`, `Hiragino Sans GB.ttc`), variable-font `wght` probing, TrueType kerning, tabular numerals, CJK-Latin `0.14em` optical hair-spacing, Kinsoku line-wrap rules, kinetic `reveal`, and a 4-subpixel glyph coverage cache.
  - Wired text rendering (solid/gradient fills, soft drop shadows, blur, arbitrary `Affine2D` transforms) into `kyne-cpu`.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **13/13 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - Binary Size (`release-lite` arm64): **`kyne-lite` = `735 KiB` (`752,864 B`)** (budget `<= 1.5 MB`).
  - Visual Inspection (`docs/assets/v03_typo_check.png`, rendered 1280×720 in `87.6 ms` CPU): razor-sharp Latin bold gradient headline, crisp PingFang SC CJK mixed layout, clean Menlo mono tracking, frosted glass card with zero haloing.
- **Next-Round Weaknesses to Eliminate (`v0.4.0`)**:
  - `svg` and `image` layers are not yet rasterized. Need a full SVG parser (`<svg>`, `<path>` complete command grammar M/L/H/V/C/S/Q/T/A/Z, `<rect>`, `<circle>`, `<ellipse>`, `<polygon>`, `<polyline>`, `<line>`, `<g transform>`, `viewBox`) + image layer loading & rounded-mask cover/contain compositing.

---

## `v0.4.0` — Full SVG Vector Engine & Cached Image / 3D Frame Sequence Loader
- **Changes**:
  - Built zero-dependency SVG document & path parser (`kyne-vector::svg`) covering the complete SVG `d` command grammar (`M/L/H/V/C/S/Q/T/A/Z`, absolute & relative, exact W3C F.6.5–F.6.6 elliptical arc conversion), `<svg viewBox>`, nested `<g transform>`, `<rect>`, `<circle>`, `<ellipse>`, `<line>`, `<polygon>`, `<polyline>`, `fill-rule="evenodd"`, and stroke expansion.
  - Added cached PNG image loader & natural-sorted frame sequence reader (`kyne-cpu::assets`) ready for `bary` 3D frame sequences, with `cover`/`contain`/`stretch` fit modes and rounded-rect SDF clipping.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **15/15 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - Binary Size (`release-lite` arm64): **`kyne-lite` = `800 KiB` (`819,440 B`)** (budget `<= 1.5 MB`).
- **Next-Round Weaknesses to Eliminate (`v0.5.0`)**:
  - No audio mixing or synthesis yet. Need multi-track 48kHz stereo DSP engine (`kyne-audio`), procedural motion-design sound effects (`sub_hit`, `whoosh`, `chime`, `click`, `pad`, `pulse`, `riser`, `arp`), WAV read/write, Biquad EQ filters, soft limiter, and RMS/peak/silence/sync metering.

---

## `v0.5.0` — Multi-Track 48kHz Stereo Audio DSP & Procedural Sound Synthesizer
- **Changes**:
  - Built complete 48 kHz stereo `f32` audio engine (`kyne-audio`) with exact video-frame-locked duration alignment.
  - Implemented 8 studio procedural motion-design synths (`sub_hit`, `whoosh`, `chime`, `click`, `pad`, `pulse`, `riser`, `arp`), external RIFF WAV reader (16-bit PCM & 32-bit float with linear resampling), constant-power panning, cosine fade envelopes, Biquad lowpass/highpass EQ filters, and broadcast soft-knee master limiter.
  - Added `AudioBuffer::analyze` metrics (`rms_dbfs`, `peak_dbfs`, `clipped_samples`, `is_silent`) and WAV export (`kyne-lite render script.kyne -o out.wav`).
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **17/17 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - Binary Size (`release-lite` arm64): **`kyne-lite` = `817 KiB` (`836,192 B`)** (budget `<= 1.5 MB`).
- **Next-Round Weaknesses to Eliminate (`v0.6.0`)**:
  - Cannot yet output standalone `.mp4` video+audio files. Need a pure-Rust ISO-BMFF FastStart MP4 muxer paired with native macOS VideoToolbox H.264 + AudioToolbox AAC C FFI (zero external dependencies/binaries!) plus an optional `--encoder ffmpeg` fallback.

---

## `v0.6.0` — Pure-Rust FastStart ISO-BMFF MP4 Muxer & Native Apple VideoToolbox/AudioToolbox HW Encoders
- **Changes**:
  - Built zero-dependency pure-Rust ISO-BMFF FastStart MP4 muxer (`kyne-encode::mp4_mux`) placing `moov` before `mdat`, with Rec.709 `colr`/`nclx` colorimetry, `avc1`/`avcC` H.264, `mp4a`/`esds` AAC-LC 48kHz stereo, and 64-bit `co64` offsets.
  - Built direct C FFI bindings (`kyne-encode::apple_hw`) for macOS VideoToolbox H.264 High Profile (with exact fixed-point BT.709 RGB24→NV12 conversion) and AudioToolbox AAC-LC 192kbps — adding only `55 KiB` to `kyne-lite` with zero external crates and zero subprocesses!
  - Added optional `--encoder ffmpeg` pipe fallback (`kyne-encode::ffmpeg_pipe`) for Linux/Windows and custom codecs.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **18/18 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - Binary Size (`release-lite` arm64): **`kyne-lite` = `871 KiB` (`892,000 B`)** (budget `<= 1.5 MB`).
  - Live 1080p60 MP4+AAC Validation: 120 frames encoded at `27.4 fps` pure CPU + HW encode; `ffprobe` confirmed `h264 High 1920x1080 60/1` + `aac LC 48000Hz 2ch`; `ffmpeg -v error -i out.mp4 -f null -` passed with 0 errors.
- **Next-Round Weaknesses to Eliminate (`v0.7.0`)**:
  - Full-frame per-pixel CPU compositing caps 1080p60 throughput at ~25–30 fps. Need the `kyne-gpu` crate (`wgpu` Metal/Vulkan/DX12) and `kyne` GPU binary (`<= 5.0 MB`) for GPU-accelerated layer compositing, SDF shapes, gradients, shadows, and WGSL post-processing shaders.

---

## `v0.7.0` — `wgpu 30` Metal/Vulkan/DX12 Headless GPU Compute Engine (`kyne` = `2.22 MiB`)
- **Changes**:
  - Created `kyne-gpu` crate using `wgpu 30` (`metal` on macOS, `dx12`/`vulkan` on Windows, `vulkan` on Linux) with unified WGSL compute shaders (`shader.wgsl`): HDR linear-light ping-pong framebuffers, SDF rounded rects/circles/arcs/lines, GPU glassmorphism frosted backdrop blur, multi-pass anamorphic HDR bloom, shutter-angle temporal accumulation, GPU transitions (wipe/radial/zoom-blur/glitch), ACES & AgX filmic tone mapping, chromatic aberration, vignette, grain, letterbox, and GPU RGBA8 packing.
  - Added full `kyne` binary (`kyne-cli --features gpu`) with automatic Metal GPU execution and `--cpu` fallback.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **19/19 passed (0 warnings)** including live Apple M5 Metal GPU compute test.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - Binary Sizes (`release-lite` arm64):
    - **`kyne-lite` = `871 KiB` (`892,000 B`)** (budget `<= 1.5 MB`).
    - **`kyne` (full GPU) = `2.22 MiB` (`2,327,840 B`)** (budget `<= 5.0 MB` — less than half!).
  - Visual Inspection (`docs/assets/v07_gpu_check.png`): glassmorphism backdrop blur, bloom halation, and CJK+Latin text look crisp, **BUT** visual inspection caught two clear defects:
    1. Film grain added in linear space amplifies harshly in dark shadows (looks speckled/noisy on `#06080E` dark backgrounds).
    2. Hybrid text layers allocated full 1920×1080 scratch buffers per layer + submitted separate `CommandEncoder` per pass, capping 1080p60 GPU throughput at `16.5 fps`.
- **Next-Round Weaknesses to Eliminate (`v0.8.0`)**:
  - Move film grain into perceptual sRGB space for silky analog micro-texture with clean deep blacks.
  - Optimize GPU pipeline with dynamic-offset single-`CommandEncoder` submission, tight-bbox cached overlay uploads, GPU-native particles shader, and full CPU post-processing parity (ACES/AgX/bloom/vignette/grain/chroma/letterbox/transitions) in `kyne-lite`.

---

## `v0.8.0` — Single-Submit GPU Pipeline, Perceptual Film Grain, GPU Bokeh Particles & CPU Cinema Parity
- **Changes**:
  - Upgraded `kyne-gpu` to a dynamic-offset uniform ring buffer submitting all frame compute passes + readback copy in a **single `CommandEncoder`**, paired with tight-bbox overlay rasterization (`render_layer_tight_rgba8`) and cross-frame overlay patch caching.
  - Added GPU-native procedural bokeh `particles` compute kernel (`mode == 4u`).
  - Moved film grain into perceptual sRGB space with triangular anti-banding dithering, eliminating dark-shadow grain noise completely.
  - Added full CPU cinema post-processing & transitions (`kyne-cpu::post`) so `kyne-lite` matches `kyne` GPU on ACES/AgX, bloom, vignette, chromatic aberration, grain, letterbox, and transitions.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **19/19 passed (0 warnings)**; GPU unit test dropped `0.32s -> 0.04s` (**8× faster**).
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - Binary Sizes (`release-lite` arm64):
    - **`kyne-lite` = `871 KiB` (`892,064 B`)** (budget `<= 1.5 MB`).
    - **`kyne` (full GPU) = `2.24 MiB` (`2,344,416 B`)** (budget `<= 5.0 MB`).
  - 1080p60 Metal GPU render speed nearly doubled (`16.5 fps -> 29.1 fps` WITH 42 bokeh particles + backdrop blur + 2-pass bloom + ACES + H.264/AAC).
  - Visual Inspection (`docs/assets/v08_gpu_check.png`): obsidian velvet blacks, zero grain snow, silky glowing bokeh behind frosted glass, razor-sharp bilingual typography.
- **Next-Round Weaknesses to Eliminate (`v0.9.0`)**:
  - `chart` layers are parsed by DSL but not yet rendered. Need editorial-grade animated charts (`bar_race` with smooth rank swapping, `line`, `area`, `donut`, `kpi` rolling counter) with tabular numerals, gridlines, value pills, and timeline scrubbers.

---

## `v0.9.0` — Editorial Dynamic Data Visualization Engine (`BarRace`, `Line`, `Area`, `Donut`, `KPI`)
- **Changes**:
  - Built pure-functional animated chart renderer (`kyne-cpu::charts`) seamlessly available in both `kyne-lite` and `kyne` GPU:
    - `bar_race`: Hermite-smoothed values, pairwise sigmoid continuous rank swapping (butter-smooth overtakes at arbitrary seek times), dynamic nice-ceil gridlines, gradient pill bars with glowing leading-edge caps, tabular monospace counters, milestone watermark, and timeline scrubber.
    - `line` / `area`: Smooth left-to-right curve reveal, translucent vertical gradient area fill, glowing live cursor dot & callout labels.
    - `donut` & `kpi`: Eased segmented radial arcs with legends and rolling tabular KPI readouts.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **20/20 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - Binary Sizes (`release-lite` arm64):
    - **`kyne-lite` = `887 KiB` (`908,624 B`)** (budget `<= 1.5 MB`).
    - **`kyne` (full GPU) = `2.24 MiB` (`2,344,464 B`)** (budget `<= 5.0 MB`).
  - Visual Inspection (`docs/assets/v09_chart_sheet.png`, rendered 4-frame 1080p sheet in `291 ms`): smooth rank overtaking, crisp bilingual labels, gradient bars look great; noted minor polish items for `v1.3.0` (unify decimal formatting on ticks/values, slightly larger tick labels & extra bottom margin below timeline scrubber).
- **Next-Round Weaknesses to Eliminate (`v0.10.0`)**:
  - Need seamless `bary` 3D sequence ingestion enhancements (bilinear frame cross-fade interpolation for silky 30fps→60fps motion, optional depth/vignette integration, cinema lower-third & kinetic subtitle helper) and real 3D cinema frames rendered read-only via `bary`.

---

## `v0.10.0` — `bary` 3D Cinema Sequence Ingestion & Sub-Frame Blended Interpolation
- **Changes**:
  - Upgraded `LayerKind::Sequence` in `kyne-cpu` and `kyne-gpu` with smooth fractional sub-frame linear-light cross-blending (`draw_image_layer_blended`) so 24fps/30fps 3D sequences from `bary` glide smoothly inside 60fps master timelines without frame-doubling judder.
  - Added read-only ecosystem generator script [`examples/generate_bary_3d_sequence.py`](./examples/generate_bary_3d_sequence.py) invoking `bary-pro` strictly read-only to produce 24 photorealistic 1280×720 OIDN-denoised Swiss Chronometer camera-orbit frames (`38,593` tris) locally for Showcase 3.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **20/20 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - Binary Sizes (`release-lite` arm64):
    - **`kyne-lite` = `887 KiB` (`908,640 B`)** (budget `<= 1.5 MB`).
    - **`kyne` (full GPU) = `2.24 MiB` (`2,344,480 B`)** (budget `<= 5.0 MB`).
  - Visual Inspection of raw `bary` source plate (`frame_0012.png`): crisp sapphire dispersion, rose-gold bezel, blued-steel hairspring, and Nero marble veining verified.
- **Next-Round Weaknesses to Eliminate (`v0.11.0`)**:
  - Missing the AI-native closed loop! Need deterministic `eval --autofix` (detecting & auto-fixing black frames, silent audio tracks, text clipping / safe-area / overlap violations, A/V sync drift, and overexposure / highlight clipping) AND the Slim 5-tool MCP stdio JSON-RPC 2.0 server (`< 1,000` tokens verified!).

---

## `v0.11.0` — AI-Native Closed Loop: Deterministic `eval --autofix` QC & Slim 5-Tool MCP Server
- **Changes**:
  - Built deterministic QC & autofix engine (`kyne-cpu::eval`) covering all 5 failure classes: `black_frame`, `silent_audio`, `text_clipping`/`safe_area_overflow`/`text_overlap`, `av_sync_drift`, and `overexposure` — producing structured JSON metrics + deterministically repaired scenes (`--autofix --write`).
  - Built zero-bloat Slim 5-tool MCP stdio JSON-RPC 2.0 server (`kyne mcp`: `kyne_spec`, `kyne_eval`, `kyne_preview`, `kyne_render`, `kyne_inspect`) with total `tools/list` schema strictly `< 1,000` tokens (verified by unit test!).
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **23/23 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - Binary Sizes (`release-lite` arm64):
    - **`kyne-lite` = `952 KiB` (`975,200 B`)** (sub-1MB! budget `<= 1.5 MB`).
    - **`kyne` (full GPU) = `2.28 MiB` (`2,394,544 B`)** (budget `<= 5.0 MB`).
- **Next-Round Weaknesses to Eliminate (`v1.0.0`)**:
  - Need all 3 flagship 1080p60 commercial showcases authored, QC-audited via `kyne eval`, rendered to Contact Sheets & MP4s, and ruthlessly art-directed via `read_file` visual inspection!

---

## `v1.0.0` — First Complete Commercial Production Milestone (3 Flagship 1080p60 Showcases)
- **Changes**:
  - Authored all 3 flagship commercial 1080p 60fps showcase pipelines:
    1. [`examples/showcase_01_product_launch.kyne`](./examples/showcase_01_product_launch.kyne) (Apple/Linear 3-act product launch film with SVG icons, spring bento cards, zoom-blur transitions & sound design).
    2. [`examples/showcase_02_data_race.kyne`](./examples/showcase_02_data_race.kyne) (Synchronized Bar-Chart Race + KPI Speedup + Area Trend telemetry dashboard).
    3. [`examples/showcase_03_bary_cinema.kyne`](./examples/showcase_03_bary_cinema.kyne) (Cinema 2.39:1 `bary-pro` 3D Swiss Chronometer orbit with AgX grading, 2.4× anamorphic bloom, bilingual subtitles & cinema score).
  - Audited all 3 via `kyne eval` and rendered 6-frame Contact Sheets (`docs/assets/v10_showcase_{01,02,03}_sheet.png`).
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **23/23 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - `kyne eval` on all 3 showcases: **ALL PASSED** (`0` black frames, `0` overexposed frames, `0` text clips, `0.0 ms` A/V sync drift, RMS `-21.8` to `-25.9 dBFS`).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `952 KiB`**, **`kyne` = `2.28 MiB`**.
- **Visual Inspection Critique (`read_file` on `v10_showcase_{01,02,03}_sheet.png`) — Defects to Eliminate**:
  1. `Showcase 01`: Mono badge text slightly overflows narrow pill containers (`hero_pill`, `hero_meta_bar`); ambient glow orbs look too small/spotlight-like instead of wide studio washes; bento cards have excess bottom whitespace.
  2. `Showcase 02`: Bar-race ticks & values mix 0/1/2 decimal places (`0.00`, `12.5`, `157`); `hdr_pill` text crowds pill edge; `Area` right-side callout text sits close to panel border.
  3. `Showcase 03`: Upper-left opening title sits on bright travertine wall with low contrast; closing `BARY × KYNE` end card needs a deeper frosted scrim so the gold title gleams cleanly.
- **Next-Round Plan (`v1.1.0` – `v1.4.0`)**: Dedicated visual craft passes on typography/pills, Showcase 01, Showcase 02 charts, and Showcase 03 cinema post-compositing, re-verifying every Contact Sheet by eye!

---

## `v1.1.0` — Visual Polish Pass #1: Optical Stem Contrast, VisionOS Glass Rim Highlight & Pill Overflow QC
- **Changes**:
  - Added optical stem-contrast compensation (`cov.powf(0.90)`) in text raster blitting so light-on-dark typography stays Apple-Retina crisp without dark-mode stroke thinning.
  - Added Apple/Linear top-edge specular bevel catch-light in `kyne-gpu/src/shader.wgsl` along upper borders of stroked rounded cards/pills.
  - Upgraded `kyne-cpu::eval` with deterministic `pill_overflow` containment checks + autofix widening — immediately catching the exact two pill overflows (`hero_pill` 443px > 420px, `hero_meta_bar` 755px in 760px) identified in `v1.0.0` visual review!
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **23/23 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
- **Next-Round Plan (`v1.2.0`)**: Re-craft Showcase 01 (Apple/Linear Product Launch) with wide atmospheric studio lighting, properly padded glass pills, tighter Bento cards with bottom spec tags, and re-audit Contact Sheet via `read_file`.

---

## `v1.2.0` — Visual Polish Pass #2: Showcase 01 Apple/Linear Launch Film
- **Changes**:
  - Upgraded `examples/showcase_01_product_launch.kyne` with wide atmospheric studio light washes (`r=660–680`), generously padded VisionOS glass pills (`hero_pill`, `hero_meta_bar`), tighter Bento cards with bottom spec pills, elevated center GPU card with `"60+"` glowing progress ring, and glowing divider rule on finale lockup.
- **Verification**:
  - `kyne eval examples/showcase_01_product_launch.kyne`: **PASSED (0 issues, 0 pill overflows, 0.0 ms A/V drift)**.
  - Visual Inspection (`docs/assets/v12_showcase_01_sheet.png`): every pill has generous breathing room, VisionOS top-edge specular rim highlights glow cleanly across all 3 bento cards, CJK+Latin typography is razor-sharp.
- **Next-Round Plan (`v1.3.0`)**: Upgrade `kyne-cpu::charts` decimal formatting, add rank badges & clean top-right Area/Line legends, polish Showcase 02 telemetry header pill, and visually verify `v13_showcase_02_sheet.png`.

---

## `v1.3.0` — Visual Polish Pass #3: Editorial Chart Number Formatting, Rank Badges & Showcase 02
- **Changes**:
  - Upgraded `kyne-cpu::charts` with consistent axis-scaled number formatting (`0`, `75`, `150`, `225`, `300`, uniform bar value precision), far-left rank badges (`01`..`05`) with generous label gutter (`27%`), larger `18px` tick numerals, and a live top-legend bar on `Line`/`Area` charts eliminating right-edge crowding.
  - Polished `examples/showcase_02_data_race.kyne` with a generously padded live-telemetry pill + emerald status dot and refined wide studio washes.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy`: **23/23 passed, 0 warnings**.
  - `kyne eval examples/showcase_02_data_race.kyne`: **PASSED (0 issues)**.
  - Visual Inspection (`docs/assets/v13_showcase_02_sheet.png`, 6-frame 1080p sheet in `355 ms`): spotless tabular alignment, clean top live legend on area curve, butter-smooth rank overtaking from #2 to #1, zero text/pill overlap.
- **Next-Round Plan (`v1.4.0`)**: Elevate Showcase 03 (`bary` 3D Cinema) with frosted obsidian opening-title slate over travertine wall, deeper cinema subtitle scrim, and frosted-glass luxury closing lockup.

---

## `v1.4.0` — Visual Polish Pass #4: Showcase 03 Cinema 3D Post-Compositing (`bary` × `kyne`)
- **Changes**:
  - Upgraded `examples/showcase_03_bary_cinema.kyne` with a smoked obsidian glass opening title slate (`#05070DC8` + warm amber border & accent rule) for crisp contrast over the travertine wall, deeper IMAX lower subtitle scrim (`#04050800 -> #040508EE`), and a luxury obsidian-wash + golden ambient flare closing lockup (`BARY × KYNE`).
- **Verification**:
  - `kyne eval examples/showcase_03_bary_cinema.kyne`: **PASSED (0 issues, 0.0 ms A/V drift)**.
  - Visual Inspection (`docs/assets/v14_showcase_03_sheet.png`): luxury watch commercial grade across all 6 frames — crisp opening title slate, glowing rose-gold 2.4× anamorphic bloom, sharp bilingual cinema subtitles, dramatic obsidian & gold finale.
- **Next-Round Plan (`v1.5.0`)**: Major GPU & pipeline performance engineering — quarter-resolution bloom & frosted glass backdrop blur (64× fewer blur ALU ops), direct `RGBA8 -> NV12` hardware encoding, and pipelined GPU-render + background VideoToolbox encoder thread to smash 1080p60 throughput!

---

## `v1.5.0` — Quarter-Res GPU Bloom & Glass Blur + Async Pipelined Hardware Encoding
- **Changes**:
  - Replaced full-res 1920×1080 GPU bloom & frosted glass backdrop blur with **quarter-resolution (`480×270`) box-downsample + separable Gaussian + bilinear upsample** shaders (`modes 22–25`, **64× fewer blur ALU ops** and creamier optical glow).
  - Added direct zero-copy `RGBA8 -> NV12 BT.709` conversion in `kyne-encode::apple_hw` (eliminating intermediate 6 MB RGB24 frame buffers).
  - Pipelined Metal GPU rendering and VideoToolbox H.264 encoding concurrently across a bounded `sync_channel(4)` background encoder worker thread.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy`: **23/23 passed, 0 warnings**.
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `952 KiB` (`975,216 B`)**, **`kyne` = `2.30 MiB` (`2,411,136 B`)**.
  - **Massive Speedup Verified**:
    - Showcase 01 Contact Sheet (6 frames w/ 5 glass cards): **`9,738 ms -> 261.5 ms` (`37.2×` faster!)**.
    - Full 360-frame 1080p60 Showcase 01 MP4: **`5.27 s` (`68.3 fps` — faster than real-time 60fps!)**.
    - Full 360-frame 1080p60 Showcase 02 MP4: **`11.48 s` (`31.3 fps`)**.
    - Full 360-frame 1080p60 Showcase 03 MP4 (`bary` 3D): `71.29 s` (`5.1 fps`) — identified CPU sequence resampling bottleneck!
  - Visual Inspection (`docs/assets/v15_showcase_01_sheet.png`): quarter-res VisionOS glass frost and bloom look even smoother and creamier than full-res.
- **Next-Round Weaknesses to Eliminate (`v1.6.0`)**:
  - Showcase 03 (`LayerKind::Sequence`) fell back to single-threaded CPU bilinear upscaling (`5.1 fps`). Move `Image` and `Sequence` bilinear affine compositing + sub-frame blending **100% onto Metal GPU (`mode == 26u`)** to unlock a `15×–25×` speedup on 3D cinema compositing!

---

## `v1.6.0` — GPU-Native Bilinear Image/Sequence Shader (`11.1×` Faster 3D Cinema) & Fast Chart Fills
- **Changes**:
  - Added GPU-native bilinear affine Image & dual-frame sub-frame-blended Sequence compute kernel (`mode == 26u` in `shader.wgsl`) backed by direct cached PNG→sRGB RGBA8 decoding (`load_cached_image_rgba8`).
  - Added fast interior-skip axis-aligned scanline path in `kyne-cpu::compositor::draw_rounded_rect_xform` speeding up bar-chart fills.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy`: **23/23 passed, 0 warnings**.
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `952 KiB` (`975,216 B`)**, **`kyne` = `2.32 MiB` (`2,427,664 B`)**.
  - **Full 360-frame 1080p60 MP4 Throughput**:
    - Showcase 01 (Apple/Linear Launch): **`5.89 s` (`61.1 fps`)**.
    - Showcase 02 (Dynamic Data Race): **`9.62 s` (`37.4 fps`)** (down from `11.48 s`).
    - Showcase 03 (`bary` 3D Cinema): **`6.44 s` (`55.9 fps`)** — **`11.1×` faster** than `v1.5.0` (`71.29 s`)!
  - Visual Inspection (`docs/assets/v16_showcase_03_sheet.png`): pixel-identical cinema AgX + 2.4× anamorphic bloom + bilingual subtitles + `bary` 3D orbit.
- **Next-Round Weaknesses to Eliminate (`v1.7.0`)**:
  - Synchronous per-frame `device.poll(Wait)` drains the Metal GPU queue between consecutive frames, and Showcase 03 re-uploads the same 3.68 MB source PNGs across sub-frames. Implement **double-buffered GPU readback + dedicated persistent GPU sequence frame cache** to push 1080p60 throughput past **100+ fps**!

---

## `v1.7.0` — Double-Buffered Async GPU Readback & Zero-Redundant Overlay Caching
- **Changes**:
  - Added double-buffered ping-pong GPU readback (`readback_bufs: [wgpu::Buffer; 2]`) with per-submission `SubmissionIndex` polling (`render_frames_streaming`) overlapping frame `i+1` Metal compute with frame `i` readback & VideoToolbox encoding.
  - Added per-frame overlay signature hashing (`last_overlay_hash`) skipping redundant `queue.write_buffer` uploads when static/cached overlays & sequence frames haven't changed.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy`: **23/23 passed, 0 warnings**.
  - **Full 360-frame 1080p60 MP4 Throughput**:
    - Showcase 01: **`5.78 s` (`62.2 fps`)**.
    - Showcase 02: **`7.07 s` (`50.9 fps`)** (down from `9.62 s`).
    - Showcase 03 (`bary` 3D Cinema): **`5.59 s` (`64.4 fps`)** — **`12.8×` faster** than `v1.5.0`!
- **Next-Round Weaknesses to Eliminate (`v1.8.0`)**:
  - Profiling shows single-threaded CPU `RGBA8 -> NV12` BT.709 conversion + `8.29 MB/frame` RGBA8 readback caps throughput around ~64 fps. Compute packed BT.709 `NV12` (`3.11 MB/frame`, `2.67×` less readback!) directly on Metal GPU and copy straight into `CVPixelBuffer` planes to blast past **100–160+ fps** at 1080p60!

---

## `v1.8.0` — GPU-Direct BT.709 NV12 Zero-Copy Hardware Encode Pipeline
- **Changes**:
  - Added GPU-direct BT.709 NV12 packing compute kernel (`mode == 27u` in `crates/kyne-gpu/src/shader.wgsl`) packing 4×2 sRGB blocks straight from `fb_b` into contiguous Y + interleaved UV planes (`3.11 MB/frame` at 1080p — **`2.67×` less GPU->CPU readback bandwidth** than `8.29 MB/frame` RGBA8 and `0.0 ms` CPU YUV conversion).
  - Added `GpuRenderer::render_frames_streaming_nv12`, `VideoToolboxH264Encoder::push_nv12_frame`, and `Mp4StreamEncoder::supports_direct_nv12()` automatically selecting the zero-copy NV12 path when native Apple VideoToolbox HW encoding is active.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy --all-targets`: **23/23 passed, 0 warnings**.
  - Binary Sizes (`release-lite` arm64):
    - **`kyne-lite` = `952 KiB` (`975,216 B`)** (budget `<= 1.5 MB`).
    - **`kyne` (full GPU) = `2.32 MiB` (`2,427,792 B`)** (budget `<= 5.0 MB`).
  - **Full 360-frame 1080p60 MP4 Renders (`AVFoundation` verified `6.000s 1920x1080 @60.0fps video=1 audio=1`)**:
    - Showcase 01: `5.82 s` (`61.8 fps`).
    - Showcase 02: `7.21 s` (`49.9 fps`).
    - Showcase 03: `5.72 s` (`62.9 fps`).
  - **Visual & Colorimetric Verification**: Extracted mid-frames from all 3 NV12-encoded H.264 MP4s via `AVAssetImageGenerator` and inspected via `read_file` — spotless BT.709 color fidelity, zero Cb/Cr chroma swap, razor-sharp typography & rose-gold `bary` 3D highlights.
- **Profiling Insight / Next-Round Weaknesses to Eliminate (`v1.9.0`)**:
  - Cutting readback by `2.67×` and eliminating CPU YUV conversion left render time nearly unchanged (`~5.7 s` = `~15.8 ms/frame`), proving **readback & YUV conversion were NOT the remaining bottleneck** — the real bottleneck is GPU fragment overdraw (every tiny 200×40 text/SVG/pill layer dispatches full `1920×1080` = 2.07M threads!) + `motion_samples` subframes + CPU chart drawing!
  - Next (`v1.9.0`): add **Tight Bounding-Box GPU Workgroup Scissoring**, **adaptive motion-blur sampling**, **fast chart rendering**, built-in `kyne bench` telemetry command (measuring wall time, FPS, peak RSS), and a GPU-vs-CPU BT.709 NV12 accuracy test!

---

## `v1.9.0` — Tight GPU Scissor Dispatch, Prefix-Preserving Overlay Uploads, Parallel Charts & `kyne bench` (117–130 fps 1080p60!)
- **Changes**:
  - **Tight Bounding-Box GPU Workgroup Scissoring** (`modes 1, 2, 5, 21` in `crates/kyne-gpu/src/shader.wgsl` & `lib.rs`): computes exact conservative screen-space AABBs (including strokes & drop shadows + automatic offscreen frustum culling) and dispatches only `(bw/16 × bh/16)` workgroups with lazy `fb_a` read/write — eliminating **80%–99% of wasted VRAM bandwidth** on cards, pills, rings, frosted glass, and text/SVG overlays.
  - **Zero-Copy Prefix-Preserving Chunked Overlay Upload**: tracks `(sig, byte_len)` per overlay chunk (`Image`/`Sequence`/`Patch`), eliminating **7.37 MB/frame** CPU memcpy + GPU upload for unchanged leading 3D sequence plates across 15 consecutive 60fps sub-frames.
  - **Multi-Core Parallel CPU Overlay Rasterization (`std::thread::scope`)** + **`TextLayout` LRU Cache** (`crates/kyne-vector/src/fonts.rs`, 1,024 entries): rasterizes Showcase 02's 3 simultaneous animated charts in parallel across Apple Silicon cores with O(1) cached text layouts.
  - **Built-in `kyne bench` Telemetry Subcommand** (`crates/kyne-cli/src/lib.rs`) measuring parse/init cold start, pure render FPS, exact `getrusage` Peak RSS, and binary size, plus CPU-tier pipelined `push_rgba8_frame` MP4 encoding.
  - Added automated colorimetric unit test `gpu_nv12_matches_cpu_bt709_within_tolerance` verifying GPU BT.709 NV12 accuracy (`max_diff <= 2/255` across Y, Cb, Cr).
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy --all-targets` & `cargo test -p kyne-cli --no-default-features`: **24/24 passed, 0 warnings**.
  - Binary Sizes (`release-lite` arm64):
    - **`kyne-lite` = `969 KiB` (`992,128 B`)** (sub-1MB! budget `<= 1.5 MB`).
    - **`kyne` (full GPU) = `2.33 MiB` (`2,444,592 B`)** (budget `<= 5.0 MB`).
  - **Massive 1080p60 Breakthrough (`~2×` Speedup Across ALL 3 Showcases!)**:
    - **Showcase 01 (Apple/Linear Launch)**: `5.82 s (61.8 fps)` -> **`3.07 s (117.3 fps)`** full H.264+AAC MP4 (`124.9 fps` pure GPU, `172–225 MB` RSS).
    - **Showcase 02 (3-Chart Live Data Race)**: `7.21 s (49.9 fps)` -> **`3.83 s (93.9 fps)`** full H.264+AAC MP4 (`96.6 fps` pure GPU, `172.5 MB` RSS).
    - **Showcase 03 (`bary` 3D Cinema 2.39:1)**: `5.72 s (62.9 fps)` -> **`2.77 s (130.0 fps)`** full H.264+AAC MP4 (`130.9 fps` pure GPU — **`25.7×` faster** than `v1.5.0`!).
  - Visual Inspection (`read_file` on `docs/assets/v19_showcase_01_sheet.png` + Showcase 02 & 03 checks): zero shadow/bevel clipping, razor-sharp typography, identical cinema grade at 2× the speed.
- **Next-Round Weaknesses to Eliminate (`v1.10.0`)**:
  - Need rigorous **adversarial & chaos fuzz testing** covering malformed `.kyne` DSL inputs, extreme NaN/Inf/zero/huge geometry, cyclic parent hierarchies, 500+ layer stress tests, deterministic `eval --autofix` convergence across all defect classes, real stdio subprocess MCP fuzzing, and cross-tier `kyne-lite` vs `kyne` visual parity!

---

## `v1.10.0` — Adversarial Chaos Suite, Finite-Bounds Parser Hardening & Real Stdio MCP Fuzzing
- **Changes**:
  - Hardened `kyne-core::dsl` against adversarial `NaN`/`inf`/negative/oversized numeric inputs across both `.kyne` and raw JSON scenes (`sanitize_scene` clamping canvas, transforms, blurs, and audio parameters deterministically).
  - Authored comprehensive 7-test integration chaos suite ([`crates/kyne-cli/tests/chaos_suite.rs`](./crates/kyne-cli/tests/chaos_suite.rs)):
    1. `chaos_malformed_and_adversarial_dsl_never_panics` (truncated scripts, NaN/Inf, 0×0 / 99999×99999 JSON, malformed SVG arcs, missing files, extreme audio frequencies).
    2. `chaos_cyclic_parent_chains_and_500_layer_stress` (3-cycle + self-parent + orphan + 500-layer stress render).
    3. `chaos_extreme_unicode_cjk_and_zero_font_sizes` (CN/JP/KR/Latin/accents, 0px & 9999 weight, long unbroken wrapping).
    4. `chaos_eval_autofix_converges_deterministically_on_all_defects` (verifies detection, deterministic convergence & idempotence across black frame, silent audio, A/V drift, text/pill/safe-area/overlap, and severe overexposure).
    5. `chaos_odd_canvas_dimensions_and_faststart_mp4` (322×182 non-16-aligned VideoToolbox MP4 + AAC, verifies ISO-BMFF `ftyp` and `moov` preceding `mdat` FastStart).
    6. `chaos_mcp_stdio_fuzzing_end_to_end` (spawns real `kyne-lite mcp` subprocess over pipes, injects malformed JSON, unknown methods, id-less notifications, broken DSL calls, and verifies graceful survival & clean exit).
    7. `cross_tier_cpu_vs_gpu_visual_parity` (verifies `kyne-cpu` and `kyne-gpu` agree visually on a full card+text+SVG+gradient+bloom scene).
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **31/31 passed (0 warnings)**.
  - `RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features`: **8/8 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
- **Next-Round Plan (`v1.11.0`)**: Execute fair, reproducible **same-machine A/B benchmarks** (`kyne` Metal GPU & `kyne-lite` CPU vs **FFmpeg `filter_complex`** vs **MoviePy** vs **Remotion** on Apple M5), synthesize side-by-side visual comparison PNGs + benchmark charts rendered by `kyne` itself, visually inspect via `read_file`, and publish `BENCHMARK_REPORT.md`!

---

## `v1.11.0` — Fair Same-Machine A/B Benchmark Suite (`23.3×` vs Remotion), CPU Quarter-Res Bloom/Glass & Visual A/B Report
- **Changes**:
  - Upgraded `kyne-cpu` (`post.rs` & `compositor.rs`) to quarter-resolution (`W/4 × H/4`) HDR bloom & frosted glass backdrop blur + bounded streaming RGBA8 parallel batching (`render_frames_rgba8_parallel`) — slashing `kyne-lite` Peak RSS **`2.8×`** (`1,714 MB -> 611 MB`) and boosting CPU throughput **`1.52×`** (`18.0 -> 27.4 fps`).
  - Tightened `kyne-cpu::charts` pairwise-sigmoid temperature (`0.014`) to prevent vertical overlap when competing bars are within `1–2%`.
  - Built complete reproducible same-machine 6-engine A/B harness (`benchmarks/scene_ab.kyne`, `bench_ffmpeg.py`, `bench_moviepy.py`, `remotion-bench/`, `run_ab_suite.py`) and measured warmed medians across **Kyne GPU**, **Kyne Lite**, **FFmpeg (HW VT & libx264)**, **MoviePy 2.1**, and **Remotion 4 (Node + Headless Chromium)** on Apple M5.
  - Rendered both publication visuals directly with `kyne` itself (`docs/assets/ab_visual_comparison.png` from real decoded `t=1.50s` H.264 MP4 frames & `docs/assets/ab_benchmark_charts.png`), visually audited and refined via `read_file`, and authored [`BENCHMARK_REPORT.md`](./BENCHMARK_REPORT.md).
- **Verified Same-Machine Apple M5 Highlights (1080p @ 60fps, 180 frames)**:
  - **`kyne` (Metal GPU, `2.33 MiB`)**: **`0.816 s` (`220.6 fps`)**, `222.7 MB` RSS, `133.5 ms` cold start — **`23.3×` faster**, **`11.7×` less RAM**, **`13.5×` faster cold start**, and **`392.6×` smaller** than **Remotion 4** (`18.974 s` / `9.5 fps` / `2,614 MB` RSS / `915 MiB`)!
  - **`kyne-lite` (Pure CPU, `0.95 MiB`)**: **`6.577 s` (`27.4 fps`)**, `611.2 MB` RSS — **`2.88×` faster**, **`4.28×` less RAM**, and **`967.3×` smaller** than Remotion 4 with **zero GPU**!
  - **`kyne` vs MoviePy 2.1**: **`2.65×` faster**, **`4.05×` less RAM**, **`48.3×` smaller** (while rendering full frosted glass & HDR bloom that MoviePy omitted).
  - **`kyne` vs FFmpeg `filter_complex` (HW VT)**: **`0.816 s` vs `0.829 s`** (faster than FFmpeg HW!) and **`21.3×` smaller** while delivering true rounded frosted glass, radial light washes, specular bevels, and ACES HDR bloom.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy --all-targets`: **31/31 passed, 0 warnings**.
  - Visual audit via `read_file` on BOTH `docs/assets/ab_visual_comparison.png` and `docs/assets/ab_benchmark_charts.png`: museum-grade clarity, zero clipped text, zero overlaps.
- **Next-Round Plan (`v1.12.0`)**: Binary size diet & symbol audit (`size`/`nm`), cross-tier `kyne-lite` vs `kyne` verification across all 3 flagship showcases, and verifying every hard threshold before the `v2.0.0` production release!

---

## `v1.12.0` — Mach-O Binary Size Audit, Cross-Tier Showcase Parity & Verified Telemetry Sync
- **Changes**:
  - Performed Mach-O segment size audit (`size -m`) on both release-lite tiers:
    - **`kyne-lite` = `969 KiB` (`992,176 B`)** (`__text = 745 KB`, `__LINKEDIT = 32 KB` — **`35%` under the `1.5 MB` hard cap**!).
    - **`kyne` (full `wgpu` Metal/Vulkan/DX12) = `2.33 MiB` (`2,444,640 B`)** (`__text = 1.79 MB`, `__LINKEDIT = 65 KB` — **`53%` under the `5.0 MB` hard cap**!).
  - Visually verified `kyne-lite` zero-GPU Contact Sheet rendering on Showcase 01 (`394.7 ms`, quarter-res frosted glass & bloom visually indistinguishable from Metal GPU).
  - Synced `examples/showcase_01_product_launch.kyne` and `examples/showcase_02_data_race.kyne` metrics to match the exact verified Apple M5 binary sizes (`969 KiB` / `2.33 MiB`) and same-machine A/B throughput (`221 fps` Kyne GPU vs `9.5 fps` Remotion = `23.3x Faster vs Chromium Stack`).
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace`: **31/31 passed (0 warnings)**.
  - `RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features`: **8/8 passed (0 warnings)**.
  - `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings**.
  - `kyne eval` on all 3 flagship showcases: **ALL PASSED (`0` issues, `0.0 ms` A/V drift, `0` text/pill clips)**.
- **Next-Round Plan (`v2.0.0`)**: Production Release Candidate — bump workspace to `2.0.0`, re-render final flagship Contact Sheets (`docs/assets/showcase_{01,02,03}_final.png`) and 1080p60 MP4s, inspect all 3 final Contact Sheets via `read_file`, author world-class open-source bilingual [`README.md`](./README.md) and [`README_ZH.md`](./README_ZH.md), and run final hygiene checks (`git status`, no remote, `bary` untouched)!

---

## `v2.0.0` — World-Class Open-Source Production Release (25 Local Releases · Full Visual QA · Bilingual Docs)
- **Changes**:
  - Bumped workspace to `2.0.0` across all 7 acyclic Rust 2024 crates (`kyne-core`, `kyne-vector`, `kyne-audio`, `kyne-cpu`, `kyne-gpu`, `kyne-encode`, `kyne-cli`).
  - Re-rendered and visually inspected via `read_file` all 3 final flagship 1080p60 Contact Sheets (`docs/assets/showcase_01_final.png`, `docs/assets/showcase_02_final.png`, `docs/assets/showcase_03_final.png`) and re-rendered & AVFoundation-verified all 3 full 6.0s (`360`-frame) H.264 + AAC MP4 deliverables.
  - Authored complete, launch-ready bilingual documentation: [`README.md`](./README.md) (English) and [`README_ZH.md`](./README_ZH.md) (简体中文) integrating all visual showcases, same-machine A/B benchmark charts & side-by-side decoded MP4 comparisons, CLI & Slim 5-tool MCP guides, and `bary` 3D pipeline docs.
- **Final Hard-Threshold Scorecard (100% Passed)**:
  - **`kyne-lite` binary size (`release-lite`)**: **`969 KiB` (`992,192 B`)** (`<= 1.5 MB` hard cap — **35% below limit**, zero GPU, zero Chromium/Node/Python/FFmpeg).
  - **`kyne` GPU binary size (`release-lite`)**: **`2.33 MiB` (`2,444,624 B`)** (`<= 5.0 MB` hard cap — **53% below limit**, full `wgpu 30` Metal/Vulkan/DX12).
  - **Same-machine A/B performance (Apple M5, 1080p60 180f)**: **`220.6 fps` (`0.816 s`, `222.7 MB` RSS)** — **`23.3×` faster**, **`11.7×` less RAM**, **`13.5×` faster cold start**, and **`392.6×` smaller** than **Remotion 4** (`9.5 fps`, `2,614 MB` RSS, `915 MiB`); even `969 KiB` pure-CPU `kyne-lite` (`27.4 fps`) beats Remotion by **`2.88×`**!
  - **AI-Native Closed Loop**: `< 1,000`-token `KYNE_SPEC` (tested), Slim 5-tool MCP stdio JSON-RPC server `< 1,000`-token schema (tested + stdio fuzzed), deterministic 5-axis `eval --autofix` (tested + all 3 flagship showcases pass with `0` issues).
  - **Tests & Lints**: `RUSTFLAGS="-D warnings" cargo test --workspace` (**31/31 passed**), `cargo test -p kyne-cli --no-default-features` (**8/8 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - **Strict Local-Only & Isolation Compliance**: `25` clean local annotated tags (`v0.1.0` through `v2.0.0`), zero git remotes, zero pushes, zero modifications to sibling `../bary`.

---

## `v2.1.0` — L1-Cached Exact sRGB LUTs & Alpha-Skip Fast Paths (`182.5 fps` Charts · `44.2 fps` Zero-GPU CPU!)
- **Changes**:
  - Replaced per-pixel `f32::powf(2.4)` / `powf(1/2.4)` in `kyne-core::color` with O(1) L1-cached `OnceLock` lookup tables (`256`-entry `srgb_u8_to_linear` + `4097`-entry `sqrt`-indexed `linear_to_srgb_u8`, 256/256 bit-exact roundtrip verified).
  - Added specialized zero-trig 2-stop linear/radial gradient fast paths in `FrameBuffer::fill_background` and alpha-zero short-circuiting in `FrameBuffer::to_rgba8_bytes` (skipping ~75% transparent pixels in text/chart overlay patches).
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy --all-targets`: **31/31 passed, 0 warnings**.
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `969 KiB` (`992,208 B`)**, **`kyne` = `2.33 MiB` (`2,444,656 B`)** (+16 bytes!).
  - **Massive Throughput Jump**:
    - **`kyne` Showcase 02 (3 live charts, 360f 1080p60 MP4+AAC)**: `3.83 s (93.9 fps)` -> **`1.97 s (182.5 fps)`** (**`1.94×` faster**, **> 3× real-time**!).
    - **`kyne-lite` (969 KiB zero-GPU CPU, 180f A/B glass+bloom)**: `6.58 s (27.4 fps)` -> **`4.07 s (44.2 fps)`** (**`1.61×` faster**, **`4.65×` faster than Remotion 4 + Chromium**!).
- **Next-Round Plan (`v2.2.0`)**: Triple-buffered GPU readback (`[wgpu::Buffer; 3]`), zero-alloc recycled NV12 frame buffer pool (eliminating 1.1 GB of page faults per 360f render), Apple `CVPixelBufferPool` reuse, and precomputed GPU particle buffers (eliminating 91M per-frame `sin`/`hash21` calls in Showcase 01)!

---

## `v2.2.0` — Triple-Buffered Async GPU Readback, Zero-Alloc NV12 Pool & Precomputed Particle Kernel (`160–199 fps` Across All 3 Flagships!)
- **Changes**:
  - Upgraded `GpuRenderer` to **triple-buffered async readback (`[wgpu::Buffer; 3]`)** with FIFO depth-2 in-flight scheduling (`render_frames_streaming_nv12_into`), overlapping Metal GPU compute, readback copy, and background VideoToolbox H.264 encoding seamlessly.
  - Added **zero-allocation recycled NV12 frame ring** (`free_tx`/`free_rx`) in `kyne-cli` recycling 6 `3.11 MB` frame buffers between GPU readback and VideoToolbox — eliminating `1.12 GB` of per-frame heap/page-fault churn per 360-frame render.
  - Moved bokeh particle physics (`mode 4` in `shader.wgsl`) from per-pixel GPU trig/hashing (91M+ ops/frame) to a **precomputed CPU particle table** (`< 2 µs`/frame) packed in `overlay_buf` with squared-distance early-out before `sqrt` — **`~18×` fewer particle shader ALU ops**!
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy --all-targets`: **31/31 passed, 0 warnings**.
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `969 KiB` (`992,224 B`)**, **`kyne` = `2.35 MiB` (`2,461,216 B`)**.
  - **All 3 Commercial 1080p60 360-Frame Showcases Smash `160–199 fps` (2.7×–3.3× Real-Time!)**:
    - **Showcase 01 (Apple/Linear Launch)**: `3.07 s (117.3 fps)` -> **`2.20 s (163.9 fps)`**!
    - **Showcase 02 (3-Chart Data Race)**: `3.83 s (93.9 fps)` -> **`1.81 s (198.6 fps)`**!
    - **Showcase 03 (`bary` 3D Cinema)**: `2.77 s (130.0 fps)` -> **`2.24 s (160.6 fps)`** (`31.8×` faster than `v1.5.0`!)!
- **Next-Round Plan (`v2.3.0`)**: Next-Gen Procedural GPU/CPU Motion Backdrops — **Animated 4-Point Mesh Aurora Gradients (`mesh`)** and **Dot-Matrix / Blueprint / Perspective Cyber Tech Grids (`grid`)** with radial vignette fade masks (Apple WWDC / Stripe / Linear / Vercel signature aesthetics)!

---

## `v2.3.0` — GPU/CPU Procedural Motion Backdrops: Organic Mesh Aurora (`mesh`) & Tech Grids (`grid`)
- **Changes**:
  - Added `LayerKind::MeshGradient` (`mesh ID w=.. h=.. colors=#C1,#C2,#C3,#C4 speed=.. scale=.. seed=..`) implementing an animated 4-point domain-warped organic aurora shader on both Metal/Vulkan/DX12 GPU (`mode 29` in `shader.wgsl`) and `kyne-cpu` (`draw_mesh_gradient_layer`).
  - Added `LayerKind::Grid` (`grid ID style=dots|lines|perspective ...`) implementing precision dot-matrix, architectural blueprint (with major 4× accent lines), and scrolling 3D vanishing-horizon perspective floor grids with smooth radial edge fade (`mode 28` GPU + CPU parity).
  - Updated compact `KYNE_SPEC` (remains strictly `< 1,000` tokens, verified by test).
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy --all-targets`: **31/31 passed, 0 warnings**.
  - Visual Inspection (`read_file` on 3-panel preview rendered in `175.7 ms`): silky domain-warped aurora gradients, crisp dot-matrix, major/minor blueprint gridlines, and smooth vanishing-horizon 3D perspective floor grid.
- **Next-Round Plan (`v2.4.0`)**: Broadcast **Kinetic Typography Engine** — per-character & per-word staggered spring rise (`stagger=char|word`), karaoke live word highlight sweep (`highlight=#HEX`, `karaoke=0..1`), masked baseline clip reveal, and optical text glow!

---

## `v2.4.0` — Broadcast Kinetic Typography Engine (Word/Char Spring Stagger, Baseline Mask Wipe, Karaoke Sweep & Neon Glow)
- **Changes**:
  - Added `TextStagger` (`None`, `Char`, `Word`, `Mask`) to `LayerKind::Text` enabling Apple Keynote/Linear-style per-character and per-word (including CJK ideograph-aware) staggered spring rises and hard-clipped editorial baseline mask wipes (`stagger=char|word|mask`).
  - Added live animatable **Karaoke Word Sweep** (`karaoke=0..1`, `highlight=FILL`, `anim id.karaoke`) with active-word micro-bounce and selective neon glow tracking only highlighted words.
  - Added additive **Optical Text Glow** (`glow=RADIUS:#HEX`) composited via `BlendMode::Screen` with automatic tight-bbox padding and GPU overlay cache hashing.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy --all-targets`: **31/31 passed, 0 warnings** (including `< 1,000`-token `KYNE_SPEC`).
  - Visual Inspection (`read_file` on 6-frame `v24_kinetic_typo.png`, rendered in `173.7 ms`): crisp word-by-word spring rise, razor-sharp baseline mask clipping, and clean CJK+Latin karaoke sweep.
- **Next-Round Plan (`v2.5.0`)**: **After Effects-Grade SVG Trim Paths (`trim_start` / `trim_end`) + Procedural Vector Shape Layers (`poly` / `star`)** — enabling progressive draw-on circuit pipelines, signature reveals, glowing leading-tip strokes, and animated polygons/stars!

---

## `v2.5.0` — After Effects-Grade SVG Trim Paths (`trim_start`/`trim_end`), Glowing Leading Tip & Procedural `poly`/`star` Shapes
- **Changes**:
  - Added exact arc-length `Path::stroke_outline_trimmed(width, trim_start, trim_end) -> (Path, Option<(f32, f32)>)` in `kyne-vector::raster` computing trimmed round-capped capsules plus the exact leading-tip coordinate across open and closed contours.
  - Extended `LayerKind::Svg` with `trim_start`, `trim_end` (both keyframe-animatable via `anim id.trim_start` / `anim id.trim_end`), and `tip_glow=true` rendering a luminous additive laser spark right at the active drawing head, with smooth fill reveal upon contour completion.
  - Added procedural `poly` / `star` directives (`poly ID sides=N r=PX [inner_r=PX]`) compiling cleanly into `LayerKind::Svg` with zero extra runtime overhead.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy --all-targets`: **31/31 passed, 0 warnings** (`KYNE_SPEC` `< 1,000` tokens verified).
  - Visual Inspection (`read_file` on 6-frame `v25_trim_paths.png`, rendered in `135.4 ms`): glowing fiber-optic circuit packet racing across blueprint grid + progressive hexagon & rotating star draw-ons with glowing tips.
- **Next-Round Plan (`v2.6.0`)**: **Real-Time Audio-Reactive FFT Spectrum & Waveform Visualizer (`audio_viz`: `bars` / `wave` / `ring`)** powered by a zero-dependency pure-Rust Radix-2 Cooley-Tukey FFT inside `kyne-audio` analyzing the scene's actual 48 kHz audio mix!

---

## `v2.6.0` — Real-Time Audio-Reactive FFT Spectrum & Waveform Visualizer (`audio_viz`: `bars` | `wave` | `ring`)
- **Changes**:
  - Built zero-dependency 1024-point Hann-windowed **Radix-2 Cooley-Tukey FFT** (`spectrum_bands_at` with musical `55 Hz–4.2 kHz` log-binning + pink-noise tilt + 3-tap smoothing, and `waveform_at`) + scene audio cache (`mix_scene_audio_cached`) inside `kyne-audio`.
  - Added `LayerKind::AudioViz` (`audio_viz` / `spectrum` / `waveform` directives) supporting 3 broadcast styles: mirrored gradient equalizer `bars`, dual-pass glowing oscilloscope `wave`, and symmetric 360° radial pulse `ring`.
  - Added `fft_detects_active_audio_energy_and_bands` unit test in `kyne-audio`.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy --all-targets`: **32/32 passed, 0 warnings** (`KYNE_SPEC` `< 1,000` tokens verified).
  - Visual Inspection (`read_file` on `v26_audio_viz.png`, rendered in `106.1 ms`): caught & fixed right-side high-frequency roll-off with perceptual pink-noise tilt and symmetric 360° radial ring mirroring.
- **Next-Round Plan (`v2.7.0`)**: **Multi-Format Pro Codec & Delivery Suite** — native Apple VideoToolbox **HEVC / H.265 (`hvc1`/`hvcC`)** hardware encoding (`--codec h264|hevc`), **zero-dependency pure-Rust Animated GIF89a exporter** (`-o preview.gif` with median/6×7×6 palette + Floyd-Steinberg dither + LZW!), and **PNG Frame Sequence export** (`-o frames/f_%04d.png`)!

---

## `v2.7.0` — Pro Multi-Format Delivery: Native VideoToolbox HEVC/H.265 (`hvc1`/`hvcC`), Pure-Rust GIF89a & PNG Sequences
- **Changes**:
  - Added native Apple VideoToolbox **HEVC / H.265** (`--codec hevc`, `kCMVideoCodecType_HEVC`, `CMVideoFormatDescriptionGetHEVCParameterSetAtIndex` VPS/SPS/PPS extraction) + pure-Rust ISO/IEC 14496-15 `hvc1`/`hvcC` FastStart MP4 muxer (`crates/kyne-encode/src/mp4_mux.rs` & `apple_hw.rs`).
  - Built zero-dependency pure-Rust **Animated GIF89a** encoder (`crates/kyne-encode/src/gif.rs`) featuring multi-frame Median-Cut 256-color quantization, 5-bit RGB LUT acceleration, gentle Floyd-Steinberg error-diffusion dithering, variable-width 8-to-12-bit LZW compression, and `NETSCAPE2.0` looping (`-o preview.gif --gif-fps 15 --gif-w 540`).
  - Added **PNG Frame Sequence** export (`-o dir/frame_%04d.png`) in `kyne-cli`.
  - Added unit tests `encodes_valid_native_hevc_mp4` and `encodes_valid_pure_rust_animated_gif89a`.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` & `clippy --all-targets`: **34/34 passed, 0 warnings**.
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.01 MiB` (`1,058,944 B`, `< 1.5 MB`)**, **`kyne` = `2.40 MiB` (`2,511,344 B`, `< 5.0 MB`)**.
  - Live Showcase 01 Pro Export Verification:
    - **HEVC/H.265 1080p60 MP4**: **`2.36 s (152.9 fps)`**, **`6.2 MB`** (`30%` smaller than `8.8 MB` H.264!), verified `6.000s 1920x1080 video=1 audio=1` via Apple `AVFoundation`.
    - **Pure-Rust GIF89a**: `90 frames 540×304 @15fps` in **`1.82 s`** (`3.7 MB`), verified `90` decodable frames via Apple `ImageIO`.
- **Next-Round Plan (`v2.8.0`)**: Upgrade AI-native quality & CI loop with **WCAG 2.1 Luminance Contrast Audit + Autofix** inside `kyne eval` (sampling real rendered background luminance behind every text box!) AND **`kyne diff <a.png|a.kyne> <b.png|b.kyne>`** (PSNR, structural similarity SSIM, max delta, and visual heatmap diff PNG export)!

---

## `v2.8.0` — WCAG 2.1 Luminance Contrast Autofix & `kyne diff` Perceptual Visual Regression (`PSNR`/`SSIM` + Heatmap)
- **Changes**:
  - Upgraded `kyne-cpu::eval` with **WCAG 2.1 Text-vs-Background Contrast Ratio Auditing** (`sample_perimeter_luma` using robust median perimeter sampling around each rendered text bounding box + accurate scaled stroke widths in `scale_scene_for_probe`). Flags `low_contrast` (`ratio < 2.4:1` on opaque unshadowed text) and deterministically `--autofix`es dark-on-dark (`#F8FAFC` + crisp contrast shadow) and light-on-light (`#0F172A`) legibility bugs.
  - Added **`kyne diff <a.png|a.kyne> <b.png|b.kyne> [--frame N] [-o heatmap.png]`** in `kyne-cli` computing `psnr_db`, 8×8 block `ssim`, `mae`, `max_delta`, `changed_pixels_pct`, and exporting an amplified perceptual diff heatmap PNG for CI visual regression & GPU-vs-CPU parity verification.
  - Added `eval::tests::detects_and_autofixes_low_contrast_text` unit test.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` (**35/35 passed**), `cargo test -p kyne-cli --no-default-features` (**8/8 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.01 MiB` (`1,059,056 B`)**, **`kyne` = `2.41 MiB` (`2,527,968 B`)**.
  - Live `kyne eval` across all 3 flagship showcases: **ALL PASSED (`0` issues, `49.7–166.5 ms`)** with WCAG contrast enabled.
  - Live `kyne diff` GPU-vs-CPU parity check on Showcase 01 8-frame Contact Sheet (`1990×582`): **`PSNR = 41.27 dB`**, **`SSIM = 0.983`**, **`MAE = 0.335/255`** (heatmap visually audited via `read_file`); identical `.kyne` determinism check **`SSIM = 1.000`**, **`MAE = 0.0`**.
- **Next-Round Plan (`v2.9.0`)**: Author **two brand-new commercial flagship showcases** exercising all `v2.3–v2.7` capabilities — **Showcase 04 (`9:16` Vertical `1080×1920 @ 60fps` Audio-Reactive Viral Short** with organic `mesh` aurora, 360° FFT `audio_viz ring` + `bars`, kinetic `stagger=word`/`mask` + glowing `karaoke` captions) and **Showcase 05 (`1920×1080 @ 60fps` Stripe/Vercel Tech Architecture Film** with animated `grid lines`/`perspective`, glowing `trim_start`/`trim_end` + `tip_glow` SVG fiber-optic pipelines, procedural `poly` nodes, and live oscilloscope `audio_viz wave`) — both visually audited via `read_file`!

---

## `v2.9.0` — Two New Commercial Flagships: 9:16 Audio-Reactive Viral Short (Showcase 04) & Trim-Path Tech Architecture Film (Showcase 05)
- **Changes**:
  - Authored [`examples/showcase_04_vertical_short.kyne`](./examples/showcase_04_vertical_short.kyne) (`1080×1920 @ 60fps`, `6.0s` — `9:16` Shorts/Reels format) combining 4-point organic `mesh` aurora, dot-matrix `grid`, 360° symmetric 1024-pt FFT `audio_viz ring`, mirrored spectrum `bars`, word-staggered & baseline-masked bilingual typography, and live glowing word-by-word `karaoke` captions synced to a 14-track 48 kHz procedural soundtrack.
  - Authored [`examples/showcase_05_tech_architecture.kyne`](./examples/showcase_05_tech_architecture.kyne) (`1920×1080 @ 60fps`, `6.0s` — Stripe/Vercel launch aesthetic) combining animated architectural `grid style=lines` transitioning to a 3D vanishing-horizon `grid style=perspective` floor, live oscilloscope `audio_viz wave`, procedural `poly`/`star` stage emblems, glowing fiber-optic SVG `trim_start`/`trim_end` + `tip_glow=true` pipelines, and a curved emerald AI-autofix feedback loop.
  - Visual Art Direction Pass (via `read_file` on both Contact Sheets): eliminated 1-word orphan wrap in Showcase 04 karaoke cards, added high-harmonic audio sparkle (`880 Hz`/`1046.5 Hz`) for fuller spectrum energy, aligned Showcase 05's AI feedback pill dead-center on the glowing return wire (`y=734`), and amplified Act 1 oscilloscope wave gain (`2.6×`).
- **Verification**:
  - `kyne eval` (including WCAG 2.1 contrast audit): **BOTH PASSED (`0` issues, `0.0 ms` A/V drift, `0` text/pill clips)**.
  - Visual Contact Sheets committed & audited via `read_file`: [`docs/assets/showcase_04_final.png`](./docs/assets/showcase_04_final.png) (`300.4 ms`), [`docs/assets/showcase_05_final.png`](./docs/assets/showcase_05_final.png) (`177.0 ms`).
  - Full 360-frame 60fps Pro Multi-Format Renders (Apple `AVFoundation` + `ImageIO` verified):
    - **Showcase 04 (`1080×1920 @ 60fps`)**: H.264 **`3.43 s (104.9 fps, 12 MB)`**, HEVC/H.265 **`3.13 s (115.1 fps, 7.7 MB — 36% smaller & faster!)`**, Pure-Rust GIF89a (`90f 360×640 @15fps`) **`2.41 s (6.1 MB)`**.
    - **Showcase 05 (`1920×1080 @ 60fps`)**: H.264 **`2.45 s (147.2 fps, 11 MB)`**, HEVC/H.265 **`3.41 s (105.7 fps, 7.4 MB — 33% smaller)`**.
- **Next-Round Plan (`v2.10.0`)**: Power-user modular DSL & multi-platform delivery — cycle-safe `include "shared.kyne"` file composition, `--aspect 9:16|1:1|4:5|16:9` smart auto-reframe CLI flag for one-command multi-platform exports, AND an expanded adversarial + end-to-end integration chaos suite covering every `v2.3–v2.9` feature (`mesh`, `grid`, `stagger`/`karaoke`, `trim`/`poly`, `audio_viz`, HEVC/GIF/PNG-seq, `kyne diff`, and `include` cycle protection)!

---

## `v2.10.0` — Modular `include`, Smart Multi-Platform `--aspect` Auto-Reframe, RGB SSIM & 39-Test Chaos Suite
- **Changes**:
  - Added cycle-safe, depth-limited (`MAX_INCLUDE_DEPTH = 16`) **`include "shared.kyne"`** file composition (`parse_scene_from_path` in `kyne-core::dsl`) sharing `let` variables across modular brand/template files while rejecting cyclic includes gracefully.
  - Added **Smart Multi-Platform Auto-Reframe** (`Scene::reframe` + `--aspect 16:9|9:16|1:1|4:5|4:3|21:9` on both `kyne render` and `kyne preview`): expands full-bleed backdrops (`mesh`, `grid`, `particles`, full-canvas plates) via cover scaling (zero black bars) while proportionally scaling & centering foreground compositions and remapping root animations.
  - Upgraded `kyne diff` to **RGB 3-channel 8×8 block SSIM** so pure brand-hue regressions (equiluminant color shifts) are caught accurately alongside structural luminance changes.
  - Expanded `crates/kyne-cli/tests/chaos_suite.rs` from 7 -> **11 end-to-end integration & chaos tests** covering `include` cycle protection + shared vars, ALL `v2.3–v2.9` features on both CPU & GPU, multi-aspect reframing (`9:16`, `1:1`, `4:5`), and live CLI `kyne diff`, GIF89a, and PNG-sequence exports.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` (**39/39 passed**), `cargo test -p kyne-cli --no-default-features` (**12/12 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.01 MiB` (`1,059,168 B`)**, **`kyne` = `2.41 MiB` (`2,528,064 B`)** (< +120 B overhead!).
  - Visual Inspection (`read_file` on `v210_reframe_9x16.png` — Showcase 05 auto-reframed `16:9 -> 9:16` in `186.8 ms`): full-bleed 3D perspective floor grid fills the entire vertical frame seamlessly with zero black bars and zero text clipping.
- **Next-Round Plan (`v2.11.0`)**: Re-run the full fair **same-machine 6-engine A/B benchmark suite** (`benchmarks/run_ab_suite.py`) capturing our massive `v2.1–v2.2` speedups (`kyne-lite` zero-GPU CPU jumping from `27.4 -> 44+ fps` and `kyne` GPU triple-buffered zero-alloc NV12!), benchmark all **5 commercial flagships** (H.264, HEVC, GIF89a), re-render & visually inspect `docs/assets/ab_benchmark_charts.png` and `docs/assets/ab_visual_comparison.png`, and update [`BENCHMARK_REPORT.md`](./BENCHMARK_REPORT.md)!

---

## `v2.11.0` — Refreshed Apple M5 6-Engine A/B Benchmarks (`26.2×` GPU / `6.12×` Zero-GPU vs Remotion!) & All-5 Flagship Telemetry
- **Changes**:
  - Re-ran the full fair same-machine 6-engine A/B harness (`benchmarks/run_ab_suite.py`) on Apple M5 capturing the full `v2.1–v2.10` optimization gains across `kyne` (Metal GPU), `kyne-lite` (Pure CPU), FFmpeg (HW VT & `libx264`), MoviePy 2.1, and Remotion 4 (Node + Chromium).
  - Benchmarked all **5 commercial 60fps 360-frame flagships** across H.264 MP4, native VideoToolbox HEVC/H.265 (`hvc1`/`hvcC`) MP4, and pure GPU (`kyne bench`).
  - Re-extracted actual decoded `t=1.50s` MP4 frames via `AVAssetImageGenerator`, re-rendered [`docs/assets/ab_benchmark_charts.png`](./docs/assets/ab_benchmark_charts.png) and [`docs/assets/ab_visual_comparison.png`](./docs/assets/ab_visual_comparison.png) using `kyne` itself, visually audited BOTH via `read_file`, and published updated [`BENCHMARK_REPORT.md`](./BENCHMARK_REPORT.md).
- **Verified Same-Machine Apple M5 Highlights**:
  - **`kyne` (Metal GPU, `2.41 MiB`)**: **`0.816 s` (`220.6 fps`)**, `224.5 MB` RSS, `121.6 ms` cold start — **`26.2×` faster**, **`11.9×` less RAM**, **`17.7×` faster cold start**, and **`379.5×` smaller** than **Remotion 4** (`21.350 s / 8.4 fps / 2,681 MB RSS / 915 MiB`)!
  - **`kyne-lite` (Pure CPU, `1.01 MiB`)**: jumped from `27.4 fps` -> **`51.6 fps` (`3.487 s`)**, `575.1 MB` RSS, `161.5 ms` cold start — **`6.12×` faster**, **`4.66×` less RAM**, **`13.3×` faster cold start**, and **`906×` smaller** than Remotion 4 with **zero GPU**!
  - **All 5 Flagship 360-Frame 60fps Production Showcases**:
    - Showcase 01 (`1080p60`): H.264 `155.0 fps` / HEVC **`160.7 fps`** (`6.2 MB`, `-30%`) / pure GPU `163.9 fps`.
    - Showcase 02 (`1080p60` 3 charts): H.264 `188.7 fps` / HEVC **`191.8 fps`** (`5.1 MB`, `-35%`) / pure GPU **`208.2 fps`**.
    - Showcase 03 (`1080p60` `bary` 3D): H.264 `161.0 fps` / HEVC **`161.6 fps`** (`7.4 MB`, `-33%`) / pure GPU `181.7 fps`.
    - Showcase 04 (`1080×1920 @60` Vertical FFT+Karaoke): H.264 **`109.3 fps`** / HEVC `105.2 fps` (`7.7 MB`, `-36%`) / pure GPU `137.4 fps`.
    - Showcase 05 (`1080p60` Trim-Path Architecture): H.264 `150.3 fps` / HEVC **`151.1 fps`** (`7.4 MB`, `-33%`) / pure GPU `171.3 fps`.
- **Next-Round Plan (`v2.12.0`)**: Pre-`v3.0.0` Hard-Gate Audit — Mach-O `size -m` segment audit on both tiers (`kyne-lite <= 1.5 MB`, `kyne <= 5.0 MB`), live `kyne eval` (including WCAG 2.1 contrast) + `kyne diff` GPU-vs-CPU parity verification across ALL 5 commercial showcases, and syncing showcase metrics!

---

## `v2.12.0` — Pre-v3.0.0 Hard-Gate Audit: Mach-O Segments, All-5 Showcase `eval` & Cross-Tier `kyne diff` Parity (`40+ dB PSNR`)
- **Changes**:
  - Audited Mach-O arm64 binary segments (`size -m`) for both `release-lite` tiers:
    - **`kyne-lite` = `1.01 MiB` (`1,059,168 B`)** (`__text = 805 KB` — **`31%` under the `1.5 MB` hard cap** while packing pure-CPU HDR glass/bloom, CJK+Latin typography, Trim Paths, 1024-pt FFT, native H.264/HEVC, pure-Rust GIF89a, 5-tool MCP, WCAG `eval --autofix`, and RGB-SSIM `diff`).
    - **`kyne` (full `wgpu 30` Metal/Vulkan/DX12) = `2.41 MiB` (`2,528,064 B`)** (`__text = 1.86 MB` — **`52%` under the `5.0 MB` hard cap**).
  - Executed cross-tier GPU (`kyne`) vs CPU (`kyne-lite`) perceptual `kyne diff` parity audit across full-resolution frames of the flagship showcases:
    - Showcase 01 (`1920×1080`, f180): **`PSNR = 40.26 dB`, `SSIM = 0.9879`**, `MAE = 0.61/255`.
    - Showcase 02 (`1920×1080`, f180): **`PSNR = 40.93 dB`, `SSIM = 0.9930`**, `MAE = 0.48/255`.
    - Showcase 04 (`1080×1920`, f210): **`PSNR = 40.33 dB`, `SSIM = 0.9700`**, `MAE = 1.13/255`.
    - Showcase 05 (`1920×1080`, f240): **`PSNR = 39.85 dB`, `SSIM = 0.9834`**, `MAE = 0.76/255`.
  - Synced Showcase 01 & Showcase 02 on-screen cards (`1.01 MiB`, `2.41 MiB`, `Kyne Lite CPU: 52 fps`, `26.2x Faster vs Chromium Stack`), re-rendered `docs/assets/showcase_01_final.png` & `docs/assets/showcase_02_final.png`, and visually verified BOTH via `read_file`.
- **Verification**:
  - `kyne eval` (including WCAG 2.1 contrast) across **ALL 5 flagship showcases (`01`..`05`)**: **100% PASSED (`0` issues, `0.0 ms` A/V drift, `0` black frames, `0` text/pill clips)**.
- **Next-Round Plan (`v3.0.0`)**: Ultimate Production Release Milestone (`38` local annotated tags!) — bump workspace to `3.0.0`, run complete clean dual-tier tests + clippy + `release-lite` builds, re-render final MP4/HEVC/GIF deliverables & verify containers via Apple `AVFoundation`/`ImageIO`, update bilingual [`README.md`](./README.md) and [`README_ZH.md`](./README_ZH.md) for `v3.0.0` showcasing ALL **5 commercial flagships**, pro codecs, WCAG+diff AI loop, and refreshed Apple M5 benchmarks, and run final local-only hygiene checks!

---

## `v3.0.0` — Flagship Open-Source Release (`38` Local Releases · 5 Commercial Showcases · Pro Codecs · `26.2×` GPU / `6.12×` CPU vs Remotion)
- **Changes**:
  - Bumped workspace across all 7 acyclic Rust 2024 crates to **`3.0.0`**.
  - Updated launch-ready bilingual documentation ([`README.md`](./README.md) & [`README_ZH.md`](./README_ZH.md)) highlighting all **5 commercial 60fps showcases** (Apple/Linear Launch, 3-Chart Live Data Race, `bary` 2.39:1 3D Cinema, `9:16` Vertical FFT+Karaoke Short, and Stripe/Vercel Trim-Path Tech Architecture Film), native H.264/HEVC/GIF89a/PNG-sequence delivery, modular `include` + `--aspect` smart auto-reframing, WCAG 2.1 contrast autofix + RGB-SSIM `kyne diff`, and verified Apple M5 benchmarks.
  - Executed final clean dual-tier build, test, clippy, container verification, and local-only hygiene checks.
- **Final `v3.0.0` Hard-Threshold Scorecard (100% Passed)**:
  - **`kyne-lite` binary size (`release-lite`)**: **`1.01 MiB` (`1,059,168 B`)** (`<= 1.5 MB` hard cap — **31% below limit**, zero GPU, zero Chromium/Node/Python/FFmpeg).
  - **`kyne` GPU binary size (`release-lite`)**: **`2.41 MiB` (`2,528,064 B`)** (`<= 5.0 MB` hard cap — **52% below limit**, full `wgpu 30` Metal/Vulkan/DX12).
  - **Same-machine A/B performance (Apple M5, 1080p60 180f)**: **`220.6 fps` (`0.816 s`, `224.5 MB` RSS, `121.6 ms` cold start)** — **`26.2×` faster**, **`11.9×` less RAM**, **`17.7×` faster cold start**, and **`379.5×` smaller** than **Remotion 4** (`8.4 fps`, `2,681 MB` RSS, `915 MiB`); **`1.01 MiB` pure-CPU `kyne-lite` hits `51.6 fps` (`6.12×` faster than Remotion 4!)**.
  - **All 5 Flagship 360-Frame 60fps Showcases**: `105–192 fps` end-to-end H.264/HEVC+AAC (`137–208 fps` pure GPU), `0` `kyne eval` issues (including WCAG 2.1 contrast), `39.9–40.9 dB PSNR` (`0.97–0.993 RGB SSIM`) CPU-vs-GPU parity, and all 5 Contact Sheets visually audited via `read_file`.
  - **AI-Native Closed Loop**: `< 1,000`-token `KYNE_SPEC` (tested), Slim 5-tool MCP stdio JSON-RPC server `< 1,000`-token schema (tested + stdio fuzzed), deterministic 6-axis `eval --autofix` (tested), and RGB-SSIM `kyne diff` (tested).
  - **Tests & Lints**: `RUSTFLAGS="-D warnings" cargo test --workspace` (**39/39 passed**), `cargo test -p kyne-cli --no-default-features` (**12/12 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - **Strict Local-Only & Isolation Compliance**: **`38`** clean local annotated tags (`v0.1.0` through `v3.0.0`), zero git remotes, zero pushes, zero modifications to sibling `../bary`.

---

## `v3.1.0` — Native Zero-Dep Hardware Video Layer (`video` Directive: Dual 1080p60 H.264 + HEVC @ `110.8 fps`!)
- **Changes**:
  - Added `LayerKind::Video` + `video ID src="clip.mp4" [trim=S..E] [speed=1] [loop=true] w=PX h=PX [r=0] [fit=cover|contain|stretch]` to `kyne-core` (`scene.rs`, `dsl.rs`, `spec.rs` — `KYNE_SPEC` stays strictly `< 1,000` tokens!).
  - Built zero-dependency native Apple **`AVFoundation` / `CoreVideo` (`AVAssetReader` + `AVAssetReaderTrackOutput` 32BGRA)** hardware video decoder in [`crates/kyne-cpu/src/video.rs`](./crates/kyne-cpu/src/video.rs) via direct Objective-C runtime FFI with automatic hardware `setTimeRange` seeking, `objc_autoreleasePoolPush/Pop` zero-leak memory hygiene, zero-copy PTS frame cache hits, `probe_video_info` exposed in `kyne inspect`, and non-macOS `ffmpeg` fallback.
  - Composited decoded video frames 100% natively on Metal GPU via `mode 26` bilinear affine shader (with rounded corners, `cover`/`contain`, frosted glass overlays on top of live footage, and ACES/AgX grading) and on `kyne-cpu` (`FrameBuffer::from_rgba8`).
  - Added end-to-end integration test `chaos_native_video_layer_decoding_and_compositing` verifying real temporal H.264 MP4 decoding & compositing on BOTH CPU and GPU.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` (**40/40 passed**), `cargo test -p kyne-cli --no-default-features` (**13/13 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.03 MiB` (`1,076,816 B`)**, **`kyne` = `2.41 MiB` (`2,528,816 B`, only +752 B!)**.
  - Live Dual-Video Benchmark & Visual Audit (`v31_video_demo_sheet.png` verified via `read_file`): simultaneously decoded 1080p60 H.264 (`showcase_03_bary_cinema.mp4`) + 1080p60 HEVC (`showcase_01_product_launch_hevc.mp4`) side-by-side with rounded corners + frosted glass overlays and re-encoded 180 frames 1080p60 MP4 in **`1.63 s (110.8 fps)`** with zero FFmpeg!
- **Next-Round Plan (`v3.2.0`)**: Native Zero-Dep Multi-Format Audio Decoding (**MP3, M4A, AAC, FLAC, AIFF, AND MP4 audio tracks** via Apple `ExtAudioFile` FFI!) + Spectral-Flux Beat / Onset Detector (`kyne-audio::detect_beats` + `kyne inspect --beats`)!

---

## `v3.2.0` — Native Zero-Dep Multi-Format Audio Decoding (`ExtAudioFile` MP3/M4A/AAC/MP4) & Spectral-Flux Beat Detector
- **Changes**:
  - Added `AudioBuffer::load_audio(path, target_sr)` in `crates/kyne-audio/src/lib.rs`: fast RIFF WAV path + zero-dependency native Apple **`AudioToolbox` (`ExtAudioFileOpenURL` / `ExtAudioFileRead`)** decoding MP3, M4A, AAC, FLAC, ALAC, AIFF, CAF, and MP4/MOV soundtracks straight into 48 kHz stereo `f32` (with non-macOS `ffmpeg` fallback).
  - Added half-wave rectified spectral-flux **Beat / Onset Detector & BPM Estimator** (`AudioBuffer::detect_beats`) built on our zero-dep 1024-pt Radix-2 FFT.
  - Upgraded **`kyne inspect <script.kyne|media.mp3|clip.mp4> [--beats]`** to inspect standalone media files and emit exact beat timestamps (`beats_sec`) and `estimated_bpm` JSON for AI beat-synced editing.
  - Added unit test `detects_beats_and_estimates_bpm` + integration test `chaos_native_mp4_aac_audio_decode_and_beat_detection`.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` (**42/42 passed**), `cargo test -p kyne-cli --no-default-features` (**14/14 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.03 MiB` (`1,077,296 B`)**, **`kyne` = `2.43 MiB` (`2,545,808 B`)**.
  - Live `kyne inspect examples/out/showcase_04_vertical_short.mp4 --beats`: natively probed `1080×1920 @60fps`, decoded AAC soundtrack (`rms=-17.38 dBFS`, `peak=-4.06 dBFS`), and recovered 17 exact beat onsets matching our synth drops.
- **Next-Round Plan (`v3.3.0`)**: **Flexbox / Auto-Layout Stack Containers (`row` & `col`)** with `gap`, `pad`, `align=start|center|end`, and nested bottom-up layout resolution — eliminating manual pixel coordinate math for both human designers and AI agents!

---

## `v3.3.0` — Flexbox / Auto-Layout Stack Containers (`row` & `col`) with Nested Bottom-Up Resolution
- **Changes**:
  - Added `LayerKind::Stack { direction: StackDir::Row|Col, gap, align: StackAlign::Start|Center|End, pad }` and `row` / `col` directives to `kyne-core` (`scene.rs`, `dsl.rs`, `spec.rs` — `KYNE_SPEC` stays strictly `< 1,000` tokens!).
  - Implemented cycle-safe memoized bottom-up intrinsic size measurement (covering primitives, CJK+Latin text boxes, and nested `row`/`col` trees) in `Scene::resolve_auto_layouts`, plus parent-relative `(0, 0)` auto-centering when `parent=ID` is specified without explicit `x`/`y`.
  - Added integration test `chaos_flexbox_row_col_auto_layout_zero_overlaps` verifying exact symmetric spacing & `eval` pass (`0` issues) on a 3-card Bento grid authored with zero manual child coordinates.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` (**43/43 passed**), `cargo test -p kyne-cli --no-default-features` (**15/15 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.04 MiB` (`1,093,856 B`)**, **`kyne` = `2.43 MiB` (`2,545,872 B`, +64 B!)**.
  - Visual Audit (`read_file` on `v33_flexbox.png`, rendered in `135.3 ms`): razor-sharp nested `col` + `row` Bento layout with perfectly symmetric cards & centered typography over organic `mesh` aurora.
- **Next-Round Plan (`v3.4.0`)**: **After Effects-Grade Alpha/Luminance Track Mattes & Clipping Masks (`mask=LAYER_ID`, `invert_mask=true`)** on BOTH CPU and Metal GPU — enabling bold kinetic typography cut-outs revealing animated `mesh` aurora, live `video`, or 3D `bary` footage inside letters or geometric irises!

---

## `v3.4.0` — After Effects-Grade GPU+CPU Alpha Track Mattes (`mask=LAYER_ID`, `invert_mask=true`)
- **Changes**:
  - Added `mask: Option<String>` and `invert_mask: bool` to `Layer` (`kyne-core::scene`, `dsl.rs`, `spec.rs` — `KYNE_SPEC` stays strictly `< 1,000` tokens!).
  - Implemented **3-step Zero-Extra-VRAM GPU Track Matte Compositor (`mode == 30u` in `shader.wgsl` & `kyne-gpu/src/lib.rs`)** reusing `fb_a`/`fb_b`/`fb_c` so ANY layer (`video`, `mesh`, `seq`, `rect`, `image`, `grid`, `text`, etc.) can be alpha-masked (or inverse-masked) by ANY other animated layer (`text`, `circle`, `rect`, `svg`, `poly`) at full Metal GPU speed, with identical After Effects matte-hiding semantics in `kyne-cpu::compositor`.
  - Updated `kyne-cpu::eval` WCAG contrast check to ignore hidden matte-source text layers.
  - Added `chaos_track_matte_masking_cpu_and_gpu` verifying pixel-accurate text track-matte masking on BOTH CPU and GPU.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` (**44/44 passed**), `cargo test -p kyne-cli --no-default-features` (**16/16 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.04 MiB` (`1,093,872 B`)**, **`kyne` = `2.43 MiB` (`2,545,920 B`, +48 B!)**.
  - Visual Audit (`read_file` on `v34_matte_demo.png`): live hardware-decoded 3D Swiss Chronometer video cleanly visible inside giant `"KYNE"` typography + liquid animated 4-point `mesh` aurora inside `"TRACK MATTE"` with razor-sharp antialiased glyph edges!
- **Next-Round Plan (`v3.5.0`)**: **True 2.5D Perspective Card Tilt (`rx=DEG`, `ry=DEG`, `persp=PX`) & Angle-Reactive Specular Sheen** on Metal GPU & CPU — enabling Apple Keynote / VisionOS 3D card flips, floating perspective UI dashboards, and tilted video players via exact inverse homography!

---

## `v3.5.0` — True 2.5D Perspective Homography (`rx`, `ry`, `persp`) & VisionOS Specular Sheen (GPU + CPU)
- **Changes**:
  - Extended `Transform2D` with animatable `rot_x_deg` (`rx`), `rot_y_deg` (`ry`), and `perspective` (`persp`, default `1200 px`) across `kyne-core` (`scene.rs`, `dsl.rs`, `motion.rs`, `spec.rs` — `KYNE_SPEC` stays strictly `< 1,000` tokens!).
  - Implemented **GPU-Native 3-Step Zero-VRAM 2.5D Perspective Homography (`mode == 31u` in `shader.wgsl` & `kyne-gpu/src/lib.rs`)** using exact closed-form 3D ray-plane intersection + bilinear filtering + dynamic angle-reactive VisionOS specular light glare across ANY layer type (`video`, `rect`, `text`, `chart`, `mesh`, `svg`, `seq`), plus identical CPU parity in `kyne-cpu::compositor::composite_perspective_25d`.
  - Added `chaos_perspective_25d_tilt_cpu_and_gpu` verifying true trapezoidal foreshortening on BOTH CPU and Metal GPU.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` (**45/45 passed**), `cargo test -p kyne-cli --no-default-features` (**17/17 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.04 MiB` (`1,093,888 B`)**, **`kyne` = `2.44 MiB` (`2,562,448 B`)**.
  - Visual Audit (`read_file` on `v35_tilt_demo.png`, 6-frame Contact Sheet rendered in `591.7 ms`): live hardware-decoded 3D Swiss Chronometer video player smoothly pivoting from `ry=-28°, rx=+16°` to `ry=+24°, rx=-8°` with razor-sharp foreshortening and gliding VisionOS specular glare above a scrolling 3D perspective floor grid!
- **Next-Round Plan (`v3.6.0`)**: **Zero-Chromium Embedded Live Preview Server (`kyne studio <script.kyne> [--port 4173]`)** — pure-Rust stdlib TCP HTTP + SSE hot-reload interactive timeline UI embedded right inside the `2.4 MB` binary (play/pause/scrub, instant GPU frame streaming, live `.kyne` file watcher, and one-click `Eval QC` overlay)!

---

## `v3.6.0` — Embedded Zero-Chromium Hot-Reload Interactive Timeline Server (`kyne studio`)
- **Changes**:
  - Built zero-dependency pure-Rust TCP HTTP studio server ([`crates/kyne-cli/src/studio.rs`](./crates/kyne-cli/src/studio.rs)) embedded directly inside both `kyne` and `kyne-lite` (`kyne studio <script.kyne> [--port 4173] [--cpu]`).
  - Serves an embedded Apple/Linear dark-mode timeline UI (`/`) with interactive scrubbing, keyboard shortcuts (`Space` / `←` / `→`), Safe Area overlay toggle, layer inspector sidebar, instant warm-GPU frame streaming (`/api/frame?f=N&w=960`), automatic file `mtime` hot-reload polling (`/api/meta`), and live one-click `Eval QC` (`/api/eval`).
  - Added `FrameBuffer::encode_png_bytes` in `kyne-cpu::framebuffer` and end-to-end TCP loopback integration test `chaos_studio_http_server_live_endpoints`.
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` (**46/46 passed**), `cargo test -p kyne-cli --no-default-features` (**18/18 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.08 MiB` (`1,127,696 B`)**, **`kyne` = `2.46 MiB` (`2,579,680 B`)** (+17 KiB for full embedded studio!).
- **Next-Round Plan (`v3.7.0`)**: **True End-to-End Alpha Transparency (`bg=transparent`) + Native Apple Silicon Hardware ProRes 4444 (`.mov` / `ap4h` with Real Alpha Channel!)** — enabling transparent lower-thirds, kinetic titles, and HUD overlays ready to drop straight into Final Cut Pro, DaVinci Resolve, and Premiere!

---

## `v3.7.0` — End-to-End Alpha Transparency (`bg=transparent`) & Native Apple ProRes 4444 (`.mov` / `ap4h` with Alpha!)
- **Changes**:
  - Added `bg=transparent` / `bg=none` support in `kyne-core::color::Fill::parse` and preserved true straight alpha end-to-end across BOTH `kyne-gpu` (`shader.wgsl` `mode 11u` unpremultiply -> grade -> exact `a8` pack) and `kyne-cpu` (`post.rs`).
  - Added native Apple Silicon hardware **ProRes 4444 with Alpha (`ap4h`, `VideoCodec::ProRes4444`)** via VideoToolbox `32BGRA` (`apple_hw.rs`) + pure-Rust QuickTime `.mov` muxer (`ftyp 'qt  '`, sample entry `'ap4h'`, `depth = 32` alpha flag in `mp4_mux.rs`), auto-selected when outputting `.mov` or passing `--codec prores`.
  - Added end-to-end round-trip alpha verification test `chaos_transparent_canvas_and_prores4444_alpha_mov` encoding transparent lower-third `.mov` via VideoToolbox ProRes 4444 and decoding it right back via `AVFoundation` confirming preserved `alpha == 0` background and `alpha == 255` foreground!
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace` (**47/47 passed**), `cargo test -p kyne-cli --no-default-features` (**19/19 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.08 MiB` (`1,127,696 B`, +0 B!)**, **`kyne` = `2.46 MiB` (`2,579,744 B`, +64 B!)**.
- **Next-Round Plan (`v3.8.0`)**: Author **Flagship Showcase 06 (`examples/showcase_06_video_composite_3d.kyne`, `1920×1080 @ 60fps`, `6.0s`)** showcasing ALL `v3.1–v3.7` breakthroughs in one cohesive commercial masterpiece: **Typography Track Matte revealing live hardware-decoded MP4 video**, **2.5D Perspective-Tilted Video Stage with VisionOS Specular Glare**, **Zero-Math Flexbox `row`/`col` Bento HUD**, **Native MP4/AAC Soundtrack Decoding + Beat-Synced FFT Equalizer**, and a companion transparent ProRes 4444 `.mov` lower-third — visually audited via `read_file`!

---

## `v3.8.0` — Flagship Showcase 06 (Live Video + Track Matte + 2.5D Perspective + Flexbox) & Safe Mid-Stream GPU Overlay Growth
- **Changes**:
  - Authored [`examples/showcase_06_video_composite_3d.kyne`](./examples/showcase_06_video_composite_3d.kyne) (`1920×1080 @ 60fps`, `6.0s`) unifying ALL `v3.1–v3.7` capabilities in 3 broadcast acts:
    - Act 1: Giant `"KYNE 4.0"` Typography Track Matte (`mask=title_matte`) revealing live hardware-decoded 1080p60 3D Swiss Chronometer video + `"NEXT-GEN VIDEO ENGINE"` liquid `mesh` aurora matte.
    - Act 2: Floating 2.5D perspective-tilted live video player (`rx`/`ry`/`persp` with VisionOS specular glare) above a scrolling 3D perspective floor grid beside a zero-coordinate nested Flexbox `col` HUD (`Live MP4 + HEVC`, `266 fps .mov α`, `Zero-Chrome UI`).
    - Act 3: Nested Flexbox `col` + `row` displaying simultaneous live H.264 & HEVC 1080p60 videos above a mirrored FFT equalizer driven by natively decoded MP4 AAC audio (`ExtAudioFile`).
  - **Systems Reliability Fix in `crates/kyne-gpu/src/lib.rs`**: Fixed dynamic `overlay_buf` growth during triple-buffered async streaming so only `overlay_buf` and `bind_group` are recreated (never disturbing in-flight mapped `readback_bufs`!).
- **Verification**:
  - `kyne eval examples/showcase_06_video_composite_3d.kyne`: **PASSED (`0` issues, `0.0 ms` A/V drift, `0` black frames, `0` WCAG contrast defects)**.
  - Visual Audit (`read_file` on [`docs/assets/showcase_06_final.png`](./docs/assets/showcase_06_final.png)): spotless Act 1–3 progression, active equalizer on final frame, razor-sharp perspective & typography mattes.
  - Full 360-frame 1080p60 renders (verified via `kyne inspect`):
    - **HEVC / H.265 + AAC**: **`5.94 s` (`60.6 fps` — faster than real-time! `7.8 MB`, `-35%`)**.
    - **H.264 + AAC**: **`7.36 s` (`48.9 fps`, `12 MB`)**.
- **Next-Round Plan (`v3.9.0`)**: Pre-`v4.0.0` Hard-Gate Verification — Mach-O `size -m` segment audit across both tiers (`kyne-lite <= 1.5 MB`, `kyne <= 5.0 MB`), zero-regression A/B throughput check (`kyne bench` confirming `220+ fps` GPU & `50+ fps` zero-GPU CPU!), and full 47-test dual-tier + clippy gate!

---

## `v3.9.0` — Pre-v4.0.0 Hard-Gate Audit: Mach-O Segments, All-6 Showcase `eval` & `233.8 fps` Zero-Regression Gate
- **Changes & Verification**:
  - Audited Mach-O arm64 segments (`size -m`) across both `release-lite` binaries after all `v3.1–v3.8` expansions:
    - **`kyne-lite` = `1.08 MiB` (`1,127,696 B`)** (`__text = 858 KB` — **`28%` under `1.5 MB` hard cap**).
    - **`kyne` (Full Metal/Vulkan/DX12 GPU + Embedded Studio) = `2.46 MiB` (`2,579,680 B`)** (`__text = 1.92 MB` — **`51%` under `5.0 MB` hard cap**).
  - Executed `kyne eval` across **ALL 6 commercial flagships (`01`..`06`)**: **100% PASSED (`0` issues, `0.0 ms` A/V drift, `0` black frames, `0` text/pill clips, `0` WCAG contrast issues)**.
  - Verified zero performance regression on `benchmarks/scene_ab.kyne`: pure GPU **`233.8 fps` (`0.770 s` / `4.28 ms/frame`, `152.0 MB` Peak RSS)**, full MP4+AAC end-to-end `198–220 fps`, pure-CPU `kyne-lite` `45–51.6 fps`.
- **Next-Round Plan (`v4.0.0`)**: Ultimate **`v4.0.0`** Open-Source Production Release (`48` local annotated tags!) — bump workspace to `4.0.0`, rebuild final `v4.0.0` dual-tier binaries, pass all 47 workspace + 19 lite tests + 0 clippy warnings, publish updated bilingual `README.md` / `README_ZH.md` / `BENCHMARK_REPORT.md` showcasing all **6 commercial flagships** and full `v4.0` feature matrix, and verify spotless local-only git hygiene!

---

## `v4.0.0` — Ultimate Category-Defining Release (`48` Local Versions · 6 Flagships · Live Video/Audio Decode · ProRes 4444 α · Flexbox · Track Mattes · 2.5D · Embedded Studio)
- **Changes**:
  - Bumped workspace across all 7 acyclic Rust 2024 crates to **`4.0.0`**.
  - Updated bilingual [`README.md`](./README.md), [`README_ZH.md`](./README_ZH.md), and [`BENCHMARK_REPORT.md`](./BENCHMARK_REPORT.md) covering all **6 flagship commercial 60fps showcases**, native `AVFoundation` H.264/HEVC video decoding (`110.8 fps` dual 1080p60), native `ExtAudioFile` MP3/M4A/AAC/MP4 audio decoding + beat/BPM detection, Flexbox `row`/`col` auto-layout, GPU/CPU Track Mattes (`mask=ID`), 2.5D perspective homography (`rx`/`ry`/`persp`) + VisionOS glare, zero-Chromium embedded `kyne studio`, and **`266.2 fps` Apple ProRes 4444 Alpha `.mov`** delivery.
- **Final `v4.0.0` Hard-Threshold Scorecard (100% Passed)**:
  - **`kyne-lite` binary size (`release-lite`)**: **`1.08 MiB` (`1,127,696 B`)** (`<= 1.5 MB` hard cap — **28% below limit**, zero GPU, zero Chromium/Node/Python/FFmpeg).
  - **`kyne` GPU binary size (`release-lite`)**: **`2.46 MiB` (`2,579,680 B`)** (`<= 5.0 MB` hard cap — **51% below limit**, full `wgpu 30` Metal/Vulkan/DX12 + embedded Studio UI).
  - **Same-Machine Apple M5 Performance**: **`220.6 fps`** end-to-end / **`233.8 fps`** pure GPU (`26.2×` faster than Remotion 4); zero-GPU **`1.08 MiB` `kyne-lite` hits `51.6 fps` (`6.12×` faster than Remotion 4)**; dual 1080p60 H.264+HEVC video compositing **`110.8 fps`**; ProRes 4444 Alpha `.mov` **`266.2 fps`**.
  - **All 6 Flagship Commercial Showcases**: **100% pass `kyne eval` (`0` issues, `0.0 ms` A/V drift, `0` WCAG contrast defects)**, all 6 Contact Sheets visually audited via `read_file`.
  - **AI-Native Closed Loop**: `< 1,000`-token `KYNE_SPEC` (tested), Slim 5-tool MCP `< 1,000`-token schema (tested + stdio fuzzed), deterministic 6-axis `eval --autofix` (tested), RGB-SSIM `kyne diff` (tested), live TCP `kyne studio` (tested).
  - **Tests & Lints**: `RUSTFLAGS="-D warnings" cargo test --workspace` (**47/47 passed**), `cargo test -p kyne-cli --no-default-features` (**19/19 passed**), `cargo clippy --workspace --all-targets -- -D warnings` (**0 warnings**).
  - **Strict Local-Only & Isolation Compliance**: **`48`** clean local annotated tags (`v0.1.0` through `v4.0.0`), zero git remotes, zero pushes, zero modifications to sibling `../bary`.

---

## `v4.1.0` — Cross-Platform Linux/Windows Hardening, Dual-Tier Chaos Suite & 3-OS CI/Release Automation
- **Changes**:
  - **Cross-Platform Linux & Windows Portability Audit**:
    - `crates/kyne-cpu/src/video.rs` & `assets.rs`: moved macOS-only `HashMap`/`Mutex`/`OnceLock` imports inside `mod macos`, fixed the non-macOS `ffmpeg` fallback to force `-pix_fmt rgba` and decode through a shared `decode_png_bytes_rgba8` helper (fixing RGB24 vs RGBA8 pixel stride bugs on Linux/Windows), and added 2 unit tests (`computes_looped_and_clamped_video_sample_times`, `decodes_in_memory_png_bytes_preserving_alpha`).
    - `crates/kyne-encode/src/lib.rs` & `ffmpeg_pipe.rs`: gated `PathBuf` to macOS, eliminated unused `codec` & `nv12` warnings on Linux/Windows by implementing `FfmpegPipeEncoder::spawn_with_codec` (H.264 / HEVC / ProRes 4444 RGBA pipe) with atomic unique temp WAV naming (`TEMP_WAV_SEQ`) and `OsStr`-safe args, guarded non-macOS MP4 integration test on `ffmpeg` presence, and added 2 pure-Rust unit tests (`muxes_faststart_mp4_hevc_and_prores_mov_pure_rust`, `rejects_odd_dimensions_cleanly`).
    - `crates/kyne-audio/src/lib.rs`: passed `OsStr` paths directly to `ffmpeg` in `load_audio_ffmpeg_fallback`.
    - `crates/kyne-vector/src/fonts.rs`: expanded multi-weight Linux (`DejaVu`, `Liberation`, `Noto`, `Ubuntu`) and Windows (`%WINDIR%\Fonts` `Segoe UI`, `Arial`, `Consolas`, `Microsoft YaHei`) font discovery; made CJK glyph assertions adaptive when no CJK font pack is installed on minimal Linux CI (`fonts-dejavu-core`) and added `lays_out_latin_sans_and_mono_across_all_oses`.
    - `crates/kyne-gpu/src/lib.rs`: added automatic `force_fallback_adapter: true` fallback in `GpuRenderer::new_async` (enabling Mesa Lavapipe Vulkan on Linux and DX12 WARP on Windows headless runners) and clean software/CPU test fallback when no headless GPU adapter exists.
    - `crates/kyne-cli/src/lib.rs`: tightened `peak_rss_mb` Unix FFI guard to `all(unix, target_pointer_width = "64")`.
    - `crates/kyne-cli/tests/chaos_suite.rs`: normalized Windows temp paths with forward slashes inside `.kyne` scripts (`dsl_path`), made MP4/GPU tests portable across all 3 OSes, and added 3 unconditional cross-platform chaos/regression tests (`chaos_cross_platform_cpu_raster_gif_png_seq_and_alpha`, `chaos_cross_platform_transparent_alpha_compositing_blend_modes`, `chaos_cross_platform_malformed_dsl_and_cli_error_resilience`).
  - **GitHub Actions 3-OS CI & Prebuilt Binary Release Automation**:
    - Added [`.github/workflows/ci.yml`](./.github/workflows/ci.yml) testing `ubuntu-latest` (`pkg-config libvulkan-dev mesa-vulkan-drivers fonts-dejavu-core`), `macos-latest`, and `windows-latest` for both `--no-default-features` (`kyne-lite`) and default GPU workspace (`clippy`, `test`, and `release-lite` builds).
    - Added [`.github/workflows/release.yml`](./.github/workflows/release.yml) building and packaging both `kyne` and `kyne-lite` across `macos-arm64`, `linux-x86_64`, and `windows-x86_64` (`.tar.gz` / `.zip`) + `SHA256SUMS.txt` via `softprops/action-gh-release@v2`.
  - **Version & Docs**: bumped workspace to **`4.1.0`**, added CI/Release badges and prebuilt install instructions to [`README.md`](./README.md) and [`README_ZH.md`](./README_ZH.md).
- **Verification**:
  - `RUSTFLAGS="-D warnings" cargo test --workspace --quiet`: **55/55 passed (0 warnings)** (`+8` new cross-platform tests).
  - `RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features --quiet`: **22/22 passed (0 warnings)** (`+3` new lite chaos tests).
  - `cargo clippy --workspace --all-targets -- -D warnings` & `cargo clippy -p kyne-cli --no-default-features --all-targets -- -D warnings`: **0 warnings**.
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.09 MiB` (`1,144,288 B`)** (`<= 1.5 MB` cap), **`kyne` = `2.48 MiB` (`2,596,288 B`)** (`<= 5.0 MB` cap).

---

## `v4.2.0` — Native `.srt`/`.vtt`/Whisper JSON Word-Level Animated Captions, True GPU/CPU 180° Shutter Motion Blur & Flagship Showcase 07
- **Changes**:
  - **Native Subtitle Parser & Word-Level TikTok/Reels/Shorts Captions**:
    - Added zero-dependency `crates/kyne-core/src/subtitles.rs` supporting `.srt` (SubRip), `.vtt` (WebVTT + inline `<HH:MM:SS.mmm>` word timestamps), and Whisper JSON word-timestamp formats with full UTF-8 / CJK + Latin tokenization, HTML/ASS tag stripping, BOM/CRLF handling, and resilient malformed-timestamp recovery.
    - Added declarative `subtitles "path.srt" [x=...] [y=...] [size=...] [style=pill|karaoke|cinema|boxed] [accent=...] [max_words=4] [font=...] [safe_margin=...]` DSL directive in `crates/kyne-core/src/dsl.rs` and documented it in `crates/kyne-core/src/spec.rs` (keeping `KYNE_SPEC` strictly `< 1,000` tokens).
    - Added pixel-exact SDF rounded active-word highlight pill rendering (`active_pill`) + gapless CJK 2-char word grouping in `crates/kyne-cpu/src/compositor.rs` (automatically shared by both CPU `kyne-lite` and GPU `kyne` overlays) with broadcast-safe dark contrast pill backdrop and WCAG-adaptive ink polarity.
  - **True Multi-Subframe Temporal Shutter Motion Blur (`shutter=180`) Across CPU & GPU**:
    - Added `CanvasConfig::effective_motion_samples()` so setting `shutter=180` automatically runs 6-subframe temporal shutter accumulation across `[t - dt*shutter/720, t + dt*shutter/720]` while `shutter=0` stays strictly 1-sample (`0%` overhead).
    - Fixed critical GPU `fb_b` aliasing bug in `crates/kyne-gpu/src/shader.wgsl` + `lib.rs` by adding a lazy `@group(0) @binding(6) fb_accum` storage buffer (16-byte stub at `shutter=0`, full HDR allocation only when `samples > 1`) so `shutter=180` composes cleanly alongside frosted `backdrop_blur`, Track Mattes, and 2.5D perspective tilt; also replaced fixed `MAX_PASSES_PER_FRAME=256` with dynamic `uniform_ring` growth so multi-subframe frames never truncate passes.
    - Updated `crates/kyne-cpu/src/eval.rs` so fast QC probing clears `shutter_angle` and Track Matte source text layers do not emit false `text_overlap` warnings when paired with a rim glow.
  - **Visual Polish on Showcase 06 & Brand-New Flagship Showcase 07**:
    - Fixed Showcase 06 (`examples/showcase_06_video_composite_3d.kyne`): updated giant Track Matte title to `"KYNE 4.2"` with a luminous cyan silhouette rim (`title_rim`) eliminating dark-shadow `E`/`F` ambiguity, enlarged Flexbox HUD card labels (`size=21/38/23`), and re-rendered [`docs/assets/showcase_06_final.png`](./docs/assets/showcase_06_final.png) (`kyne eval`: **0 issues**).
    - Authored Flagship Showcase 07 ([`examples/07_ai_shorts_srt_captions.kyne`](./examples/07_ai_shorts_srt_captions.kyne) + [`examples/assets/demo_shorts.srt`](./examples/assets/demo_shorts.srt)): 9:16 vertical AI Tech Shorts combining `.srt` auto-synced bilingual CJK+Latin active-word highlight pill captions, 180° shutter motion blur, 2.5D glass hero card, KPI chips, and live 1024-pt FFT visualizers; rendered [`docs/assets/showcase_07_final.png`](./docs/assets/showcase_07_final.png) (`kyne eval`: **0 issues**, CTO visually verified).
  - **Version & Docs**: bumped workspace `4.1.0` → **`4.2.0`**, updated [`README.md`](./README.md) and [`README_ZH.md`](./README_ZH.md) for all 7 showcases.
- **Verification**:
  - `cargo clippy --workspace --all-targets -- -D warnings` & `cargo clippy -p kyne-cli --no-default-features --all-targets -- -D warnings`: **0 warnings**.
  - `RUSTFLAGS="-D warnings" cargo test --workspace --quiet`: **63/63 passed** (`+8` new tests: 5 subtitle parser/synthesizer unit tests in `kyne-core` + 3 cross-platform CPU+GPU integration tests in `chaos_suite.rs` covering `.srt`/`.vtt`/Whisper JSON active-pill tracking, `shutter=180` motion blur energy + `fb_accum` isolation, and Showcase 07).
  - `RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features --quiet`: **25/25 passed** (`+3`).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.11 MiB` (`1,161,024 B`)** (`<= 1.5 MB` cap), **`kyne` = `2.51 MiB` (`2,629,552 B`)** (`<= 5.0 MB` cap).

---

## `v4.3.0` — True SVG Vector Path Morphing, Automatic Audio `@beat` Sync, Pure-Rust 24-Bit+Alpha APNG & Flagship Showcase 08
- **Changes**:
  - **True Cubic-Bézier SVG Vector Path Morphing**:
    - Implemented `morph_paths` and `morph_svg_documents` in `crates/kyne-vector/src/svg.rs` with full SVG command → cubic Bézier degree elevation (`L`/`Q`/`C`/`A`/`Z`), subpath-count centroid alignment, uniform longest-segment De Casteljau subdivision, and optimal closed-loop winding/rotation alignment (preventing morph twist across arbitrary shapes).
    - Added `morph_to` and animatable `morph` (`0..1`) fields to `LayerKind::Svg` across `kyne-core`, `kyne-cpu` (`draw_svg_layer`), and `kyne-gpu` (`overlay_cache_key`), plus enhanced `anim` DSL parsing to support both `anim id.prop 0 -> 1 t=s..e` and `anim id prop 0 -> 1 s..e`.
  - **Automatic Audio Beat/Onset Detector & Zero-Keyframe `react` Expressions**:
    - Implemented `BeatAnalysis`, `AudioBuffer::analyze_beats`, smooth decaying `beat_energy(t)` / `bass_energy(t)` / `rms_energy(t)` envelopes, and cached `analyze_scene_beats_cached` in `crates/kyne-audio/src/lib.rs`.
    - Added `kyne analyze <audio.wav|mp3|m4a|mp4|script.kyne> [--json]` CLI subcommand in `crates/kyne-cli/src/lib.rs`.
    - Added `AudioReactSource` (`Beat`, `Bass`, `Energy`), `AudioReactTrack`, `react <id> <prop> [@]beat|bass|energy [min=...] [max=...] [smoothing=...]` DSL directive, and `evaluate_scene_with_audio` / `evaluate_scene_reactive` across CPU & GPU renderers (zero overhead when `scene.reactions` is empty).
  - **Pure-Rust Zero-FFmpeg 24-Bit RGB + 8-Bit Alpha APNG Encoder**:
    - Created `crates/kyne-encode/src/apng.rs` (`write_animated_apng`, zero new external crates, reusing workspace `png 0.18` APNG `acTL`/`fcTL`/`IDAT`/`fdAT` support with `DisposeOp::Background` & `BlendOp::Source`), wired into `kyne render --format apng` and `.apng` output paths on all 3 OSes.
  - **CI Hygiene & Flagship Showcase 08**:
    - Removed `tags: ["v*"]` from `.github/workflows/ci.yml` `on.push` so tag pushes no longer trigger duplicate CI runs alongside `release.yml`.
    - Authored [`examples/08_svg_morph_beat_sync.kyne`](./examples/08_svg_morph_beat_sync.kyne) (3-stage SVG vector morphing + automatic `@beat`/`@bass`/`@energy` camera/bloom/scale/morph sync + Flexbox HUD + live FFT) and rendered [`docs/assets/showcase_08_final.png`](./docs/assets/showcase_08_final.png) (`kyne eval`: **0 issues**, visually audited via `read_file`).
  - **Version & Docs**: bumped workspace `4.2.0` → **`4.3.0`**, updated [`README.md`](./README.md) and [`README_ZH.md`](./README_ZH.md).
- **Verification**:
  - `cargo clippy --workspace --all-targets -- -D warnings` & `cargo clippy -p kyne-cli --no-default-features --all-targets -- -D warnings`: **0 warnings**.
  - `RUSTFLAGS="-D warnings" cargo test --workspace --quiet`: **70/70 passed** (`+7` new tests: De Casteljau SVG morphing unit + CPU/GPU integration, beat envelope unit + `kyne analyze` & `react` CPU/GPU integration, 24-bit+Alpha APNG unit + CLI round-trip, and Showcase 08 CPU/GPU E2E).
  - `RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features --quiet`: **29/29 passed** (`+4`).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.14 MiB` (`1,194,288 B`)** (`<= 1.20 MiB` budget), **`kyne` = `2.52 MiB` (`2,646,368 B`)** (`<= 2.65 MiB` budget).


---

## `v4.4.0` — Pure-Rust Lottie JSON Importer, 3D `.cube` Cinema LUTs, Native `--contact-sheet` CLI, Verified 1-Line Installers & Flagship Showcase 09
- **Changes**:
  - **Pure-Rust Lottie JSON Subset Importer (`lottie "anim.json"`)**:
    - Added zero-new-dependency Bodymovin/Lottie JSON parser & frame evaluator (`crates/kyne-core/src/lottie.rs`) supporting shape layers (`ty: 4`), null parent rigs (`ty: 3` with cycle-guarded `ind`/`parent` chaining), nested groups (`gr`), group transforms (`tr`), Bezier paths (`sh`, static & keyframed), rounded rectangles (`rc`), ellipses (`el`), polystars/polygons (`sr`), solid fills (`fl`), strokes (`st`), and keyframed transforms (`ks.p`/`s`/`r`/`o`/`a`) with cubic-Bézier (`o`/`i`) easing handles & hold keyframes.
    - Added `LayerKind::Lottie` & `lottie` DSL directive across `kyne-core`, `kyne-cpu` (`draw_lottie_layer` rasterizing cleanly through `kyne-vector`), and `kyne-gpu` (60fps quantized tight-bbox cached overlay pass).
  - **3D `.cube` Cinema LUT Color Grading (`grade lut=kodak|teal-orange|fuji|noir|"path.cube"`)**:
    - Added zero-new-dependency Adobe `.cube` 3D LUT parser (`LUT_3D_SIZE`, `DOMAIN_MIN`, `DOMAIN_MAX`), exact 6-tetrahedron barycentric interpolation, and 4 built-in 17³ procedural cinema presets (`kodak`, `teal-orange`, `fuji`, `noir`) in `crates/kyne-core/src/lut.rs`.
    - Wired identical tetrahedral 3D LUT grading into BOTH `crates/kyne-cpu/src/post.rs` and `crates/kyne-gpu/src/shader.wgsl` (`mode == 11u`, packing 10-bit RGB per `u32` via existing `overlay_buf` chunks — zero extra storage bindings, zero VRAM when unused, `< 1/255` CPU/GPU parity).
  - **Native CLI Storyboard Contact Sheet (`--contact-sheet <CxR>`)**:
    - Added `build_storyboard_sheet` in `crates/kyne-cpu/src/compositor.rs` rendering evenly spaced multi-frame contact sheets with sleek dark translucent mono-font frame/timecode badges (`F0030 0.50s`).
    - Wired `--contact-sheet 3x2` (and optional `--tile-w`) directly into `kyne render` (`crates/kyne-cli/src/lib.rs`) for both `kyne` GPU and `kyne-lite` CPU with zero Python needed.
  - **One-Command SHA-256 Verified Installers**:
    - Added POSIX [`install.sh`](./install.sh) (`macos-arm64` / `linux-x86_64`, supports `--lite`, `--version`, `--dir` / `KYNE_INSTALL_DIR`, verifies `SHA256SUMS.txt`, validated with `sh -n install.sh`) and Windows PowerShell [`install.ps1`](./install.ps1) (`windows-x86_64`, supports `-Lite`, `-Version`, `-InstallDir`, verifies `Get-FileHash -Algorithm SHA256`).
  - **Flagship Showcase 09**:
    - Authored [`examples/assets/pulse_loader.lottie.json`](./examples/assets/pulse_loader.lottie.json) (4-layer keyframed Lottie animation with `PolystarCore`, parent-null `OrbitSatellites`, morphing cubic-Bézier `MorphingBezierPetal`, and `DiamondFrame`) and [`examples/09_lottie_cinema_lut_reel.kyne`](./examples/09_lottie_cinema_lut_reel.kyne) (`grade aces lut=teal-orange lut_strength=0.82` + 180° shutter + beat-reactive glass cards + live FFT).
    - Verified `kyne eval examples/09_lottie_cinema_lut_reel.kyne` passes with **0 issues** and rendered [`docs/assets/showcase_09_final.png`](./docs/assets/showcase_09_final.png) directly via `kyne render ... --contact-sheet 3x2` (`721 ms` on Apple M5 GPU, visually audited via `read_file`).
  - **Version & Docs**: bumped workspace `4.3.0` → **`4.4.0`**, updated [`README.md`](./README.md) and [`README_ZH.md`](./README_ZH.md) with 1-line `curl`/`irm` installer snippets and Showcase 09.
- **Verification**:
  - `cargo clippy --workspace --all-targets -- -D warnings` & `cargo clippy -p kyne-cli --no-default-features --all-targets -- -D warnings`: **0 warnings**.
  - `RUSTFLAGS="-D warnings" cargo test --workspace --quiet`: **77/77 passed** (`+7` new tests: 2 `.cube`/preset LUT unit tests + 1 Lottie cubic-Bézier keyframe unit test in `kyne-core`, plus 4 cross-platform CPU+GPU integration tests in `chaos_suite.rs` covering Lottie keyframes, custom `.cube` + all 4 LUT presets CPU/GPU parity, CLI `--contact-sheet 3x2`, and Showcase 09 E2E).
  - `RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features --quiet`: **33/33 passed** (`+4`).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.17 MiB` (`1,227,632 B`)** (`<= 1.25 MiB` budget), **`kyne` = `2.56 MiB` (`2,679,664 B`)** (`<= 2.75 MiB` budget).


---

## `v4.5.0` — Animated 8-Language `code_block`/`code_diff`, True Two-Scene Cinema Transitions, Installer Retries & Flagship Showcase 10
- **Changes**:
  - **Animated Syntax-Highlighted `code_block` & `code_diff` Layer**:
    - Built zero-dependency 8-language syntax tokenizer (`crates/kyne-core/src/code.rs`: Rust, Python, TypeScript/JS, Go, SQL, Bash, JSON, YAML) with WCAG-safe dark-studio colors, 1-based line-focus spotlight range parser (`focus_lines="4..6"`), and unified `+`/`-` + range-based `diff_lines` parser.
    - Implemented studio macOS/terminal chrome renderer (`draw_code_block_layer` in `crates/kyne-cpu/src/compositor.rs`, shared via quantized tight-bbox cached overlay pass on GPU in `crates/kyne-gpu/src/lib.rs`) with authentic traffic-light dots, centered filename title, right-aligned language/`DIFF` pill badge, smooth character-by-character `type_progress=0..1` animatable track, realistic 2 Hz blinking cyan cursor (solid while actively typing), focus spotlight dimming + cyan accent bar, emerald `+` / coral `-` diff row highlights, and rounded-corner SDF clipping.
    - Added `code_block` / `code` / `code_diff` DSL directives (inline `code="..."` or file `src="file.rs"`) and updated `KYNE_SPEC` while maintaining strict `< 1,000`-token budget.
  - **True Two-Scene Cinema Multi-Scene Transitions**:
    - Added declarative `transition crossfade|wipe-left|wipe-up|slide-left|zoom-in <dur>s at <t>s` syntax (preserving full compatibility with `trans ID type=.. t=S..E`) and `TransitionKind::ZoomIn` + `Transition::cut` in `kyne-core`.
    - Implemented true outgoing-Scene-A → incoming-Scene-B smooth-cubic composited transitions identically across BOTH CPU (`blend_two_scene_transition` in `crates/kyne-cpu/src/post.rs`) and GPU (`mode == 32u` save Scene A to lazy `fb_accum`, `mode == 33u` two-scene blend in `crates/kyne-gpu/src/shader.wgsl` — zero extra VRAM bindings, full frosted-glass & 2.5D safety on both scenes).
  - **Installer Network Resilience**:
    - Added `--retry 3 --retry-delay 1` to all `curl` invocations in [`install.sh`](./install.sh) (verified via `sh -n install.sh`).
  - **Flagship Showcase 10**:
    - Authored [`examples/10_code_typing_transitions_reel.kyne`](./examples/10_code_typing_transitions_reel.kyne): developer launch reel progressing from live Rust syntax typing → line-focus spotlight (`4..6`) → animated bash refactor diff (`-` Chromium → `+` pure-Rust `kyne`) → mid-frame cinema `transition wipe-left 0.80s at 3.50s` → beat-reactive telemetry dashboard (`bar_race` chart + 3 KPI cards + live FFT).
    - Verified `kyne eval examples/10_code_typing_transitions_reel.kyne` passes with **0 issues** and rendered [`docs/assets/showcase_10_final.png`](./docs/assets/showcase_10_final.png) directly via `kyne render ... --contact-sheet 3x2` (`614.7 ms` on Apple M5 GPU, visually audited via `read_file`).
  - **Version & Docs**: bumped workspace `4.4.0` → **`4.5.0`**, updated [`README.md`](./README.md) and [`README_ZH.md`](./README_ZH.md) for all 10 showcases.
- **Verification**:
  - `cargo clippy --workspace --all-targets -- -D warnings` & `cargo clippy -p kyne-cli --no-default-features --all-targets -- -D warnings`: **0 warnings**.
  - `RUSTFLAGS="-D warnings" cargo test --workspace --quiet`: **82/82 passed** (`+5` new tests: 2 syntax-tokenizer/focus/diff unit tests in `kyne-core` + 3 cross-platform CPU/GPU integration tests in `chaos_suite.rs` covering typing/spotlight/diff parity, all 5 cinema two-scene transitions parity + directional wipe checks, and Showcase 10 E2E).
  - `RUSTFLAGS="-D warnings" cargo test -p kyne-cli --no-default-features --quiet`: **36/36 passed** (`+3`).
  - Binary Sizes (`release-lite` arm64): **`kyne-lite` = `1.20 MiB` (`1,260,832 B`)** (`<= 1.30 MiB` budget), **`kyne` = `2.62 MiB` (`2,745,856 B`)** (`<= 2.85 MiB` budget).
