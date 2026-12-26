use kyne_audio::AudioBuffer;
use std::io::Write;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};

pub struct FfmpegPipeEncoder {
    child: Child,
    stdin: Option<ChildStdin>,
    temp_wav: Option<std::path::PathBuf>,
}

impl FfmpegPipeEncoder {
    pub fn spawn(
        out_path: impl AsRef<Path>,
        width: u32,
        height: u32,
        fps: u32,
        audio: Option<&AudioBuffer>,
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
            let p = std::env::temp_dir().join(format!(
                "kyne_audio_{}.wav",
                std::process::id()
            ));
            ab.save_wav(&p)?;
            Some(p)
        } else {
            None
        };

        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            &format!("{width}x{height}"),
            "-r",
            &fps.to_string(),
            "-i",
            "pipe:0",
        ]);
        if let Some(ref wav) = temp_wav {
            cmd.args(["-i", wav.to_str().unwrap_or("")]);
        }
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
        })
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
