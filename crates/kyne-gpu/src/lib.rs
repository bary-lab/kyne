use bytemuck::{Pod, Zeroable};
use kyne_core::{
    Affine2D, BlendMode, EvaluatedLayer, Fill, FitMode, GradeConfig, GridStyle, LayerKind, Scene,
    Shadow, ToneMap, TransitionKind, load_cached_lut,
};
use kyne_cpu::{
    FrameBuffer, RawImageRgba8, active_two_scene_transition,
    compositor::render_layer_tight_rgba8_with_audio, evaluate_scene_reactive, list_sequence_frames,
    load_cached_image_rgba8, load_video_frame_rgba8,
};
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

const UNIFORM_SLOT_BYTES: u64 = 512; // >= 256-byte minUniformBufferOffsetAlignment & > sizeof(GpuUniforms)=320
const INITIAL_UNIFORM_SLOTS: usize = 512;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuUniforms {
    width: u32,
    height: u32,
    mode: u32,
    blend: u32,
    inv0: [f32; 4],
    inv1: [f32; 4],
    geom0: [f32; 4],
    geom1: [f32; 4],
    fill_meta: [f32; 4],
    stop_pos: [f32; 4],
    stop0: [f32; 4],
    stop1: [f32; 4],
    stop2: [f32; 4],
    stop3: [f32; 4],
    stroke_col: [f32; 4],
    shadow_col: [f32; 4],
    grade0: [f32; 4],
    grade1: [f32; 4],
    grade2: [f32; 4],
    extra: [f32; 4],
}

impl Default for GpuUniforms {
    fn default() -> Self {
        Self::zeroed()
    }
}

#[derive(Clone)]
struct CachedPatch {
    ox: i32,
    oy: i32,
    w: u32,
    h: u32,
    rgba: Arc<Vec<u8>>,
}

enum OverlayBytes {
    Image(Arc<RawImageRgba8>),
    Patch(Arc<Vec<u8>>),
    Raw(Vec<u8>),
}

impl OverlayBytes {
    fn as_slice(&self) -> &[u8] {
        match self {
            Self::Image(img) => &img.rgba,
            Self::Patch(buf) => buf,
            Self::Raw(buf) => buf,
        }
    }
}

struct OverlayChunk {
    sig: u64,
    bytes: OverlayBytes,
}

pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    width: u32,
    height: u32,
    uniform_ring: wgpu::Buffer,
    uniform_capacity_slots: usize,
    fb_a: wgpu::Buffer,
    fb_b: wgpu::Buffer,
    fb_c: wgpu::Buffer,
    fb_accum: wgpu::Buffer,
    fb_accum_bytes: u64,
    overlay_buf: wgpu::Buffer,
    overlay_capacity_bytes: usize,
    out_rgba8: wgpu::Buffer,
    readback_bufs: [wgpu::Buffer; 3],
    bind_group: wgpu::BindGroup,
    adapter_name: String,
    patch_cache: HashMap<u64, CachedPatch>,
    last_overlay_chunks: Vec<(u64, usize)>,
}

