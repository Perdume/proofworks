//! The reader: top-level walk through [`Source`], `moov` and `moof` parsing,
//! compact sample tables and the lazy sample iterator.

use crate::bytes::{Cur, atoms, be32, be64, child};
use crate::{Edit, Error, IDENTITY, Kind, Limits, Movie, Result, Sample, Source, TrackInfo, codec, rotation_of};
use alloc::vec;
use alloc::vec::Vec;

/// A track: what it is, and where its samples are.
#[derive(Clone, Debug)]
pub(crate) struct Track {
    pub(crate) info: TrackInfo,
    pub(crate) t: Tables,
    pub(crate) frag: Vec<FragSample>,
    /// Largest negated composition offset (FFmpeg's `dts_shift`).
    pub(crate) dts_shift: i64,
    /// FFmpeg applies edit lists to the moov samples of this track.
    pub(crate) advanced: bool,
    /// Edit-list start minus leading empty edit (track timescale), used when
    /// edit lists are not applied (fragmented files).
    pub(crate) time_offset: i64,
}

/// Sample tables from `stbl`, kept in their compact form.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tables {
    pub(crate) stts: Vec<(u32, u32)>,
    /// Composition offset per sample (expanded, at most `count` long).
    pub(crate) ctts: Vec<i32>,
    pub(crate) has_ctts: bool,
    pub(crate) stss: Vec<u32>,
    pub(crate) keyframe_absent: bool,
    pub(crate) stps: Vec<u32>,
    pub(crate) rap: Vec<(u32, u32)>,
    pub(crate) sizes: Vec<u32>,
    pub(crate) const_size: u32,
    pub(crate) stsc: Vec<(u32, u32, u32)>,
    pub(crate) chunks: Vec<u64>,
    /// Samples the tables yield (stsz count cut to what the chunks hold).
    pub(crate) count: u32,
    pub(crate) audio: bool,
}

/// A sample from a `trun`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FragSample {
    pub(crate) offset: u64,
    pub(crate) size: u32,
    pub(crate) duration: u32,
    /// Media decode time (from `tfdt` or continued).
    pub(crate) dts: i64,
    pub(crate) cto: i32,
    pub(crate) key: bool,
    /// FFmpeg's "fragments overlap in time" discard.
    pub(crate) overlap: bool,
}

#[derive(Clone, Copy, Default)]
struct Trex {
    track: u32,
    duration: u32,
    size: u32,
    flags: u32,
}

fn read_vec(src: &dyn Source, off: u64, len: u64) -> Result<Vec<u8>> {
    let n = usize::try_from(len).map_err(|_| Error::Limit("box size"))?;
    let mut v = vec![0u8; n];
    if !src.read_at(off, &mut v) {
        return Err(Error::Read);
    }
    Ok(v)
}

