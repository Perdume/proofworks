//! The muxer: samples in, a progressive MP4 with `moov` in front out.
//!
//! The muxer never needs the sample bytes in memory: a sample can point into
//! one of the caller's sources ([`Payload::Ref`]) and comes back as a
//! [`Part::Ref`] for the caller to splice (a `Blob` of `File.slice`s in a
//! browser, a range copy on disk).

use crate::codec::{Rates, build_entry, put_box};
use crate::{Edit, Error, IDENTITY, Kind, Result, TrackInfo};
use alloc::vec::Vec;

/// Muxer settings.
#[derive(Clone, Debug)]
pub struct MuxOptions {
    /// Movie timescale (`mvhd`), used for track and edit durations.
    pub timescale: u32,
    /// Target chunk length in milliseconds (samples of one track stored
    /// together before switching tracks).
    pub chunk_ms: u32,
    /// Upper bound of one chunk in bytes.
    pub chunk_bytes: u32,
    /// Insert a `free` box of this many bytes between `moov` and `mdat`
    /// (returned as [`Part::Zeros`]); 0 for none. Tests use it to push sample
    /// offsets past 4 GiB without writing 4 GiB of samples.
    pub gap: u64,
}

impl Default for MuxOptions {
    fn default() -> Self {
        MuxOptions { timescale: 1000, chunk_ms: 1000, chunk_bytes: 1 << 20, gap: 0 }
    }
}

/// Timing of one pushed sample, in the track's timescale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SampleMeta {
    /// Decoding time. Must not decrease within a track.
    pub dts: i64,
    /// Presentation time before edits (`dts` + composition offset).
    pub cts: i64,
    /// Duration; used for the last sample (the others run until the next `dts`).
    pub duration: u32,
    /// Sync sample (key frame).
    pub key: bool,
}

/// Where the bytes of a pushed sample are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    /// The bytes themselves.
    Bytes(Vec<u8>),
    /// `len` bytes at `offset` in the caller's source number `source`.
    Ref {
        /// Caller-chosen source number (0 = the original file, for example).
        source: u32,
        /// Byte offset in that source.
        offset: u64,
        /// Byte length.
        len: u32,
    },
}

/// One piece of the output file; concatenated in order they are the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// Literal bytes (the head: `ftyp`, `moov`, `mdat` header; or pushed samples).
    Bytes(Vec<u8>),
    /// Bytes from the caller's source (adjacent sample ranges merged).
    Ref {
        /// Source number given in [`Payload::Ref`].
        source: u32,
        /// Byte offset in that source.
        offset: u64,
        /// Byte length.
        len: u64,
    },
    /// This many zero bytes (the [`MuxOptions::gap`] filler).
    Zeros(u64),
}

/// Total length of the parts.
pub fn parts_len(parts: &[Part]) -> u64 {
    parts
        .iter()
        .map(|p| match p {
            Part::Bytes(b) => b.len() as u64,
            Part::Ref { len, .. } => *len,
            Part::Zeros(n) => *n,
        })
        .sum()
}

#[derive(Clone)]
struct MSample {
    dts: i64,
    cts: i64,
    duration: u32,
    size: u32,
    key: bool,
    data: Payload,
}

struct MTrack {
    info: TrackInfo,
    samples: Vec<MSample>,
}

/// Builds one MP4 from tracks and samples. See the crate example.
pub struct Muxer {
    opts: MuxOptions,
    tracks: Vec<MTrack>,
}

impl Muxer {
    /// A muxer with no tracks.
    pub fn new(opts: MuxOptions) -> Muxer {
        Muxer { opts, tracks: Vec::new() }
    }

    /// Add a track described by `info` (from [`crate::Movie::tracks`] to copy
    /// one, or [`TrackInfo::new`] for freshly encoded samples). Returns the
    /// track number to [`Muxer::push`] into (1, 2, ... = the new `track_ID`).
    pub fn add_track(&mut self, info: &TrackInfo) -> Result<u32> {
        if info.timescale == 0 {
            return Err(Error::Mux("track timescale is 0"));
        }
        if self.tracks.len() >= 0xffff {
            return Err(Error::Mux("too many tracks"));
        }
        let mut i = info.clone();
        i.id = self.tracks.len() as u32 + 1;
        if build_entry(&i, Rates::default()).is_none() {
            return Err(Error::Mux("no sample description can be written for this codec"));
        }
        self.tracks.push(MTrack { info: i, samples: Vec::new() });
        Ok(self.tracks.len() as u32)
    }

