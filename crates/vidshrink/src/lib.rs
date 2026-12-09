//! 동영상 용량 줄이기 (vidshrink): make a phone video fit a size limit
//! (assignment and contest uploads, insurance claims, messenger limits)
//! without uploading it anywhere.
//!
//! The browser does the pictures: WebCodecs decodes the original, scales it
//! and encodes H.264. This crate does everything around them, on top of the
//! [`mp4kit`] container engine:
//!
//! - [`inspect`]: what the file holds (video codec, size, rotation, frame rate,
//!   duration, sound) and the video's packets on FFmpeg's presentation
//!   timeline, in the order a decoder wants them;
//! - [`plan::plan`]: the encoder settings for "n MB 이하" (bitrate after the
//!   sound's share and the index, resolution step, H.264 level) or a quality
//!   step;
//! - [`mux::mux`]: the new H.264 frames and the original sound, copied sample
//!   for sample (never re-encoded), into one MP4 with the index in front and
//!   the rotation tag kept; the result is a list of byte ranges, so neither the
//!   video nor the sound passes through WebAssembly memory;
//! - [`check::check`]: a result against its original (H.264, same sound bytes,
//!   same length within a frame, rotation, size limit).
//!
//! Every operation takes bytes, a JSON options object and a random-access
//! [`Source`] (the file being worked on), and returns a JSON metadata object
//! and bytes: exactly what crosses the WebAssembly boundary
//! (`[u32 LE: JSON length][JSON][bytes]`, see `wasm`).
#![deny(unsafe_code)]

pub mod check;
pub mod json;
pub mod mux;
pub mod plan;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use std::fmt::Write as _;

pub use mp4kit::{Error as Mp4Error, Kind, Movie, Packet, Source, TrackInfo};

use json::{Json, push_str};
use plan::{Goal, Quality, Res, SourceFacts};

/// An operation's result: metadata (a JSON object) and the bytes it produced.
#[derive(Debug)]
pub struct Output {
    /// JSON object text.
    pub meta: String,
    /// The bytes produced (the packet table, the file head; empty for errors).
    pub data: Vec<u8>,
}

/// An `{"error": code, "message": text}` result.
pub fn error(code: &str, message: &str) -> Output {
    let mut m = String::from("{\"error\":");
    push_str(&mut m, code);
    m.push_str(",\"message\":");
    push_str(&mut m, message);
    m.push('}');
    Output { meta: m, data: Vec::new() }
}

/// Short code of an engine error (`not_mp4`, `no_movie`, `truncated`, `read`,
/// `unsupported`, `limit`, `mux`).
pub fn error_code(e: &Mp4Error) -> &'static str {
    match e {
        Mp4Error::NotMp4 => "not_mp4",
        Mp4Error::NoMovie => "no_movie",
        Mp4Error::Truncated => "truncated",
        Mp4Error::Read => "read",
        Mp4Error::Unsupported(_) => "unsupported",
        Mp4Error::Limit(_) => "limit",
        Mp4Error::Mux(_) => "mux",
    }
}

fn engine_error(e: &Mp4Error) -> Output {
    error(error_code(e), &e.to_string())
}

/// Run operation `op` (`inspect`, `plan`, `mux`) on `input` with JSON `opts`;
/// `src` is the file being worked on (the original for `inspect` and `mux`,
/// unused by `plan`).
pub fn run(op: &str, input: &[u8], opts: &[u8], src: &dyn Source) -> Output {
    let o = match std::str::from_utf8(opts).map_err(|e| e.to_string()).and_then(json::parse) {
        Ok(o) => o,
        Err(e) => return error("options", &e),
    };
    match op {
        "inspect" => match inspect(src) {
            Ok(i) => Output { meta: i.to_json(), data: i.table() },
            Err(e) => e,
        },
        "plan" => match parse_plan(&o) {
            Ok((facts, goal, res, mute, scale)) => {
                Output { meta: plan_json(&plan::plan(&facts, goal, res, mute, scale)), data: Vec::new() }
            }
            Err(e) => error("options", &e),
        },
        "mux" => mux::run(src, input, &o),
        _ => error("op", "unknown operation"),
    }
}

