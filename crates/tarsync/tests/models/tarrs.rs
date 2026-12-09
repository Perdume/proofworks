//! tar-rs 0.4.46 (`tar` crate), as driven by
//! `research/tarsync/oracles/rust/src/main.rs` (`Archive::entries`, not
//! seekable, `ignore_zeros` off).
//!
//! Transcribed from `src/archive.rs` (`next_entry_raw`, `next_entry`,
//! `parse_sparse_header`, `skip`, `try_read_all`), `src/header.rs`
//! (`octal_from`, `num_field_wrapper_from`/`_into`, `numeric_extended_from`,
//! `path_bytes`, `link_name_bytes`, `is_ustar`, `is_gnu`), `src/entry.rs`
//! (`path_bytes`, `link_name_bytes`, `read_all`) and `src/pax.rs`
//! (`PaxExtensions`, `pax_extensions_value`).
use super::*;

/// The archive stream: `pos` is how far the inner reader has read, `next`
/// where the next header starts.
struct Ar<'a> {
    a: &'a [u8],
    pos: u64,
    next: u64,
}

impl Ar<'_> {
    fn skip(&mut self, amt: u64) -> Result<(), String> {
        if self.pos + amt > self.a.len() as u64 {
            self.pos = self.a.len() as u64;
            return Err("unexpected EOF during skip".into());
        }
        self.pos += amt;
        Ok(())
    }
    /// `Read::take(n)` read to the end: short at EOF, never an error.
    fn take(&mut self, n: u64) -> Vec<u8> {
        let end = (self.pos + n).min(self.a.len() as u64);
        let v = self.a[self.pos as usize..end as usize].to_vec();
        self.pos = end;
        v
    }
}

fn truncate(b: &[u8]) -> &[u8] {
    cstr(b)
}

fn octal_from(b: &[u8]) -> Option<u64> {
    let t = truncate(b);
    let s = std::str::from_utf8(t).ok()?;
    rust_parse_u64(s.trim().as_bytes(), 8)
}

fn numeric_extended_from(src: &[u8]) -> u64 {
    let mut dst: u64 = 0;
    let skip = if src.len() == 8 {
        dst = u64::from(src[0] ^ 0x80);
        1
    } else {
        src.len() - 8
    };
    for &b in &src[skip..] {
        dst = dst.wrapping_shl(8) | u64::from(b);
    }
    dst
}

fn num_field(src: &[u8]) -> Option<u64> {
    if src[0] & 0x80 != 0 { Some(numeric_extended_from(src)) } else { octal_from(src) }
}

/// `num_field_wrapper_into` then `num_field_wrapper_from` on an 8-byte field.
fn roundtrip8(v: u64) -> Option<u64> {
    let mut f = [0u8; 8];
    if v >= 8589934592 || v >= 2097152 {
        f.copy_from_slice(&v.to_be_bytes());
        f[0] |= 0x80;
    } else {
        let o = format!("{v:o}");
        let digits: Vec<u8> = core::iter::once(0u8).chain(o.bytes().rev().chain(core::iter::repeat(b'0'))).take(8).collect();
        for (slot, d) in f.iter_mut().rev().zip(digits) {
            *slot = d;
        }
    }
    num_field(&f)
}

fn is_ustar(h: &[u8; BLOCK]) -> bool {
    &h[257..263] == b"ustar\0" && &h[263..265] == b"00"
}

fn is_gnu(h: &[u8; BLOCK]) -> bool {
    &h[257..263] == b"ustar " && &h[263..265] == b" \0"
}

/// `PaxExtensions`: split on `\n`, stop at the first empty line; each line is
/// `Ok((key, value))` or `Err` (malformed).
fn pax_records(data: &[u8]) -> Vec<Result<(&[u8], &[u8]), ()>> {
    let mut out = Vec::new();
    for line in data.split(|&c| c == b'\n') {
        if line.is_empty() {
            break;
        }
        let rec = (|| {
            let i = line.iter().position(|&c| c == b' ')?;
            let len: usize = std::str::from_utf8(&line[..i]).ok()?.parse().ok()?;
            if line.len() + 1 != len {
                return None;
            }
            let eq = line[i + 1..].iter().position(|&c| c == b'=')?;
            Some((&line[i + 1..i + 1 + eq], &line[i + 1 + eq + 1..]))
        })();
        out.push(rec.ok_or(()));
    }
    out
}

/// `pax_extensions_value`: the first record with this key, parsed as u64;
/// `None` at the first malformed record or on a bad value.
fn pax_value(data: &[u8], key: &[u8]) -> Option<u64> {
    for r in pax_records(data) {
        let (k, v) = r.ok()?;
        if std::str::from_utf8(k).ok() != Some(std::str::from_utf8(key).unwrap()) {
            continue;
        }
        let v = std::str::from_utf8(v).ok()?;
        return v.parse::<u64>().ok();
    }
    None
}