impl GpuRenderer {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        pollster::block_on(Self::new_async(width, height))
    }

    async fn new_async(width: u32, height: u32) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await
        {
            Ok(a) => a,
            Err(primary_err) => instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter: true,
                    ..Default::default()
                })
                .await
                .map_err(|e| format!("no suitable GPU adapter ({primary_err}; fallback: {e})"))?,
        };
        let adapter_name = adapter.get_info().name;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("kyne-gpu-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
            })
            .await
            .map_err(|e| format!("request_device failed: {e}"))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("kyne-compositor-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kyne-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(
                            std::mem::size_of::<GpuUniforms>() as u64,
                        ),
                    },
                    count: None,
                },
                storage_entry(1, false),
                storage_entry(2, false),
                storage_entry(3, true),
                storage_entry(4, false),
                storage_entry(5, false),
                storage_entry(6, false),
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kyne-pl"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("kyne-compute-pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        let uniform_capacity_slots = INITIAL_UNIFORM_SLOTS;
        let uniform_ring = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kyne-uniform-ring"),
            size: UNIFORM_SLOT_BYTES * uniform_capacity_slots as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let overlay_capacity_bytes =
            ((width.max(1) as usize) * (height.max(1) as usize) * 4 * 2).max(16 * 1024 * 1024);
        let (fb_a, fb_b, fb_c, fb_accum, overlay_buf, out_rgba8, readback_bufs, bind_group) =
            create_frame_resources(
                &device,
                &bind_group_layout,
                &uniform_ring,
                width,
                height,
                overlay_capacity_bytes,
            );

        Ok(Self {
            device,
            queue,
            pipeline,
            bind_group_layout,
            width,
            height,
            uniform_ring,
            uniform_capacity_slots,
            fb_a,
            fb_b,
            fb_c,
            fb_accum,
            fb_accum_bytes: 16,
            overlay_buf,
            overlay_capacity_bytes,
            out_rgba8,
            readback_bufs,
            bind_group,
            adapter_name,
            patch_cache: HashMap::new(),
            last_overlay_chunks: Vec::new(),
        })
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    pub fn ensure_size(&mut self, width: u32, height: u32) {
        if self.width == width && self.height == height {
            return;
        }
        let overlay_capacity_bytes =
            ((width.max(1) as usize) * (height.max(1) as usize) * 4 * 2).max(16 * 1024 * 1024);
        let (fb_a, fb_b, fb_c, fb_accum, overlay_buf, out_rgba8, readback_bufs, bind_group) =
            create_frame_resources(
                &self.device,
                &self.bind_group_layout,
                &self.uniform_ring,
                width,
                height,
                overlay_capacity_bytes,
            );
        self.width = width;
        self.height = height;
        self.fb_a = fb_a;
        self.fb_b = fb_b;
        self.fb_c = fb_c;
        self.fb_accum = fb_accum;
        self.fb_accum_bytes = 16;
        self.overlay_buf = overlay_buf;
        self.overlay_capacity_bytes = overlay_capacity_bytes;
        self.out_rgba8 = out_rgba8;
        self.readback_bufs = readback_bufs;
        self.bind_group = bind_group;
        self.patch_cache.clear();
        self.last_overlay_chunks.clear();
    }

    fn rebuild_bind_group(&mut self) {
        self.bind_group = build_bind_group(
            &self.device,
            &self.bind_group_layout,
            &self.uniform_ring,
            &self.fb_a,
            &self.fb_b,
            &self.overlay_buf,
            &self.out_rgba8,
            &self.fb_c,
            &self.fb_accum,
        );
    }

    /// Stream an entire sequence directly as GPU-packed BT.709 NV12 frames (`3.11 MB` at 1080p)
    /// using triple-buffered async GPU readback and caller-supplied recycled buffers (zero page faults!).
    pub fn render_frames_streaming_nv12_into<A, F>(
        &mut self,
        scene: &Scene,
        total_frames: u32,
        mut acquire_buf: A,
        mut on_frame: F,
    ) -> Result<(), String>
    where
        A: FnMut(usize) -> Vec<u8>,
        F: FnMut(Vec<u8>) -> Result<(), String>,
    {
        if total_frames == 0 {
            return Ok(());
        }
        self.ensure_size(scene.canvas.width, scene.canvas.height);
        let nv12_bytes = ((self.width as u64) * (self.height as u64) * 3) / 2;
        let nv12_len = nv12_bytes as usize;

        struct PendingReadback {
            slot: usize,
            sub: wgpu::SubmissionIndex,
            rx: std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
        }
        let mut queue_pending: VecDeque<PendingReadback> = VecDeque::with_capacity(3);

        for fi in 0..total_frames {
            // Drain oldest slot once 2 frames are already in flight so slot `(fi % 3)` is guaranteed unmapped
            if queue_pending.len() >= 2
                && let Some(prev) = queue_pending.pop_front()
            {
                let _ = self.device.poll(wgpu::PollType::Wait {
                    submission_index: Some(prev.sub),
                    timeout: None,
                });
                prev.rx
                    .recv()
                    .map_err(|e| format!("gpu map recv: {e}"))?
                    .map_err(|e| format!("gpu map err: {e}"))?;
                let mut buf = acquire_buf(nv12_len);
                buf.resize(nv12_len, 0);
                {
                    let view = self.readback_bufs[prev.slot]
                        .slice(0..nv12_bytes)
                        .get_mapped_range()
                        .map_err(|e| format!("gpu mapped range: {e}"))?;
                    buf.copy_from_slice(&view);
                }
                self.readback_bufs[prev.slot].unmap();
                on_frame(buf)?;
            }

            let slot = (fi as usize) % 3;
            let sub = self.submit_frame_to_slot(scene, fi, slot, true);
            let (tx, rx) = std::sync::mpsc::channel();
            self.readback_bufs[slot]
                .slice(0..nv12_bytes)
                .map_async(wgpu::MapMode::Read, move |res| {
                    let _ = tx.send(res);
                });
            queue_pending.push_back(PendingReadback { slot, sub, rx });
        }

        while let Some(last) = queue_pending.pop_front() {
            let _ = self.device.poll(wgpu::PollType::Wait {
                submission_index: Some(last.sub),
                timeout: None,
            });
            last.rx
                .recv()
                .map_err(|e| format!("gpu map recv: {e}"))?
                .map_err(|e| format!("gpu map err: {e}"))?;
            let mut buf = acquire_buf(nv12_len);
            buf.resize(nv12_len, 0);
            {
                let view = self.readback_bufs[last.slot]
                    .slice(0..nv12_bytes)
                    .get_mapped_range()
                    .map_err(|e| format!("gpu mapped range: {e}"))?;
                buf.copy_from_slice(&view);
            }
            self.readback_bufs[last.slot].unmap();
            on_frame(buf)?;
        }

        Ok(())
    }

    /// Stream an entire sequence directly as GPU-packed BT.709 NV12 frames.
    pub fn render_frames_streaming_nv12<F>(
        &mut self,
        scene: &Scene,
        total_frames: u32,
        on_frame: F,
    ) -> Result<(), String>
    where
        F: FnMut(Vec<u8>) -> Result<(), String>,
    {
        self.render_frames_streaming_nv12_into(scene, total_frames, |n| vec![0u8; n], on_frame)
    }

    /// Stream an entire sequence of frames using double-buffered async GPU readback.
    pub fn render_frames_streaming<F>(
        &mut self,
        scene: &Scene,
        total_frames: u32,
        mut on_frame: F,
    ) -> Result<(), String>
    where
        F: FnMut(Vec<u8>) -> Result<(), String>,
    {
        if total_frames == 0 {
            return Ok(());
        }
        self.ensure_size(scene.canvas.width, scene.canvas.height);

        struct PendingReadback {
            slot: usize,
            sub: wgpu::SubmissionIndex,
            rx: std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
        }
        let mut pending: Option<PendingReadback> = None;

        for fi in 0..total_frames {
            let slot = (fi as usize) & 1;
            let sub = self.submit_frame_to_slot(scene, fi, slot, false);

            let (tx, rx) = std::sync::mpsc::channel();
            self.readback_bufs[slot]
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |res| {
                    let _ = tx.send(res);
                });

            if let Some(prev) = pending.take() {
                let _ = self.device.poll(wgpu::PollType::Wait {
                    submission_index: Some(prev.sub),
                    timeout: None,
                });
                prev.rx
                    .recv()
                    .map_err(|e| format!("gpu map recv: {e}"))?
                    .map_err(|e| format!("gpu map err: {e}"))?;
                let bytes = {
                    let view = self.readback_bufs[prev.slot]
                        .slice(..)
                        .get_mapped_range()
                        .map_err(|e| format!("gpu mapped range: {e}"))?;
                    view.to_vec()
                };
                self.readback_bufs[prev.slot].unmap();
                on_frame(bytes)?;
            }

            pending = Some(PendingReadback { slot, sub, rx });
        }

        if let Some(last) = pending {
            let _ = self.device.poll(wgpu::PollType::Wait {
                submission_index: Some(last.sub),
                timeout: None,
            });
            last.rx
                .recv()
                .map_err(|e| format!("gpu map recv: {e}"))?
                .map_err(|e| format!("gpu map err: {e}"))?;
            let bytes = {
                let view = self.readback_bufs[last.slot]
                    .slice(..)
                    .get_mapped_range()
                    .map_err(|e| format!("gpu mapped range: {e}"))?;
                view.to_vec()
            };
            self.readback_bufs[last.slot].unmap();
            on_frame(bytes)?;
        }

        Ok(())
    }

    /// Render a single frame directly on GPU to packed sRGB RGBA8 bytes (`width * height * 4`).
    pub fn render_frame_rgba8(&mut self, scene: &Scene, frame_index: u32) -> Result<Vec<u8>, String> {
        self.ensure_size(scene.canvas.width, scene.canvas.height);
        self.submit_frame_to_slot(scene, frame_index, 0, false);

        let slice = self.readback_bufs[0].slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
        rx.recv()
            .map_err(|e| format!("gpu map recv: {e}"))?
            .map_err(|e| format!("gpu map err: {e}"))?;

        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("gpu mapped range: {e}"))?;
        let out = data.to_vec();
        drop(data);
        self.readback_bufs[0].unmap();
        Ok(out)
    }

    fn submit_frame_to_slot(
        &mut self,
        scene: &Scene,
        frame_index: u32,
        readback_slot: usize,
        pack_nv12: bool,
    ) -> wgpu::SubmissionIndex {
        let fps = scene.canvas.fps.max(1) as f32;
        let base_t = frame_index as f32 / fps;
        let samples = scene.canvas.effective_motion_samples();

        let mut passes: Vec<GpuUniforms> = Vec::with_capacity(32);
        let mut overlay_chunks: Vec<OverlayChunk> = Vec::with_capacity(16);
        let mut overlay_total_bytes: usize = 0;

        let eval_center = evaluate_scene_reactive(scene, base_t);
        let active_two_scene = active_two_scene_transition(scene, base_t);
        if let Some((tr, raw_p, t_a, t_b)) = active_two_scene {
            // True Two-Scene Cinema Transition: Scene A -> fb_accum, Scene B -> fb_c, blend -> fb_a
            self.record_subframe(
                scene,
                t_a,
                &mut passes,
                &mut overlay_chunks,
                &mut overlay_total_bytes,
            );
            passes.push(self.base_uniform(32)); // fb_a -> fb_accum
            self.record_subframe(
                scene,
                t_b,
                &mut passes,
                &mut overlay_chunks,
                &mut overlay_total_bytes,
            );
            passes.push(self.base_uniform(18)); // fb_a -> fb_c
            let kind_id = match tr.kind {
                TransitionKind::Dissolve => 0.0,
                TransitionKind::WipeLeft => 1.0,
                TransitionKind::WipeRight => 2.0,
                TransitionKind::WipeUp => 3.0,
                TransitionKind::SlideLeft => 4.0,
                TransitionKind::ZoomIn => 5.0,
                _ => 0.0,
            };
            let mut tu = self.base_uniform(33);
            tu.extra = [kind_id, raw_p, 0.0, 0.0];
            passes.push(tu);
        } else if samples == 1 {
            self.record_subframe(
                scene,
                base_t,
                &mut passes,
                &mut overlay_chunks,
                &mut overlay_total_bytes,
            );
        } else {
            passes.push(self.base_uniform(13));
            let shutter_dur = (scene.canvas.shutter_angle / 360.0) / fps;
            let weight = 1.0 / samples as f32;
            for s in 0..samples {
                let frac = (s as f32 + 0.5) / samples as f32 - 0.5;
                let t = (base_t + frac * shutter_dur).clamp(0.0, scene.canvas.duration);
                self.record_subframe(
                    scene,
                    t,
                    &mut passes,
                    &mut overlay_chunks,
                    &mut overlay_total_bytes,
                );
                let mut acc_u = self.base_uniform(6);
                acc_u.grade2[3] = weight;
                passes.push(acc_u);
            }
            passes.push(self.base_uniform(12));
        }

        // Active single-frame GPU burst transitions (ZoomBlur, Radial, Glitch)
        for tr in &scene.transitions {
            if !tr.kind.is_two_scene() && base_t >= tr.start && base_t <= tr.end {
                let dur = (tr.end - tr.start).max(1e-4);
                let prog = ((base_t - tr.start) / dur).clamp(0.0, 1.0);
                let kind_id = match tr.kind {
                    TransitionKind::ZoomBlur => 4.0,
                    TransitionKind::Radial => 5.0,
                    TransitionKind::Glitch => 6.0,
                    _ => 0.0,
                };
                if kind_id >= 1.0 {
                    passes.push(self.base_uniform(18));
                    let mut tu = self.base_uniform(17);
                    tu.extra = [kind_id, prog, 0.0, 0.0];
                    passes.push(tu);
                }
            }
        }

        // Quarter-Resolution GPU Anamorphic HDR Bloom
        let qw = self.width.div_ceil(4).max(1);
        let qh = self.height.div_ceil(4).max(1);
        if eval_center.grade.bloom_intensity > 1e-4 {
            let mut ext = self.base_uniform(23);
            ext.geom1[2] = eval_center.grade.bloom_threshold;
            ext.extra = [qw as f32, qh as f32, 0.0, 0.0];
            passes.push(ext);

            for radius in [5.0f32, 11.0f32] {
                let mut bh = self.base_uniform(24);
                bh.geom1[0] = radius;
                bh.geom1[1] = eval_center.grade.bloom_anamorphic.max(0.5);
                bh.extra = [qw as f32, qh as f32, 0.0, 0.0];
                passes.push(bh);

                let mut bv = self.base_uniform(25);
                bv.geom1[0] = radius;
                bv.extra = [qw as f32, qh as f32, 0.0, 0.0];
                passes.push(bv);
            }

            let mut comb = self.base_uniform(10);
            comb.geom1[3] = eval_center.grade.bloom_intensity;
            comb.extra = [qw as f32, qh as f32, 0.0, 0.0];
            passes.push(comb);
        }

        // Cinema Post-Processing + 3D LUT + Perceptual Grain + Dither + RGBA8 or GPU-Direct NV12 pack
        let mut pg = self.build_post_grade(&eval_center.grade, frame_index);
        if eval_center.grade.lut_strength > 1e-4
            && let Some(lut) = eval_center.grade.lut.as_deref().and_then(load_cached_lut)
        {
            let lut_base_u32 = (overlay_total_bytes / 4) as f32;
            overlay_total_bytes += lut.packed_u32_bytes.len();
            overlay_chunks.push(OverlayChunk {
                sig: lut.signature,
                bytes: OverlayBytes::Patch(Arc::clone(&lut.packed_u32_bytes)),
            });
            pg.geom0 = [
                lut_base_u32,
                lut.size as f32,
                eval_center.grade.lut_strength.clamp(0.0, 1.0),
                0.0,
            ];
            pg.inv0 = [lut.domain_min[0], lut.domain_min[1], lut.domain_min[2], 0.0];
            pg.inv1 = [lut.domain_max[0], lut.domain_max[1], lut.domain_max[2], 0.0];
        }
        if pack_nv12 {
            pg.extra[3] = 1.0;
            passes.push(pg);
            passes.push(self.base_uniform(27));
        } else {
            passes.push(pg);
        }

        // Grow ONLY overlay_buf, uniform_ring, or lazy fb_accum if needed — never touch in-flight readback_bufs!
        let mut need_rebind = false;
        if samples > 1 || active_two_scene.is_some() {
            let need_accum_bytes = (self.width.max(1) as u64) * (self.height.max(1) as u64) * 16;
            if self.fb_accum_bytes < need_accum_bytes {
                self.fb_accum = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("kyne-fb-accum"),
                    size: need_accum_bytes,
                    usage: wgpu::BufferUsages::STORAGE,
                    mapped_at_creation: false,
                });
                self.fb_accum_bytes = need_accum_bytes;
                need_rebind = true;
            }
        }
        if overlay_total_bytes > self.overlay_capacity_bytes {
            let new_cap = overlay_total_bytes.next_power_of_two();
            self.overlay_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("kyne_overlay_buf"),
                size: new_cap.max(4) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.overlay_capacity_bytes = new_cap;
            self.last_overlay_chunks.clear();
            need_rebind = true;
        }
        if passes.len() > self.uniform_capacity_slots {
            let new_slots = passes.len().next_power_of_two();
            self.uniform_ring = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("kyne-uniform-ring"),
                size: UNIFORM_SLOT_BYTES * new_slots as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.uniform_capacity_slots = new_slots;
            need_rebind = true;
        }
        if need_rebind {
            self.rebuild_bind_group();
        }

        // Prefix-preserving GPU overlay upload: skips CPU memcpy AND GPU upload for unchanged
        // leading Image/Sequence plates (e.g. 7.37 MB bary 3D frames across 15 subframes!).
        let mut match_idx = 0usize;
        let mut dirty_offset = 0usize;
        while match_idx < overlay_chunks.len() && match_idx < self.last_overlay_chunks.len() {
            let ch = &overlay_chunks[match_idx];
            let ch_len = ch.bytes.as_slice().len();
            if self.last_overlay_chunks[match_idx] == (ch.sig, ch_len) {
                dirty_offset += ch_len;
                match_idx += 1;
            } else {
                break;
            }
        }
        if match_idx < overlay_chunks.len() {
            let tail_len = overlay_total_bytes - dirty_offset;
            if tail_len > 0 {
                let mut tail = Vec::with_capacity(tail_len);
                for ch in &overlay_chunks[match_idx..] {
                    tail.extend_from_slice(ch.bytes.as_slice());
                }
                self.queue
                    .write_buffer(&self.overlay_buf, dirty_offset as u64, &tail);
            }
        }
        self.last_overlay_chunks.clear();
        for ch in &overlay_chunks {
            self.last_overlay_chunks
                .push((ch.sig, ch.bytes.as_slice().len()));
        }

        let pass_count = passes.len();
        let mut ring_bytes = vec![0u8; pass_count * UNIFORM_SLOT_BYTES as usize];
        for (i, u) in passes.iter().take(pass_count).enumerate() {
            let dst = i * UNIFORM_SLOT_BYTES as usize;
            let src = bytemuck::bytes_of(u);
            ring_bytes[dst..dst + src.len()].copy_from_slice(src);
        }
        self.queue.write_buffer(&self.uniform_ring, 0, &ring_bytes);

        let full_wg_x = self.width.div_ceil(16);
        let full_wg_y = self.height.div_ceil(16);
        let q_wg_x = qw.div_ceil(16);
        let q_wg_y = qh.div_ceil(16);
        let nv12_wg_x = (self.width / 4).div_ceil(16);
        let nv12_wg_y = (self.height / 2).div_ceil(16);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kyne-frame-enc"),
            });
        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("kyne-frame-passes"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.pipeline);
            for (i, u) in passes.iter().take(pass_count).enumerate() {
                let dyn_offset = (i as u32) * (UNIFORM_SLOT_BYTES as u32);
                cpass.set_bind_group(0, &self.bind_group, &[dyn_offset]);
                if matches!(u.mode, 1 | 2 | 5 | 21) {
                    let bw = (u.extra[2].ceil().max(0.0)) as u32;
                    let bh = (u.extra[3].ceil().max(0.0)) as u32;
                    if bw > 0 && bh > 0 {
                        cpass.dispatch_workgroups(bw.div_ceil(16), bh.div_ceil(16), 1);
                    }
                } else if (22..=25).contains(&u.mode) {
                    cpass.dispatch_workgroups(q_wg_x, q_wg_y, 1);
                } else if u.mode == 27 {
                    cpass.dispatch_workgroups(nv12_wg_x, nv12_wg_y, 1);
                } else {
                    cpass.dispatch_workgroups(full_wg_x, full_wg_y, 1);
                }
            }
        }

        let byte_size = if pack_nv12 {
            ((self.width as u64) * (self.height as u64) * 3) / 2
        } else {
            (self.width as u64) * (self.height as u64) * 4
        };
        encoder.copy_buffer_to_buffer(
            &self.out_rgba8,
            0,
            &self.readback_bufs[readback_slot],
            0,
            byte_size,
        );
        self.queue.submit(Some(encoder.finish()))
    }

    pub fn render_frame_rgb24(&mut self, scene: &Scene, frame_index: u32) -> Result<Vec<u8>, String> {
        let rgba = self.render_frame_rgba8(scene, frame_index)?;
        let mut rgb = Vec::with_capacity((self.width as usize) * (self.height as usize) * 3);
        for px in rgba.as_chunks::<4>().0 {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        }
        Ok(rgb)
    }

    pub fn render_frame_fb(&mut self, scene: &Scene, frame_index: u32) -> Result<FrameBuffer, String> {
        let rgba = self.render_frame_rgba8(scene, frame_index)?;
        Ok(FrameBuffer::from_rgba8_bytes(self.width, self.height, &rgba))
    }

    fn record_subframe(
        &mut self,
        scene: &Scene,
        t: f32,
        passes: &mut Vec<GpuUniforms>,
        overlay_chunks: &mut Vec<OverlayChunk>,
        overlay_total_bytes: &mut usize,
    ) {
        let eval = evaluate_scene_reactive(scene, t);

        // Background pass
        let mut bg_u = self.base_uniform(0);
        pack_fill(&scene.canvas.background, &mut bg_u);
        passes.push(bg_u);

        // Pre-rasterize multiple uncached CPU overlay layers (e.g. Showcase 02's 3 charts) in parallel!
        let mut pending_cpu: Vec<(usize, &EvaluatedLayer)> = Vec::new();
        for (idx, ev) in eval.layers.iter().enumerate() {
            if !ev.layer.is_visible_at(t, scene.canvas.duration) || ev.world_opacity <= 1e-4 {
                continue;
            }
            if needs_cpu_overlay_pass(&ev.layer) {
                let key = overlay_cache_key(ev, t);
                let hit = key.is_some_and(|k| self.patch_cache.contains_key(&k));
                if !hit {
                    pending_cpu.push((idx, ev));
                }
            }
        }

        let scene_audio = if eval
            .layers
            .iter()
            .any(|ev| matches!(ev.layer.kind, LayerKind::AudioViz { .. }))
        {
            Some(kyne_audio::mix_scene_audio_cached(scene))
        } else {
            None
        };

        let mut pre_rasterized: HashMap<usize, CachedPatch> = HashMap::new();
        if pending_cpu.len() >= 2 {
            let cw = self.width;
            let ch = self.height;
            let audio_ref = scene_audio.as_deref();
            let rendered: Vec<(usize, Option<CachedPatch>)> = std::thread::scope(|s| {
                let handles: Vec<_> = pending_cpu
                    .iter()
                    .map(|&(idx, ev)| {
                        s.spawn(move || {
                            let patch =
                                render_layer_tight_rgba8_with_audio(ev, cw, ch, t, audio_ref).map(
                                    |(ox, oy, w, h, rgba)| CachedPatch {
                                        ox,
                                        oy,
                                        w,
                                        h,
                                        rgba: Arc::new(rgba),
                                    },
                                );
                            (idx, patch)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().unwrap_or((0, None)))
                    .collect()
            });
            for (idx, maybe_patch) in rendered {
                if let Some(p) = maybe_patch {
                    if let Some(key) = overlay_cache_key(&eval.layers[idx], t) {
                        if self.patch_cache.len() > 256 {
                            self.patch_cache.clear();
                        }
                        self.patch_cache.insert(key, p.clone());
                    }
                    pre_rasterized.insert(idx, p);
                }
            }
        }

        // Collect matte source IDs referenced by visible layers (AE Track Matte semantics)
        let matte_ids: std::collections::HashSet<&str> = eval
            .layers
            .iter()
            .filter(|ev| ev.layer.is_visible_at(t, scene.canvas.duration) && ev.world_opacity > 1e-4)
            .filter_map(|ev| ev.layer.mask.as_deref())
            .collect();

        for (idx, ev) in eval.layers.iter().enumerate() {
            if !ev.layer.is_visible_at(t, scene.canvas.duration) || ev.world_opacity <= 1e-4 {
                continue;
            }
            if matte_ids.contains(ev.layer.id.as_str()) {
                continue;
            }
            if let Some(ref mask_id) = ev.layer.mask
                && let Some((midx, matte_ev)) = eval
                    .layers
                    .iter()
                    .enumerate()
                    .find(|(_, l)| l.layer.id == *mask_id)
            {
                // Step 0: save canvas fb_a -> fb_b & clear fb_a
                let mut u0 = self.base_uniform(30);
                u0.geom0[0] = 0.0;
                passes.push(u0);

                // Render matte layer into clean fb_a
                if matte_ev.layer.is_visible_at(t, scene.canvas.duration)
                    && matte_ev.world_opacity > 1e-4
                {
                    let mut m_clean = matte_ev.clone();
                    m_clean.layer.blend = BlendMode::Normal;
                    m_clean.layer.backdrop_blur = 0.0;
                    let m_pre = pre_rasterized.get(&midx).cloned();
                    self.record_layer(
                        &m_clean,
                        t,
                        passes,
                        overlay_chunks,
                        overlay_total_bytes,
                        m_pre,
                        scene_audio.as_deref(),
                    );
                }

                // Step 1: save matte fb_a -> fb_c & clear fb_a
                let mut u1 = self.base_uniform(30);
                u1.geom0[0] = 1.0;
                passes.push(u1);

                // Render fill layer into clean fb_a
                let mut f_clean = ev.clone();
                f_clean.layer.blend = BlendMode::Normal;
                f_clean.layer.backdrop_blur = 0.0;
                let f_pre = pre_rasterized.remove(&idx);
                self.record_layer(
                    &f_clean,
                    t,
                    passes,
                    overlay_chunks,
                    overlay_total_bytes,
                    f_pre,
                    scene_audio.as_deref(),
                );

                // Step 2: apply matte (or inverted matte) & blend onto saved fb_b -> fb_a
                let mut u2 = self.base_uniform(30);
                u2.blend = blend_to_u32(ev.layer.blend);
                u2.geom0[0] = 2.0;
                u2.geom0[1] = if ev.layer.invert_mask { 1.0 } else { 0.0 };
                passes.push(u2);
            } else if ev.layer.transform.rot_x_deg.abs() > 0.05
                || ev.layer.transform.rot_y_deg.abs() > 0.05
            {
                // 3-step Zero-VRAM 2.5D Perspective Homography (works on video, rect, text, chart, everything!)
                let mut u0 = self.base_uniform(30);
                u0.geom0[0] = 0.0; // save fb_a -> fb_b & clear fb_a
                passes.push(u0);

                let mut f_clean = ev.clone();
                f_clean.layer.blend = BlendMode::Normal;
                f_clean.layer.backdrop_blur = 0.0;
                let pre = pre_rasterized.remove(&idx);
                self.record_layer(
                    &f_clean,
                    t,
                    passes,
                    overlay_chunks,
                    overlay_total_bytes,
                    pre,
                    scene_audio.as_deref(),
                );

                let mut u1 = self.base_uniform(30);
                u1.geom0[0] = 1.0; // copy flat layer fb_a -> fb_c
                passes.push(u1);

                let mut u2 = self.base_uniform(31);
                u2.blend = blend_to_u32(ev.layer.blend);
                u2.geom0 = [
                    ev.world_transform.tx,
                    ev.world_transform.ty,
                    ev.layer.transform.rot_x_deg.to_radians(),
                    ev.layer.transform.rot_y_deg.to_radians(),
                ];
                u2.geom1[0] = ev.layer.transform.perspective.max(180.0);
                passes.push(u2);
            } else {
                let pre = pre_rasterized.remove(&idx);
                self.record_layer(
                    ev,
                    t,
                    passes,
                    overlay_chunks,
                    overlay_total_bytes,
                    pre,
                    scene_audio.as_deref(),
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record_layer(
        &mut self,
        ev: &EvaluatedLayer,
        t: f32,
        passes: &mut Vec<GpuUniforms>,
        overlay_chunks: &mut Vec<OverlayChunk>,
        overlay_total_bytes: &mut usize,
        pre_patch: Option<CachedPatch>,
        scene_audio: Option<&kyne_audio::AudioBuffer>,
    ) {
        let layer = &ev.layer;
        let xform = ev.world_transform;
        let opacity = ev.world_opacity;
        let blend_id = blend_to_u32(layer.blend);

        match &layer.kind {
            LayerKind::Group | LayerKind::Stack { .. } => {}
            LayerKind::Rect {
                w,
                h,
                radius,
                fill,
                stroke,
            } if layer.blur <= 0.5 => {
                let Some(inv) = xform.inverse() else { return };
                let hw = *w * 0.5;
                let hh = *h * 0.5;
                let r = radius.clamp(0.0, hw.min(hh));
                let px_scale = xform.approx_scale();
                let sw_px = stroke.map_or(0.0, |s| s.width * px_scale);

                if layer.backdrop_blur > 0.5
                    && let Some(glass_box) =
                        scissor_for_rect(xform, hw, hh, 0.0, None, self.width, self.height)
                {
                    // Quarter-res frosted glass backdrop blur (64x faster + silkier VisionOS frost!)
                    let qw = self.width.div_ceil(4).max(1) as f32;
                    let qh = self.height.div_ceil(4).max(1) as f32;
                    let qr = (layer.backdrop_blur * 0.30).clamp(1.5, 16.0);
                    let mut ds = self.base_uniform(22);
                    ds.extra = [qw, qh, 0.0, 0.0];
                    passes.push(ds);
                    let mut bh = self.base_uniform(24);
                    bh.geom1[0] = qr;
                    bh.geom1[1] = 1.0;
                    bh.extra = [qw, qh, 1.0, 0.0]; // fb_c -> fb_b
                    passes.push(bh);
                    let mut bv = self.base_uniform(25);
                    bv.geom1[0] = qr;
                    bv.extra = [qw, qh, 1.0, 0.0]; // fb_b -> fb_c
                    passes.push(bv);
                    let mut mix_u = self.base_uniform(21);
                    pack_inv(&inv, px_scale, opacity, &mut mix_u);
                    mix_u.geom0 = [hw, hh, r, 0.0];
                    mix_u.extra = glass_box;
                    passes.push(mix_u);
                }

                let Some(rect_box) =
                    scissor_for_rect(xform, hw, hh, sw_px, layer.shadow, self.width, self.height)
                else {
                    return;
                };
                let mut u = self.base_uniform(1);
                u.blend = blend_id;
                pack_inv(&inv, px_scale, opacity, &mut u);
                u.geom0 = [hw, hh, r, sw_px];
                u.extra = rect_box;
                pack_fill(fill, &mut u);
                if let Some(st) = stroke {
                    u.fill_meta[3] = 1.0;
                    let c = st.color.to_linear();
                    u.stroke_col = [c.r, c.g, c.b, c.a];
                }
                if let Some(sh) = layer.shadow {
                    u.geom1 = [sh.dx, sh.dy, sh.blur.max(1.0), 1.0];
                    let c = sh.color.to_linear();
                    u.shadow_col = [c.r, c.g, c.b, c.a];
                }
                passes.push(u);
            }
            LayerKind::Circle {
                radius,
                fill,
                stroke,
                arc_start_deg,
                arc_sweep_deg,
            } if layer.blur <= 0.5 => {
                let Some(inv) = xform.inverse() else { return };
                let px_scale = xform.approx_scale();
                if (*arc_sweep_deg - 360.0).abs() < 0.01 {
                    let sw_px = stroke.map_or(0.0, |s| s.width * px_scale);
                    let Some(cbox) = scissor_for_rect(
                        xform,
                        *radius,
                        *radius,
                        sw_px,
                        layer.shadow,
                        self.width,
                        self.height,
                    ) else {
                        return;
                    };
                    let mut u = self.base_uniform(1);
                    u.blend = blend_id;
                    pack_inv(&inv, px_scale, opacity, &mut u);
                    u.geom0 = [*radius, *radius, *radius, sw_px];
                    u.extra = cbox;
                    pack_fill(fill, &mut u);
                    if let Some(st) = stroke {
                        u.fill_meta[3] = 1.0;
                        let c = st.color.to_linear();
                        u.stroke_col = [c.r, c.g, c.b, c.a];
                    }
                    if let Some(sh) = layer.shadow {
                        u.geom1 = [sh.dx, sh.dy, sh.blur.max(1.0), 1.0];
                        let c = sh.color.to_linear();
                        u.shadow_col = [c.r, c.g, c.b, c.a];
                    }
                    passes.push(u);
                } else {
                    let sw = stroke.map_or((*radius * 0.18).max(4.0), |s| s.width);
                    let Some(rbox) = scissor_for_rect(
                        xform,
                        *radius + sw * 0.5,
                        *radius + sw * 0.5,
                        0.0,
                        None,
                        self.width,
                        self.height,
                    ) else {
                        return;
                    };
                    let mut u = self.base_uniform(2);
                    u.blend = blend_id;
                    pack_inv(&inv, px_scale, opacity, &mut u);
                    u.geom0 = [
                        *radius,
                        arc_start_deg.to_radians(),
                        arc_sweep_deg.clamp(-360.0, 360.0).to_radians(),
                        sw,
                    ];
                    u.extra = rbox;
                    pack_fill(fill, &mut u);
                    if let Some(st) = stroke {
                        u.fill_meta[3] = 1.0;
                        let c = st.color.to_linear();
                        u.stroke_col = [c.r, c.g, c.b, c.a];
                    }
                    passes.push(u);
                }
            }
            LayerKind::Line { x2, y2, stroke } if layer.blur <= 0.5 => {
                let (sx1, sy1) = xform.transform_point(0.0, 0.0);
                let (sx2, sy2) =
                    xform.transform_point(*x2 - layer.transform.x, *y2 - layer.transform.y);
                let mut u = self.base_uniform(3);
                u.blend = blend_id;
                u.inv1[3] = opacity;
                u.geom0 = [sx1, sy1, sx2, sy2];
                u.geom1[0] = stroke.width;
                let c = stroke.color.to_linear();
                u.stroke_col = [c.r, c.g, c.b, c.a];
                passes.push(u);
            }
            LayerKind::Particles { w, h, config } => {
                let Some(inv) = xform.inverse() else { return };
                let count = config.count.min(256) as usize;
                let seed = (config.seed % 10_000) as f32;
                let pw = *w;
                let ph = *h;
                let hw = pw * 0.5;
                let hh = ph * 0.5;
                let mut table = Vec::with_capacity(count * 16);
                for i in 0..count {
                    let fi = i as f32;
                    let u0 = gpu_hash21(fi * 1.13 + seed, 17.3);
                    let v0 = gpu_hash21(fi * 2.41 + seed, 53.7);
                    let rf = gpu_hash21(fi * 3.77 + seed, 91.1);
                    let ph_ang = gpu_hash21(fi * 5.19 + seed, 11.9) * std::f32::consts::TAU;
                    let spd = 0.4 + gpu_hash21(fi * 7.03 + seed, 29.3) * 1.2;
                    let rad = config.min_radius + (config.max_radius - config.min_radius) * rf;
                    let raw_y = v0 * ph - t * config.speed * spd;
                    let dy_pos = raw_y - (raw_y / ph.max(1.0)).floor() * ph - hh;
                    let dx_pos = u0 * pw - hw + (t * 0.8 + ph_ang).sin() * (12.0 + rad * 1.5);
                    let pulse = (0.55 + 0.45 * (t * 1.6 + ph_ang).sin()) * opacity;
                    let inv_r = 1.0 / rad.max(0.5);
                    table.extend_from_slice(&dx_pos.to_le_bytes());
                    table.extend_from_slice(&dy_pos.to_le_bytes());
                    table.extend_from_slice(&inv_r.to_le_bytes());
                    table.extend_from_slice(&pulse.to_le_bytes());
                }
                let base_off = (*overlay_total_bytes / 4) as f32;
                let mut sh = std::collections::hash_map::DefaultHasher::new();
                14u8.hash(&mut sh);
                ev.layer.id.hash(&mut sh);
                t.to_bits().hash(&mut sh);
                opacity.to_bits().hash(&mut sh);
                *overlay_total_bytes += table.len();
                overlay_chunks.push(OverlayChunk {
                    sig: sh.finish(),
                    bytes: OverlayBytes::Raw(table),
                });
                let mut u = self.base_uniform(4);
                u.blend = blend_id;
                pack_inv(&inv, xform.approx_scale(), opacity, &mut u);
                u.geom0 = [pw, ph, count as f32, base_off];
                let c = config.color.to_linear();
                u.stroke_col = [c.r, c.g, c.b, c.a];
                passes.push(u);
            }
            LayerKind::Grid {
                style,
                w,
                h,
                spacing,
                thickness,
                color,
                fade,
                scroll_x,
                scroll_y,
            } => {
                let Some(inv) = xform.inverse() else { return };
                let style_id = match style {
                    GridStyle::Dots => 0.0,
                    GridStyle::Lines => 1.0,
                    GridStyle::Perspective => 2.0,
                };
                let mut u = self.base_uniform(28);
                u.blend = blend_id;
                pack_inv(&inv, xform.approx_scale(), opacity, &mut u);
                u.geom0 = [*w * 0.5, *h * 0.5, *spacing, *thickness];
                u.geom1 = [style_id, *fade, *scroll_x, *scroll_y];
                u.extra = [t, 0.0, 0.0, 0.0];
                let c = color.to_linear();
                u.stroke_col = [c.r, c.g, c.b, c.a];
                passes.push(u);
            }
            LayerKind::MeshGradient {
                w,
                h,
                colors,
                speed,
                scale,
                seed,
            } => {
                let Some(inv) = xform.inverse() else { return };
                let mut u = self.base_uniform(29);
                u.blend = blend_id;
                pack_inv(&inv, xform.approx_scale(), opacity, &mut u);
                u.geom0 = [*w * 0.5, *h * 0.5, *speed, *scale];
                u.geom1 = [*seed, t, 0.0, 0.0];
                u.stop0 = colors[0].to_linear_straight();
                u.stop1 = colors[1].to_linear_straight();
                u.stop2 = colors[2].to_linear_straight();
                u.stop3 = colors[3].to_linear_straight();
                passes.push(u);
            }
            LayerKind::Image {
                src,
                w,
                h,
                radius,
                fit,
            } if layer.blur <= 0.5 && layer.shadow.is_none() => {
                if let Some(img) = load_cached_image_rgba8(src)
                    && let Some(inv) = xform.inverse()
                {
                    let base0 = (*overlay_total_bytes / 4) as f32;
                    let mut sh = std::collections::hash_map::DefaultHasher::new();
                    11u8.hash(&mut sh);
                    src.hash(&mut sh);
                    let sig = sh.finish();
                    *overlay_total_bytes += img.rgba.len();
                    let img_w = img.width;
                    let img_h = img.height;
                    overlay_chunks.push(OverlayChunk {
                        sig,
                        bytes: OverlayBytes::Image(img),
                    });
                    let (u_scale, v_scale) = compute_fit_uv_scale(img_w, img_h, *w, *h, *fit);
                    let mut u = self.base_uniform(26);
                    u.blend = blend_id;
                    pack_inv(&inv, xform.approx_scale(), opacity, &mut u);
                    u.geom0 = [*w * 0.5, *h * 0.5, radius.clamp(0.0, (*w * 0.5).min(*h * 0.5)), 0.0];
                    u.geom1 = [u_scale, v_scale, base0, 0.0];
                    u.extra = [img_w as f32, img_h as f32, 0.0, 0.0];
                    passes.push(u);
                }
            }
            LayerKind::Sequence {
                dir,
                pattern,
                fps,
                loop_seq,
                speed,
                w,
                h,
                radius,
                fit,
            } if layer.blur <= 0.5 && layer.shadow.is_none() => {
                let frames = list_sequence_frames(dir, pattern.as_deref());
                if !frames.is_empty()
                    && let Some(inv) = xform.inverse()
                {
                    let local_t = (t - layer.start).max(0.0) * speed.max(0.01);
                    let exact_pos = local_t * fps.max(1.0);
                    let base_idx = exact_pos.floor() as usize;
                    let frac = exact_pos - exact_pos.floor();
                    let n = frames.len();
                    let idx0 = if *loop_seq { base_idx % n } else { base_idx.min(n - 1) };
                    let idx1 = if *loop_seq {
                        (base_idx + 1) % n
                    } else {
                        (base_idx + 1).min(n - 1)
                    };
                    if let Some(p0) = frames[idx0].to_str()
                        && let Some(img0) = load_cached_image_rgba8(p0)
                    {
                        let base0 = (*overlay_total_bytes / 4) as f32;
                        let mut sh0 = std::collections::hash_map::DefaultHasher::new();
                        12u8.hash(&mut sh0);
                        p0.hash(&mut sh0);
                        let sig0 = sh0.finish();
                        *overlay_total_bytes += img0.rgba.len();
                        let img0_w = img0.width;
                        let img0_h = img0.height;
                        overlay_chunks.push(OverlayChunk {
                            sig: sig0,
                            bytes: OverlayBytes::Image(img0),
                        });
                        let mut base1 = 0.0f32;
                        let mut has_b1 = 0.0f32;
                        let mut mix_f = 0.0f32;
                        if idx0 != idx1
                            && frac > 0.03
                            && frac < 0.97
                            && let Some(p1) = frames[idx1].to_str()
                            && let Some(img1) = load_cached_image_rgba8(p1)
                            && img1.width == img0_w
                            && img1.height == img0_h
                        {
                            base1 = (*overlay_total_bytes / 4) as f32;
                            let mut sh1 = std::collections::hash_map::DefaultHasher::new();
                            12u8.hash(&mut sh1);
                            p1.hash(&mut sh1);
                            let sig1 = sh1.finish();
                            *overlay_total_bytes += img1.rgba.len();
                            overlay_chunks.push(OverlayChunk {
                                sig: sig1,
                                bytes: OverlayBytes::Image(img1),
                            });
                            has_b1 = 1.0;
                            mix_f = frac;
                        }
                        let (u_scale, v_scale) =
                            compute_fit_uv_scale(img0_w, img0_h, *w, *h, *fit);
                        let mut u = self.base_uniform(26);
                        u.blend = blend_id;
                        pack_inv(&inv, xform.approx_scale(), opacity, &mut u);
                        u.geom0 = [
                            *w * 0.5,
                            *h * 0.5,
                            radius.clamp(0.0, (*w * 0.5).min(*h * 0.5)),
                            mix_f,
                        ];
                        u.geom1 = [u_scale, v_scale, base0, base1];
                        u.extra = [img0_w as f32, img0_h as f32, has_b1, 0.0];
                        passes.push(u);
                    }
                }
            }
            LayerKind::Video {
                src,
                trim_start,
                trim_end,
                speed,
                loop_video,
                w,
                h,
                radius,
                fit,
            } if layer.blur <= 0.5 && layer.shadow.is_none() => {
                if let Some((img, frame_id)) = load_video_frame_rgba8(
                    src,
                    t,
                    layer.start,
                    *trim_start,
                    *trim_end,
                    *speed,
                    *loop_video,
                ) && let Some(inv) = xform.inverse()
                {
                    let base0 = (*overlay_total_bytes / 4) as f32;
                    let mut sh = std::collections::hash_map::DefaultHasher::new();
                    15u8.hash(&mut sh);
                    src.hash(&mut sh);
                    frame_id.hash(&mut sh);
                    let sig = sh.finish();
                    *overlay_total_bytes += img.rgba.len();
                    let img_w = img.width;
                    let img_h = img.height;
                    overlay_chunks.push(OverlayChunk {
                        sig,
                        bytes: OverlayBytes::Image(img),
                    });
                    let (u_scale, v_scale) = compute_fit_uv_scale(img_w, img_h, *w, *h, *fit);
                    let mut u = self.base_uniform(26);
                    u.blend = blend_id;
                    pack_inv(&inv, xform.approx_scale(), opacity, &mut u);
                    u.geom0 = [
                        *w * 0.5,
                        *h * 0.5,
                        radius.clamp(0.0, (*w * 0.5).min(*h * 0.5)),
                        0.0,
                    ];
                    u.geom1 = [u_scale, v_scale, base0, 0.0];
                    u.extra = [img_w as f32, img_h as f32, 0.0, 0.0];
                    passes.push(u);
                }
            }
            _ => {
                // Tight-bbox cached overlay rasterization (40x smaller than full 1080p!)
                let cache_key = overlay_cache_key(ev, t);
                let patch = if let Some(p) = pre_patch {
                    Some(p)
                } else if let Some(key) = cache_key
                    && let Some(hit) = self.patch_cache.get(&key)
                {
                    Some(hit.clone())
                } else if let Some((ox, oy, w, h, rgba)) =
                    render_layer_tight_rgba8_with_audio(ev, self.width, self.height, t, scene_audio)
                {
                    let p = CachedPatch {
                        ox,
                        oy,
                        w,
                        h,
                        rgba: Arc::new(rgba),
                    };
                    if let Some(key) = cache_key {
                        if self.patch_cache.len() > 256 {
                            self.patch_cache.clear();
                        }
                        self.patch_cache.insert(key, p.clone());
                    }
                    Some(p)
                } else {
                    None
                };

                if let Some(p) = patch {
                    let base_u32_offset = (*overlay_total_bytes / 4) as f32;
                    let sig = if let Some(k) = cache_key {
                        k
                    } else {
                        // Force fresh signature for continuously-animating chart layers
                        let mut ch_h = std::collections::hash_map::DefaultHasher::new();
                        ev.layer.id.hash(&mut ch_h);
                        t.to_bits().hash(&mut ch_h);
                        ch_h.finish()
                    };
                    *overlay_total_bytes += p.rgba.len();
                    overlay_chunks.push(OverlayChunk {
                        sig,
                        bytes: OverlayBytes::Patch(p.rgba),
                    });
                    let mut u = self.base_uniform(5);
                    u.blend = blend_id;
                    u.inv1[3] = 1.0;
                    u.geom0[0] = base_u32_offset;
                    u.extra = [p.ox as f32, p.oy as f32, p.w as f32, p.h as f32];
                    passes.push(u);
                }
            }
        }
    }

    fn build_post_grade(&self, g: &GradeConfig, frame_index: u32) -> GpuUniforms {
        let mut u = self.base_uniform(11);
        let tm = match g.tone_map {
            ToneMap::None => 0.0,
            ToneMap::Aces => 1.0,
            ToneMap::Agx => 2.0,
        };
        u.grade0 = [tm, g.exposure, g.contrast, g.saturation];
        u.grade1 = [g.temperature, g.tint, g.vignette, g.grain];
        u.grade2 = [
            g.chromatic_aberration,
            g.letterbox,
            frame_index as f32 + 1.0,
            1.0,
        ];
        u
    }

    fn base_uniform(&self, mode: u32) -> GpuUniforms {
        GpuUniforms {
            width: self.width,
            height: self.height,
            mode,
            ..Default::default()
        }
    }
}

fn overlay_cache_key(ev: &EvaluatedLayer, t: f32) -> Option<u64> {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    ev.layer.id.hash(&mut h);
    ev.world_transform.a.to_bits().hash(&mut h);
    ev.world_transform.b.to_bits().hash(&mut h);
    ev.world_transform.c.to_bits().hash(&mut h);
    ev.world_transform.d.to_bits().hash(&mut h);
    ev.world_transform.tx.to_bits().hash(&mut h);
    ev.world_transform.ty.to_bits().hash(&mut h);
    ev.world_opacity.to_bits().hash(&mut h);
    ev.layer.blur.to_bits().hash(&mut h);
    match &ev.layer.kind {
        LayerKind::Text {
            content,
            size,
            weight,
            reveal,
            stagger,
            karaoke,
            active_pill,
            glow,
            ..
        } => {
            1u8.hash(&mut h);
            content.hash(&mut h);
            size.to_bits().hash(&mut h);
            weight.hash(&mut h);
            reveal.to_bits().hash(&mut h);
            (*stagger as u8).hash(&mut h);
            karaoke.to_bits().hash(&mut h);
            active_pill.map(|c| [c.r, c.g, c.b, c.a]).hash(&mut h);
            glow.is_some().hash(&mut h);
            Some(h.finish())
        }
        LayerKind::Svg {
            source,
            w,
            h: hh,
            trim_start,
            trim_end,
            tip_glow,
            morph_to,
            morph,
            ..
        } => {
            2u8.hash(&mut h);
            source.hash(&mut h);
            w.to_bits().hash(&mut h);
            hh.to_bits().hash(&mut h);
            trim_start.to_bits().hash(&mut h);
            trim_end.to_bits().hash(&mut h);
            tip_glow.hash(&mut h);
            morph_to.hash(&mut h);
            morph.to_bits().hash(&mut h);
            Some(h.finish())
        }
        LayerKind::Lottie {
            src,
            w,
            h: hh,
            loop_anim,
            speed,
        } => {
            5u8.hash(&mut h);
            src.hash(&mut h);
            w.to_bits().hash(&mut h);
            hh.to_bits().hash(&mut h);
            loop_anim.hash(&mut h);
            let local_t = (t - ev.layer.start).max(0.0) * speed.max(0.05);
            let q = (local_t * 60.0).round() as u32;
            q.hash(&mut h);
            Some(h.finish())
        }
        LayerKind::CodeBlock {
            code,
            lang,
            title,
            w,
            h: hh,
            size,
            radius,
            type_progress,
            cursor,
            line_numbers,
            chrome,
            focus_lines,
            diff,
            diff_lines,
            ..
        } => {
            6u8.hash(&mut h);
            code.hash(&mut h);
            lang.hash(&mut h);
            title.hash(&mut h);
            w.to_bits().hash(&mut h);
            hh.to_bits().hash(&mut h);
            size.to_bits().hash(&mut h);
            radius.to_bits().hash(&mut h);
            let qp = (type_progress.clamp(0.0, 1.0) * 1000.0).round() as u32;
            qp.hash(&mut h);
            cursor.hash(&mut h);
            let actively_typing = *type_progress > 0.001 && *type_progress < 0.999;
            let blink_on = *cursor && (actively_typing || ((t * 2.0).floor() as i32) % 2 == 0);
            blink_on.hash(&mut h);
            line_numbers.hash(&mut h);
            chrome.hash(&mut h);
            focus_lines.hash(&mut h);
            diff.hash(&mut h);
            diff_lines.hash(&mut h);
            Some(h.finish())
        }
        LayerKind::Image { src, w, h: hh, .. } => {
            3u8.hash(&mut h);
            src.hash(&mut h);
            w.to_bits().hash(&mut h);
            hh.to_bits().hash(&mut h);
            Some(h.finish())
        }
        LayerKind::Sequence {
            dir,
            fps,
            speed,
            loop_seq,
            ..
        } => {
            4u8.hash(&mut h);
            dir.hash(&mut h);
            let local_t = (t - ev.layer.start).max(0.0) * speed.max(0.01);
            // Quantize sub-frame interpolation phase to 1/8th steps for smooth 30->60fps caching
            let q = (local_t * fps.max(1.0) * 8.0).round() as u32;
            q.hash(&mut h);
            loop_seq.hash(&mut h);
            Some(h.finish())
        }
        LayerKind::Chart { .. } => None, // charts animate continuously every frame
        _ => None,
    }
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_bind_group(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    uniform_ring: &wgpu::Buffer,
    fb_a: &wgpu::Buffer,
    fb_b: &wgpu::Buffer,
    overlay_buf: &wgpu::Buffer,
    out_rgba8: &wgpu::Buffer,
    fb_c: &wgpu::Buffer,
    fb_accum: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("kyne-bg"),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: uniform_ring,
                    offset: 0,
                    size: wgpu::BufferSize::new(std::mem::size_of::<GpuUniforms>() as u64),
                }),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: fb_a.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: fb_b.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: overlay_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: out_rgba8.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: fb_c.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: fb_accum.as_entire_binding(),
            },
        ],
    })
}

#[allow(clippy::type_complexity)]
fn create_frame_resources(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    uniform_ring: &wgpu::Buffer,
    width: u32,
    height: u32,
    overlay_capacity_bytes: usize,
) -> (
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::Buffer,
    [wgpu::Buffer; 3],
    wgpu::BindGroup,
) {
    let px = (width.max(1) as u64) * (height.max(1) as u64);
    let hdr_bytes = px * 16;
    let rgba8_bytes = px * 4;

    let fb_a = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kyne-fb-a"),
        size: hdr_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let fb_b = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kyne-fb-b"),
        size: hdr_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let fb_c = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kyne-fb-c"),
        size: hdr_bytes,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    // Tiny 16-byte placeholder; lazily allocated to full hdr_bytes ONLY when shutter > 0!
    let fb_accum = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kyne-fb-accum-stub"),
        size: 16,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let overlay_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kyne-overlay"),
        size: overlay_capacity_bytes as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let out_rgba8 = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kyne-out-rgba8"),
        size: rgba8_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback_bufs = [
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kyne-readback-0"),
            size: rgba8_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        }),
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kyne-readback-1"),
            size: rgba8_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        }),
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kyne-readback-2"),
            size: rgba8_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        }),
    ];

    let bind_group = build_bind_group(
        device,
        bgl,
        uniform_ring,
        &fb_a,
        &fb_b,
        &overlay_buf,
        &out_rgba8,
        &fb_c,
        &fb_accum,
    );

    (
        fb_a,
        fb_b,
        fb_c,
        fb_accum,
        overlay_buf,
        out_rgba8,
        readback_bufs,
        bind_group,
    )
}

