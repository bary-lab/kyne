pub mod apng;
#[cfg(target_os = "macos")]
pub mod apple_hw;
pub mod ffmpeg_pipe;
pub mod gif;
pub mod mp4_mux;

pub use apng::write_animated_apng;
pub use gif::write_animated_gif;
use kyne_audio::AudioBuffer;
use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoCodec {
    #[default]
    H264,
    Hevc,
    ProRes4444,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EncoderBackend {
    #[default]
    Auto,
    NativeHw,
    Ffmpeg,
}

pub enum Mp4StreamEncoder {
    #[cfg(target_os = "macos")]
    AppleHw {
        out_path: PathBuf,
        width: u32,
        height: u32,
        fps: u32,
        codec: VideoCodec,
        video: apple_hw::VideoToolboxH264Encoder,
        audio: Option<AudioBuffer>,
    },
    Ffmpeg {
        inner: ffmpeg_pipe::FfmpegPipeEncoder,
    },
}

impl Mp4StreamEncoder {
    pub fn open(
        out_path: impl AsRef<Path>,
        width: u32,
        height: u32,
        fps: u32,
        audio: Option<AudioBuffer>,
        backend: EncoderBackend,
    ) -> Result<Self, String> {
        Self::open_with_codec(out_path, width, height, fps, audio, backend, VideoCodec::H264)
    }

    pub fn open_with_codec(
        out_path: impl AsRef<Path>,
        width: u32,
        height: u32,
        fps: u32,
        audio: Option<AudioBuffer>,
        backend: EncoderBackend,
        codec: VideoCodec,
    ) -> Result<Self, String> {
        // H.264 / HEVC 4:2:0 requires even dimensions.
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(format!(
                "MP4 requires even canvas dimensions, got {width}x{height}"
            ));
        }

        #[cfg(target_os = "macos")]
        if matches!(backend, EncoderBackend::Auto | EncoderBackend::NativeHw) {
            let pixels_per_sec = (width as f64) * (height as f64) * (fps.max(1) as f64);
            let factor = if codec == VideoCodec::Hevc { 0.085 } else { 0.13 };
            let bitrate = ((pixels_per_sec * factor).clamp(2_500_000.0, 35_000_000.0)) as i32;
            let mode = match codec {
                VideoCodec::H264 => apple_hw::VtCodecMode::H264,
                VideoCodec::Hevc => apple_hw::VtCodecMode::Hevc,
                VideoCodec::ProRes4444 => apple_hw::VtCodecMode::ProRes4444,
            };
            let video = apple_hw::VideoToolboxH264Encoder::new_with_mode(
                width,
                height,
                fps,
                bitrate,
                mode,
            )?;
            return Ok(Self::AppleHw {
                out_path: out_path.as_ref().to_path_buf(),
                width,
                height,
                fps,
                codec,
                video,
                audio,
            });
        }

        #[cfg(not(target_os = "macos"))]
        if backend == EncoderBackend::NativeHw {
            return Err("native VideoToolbox backend is only available on macOS".into());
        }

        let inner = ffmpeg_pipe::FfmpegPipeEncoder::spawn_with_codec(
            out_path,
            width,
            height,
            fps,
            audio.as_ref(),
            codec,
        )?;
        Ok(Self::Ffmpeg { inner })
    }

    pub fn supports_direct_nv12(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            matches!(
                self,
                Self::AppleHw {
                    codec: VideoCodec::H264 | VideoCodec::Hevc,
                    ..
                }
            )
        }
        #[cfg(not(target_os = "macos"))]
        {
            false
        }
    }

    pub fn push_nv12_frame(&mut self, nv12: &[u8]) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        if let Self::AppleHw { video, .. } = self {
            return video.push_nv12_frame(nv12);
        }
        let _ = nv12;
        Err("direct NV12 fastpath is only used with native hardware encoder".into())
    }

    pub fn push_rgba8_frame(&mut self, rgba8: &[u8]) -> Result<(), String> {
        match self {
            #[cfg(target_os = "macos")]
            Self::AppleHw { video, .. } => video.push_rgba8_frame(rgba8),
            Self::Ffmpeg { inner } => {
                if inner.expects_rgba() {
                    return inner.push_rgba8_frame(rgba8);
                }
                let mut rgb = Vec::with_capacity((rgba8.len() / 4) * 3);
                for px in rgba8.as_chunks::<4>().0 {
                    rgb.push(px[0]);
                    rgb.push(px[1]);
                    rgb.push(px[2]);
                }
                inner.push_rgb24_frame(&rgb)
            }
        }
    }

    pub fn push_rgb24_frame(&mut self, rgb24: &[u8]) -> Result<(), String> {
        match self {
            #[cfg(target_os = "macos")]
            Self::AppleHw { video, .. } => video.push_rgb24_frame(rgb24),
            Self::Ffmpeg { inner } => inner.push_rgb24_frame(rgb24),
        }
    }

    pub fn finish(self) -> Result<(), String> {
        match self {
            #[cfg(target_os = "macos")]
            Self::AppleHw {
                out_path,
                width,
                height,
                fps,
                codec,
                video,
                audio,
            } => {
                let stream = video.finish()?;
                let (audio_sr, audio_samples) = if let Some(ab) = audio
                    && !ab.samples.is_empty()
                {
                    let pkts = apple_hw::encode_aac_audiotoolbox(
                        &ab.samples,
                        ab.sample_rate,
                        192_000,
                    )?;
                    (ab.sample_rate, pkts)
                } else {
                    (48_000, Vec::new())
                };
                mp4_mux::write_mp4_faststart(
                    out_path,
                    &mp4_mux::Mp4TrackInput {
                        width,
                        height,
                        fps,
                        is_prores4444: codec == VideoCodec::ProRes4444,
                        vps: &stream.vps,
                        sps: &stream.sps,
                        pps: &stream.pps,
                        video_samples: &stream.samples,
                        audio_sample_rate: audio_sr,
                        audio_samples: &audio_samples,
                    },
                )
            }
            Self::Ffmpeg { inner } => inner.finish(),
        }
    }
}

