pub mod mcp;
pub mod studio;

use kyne_audio::mix_scene_audio;
use kyne_core::{KYNE_SPEC, Rgba8, Scene, parse_scene, parse_scene_from_path, serialize_scene};
use kyne_cpu::{
    FrameBuffer, build_storyboard_sheet, evaluate_and_autofix, list_sequence_frames,
    probe_video_info, render_frame, render_frames_parallel, render_frames_rgba8_parallel,
};
use kyne_encode::{
    EncoderBackend, Mp4StreamEncoder, VideoCodec, available_encoders, write_animated_apng,
    write_animated_gif,
};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub fn run_cli(args: &[String], bin_name: &str) -> Result<(), String> {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_help(bin_name);
        return Ok(());
    }
    if matches!(args[0].as_str(), "-V" | "--version" | "version") {
        println!("{bin_name} {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    match args[0].as_str() {
        "spec" => {
            println!("{KYNE_SPEC}");
            Ok(())
        }
        "mcp" => mcp::run_mcp_stdio(bin_name),
        "eval" => cmd_eval(&args[1..]),
        "inspect" => cmd_inspect(&args[1..]),
        "analyze" => cmd_analyze(&args[1..]),
        "bench" => cmd_bench(&args[1..], bin_name),
        "diff" => cmd_diff(&args[1..]),
        "studio" => cmd_studio(&args[1..]),
        "render" => cmd_render(&args[1..]),
        "preview" => cmd_preview(&args[1..]),
        other => Err(format!("unknown subcommand `{other}` (run `{bin_name} --help`)")),
    }
}

fn print_help(bin_name: &str) {
    println!(
        "{bin_name} {} — AI-Native Headless GPU Programmatic Video & Motion Graphics Engine

USAGE:
  {bin_name} render <script.kyne> -o <out.mp4|out.mov|out.apng|out.gif|out.png|out.wav|dir/f_%04d.png> [--contact-sheet 3x2] [--tile-w 640] [--format apng|gif|mp4|mov] [--frame N] [--aspect 9:16|1:1|4:5|16:9] [--w W --h H] [--fps F] [--codec h264|hevc|prores] [--gif-fps 20] [--gif-w 640] [--cpu] [--encoder auto|native|ffmpeg]
  {bin_name} preview <script.kyne> -o <sheet.png> [--aspect 9:16|1:1|4:5|16:9] [--cols 4] [--rows 2] [--tile-w 480] [--cpu]
  {bin_name} eval <script.kyne> [--autofix] [--write <fixed.json>]
  {bin_name} analyze <audio.wav|mp3|m4a|mp4|script.kyne> [--json] [--min-gap 0.22]
  {bin_name} diff <a.png|a.kyne> <b.png|b.kyne> [--frame N] [-o diff.png]
  {bin_name} studio <script.kyne> [--port 4173] [--cpu] Start zero-Chromium live hot-reload timeline UI
  {bin_name} bench <script.kyne> [--frames N] [--cpu] [--json]
  {bin_name} mcp                                        Start Slim 5-tool MCP stdio server (< 1,000 tokens)
  {bin_name} inspect <script.kyne|media.mp3|clip.mp4> [--beats]
  {bin_name} spec                                       Print compact (< 1,000 token) Kyne-Pipe DSL spec
  {bin_name} --version | --help",
        env!("CARGO_PKG_VERSION")
    );
}

fn load_scene_arg(path: &str) -> Result<Scene, String> {
    if !path.contains('\n') && Path::new(path).exists() {
        parse_scene_from_path(Path::new(path)).map_err(|e| format!("parse error: {e}"))
    } else {
        parse_scene(path).map_err(|e| format!("parse error: {e}"))
    }
}

fn parse_aspect_dims(spec: &str) -> Result<(u32, u32), String> {
    match spec.trim().to_ascii_lowercase().as_str() {
        "16:9" | "landscape" | "youtube" => Ok((1920, 1080)),
        "9:16" | "vertical" | "shorts" | "reels" | "tiktok" => Ok((1080, 1920)),
        "1:1" | "square" => Ok((1080, 1080)),
        "4:5" | "portrait" | "instagram" => Ok((1080, 1350)),
        "4:3" => Ok((1440, 1080)),
        "21:9" | "cinema" | "ultrawide" => Ok((2560, 1080)),
        other => Err(format!(
            "unsupported --aspect `{other}` (use 16:9, 9:16, 1:1, 4:5, 4:3, or 21:9)"
        )),
    }
}

fn cmd_studio(args: &[String]) -> Result<(), String> {
    let input = args.first().ok_or("studio requires <script.kyne>")?;
    let mut port = 4173u16;
    let mut force_cpu = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--port" | "-p" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    port = v.parse().unwrap_or(4173);
                }
            }
            "--cpu" => force_cpu = true,
            _ => {}
        }
        i += 1;
    }
    studio::run_studio(Path::new(input), port, force_cpu)
}

fn cmd_eval(args: &[String]) -> Result<(), String> {
    let input = args.first().ok_or("eval requires <script.kyne>")?;
    let scene = load_scene_arg(input)?;
    let mut autofix = false;
    let mut write_out: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--autofix" => autofix = true,
            "--write" | "-o" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    write_out = Some(PathBuf::from(p));
                }
            }
            _ => {}
        }
        i += 1;
    }

    let t0 = Instant::now();
    let (report, fixed_scene) = evaluate_and_autofix(&scene, autofix);
    if let Some(ref p) = write_out {
        std::fs::write(p, serialize_scene(&fixed_scene))
            .map_err(|e| format!("write {}: {e}", p.display()))?;
    }
    let mut out = serde_json::to_value(&report).unwrap_or_default();
    out["elapsed_ms"] = serde_json::json!(t0.elapsed().as_secs_f64() * 1000.0);
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    if !report.passed && !autofix {
        return Err(format!("eval failed with {} issue(s)", report.issues.len()));
    }
    Ok(())
}