    /// Append one sample to track `track`, in decoding order.
    pub fn push(&mut self, track: u32, meta: SampleMeta, data: Payload) -> Result<()> {
        let t =
            track.checked_sub(1).and_then(|i| self.tracks.get_mut(i as usize)).ok_or(Error::Mux("no such track"))?;
        if let Some(last) = t.samples.last() {
            match meta.dts.checked_sub(last.dts) {
                Some(d) if d < 0 => return Err(Error::Mux("decoding times go backwards")),
                Some(d) if d <= u32::MAX as i64 => {}
                _ => return Err(Error::Mux("gap between samples too long")),
            }
            if t.samples.first().and_then(|f| meta.dts.checked_sub(f.dts)).is_none() {
                return Err(Error::Mux("track longer than the time scale can count"));
            }
        }
        let off = meta.cts.checked_sub(meta.dts).ok_or(Error::Mux("composition offset out of range"))?;
        if off < i32::MIN as i64 || off > i32::MAX as i64 {
            return Err(Error::Mux("composition offset out of range"));
        }
        let size = match &data {
            Payload::Bytes(b) => u32::try_from(b.len()).map_err(|_| Error::Mux("sample larger than 4 GiB"))?,
            Payload::Ref { len, .. } => *len,
        };
        if t.samples.len() >= u32::MAX as usize {
            return Err(Error::Mux("too many samples"));
        }
        t.samples.push(MSample { dts: meta.dts, cts: meta.cts, duration: meta.duration, size, key: meta.key, data });
        Ok(())
    }

    /// Lay out the file: the head (`ftyp` + `moov` + `mdat` header) and the
    /// sample bytes in storage order.
    pub fn finish(self) -> Result<Vec<Part>> {
        let opts = self.opts;
        if opts.timescale == 0 {
            return Err(Error::Mux("movie timescale is 0"));
        }
        let tracks: Vec<MTrack> = self.tracks;
        // Chunks: runs of one track's samples, interleaved by start time.
        let mut chunks: Vec<(usize, usize, usize)> = Vec::new(); // (track, first sample, count)
        for (ti, t) in tracks.iter().enumerate() {
            let ts = t.info.timescale as i64;
            let limit = (opts.chunk_ms.max(1) as i64).saturating_mul(ts) / 1000;
            let mut i = 0;
            while i < t.samples.len() {
                let start = t.samples[i].dts;
                let mut j = i;
                let mut bytes = 0u64;
                while j < t.samples.len()
                    && (j == i
                        || (t.samples[j].dts.saturating_sub(start) < limit.max(1) && bytes < opts.chunk_bytes as u64))
                {
                    bytes += t.samples[j].size as u64;
                    j += 1;
                }
                chunks.push((ti, i, j - i));
                i = j;
            }
        }
        // Order by start time (exact rational compare), then track.
        chunks.sort_by(|a, b| {
            let ta = &tracks[a.0];
            let tb = &tracks[b.0];
            let x = (ta.samples[a.1].dts as i128 - ta.samples[0].dts as i128) * tb.info.timescale as i128;
            let y = (tb.samples[b.1].dts as i128 - tb.samples[0].dts as i128) * ta.info.timescale as i128;
            x.cmp(&y).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1))
        });
        let payload: u64 = tracks.iter().flat_map(|t| t.samples.iter()).map(|s| s.size as u64).sum();
        let ftyp = ftyp_box();
        // Two passes: 32-bit chunk offsets if they fit, 64-bit otherwise.
        let mut wide = false;
        loop {
            let moov_len = moov(&tracks, &chunks, &opts, wide, 0)?.len() as u64;
            let gap_len = if opts.gap > 0 { opts.gap.max(16) } else { 0 };
            let big_mdat = payload + 8 > u32::MAX as u64;
            let mdat_hdr = if big_mdat { 16 } else { 8 };
            let data_start = ftyp.len() as u64 + moov_len + gap_len + mdat_hdr;
            let end = data_start + payload;
            if end > u32::MAX as u64 && !wide {
                wide = true;
                continue;
            }
            let mv = moov(&tracks, &chunks, &opts, wide, data_start)?;
            if mv.len() as u64 != moov_len {
                return Err(Error::Mux("moov size changed between passes"));
            }
            let mut head = ftyp;
            head.extend_from_slice(&mv);
            let mut parts = Vec::new();
            if gap_len > 0 {
                let mut g = Vec::new();
                if gap_len > u32::MAX as u64 {
                    g.extend_from_slice(&1u32.to_be_bytes());
                    g.extend_from_slice(b"free");
                    g.extend_from_slice(&gap_len.to_be_bytes());
                } else {
                    g.extend_from_slice(&(gap_len as u32).to_be_bytes());
                    g.extend_from_slice(b"free");
                }
                let rest = gap_len - g.len() as u64;
                head.extend_from_slice(&g);
                parts.push(Part::Bytes(core::mem::take(&mut head)));
                parts.push(Part::Zeros(rest));
            }
            if big_mdat {
                head.extend_from_slice(&1u32.to_be_bytes());
                head.extend_from_slice(b"mdat");
                head.extend_from_slice(&(payload + 16).to_be_bytes());
            } else {
                head.extend_from_slice(&((payload + 8) as u32).to_be_bytes());
                head.extend_from_slice(b"mdat");
            }
            parts.push(Part::Bytes(head));
            for &(ti, first, n) in &chunks {
                for s in &tracks[ti].samples[first..first + n] {
                    push_part(&mut parts, &s.data);
                }
            }
            return Ok(parts);
        }
    }
}