/// `[u32 LE: JSON length][JSON][bytes]`.
pub fn frame(o: &Output) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + o.meta.len() + o.data.len());
    v.extend_from_slice(&(o.meta.len() as u32).to_le_bytes());
    v.extend_from_slice(o.meta.as_bytes());
    v.extend_from_slice(&o.data);
    v
}

// ------------------------------------------------------------------ inspect

/// Packet flag: key frame.
pub const KEY: u32 = 1;
/// Packet flag: decode but do not show (before an edit's start).
pub const DISCARD: u32 = 2;
/// Packet flag: the bytes lie past the end of the file (cut-off recording).
pub const PAST_END: u32 = 4;
/// Bytes per row of the packet table [`inspect`] returns.
pub const ROW: usize = 32;

/// One video packet in decoding order, on FFmpeg's presentation timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// Byte offset in the file.
    pub offset: u64,
    /// Presentation time (track timescale).
    pub pts: i64,
    /// Byte length.
    pub size: u32,
    /// Sample duration (track timescale).
    pub duration: u32,
    /// [`KEY`], [`DISCARD`], [`PAST_END`].
    pub flags: u32,
    /// Index of the sample in the track's tables.
    pub sample: u32,
}

/// The video track as the page needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoFacts {
    /// Track position in the file (0-based).
    pub track: usize,
    /// RFC 6381 codec string (`avc1.640028`, `hvc1.2.4.L153.B0`, ...).
    pub codec: String,
    /// Sample entry type (`avc1`, `hvc1`, ...).
    pub fourcc: String,
    /// `h264`, `hevc`, `vp9`, `av1` or `other`.
    pub family: &'static str,
    /// WebCodecs `description` (the `avcC` / `hvcC` / ... payload).
    pub config: Vec<u8>,
    /// Coded width.
    pub width: u32,
    /// Coded height.
    pub height: u32,
    /// Clockwise rotation a player applies (0, 90, 180, 270).
    pub rotation: u16,
    /// Track timescale.
    pub timescale: u32,
    /// Packets in decoding order (discarded ones included: the decoder needs them).
    pub rows: Vec<Row>,
    /// Frames shown.
    pub frames: u64,
    /// First shown presentation time (track timescale).
    pub start: i64,
    /// End of the last shown frame (track timescale).
    pub end: i64,
    /// Average shown frames per second.
    pub fps: f64,
    /// Frame times are uneven (variable frame rate, as phones record).
    pub vfr: bool,
    /// Decoding order differs from showing order (B-frames).
    pub reorder: bool,
    /// Bytes of all video samples inside the file.
    pub bytes: u64,
    /// Packets whose bytes are missing (cut-off file).
    pub past_end: u32,
}

impl VideoFacts {
    /// Shown duration in microseconds.
    pub fn duration_us(&self) -> u64 {
        us(self.end.saturating_sub(self.start).max(0), self.timescale)
    }
    /// Width and height as shown (after rotation).
    pub fn display(&self) -> (u32, u32) {
        if self.rotation % 180 == 90 { (self.height, self.width) } else { (self.width, self.height) }
    }
}

/// The sound track that would be copied.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioFacts {
    /// Track position in the file (0-based).
    pub track: usize,
    /// RFC 6381 codec string (`mp4a.40.2`, `opus`, ...).
    pub codec: String,
    /// Sample entry type.
    pub fourcc: String,
    /// Sampling rate (Hz).
    pub sample_rate: u32,
    /// Channels.
    pub channels: u16,
    /// Samples (packets) inside the file.
    pub samples: u64,
    /// Bytes of those samples.
    pub bytes: u64,
    /// Track duration in microseconds (from the sample times).
    pub duration_us: u64,
    /// The muxer can write this track (always for AAC and Opus).
    pub copyable: bool,
}