fn cmd_inspect(args: &[String]) -> Result<(), String> {
    let input = args.first().ok_or("inspect requires <script.kyne|media>")?;
    let want_beats = args.iter().any(|a| a == "--beats");
    let ext = Path::new(input)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(
        ext.as_str(),
        "mp3" | "m4a" | "aac" | "wav" | "flac" | "aiff" | "mp4" | "mov"
    ) && Path::new(input).exists()
    {
        let video = probe_video_info(input);
        let audio = kyne_audio::AudioBuffer::load_audio(input, kyne_audio::DEFAULT_SAMPLE_RATE).ok();
        let metrics = audio.as_ref().map(|a| a.analyze());
        let beats = if want_beats {
            audio.as_ref().map(|a| a.detect_beats(0.22))
        } else {
            None
        };
        let summary = serde_json::json!({
            "media": input,
            "video": video.map(|v| serde_json::json!({
                "width": v.width,
                "height": v.height,
                "fps": v.fps,
                "duration_sec": v.duration_sec,
            })),
            "audio": metrics.map(|m| serde_json::json!({
                "duration_sec": m.duration_sec,
                "rms_dbfs": m.rms_dbfs,
                "peak_dbfs": m.peak_dbfs,
                "is_silent": m.is_silent,
            })),
            "beats_sec": beats.as_ref().map(|(b, _)| b),
            "estimated_bpm": beats.as_ref().and_then(|(_, bpm)| *bpm),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&summary).unwrap_or_default()
        );
        return Ok(());
    }

    let scene = load_scene_arg(input)?;
    let mut seqs = Vec::new();
    let mut videos = Vec::new();
    for l in &scene.layers {
        if let kyne_core::LayerKind::Sequence { dir, pattern, .. } = &l.kind {
            let frames = list_sequence_frames(dir, pattern.as_deref());
            seqs.push(serde_json::json!({ "id": l.id, "dir": dir, "frames": frames.len() }));
        } else if let kyne_core::LayerKind::Video { src, .. } = &l.kind {
            let info = probe_video_info(src);
            videos.push(serde_json::json!({
                "id": l.id,
                "src": src,
                "width": info.map(|v| v.width),
                "height": info.map(|v| v.height),
                "fps": info.map(|v| v.fps),
                "duration": info.map(|v| v.duration_sec),
            }));
        }
    }
    let beats = if want_beats {
        let mix = mix_scene_audio(&scene);
        Some(mix.detect_beats(0.22))
    } else {
        None
    };
    let mut summary = serde_json::json!({
        "width": scene.canvas.width,
        "height": scene.canvas.height,
        "fps": scene.canvas.fps,
        "duration": scene.canvas.duration,
        "total_frames": scene.total_frames(),
        "layers": scene.layers.len(),
        "animations": scene.animations.len(),
        "transitions": scene.transitions.len(),
        "audio_tracks": scene.audio.len(),
        "sequences": seqs,
        "videos": videos,
        "gpu_compiled": cfg!(feature = "gpu"),
        "encoders": available_encoders(),
    });
    if let Some((b, bpm)) = beats {
        summary["beats_sec"] = serde_json::json!(b);
        summary["estimated_bpm"] = serde_json::json!(bpm);
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&summary).unwrap_or_default()
    );
    Ok(())
}

