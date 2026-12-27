use kyne_core::{AudioReactSource, AudioSynthKind, AudioTrack, Scene};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;

#[derive(Debug, Clone)]
pub struct AudioBuffer {
    pub sample_rate: u32,
    /// Interleaved stereo samples `[L0, R0, L1, R1, ...]` in `[-1.0, 1.0]`.
    pub samples: Vec<f32>,
}

#[derive(Debug, Clone, Copy)]
pub struct AudioMetrics {
    pub duration_sec: f32,
    pub rms_dbfs: f32,
    pub peak_dbfs: f32,
    pub clipped_samples: usize,
    pub is_silent: bool,
}

#[derive(Debug, Clone)]
pub struct BeatAnalysis {
    pub bpm: Option<f32>,
    pub beats_sec: Vec<f32>,
    pub duration_sec: f32,
    pub hop_sec: f32,
    /// Normalized low-frequency bass energy `[0..1]` per FFT hop (40–220 Hz).
    pub bass_curve: Vec<f32>,
    /// Normalized full-band RMS loudness `[0..1]` per FFT hop.
    pub energy_curve: Vec<f32>,
}

impl BeatAnalysis {
    /// Smooth decaying beat-pulse envelope in `[0, 1]` peaking at `1.0` on every detected beat onset.
    pub fn beat_energy(&self, t_sec: f32, decay_sec: f32) -> f32 {
        if self.beats_sec.is_empty() || !t_sec.is_finite() {
            return 0.0;
        }
        let decay = decay_sec.clamp(0.03, 2.0);
        let attack = 0.015f32;
        let idx = self.beats_sec.partition_point(|&bt| bt <= t_sec);
        let mut pulse = 0.0f32;
        if idx > 0 {
            let dt = (t_sec - self.beats_sec[idx - 1]).max(0.0);
            pulse = pulse.max((-dt / decay).exp());
        }
        // Subtle 15ms pre-attack ramp into the upcoming beat so motion blur feels tight
        if idx < self.beats_sec.len() {
            let until = (self.beats_sec[idx] - t_sec).max(0.0);
            if until < attack {
                let pre = 1.0 - (until / attack);
                pulse = pulse.max(pre * pre);
            }
        }
        pulse.clamp(0.0, 1.0)
    }

    fn sample_curve(curve: &[f32], hop_sec: f32, t_sec: f32, smoothing_sec: f32) -> f32 {
        if curve.is_empty() || hop_sec <= 1e-6 || !t_sec.is_finite() {
            return 0.0;
        }
        let center_f = (t_sec.max(0.0) / hop_sec).clamp(0.0, (curve.len() - 1) as f32);
        let half_win = ((smoothing_sec.clamp(0.01, 1.0) * 0.5) / hop_sec).round() as usize;
        if half_win == 0 {
            let i0 = center_f.floor() as usize;
            let i1 = (i0 + 1).min(curve.len() - 1);
            let frac = center_f - i0 as f32;
            return (curve[i0] * (1.0 - frac) + curve[i1] * frac).clamp(0.0, 1.0);
        }
        let c = center_f.round() as usize;
        let lo = c.saturating_sub(half_win);
        let hi = (c + half_win + 1).min(curve.len());
        let mut wsum = 0.0f32;
        let mut acc = 0.0f32;
        for (i, &val) in curve.iter().enumerate().take(hi).skip(lo) {
            let dist = (i as f32 - center_f).abs() / (half_win as f32 + 1.0);
            let w = (1.0 - dist).max(0.05);
            acc += val * w;
            wsum += w;
        }
        (acc / wsum.max(1e-5)).clamp(0.0, 1.0)
    }

    /// Smooth normalized low-frequency bass energy `[0, 1]` at `t_sec`.
    pub fn bass_energy(&self, t_sec: f32, smoothing_sec: f32) -> f32 {
        Self::sample_curve(&self.bass_curve, self.hop_sec, t_sec, smoothing_sec)
    }

    /// Smooth normalized full-band RMS energy `[0, 1]` at `t_sec`.
    pub fn rms_energy(&self, t_sec: f32, smoothing_sec: f32) -> f32 {
        Self::sample_curve(&self.energy_curve, self.hop_sec, t_sec, smoothing_sec)
    }

    /// Sample a declarative `react` audio source (`Beat`, `Bass`, or `Energy`) at `t_sec`.
    pub fn sample_source(&self, source: AudioReactSource, t_sec: f32, smoothing_sec: f32) -> f32 {
        match source {
            AudioReactSource::Beat => self.beat_energy(t_sec, smoothing_sec),
            AudioReactSource::Bass => self.bass_energy(t_sec, smoothing_sec),
            AudioReactSource::Energy => self.rms_energy(t_sec, smoothing_sec),
        }
    }
}

impl AudioBuffer {
    pub fn silence(sample_rate: u32, duration_sec: f32) -> Self {
        let frames = (sample_rate as f64 * duration_sec.max(0.0) as f64).round() as usize;
        Self {
            sample_rate,
            samples: vec![0.0; frames * 2],
        }
    }

    pub fn frame_count(&self) -> usize {
        self.samples.len() / 2
    }