/// The first well-formed record with this key (malformed ones are skipped).
fn pax_find<'a>(data: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    pax_records(data).into_iter().filter_map(Result::ok).find(|(k, _)| *k == key).map(|(_, v)| v)
}

struct Raw {
    header: [u8; BLOCK],
    size: u64,
    /// uid/gid after the pax override (`set_uid` / `set_gid` round trip)
    uid: Option<u64>,
    gid: Option<u64>,
}

fn next_entry_raw(ar: &mut Ar, pax: Option<&[u8]>) -> Result<Option<Raw>, String> {
    let delta = ar.next - ar.pos;
    ar.skip(delta)?;
    let rest = ar.a.len() as u64 - ar.pos;
    if rest == 0 {
        return Ok(None);
    }
    if rest < BLOCK as u64 {
        ar.pos = ar.a.len() as u64;
        return Err("failed to read entire block".into());
    }
    let header: [u8; BLOCK] = *block_at(ar.a, ar.pos as usize).unwrap();
    ar.pos += BLOCK as u64;
    if is_zero(&header) {
        return Ok(None);
    }
    ar.next += BLOCK as u64;

    let sum: u32 = header[..148].iter().chain(&header[156..]).map(|&b| u32::from(b)).sum::<u32>() + 8 * 32;
    let ck = octal_from(&header[148..156]).ok_or("cksum parse")? as u32;
    if sum != ck {
        return Err("archive header checksum mismatch".into());
    }
    let t = header[156];
    let is_ext = matches!(t, b'L' | b'K' | b'x' | b'g');
    let mut uid = num_field(&header[108..116]);
    let mut gid = num_field(&header[116..124]);
    let mut pax_size = None;
    if let Some(p) = pax.filter(|_| !is_ext) {
        pax_size = pax_value(p, b"size");
        if let Some(u) = pax_value(p, b"uid") {
            uid = roundtrip8(u);
        }
        if let Some(g) = pax_value(p, b"gid") {
            gid = roundtrip8(g);
        }
    }
    let mut size = num_field(&header[124..136]).ok_or("size parse")?;
    if let Some(s) = pax_size {
        size = s;
    }
    let adv = size.checked_add(BLOCK as u64 - 1).ok_or("size overflow")? & !(BLOCK as u64 - 1);
    let next = ar.next.checked_add(adv).ok_or("size overflow")?;
    let raw = Raw { header, size, uid, gid };
    ar.next = next;
    Ok(Some(raw))
}

struct Entry {
    raw: Raw,
    long_name: Option<Vec<u8>>,
    long_link: Option<Vec<u8>>,
    pax: Option<Vec<u8>>,
    /// old GNU sparse: (zero padding before, data length) segments
    sparse: Option<Vec<(u64, u64)>>,
}

fn sparse_err(e: &str) -> String {
    e.to_string()
}

fn parse_sparse(ar: &mut Ar, e: &mut Entry) -> Result<(), String> {
    let h = e.raw.header;
    if h[156] != b'S' {
        return Ok(());
    }
    if !is_gnu(&h) {
        return Err("sparse entry type listed but not GNU header".into());
    }
    let size = e.raw.size;
    let (mut cur, mut remaining) = (0u64, size);
    let mut segs = Vec::new();
    let mut add = |b: &[u8]| -> Result<(), String> {
        if b[0] == 0 || b[12] == 0 {
            return Ok(());
        }
        let off = num_field(&b[..12]).ok_or("sparse offset")?;
        let len = num_field(&b[12..24]).ok_or("sparse length")?;
        if len != 0 && (size - remaining) % BLOCK as u64 != 0 {
            return Err(sparse_err("previous block in sparse file was not aligned"));
        } else if off < cur {
            return Err(sparse_err("out of order or overlapping sparse blocks"));
        }
        let pad = off - cur;
        cur = off.checked_add(len).ok_or("sparse overflow")?;
        remaining = remaining.checked_sub(len).ok_or("sparse consumed more data than the header listed")?;
        segs.push((pad, len));
        Ok(())
    };
    for i in 0..4 {
        add(&h[386 + 24 * i..386 + 24 * i + 24])?;
    }
    if h[482] != 0 {
        loop {
            let rest = ar.a.len() as u64 - ar.pos;
            if rest == 0 {
                return Err("failed to read extension".into());
            }
            if rest < BLOCK as u64 {
                return Err("failed to read entire block".into());
            }
            let ext = *block_at(ar.a, ar.pos as usize).unwrap();
            ar.pos += BLOCK as u64;
            ar.next += BLOCK as u64;
            for i in 0..21 {
                add(&ext[24 * i..24 * i + 24])?;
            }
            if ext[504] == 0 {
                break;
            }
        }
    }
    let real = num_field(&h[483..495]).ok_or("real size")?;
    if cur != real {
        return Err("mismatch in sparse file chunks and size in header".into());
    }
    if remaining > 0 {
        return Err("mismatch in sparse file chunks and entry size in header".into());
    }
    e.raw.size = cur;
    e.sparse = Some(segs);
    Ok(())
}

