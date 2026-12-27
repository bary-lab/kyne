use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct EncodedVideoSample {
    /// AVCC length-prefixed H.264 NAL units.
    pub data: Vec<u8>,
    pub is_sync: bool,
}

#[derive(Debug, Clone)]
pub struct EncodedAudioSample {
    /// Raw AAC-LC access unit (no ADTS header).
    pub data: Vec<u8>,
}

pub struct Mp4TrackInput<'a> {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// When true, muxes as QuickTime `.mov` with Apple ProRes 4444 (`ap4h`, depth 32 alpha).
    pub is_prores4444: bool,
    /// Optional HEVC VPS (when non-empty, muxes as `hvc1`/`hvcC` instead of `avc1`/`avcC`).
    pub vps: &'a [u8],
    pub sps: &'a [u8],
    pub pps: &'a [u8],
    pub video_samples: &'a [EncodedVideoSample],
    pub audio_sample_rate: u32,
    pub audio_samples: &'a [EncodedAudioSample],
}

/// Write a standards-compliant FastStart ISO-BMFF MP4 / QuickTime MOV (`ftyp` + `moov` + `mdat`)
/// supporting H.264 `avc1`, HEVC `hvc1`, Apple ProRes 4444 `ap4h` (with alpha), and AAC-LC `mp4a`.
pub fn write_mp4_faststart(path: impl AsRef<Path>, input: &Mp4TrackInput<'_>) -> Result<(), String> {
    if input.video_samples.is_empty() {
        return Err("cannot mux MP4/MOV with 0 video frames".into());
    }
    if !input.is_prores4444 && (input.sps.is_empty() || input.pps.is_empty()) {
        return Err("cannot mux H.264/HEVC MP4 without SPS/PPS".into());
    }

    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }

    let ftyp = build_ftyp(!input.vps.is_empty(), input.is_prores4444);
    let mdat_payload_len: u64 = input
        .video_samples
        .iter()
        .map(|s| s.data.len() as u64)
        .sum::<u64>()
        + input
            .audio_samples
            .iter()
            .map(|s| s.data.len() as u64)
            .sum::<u64>();

    // Pass 1: build moov with dummy offsets to determine exact moov length.
    let dummy_moov = build_moov(input, 0, 0);
    let mdat_header_len: u64 = if mdat_payload_len + 8 > u32::MAX as u64 {
        16
    } else {
        8
    };
    let video_mdat_start = ftyp.len() as u64 + dummy_moov.len() as u64 + mdat_header_len;
    let video_total_bytes: u64 = input.video_samples.iter().map(|s| s.data.len() as u64).sum();
    let audio_mdat_start = video_mdat_start + video_total_bytes;

    // Pass 2: rebuild moov with exact chunk byte offsets (co64 guarantees constant byte length!).
    let moov = build_moov(input, video_mdat_start, audio_mdat_start);
    debug_assert_eq!(moov.len(), dummy_moov.len());

    let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let mut w = BufWriter::new(file);
    w.write_all(&ftyp).map_err(|e| e.to_string())?;
    w.write_all(&moov).map_err(|e| e.to_string())?;

    if mdat_header_len == 16 {
        w.write_all(&1u32.to_be_bytes()).map_err(|e| e.to_string())?;
        w.write_all(b"mdat").map_err(|e| e.to_string())?;
        w.write_all(&(mdat_payload_len + 16).to_be_bytes())
            .map_err(|e| e.to_string())?;
    } else {
        w.write_all(&((mdat_payload_len + 8) as u32).to_be_bytes())
            .map_err(|e| e.to_string())?;
        w.write_all(b"mdat").map_err(|e| e.to_string())?;
    }

    for s in input.video_samples {
        w.write_all(&s.data).map_err(|e| e.to_string())?;
    }
    for s in input.audio_samples {
        w.write_all(&s.data).map_err(|e| e.to_string())?;
    }
    w.flush().map_err(|e| e.to_string())?;
    Ok(())
}

fn wrap_box(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let total = (8 + body.len()) as u32;
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&total.to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(body);
    out
}

