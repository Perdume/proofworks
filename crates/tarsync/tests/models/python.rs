//! CPython 3.13 `tarfile`, as driven by
//! `research/tarsync/oracles/python/oracle.py` (`tarfile.open(p, 'r:')`,
//! iterate, `extractfile(x).read()` for regular members).
//!
//! Transcribed from `Lib/tarfile.py`: `nts`, `nti`, `calc_chksums`,
//! `_safe_read`, `TarInfo._frombuf`, `_fromtarfile`, `_proc_member`,
//! `_proc_builtin`, `_proc_gnulong`, `_proc_sparse`, `_proc_pax`,
//! `_proc_gnusparse_00/01`, `_apply_pax_info`, `_block`, `TarFile.next`,
//! `_FileInFile.read`.
use super::*;

const REGTYPE: u8 = b'0';
const AREGTYPE: u8 = 0;
const DIRTYPE: u8 = b'5';

fn is_reg_type(t: u8) -> bool {
    matches!(t, b'0' | 0 | b'7' | b'S')
}
fn supported(t: u8) -> bool {
    matches!(t, b'0' | 0 | b'1' | b'2' | b'5' | b'6' | b'7' | b'3' | b'4' | b'L' | b'K' | b'S')
}
fn gnu_type(t: u8) -> bool {
    matches!(t, b'L' | b'K' | b'S')
}

#[derive(Debug)]
enum PyErr {
    Empty,
    Truncated,
    Eof,
    Invalid,
    Subsequent,
    /// any other exception: ReadError, ValueError, IndexError, ...
    Other(&'static str),
}

impl PyErr {
    fn is_header_error(&self) -> bool {
        !matches!(self, PyErr::Other(_))
    }
}

#[derive(Clone, Debug)]
struct Info {
    name: Vec<u8>,
    linkname: Vec<u8>,
    typ: u8,
    mode: i128,
    uid: i128,
    gid: i128,
    size: i128,
    devmajor: i128,
    devminor: i128,
    offset: u64,
    offset_data: u64,
    sparse: Option<Vec<(i128, i128)>>,
    sparse_structs: Option<(Vec<(i128, i128)>, bool, i128)>,
}

impl Info {
    fn isreg(&self) -> bool {
        is_reg_type(self.typ)
    }
    fn isdir(&self) -> bool {
        self.typ == DIRTYPE
    }
}

/// `nti`: base-256 for a leading 0o200/0o377, else ASCII octal via `int()`.
fn nti(s: &[u8]) -> Result<i128, PyErr> {
    if s.is_empty() {
        return Err(PyErr::Other("IndexError"));
    }
    if s[0] == 0o200 || s[0] == 0o377 {
        let mut n: i128 = 0;
        for &c in &s[1..] {
            n = (n << 8) + i128::from(c);
        }
        if s[0] == 0o377 {
            n = -((1i128 << (8 * (s.len() - 1))) - n);
        }
        return Ok(n);
    }
    let t = cstr(s);
    if !t.is_ascii() {
        return Err(PyErr::Invalid);
    }
    let st = std::str::from_utf8(t).unwrap();
    let stripped = st.trim_matches(|c: char| c.is_ascii() && py_is_space(c as u8));
    if stripped.is_empty() {
        return Ok(0);
    }
    py_int(stripped, 8).ok_or(PyErr::Invalid)
}

fn block(count: i128) -> Result<i128, PyErr> {
    if count < 0 {
        return Err(PyErr::Invalid);
    }
    Ok((count + 511) / 512 * 512)
}

/// Python's `str(int(value))` from a pax value (bytes); `None` = ValueError.
fn pax_int(v: &[u8]) -> Option<i128> {
    py_int(std::str::from_utf8(v).ok()?, 10)
}

struct Tf<'a> {
    a: &'a [u8],
    /// fileobj position
    fpos: u64,
    /// TarFile.offset
    offset: u64,
    /// global pax headers (insertion-ordered)
    gpax: Vec<(Vec<u8>, Vec<u8>)>,
}

fn dict_set(d: &mut Vec<(Vec<u8>, Vec<u8>)>, k: Vec<u8>, v: Vec<u8>) {
    match d.iter_mut().find(|(kk, _)| *kk == k) {
        Some(e) => e.1 = v,
        None => d.push((k, v)),
    }
}

fn dict_get<'d>(d: &'d [(Vec<u8>, Vec<u8>)], k: &[u8]) -> Option<&'d [u8]> {
    d.iter().find(|(kk, _)| kk == k).map(|(_, v)| &v[..])
}

