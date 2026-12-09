//! The result file: the browser's H.264 frames and the original sound,
//! copied sample for sample, in one MP4 with the index in front.
//!
//! Nothing here touches sample bytes. The output is a list of [`Part`]s: the
//! head (`ftyp`, `moov`, `mdat` header) as bytes, and byte ranges of two
//! sources the caller holds: [`ORIGINAL`] (the dropped file, for the sound)
//! and [`ENCODED`] (the encoder's chunks laid back to back in the order the
//! frames were given). In a browser they become one `Blob` of slices.

use std::fmt::Write as _;

use mp4kit::{Edit, Error, Kind, MuxOptions, Muxer, Part, Payload, SampleMeta, Source, TrackInfo};

use crate::json::Json;
use crate::{Movie, Output, error, error_code, pick_tracks};

/// Source number of the original file in [`Part::Ref`].
pub const ORIGINAL: u32 = 0;
/// Source number of the encoded video (chunks back to back) in [`Part::Ref`].
pub const ENCODED: u32 = 1;
/// Bytes per frame row of the `mux` input: pts i64, size u32, duration u32,
/// flags u32 (1 = key frame), reserved u32; little-endian.
pub const FRAME_ROW: usize = 24;

/// The new video track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoOut {
    /// Sample entry type (`avc1`).
    pub fourcc: [u8; 4],
    /// The encoder's `decoderConfig.description` (an `avcC` record).
    pub config: Vec<u8>,
    /// Encoded width.
    pub width: u32,
    /// Encoded height.
    pub height: u32,
    /// Timescale of the frames' times (the original video's).
    pub timescale: u32,
    /// Clockwise rotation to tag (the original's).
    pub rotation: u16,
}

/// One encoded frame, in the order the encoder produced it (decoding order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Presentation time on the original's (FFmpeg) timeline, in
    /// [`VideoOut::timescale`] units.
    pub pts: i64,
    /// Encoded size in bytes.
    pub size: u32,
    /// How long it is shown (used for the last frame).
    pub duration: u32,
    /// Key frame.
    pub key: bool,
}

/// What [`mux`] laid out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Muxed {
    /// The file, in order.
    pub parts: Vec<Part>,
    /// Total size in bytes.
    pub size: u64,
    /// Bytes of the head (`ftyp`, `moov`, `mdat` header).
    pub head: u64,
    /// Bytes of video samples.
    pub video_bytes: u64,
    /// Bytes of copied sound samples.
    pub audio_bytes: u64,
    /// Number of copied sound samples.
    pub audio_samples: u64,
}

fn rescale_up(a: i64, num: i64, den: i64) -> u64 {
    if den <= 0 || a <= 0 {
        return 0;
    }
    let n = a as i128 * num as i128;
    ((n + den as i128 - 1) / den as i128).clamp(0, u64::MAX as i128) as u64
}

/// Decoding times for frames given in decoding order with presentation times
/// `pts`: the presentation times in ascending order, moved back by the
/// largest amount a frame is shown before its slot (B-frames), so no frame is
/// shown before it is decoded. Returns the times and that shift.
pub fn decode_times(pts: &[i64]) -> (Vec<i64>, i64) {
    let mut sorted = pts.to_vec();
    sorted.sort_unstable();
    let shift = sorted.iter().zip(pts).map(|(s, p)| s.saturating_sub(*p)).max().unwrap_or(0).max(0);
    (sorted.iter().map(|s| s.saturating_sub(shift)).collect(), shift)
}