fn wrap_full_box(tag: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut full = Vec::with_capacity(4 + body.len());
    full.push(version);
    full.push(((flags >> 16) & 0xFF) as u8);
    full.push(((flags >> 8) & 0xFF) as u8);
    full.push((flags & 0xFF) as u8);
    full.extend_from_slice(body);
    wrap_box(tag, &full)
}

fn build_ftyp(is_hevc: bool, is_prores4444: bool) -> Vec<u8> {
    let mut b = Vec::new();
    if is_prores4444 {
        b.extend_from_slice(b"qt  "); // QuickTime major brand for ProRes 4444 alpha
        b.extend_from_slice(&0x2005_0300u32.to_be_bytes());
        b.extend_from_slice(b"qt  ");
        return wrap_box(b"ftyp", &b);
    }
    b.extend_from_slice(b"isom"); // major brand
    b.extend_from_slice(&0x0000_0200u32.to_be_bytes()); // minor version
    b.extend_from_slice(b"isom");
    b.extend_from_slice(b"iso2");
    if is_hevc {
        b.extend_from_slice(b"hvc1");
        b.extend_from_slice(b"hevc");
    } else {
        b.extend_from_slice(b"avc1");
    }
    b.extend_from_slice(b"mp41");
    wrap_box(b"ftyp", &b)
}

fn build_moov(input: &Mp4TrackInput<'_>, video_offset: u64, audio_offset: u64) -> Vec<u8> {
    let movie_timescale = 1000u32;
    let video_timescale = (input.fps.max(1)) * 1000;
    let frame_delta = 1000u32;
    let video_dur_units = input.video_samples.len() as u64 * frame_delta as u64;
    let movie_dur_ms = (video_dur_units * movie_timescale as u64 / video_timescale as u64) as u32;

    let has_audio = !input.audio_samples.is_empty();
    let next_track_id = if has_audio { 3u32 } else { 2u32 };

    let mut body = Vec::new();
    body.extend_from_slice(&build_mvhd(movie_timescale, movie_dur_ms, next_track_id));
    body.extend_from_slice(&build_video_trak(
        input,
        movie_dur_ms,
        video_timescale,
        frame_delta,
        video_offset,
    ));
    if has_audio {
        body.extend_from_slice(&build_audio_trak(input, movie_dur_ms, audio_offset));
    }
    wrap_box(b"moov", &body)
}

fn build_mvhd(timescale: u32, duration: u32, next_track_id: u32) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&0u32.to_be_bytes()); // creation_time
    b.extend_from_slice(&0u32.to_be_bytes()); // modification_time
    b.extend_from_slice(&timescale.to_be_bytes());
    b.extend_from_slice(&duration.to_be_bytes());
    b.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // rate 1.0
    b.extend_from_slice(&0x0100u16.to_be_bytes()); // volume 1.0
    b.extend_from_slice(&[0u8; 10]); // reserved
    // Identity 3x3 matrix (fixed 16.16 / 2.30)
    let matrix: [u32; 9] = [
        0x0001_0000, 0, 0,
        0, 0x0001_0000, 0,
        0, 0, 0x4000_0000,
    ];
    for m in matrix {
        b.extend_from_slice(&m.to_be_bytes());
    }
    b.extend_from_slice(&[0u8; 24]); // pre_defined
    b.extend_from_slice(&next_track_id.to_be_bytes());
    wrap_full_box(b"mvhd", 0, 0, &b)
}

fn build_tkhd(track_id: u32, duration_ms: u32, width: u32, height: u32, is_audio: bool) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&0u32.to_be_bytes()); // creation
    b.extend_from_slice(&0u32.to_be_bytes()); // modification
    b.extend_from_slice(&track_id.to_be_bytes());
    b.extend_from_slice(&0u32.to_be_bytes()); // reserved
    b.extend_from_slice(&duration_ms.to_be_bytes());
    b.extend_from_slice(&[0u8; 8]); // reserved
    b.extend_from_slice(&0u16.to_be_bytes()); // layer
    b.extend_from_slice(&0u16.to_be_bytes()); // alternate_group
    let vol: u16 = if is_audio { 0x0100 } else { 0x0000 };
    b.extend_from_slice(&vol.to_be_bytes());
    b.extend_from_slice(&0u16.to_be_bytes()); // reserved
    let matrix: [u32; 9] = [
        0x0001_0000, 0, 0,
        0, 0x0001_0000, 0,
        0, 0, 0x4000_0000,
    ];
    for m in matrix {
        b.extend_from_slice(&m.to_be_bytes());
    }
    b.extend_from_slice(&((width) << 16).to_be_bytes());
    b.extend_from_slice(&((height) << 16).to_be_bytes());
    // flags = 3 (track_enabled | track_in_movie)
    wrap_full_box(b"tkhd", 0, 3, &b)
}

