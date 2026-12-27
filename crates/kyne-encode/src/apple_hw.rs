//! Native zero-dependency Apple Silicon hardware H.264 (VideoToolbox) & AAC-LC (AudioToolbox)
//! encoders via direct C framework FFI — adds < 15 KiB to binary size and 0 external binaries.

#![cfg(target_os = "macos")]

use crate::mp4_mux::{EncodedAudioSample, EncodedVideoSample};
use std::ffi::c_void;
use std::ptr;

type OSStatus = i32;
type CFTypeRef = *const c_void;
type CFAllocatorRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFStringRef = *const c_void;
type CFNumberRef = *const c_void;
type CFBooleanRef = *const c_void;
type CFArrayRef = *const c_void;
type CVPixelBufferRef = *mut c_void;
type CVReturn = i32;
type VTCompressionSessionRef = *mut c_void;
type CMSampleBufferRef = *mut c_void;
type CMFormatDescriptionRef = *const c_void;
type CMBlockBufferRef = *mut c_void;
type AudioConverterRef = *mut c_void;

const K_CM_VIDEO_CODEC_TYPE_H264: u32 = 0x6176_6331; // 'avc1'
const K_CM_VIDEO_CODEC_TYPE_HEVC: u32 = 0x6876_6331; // 'hvc1'
const K_CM_VIDEO_CODEC_TYPE_PRORES_4444: u32 = 0x6170_3468; // 'ap4h'
const K_CV_PIXEL_FORMAT_420V: u32 = 0x3432_3076; // '420v' NV12 video-range BT.709
const K_CV_PIXEL_FORMAT_32BGRA: u32 = 0x4247_5241; // 'BGRA' 32-bit RGBA alpha for ProRes 4444
const K_CF_NUMBER_SINT32_TYPE: isize = 3;
const K_AUDIO_FORMAT_LINEAR_PCM: u32 = 0x6C70_636D; // 'lpcm'
const K_AUDIO_FORMAT_MPEG4_AAC: u32 = 0x6161_6320; // 'aac '
const K_AUDIO_FORMAT_FLAG_IS_FLOAT: u32 = 1 << 0;
const K_AUDIO_FORMAT_FLAG_IS_PACKED: u32 = 1 << 3;
const K_AUDIO_CONVERTER_ENCODE_BIT_RATE: u32 = 0x6272_6174; // 'brat'

#[repr(C)]
#[derive(Clone, Copy)]
struct CMTime {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

impl CMTime {
    const INVALID: Self = Self {
        value: 0,
        timescale: 0,
        flags: 0,
        epoch: 0,
    };

