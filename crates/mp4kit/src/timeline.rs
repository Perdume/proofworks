//! The presentation timeline, computed the way FFmpeg 6.1's `mov` demuxer
//! computes it, so `ffprobe -show_packets` is a usable oracle:
//!
//! - Index timestamps start at minus the DTS shift (the largest negative
//!   composition offset, last two `ctts` entries excepted).
//! - Each non-empty edit starts decoding at the last key frame at or before
//!   its media time (audio: up to one second earlier, for decoder pre-roll),
//!   keeps samples until the first key frame past its end (one more when
//!   composition offsets exist, for trailing B-frames), and flags samples
//!   outside the edit as discard. Audio that straddles the edit start is kept
//!   and the timeline shifted back by the skipped part.
//! - Discarded samples before an edit's first shown sample get timestamps
//!   counted backwards from it, so timestamps keep rising.
//! - Video then moves so the earliest shown frame starts at the sum of the
//!   leading empty edits.
//! - Fragmented files (empty `moov` tables) skip all that: timestamps are the
//!   fragment decode times minus the first edit's media time (plus a leading
//!   empty edit); samples whose time does not move past the previous
//!   fragment's are discarded.

use crate::bytes::rescale;
use crate::read::Track;
use crate::{Error, Kind, Movie, Packet, Result};
use alloc::vec::Vec;

/// One index entry before edits.
#[derive(Clone, Copy)]
struct Old {
    sample: u32,
    pos: u64,
    size: u32,
    ts: i64,
    key: bool,
}

/// One index entry after edits, with its composition offset if it has one.
#[derive(Clone, Copy)]
struct New {
    sample: u32,
    pos: u64,
    size: u32,
    ts: i64,
    key: bool,
    discard: bool,
}

pub(crate) fn packets(m: &Movie, t: &Track) -> Result<Vec<Packet>> {
    let audio = t.info.kind == Kind::Audio;
    let video = t.info.kind == Kind::Video;
    // Edits may repeat media, but never to more packets than the file has
    // bytes (or samples, for a file of empty samples).
    let cap = (m.limits.max_samples as u64).min(m.file_size.max(t.info.sample_count as u64)) as usize;
    let shift = t.dts_shift;
    // Index of the moov samples.
    let mut old = Vec::with_capacity(t.t.count as usize);
    let start = if t.advanced { 0 } else { -t.time_offset };
    for (i, s) in crate::read::Samples::new(Some(t)).take(t.t.count as usize).enumerate() {
        old.push(Old {
            sample: i as u32,
            pos: s.offset,
            size: s.size,
            ts: start.saturating_add(s.dts).saturating_sub(shift),
            key: s.key,
        });
    }
    let ctts: &[i32] = &t.t.ctts;
    let (mut entries, mut offs): (Vec<New>, Vec<i32>) = if t.advanced && !t.info.edits.is_empty() && !old.is_empty() {
        apply_edits(&old, t, ctts, m.timescale, audio, video, cap)?
    } else {
        let e = old
            .iter()
            .map(|o| New { sample: o.sample, pos: o.pos, size: o.size, ts: o.ts, key: o.key, discard: false })
            .collect();
        (e, if t.t.has_ctts { ctts.to_vec() } else { Vec::new() })
    };
    // Fragment samples follow, each with its own offset entry.
    let base = t.t.count;
    for (i, f) in t.frag.iter().enumerate() {
        if offs.len() < entries.len() {
            offs.resize(entries.len(), 0);
        }
        entries.push(New {
            sample: base + i as u32,
            pos: f.offset,
            size: f.size,
            ts: f.dts.saturating_sub(t.time_offset),
            key: f.key,
            discard: f.overlap,
        });
        offs.push(f.cto);
    }
    let mut out = Vec::with_capacity(entries.len());
    for (k, e) in entries.iter().enumerate() {
        let pts = match offs.get(k) {
            Some(&o) => e.ts.saturating_add(shift).saturating_add(o as i64),
            None => e.ts,
        };
        out.push(Packet {
            sample: e.sample,
            offset: e.pos,
            size: e.size,
            pts,
            dts: e.ts,
            key: e.key,
            discard: e.discard,
        });
    }
    Ok(out)
}

/// FFmpeg's `ff_index_search_timestamp` with `AVSEEK_FLAG_BACKWARD` on an
/// index without discard flags: the entry at or before `want`, walked back to
/// a key frame unless `any`.
fn search_backward(old: &[Old], want: i64, any: bool) -> i64 {
    let n = old.len() as i64;
    let mut a: i64 = -1;
    let mut b: i64 = n;
    if n > 0 && old[(n - 1) as usize].ts < want {
        a = n - 1;
    }
    while b - a > 1 {
        let m = (a + b) >> 1;
        let ts = old[m as usize].ts;
        if ts >= want {
            b = m;
        }
        if ts <= want {
            a = m;
        }
    }
    let mut m = a;
    if !any {
        while m >= 0 && m < n && !old[m as usize].key {
            m -= 1;
        }
    }
    m
}

