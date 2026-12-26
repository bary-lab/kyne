//! Multi-track 48kHz stereo audio DSP mixer and procedural sound synthesizer.
//! Expanded progressively in v0.5.0.

pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;

#[derive(Debug, Clone)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    /// Interleaved stereo samples `[L0, R0, L1, R1, ...]`.
    pub samples: Vec<f32>,
}

impl AudioBuffer {
    pub fn silence(sample_rate: u32, duration_sec: f32) -> Self {
        let frames = (sample_rate as f32 * duration_sec.max(0.0)).round() as usize;
        Self {
            sample_rate,
            samples: vec![0.0; frames * 2],
        }
    }

    pub fn frame_count(&self) -> usize {
        self.samples.len() / 2
    }

    pub fn duration_sec(&self) -> f32 {
        self.frame_count() as f32 / self.sample_rate.max(1) as f32
    }
}