pub(crate) fn open(src: &dyn Source, limits: Limits) -> Result<Movie> {
    let size = src.size();
    let mut m = Movie {
        major_brand: [0; 4],
        compatible_brands: Vec::new(),
        timescale: 0,
        duration: 0,
        fragmented: false,
        moov_first: false,
        file_size: size,
        tracks: Vec::new(),
        limits,
    };
    // Every real sample takes at least one byte of the file.
    let sample_cap = (limits.max_samples as u64).min(size) as u32;
    let mut total_samples: u64 = 0;
    let mut trex: Vec<Trex> = Vec::new();
    let mut have_moov = false;
    let mut seen_mdat = false;
    let mut off = 0u64;
    let mut boxes = 0u32;
    // track_end per track (media time just after the last sample seen)
    let mut ends: Vec<i64> = Vec::new();
    while off < size {
        boxes += 1;
        if boxes > limits.max_top_boxes {
            return Err(Error::Limit("top-level boxes"));
        }
        let left = size - off;
        if left < 8 {
            break;
        }
        let mut h = [0u8; 16];
        let hn = if left >= 16 { 16 } else { 8 };
        if !src.read_at(off, &mut h[..hn]) {
            return Err(Error::Read);
        }
        let typ = [h[4], h[5], h[6], h[7]];
        let (hl, bsize) = match be32(&h) {
            0 => (8u64, left),
            1 => {
                if hn < 16 {
                    break;
                }
                (16, be64(&h[8..]))
            }
            n => (8, n as u64),
        };
        if boxes == 1 && !plausible_first(&typ) {
            return Err(Error::NotMp4);
        }
        if bsize < hl {
            if have_moov {
                break;
            }
            return Err(if boxes == 1 { Error::NotMp4 } else { Error::NoMovie });
        }
        let fits = bsize <= left;
        match &typ {
            b"ftyp" if m.compatible_brands.is_empty() && m.major_brand == [0; 4] => {
                let body = read_vec(src, off + hl, bsize.min(left).min(4096) - hl.min(bsize))?;
                let mut c = Cur::new(&body);
                if let Some(b) = c.fourcc() {
                    m.major_brand = b;
                }
                let _ = c.u32();
                while let Some(b) = c.fourcc() {
                    m.compatible_brands.push(b);
                }
            }
            b"moov" if !have_moov => {
                if !fits {
                    return Err(Error::Truncated);
                }
                if bsize - hl > limits.max_moov {
                    return Err(Error::Limit("moov size"));
                }
                let body = read_vec(src, off + hl, bsize - hl)?;
                let (mv, tx) = parse_moov(&body, &limits, sample_cap, &mut total_samples, size)?;
                m.timescale = mv.0;
                m.duration = mv.1;
                m.tracks = mv.2;
                trex = tx;
                ends = m.tracks.iter().map(|t| t.t.stts_total()).collect();
                have_moov = true;
                m.moov_first = !seen_mdat;
            }
            b"moof" => {
                if !fits {
                    break; // a recording cut inside its last fragment
                }
                if !have_moov {
                    // fragments before the movie header cannot be placed; skip
                } else {
                    if bsize - hl > limits.max_moof {
                        return Err(Error::Limit("moof size"));
                    }
                    let body = read_vec(src, off + hl, bsize - hl)?;
                    m.fragmented = true;
                    parse_moof(&body, off, &mut m.tracks, &trex, &mut ends, sample_cap, &mut total_samples)?;
                }
            }
            b"mdat" => seen_mdat = true,
            b"cmov" => return Err(Error::Unsupported("compressed movie header")),
            _ => {}
        }
        if !fits {
            break;
        }
        off += bsize;
    }
    if !have_moov {
        return Err(if boxes <= 1 && size < 8 { Error::NotMp4 } else { Error::NoMovie });
    }
    // FFmpeg turns off edit-list rewriting for every track read after the
    // first one whose moov tables are empty (a fragmented file).
    let mut advanced = true;
    for t in m.tracks.iter_mut() {
        if t.t.stts.is_empty() {
            advanced = false;
        }
        t.advanced = advanced;
        t.info.sample_count = t.t.count + t.frag.len() as u32;
        t.time_offset = time_offset(&t.info, m.timescale);
        let mut past = 0u32;
        for s in Samples::new(Some(t)) {
            if s.offset.checked_add(s.size as u64).is_none_or(|e| e > size) {
                past += 1;
            }
        }
        t.info.samples_past_end = past;
        for f in &t.frag {
            t.dts_shift = t.dts_shift.max(-(f.cto as i64));
        }
    }
    Ok(m)
}

/// Box types a real MP4 / MOV can start with.
fn plausible_first(t: &[u8; 4]) -> bool {
    matches!(
        t,
        b"ftyp"
            | b"moov"
            | b"mdat"
            | b"free"
            | b"skip"
            | b"wide"
            | b"pnot"
            | b"styp"
            | b"sidx"
            | b"uuid"
            | b"pdin"
            | b"junk"
            | b"PICT"
    )
}

type MoovOut = (u32, u64, Vec<Track>);

