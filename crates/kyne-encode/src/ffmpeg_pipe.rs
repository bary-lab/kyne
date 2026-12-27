use crate::VideoCodec;
use kyne_audio::AudioBuffer;
use std::io::Write;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_WAV_SEQ: AtomicU64 = AtomicU64::new(0);

pub struct FfmpegPipeEncoder {
    child: Child,
    stdin: Option<ChildStdin>,
    temp_wav: Option<std::path::PathBuf>,
    expects_rgba: bool,
}

impl FfmpegPipeEncoder {
    pub fn spawn(
        out_path: impl AsRef<Path>,
        width: u32,
        height: u32,
        fps: u32,
        audio: Option<&AudioBuffer>,
    ) -> Result<Self, String> {
        Self::spawn_with_codec(out_path, width, height, fps, audio, VideoCodec::H264)
    }

    pub fn spawn_with_codec(
        out_path: impl AsRef<Path>,
        width: u32,
        height: u32,
        fps: u32,
        audio: Option<&AudioBuffer>,
        codec: VideoCodec,
    ) -> Result<Self, String> {
        let out_path = out_path.as_ref();
        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir: {e}"))?;
        }

        let temp_wav = if let Some(ab) = audio
            && !ab.samples.is_empty()
        {
            let seq = TEMP_WAV_SEQ.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "kyne_audio_{}_{seq}.wav",
                std::process::id()
            ));
            ab.save_wav(&p)?;
            Some(p)
        } else {
            None
        };

        let expects_rgba = codec == VideoCodec::ProRes4444;
        let in_pix_fmt = if expects_rgba { "rgba" } else { "rgb24" };

        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            in_pix_fmt,
            "-s",
            &format!("{width}x{height}"),
            "-r",
            &fps.to_string(),
            "-i",
            "pipe:0",
        ]);
        if let Some(ref wav) = temp_wav {
            cmd.arg("-i").arg(wav);
        }
        match codec {
            VideoCodec::H264 => {
                cmd.args([
                    "-c:v",
                    "libx264",
                    "-preset",
                    "fast",
                    "-crf",
                    "16",
                    "-pix_fmt",
                    "yuv420p",
                    "-colorspace",
                    "bt709",
                    "-color_primaries",
                    "bt709",
                    "-color_trc",
                    "bt709",
                    "-movflags",
                    "+faststart",
                ]);
            }
            VideoCodec::Hevc => {
                cmd.args([
                    "-c:v",
                    "libx265",
                    "-preset",
                    "fast",
                    "-crf",
                    "20",
                    "-tag:v",
                    "hvc1",
                    "-pix_fmt",
                    "yuv420p",
                    "-colorspace",
                    "bt709",
                    "-color_primaries",
                    "bt709",
                    "-color_trc",
                    "bt709",
                    "-movflags",
                    "+faststart",
                ]);
            }
            VideoCodec::ProRes4444 => {
                cmd.args([
                    "-c:v",
                    "prores_ks",
                    "-profile:v",
                    "4444",
                    "-pix_fmt",
                    "yuva444p10le",
                    "-movflags",
                    "+faststart",
                ]);
            }
        }
        if temp_wav.is_some() {
            cmd.args(["-c:a", "aac", "-b:a", "192k", "-shortest"]);
        }
        cmd.arg(out_path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| format!("spawn ffmpeg: {e}"))?;
        let stdin = child.stdin.take();
        Ok(Self {
            child,
            stdin,
            temp_wav,
            expects_rgba,
        })
    }

    pub fn expects_rgba(&self) -> bool {
        self.expects_rgba
    }

    pub fn push_rgba8_frame(&mut self, rgba8: &[u8]) -> Result<(), String> {
        if let Some(ref mut stdin) = self.stdin {
            stdin
                .write_all(rgba8)
                .map_err(|e| format!("ffmpeg pipe write: {e}"))?;
        }
        Ok(())
    }

    pub fn push_rgb24_frame(&mut self, rgb24: &[u8]) -> Result<(), String> {
        if let Some(ref mut stdin) = self.stdin {
            stdin
                .write_all(rgb24)
                .map_err(|e| format!("ffmpeg pipe write: {e}"))?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), String> {
        drop(self.stdin.take());
        let output = self
            .child
            .wait_with_output()
            .map_err(|e| format!("ffmpeg wait: {e}"))?;
        if let Some(ref wav) = self.temp_wav {
            let _ = std::fs::remove_file(wav);
        }
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(format!("ffmpeg failed: {err}"));
        }
        Ok(())
    }
}
