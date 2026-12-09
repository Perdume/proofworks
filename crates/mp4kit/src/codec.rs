//! Sample descriptions (`stsd` entries): codec identity, the configuration a
//! decoder needs (WebCodecs `description`), and the RFC 6381 codec string.

use crate::bytes::{Cur, atoms, child};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// What the first sample description of a track says.
#[derive(Clone, Debug, Default)]
pub(crate) struct Entry {
    pub(crate) fourcc: [u8; 4],
    pub(crate) codec: String,
    pub(crate) config: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) sample_rate: u32,
    pub(crate) channels: u16,
    pub(crate) raw: Vec<u8>,
}

const VISUAL: &[&[u8; 4]] =
    &[b"avc1", b"avc2", b"avc3", b"avc4", b"hvc1", b"hev1", b"vp08", b"vp09", b"av01", b"mp4v", b"encv"];
const AUDIO: &[&[u8; 4]] = &[b"mp4a", b"Opus", b"fLaC", b"ac-3", b"ec-3", b"alac", b"enca", b".mp3"];

/// Read the first entry of an `stsd` payload. `audio` / `video` come from the
/// handler so unknown fourccs still get their size or rate.
pub(crate) fn parse_stsd(body: &[u8], video: bool, audio: bool) -> (u32, Entry) {
    let mut c = Cur::new(body);
    let Some(_) = c.full() else { return (0, Entry::default()) };
    let Some(count) = c.u32() else { return (0, Entry::default()) };
    let Some(first) = crate::bytes::atoms(c.rest()).next() else { return (count, Entry::default()) };
    let mut e = Entry { fourcc: first.typ, raw: first.whole.to_vec(), ..Entry::default() };
    let is_visual = VISUAL.contains(&&first.typ) || (video && !AUDIO.contains(&&first.typ));
    let is_audio = AUDIO.contains(&&first.typ) || (audio && !is_visual);
    if is_visual {
        visual(first.body, &mut e);
    } else if is_audio {
        sound(first.body, &mut e);
    }
    if e.codec.is_empty() {
        e.codec = fourcc_str(&e.fourcc);
    }
    (count, e)
}

pub(crate) fn fourcc_str(f: &[u8; 4]) -> String {
    f.iter().map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '?' }).collect()
}

fn visual(b: &[u8], e: &mut Entry) {
    // SampleEntry (6 reserved + 2 index) + 16 pre-defined/reserved, then width and height.
    let mut c = Cur::new(b);
    if c.skip(24).is_none() {
        return;
    }
    e.width = c.u16().unwrap_or(0) as u32;
    e.height = c.u16().unwrap_or(0) as u32;
    let kids = b.get(78..).unwrap_or(&[]);
    let f = e.fourcc;
    let fs = fourcc_str(&f);
    match &f {
        b"avc1" | b"avc2" | b"avc3" | b"avc4" => {
            if let Some(a) = child(kids, b"avcC") {
                e.config = a.body.to_vec();
                if a.body.len() >= 4 {
                    e.codec = format!("{fs}.{:02x}{:02x}{:02x}", a.body[1], a.body[2], a.body[3]);
                }
            }
        }
        b"hvc1" | b"hev1" => {
            if let Some(a) = child(kids, b"hvcC") {
                e.config = a.body.to_vec();
                if let Some(s) = hevc_string(&fs, a.body) {
                    e.codec = s;
                }
            }
        }
        b"vp08" | b"vp09" => {
            if let Some(a) = child(kids, b"vpcC") {
                e.config = a.body.to_vec();
                // full box: version, flags, profile, level, bitDepth(4) | chroma(3) | range(1)
                if f == *b"vp09" && a.body.len() >= 7 {
                    e.codec = format!("vp09.{:02}.{:02}.{:02}", a.body[4], a.body[5], a.body[6] >> 4);
                }
            }
            if f == *b"vp08" {
                e.codec = "vp8".into();
            }
        }
        b"av01" => {
            if let Some(a) = child(kids, b"av1C") {
                e.config = a.body.to_vec();
                if a.body.len() >= 3 {
                    let profile = a.body[1] >> 5;
                    let level = a.body[1] & 31;
                    let tier = if a.body[2] & 0x80 != 0 { 'H' } else { 'M' };
                    let hi = a.body[2] & 0x40 != 0;
                    let twelve = a.body[2] & 0x20 != 0;
                    let depth = if hi && profile == 2 && twelve {
                        12
                    } else if hi {
                        10
                    } else {
                        8
                    };
                    e.codec = format!("av01.{profile}.{level:02}{tier}.{depth:02}");
                }
            }
        }
        _ => {}
    }
}