fn parse_moov(d: &[u8], limits: &Limits, cap: u32, total: &mut u64, file: u64) -> Result<(MoovOut, Vec<Trex>)> {
    let mut timescale = 0;
    let mut duration = 0;
    if let Some(a) = child(d, b"mvhd") {
        let mut c = Cur::new(a.body);
        if let Some((v, _)) = c.full() {
            if v == 1 {
                let _ = c.skip(16);
                timescale = c.u32().unwrap_or(0);
                duration = c.u64().unwrap_or(0);
            } else {
                let _ = c.skip(8);
                timescale = c.u32().unwrap_or(0);
                duration = c.u32().unwrap_or(0) as u64;
            }
        }
    }
    let mut tracks = Vec::new();
    let mut trex = Vec::new();
    for a in atoms(d) {
        match &a.typ {
            b"trak" => {
                if tracks.len() as u32 >= limits.max_tracks {
                    return Err(Error::Limit("tracks"));
                }
                let t = parse_trak(a.body, timescale, limits)?;
                *total += t.t.count as u64;
                if *total > cap as u64 {
                    return Err(Error::Limit("samples"));
                }
                tracks.push(t);
            }
            b"mvex" => {
                for x in atoms(a.body).filter(|x| &x.typ == b"trex") {
                    let mut c = Cur::new(x.body);
                    let _ = c.full();
                    let (Some(track), Some(_desc), Some(duration), Some(size), Some(flags)) =
                        (c.u32(), c.u32(), c.u32(), c.u32(), c.u32())
                    else {
                        continue;
                    };
                    trex.push(Trex { track, duration, size, flags });
                }
            }
            _ => {}
        }
    }
    let _ = file;
    Ok(((timescale, duration, tracks), trex))
}

fn parse_trak(d: &[u8], movie_ts: u32, limits: &Limits) -> Result<Track> {
    let mut info = TrackInfo::new(Kind::Other, [0; 4], Vec::new(), 0);
    info.handler = [0; 4];
    info.codec.clear();
    info.edit_timescale = movie_ts;
    info.matrix = IDENTITY;
    if let Some(a) = child(d, b"tkhd") {
        let mut c = Cur::new(a.body);
        if let Some((v, _)) = c.full() {
            let _ = c.skip(if v == 1 { 16 } else { 8 });
            info.id = c.u32().unwrap_or(0);
            let _ = c.skip(if v == 1 { 12 } else { 8 });
            let _ = c.skip(16); // reserved, layer, group, volume, reserved
            let mut m = [0i32; 9];
            let mut ok = true;
            for x in m.iter_mut() {
                match c.i32() {
                    Some(v) => *x = v,
                    None => ok = false,
                }
            }
            if ok {
                info.matrix = m;
            }
            info.display_width = c.u32().unwrap_or(0) >> 16;
            info.display_height = c.u32().unwrap_or(0) >> 16;
        }
    }
    info.rotation = rotation_of(&info.matrix);
    if let Some(e) = child(d, b"edts").and_then(|e| child(e.body, b"elst")) {
        info.edits = parse_elst(e.body, limits.max_edits);
    }
    let mut t = Tables::default();
    let mut dts_shift = 0i64;
    if let Some(mdia) = child(d, b"mdia") {
        if let Some(a) = child(mdia.body, b"mdhd") {
            let mut c = Cur::new(a.body);
            if let Some((v, _)) = c.full() {
                let _ = c.skip(if v == 1 { 16 } else { 8 });
                info.timescale = c.u32().unwrap_or(0);
                info.duration = if v == 1 { c.u64().unwrap_or(0) } else { c.u32().unwrap_or(0) as u64 };
                let l = c.u16().unwrap_or(0);
                info.language = if l >= 0x400 {
                    let ch = |s: u16| (((l >> s) & 31) as u8).wrapping_add(0x60);
                    let v = [ch(10), ch(5), ch(0)];
                    if v.iter().all(|b| b.is_ascii_lowercase()) { v } else { *b"und" }
                } else {
                    *b"und"
                };
            }
        }
        if let Some(a) = child(mdia.body, b"hdlr") {
            let mut c = Cur::new(a.body);
            let _ = c.full();
            let _ = c.u32();
            if let Some(h) = c.fourcc() {
                info.handler = h;
            }
        }
        info.kind = match &info.handler {
            b"vide" => Kind::Video,
            b"soun" => Kind::Audio,
            _ => Kind::Other,
        };
        t.audio = info.kind == Kind::Audio;
        if let Some(stbl) = child(mdia.body, b"minf").and_then(|m| child(m.body, b"stbl")) {
            dts_shift = parse_stbl(stbl.body, &mut t, &mut info);
        }
    }
    if info.codec.is_empty() {
        info.codec = codec::fourcc_str(&info.fourcc);
    }
    Ok(Track { info, t, frag: Vec::new(), dts_shift, advanced: true, time_offset: 0 })
}

