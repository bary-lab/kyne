//! Zero-dependency native hardware video frame decoding (H.264 / HEVC / ProRes MP4/MOV).
//! On macOS, uses Apple AVFoundation (`AVAssetReader` + `AVAssetReaderTrackOutput` -> 32BGRA)
//! via direct Objective-C runtime FFI with automatic hardware seeking & sequential caching.
//! On Linux/Windows, falls back cleanly to system `ffmpeg` if present on PATH.

use crate::assets::RawImageRgba8;
use std::path::Path;
use std::sync::Arc;

#[derive(Debug, Clone, Copy)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub duration_sec: f32,
}

/// Compute target source timestamp (seconds) inside a video clip given timeline time.
pub fn compute_video_sample_time(
    timeline_t: f32,
    layer_start: f32,
    trim_start: f32,
    trim_end: Option<f32>,
    speed: f32,
    loop_video: bool,
    clip_duration: f32,
) -> f32 {
    let start_s = trim_start.clamp(0.0, (clip_duration - 0.02).max(0.0));
    let end_s = trim_end
        .map(|e| e.clamp(start_s + 0.02, clip_duration.max(start_s + 0.02)))
        .unwrap_or_else(|| clip_duration.max(start_s + 0.02));
    let span = (end_s - start_s).max(0.02);
    let local = (timeline_t - layer_start).max(0.0) * speed.max(0.05);
    if loop_video {
        start_s + local.rem_euclid(span)
    } else {
        (start_s + local).min(end_s - 0.002).max(start_s)
    }
}

