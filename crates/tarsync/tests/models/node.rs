//! node-tar 7.5.24 and 8.1.5 in non-strict mode, as driven by
//! `research/tarsync/oracles/node/oracle.js` (7: `new Parser({onReadEntry})`
//! fed the whole file with `end()`; 8: `entriesSync(buffer)` and
//! `e.bytes()` per entry).
//!
//! node-tar 7, transcribed from `dist/commonjs/parse.js` (`write` sniffing,
//! `[CONSUMEHEADER]`, `[CONSUMEBODY]`, `[EMITMETA]`, `[MAYBEEND]`),
//! `header.js` (`decode`, `decString`, `decNumber`, `decSmallNumber`),
//! `large-numbers.js` (`parse`), `pax.js` (`Pax.parse`, `parseKV`,
//! `parseKVLine`) and `read-entry.js` (constructor, `write`, `#slurp`).
//!
//! node-tar 8, transcribed from `dist/commonjs/parser.js` (`next`,
//! `#consumeHeader`, `#startEntry`, `#refuse`, `#abort`, `#applyMeta`,
//! `#finish`), `header.js` (`decode`, `decSize`, `decSmallNumber`,
//! `decLarge`), `pax.js` (`parseBytes`, `parseKV`, `parseKVLine`),
//! `read-entry.js` (`EntryData`) and `entries.js` (`findCodec`).
//!
//! JavaScript strings are modelled as Rust strings (UTF-8 decoding with
//! replacement never yields a lone surrogate); JavaScript numbers as f64.
use super::*;

const MAX_META: f64 = 1024.0 * 1024.0;

// ------------------------------------------------------------ JS semantics

fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
            | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