#[inline]
fn gpu_hash21(x: f32, y: f32) -> f32 {
    let mut px = (x * 123.34).fract();
    let mut py = (y * 456.21).fract();
    if px < 0.0 {
        px += 1.0;
    }
    if py < 0.0 {
        py += 1.0;
    }
    let d = px * (py + 45.32) + py * (px + 45.32);
    px += d;
    py += d;
    let r = (px * py).fract();
    if r < 0.0 { r + 1.0 } else { r }
}

fn needs_cpu_overlay_pass(layer: &kyne_core::Layer) -> bool {
    match &layer.kind {
        LayerKind::Group
        | LayerKind::Stack { .. }
        | LayerKind::Particles { .. }
        | LayerKind::Grid { .. }
        | LayerKind::MeshGradient { .. } => false,
        LayerKind::Rect { .. } | LayerKind::Circle { .. } | LayerKind::Line { .. } => {
            layer.blur > 0.5
        }
        LayerKind::Image { .. } | LayerKind::Sequence { .. } | LayerKind::Video { .. } => {
            layer.blur > 0.5 || layer.shadow.is_some()
        }
        LayerKind::Text { .. }
        | LayerKind::Svg { .. }
        | LayerKind::Lottie { .. }
        | LayerKind::CodeBlock { .. }
        | LayerKind::Chart { .. }
        | LayerKind::AudioViz { .. } => true,
    }
}