/// RFC 6381 / ISO/IEC 14496-15 Annex E string from an `hvcC` payload.
fn hevc_string(prefix: &str, h: &[u8]) -> Option<String> {
    if h.len() < 13 {
        return None;
    }
    let space = ["", "A", "B", "C"][(h[1] >> 6) as usize];
    let tier = if h[1] & 0x20 != 0 { 'H' } else { 'L' };
    let profile = h[1] & 31;
    let compat = u32::from_be_bytes([h[2], h[3], h[4], h[5]]).reverse_bits();
    let level = h[12];
    let mut s = format!("{prefix}.{space}{profile}.{compat:X}.{tier}{level}");
    let cons = &h[6..12];
    let n = cons.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    for b in &cons[..n] {
        s.push_str(&format!(".{b:02X}"));
    }
    Some(s)
}

fn sound(b: &[u8], e: &mut Entry) {
    // SampleEntry (8) + version(2) revision(2) vendor(4) channels(2) bits(2) id(2) pkt(2) rate(4)
    let mut c = Cur::new(b);
    if c.skip(8).is_none() {
        return;
    }
    let version = c.u16().unwrap_or(0);
    let _ = c.skip(6);
    e.channels = c.u16().unwrap_or(0);
    let _ = c.skip(6);
    e.sample_rate = c.u32().unwrap_or(0) >> 16;
    let mut kids_at = 28;
    match version {
        1 => kids_at += 16,
        2 => {
            // QuickTime SoundDescriptionV2: sizeOfStructOnly(4) rate(f64) channels(4) ...
            let mut c2 = Cur::new(b.get(28..).unwrap_or(&[]));
            let _ = c2.u32();
            if let Some(bits) = c2.u64() {
                let r = f64::from_bits(bits);
                if r.is_finite() && r > 0.0 && r < 1.0e7 {
                    e.sample_rate = r as u32;
                }
            }
            if let Some(ch) = c2.u32() {
                e.channels = ch.min(u16::MAX as u32) as u16;
            }
            kids_at += 36;
        }
        _ => {}
    }
    let kids = b.get(kids_at..).unwrap_or(&[]);
    // QuickTime nests esds inside `wave`.
    let esds = child(kids, b"esds").or_else(|| child(kids, b"wave").and_then(|w| child(w.body, b"esds")));
    match &e.fourcc {
        b"mp4a" => {
            if let Some(a) = esds {
                esds_info(a.body, e);
            } else {
                e.codec = "mp4a".into();
            }
        }
        b"Opus" => {
            e.codec = "opus".into();
            if let Some(a) = child(kids, b"dOps") {
                e.config = a.body.to_vec();
                if a.body.len() >= 2 {
                    e.channels = a.body[1] as u16;
                }
                e.sample_rate = 48000;
            }
        }
        b"fLaC" => {
            e.codec = "flac".into();
            if let Some(a) = child(kids, b"dfLa") {
                e.config = a.body.to_vec();
            }
        }
        b"alac" => {
            if let Some(a) = child(kids, b"alac") {
                e.config = a.body.to_vec();
            }
        }
        b".mp3" => e.codec = "mp3".into(),
        _ => {}
    }
}

/// Walk an `esds` payload: ES_Descriptor > DecoderConfigDescriptor > DecoderSpecificInfo.
fn esds_info(b: &[u8], e: &mut Entry) {
    let mut c = Cur::new(b);
    if c.full().is_none() {
        return;
    }
    let Some(es) = descriptor(&mut c, 3) else { return };
    let mut c = Cur::new(es);
    let _ = c.u16();
    let Some(fl) = c.u8() else { return };
    if fl & 0x80 != 0 && c.skip(2).is_none() {
        return;
    }
    if fl & 0x40 != 0 {
        let Some(n) = c.u8() else { return };
        if c.skip(n as usize).is_none() {
            return;
        }
    }
    if fl & 0x20 != 0 && c.skip(2).is_none() {
        return;
    }
    let Some(dc) = descriptor(&mut c, 4) else { return };
    let mut c = Cur::new(dc);
    let Some(oti) = c.u8() else { return };
    if c.skip(12).is_none() {
        e.codec = format!("mp4a.{oti:02x}");
        return;
    }
    let dsi = descriptor(&mut c, 5).unwrap_or(&[]);
    e.config = dsi.to_vec();
    e.codec = match oti {
        0x40 => match asc(dsi) {
            Some(a) => {
                if a.rate > 0 {
                    e.sample_rate = a.rate;
                }
                if a.channels > 0 {
                    e.channels = a.channels;
                }
                format!("mp4a.40.{}", a.aot)
            }
            None => "mp4a.40".into(),
        },
        0x69 | 0x6b => "mp3".into(),
        o => format!("mp4a.{o:02x}"),
    };
}