fn parse_elst(b: &[u8], max: u32) -> Vec<Edit> {
    let mut c = Cur::new(b);
    let Some((v, _)) = c.full() else { return Vec::new() };
    let Some(n) = c.u32() else { return Vec::new() };
    let es = if v == 1 { 20 } else { 12 };
    // FFmpeg trusts the box size over a disagreeing count.
    let fit = c.left() / es;
    let n = if (n as u64).checked_mul(es as u64) != Some(c.left() as u64) { fit } else { n as usize };
    let n = n.min(max as usize);
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let (duration, media_time) = if v == 1 {
            (c.u64().unwrap_or(0), c.u64().unwrap_or(0) as i64)
        } else {
            (c.u32().unwrap_or(0) as u64, c.i32().unwrap_or(0) as i64)
        };
        let rate = c.i32().unwrap_or(0x10000);
        out.push(Edit { duration, media_time, rate });
    }
    out
}

/// Fill the tables; returns FFmpeg's `dts_shift` from `ctts`.
fn parse_stbl(d: &[u8], t: &mut Tables, info: &mut TrackInfo) -> i64 {
    let mut dts_shift = 0i64;
    let mut stsz_count = 0u32;
    let mut ctts_runs: Vec<(u32, i32)> = Vec::new();
    for a in atoms(d) {
        let mut c = Cur::new(a.body);
        let Some((ver, _)) = c.full() else { continue };
        match &a.typ {
            b"stsd" => {
                let (n, e) = codec::parse_stsd(a.body, info.kind == Kind::Video, info.kind == Kind::Audio);
                info.descriptions = n;
                info.fourcc = e.fourcc;
                info.codec = e.codec;
                info.codec_config = e.config;
                info.width = e.width;
                info.height = e.height;
                info.sample_rate = e.sample_rate;
                info.channels = e.channels;
                info.sample_entry = e.raw;
            }
            b"stts" if t.stts.is_empty() => {
                let n = counted(&mut c, 8);
                t.stts.reserve(n);
                for _ in 0..n {
                    let (Some(k), Some(d)) = (c.u32(), c.u32()) else { break };
                    t.stts.push((k, d));
                }
            }
            b"ctts" if ctts_runs.is_empty() => {
                let Some(n) = c.u32() else { continue };
                let n = n.min((c.left() / 8) as u32);
                let mut runs = Vec::with_capacity(n as usize);
                let mut invalid = false;
                for i in 0..n {
                    let (Some(k), Some(off)) = (c.i32(), c.i32()) else { break };
                    if k <= 0 {
                        continue;
                    }
                    runs.push((k as u32, off));
                    // FFmpeg's rules: huge offsets void the box; the last two
                    // entries do not move the DTS shift.
                    if i + 2 < n {
                        if !(-(1 << 28)..=(1 << 28)).contains(&off) {
                            invalid = true;
                            break;
                        }
                        if off < 0 {
                            dts_shift = dts_shift.max(-(off.max(-i32::MAX) as i64));
                        }
                    }
                }
                let _ = ver;
                if invalid {
                    runs.clear();
                    dts_shift = 0;
                }
                ctts_runs = runs;
            }
            b"stss" => {
                let Some(n) = c.u32() else { continue };
                if n == 0 {
                    t.keyframe_absent = true;
                    continue;
                }
                let n = (n as usize).min(c.left() / 4);
                t.stss = (0..n).map_while(|_| c.u32()).collect();
            }
            b"stps" => {
                let Some(n) = c.u32() else { continue };
                let n = (n as usize).min(c.left() / 4);
                t.stps = (0..n).map_while(|_| c.u32()).collect();
            }
            b"sbgp" => {
                let Some(gt) = c.fourcc() else { continue };
                if &gt != b"rap " {
                    continue;
                }
                if ver == 1 {
                    let _ = c.u32();
                }
                let n = counted(&mut c, 8);
                t.rap = (0..n).map_while(|_| Some((c.u32()?, c.u32()?))).collect();
            }
            b"stsz" if stsz_count == 0 && t.sizes.is_empty() => {
                let (Some(sz), Some(n)) = (c.u32(), c.u32()) else { continue };
                t.const_size = sz;
                if sz != 0 {
                    stsz_count = n;
                } else {
                    let n = (n as usize).min(c.left() / 4);
                    t.sizes = (0..n).map_while(|_| c.u32()).collect();
                    stsz_count = t.sizes.len() as u32;
                }
            }
            b"stz2" if stsz_count == 0 && t.sizes.is_empty() => {
                let (Some(_), Some(fs), Some(n)) = (c.u24(), c.u8(), c.u32()) else { continue };
                let bits = fs as usize;
                if !matches!(bits, 4 | 8 | 16) {
                    continue;
                }
                let raw = c.rest();
                let n = (n as u64).min(raw.len() as u64 * 8 / bits as u64) as usize;
                t.sizes = (0..n)
                    .map(|i| match bits {
                        4 => ((raw[i / 2] >> if i % 2 == 0 { 4 } else { 0 }) & 15) as u32,
                        8 => raw[i] as u32,
                        _ => u16::from_be_bytes([raw[2 * i], raw[2 * i + 1]]) as u32,
                    })
                    .collect();
                stsz_count = t.sizes.len() as u32;
            }
            b"stsc" if t.stsc.is_empty() => {
                let n = counted(&mut c, 12);
                t.stsc = (0..n).map_while(|_| Some((c.u32()?, c.u32()?, c.u32()?))).collect();
                repair_stsc(&mut t.stsc);
            }
            b"stco" if t.chunks.is_empty() => {
                let n = counted(&mut c, 4);
                t.chunks = (0..n).map_while(|_| c.u32().map(|v| v as u64)).collect();
            }
            b"co64" if t.chunks.is_empty() => {
                let n = counted(&mut c, 8);
                t.chunks = (0..n).map_while(|_| c.u64()).collect();
            }
            _ => {}
        }
    }
    // FFmpeg: a track with chunks but no timing or sizes (or the reverse) is broken: no samples.
    let broken = (!t.chunks.is_empty()
        && (t.stts.is_empty() || t.stsc.is_empty() || (t.const_size == 0 && stsz_count == 0)))
        || (t.chunks.is_empty() && stsz_count > 0);
    t.count = if broken { 0 } else { stsz_count.min(t.capacity()) };
    if !ctts_runs.is_empty() {
        t.has_ctts = true;
        let mut left = t.count as usize;
        for (k, off) in ctts_runs {
            let k = (k as usize).min(left);
            t.ctts.extend(core::iter::repeat_n(off, k));
            left -= k;
            if left == 0 {
                break;
            }
        }
    }
    dts_shift
}