    fn make(value: i64, timescale: i32) -> Self {
        Self {
            value,
            timescale,
            flags: 1, // kCMTimeFlags_Valid
            epoch: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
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
#[derive(Clone, Copy)]
struct AudioBufferC {
    number_channels: u32,
    data_byte_size: u32,
    data: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AudioBufferList1 {
    number_buffers: u32,
    buffers: [AudioBufferC; 1],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AudioStreamPacketDescription {
    start_offset: i64,
    variable_frames_in_packet: u32,
    data_byte_size: u32,
}

type VTCompressionOutputCallback = extern "C" fn(
    output_callback_ref_con: *mut c_void,
    source_frame_ref_con: *mut c_void,
    status: OSStatus,
    info_flags: u32,
    sample_buffer: CMSampleBufferRef,
);

type AudioConverterComplexInputDataProc = extern "C" fn(
    in_audio_converter: AudioConverterRef,
    io_number_data_packets: *mut u32,
    io_data: *mut AudioBufferList1,
    out_data_packet_description: *mut *mut AudioStreamPacketDescription,
    in_user_data: *mut c_void,
) -> OSStatus;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanFalse: CFBooleanRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFNumberCreate(
        allocator: CFAllocatorRef,
        the_type: isize,
        value_ptr: *const c_void,
    ) -> CFNumberRef;
    fn CFArrayGetCount(the_array: CFArrayRef) -> isize;
    fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: isize) -> *const c_void;
    fn CFDictionaryContainsKey(the_dict: CFDictionaryRef, key: *const c_void) -> u8;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVImageBufferColorPrimariesKey: CFStringRef;
    static kCVImageBufferColorPrimaries_ITU_R_709_2: CFStringRef;
    static kCVImageBufferTransferFunctionKey: CFStringRef;
    static kCVImageBufferTransferFunction_ITU_R_709_2: CFStringRef;
    static kCVImageBufferYCbCrMatrixKey: CFStringRef;
    static kCVImageBufferYCbCrMatrix_ITU_R_709_2: CFStringRef;
    fn CVPixelBufferCreate(
        allocator: CFAllocatorRef,
        width: usize,
        height: usize,
        pixel_format_type: u32,
        pixel_buffer_attributes: CFDictionaryRef,
        pixel_buffer_out: *mut CVPixelBufferRef,
    ) -> CVReturn;
    fn CVBufferSetAttachment(
        buffer: CVPixelBufferRef,
        key: CFStringRef,
        value: CFTypeRef,
        attachment_mode: u32,
    );
    fn CVPixelBufferLockBaseAddress(pixel_buffer: CVPixelBufferRef, lock_flags: u64) -> CVReturn;
    fn CVPixelBufferUnlockBaseAddress(pixel_buffer: CVPixelBufferRef, unlock_flags: u64) -> CVReturn;
    fn CVPixelBufferGetBaseAddress(pixel_buffer: CVPixelBufferRef) -> *mut u8;
    fn CVPixelBufferGetBytesPerRow(pixel_buffer: CVPixelBufferRef) -> usize;
    fn CVPixelBufferGetBaseAddressOfPlane(
        pixel_buffer: CVPixelBufferRef,
        plane_index: usize,
    ) -> *mut u8;
    fn CVPixelBufferGetBytesPerRowOfPlane(
        pixel_buffer: CVPixelBufferRef,
        plane_index: usize,
    ) -> usize;
    fn CVPixelBufferRelease(texture: CVPixelBufferRef);
}

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    static kCMSampleAttachmentKey_NotSync: CFStringRef;
    fn CMSampleBufferGetFormatDescription(sbuf: CMSampleBufferRef) -> CMFormatDescriptionRef;
    fn CMSampleBufferGetDataBuffer(sbuf: CMSampleBufferRef) -> CMBlockBufferRef;
    fn CMSampleBufferGetSampleAttachmentsArray(
        sbuf: CMSampleBufferRef,
        create_if_necessary: u8,
    ) -> CFArrayRef;
    fn CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
        video_desc: CMFormatDescriptionRef,
        parameter_set_index: usize,
        parameter_set_pointer_out: *mut *const u8,
        parameter_set_size_out: *mut usize,
        parameter_set_count_out: *mut usize,
        nal_unit_header_length_out: *mut i32,
    ) -> OSStatus;
    fn CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(
        video_desc: CMFormatDescriptionRef,
        parameter_set_index: usize,
        parameter_set_pointer_out: *mut *const u8,
        parameter_set_size_out: *mut usize,
        parameter_set_count_out: *mut usize,
        nal_unit_header_length_out: *mut i32,
    ) -> OSStatus;
    fn CMBlockBufferGetDataLength(the_buffer: CMBlockBufferRef) -> usize;
    fn CMBlockBufferCopyDataBytes(
        the_source_buffer: CMBlockBufferRef,
        offset_to_data: usize,
        data_length: usize,
        destination: *mut u8,
    ) -> OSStatus;
}

#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    static kVTCompressionPropertyKey_RealTime: CFStringRef;
    static kVTCompressionPropertyKey_AllowFrameReordering: CFStringRef;
    static kVTCompressionPropertyKey_AverageBitRate: CFStringRef;
    static kVTCompressionPropertyKey_MaxKeyFrameInterval: CFStringRef;
    static kVTCompressionPropertyKey_ProfileLevel: CFStringRef;
    static kVTProfileLevel_H264_High_AutoLevel: CFStringRef;
    static kVTProfileLevel_HEVC_Main_AutoLevel: CFStringRef;
    static kVTCompressionPropertyKey_ColorPrimaries: CFStringRef;
    static kVTCompressionPropertyKey_TransferFunction: CFStringRef;
    static kVTCompressionPropertyKey_YCbCrMatrix: CFStringRef;
    fn VTCompressionSessionCreate(
        allocator: CFAllocatorRef,
        width: i32,
        height: i32,
        codec_type: u32,
        encoder_specification: CFDictionaryRef,
        source_image_buffer_attributes: CFDictionaryRef,
        compressed_data_allocator: CFAllocatorRef,
        output_callback: VTCompressionOutputCallback,
        output_callback_ref_con: *mut c_void,
        compression_session_out: *mut VTCompressionSessionRef,
    ) -> OSStatus;
    fn VTSessionSetProperty(
        session: VTCompressionSessionRef,
        property_key: CFStringRef,
        property_value: CFTypeRef,
    ) -> OSStatus;
    fn VTCompressionSessionPrepareToEncodeFrames(session: VTCompressionSessionRef) -> OSStatus;
    fn VTCompressionSessionEncodeFrame(
        session: VTCompressionSessionRef,
        image_buffer: CVPixelBufferRef,
        presentation_time_stamp: CMTime,
        duration: CMTime,
        frame_properties: CFDictionaryRef,
        source_frame_ref_con: *mut c_void,
        info_flags_out: *mut u32,
    ) -> OSStatus;
    fn VTCompressionSessionCompleteFrames(
        session: VTCompressionSessionRef,
        complete_until_presentation_time_stamp: CMTime,
    ) -> OSStatus;
    fn VTCompressionSessionInvalidate(session: VTCompressionSessionRef);
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioConverterNew(
        in_source_format: *const AudioStreamBasicDescription,
        in_destination_format: *const AudioStreamBasicDescription,
        out_audio_converter: *mut AudioConverterRef,
    ) -> OSStatus;
    fn AudioConverterSetProperty(
        in_audio_converter: AudioConverterRef,
        in_property_id: u32,
        in_property_data_size: u32,
        in_property_data: *const c_void,
    ) -> OSStatus;
    fn AudioConverterFillComplexBuffer(
        in_audio_converter: AudioConverterRef,
        in_input_data_proc: AudioConverterComplexInputDataProc,
        in_input_data_proc_user_data: *mut c_void,
        io_output_data_packet_size: *mut u32,
        out_output_data: *mut AudioBufferList1,
        out_packet_description: *mut AudioStreamPacketDescription,
    ) -> OSStatus;
    fn AudioConverterDispose(in_audio_converter: AudioConverterRef) -> OSStatus;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VtCodecMode {
    H264,
    Hevc,
    ProRes4444,
}

struct VtCollector {
    mode: VtCodecMode,
    vps: Vec<u8>,
    sps: Vec<u8>,
    pps: Vec<u8>,
    samples: Vec<EncodedVideoSample>,
    error: Option<String>,
}

extern "C" fn vt_output_callback(
    output_callback_ref_con: *mut c_void,
    _source_frame_ref_con: *mut c_void,
    status: OSStatus,
    _info_flags: u32,
    sample_buffer: CMSampleBufferRef,
) {
    if output_callback_ref_con.is_null() {
        return;
    }
    let collector = unsafe { &mut *(output_callback_ref_con as *mut VtCollector) };
    if status != 0 {
        collector.error = Some(format!("VideoToolbox callback status={status}"));
        return;
    }
    if sample_buffer.is_null() {
        return;
    }

    unsafe {
        if collector.mode != VtCodecMode::ProRes4444
            && (collector.sps.is_empty() || collector.pps.is_empty())
        {
            let desc = CMSampleBufferGetFormatDescription(sample_buffer);
            if !desc.is_null() {
                let mut ptr_out: *const u8 = ptr::null();
                let mut len_out: usize = 0;
                let mut count_out: usize = 0;
                let mut nal_len: i32 = 0;
                if collector.mode == VtCodecMode::Hevc {
                    if CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(
                        desc,
                        0,
                        &mut ptr_out,
                        &mut len_out,
                        &mut count_out,
                        &mut nal_len,
                    ) == 0
                        && !ptr_out.is_null()
                        && len_out > 0
                    {
                        collector.vps = std::slice::from_raw_parts(ptr_out, len_out).to_vec();
                    }
                    if CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(
                        desc,
                        1,
                        &mut ptr_out,
                        &mut len_out,
                        &mut count_out,
                        &mut nal_len,
                    ) == 0
                        && !ptr_out.is_null()
                        && len_out > 0
                    {
                        collector.sps = std::slice::from_raw_parts(ptr_out, len_out).to_vec();
                    }
                    if CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(
                        desc,
                        2,
                        &mut ptr_out,
                        &mut len_out,
                        &mut count_out,
                        &mut nal_len,
                    ) == 0
                        && !ptr_out.is_null()
                        && len_out > 0
                    {
                        collector.pps = std::slice::from_raw_parts(ptr_out, len_out).to_vec();
                    }
                } else {
                    if CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                        desc,
                        0,
                        &mut ptr_out,
                        &mut len_out,
                        &mut count_out,
                        &mut nal_len,
                    ) == 0
                        && !ptr_out.is_null()
                        && len_out > 0
                    {
                        collector.sps = std::slice::from_raw_parts(ptr_out, len_out).to_vec();
                    }
                    if CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                        desc,
                        1,
                        &mut ptr_out,
                        &mut len_out,
                        &mut count_out,
                        &mut nal_len,
                    ) == 0
                        && !ptr_out.is_null()
                        && len_out > 0
                    {
                        collector.pps = std::slice::from_raw_parts(ptr_out, len_out).to_vec();
                    }
                }
            }
        }