    /// Analyze `num_bands` log-spaced frequency spectrum energies (`50 Hz..12 kHz`) at `t_sec`
    /// using a pure-Rust zero-dependency 1024-point Hann-windowed Radix-2 Cooley-Tukey FFT.
    pub fn spectrum_bands_at(&self, t_sec: f32, num_bands: usize, gain: f32) -> Vec<f32> {
        const N: usize = 1024;
        let bands = num_bands.clamp(4, 128);
        let frames = self.frame_count();
        if frames == 0 {
            return vec![0.05; bands];
        }
        let center = (t_sec.max(0.0) * self.sample_rate as f32).round() as usize;
        let start = center.saturating_sub(N / 2);

        let mut re = [0.0f32; N];
        let mut im = [0.0f32; N];
        for (i, slot) in re.iter_mut().enumerate() {
            let fi = start + i;
            let mono = if fi < frames {
                0.5 * (self.samples[fi * 2] + self.samples[fi * 2 + 1])
            } else {
                0.0
            };
            let hann = 0.5 * (1.0 - (TAU * i as f32 / (N - 1) as f32).cos());
            *slot = mono * hann;
        }
        radix2_fft(&mut re, &mut im);

        let sr = self.sample_rate.max(8000) as f32;
        let f_min = 55.0f32;
        let f_max = (sr * 0.12).min(4_200.0);
        let log_ratio = (f_max / f_min).ln();
        let mut out = vec![0.0f32; bands];
        for (b, slot) in out.iter_mut().enumerate() {
            let u0 = b as f32 / bands as f32;
            let u1 = (b + 1) as f32 / bands as f32;
            let hz0 = f_min * (log_ratio * u0).exp();
            let hz1 = f_min * (log_ratio * u1).exp();
            let k0 = ((hz0 * N as f32 / sr).floor() as usize).clamp(1, N / 2 - 1);
            let k1 = ((hz1 * N as f32 / sr).ceil() as usize).clamp(k0 + 1, N / 2);
            let mut sum = 0.0f32;
            for k in k0..k1 {
                sum += re[k].hypot(im[k]);
            }
            let avg = sum / (k1 - k0).max(1) as f32;
            // Pink-noise perceptual tilt + log-compression matching broadcast visualizers
            let tilt = 1.0 + u0 * 2.6;
            let norm = ((avg * gain * tilt * 0.09).ln_1p() * 0.62).clamp(0.06, 1.0);
            *slot = norm;
        }
        // Subtle 3-tap smoothing for silky visual dancing
        if bands >= 3 {
            let prev = out.clone();
            for i in 1..(bands - 1) {
                out[i] = prev[i - 1] * 0.18 + prev[i] * 0.64 + prev[i + 1] * 0.18;
            }
        }
        out
    }

    /// Sample `num_points` time-domain waveform points (`[-1..1]`) over a 28ms window around `t_sec`.
    pub fn waveform_at(&self, t_sec: f32, num_points: usize, gain: f32) -> Vec<f32> {
        let pts = num_points.clamp(8, 256);
        let frames = self.frame_count();
        if frames == 0 {
            return vec![0.0; pts];
        }
        let win_samples = ((self.sample_rate as f32 * 0.028) as usize).max(pts);
        let center = (t_sec.max(0.0) * self.sample_rate as f32).round() as usize;
        let start = center.saturating_sub(win_samples / 2);
        let mut out = Vec::with_capacity(pts);
        for i in 0..pts {
            let fi = start + (i * win_samples) / pts;
            let mono = if fi < frames {
                0.5 * (self.samples[fi * 2] + self.samples[fi * 2 + 1])
            } else {
                0.0
            };
            out.push((mono * gain).clamp(-1.0, 1.0));
        }
        out
    }

    /// Full spectral-flux onset detection, BPM estimation, and normalized bass/RMS envelopes.
    pub fn analyze_beats(&self, min_gap_sec: f32) -> BeatAnalysis {
        const N: usize = 1024;
        const HOP: usize = 512;
        let frames = self.frame_count();
        let sr = self.sample_rate.max(8000) as f32;
        let hop_sec = HOP as f32 / sr;
        if frames < N * 2 {
            return BeatAnalysis {
                bpm: None,
                beats_sec: Vec::new(),
                duration_sec: self.duration_sec(),
                hop_sec,
                bass_curve: Vec::new(),
                energy_curve: Vec::new(),
            };
        }
        let k_lo = ((40.0 * N as f32 / sr).floor() as usize).clamp(1, N / 2 - 2);
        let k_bass_hi = ((220.0 * N as f32 / sr).ceil() as usize).clamp(k_lo + 1, N / 2);
        let k_hi = ((4_000.0 * N as f32 / sr).ceil() as usize).clamp(k_lo + 1, N / 2);

        let n_hops = (frames - N) / HOP;
        let mut prev_mag = vec![0.0f32; N / 2];
        let mut flux = Vec::with_capacity(n_hops);
        let mut bass_raw = Vec::with_capacity(n_hops);
        let mut energy_raw = Vec::with_capacity(n_hops);
        let mut re = [0.0f32; N];
        let mut im = [0.0f32; N];

        for h in 0..n_hops {
            let base = h * HOP;
            let mut sum_sq = 0.0f32;
            for i in 0..N {
                let fi = base + i;
                let mono = 0.5 * (self.samples[fi * 2] + self.samples[fi * 2 + 1]);
                sum_sq += mono * mono;
                let hann = 0.5 * (1.0 - (TAU * i as f32 / (N - 1) as f32).cos());
                re[i] = mono * hann;
                im[i] = 0.0;
            }
            energy_raw.push((sum_sq / N as f32).sqrt());
            radix2_fft(&mut re, &mut im);

            let mut sum_pos = 0.0f32;
            let mut sum_bass = 0.0f32;
            for k in k_lo..k_hi {
                let raw_m = re[k].hypot(im[k]);
                if k < k_bass_hi {
                    sum_bass += raw_m;
                }
                let mag = raw_m.ln_1p();
                let diff = mag - prev_mag[k];
                if diff > 0.0 {
                    sum_pos += diff;
                }
                prev_mag[k] = mag;
            }
            flux.push(sum_pos / (k_hi - k_lo).max(1) as f32);
            bass_raw.push(sum_bass / (k_bass_hi - k_lo).max(1) as f32);
        }

        let peak_bass = bass_raw.iter().copied().fold(0.0f32, f32::max).max(1e-5);
        let peak_energy = energy_raw.iter().copied().fold(0.0f32, f32::max).max(1e-5);
        let bass_curve: Vec<f32> = bass_raw
            .into_iter()
            .map(|v| (v / peak_bass).powf(0.75).clamp(0.0, 1.0))
            .collect();
        let energy_curve: Vec<f32> = energy_raw
            .into_iter()
            .map(|v| (v / peak_energy).powf(0.75).clamp(0.0, 1.0))
            .collect();

        let min_gap = min_gap_sec.clamp(0.10, 2.0);
        let mut beats = Vec::new();
        let mut last_beat = -10.0f32;
        let win = 14usize;
        for i in 1..flux.len().saturating_sub(1) {
            let v = flux[i];
            if v <= flux[i - 1] || v < flux[i + 1] {
                continue;
            }
            let lo = i.saturating_sub(win);
            let hi = (i + win + 1).min(flux.len());
            let mean = flux[lo..hi].iter().sum::<f32>() / (hi - lo).max(1) as f32;
            if v > mean * 1.55 + 0.035 {
                let t = (i * HOP) as f32 / sr;
                if t - last_beat >= min_gap {
                    beats.push((t * 1000.0).round() / 1000.0);
                    last_beat = t;
                }
            }
        }

        // Estimate BPM from median inter-onset interval (folded into 65..185 BPM)
        let bpm = if beats.len() >= 3 {
            let mut intervals: Vec<f32> = beats
                .windows(2)
                .map(|w| w[1] - w[0])
                .filter(|&d| d > 0.18 && d < 2.0)
                .collect();
            if !intervals.is_empty() {
                intervals.sort_by(|a, b| a.total_cmp(b));
                let med = intervals[intervals.len() / 2];
                let mut est = 60.0 / med;
                while est < 65.0 {
                    est *= 2.0;
                }
                while est > 185.0 {
                    est *= 0.5;
                }
                Some((est * 10.0).round() / 10.0)
            } else {
                None
            }
        } else {
            None
        };

        BeatAnalysis {
            bpm,
            beats_sec: beats,
            duration_sec: self.duration_sec(),
            hop_sec,
            bass_curve,
            energy_curve,
        }
    }