/// Next descriptor with `tag`: its payload. Lengths use 7-bit groups (1-4 bytes).
fn descriptor<'a>(c: &mut Cur<'a>, tag: u8) -> Option<&'a [u8]> {
    while c.left() > 0 {
        let t = c.u8()?;
        let mut len = 0usize;
        for _ in 0..4 {
            let b = c.u8()?;
            len = (len << 7) | (b & 0x7f) as usize;
            if b & 0x80 == 0 {
                break;
            }
        }
        let body = c.take(len.min(c.left()))?;
        if t == tag {
            return Some(body);
        }
    }
    None
}

pub(crate) struct Asc {
    pub(crate) aot: u32,
    pub(crate) rate: u32,
    pub(crate) channels: u16,
}

const RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];

/// AudioSpecificConfig: object type, core sampling rate, channel configuration.
pub(crate) fn asc(d: &[u8]) -> Option<Asc> {
    let mut bits = Bits { d, p: 0 };
    let mut aot = bits.get(5)?;
    if aot == 31 {
        aot = 32 + bits.get(6)?;
    }
    let idx = bits.get(4)?;
    let rate = if idx == 15 { bits.get(24)? } else { *RATES.get(idx as usize).unwrap_or(&0) };
    let ch = bits.get(4)?;
    let channels = match ch {
        1..=6 => ch as u16,
        7 => 8,
        _ => 0,
    };
    Some(Asc { aot, rate, channels })
}

struct Bits<'a> {
    d: &'a [u8],
    p: usize,
}

impl Bits<'_> {
    fn get(&mut self, n: usize) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = *self.d.get(self.p / 8)?;
            v = (v << 1) | ((byte >> (7 - self.p % 8)) & 1) as u32;
            self.p += 1;
        }
        Some(v)
    }
}

// ---------------------------------------------------------------- writing

pub(crate) fn put_box(out: &mut Vec<u8>, typ: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(typ);
    out.extend_from_slice(body);
}

/// Bitrate facts the `esds` and `btrt` boxes carry.
#[derive(Clone, Copy, Default)]
pub(crate) struct Rates {
    pub(crate) buffer: u32,
    pub(crate) max: u32,
    pub(crate) avg: u32,
}

