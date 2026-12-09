//! Go 1.24.7 `archive/tar`, as driven by `research/tarsync/oracles/go/main.go`.
//!
//! Transcribed from `src/archive/tar/reader.go` (`next`, `readHeader`,
//! `handleRegularFile`, `parsePAX`, `mergePAX`, `readSpecialFile`),
//! `strconv.go` (`parseNumeric`, `parseOctal`, `parsePAXRecord`,
//! `validPAXRecord`, `parsePAXTime`) and `format.go` (`getFormat`).
use super::*;
use std::collections::BTreeMap;

const MAX_SPECIAL: u64 = 1 << 20;

#[derive(Clone, Copy, PartialEq)]
enum Fmt {
    Unknown,
    V7,
    Ustar, // USTAR | PAX
    Gnu,
    Star,
}

struct Hdr {
    /// old GNU sparse map: (offset, length) data fragments, and the real size
    sparse: Option<(Vec<(i64, i64)>, i64)>,
    typeflag: u8,
    name: Vec<u8>,
    linkname: Vec<u8>,
    size: i64,
    mode: i64,
    uid: i64,
    gid: i64,
    devmajor: i64,
    devminor: i64,
}

#[derive(Debug)]
enum E {
    Eof,
    Err(&'static str),
}

struct P {
    err: bool,
}

impl P {
    fn numeric(&mut self, b: &[u8]) -> i64 {
        if !b.is_empty() && b[0] & 0x80 != 0 {
            let inv: u8 = if b[0] & 0x40 != 0 { 0xff } else { 0 };
            let mut x: u64 = 0;
            for (i, &c) in b.iter().enumerate() {
                let mut c = c ^ inv;
                if i == 0 {
                    c &= 0x7f;
                }
                if x >> 56 > 0 {
                    self.err = true;
                    return 0;
                }
                x = x << 8 | u64::from(c);
            }
            if x >> 63 > 0 {
                self.err = true;
                return 0;
            }
            return if inv == 0xff { !(x as i64) } else { x as i64 };
        }
        self.octal(b)
    }