fn cmd_analyze(args: &[String]) -> Result<(), String> {
    let input = args
        .first()
        .ok_or("analyze requires <audio.wav|mp3|m4a|mp4|script.kyne>")?;
    let mut json_out = false;
    let mut min_gap = 0.22f32;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--min-gap" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    min_gap = v.parse::<f32>().unwrap_or(0.22).clamp(0.10, 2.0);
                }
            }
            _ => {}
        }
        i += 1;
    }

    let ext = Path::new(input)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let audio = if ext == "kyne" || ext == "json" {
        let scene = load_scene_arg(input)?;
        mix_scene_audio(&scene)
    } else {
        kyne_audio::AudioBuffer::load_audio(input, kyne_audio::DEFAULT_SAMPLE_RATE)?
    };

    let metrics = audio.analyze();
    let analysis = audio.analyze_beats(min_gap);
    let peak_bass = analysis
        .bass_curve
        .iter()
        .copied()
        .fold(0.0f32, f32::max);
    let peak_energy = analysis
        .energy_curve
        .iter()
        .copied()
        .fold(0.0f32, f32::max);

    if json_out {
        let payload = serde_json::json!({
            "input": input,
            "sample_rate": audio.sample_rate,
            "duration_sec": (metrics.duration_sec * 1000.0).round() / 1000.0,
            "rms_dbfs": (metrics.rms_dbfs * 10.0).round() / 10.0,
            "peak_dbfs": (metrics.peak_dbfs * 10.0).round() / 10.0,
            "is_silent": metrics.is_silent,
            "bpm": analysis.bpm,
            "beat_count": analysis.beats_sec.len(),
            "beats_sec": analysis.beats_sec,
            "peak_bass": (peak_bass * 1000.0).round() / 1000.0,
            "peak_energy": (peak_energy * 1000.0).round() / 1000.0,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
    } else {
        let bpm_str = analysis
            .bpm
            .map_or_else(|| "n/a".into(), |b| format!("{b:.1} BPM"));
        println!(
            "{input} | {:.2}s @ {}Hz | {} | {} beats | RMS {:.1} dBFS | Peak {:.1} dBFS",
            metrics.duration_sec,
            audio.sample_rate,
            bpm_str,
            analysis.beats_sec.len(),
            metrics.rms_dbfs,
            metrics.peak_dbfs
        );
        if !analysis.beats_sec.is_empty() {
            let preview: Vec<String> = analysis
                .beats_sec
                .iter()
                .take(16)
                .map(|t| format!("{t:.2}s"))
                .collect();
            println!(
                "beats: {}{}",
                preview.join(", "),
                if analysis.beats_sec.len() > 16 { " ..." } else { "" }
            );
        }
    }
    Ok(())
}

pub fn render_scene_to_path(
    scene: &Scene,
    out: &Path,
    frame_idx: u32,
    force_cpu: bool,
    encoder_backend: EncoderBackend,
) -> Result<(), String> {
    render_scene_to_path_ex(
        scene,
        out,
        frame_idx,
        force_cpu,
        encoder_backend,
        VideoCodec::H264,
        20,
        640,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_scene_to_path_ex(
    scene: &Scene,
    out: &Path,
    frame_idx: u32,
    force_cpu: bool,
    encoder_backend: EncoderBackend,
    codec: VideoCodec,
    gif_fps: u32,
    gif_w: u32,
) -> Result<(), String> {
    render_scene_to_path_with_format(
        scene,
        out,
        frame_idx,
        force_cpu,
        encoder_backend,
        codec,
        gif_fps,
        gif_w,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_scene_to_path_with_format(
    scene: &Scene,
    out: &Path,
    frame_idx: u32,
    force_cpu: bool,
    encoder_backend: EncoderBackend,
    codec: VideoCodec,
    gif_fps: u32,
    gif_w: u32,
    format_override: Option<&str>,
) -> Result<(), String> {
    let _ = force_cpu;
    let t0 = Instant::now();
    let out_str = out.to_string_lossy();
    let ext = format_override
        .map(|f| f.trim_start_matches('.').to_ascii_lowercase())
        .unwrap_or_else(|| {
            out.extension()
                .and_then(|e| e.to_str())
                .unwrap_or("mp4")
                .to_ascii_lowercase()
        });

    // PNG Frame Sequence export (`-o dir/frame_%04d.png`)
    if ext == "png" && out_str.contains('%') {
        let total = scene.total_frames();
        if let Some(parent) = out.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        #[cfg(feature = "gpu")]
        let use_gpu = !force_cpu;
        #[cfg(not(feature = "gpu"))]
        let use_gpu = false;

        #[cfg(feature = "gpu")]
        if use_gpu
            && let Ok(mut gpu) = kyne_gpu::GpuRenderer::new(scene.canvas.width, scene.canvas.height)
        {
            for fi in 0..total {
                let p = format_seq_path(&out_str, fi);
                let fb = gpu.render_frame_fb(scene, fi)?;
                fb.save_png(&p)?;
            }
            eprintln!(
                "exported {} PNG sequence frames ({}x{}, GPU) -> {} in {:.2}s",
                total,
                scene.canvas.width,
                scene.canvas.height,
                out.display(),
                t0.elapsed().as_secs_f64()
            );
            return Ok(());
        }
        let _ = use_gpu;
        for fi in 0..total {
            let p = format_seq_path(&out_str, fi);
            let fb = render_frame(scene, fi);
            fb.save_png(&p)?;
        }
        eprintln!(
            "exported {} PNG sequence frames ({}x{}, CPU) -> {} in {:.2}s",
            total,
            scene.canvas.width,
            scene.canvas.height,
            out.display(),
            t0.elapsed().as_secs_f64()
        );
        return Ok(());
    }

    // Pure-Rust 24-bit RGB + 8-bit Alpha Animated PNG (APNG) export (`-o out.apng` or `--format apng`)
    if ext == "apng" {
        let total = scene.total_frames().max(1);
        let w = scene.canvas.width;
        let h = scene.canvas.height;
        let fps = scene.canvas.fps;
        let mut apng_frames: Vec<Vec<u8>> = Vec::with_capacity(total as usize);

        #[cfg(feature = "gpu")]
        if !force_cpu
            && let Ok(mut gpu) = kyne_gpu::GpuRenderer::new(w, h)
        {
            gpu.render_frames_streaming(scene, total, |rgba| {
                apng_frames.push(rgba);
                Ok(())
            })?;
        }
        if apng_frames.is_empty() {
            let indices: Vec<u32> = (0..total).collect();
            apng_frames = render_frames_rgba8_parallel(scene, &indices);
        }
        write_animated_apng(out, w, h, fps, &apng_frames)?;
        eprintln!(
            "encoded {} APNG 32-bit RGBA frames ({}x{} @{}fps) -> {} in {:.2}s",
            apng_frames.len(),
            w,
            h,
            fps,
            out.display(),
            t0.elapsed().as_secs_f64()
        );
        return Ok(());
    }

    // Pure-Rust Animated GIF89a export (`-o out.gif`)
    if ext == "gif" {
        let target_fps = gif_fps.clamp(4, 30);
        let gw = gif_w.clamp(120, 1280).min(scene.canvas.width);
        let gh = ((scene.canvas.height as f32 * (gw as f32 / scene.canvas.width.max(1) as f32))
            .round() as u32)
            .max(32);
        let n_frames = ((scene.canvas.duration * target_fps as f32).round() as u32).max(1);
        let total = scene.total_frames().max(1);
        let indices: Vec<u32> = (0..n_frames)
            .map(|k| {
                if n_frames <= 1 {
                    0
                } else {
                    ((k as f32 / (n_frames - 1) as f32) * (total - 1) as f32).round() as u32
                }
            })
            .collect();

        let mut gif_frames: Vec<Vec<u8>> = Vec::with_capacity(indices.len());
        #[cfg(feature = "gpu")]
        if !force_cpu
            && let Ok(mut gpu) = kyne_gpu::GpuRenderer::new(scene.canvas.width, scene.canvas.height)
        {
            for &fi in &indices {
                let fb = gpu.render_frame_fb(scene, fi)?;
                let small = if fb.width == gw && fb.height == gh {
                    fb
                } else {
                    fb.resize_bilinear(gw, gh)
                };
                gif_frames.push(small.to_rgba8_bytes());
            }
        }
        if gif_frames.is_empty() {
            let rendered = render_frames_parallel(scene, &indices);
            for fb in rendered {
                let small = if fb.width == gw && fb.height == gh {
                    fb
                } else {
                    fb.resize_bilinear(gw, gh)
                };
                gif_frames.push(small.to_rgba8_bytes());
            }
        }
        write_animated_gif(out, gw as u16, gh as u16, target_fps, &gif_frames)?;
        eprintln!(
            "encoded {} GIF89a frames ({}x{} @{}fps) -> {} in {:.2}s",
            gif_frames.len(),
            gw,
            gh,
            target_fps,
            out.display(),
            t0.elapsed().as_secs_f64()
        );
        return Ok(());
    }

    if ext == "wav" {
        let buf = mix_scene_audio(scene);
        buf.save_wav(out)?;
        let m = buf.analyze();
        eprintln!(
            "mixed audio ({:.2}s, rms {:.1} dBFS, peak {:.1} dBFS) -> {} in {:.1} ms",
            m.duration_sec,
            m.rms_dbfs,
            m.peak_dbfs,
            out.display(),
            t0.elapsed().as_secs_f64() * 1000.0
        );
        return Ok(());
    }

    if ext == "mp4" || ext == "mov" {
        let total = scene.total_frames();
        let effective_codec = if ext == "mov" && codec == VideoCodec::H264 {
            VideoCodec::ProRes4444
        } else {
            codec
        };
        let audio = if scene.audio.is_empty() {
            None
        } else {
            Some(mix_scene_audio(scene))
        };
        let mut enc = Mp4StreamEncoder::open_with_codec(
            out,
            scene.canvas.width,
            scene.canvas.height,
            scene.canvas.fps,
            audio,
            encoder_backend,
            effective_codec,
        )?;

        #[cfg(feature = "gpu")]
        if !force_cpu
            && let Ok(mut gpu) = kyne_gpu::GpuRenderer::new(scene.canvas.width, scene.canvas.height)
        {
            let adapter = gpu.adapter_name().to_string();
            let use_nv12 = enc.supports_direct_nv12()
                && scene.canvas.width.is_multiple_of(4)
                && scene.canvas.height.is_multiple_of(2);
            // Pipeline triple-buffered Metal GPU rendering & VideoToolbox HW encoding concurrently
            // using a zero-alloc recycled frame buffer ring (eliminates 1+ GB of page faults!).
            let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(4);
            let (free_tx, free_rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(6);
            let enc_handle = std::thread::spawn(move || -> Result<(), String> {
                while let Ok(buf) = rx.recv() {
                    if use_nv12 {
                        enc.push_nv12_frame(&buf)?;
                    } else {
                        enc.push_rgba8_frame(&buf)?;
                    }
                    let _ = free_tx.try_send(buf);
                }
                enc.finish()
            });
            if use_nv12 {
                gpu.render_frames_streaming_nv12_into(
                    scene,
                    total,
                    |len| free_rx.try_recv().unwrap_or_else(|_| vec![0u8; len]),
                    |nv12| {
                        tx.send(nv12)
                            .map_err(|_| "encoder channel closed".to_string())
                    },
                )?;
            } else {
                gpu.render_frames_streaming(scene, total, |rgba| {
                    tx.send(rgba)
                        .map_err(|_| "encoder channel closed".to_string())
                })?;
            }
            drop(tx);
            enc_handle
                .join()
                .map_err(|_| "encoder thread panicked".to_string())??;
            let elapsed = t0.elapsed().as_secs_f64();
            eprintln!(
                "encoded {} frames ({}x{} @{}fps, GPU: {}{}) -> {} in {:.2}s ({:.1} fps)",
                total,
                scene.canvas.width,
                scene.canvas.height,
                scene.canvas.fps,
                adapter,
                if use_nv12 { " NV12" } else { "" },
                out.display(),
                elapsed,
                total as f64 / elapsed.max(1e-4)
            );
            return Ok(());
        }

        let batch_size = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(4, 10);
        let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(4);
        let enc_handle = std::thread::spawn(move || -> Result<(), String> {
            while let Ok(rgba) = rx.recv() {
                enc.push_rgba8_frame(&rgba)?;
            }
            enc.finish()
        });
        let mut start = 0u32;
        while start < total {
            let end = (start + batch_size as u32).min(total);
            let indices: Vec<u32> = (start..end).collect();
            let frames = render_frames_rgba8_parallel(scene, &indices);
            for rgba in frames {
                tx.send(rgba)
                    .map_err(|_| "encoder channel closed".to_string())?;
            }
            start = end;
        }
        drop(tx);
        enc_handle
            .join()
            .map_err(|_| "encoder thread panicked".to_string())??;
        let elapsed = t0.elapsed().as_secs_f64();
        eprintln!(
            "encoded {} frames ({}x{} @{}fps, CPU) -> {} in {:.2}s ({:.1} fps)",
            total,
            scene.canvas.width,
            scene.canvas.height,
            scene.canvas.fps,
            out.display(),
            elapsed,
            total as f64 / elapsed.max(1e-4)
        );
        return Ok(());
    }

    #[cfg(feature = "gpu")]
    if !force_cpu
        && let Ok(mut gpu) = kyne_gpu::GpuRenderer::new(scene.canvas.width, scene.canvas.height)
    {
        let fb = gpu.render_frame_fb(scene, frame_idx)?;
        fb.save_png(out)?;
        eprintln!(
            "rendered frame {} ({}x{}, GPU: {}) -> {} in {:.1} ms",
            frame_idx,
            fb.width,
            fb.height,
            gpu.adapter_name(),
            out.display(),
            t0.elapsed().as_secs_f64() * 1000.0
        );
        return Ok(());
    }

    let fb = render_frame(scene, frame_idx);
    fb.save_png(out)?;
    eprintln!(
        "rendered frame {} ({}x{}, CPU) -> {} in {:.1} ms",
        frame_idx,
        fb.width,
        fb.height,
        out.display(),
        t0.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}

fn format_seq_path(pattern: &str, idx: u32) -> PathBuf {
    if let Some(pos) = pattern.find("%04d") {
        PathBuf::from(format!("{}{:04}{}", &pattern[..pos], idx, &pattern[pos + 4..]))
    } else if let Some(pos) = pattern.find("%05d") {
        PathBuf::from(format!("{}{:05}{}", &pattern[..pos], idx, &pattern[pos + 5..]))
    } else if let Some(pos) = pattern.find("%d") {
        PathBuf::from(format!("{}{}{}", &pattern[..pos], idx, &pattern[pos + 2..]))
    } else {
        PathBuf::from(pattern)
    }
}

fn parse_grid_spec(spec: &str) -> Result<(u32, u32), String> {
    let lower = spec.trim().to_ascii_lowercase();
    let (c_str, r_str) = lower
        .split_once('x')
        .ok_or_else(|| format!("invalid --contact-sheet `{spec}` (expected CxR, e.g. 3x2 or 4x2)"))?;
    let cols = c_str
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("invalid columns in --contact-sheet `{spec}`"))?;
    let rows = r_str
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("invalid rows in --contact-sheet `{spec}`"))?;
    if cols == 0 || rows == 0 || cols > 12 || rows > 12 {
        return Err(format!(
            "--contact-sheet `{spec}` dimensions must be within 1..=12 (e.g. 3x2)"
        ));
    }
    Ok((cols, rows))
}

fn render_storyboard_contact_sheet(
    scene: &Scene,
    out: &Path,
    cols: u32,
    rows: u32,
    tile_w: u32,
    force_cpu: bool,
) -> Result<(), String> {
    let _ = force_cpu;
    let count = (cols * rows) as usize;
    let total = scene.total_frames().max(1);
    let max_idx = total.saturating_sub(1) as f32;
    let indices: Vec<u32> = (0..count)
        .map(|k| {
            if count <= 1 {
                (total / 2).min(total.saturating_sub(1))
            } else {
                (((k as f32 + 0.5) / count as f32) * max_idx).round() as u32
            }
        })
        .collect();
    let fps = scene.canvas.fps.max(1) as f32;
    let t0 = Instant::now();

    #[cfg(feature = "gpu")]
    let (frames, backend_label) = if !force_cpu
        && let Ok(mut gpu) = kyne_gpu::GpuRenderer::new(scene.canvas.width, scene.canvas.height)
    {
        let name = format!("GPU: {}", gpu.adapter_name());
        let mut out_frames = Vec::with_capacity(indices.len());
        for &fi in &indices {
            out_frames.push(gpu.render_frame_fb(scene, fi)?);
        }
        (out_frames, name)
    } else {
        (render_frames_parallel(scene, &indices), "CPU".to_string())
    };
    #[cfg(not(feature = "gpu"))]
    let (frames, backend_label) = (render_frames_parallel(scene, &indices), "CPU".to_string());

    let labeled: Vec<(u32, f32, FrameBuffer)> = indices
        .into_iter()
        .zip(frames)
        .map(|(fi, fb)| (fi, fi as f32 / fps, fb))
        .collect();
    let sheet = build_storyboard_sheet(
        &labeled,
        cols,
        tile_w.max(96),
        16,
        Rgba8::new(10, 12, 18, 255),
    );
    sheet.save_png(out)?;
    eprintln!(
        "contact sheet {}x{} ({} frames, {}x{}, {}) -> {} in {:.1} ms",
        cols,
        rows,
        labeled.len(),
        sheet.width,
        sheet.height,
        backend_label,
        out.display(),
        t0.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}

fn cmd_render(args: &[String]) -> Result<(), String> {
    let input = args.first().ok_or("render requires <script.kyne>")?;
    let mut scene = load_scene_arg(input)?;
    let mut out: Option<PathBuf> = None;
    let mut frame_idx = 0u32;
    let mut encoder_backend = EncoderBackend::Auto;
    let mut codec = VideoCodec::H264;
    let mut gif_fps = 20u32;
    let mut gif_w = 640u32;
    let mut force_cpu = false;
    let mut format_override: Option<String> = None;
    let mut contact_sheet: Option<(u32, u32)> = None;
    let mut tile_w_override: Option<u32> = None;

    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        if let Some(spec) = arg.strip_prefix("--contact-sheet=") {
            contact_sheet = Some(parse_grid_spec(spec)?);
            i += 1;
            continue;
        }
        match arg {
            "-o" | "--out" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    out = Some(PathBuf::from(p));
                }
            }
            "--contact-sheet" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or("--contact-sheet requires <CxR> (e.g. 3x2)")?;
                contact_sheet = Some(parse_grid_spec(spec)?);
            }
            "--tile-w" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    tile_w_override = Some(v.parse().unwrap_or(640).max(96));
                }
            }
            "--frame" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    frame_idx = v.parse().unwrap_or(0);
                }
            }
            "--aspect" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    let (aw, ah) = parse_aspect_dims(v)?;
                    scene.reframe(aw, ah);
                }
            }
            "--w" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    scene.canvas.width = v.parse().unwrap_or(scene.canvas.width);
                }
            }
            "--h" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    scene.canvas.height = v.parse().unwrap_or(scene.canvas.height);
                }
            }
            "--fps" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    scene.canvas.fps = v.parse().unwrap_or(scene.canvas.fps).clamp(1, 240);
                }
            }
            "--cpu" => {
                force_cpu = true;
            }
            "--codec" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    codec = match v.to_ascii_lowercase().as_str() {
                        "hevc" | "h265" | "hvc1" => VideoCodec::Hevc,
                        "prores" | "prores4444" | "ap4h" => VideoCodec::ProRes4444,
                        _ => VideoCodec::H264,
                    };
                }
            }
            "--gif-fps" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    gif_fps = v.parse().unwrap_or(20);
                }
            }
            "--gif-w" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    gif_w = v.parse().unwrap_or(640);
                }
            }
            "--format" | "-f" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    format_override = Some(v.clone());
                }
            }
            "--encoder" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    encoder_backend = match v.as_str() {
                        "native" | "hw" | "videotoolbox" => EncoderBackend::NativeHw,
                        "ffmpeg" => EncoderBackend::Ffmpeg,
                        _ => EncoderBackend::Auto,
                    };
                }
            }
            _ => {}
        }
        i += 1;
    }

    if let Some((cols, rows)) = contact_sheet {
        let out_path = out.unwrap_or_else(|| PathBuf::from("contact_sheet.png"));
        let default_tile_w = if scene.canvas.height > scene.canvas.width {
            420
        } else {
            640
        };
        return render_storyboard_contact_sheet(
            &scene,
            &out_path,
            cols,
            rows,
            tile_w_override.unwrap_or(default_tile_w),
            force_cpu,
        );
    }

    let out = out.unwrap_or_else(|| PathBuf::from("out.mp4"));
    render_scene_to_path_with_format(
        &scene,
        &out,
        frame_idx,
        force_cpu,
        encoder_backend,
        codec,
        gif_fps,
        gif_w,
        format_override.as_deref(),
    )
}