fn push_part(parts: &mut Vec<Part>, d: &Payload) {
    match (parts.last_mut(), d) {
        (Some(Part::Bytes(b)), Payload::Bytes(x)) if b.len() < (1 << 20) => b.extend_from_slice(x),
        (Some(Part::Ref { source, offset, len }), Payload::Ref { source: s, offset: o, len: l })
            if *source == *s && offset.checked_add(*len) == Some(*o) =>
        {
            *len += *l as u64
        }
        (_, Payload::Bytes(x)) => parts.push(Part::Bytes(x.clone())),
        (_, Payload::Ref { source, offset, len }) => {
            parts.push(Part::Ref { source: *source, offset: *offset, len: *len as u64 })
        }
    }
}

fn ftyp_box() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"isom");
    b.extend_from_slice(&0x200u32.to_be_bytes());
    for x in [b"isom", b"iso2", b"avc1", b"mp41"] {
        b.extend_from_slice(x);
    }
    let mut out = Vec::new();
    put_box(&mut out, b"ftyp", &b);
    out
}

fn full(v: u8, flags: u32) -> [u8; 4] {
    let f = flags.to_be_bytes();
    [v, f[1], f[2], f[3]]
}

fn be32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_be_bytes());
}

fn be64(v: &mut Vec<u8>, x: u64) {
    v.extend_from_slice(&x.to_be_bytes());
}

struct TrackFacts {
    media_duration: u64,
    movie_duration: u64,
    edits: Vec<Edit>,
}

fn facts(t: &MTrack, movie_ts: u32) -> TrackFacts {
    let d0 = t.samples.first().map_or(0, |s| s.dts);
    let media_duration = match t.samples.last() {
        Some(s) => (s.dts.saturating_sub(d0) as u64).saturating_add(s.duration as u64),
        None => 0,
    };
    let ets = if t.info.edit_timescale == 0 { movie_ts } else { t.info.edit_timescale };
    let last = t.info.edits.len().wrapping_sub(1);
    let edits: Vec<Edit> = t
        .info
        .edits
        .iter()
        .enumerate()
        .map(|(i, e)| Edit {
            // A fragmented file's last edit may say 0 for "to the end of the
            // media"; in a progressive file 0 means nothing, so spell it out.
            duration: if i == last && e.duration == 0 && e.media_time >= 0 {
                let end = t.samples.iter().map(|s| s.cts.saturating_add(s.duration as i64)).max().unwrap_or(d0);
                let rest = end.saturating_sub(d0).saturating_sub(e.media_time.saturating_sub(d0)).max(0);
                crate::bytes::rescale(rest, movie_ts as i64, t.info.timescale as i64).max(0) as u64
            } else if ets == movie_ts {
                e.duration
            } else {
                crate::bytes::rescale(e.duration.min(i64::MAX as u64) as i64, movie_ts as i64, ets as i64).max(0) as u64
            },
            media_time: if e.media_time >= 0 { e.media_time.saturating_sub(d0) } else { e.media_time },
            rate: e.rate,
        })
        .collect();
    let movie_duration = if edits.is_empty() {
        crate::bytes::rescale(media_duration.min(i64::MAX as u64) as i64, movie_ts as i64, t.info.timescale as i64)
            .max(0) as u64
    } else {
        edits.iter().map(|e| e.duration).fold(0u64, |a, b| a.saturating_add(b))
    };
    TrackFacts { media_duration, movie_duration, edits }
}

