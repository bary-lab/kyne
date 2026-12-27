use kyne_audio::mix_scene_audio;
use kyne_core::{KYNE_SPEC, parse_scene, parse_scene_from_path};
use kyne_cpu::{FrameBuffer, evaluate_and_autofix, render_frame};
use kyne_encode::{EncoderBackend, Mp4StreamEncoder};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

fn has_mp4_encoder() -> bool {
    #[cfg(target_os = "macos")]
    {
        true
    }
    #[cfg(not(target_os = "macos"))]
    {
        Command::new("ffmpeg")
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

fn dsl_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(feature = "gpu")]
fn try_gpu(w: u32, h: u32) -> Option<kyne_gpu::GpuRenderer> {
    #[cfg(target_os = "macos")]
    {
        Some(kyne_gpu::GpuRenderer::new(w, h).expect("Metal GPU available on macOS"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        match kyne_gpu::GpuRenderer::new(w, h) {
            Ok(gpu) => Some(gpu),
            Err(e) => {
                eprintln!("skipping GPU assertion on headless runner without adapter: {e}");
                None
            }
        }
    }
}

#[test]
fn chaos_malformed_and_adversarial_dsl_never_panics() {
    let bad_inputs = [
        "",
        "   \n# just comments\n   ",
        "unknown_cmd foo bar",
        "rect card x=NaN y=inf w=100 h=100",
        "canvas 320x180 @60 dur=NaN",
        "canvas 320x180 @60 dur=inf",
        "text broken \"unterminated string",
        "let broken_var_no_equals",
        "anim missing_arrow 0 100 t=0..1",
        "anim bad_range a.x 0 -> 100 t=NaN..inf",
        "{ \"not valid json",
        "{\"canvas\":{\"width\":0,\"height\":999999,\"fps\":0,\"duration\":-99.0}}",
    ];

    for raw in bad_inputs {
        if let Ok(scene) = parse_scene(raw) {
            // Even when parsed (e.g. empty/comment-only or clamped JSON), rendering & eval must never panic!
            let fb = render_frame(&scene, 0);
            assert!(fb.width >= 16 && fb.height >= 16);
            let _ = evaluate_and_autofix(&scene, true);
        }
    }

    // Extreme geometry, malformed SVG, missing external assets, extreme audio frequencies
    let extreme = parse_scene(
        r#"
        canvas 0x0 @0 dur=-5 bg=#111827
        rect zero_box x=-9999 y=9999 w=0 h=0 r=999 fill=#FFFFFF stroke=#FF0000:0
        circle zero_c x=160 y=90 r=0 fill=#38BDF8
        circle huge_arc x=160 y=90 r=40 arc=720 fill=#38BDF8
        svg bad_svg x=160 y=90 w=120 h=120 src="<svg viewBox='0 0 0 0'><path d='M NaN 10 A 0 0 0 1 1 50 50 Z Q 10' fill='#FFF'/></svg>"
        image missing_img x=160 y=90 w=100 h=100 src="/nonexistent/path/does_not_exist.png"
        seq missing_seq x=160 y=90 w=100 h=100 dir="/nonexistent/dir/xyz"
        audio bad_wav src="/nonexistent/audio.wav" t=0 dur=0.5
        audio low_freq synth=pad freq=0.001 t=0 dur=0.3 vol=-12db
        audio hi_freq synth=chime freq=999999 t=0 dur=0.3 vol=24db
        "#,
    )
    .expect("extreme clamped scene should parse cleanly");

    let fb = render_frame(&extreme, 0);
    assert_eq!(fb.width, 16);
    assert_eq!(fb.height, 16);
    let mix = mix_scene_audio(&extreme);
    assert!(!mix.samples.is_empty());
    assert!(mix.samples.iter().all(|s| s.is_finite()));
}

#[test]
fn chaos_cyclic_parent_chains_and_500_layer_stress() {
    let mut script = String::from("canvas 320x180 @30 dur=1.0 bg=#090D16\n");
    // Cyclic & orphaned parent links
    script.push_str("rect cyc_a x=100 y=90 w=40 h=40 parent=cyc_c fill=#6366F1\n");
    script.push_str("rect cyc_b x=20 y=10 w=30 h=30 parent=cyc_a fill=#38BDF8\n");
    script.push_str("rect cyc_c x=10 y=20 w=20 h=20 parent=cyc_b fill=#34D399\n");
    script.push_str("rect self_p x=160 y=90 w=30 h=30 parent=self_p fill=#F59E0B\n");
    script.push_str("rect orphan x=200 y=90 w=30 h=30 parent=missing_node fill=#EC4899\n");
    // 500 layered primitives stress test
    for i in 0..500 {
        let x = (i * 19) % 300 + 10;
        let y = (i * 13) % 160 + 10;
        script.push_str(&format!(
            "rect l_{i} x={x} y={y} w=14 h=10 r=3 fill=#818CF833\n"
        ));
    }
    let scene = parse_scene(&script).expect("500-layer cyclic scene parses");
    assert_eq!(scene.layers.len(), 505);
    let fb = render_frame(&scene, 15);
    let rgba = fb.to_rgba8_bytes();
    assert_eq!(rgba.len(), 320 * 180 * 4);
}

#[test]
fn chaos_extreme_unicode_cjk_and_zero_font_sizes() {
    let scene = parse_scene(
        r#"
        canvas 640x360 @30 dur=1.0 bg=#0B1120
        text t_empty "" x=320 y=60 size=24 fill=#FFFFFF
        text t_tiny "Micro" x=320 y=100 size=0 weight=0 fill=#FFFFFF
        text t_cjk_mix "Kyne 引擎 · 日本語テスト · 한국어 · Café naïve — 100% 纯 Rust!" x=320 y=180 size=28 weight=9999 max_width=520 fill=#F8FAFC
        text t_long_word "SUPERLONGUNBROKENIDENTIFIERWITHOUTANYSPACESATALL1234567890ABCDEFGHIJKLMNOPQRSTUVWXYZ" x=320 y=280 size=22 max_width=240 fill=#93C5FD
        "#,
    )
    .expect("unicode chaos scene parses");
    let fb = render_frame(&scene, 0);
    let lit = fb
        .to_rgba8_bytes()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 80 || px[1] > 80 || px[2] > 80)
        .count();
    assert!(lit > 400, "expected rendered multilingual glyphs, got {lit}");
}

#[test]
fn chaos_eval_autofix_converges_deterministically_on_all_defects() {
    let broken_scenes = [
        // 1. Black frame
        r#"
        canvas 640x360 @30 dur=2.0 bg=#000000
        rect invisible x=320 y=180 w=200 h=100 fill=#FFFFFF opacity=0.0
        audio bed synth=pad freq=220 t=0 dur=2.0 vol=-12db
        "#,
        // 2. Silent audio + A/V drift
        r#"
        canvas 640x360 @30 dur=3.0 bg=#1E293B
        text ok "Healthy Frame" x=320 y=180 size=40 fill=#FFFFFF
        audio silent synth=pad freq=220 t=0 dur=0.5 vol=-80db
        "#,
        // 3. Text clipping, safe-area overflow, pill overflow & text overlap
        r#"
        canvas 640x360 @30 dur=2.0 bg=#0F172A
        rect tight_pill x=320 y=90 w=120 h=36 r=18 fill=#6366F144 stroke=#818CF8:1
        text pill_lbl "THIS TEXT IS WAY TOO WIDE FOR THE PILL" x=320 y=90 size=20 fill=#FFFFFF
        text clip_edge "CLIPPED OFF LEFT EDGE TEXT" x=10 y=180 size=44 align=center fill=#FFFFFF
        text overlap_a "Overlapping Heading Line A" x=320 y=240 size=36 fill=#FFFFFF
        text overlap_b "Overlapping Heading Line B" x=320 y=244 size=36 fill=#CBD5E1
        audio bed synth=pad freq=220 t=0 dur=2.0 vol=-12db
        "#,
        // 4. Severe overexposure
        r#"
        canvas 640x360 @30 dur=2.0 bg=#FFFFFF
        grade none exp=4.8 contrast=1.5
        rect glare x=320 y=180 w=640 h=360 fill=#FFFFFF
        audio bed synth=pad freq=220 t=0 dur=2.0 vol=-12db
        "#,
    ];

    for (idx, script) in broken_scenes.iter().enumerate() {
        let scene = parse_scene(script).expect("defective scene parses");
        let (before, _) = evaluate_and_autofix(&scene, false);
        assert!(
            !before.passed,
            "broken scene #{idx} should fail initial eval"
        );
        let (after, fixed) = evaluate_and_autofix(&scene, true);
        assert!(
            !after.fixes_applied.is_empty(),
            "broken scene #{idx} should report deterministic fixes"
        );
        assert!(
            after.issues.len() < before.issues.len() || after.passed,
            "autofix on scene #{idx} did not converge: before={:?}, after={:?}",
            before.issues,
            after.issues
        );
        let (verify, _) = evaluate_and_autofix(&fixed, false);
        assert_eq!(verify.issues.len(), after.issues.len());
    }
}

#[test]
fn chaos_odd_canvas_dimensions_and_faststart_mp4() {
    if !has_mp4_encoder() {
        return;
    }
    let tmp_dir = std::env::temp_dir().join("kyne_chaos_mp4");
    let _ = std::fs::create_dir_all(&tmp_dir);
    let out_mp4 = tmp_dir.join("odd_dim.mp4");

    // Odd dimensions (322x182 — not divisible by 4 or 16!)
    let scene = parse_scene(
        r#"
        canvas 322x182 @30 dur=0.4 bg=linear(45,#1E1B4B,#0F172A)
        rect card x=161 y=91 w=200 h=90 r=16 fill=#6366F1CC stroke=#FFFFFF44:1.5
        text hi "Odd Dim MP4" x=161 y=91 size=22 weight=700 fill=#FFFFFF
        audio chime synth=chime freq=523.25 t=0 dur=0.4 vol=-10db
        "#,
    )
    .expect("odd-dim scene parses");

    let audio = mix_scene_audio(&scene);
    let mut enc = Mp4StreamEncoder::open(&out_mp4, 322, 182, 30, Some(audio), EncoderBackend::Auto)
        .expect("open native MP4 encoder on odd dimensions");
    for fi in 0..scene.total_frames() {
        let fb = render_frame(&scene, fi);
        enc.push_rgba8_frame(&fb.to_rgba8_bytes())
            .expect("push frame");
    }
    enc.finish().expect("finish MP4");

    let bytes = std::fs::read(&out_mp4).expect("read MP4");
    assert!(bytes.len() > 2048, "MP4 too small: {} bytes", bytes.len());
    // Verify ISO-BMFF FastStart: `ftyp` at 4..8 and `moov` BEFORE `mdat`
    assert_eq!(&bytes[4..8], b"ftyp");
    let moov_pos = bytes
        .windows(4)
        .position(|w| w == b"moov")
        .expect("moov box present");
    let mdat_pos = bytes
        .windows(4)
        .position(|w| w == b"mdat")
        .expect("mdat box present");
    assert!(
        moov_pos < mdat_pos,
        "FastStart violated: moov ({moov_pos}) should precede mdat ({mdat_pos})"
    );
    let _ = std::fs::remove_file(&out_mp4);
}

#[test]
fn chaos_mcp_stdio_fuzzing_end_to_end() {
    let bin = env!("CARGO_BIN_EXE_kyne-lite");
    let mut child = Command::new(bin)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn kyne-lite mcp");

    let mut stdin = child.stdin.take().expect("mcp stdin");
    let stdout = child.stdout.take().expect("mcp stdout");
    let mut reader = BufReader::new(stdout);

    fn send_and_read(
        stdin: &mut std::process::ChildStdin,
        reader: &mut BufReader<std::process::ChildStdout>,
        line: &str,
    ) -> serde_json::Value {
        writeln!(stdin, "{line}").expect("write mcp line");
        stdin.flush().expect("flush mcp stdin");
        let mut resp = String::new();
        reader.read_line(&mut resp).expect("read mcp response");
        serde_json::from_str(&resp).expect("valid JSON-RPC response")
    }

    // 1. Malformed JSON garbage must return JSON-RPC parse error (-32700) without crashing server
    let err_parse = send_and_read(&mut stdin, &mut reader, "{definitely not json!!!");
    assert!(err_parse.get("error").is_some(), "expected JSON-RPC error");

    // 2. Unknown method returns error cleanly
    let err_method = send_and_read(
        &mut stdin,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/nonexistent"}"#,
    );
    assert!(err_method.get("error").is_some());

    // 3. Valid initialize
    let init = send_and_read(
        &mut stdin,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":3,"method":"initialize","params":{}}"#,
    );
    assert!(init["result"]["serverInfo"]["name"].is_string());

    // 4. Notification without id produces NO response (verify by following with tools/list id=4)
    writeln!(stdin, r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#).unwrap();
    let list = send_and_read(
        &mut stdin,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#,
    );
    assert_eq!(list["id"], 4);
    let tools = list["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 5, "Slim MCP must expose exactly 5 tools");

    // 5. Call kyne_spec & verify spec matches KYNE_SPEC
    let spec_resp = send_and_read(
        &mut stdin,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"kyne_spec","arguments":{}}}"#,
    );
    let spec_txt = spec_resp["result"]["content"][0]["text"]
        .as_str()
        .expect("spec text");
    assert_eq!(spec_txt, KYNE_SPEC);

    // 6. Call kyne_eval with broken DSL -> graceful error flag, server survives!
    let bad_eval = send_and_read(
        &mut stdin,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"kyne_eval","arguments":{"script":"bad_directive 123"}}}"#,
    );
    assert!(
        bad_eval.get("error").is_some() || bad_eval["result"]["isError"] == true,
        "broken DSL must report error cleanly: {bad_eval}"
    );

    // 7. Call kyne_eval with autofix on valid defective scene -> server still alive & returns report!
    let good_eval = send_and_read(
        &mut stdin,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"kyne_eval","arguments":{"script":"canvas 320x180 @30 dur=1.0 bg=#000000\nrect r x=160 y=90 w=80 h=40 fill=#FFFFFF opacity=0","autofix":true}}}"#,
    );
    assert_eq!(good_eval["id"], 7);
    assert!(good_eval["result"]["content"][0]["text"].is_string());

    // 8. Close stdin -> server exits 0 cleanly
    drop(stdin);
    let status = child.wait().expect("wait mcp child");
    assert!(status.success(), "MCP server did not exit cleanly: {status}");
}