pub fn available_encoders() -> &'static [&'static str] {
    #[cfg(target_os = "macos")]
    {
        &[
            "native-videotoolbox-h264-aac",
            "native-videotoolbox-hevc-aac",
            "native-videotoolbox-prores4444-alpha",
            "pure-rust-apng",
            "pure-rust-gif89a",
            "png-sequence",
            "ffmpeg-pipe",
            "png",
            "wav",
            "contact-sheet",
        ]
    }
    #[cfg(not(target_os = "macos"))]
    {
        &[
            "pure-rust-apng",
            "pure-rust-gif89a",
            "png-sequence",
            "ffmpeg-pipe",
            "png",
            "wav",
            "contact-sheet",
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kyne_audio::DEFAULT_SAMPLE_RATE;

    #[test]
    fn encodes_valid_native_mp4_with_aac_audio() {
        #[cfg(not(target_os = "macos"))]
        if std::process::Command::new("ffmpeg")
            .arg("-version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_err()
        {
            return;
        }
        let w = 320u32;
        let h = 180u32;
        let fps = 30u32;
        let out = std::env::temp_dir().join("kyne_test_v06.mp4");
        let mut audio = AudioBuffer::silence(DEFAULT_SAMPLE_RATE, 0.5);
        for (i, s) in audio.samples.iter_mut().enumerate() {
            let t = (i / 2) as f32 / DEFAULT_SAMPLE_RATE as f32;
            *s = (t * 440.0 * std::f32::consts::TAU).sin() * 0.25;
        }
        let mut enc =
            Mp4StreamEncoder::open(&out, w, h, fps, Some(audio), EncoderBackend::Auto).unwrap();
        let mut rgb = vec![0u8; (w * h * 3) as usize];
        for f in 0..15u32 {
            for (i, px) in rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let x = (i % w as usize) as u8;
                let y = (i / w as usize) as u8;
                px[0] = x.wrapping_add((f * 12) as u8);
                px[1] = y;
                px[2] = 180;
            }
            enc.push_rgb24_frame(&rgb).unwrap();
        }
        enc.finish().unwrap();
        let meta = std::fs::metadata(&out).unwrap();
        assert!(meta.len() > 2000, "MP4 too small: {} bytes", meta.len());
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[4..8], b"ftyp");
        let _ = std::fs::remove_file(&out);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn encodes_valid_native_hevc_mp4() {
        let w = 320u32;
        let h = 180u32;
        let out = std::env::temp_dir().join("kyne_test_v27_hevc.mp4");
        let mut enc = Mp4StreamEncoder::open_with_codec(
            &out,
            w,
            h,
            30,
            None,
            EncoderBackend::NativeHw,
            VideoCodec::Hevc,
        )
        .unwrap();
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for f in 0..10u32 {
            for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                px[0] = ((i % w as usize) as u8).wrapping_add((f * 16) as u8);
                px[1] = (i / w as usize) as u8;
                px[2] = 200;
                px[3] = 255;
            }
            enc.push_rgba8_frame(&rgba).unwrap();
        }
        enc.finish().unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.len() > 1000, "HEVC MP4 too small: {}", bytes.len());
        assert!(bytes.windows(4).any(|w| w == b"hvc1"), "missing hvc1 box");
        assert!(bytes.windows(4).any(|w| w == b"hvcC"), "missing hvcC box");
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn encodes_valid_pure_rust_animated_gif89a() {
        let w = 120u16;
        let h = 68u16;
        let out = std::env::temp_dir().join("kyne_test_v27.gif");
        let mut frames = Vec::new();
        for f in 0..6u8 {
            let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
            for (i, px) in buf.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                px[0] = ((i % w as usize) as u8).wrapping_add(f * 30);
                px[1] = (i / w as usize) as u8;
                px[2] = 180;
                px[3] = 255;
            }
            frames.push(buf);
        }
        write_animated_gif(&out, w, h, 15, &frames).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.len() > 800, "GIF too small: {}", bytes.len());
        assert_eq!(&bytes[0..6], b"GIF89a");
        assert_eq!(*bytes.last().unwrap(), 0x3B);
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn muxes_faststart_mp4_hevc_and_prores_mov_pure_rust() {
        let samples = vec![
            mp4_mux::EncodedVideoSample {
                data: vec![0, 0, 0, 4, 0x65, 0x88, 0x84, 0x21],
                is_sync: true,
            },
            mp4_mux::EncodedVideoSample {
                data: vec![0, 0, 0, 4, 0x41, 0x9A, 0x22, 0x10],
                is_sync: false,
            },
        ];
        let audio = vec![mp4_mux::EncodedAudioSample {
            data: vec![0x21, 0x10, 0x05, 0x00],
        }];

        // 1. H.264 FastStart MP4 with AAC
        let out_h264 = std::env::temp_dir().join("kyne_test_mux_h264.mp4");
        mp4_mux::write_mp4_faststart(
            &out_h264,
            &mp4_mux::Mp4TrackInput {
                width: 320,
                height: 180,
                fps: 30,
                is_prores4444: false,
                vps: &[],
                sps: &[0x67, 0x64, 0x00, 0x28],
                pps: &[0x68, 0xEE, 0x3C, 0x80],
                video_samples: &samples,
                audio_sample_rate: 48_000,
                audio_samples: &audio,
            },
        )
        .expect("mux h264");
        let h264_bytes = std::fs::read(&out_h264).unwrap();
        assert_eq!(&h264_bytes[4..8], b"ftyp");
        assert!(h264_bytes.windows(4).any(|w| w == b"avc1"));
        assert!(h264_bytes.windows(4).any(|w| w == b"avcC"));
        assert!(h264_bytes.windows(4).any(|w| w == b"mp4a"));
        let moov = h264_bytes.windows(4).position(|w| w == b"moov").unwrap();
        let mdat = h264_bytes.windows(4).position(|w| w == b"mdat").unwrap();
        assert!(moov < mdat, "FastStart violated in H.264 mux");
        let _ = std::fs::remove_file(&out_h264);

        // 2. HEVC FastStart MP4
        let out_hevc = std::env::temp_dir().join("kyne_test_mux_hevc.mp4");
        mp4_mux::write_mp4_faststart(
            &out_hevc,
            &mp4_mux::Mp4TrackInput {
                width: 320,
                height: 180,
                fps: 30,
                is_prores4444: false,
                vps: &[0x40, 0x01, 0x0C, 0x01],
                sps: &[0x42, 0x01, 0x01, 0x01],
                pps: &[0x44, 0x01, 0xC1, 0x72],
                video_samples: &samples,
                audio_sample_rate: 48_000,
                audio_samples: &[],
            },
        )
        .expect("mux hevc");
        let hevc_bytes = std::fs::read(&out_hevc).unwrap();
        assert!(hevc_bytes.windows(4).any(|w| w == b"hvc1"));
        assert!(hevc_bytes.windows(4).any(|w| w == b"hvcC"));
        let _ = std::fs::remove_file(&out_hevc);

        // 3. QuickTime ProRes 4444 Alpha MOV
        let out_mov = std::env::temp_dir().join("kyne_test_mux_prores.mov");
        mp4_mux::write_mp4_faststart(
            &out_mov,
            &mp4_mux::Mp4TrackInput {
                width: 320,
                height: 180,
                fps: 30,
                is_prores4444: true,
                vps: &[],
                sps: &[],
                pps: &[],
                video_samples: &samples,
                audio_sample_rate: 48_000,
                audio_samples: &[],
            },
        )
        .expect("mux prores4444");
        let mov_bytes = std::fs::read(&out_mov).unwrap();
        assert!(mov_bytes.windows(4).any(|w| w == b"ap4h"));
        let _ = std::fs::remove_file(&out_mov);
    }

    #[test]
    fn rejects_odd_dimensions_cleanly() {
        let out = std::env::temp_dir().join("kyne_test_odd.mp4");
        let res = Mp4StreamEncoder::open(&out, 321, 180, 30, None, EncoderBackend::Auto);
        assert!(res.is_err(), "odd width must fail validation");
        #[cfg(not(target_os = "macos"))]
        {
            let res_hw = Mp4StreamEncoder::open(&out, 320, 180, 30, None, EncoderBackend::NativeHw);
            assert!(res_hw.is_err(), "NativeHw must error cleanly on non-macOS");
        }
    }
}