fn moov(
    tracks: &[MTrack],
    chunks: &[(usize, usize, usize)],
    opts: &MuxOptions,
    wide: bool,
    data_start: u64,
) -> Result<Vec<u8>> {
    // chunk offsets per track
    let mut offsets: Vec<Vec<u64>> = tracks.iter().map(|_| Vec::new()).collect();
    let mut pos = data_start;
    for &(ti, first, n) in chunks {
        offsets[ti].push(pos);
        for s in &tracks[ti].samples[first..first + n] {
            pos += s.size as u64;
        }
    }
    let fs: Vec<TrackFacts> = tracks.iter().map(|t| facts(t, opts.timescale)).collect();
    let movie_duration = fs.iter().map(|f| f.movie_duration).max().unwrap_or(0);
    let mut body = Vec::new();
    // mvhd
    let mut m = Vec::new();
    let v1 = movie_duration > u32::MAX as u64;
    m.extend_from_slice(&full(v1 as u8, 0));
    if v1 {
        be64(&mut m, 0);
        be64(&mut m, 0);
        be32(&mut m, opts.timescale);
        be64(&mut m, movie_duration);
    } else {
        be32(&mut m, 0);
        be32(&mut m, 0);
        be32(&mut m, opts.timescale);
        be32(&mut m, movie_duration as u32);
    }
    be32(&mut m, 0x0001_0000); // rate 1.0
    m.extend_from_slice(&[0x01, 0x00]); // volume 1.0
    m.extend_from_slice(&[0; 10]);
    for x in IDENTITY {
        be32(&mut m, x as u32);
    }
    m.extend_from_slice(&[0; 24]);
    be32(&mut m, tracks.len() as u32 + 1);
    put_box(&mut body, b"mvhd", &m);
    for (ti, t) in tracks.iter().enumerate() {
        let tk = trak(t, &fs[ti], &offsets[ti], chunks, ti, wide)?;
        put_box(&mut body, b"trak", &tk);
    }
    let mut out = Vec::with_capacity(body.len() + 8);
    put_box(&mut out, b"moov", &body);
    Ok(out)
}