    /// Detect rhythmic beat / transient onset timestamps (in seconds) and estimated BPM
    /// using half-wave rectified spectral flux on 1024-pt Hann-windowed FFT frames (512-sample hop).
    pub fn detect_beats(&self, min_gap_sec: f32) -> (Vec<f32>, Option<f32>) {
        let analysis = self.analyze_beats(min_gap_sec);
        (analysis.beats_sec, analysis.bpm)
    }

    /// Load audio from WAV, MP3, M4A, AAC, FLAC, AIFF, CAF, or MP4/MOV soundtrack into stereo `f32`.
    pub fn load_audio(path: impl AsRef<Path>, target_sr: u32) -> Result<Self, String> {
        let p = path.as_ref();
        if let Ok(wav) = Self::load_wav(p, target_sr) {
            return Ok(wav);
        }
        #[cfg(target_os = "macos")]
        {
            load_audio_extaudiofile_macos(p, target_sr)
        }
        #[cfg(not(target_os = "macos"))]
        {
            load_audio_ffmpeg_fallback(p, target_sr)
        }
    }

    pub fn duration_sec(&self) -> f32 {
        self.frame_count() as f32 / self.sample_rate.max(1) as f32
    }

    pub fn analyze(&self) -> AudioMetrics {
        if self.samples.is_empty() {
            return AudioMetrics {
                duration_sec: 0.0,
                rms_dbfs: -120.0,
                peak_dbfs: -120.0,
                clipped_samples: 0,
                is_silent: true,
            };
        }
        let mut sum_sq = 0.0f64;
        let mut peak = 0.0f32;
        let mut clipped = 0usize;
        for &s in &self.samples {
            let a = s.abs();
            if a > peak {
                peak = a;
            }
            if a >= 0.999 {
                clipped += 1;
            }
            sum_sq += (s as f64) * (s as f64);
        }
        let rms = (sum_sq / self.samples.len() as f64).sqrt() as f32;
        let rms_dbfs = if rms > 1e-6 {
            20.0 * rms.log10()
        } else {
            -120.0
        };
        let peak_dbfs = if peak > 1e-6 {
            20.0 * peak.log10()
        } else {
            -120.0
        };
        AudioMetrics {
            duration_sec: self.duration_sec(),
            rms_dbfs,
            peak_dbfs,
            clipped_samples: clipped,
            is_silent: rms_dbfs < -60.0,
        }
    }

    /// Convert to interleaved 16-bit little-endian PCM stereo samples.
    pub fn to_i16_interleaved(&self) -> Vec<i16> {
        self.samples
            .iter()
            .map(|&s| (s.clamp(-1.0, 1.0) * 32767.0).round() as i16)
            .collect()
    }

    /// Write standard 16-bit stereo RIFF WAV file.
    pub fn save_wav(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
        }
        let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
        let mut w = BufWriter::new(file);
        let pcm = self.to_i16_interleaved();
        let data_bytes = (pcm.len() * 2) as u32;
        let riff_size = 36u32.saturating_add(data_bytes);
        let byte_rate = self.sample_rate * 2 * 2;

