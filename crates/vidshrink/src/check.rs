//! A result against its original: is it what the page promises?
//!
//! H.264 video with every shown frame and the rotation tag, the same length
//! within one frame, the sound copied byte for byte with the same timing, the
//! index in front, and (when asked) at most the size limit.

use std::fmt::Write as _;

use mp4kit::{Error, Movie, Source};

use crate::pick_tracks;

/// One problem with a result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Rule id (`vidshrink/<kebab-name>`).
    pub rule: &'static str,
    /// `low`, `medium` or `high`.
    pub severity: &'static str,
    /// What is wrong.
    pub message: String,
}

/// What [`check`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// No `medium` or `high` finding.
    pub ok: bool,
    /// The problems.
    pub findings: Vec<Finding>,
    /// Facts as a JSON object (sizes, frames, lengths, codecs).
    pub facts: String,
}

struct Side {
    codec: String,
    width: u32,
    height: u32,
    rotation: u16,
    frames: u64,
    /// shown span of the video, microseconds
    span_us: f64,
    /// end of the last shown packet of any picked track, microseconds
    end_us: f64,
    audio: Option<usize>,
}

fn shown(movie: &Movie, i: usize) -> Result<(u64, f64, f64), Error> {
    let t = movie.track(i).expect("track");
    let durs: Vec<u32> = movie.samples(i).map(|s| s.duration).collect();
    let (mut n, mut a, mut b) = (0u64, i64::MAX, i64::MIN);
    for p in movie.packets(i)? {
        if p.discard || p.offset.saturating_add(p.size as u64) > movie.file_size {
            continue;
        }
        n += 1;
        a = a.min(p.pts);
        b = b.max(p.pts.saturating_add(durs.get(p.sample as usize).copied().unwrap_or(0) as i64));
    }
    if n == 0 {
        return Ok((0, 0.0, 0.0));
    }
    let k = 1e6 / t.timescale.max(1) as f64;
    Ok((n, a as f64 * k, b as f64 * k))
}

fn side(movie: &Movie) -> Result<Side, Error> {
    let (v, a) = pick_tracks(movie);
    let v = v.ok_or(Error::Mux("no video track"))?;
    let t = movie.track(v).expect("track");
    let (frames, start, end) = shown(movie, v)?;
    let mut end_us = end;
    if let Some(a) = a {
        end_us = end_us.max(shown(movie, a)?.2);
    }
    Ok(Side {
        codec: t.codec.clone(),
        width: t.width,
        height: t.height,
        rotation: t.rotation,
        frames,
        span_us: end - start,
        end_us,
        audio: a,
    })
}

/// Compare `result` with `original`; `limit` is the size goal in bytes.
pub fn check(original: &dyn Source, result: &dyn Source, limit: Option<u64>) -> Result<Report, Error> {
    let om = Movie::open(original)?;
    let rm = Movie::open(result)?;
    let o = side(&om)?;
    let r = side(&rm)?;
    let mut f = Vec::new();
    let mut add = |rule, severity, message: String| f.push(Finding { rule, severity, message });
    if !r.codec.starts_with("avc1.") && !r.codec.starts_with("avc3.") {
        add("vidshrink/not-h264", "high", format!("the result's video is {}, not H.264", r.codec));
    }
    if !rm.moov_first {
        add(
            "vidshrink/index-at-end",
            "medium",
            "the index (moov) is not in front: players must read the whole file first".into(),
        );
    }
    if r.rotation != o.rotation {
        add(
            "vidshrink/rotation",
            "high",
            format!("rotation {} in the result, {} in the original", r.rotation, o.rotation),
        );
    }
    if r.frames != o.frames {
        add(
            "vidshrink/frames",
            "medium",
            format!("{} frames shown in the result, {} in the original", r.frames, o.frames),
        );
    }
    let frame_us = if o.frames > 0 { o.span_us / o.frames as f64 } else { 0.0 };
    let d_span = r.span_us - o.span_us;
    let d_end = r.end_us - o.end_us;
    if d_span.abs() > frame_us + 1.0 || d_end.abs() > frame_us + 1.0 {
        add(
            "vidshrink/length",
            "high",
            format!(
                "length differs by {:.0} µs (video) and {:.0} µs (file), more than one frame ({:.0} µs)",
                d_span, d_end, frame_us
            ),
        );
    }
    let mut same_audio = None;
    match (o.audio, r.audio) {
        (Some(_), None) => add("vidshrink/no-sound", "low", "the result has no sound (removed on purpose?)".into()),
        (None, Some(_)) => add("vidshrink/extra-sound", "medium", "the result has sound the original does not".into()),
        (Some(oa), Some(ra)) => {
            let (ot, rt) = (om.track(oa).expect("track"), rm.track(ra).expect("track"));
            let mut diff = None;
            if ot.codec_config != rt.codec_config || ot.codec != rt.codec || ot.timescale != rt.timescale {
                diff = Some("the sound's format changed".to_string());
            }
            let os: Vec<_> = om.samples(oa).filter(|s| s.offset + s.size as u64 <= om.file_size).collect();
            let rs: Vec<_> = rm.samples(ra).collect();
            if diff.is_none() && os.len() != rs.len() {
                diff = Some(format!("{} sound samples in the result, {} in the original", rs.len(), os.len()));
            }
            if diff.is_none() {
                let (o0, r0) = (os.first().map_or(0, |s| s.dts), rs.first().map_or(0, |s| s.dts));
                let (mut ob, mut rb) = (Vec::new(), Vec::new());
                for (k, (x, y)) in os.iter().zip(&rs).enumerate() {
                    if x.size != y.size
                        || x.duration != y.duration
                        || x.dts - o0 != y.dts - r0
                        || x.cts - x.dts != y.cts - y.dts
                    {
                        diff = Some(format!("sound sample {k} has other timing or size"));
                        break;
                    }
                    ob.resize(x.size as usize, 0);
                    rb.resize(y.size as usize, 0);
                    if !original.read_at(x.offset, &mut ob) || !result.read_at(y.offset, &mut rb) || ob != rb {
                        diff = Some(format!("sound sample {k} has other bytes"));
                        break;
                    }
                }
            }
            if diff.is_none() && ot.edits.len() != rt.edits.len() {
                diff = Some("the sound's edit list changed".into());
            }
            same_audio = Some(diff.is_none());
            if let Some(d) = diff {
                add("vidshrink/sound-changed", "high", d);
            }
        }
        (None, None) => {}
    }
    if let Some(l) = limit {
        if rm.file_size > l {
            add("vidshrink/too-big", "high", format!("{} bytes, over the limit of {l}", rm.file_size));
        }
    }
    let ok = !f.iter().any(|x| x.severity != "low");
    let mut facts = String::new();
    let _ = write!(
        facts,
        "{{\"original_size\":{},\"result_size\":{},\"codec\":{},\"width\":{},\"height\":{},\"rotation\":{},\"frames\":{},\"original_frames\":{},\"length_delta_us\":{:.0},\"frame_us\":{:.0},\"sound_same\":{}}}",
        om.file_size,
        rm.file_size,
        crate::json_string(&r.codec),
        r.width,
        r.height,
        r.rotation,
        r.frames,
        o.frames,
        d_end,
        frame_us,
        match same_audio {
            Some(b) =>
                if b {
                    "true"
                } else {
                    "false"
                },
            None => "null",
        }
    );
    Ok(Report { ok, findings: f, facts })
}