fn trak(
    t: &MTrack,
    f: &TrackFacts,
    offsets: &[u64],
    chunks: &[(usize, usize, usize)],
    ti: usize,
    wide: bool,
) -> Result<Vec<u8>> {
    let info = &t.info;
    let video = info.kind == Kind::Video;
    let audio = info.kind == Kind::Audio;
    let mut tk = Vec::new();
    // tkhd
    let mut h = Vec::new();
    let v1 = f.movie_duration > u32::MAX as u64;
    h.extend_from_slice(&full(v1 as u8, 3));
    if v1 {
        be64(&mut h, 0);
        be64(&mut h, 0);
        be32(&mut h, info.id);
        be32(&mut h, 0);
        be64(&mut h, f.movie_duration);
    } else {
        be32(&mut h, 0);
        be32(&mut h, 0);
        be32(&mut h, info.id);
        be32(&mut h, 0);
        be32(&mut h, f.movie_duration as u32);
    }
    h.extend_from_slice(&[0; 8]);
    h.extend_from_slice(&[0, 0]); // layer
    h.extend_from_slice(&(if audio { 1u16 } else { 0 }).to_be_bytes()); // alternate group
    h.extend_from_slice(&(if audio { 0x0100u16 } else { 0 }).to_be_bytes());
    h.extend_from_slice(&[0, 0]);
    for x in info.matrix {
        be32(&mut h, x as u32);
    }
    let (dw, dh) = if video {
        (
            if info.display_width > 0 { info.display_width } else { info.width },
            if info.display_height > 0 { info.display_height } else { info.height },
        )
    } else {
        (0, 0)
    };
    be32(&mut h, dw.min(0xffff) << 16);
    be32(&mut h, dh.min(0xffff) << 16);
    put_box(&mut tk, b"tkhd", &h);
    // edts
    if !f.edits.is_empty() {
        let mut e = Vec::new();
        let v1 = f
            .edits
            .iter()
            .any(|x| x.duration > u32::MAX as u64 || x.media_time > i32::MAX as i64 || x.media_time < i32::MIN as i64);
        e.extend_from_slice(&full(v1 as u8, 0));
        be32(&mut e, f.edits.len() as u32);
        for x in &f.edits {
            if v1 {
                be64(&mut e, x.duration);
                be64(&mut e, x.media_time as u64);
            } else {
                be32(&mut e, x.duration as u32);
                be32(&mut e, x.media_time as i32 as u32);
            }
            be32(&mut e, x.rate as u32);
        }
        let mut ed = Vec::new();
        put_box(&mut ed, b"elst", &e);
        put_box(&mut tk, b"edts", &ed);
    }
    // mdia
    let mut md = Vec::new();
    let mut h = Vec::new();
    let v1 = f.media_duration > u32::MAX as u64;
    h.extend_from_slice(&full(v1 as u8, 0));
    if v1 {
        be64(&mut h, 0);
        be64(&mut h, 0);
        be32(&mut h, info.timescale);
        be64(&mut h, f.media_duration);
    } else {
        be32(&mut h, 0);
        be32(&mut h, 0);
        be32(&mut h, info.timescale);
        be32(&mut h, f.media_duration as u32);
    }
    let l = info.language;
    let packed = if l.iter().all(|b| b.is_ascii_lowercase()) {
        ((l[0] - 0x60) as u16) << 10 | ((l[1] - 0x60) as u16) << 5 | (l[2] - 0x60) as u16
    } else {
        0x55c4
    };
    h.extend_from_slice(&packed.to_be_bytes());
    h.extend_from_slice(&[0, 0]);
    put_box(&mut md, b"mdhd", &h);
    let mut h = Vec::new();
    h.extend_from_slice(&full(0, 0));
    be32(&mut h, 0);
    h.extend_from_slice(&info.handler);
    h.extend_from_slice(&[0; 12]);
    let name: &[u8] = match info.kind {
        Kind::Video => b"VideoHandler\0",
        Kind::Audio => b"SoundHandler\0",
        Kind::Other => b"DataHandler\0",
    };
    h.extend_from_slice(name);
    put_box(&mut md, b"hdlr", &h);
    // minf
    let mut mi = Vec::new();
    match info.kind {
        Kind::Video => put_box(&mut mi, b"vmhd", &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]),
        Kind::Audio => put_box(&mut mi, b"smhd", &[0; 8]),
        Kind::Other => put_box(&mut mi, b"nmhd", &[0; 4]),
    }
    let mut dref = Vec::new();
    dref.extend_from_slice(&full(0, 0));
    be32(&mut dref, 1);
    put_box(&mut dref, b"url ", &full(0, 1));
    let mut dinf = Vec::new();
    put_box(&mut dinf, b"dref", &dref);
    put_box(&mut mi, b"dinf", &dinf);
    let st = stbl(t, f, offsets, chunks, ti, wide)?;
    put_box(&mut mi, b"stbl", &st);
    put_box(&mut md, b"minf", &mi);
    put_box(&mut tk, b"mdia", &md);
    Ok(tk)
}

fn rates(t: &MTrack, media_duration: u64) -> Rates {
    let ts = t.info.timescale as u64;
    let total: u64 = t.samples.iter().map(|s| s.size as u64).sum();
    let buffer = t.samples.iter().map(|s| s.size).max().unwrap_or(0);
    let avg = total
        .saturating_mul(8)
        .saturating_mul(ts)
        .checked_div(media_duration)
        .map_or(0, |v| v.min(u32::MAX as u64) as u32);
    // largest number of bits in any one-second window starting at a sample
    let mut max = 0u64;
    let mut j = 0;
    let mut bytes = 0u64;
    let d0 = t.samples.first().map_or(0, |s| s.dts);
    for i in 0..t.samples.len() {
        while j < t.samples.len()
            && (t.samples[j].dts.saturating_sub(d0) as u64)
                < (t.samples[i].dts.saturating_sub(d0) as u64).saturating_add(ts)
        {
            bytes += t.samples[j].size as u64;
            j += 1;
        }
        max = max.max(bytes * 8);
        bytes -= t.samples[i].size as u64;
    }
    Rates { buffer, max: max.min(u32::MAX as u64) as u32, avg }
}