fn scissor_for_rect(
    xform: Affine2D,
    hw: f32,
    hh: f32,
    stroke_w_px: f32,
    shadow: Option<Shadow>,
    canvas_w: u32,
    canvas_h: u32,
) -> Option<[f32; 4]> {
    let pad_shape = stroke_w_px * 0.5 + 3.0;
    let (mut x0, mut y0, mut x1, mut y1) = xform.transform_aabb(-hw, -hh, hw, hh);
    x0 -= pad_shape;
    y0 -= pad_shape;
    x1 += pad_shape;
    y1 += pad_shape;
    if let Some(sh) = shadow {
        let sh_pad = sh.blur.max(1.0) * 2.5 + 4.0;
        let (sx0, sy0, sx1, sy1) = xform.transform_aabb(-hw, -hh, hw, hh);
        x0 = x0.min(sx0 + sh.dx - sh_pad);
        y0 = y0.min(sy0 + sh.dy - sh_pad);
        x1 = x1.max(sx1 + sh.dx + sh_pad);
        y1 = y1.max(sy1 + sh.dy + sh_pad);
    }
    let ix0 = (x0.floor() as i32).max(0);
    let iy0 = (y0.floor() as i32).max(0);
    let ix1 = (x1.ceil() as i32).min(canvas_w as i32);
    let iy1 = (y1.ceil() as i32).min(canvas_h as i32);
    if ix1 <= ix0 || iy1 <= iy0 {
        None
    } else {
        Some([ix0 as f32, iy0 as f32, (ix1 - ix0) as f32, (iy1 - iy0) as f32])
    }
}