/// What [`inspect`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct Inspected {
    /// File size in bytes.
    pub size: u64,
    /// `ftyp` major brand (`qt  ` for iPhone QuickTime, `isom`, `mp42`, ...).
    pub brand: String,
    /// The file is fragmented (browser and screen recordings).
    pub fragmented: bool,
    /// The index is at the front already.
    pub moov_first: bool,
    /// Movie length in microseconds (longest track).
    pub duration_us: u64,
    /// Number of tracks of any kind.
    pub tracks: usize,
    /// The video track (the first one with frames).
    pub video: Option<VideoFacts>,
    /// The sound track that would be copied (AAC first, then Opus, then any).
    pub audio: Option<AudioFacts>,
    /// Remarks: `fragmented`, `several_video`, `several_audio`, `audio_uncommon`,
    /// `audio_not_copyable`, `past_end`.
    pub notes: Vec<&'static str>,
}

fn us(t: i64, timescale: u32) -> u64 {
    if timescale == 0 || t <= 0 {
        return 0;
    }
    ((t as i128 * 1_000_000 + timescale as i128 / 2) / timescale as i128).min(u64::MAX as i128) as u64
}

fn fourcc_str(f: &[u8; 4]) -> String {
    f.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '?' }).collect()
}

fn family(fourcc: &[u8; 4]) -> &'static str {
    match fourcc {
        b"avc1" | b"avc3" => "h264",
        b"hvc1" | b"hev1" => "hevc",
        b"vp09" => "vp9",
        b"av01" => "av1",
        _ => "other",
    }
}

/// The tracks vidshrink works with: the first video track with frames (more
/// than one frame preferred, so a cover picture is not taken for the video),
/// and the sound track to copy (AAC first, then Opus, then any with samples).
pub fn pick_tracks(movie: &Movie) -> (Option<usize>, Option<usize>) {
    let tracks = movie.tracks();
    let video = tracks
        .iter()
        .position(|t| t.kind == Kind::Video && t.sample_count > 1)
        .or_else(|| tracks.iter().position(|t| t.kind == Kind::Video && t.sample_count > 0));
    let sound = |p: &dyn Fn(&TrackInfo) -> bool| {
        tracks.iter().position(|t| t.kind == Kind::Audio && t.sample_count > 0 && p(t))
    };
    let audio = sound(&|t| t.codec.starts_with("mp4a.40"))
        .or_else(|| sound(&|t| t.codec == "opus"))
        .or_else(|| sound(&|_| true));
    (video, audio)
}

/// Open `src` and describe it (see [`Inspected`]). Errors are ready-made
/// `{"error"}` outputs.
pub fn inspect(src: &dyn Source) -> Result<Inspected, Output> {
    let movie = Movie::open(src).map_err(|e| engine_error(&e))?;
    let tracks = movie.tracks();
    let (vi, ai) = pick_tracks(&movie);
    let mut notes = Vec::new();
    if movie.fragmented {
        notes.push("fragmented");
    }
    if tracks.iter().filter(|t| t.kind == Kind::Video && t.sample_count > 0).count() > 1 {
        notes.push("several_video");
    }
    if tracks.iter().filter(|t| t.kind == Kind::Audio && t.sample_count > 0).count() > 1 {
        notes.push("several_audio");
    }
    let size = movie.file_size;
    let video = match vi {
        Some(i) => Some(video_facts(&movie, i, size).map_err(|e| engine_error(&e))?),
        None => None,
    };
    if video.as_ref().is_some_and(|v| v.past_end > 0) {
        notes.push("past_end");
    }
    let audio = ai.map(|i| {
        let t = &tracks[i];
        let (mut n, mut bytes, mut first, mut last) = (0u64, 0u64, i64::MAX, i64::MIN);
        for s in movie.samples(i) {
            if s.offset.checked_add(s.size as u64).is_none_or(|e| e > size) {
                break;
            }
            n += 1;
            bytes += s.size as u64;
            first = first.min(s.dts);
            last = last.max(s.dts.saturating_add(s.duration as i64));
        }
        let copyable = mp4kit::Muxer::new(mp4kit::MuxOptions::default()).add_track(t).is_ok();
        AudioFacts {
            track: i,
            codec: t.codec.clone(),
            fourcc: fourcc_str(&t.fourcc),
            sample_rate: t.sample_rate,
            channels: t.channels,
            samples: n,
            bytes,
            duration_us: if n > 0 { us(last.saturating_sub(first), t.timescale) } else { 0 },
            copyable,
        }
    });
    if let Some(a) = &audio {
        if !a.copyable {
            notes.push("audio_not_copyable");
        } else if !(a.codec.starts_with("mp4a.40") || a.codec == "opus") {
            notes.push("audio_uncommon");
        }
    }
    let movie_us =
        if movie.timescale > 0 { us(movie.duration.min(i64::MAX as u64) as i64, movie.timescale) } else { 0 };
    let duration_us = if movie_us > 0 {
        movie_us
    } else {
        video.as_ref().map_or(0, |v| v.duration_us()).max(audio.as_ref().map_or(0, |a| a.duration_us))
    };
    Ok(Inspected {
        size,
        brand: fourcc_str(&movie.major_brand),
        fragmented: movie.fragmented,
        moov_first: movie.moov_first,
        duration_us,
        tracks: tracks.len(),
        video,
        audio,
        notes,
    })
}