        w.write_all(b"RIFF").map_err(|e| e.to_string())?;
        w.write_all(&riff_size.to_le_bytes())
            .map_err(|e| e.to_string())?;
        w.write_all(b"WAVE").map_err(|e| e.to_string())?;
        w.write_all(b"fmt ").map_err(|e| e.to_string())?;
        w.write_all(&16u32.to_le_bytes())
            .map_err(|e| e.to_string())?;
        w.write_all(&1u16.to_le_bytes())
            .map_err(|e| e.to_string())?; // PCM
        w.write_all(&2u16.to_le_bytes())
            .map_err(|e| e.to_string())?; // stereo
        w.write_all(&self.sample_rate.to_le_bytes())
            .map_err(|e| e.to_string())?;
        w.write_all(&byte_rate.to_le_bytes())
            .map_err(|e| e.to_string())?;
        w.write_all(&4u16.to_le_bytes())
            .map_err(|e| e.to_string())?; // block align
        w.write_all(&16u16.to_le_bytes())
            .map_err(|e| e.to_string())?; // bits per sample
        w.write_all(b"data").map_err(|e| e.to_string())?;
        w.write_all(&data_bytes.to_le_bytes())
            .map_err(|e| e.to_string())?;
        for s in pcm {
            w.write_all(&s.to_le_bytes()).map_err(|e| e.to_string())?;
        }
        w.flush().map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Load a standard RIFF WAV file (16-bit PCM or 32-bit float, mono/stereo) and resample to target_sr.
    pub fn load_wav(path: impl AsRef<Path>, target_sr: u32) -> Result<Self, String> {
        let bytes =
            std::fs::read(path.as_ref()).map_err(|e| format!("read wav: {e}"))?;
        if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err("invalid WAV header".into());
        }
        let mut pos = 12usize;
        let mut audio_fmt = 1u16;
        let mut channels = 2u16;
        let mut sample_rate = target_sr;
        let mut bits_per_sample = 16u16;
        let mut data_slice: Option<&[u8]> = None;

        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            let body_start = pos + 8;
            let body_end = (body_start + len).min(bytes.len());
            if id == b"fmt " && body_end - body_start >= 16 {
                let b = &bytes[body_start..body_end];
                audio_fmt = u16::from_le_bytes([b[0], b[1]]);
                channels = u16::from_le_bytes([b[2], b[3]]).max(1);
                sample_rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]).max(1);
                bits_per_sample = u16::from_le_bytes([b[14], b[15]]);
            } else if id == b"data" {
                data_slice = Some(&bytes[body_start..body_end]);
            }
            pos = body_end + (len & 1);
        }

        let raw = data_slice.ok_or("WAV missing data chunk")?;
        let mut stereo = Vec::new();
        let ch = channels as usize;
        if audio_fmt == 1 && bits_per_sample == 16 {
            let stride = ch * 2;
            for frame in raw.chunks_exact(stride) {
                let l = i16::from_le_bytes([frame[0], frame[1]]) as f32 / 32768.0;
                let r = if ch >= 2 {
                    i16::from_le_bytes([frame[2], frame[3]]) as f32 / 32768.0
                } else {
                    l
                };
                stereo.push(l);
                stereo.push(r);
            }
        } else if audio_fmt == 3 && bits_per_sample == 32 {
            let stride = ch * 4;
            for frame in raw.chunks_exact(stride) {
                let l = f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
                let r = if ch >= 2 {
                    f32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]])
                } else {
                    l
                };
                stereo.push(l);
                stereo.push(r);
            }
        } else {
            return Err(format!(
                "unsupported WAV format={audio_fmt} bits={bits_per_sample}"
            ));
        }

        if sample_rate == target_sr {
            return Ok(Self {
                sample_rate: target_sr,
                samples: stereo,
            });
        }
        // Linear resample to target_sr for exact A/V sync.
        let src_frames = stereo.len() / 2;
        let dst_frames =
            ((src_frames as f64) * (target_sr as f64 / sample_rate as f64)).round() as usize;
        let mut resampled = vec![0.0f32; dst_frames * 2];
        let ratio = sample_rate as f64 / target_sr as f64;
        for i in 0..dst_frames {
            let src_pos = i as f64 * ratio;
            let idx0 = (src_pos.floor() as usize).min(src_frames.saturating_sub(1));
            let idx1 = (idx0 + 1).min(src_frames.saturating_sub(1));
            let frac = (src_pos - idx0 as f64) as f32;
            resampled[i * 2] = stereo[idx0 * 2] * (1.0 - frac) + stereo[idx1 * 2] * frac;
            resampled[i * 2 + 1] =
                stereo[idx0 * 2 + 1] * (1.0 - frac) + stereo[idx1 * 2 + 1] * frac;
        }
        Ok(Self {
            sample_rate: target_sr,
            samples: resampled,
        })
    }
}

/// Mix all tracks in a `Scene` into a frame-accurate 48 kHz stereo `AudioBuffer`.
pub fn mix_scene_audio(scene: &Scene) -> AudioBuffer {
    let exact_dur = scene.total_frames() as f32 / scene.canvas.fps.max(1) as f32;
    let mut master = AudioBuffer::silence(DEFAULT_SAMPLE_RATE, exact_dur);
    if scene.audio.is_empty() {
        return master;
    }

    for (idx, track) in scene.audio.iter().enumerate() {
        let mut clip = render_track(track, exact_dur, DEFAULT_SAMPLE_RATE, idx as u64 + 1);
        if clip.samples.is_empty() {
            continue;
        }
        if let Some(lp) = track.lowpass_hz {
            apply_biquad_lowpass(&mut clip.samples, DEFAULT_SAMPLE_RATE, lp);
        }
        if let Some(hp) = track.highpass_hz {
            apply_biquad_highpass(&mut clip.samples, DEFAULT_SAMPLE_RATE, hp);
        }

        let gain = 10.0f32.powf(track.volume_db / 20.0);
        let pan_ang = (track.pan.clamp(-1.0, 1.0) + 1.0) * 0.5 * FRAC_PI_2;
        let pan_l = pan_ang.cos();
        let pan_r = pan_ang.sin();
        let start_frame = (track.start.max(0.0) * DEFAULT_SAMPLE_RATE as f32).round() as usize;
        let clip_frames = clip.frame_count();
        let master_frames = master.frame_count();
        let fade_in_frames = (track.fade_in.max(0.0) * DEFAULT_SAMPLE_RATE as f32).round() as usize;
        let fade_out_frames =
            (track.fade_out.max(0.0) * DEFAULT_SAMPLE_RATE as f32).round() as usize;

        for f in 0..clip_frames {
            let dst_f = start_frame + f;
            if dst_f >= master_frames {
                break;
            }
            let mut env = 1.0f32;
            if fade_in_frames > 0 && f < fade_in_frames {
                let u = f as f32 / fade_in_frames as f32;
                env *= 0.5 - 0.5 * (std::f32::consts::PI * u).cos();
            }
            if fade_out_frames > 0 && f + fade_out_frames > clip_frames {
                let rem = clip_frames.saturating_sub(f);
                let u = rem as f32 / fade_out_frames as f32;
                env *= 0.5 - 0.5 * (std::f32::consts::PI * u).cos();
            }
            let l = clip.samples[f * 2] * gain * env * pan_l * std::f32::consts::SQRT_2;
            let r = clip.samples[f * 2 + 1] * gain * env * pan_r * std::f32::consts::SQRT_2;
            master.samples[dst_f * 2] += l;
            master.samples[dst_f * 2 + 1] += r;
        }
    }

    // Broadcast soft-knee limiter (preserves dynamic warmth, prevents harsh digital clipping).
    for s in &mut master.samples {
        let a = s.abs();
        if a > 0.85 {
            *s = s.signum() * (0.85 + 0.14 * ((a - 0.85) / 0.14).tanh());
        }
    }

    master
}