fn compute_fit_uv_scale(
    img_w: u32,
    img_h: u32,
    box_w: f32,
    box_h: f32,
    fit: FitMode,
) -> (f32, f32) {
    let img_aspect = img_w.max(1) as f32 / img_h.max(1) as f32;
    let box_aspect = box_w.max(1.0) / box_h.max(1.0);
    match fit {
        FitMode::Stretch => (1.0, 1.0),
        FitMode::Cover => {
            if img_aspect > box_aspect {
                (box_aspect / img_aspect, 1.0)
            } else {
                (1.0, img_aspect / box_aspect)
            }
        }
        FitMode::Contain => {
            if img_aspect > box_aspect {
                (1.0, img_aspect / box_aspect)
            } else {
                (box_aspect / img_aspect, 1.0)
            }
        }
    }
}

fn pack_inv(inv: &Affine2D, px_scale: f32, opacity: f32, u: &mut GpuUniforms) {
    u.inv0 = [inv.a, inv.b, inv.c, inv.d];
    u.inv1 = [inv.tx, inv.ty, px_scale, opacity];
}

fn pack_fill(fill: &Fill, u: &mut GpuUniforms) {
    match fill {
        Fill::Solid { color } => {
            u.fill_meta = [0.0, 0.0, 1.0, u.fill_meta[3]];
            u.stop0 = color.to_linear_straight();
        }
        Fill::LinearGradient { angle_deg, stops } => {
            u.fill_meta = [
                1.0,
                angle_deg.to_radians(),
                stops.len().min(4) as f32,
                u.fill_meta[3],
            ];
            pack_stops(stops, u);
        }
        Fill::RadialGradient { stops } => {
            u.fill_meta = [2.0, 0.0, stops.len().min(4) as f32, u.fill_meta[3]];
            pack_stops(stops, u);
        }
    }
}