/// Lay out the result: the video track from `frames` (sample bytes in source
/// [`ENCODED`], back to back), then the sound track `audio` of `movie` copied
/// from source [`ORIGINAL`] (only samples inside the file's `size` bytes).
///
/// The video keeps its place on the original timeline: when its first frame
/// is shown later than 0 an empty edit holds it back, as in the original.
pub fn mux(movie: &Movie, size: u64, video: &VideoOut, frames: &[Frame], audio: Option<usize>) -> Result<Muxed, Error> {
    if frames.is_empty() {
        return Err(Error::Mux("no video frames"));
    }
    if video.timescale == 0 {
        return Err(Error::Mux("video timescale is 0"));
    }
    let movie_ts = if movie.timescale > 0 { movie.timescale } else { 1000 };
    let pts: Vec<i64> = frames.iter().map(|f| f.pts).collect();
    let (dts, shift) = decode_times(&pts);
    let p0 = dts[0].saturating_add(shift);
    let end = frames.iter().map(|f| f.pts.saturating_add(f.duration as i64)).max().unwrap_or(p0);
    let mut v = TrackInfo::new(Kind::Video, video.fourcc, video.config.clone(), video.timescale);
    v.width = video.width;
    v.height = video.height;
    let mut v = v.with_rotation(video.rotation);
    if shift > 0 || p0 != 0 {
        let ts = video.timescale as i64;
        if p0 > 0 {
            v.edits.push(Edit { duration: rescale_up(p0, movie_ts as i64, ts), media_time: -1, rate: 0x10000 });
        }
        v.edits.push(Edit {
            duration: rescale_up(end.saturating_sub(p0), movie_ts as i64, ts),
            media_time: p0,
            rate: 0x10000,
        });
        v.edit_timescale = movie_ts;
    }
    let mut mux = Muxer::new(MuxOptions { timescale: movie_ts, ..MuxOptions::default() });
    let vt = mux.add_track(&v)?;
    let mut offset = 0u64;
    for (f, d) in frames.iter().zip(&dts) {
        let meta = SampleMeta { dts: *d, cts: f.pts, duration: f.duration, key: f.key };
        mux.push(vt, meta, Payload::Ref { source: ENCODED, offset, len: f.size })?;
        offset += f.size as u64;
    }
    let (mut audio_bytes, mut audio_samples) = (0u64, 0u64);
    if let Some(a) = audio {
        let info = movie.track(a).ok_or(Error::Mux("no such sound track"))?;
        let at = mux.add_track(info)?;
        for s in movie.samples(a) {
            if s.offset.checked_add(s.size as u64).is_none_or(|e| e > size) {
                break;
            }
            let meta = SampleMeta { dts: s.dts, cts: s.cts, duration: s.duration, key: s.key };
            mux.push(at, meta, Payload::Ref { source: ORIGINAL, offset: s.offset, len: s.size })?;
            audio_bytes += s.size as u64;
            audio_samples += 1;
        }
    }
    let parts = mux.finish()?;
    let total = mp4kit::parts_len(&parts);
    let head = total - offset - audio_bytes;
    Ok(Muxed { parts, size: total, head, video_bytes: offset, audio_bytes, audio_samples })
}

/// Parse the `mux` frame rows (see [`FRAME_ROW`]).
pub fn parse_frames(input: &[u8]) -> Result<Vec<Frame>, &'static str> {
    if input.len() % FRAME_ROW != 0 {
        return Err("frame table length is not a multiple of 24");
    }
    let u32_at = |r: &[u8], i: usize| u32::from_le_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]);
    Ok(input
        .chunks_exact(FRAME_ROW)
        .map(|r| Frame {
            pts: i64::from_le_bytes(r[0..8].try_into().expect("8 bytes")),
            size: u32_at(r, 8),
            duration: u32_at(r, 12),
            key: u32_at(r, 16) & 1 != 0,
        })
        .collect())
}