/// Entry count of a table, cut to what the box can hold.
fn counted(c: &mut Cur, entry: usize) -> usize {
    let n = c.u32().unwrap_or(0) as usize;
    n.min(c.left() / entry)
}

/// FFmpeg's `stsc` clean-up: first-chunk numbers must rise from 1, counts and
/// description indexes must be at least 1.
fn repair_stsc(s: &mut Vec<(u32, u32, u32)>) {
    let mut n = s.len();
    let mut i = n;
    while i > 0 {
        i -= 1;
        let first_min = i as u64 + 1;
        let bad = (i + 1 < n && s[i].0 >= s[i + 1].0)
            || (i > 0 && s[i].0 <= s[i - 1].0)
            || (s[i].0 as u64) < first_min
            || (s[i].1 as i32) < 1
            || (s[i].2 as i32) < 1;
        if !bad {
            continue;
        }
        if i + 1 >= n {
            if s[i].1 == 0 && i > 0 {
                n -= 1;
                s.truncate(n);
                continue;
            }
            s[i].0 = (s[i].0 as u64).max(first_min).min(i32::MAX as u64) as u32;
            if i > 0 && s[i].0 <= s[i - 1].0 {
                s[i].0 = (s[i - 1].0 as u64 + 1).min(i32::MAX as u64) as u32;
            }
            s[i].1 = (s[i].1 as i32).max(1) as u32;
            s[i].2 = (s[i].2 as i32).max(1) as u32;
            continue;
        }
        let next = s[i + 1];
        s[i] = (next.0.saturating_sub(1).max(1), next.1, next.2);
    }
}