        let mut is_sync = true;
        let attach = CMSampleBufferGetSampleAttachmentsArray(sample_buffer, 0);
        if !attach.is_null() && CFArrayGetCount(attach) > 0 {
            let dict = CFArrayGetValueAtIndex(attach, 0) as CFDictionaryRef;
            if !dict.is_null() && CFDictionaryContainsKey(dict, kCMSampleAttachmentKey_NotSync as _) != 0
            {
                is_sync = false;
            }
        }

        let block = CMSampleBufferGetDataBuffer(sample_buffer);
        if !block.is_null() {
            let total_len = CMBlockBufferGetDataLength(block);
            if total_len > 0 {
                let mut data = vec![0u8; total_len];
                if CMBlockBufferCopyDataBytes(block, 0, total_len, data.as_mut_ptr()) == 0 {
                    collector.samples.push(EncodedVideoSample { data, is_sync });
                }
            }
        }
    }
}

pub struct VideoToolboxH264Encoder {
    session: VTCompressionSessionRef,
    collector: Box<VtCollector>,
    mode: VtCodecMode,
    width: u32,
    height: u32,
    fps: u32,
    frame_index: i64,
}

// Exclusive single-thread ownership when moved onto the pipelined encoder worker thread.
unsafe impl Send for VideoToolboxH264Encoder {}

pub struct EncodedH264Stream {
    pub vps: Vec<u8>,
    pub sps: Vec<u8>,
    pub pps: Vec<u8>,
    pub samples: Vec<EncodedVideoSample>,
}