fn video_facts(movie: &Movie, i: usize, size: u64) -> Result<VideoFacts, Mp4Error> {
    let t = movie.track(i).expect("picked track exists");
    let durs: Vec<u32> = movie.samples(i).map(|s| s.duration).collect();
    let packets = movie.packets(i)?;
    let mut rows = Vec::with_capacity(packets.len());
    let (mut frames, mut start, mut end, mut bytes, mut past_end) = (0u64, i64::MAX, i64::MIN, 0u64, 0u32);
    let mut shown: Vec<i64> = Vec::new();
    let mut reorder = false;
    let mut last_pts = i64::MIN;
    for p in &packets {
        let dur = durs.get(p.sample as usize).copied().unwrap_or(0);
        let mut flags = 0;
        if p.key {
            flags |= KEY;
        }
        if p.discard {
            flags |= DISCARD;
        }
        if p.offset.checked_add(p.size as u64).is_none_or(|e| e > size) {
            flags |= PAST_END;
            past_end += 1;
        } else {
            bytes += p.size as u64;
        }
        if p.pts < last_pts {
            reorder = true;
        }
        last_pts = p.pts;
        if !p.discard && flags & PAST_END == 0 {
            frames += 1;
            start = start.min(p.pts);
            end = end.max(p.pts.saturating_add(dur as i64));
            shown.push(p.pts);
        }
        rows.push(Row { offset: p.offset, pts: p.pts, size: p.size, duration: dur, flags, sample: p.sample });
    }
    if frames == 0 {
        (start, end) = (0, 0);
    }
    shown.sort_unstable();
    let gaps: Vec<i64> = shown.windows(2).map(|w| w[1] - w[0]).collect();
    let tol = (t.timescale as i64 / 1000).max(1);
    let vfr = match (gaps.iter().min(), gaps.iter().max()) {
        (Some(a), Some(b)) => b - a > tol,
        _ => false,
    };
    let span = end.saturating_sub(start);
    let fps = if span > 0 && frames > 1 { frames as f64 * t.timescale as f64 / span as f64 } else { 30.0 };
    Ok(VideoFacts {
        track: i,
        codec: t.codec.clone(),
        fourcc: fourcc_str(&t.fourcc),
        family: family(&t.fourcc),
        config: t.codec_config.clone(),
        width: t.width,
        height: t.height,
        rotation: t.rotation,
        timescale: t.timescale,
        rows,
        frames,
        start,
        end,
        fps,
        vfr,
        reorder,
        bytes,
        past_end,
    })
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        let _ = write!(s, "{x:02x}");
    }
    s
}