impl Tables {
    /// Samples the chunk tables can hold (capped at u32).
    fn capacity(&self) -> u32 {
        if self.stsc.is_empty() {
            return 0;
        }
        let nchunks = self.chunks.len() as u64;
        let mut total = 0u64;
        for (i, e) in self.stsc.iter().enumerate() {
            let start = (e.0 as u64).saturating_sub(1).min(nchunks);
            let end = if i + 1 < self.stsc.len() {
                (self.stsc[i + 1].0 as u64).saturating_sub(1).min(nchunks)
            } else {
                nchunks
            };
            let start = if i == 0 { 0 } else { start };
            if end > start {
                total = total.saturating_add((end - start).saturating_mul(e.1 as u64));
            }
            if total >= u32::MAX as u64 {
                return u32::MAX;
            }
        }
        total as u32
    }

    /// Sum of all `stts` durations: where fragments continue the timeline.
    pub(crate) fn stts_total(&self) -> i64 {
        let mut left = self.count as u64;
        let mut total: i64 = 0;
        let mut last = 0u32;
        for &(k, d) in &self.stts {
            let k = (k as u64).min(left);
            total = total.saturating_add((k as i64).saturating_mul(d as i64));
            left -= k;
            last = d;
        }
        // FFmpeg keeps the last delta for samples past the stts runs.
        total.saturating_add((left as i64).saturating_mul(last as i64))
    }
}