/// The `stsd` entry the writer emits for a track, or `None` if it cannot.
pub(crate) fn build_entry(info: &crate::TrackInfo, rates: Rates) -> Option<Vec<u8>> {
    let f = info.fourcc;
    let mut out = Vec::new();
    match &f {
        b"avc1" | b"avc3" | b"hvc1" | b"hev1" | b"vp09" | b"av01" => {
            let w = u16::try_from(info.width).ok()?;
            let h = u16::try_from(info.height).ok()?;
            let mut b = Vec::with_capacity(86 + info.codec_config.len());
            b.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]); // reserved, data_reference_index 1
            b.extend_from_slice(&[0; 16]);
            b.extend_from_slice(&w.to_be_bytes());
            b.extend_from_slice(&h.to_be_bytes());
            b.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // 72 dpi
            b.extend_from_slice(&0x0048_0000u32.to_be_bytes());
            b.extend_from_slice(&[0; 4]);
            b.extend_from_slice(&1u16.to_be_bytes()); // frame_count
            b.extend_from_slice(&[0; 32]); // compressorname
            b.extend_from_slice(&0x0018u16.to_be_bytes()); // depth
            b.extend_from_slice(&0xffffu16.to_be_bytes()); // pre_defined -1
            let cfg: &[u8; 4] = match &f {
                b"avc1" | b"avc3" => b"avcC",
                b"hvc1" | b"hev1" => b"hvcC",
                b"vp09" => b"vpcC",
                _ => b"av1C",
            };
            if info.codec_config.is_empty() {
                return None;
            }
            put_box(&mut b, cfg, &info.codec_config);
            if rates.avg > 0 {
                let mut br = Vec::with_capacity(12);
                br.extend_from_slice(&rates.buffer.to_be_bytes());
                br.extend_from_slice(&rates.max.to_be_bytes());
                br.extend_from_slice(&rates.avg.to_be_bytes());
                put_box(&mut b, b"btrt", &br);
            }
            put_box(&mut out, &f, &b);
        }
        b"mp4a" | b"Opus" => {
            let mut b = Vec::with_capacity(64 + info.codec_config.len());
            b.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
            b.extend_from_slice(&[0; 8]);
            b.extend_from_slice(&info.channels.max(1).to_be_bytes());
            b.extend_from_slice(&16u16.to_be_bytes());
            b.extend_from_slice(&[0; 4]);
            let rate = if f == *b"Opus" { 48000 } else { info.sample_rate.min(65535) };
            b.extend_from_slice(&(rate << 16).to_be_bytes());
            if f == *b"mp4a" {
                if info.codec_config.is_empty() || info.codec_config.len() > 0x0fff_ffff {
                    return None;
                }
                let mut es = Vec::new();
                es.extend_from_slice(&[0, 0, 0, 0]); // version, flags
                let dsi = desc(5, &info.codec_config);
                let mut dc = Vec::with_capacity(13 + dsi.len());
                dc.push(0x40); // MPEG-4 Audio
                dc.push(0x15); // audio stream, upstream 0, reserved 1
                dc.extend_from_slice(&rates.buffer.min(0xff_ffff).to_be_bytes()[1..]);
                dc.extend_from_slice(&rates.max.to_be_bytes());
                dc.extend_from_slice(&rates.avg.to_be_bytes());
                dc.extend_from_slice(&dsi);
                let mut esd = Vec::new();
                esd.extend_from_slice(&(info.id.min(0xffff) as u16).to_be_bytes());
                esd.push(0);
                esd.extend_from_slice(&desc(4, &dc));
                esd.extend_from_slice(&desc(6, &[2]));
                es.extend_from_slice(&desc(3, &esd));
                put_box(&mut b, b"esds", &es);
            } else {
                if info.codec_config.is_empty() {
                    return None;
                }
                put_box(&mut b, b"dOps", &info.codec_config);
            }
            put_box(&mut out, &f, &b);
        }
        _ => {
            // Anything else is copied as the reader found it.
            if info.sample_entry.len() < 8 || info.sample_entry[4..8] != f {
                return None;
            }
            let ok = atoms(&info.sample_entry).next().is_some_and(|a| a.whole.len() == info.sample_entry.len());
            if !ok {
                return None;
            }
            out.extend_from_slice(&info.sample_entry);
        }
    }
    Some(out)
}

/// MPEG-4 descriptor with a 4-byte length (the form most muxers write).
fn desc(tag: u8, body: &[u8]) -> Vec<u8> {
    let n = body.len() as u32;
    let mut v = Vec::with_capacity(body.len() + 5);
    v.push(tag);
    v.push(0x80 | ((n >> 21) & 0x7f) as u8);
    v.push(0x80 | ((n >> 14) & 0x7f) as u8);
    v.push(0x80 | ((n >> 7) & 0x7f) as u8);
    v.push((n & 0x7f) as u8);
    v.extend_from_slice(body);
    v
}

/// Codec string for a configuration record the caller built (writer side).
pub(crate) fn codec_string(fourcc: &[u8; 4], config: &[u8]) -> String {
    let mut e = Entry { fourcc: *fourcc, ..Entry::default() };
    let fs = fourcc_str(fourcc);
    match fourcc {
        b"avc1" | b"avc3" if config.len() >= 4 => format!("{fs}.{:02x}{:02x}{:02x}", config[1], config[2], config[3]),
        b"hvc1" | b"hev1" => hevc_string(&fs, config).unwrap_or(fs),
        b"mp4a" => {
            e.config = config.to_vec();
            match asc(config) {
                Some(a) => format!("mp4a.40.{}", a.aot),
                None => "mp4a.40".into(),
            }
        }
        b"Opus" => "opus".into(),
        _ => fs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hevc_codec_string_main_l93() {
        // general_profile_space 0, tier 0, profile 1, compat 0x60000000, constraint 0x90, level 93
        let h = [1, 0x01, 0x60, 0, 0, 0, 0x90, 0, 0, 0, 0, 0, 93];
        assert_eq!(hevc_string("hvc1", &h).unwrap(), "hvc1.1.6.L93.90");
    }

    #[test]
    fn asc_lc_44100_stereo() {
        let a = asc(&[0x12, 0x10]).unwrap();
        assert_eq!((a.aot, a.rate, a.channels), (2, 44100, 2));
        let he = asc(&[0x2b, 0x92, 0x08, 0x00]).unwrap();
        assert_eq!(he.aot, 5);
    }

    #[test]
    fn descriptor_lengths() {
        let d = desc(5, &[0x12, 0x10]);
        let mut c = Cur::new(&d);
        assert_eq!(descriptor(&mut c, 5).unwrap(), &[0x12, 0x10]);
    }
}