/// Lower-case hex to bytes.
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// A finite number as JSON (shortest text that reads back to the same f64).
fn num(v: f64) -> String {
    if v.is_finite() { format!("{v}") } else { "0".into() }
}

impl Inspected {
    /// Facts for [`plan::plan`] (none without a video track).
    pub fn facts(&self) -> Option<SourceFacts> {
        let v = self.video.as_ref()?;
        Some(SourceFacts {
            width: v.width,
            height: v.height,
            fps: v.fps,
            duration_us: v.duration_us(),
            video_bytes: v.bytes,
            audio_bytes: self.audio.as_ref().filter(|a| a.copyable).map_or(0, |a| a.bytes),
            audio_samples: self.audio.as_ref().filter(|a| a.copyable).map_or(0, |a| a.samples),
            frames: v.frames,
            file_size: self.size,
        })
    }

    /// The video packets as [`ROW`]-byte little-endian rows: offset u64,
    /// pts i64, size u32, duration u32, flags u32, sample u32.
    pub fn table(&self) -> Vec<u8> {
        let Some(v) = &self.video else { return Vec::new() };
        let mut out = Vec::with_capacity(v.rows.len() * ROW);
        for r in &v.rows {
            out.extend_from_slice(&r.offset.to_le_bytes());
            out.extend_from_slice(&r.pts.to_le_bytes());
            out.extend_from_slice(&r.size.to_le_bytes());
            out.extend_from_slice(&r.duration.to_le_bytes());
            out.extend_from_slice(&r.flags.to_le_bytes());
            out.extend_from_slice(&r.sample.to_le_bytes());
        }
        out
    }

    /// One JSON object (the page's and the CLI's view of the file).
    pub fn to_json(&self) -> String {
        let mut m = String::new();
        let _ = write!(m, "{{\"size\":{},\"brand\":", self.size);
        push_str(&mut m, &self.brand);
        let _ = write!(
            m,
            ",\"fragmented\":{},\"moov_first\":{},\"duration_us\":{},\"tracks\":{},\"video\":",
            self.fragmented, self.moov_first, self.duration_us, self.tracks
        );
        match &self.video {
            None => m.push_str("null"),
            Some(v) => {
                let (dw, dh) = v.display();
                let _ = write!(m, "{{\"track\":{},\"codec\":", v.track);
                push_str(&mut m, &v.codec);
                m.push_str(",\"fourcc\":");
                push_str(&mut m, &v.fourcc);
                let _ = write!(
                    m,
                    ",\"family\":\"{}\",\"config\":\"{}\",\"width\":{},\"height\":{},\"display_width\":{},\"display_height\":{},\"rotation\":{},\"timescale\":{},\"packets\":{},\"frames\":{},\"start\":{},\"end\":{},\"duration_us\":{},\"fps\":{},\"vfr\":{},\"reorder\":{},\"bytes\":{},\"bitrate\":{},\"past_end\":{}}}",
                    v.family,
                    hex(&v.config),
                    v.width,
                    v.height,
                    dw,
                    dh,
                    v.rotation,
                    v.timescale,
                    v.rows.len(),
                    v.frames,
                    v.start,
                    v.end,
                    v.duration_us(),
                    num(v.fps),
                    v.vfr,
                    v.reorder,
                    v.bytes,
                    if v.duration_us() > 0 {
                        (v.bytes as u128 * 8_000_000 / v.duration_us() as u128) as u64
                    } else {
                        0
                    },
                    v.past_end
                );
            }
        }
        m.push_str(",\"audio\":");
        match &self.audio {
            None => m.push_str("null"),
            Some(a) => {
                let _ = write!(m, "{{\"track\":{},\"codec\":", a.track);
                push_str(&mut m, &a.codec);
                m.push_str(",\"fourcc\":");
                push_str(&mut m, &a.fourcc);
                let _ = write!(
                    m,
                    ",\"sample_rate\":{},\"channels\":{},\"samples\":{},\"bytes\":{},\"duration_us\":{},\"bitrate\":{},\"copyable\":{}}}",
                    a.sample_rate,
                    a.channels,
                    a.samples,
                    a.bytes,
                    a.duration_us,
                    if a.duration_us > 0 { (a.bytes as u128 * 8_000_000 / a.duration_us as u128) as u64 } else { 0 },
                    a.copyable
                );
            }
        }
        m.push_str(",\"notes\":[");
        for (i, n) in self.notes.iter().enumerate() {
            if i > 0 {
                m.push(',');
            }
            push_str(&mut m, n);
        }
        m.push_str("]}");
        m
    }
}