fn stbl(
    t: &MTrack,
    f: &TrackFacts,
    offsets: &[u64],
    chunks: &[(usize, usize, usize)],
    ti: usize,
    wide: bool,
) -> Result<Vec<u8>> {
    let s = &t.samples;
    let mut out = Vec::new();
    // stsd
    let entry = build_entry(&t.info, rates(t, f.media_duration)).ok_or(Error::Mux("sample description"))?;
    let mut sd = Vec::new();
    sd.extend_from_slice(&full(0, 0));
    be32(&mut sd, 1);
    sd.extend_from_slice(&entry);
    put_box(&mut out, b"stsd", &sd);
    // stts
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for i in 0..s.len() {
        let d = if i + 1 < s.len() { s[i + 1].dts.saturating_sub(s[i].dts) as u32 } else { s[i].duration };
        match runs.last_mut() {
            Some(r) if r.1 == d => r.0 += 1,
            _ => runs.push((1, d)),
        }
    }
    let mut b = Vec::new();
    b.extend_from_slice(&full(0, 0));
    be32(&mut b, runs.len() as u32);
    for r in &runs {
        be32(&mut b, r.0);
        be32(&mut b, r.1);
    }
    put_box(&mut out, b"stts", &b);
    // ctts
    if s.iter().any(|x| x.cts != x.dts) {
        let neg = s.iter().any(|x| x.cts < x.dts);
        let mut runs: Vec<(u32, i32)> = Vec::new();
        for x in s {
            let o = (x.cts - x.dts) as i32;
            match runs.last_mut() {
                Some(r) if r.1 == o => r.0 += 1,
                _ => runs.push((1, o)),
            }
        }
        let mut b = Vec::new();
        b.extend_from_slice(&full(neg as u8, 0));
        be32(&mut b, runs.len() as u32);
        for r in &runs {
            be32(&mut b, r.0);
            be32(&mut b, r.1 as u32);
        }
        put_box(&mut out, b"ctts", &b);
    }
    // stss
    if s.iter().any(|x| !x.key) {
        let keys: Vec<u32> = s.iter().enumerate().filter(|(_, x)| x.key).map(|(i, _)| i as u32 + 1).collect();
        let mut b = Vec::new();
        b.extend_from_slice(&full(0, 0));
        be32(&mut b, keys.len() as u32);
        for k in keys {
            be32(&mut b, k);
        }
        put_box(&mut out, b"stss", &b);
    }
    // stsc
    let mut sc: Vec<(u32, u32)> = Vec::new();
    let mut n = 0u32;
    for &(cti, _, count) in chunks {
        if cti != ti {
            continue;
        }
        n += 1;
        if sc.last().is_none_or(|l| l.1 != count as u32) {
            sc.push((n, count as u32));
        }
    }
    let mut b = Vec::new();
    b.extend_from_slice(&full(0, 0));
    be32(&mut b, sc.len() as u32);
    for (first, count) in sc {
        be32(&mut b, first);
        be32(&mut b, count);
        be32(&mut b, 1);
    }
    put_box(&mut out, b"stsc", &b);
    // stsz
    let mut b = Vec::new();
    b.extend_from_slice(&full(0, 0));
    let same = s.first().map(|x| x.size).filter(|&z| z > 0 && s.iter().all(|x| x.size == z));
    match same {
        Some(z) => {
            be32(&mut b, z);
            be32(&mut b, s.len() as u32);
        }
        None => {
            be32(&mut b, 0);
            be32(&mut b, s.len() as u32);
            for x in s {
                be32(&mut b, x.size);
            }
        }
    }
    put_box(&mut out, b"stsz", &b);
    // stco / co64
    let mut b = Vec::new();
    b.extend_from_slice(&full(0, 0));
    be32(&mut b, offsets.len() as u32);
    for &o in offsets {
        if wide {
            be64(&mut b, o);
        } else {
            be32(&mut b, o as u32);
        }
    }
    put_box(&mut out, if wide { b"co64" } else { b"stco" }, &b);
    Ok(out)
}