fn build_mdhd(timescale: u32, duration: u32) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&0u32.to_be_bytes()); // creation
    b.extend_from_slice(&0u32.to_be_bytes()); // modification
    b.extend_from_slice(&timescale.to_be_bytes());
    b.extend_from_slice(&duration.to_be_bytes());
    b.extend_from_slice(&0x55C4u16.to_be_bytes()); // language = "und"
    b.extend_from_slice(&0u16.to_be_bytes());
    wrap_full_box(b"mdhd", 0, 0, &b)
}

fn build_hdlr(handler_type: &[u8; 4], name: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&0u32.to_be_bytes()); // pre_defined
    b.extend_from_slice(handler_type);
    b.extend_from_slice(&[0u8; 12]); // reserved
    b.extend_from_slice(name);
    b.push(0); // null terminator
    wrap_full_box(b"hdlr", 0, 0, &b)
}

fn build_dinf() -> Vec<u8> {
    let url = wrap_full_box(b"url ", 0, 1, &[]);
    let mut dref_body = Vec::new();
    dref_body.extend_from_slice(&1u32.to_be_bytes());
    dref_body.extend_from_slice(&url);
    let dref = wrap_full_box(b"dref", 0, 0, &dref_body);
    wrap_box(b"dinf", &dref)
}