impl VideoToolboxH264Encoder {
    pub fn new(width: u32, height: u32, fps: u32, bitrate_bps: i32) -> Result<Self, String> {
        Self::new_with_mode(width, height, fps, bitrate_bps, VtCodecMode::H264)
    }

    pub fn new_with_mode(
        width: u32,
        height: u32,
        fps: u32,
        bitrate_bps: i32,
        mode: VtCodecMode,
    ) -> Result<Self, String> {
        let mut collector = Box::new(VtCollector {
            mode,
            vps: Vec::new(),
            sps: Vec::new(),
            pps: Vec::new(),
            samples: Vec::new(),
            error: None,
        });
        let collector_ptr: *mut VtCollector = &mut *collector;
        let mut session: VTCompressionSessionRef = ptr::null_mut();

        unsafe {
            let codec_fourcc = match mode {
                VtCodecMode::H264 => K_CM_VIDEO_CODEC_TYPE_H264,
                VtCodecMode::Hevc => K_CM_VIDEO_CODEC_TYPE_HEVC,
                VtCodecMode::ProRes4444 => K_CM_VIDEO_CODEC_TYPE_PRORES_4444,
            };
            let status = VTCompressionSessionCreate(
                ptr::null(),
                width as i32,
                height as i32,
                codec_fourcc,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                vt_output_callback,
                collector_ptr as *mut c_void,
                &mut session,
            );
            if status != 0 || session.is_null() {
                return Err(format!("VTCompressionSessionCreate failed ({status})"));
            }

            let _ = VTSessionSetProperty(
                session,
                kVTCompressionPropertyKey_RealTime,
                kCFBooleanFalse as CFTypeRef,
            );
            let _ = VTSessionSetProperty(
                session,
                kVTCompressionPropertyKey_ColorPrimaries,
                kCVImageBufferColorPrimaries_ITU_R_709_2 as CFTypeRef,
            );
            let _ = VTSessionSetProperty(
                session,
                kVTCompressionPropertyKey_TransferFunction,
                kCVImageBufferTransferFunction_ITU_R_709_2 as CFTypeRef,
            );
            let _ = VTSessionSetProperty(
                session,
                kVTCompressionPropertyKey_YCbCrMatrix,
                kCVImageBufferYCbCrMatrix_ITU_R_709_2 as CFTypeRef,
            );

            if mode != VtCodecMode::ProRes4444 {
                let _ = VTSessionSetProperty(
                    session,
                    kVTCompressionPropertyKey_AllowFrameReordering,
                    kCFBooleanFalse as CFTypeRef,
                );
                let profile = if mode == VtCodecMode::Hevc {
                    kVTProfileLevel_HEVC_Main_AutoLevel
                } else {
                    kVTProfileLevel_H264_High_AutoLevel
                };
                let _ = VTSessionSetProperty(
                    session,
                    kVTCompressionPropertyKey_ProfileLevel,
                    profile as CFTypeRef,
                );

                let br_num = CFNumberCreate(
                    ptr::null(),
                    K_CF_NUMBER_SINT32_TYPE,
                    (&bitrate_bps as *const i32) as *const c_void,
                );
                if !br_num.is_null() {
                    let _ = VTSessionSetProperty(
                        session,
                        kVTCompressionPropertyKey_AverageBitRate,
                        br_num as CFTypeRef,
                    );
                    CFRelease(br_num as CFTypeRef);
                }

                let gop: i32 = (fps.max(1) * 2) as i32;
                let gop_num = CFNumberCreate(
                    ptr::null(),
                    K_CF_NUMBER_SINT32_TYPE,
                    (&gop as *const i32) as *const c_void,
                );
                if !gop_num.is_null() {
                    let _ = VTSessionSetProperty(
                        session,
                        kVTCompressionPropertyKey_MaxKeyFrameInterval,
                        gop_num as CFTypeRef,
                    );
                    CFRelease(gop_num as CFTypeRef);
                }
            }

            let prep = VTCompressionSessionPrepareToEncodeFrames(session);
            if prep != 0 {
                VTCompressionSessionInvalidate(session);
                CFRelease(session as CFTypeRef);
                return Err(format!("VTCompressionSessionPrepareToEncodeFrames failed ({prep})"));
            }
        }

        Ok(Self {
            session,
            collector,
            mode,
            width,
            height,
            fps: fps.max(1),
            frame_index: 0,
        })
    }