fn next_entry(ar: &mut Ar) -> Result<Option<Entry>, String> {
    let (mut long_name, mut long_link, mut pax): (Option<Vec<u8>>, Option<Vec<u8>>, Option<Vec<u8>>) = (None, None, None);
    let mut processed = 0;
    loop {
        processed += 1;
        let raw = match next_entry_raw(ar, pax.as_deref())? {
            Some(r) => r,
            None if processed > 1 => {
                return Err("members found describing a future member but no future member found".into())
            }
            None => return Ok(None),
        };
        let recognized = is_gnu(&raw.header) || is_ustar(&raw.header);
        let t = raw.header[156];
        if recognized && matches!(t, b'L' | b'K' | b'x') {
            let slot = match t {
                b'L' => &mut long_name,
                b'K' => &mut long_link,
                _ => &mut pax,
            };
            if slot.is_some() {
                return Err(if t == b'x' {
                    "two pax extensions entries describing the same member".into()
                } else {
                    "two long name entries describing the same member".into()
                });
            }
            *slot = Some(ar.take(raw.size));
            continue;
        }
        let mut e = Entry { raw, long_name, long_link, pax, sparse: None };
        parse_sparse(ar, &mut e)?;
        return Ok(Some(e));
    }
}

fn strip_nul(b: &[u8]) -> &[u8] {
    b.strip_suffix(b"\0").unwrap_or(b)
}

fn path_bytes(e: &Entry) -> Vec<u8> {
    if let Some(n) = &e.long_name {
        return strip_nul(n).to_vec();
    }
    if let Some(p) = e.pax.as_deref().and_then(|p| pax_find(p, b"path")) {
        return p.to_vec();
    }
    let h = &e.raw.header;
    if is_ustar(h) {
        let name = &h[0..100];
        if h[345] == 0 && !name.contains(&b'\\') {
            return truncate(name).to_vec();
        }
        let mut v = Vec::new();
        let prefix = truncate(&h[345..500]);
        if !prefix.is_empty() {
            v.extend_from_slice(prefix);
            v.push(b'/');
        }
        v.extend_from_slice(truncate(name));
        v
    } else {
        truncate(&h[0..100]).to_vec()
    }
}

fn link_bytes(e: &Entry) -> Vec<u8> {
    if let Some(n) = &e.long_link {
        return strip_nul(n).to_vec();
    }
    if let Some(p) = e.pax.as_deref().and_then(|p| pax_find(p, b"linkpath")) {
        return p.to_vec();
    }
    let h = &e.raw.header;
    if h[157] != 0 { truncate(&h[157..257]).to_vec() } else { Vec::new() }
}

fn kind(t: u8) -> Option<String> {
    Some(match t {
        b'0' | 0 | b'7' | b'S' => "F".into(),
        b'g' => return None,
        t => kind_letter(t).map(String::from).unwrap_or_else(|| other_kind(t)),
    })
}

pub fn read(a: &[u8]) -> Listing {
    let mut out = Listing::default();
    let mut ar = Ar { a, pos: 0, next: 0 };
    loop {
        let e = match next_entry(&mut ar) {
            Ok(Some(e)) => e,
            Ok(None) => return out,
            Err(err) => return out.fail(err),
        };
        let h = e.raw.header;
        let Some(k) = kind(h[156]) else {
            ar.take(e.raw.size);
            continue;
        };
        let mode = octal_from(&h[100..108]).map_or(0, |m| m as u32);
        let mut r = Rec::new(k, &path_bytes(&e), &link_bytes(&e), i64::from(mode), 0, 0);
        r.uid = e.raw.uid.unwrap_or(0).to_string();
        r.gid = e.raw.gid.unwrap_or(0).to_string();
        if r.kind == "F" {
            if let Some(segs) = &e.sparse {
                for &(pad, len) in segs {
                    r.data.extend(std::iter::repeat_n(0u8, pad as usize));
                    r.data.extend(ar.take(len));
                }
            } else {
                r.data = ar.take(e.raw.size);
            }
        } else {
            ar.take(e.raw.size);
        }
        if r.kind == "C" || r.kind == "B" {
            let dev = |f: &[u8]| -> u32 {
                if is_ustar(&h) || is_gnu(&h) { octal_from(f).map_or(0, |v| v as u32) } else { 0 }
            };
            r.dev = format!("{},{}", dev(&h[329..337]), dev(&h[337..345]));
        }
        out.m.push(r);
    }
}