fn pack_stops(stops: &[kyne_core::GradientStop], u: &mut GpuUniforms) {
    let mut pos = [1.0f32; 4];
    let mut cols = [[0.0f32; 4]; 4];
    for (i, s) in stops.iter().take(4).enumerate() {
        pos[i] = s.offset;
        cols[i] = s.color.to_linear_straight();
    }
    u.stop_pos = pos;
    u.stop0 = cols[0];
    u.stop1 = cols[1];
    u.stop2 = cols[2];
    u.stop3 = cols[3];
}

fn blend_to_u32(b: BlendMode) -> u32 {
    match b {
        BlendMode::Normal => 0,
        BlendMode::Add => 1,
        BlendMode::Screen => 2,
        BlendMode::Multiply => 3,
        BlendMode::Overlay => 4,
        BlendMode::SoftLight => 5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kyne_core::parse_scene;

    fn try_gpu_for_test(w: u32, h: u32) -> Option<GpuRenderer> {
        #[cfg(target_os = "macos")]
        {
            Some(GpuRenderer::new(w, h).expect("Metal GPU available on macOS"))
        }
        #[cfg(not(target_os = "macos"))]
        {
            match GpuRenderer::new(w, h) {
                Ok(gpu) => Some(gpu),
                Err(e) => {
                    eprintln!("skipping GPU assertion on headless runner without adapter: {e}");
                    None
                }
            }
        }
    }

    #[test]
    fn gpu_renders_1080p_scene_with_bloom_and_aces() {
        let scene = parse_scene(
            r#"
            canvas 640x360 @60 dur=1.0
            preset apple-dark
            particles dust w=640 h=360 count=32 color=#93C5FDAA
            circle glow x=320 y=180 r=110 fill=radial(#6366F1,#06080E00) blend=screen
            rect card x=320 y=180 w=380 h=180 r=24 fill=#111827CC stroke=#FFFFFF33:1.5 backdrop_blur=16 shadow=0:12:32:#000000AA
            text h1 "GPU Metal 极速" x=320 y=180 size=42 weight=700 fill=#FFFFFF
            "#,
        )
        .unwrap();
        let Some(mut gpu) = try_gpu_for_test(640, 360) else {
            return;
        };
        let rgba = gpu.render_frame_rgba8(&scene, 0).unwrap();
        assert_eq!(rgba.len(), 640 * 360 * 4);
        let non_black = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 30 || px[1] > 30 || px[2] > 30)
            .count();
        assert!(
            non_black > 5000,
            "expected vivid GPU output, got {non_black} lit px"
        );
    }

    #[test]
    fn gpu_nv12_matches_cpu_bt709_within_tolerance() {
        let scene = parse_scene(
            r#"
            canvas 320x180 @60 dur=0.5 bg=linear(45,#1E3A8A,#991B1B)
            rect c1 x=100 y=90 w=110 h=80 r=16 fill=#22C55E stroke=#FFFFFF:2
            circle c2 x=230 y=90 r=44 fill=#F59E0B
            "#,
        )
        .unwrap();
        let Some(mut gpu) = try_gpu_for_test(320, 180) else {
            return;
        };
        let rgba = gpu.render_frame_rgba8(&scene, 0).unwrap();
        let mut nv12_frames = Vec::new();
        gpu.render_frames_streaming_nv12(&scene, 1, |buf| {
            nv12_frames.push(buf);
            Ok(())
        })
        .unwrap();
        let nv12 = &nv12_frames[0];
        let w = 320usize;
        let h = 180usize;
        assert_eq!(nv12.len(), w * h * 3 / 2);

        let mut max_y_diff = 0i32;
        for y in 0..h {
            for x in 0..w {
                let p = (y * w + x) * 4;
                let r = rgba[p] as f32;
                let g = rgba[p + 1] as f32;
                let b = rgba[p + 2] as f32;
                let expected_y = (16.5 + 0.182_586 * r + 0.614_231 * g + 0.062_007 * b)
                    .clamp(16.0, 235.0) as i32;
                let got_y = nv12[y * w + x] as i32;
                max_y_diff = max_y_diff.max((expected_y - got_y).abs());
            }
        }
        let mut max_uv_diff = 0i32;
        let uv_off = w * h;
        for cy in 0..(h / 2) {
            for cx in 0..(w / 2) {
                let mut rs = 0.0f32;
                let mut gs = 0.0f32;
                let mut bs = 0.0f32;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let p = ((cy * 2 + dy) * w + (cx * 2 + dx)) * 4;
                        rs += rgba[p] as f32;
                        gs += rgba[p + 1] as f32;
                        bs += rgba[p + 2] as f32;
                    }
                }
                rs *= 0.25;
                gs *= 0.25;
                bs *= 0.25;
                let exp_cb = (128.5 - 0.100_644 * rs - 0.338_572 * gs + 0.439_216 * bs)
                    .clamp(16.0, 240.0) as i32;
                let exp_cr = (128.5 + 0.439_216 * rs - 0.398_942 * gs - 0.040_274 * bs)
                    .clamp(16.0, 240.0) as i32;
                let got_cb = nv12[uv_off + cy * w + cx * 2] as i32;
                let got_cr = nv12[uv_off + cy * w + cx * 2 + 1] as i32;
                max_uv_diff = max_uv_diff
                    .max((exp_cb - got_cb).abs())
                    .max((exp_cr - got_cr).abs());
            }
        }
        assert!(max_y_diff <= 2, "Y plane diff too large: {max_y_diff}");
        assert!(max_uv_diff <= 2, "UV plane diff too large: {max_uv_diff}");
    }
}