    /// Encode a pre-packed BT.709 NV12 frame (`width*height*3/2` bytes) directly from GPU
    /// with ZERO CPU color-space conversion (pure plane memcpy -> Apple MediaEngine HW!).
    pub fn push_nv12_frame(&mut self, nv12: &[u8]) -> Result<(), String> {
        let w = self.width as usize;
        let h = self.height as usize;
        let y_bytes = w * h;
        let uv_bytes = y_bytes / 2;
        if nv12.len() < y_bytes + uv_bytes {
            return Err("NV12 buffer smaller than frame dimensions".into());
        }

        let mut pb: CVPixelBufferRef = ptr::null_mut();
        unsafe {
            let st = CVPixelBufferCreate(
                ptr::null(),
                w,
                h,
                K_CV_PIXEL_FORMAT_420V,
                ptr::null(),
                &mut pb,
            );
            if st != 0 || pb.is_null() {
                return Err(format!("CVPixelBufferCreate failed ({st})"));
            }
            CVBufferSetAttachment(
                pb,
                kCVImageBufferColorPrimariesKey,
                kCVImageBufferColorPrimaries_ITU_R_709_2 as CFTypeRef,
                1,
            );
            CVBufferSetAttachment(
                pb,
                kCVImageBufferTransferFunctionKey,
                kCVImageBufferTransferFunction_ITU_R_709_2 as CFTypeRef,
                1,
            );
            CVBufferSetAttachment(
                pb,
                kCVImageBufferYCbCrMatrixKey,
                kCVImageBufferYCbCrMatrix_ITU_R_709_2 as CFTypeRef,
                1,
            );

            CVPixelBufferLockBaseAddress(pb, 0);
            let y_base = CVPixelBufferGetBaseAddressOfPlane(pb, 0);
            let y_stride = CVPixelBufferGetBytesPerRowOfPlane(pb, 0);
            let uv_base = CVPixelBufferGetBaseAddressOfPlane(pb, 1);
            let uv_stride = CVPixelBufferGetBytesPerRowOfPlane(pb, 1);

            if !y_base.is_null() && !uv_base.is_null() {
                if y_stride == w {
                    ptr::copy_nonoverlapping(nv12.as_ptr(), y_base, y_bytes);
                } else {
                    for row in 0..h {
                        ptr::copy_nonoverlapping(
                            nv12.as_ptr().add(row * w),
                            y_base.add(row * y_stride),
                            w,
                        );
                    }
                }
                let uv_src = nv12.as_ptr().add(y_bytes);
                let half_h = h / 2;
                if uv_stride == w {
                    ptr::copy_nonoverlapping(uv_src, uv_base, uv_bytes);
                } else {
                    for row in 0..half_h {
                        ptr::copy_nonoverlapping(
                            uv_src.add(row * w),
                            uv_base.add(row * uv_stride),
                            w,
                        );
                    }
                }
            }
            CVPixelBufferUnlockBaseAddress(pb, 0);

            let pts = CMTime::make(self.frame_index * 1000, (self.fps * 1000) as i32);
            let dur = CMTime::make(1000, (self.fps * 1000) as i32);
            let mut flags_out: u32 = 0;
            let enc = VTCompressionSessionEncodeFrame(
                self.session,
                pb,
                pts,
                dur,
                ptr::null(),
                ptr::null_mut(),
                &mut flags_out,
            );
            CVPixelBufferRelease(pb);
            if enc != 0 {
                return Err(format!("VTCompressionSessionEncodeFrame failed ({enc})"));
            }
        }
        self.frame_index += 1;
        Ok(())
    }

    /// Encode one sRGB RGBA8 frame directly via hardware VideoToolbox (zero RGB24 copy!).
    /// For ProRes 4444 (`ap4h`), uploads 32-bit BGRA preserving the full alpha channel.
    pub fn push_rgba8_frame(&mut self, rgba8: &[u8]) -> Result<(), String> {
        let w = self.width as usize;
        let h = self.height as usize;
        if rgba8.len() < w * h * 4 {
            return Err("RGBA8 buffer smaller than frame dimensions".into());
        }

        let mut pb: CVPixelBufferRef = ptr::null_mut();
        unsafe {
            let pix_fmt = if self.mode == VtCodecMode::ProRes4444 {
                K_CV_PIXEL_FORMAT_32BGRA
            } else {
                K_CV_PIXEL_FORMAT_420V
            };
            let st = CVPixelBufferCreate(ptr::null(), w, h, pix_fmt, ptr::null(), &mut pb);
            if st != 0 || pb.is_null() {
                return Err(format!("CVPixelBufferCreate failed ({st})"));
            }
            CVBufferSetAttachment(
                pb,
                kCVImageBufferColorPrimariesKey,
                kCVImageBufferColorPrimaries_ITU_R_709_2 as CFTypeRef,
                1,
            );
            CVBufferSetAttachment(
                pb,
                kCVImageBufferTransferFunctionKey,
                kCVImageBufferTransferFunction_ITU_R_709_2 as CFTypeRef,
                1,
            );
            CVBufferSetAttachment(
                pb,
                kCVImageBufferYCbCrMatrixKey,
                kCVImageBufferYCbCrMatrix_ITU_R_709_2 as CFTypeRef,
                1,
            );

            CVPixelBufferLockBaseAddress(pb, 0);
            if self.mode == VtCodecMode::ProRes4444 {
                let base = CVPixelBufferGetBaseAddress(pb);
                let bpr = CVPixelBufferGetBytesPerRow(pb);
                if !base.is_null() && bpr >= w * 4 {
                    for y in 0..h {
                        let src_row = &rgba8[y * w * 4..(y + 1) * w * 4];
                        let dst_row = std::slice::from_raw_parts_mut(base.add(y * bpr), w * 4);
                        for (s, d) in src_row
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
                        {
                            d[0] = s[2]; // B
                            d[1] = s[1]; // G
                            d[2] = s[0]; // R
                            d[3] = s[3]; // A (preserved for ProRes 4444 alpha!)
                        }
                    }
                }
            } else {
                let y_base = CVPixelBufferGetBaseAddressOfPlane(pb, 0);
                let y_stride = CVPixelBufferGetBytesPerRowOfPlane(pb, 0);
                let uv_base = CVPixelBufferGetBaseAddressOfPlane(pb, 1);
                let uv_stride = CVPixelBufferGetBytesPerRowOfPlane(pb, 1);

                if !y_base.is_null() && !uv_base.is_null() {
                    rgba8_to_nv12_bt709(rgba8, w, h, y_base, y_stride, uv_base, uv_stride);
                }
            }
            CVPixelBufferUnlockBaseAddress(pb, 0);

            let pts = CMTime::make(self.frame_index * 1000, (self.fps * 1000) as i32);
            let dur = CMTime::make(1000, (self.fps * 1000) as i32);
            let mut flags_out: u32 = 0;
            let enc = VTCompressionSessionEncodeFrame(
                self.session,
                pb,
                pts,
                dur,
                ptr::null(),
                ptr::null_mut(),
                &mut flags_out,
            );
            CVPixelBufferRelease(pb);
            if enc != 0 {
                return Err(format!("VTCompressionSessionEncodeFrame failed ({enc})"));
            }
        }
        self.frame_index += 1;
        Ok(())
    }