fn cmd_preview(args: &[String]) -> Result<(), String> {
    let input = args.first().ok_or("preview requires <script.kyne>")?;
    let mut scene = load_scene_arg(input)?;
    let mut out = PathBuf::from("contact_sheet.png");
    let mut cols = 4u32;
    let mut rows = 2u32;
    let mut tile_w = 480u32;
    let mut force_cpu = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--out" => {
                i += 1;
                if let Some(p) = args.get(i) {
                    out = PathBuf::from(p);
                }
            }
            "--aspect" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    let (aw, ah) = parse_aspect_dims(v)?;
                    scene.reframe(aw, ah);
                }
            }
            "--cols" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    cols = v.parse().unwrap_or(cols).max(1);
                }
            }
            "--rows" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    rows = v.parse().unwrap_or(rows).max(1);
                }
            }
            "--tile-w" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    tile_w = v.parse().unwrap_or(tile_w).max(64);
                }
            }
            "--cpu" => {
                force_cpu = true;
            }
            _ => {}
        }
        i += 1;
    }

    let _ = force_cpu;
    let count = (cols * rows) as usize;
    let total = scene.total_frames();
    let indices: Vec<u32> = (0..count)
        .map(|k| {
            if count <= 1 {
                0
            } else {
                ((k as f32 / (count - 1) as f32) * (total.saturating_sub(1)) as f32).round() as u32
            }
        })
        .collect();

    let t0 = Instant::now();
    #[cfg(feature = "gpu")]
    let frames = if !force_cpu
        && let Ok(mut gpu) = kyne_gpu::GpuRenderer::new(scene.canvas.width, scene.canvas.height)
    {
        let mut out_frames = Vec::with_capacity(indices.len());
        for &fi in &indices {
            out_frames.push(gpu.render_frame_fb(&scene, fi)?);
        }
        out_frames
    } else {
        render_frames_parallel(&scene, &indices)
    };
    #[cfg(not(feature = "gpu"))]
    let frames = render_frames_parallel(&scene, &indices);

    let sheet = FrameBuffer::build_contact_sheet(
        &frames,
        cols,
        tile_w,
        14,
        Rgba8::new(10, 12, 18, 255),
    );
    sheet.save_png(&out)?;
    eprintln!(
        "contact sheet {} frames ({}x{}) -> {} in {:.1} ms",
        frames.len(),
        sheet.width,
        sheet.height,
        out.display(),
        t0.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}