fn parse_moof(
    d: &[u8],
    moof_at: u64,
    tracks: &mut [Track],
    trex: &[Trex],
    ends: &mut [i64],
    cap: u32,
    total: &mut u64,
) -> Result<()> {
    let mut implicit = moof_at;
    // continuation within this moof, per track
    let mut next_dts: Vec<Option<i64>> = vec![None; tracks.len()];
    for traf in atoms(d).filter(|a| &a.typ == b"traf") {
        let Some(tfhd) = child(traf.body, b"tfhd") else { continue };
        let mut c = Cur::new(tfhd.body);
        let Some((_, fl)) = c.full() else { continue };
        let Some(id) = c.u32() else { continue };
        let Some(ti) = tracks.iter().position(|t| t.info.id == id) else { continue };
        let x = trex.iter().find(|x| x.track == id).copied().unwrap_or_default();
        let mut base = implicit;
        if fl & 0x1 != 0 {
            base = c.u64().unwrap_or(0);
        } else if fl & 0x20000 != 0 {
            base = moof_at;
        }
        if fl & 0x2 != 0 {
            let _ = c.u32();
        }
        let dur = if fl & 0x8 != 0 { c.u32().unwrap_or(0) } else { x.duration };
        let size = if fl & 0x10 != 0 { c.u32().unwrap_or(0) } else { x.size };
        let flags = if fl & 0x20 != 0 { c.u32().unwrap_or(0) } else { x.flags };
        let tfdt = child(traf.body, b"tfdt").and_then(|a| {
            let mut c = Cur::new(a.body);
            let (v, _) = c.full()?;
            if v == 1 { c.u64().map(|x| x as i64) } else { c.u32().map(|x| x as i64) }
        });
        let audio = tracks[ti].info.kind == Kind::Audio;
        let mut data_end = base;
        let mut first_trun = true;
        for trun in atoms(traf.body).filter(|a| &a.typ == b"trun") {
            let mut c = Cur::new(trun.body);
            let Some((_, tf)) = c.full() else { continue };
            let Some(n) = c.u32() else { continue };
            let mut offset = if tf & 0x1 != 0 {
                let o = c.i32().unwrap_or(0) as i64;
                (base as i64).wrapping_add(o) as u64
            } else if first_trun {
                base
            } else {
                data_end
            };
            first_trun = false;
            let first_flags = if tf & 0x4 != 0 { c.u32() } else { None };
            let per = [0x100, 0x200, 0x400, 0x800].iter().filter(|&&b| tf & b != 0).count() * 4;
            // A trun with per-sample fields cannot list more than it holds;
            // one without them still cannot list more samples than the file has bytes.
            let fit = c.left().checked_div(per).map_or(u64::MAX, |n| n as u64);
            let mut n = (n as u64).min(fit);
            let room = (cap as u64).saturating_sub(*total);
            if n > room {
                return Err(Error::Limit("samples"));
            }
            let t = &mut tracks[ti];
            let mut dts = match next_dts[ti] {
                Some(d) => d,
                None => tfdt.unwrap_or(ends[ti]),
            };
            let prev = match t.frag.last() {
                Some(f) => Some(f.dts),
                None => last_moov_dts(&t.t),
            };
            t.frag.reserve(n.min(1 << 16) as usize);
            let mut i = 0u64;
            while i < n {
                let sd = if tf & 0x100 != 0 { c.u32().unwrap_or(0) } else { dur };
                let ss = if tf & 0x200 != 0 { c.u32().unwrap_or(0) } else { size };
                let sf = if tf & 0x400 != 0 {
                    c.u32().unwrap_or(0)
                } else if i == 0 {
                    first_flags.unwrap_or(flags)
                } else {
                    flags
                };
                let cto = if tf & 0x800 != 0 { c.i32().unwrap_or(0) } else { 0 };
                let key = audio || sf & (0x0001_0000 | 0x0100_0000) == 0;
                let overlap = prev.is_some_and(|p| p >= dts);
                t.frag.push(FragSample { offset, size: ss, duration: sd, dts, cto, key, overlap });
                *total += 1;
                dts = dts.saturating_add(sd as i64);
                offset = offset.saturating_add(ss as u64);
                i += 1;
                if ss == 0 {
                    // FFmpeg stops a run at an empty sample.
                    n = i;
                }
            }
            data_end = offset;
            implicit = offset;
            next_dts[ti] = Some(dts);
            ends[ti] = dts;
        }
    }
    Ok(())
}

fn last_moov_dts(t: &Tables) -> Option<i64> {
    if t.count == 0 {
        return None;
    }
    let total = t.stts_total();
    // dts of the last sample = total - its duration
    let mut left = t.count as u64;
    let mut last = 0u32;
    for &(k, d) in &t.stts {
        let k = (k as u64).min(left);
        left -= k;
        if k > 0 {
            last = d;
        }
    }
    Some(total.saturating_sub(last as i64))
}

/// FFmpeg's `time_offset`: the first non-empty edit's media time minus a
/// leading empty edit (in track units). Used when edit lists are not rewritten.
fn time_offset(info: &TrackInfo, movie_ts: u32) -> i64 {
    if info.edits.is_empty() || movie_ts == 0 {
        return 0;
    }
    let mut empty = 0i64;
    let mut start = 0i64;
    let mut start_index = 0;
    for (i, e) in info.edits.iter().enumerate() {
        if i == 0 && e.media_time == -1 {
            empty = e.duration.min(i64::MAX as u64) as i64;
            start_index = 1;
        } else if i == start_index && e.media_time >= 0 {
            start = e.media_time;
        }
    }
    if empty == 0 && start == 0 {
        return 0;
    }
    let empty = crate::bytes::rescale(empty, info.timescale as i64, movie_ts as i64);
    start.saturating_sub(empty)
}

/// Lazy iterator over a track's samples in decoding order.
pub struct Samples<'a> {
    t: Option<&'a Track>,
    // moov table walk
    chunk: usize,
    stsc_i: usize,
    in_chunk: u32,
    cur: u32,
    off: u64,
    dts: i64,
    stts_i: usize,
    stts_n: u32,
    stss_i: usize,
    stps_i: usize,
    rap_i: usize,
    rap_n: u32,
    key_off: u32,
    // fragment walk
    frag_i: usize,
}