    /// Encode one sRGB RGB24 frame via hardware VideoToolbox using exact Rec.709 NV12 conversion.
    pub fn push_rgb24_frame(&mut self, rgb24: &[u8]) -> Result<(), String> {
        let w = self.width as usize;
        let h = self.height as usize;
        if rgb24.len() < w * h * 3 {
            return Err("RGB24 buffer smaller than frame dimensions".into());
        }

        let mut pb: CVPixelBufferRef = ptr::null_mut();
        unsafe {
            let st = CVPixelBufferCreate(
                ptr::null(),
                w,
                h,
                K_CV_PIXEL_FORMAT_420V,
                ptr::null(),
                &mut pb,
            );
            if st != 0 || pb.is_null() {
                return Err(format!("CVPixelBufferCreate failed ({st})"));
            }
            CVBufferSetAttachment(
                pb,
                kCVImageBufferColorPrimariesKey,
                kCVImageBufferColorPrimaries_ITU_R_709_2 as CFTypeRef,
                1,
            );
            CVBufferSetAttachment(
                pb,
                kCVImageBufferTransferFunctionKey,
                kCVImageBufferTransferFunction_ITU_R_709_2 as CFTypeRef,
                1,
            );
            CVBufferSetAttachment(
                pb,
                kCVImageBufferYCbCrMatrixKey,
                kCVImageBufferYCbCrMatrix_ITU_R_709_2 as CFTypeRef,
                1,
            );

            CVPixelBufferLockBaseAddress(pb, 0);
            let y_base = CVPixelBufferGetBaseAddressOfPlane(pb, 0);
            let y_stride = CVPixelBufferGetBytesPerRowOfPlane(pb, 0);
            let uv_base = CVPixelBufferGetBaseAddressOfPlane(pb, 1);
            let uv_stride = CVPixelBufferGetBytesPerRowOfPlane(pb, 1);

            if !y_base.is_null() && !uv_base.is_null() {
                rgb24_to_nv12_bt709(rgb24, w, h, y_base, y_stride, uv_base, uv_stride);
            }
            CVPixelBufferUnlockBaseAddress(pb, 0);

            let pts = CMTime::make(self.frame_index * 1000, (self.fps * 1000) as i32);
            let dur = CMTime::make(1000, (self.fps * 1000) as i32);
            let mut flags_out: u32 = 0;
            let enc = VTCompressionSessionEncodeFrame(
                self.session,
                pb,
                pts,
                dur,
                ptr::null(),
                ptr::null_mut(),
                &mut flags_out,
            );
            CVPixelBufferRelease(pb);
            if enc != 0 {
                return Err(format!("VTCompressionSessionEncodeFrame failed ({enc})"));
            }
        }
        self.frame_index += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Result<EncodedH264Stream, String> {
        unsafe {
            let st = VTCompressionSessionCompleteFrames(self.session, CMTime::INVALID);
            VTCompressionSessionInvalidate(self.session);
            CFRelease(self.session as CFTypeRef);
            self.session = ptr::null_mut();
            if st != 0 {
                return Err(format!("VTCompressionSessionCompleteFrames failed ({st})"));
            }
        }
        if let Some(err) = self.collector.error.take() {
            return Err(err);
        }
        Ok(EncodedH264Stream {
            vps: std::mem::take(&mut self.collector.vps),
            sps: std::mem::take(&mut self.collector.sps),
            pps: std::mem::take(&mut self.collector.pps),
            samples: std::mem::take(&mut self.collector.samples),
        })
    }
}

impl Drop for VideoToolboxH264Encoder {
    fn drop(&mut self) {
        if !self.session.is_null() {
            unsafe {
                VTCompressionSessionInvalidate(self.session);
                CFRelease(self.session as CFTypeRef);
            }
            self.session = ptr::null_mut();
        }
    }
}

/// Exact integer BT.709 video-range RGBA8 -> NV12 (4:2:0 semi-planar) conversion (fast 4-byte aligned!).
unsafe fn rgba8_to_nv12_bt709(
    rgba: &[u8],
    w: usize,
    h: usize,
    y_base: *mut u8,
    y_stride: usize,
    uv_base: *mut u8,
    uv_stride: usize,
) {
    for row in 0..h {
        let src_row = &rgba[row * w * 4..(row + 1) * w * 4];
        let y_dst = unsafe { std::slice::from_raw_parts_mut(y_base.add(row * y_stride), w) };
        for (x, px) in src_row.as_chunks::<4>().0.iter().enumerate() {
            let r = px[0] as i32;
            let g = px[1] as i32;
            let b = px[2] as i32;
            y_dst[x] = (16 + ((47 * r + 157 * g + 16 * b + 128) >> 8)).clamp(16, 235) as u8;
        }
    }
    let half_h = h / 2;
    let half_w = w / 2;
    for cy in 0..half_h {
        let r0 = &rgba[(cy * 2) * w * 4..(cy * 2 + 1) * w * 4];
        let r1 = &rgba[(cy * 2 + 1) * w * 4..(cy * 2 + 2) * w * 4];
        let uv_dst =
            unsafe { std::slice::from_raw_parts_mut(uv_base.add(cy * uv_stride), half_w * 2) };
        for cx in 0..half_w {
            let o0 = cx * 8;
            let r = (r0[o0] as i32 + r0[o0 + 4] as i32 + r1[o0] as i32 + r1[o0 + 4] as i32 + 2) >> 2;
            let g = (r0[o0 + 1] as i32
                + r0[o0 + 5] as i32
                + r1[o0 + 1] as i32
                + r1[o0 + 5] as i32
                + 2)
                >> 2;
            let b = (r0[o0 + 2] as i32
                + r0[o0 + 6] as i32
                + r1[o0 + 2] as i32
                + r1[o0 + 6] as i32
                + 2)
                >> 2;
            let cb = 128 + ((-26 * r - 87 * g + 112 * b + 128) >> 8);
            let cr = 128 + ((112 * r - 102 * g - 10 * b + 128) >> 8);
            uv_dst[cx * 2] = cb.clamp(16, 240) as u8;
            uv_dst[cx * 2 + 1] = cr.clamp(16, 240) as u8;
        }
    }
}

/// Exact integer BT.709 video-range RGB24 -> NV12 (4:2:0 semi-planar) conversion.
unsafe fn rgb24_to_nv12_bt709(
    rgb: &[u8],
    w: usize,
    h: usize,
    y_base: *mut u8,
    y_stride: usize,
    uv_base: *mut u8,
    uv_stride: usize,
) {
    // BT.709 limited range (16..235 Y, 16..240 CbCr) fixed-point scaled by 256:
    // Y  =  16 + ( 47*R + 157*G +  16*B + 128) >> 8
    // Cb = 128 + (-26*R -  87*G + 112*B + 128) >> 8
    // Cr = 128 + (112*R - 102*G -  10*B + 128) >> 8
    for row in 0..h {
        let src_row = &rgb[row * w * 3..(row + 1) * w * 3];
        let y_dst = unsafe { std::slice::from_raw_parts_mut(y_base.add(row * y_stride), w) };
        for (x, px) in src_row.as_chunks::<3>().0.iter().enumerate() {
            let r = px[0] as i32;
            let g = px[1] as i32;
            let b = px[2] as i32;
            let y = 16 + ((47 * r + 157 * g + 16 * b + 128) >> 8);
            y_dst[x] = y.clamp(16, 235) as u8;
        }
    }

    let half_h = h / 2;
    let half_w = w / 2;
    for cy in 0..half_h {
        let r0 = &rgb[(cy * 2) * w * 3..(cy * 2 + 1) * w * 3];
        let r1 = &rgb[(cy * 2 + 1) * w * 3..(cy * 2 + 2) * w * 3];
        let uv_dst =
            unsafe { std::slice::from_raw_parts_mut(uv_base.add(cy * uv_stride), half_w * 2) };
        for cx in 0..half_w {
            let o0 = cx * 6;
            let r = (r0[o0] as i32 + r0[o0 + 3] as i32 + r1[o0] as i32 + r1[o0 + 3] as i32 + 2) >> 2;
            let g = (r0[o0 + 1] as i32
                + r0[o0 + 4] as i32
                + r1[o0 + 1] as i32
                + r1[o0 + 4] as i32
                + 2)
                >> 2;
            let b = (r0[o0 + 2] as i32
                + r0[o0 + 5] as i32
                + r1[o0 + 2] as i32
                + r1[o0 + 5] as i32
                + 2)
                >> 2;
            let cb = 128 + ((-26 * r - 87 * g + 112 * b + 128) >> 8);
            let cr = 128 + ((112 * r - 102 * g - 10 * b + 128) >> 8);
            uv_dst[cx * 2] = cb.clamp(16, 240) as u8;
            uv_dst[cx * 2 + 1] = cr.clamp(16, 240) as u8;
        }
    }
}

struct PcmFeed<'a> {
    samples: &'a [f32],
    frame_cursor: usize,
}

