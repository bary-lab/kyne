use bytemuck::{Pod, Zeroable};
use kyne_core::{
    Affine2D, BlendMode, EvaluatedLayer, Fill, GradeConfig, LayerKind, Scene, ToneMap,
    TransitionKind, evaluate_scene,
};
use kyne_cpu::{FrameBuffer, compositor::render_single_layer_into};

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

pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    width: u32,
    height: u32,
    uniform_buf: wgpu::Buffer,
    fb_a: wgpu::Buffer,
    fb_b: wgpu::Buffer,
    fb_c: wgpu::Buffer,
    overlay_buf: wgpu::Buffer,
    out_rgba8: wgpu::Buffer,
    readback_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    adapter_name: String,
}

impl GpuRenderer {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        pollster::block_on(Self::new_async(width, height))
    }

    async fn new_async(width: u32, height: u32) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no suitable GPU adapter: {e}"))?;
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
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage_entry(1, false),
                storage_entry(2, false),
                storage_entry(3, true),
                storage_entry(4, false),
                storage_entry(5, false),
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

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kyne-uniform"),
            size: std::mem::size_of::<GpuUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let (fb_a, fb_b, fb_c, overlay_buf, out_rgba8, readback_buf, bind_group) =
            create_frame_resources(&device, &bind_group_layout, &uniform_buf, width, height);

        Ok(Self {
            device,
            queue,
            pipeline,
            bind_group_layout,
            width,
            height,
            uniform_buf,
            fb_a,
            fb_b,
            fb_c,
            overlay_buf,
            out_rgba8,
            readback_buf,
            bind_group,
            adapter_name,
        })
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    pub fn ensure_size(&mut self, width: u32, height: u32) {
        if self.width == width && self.height == height {
            return;
        }
        let (fb_a, fb_b, fb_c, overlay_buf, out_rgba8, readback_buf, bind_group) =
            create_frame_resources(
                &self.device,
                &self.bind_group_layout,
                &self.uniform_buf,
                width,
                height,
            );
        self.width = width;
        self.height = height;
        self.fb_a = fb_a;
        self.fb_b = fb_b;
        self.fb_c = fb_c;
        self.overlay_buf = overlay_buf;
        self.out_rgba8 = out_rgba8;
        self.readback_buf = readback_buf;
        self.bind_group = bind_group;
    }

    /// Render a frame directly on GPU to packed sRGB RGBA8 bytes (`width * height * 4`).
    pub fn render_frame_rgba8(&mut self, scene: &Scene, frame_index: u32) -> Result<Vec<u8>, String> {
        self.ensure_size(scene.canvas.width, scene.canvas.height);
        let fps = scene.canvas.fps.max(1) as f32;
        let base_t = frame_index as f32 / fps;
        let samples = if scene.canvas.shutter_angle > 1.0 && scene.canvas.motion_samples > 1 {
            scene.canvas.motion_samples.min(16)
        } else {
            1
        };

        let eval_center = evaluate_scene(scene, base_t);
        if samples == 1 {
            self.render_subframe(scene, base_t);
        } else {
            // Reset accumulation buffer fb_b
            self.dispatch_uniform(self.base_uniform(13));
            let shutter_dur = (scene.canvas.shutter_angle / 360.0) / fps;
            let weight = 1.0 / samples as f32;
            for s in 0..samples {
                let frac = (s as f32 + 0.5) / samples as f32 - 0.5;
                let t = (base_t + frac * shutter_dur).clamp(0.0, scene.canvas.duration);
                self.render_subframe(scene, t);
                let mut acc_u = self.base_uniform(6);
                acc_u.grade2[3] = weight;
                self.dispatch_uniform(acc_u);
            }
            // Copy fb_b -> fb_a
            self.dispatch_uniform(self.base_uniform(12));
        }

        // Apply active GPU transitions
        for tr in &scene.transitions {
            if base_t >= tr.start && base_t <= tr.end {
                let dur = (tr.end - tr.start).max(1e-4);
                let prog = ((base_t - tr.start) / dur).clamp(0.0, 1.0);
                let kind_id = match tr.kind {
                    TransitionKind::Dissolve => 0.0,
                    TransitionKind::WipeLeft => 1.0,
                    TransitionKind::WipeRight => 2.0,
                    TransitionKind::WipeUp => 3.0,
                    TransitionKind::SlideLeft => 1.0,
                    TransitionKind::ZoomBlur => 4.0,
                    TransitionKind::Radial => 5.0,
                    TransitionKind::Glitch => 6.0,
                };
                if kind_id >= 1.0 {
                    self.dispatch_uniform(self.base_uniform(18)); // snapshot fb_a -> fb_c
                    let mut tu = self.base_uniform(17);
                    tu.extra = [kind_id, prog, 0.0, 0.0];
                    self.dispatch_uniform(tu);
                }
            }
        }

        // GPU Anamorphic HDR Bloom (multi-pass Gaussian extract -> H anamorphic -> V -> additive combine)
        if eval_center.grade.bloom_intensity > 1e-4 {
            let mut ext = self.base_uniform(9);
            ext.geom1[2] = eval_center.grade.bloom_threshold;
            self.dispatch_uniform(ext);

            // 2-pass separable bloom for wide cinema halation
            for radius in [14.0f32, 28.0f32] {
                let mut bh = self.base_uniform(14);
                bh.geom1[0] = radius;
                bh.geom1[1] = eval_center.grade.bloom_anamorphic.max(0.5);
                self.dispatch_uniform(bh);

                let mut bv = self.base_uniform(15);
                bv.geom1[0] = radius;
                self.dispatch_uniform(bv);
            }

            let mut comb = self.base_uniform(10);
            comb.geom1[3] = eval_center.grade.bloom_intensity;
            self.dispatch_uniform(comb);
        }

        // Cinema Post-Processing + ACES/AgX + Grain + Chroma + Letterbox + Pack RGBA8
        self.dispatch_post_grade(&eval_center.grade, frame_index);

        // Readback packed RGBA8 buffer
        let byte_size = (self.width as u64) * (self.height as u64) * 4;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kyne-readback-enc"),
            });
        encoder.copy_buffer_to_buffer(&self.out_rgba8, 0, &self.readback_buf, 0, byte_size);
        self.queue.submit(Some(encoder.finish()));

        let slice = self.readback_buf.slice(..);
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
        self.readback_buf.unmap();
        Ok(out)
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

    fn render_subframe(&mut self, scene: &Scene, t: f32) {
        let eval = evaluate_scene(scene, t);

        // 1. GPU Background pass
        let mut bg_u = self.base_uniform(0);
        pack_fill(&scene.canvas.background, &mut bg_u);
        self.dispatch_uniform(bg_u);

        // 2. Layers in z-order
        for ev in &eval.layers {
            if !ev.layer.is_visible_at(t, scene.canvas.duration) || ev.world_opacity <= 1e-4 {
                continue;
            }
            self.dispatch_layer(ev, t);
        }
    }

    fn dispatch_layer(&mut self, ev: &EvaluatedLayer, t: f32) {
        let layer = &ev.layer;
        let xform = ev.world_transform;
        let opacity = ev.world_opacity;
        let blend_id = blend_to_u32(layer.blend);

        match &layer.kind {
            LayerKind::Group => {}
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

                // True GPU glassmorphism frosted backdrop blur!
                if layer.backdrop_blur > 0.5 {
                    self.dispatch_uniform(self.base_uniform(18)); // snapshot fb_a -> fb_c
                    let mut bh = self.base_uniform(19);
                    bh.geom1[0] = layer.backdrop_blur;
                    self.dispatch_uniform(bh);
                    let mut bv = self.base_uniform(20);
                    bv.geom1[0] = layer.backdrop_blur;
                    self.dispatch_uniform(bv);

                    let mut mix_u = self.base_uniform(21);
                    pack_inv(&inv, px_scale, opacity, &mut mix_u);
                    mix_u.geom0 = [hw, hh, r, 0.0];
                    self.dispatch_uniform(mix_u);
                }

                let mut u = self.base_uniform(1);
                u.blend = blend_id;
                pack_inv(&inv, px_scale, opacity, &mut u);
                u.geom0 = [hw, hh, r, stroke.map_or(0.0, |s| s.width * px_scale)];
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
                self.dispatch_uniform(u);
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
                    let mut u = self.base_uniform(1);
                    u.blend = blend_id;
                    pack_inv(&inv, px_scale, opacity, &mut u);
                    u.geom0 = [
                        *radius,
                        *radius,
                        *radius,
                        stroke.map_or(0.0, |s| s.width * px_scale),
                    ];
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
                    self.dispatch_uniform(u);
                } else {
                    let mut u = self.base_uniform(2);
                    u.blend = blend_id;
                    pack_inv(&inv, px_scale, opacity, &mut u);
                    let sw = stroke.map_or((*radius * 0.18).max(4.0), |s| s.width);
                    u.geom0 = [
                        *radius,
                        arc_start_deg.to_radians(),
                        arc_sweep_deg.clamp(-360.0, 360.0).to_radians(),
                        sw,
                    ];
                    pack_fill(fill, &mut u);
                    if let Some(st) = stroke {
                        u.fill_meta[3] = 1.0;
                        let c = st.color.to_linear();
                        u.stroke_col = [c.r, c.g, c.b, c.a];
                    }
                    self.dispatch_uniform(u);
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
                self.dispatch_uniform(u);
            }
            _ => {
                // Hybrid GPU+Vector path: rasterize crisp text/SVG/chart/image/sequence/blurred
                // layer via our exact analytical rasterizer & upload tightly to GPU for compositing!
                let mut scratch = FrameBuffer::new(self.width, self.height);
                render_single_layer_into(&mut scratch, ev, t);
                let rgba = scratch.to_rgba8_bytes();
                self.queue.write_buffer(&self.overlay_buf, 0, &rgba);
                let mut u = self.base_uniform(5);
                u.blend = blend_id;
                u.inv1[3] = 1.0; // opacity already baked into scratch
                u.extra = [0.0, 0.0, self.width as f32, self.height as f32];
                self.dispatch_uniform(u);
            }
        }
    }

    fn dispatch_post_grade(&self, g: &GradeConfig, frame_index: u32) {
        let mut u = self.base_uniform(11);
        let tm = match g.tone_map {
            ToneMap::None => 0.0,
            ToneMap::Aces => 1.0,
            ToneMap::Agx => 2.0,
        };
        u.grade0 = [tm, g.exposure, g.contrast, g.saturation];
        u.grade1 = [g.temperature, g.tint, g.vignette, g.grain];
        u.grade2 = [g.chromatic_aberration, g.letterbox, frame_index as f32 + 1.0, 1.0];
        self.dispatch_uniform(u);
    }

    fn base_uniform(&self, mode: u32) -> GpuUniforms {
        GpuUniforms {
            width: self.width,
            height: self.height,
            mode,
            ..Default::default()
        }
    }

    fn dispatch_uniform(&self, uniform: GpuUniforms) {
        self.queue
            .write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&uniform));
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("kyne-pass-enc"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("kyne-compute-pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.dispatch_workgroups(self.width.div_ceil(16), self.height.div_ceil(16), 1);
        }
        self.queue.submit(Some(encoder.finish()));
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

#[allow(clippy::type_complexity)]
fn create_frame_resources(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    uniform_buf: &wgpu::Buffer,
    width: u32,
    height: u32,
) -> (
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::Buffer,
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
    let overlay_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kyne-overlay"),
        size: rgba8_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let out_rgba8 = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kyne-out-rgba8"),
        size: rgba8_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kyne-readback"),
        size: rgba8_bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("kyne-bg"),
        layout: bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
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
        ],
    });

    (fb_a, fb_b, fb_c, overlay_buf, out_rgba8, readback_buf, bind_group)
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
            u.fill_meta = [1.0, angle_deg.to_radians(), stops.len().min(4) as f32, u.fill_meta[3]];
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

    #[test]
    fn gpu_renders_1080p_scene_with_bloom_and_aces() {
        let scene = parse_scene(
            r#"
            canvas 640x360 @60 dur=1.0
            preset apple-dark
            circle glow x=320 y=180 r=110 fill=radial(#6366F1,#06080E00) blend=screen
            rect card x=320 y=180 w=380 h=180 r=24 fill=#111827CC stroke=#FFFFFF33:1.5 backdrop_blur=16 shadow=0:12:32:#000000AA
            text h1 "GPU Metal 极速" x=320 y=180 size=42 weight=700 fill=#FFFFFF
            "#,
        )
        .unwrap();
        let mut gpu = GpuRenderer::new(640, 360).expect("Metal/Vulkan GPU available");
        let rgba = gpu.render_frame_rgba8(&scene, 0).unwrap();
        assert_eq!(rgba.len(), 640 * 360 * 4);
        let non_black = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] > 30 || px[1] > 30 || px[2] > 30)
            .count();
        assert!(non_black > 5000, "expected vivid GPU output, got {non_black} lit px");
    }
}