fn build_video_trak(
    input: &Mp4TrackInput<'_>,
    movie_dur_ms: u32,
    timescale: u32,
    frame_delta: u32,
    base_offset: u64,
) -> Vec<u8> {
    let sample_count = input.video_samples.len() as u32;
    let media_dur = sample_count.saturating_mul(frame_delta);

    let is_hevc = !input.is_prores4444 && !input.vps.is_empty();
    let codec_cfg_box = if input.is_prores4444 {
        Vec::new()
    } else if is_hevc {
        // ISO/IEC 14496-15 HEVCDecoderConfigurationRecord (`hvcC`)
        let mut hvcc = vec![
            1, // configurationVersion
            0x01, // general_profile_idc = Main (1)
            0x60, 0x00, 0x00, 0x00, // general_profile_compatibility_flags
            0x90, 0x00, 0x00, 0x00, 0x00, 0x00, // general_constraint_indicator_flags
            150,  // general_level_idc = Level 5.0 (supports up to 4K60)
            0xF0, 0x00, // min_spatial_segmentation_idc
            0xFC, // parallelismType
            0xFD, // chromaFormat = 4:2:0 (1)
            0xF8, // bitDepthLumaMinus8 = 0 (8-bit)
            0xF8, // bitDepthChromaMinus8 = 0 (8-bit)
            0x00, 0x00, // avgFrameRate
            0x0F, // numTemporalLayers=1, temporalIdNested=1, lengthSizeMinusOne=3 (4 bytes)
            3,    // numOfArrays (VPS, SPS, PPS)
        ];
        for (nalu_type, data) in [(32u8, input.vps), (33u8, input.sps), (34u8, input.pps)] {
            hvcc.push(0x80 | nalu_type);
            hvcc.extend_from_slice(&1u16.to_be_bytes());
            hvcc.extend_from_slice(&(data.len() as u16).to_be_bytes());
            hvcc.extend_from_slice(data);
        }
        wrap_box(b"hvcC", &hvcc)
    } else {
        // avcC configuration record
        let profile_idc = input.sps.get(1).copied().unwrap_or(100);
        let profile_compat = input.sps.get(2).copied().unwrap_or(0);
        let level_idc = input.sps.get(3).copied().unwrap_or(42);
        let mut avcc = vec![
            1, // configurationVersion
            profile_idc,
            profile_compat,
            level_idc,
            0xFF, // 4-byte NALU length size minus 1
            0xE1, // 1 SPS
        ];
        avcc.extend_from_slice(&(input.sps.len() as u16).to_be_bytes());
        avcc.extend_from_slice(input.sps);
        avcc.push(1); // 1 PPS
        avcc.extend_from_slice(&(input.pps.len() as u16).to_be_bytes());
        avcc.extend_from_slice(input.pps);
        wrap_box(b"avcC", &avcc)
    };

    // colr (nclx Rec.709 colorimetry for exact color fidelity in QuickTime/Chrome)
    let mut colr = Vec::new();
    colr.extend_from_slice(b"nclx");
    colr.extend_from_slice(&1u16.to_be_bytes()); // primaries: BT.709
    colr.extend_from_slice(&1u16.to_be_bytes()); // transfer: BT.709
    colr.extend_from_slice(&1u16.to_be_bytes()); // matrix: BT.709
    colr.push(0); // video range
    let colr_box = wrap_box(b"colr", &colr);

    // avc1 / hvc1 / ap4h visual sample entry
    let mut entry = Vec::new();
    entry.extend_from_slice(&[0u8; 6]); // reserved
    entry.extend_from_slice(&1u16.to_be_bytes()); // data_ref_index
    entry.extend_from_slice(&[0u8; 16]); // pre_defined + reserved
    entry.extend_from_slice(&(input.width as u16).to_be_bytes());
    entry.extend_from_slice(&(input.height as u16).to_be_bytes());
    entry.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // horiz 72 dpi
    entry.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // vert 72 dpi
    entry.extend_from_slice(&0u32.to_be_bytes()); // reserved
    entry.extend_from_slice(&1u16.to_be_bytes()); // frame_count
    let mut comp_name = [0u8; 32];
    if input.is_prores4444 {
        let name = b"Apple ProRes 4444";
        comp_name[0] = name.len() as u8;
        comp_name[1..1 + name.len()].copy_from_slice(name);
    }
    entry.extend_from_slice(&comp_name); // compressorname (Pascal string)
    let depth: u16 = if input.is_prores4444 { 0x0020 } else { 0x0018 }; // 32-bit RGBA alpha vs 24-bit
    entry.extend_from_slice(&depth.to_be_bytes());
    entry.extend_from_slice(&(-1i16).to_be_bytes()); // pre_defined
    entry.extend_from_slice(&codec_cfg_box);
    entry.extend_from_slice(&colr_box);
    let fourcc = if input.is_prores4444 {
        b"ap4h"
    } else if is_hevc {
        b"hvc1"
    } else {
        b"avc1"
    };
    let sample_entry_box = wrap_box(fourcc, &entry);

    let mut stsd_body = Vec::new();
    stsd_body.extend_from_slice(&1u32.to_be_bytes());
    stsd_body.extend_from_slice(&sample_entry_box);
    let stsd = wrap_full_box(b"stsd", 0, 0, &stsd_body);

    // stts (constant frame rate)
    let mut stts_body = Vec::new();
    stts_body.extend_from_slice(&1u32.to_be_bytes());
    stts_body.extend_from_slice(&sample_count.to_be_bytes());
    stts_body.extend_from_slice(&frame_delta.to_be_bytes());
    let stts = wrap_full_box(b"stts", 0, 0, &stts_body);

    // stss (sync/IDR keyframes, 1-indexed)
    let sync_indices: Vec<u32> = input
        .video_samples
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.is_sync.then_some(i as u32 + 1))
        .collect();
    let mut stss_body = Vec::new();
    stss_body.extend_from_slice(&(sync_indices.len() as u32).to_be_bytes());
    for idx in sync_indices {
        stss_body.extend_from_slice(&idx.to_be_bytes());
    }
    let stss = wrap_full_box(b"stss", 0, 0, &stss_body);

    // stsc (all video samples in 1 contiguous chunk!)
    let mut stsc_body = Vec::new();
    stsc_body.extend_from_slice(&1u32.to_be_bytes()); // entry_count
    stsc_body.extend_from_slice(&1u32.to_be_bytes()); // first_chunk
    stsc_body.extend_from_slice(&sample_count.to_be_bytes()); // samples_per_chunk
    stsc_body.extend_from_slice(&1u32.to_be_bytes()); // sample_desc_idx
    let stsc = wrap_full_box(b"stsc", 0, 0, &stsc_body);

    // stsz
    let mut stsz_body = Vec::new();
    stsz_body.extend_from_slice(&0u32.to_be_bytes()); // variable sizes
    stsz_body.extend_from_slice(&sample_count.to_be_bytes());
    for s in input.video_samples {
        stsz_body.extend_from_slice(&(s.data.len() as u32).to_be_bytes());
    }
    let stsz = wrap_full_box(b"stsz", 0, 0, &stsz_body);

    // co64 (fixed-size 64-bit chunk offset — safe for any file size!)
    let mut co64_body = Vec::new();
    co64_body.extend_from_slice(&1u32.to_be_bytes());
    co64_body.extend_from_slice(&base_offset.to_be_bytes());
    let co64 = wrap_full_box(b"co64", 0, 0, &co64_body);

    let mut stbl_body = Vec::new();
    stbl_body.extend_from_slice(&stsd);
    stbl_body.extend_from_slice(&stts);
    stbl_body.extend_from_slice(&stss);
    stbl_body.extend_from_slice(&stsc);
    stbl_body.extend_from_slice(&stsz);
    stbl_body.extend_from_slice(&co64);
    let stbl = wrap_box(b"stbl", &stbl_body);

    let vmhd = wrap_full_box(b"vmhd", 0, 1, &[0u8; 8]);
    let mut minf_body = Vec::new();
    minf_body.extend_from_slice(&vmhd);
    minf_body.extend_from_slice(&build_dinf());
    minf_body.extend_from_slice(&stbl);
    let minf = wrap_box(b"minf", &minf_body);

    let mut mdia_body = Vec::new();
    mdia_body.extend_from_slice(&build_mdhd(timescale, media_dur));
    mdia_body.extend_from_slice(&build_hdlr(b"vide", b"Kyne Video"));
    mdia_body.extend_from_slice(&minf);
    let mdia = wrap_box(b"mdia", &mdia_body);

    let mut trak_body = Vec::new();
    trak_body.extend_from_slice(&build_tkhd(1, movie_dur_ms, input.width, input.height, false));
    trak_body.extend_from_slice(&mdia);
    wrap_box(b"trak", &trak_body)
}