impl<'a> Samples<'a> {
    pub(crate) fn new(t: Option<&'a Track>) -> Self {
        let key_off = t.map_or(0, |t| {
            ((t.t.stss.first().is_some_and(|&k| k > 0)) || (t.t.stps.first().is_some_and(|&k| k > 0))) as u32
        });
        let off = t.and_then(|t| t.t.chunks.first().copied()).unwrap_or(0);
        Samples {
            t,
            chunk: 0,
            stsc_i: 0,
            in_chunk: 0,
            cur: 0,
            off,
            dts: 0,
            stts_i: 0,
            stts_n: 0,
            stss_i: 0,
            stps_i: 0,
            rap_i: 0,
            rap_n: 0,
            key_off,
            frag_i: 0,
        }
    }

    fn moov_next(&mut self, tr: &'a Track) -> Option<Sample> {
        let t = &tr.t;
        if self.cur >= t.count {
            return None;
        }
        // move to a chunk that still has room
        loop {
            if self.chunk >= t.chunks.len() {
                return None;
            }
            while self.stsc_i + 1 < t.stsc.len() && self.chunk as u64 + 1 == t.stsc[self.stsc_i + 1].0 as u64 {
                self.stsc_i += 1;
            }
            if self.in_chunk < t.stsc[self.stsc_i].1 {
                break;
            }
            self.chunk += 1;
            self.in_chunk = 0;
            if let Some(&o) = t.chunks.get(self.chunk) {
                self.off = o;
            }
        }
        let i = self.cur;
        let first_in_track = self.chunk == 0 && self.in_chunk == 0;
        let mut key = false;
        if !t.keyframe_absent
            && (t.stss.is_empty() || t.stss.get(self.stss_i).is_some_and(|&k| i.wrapping_add(self.key_off) == k))
        {
            key = true;
            if self.stss_i + 1 < t.stss.len() {
                self.stss_i += 1;
            }
        } else if !t.stps.is_empty() && t.stps.get(self.stps_i).is_some_and(|&k| i.wrapping_add(self.key_off) == k) {
            key = true;
            if self.stps_i + 1 < t.stps.len() {
                self.stps_i += 1;
            }
        }
        if !t.rap.is_empty() && self.rap_i < t.rap.len() {
            if t.rap[self.rap_i].1 > 0 {
                key = true;
            }
            self.rap_n += 1;
            if self.rap_n == t.rap[self.rap_i].0 {
                self.rap_n = 0;
                self.rap_i += 1;
            }
        }
        if t.keyframe_absent && t.stps.is_empty() && t.rap.is_empty() && (t.audio || first_in_track) {
            key = true;
        }
        let size = if t.const_size > 0 { t.const_size } else { t.sizes.get(i as usize).copied().unwrap_or(0) };
        let delta = t.stts.get(self.stts_i).map_or(0, |e| e.1);
        let cto = t.ctts.get(i as usize).copied().unwrap_or(0) as i64;
        let s =
            Sample { offset: self.off, size, dts: self.dts, cts: self.dts.saturating_add(cto), duration: delta, key };
        self.off = self.off.wrapping_add(size as u64);
        self.dts = self.dts.saturating_add(delta as i64);
        self.stts_n += 1;
        if self.stts_i + 1 < t.stts.len() && self.stts_n == t.stts[self.stts_i].0 {
            self.stts_n = 0;
            self.stts_i += 1;
        }
        self.in_chunk += 1;
        self.cur += 1;
        Some(s)
    }
}

impl Iterator for Samples<'_> {
    type Item = Sample;
    fn next(&mut self) -> Option<Sample> {
        let tr = self.t?;
        if let Some(s) = self.moov_next(tr) {
            return Some(s);
        }
        let f = tr.frag.get(self.frag_i)?;
        self.frag_i += 1;
        Some(Sample {
            offset: f.offset,
            size: f.size,
            dts: f.dts,
            cts: f.dts.saturating_add(f.cto as i64),
            duration: f.duration,
            key: f.key,
        })
    }
}