impl Tf<'_> {
    fn read(&mut self, n: u64) -> &[u8] {
        let s = (self.fpos as usize).min(self.a.len());
        let e = (self.fpos.saturating_add(n) as usize).min(self.a.len());
        self.fpos = e as u64;
        &self.a[s..e]
    }

    fn frombuf(buf: &[u8], dircheck: bool) -> Result<Info, PyErr> {
        if buf.is_empty() {
            return Err(PyErr::Empty);
        }
        if buf.len() != BLOCK {
            return Err(PyErr::Truncated);
        }
        if is_zero(buf) {
            return Err(PyErr::Eof);
        }
        let b: &[u8; BLOCK] = buf.try_into().unwrap();
        let chksum = nti(&b[148..156])?;
        let (u, s) = sums(b);
        if chksum != i128::from(u) && chksum != i128::from(s) {
            return Err(PyErr::Invalid);
        }
        let mut o = Info {
            name: cstr(&b[0..100]).to_vec(),
            mode: nti(&b[100..108])?,
            uid: nti(&b[108..116])?,
            gid: nti(&b[116..124])?,
            size: nti(&b[124..136])?,
            typ: {
                nti(&b[136..148])?;
                b[156]
            },
            linkname: cstr(&b[157..257]).to_vec(),
            devmajor: nti(&b[329..337])?,
            devminor: nti(&b[337..345])?,
            offset: 0,
            offset_data: 0,
            sparse: None,
            sparse_structs: None,
        };
        let prefix = cstr(&b[345..500]);
        if dircheck && o.typ == AREGTYPE && o.name.last() == Some(&b'/') {
            o.typ = DIRTYPE;
        }
        if o.typ == b'S' {
            let mut structs = Vec::new();
            let mut pos = 386;
            for _ in 0..4 {
                let off = nti(&b[pos..pos + 12])?;
                let nb = nti(&b[pos + 12..pos + 24])?;
                structs.push((off, nb));
                pos += 24;
            }
            let isext = b[482] != 0;
            let orig = nti(&b[483..495])?;
            o.sparse_structs = Some((structs, isext, orig));
        }
        if o.isdir() {
            while o.name.last() == Some(&b'/') {
                o.name.pop();
            }
        }
        if !prefix.is_empty() && !gnu_type(o.typ) {
            let mut n = prefix.to_vec();
            n.push(b'/');
            n.extend_from_slice(&o.name);
            o.name = n;
        }
        Ok(o)
    }

    fn fromtarfile(&mut self, dircheck: bool) -> Result<Info, PyErr> {
        let buf = self.read(BLOCK as u64).to_vec();
        let mut o = Self::frombuf(&buf, dircheck)?;
        o.offset = self.fpos - BLOCK as u64;
        self.proc_member(o)
    }

    fn proc_member(&mut self, o: Info) -> Result<Info, PyErr> {
        match o.typ {
            b'L' | b'K' => self.proc_gnulong(o),
            b'S' => self.proc_sparse(o),
            b'x' | b'g' | b'X' => self.proc_pax(o),
            _ => self.proc_builtin(o),
        }
    }

    fn proc_builtin(&mut self, mut o: Info) -> Result<Info, PyErr> {
        o.offset_data = self.fpos;
        let mut offset = o.offset_data as i128;
        if o.isreg() || !supported(o.typ) {
            offset += block(o.size)?;
        }
        self.offset = offset as u64;
        let g = self.gpax.clone();
        apply_pax_info(&mut o, &g)?;
        if o.isdir() {
            while o.name.last() == Some(&b'/') {
                o.name.pop();
            }
        }
        Ok(o)
    }

    fn proc_gnulong(&mut self, o: Info) -> Result<Info, PyErr> {
        let n = block(o.size)? as u64;
        let buf = self.read(n).to_vec();
        let mut next = match self.fromtarfile(false) {
            Ok(n) => n,
            Err(e) if e.is_header_error() => return Err(PyErr::Subsequent),
            Err(e) => return Err(e),
        };
        next.offset = o.offset;
        if o.typ == b'L' {
            next.name = cstr(&buf).to_vec();
        } else {
            next.linkname = cstr(&buf).to_vec();
        }
        if next.isdir() && next.name.last() == Some(&b'/') {
            next.name.pop();
        }
        Ok(next)
    }

    fn proc_sparse(&mut self, mut o: Info) -> Result<Info, PyErr> {
        let (mut structs, mut isext, orig) = o.sparse_structs.take().unwrap();
        while isext {
            let buf = self.read(BLOCK as u64).to_vec();
            let mut pos = 0;
            for _ in 0..21 {
                let (Some(a), Some(b)) = (buf.get(pos..pos + 12), buf.get(pos + 12..pos + 24)) else {
                    return Err(PyErr::Other("IndexError"));
                };
                let off = nti(a)?;
                let nb = nti(b)?;
                if off != 0 && nb != 0 {
                    structs.push((off, nb));
                }
                pos += 24;
            }
            isext = *buf.get(504).ok_or(PyErr::Other("IndexError"))? != 0;
        }
        o.sparse = Some(structs);
        o.offset_data = self.fpos;
        self.offset = (o.offset_data as i128 + block(o.size)?) as u64;
        o.size = orig;
        Ok(o)
    }

    fn proc_pax(&mut self, o: Info) -> Result<Info, PyErr> {
        let n = block(o.size)? as u64;
        let buf = self.read(n).to_vec();
        let mut pax = if o.typ == b'g' { std::mem::take(&mut self.gpax) } else { self.gpax.clone() };
        let mut raw: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        let mut pos = 0usize;
        let parsed = (|| {
            while buf.len() > pos && buf[pos] != 0 {
                // _header_length_prefix_re = br"([0-9]{1,20}) "
                let digits = buf[pos..].iter().take(20).take_while(|c| c.is_ascii_digit()).count();
                if digits == 0 || buf.get(pos + digits) != Some(&b' ') {
                    return Err(PyErr::Invalid);
                }
                let length: usize = std::str::from_utf8(&buf[pos..pos + digits]).unwrap().parse().unwrap();
                if length < 5 || pos + length > buf.len() {
                    return Err(PyErr::Invalid);
                }
                let end = pos + length - 1;
                let kv_start = pos + digits + 1;
                if kv_start > end {
                    return Err(PyErr::Invalid);
                }
                let kv = &buf[kv_start..end];
                let Some(eq) = kv.iter().position(|&c| c == b'=') else { return Err(PyErr::Invalid) };
                let (k, v) = (&kv[..eq], &kv[eq + 1..]);
                if k.is_empty() || buf[end] != b'\n' {
                    return Err(PyErr::Invalid);
                }
                raw.push((k.to_vec(), v.to_vec()));
                pos += length;
            }
            Ok(())
        })();
        if let Err(e) = parsed {
            if o.typ == b'g' {
                self.gpax = pax;
            }
            return Err(e);
        }
        for (k, v) in &raw {
            dict_set(&mut pax, k.clone(), v.clone());
        }
        if o.typ == b'g' {
            self.gpax = pax.clone();
        }
        let mut next = match self.fromtarfile(false) {
            Ok(n) => n,
            Err(e) if e.is_header_error() => return Err(PyErr::Subsequent),
            Err(e) => return Err(e),
        };
        if dict_get(&pax, b"GNU.sparse.map").is_some() {
            let m = dict_get(&pax, b"GNU.sparse.map").unwrap();
            let mut v = Vec::new();
            for x in m.split(|&c| c == b',') {
                v.push(pax_int(x).ok_or(PyErr::Other("ValueError"))?);
            }
            next.sparse = Some(v.chunks_exact(2).map(|c| (c[0], c[1])).collect());
        } else if dict_get(&pax, b"GNU.sparse.size").is_some() {
            let (mut offs, mut nbs) = (Vec::new(), Vec::new());
            for (k, v) in &raw {
                if k == b"GNU.sparse.offset" {
                    offs.push(pax_int(v).ok_or(PyErr::Invalid)?);
                } else if k == b"GNU.sparse.numbytes" {
                    nbs.push(pax_int(v).ok_or(PyErr::Invalid)?);
                }
            }
            next.sparse = Some(offs.into_iter().zip(nbs).collect());
        } else if dict_get(&pax, b"GNU.sparse.major") == Some(b"1") && dict_get(&pax, b"GNU.sparse.minor") == Some(b"0") {
            return Err(PyErr::Other("sparse 1.0 (unmodelled)"));
        }
        if o.typ == b'x' || o.typ == b'X' {
            apply_pax_info(&mut next, &pax)?;
            if let Some(sz) = dict_get(&pax, b"size") {
                let mut offset = next.offset as i128 + BLOCK as i128;
                if next.isreg() || !supported(next.typ) {
                    let size = pax_int(sz).unwrap_or(0);
                    offset += block(size)?;
                }
                self.offset = offset as u64;
            }
            next.offset = o.offset;
        }
        Ok(next)
    }
}