#[cfg(feature = "gpu")]
#[test]
fn cross_tier_cpu_vs_gpu_visual_parity() {
    let scene = parse_scene(
        r#"
        canvas 640x360 @60 dur=1.0 bg=radial(#1E293B,#06080E)
        grade aces exp=1.05 contrast=1.04 sat=1.05 vig=0.15 bloom=0.20:0.80:1.2
        circle glow x=180 y=120 r=180 fill=radial(#6366F155,#06080E00) blend=screen
        rect card x=320 y=180 w=380 h=180 r=24 fill=#111827CC stroke=#FFFFFF33:1.5 shadow=0:12:28:#000000AA
        text title "Kyne Parity · 中英混排" x=320 y=165 size=30 weight=700 fill=#F8FAFC
        svg icon x=320 y=220 w=36 h=36 src="<svg viewBox='0 0 32 32'><circle cx='16' cy='16' r='12' fill='#38BDF8'/></svg>"
        "#,
    )
    .expect("parity scene parses");

    let cpu_rgba = render_frame(&scene, 0).to_rgba8_bytes();
    let Some(mut gpu) = try_gpu(640, 360) else {
        return;
    };
    let gpu_rgba = gpu.render_frame_rgba8(&scene, 0).expect("GPU render");
    assert_eq!(cpu_rgba.len(), gpu_rgba.len());

    let mut total_diff = 0u64;
    let pixels = (640 * 360) as u64;
    for (c, g) in cpu_rgba.as_chunks::<4>().0.iter().zip(gpu_rgba.as_chunks::<4>().0.iter()) {
        total_diff += (c[0] as i32 - g[0] as i32).unsigned_abs() as u64;
        total_diff += (c[1] as i32 - g[1] as i32).unsigned_abs() as u64;
        total_diff += (c[2] as i32 - g[2] as i32).unsigned_abs() as u64;
    }
    let mean_channel_diff = total_diff as f64 / (pixels * 3) as f64;
    assert!(
        mean_channel_diff < 12.0,
        "CPU vs GPU parity diverged: mean channel diff = {mean_channel_diff:.2}/255"
    );
}

#[test]
fn chaos_include_cycle_guard_and_shared_vars() {
    let dir = std::env::temp_dir().join("kyne_chaos_include");
    let _ = std::fs::create_dir_all(&dir);

    // 1. Valid include sharing `let` variables across files
    let brand = dir.join("brand.kyne");
    let main_ok = dir.join("main_ok.kyne");
    std::fs::write(
        &brand,
        "let brand_accent = #38BDF8\nrect hdr x=320 y=40 w=600 h=24 fill=$brand_accent\n",
    )
    .unwrap();
    std::fs::write(
        &main_ok,
        "canvas 640x360 @30 dur=1.0 bg=#090D16\ninclude \"brand.kyne\"\ntext title \"Shared Brand\" x=320 y=180 size=36 fill=$brand_accent\n",
    )
    .unwrap();
    let sc = parse_scene_from_path(&main_ok).expect("valid include parses");
    assert_eq!(sc.layers.len(), 2, "expected included + main layers");

    // 2. Cyclic include a -> b -> a must error cleanly without stack overflow
    let cyc_a = dir.join("cyc_a.kyne");
    let cyc_b = dir.join("cyc_b.kyne");
    std::fs::write(&cyc_a, "canvas 320x180 @30 dur=1.0\ninclude \"cyc_b.kyne\"\n").unwrap();
    std::fs::write(&cyc_b, "include \"cyc_a.kyne\"\n").unwrap();
    let err = parse_scene_from_path(&cyc_a).expect_err("cyclic include must fail cleanly");
    assert!(
        err.message.contains("cyclic include"),
        "expected cyclic include error, got: {err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_v2_features_end_to_end_cpu_and_gpu() {
    let script = r#"
    canvas 640x360 @60 dur=1.5 bg=#050816
    mesh aurora x=320 y=180 w=640 h=360 colors=#050816,#1E1B4B,#0C4A6E,#3B0764 speed=0.8 seed=3
    grid lines style=lines x=320 y=180 w=640 h=360 spacing=40 thickness=1.0 color=#38BDF824 fade=0.8
    grid persp style=perspective x=320 y=180 w=640 h=360 spacing=48 thickness=1.0 color=#818CF828 fade=0.85 scroll_y=24
    text hero "Kinetic Karaoke 中英" x=320 y=96 size=34 weight=700 fill=#94A3B8 highlight=#38BDF8 glow=8:#38BDF8AA stagger=word karaoke=0.6
    text sub "Baseline Masked Subhead" x=320 y=148 size=20 fill=#CBD5E1 stagger=mask
    poly hex x=140 y=245 sides=6 r=34 fill=#818CF833 stroke=#818CF8:3.0 trim=0.1..0.85 tip_glow=true
    svg wire x=320 y=245 w=180 h=40 path="M 10 20 Q 90 2 170 20" stroke=#34D399:3.5 trim=0.0..0.75 tip_glow=true
    audio_viz eq style=bars x=495 y=245 w=180 h=90 bars=16 fill=linear(90,#38BDF8,#F472B6) mirror=true gain=2.0
    audio_viz ring style=ring x=320 y=245 w=110 h=110 bars=24 fill=#38BDF8 mirror=true gain=2.0
    audio_viz scope style=wave x=320 y=322 w=480 h=44 bars=48 fill=#34D399 gain=2.2
    audio bed synth=pad freq=110 t=0 dur=1.5 vol=-10db
    audio arp synth=arp freq=261.63 t=0 dur=1.5 vol=-8db
    "#;
    let scene = parse_scene(script).expect("v2 showcase scene parses");
    let cpu_rgba = render_frame(&scene, 45).to_rgba8_bytes();
    let cpu_lit = cpu_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 40 || px[1] > 40 || px[2] > 40)
        .count();
    assert!(cpu_lit > 20_000, "CPU v2 render unexpectedly dark: {cpu_lit}");

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(640, 360) {
        let gpu_rgba = gpu.render_frame_rgba8(&scene, 45).expect("GPU v2 render");
        let gpu_lit = gpu_rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 40 || px[1] > 40 || px[2] > 40)
            .count();
        assert!(gpu_lit > 20_000, "GPU v2 render unexpectedly dark: {gpu_lit}");
    }
}

#[test]
fn chaos_smart_reframe_all_aspect_ratios() {
    let base = parse_scene(
        r#"
        canvas 1920x1080 @30 dur=1.0 bg=#090D16
        mesh bg x=960 y=540 w=1920 h=1080 colors=#090D16,#1E1B4B,#0C4A6E,#311042
        rect card x=960 y=540 w=860 h=340 r=32 fill=#0F172ADD stroke=#38BDF866:2.0
        text title "Multi-Platform Reframe" x=960 y=540 size=64 weight=700 fill=#F8FAFC
        audio bed synth=pad freq=220 t=0 dur=1.0 vol=-10db
        "#,
    )
    .expect("base scene parses");

    for (nw, nh) in [(1080, 1920), (1080, 1080), (1080, 1350)] {
        let mut reframed = base.clone();
        reframed.reframe(nw, nh);
        assert_eq!(reframed.canvas.width, nw);
        assert_eq!(reframed.canvas.height, nh);
        let (rep, _) = evaluate_and_autofix(&reframed, false);
        assert_eq!(
            rep.metrics.black_frames, 0,
            "reframe {nw}x{nh} produced black frame"
        );
        assert_eq!(
            rep.metrics.text_clip_count, 0,
            "reframe {nw}x{nh} clipped text: {:?}",
            rep.issues
        );
    }
}

#[test]
fn chaos_cli_diff_gif_and_png_sequence() {
    let bin = env!("CARGO_BIN_EXE_kyne-lite");
    let dir = std::env::temp_dir().join("kyne_chaos_cli_v210");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let s_a = dir.join("a.kyne");
    let s_b = dir.join("b.kyne");
    std::fs::write(
        &s_a,
        "canvas 240x136 @10 dur=0.4 bg=#0F172A\nrect r x=120 y=68 w=100 h=50 r=10 fill=#38BDF8\n",
    )
    .unwrap();
    std::fs::write(
        &s_b,
        "canvas 240x136 @10 dur=0.4 bg=#0F172A\nrect r x=120 y=68 w=100 h=50 r=10 fill=#F472B6\n",
    )
    .unwrap();

    // 1. kyne diff identical -> SSIM == 1.0
    let out_same = Command::new(bin)
        .args(["diff", s_a.to_str().unwrap(), s_a.to_str().unwrap()])
        .output()
        .expect("run diff same");
    assert!(out_same.status.success(), "diff same failed");
    let v_same: serde_json::Value =
        serde_json::from_slice(&out_same.stdout).expect("diff same JSON");
    assert_eq!(v_same["ssim"].as_f64().unwrap(), 1.0);

    // 2. kyne diff modified -> SSIM < 0.99 & heatmap PNG written
    let heatmap = dir.join("heatmap.png");
    let out_diff = Command::new(bin)
        .args([
            "diff",
            s_a.to_str().unwrap(),
            s_b.to_str().unwrap(),
            "-o",
            heatmap.to_str().unwrap(),
        ])
        .output()
        .expect("run diff changed");
    assert!(out_diff.status.success(), "diff changed failed");
    let v_diff: serde_json::Value =
        serde_json::from_slice(&out_diff.stdout).expect("diff changed JSON");
    assert!(v_diff["ssim"].as_f64().unwrap() < 0.99);
    assert!(heatmap.exists() && std::fs::metadata(&heatmap).unwrap().len() > 100);

    // 3. Pure-Rust Animated GIF89a export
    let out_gif = dir.join("anim.gif");
    let st_gif = Command::new(bin)
        .args([
            "render",
            s_a.to_str().unwrap(),
            "-o",
            out_gif.to_str().unwrap(),
            "--gif-fps",
            "8",
            "--gif-w",
            "160",
        ])
        .status()
        .expect("run gif render");
    assert!(st_gif.success(), "gif render failed");
    let gif_bytes = std::fs::read(&out_gif).expect("read gif");
    assert_eq!(&gif_bytes[..6], b"GIF89a");

    // 4. PNG Frame Sequence export (`--aspect 1:1`)
    let seq_dir = dir.join("seq");
    let seq_pat = seq_dir.join("f_%04d.png");
    let st_seq = Command::new(bin)
        .args([
            "render",
            s_a.to_str().unwrap(),
            "--aspect",
            "1:1",
            "-o",
            seq_pat.to_str().unwrap(),
        ])
        .status()
        .expect("run png sequence render");
    assert!(st_seq.success(), "png sequence render failed");
    assert!(seq_dir.join("f_0000.png").exists());
    assert!(seq_dir.join("f_0003.png").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_native_video_layer_decoding_and_compositing() {
    if !has_mp4_encoder() {
        return;
    }
    let dir = std::env::temp_dir().join("kyne_chaos_video_v31");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. Encode a real 1.0s H.264 MP4 whose color animates cleanly from bright cyan -> hot magenta
    let src_mp4 = dir.join("clip.mp4");
    let src_scene = parse_scene(
        r#"
        canvas 320x180 @30 dur=1.0 bg=#0EA5E9
        rect r1 x=160 y=90 w=320 h=180 fill=#EC4899 opacity=0.0
        anim r1.opacity 0.0 -> 1.0 t=0.0..1.0 ease=linear
        "#,
    )
    .unwrap();
    let mut enc = Mp4StreamEncoder::open(&src_mp4, 320, 180, 30, None, EncoderBackend::Auto)
        .expect("open MP4 encoder");
    for fi in 0..src_scene.total_frames() {
        let fb = render_frame(&src_scene, fi);
        enc.push_rgba8_frame(&fb.to_rgba8_bytes()).unwrap();
    }
    enc.finish().expect("finish clip.mp4");

    // 2. Probe native video metadata
    #[cfg(target_os = "macos")]
    {
        let info = kyne_cpu::probe_video_info(src_mp4.to_str().unwrap())
            .expect("AVFoundation probe succeeds");
        assert_eq!(info.width, 320);
        assert_eq!(info.height, 180);
        assert!(info.duration_sec >= 0.95);
    }

    // 3. Composite that live MP4 inside a second scene with rounded corners + frosted card overlay!
    let comp_script = format!(
        r#"
        canvas 640x360 @30 dur=1.0 bg=#050816
        video bg_clip src="{}" x=320 y=180 w=520 h=292 r=24 fit=cover loop=true
        rect glass x=320 y=290 w=360 h=64 r=16 fill=#0B1120AA stroke=#FFFFFF44:1.5 backdrop_blur=10
        text cap "Live Video Composite" x=320 y=290 size=22 weight=700 fill=#FFFFFF
        "#,
        dsl_path(&src_mp4)
    );
    let comp_scene = parse_scene(&comp_script).expect("composite scene parses");

    // Sample early frame (cyan-ish) vs late frame (magenta-ish) on CPU -> prove real temporal decoding!
    let f_early = render_frame(&comp_scene, 1).to_rgba8_bytes();
    let f_late = render_frame(&comp_scene, 27).to_rgba8_bytes();
    let center_idx = (140 * 640 + 320) * 4;
    // Early frame has higher B & G, low R; late frame has high R!
    assert!(
        f_late[center_idx] as i32 > f_early[center_idx] as i32 + 60,
        "expected temporal video progression at center pixel: early={:?}, late={:?}",
        &f_early[center_idx..center_idx + 4],
        &f_late[center_idx..center_idx + 4]
    );

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(640, 360) {
        let g_early = gpu.render_frame_rgba8(&comp_scene, 1).expect("GPU early");
        let g_late = gpu.render_frame_rgba8(&comp_scene, 27).expect("GPU late");
        assert!(
            g_late[center_idx] as i32 > g_early[center_idx] as i32 + 60,
            "expected GPU temporal video progression: early={:?}, late={:?}",
            &g_early[center_idx..center_idx + 4],
            &g_late[center_idx..center_idx + 4]
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_native_mp4_aac_audio_decode_and_beat_detection() {
    if !has_mp4_encoder() {
        return;
    }
    let dir = std::env::temp_dir().join("kyne_chaos_audio_v32");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. Encode a real MP4 containing rhythmic AAC-LC 48kHz audio (kicks every 0.5s = 120 BPM)
    let src_mp4 = dir.join("beats_aac.mp4");
    let scene = parse_scene(
        r#"
        canvas 160x90 @20 dur=2.5 bg=#0F172A
        audio k1 synth=sub_hit freq=65 t=0.40 vol=-3db
        audio k2 synth=sub_hit freq=65 t=0.90 vol=-3db
        audio k3 synth=sub_hit freq=65 t=1.40 vol=-3db
        audio k4 synth=sub_hit freq=65 t=1.90 vol=-3db
        "#,
    )
    .unwrap();
    let audio = mix_scene_audio(&scene);
    let mut enc = Mp4StreamEncoder::open(&src_mp4, 160, 90, 20, Some(audio), EncoderBackend::Auto)
        .expect("open MP4+AAC encoder");
    for fi in 0..scene.total_frames() {
        let fb = render_frame(&scene, fi);
        enc.push_rgba8_frame(&fb.to_rgba8_bytes()).unwrap();
    }
    enc.finish().expect("finish MP4+AAC");

    // 2. Decode AAC soundtrack directly out of the MP4 using zero-dep ExtAudioFile FFI!
    let decoded = kyne_audio::AudioBuffer::load_audio(&src_mp4, kyne_audio::DEFAULT_SAMPLE_RATE)
        .expect("native MP4 AAC audio decode");
    let m = decoded.analyze();
    assert!(!m.is_silent, "decoded MP4 AAC track should be audible");
    assert!(m.duration_sec >= 2.2);
    let (beats, bpm) = decoded.detect_beats(0.25);
    assert!(beats.len() >= 3, "expected beats from AAC MP4: {beats:?}");
    assert!(bpm.is_some(), "expected BPM estimate from AAC MP4");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_flexbox_row_col_auto_layout_zero_overlaps() {
    // Notice ZERO manual x/y on any child card or text inside the nested row/col Bento grid!
    let scene = parse_scene(
        r#"
        canvas 1920x1080 @60 dur=2.0 bg=#050816
        col page x=960 y=540 gap=44 align=center
          text hdr "Zero-Math Flexbox Layout" parent=page size=68 weight=700 fill=#FFFFFF
          text sub "Nested row + col containers automatically centered" parent=page size=28 fill=#CBD5E1
          row bento parent=page gap=36 align=center
            rect c1 parent=bento w=440 h=320 r=28 fill=#0C1326EE stroke=#818CF866:1.6
            rect c2 parent=bento w=440 h=320 r=28 fill=#0F1B36EE stroke=#38BDF866:1.6
            rect c3 parent=bento w=440 h=320 r=28 fill=#0C1A28EE stroke=#34D39966:1.6
        col c1_in parent=c1 gap=18 align=center
          text c1_v "1.01 MiB" parent=c1_in size=52 weight=700 fill=#FFFFFF
          text c1_l "ZERO-GPU LITE" parent=c1_in size=18 fill=#A5B4FC mono=true
        col c2_in parent=c2 gap=18 align=center
          text c2_v "220 FPS" parent=c2_in size=52 weight=700 fill=#38BDF8
          text c2_l "METAL COMPUTE" parent=c2_in size=18 fill=#7DD3FC mono=true
        col c3_in parent=c3 gap=18 align=center
          text c3_v "0 MATH" parent=c3_in size=52 weight=700 fill=#34D399
          text c3_l "AUTO FLEXBOX" parent=c3_in size=18 fill=#6EE7B7 mono=true
        audio bed synth=pad freq=130 t=0 dur=2.0 vol=-12db
        "#,
    )
    .expect("flexbox scene parses");

    // Verify exact symmetrical horizontal spacing on c1, c2, c3
    let c1x = scene.layer("c1").unwrap().transform.x;
    let c2x = scene.layer("c2").unwrap().transform.x;
    let c3x = scene.layer("c3").unwrap().transform.x;
    assert!((c2x - 0.0).abs() < 1e-2, "middle card centered: {c2x}");
    assert!(((c2x - c1x) - 476.0).abs() < 1e-2, "gap=36 + w=440 = 476: {}", c2x - c1x);
    assert!(((c3x - c2x) - 476.0).abs() < 1e-2, "symmetric right card: {}", c3x - c2x);

    // Must pass kyne eval with ZERO overlaps, ZERO clipping, ZERO contrast defects!
    let (rep, _) = evaluate_and_autofix(&scene, false);
    assert!(
        rep.passed,
        "Flexbox Bento layout should pass eval cleanly: {:?}",
        rep.issues
    );
}

#[test]
fn chaos_track_matte_masking_cpu_and_gpu() {
    // Bold text acts as Track Matte revealing bright cyan fill ONLY inside the letterforms!
    let scene = parse_scene(
        r#"
        canvas 640x360 @30 dur=1.0 bg=#000000
        text title_matte "KYNE" x=320 y=180 size=170 weight=900 fill=#FFFFFF
        rect fill_box x=320 y=180 w=640 h=360 fill=#38BDF8 mask=title_matte
        "#,
    )
    .expect("track matte scene parses");

    let cpu_rgba = render_frame(&scene, 0).to_rgba8_bytes();
    // Top-left corner (10,10) MUST stay pure black (outside text matte!)
    let corner = (10 * 640 + 10) * 4;
    assert!(
        cpu_rgba[corner] < 5 && cpu_rgba[corner + 1] < 5 && cpu_rgba[corner + 2] < 5,
        "outside track matte must remain dark: {:?}",
        &cpu_rgba[corner..corner + 4]
    );
    // Count cyan pixels inside the masked letters (should be thousands, not whole canvas!)
    let cyan_px = cpu_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[2] > 180 && px[1] > 120)
        .count();
    assert!(
        cyan_px > 5_000 && cyan_px < 100_000,
        "expected crisp cyan letterform mask area on CPU, got {cyan_px}"
    );

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(640, 360) {
        let gpu_rgba = gpu.render_frame_rgba8(&scene, 0).expect("GPU matte render");
        assert!(
            gpu_rgba[corner] < 5 && gpu_rgba[corner + 1] < 5 && gpu_rgba[corner + 2] < 5,
            "outside GPU track matte must remain dark: {:?}",
            &gpu_rgba[corner..corner + 4]
        );
        let gpu_cyan = gpu_rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[2] > 180 && px[1] > 120)
            .count();
        assert!(
            gpu_cyan > 5_000 && gpu_cyan < 100_000,
            "expected crisp cyan letterform mask area on GPU, got {gpu_cyan}"
        );
    }
}

#[test]
fn chaos_perspective_25d_tilt_cpu_and_gpu() {
    // ry=+32° brings the RIGHT edge closer to the viewer (taller!) and pushes the LEFT edge farther (shorter!)
    let scene = parse_scene(
        r#"
        canvas 640x360 @30 dur=1.0 bg=#000000
        rect tilted x=320 y=180 w=300 h=180 r=16 fill=#38BDF8 ry=32 persp=600
        "#,
    )
    .expect("2.5D tilted scene parses");

    fn column_height(rgba: &[u8], x: usize) -> usize {
        (0..360)
            .filter(|&y| rgba[(y * 640 + x) * 4 + 2] > 100)
            .count()
    }

    let cpu_rgba = render_frame(&scene, 0).to_rgba8_bytes();
    let left_h = column_height(&cpu_rgba, 220);
    let right_h = column_height(&cpu_rgba, 420);
    assert!(
        right_h > left_h + 20,
        "CPU 2.5D foreshortening expected right_h ({right_h}) > left_h ({left_h}) + 20"
    );

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(640, 360) {
        let gpu_rgba = gpu.render_frame_rgba8(&scene, 0).expect("GPU 2.5D render");
        let g_left = column_height(&gpu_rgba, 220);
        let g_right = column_height(&gpu_rgba, 420);
        assert!(
            g_right > g_left + 20,
            "GPU 2.5D foreshortening expected g_right ({g_right}) > g_left ({g_left}) + 20"
        );
    }
}

#[test]
fn chaos_studio_http_server_live_endpoints() {
    use std::io::Read;
    use std::net::TcpStream;

    let dir = std::env::temp_dir().join("kyne_chaos_studio_v36");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("live.kyne");
    std::fs::write(
        &script,
        "canvas 320x180 @30 dur=1.0 bg=#090D16\nrect r x=160 y=90 w=140 h=70 r=14 fill=#38BDF8\naudio a synth=pad t=0 dur=1.0 vol=-12db\n",
    )
    .unwrap();

    let bin = env!("CARGO_BIN_EXE_kyne-lite");
    let mut child = Command::new(bin)
        .args(["studio", script.to_str().unwrap(), "--port", "0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn kyne-lite studio");

    let stdout = child.stdout.take().expect("studio stdout");
    let mut reader = BufReader::new(stdout);
    let mut banner = String::new();
    reader.read_line(&mut banner).expect("read listening banner");
    let port_str = banner
        .split("127.0.0.1:")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .expect("parse studio port from banner");
    let port: u16 = port_str.parse().expect("valid u16 port");

    fn http_get(port: u16, path: &str) -> (String, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect studio");
        write!(s, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).unwrap();
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("HTTP header separator");
        let hdr = String::from_utf8_lossy(&raw[..split]).to_string();
        let body = raw[split + 4..].to_vec();
        (hdr, body)
    }

    // 1. HTML timeline UI
    let (h_idx, b_idx) = http_get(port, "/");
    assert!(h_idx.contains("200 OK"), "GET / failed: {h_idx}");
    assert!(String::from_utf8_lossy(&b_idx).contains("kyne studio"));

    // 2. Meta JSON
    let (h_meta, b_meta) = http_get(port, "/api/meta");
    assert!(h_meta.contains("200 OK"));
    let meta: serde_json::Value = serde_json::from_slice(&b_meta).expect("valid meta JSON");
    assert_eq!(meta["width"], 320);
    assert_eq!(meta["total_frames"], 30);

    // 3. Live rendered PNG frame
    let (h_frame, b_frame) = http_get(port, "/api/frame?f=5&w=240");
    assert!(h_frame.contains("200 OK"));
    assert_eq!(&b_frame[..4], b"\x89PNG", "expected valid PNG frame bytes");

    // 4. Live Eval QC endpoint
    let (h_eval, b_eval) = http_get(port, "/api/eval");
    assert!(h_eval.contains("200 OK"));
    let ev: serde_json::Value = serde_json::from_slice(&b_eval).expect("valid eval JSON");
    assert_eq!(ev["passed"], true);

    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_transparent_canvas_and_prores4444_alpha_mov() {
    let dir = std::env::temp_dir().join("kyne_chaos_prores_v37");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let scene = parse_scene(
        r#"
        canvas 320x180 @30 dur=0.4 bg=transparent
        grade aces exp=1.0
        rect badge x=160 y=90 w=160 h=64 r=16 fill=#38BDF8FF
        text lbl "ALPHA 4444" x=160 y=90 size=20 weight=700 fill=#0F172A
        "#,
    )
    .expect("transparent scene parses");

    // 1. CPU preserves true alpha: corner alpha == 0, center card alpha == 255
    let cpu_rgba = render_frame(&scene, 0).to_rgba8_bytes();
    let corner_a = cpu_rgba[(8 * 320 + 8) * 4 + 3];
    let center_a = cpu_rgba[(90 * 320 + 160) * 4 + 3];
    assert_eq!(corner_a, 0, "CPU transparent background must have alpha=0");
    assert_eq!(center_a, 255, "CPU opaque badge must have alpha=255");

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(320, 180) {
        let gpu_rgba = gpu.render_frame_rgba8(&scene, 0).expect("GPU alpha render");
        assert_eq!(
            gpu_rgba[(8 * 320 + 8) * 4 + 3],
            0,
            "GPU transparent background must have alpha=0"
        );
        assert_eq!(
            gpu_rgba[(90 * 320 + 160) * 4 + 3],
            255,
            "GPU opaque badge must have alpha=255"
        );
    }

    // 2. On macOS, encode real Apple VideoToolbox ProRes 4444 (.mov / ap4h) WITH alpha & roundtrip decode!
    #[cfg(target_os = "macos")]
    {
        let out_mov = dir.join("lower_third_alpha.mov");
        let mut enc = Mp4StreamEncoder::open_with_codec(
            &out_mov,
            320,
            180,
            30,
            None,
            EncoderBackend::NativeHw,
            kyne_encode::VideoCodec::ProRes4444,
        )
        .expect("open ProRes 4444 encoder");
        assert!(!enc.supports_direct_nv12(), "ProRes 4444 must use RGBA8 alpha path");
        for fi in 0..scene.total_frames() {
            let fb = render_frame(&scene, fi);
            enc.push_rgba8_frame(&fb.to_rgba8_bytes())
                .expect("push ProRes 4444 alpha frame");
        }
        enc.finish().expect("finish ProRes 4444 .mov");

        let bytes = std::fs::read(&out_mov).expect("read .mov");
        assert_eq!(&bytes[4..8], b"ftyp");
        assert!(bytes.windows(4).any(|w| w == b"ap4h"), "missing ap4h fourcc");

        // Round-trip decode via AVFoundation and verify alpha channel survived!
        let (decoded, _) = kyne_cpu::load_video_frame_rgba8(
            out_mov.to_str().unwrap(),
            0.05,
            0.0,
            0.0,
            None,
            1.0,
            false,
        )
        .expect("AVFoundation decode ProRes 4444 .mov");
        let dec_corner_a = decoded.rgba[(8 * 320 + 8) * 4 + 3];
        let dec_center_a = decoded.rgba[(90 * 320 + 160) * 4 + 3];
        assert!(
            dec_corner_a < 10,
            "ProRes 4444 decoded corner should remain transparent, got alpha={dec_corner_a}"
        );
        assert!(
            dec_center_a > 245,
            "ProRes 4444 decoded foreground should remain opaque, got alpha={dec_center_a}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_cross_platform_cpu_raster_gif_png_seq_and_alpha() {
    let bin = env!("CARGO_BIN_EXE_kyne-lite");
    let dir = std::env::temp_dir().join("kyne_chaos_xplat_v41");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let script_path = dir.join("alpha_motion.kyne");
    std::fs::write(
        &script_path,
        r#"
        canvas 240x136 @10 dur=0.5 bg=transparent
        rect mover x=70 y=68 w=80 h=52 r=14 fill=linear(135,#38BDF8,#6366F1) stroke=#FFFFFFAA:2
        text lbl "XPLAT" x=70 y=68 size=16 weight=700 fill=#FFFFFF
        anim mover.x 70 -> 170 t=0.0..0.5 ease=linear
        anim lbl.x 70 -> 170 t=0.0..0.5 ease=linear
        "#,
    )
    .unwrap();

    // 1. Pure-Rust Animated GIF89a via --cpu (zero VideoToolbox, zero FFmpeg)
    let out_gif = dir.join("xplat.gif");
    let st_gif = Command::new(bin)
        .args([
            "render",
            script_path.to_str().unwrap(),
            "--cpu",
            "-o",
            out_gif.to_str().unwrap(),
            "--gif-fps",
            "10",
            "--gif-w",
            "180",
        ])
        .status()
        .expect("run cpu gif render");
    assert!(st_gif.success(), "CPU GIF89a export failed");
    let gif_bytes = std::fs::read(&out_gif).expect("read GIF");
    assert!(gif_bytes.len() > 500, "GIF too small: {}", gif_bytes.len());
    assert_eq!(&gif_bytes[..6], b"GIF89a");
    assert!(
        gif_bytes.windows(11).any(|w| w == b"NETSCAPE2.0"),
        "GIF missing NETSCAPE2.0 loop extension"
    );
    assert_eq!(*gif_bytes.last().unwrap(), 0x3B, "GIF missing 0x3B trailer");

    // 2. Transparent PNG Frame Sequence export via --cpu
    let seq_dir = dir.join("frames");
    let seq_pat = seq_dir.join("frame_%04d.png");
    let st_seq = Command::new(bin)
        .args([
            "render",
            script_path.to_str().unwrap(),
            "--cpu",
            "-o",
            seq_pat.to_str().unwrap(),
        ])
        .status()
        .expect("run cpu png sequence render");
    assert!(st_seq.success(), "CPU PNG sequence export failed");

    let f0_path = seq_dir.join("frame_0000.png");
    let f4_path = seq_dir.join("frame_0004.png");
    assert!(f0_path.exists() && f4_path.exists(), "expected frame_0000..0004");

    let f0 = FrameBuffer::load_png(&f0_path).expect("reload frame_0000.png").to_rgba8_bytes();
    let f4 = FrameBuffer::load_png(&f4_path).expect("reload frame_0004.png").to_rgba8_bytes();
    // Top-left corner (4, 4) stays fully transparent in both frames
    assert_eq!(f0[(4 * 240 + 4) * 4 + 3], 0, "frame 0 corner must be transparent");
    assert_eq!(f4[(4 * 240 + 4) * 4 + 3], 0, "frame 4 corner must be transparent");
    // Mover starts at x=70 (opaque in f0, transparent in f4) and moves right toward x=170
    assert_eq!(f0[(68 * 240 + 70) * 4 + 3], 255, "mover opaque at start x=70");
    assert_eq!(f4[(68 * 240 + 165) * 4 + 3], 255, "mover opaque near end x=165");
    assert_eq!(f4[(68 * 240 + 40) * 4 + 3], 0, "old mover position transparent in f4");

    // 3. Re-ingest exported PNG sequence via `seq` directive with portable forward-slash path
    let reingest = parse_scene(&format!(
        r#"
        canvas 240x136 @10 dur=0.5 bg=#090D16
        seq imported dir="{}" fps=10 x=120 y=68 w=240 h=136 fit=contain
        "#,
        dsl_path(&seq_dir)
    ))
    .expect("reingest sequence parses");
    let re_rgba = render_frame(&reingest, 4).to_rgba8_bytes();
    let p_end = (68 * 240 + 165) * 4;
    assert!(
        re_rgba[p_end + 2] > 140,
        "re-ingested PNG sequence should render mover at x=165: {:?}",
        &re_rgba[p_end..p_end + 4]
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_cross_platform_transparent_alpha_compositing_blend_modes() {
    let scene = parse_scene(
        r#"
        canvas 320x180 @30 dur=0.5 bg=transparent
        grade none exp=1.0
        rect translucent x=120 y=90 w=140 h=90 r=16 fill=#38BDF880
        rect opaque_fg x=200 y=90 w=100 h=70 r=14 fill=#F472B6FF
        "#,
    )
    .expect("transparent compositing scene parses");

    let cpu_rgba = render_frame(&scene, 0).to_rgba8_bytes();
    let corner_a = cpu_rgba[(6 * 320 + 6) * 4 + 3];
    let semi_a = cpu_rgba[(90 * 320 + 80) * 4 + 3];
    let solid_a = cpu_rgba[(90 * 320 + 210) * 4 + 3];
    assert_eq!(corner_a, 0, "CPU empty corner must remain alpha=0");
    assert!(
        semi_a > 90 && semi_a < 165,
        "CPU semi-transparent layer expected ~50% alpha, got {semi_a}"
    );
    assert_eq!(solid_a, 255, "CPU opaque foreground must remain alpha=255");

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(320, 180) {
        let gpu_rgba = gpu.render_frame_rgba8(&scene, 0).expect("GPU alpha composite");
        assert_eq!(gpu_rgba[(6 * 320 + 6) * 4 + 3], 0, "GPU corner alpha=0");
        let g_semi_a = gpu_rgba[(90 * 320 + 80) * 4 + 3];
        assert!(
            g_semi_a > 90 && g_semi_a < 165,
            "GPU semi-transparent layer expected ~50% alpha, got {g_semi_a}"
        );
        assert_eq!(gpu_rgba[(90 * 320 + 210) * 4 + 3], 255, "GPU opaque alpha=255");
    }
}

#[test]
fn chaos_cross_platform_malformed_dsl_and_cli_error_resilience() {
    let bin = env!("CARGO_BIN_EXE_kyne-lite");
    let dir = std::env::temp_dir().join("kyne_chaos_malformed_v41");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let malformed_cases = [
        ("unknown_directive.kyne", "canvas 320x180 @30 dur=1\nbogus_layer x=1 y=2\n"),
        ("broken_json.kyne", "{ \"canvas\": { \"width\": \"oops\" "),
        ("unterminated_quote.kyne", "canvas 320x180 @30 dur=1\ntext t \"missing end quote\n"),
        ("bad_let.kyne", "let missing_equals_sign\n"),
        ("bad_easing.kyne", "canvas 320x180 @30 dur=1\nrect r w=20 h=20\nanim r.x 0 -> 10 t=0..1 ease=turbo_invalid\n"),
    ];

    for (name, body) in malformed_cases {
        assert!(
            parse_scene(body).is_err(),
            "malformed case `{name}` should return Err without panicking"
        );
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        let out = Command::new(bin)
            .args(["eval", p.to_str().unwrap()])
            .output()
            .expect("run kyne-lite eval on malformed file");
        assert!(
            !out.status.success(),
            "CLI must exit non-zero for malformed `{name}`"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("error:"),
            "CLI should print diagnostic error for `{name}`, got: {stderr}"
        );
    }

    // Invalid subcommand & invalid --aspect flag
    let bad_sub = Command::new(bin)
        .arg("nonexistent_subcommand")
        .output()
        .expect("run unknown subcommand");
    assert!(!bad_sub.status.success());

    let valid_path = dir.join("ok.kyne");
    std::fs::write(&valid_path, "canvas 160x90 @10 dur=0.2 bg=#111827\nrect r x=80 y=45 w=40 h=20 fill=#38BDF8\n").unwrap();
    let bad_aspect = Command::new(bin)
        .args([
            "render",
            valid_path.to_str().unwrap(),
            "--aspect",
            "99:1",
            "--cpu",
            "-o",
            dir.join("out.png").to_str().unwrap(),
        ])
        .output()
        .expect("run bad aspect");
    assert!(!bad_aspect.status.success());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_subtitles_srt_vtt_whisper_json_end_to_end_cpu_and_gpu() {
    let dir = std::env::temp_dir().join("kyne_chaos_subtitles_v42");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. SubRip (.srt) with 4 distinct words
    let srt_path = dir.join("captions.srt");
    std::fs::write(
        &srt_path,
        "1\n00:00:00,000 --> 00:00:02,000\nAlpha Beta Gamma Delta\n",
    )
    .unwrap();

    // 2. WebVTT (.vtt) with inline timestamps & CJK
    let vtt_path = dir.join("captions.vtt");
    std::fs::write(
        &vtt_path,
        "WEBVTT\n\n00:00.000 --> 00:01.600\nKyne <00:00:00.500>pure <00:00:01.000>Rust\n",
    )
    .unwrap();

    // 3. Whisper JSON with explicit word timestamps
    let json_path = dir.join("whisper.json");
    std::fs::write(
        &json_path,
        r#"{"segments":[{"start":0.0,"end":1.6,"text":"Fast GPU Reels","words":[{"word":"Fast","start":0.0,"end":0.5},{"word":"GPU","start":0.5,"end":1.0},{"word":"Reels","start":1.0,"end":1.6}]}]}"#,
    )
    .unwrap();

    // 4. Malformed JSON must error cleanly through DSL `subtitles` directive
    let bad_json = dir.join("broken.json");
    std::fs::write(&bad_json, "{ \"segments\": [ not_json").unwrap();
    let bad_script = format!(
        "canvas 640x360 @30 dur=2.0\nsubtitles \"{}\" style=pill\n",
        dsl_path(&bad_json)
    );
    assert!(
        parse_scene(&bad_script).is_err(),
        "malformed subtitle JSON should return Err cleanly"
    );

    // Render SRT `style=pill` with bright cyan accent (#38BDF8) and verify active pill moves left -> right!
    let srt_script = format!(
        r#"
        canvas 640x360 @30 dur=2.0 bg=#040814
        subtitles "{}" x=320 y=260 size=34 style=pill accent=#38BDF8 max_words=4 safe_margin=40
        "#,
        dsl_path(&srt_path)
    );
    let scene = parse_scene(&srt_script).expect("SRT subtitles scene parses");
    assert!(scene.layers.len() >= 2, "expected synthesized pill backdrop + text layers");
    assert!(scene.animations.len() >= 4, "expected per-word karaoke tracks");

    fn cyan_centroid_x(rgba: &[u8], w: usize, h: usize) -> f64 {
        let mut sum_x = 0.0f64;
        let mut cnt = 0usize;
        for y in (h / 2)..h {
            for x in 0..w {
                let o = (y * w + x) * 4;
                // Bright cyan active pill pixels (high B & G, low R)
                if rgba[o + 2] > 180 && rgba[o + 1] > 130 && rgba[o] < 120 {
                    sum_x += x as f64;
                    cnt += 1;
                }
            }
        }
        assert!(cnt > 200, "expected active cyan highlight pill pixels, got {cnt}");
        sum_x / cnt as f64
    }

    // Frame 4 (~0.13s -> word 0 "Alpha") vs Frame 50 (~1.67s -> word 3 "Delta")
    let cpu_early = render_frame(&scene, 4).to_rgba8_bytes();
    let cpu_late = render_frame(&scene, 50).to_rgba8_bytes();
    let cx_early = cyan_centroid_x(&cpu_early, 640, 360);
    let cx_late = cyan_centroid_x(&cpu_late, 640, 360);
    assert!(
        cx_late > cx_early + 80.0,
        "CPU active-word pill should move right across words: early={cx_early:.1}, late={cx_late:.1}"
    );

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(640, 360) {
        let gpu_early = gpu.render_frame_rgba8(&scene, 4).expect("GPU subtitle early");
        let gpu_late = gpu.render_frame_rgba8(&scene, 50).expect("GPU subtitle late");
        let g_early = cyan_centroid_x(&gpu_early, 640, 360);
        let g_late = cyan_centroid_x(&gpu_late, 640, 360);
        assert!(
            g_late > g_early + 80.0,
            "GPU active-word pill should move right across words: early={g_early:.1}, late={g_late:.1}"
        );
    }

    // Also verify VTT (`karaoke`) and Whisper JSON (`boxed` + `cinema`) parse & render cleanly
    for (p, style) in [(&vtt_path, "karaoke"), (&json_path, "boxed"), (&json_path, "cinema")] {
        let sc = parse_scene(&format!(
            "canvas 640x360 @30 dur=2.0 bg=#040814\nsubtitles \"{}\" style={style} accent=#F472B6\n",
            dsl_path(p)
        ))
        .expect("subtitle variant parses");
        let fb = render_frame(&sc, 20);
        assert_eq!(fb.width, 640);
        assert_eq!(fb.height, 360);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_shutter_motion_blur_cpu_and_gpu_energy_difference() {
    // Fast horizontal motion + frosted glass backdrop card to verify GPU `fb_accum` never clobbers `fb_b`!
    let base_body = r#"
        rect glass_bg x=160 y=90 w=260 h=120 r=18 fill=#0F172ACC stroke=#38BDF844:1.5 backdrop_blur=10
        rect runner x=40 y=90 w=24 h=56 r=6 fill=#FFFFFF
        anim runner.x 40 -> 280 t=0.0..0.4 ease=linear
    "#;
    let scene_sharp = parse_scene(&format!(
        "canvas 320x180 @30 dur=0.5 bg=#050816 shutter=0\n{base_body}"
    ))
    .unwrap();
    // Notice NO explicit `samples=` — verifies `shutter=180` automatically enables multi-subframe blur!
    let scene_blur = parse_scene(&format!(
        "canvas 320x180 @30 dur=0.5 bg=#050816 shutter=180\n{base_body}"
    ))
    .unwrap();
    assert_eq!(scene_sharp.canvas.effective_motion_samples(), 1);
    assert!(scene_blur.canvas.effective_motion_samples() >= 4);

    fn measure_horizontal_blur_spread(sharp: &[u8], blurred: &[u8]) -> (usize, f64) {
        let mut diff_px = 0usize;
        let mut total_delta = 0.0f64;
        for (s, b) in sharp.as_chunks::<4>().0.iter().zip(blurred.as_chunks::<4>().0.iter()) {
            let d = (s[0] as i32 - b[0] as i32).abs()
                + (s[1] as i32 - b[1] as i32).abs()
                + (s[2] as i32 - b[2] as i32).abs();
            if d > 24 {
                diff_px += 1;
            }
            total_delta += d as f64;
        }
        (diff_px, total_delta)
    }

    // Frame 6 (t = 0.20s, mid-motion at 600 px/sec -> 10 px shutter trail at 180° / 30fps!)
    let cpu_sharp = render_frame(&scene_sharp, 6).to_rgba8_bytes();
    let cpu_blur = render_frame(&scene_blur, 6).to_rgba8_bytes();
    let (cpu_diff_px, cpu_delta) = measure_horizontal_blur_spread(&cpu_sharp, &cpu_blur);
    assert!(
        cpu_diff_px >= 150 && cpu_delta > 15_000.0,
        "CPU shutter=180 should produce visible motion blur vs shutter=0: diff_px={cpu_diff_px}, delta={cpu_delta:.0}"
    );

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(320, 180) {
        let gpu_sharp = gpu.render_frame_rgba8(&scene_sharp, 6).expect("GPU sharp");
        let gpu_blur = gpu.render_frame_rgba8(&scene_blur, 6).expect("GPU shutter=180");
        let (gpu_diff_px, gpu_delta) = measure_horizontal_blur_spread(&gpu_sharp, &gpu_blur);
        assert!(
            gpu_diff_px >= 150 && gpu_delta > 15_000.0,
            "GPU shutter=180 should produce visible motion blur vs shutter=0: diff_px={gpu_diff_px}, delta={gpu_delta:.0}"
        );
        // Also verify GPU shutter=180 matches CPU shutter=180 closely (proves fb_accum wasn't corrupted by backdrop_blur!)
        let mut sum_err = 0u64;
        for (c, g) in cpu_blur.as_chunks::<4>().0.iter().zip(gpu_blur.as_chunks::<4>().0.iter()) {
            sum_err += (c[0] as i32 - g[0] as i32).unsigned_abs() as u64;
            sum_err += (c[1] as i32 - g[1] as i32).unsigned_abs() as u64;
            sum_err += (c[2] as i32 - g[2] as i32).unsigned_abs() as u64;
        }
        let mean_err = sum_err as f64 / (320.0 * 180.0 * 3.0);
        assert!(
            mean_err < 14.0,
            "CPU vs GPU shutter=180 + backdrop_blur diverged: mean_err={mean_err:.2}/255"
        );
    }
}

#[test]
fn chaos_showcase_07_ai_shorts_srt_captions_cpu_and_gpu() {
    let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/07_ai_shorts_srt_captions.kyne");
    let scene = parse_scene_from_path(&script_path).expect("Showcase 07 parses cleanly");
    assert_eq!(scene.canvas.width, 1080);
    assert_eq!(scene.canvas.height, 1920);
    assert!(scene.canvas.shutter_angle >= 180.0);

    // Full-resolution 1080x1920 deterministic QC must pass with 0 issues!
    let (report, _) = evaluate_and_autofix(&scene, false);
    assert!(
        report.passed,
        "Showcase 07 failed eval QC: {:?}",
        report.issues
    );

    // Render scaled-down 360x640 vertical frame (keeping shutter=180!) across CPU & GPU for fast CI validation
    let mut small = scene.clone();
    small.reframe(360, 640);
    small.canvas.motion_samples = 4;
    let cpu_rgba = render_frame(&small, 72).to_rgba8_bytes();
    let cpu_lit = cpu_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 40 || px[1] > 40 || px[2] > 40)
        .count();
    assert!(cpu_lit > 10_000, "Showcase 07 CPU render unexpectedly dark: {cpu_lit}");

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(360, 640) {
        let gpu_rgba = gpu.render_frame_rgba8(&small, 72).expect("Showcase 07 GPU render");
        let gpu_lit = gpu_rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 40 || px[1] > 40 || px[2] > 40)
            .count();
        assert!(gpu_lit > 10_000, "Showcase 07 GPU render unexpectedly dark: {gpu_lit}");
    }
}

#[test]
fn chaos_svg_path_morphing_cpu_and_gpu() {
    let scene = parse_scene(
        r#"
        canvas 320x180 @30 dur=1.0 bg=#040712
        svg shape x=160 y=90 w=140 h=140 src="<svg viewBox='0 0 100 100'><path d='M50 8 L88 29 L88 71 L50 92 L12 71 L12 29 Z'/></svg>" morph_to="<svg viewBox='0 0 100 100'><path d='M50 6 C54 34 66 46 94 50 C66 54 54 66 50 94 C46 66 34 54 6 50 C34 46 46 34 50 6 Z'/></svg>" fill=#38BDF8 stroke=#FFFFFF:2.5
        anim shape morph 0 -> 1 0.0..1.0 ease=linear
        "#,
    )
    .expect("SVG morph scene parses");

    fn frame_diff_pixels(a: &[u8], b: &[u8]) -> usize {
        a.as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0.iter())
            .filter(|(pa, pb)| {
                (pa[0] as i32 - pb[0] as i32).abs()
                    + (pa[1] as i32 - pb[1] as i32).abs()
                    + (pa[2] as i32 - pb[2] as i32).abs()
                    > 30
            })
            .count()
    }

    let c0 = render_frame(&scene, 0).to_rgba8_bytes();
    let c15 = render_frame(&scene, 15).to_rgba8_bytes();
    let c29 = render_frame(&scene, 29).to_rgba8_bytes();
    assert!(
        frame_diff_pixels(&c0, &c15) > 500,
        "CPU SVG morph 0.0 -> 0.5 must visibly deform shape"
    );
    assert!(
        frame_diff_pixels(&c15, &c29) > 500,
        "CPU SVG morph 0.5 -> 1.0 must visibly deform shape"
    );

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(320, 180) {
        let g0 = gpu.render_frame_rgba8(&scene, 0).expect("GPU morph 0");
        let g15 = gpu.render_frame_rgba8(&scene, 15).expect("GPU morph 0.5");
        let g29 = gpu.render_frame_rgba8(&scene, 29).expect("GPU morph 1.0");
        assert!(frame_diff_pixels(&g0, &g15) > 500, "GPU SVG morph 0->0.5");
        assert!(frame_diff_pixels(&g15, &g29) > 500, "GPU SVG morph 0.5->1");
        assert!(
            frame_diff_pixels(&c15, &g15) < 400,
            "CPU vs GPU SVG morph parity diverged"
        );
    }
}

#[test]
fn chaos_audio_analyze_cli_and_beat_reactive_expressions() {
    let bin = env!("CARGO_BIN_EXE_kyne-lite");
    let dir = std::env::temp_dir().join("kyne_chaos_beat_v43");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. Export rhythmic 120 BPM WAV and verify `kyne-lite analyze <wav> --json`
    let script_path = dir.join("beats.kyne");
    let wav_path = dir.join("beats.wav");
    let script = r#"
        canvas 320x180 @30 dur=2.5 bg=#050816
        rect pulse_box x=160 y=90 w=70 h=70 r=12 fill=#38BDF8
        react pulse_box scale @beat min=0.70 max=1.55 smoothing=0.10
        react cam zoom @bass min=1.00 max=1.06 smoothing=0.10
        react grade bloom @energy min=0.10 max=0.40 smoothing=0.10
        audio k1 synth=sub_hit freq=60 t=0.50 vol=-2db
        audio k2 synth=sub_hit freq=60 t=1.00 vol=-2db
        audio k3 synth=sub_hit freq=60 t=1.50 vol=-2db
        audio k4 synth=sub_hit freq=60 t=2.00 vol=-2db
    "#;
    std::fs::write(&script_path, script).unwrap();

    let st_wav = Command::new(bin)
        .args(["render", script_path.to_str().unwrap(), "-o", wav_path.to_str().unwrap()])
        .status()
        .expect("render beats.wav");
    assert!(st_wav.success(), "render wav failed");

    let out_an = Command::new(bin)
        .args(["analyze", wav_path.to_str().unwrap(), "--json"])
        .output()
        .expect("run kyne-lite analyze");
    assert!(out_an.status.success(), "analyze wav failed");
    let report: serde_json::Value =
        serde_json::from_slice(&out_an.stdout).expect("valid analyze JSON");
    assert!(
        report["beat_count"].as_u64().unwrap_or(0) >= 3,
        "expected >= 3 beats detected: {report}"
    );
    let bpm = report["bpm"].as_f64().expect("BPM detected");
    assert!((bpm - 120.0).abs() <= 8.0, "expected ~120 BPM, got {bpm}");

    // 2. Verify `react` physically pulses `pulse_box` larger on the beat than off-beat (zero `anim` tracks!)
    let scene = parse_scene(script).expect("beat-reactive scene parses");
    assert_eq!(scene.animations.len(), 0);
    assert_eq!(scene.reactions.len(), 3);
    let beats = kyne_audio::analyze_scene_beats_cached(&scene);
    let first_bt = beats.beats_sec[0];
    let on_frame = (first_bt * 30.0).round() as u32;
    let off_frame = ((first_bt + 0.34) * 30.0).round() as u32;

    let count_cyan = |rgba: &[u8]| -> usize {
        rgba.as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[2] > 160 && px[1] > 110)
            .count()
    };
    let cpu_on = count_cyan(&render_frame(&scene, on_frame).to_rgba8_bytes());
    let cpu_off = count_cyan(&render_frame(&scene, off_frame).to_rgba8_bytes());
    assert!(
        cpu_on > cpu_off + 1000,
        "CPU beat-reactive box should expand on beat: on={cpu_on}, off={cpu_off}"
    );

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(320, 180) {
        let gpu_on = count_cyan(&gpu.render_frame_rgba8(&scene, on_frame).expect("GPU on beat"));
        let gpu_off = count_cyan(&gpu.render_frame_rgba8(&scene, off_frame).expect("GPU off beat"));
        assert!(
            gpu_on > gpu_off + 1000,
            "GPU beat-reactive box should expand on beat: on={gpu_on}, off={gpu_off}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_pure_rust_apng_transparent_export_roundtrip() {
    let bin = env!("CARGO_BIN_EXE_kyne-lite");
    let dir = std::env::temp_dir().join("kyne_chaos_apng_v43");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let script = dir.join("alpha_apng.kyne");
    std::fs::write(
        &script,
        r#"
        canvas 160x96 @12 dur=0.5 bg=transparent
        rect mover x=40 y=48 w=48 h=40 r=10 fill=linear(45,#38BDF8,#F472B6)
        anim mover x 40 -> 120 0.0..0.5 ease=linear
        "#,
    )
    .unwrap();

    // Test both explicit `--format apng` and `.apng` extension
    let out_apng = dir.join("anim.apng");
    let st = Command::new(bin)
        .args([
            "render",
            script.to_str().unwrap(),
            "--format",
            "apng",
            "--cpu",
            "-o",
            out_apng.to_str().unwrap(),
        ])
        .status()
        .expect("run kyne-lite apng render");
    assert!(st.success(), "APNG render failed");

    let bytes = std::fs::read(&out_apng).expect("read APNG");
    assert_eq!(&bytes[0..8], b"\x89PNG\r\n\x1a\n");
    let actl_pos = bytes
        .windows(4)
        .position(|w| w == b"acTL")
        .expect("APNG missing acTL chunk");
    let num_frames = u32::from_be_bytes([
        bytes[actl_pos + 4],
        bytes[actl_pos + 5],
        bytes[actl_pos + 6],
        bytes[actl_pos + 7],
    ]);
    assert_eq!(num_frames, 6, "expected 6 APNG frames for 0.5s @ 12fps");
    assert!(bytes.windows(4).any(|w| w == b"fcTL"), "missing fcTL");
    assert!(bytes.windows(4).any(|w| w == b"fdAT"), "missing fdAT");

    // Frame 0 decodes cleanly as standard PNG with transparent corner & opaque mover!
    let fb0 = FrameBuffer::load_png(&out_apng)
        .expect("load APNG default frame 0")
        .to_rgba8_bytes();
    assert_eq!(fb0[(4 * 160 + 4) * 4 + 3], 0, "APNG corner must remain alpha=0");
    assert_eq!(fb0[(48 * 160 + 40) * 4 + 3], 255, "APNG foreground must remain alpha=255");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_showcase_08_svg_morph_beat_sync_cpu_and_gpu() {
    let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/08_svg_morph_beat_sync.kyne");
    let scene = parse_scene_from_path(&script_path).expect("Showcase 08 parses cleanly");
    assert_eq!(scene.canvas.width, 1920);
    assert_eq!(scene.canvas.height, 1080);
    assert!(scene.reactions.len() >= 5, "expected beat-reactive bindings");

    let (report, _) = evaluate_and_autofix(&scene, false);
    assert!(
        report.passed,
        "Showcase 08 failed eval QC: {:?}",
        report.issues
    );

    let mut small = scene.clone();
    small.reframe(320, 180);
    let cpu_rgba = render_frame(&small, 144).to_rgba8_bytes();
    let cpu_lit = cpu_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 40 || px[1] > 40 || px[2] > 40)
        .count();
    assert!(cpu_lit > 4_000, "Showcase 08 CPU render unexpectedly dark: {cpu_lit}");

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(320, 180) {
        let gpu_rgba = gpu.render_frame_rgba8(&small, 144).expect("Showcase 08 GPU render");
        let gpu_lit = gpu_rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 40 || px[1] > 40 || px[2] > 40)
            .count();
        assert!(gpu_lit > 4_000, "Showcase 08 GPU render unexpectedly dark: {gpu_lit}");
    }
}

#[test]
fn chaos_lottie_json_keyframes_cpu_and_gpu() {
    let dir = std::env::temp_dir().join("kyne_chaos_lottie_v44");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let lottie_path = dir.join("spinner.json");
    std::fs::write(
        &lottie_path,
        r#"{
          "v": "5.9.0", "fr": 30, "ip": 0, "op": 60, "w": 200, "h": 200,
          "layers": [
            {
              "ind": 1, "ty": 4, "ip": 0, "op": 60,
              "ks": {
                "o": { "a": 0, "k": 100 },
                "r": { "a": 0, "k": 0 },
                "p": {
                  "a": 1,
                  "k": [
                    { "t": 0, "s": [45, 100], "e": [155, 100], "o": { "x": [0.22], "y": [1.0] }, "i": { "x": [0.36], "y": [1.0] } },
                    { "t": 60, "s": [155, 100] }
                  ]
                },
                "a": { "a": 0, "k": [0, 0] },
                "s": { "a": 0, "k": [100, 100] }
              },
              "shapes": [
                {
                  "ty": "gr",
                  "it": [
                    { "ty": "sr", "sy": 1, "pt": { "a": 0, "k": 5 }, "p": { "a": 0, "k": [0, 0] }, "r": { "a": 0, "k": 0 }, "or": { "a": 0, "k": 38 }, "ir": { "a": 0, "k": 18 } },
                    { "ty": "fl", "c": { "a": 0, "k": [0.98, 0.52, 0.14, 1] }, "o": { "a": 0, "k": 100 } },
                    { "ty": "tr", "p": { "a": 0, "k": [0, 0] }, "a": { "a": 0, "k": [0, 0] }, "s": { "a": 0, "k": [100, 100] }, "r": { "a": 0, "k": 0 }, "o": { "a": 0, "k": 100 } }
                  ]
                }
              ]
            }
          ]
        }"#,
    )
    .unwrap();

    let script = format!(
        r#"
        canvas 320x180 @30 dur=2.0 bg=#080C18
        lottie anim "{}" x=160 y=90 w=160 h=160 loop=true speed=1.0
        "#,
        dsl_path(&lottie_path)
    );
    let scene = parse_scene(&script).expect("Lottie scene parses");

    let cpu_f0 = render_frame(&scene, 0).to_rgba8_bytes();
    let cpu_f45 = render_frame(&scene, 45).to_rgba8_bytes();
    let diff: u64 = cpu_f0
        .iter()
        .zip(cpu_f45.iter())
        .map(|(&a, &b)| (a as i32 - b as i32).unsigned_abs() as u64)
        .sum();
    assert!(
        diff > 150_000,
        "Lottie keyframe motion should significantly move pixels between f0 and f45 (diff={diff})"
    );

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(320, 180) {
        let gpu_f45 = gpu.render_frame_rgba8(&scene, 45).expect("GPU Lottie render");
        let mut err_sum = 0u64;
        for (c, g) in cpu_f45.as_chunks::<4>().0.iter().zip(gpu_f45.as_chunks::<4>().0.iter()) {
            err_sum += (c[0] as i32 - g[0] as i32).unsigned_abs() as u64
                + (c[1] as i32 - g[1] as i32).unsigned_abs() as u64
                + (c[2] as i32 - g[2] as i32).unsigned_abs() as u64;
        }
        let mean_err = err_sum as f64 / (320.0 * 180.0 * 3.0);
        assert!(
            mean_err < 5.0,
            "CPU vs GPU Lottie render parity drifted: mean_err={mean_err:.2}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_3d_cube_lut_and_presets_cpu_gpu_parity() {
    let dir = std::env::temp_dir().join("kyne_chaos_lut_v44");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Custom 2x2x2 Adobe .cube LUT that cleanly swaps Red <-> Blue channels!
    let cube_path = dir.join("swap_rb.cube");
    std::fs::write(
        &cube_path,
        "TITLE \"Swap RB\"\nLUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n",
    )
    .unwrap();

    let base_scene = parse_scene(
        r#"
        canvas 240x136 @30 dur=0.5 bg=#182436
        rect swatch x=120 y=68 w=160 h=88 r=12 fill=#EA580C
        "#,
    )
    .unwrap();
    let cube_scene = parse_scene(&format!(
        r#"
        canvas 240x136 @30 dur=0.5 bg=#182436
        grade none lut="{}" lut_strength=1.0
        rect swatch x=120 y=68 w=160 h=88 r=12 fill=#EA580C
        "#,
        dsl_path(&cube_path)
    ))
    .unwrap();

    let px_idx = (68 * 240 + 120) * 4;
    let base_cpu = render_frame(&base_scene, 0).to_rgba8_bytes();
    let cube_cpu = render_frame(&cube_scene, 0).to_rgba8_bytes();
    // Original #EA580C has high R (>200) and low B (<30); swapped LUT flips to low R and high B!
    assert!(base_cpu[px_idx] > 200 && base_cpu[px_idx + 2] < 40);
    assert!(
        cube_cpu[px_idx] < 40 && cube_cpu[px_idx + 2] > 200,
        "custom .cube LUT failed to swap R/B on CPU: {:?}",
        &cube_cpu[px_idx..px_idx + 4]
    );

    // Check all 4 built-in presets + CPU/GPU parity on teal-orange & custom .cube!
    for preset in ["kodak", "teal-orange", "fuji", "noir"] {
        let p_scene = parse_scene(&format!(
            r#"
            canvas 240x136 @30 dur=0.5 bg=#182436
            grade aces lut={preset} lut_strength=0.85
            rect swatch x=120 y=68 w=160 h=88 r=12 fill=#EA580C
            "#
        ))
        .unwrap();
        let cpu_rgba = render_frame(&p_scene, 0).to_rgba8_bytes();
        if preset == "noir" {
            let r = cpu_rgba[px_idx] as i32;
            let g = cpu_rgba[px_idx + 1] as i32;
            let b = cpu_rgba[px_idx + 2] as i32;
            assert!(
                (r - g).abs() <= 45 && (g - b).abs() <= 45,
                "noir LUT should heavily desaturate orange swatch: ({r},{g},{b})"
            );
        }
        #[cfg(feature = "gpu")]
        if let Some(mut gpu) = try_gpu(240, 136) {
            let gpu_rgba = gpu.render_frame_rgba8(&p_scene, 0).expect("GPU LUT preset");
            let mut err_sum = 0u64;
            for (c, g) in cpu_rgba.as_chunks::<4>().0.iter().zip(gpu_rgba.as_chunks::<4>().0.iter()) {
                err_sum += (c[0] as i32 - g[0] as i32).unsigned_abs() as u64
                    + (c[1] as i32 - g[1] as i32).unsigned_abs() as u64
                    + (c[2] as i32 - g[2] as i32).unsigned_abs() as u64;
            }
            let mean_err = err_sum as f64 / (240.0 * 136.0 * 3.0);
            assert!(
                mean_err < 6.0,
                "CPU vs GPU 3D LUT `{preset}` parity drifted: mean_err={mean_err:.2}"
            );
        }
    }

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(240, 136) {
        let cube_gpu = gpu.render_frame_rgba8(&cube_scene, 0).expect("GPU custom .cube LUT");
        assert!(
            cube_gpu[px_idx] < 40 && cube_gpu[px_idx + 2] > 200,
            "custom .cube LUT failed to swap R/B on GPU: {:?}",
            &cube_gpu[px_idx..px_idx + 4]
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_cli_render_contact_sheet_storyboard() {
    let bin = env!("CARGO_BIN_EXE_kyne-lite");
    let dir = std::env::temp_dir().join("kyne_chaos_contact_sheet_v44");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let script = dir.join("story.kyne");
    std::fs::write(
        &script,
        r#"
        canvas 320x180 @30 dur=2.0 bg=#0B1120
        rect box x=60 y=90 w=70 h=50 r=10 fill=linear(45,#38BDF8,#FB923C)
        anim box x 60 -> 260 0.0..2.0 ease=linear
        "#,
    )
    .unwrap();

    let sheet_png = dir.join("storyboard_3x2.png");
    let st = Command::new(bin)
        .args([
            "render",
            script.to_str().unwrap(),
            "--contact-sheet",
            "3x2",
            "--tile-w",
            "240",
            "--cpu",
            "-o",
            sheet_png.to_str().unwrap(),
        ])
        .status()
        .expect("run kyne-lite render --contact-sheet 3x2");
    assert!(st.success(), "--contact-sheet 3x2 render failed");

    let fb = FrameBuffer::load_png(&sheet_png).expect("load storyboard PNG");
    // 3 columns * 240 + 4 * 16 padding = 784; 2 rows * 135 + 3 * 16 padding = 318
    assert_eq!(fb.width, 784);
    assert_eq!(fb.height, 318);
    let rgba = fb.to_rgba8_bytes();
    let lit = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 80 || px[1] > 80 || px[2] > 80)
        .count();
    assert!(lit > 3_000, "storyboard sheet unexpectedly empty: {lit}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chaos_showcase_09_lottie_lut_reel_cpu_and_gpu() {
    let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/09_lottie_cinema_lut_reel.kyne");
    let scene = parse_scene_from_path(&script_path).expect("Showcase 09 parses cleanly");
    assert_eq!(scene.canvas.width, 1920);
    assert_eq!(scene.canvas.height, 1080);
    assert_eq!(scene.grade.lut.as_deref(), Some("teal-orange"));
    assert!(
        scene
            .layers
            .iter()
            .any(|l| matches!(l.kind, kyne_core::LayerKind::Lottie { .. })),
        "Showcase 09 must contain a Lottie layer"
    );

    let (report, _) = evaluate_and_autofix(&scene, false);
    assert!(
        report.passed,
        "Showcase 09 failed eval QC: {:?}",
        report.issues
    );

    let mut small = scene.clone();
    small.reframe(320, 180);
    let cpu_rgba = render_frame(&small, 120).to_rgba8_bytes();
    let cpu_lit = cpu_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 40 || px[1] > 40 || px[2] > 40)
        .count();
    assert!(cpu_lit > 4_000, "Showcase 09 CPU render unexpectedly dark: {cpu_lit}");

    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(320, 180) {
        let gpu_rgba = gpu.render_frame_rgba8(&small, 120).expect("Showcase 09 GPU render");
        let gpu_lit = gpu_rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 40 || px[1] > 40 || px[2] > 40)
            .count();
        assert!(gpu_lit > 4_000, "Showcase 09 GPU render unexpectedly dark: {gpu_lit}");
    }
}

#[test]
fn chaos_code_block_typing_spotlight_and_diff_cpu_and_gpu() {
    let script = r#"
        canvas 640x360 @30 dur=2.0 bg=#060A14
        code_block typing lang=rust title="main.rs" x=320 y=180 w=580 h=290 size=18 type_progress=0.15 cursor=true code="pub fn main() {\n    let fps = 220;\n    println!(\"fast {fps}\");\n}" t=0.0..1.0
        anim typing.type_progress 0.15 -> 1.0 t=0.0..0.9 ease=linear
        code_diff refactor lang=bash title="ci.diff" x=320 y=180 w=580 h=290 size=18 type_progress=1.0 cursor=true focus_lines="2..2" code="- npm install remotion\n+ kyne render launch.kyne -o out.mp4\n  echo done" t=1.0..2.0
    "#;
    let scene = parse_scene(script).expect("code_block + code_diff scene parses");

    // 1. Typing progression: f=2 (early) vs f=27 (fully typed) must show substantial new syntax pixels
    let cpu_early = render_frame(&scene, 2).to_rgba8_bytes();
    let cpu_typed = render_frame(&scene, 27).to_rgba8_bytes();
    let bright_count = |rgba: &[u8]| -> usize {
        rgba.as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 110 || px[1] > 110 || px[2] > 140)
            .count()
    };
    assert!(
        bright_count(&cpu_typed) > bright_count(&cpu_early) + 500,
        "code typing should progressively reveal syntax glyphs: early={}, typed={}",
        bright_count(&cpu_early),
        bright_count(&cpu_typed)
    );

    // 2. Code Diff emerald (+) & coral (-) highlights visible in second half (f=45)
    let cpu_diff = render_frame(&scene, 45).to_rgba8_bytes();
    let emerald_px = cpu_diff
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[1] > px[0].saturating_add(40) && px[1] > 140)
        .count();
    let coral_px = cpu_diff
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > px[1].saturating_add(40) && px[0] > 110)
        .count();
    assert!(emerald_px > 40, "expected emerald `+` diff highlight pixels, got {emerald_px}");
    assert!(coral_px > 20, "expected coral `-` diff highlight pixels, got {coral_px}");

    // 3. CPU vs GPU parity for both typing & diff frames
    #[cfg(feature = "gpu")]
    if let Some(mut gpu) = try_gpu(640, 360) {
        let gpu_typed = gpu.render_frame_rgba8(&scene, 27).expect("GPU code typing");
        let gpu_diff = gpu.render_frame_rgba8(&scene, 45).expect("GPU code diff");
        for (label, c_buf, g_buf) in [("typed", &cpu_typed, &gpu_typed), ("diff", &cpu_diff, &gpu_diff)] {
            let mut err_sum = 0u64;
            for (c, g) in c_buf.as_chunks::<4>().0.iter().zip(g_buf.as_chunks::<4>().0.iter()) {
                err_sum += (c[0] as i32 - g[0] as i32).unsigned_abs() as u64
                    + (c[1] as i32 - g[1] as i32).unsigned_abs() as u64
                    + (c[2] as i32 - g[2] as i32).unsigned_abs() as u64;
            }
            let mean_err = err_sum as f64 / (640.0 * 360.0 * 3.0);
            assert!(
                mean_err < 6.0,
                "CPU vs GPU code_block `{label}` parity drifted: mean_err={mean_err:.2}"
            );
        }
    }
}

#[test]
fn chaos_cinema_two_scene_transitions_all_five_modes_cpu_and_gpu() {
    for mode in ["crossfade", "wipe-left", "wipe-up", "slide-left", "zoom-in"] {
        let script = format!(
            r#"
            canvas 240x136 @30 dur=2.0 bg=#000000
            rect scene_a x=120 y=68 w=240 h=136 fill=#0EA5E9 t=0.0..1.0
            rect badge_a x=80 y=68 w=70 h=50 r=8 fill=#FFFFFF t=0.0..1.0
            rect scene_b x=120 y=68 w=240 h=136 fill=#F97316 t=1.0..2.0
            rect badge_b x=160 y=68 w=70 h=50 r=8 fill=#111827 t=1.0..2.0
            transition {mode} 0.8s at 1.0s
            "#
        );
        let scene = parse_scene(&script).unwrap_or_else(|e| panic!("mode {mode} failed to parse: {e}"));
        assert_eq!(scene.transitions.len(), 1);

        let f_before = render_frame(&scene, 5).to_rgba8_bytes();
        let f_mid = render_frame(&scene, 30).to_rgba8_bytes();
        let f_after = render_frame(&scene, 55).to_rgba8_bytes();

        let l1 = |a: &[u8], b: &[u8]| -> u64 {
            a.iter()
                .zip(b.iter())
                .map(|(&x, &y)| (x as i32 - y as i32).unsigned_abs() as u64)
                .sum()
        };
        assert!(
            l1(&f_mid, &f_before) > 200_000 && l1(&f_mid, &f_after) > 200_000,
            "transition `{mode}` midpoint should blend Scene A and Scene B (diff_a={}, diff_b={})",
            l1(&f_mid, &f_before),
            l1(&f_mid, &f_after)
        );

        // Directional spatial checks on wipe-left and wipe-up at exact 50% midpoint
        if mode == "wipe-left" {
            let left_px = &f_mid[(68 * 240 + 20) * 4..][..4];
            let right_px = &f_mid[(68 * 240 + 220) * 4..][..4];
            assert!(
                left_px[2] > left_px[0] + 80 && right_px[0] > right_px[2] + 80,
                "wipe-left midpoint should show cyan left & orange right: left={left_px:?}, right={right_px:?}"
            );
        } else if mode == "wipe-up" {
            let top_px = &f_mid[(16 * 240 + 20) * 4..][..4];
            let bot_px = &f_mid[(120 * 240 + 20) * 4..][..4];
            assert!(
                top_px[2] > top_px[0] + 80 && bot_px[0] > bot_px[2] + 80,
                "wipe-up midpoint should show cyan top & orange bottom: top={top_px:?}, bot={bot_px:?}"
            );
        }

        #[cfg(feature = "gpu")]
        if let Some(mut gpu) = try_gpu(240, 136) {
            let g_mid = gpu.render_frame_rgba8(&scene, 30).expect("GPU transition mid");
            let mut err_sum = 0u64;
            for (c, g) in f_mid.as_chunks::<4>().0.iter().zip(g_mid.as_chunks::<4>().0.iter()) {
                err_sum += (c[0] as i32 - g[0] as i32).unsigned_abs() as u64
                    + (c[1] as i32 - g[1] as i32).unsigned_abs() as u64
                    + (c[2] as i32 - g[2] as i32).unsigned_abs() as u64;
            }
            let mean_err = err_sum as f64 / (240.0 * 136.0 * 3.0);
            assert!(
                mean_err < 8.0,
                "CPU vs GPU transition `{mode}` parity drifted: mean_err={mean_err:.2}"
            );
        }
    }
}

#[test]
fn chaos_showcase_10_code_typing_transitions_cpu_and_gpu() {
    let script_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/10_code_typing_transitions_reel.kyne");
    let scene = parse_scene_from_path(&script_path).expect("Showcase 10 parses cleanly");
    assert_eq!(scene.canvas.width, 1920);
    assert_eq!(scene.canvas.height, 1080);
    assert!(
        scene
            .layers
            .iter()
            .any(|l| matches!(l.kind, kyne_core::LayerKind::CodeBlock { .. })),
        "Showcase 10 must include code_block/code_diff layers"
    );
    assert!(
        scene
            .transitions
            .iter()
            .any(|tr| tr.kind == kyne_core::TransitionKind::WipeLeft),
        "Showcase 10 must include wipe-left cinema transition"
    );

    let (report, _) = evaluate_and_autofix(&scene, false);
    assert!(
        report.passed,
        "Showcase 10 failed eval QC: {:?}",
        report.issues
    );

    let mut small = scene.clone();
    small.reframe(320, 180);
    for fi in [30u32, 209u32, 280u32] {
        let cpu_rgba = render_frame(&small, fi).to_rgba8_bytes();
        let cpu_lit = cpu_rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 35 || px[1] > 35 || px[2] > 35)
            .count();
        assert!(
            cpu_lit > 3_000,
            "Showcase 10 CPU frame {fi} unexpectedly dark: {cpu_lit}"
        );
        #[cfg(feature = "gpu")]
        if let Some(mut gpu) = try_gpu(320, 180) {
            let gpu_rgba = gpu.render_frame_rgba8(&small, fi).expect("Showcase 10 GPU render");
            let gpu_lit = gpu_rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[0] > 35 || px[1] > 35 || px[2] > 35)
                .count();
            assert!(
                gpu_lit > 3_000,
                "Showcase 10 GPU frame {fi} unexpectedly dark: {gpu_lit}"
            );
        }
    }
}