fn build_audio_trak(input: &Mp4TrackInput<'_>, movie_dur_ms: u32, base_offset: u64) -> Vec<u8> {
    let sr = input.audio_sample_rate.max(8000);
    let sample_count = input.audio_samples.len() as u32;
    let aac_frame_samples = 1024u32;
    let media_dur = sample_count.saturating_mul(aac_frame_samples);

    // AudioSpecificConfig for AAC-LC (objectType=2), 48000Hz (freqIndex=3), 2ch (chanCfg=2):
    // 00010 0011 0010 000 -> 0x11, 0x90
    let freq_idx: u8 = match sr {
        96000 => 0,
        88200 => 1,
        64000 => 2,
        48000 => 3,
        44100 => 4,
        32000 => 5,
        24000 => 6,
        22050 => 7,
        _ => 3,
    };
    let asc0 = (2u8 << 3) | (freq_idx >> 1);
    let asc1 = ((freq_idx & 1) << 7) | (2u8 << 3);

    // Minimal compliant ESDS descriptor
    let esds_payload: [u8; 35] = [
        0x03, 0x1F, // ES_DescrTag, len=31
        0x00, 0x02, // ES_ID = 2
        0x00, // flags
        0x04, 0x17, // DecoderConfigDescrTag, len=23
        0x40, // objectTypeIndication = MPEG-4 Audio
        0x15, // streamType = audio (5<<2 | 1)
        0x00, 0x18, 0x00, // bufferSizeDB
        0x00, 0x02, 0xEE, 0x00, // maxBitrate 192000
        0x00, 0x02, 0xEE, 0x00, // avgBitrate 192000
        0x05, 0x02, // DecSpecificInfoTag, len=2
        asc0, asc1, // AudioSpecificConfig
        0x06, 0x01, 0x02, // SLConfigDescrTag
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // unused slice guard below
    ];
    let esds = wrap_full_box(b"esds", 0, 0, &esds_payload[..27]);

    let mut mp4a = Vec::new();
    mp4a.extend_from_slice(&[0u8; 6]); // reserved
    mp4a.extend_from_slice(&1u16.to_be_bytes()); // data_ref_index
    mp4a.extend_from_slice(&[0u8; 8]); // reserved
    mp4a.extend_from_slice(&2u16.to_be_bytes()); // channelcount = 2
    mp4a.extend_from_slice(&16u16.to_be_bytes()); // samplesize = 16
    mp4a.extend_from_slice(&0u16.to_be_bytes()); // pre_defined
    mp4a.extend_from_slice(&0u16.to_be_bytes()); // reserved
    mp4a.extend_from_slice(&(sr << 16).to_be_bytes()); // samplerate 16.16
    mp4a.extend_from_slice(&esds);
    let mp4a_box = wrap_box(b"mp4a", &mp4a);

    let mut stsd_body = Vec::new();
    stsd_body.extend_from_slice(&1u32.to_be_bytes());
    stsd_body.extend_from_slice(&mp4a_box);
    let stsd = wrap_full_box(b"stsd", 0, 0, &stsd_body);

    let mut stts_body = Vec::new();
    stts_body.extend_from_slice(&1u32.to_be_bytes());
    stts_body.extend_from_slice(&sample_count.to_be_bytes());
    stts_body.extend_from_slice(&aac_frame_samples.to_be_bytes());
    let stts = wrap_full_box(b"stts", 0, 0, &stts_body);

    let mut stsc_body = Vec::new();
    stsc_body.extend_from_slice(&1u32.to_be_bytes());
    stsc_body.extend_from_slice(&1u32.to_be_bytes());
    stsc_body.extend_from_slice(&sample_count.to_be_bytes());
    stsc_body.extend_from_slice(&1u32.to_be_bytes());
    let stsc = wrap_full_box(b"stsc", 0, 0, &stsc_body);

    let mut stsz_body = Vec::new();
    stsz_body.extend_from_slice(&0u32.to_be_bytes());
    stsz_body.extend_from_slice(&sample_count.to_be_bytes());
    for s in input.audio_samples {
        stsz_body.extend_from_slice(&(s.data.len() as u32).to_be_bytes());
    }
    let stsz = wrap_full_box(b"stsz", 0, 0, &stsz_body);

    let mut co64_body = Vec::new();
    co64_body.extend_from_slice(&1u32.to_be_bytes());
    co64_body.extend_from_slice(&base_offset.to_be_bytes());
    let co64 = wrap_full_box(b"co64", 0, 0, &co64_body);

    let mut stbl_body = Vec::new();
    stbl_body.extend_from_slice(&stsd);
    stbl_body.extend_from_slice(&stts);
    stbl_body.extend_from_slice(&stsc);
    stbl_body.extend_from_slice(&stsz);
    stbl_body.extend_from_slice(&co64);
    let stbl = wrap_box(b"stbl", &stbl_body);

    let smhd = wrap_full_box(b"smhd", 0, 0, &[0u8; 4]);
    let mut minf_body = Vec::new();
    minf_body.extend_from_slice(&smhd);
    minf_body.extend_from_slice(&build_dinf());
    minf_body.extend_from_slice(&stbl);
    let minf = wrap_box(b"minf", &minf_body);

    let mut mdia_body = Vec::new();
    mdia_body.extend_from_slice(&build_mdhd(sr, media_dur));
    mdia_body.extend_from_slice(&build_hdlr(b"soun", b"Kyne Audio"));
    mdia_body.extend_from_slice(&minf);
    let mdia = wrap_box(b"mdia", &mdia_body);

    let mut trak_body = Vec::new();
    trak_body.extend_from_slice(&build_tkhd(2, movie_dur_ms, 0, 0, true));
    trak_body.extend_from_slice(&mdia);
    wrap_box(b"trak", &trak_body)
}