#[cfg(all(unix, target_pointer_width = "64"))]
fn peak_rss_mb() -> f64 {
    #[repr(C)]
    struct Timeval {
        tv_sec: i64,
        tv_usec: i64,
    }
    #[repr(C)]
    struct Rusage {
        ru_utime: Timeval,
        ru_stime: Timeval,
        ru_maxrss: i64,
        _rest: [i64; 13],
    }
    unsafe extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }
    let mut usage: Rusage = unsafe { std::mem::zeroed() };
    let rc = unsafe { getrusage(0, &mut usage) }; // RUSAGE_SELF = 0
    if rc != 0 {
        return 0.0;
    }
    #[cfg(target_os = "macos")]
    {
        usage.ru_maxrss as f64 / (1024.0 * 1024.0)
    }
    #[cfg(not(target_os = "macos"))]
    {
        usage.ru_maxrss as f64 / 1024.0
    }
}

#[cfg(not(all(unix, target_pointer_width = "64")))]
fn peak_rss_mb() -> f64 {
    0.0
}

fn cmd_bench(args: &[String], bin_name: &str) -> Result<(), String> {
    let input = args.first().ok_or("bench requires <script.kyne>")?;
    let mut frames_override: Option<u32> = None;
    let mut force_cpu = false;
    let mut json_out = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--frames" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    frames_override = v.parse().ok();
                }
            }
            "--cpu" => force_cpu = true,
            "--json" => json_out = true,
            _ => {}
        }
        i += 1;
    }
    let _ = force_cpu;

    let t_parse = Instant::now();
    let scene = load_scene_arg(input)?;
    let parse_ms = t_parse.elapsed().as_secs_f64() * 1000.0;
    let total_frames = frames_override.unwrap_or_else(|| scene.total_frames()).max(1);

    let bin_bytes = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::metadata(p).ok())
        .map_or(0u64, |m| m.len());

    let t_init = Instant::now();
    #[allow(unused_mut)]
    let mut backend = "CPU".to_string();
    let render_s: f64;
    let init_ms: f64;

    #[cfg(feature = "gpu")]
    if !force_cpu
        && let Ok(mut gpu) = kyne_gpu::GpuRenderer::new(scene.canvas.width, scene.canvas.height)
    {
        backend = format!("GPU: {}", gpu.adapter_name());
        init_ms = t_init.elapsed().as_secs_f64() * 1000.0;
        let t_render = Instant::now();
        let mut checksum = 0u64;
        if scene.canvas.width.is_multiple_of(4) && scene.canvas.height.is_multiple_of(2) {
            gpu.render_frames_streaming_nv12(&scene, total_frames, |nv12| {
                checksum = checksum.wrapping_add(nv12.first().copied().unwrap_or(0) as u64);
                Ok(())
            })?;
        } else {
            gpu.render_frames_streaming(&scene, total_frames, |rgba| {
                checksum = checksum.wrapping_add(rgba.first().copied().unwrap_or(0) as u64);
                Ok(())
            })?;
        }
        std::hint::black_box(checksum);
        render_s = t_render.elapsed().as_secs_f64();
    } else {
        init_ms = t_init.elapsed().as_secs_f64() * 1000.0;
        let t_render = Instant::now();
        let indices: Vec<u32> = (0..total_frames).collect();
        let batch_size = std::thread::available_parallelism()
            .map(|n| n.get() * 2)
            .unwrap_or(8)
            .clamp(4, 24);
        let mut checksum = 0u64;
        for chunk in indices.chunks(batch_size) {
            let frames = render_frames_parallel(&scene, chunk);
            for fb in frames {
                checksum = checksum.wrapping_add(fb.pixels.len() as u64);
            }
        }
        std::hint::black_box(checksum);
        render_s = t_render.elapsed().as_secs_f64();
    }

    #[cfg(not(feature = "gpu"))]
    {
        init_ms = t_init.elapsed().as_secs_f64() * 1000.0;
        let t_render = Instant::now();
        let indices: Vec<u32> = (0..total_frames).collect();
        let batch_size = std::thread::available_parallelism()
            .map(|n| n.get() * 2)
            .unwrap_or(8)
            .clamp(4, 24);
        let mut checksum = 0u64;
        for chunk in indices.chunks(batch_size) {
            let frames = render_frames_parallel(&scene, chunk);
            for fb in frames {
                checksum = checksum.wrapping_add(fb.pixels.len() as u64);
            }
        }
        std::hint::black_box(checksum);
        render_s = t_render.elapsed().as_secs_f64();
    }

    let fps = total_frames as f64 / render_s.max(1e-6);
    let ms_per_frame = (render_s * 1000.0) / total_frames as f64;
    let rss = peak_rss_mb();

    let payload = serde_json::json!({
        "binary": bin_name,
        "version": env!("CARGO_PKG_VERSION"),
        "binary_bytes": bin_bytes,
        "backend": backend,
        "width": scene.canvas.width,
        "height": scene.canvas.height,
        "fps_target": scene.canvas.fps,
        "frames": total_frames,
        "parse_ms": (parse_ms * 100.0).round() / 100.0,
        "init_ms": (init_ms * 100.0).round() / 100.0,
        "render_s": (render_s * 1000.0).round() / 1000.0,
        "render_fps": (fps * 10.0).round() / 10.0,
        "ms_per_frame": (ms_per_frame * 100.0).round() / 100.0,
        "peak_rss_mb": (rss * 10.0).round() / 10.0,
    });

    if json_out {
        println!("{}", serde_json::to_string_pretty(&payload).unwrap_or_default());
    } else {
        println!(
            "{bin_name} {} [{}] {}x{} × {} frames | init {:.1}ms | render {:.2}s ({:.1} fps, {:.2} ms/f) | peak RSS {:.1} MB | bin {:.2} MiB",
            env!("CARGO_PKG_VERSION"),
            backend,
            scene.canvas.width,
            scene.canvas.height,
            total_frames,
            parse_ms + init_ms,
            render_s,
            fps,
            ms_per_frame,
            rss,
            bin_bytes as f64 / (1024.0 * 1024.0)
        );
    }
    Ok(())
}