// --------------------------------------------------------------------- plan

/// Parse the `plan` options: the facts (`width`, `height`, `fps`,
/// `duration_us`, `video_bytes`, `audio_bytes`, `audio_samples`, `frames`,
/// `file_size`), the goal (`target_bytes` or `quality`), `res`
/// (`auto`, `original`, a short side), `mute`, `scale`.
#[allow(clippy::type_complexity)]
pub fn parse_plan(o: &Json) -> Result<(SourceFacts, Goal, Res, bool, f64), String> {
    let n = |k: &str| -> Result<u64, String> {
        o.get(k)
            .and_then(Json::as_f64)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|v| v as u64)
            .ok_or(format!("{k} missing"))
    };
    let facts = SourceFacts {
        width: n("width")?.min(1 << 16) as u32,
        height: n("height")?.min(1 << 16) as u32,
        fps: o.get("fps").and_then(Json::as_f64).unwrap_or(30.0),
        duration_us: n("duration_us")?,
        video_bytes: n("video_bytes")?,
        audio_bytes: n("audio_bytes").unwrap_or(0),
        audio_samples: n("audio_samples").unwrap_or(0),
        frames: n("frames")?,
        file_size: n("file_size")?,
    };
    let goal = if let Some(t) = o.get("target_bytes").and_then(Json::as_f64) {
        Goal::Size(t.max(0.0) as u64)
    } else {
        let q = o.get("quality").and_then(Json::as_str).unwrap_or("medium");
        Goal::Quality(Quality::parse(q).ok_or("quality is high, medium or low")?)
    };
    let res = match o.get("res") {
        None | Some(Json::Null) => Res::Auto,
        Some(Json::Num(v)) => Res::parse(&format!("{}", *v as i64)).ok_or("bad res")?,
        Some(Json::Str(s)) => Res::parse(s).ok_or("res is auto, original or a short side")?,
        _ => return Err("bad res".into()),
    };
    let mute = o.get("mute").and_then(Json::as_bool).unwrap_or(false);
    let scale = o.get("scale").and_then(Json::as_f64).unwrap_or(1.0);
    Ok((facts, goal, res, mute, scale))
}

/// A plan as one JSON object.
pub fn plan_json(p: &plan::Plan) -> String {
    let mut m = String::new();
    let _ = write!(
        m,
        "{{\"verdict\":\"{}\",\"width\":{},\"height\":{},\"short\":{},\"bitrate\":{},\"capped\":{},\"keyint_us\":{},\"estimate\":{},\"overhead\":{}",
        p.verdict.code(),
        p.width,
        p.height,
        p.short,
        p.bitrate,
        p.capped,
        p.keyint_us,
        p.estimate,
        p.overhead
    );
    if let plan::Verdict::TooSmall { min_bytes } = p.verdict {
        let _ = write!(m, ",\"min_bytes\":{min_bytes}");
    }
    m.push_str(",\"codecs\":[");
    for (i, c) in p.codecs.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        push_str(&mut m, c);
    }
    m.push_str("],\"steps\":[");
    for (i, s) in p.steps.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        let _ = write!(m, "{s}");
    }
    m.push_str("]}");
    m
}

/// `s` as a JSON string literal.
pub fn json_string(s: &str) -> String {
    let mut o = String::new();
    push_str(&mut o, s);
    o
}
