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