    fn octal(&mut self, b: &[u8]) -> i64 {
        let s = trim(b);
        if s.is_empty() {
            return 0;
        }
        let s = cstr(s);
        // strconv.ParseUint(s, 8, 64): digits only, no sign; on range error it
        // returns the max value with an error.
        if s.is_empty() || !s.iter().all(|c| (b'0'..=b'7').contains(c)) {
            self.err = true;
            return 0;
        }
        let mut v: u64 = 0;
        for &c in s {
            match v.checked_mul(8).and_then(|v| v.checked_add(u64::from(c - b'0'))) {
                Some(n) => v = n,
                None => {
                    self.err = true;
                    return -1; // int64(MaxUint64)
                }
            }
        }
        v as i64
    }
}

/// bytes.Trim(b, " \x00")
fn trim(b: &[u8]) -> &[u8] {
    let s = b.iter().position(|&c| c != b' ' && c != 0).unwrap_or(b.len());
    let e = b.iter().rposition(|&c| c != b' ' && c != 0).map_or(s, |i| i + 1);
    &b[s..e.max(s)]
}

fn get_format(b: &[u8; BLOCK]) -> Fmt {
    let mut p = P { err: false };
    let value = p.octal(&b[148..156]);
    let (u, s) = sums(b);
    if p.err || (value != u && value != s) {
        return Fmt::Unknown;
    }
    let magic = &b[257..263];
    let version = &b[263..265];
    let trailer = &b[508..512];
    if magic == b"ustar\0" && trailer == b"tar\0" {
        Fmt::Star
    } else if magic == b"ustar\0" {
        Fmt::Ustar
    } else if magic == b"ustar " && version == b" \0" {
        Fmt::Gnu
    } else {
        Fmt::V7
    }
}

fn is_ascii(s: &[u8]) -> bool {
    // isASCII ranges over runes: invalid UTF-8 decodes to U+FFFD (>= 0x80)
    s.iter().all(|&c| c < 0x80 && c != 0)
}

fn read_header(a: &[u8], pos: &mut usize) -> Result<Hdr, E> {
    // io.ReadFull: 0 bytes -> EOF, partial -> ErrUnexpectedEOF
    let take = |pos: &mut usize| -> Result<&[u8; BLOCK], E> {
        let rest = a.len().saturating_sub(*pos);
        if rest == 0 {
            return Err(E::Eof);
        }
        if rest < BLOCK {
            return Err(E::Err("unexpected EOF"));
        }
        let b = block_at(a, *pos).unwrap();
        *pos += BLOCK;
        Ok(b)
    };
    let mut blk = take(pos)?;
    if is_zero(blk) {
        let b2 = take(pos)?;
        if is_zero(b2) {
            return Err(E::Eof);
        }
        return Err(E::Err("invalid tar header"));
    }
    let format = get_format(blk);
    if format == Fmt::Unknown {
        return Err(E::Err("invalid tar header"));
    }
    let b = &mut blk;
    let mut p = P { err: false };
    let mut h = Hdr {
        sparse: None,
        typeflag: b[156],
        name: cstr(&b[0..100]).to_vec(),
        linkname: cstr(&b[157..257]).to_vec(),
        size: 0,
        mode: 0,
        uid: 0,
        gid: 0,
        devmajor: 0,
        devminor: 0,
    };
    h.size = p.numeric(&b[124..136]);
    h.mode = p.numeric(&b[100..108]);
    h.uid = p.numeric(&b[108..116]);
    h.gid = p.numeric(&b[116..124]);
    let _mtime = p.numeric(&b[136..148]);
    if format != Fmt::V7 {
        h.devmajor = p.numeric(&b[329..337]);
        h.devminor = p.numeric(&b[337..345]);
        let mut prefix: &[u8] = &[];
        match format {
            Fmt::Ustar => prefix = cstr(&b[345..500]),
            Fmt::Star => {
                prefix = cstr(&b[345..476]);
                p.numeric(&b[476..488]);
                p.numeric(&b[488..500]);
            }
            Fmt::Gnu => {
                let mut p2 = P { err: false };
                if b[345] != 0 {
                    p2.numeric(&b[345..357]);
                }
                if b[357] != 0 {
                    p2.numeric(&b[357..369]);
                }
                if p2.err {
                    let s = cstr(&b[345..500]);
                    if is_ascii(s) {
                        prefix = s;
                    }
                }
            }
            _ => {}
        }
        if !prefix.is_empty() {
            let mut n = prefix.to_vec();
            n.push(b'/');
            n.extend_from_slice(&h.name);
            h.name = n;
        }
    }
    let _ = b;
    if p.err {
        return Err(E::Err("invalid tar header"));
    }
    Ok(h)
}

fn header_only(t: u8) -> bool {
    matches!(t, b'1' | b'2' | b'3' | b'4' | b'5' | b'6')
}

/// The reader's position bookkeeping: `curr` is the logical data left of the
/// current entry (`regFileReader.nb`), `pad` the padding after it.
struct St {
    pos: usize,
    nb: i64,
    pad: i64,
}

fn handle_regular_file(st: &mut St, h: &Hdr) -> Result<(), E> {
    let nb = if header_only(h.typeflag) { 0 } else { h.size };
    if nb < 0 {
        return Err(E::Err("invalid tar header"));
    }
    st.pad = (-nb) & 511;
    st.nb = nb;
    Ok(())
}

/// Read the remaining `nb` bytes of the current entry (io.ReadAll through a
/// regFileReader): short data is ErrUnexpectedEOF.
fn read_rest(a: &[u8], st: &mut St, limit: Option<u64>) -> Result<Vec<u8>, E> {
    let want = st.nb as u64;
    let want_l = limit.map_or(want, |l| want.min(l + 1));
    let have = (a.len().saturating_sub(st.pos)) as u64;
    let n = want_l.min(have) as usize;
    let v = a[st.pos..st.pos + n].to_vec();
    st.pos += n;
    st.nb -= n as i64;
    if let Some(l) = limit {
        if v.len() as u64 > l {
            return Err(E::Err("archive/tar: header field too long"));
        }
    }
    if (n as u64) < want_l {
        return Err(E::Err("unexpected EOF"));
    }
    Ok(v)
}

fn parse_pax_record(s: &[u8]) -> Result<(Vec<u8>, Vec<u8>, &[u8]), E> {
    let bad = Err(E::Err("invalid tar header"));
    let Some(sp) = s.iter().position(|&c| c == b' ') else { return bad };
    let (nstr, rest) = (&s[..sp], &s[sp + 1..]);
    let Some(n) = go_parse_int(nstr) else { return bad };
    if n < 5 || n > s.len() as i64 {
        return bad;
    }
    let n = n - (nstr.len() as i64 + 1);
    if n <= 0 {
        return bad;
    }
    let n = n as usize;
    let (rec, nl, rem) = (&rest[..n - 1], &rest[n - 1..n], &rest[n..]);
    if nl != b"\n" {
        return bad;
    }
    let Some(eq) = rec.iter().position(|&c| c == b'=') else { return bad };
    let (k, v) = (&rec[..eq], &rec[eq + 1..]);
    // validPAXRecord
    let valid = !k.is_empty()
        && match k {
            b"path" | b"linkpath" | b"uname" | b"gname" => !v.contains(&0),
            _ => !k.contains(&0),
        };
    if !valid {
        return bad;
    }
    Ok((k.to_vec(), v.to_vec(), rem))
}

fn parse_pax(buf: &[u8]) -> Result<BTreeMap<Vec<u8>, Vec<u8>>, E> {
    let mut s = buf;
    let mut sparse: Vec<Vec<u8>> = Vec::new();
    let mut m = BTreeMap::new();
    while !s.is_empty() {
        let (k, v, rest) = parse_pax_record(s)?;
        s = rest;
        match &k[..] {
            b"GNU.sparse.offset" | b"GNU.sparse.numbytes" => {
                if (sparse.len() % 2 == 0 && k != b"GNU.sparse.offset")
                    || (sparse.len() % 2 == 1 && k != b"GNU.sparse.numbytes")
                    || v.contains(&b',')
                {
                    return Err(E::Err("invalid tar header"));
                }
                sparse.push(v);
            }
            _ => {
                m.insert(k, v);
            }
        }
    }
    if !sparse.is_empty() {
        m.insert(b"GNU.sparse.map".to_vec(), sparse.join(&b","[..]));
    }
    Ok(m)
}

fn parse_pax_time(s: &[u8]) -> bool {
    let (ss, sn) = match s.iter().position(|&c| c == b'.') {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, &b""[..]),
    };
    if go_parse_int(ss).is_none() {
        return false;
    }
    sn.iter().all(u8::is_ascii_digit)
}