fn render_track(track: &AudioTrack, scene_dur: f32, sr: u32, seed: u64) -> AudioBuffer {
    if let Some(ref src) = track.src
        && let Ok(mut buf) = AudioBuffer::load_audio(src, sr)
    {
        if let Some(dur) = track.duration {
            let keep = ((dur.max(0.0) * sr as f32).round() as usize) * 2;
            buf.samples.truncate(keep);
        }
        return buf;
    }

    let Some(synth) = track.synth else {
        return AudioBuffer::silence(sr, 0.0);
    };

    let default_dur = match synth {
        AudioSynthKind::SubHit => 0.75,
        AudioSynthKind::Whoosh => 0.55,
        AudioSynthKind::Chime => 1.10,
        AudioSynthKind::Click => 0.035,
        AudioSynthKind::Pad => (scene_dur - track.start).max(1.0),
        AudioSynthKind::Pulse => (scene_dur - track.start).max(1.0),
        AudioSynthKind::Riser => 1.5,
        AudioSynthKind::Arp => (scene_dur - track.start).max(1.0),
    };
    let dur = track.duration.unwrap_or(default_dur).clamp(0.02, 600.0);
    let frames = (dur * sr as f32).round() as usize;
    let mut samples = vec![0.0f32; frames * 2];
    let inv_sr = 1.0 / sr as f32;
    let base_freq = track.freq.clamp(28.0, 8000.0);

    match synth {
        AudioSynthKind::SubHit => {
            let mut phase = 0.0f32;
            let mut rng = seed ^ 0x51A7;
            for f in 0..frames {
                let t = f as f32 * inv_sr;
                let freq = base_freq * 0.45 + base_freq * 1.4 * (-t * 14.0).exp();
                phase += TAU * freq * inv_sr;
                let body = (phase.sin() * 1.25).tanh() * (-t * 4.2).exp();
                let click = (next_noise(&mut rng) * 0.35 + (t * TAU * 180.0).sin() * 0.4)
                    * (-t * 120.0).exp();
                let v = (body * 0.85 + click * 0.35) * (t / 0.003).min(1.0);
                samples[f * 2] = v;
                samples[f * 2 + 1] = v;
            }
        }
        AudioSynthKind::Whoosh => {
            let mut rng = seed ^ 0x9E37;
            let mut lp_l = 0.0f32;
            let mut lp_r = 0.0f32;
            let mut hp_l = 0.0f32;
            let mut hp_r = 0.0f32;
            for f in 0..frames {
                let u = f as f32 / frames.max(1) as f32;
                let env = (std::f32::consts::PI * u).sin().powf(1.4);
                let cutoff = 0.04 + 0.38 * (std::f32::consts::PI * u).sin();
                let nl = next_noise(&mut rng);
                let nr = next_noise(&mut rng);
                lp_l += cutoff * (nl - lp_l);
                lp_r += cutoff * (nr - lp_r);
                hp_l += 0.015 * (lp_l - hp_l);
                hp_r += 0.015 * (lp_r - hp_r);
                let pan = 0.5 + 0.35 * (u * 2.0 - 1.0);
                samples[f * 2] = (lp_l - hp_l) * env * (1.2 - pan);
                samples[f * 2 + 1] = (lp_r - hp_r) * env * (0.2 + pan);
            }
        }
        AudioSynthKind::Chime => {
            let f0 = if track.freq == 220.0 { 523.25 } else { base_freq };
            for f in 0..frames {
                let t = f as f32 * inv_sr;
                let attack = (t / 0.005).min(1.0);
                let p1 = (TAU * f0 * t).sin() * (-t * 2.6).exp();
                let p2 = (TAU * f0 * 2.0 * t).sin() * 0.42 * (-t * 4.5).exp();
                let p3 = (TAU * f0 * 3.005 * t).sin() * 0.20 * (-t * 6.8).exp();
                let p4 = (TAU * f0 * 5.02 * t).sin() * 0.08 * (-t * 10.0).exp();
                let shimmer = (TAU * (f0 * 1.003) * t).sin() * 0.18 * (-t * 3.0).exp();
                samples[f * 2] = (p1 + p2 + p3 + p4) * attack * 0.55;
                samples[f * 2 + 1] = (p1 + p2 - p3 * 0.8 + p4 + shimmer) * attack * 0.55;
            }
        }
        AudioSynthKind::Click => {
            let mut rng = seed ^ 0xCAFE;
            for f in 0..frames {
                let t = f as f32 * inv_sr;
                let env = (-t * 190.0).exp();
                let tone = (TAU * 1650.0 * t).sin() * 0.65 + (TAU * 3100.0 * t).sin() * 0.25;
                let snap = next_noise(&mut rng) * 0.35 * (-t * 450.0).exp();
                let v = (tone + snap) * env * 0.7;
                samples[f * 2] = v;
                samples[f * 2 + 1] = v;
            }
        }
        AudioSynthKind::Pad => {
            // Warm cinema major-9th / sus2 ambient chord pad
            let root = if track.freq == 220.0 { 110.0 } else { base_freq };
            let ratios = [1.0f32, 1.5, 2.0, 2.25, 3.0];
            for f in 0..frames {
                let t = f as f32 * inv_sr;
                let breathe = 0.75 + 0.25 * (TAU * 0.22 * t).sin();
                let mut l = 0.0f32;
                let mut r = 0.0f32;
                for (i, &rat) in ratios.iter().enumerate() {
                    let detune = 1.0 + (i as f32 - 2.0) * 0.0022;
                    let amp = 0.24 / (1.0 + i as f32 * 0.35);
                    let fl = root * rat * detune;
                    let fr = root * rat / detune;
                    l += (TAU * fl * t).sin() * amp;
                    r += (TAU * fr * t + 0.4 * i as f32).sin() * amp;
                }
                samples[f * 2] = l * breathe;
                samples[f * 2 + 1] = r * breathe;
            }
        }
        AudioSynthKind::Pulse => {
            let bpm = 120.0f32;
            let beat_dur = 60.0 / bpm;
            for f in 0..frames {
                let t = f as f32 * inv_sr;
                let local = t % beat_dur;
                let kick_env = (-local * 14.0).exp();
                let kick_freq = 48.0 + 95.0 * (-local * 38.0).exp();
                let kick = (TAU * kick_freq * local).sin() * kick_env * 0.65;
                let sub = (TAU * base_freq * 0.5 * t).sin() * (0.25 + 0.2 * (-local * 6.0).exp());
                let v = kick + sub;
                samples[f * 2] = v;
                samples[f * 2 + 1] = v;
            }
        }
        AudioSynthKind::Riser => {
            let mut rng = seed ^ 0xBEEF;
            let mut lp = 0.0f32;
            let mut phase = 0.0f32;
            for f in 0..frames {
                let u = f as f32 / frames.max(1) as f32;
                let env = u.powf(1.8);
                let freq = base_freq * (0.5 + 3.0 * u * u);
                phase += TAU * freq * inv_sr;
                let cutoff = 0.02 + 0.45 * u * u;
                lp += cutoff * (next_noise(&mut rng) - lp);
                let v = (phase.sin() * 0.35 + lp * 0.65) * env * 0.7;
                samples[f * 2] = v;
                samples[f * 2 + 1] = v;
            }
        }
        AudioSynthKind::Arp => {
            let notes = [1.0f32, 1.125, 1.25, 1.5, 1.667, 2.0, 1.5, 1.25];
            let step_dur = 0.18f32;
            for f in 0..frames {
                let t = f as f32 * inv_sr;
                let step = (t / step_dur).floor() as usize;
                let local = t - step as f32 * step_dur;
                let freq = base_freq * notes[step % notes.len()];
                let env = (local / 0.008).min(1.0) * (-local * 9.5).exp();
                let v = ((TAU * freq * local).sin() * 0.7
                    + (TAU * freq * 2.0 * local).sin() * 0.22)
                    * env
                    * 0.55;
                let pan = if step % 2 == 0 { 0.35 } else { 0.65 };
                samples[f * 2] = v * (1.2 - pan);
                samples[f * 2 + 1] = v * (0.2 + pan);
            }
        }
    }

    AudioBuffer {
        sample_rate: sr,
        samples,
    }
}

