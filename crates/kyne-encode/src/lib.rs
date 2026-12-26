//! Video/audio container encoding pipeline (MP4 faststart, native VideoToolbox H.264 +
//! AudioToolbox AAC, FFmpeg fallback, PNG sequences). Expanded in v0.6.0.

pub fn available_encoders() -> &'static [&'static str] {
    &["png", "contact-sheet"]
}