fn load_or_render_fb(arg: &str, frame_idx: u32) -> Result<FrameBuffer, String> {
    let p = Path::new(arg);
    if p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        return FrameBuffer::load_png(p);
    }
    let scene = load_scene_arg(arg)?;
    #[cfg(feature = "gpu")]
    if let Ok(mut gpu) = kyne_gpu::GpuRenderer::new(scene.canvas.width, scene.canvas.height) {
        return gpu.render_frame_fb(&scene, frame_idx);
    }
    Ok(render_frame(&scene, frame_idx))
}

fn cmd_diff(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("diff requires <a.png|a.kyne> <b.png|b.kyne>".into());
    }
    let a_arg = &args[0];
    let b_arg = &args[1];
    let mut frame_idx = 0u32;
    let mut diff_out: Option<PathBuf> = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--frame" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    frame_idx = v.parse().unwrap_or(0);
                }
            }
            "-o" | "--out" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    diff_out = Some(PathBuf::from(v));
                }
            }
            _ => {}
        }
        i += 1;
    }

    let fb_a = load_or_render_fb(a_arg, frame_idx)?;
    let fb_b_raw = load_or_render_fb(b_arg, frame_idx)?;
    let fb_b = if fb_b_raw.width == fb_a.width && fb_b_raw.height == fb_a.height {
        fb_b_raw
    } else {
        fb_b_raw.resize_bilinear(fb_a.width, fb_a.height)
    };
    let ra = fb_a.to_rgba8_bytes();
    let rb = fb_b.to_rgba8_bytes();
    let w = fb_a.width as usize;
    let h = fb_a.height as usize;
    let n_px = (w * h).max(1);

    let mut mse_sum = 0.0f64;
    let mut mae_sum = 0.0f64;
    let mut max_delta = 0u8;
    let mut changed_px = 0usize;
    let mut diff_rgba = if diff_out.is_some() {
        vec![0u8; n_px * 4]
    } else {
        Vec::new()
    };

    for idx in 0..n_px {
        let o = idx * 4;
        let dr = (ra[o] as i32 - rb[o] as i32).unsigned_abs() as u8;
        let dg = (ra[o + 1] as i32 - rb[o + 1] as i32).unsigned_abs() as u8;
        let db = (ra[o + 2] as i32 - rb[o + 2] as i32).unsigned_abs() as u8;
        mse_sum += (dr as f64).powi(2) + (dg as f64).powi(2) + (db as f64).powi(2);
        mae_sum += (dr as f64) + (dg as f64) + (db as f64);
        let dmax = dr.max(dg).max(db);
        if dmax > max_delta {
            max_delta = dmax;
        }
        if dmax > 2 {
            changed_px += 1;
        }
        if !diff_rgba.is_empty() {
            let gray = ((ra[o] as u16 * 54 + ra[o + 1] as u16 * 183 + ra[o + 2] as u16 * 19) >> 8)
                as u8
                / 3;
            if dmax > 2 {
                let heat = ((dmax as f32 / 48.0).clamp(0.0, 1.0) * 255.0) as u8;
                diff_rgba[o] = 255;
                diff_rgba[o + 1] = 255u8.saturating_sub(heat);
                diff_rgba[o + 2] = (heat / 2).saturating_add(40);
                diff_rgba[o + 3] = 255;
            } else {
                diff_rgba[o] = gray;
                diff_rgba[o + 1] = gray;
                diff_rgba[o + 2] = gray;
                diff_rgba[o + 3] = 255;
            }
        }
    }

    let mse = mse_sum / (n_px as f64 * 3.0);
    let mae = mae_sum / (n_px as f64 * 3.0);
    let psnr = if mse <= 1e-12 {
        99.99
    } else {
        10.0 * (255.0 * 255.0 / mse).log10()
    };

    // Fast 8x8 block RGB-averaged SSIM (catches both luminance & brand-hue regressions)
    let mut ssim_sum = 0.0f64;
    let mut ssim_cnt = 0usize;
    let c1 = (0.01 * 255.0_f64).powi(2);
    let c2 = (0.03 * 255.0_f64).powi(2);
    for by in (0..h.saturating_sub(7)).step_by(8) {
        for bx in (0..w.saturating_sub(7)).step_by(8) {
            for ch in 0..3 {
                let (mut ma, mut mb) = (0.0f64, 0.0f64);
                let mut la = [0.0f64; 64];
                let mut lb = [0.0f64; 64];
                for dy in 0..8 {
                    for dx in 0..8 {
                        let o = ((by + dy) * w + (bx + dx)) * 4 + ch;
                        let va = ra[o] as f64;
                        let vb = rb[o] as f64;
                        la[dy * 8 + dx] = va;
                        lb[dy * 8 + dx] = vb;
                        ma += va;
                        mb += vb;
                    }
                }
                ma /= 64.0;
                mb /= 64.0;
                let (mut va, mut vb, mut cov) = (0.0f64, 0.0f64, 0.0f64);
                for k in 0..64 {
                    let da = la[k] - ma;
                    let db = lb[k] - mb;
                    va += da * da;
                    vb += db * db;
                    cov += da * db;
                }
                va /= 63.0;
                vb /= 63.0;
                cov /= 63.0;
                let ssim_b = ((2.0 * ma * mb + c1) * (2.0 * cov + c2))
                    / ((ma * ma + mb * mb + c1) * (va + vb + c2));
                ssim_sum += ssim_b;
                ssim_cnt += 1;
            }
        }
    }
    let ssim = if ssim_cnt > 0 {
        ssim_sum / ssim_cnt as f64
    } else {
        1.0
    };

    if let Some(ref out_p) = diff_out {
        let diff_fb = FrameBuffer::from_rgba8_bytes(fb_a.width, fb_a.height, &diff_rgba);
        diff_fb.save_png(out_p)?;
    }

    let report = serde_json::json!({
        "width": fb_a.width,
        "height": fb_a.height,
        "psnr_db": (psnr * 100.0).round() / 100.0,
        "ssim": (ssim * 10_000.0).round() / 10_000.0,
        "mae": (mae * 1000.0).round() / 1000.0,
        "max_delta": max_delta,
        "changed_pixels_pct": ((changed_px as f64 / n_px as f64 * 100.0) * 1000.0).round() / 1000.0,
        "diff_image": diff_out.map(|p| p.display().to_string()),
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    Ok(())
}