#[inline]
fn next_noise(state: &mut u64) -> f32 {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    let v = ((*state >> 33) as u32) as f32 / (u32::MAX as f32 * 0.5) - 1.0;
    v.clamp(-1.0, 1.0)
}

fn apply_biquad_lowpass(samples: &mut [f32], sr: u32, cutoff_hz: f32) {
    let fc = cutoff_hz.clamp(40.0, sr as f32 * 0.45);
    let w0 = TAU * fc / sr as f32;
    let cos_w0 = w0.cos();
    let alpha = w0.sin() / std::f32::consts::SQRT_2;
    let b0 = (1.0 - cos_w0) * 0.5;
    let b1 = 1.0 - cos_w0;
    let b2 = b0;
    let a0 = 1.0 + alpha;
    let a1 = -2.0 * cos_w0;
    let a2 = 1.0 - alpha;
    run_biquad_stereo(samples, b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0);
}

fn apply_biquad_highpass(samples: &mut [f32], sr: u32, cutoff_hz: f32) {
    let fc = cutoff_hz.clamp(20.0, sr as f32 * 0.45);
    let w0 = TAU * fc / sr as f32;
    let cos_w0 = w0.cos();
    let alpha = w0.sin() / std::f32::consts::SQRT_2;
    let b0 = (1.0 + cos_w0) * 0.5;
    let b1 = -(1.0 + cos_w0);
    let b2 = b0;
    let a0 = 1.0 + alpha;
    let a1 = -2.0 * cos_w0;
    let a2 = 1.0 - alpha;
    run_biquad_stereo(samples, b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0);
}

fn run_biquad_stereo(samples: &mut [f32], b0: f32, b1: f32, b2: f32, a1: f32, a2: f32) {
    let mut x1 = [0.0f32; 2];
    let mut x2 = [0.0f32; 2];
    let mut y1 = [0.0f32; 2];
    let mut y2 = [0.0f32; 2];
    for frame in samples.as_chunks_mut::<2>().0 {
        for ch in 0..2 {
            let x0 = frame[ch];
            let y0 = b0 * x0 + b1 * x1[ch] + b2 * x2[ch] - a1 * y1[ch] - a2 * y2[ch];
            x2[ch] = x1[ch];
            x1[ch] = x0;
            y2[ch] = y1[ch];
            y1[ch] = y0;
            frame[ch] = y0;
        }
    }
}

/// In-place Radix-2 Cooley-Tukey FFT (`re.len()` must be power of two).
fn radix2_fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let ang = -TAU / len as f32;
        let (wlen_im, wlen_re) = ang.sin_cos();
        let half = len >> 1;
        let mut i = 0;
        while i < n {
            let mut wr = 1.0f32;
            let mut wi = 0.0f32;
            for k in 0..half {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + half] * wr - im[i + k + half] * wi;
                let v_im = re[i + k + half] * wi + im[i + k + half] * wr;
                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + half] = u_re - v_re;
                im[i + k + half] = u_im - v_im;
                let next_wr = wr * wlen_re - wi * wlen_im;
                wi = wr * wlen_im + wi * wlen_re;
                wr = next_wr;
            }
            i += len;
        }
        len <<= 1;
    }
}

fn scene_audio_hash(scene: &Scene) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    scene.canvas.duration.to_bits().hash(&mut h);
    for a in &scene.audio {
        a.id.hash(&mut h);
        a.src.hash(&mut h);
        a.synth.map(|s| s as u8).hash(&mut h);
        a.start.to_bits().hash(&mut h);
        a.duration.map(f32::to_bits).hash(&mut h);
        a.freq.to_bits().hash(&mut h);
        a.volume_db.to_bits().hash(&mut h);
        a.pan.to_bits().hash(&mut h);
        a.fade_in.to_bits().hash(&mut h);
        a.fade_out.to_bits().hash(&mut h);
    }
    h.finish()
}