fn line_term(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

/// `s.replace(/\0.*/, '')`: the first NUL up to the next line terminator.
fn strip_nul_dot(s: &str) -> String {
    match s.find('\0') {
        None => s.to_string(),
        Some(p) => {
            let rest = &s[p..];
            let end = rest.find(line_term).map_or(s.len(), |q| p + q);
            format!("{}{}", &s[..p], &s[end..])
        }
    }
}

/// `s.replace(/\0.*$/, '')`: the first NUL after the last line terminator,
/// to the end.
fn strip_nul_dollar(s: &str) -> String {
    let after = s.rfind(line_term).map_or(0, |i| i + s[i..].chars().next().unwrap().len_utf8());
    match s[after..].find('\0') {
        Some(p) => s[..after + p].to_string(),
        None => s.to_string(),
    }
}

/// `parseInt(s, radix)` (radix 8 or 10).
fn js_parse_int(s: &str, radix: u32) -> f64 {
    let t = s.trim_start_matches(js_space);
    let (neg, d) = match t.as_bytes().first() {
        Some(b'+') => (false, &t[1..]),
        Some(b'-') => (true, &t[1..]),
        _ => (false, t),
    };
    let mut v = 0f64;
    let mut n = 0;
    for c in d.chars() {
        match c.to_digit(radix) {
            Some(x) => {
                v = v * f64::from(radix) + f64::from(x);
                n += 1;
            }
            None => break,
        }
    }
    if n == 0 {
        return f64::NAN;
    }
    if neg { -v } else { v }
}

/// `Number(s)` / `+s`.
fn js_number(s: &str) -> f64 {
    let t = js_trim(s);
    if t.is_empty() {
        return 0.0;
    }
    let lower = t.to_ascii_lowercase();
    for (p, r) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(d) = lower.strip_prefix(p) {
            if d.is_empty() || !d.chars().all(|c| c.is_digit(r)) {
                return f64::NAN;
            }
            return d.chars().fold(0f64, |v, c| v * f64::from(r) + f64::from(c.to_digit(r).unwrap()));
        }
    }
    let (sign, body) = match t.as_bytes()[0] {
        b'+' => (1.0, &t[1..]),
        b'-' => (-1.0, &t[1..]),
        _ => (1.0, t),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    // StrDecimalLiteral: digits [. digits] [e[+-]digits], or . digits ...
    let b = body.as_bytes();
    let mut i = 0;
    let int_digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    i += int_digits;
    let mut frac_digits = 0;
    if b.get(i) == Some(&b'.') {
        i += 1;
        frac_digits = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        i += frac_digits;
    }
    if int_digits + frac_digits == 0 {
        return f64::NAN;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let ed = b[j..].iter().take_while(|c| c.is_ascii_digit()).count();
        if ed == 0 {
            return f64::NAN;
        }
        i = j + ed;
    }
    if i != b.len() {
        return f64::NAN;
    }
    sign * body.parse::<f64>().unwrap_or(f64::NAN)
}

fn safe_int(x: f64) -> bool {
    x.is_finite() && x.fract() == 0.0 && x.abs() <= 9007199254740991.0
}

/// How record.py prints a JS number that went through JSON.
fn js_num_str(x: f64) -> String {
    if !x.is_finite() {
        return "None".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    if x.fract() == 0.0 && x.abs() < 1e21 {
        return format!("{x}");
    }
    // JSON float -> Python float -> str: same shortest digits, Python layout
    let r = format!("{x:e}"); // like 1.5e0
    let (m, e) = r.split_once('e').unwrap();
    let e: i32 = e.parse().unwrap();
    if (-4..16).contains(&e) {
        format!("{x}")
    } else {
        format!("{m}e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
    }
}

fn utf8(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// `large.parse` (7 throws, 8 `decLarge` returns undefined).
fn large(b: &[u8]) -> Option<f64> {
    let v: f64 = match b[0] {
        0x80 => {
            let mut x: u128 = 0;
            for &c in &b[1..] {
                x = (x << 8) | u128::from(c);
            }
            if x > 9007199254740991 {
                return None;
            }
            x as f64
        }
        0xff => {
            // two's complement of the whole field
            let mut x: i128 = 0;
            for &c in b {
                x = (x << 8) | i128::from(c);
            }
            let x = x - (1i128 << (8 * b.len()));
            if x < -9007199254740991 {
                return None;
            }
            x as f64
        }
        _ => return None,
    };
    Some(v)
}

// ------------------------------------------------------------------- pax

#[derive(Clone, Debug, Default)]
struct Pax {
    path: Option<String>,
    linkpath: Option<String>,
    size: Option<f64>,
    uid: Option<f64>,
    gid: Option<f64>,
    mtime: bool,
    atime: bool,
    ctime: bool,
    sparse: bool,
}

impl Pax {
    /// `merge(new, old)`: keys present in `new` win.
    fn merge(new: Pax, old: Option<&Pax>, set: &PaxSet) -> Pax {
        let Some(o) = old else { return new };
        Pax {
            path: if set.path { new.path } else { o.path.clone() },
            linkpath: if set.linkpath { new.linkpath } else { o.linkpath.clone() },
            size: if set.size { new.size } else { o.size },
            uid: if set.uid { new.uid } else { o.uid },
            gid: if set.gid { new.gid } else { o.gid },
            mtime: if set.mtime { new.mtime } else { o.mtime },
            atime: if set.atime { new.atime } else { o.atime },
            ctime: if set.ctime { new.ctime } else { o.ctime },
            sparse: if set.sparse { new.sparse } else { o.sparse },
        }
    }
}

/// Which keys a parse set (an own property in the JS object).
#[derive(Default)]
struct PaxSet {
    path: bool,
    linkpath: bool,
    size: bool,
    uid: bool,
    gid: bool,
    mtime: bool,
    atime: bool,
    ctime: bool,
    sparse: bool,
}

fn slice_utf16(s: &str, units: usize) -> &str {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= units {
            return &s[i..];
        }
        n += c.len_utf16();
    }
    ""
}

/// node-tar 7 `parseKV` on the decoded meta string.
fn parse_kv7(s: &str) -> (Pax, PaxSet) {
    let (mut p, mut set) = (Pax::default(), PaxSet::default());
    let s = s.strip_suffix('\n').unwrap_or(s);
    for line in s.split('\n') {
        let n = js_parse_int(line, 10);
        if n != (line.len() as f64) + 1.0 {
            continue;
        }
        let line = slice_utf16(line, format!("{n} ").len());
        let mut kv = line.split('=');
        let r = kv.next().unwrap_or("");
        if r.is_empty() {
            continue;
        }
        let k = match r.strip_prefix("SCHILY.") {
            Some(x) if x.starts_with("dev") || x.starts_with("ino") || x.starts_with("nlink") => x.to_string(),
            _ => r.to_string(),
        };
        let v = strip_nul_dot(&kv.collect::<Vec<_>>().join("="));
        match &k[..] {
            "path" => (p.path, set.path) = (Some(v), true),
            "linkpath" => (p.linkpath, set.linkpath) = (Some(v), true),
            "mtime" => (p.mtime, set.mtime) = (true, true),
            "atime" => (p.atime, set.atime) = (true, true),
            "ctime" => (p.ctime, set.ctime) = (true, true),
            "size" => {
                let t = js_trim(&v);
                let simple = t == "0" || (!t.is_empty() && t.as_bytes()[0] != b'0' && t.bytes().all(|c| c.is_ascii_digit()));
                let x = js_number(&v);
                if simple && safe_int(x) {
                    (p.size, set.size) = (Some(x), true);
                }
            }
            "uid" => (p.uid, set.uid) = (Some(js_number(&v)), true),
            "gid" => (p.gid, set.gid) = (Some(js_number(&v)), true),
            _ => {}
        }
    }
    (p, set)
}

/// node-tar 8 `parseKV` on the raw bytes; `Err` = throw.
fn parse_kv8(buf: &[u8]) -> Result<(Pax, PaxSet), ()> {
    let (mut p, mut set) = (Pax::default(), PaxSet::default());
    let mut pos = 0;
    while pos < buf.len() && buf[pos] != 0 {
        let mut sp = pos;
        while sp < buf.len() && buf[sp].is_ascii_digit() {
            sp += 1;
        }
        let end = pos as f64 + js_number(std::str::from_utf8(&buf[pos..sp]).unwrap());
        if sp == pos
            || buf.get(sp) != Some(&b' ')
            || buf.get(sp + 1) == Some(&b' ')
            || buf.get(sp + 1) == Some(&b'\t')
            || end <= (sp + 1) as f64
            || end > buf.len() as f64
            || buf[end as usize - 1] != b'\n'
        {
            return Err(());
        }
        let end = end as usize;
        let line = utf8(&buf[sp + 1..end - 1]);
        let mut kv = line.split('=');
        let r = kv.next().unwrap();
        let rest: Vec<&str> = kv.collect();
        if rest.is_empty() {
            return Err(());
        }
        if !r.is_empty() {
            let k = match r.strip_prefix("SCHILY.") {
                Some(x) if x.starts_with("dev") || x.starts_with("ino") || x.starts_with("nlink") => x.to_string(),
                _ => r.to_string(),
            };
            if k.starts_with("GNU.sparse.") {
                (p.sparse, set.sparse) = (true, true);
            }
            let joined = rest.join("=");
            let v = match joined.find('\0') {
                Some(i) => joined[..i].to_string(),
                None => joined.clone(),
            };
            let simple = |t: &str| t == "0" || (!t.is_empty() && t.as_bytes()[0] != b'0' && t.bytes().all(|c| c.is_ascii_digit()));
            match &k[..] {
                "path" => (p.path, set.path) = (Some(v), true),
                "linkpath" => (p.linkpath, set.linkpath) = (Some(v), true),
                "mtime" | "atime" | "ctime" => {
                    let ok = (js_number(&v) * 1000.0).is_finite() && (js_number(&v) * 1000.0).abs() <= 8.64e15;
                    if ok {
                        match &k[..] {
                            "mtime" => (p.mtime, set.mtime) = (true, true),
                            "atime" => (p.atime, set.atime) = (true, true),
                            _ => (p.ctime, set.ctime) = (true, true),
                        }
                    }
                }
                "size" => {
                    let x = js_number(&joined);
                    if !simple(&joined) || !safe_int(x) {
                        return Err(());
                    }
                    (p.size, set.size) = (Some(x), true);
                }
                "uid" | "gid" => {
                    let x = js_number(&v);
                    if simple(js_trim(&v)) && safe_int(x) {
                        if k == "uid" {
                            (p.uid, set.uid) = (Some(x), true);
                        } else {
                            (p.gid, set.gid) = (Some(x), true);
                        }
                    }
                }
                _ => {}
            }
        }
        pos = end;
    }
    Ok((p, set))
}

// ---------------------------------------------------------------- header

#[derive(Clone, Debug)]
struct Header {
    /// `#type`: the typeflag character, or None for 'Unsupported'
    typ: Option<char>,
    path: String,
    /// raw linkname field
    linkpath: String,
    mode: Option<f64>,
    uid: Option<f64>,
    gid: Option<f64>,
    size: Option<f64>,
    devmaj: Option<f64>,
    devmin: Option<f64>,
    cksum_valid: bool,
    null_block: bool,
    sparse: bool,
}

const CODES: &str = "0123456gxADIKLMNSVX7";

fn is_code(t: &str) -> bool {
    t.is_empty() || (t.chars().count() == 1 && CODES.contains(t))
}

fn type_name(t: char) -> &'static str {
    match t {
        '0' => "File",
        '1' => "Link",
        '2' => "SymbolicLink",
        '3' => "CharacterDevice",
        '4' => "BlockDevice",
        '5' => "Directory",
        '6' => "FIFO",
        '7' => "ContiguousFile",
        'g' => "GlobalExtendedHeader",
        'x' => "ExtendedHeader",
        'A' => "SolarisACL",
        'D' => "GNUDumpDir",
        'I' => "Inode",
        'K' => "NextFileHasLongLinkpath",
        'L' => "NextFileHasLongPath",
        'M' => "ContinuationFile",
        'N' => "OldGnuLongPath",
        'S' => "SparseFile",
        'V' => "TapeVolumeHeader",
        'X' => "OldExtendedHeader",
        _ => "Unsupported",
    }
}

impl Header {
    fn type_name(&self) -> &'static str {
        self.typ.map_or("Unsupported", type_name)
    }
}

/// `decNumber` (7: `Err` = throw).
fn dec_number7(b: &[u8]) -> Result<Option<f64>, ()> {
    if b[0] & 0x80 != 0 {
        return large(b).map(Some).ok_or(());
    }
    let s = strip_nul_dollar(&utf8(b));
    let v = js_parse_int(js_trim(&s), 8);
    Ok(if v.is_nan() { None } else { Some(v) })
}

fn dec_string8(b: &[u8]) -> String {
    utf8(cstr(b))
}

fn dec_number8(b: &[u8]) -> Option<f64> {
    if b[0] & 0x80 != 0 {
        return large(b);
    }
    if !(b'0'..=b'7').contains(&b[0]) {
        let v = js_parse_int(js_trim(&dec_string8(b)), 8);
        return if v.is_nan() { None } else { Some(v) };
    }
    let mut v = 0f64;
    for &c in b.iter().take_while(|c| (b'0'..=b'7').contains(c)) {
        v = v * 8.0 + f64::from(c - b'0');
    }
    Some(v)
}

fn dec_size8(b: &[u8]) -> Option<f64> {
    if b[0] & 0x80 != 0 {
        return dec_number8(b);
    }
    let mut i = 0;
    while i < b.len() && b[i] == b' ' {
        i += 1;
    }
    let mut v = 0f64;
    while i < b.len() && (b'0'..=b'7').contains(&b[i]) {
        v = v * 8.0 + f64::from(b[i] - b'0');
        i += 1;
    }
    while i < b.len() && b[i] == b' ' {
        i += 1;
    }
    if b[i..].iter().any(|&c| c != 0) {
        return None;
    }
    Some(v)
}

fn not_negative(n: Option<f64>) -> Option<f64> {
    match n {
        Some(x) if x < 0.0 => None,
        n => n,
    }
}

fn csum_ok(b: &[u8; BLOCK], ck: Option<f64>) -> (bool, bool) {
    let sum: u64 = 256 + b[..148].iter().chain(&b[156..]).map(|&c| u64::from(c)).sum::<u64>();
    (ck == Some(sum as f64), ck.is_none() && sum == 256)
}

/// node-tar 7 `Header.decode`; `Err` = the constructor throws.
fn decode7(b: &[u8; BLOCK], ex: Option<&Pax>, gex: Option<&Pax>) -> Result<Header, ()> {
    let t = strip_nul_dot(&utf8(&b[156..157]));
    let normal = matches!(&t[..], "0" | "" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "D");
    let (exf, gexf) = if normal { (ex, gex) } else { (None, None) };
    let mut path = match exf.and_then(|e| e.path.clone()) {
        Some(p) => p,
        None => strip_nul_dot(&utf8(&b[0..100])),
    };
    let mode = dec_number7(&b[100..108])?;
    let uid = match exf.and_then(|e| e.uid).or(gexf.and_then(|g| g.uid)) {
        Some(u) => Some(u),
        None => dec_number7(&b[108..116])?,
    };
    let gid = match exf.and_then(|e| e.gid).or(gexf.and_then(|g| g.gid)) {
        Some(u) => Some(u),
        None => dec_number7(&b[116..124])?,
    };
    let mut size = not_negative(match exf.and_then(|e| e.size).or(gexf.and_then(|g| g.size)) {
        Some(s) => Some(s),
        None => dec_number7(&b[124..136])?,
    });
    if !(exf.is_some_and(|e| e.mtime) || gexf.is_some_and(|g| g.mtime)) {
        dec_number7(&b[136..148])?;
    }
    let ck = dec_number7(&b[148..160])?;
    // #slurp(gex, true) then #slurp(ex): size from ex/gex when >= 0
    for e in [gexf, exf].into_iter().flatten() {
        if let Some(s) = e.size.filter(|&s| s >= 0.0) {
            size = Some(s);
        }
    }
    let mut typ = None;
    if is_code(&t) {
        typ = Some(t.chars().next().unwrap_or('0'));
    }
    if typ == Some('0') && path.ends_with('/') {
        typ = Some('5');
    }
    if typ == Some('5') {
        size = Some(0.0);
    }
    let linkpath = strip_nul_dot(&utf8(&b[157..257]));
    let (mut devmaj, mut devmin) = (Some(0.0), Some(0.0));
    if b[257..265] == *b"ustar\x0000" {
        devmaj = Some(dec_number7(&b[329..337])?.unwrap_or(0.0));
        devmin = Some(dec_number7(&b[337..345])?.unwrap_or(0.0));
        if b[475] != 0 {
            let prefix = strip_nul_dot(&utf8(&b[345..500]));
            path = format!("{prefix}/{path}");
        } else {
            let prefix = strip_nul_dot(&utf8(&b[345..475]));
            if !prefix.is_empty() {
                path = format!("{prefix}/{path}");
            }
            if !(ex.is_some_and(|e| e.atime) || gex.is_some_and(|g| g.atime)) {
                dec_number7(&b[476..488])?;
            }
            if !(ex.is_some_and(|e| e.ctime) || gex.is_some_and(|g| g.ctime)) {
                dec_number7(&b[488..500])?;
            }
        }
    }
    let (cksum_valid, null_block) = csum_ok(b, ck);
    Ok(Header { typ, path, linkpath, mode, uid, gid, size, devmaj, devmin, cksum_valid, null_block, sparse: false })
}

/// node-tar 8 `Header.decode` (never throws).
fn decode8(b: &[u8; BLOCK], ex: Option<&Ex8>, gex: Option<&Pax>) -> Header {
    let t = dec_string8(&b[156..157]);
    let meta = matches!(&t[..], "x" | "g" | "X" | "L" | "K");
    let (exf, gexf) = if meta { (None, None) } else { (ex, gex) };
    let mut path = match exf.and_then(|e| e.path.clone()) {
        Some(p) => p,
        None => dec_string8(&b[0..100]),
    };
    let mode = dec_number8(&b[100..108]);
    let uid = exf.and_then(|e| e.pax.uid).or(gexf.and_then(|g| g.uid)).or_else(|| dec_number8(&b[108..116]));
    let gid = exf.and_then(|e| e.pax.gid).or(gexf.and_then(|g| g.gid)).or_else(|| dec_number8(&b[116..124]));
    let mut size = not_negative(exf.and_then(|e| e.pax.size).or_else(|| dec_size8(&b[124..136])));
    let ck = dec_number8(&b[148..160]);
    let mut sparse = false;
    if let Some(e) = exf {
        if let Some(s) = e.pax.size.filter(|&s| s >= 0.0) {
            size = Some(s);
        }
        sparse = e.pax.sparse;
    }
    let mut typ = None;
    if is_code(&t) {
        typ = Some(t.chars().next().unwrap_or('0'));
    }
    if typ == Some('5') {
        size = Some(0.0);
    }
    if typ == Some('0') && path.ends_with('/') {
        typ = Some('5');
    }
    let linkpath = dec_string8(&b[157..257]);
    let (mut devmaj, mut devmin) = (Some(0.0), Some(0.0));
    if b[257..263] == *b"ustar\0" {
        devmaj = Some(dec_number8(&b[329..337]).unwrap_or(0.0));
        devmin = Some(dec_number8(&b[337..345]).unwrap_or(0.0));
        let prefix = if b[475] != 0 { dec_string8(&b[345..500]) } else { dec_string8(&b[345..475]) };
        if !prefix.is_empty() {
            path = format!("{prefix}/{path}");
        }
    }
    let (cksum_valid, null_block) = csum_ok(b, ck);
    Header { typ, path, linkpath, mode, uid, gid, size, devmaj, devmin, cksum_valid, null_block, sparse }
}

/// What the oracle records for one entry.
fn rec(h: &Header, typ: &str, path: &str, linkpath: Option<&str>, mode: Option<f64>, uid: Option<f64>, gid: Option<f64>, data: Vec<u8>) -> Rec {
    let kind = match typ {
        "File" | "OldFile" | "ContiguousFile" => "F".to_string(),
        "Directory" => "D".into(),
        "SymbolicLink" => "S".into(),
        "Link" => "H".into(),
        "CharacterDevice" => "C".into(),
        "BlockDevice" => "B".into(),
        "FIFO" => "P".into(),
        t => format!("?{t}"),
    };
    let mut name = path.as_bytes().to_vec();
    while name.last() == Some(&b'/') {
        name.pop();
    }
    let m = mode.filter(|m| *m != 0.0 && !m.is_nan()).map_or(0, |m| (m as i64) & 0o7777);
    let mut r = Rec {
        kind,
        name,
        link: linkpath.unwrap_or("").as_bytes().to_vec(),
        data: Vec::new(),
        mode: m,
        uid: js_num_str(uid.unwrap_or(0.0)),
        gid: js_num_str(gid.unwrap_or(0.0)),
        dev: String::new(),
    };
    if r.kind == "F" {
        r.data = data;
    }
    if r.kind == "C" || r.kind == "B" {
        r.dev = format!("{},{}", js_num_str(h.devmaj.unwrap_or(0.0)), js_num_str(h.devmin.unwrap_or(0.0)));
    }
    r
}

// --------------------------------------------------------------- node-tar 7

fn read7(a: &[u8]) -> Listing {
    let mut out = Listing::default();
    // write(): compression sniffing on the first chunk (the whole file)
    if a.len() >= 4 {
        if a[0] == 0x1f && a[1] == 0x8b {
            return out.fail("gzip (unmodelled)");
        }
        if a[..4] == [0x28, 0xb5, 0x2f, 0xfd] {
            return out.fail("zstd (unmodelled)");
        }
        // brotli is only tried for *.tbr / *.tar.br file names
    }

    enum St {
        Header,
        Body,
        Ignore,
        Meta,
    }
    struct Cur {
        rec: Option<(Header, String, String, Option<String>, Option<f64>, Option<f64>, Option<f64>)>,
        meta_type: &'static str,
        remain: usize,
        block_remain: usize,
        data: Vec<u8>,
    }
    let mut st = St::Header;
    let mut ex: Option<Pax> = None;
    let mut gex: Option<Pax> = None;
    let (mut saw_null, mut saw_eof) = (false, false);
    let mut cur: Option<Cur> = None;
    let mut pos = 0usize;

    let finish = |c: Cur, out: &mut Listing, ex: &mut Option<Pax>, gex: &mut Option<Pax>| {
        if let Some((h, typ, path, link, mode, uid, gid)) = c.rec {
            out.m.push(rec(&h, &typ, &path, link.as_deref(), mode, uid, gid, c.data));
        } else if !c.meta_type.is_empty() {
            // [EMITMETA]
            let s = utf8(&c.data);
            match c.meta_type {
                "ExtendedHeader" | "OldExtendedHeader" => {
                    let (p, set) = parse_kv7(&s);
                    *ex = Some(Pax::merge(p, ex.as_ref(), &set));
                }
                "GlobalExtendedHeader" => {
                    let (p, set) = parse_kv7(&s);
                    *gex = Some(Pax::merge(p, gex.as_ref(), &set));
                }
                "NextFileHasLongPath" | "OldGnuLongPath" => {
                    ex.get_or_insert_with(Pax::default).path = Some(strip_nul_dot(&s));
                }
                _ => {
                    ex.get_or_insert_with(Pax::default).linkpath = Some(strip_nul_dot(&s));
                }
            }
        }
    };

    while pos + BLOCK <= a.len() && !saw_eof {
        match st {
            St::Header => {
                let b = block_at(a, pos).unwrap();
                pos += BLOCK;
                let Ok(h) = decode7(b, ex.as_ref(), gex.as_ref()) else { continue };
                if h.null_block {
                    if saw_null {
                        saw_eof = true;
                    } else {
                        saw_null = true;
                    }
                    continue;
                }
                saw_null = false;
                let typ = h.type_name();
                let is_link = typ == "Link" || typ == "SymbolicLink";
                if !h.cksum_valid
                    || h.path.is_empty()
                    || (is_link && h.linkpath.is_empty())
                    || (!is_link && typ != "ExtendedHeader" && typ != "GlobalExtendedHeader" && !h.linkpath.is_empty())
                {
                    continue;
                }
                // ReadEntry
                let remain = h.size.unwrap_or(0.0) as usize;
                let block_remain = remain.div_ceil(BLOCK) * BLOCK;
                let meta = matches!(
                    typ,
                    "NextFileHasLongLinkpath" | "NextFileHasLongPath" | "OldGnuLongPath" | "GlobalExtendedHeader" | "ExtendedHeader" | "OldExtendedHeader"
                );
                let ignore = !meta
                    && !matches!(
                        typ,
                        "File" | "OldFile" | "Link" | "SymbolicLink" | "CharacterDevice" | "BlockDevice" | "Directory" | "FIFO" | "ContiguousFile" | "GNUDumpDir"
                    );
                if meta {
                    // ReadEntry#slurp(ex), #slurp(gex): entry.size, which the meta
                    // check reads, takes the pending pax/global size. The entry
                    // stays [WRITEENTRY] even when its body is not consumed.
                    let esize = gex.as_ref().and_then(|g| g.size).or(ex.as_ref().and_then(|e| e.size)).unwrap_or(remain as f64);
                    if esize > MAX_META {
                        cur = Some(Cur { rec: None, meta_type: "", remain, block_remain, data: Vec::new() });
                        st = St::Ignore;
                    } else if esize > 0.0 {
                        cur = Some(Cur { rec: None, meta_type: typ, remain, block_remain, data: Vec::new() });
                        st = St::Meta;
                    } else {
                        cur = Some(Cur { rec: None, meta_type: "", remain, block_remain, data: Vec::new() });
                    }
                    continue;
                }
                // entry fields: header, then #slurp(ex), then #slurp(gex, true)
                let mut path = h.path.clone();
                let mut link = if h.linkpath.is_empty() { None } else { Some(h.linkpath.clone()) };
                let (mut uid, mut gid) = (h.uid, h.gid);
                if let Some(e) = &ex {
                    if let Some(p) = &e.path {
                        path = p.clone();
                    }
                    if let Some(l) = &e.linkpath {
                        link = Some(l.clone());
                    }
                    uid = e.uid.or(uid);
                    gid = e.gid.or(gid);
                }
                if let Some(g) = &gex {
                    if let Some(l) = &g.linkpath {
                        link = Some(l.clone());
                    }
                    uid = g.uid.or(uid);
                    gid = g.gid.or(gid);
                }
                ex = None;
                let r = if ignore { None } else { Some((h.clone(), typ.to_string(), path, link, h.mode, uid, gid)) };
                let c = Cur { rec: r, meta_type: "", remain, block_remain, data: Vec::new() };
                if remain > 0 {
                    st = if ignore { St::Ignore } else { St::Body };
                    cur = Some(c);
                } else {
                    cur = None;
                    finish(c, &mut out, &mut ex, &mut gex);
                }
            }
            St::Body | St::Ignore | St::Meta => {
                let c = cur.as_mut().unwrap();
                let n = c.block_remain.min(a.len() - pos);
                let take = n.min(c.remain);
                c.data.extend_from_slice(&a[pos..pos + take]);
                c.remain -= take;
                c.block_remain -= n;
                pos += n;
                if c.block_remain == 0 {
                    st = St::Header;
                    finish(cur.take().unwrap(), &mut out, &mut ex, &mut gex);
                }
            }
        }
    }
    // [MAYBEEND]: the entry still being written ([WRITEENTRY]) gets whatever
    // was not consumed (the partial last block, or everything after the end
    // marker), and ReadEntry.write throws if that is more than it expects.
    if let Some(mut c) = cur.take() {
        if c.block_remain > 0 {
            let rest = &a[pos..];
            if rest.len() > c.block_remain {
                return out.fail("writing more to entry than is appropriate");
            }
            let take = rest.len().min(c.remain);
            c.data.extend_from_slice(&rest[..take]);
            if c.rec.is_some() {
                c.meta_type = "";
                finish(c, &mut out, &mut ex, &mut gex);
            }
        }
    }
    out
}

// --------------------------------------------------------------- node-tar 8

/// The `ex` a node-tar 8 header sees: the pax header plus GNU long names.
#[derive(Clone, Debug, Default)]
struct Ex8 {
    pax: Pax,
    path: Option<String>,
    linkpath: Option<String>,
}

fn read8(a: &[u8]) -> Listing {
    let mut out = Listing::default();
    if a.len() >= 2 && a[0] == 0x1f && a[1] == 0x8b {
        return out.fail("gzip (unmodelled)");
    }
    let mut ex: Option<Pax> = None;
    let mut gex: Option<Pax> = None;
    let (mut long_path, mut long_link): (Option<String>, Option<String>) = (None, None);
    let mut pos = 0usize;
    // GNU old sparse header waiting for its extension blocks
    let mut sparse: Option<(Header, Option<Ex8>)> = None;

    macro_rules! abort {
        ($m:expr) => {
            return out.fail(concat!("TAR_BAD_ARCHIVE: ", $m))
        };
    }

    // body of the entry started at `start` with `size` bytes
    let take_body = |pos: &mut usize, size: usize| -> Vec<u8> {
        let block_remain = size.div_ceil(BLOCK) * BLOCK;
        let avail = a.len() - *pos;
        let n = block_remain.min(avail);
        let d = a[*pos..*pos + n.min(size)].to_vec();
        *pos += n;
        d
    };

    let start_entry = |h: &Header, e: Option<&Ex8>, gex: Option<&Pax>, pos: &mut usize, out: &mut Listing| {
        let size = h.size.unwrap_or(0.0) as usize;
        let base = h.type_name();
        let typ = if h.sparse && matches!(base, "File" | "OldFile" | "ContiguousFile") { "SparseFile" } else { base };
        let ignore = !matches!(
            typ,
            "File" | "OldFile" | "Link" | "SymbolicLink" | "CharacterDevice" | "BlockDevice" | "Directory" | "FIFO" | "ContiguousFile" | "GNUDumpDir" | "SparseFile"
        );
        let is_link = typ == "Link" || typ == "SymbolicLink";
        let mut path = h.path.clone();
        let mut link = if is_link && !h.linkpath.is_empty() { Some(h.linkpath.clone()) } else { None };
        let (mut uid, mut gid) = (h.uid, h.gid);
        if let Some(g) = gex {
            uid = g.uid.or(uid);
            gid = g.gid.or(gid);
        }
        if let Some(e) = e {
            uid = e.pax.uid.or(uid);
            gid = e.pax.gid.or(gid);
            if let Some(p) = &e.path {
                path = p.clone();
            }
            if is_link {
                if let Some(l) = &e.linkpath {
                    link = Some(l.clone());
                }
            }
        }
        let data = if size > 0 { take_body(pos, size) } else { Vec::new() };
        if !ignore {
            out.m.push(rec(h, typ, &path, link.as_deref(), h.mode, uid, gid, data));
        }
    };

    while pos + BLOCK <= a.len() {
        let b = block_at(a, pos).unwrap();
        pos += BLOCK;
        if let Some((h, e)) = sparse.take() {
            if b[504] == 0 {
                start_entry(&h, e.as_ref(), gex.as_ref(), &mut pos, &mut out);
                continue;
            }
            if !(0..21).all(|i| b[i * 24] != 0 && b[i * 24 + 12] != 0) {
                abort!("GNU sparse extension block with an unused extent");
            }
            sparse = Some((h, e));
            continue;
        }
        let e: Option<Ex8> = if long_path.is_some() || long_link.is_some() || ex.is_some() {
            let pax = ex.clone().unwrap_or_default();
            Some(Ex8 {
                path: pax.path.clone().or_else(|| long_path.clone()),
                linkpath: pax.linkpath.clone().or_else(|| long_link.clone()),
                pax,
            })
        } else {
            None
        };
        let h = decode8(b, e.as_ref(), gex.as_ref());
        if h.null_block {
            return out;
        }
        let typ = h.type_name();
        let meta = matches!(
            typ,
            "ExtendedHeader" | "OldExtendedHeader" | "GlobalExtendedHeader" | "NextFileHasLongPath" | "NextFileHasLongLinkpath"
        );
        if !h.cksum_valid {
            (ex, long_path, long_link) = (None, None, None);
            continue;
        }
        let magic = utf8(&b[257..265]);
        if b[345] != 0 && magic.starts_with("ustar") && magic.chars().nth(5) != Some('\0') && magic != "ustar  \0" {
            abort!("prefix with an unknown ustar magic");
        }
        let Some(size) = h.size else { abort!("invalid size") };
        let no_body = matches!(typ, "Link" | "SymbolicLink" | "CharacterDevice" | "BlockDevice" | "FIFO" | "TapeVolumeHeader");
        if (size != 0.0 && no_body) || (typ == "Directory" && e.as_ref().and_then(|e| e.pax.size).is_some_and(|s| s != 0.0)) {
            abort!("entry with a body");
        }
        if size != 0.0 && !meta && typ != "GNUDumpDir" && h.path.ends_with('/') {
            abort!("entry with a body and a directory name");
        }
        let mut extended = false;
        if b[482] != 0 {
            let gnu = magic == "ustar  \0";
            if typ == "SparseFile" {
                if !gnu || !(0..4).all(|i| b[386 + i * 24] != 0 && b[386 + i * 24 + 12] != 0) {
                    abort!("GNU sparse extension without the GNU magic and 4 extents");
                }
                extended = true;
            } else if gnu && b[386] != 0 {
                abort!("GNU sparse extension in a non-sparse header");
            }
        }
        if h.path.is_empty() && !meta {
            if extended {
                abort!("path is required");
            }
            // #refuse(sized): skip the body
            (ex, long_path, long_link) = (None, None, None);
            take_body(&mut pos, size as usize);
            continue;
        }
        if (typ == "Link" || typ == "SymbolicLink") && e.as_ref().and_then(|e| e.linkpath.clone()).unwrap_or_else(|| h.linkpath.clone()).is_empty() {
            (ex, long_path, long_link) = (None, None, None);
            take_body(&mut pos, size as usize);
            continue;
        }
        if meta {
            if size > MAX_META {
                abort!("meta entry larger than maxMetaEntrySize");
            }
            let dup = match typ {
                "NextFileHasLongPath" => long_path.is_some(),
                "NextFileHasLongLinkpath" => long_link.is_some(),
                t => t != "GlobalExtendedHeader" && ex.is_some(),
            };
            if dup {
                abort!("two meta entries for one entry");
            }
            if ex.is_some() && typ.starts_with("NextFile") {
                abort!("long name entry after a PAX header");
            }
            if size > 0.0 {
                let n = size as usize;
                let block_remain = n.div_ceil(BLOCK) * BLOCK;
                if a.len() - pos < block_remain {
                    // truncated meta: warn, nothing applied, then END
                    return out;
                }
                let m = &a[pos..pos + n];
                pos += block_remain;
                // #applyMeta
                match typ {
                    "NextFileHasLongPath" => long_path = Some(dec_string8(m)),
                    "NextFileHasLongLinkpath" => long_link = Some(dec_string8(m)),
                    _ => {
                        let global = typ == "GlobalExtendedHeader";
                        let Ok((p, set)) = parse_kv8(m) else { abort!("invalid PAX record") };
                        let p = if global { Pax::merge(p, gex.as_ref(), &set) } else { p };
                        if !global {
                            if (p.path.is_some() && long_path.is_some()) || (p.linkpath.is_some() && long_link.is_some()) {
                                abort!("PAX name after a GNU long name");
                            }
                            ex = Some(p);
                        } else {
                            if p.size.is_some() || p.path.is_some() || p.linkpath.is_some() {
                                abort!("size or path in a global PAX header");
                            }
                            gex = Some(p);
                        }
                    }
                }
            }
            continue;
        }
        if extended {
            sparse = Some((h, e));
            continue;
        }
        (ex, long_path, long_link) = (None, None, None);
        start_entry(&h, e.as_ref(), gex.as_ref(), &mut pos, &mut out);
    }
    out
}

pub fn read(a: &[u8], version: u8) -> Listing {
    if version == 7 { read7(a) } else { read8(a) }
}