extern "C" fn audio_input_proc(
    _converter: AudioConverterRef,
    io_number_data_packets: *mut u32,
    io_data: *mut AudioBufferList1,
    _out_packet_desc: *mut *mut AudioStreamPacketDescription,
    in_user_data: *mut c_void,
) -> OSStatus {
    unsafe {
        let feed = &mut *(in_user_data as *mut PcmFeed<'_>);
        let total_frames = feed.samples.len() / 2;
        let remaining = total_frames.saturating_sub(feed.frame_cursor);
        let requested = (*io_number_data_packets) as usize;
        if remaining == 0 {
            *io_number_data_packets = 0;
            (*io_data).buffers[0].data_byte_size = 0;
            (*io_data).buffers[0].data = ptr::null_mut();
            return 0;
        }
        let give = requested.min(remaining);
        let ptr_start = feed.samples.as_ptr().add(feed.frame_cursor * 2) as *mut c_void;
        (*io_data).number_buffers = 1;
        (*io_data).buffers[0].number_channels = 2;
        (*io_data).buffers[0].data_byte_size = (give * 8) as u32;
        (*io_data).buffers[0].data = ptr_start;
        *io_number_data_packets = give as u32;
        feed.frame_cursor += give;
        0
    }
}

/// Encode interleaved stereo f32 PCM at `sample_rate` into AAC-LC raw access units via AudioToolbox.
pub fn encode_aac_audiotoolbox(
    samples: &[f32],
    sample_rate: u32,
    bitrate_bps: u32,
) -> Result<Vec<EncodedAudioSample>, String> {
    if samples.is_empty() {
        return Ok(Vec::new());
    }
    // Pad trailing partial AAC frame (1024 samples) with silence so full duration is preserved.
    let mut padded = samples.to_vec();
    let rem = (padded.len() / 2) % 1024;
    if rem != 0 {
        padded.resize(padded.len() + (1024 - rem) * 2, 0.0);
    }

    let in_desc = AudioStreamBasicDescription {
        sample_rate: sample_rate as f64,
        format_id: K_AUDIO_FORMAT_LINEAR_PCM,
        format_flags: K_AUDIO_FORMAT_FLAG_IS_FLOAT | K_AUDIO_FORMAT_FLAG_IS_PACKED,
        bytes_per_packet: 8,
        frames_per_packet: 1,
        bytes_per_frame: 8,
        channels_per_frame: 2,
        bits_per_channel: 32,
        reserved: 0,
    };
    let out_desc = AudioStreamBasicDescription {
        sample_rate: sample_rate as f64,
        format_id: K_AUDIO_FORMAT_MPEG4_AAC,
        format_flags: 0,
        bytes_per_packet: 0,
        frames_per_packet: 1024,
        bytes_per_frame: 0,
        channels_per_frame: 2,
        bits_per_channel: 0,
        reserved: 0,
    };

    let mut converter: AudioConverterRef = ptr::null_mut();
    let mut out_packets = Vec::new();
    let mut feed = PcmFeed {
        samples: &padded,
        frame_cursor: 0,
    };

    unsafe {
        let st = AudioConverterNew(&in_desc, &out_desc, &mut converter);
        if st != 0 || converter.is_null() {
            return Err(format!("AudioConverterNew failed ({st})"));
        }
        let _ = AudioConverterSetProperty(
            converter,
            K_AUDIO_CONVERTER_ENCODE_BIT_RATE,
            4,
            (&bitrate_bps as *const u32) as *const c_void,
        );

        let mut packet_buf = vec![0u8; 4096];
        loop {
            let mut out_count: u32 = 1;
            let mut pkt_desc = AudioStreamPacketDescription::default();
            let mut abl = AudioBufferList1 {
                number_buffers: 1,
                buffers: [AudioBufferC {
                    number_channels: 2,
                    data_byte_size: packet_buf.len() as u32,
                    data: packet_buf.as_mut_ptr() as *mut c_void,
                }],
            };
            let status = AudioConverterFillComplexBuffer(
                converter,
                audio_input_proc,
                (&mut feed as *mut PcmFeed<'_>) as *mut c_void,
                &mut out_count,
                &mut abl,
                &mut pkt_desc,
            );
            if out_count == 0 || status != 0 {
                break;
            }
            let sz = if pkt_desc.data_byte_size > 0 {
                pkt_desc.data_byte_size as usize
            } else {
                abl.buffers[0].data_byte_size as usize
            };
            if sz > 0 && sz <= packet_buf.len() {
                out_packets.push(EncodedAudioSample {
                    data: packet_buf[..sz].to_vec(),
                });
            }
        }
        AudioConverterDispose(converter);
    }

    Ok(out_packets)
}