/// Cached scene audio mixer so 60fps audio-reactive visualizers mix audio ONCE per scene.
pub fn mix_scene_audio_cached(scene: &Scene) -> std::sync::Arc<AudioBuffer> {
    use std::collections::HashMap;
    use std::sync::{Arc, OnceLock, RwLock};
    static AUDIO_CACHE: OnceLock<RwLock<HashMap<u64, Arc<AudioBuffer>>>> = OnceLock::new();

    let key = scene_audio_hash(scene);
    let cache = AUDIO_CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(guard) = cache.read()
        && let Some(hit) = guard.get(&key)
    {
        return Arc::clone(hit);
    }
    let mixed = Arc::new(mix_scene_audio(scene));
    if let Ok(mut guard) = cache.write() {
        if guard.len() > 16 {
            guard.clear();
        }
        guard.insert(key, Arc::clone(&mixed));
    }
    mixed
}

/// Cached scene beat/bass/energy analyzer so 60fps `react` expressions run FFT ONCE per scene.
pub fn analyze_scene_beats_cached(scene: &Scene) -> std::sync::Arc<BeatAnalysis> {
    use std::collections::HashMap;
    use std::sync::{Arc, OnceLock, RwLock};
    static BEAT_CACHE: OnceLock<RwLock<HashMap<u64, Arc<BeatAnalysis>>>> = OnceLock::new();

    let key = scene_audio_hash(scene);
    let cache = BEAT_CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(guard) = cache.read()
        && let Some(hit) = guard.get(&key)
    {
        return Arc::clone(hit);
    }
    let mixed = mix_scene_audio_cached(scene);
    let analyzed = Arc::new(mixed.analyze_beats(0.22));
    if let Ok(mut guard) = cache.write() {
        if guard.len() > 16 {
            guard.clear();
        }
        guard.insert(key, Arc::clone(&analyzed));
    }
    analyzed
}

#[cfg(target_os = "macos")]
fn load_audio_extaudiofile_macos(path: &Path, target_sr: u32) -> Result<AudioBuffer, String> {
    use std::ffi::c_void;
    use std::ptr;

    type OSStatus = i32;
    type CFAllocatorRef = *const c_void;
    type CFURLRef = *const c_void;
    type CFTypeRef = *const c_void;
    type ExtAudioFileRef = *mut c_void;

    const K_AUDIO_FORMAT_LINEAR_PCM: u32 = 0x6C70_636D; // 'lpcm'
    const K_AUDIO_FORMAT_FLAG_IS_FLOAT: u32 = 1 << 0;
    const K_AUDIO_FORMAT_FLAG_IS_PACKED: u32 = 1 << 3;
    const K_EXT_AUDIO_FILE_PROP_CLIENT_DATA_FORMAT: u32 = 0x6366_6D74; // 'cfmt'

    #[repr(C)]
    struct AudioStreamBasicDescription {
        sample_rate: f64,
        format_id: u32,
        format_flags: u32,
        bytes_per_packet: u32,
        frames_per_packet: u32,
        bytes_per_frame: u32,
        channels_per_frame: u32,
        bits_per_channel: u32,
        reserved: u32,
    }

    #[repr(C)]
    struct AudioBufferC {
        number_channels: u32,
        data_byte_size: u32,
        data: *mut c_void,
    }

    #[repr(C)]
    struct AudioBufferList1 {
        number_buffers: u32,
        buffers: [AudioBufferC; 1],
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(
            allocator: CFAllocatorRef,
            buffer: *const u8,
            buf_len: isize,
            is_directory: u8,
        ) -> CFURLRef;
        fn CFRelease(cf: CFTypeRef);
    }

    #[link(name = "AudioToolbox", kind = "framework")]
    unsafe extern "C" {
        fn ExtAudioFileOpenURL(url: CFURLRef, out_ext_audio_file: *mut ExtAudioFileRef)
            -> OSStatus;
        fn ExtAudioFileSetProperty(
            in_ext_audio_file: ExtAudioFileRef,
            in_property_id: u32,
            in_property_data_size: u32,
            in_property_data: *const c_void,
        ) -> OSStatus;
        fn ExtAudioFileRead(
            in_ext_audio_file: ExtAudioFileRef,
            io_number_frames: *mut u32,
            io_data: *mut AudioBufferList1,
        ) -> OSStatus;
        fn ExtAudioFileDispose(in_ext_audio_file: ExtAudioFileRef) -> OSStatus;
    }

    let path_bytes = path.as_os_str().as_encoded_bytes();
    if path_bytes.is_empty() {
        return Err("empty audio path".into());
    }
    let url = unsafe {
        CFURLCreateFromFileSystemRepresentation(
            ptr::null(),
            path_bytes.as_ptr(),
            path_bytes.len() as isize,
            0,
        )
    };
    if url.is_null() {
        return Err(format!("invalid audio path: {}", path.display()));
    }

    let mut ext_file: ExtAudioFileRef = ptr::null_mut();
    let st = unsafe { ExtAudioFileOpenURL(url, &mut ext_file) };
    unsafe { CFRelease(url) };
    if st != 0 || ext_file.is_null() {
        return Err(format!(
            "ExtAudioFileOpenURL failed (status={st}) for {}",
            path.display()
        ));
    }

    let client_fmt = AudioStreamBasicDescription {
        sample_rate: target_sr as f64,
        format_id: K_AUDIO_FORMAT_LINEAR_PCM,
        format_flags: K_AUDIO_FORMAT_FLAG_IS_FLOAT | K_AUDIO_FORMAT_FLAG_IS_PACKED,
        bytes_per_packet: 8,
        frames_per_packet: 1,
        bytes_per_frame: 8,
        channels_per_frame: 2,
        bits_per_channel: 32,
        reserved: 0,
    };
    let st = unsafe {
        ExtAudioFileSetProperty(
            ext_file,
            K_EXT_AUDIO_FILE_PROP_CLIENT_DATA_FORMAT,
            std::mem::size_of::<AudioStreamBasicDescription>() as u32,
            (&raw const client_fmt).cast(),
        )
    };
    if st != 0 {
        unsafe { ExtAudioFileDispose(ext_file) };
        return Err(format!("ExtAudioFileSetProperty failed (status={st})"));
    }

    const CHUNK_FRAMES: usize = 4096;
    let mut chunk = vec![0.0f32; CHUNK_FRAMES * 2];
    let mut samples = Vec::new();
    loop {
        let mut n_frames = CHUNK_FRAMES as u32;
        let mut abl = AudioBufferList1 {
            number_buffers: 1,
            buffers: [AudioBufferC {
                number_channels: 2,
                data_byte_size: (CHUNK_FRAMES * 8) as u32,
                data: chunk.as_mut_ptr().cast(),
            }],
        };
        let st = unsafe { ExtAudioFileRead(ext_file, &mut n_frames, &mut abl) };
        if st != 0 {
            unsafe { ExtAudioFileDispose(ext_file) };
            return Err(format!("ExtAudioFileRead failed (status={st})"));
        }
        if n_frames == 0 {
            break;
        }
        samples.extend_from_slice(&chunk[..(n_frames as usize) * 2]);
        if samples.len() >= (target_sr as usize) * 2 * 600 {
            break;
        }
    }
    unsafe { ExtAudioFileDispose(ext_file) };
    Ok(AudioBuffer {
        sample_rate: target_sr,
        samples,
    })
}