fn merge_pax(h: &mut Hdr, pax: &BTreeMap<Vec<u8>, Vec<u8>>) -> Result<(), E> {
    for (k, v) in pax {
        if v.is_empty() {
            continue;
        }
        let ok = match &k[..] {
            b"path" => {
                h.name = v.clone();
                true
            }
            b"linkpath" => {
                h.linkname = v.clone();
                true
            }
            b"uname" | b"gname" => true,
            b"uid" => match go_parse_int(v) {
                Some(x) => {
                    h.uid = x;
                    true
                }
                None => {
                    h.uid = 0;
                    false
                }
            },
            b"gid" => match go_parse_int(v) {
                Some(x) => {
                    h.gid = x;
                    true
                }
                None => {
                    h.gid = 0;
                    false
                }
            },
            b"atime" | b"mtime" | b"ctime" => parse_pax_time(v),
            b"size" => match go_parse_int(v) {
                Some(x) => {
                    h.size = x;
                    true
                }
                None => false,
            },
            _ => true,
        };
        if !ok {
            return Err(E::Err("invalid tar header"));
        }
    }
    Ok(())
}

/// `handleSparseFile`: the old GNU sparse map (typeflag `S`) is read in
/// full; the GNU pax sparse formats are reduced to a failure, since they need
/// `GNU.sparse.*` records that tarsync never accepts.
fn handle_sparse(a: &[u8], st: &mut St, h: &mut Hdr, raw: &[u8; BLOCK], pax: &BTreeMap<Vec<u8>, Vec<u8>>) -> Result<(), E> {
    let bad = Err(E::Err("invalid tar header"));
    if h.typeflag == b'S' {
        if get_format(raw) != Fmt::Gnu {
            return bad;
        }
        let mut p = P { err: false };
        let real = p.numeric(&raw[483..495]);
        if p.err {
            return bad;
        }
        let mut spd = Vec::new();
        let mut blk: [u8; BLOCK] = *raw;
        let (mut base, mut n, mut ext_at) = (386usize, 4usize, 482usize);
        loop {
            for i in 0..n {
                let e = &blk[base + 24 * i..base + 24 * i + 24];
                if e[0] == 0 {
                    break;
                }
                let off = p.numeric(&e[..12]);
                let len = p.numeric(&e[12..]);
                if p.err {
                    return bad;
                }
                spd.push((off, len));
            }
            if blk[ext_at] > 0 {
                match block_at(a, st.pos) {
                    Some(b) => blk = *b,
                    None => return Err(E::Err("unexpected EOF")),
                }
                st.pos += BLOCK;
                (base, n, ext_at) = (0, 21, 504);
                continue;
            }
            break;
        }
        // validateSparseEntries
        if real < 0 {
            return bad;
        }
        let mut pre_end = 0i64;
        for &(o, l) in &spd {
            if o < 0 || l < 0 || o > i64::MAX - l || o + l > real || pre_end > o {
                return bad;
            }
            pre_end = o + l;
        }
        h.sparse = Some((spd, real));
        return Ok(());
    }
    // readGNUSparsePAXHeaders: only these version combinations are sparse
    let get = |k: &[u8]| pax.get(k).map_or(&b""[..], |v| &v[..]);
    let (major, minor) = (get(b"GNU.sparse.major"), get(b"GNU.sparse.minor"));
    let sparse = match (major, minor) {
        (b"0", b"0" | b"1") | (b"1", b"0") => true,
        _ if !major.is_empty() || !minor.is_empty() => false,
        _ => !get(b"GNU.sparse.map").is_empty(),
    };
    if sparse {
        return Err(E::Err("sparse (unmodelled)"));
    }
    Ok(())
}