/// Probe native video dimensions, FPS, and duration without decoding frames.
pub fn probe_video_info(path: &str) -> Option<VideoInfo> {
    if path.is_empty() || !Path::new(path).exists() {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        macos::probe_video_info_macos(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Decode and return the closest video frame at `source_time_sec` as sRGB RGBA8 (`Arc<RawImageRgba8>`).
/// Maintains a per-file sequential hardware decoder with instant seek on backward jumps and
/// zero-copy cache hits when consecutive frames land on the same decoded source frame.
pub fn load_video_frame_rgba8(
    path: &str,
    timeline_t: f32,
    layer_start: f32,
    trim_start: f32,
    trim_end: Option<f32>,
    speed: f32,
    loop_video: bool,
) -> Option<(Arc<RawImageRgba8>, u64)> {
    if path.is_empty() || !Path::new(path).exists() {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        macos::decode_frame_macos(
            path,
            timeline_t,
            layer_start,
            trim_start,
            trim_end,
            speed,
            loop_video,
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        fallback::decode_frame_ffmpeg(
            path,
            timeline_t,
            layer_start,
            trim_start,
            trim_end,
            speed,
            loop_video,
        )
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use std::collections::HashMap;
    use std::ffi::{CString, c_char, c_void};
    use std::ptr;
    use std::sync::{Mutex, OnceLock};

    type Id = *mut c_void;
    type Sel = *const c_void;
    type Class = *const c_void;
    type CFTypeRef = *const c_void;
    type CVPixelBufferRef = *mut c_void;
    type CMSampleBufferRef = *mut c_void;

    const K_CV_PIXEL_FORMAT_32BGRA: i32 = 0x4247_5241; // 'BGRA'
    const K_CV_PIXEL_BUFFER_LOCK_READ_ONLY: u64 = 1;

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct CMTime {
        value: i64,
        timescale: i32,
        flags: u32,
        epoch: i64,
    }

    impl CMTime {
        const POSITIVE_INFINITY: Self = Self {
            value: 0,
            timescale: 0,
            flags: 1 | 4, // kCMTimeFlags_Valid | kCMTimeFlags_PositiveInfinity
            epoch: 0,
        };

        fn from_seconds(sec: f64, timescale: i32) -> Self {
            Self {
                value: (sec.max(0.0) * timescale as f64).round() as i64,
                timescale,
                flags: 1,
                epoch: 0,
            }
        }

        fn to_seconds(self) -> f64 {
            if self.timescale <= 0 || (self.flags & 1) == 0 {
                0.0
            } else {
                self.value as f64 / self.timescale as f64
            }
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CMTimeRange {
        start: CMTime,
        duration: CMTime,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Class;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {}

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeVideo: Id;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: CFTypeRef);
    }

    #[link(name = "CoreMedia", kind = "framework")]
    unsafe extern "C" {
        fn CMSampleBufferGetImageBuffer(sbuf: CMSampleBufferRef) -> CVPixelBufferRef;
        fn CMSampleBufferGetPresentationTimeStamp(sbuf: CMSampleBufferRef) -> CMTime;
    }

    #[link(name = "CoreVideo", kind = "framework")]
    unsafe extern "C" {
        static kCVPixelBufferPixelFormatTypeKey: Id;
        fn CVPixelBufferLockBaseAddress(pb: CVPixelBufferRef, flags: u64) -> i32;
        fn CVPixelBufferUnlockBaseAddress(pb: CVPixelBufferRef, flags: u64) -> i32;
        fn CVPixelBufferGetBaseAddress(pb: CVPixelBufferRef) -> *const u8;
        fn CVPixelBufferGetBytesPerRow(pb: CVPixelBufferRef) -> usize;
        fn CVPixelBufferGetWidth(pb: CVPixelBufferRef) -> usize;
        fn CVPixelBufferGetHeight(pb: CVPixelBufferRef) -> usize;
    }

    #[inline]
    unsafe fn cls(name: &[u8]) -> Class {
        unsafe { objc_getClass(name.as_ptr().cast()) }
    }

    #[inline]
    unsafe fn sel(name: &[u8]) -> Sel {
        unsafe { sel_registerName(name.as_ptr().cast()) }
    }

    #[inline]
    unsafe fn msg0(obj: Id, s: Sel) -> Id {
        let f: unsafe extern "C" fn(Id, Sel) -> Id =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s) }
    }

    #[inline]
    unsafe fn msg1(obj: Id, s: Sel, a1: Id) -> Id {
        let f: unsafe extern "C" fn(Id, Sel, Id) -> Id =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, a1) }
    }

    #[inline]
    unsafe fn msg2(obj: Id, s: Sel, a1: Id, a2: Id) -> Id {
        let f: unsafe extern "C" fn(Id, Sel, Id, Id) -> Id =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(obj, s, a1, a2) }
    }

    unsafe fn ns_string_from_str(s: &str) -> Id {
        let Ok(cstr) = CString::new(s) else {
            return ptr::null_mut();
        };
        let ns_cls = unsafe { cls(b"NSString\0") } as Id;
        let f: unsafe extern "C" fn(Id, Sel, *const c_char) -> Id =
            unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { f(ns_cls, sel(b"stringWithUTF8String:\0"), cstr.as_ptr()) }
    }

    unsafe fn retain(obj: Id) -> Id {
        if obj.is_null() {
            ptr::null_mut()
        } else {
            unsafe { msg0(obj, sel(b"retain\0")) }
        }
    }

    unsafe fn release(obj: Id) {
        if !obj.is_null() {
            let f: unsafe extern "C" fn(Id, Sel) =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            unsafe { f(obj, sel(b"release\0")) };
        }
    }

    struct ActiveReader {
        asset: Id,
        track: Id,
        reader: Id,
        output: Id,
        info: VideoInfo,
        last_pts: f64,
        last_frame: Option<Arc<RawImageRgba8>>,
        last_frame_id: u64,
    }

    // AVAssetReader objects are strictly accessed behind a global Mutex.
    unsafe impl Send for ActiveReader {}

    impl Drop for ActiveReader {
        fn drop(&mut self) {
            unsafe {
                let pool = objc_autoreleasePoolPush();
                if !self.reader.is_null() {
                    let f: unsafe extern "C" fn(Id, Sel) =
                        std::mem::transmute(objc_msgSend as *const ());
                    f(self.reader, sel(b"cancelReading\0"));
                    release(self.reader);
                }
                release(self.output);
                release(self.track);
                release(self.asset);
                objc_autoreleasePoolPop(pool);
            }
        }
    }

    impl ActiveReader {
        fn open(path: &str) -> Option<Self> {
            unsafe {
                let pool = objc_autoreleasePoolPush();
                let res = Self::open_inner(path);
                objc_autoreleasePoolPop(pool);
                res
            }
        }

        unsafe fn open_inner(path: &str) -> Option<Self> {
            let ns_path = unsafe { ns_string_from_str(path) };
            if ns_path.is_null() {
                return None;
            }
            let url_cls = unsafe { cls(b"NSURL\0") } as Id;
            let url = unsafe { msg1(url_cls, sel(b"fileURLWithPath:\0"), ns_path) };
            if url.is_null() {
                return None;
            }
            let asset_cls = unsafe { cls(b"AVURLAsset\0") } as Id;
            let asset = unsafe {
                msg2(
                    asset_cls,
                    sel(b"URLAssetWithURL:options:\0"),
                    url,
                    ptr::null_mut(),
                )
            };
            if asset.is_null() {
                return None;
            }
            let tracks = unsafe { msg1(asset, sel(b"tracksWithMediaType:\0"), AVMediaTypeVideo) };
            if tracks.is_null() {
                return None;
            }
            let count_fn: unsafe extern "C" fn(Id, Sel) -> usize =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            if unsafe { count_fn(tracks, sel(b"count\0")) } == 0 {
                return None;
            }
            let obj_at_fn: unsafe extern "C" fn(Id, Sel, usize) -> Id =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            let track = unsafe { obj_at_fn(tracks, sel(b"objectAtIndex:\0"), 0) };
            if track.is_null() {
                return None;
            }

            let dur_fn: unsafe extern "C" fn(Id, Sel) -> CMTime =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            let dur_cm = unsafe { dur_fn(asset, sel(b"duration\0")) };
            let duration_sec = (dur_cm.to_seconds() as f32).max(0.05);

            let fps_fn: unsafe extern "C" fn(Id, Sel) -> f32 =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            let fps = unsafe { fps_fn(track, sel(b"nominalFrameRate\0")) }.clamp(1.0, 240.0);

            let size_fn: unsafe extern "C" fn(Id, Sel) -> CGSize =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            let nat_sz = unsafe { size_fn(track, sel(b"naturalSize\0")) };
            let width = (nat_sz.width.round() as u32).max(1);
            let height = (nat_sz.height.round() as u32).max(1);

            let mut inst = Self {
                asset: unsafe { retain(asset) },
                track: unsafe { retain(track) },
                reader: ptr::null_mut(),
                output: ptr::null_mut(),
                info: VideoInfo {
                    width,
                    height,
                    fps,
                    duration_sec,
                },
                last_pts: -1e9,
                last_frame: None,
                last_frame_id: 0,
            };
            unsafe { inst.start_reader_at(0.0)? };
            Some(inst)
        }

        unsafe fn start_reader_at(&mut self, start_sec: f64) -> Option<()> {
            if !self.reader.is_null() {
                let cancel_fn: unsafe extern "C" fn(Id, Sel) =
                    unsafe { std::mem::transmute(objc_msgSend as *const ()) };
                unsafe { cancel_fn(self.reader, sel(b"cancelReading\0")) };
                unsafe { release(self.reader) };
                self.reader = ptr::null_mut();
            }
            if !self.output.is_null() {
                unsafe { release(self.output) };
                self.output = ptr::null_mut();
            }

            let reader_cls = unsafe { cls(b"AVAssetReader\0") } as Id;
            let reader_alloc = unsafe { msg0(reader_cls, sel(b"alloc\0")) };
            let mut err: Id = ptr::null_mut();
            let init_reader: unsafe extern "C" fn(Id, Sel, Id, *mut Id) -> Id =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            let reader = unsafe {
                init_reader(
                    reader_alloc,
                    sel(b"initWithAsset:error:\0"),
                    self.asset,
                    &mut err,
                )
            };
            if reader.is_null() {
                return None;
            }

            if start_sec > 0.001 {
                let range = CMTimeRange {
                    start: CMTime::from_seconds(start_sec, 600),
                    duration: CMTime::POSITIVE_INFINITY,
                };
                let set_range: unsafe extern "C" fn(Id, Sel, CMTimeRange) =
                    unsafe { std::mem::transmute(objc_msgSend as *const ()) };
                unsafe { set_range(reader, sel(b"setTimeRange:\0"), range) };
            }

            // Output settings: { kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA) }
            let num_cls = unsafe { cls(b"NSNumber\0") } as Id;
            let num_fn: unsafe extern "C" fn(Id, Sel, i32) -> Id =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            let pix_num =
                unsafe { num_fn(num_cls, sel(b"numberWithInt:\0"), K_CV_PIXEL_FORMAT_32BGRA) };
            let dict_cls = unsafe { cls(b"NSDictionary\0") } as Id;
            let settings = unsafe {
                msg2(
                    dict_cls,
                    sel(b"dictionaryWithObject:forKey:\0"),
                    pix_num,
                    kCVPixelBufferPixelFormatTypeKey,
                )
            };

            let out_cls = unsafe { cls(b"AVAssetReaderTrackOutput\0") } as Id;
            let out_alloc = unsafe { msg0(out_cls, sel(b"alloc\0")) };
            let output = unsafe {
                msg2(
                    out_alloc,
                    sel(b"initWithTrack:outputSettings:\0"),
                    self.track,
                    settings,
                )
            };
            if output.is_null() {
                unsafe { release(reader) };
                return None;
            }
            let set_bool: unsafe extern "C" fn(Id, Sel, bool) =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            unsafe { set_bool(output, sel(b"setAlwaysCopiesSampleData:\0"), false) };

            let add_out: unsafe extern "C" fn(Id, Sel, Id) =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            unsafe { add_out(reader, sel(b"addOutput:\0"), output) };

            let start_fn: unsafe extern "C" fn(Id, Sel) -> bool =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            if !unsafe { start_fn(reader, sel(b"startReading\0")) } {
                unsafe {
                    release(output);
                    release(reader);
                }
                return None;
            }

            self.reader = reader;
            self.output = output;
            self.last_pts = -1e9;
            Some(())
        }

        fn decode_at(&mut self, target_sec: f64) -> Option<(Arc<RawImageRgba8>, u64)> {
            let frame_step = (1.0 / self.info.fps.max(1.0) as f64).clamp(0.004, 0.25);
            // Zero-copy cache hit when target falls within the currently decoded frame interval
            if let Some(ref cached) = self.last_frame
                && target_sec >= self.last_pts - frame_step * 0.55
                && target_sec < self.last_pts + frame_step * 0.65
            {
                return Some((Arc::clone(cached), self.last_frame_id));
            }

            unsafe {
                let pool = objc_autoreleasePoolPush();
                let res = self.decode_at_inner(target_sec, frame_step);
                objc_autoreleasePoolPop(pool);
                res
            }
        }

        unsafe fn decode_at_inner(
            &mut self,
            target_sec: f64,
            frame_step: f64,
        ) -> Option<(Arc<RawImageRgba8>, u64)> {
            // Backward jump OR large forward jump (> 1.5s) -> hardware seek via setTimeRange
            if target_sec < self.last_pts - frame_step * 0.6
                || (self.last_pts >= 0.0 && target_sec - self.last_pts > 1.5)
            {
                unsafe { self.start_reader_at((target_sec - frame_step * 0.5).max(0.0))? };
            }

            let copy_next: unsafe extern "C" fn(Id, Sel) -> CMSampleBufferRef =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            let next_sel = unsafe { sel(b"copyNextSampleBuffer\0") };

            let mut latest_sbuf: CMSampleBufferRef = ptr::null_mut();
            let mut latest_pts = self.last_pts;
            loop {
                let sbuf = unsafe { copy_next(self.output, next_sel) };
                if sbuf.is_null() {
                    break;
                }
                let pts = unsafe { CMSampleBufferGetPresentationTimeStamp(sbuf).to_seconds() };
                if !latest_sbuf.is_null() {
                    unsafe { CFRelease(latest_sbuf.cast()) };
                }
                latest_sbuf = sbuf;
                latest_pts = pts;
                if pts >= target_sec - frame_step * 0.45 {
                    break;
                }
            }

            if !latest_sbuf.is_null() {
                let pb = unsafe { CMSampleBufferGetImageBuffer(latest_sbuf) };
                let decoded = if !pb.is_null() {
                    unsafe { bgra_pixelbuffer_to_rgba8(pb) }
                } else {
                    None
                };
                unsafe { CFRelease(latest_sbuf.cast()) };
                if let Some(img) = decoded {
                    let arc = Arc::new(img);
                    self.last_pts = latest_pts;
                    self.last_frame_id = self.last_frame_id.wrapping_add(1).max(1);
                    self.last_frame = Some(Arc::clone(&arc));
                    return Some((arc, self.last_frame_id));
                }
            }

            // EOF reached — return last valid decoded frame smoothly
            self.last_frame
                .as_ref()
                .map(|f| (Arc::clone(f), self.last_frame_id))
        }
    }

    unsafe fn bgra_pixelbuffer_to_rgba8(pb: CVPixelBufferRef) -> Option<RawImageRgba8> {
        if unsafe { CVPixelBufferLockBaseAddress(pb, K_CV_PIXEL_BUFFER_LOCK_READ_ONLY) } != 0 {
            return None;
        }
        let w = unsafe { CVPixelBufferGetWidth(pb) };
        let h = unsafe { CVPixelBufferGetHeight(pb) };
        let bpr = unsafe { CVPixelBufferGetBytesPerRow(pb) };
        let base = unsafe { CVPixelBufferGetBaseAddress(pb) };
        let out = if !base.is_null() && w > 0 && h > 0 && bpr >= w * 4 {
            let mut rgba = vec![0u8; w * h * 4];
            for y in 0..h {
                let src_row = unsafe { std::slice::from_raw_parts(base.add(y * bpr), w * 4) };
                let dst_row = &mut rgba[y * w * 4..(y + 1) * w * 4];
                for (s, d) in src_row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
                {
                    d[0] = s[2]; // R
                    d[1] = s[1]; // G
                    d[2] = s[0]; // B
                    d[3] = s[3]; // A
                }
            }
            Some(RawImageRgba8 {
                width: w as u32,
                height: h as u32,
                rgba,
            })
        } else {
            None
        };
        unsafe { CVPixelBufferUnlockBaseAddress(pb, K_CV_PIXEL_BUFFER_LOCK_READ_ONLY) };
        out
    }

    fn reader_cache() -> &'static Mutex<HashMap<String, ActiveReader>> {
        static CACHE: OnceLock<Mutex<HashMap<String, ActiveReader>>> = OnceLock::new();
        CACHE.get_or_init(|| Mutex::new(HashMap::new()))
    }

    pub fn probe_video_info_macos(path: &str) -> Option<VideoInfo> {
        let mut map = reader_cache().lock().ok()?;
        if let Some(r) = map.get(path) {
            return Some(r.info);
        }
        let r = ActiveReader::open(path)?;
        let info = r.info;
        if map.len() > 16 {
            map.clear();
        }
        map.insert(path.to_string(), r);
        Some(info)
    }

    pub fn decode_frame_macos(
        path: &str,
        timeline_t: f32,
        layer_start: f32,
        trim_start: f32,
        trim_end: Option<f32>,
        speed: f32,
        loop_video: bool,
    ) -> Option<(Arc<RawImageRgba8>, u64)> {
        let mut map = reader_cache().lock().ok()?;
        if !map.contains_key(path) {
            let r = ActiveReader::open(path)?;
            if map.len() > 16 {
                map.clear();
            }
            map.insert(path.to_string(), r);
        }
        let reader = map.get_mut(path)?;
        let target_t = compute_video_sample_time(
            timeline_t,
            layer_start,
            trim_start,
            trim_end,
            speed,
            loop_video,
            reader.info.duration_sec,
        );
        reader.decode_at(target_t as f64)
    }
}