fn apply_pax_info(o: &mut Info, pax: &[(Vec<u8>, Vec<u8>)]) -> Result<(), PyErr> {
    for (k, v) in pax {
        match &k[..] {
            b"GNU.sparse.name" => o.name = v.clone(),
            b"GNU.sparse.size" | b"GNU.sparse.realsize" => o.size = pax_int(v).ok_or(PyErr::Other("ValueError"))?,
            b"path" => {
                let mut p = v.clone();
                while p.last() == Some(&b'/') {
                    p.pop();
                }
                o.name = p;
            }
            b"linkpath" => o.linkname = v.clone(),
            b"size" => o.size = pax_int(v).unwrap_or(0),
            b"uid" => o.uid = pax_int(v).unwrap_or(0),
            b"gid" => o.gid = pax_int(v).unwrap_or(0),
            _ => {}
        }
    }
    Ok(())
}

impl Tf<'_> {
    /// `TarFile.next()`: `Ok(None)` at the end, `Err` = exception.
    fn next(&mut self) -> Result<Option<Info>, &'static str> {
        if self.offset != self.fpos {
            if self.offset == 0 {
                return Ok(None);
            }
            if self.offset - 1 >= self.a.len() as u64 {
                return Err("ReadError: unexpected end of data");
            }
            self.fpos = self.offset;
        }
        match self.fromtarfile(true) {
            Ok(i) => Ok(Some(i)),
            Err(PyErr::Eof) => Ok(None),
            Err(PyErr::Invalid) if self.offset == 0 => Err("ReadError: invalid header"),
            Err(PyErr::Invalid) => Ok(None),
            Err(PyErr::Empty) if self.offset == 0 => Err("ReadError: empty file"),
            Err(PyErr::Empty) => Ok(None),
            Err(PyErr::Truncated) if self.offset == 0 => Err("ReadError: truncated header"),
            Err(PyErr::Truncated) => Ok(None),
            Err(PyErr::Subsequent) => Err("ReadError: subsequent header"),
            Err(PyErr::Other(e)) => Err(e),
        }
    }

    /// `extractfile(x).read()`
    fn content(&mut self, i: &Info) -> Result<Vec<u8>, &'static str> {
        let size = i.size.max(0) as u64;
        let blockinfo: Vec<(i128, i128)> = i.sparse.clone().unwrap_or_else(|| vec![(0, i.size)]);
        // _FileInFile map: (data, start, stop, realpos)
        let mut map: Vec<(bool, i128, i128, i128)> = Vec::new();
        let (mut lastpos, mut realpos) = (0i128, i.offset_data as i128);
        for (off, sz) in blockinfo {
            if off > lastpos {
                map.push((false, lastpos, off, 0));
            }
            map.push((true, off, off + sz, realpos));
            realpos += sz;
            lastpos = off + sz;
        }
        if lastpos < size as i128 {
            map.push((false, lastpos, size as i128, 0));
        }
        let mut out = Vec::with_capacity(size as usize);
        let (mut position, mut idx) = (0i128, 0usize);
        let mut left = size as i128;
        while left > 0 {
            let mut tries = 0;
            loop {
                let (_, start, stop, _) = map[idx];
                if start <= position && position < stop {
                    break;
                }
                idx = (idx + 1) % map.len();
                tries += 1;
                if tries > map.len() {
                    return Err("_FileInFile: no map entry (Python loops forever)");
                }
            }
            let (data, start, stop, real) = map[idx];
            let length = left.min(stop - position);
            if data {
                self.fpos = (real + position - start) as u64;
                let b = self.read(length as u64);
                if b.len() as i128 != length {
                    return Err("ReadError: unexpected end of data");
                }
                out.extend_from_slice(b);
            } else {
                out.extend(std::iter::repeat_n(0u8, length as usize));
            }
            left -= length;
            position += length;
        }
        Ok(out)
    }
}

pub fn read(a: &[u8]) -> Listing {
    let mut out = Listing::default();
    let mut tf = Tf { a, fpos: 0, offset: 0, gpax: Vec::new() };
    loop {
        let i = match tf.next() {
            Ok(Some(i)) => i,
            Ok(None) => return out,
            Err(e) => return out.fail(e),
        };
        let kind = if i.isreg() {
            "F".to_string()
        } else {
            match i.typ {
                b'5' => "D".into(),
                b'2' => "S".into(),
                b'1' => "H".into(),
                b'3' => "C".into(),
                b'4' => "B".into(),
                b'6' => "P".into(),
                t => other_kind(t),
            }
        };
        let mode = (i.mode & 0o7777) as i64;
        let mut r = Rec::new(kind, &i.name, &i.linkname, mode, 0, 0);
        (r.uid, r.gid) = (i.uid.to_string(), i.gid.to_string());
        if r.kind == "F" {
            match tf.content(&i) {
                Ok(d) => r.data = d,
                Err(e) => return out.fail(e),
            }
        }
        if r.kind == "C" || r.kind == "B" {
            r.dev = format!("{},{}", i.devmajor, i.devminor);
        }
        out.m.push(r);
    }
}