/// Frames as `mux` input rows.
pub fn frame_rows(frames: &[Frame]) -> Vec<u8> {
    let mut v = Vec::with_capacity(frames.len() * FRAME_ROW);
    for f in frames {
        v.extend_from_slice(&f.pts.to_le_bytes());
        v.extend_from_slice(&f.size.to_le_bytes());
        v.extend_from_slice(&f.duration.to_le_bytes());
        v.extend_from_slice(&(f.key as u32).to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
    }
    v
}

/// The `mux` operation: `input` is the frame rows, `opts` is
/// `{"video": {"config": hex, "fourcc": "avc1", "width", "height", "timescale",
/// "rotation"}, "audio": true}` and `src` the original file. Metadata:
/// `size`, `head`, `video_bytes`, `audio_bytes`, `audio_samples`, and `parts`:
/// `[0, data offset, length]` for bytes in the output's data, `[1, source,
/// offset, length]` for a range of source 0 (original) or 1 (encoded video),
/// `[2, length]` for zeros.
pub fn run(src: &dyn Source, input: &[u8], o: &Json) -> Output {
    let frames = match parse_frames(input) {
        Ok(f) => f,
        Err(e) => return error("options", e),
    };
    let Some(vo) = o.get("video") else { return error("options", "video missing") };
    let n = |k: &str| vo.get(k).and_then(Json::as_f64).filter(|v| *v >= 0.0 && v.fract() == 0.0 && *v < 4.3e9);
    let Some(config) = vo.get("config").and_then(Json::as_str).and_then(crate::unhex) else {
        return error("options", "video.config must be hex");
    };
    let fourcc = match vo.get("fourcc").and_then(Json::as_str).unwrap_or("avc1").as_bytes() {
        f if f.len() == 4 => [f[0], f[1], f[2], f[3]],
        _ => return error("options", "video.fourcc must be 4 characters"),
    };
    let (Some(width), Some(height), Some(timescale)) = (n("width"), n("height"), n("timescale")) else {
        return error("options", "video.width, height and timescale are needed");
    };
    let video = VideoOut {
        fourcc,
        config,
        width: width as u32,
        height: height as u32,
        timescale: timescale as u32,
        rotation: n("rotation").unwrap_or(0.0) as u16,
    };
    let movie = match Movie::open(src) {
        Ok(m) => m,
        Err(e) => return error(error_code(&e), &e.to_string()),
    };
    let audio = if o.get("audio").and_then(Json::as_bool).unwrap_or(true) { pick_tracks(&movie).1 } else { None };
    let audio =
        audio.filter(|&a| movie.track(a).is_some_and(|t| Muxer::new(MuxOptions::default()).add_track(t).is_ok()));
    let m = match mux(&movie, movie.file_size, &video, &frames, audio) {
        Ok(m) => m,
        Err(e) => return error(error_code(&e), &e.to_string()),
    };
    let mut meta = String::new();
    let _ = write!(
        meta,
        "{{\"size\":{},\"head\":{},\"video_bytes\":{},\"audio_bytes\":{},\"audio_samples\":{},\"parts\":[",
        m.size, m.head, m.video_bytes, m.audio_bytes, m.audio_samples
    );
    let mut data = Vec::new();
    for (i, p) in m.parts.iter().enumerate() {
        if i > 0 {
            meta.push(',');
        }
        match p {
            Part::Bytes(b) => {
                let _ = write!(meta, "[0,{},{}]", data.len(), b.len());
                data.extend_from_slice(b);
            }
            Part::Ref { source, offset, len } => {
                let _ = write!(meta, "[1,{source},{offset},{len}]");
            }
            Part::Zeros(n) => {
                let _ = write!(meta, "[2,{n}]");
            }
        }
    }
    meta.push_str("]}");
    Output { meta, data }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_times_without_reordering_are_the_pts() {
        assert_eq!(decode_times(&[0, 512, 1024]), (vec![0, 512, 1024], 0));
    }

    #[test]
    fn decode_times_with_b_frames_never_follow_their_pts() {
        // I P B B as an encoder hands them out: shown at 0, 3, 1, 2
        let pts = [0, 3, 1, 2];
        let (dts, shift) = decode_times(&pts);
        assert_eq!(shift, 1);
        assert_eq!(dts, vec![-1, 0, 1, 2]);
        assert!(dts.iter().zip(pts).all(|(d, p)| *d <= p));
    }

    #[test]
    fn rows_round_trip() {
        let f = vec![
            Frame { pts: -3, size: 7, duration: 512, key: true },
            Frame { pts: i64::MAX, size: u32::MAX, duration: 0, key: false },
        ];
        assert_eq!(parse_frames(&frame_rows(&f)).unwrap(), f);
        assert!(parse_frames(&[0; 23]).is_err());
    }
}