#[cfg(not(target_os = "macos"))]
fn load_audio_ffmpeg_fallback(path: &Path, target_sr: u32) -> Result<AudioBuffer, String> {
    let out = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-f",
            "f32le",
            "-ac",
            "2",
            "-ar",
            &target_sr.to_string(),
            "-",
        ])
        .output()
        .map_err(|e| format!("ffmpeg audio decode failed: {e}"))?;
    if !out.status.success() {
        return Err("ffmpeg returned non-zero status".into());
    }
    let samples: Vec<f32> = out
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    Ok(AudioBuffer {
        sample_rate: target_sr,
        samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kyne_core::parse_scene;

    #[test]
    fn mixes_multi_track_synth_audio_with_exact_duration() {
        let scene = parse_scene(
            r#"
            canvas 1920x1080 @60 dur=3.0
            audio bed synth=pad freq=110 vol=-14db fade=0.3:0.5 lowpass=1200
            audio hit synth=sub_hit t=0.2 vol=-4db
            audio sw synth=whoosh t=1.0 dur=0.5 vol=-8db
            audio bell synth=chime t=2.0 freq=587 vol=-8db
            "#,
        )
        .unwrap();
        let buf = mix_scene_audio(&scene);
        assert_eq!(buf.frame_count(), 3 * DEFAULT_SAMPLE_RATE as usize);
        let m = buf.analyze();
        assert!(!m.is_silent, "expected audible mixed audio, rms={}", m.rms_dbfs);
        assert!(m.peak_dbfs <= 0.05, "limiter should prevent clipping, peak={}", m.peak_dbfs);
    }

    #[test]
    fn wav_roundtrip_and_resample() {
        let scene = parse_scene("canvas 640x360 @30 dur=0.5\naudio c synth=chime t=0 vol=-6db").unwrap();
        let buf = mix_scene_audio(&scene);
        let tmp = std::env::temp_dir().join("kyne_test_v05.wav");
        buf.save_wav(&tmp).unwrap();
        let loaded = AudioBuffer::load_wav(&tmp, DEFAULT_SAMPLE_RATE).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(loaded.frame_count(), buf.frame_count());
        assert!(!loaded.analyze().is_silent);
    }

    #[test]
    fn fft_detects_active_audio_energy_and_bands() {
        let scene = parse_scene(
            r#"
            canvas 640x360 @60 dur=1.5
            audio bass synth=pulse freq=110 t=0 dur=1.5 vol=-4db
            audio bell synth=chime freq=880 t=0.4 dur=0.8 vol=-4db
            "#,
        )
        .unwrap();
        let buf = mix_scene_audio_cached(&scene);
        let bands = buf.spectrum_bands_at(0.5, 24, 1.8);
        assert_eq!(bands.len(), 24);
        assert!(bands.iter().any(|&v| v > 0.35), "expected strong FFT bands: {bands:?}");
        let wave = buf.waveform_at(0.5, 32, 1.5);
        assert_eq!(wave.len(), 32);
        assert!(wave.iter().any(|&v| v.abs() > 0.1));
    }

    #[test]
    fn detects_beats_and_estimates_bpm() {
        let scene = parse_scene(
            r#"
            canvas 640x360 @60 dur=3.0
            audio k1 synth=sub_hit freq=60 t=0.50 vol=-3db
            audio k2 synth=sub_hit freq=60 t=1.00 vol=-3db
            audio k3 synth=sub_hit freq=60 t=1.50 vol=-3db
            audio k4 synth=sub_hit freq=60 t=2.00 vol=-3db
            audio k5 synth=sub_hit freq=60 t=2.50 vol=-3db
            "#,
        )
        .unwrap();
        let buf = mix_scene_audio(&scene);
        let (beats, bpm) = buf.detect_beats(0.25);
        assert!(
            beats.len() >= 4,
            "expected >= 4 detected kicks, got {beats:?}"
        );
        let bpm = bpm.expect("estimated BPM present");
        assert!(
            (bpm - 120.0).abs() <= 6.0,
            "expected ~120 BPM for 0.5s kicks, got {bpm}"
        );
    }

    #[test]
    fn beat_analysis_envelopes_peak_on_kicks_and_decay_cleanly() {
        let scene = parse_scene(
            r#"
            canvas 640x360 @60 dur=2.5
            audio k1 synth=sub_hit freq=60 t=0.50 vol=-3db
            audio k2 synth=sub_hit freq=60 t=1.00 vol=-3db
            audio k3 synth=sub_hit freq=60 t=1.50 vol=-3db
            audio k4 synth=sub_hit freq=60 t=2.00 vol=-3db
            "#,
        )
        .unwrap();
        let analysis = analyze_scene_beats_cached(&scene);
        assert!(analysis.beats_sec.len() >= 3);
        let first_bt = analysis.beats_sec[0];
        let on_beat = analysis.beat_energy(first_bt + 0.005, 0.14);
        let off_beat = analysis.beat_energy(first_bt + 0.35, 0.14);
        assert!(
            on_beat > 0.85 && off_beat < 0.20,
            "expected sharp decaying beat pulse: on={on_beat:.3}, off={off_beat:.3}"
        );
        assert!(analysis.bass_energy(first_bt + 0.02, 0.08) > 0.3);
        assert!(analysis.rms_energy(first_bt + 0.02, 0.08) > 0.2);
    }
}