/// FFmpeg's `find_prev_closest_index`: the decode start for an edit beginning
/// at presentation time `want`. `steps` counts work against the budget.
fn prev_closest(
    old: &[Old],
    ctts: Option<&[i32]>,
    shift: i64,
    mut want: i64,
    any: bool,
    steps: &mut u64,
) -> Option<usize> {
    if shift > 0 {
        want = want.saturating_sub(shift);
    }
    let mut idx = search_backward(old, want, any);
    if idx >= 0 {
        let mut i = idx;
        while i > 0 && old[i as usize].ts == old[i as usize - 1].ts {
            if any || old[i as usize - 1].key {
                idx = i - 1;
            }
            i -= 1;
            *steps += 1;
        }
    }
    if let Some(c) = ctts {
        if idx >= 0 && (idx as usize) < c.len() {
            while idx >= 0 {
                let o = &old[idx as usize];
                if o.ts.saturating_add(c[idx as usize] as i64) <= want && o.key {
                    break;
                }
                idx -= 1;
                *steps += 1;
            }
        }
    }
    if idx >= 0 { Some(idx as usize) } else { None }
}

fn apply_edits(
    old: &[Old],
    t: &Track,
    ctts_all: &[i32],
    movie_ts: u32,
    audio: bool,
    video: bool,
    cap: usize,
) -> Result<(Vec<New>, Vec<i32>)> {
    let shift = t.dts_shift;
    let ctts = if t.t.has_ctts { Some(ctts_all) } else { None };
    let ts_track = t.info.timescale as i64;
    let mut out: Vec<New> = Vec::with_capacity(old.len());
    let mut offs: Vec<i32> = Vec::new();
    let mut entry_end: i64 = if shift > 0 { -shift } else { 0 };
    let mut empty_sum: i64 = 0;
    let mut found_non_empty = false;
    let mut first_audio_edit: i32 = -1;
    let mut min_pts: i64 = -1;
    let mut pre: Vec<i64> = Vec::new(); // durations of discarded samples before the edit's first kept one
    let budget = (cap as u64).saturating_mul(16).saturating_add(1 << 20);
    let mut steps: u64 = 0;
    let n = old.len();
    for e in &t.info.edits {
        if movie_ts == 0 {
            break;
        }
        let media_time = e.media_time;
        let duration = rescale(e.duration.min(i64::MAX as u64) as i64, ts_track, movie_ts as i64);
        let mut counter = entry_end;
        entry_end = entry_end.saturating_add(duration);
        pre.clear();
        if !found_non_empty && media_time == -1 {
            empty_sum = empty_sum.saturating_add(duration);
            continue;
        }
        found_non_empty = true;
        if audio {
            first_audio_edit = if first_audio_edit < 0 { 1 } else { 0 };
        }
        let mut search = media_time;
        if audio {
            search = search.saturating_sub(ts_track).max(old[0].ts);
        }
        let start = prev_closest(old, ctts, shift, search, false, &mut steps)
            .or_else(|| prev_closest(old, ctts, shift, search, true, &mut steps))
            .unwrap_or(0);
        let mut started = false;
        let mut key_after = false;
        let edit_end = duration.saturating_add(media_time);
        let mut i = start;
        while i < n {
            steps += 1;
            if steps > budget || out.len() >= cap {
                return Err(Error::Limit("edit list"));
            }
            let cur = &old[i];
            let frame = if i + 1 < n { old[i + 1].ts.saturating_sub(cur.ts) } else { duration };
            let mut cts = cur.ts.saturating_add(shift);
            let mut off = None;
            if let Some(c) = ctts {
                if let Some(&o) = c.get(i) {
                    cts = cts.saturating_add(o as i64);
                    off = Some(o);
                }
            }
            let mut discard = false;
            if cts < media_time || cts >= edit_end {
                if audio && cts < media_time && cts.saturating_add(frame) > media_time && first_audio_edit > 0 {
                    // priming that straddles the start: kept, timeline moved back
                    counter = counter.saturating_sub(media_time.saturating_sub(cts));
                    if !started {
                        started = true;
                        backdate(&mut out, counter, &pre);
                        pre.clear();
                    }
                } else {
                    discard = true;
                    if !started {
                        pre.push(frame);
                    }
                }
            } else {
                let p = counter.saturating_add(off.unwrap_or(0) as i64).saturating_add(shift);
                min_pts = if min_pts < 0 { p } else { min_pts.min(p) };
                if !started {
                    started = true;
                    backdate(&mut out, counter, &pre);
                    pre.clear();
                }
            }
            out.push(New { sample: cur.sample, pos: cur.pos, size: cur.size, ts: counter, key: cur.key, discard });
            if let Some(o) = off {
                offs.push(o);
            }
            if started {
                counter = counter.saturating_add(frame);
            }
            if cts.saturating_add(frame) >= edit_end && (cur.key || audio) {
                if ctts.is_some() && !audio && !key_after {
                    key_after = true;
                    i += 1;
                    continue;
                }
                break;
            }
            i += 1;
        }
    }
    min_pts = min_pts.saturating_sub(empty_sum);
    if video && min_pts > 0 {
        for e in out.iter_mut() {
            e.ts = e.ts.saturating_sub(min_pts);
        }
    }
    Ok((out, offs))
}

/// Give the discarded entries just pushed timestamps counted back from `end`.
fn backdate(out: &mut [New], mut end: i64, durations: &[i64]) {
    let n = out.len();
    for (k, d) in durations.iter().rev().enumerate() {
        end = end.saturating_sub(*d);
        if let Some(e) = n.checked_sub(1 + k).and_then(|j| out.get_mut(j)) {
            e.ts = end;
        }
    }
}