/// `sparseFileReader` read to the end through `io.Copy`.
fn read_sparse(a: &[u8], st: &mut St, spd: &[(i64, i64)], real: i64) -> Result<Vec<u8>, E> {
    if real > 1 << 30 {
        return Err(E::Err("unmodelled: sparse file over 1 GiB"));
    }
    let mut out = vec![0u8; real as usize];
    for &(o, l) in spd.iter().filter(|e| e.1 > 0) {
        let have_nb = st.nb.min(l);
        let have = (a.len().saturating_sub(st.pos) as i64).min(have_nb);
        out[o as usize..(o + have) as usize].copy_from_slice(&a[st.pos..st.pos + have as usize]);
        st.pos += have as usize;
        st.nb -= have;
        if have < have_nb {
            return Err(E::Err("unexpected EOF"));
        }
        if have_nb < l {
            return Err(E::Err("missing data"));
        }
    }
    if st.nb > 0 {
        return Err(E::Err("unreferenced data"));
    }
    Ok(out)
}

fn next(a: &[u8], st: &mut St) -> Result<Hdr, E> {
    let mut pax: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
    let mut long_name: Vec<u8> = Vec::new();
    let mut long_link: Vec<u8> = Vec::new();
    loop {
        // discard(tr.r, tr.curr.physicalRemaining()): the file is seekable, so
        // a short archive shows up as ErrUnexpectedEOF
        if st.nb > 0 {
            let end = st.pos as u64 + st.nb as u64;
            if end > a.len() as u64 {
                return Err(E::Err("unexpected EOF"));
            }
            st.pos = end as usize;
            st.nb = 0;
        }
        // tryReadFull(tr.r, tr.blk[:tr.pad]): any EOF here is io.EOF
        if st.pad > 0 {
            let have = a.len().saturating_sub(st.pos);
            if (have as i64) < st.pad {
                st.pos = a.len();
                return Err(E::Eof);
            }
            st.pos += st.pad as usize;
        }
        st.pad = 0;

        let hpos = st.pos;
        let mut h = read_header(a, &mut st.pos)?;
        let raw = *block_at(a, hpos).unwrap();
        handle_regular_file(st, &h)?;
        match h.typeflag {
            b'x' | b'g' => {
                let buf = read_rest(a, st, Some(MAX_SPECIAL))?;
                let p = parse_pax(&buf)?;
                if h.typeflag == b'g' {
                    let _ = merge_pax(&mut h, &p);
                    return Ok(Hdr { typeflag: b'g', ..h });
                }
                pax = p;
            }
            b'L' | b'K' => {
                let buf = read_rest(a, st, Some(MAX_SPECIAL))?;
                let s = cstr(&buf).to_vec();
                if h.typeflag == b'L' {
                    long_name = s;
                } else {
                    long_link = s;
                }
            }
            _ => {
                merge_pax(&mut h, &pax)?;
                if !long_name.is_empty() {
                    h.name = long_name;
                }
                if !long_link.is_empty() {
                    h.linkname = long_link;
                }
                if h.typeflag == 0 {
                    h.typeflag = if h.name.last() == Some(&b'/') { b'5' } else { b'0' };
                }
                handle_regular_file(st, &h)?;
                handle_sparse(a, st, &mut h, &raw, &pax)?;
                return Ok(h);
            }
        }
    }
}

pub fn read(a: &[u8]) -> Listing {
    let mut out = Listing::default();
    let mut st = St { pos: 0, nb: 0, pad: 0 };
    loop {
        let h = match next(a, &mut st) {
            Ok(h) => h,
            Err(E::Eof) => return out,
            Err(E::Err(e)) => return out.fail(e),
        };
        if h.typeflag == b'g' {
            continue;
        }
        let kind = match h.typeflag {
            b'0' | 0 | b'7' | b'S' => "F".to_string(),
            t => kind_letter(t).map(String::from).unwrap_or_else(|| other_kind(t)),
        };
        let mut r = Rec::new(kind, &h.name, &h.linkname, h.mode, h.uid, h.gid);
        if let Some((spd, real)) = &h.sparse {
            match read_sparse(a, &mut st, spd, *real) {
                Ok(d) => r.data = d,
                Err(_) => return out.fail("sparse data"),
            }
        } else if r.kind == "F" {
            match read_rest(a, &mut st, None) {
                Ok(d) => r.data = d,
                Err(_) => return out.fail("unexpected EOF"),
            }
        }
        if r.kind == "C" || r.kind == "B" {
            r.dev = format!("{},{}", h.devmajor, h.devminor);
        }
        out.m.push(r);
    }
}