#[cfg(not(target_os = "macos"))]
mod fallback {
    use super::*;
    use std::process::Command;

    pub fn decode_frame_ffmpeg(
        path: &str,
        timeline_t: f32,
        layer_start: f32,
        trim_start: f32,
        trim_end: Option<f32>,
        speed: f32,
        loop_video: bool,
    ) -> Option<(Arc<RawImageRgba8>, u64)> {
        let t = compute_video_sample_time(
            timeline_t,
            layer_start,
            trim_start,
            trim_end,
            speed,
            loop_video,
            60.0,
        );
        let out = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-ss",
                &format!("{t:.3}"),
                "-i",
                path,
                "-frames:v",
                "1",
                "-pix_fmt",
                "rgba",
                "-f",
                "image2pipe",
                "-vcodec",
                "png",
                "-",
            ])
            .output()
            .ok()?;
        if !out.status.success() || out.stdout.is_empty() {
            return None;
        }
        let img = crate::assets::decode_png_bytes_rgba8(&out.stdout)?;
        Some((Arc::new(img), (t * 1000.0) as u64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framebuffer::FrameBuffer;
    use kyne_core::Rgba8;

    #[test]
    fn computes_looped_and_clamped_video_sample_times() {
        let clamped = compute_video_sample_time(5.0, 0.0, 0.5, Some(2.5), 1.0, false, 10.0);
        assert!((clamped - 2.498).abs() < 0.01, "clamped={clamped}");

        let looped = compute_video_sample_time(3.0, 0.0, 0.5, Some(2.5), 1.0, true, 10.0);
        assert!((looped - 1.5).abs() < 0.01, "looped={looped}");
    }

    #[test]
    fn decodes_in_memory_png_bytes_preserving_alpha() {
        let mut fb = FrameBuffer::new(4, 4);
        fb.clear(Rgba8::new(56, 189, 248, 128).to_linear());
        let png = fb.encode_png_bytes().expect("encode png");
        let raw = crate::assets::decode_png_bytes_rgba8(&png).expect("decode png");
        assert_eq!(raw.width, 4);
        assert_eq!(raw.height, 4);
        assert_eq!(raw.rgba.len(), 64);
        assert!(raw.rgba[3] >= 126 && raw.rgba[3] <= 130);
    }
}
