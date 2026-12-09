//! The bounded space B behind tarsync's agreement claim.
//!
//! B is a finite union of sub-spaces. Each sub-space is the full cartesian
//! product of the finite menus listed in its generator, enumerated by a
//! mixed-radix index, so "every archive of B" is a concrete, countable
//! list (`count()` archives, `generate(i)` for `i < count()`).
//!
//! | space | what varies (product of) |
//! |---|---|
//! | `types` | typeflag (all 256 bytes) x magic/version (8) x member data (none, 4 bytes, a smuggled header) x trailing slash x linkname |
//! | `numeric` | numeric field (7) x encoding (20) x value (16 boundary values per field) x magic (4) x context (3) |
//! | `checksum` | checksum encoding (12) x signed/unsigned sums x magic (4) |
//! | `strings` | name (24) x linkname (9) x prefix (7) x typeflag (4) x magic (3) x first-or-second member |
//! | `pax-keys` | key (40) x value (32) x member type (3) x `x` or `g` x magic (2) |
//! | `pax-syntax` | record bytes (32 forms) x key (3) x `x` or `g` x magic (2) |
//! | `chains` | every sequence of 0..=3 extension headers over a 13-letter alphabet x member (5) x tail (2) |
//! | `ends` | last member (6) x end of archive (26) x one or two members |
//! | `records` | archive length around the 20-block record (24 x 2) x end (4) |
//!
//! Every archive is checked by `tests/bounded.rs`: if tarsync accepts it,
//! all six reader models must list exactly tarsync's members.
#![allow(dead_code)]

use super::archgen::{pad, pax_record};

pub const BLOCK: usize = 512;

/// Magic + version bytes (257..265).
pub const MAGICS: [&[u8; 8]; 8] = [
    b"ustar\x0000",
    b"ustar  \x00",
    b"ustar\x00\x00\x00",
    b"\x00\x00\x00\x00\x00\x00\x00\x00",
    b"ustar\x00  ",
    b"ustar\x00 \x00",
    b"ustar \x00\x00",
    b"USTAR\x0000",
];
const POSIX: usize = 0;
const GNU: usize = 1;
const OLDUSTAR: usize = 2;
const V7: usize = 3;

/// Checksum field forms.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cs {
    /// `%06o\0 ` (GNU, POSIX)
    Canon,
    /// `%07o\0`
    Seven,
    /// `%06o \0`
    SpaceNul,
    /// `%6o\0 ` (leading spaces)
    LeadSpace,
    /// `%08o` (no terminator)
    Full,
    /// `\0%06o\0`... a leading NUL
    LeadNul,
    /// the signed-char sum
    Signed,
    /// unsigned sum + 1
    Wrong,
    /// all spaces
    Spaces,
    /// all NUL
    Empty,
    /// `%o\0` then garbage after the NUL
    AfterNul,
    /// base-256
    B256,
}

/// A header block under construction; the checksum is filled in last.
#[derive(Clone)]
pub struct Hb {
    pub b: [u8; BLOCK],
    pub cs: Cs,
}

fn put(dst: &mut [u8], s: &[u8]) {
    dst.fill(0);
    let n = s.len().min(dst.len());
    dst[..n].copy_from_slice(&s[..n]);
}

fn octal(v: u64, w: usize) -> Vec<u8> {
    let s = format!("{v:0w$o}");
    let b = s.as_bytes();
    b[b.len() - w..].to_vec()
}

impl Hb {
    /// Canonical fields for `magic` (V7: no uname/gname/devices).
    pub fn new(name: &[u8], t: u8, size: u64, magic: usize) -> Hb {
        let mut b = [0u8; BLOCK];
        put(&mut b[0..100], name);
        put(&mut b[100..108], if t == b'5' { b"0000755\0" } else { b"0000644\0" });
        put(&mut b[108..116], b"0001750\0");
        put(&mut b[116..124], b"0001750\0");
        let mut sz = if size < 1 << 33 { octal(size, 11) } else { Vec::new() };
        if sz.is_empty() {
            sz = vec![0x80; 1];
            sz.extend_from_slice(&[0, 0, 0]);
            sz.extend_from_slice(&size.to_be_bytes());
        } else {
            sz.push(0);
        }
        put(&mut b[124..136], &sz);
        put(&mut b[136..148], b"14524770400\0");
        b[156] = t;
        b[257..265].copy_from_slice(MAGICS[magic]);
        if magic != V7 {
            put(&mut b[265..297], b"user");
            put(&mut b[297..329], b"group");
            put(&mut b[329..337], b"0000000\0");
            put(&mut b[337..345], b"0000000\0");
        }
        Hb { b, cs: Cs::Canon }
    }

    pub fn link(mut self, l: &[u8]) -> Hb {
        put(&mut self.b[157..257], l);
        self
    }

    pub fn finish(&self) -> [u8; BLOCK] {
        let mut h = self.b;
        h[148..156].copy_from_slice(b"        ");
        let u: u64 = h.iter().map(|&c| u64::from(c)).sum();
        let s: i64 = h.iter().map(|&c| i64::from(c as i8)).sum();
        let f: Vec<u8> = match self.cs {
            Cs::Canon => format!("{u:06o}\0 ").into_bytes(),
            Cs::Seven => format!("{u:07o}\0").into_bytes(),
            Cs::SpaceNul => format!("{u:06o} \0").into_bytes(),
            Cs::LeadSpace => format!("{u:>6o}\0 ").into_bytes(),
            Cs::Full => format!("{u:08o}").into_bytes(),
            Cs::LeadNul => format!("\0{u:06o}\0").into_bytes(),
            Cs::Signed => format!("{:06o}\0 ", s.max(0)).into_bytes(),
            Cs::Wrong => format!("{:06o}\0 ", u + 1).into_bytes(),
            Cs::Spaces => b"        ".to_vec(),
            Cs::Empty => vec![0; 8],
            Cs::AfterNul => format!("{u:o}\0").into_bytes().into_iter().chain(*b"7777777").take(8).collect(),
            Cs::B256 => {
                let mut v = vec![0x80, 0, 0, 0, 0, 0];
                v.extend_from_slice(&(u as u16).to_be_bytes());
                v
            }
        };
        h[148..156].copy_from_slice(&f[..8]);
        h
    }
}

/// Mixed-radix digits of an index.
struct Mix(u64);

impl Mix {
    fn take(&mut self, n: usize) -> usize {
        let d = (self.0 % n as u64) as usize;
        self.0 /= n as u64;
        d
    }
}

fn member(out: &mut Vec<u8>, h: &Hb, data: &[u8]) {
    out.extend_from_slice(&h.finish());
    out.extend_from_slice(data);
    pad(out);
}

fn file(out: &mut Vec<u8>, name: &[u8], data: &[u8]) {
    member(out, &Hb::new(name, b'0', data.len() as u64, POSIX), data);
}

fn meta(out: &mut Vec<u8>, t: u8, data: &[u8], magic: usize) {
    let name: &[u8] = match t {
        b'g' => b"pax_global_header",
        b'L' | b'K' => b"././@LongLink",
        _ => b"PaxHeaders/m",
    };
    member(out, &Hb::new(name, t, data.len() as u64, magic), data);
}

fn end(out: &mut Vec<u8>) {
    out.resize(out.len() + 2 * BLOCK, 0);
}

/// A member whose data is itself a valid member header and data, so any
/// reader that walks into member data lists `SMUG`.
fn smuggled() -> Vec<u8> {
    let mut v = Vec::new();
    file(&mut v, b"SMUG", b"evil");
    v
}

// --------------------------------------------------------------- types

fn types(i: u64) -> Vec<u8> {
    let mut m = Mix(i);
    let t = m.take(256) as u8;
    let mg = m.take(MAGICS.len());
    let d = m.take(3);
    let slash = m.take(2) == 1;
    let link = m.take(2) == 1;
    let data = match d {
        0 => Vec::new(),
        1 => b"evil".to_vec(),
        _ => smuggled(),
    };
    let mut out = Vec::new();
    file(&mut out, b"pre", b"pre!");
    let mut h = Hb::new(if slash { b"m/" } else { b"m" }, t, data.len() as u64, mg);
    if link {
        h = h.link(b"pre");
    }
    member(&mut out, &h, &data);
    file(&mut out, b"post", b"post");
    end(&mut out);
    out
}

// --------------------------------------------------------------- numeric

/// (offset, width) of mode, uid, gid, size, mtime, devmajor, devminor.
const NUM_FIELDS: [(usize, usize); 7] = [(100, 8), (108, 8), (116, 8), (124, 12), (136, 12), (329, 8), (337, 8)];
pub const NUM_ENCODINGS: usize = 20;

const MODE_V: [u64; 16] = [
    0o644, 0, 0o755, 0o4755, 0o7777, 0o10644, 0o20644, 0o40755, 0o60644, 0o100644, 0o120777, 0o140644, 0o170000,
    0o777777, 0o7777777, 0o77777777,
];
const ID_V: [u64; 16] = [
    1000,
    0,
    1,
    0o7777777,
    0o10000000,
    0o77777777,
    1 << 24,
    (1 << 31) - 1,
    1 << 31,
    (1 << 32) - 1,
    1 << 32,
    (1 << 53) - 1,
    1 << 53,
    (1 << 53) + 1,
    (1 << 56) - 1,
    (1 << 63) - 1,
];
const SIZE_V: [u64; 16] =
    [4, 0, 1, 511, 512, 513, 1024, 1025, 0o7777777, 0o77777777777, 1 << 33, (1 << 53) + 1, (1 << 56) - 1, 1 << 62, (1 << 63) - 1, u64::MAX];
const TIME_V: [u64; 16] = [
    1_700_000_000,
    0,
    1,
    (1 << 31) - 1,
    1 << 31,
    (1 << 32) - 1,
    1 << 32,
    0o77777777777,
    1 << 33,
    253_402_300_799,
    253_402_300_800,
    (1 << 53) + 1,
    (1 << 56) - 1,
    1 << 62,
    (1 << 63) - 1,
    u64::MAX,
];
const DEV_V: [u64; 16] = [
    0,
    1,
    8,
    255,
    256,
    4095,
    4096,
    0o7777777,
    0o10000000,
    0o77777777,
    (1 << 31) - 1,
    1 << 31,
    (1 << 32) - 1,
    1 << 32,
    (1 << 53) + 1,
    u64::MAX,
];

/// Keep the last `w` bytes, or pad with NUL to `w`.
fn fit(mut s: Vec<u8>, w: usize) -> Vec<u8> {
    if s.len() > w {
        s.drain(..s.len() - w);
    }
    s.resize(w, 0);
    s
}

/// Encoding `e` of `v` in a `w`-byte numeric field.
pub fn encode(e: usize, v: u64, w: usize) -> Vec<u8> {
    let oct = format!("{v:o}").into_bytes();
    let zp = |n: usize| octal(v, n);
    let b256 = |lead: u8, x: u64| {
        let mut b = vec![0u8; w];
        b[0] = lead;
        let be = x.to_be_bytes();
        let k = (w - 1).min(8);
        b[w - k..].copy_from_slice(&be[8 - k..]);
        b
    };
    let cat = |parts: &[&[u8]]| parts.concat();
    match e {
        0 => fit(cat(&[&zp(w - 1), b"\0"]), w),
        1 => fit(oct.clone(), w),
        2 => fit(cat(&[format!("{v:>width$o}", width = w - 1).as_bytes(), b"\0"]), w),
        3 => fit(cat(&[&zp(w - 2), b" \0"]), w),
        4 => fit(cat(&[&zp(w - 1), b" "]), w),
        5 => zp(w),
        6 => fit(cat(&[&zp(w - 2), b"\x007"]), w),
        7 => {
            let mut s = cat(&[&oct, b" x"]);
            s.truncate(w);
            fit(s, w)
        }
        8 => cat(&[b"\0", &zp(w - 1)]),
        9 => vec![0; w],
        10 => vec![b' '; w],
        11 => b256(0x80, v),
        12 => {
            // two's complement of -v over w bytes
            let neg = (v as i128).wrapping_neg();
            let mut b = vec![0xffu8; w];
            let be = neg.to_be_bytes();
            let k = w.min(16);
            b[w - k..].copy_from_slice(&be[16 - k..]);
            b[0] = 0xff;
            b
        }
        13 => b256(0x81, v),
        14 => fit(cat(&[b"+", &zp(w - 2), b"\0"]), w),
        15 => fit(cat(&[b"-", &zp(w - 2), b"\0"]), w),
        16 => {
            let d = zp(w - 2);
            let h = d.len() / 2;
            fit(cat(&[&d[..h], b" ", &d[h..]]), w)
        }
        17 => {
            let mut d = zp(w - 1);
            *d.last_mut().unwrap() = b'8';
            fit(cat(&[&d, b"\0"]), w)
        }
        18 => fit(cat(&[b" \0", &zp(w - 3), b"\0"]), w),
        _ => fit(cat(&[b"\t", &oct, b"\0"]), w),
    }
}

fn numeric(i: u64) -> Vec<u8> {
    let mut m = Mix(i);
    let f = m.take(NUM_FIELDS.len());
    let e = m.take(NUM_ENCODINGS);
    let vi = m.take(16);
    let mg = [POSIX, GNU, OLDUSTAR, V7][m.take(4)];
    let ctx = m.take(3);
    let (off, w) = NUM_FIELDS[f];
    let v = [MODE_V, ID_V, ID_V, SIZE_V, TIME_V, DEV_V, DEV_V][f][vi];
    let mut out = Vec::new();
    file(&mut out, b"pre", b"pre!");
    let (t, link): (u8, &[u8]) = match (f, ctx) {
        (0, 1) => (b'5', b""),
        (0, 2) => (b'2', b"pre"),
        (5 | 6, 0) => (b'3', b""),
        (5 | 6, 1) => (b'4', b""),
        _ => (b'0', b""),
    };
    // data: the size field's value when it is small, else four bytes
    let data: Vec<u8> = if t != b'0' {
        Vec::new()
    } else if f == 3 && v <= 1100 {
        vec![b'd'; v as usize]
    } else {
        b"evil".to_vec()
    };
    let name: &[u8] = if t == b'5' { b"m/" } else { b"m" };
    let mut h = Hb::new(name, t, data.len() as u64, mg).link(link);
    h.b[off..off + w].copy_from_slice(&encode(e, v, w));
    // pax context for uid / gid / size / mtime: none, the same value, another value
    let key: Option<&[u8]> = match f {
        1 => Some(b"uid"),
        2 => Some(b"gid"),
        3 => Some(b"size"),
        4 => Some(b"mtime"),
        _ => None,
    };
    if let (Some(k), 1 | 2) = (key, ctx) {
        let val = if ctx == 1 { v.to_string() } else { data.len().to_string() };
        meta(&mut out, b'x', &pax_record(k, val.as_bytes()), if mg == GNU { GNU } else { POSIX });
    }
    member(&mut out, &h, &data);
    file(&mut out, b"post", b"post");
    end(&mut out);
    out
}

// --------------------------------------------------------------- checksum

fn checksum(i: u64) -> Vec<u8> {
    let mut m = Mix(i);
    let cs = [
        Cs::Canon,
        Cs::Seven,
        Cs::SpaceNul,
        Cs::LeadSpace,
        Cs::Full,
        Cs::LeadNul,
        Cs::Signed,
        Cs::Wrong,
        Cs::Spaces,
        Cs::Empty,
        Cs::AfterNul,
        Cs::B256,
    ][m.take(12)];
    let high = m.take(2) == 1;
    let mg = [POSIX, GNU, OLDUSTAR, V7][m.take(4)];
    let mut out = Vec::new();
    file(&mut out, b"pre", b"pre!");
    let mut h = Hb::new(if high { b"m\xc3\xa9" } else { b"m" }, b'0', 4, mg);
    if high && mg != V7 {
        put(&mut h.b[265..297], b"\xff\xfe\xfd");
    }
    h.cs = cs;
    member(&mut out, &h, b"evil");
    file(&mut out, b"post", b"post");
    end(&mut out);
    out
}

// --------------------------------------------------------------- strings

const NAMES: [&[u8]; 24] = [
    b"a",
    b"a/",
    b"a/b",
    b"a//",
    b"/a",
    b"//a",
    b"./a",
    b".",
    b"./",
    b"..",
    b"../a",
    b"a/..",
    b"a/../b",
    b"a/./b",
    b"",
    b"\xc3\xa9",
    b"\xff",
    b"a\\b",
    b"a\nb",
    b"BZh91AY",
    b"\x1f\x8b\x08",
    b"]\x00\x00\x80",
    b"nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnn",
    b"n\x00x",
];
const LINKS: [&[u8]; 9] = [
    b"",
    b"a",
    b"/a",
    b"../a",
    b"a/../b",
    b"\xff",
    b"a\nb",
    b"llllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllll",
    b"l\x00x",
];
const PREFIXES: [&[u8]; 7] = [b"", b"p", b"p/", b"/p", b"..", b"p\x00x", &[b'p'; 155]];

fn strings(i: u64) -> Vec<u8> {
    let mut m = Mix(i);
    let name = NAMES[m.take(NAMES.len())];
    let link = LINKS[m.take(LINKS.len())];
    let prefix = PREFIXES[m.take(PREFIXES.len())];
    let t = b"0125"[m.take(4)];
    let mg = [POSIX, GNU, V7][m.take(3)];
    let first = m.take(2) == 1;
    let mut out = Vec::new();
    if !first {
        file(&mut out, b"pre", b"pre!");
    }
    let data: &[u8] = if t == b'0' { b"data" } else { b"" };
    let mut h = Hb::new(b"", t, data.len() as u64, mg);
    h.b[0..100].fill(0);
    let n = name.len().min(100);
    h.b[..n].copy_from_slice(&name[..n]);
    let l = link.len().min(100);
    h.b[157..157 + l].copy_from_slice(&link[..l]);
    let p = prefix.len().min(155);
    h.b[345..345 + p].copy_from_slice(&prefix[..p]);
    member(&mut out, &h, data);
    file(&mut out, b"post", b"post");
    end(&mut out);
    out
}

// --------------------------------------------------------------- pax keys

const PAX_KEYS: [&[u8]; 40] = [
    b"path",
    b"linkpath",
    b"size",
    b"uid",
    b"gid",
    b"uname",
    b"gname",
    b"mtime",
    b"atime",
    b"ctime",
    b"comment",
    b"charset",
    b"hdrcharset",
    b"mode",
    b"dev",
    b"ino",
    b"nlink",
    b"devmajor",
    b"devminor",
    b"SCHILY.devmajor",
    b"SCHILY.devminor",
    b"SCHILY.dev",
    b"SCHILY.ino",
    b"SCHILY.nlink",
    b"SCHILY.filetype",
    b"SCHILY.realsize",
    b"SCHILY.xattr.user.k",
    b"SCHILY.acl.access",
    b"LIBARCHIVE.xattr.user.k",
    b"LIBARCHIVE.creationtime",
    b"RHT.security.selinux",
    b"GNU.sparse.name",
    b"GNU.sparse.major",
    b"GNU.sparse.realsize",
    b"GNU.sparse.map",
    b"GNU.volume.label",
    b"GNU.dumpdir",
    b"Path",
    b"foo",
    b"a.b",
];
const PAX_VALUES: [&[u8]; 32] = [
    b"0",
    b"4",
    b"1000",
    b"0644",
    b"4294967295",
    b"4294967296",
    b"9007199254740991",
    b"9007199254740993",
    b"9223372036854775807",
    b"9223372036854775808",
    b"18446744073709551616",
    b"-1",
    b"-0",
    b"+4",
    b"04",
    b" 4",
    b"4 ",
    b"4.0",
    b"4.5",
    b"1e3",
    b"0x4",
    b"4_0",
    b"\xef\xbc\x94",
    b"m2",
    b"m2/",
    b"/abs",
    b"../up",
    b"a/../b",
    b".",
    b"\xc3\xa9",
    b"\xff",
    b"a\x00b",
];

fn pax_keys(i: u64) -> Vec<u8> {
    let mut m = Mix(i);
    let k = PAX_KEYS[m.take(PAX_KEYS.len())];
    let v = PAX_VALUES[m.take(PAX_VALUES.len())];
    let t = b"052"[m.take(3)];
    let global = m.take(2) == 1;
    let mg = [POSIX, GNU][m.take(2)];
    let mut out = Vec::new();
    file(&mut out, b"pre", b"pre!");
    meta(&mut out, if global { b'g' } else { b'x' }, &pax_record(k, v), mg);
    let data: &[u8] = if t == b'0' { b"evil" } else { b"" };
    let h = Hb::new(if t == b'5' { b"m/" } else { b"m" }, t, data.len() as u64, mg).link(if t == b'2' {
        b"pre"
    } else {
        b""
    });
    member(&mut out, &h, data);
    file(&mut out, b"post", b"post");
    end(&mut out);
    out
}

// --------------------------------------------------------------- pax syntax

/// Record forms for `key=value`, as raw extension data.
fn pax_form(f: usize, k: &[u8], v: &[u8]) -> Vec<u8> {
    let r = pax_record(k, v);
    let n = r.iter().position(|&c| c == b' ').unwrap();
    let len: usize = std::str::from_utf8(&r[..n]).unwrap().parse().unwrap();
    let body = &r[n + 1..];
    let with_len = |l: String, sep: &[u8], body: &[u8]| [l.as_bytes(), sep, body].concat();
    match f {
        0 => r.clone(),
        1 => with_len(format!("0{len}"), b" ", body),
        2 => with_len(format!("{}", len + 1), b" ", body),
        3 => with_len(format!("{}", len - 1), b" ", body),
        4 => [b" ", &r[..]].concat(),
        5 => with_len(format!("{}", len + 1), b"  ", body),
        6 => with_len(format!("{len}"), b"\t", body),
        7 => with_len(format!("{}", len - 1), b"", body),
        8 => {
            let mut x = r.clone();
            let e = x.iter().position(|&c| c == b'=').unwrap();
            x[e] = b':';
            x
        }
        9 => {
            let mut x = r.clone();
            *x.last_mut().unwrap() = b' ';
            x
        }
        10 => [&r[..], &pax_record(b"comment", b"c")[..]].concat(),
        11 => [&r[..], &r[..]].concat(),
        12 => [&r[..], b"\0\0\0\0"].concat(),
        13 => [&r[..], b"junk"].concat(),
        14 => [&r[..], &pax_record(b"comment", b"c")[..5]].concat(),
        15 => Vec::new(),
        16 => {
            let mut x = r.clone();
            x.resize(512, 0);
            x
        }
        17 => with_len(format!("+{len}"), b" ", body),
        18 => pax_record(&[k, b"\0x"].concat(), v),
        19 => pax_record(b"", v),
        20 => pax_record(&[b"\xff", k].concat(), v),
        21 => pax_record(k, &[v, b"\n"].concat()),
        22 => pax_record(k, b""),
        23 => pax_record(k, &[v, b"\r"].concat()),
        24 => {
            let mut x = with_len(format!("{}", len + 1), b" ", body);
            let l = x.len();
            x.insert(l - 1, b'\r');
            x
        }
        25 => [&pax_record(b"comment", b"c")[..], &r[..]].concat(),
        26 => pax_record(&[k, b" "].concat(), v),
        27 => pax_record(&[b" ", k].concat(), v),
        28 => [&r[..], &pax_record(k, b"other")[..]].concat(),
        29 => with_len(format!("{len:0>20}"), b" ", body),
        30 => with_len("99999999999999999999999".into(), b" ", body),
        _ => [&pax_record(b"atime", b"1")[..], &r[..], &pax_record(b"ctime", b"1")[..]].concat(),
    }
}
pub const PAX_FORMS: usize = 32;

fn pax_syntax(i: u64) -> Vec<u8> {
    let mut m = Mix(i);
    let f = m.take(PAX_FORMS);
    let (k, v): (&[u8], &[u8]) = [(&b"path"[..], &b"m2"[..]), (b"size", b"4"), (b"comment", b"hello")][m.take(3)];
    let global = m.take(2) == 1;
    let mg = [POSIX, GNU][m.take(2)];
    let mut out = Vec::new();
    file(&mut out, b"pre", b"pre!");
    meta(&mut out, if global { b'g' } else { b'x' }, &pax_form(f, k, v), mg);
    member(&mut out, &Hb::new(b"m", b'0', 4, mg), b"evil");
    file(&mut out, b"post", b"post");
    end(&mut out);
    out
}

// --------------------------------------------------------------- chains

/// Extension headers a chain is built from.
const LETTERS: usize = 13;

fn letter(out: &mut Vec<u8>, l: usize) {
    match l {
        0 => meta(out, b'x', &pax_record(b"path", b"xpath"), POSIX),
        1 => meta(out, b'x', &pax_record(b"size", b"4"), POSIX),
        2 => meta(out, b'x', &pax_record(b"linkpath", b"xlink"), POSIX),
        3 => meta(out, b'x', &pax_record(b"comment", b"c"), POSIX),
        4 => meta(out, b'x', b"", POSIX),
        5 => meta(out, b'g', &pax_record(b"comment", b"c"), POSIX),
        6 => meta(out, b'g', &pax_record(b"path", b"gpath"), POSIX),
        7 => meta(out, b'L', b"lname\0", GNU),
        8 => meta(out, b'L', b"lname", GNU),
        9 => meta(out, b'K', b"klink\0", GNU),
        10 => meta(out, b'x', &pax_record(b"path", b"xpath"), V7),
        11 => meta(out, b'x', &pax_record(b"path", b"xpath"), GNU),
        _ => meta(out, b'X', &pax_record(b"path", b"Xpath"), POSIX),
    }
}

/// Number of chains of length 0..=3.
const CHAINS: usize = 1 + LETTERS + LETTERS * LETTERS + LETTERS * LETTERS * LETTERS;

fn chains(i: u64) -> Vec<u8> {
    let mut m = Mix(i);
    let mut c = m.take(CHAINS);
    let kind = m.take(5);
    let tail = m.take(2) == 1;
    let mut out = Vec::new();
    file(&mut out, b"pre", b"pre!");
    let len = if c == 0 {
        0
    } else if c <= LETTERS {
        c -= 1;
        1
    } else if c <= LETTERS + LETTERS * LETTERS {
        c -= 1 + LETTERS;
        2
    } else {
        c -= 1 + LETTERS + LETTERS * LETTERS;
        3
    };
    for _ in 0..len {
        letter(&mut out, c % LETTERS);
        c /= LETTERS;
    }
    match kind {
        0 => member(&mut out, &Hb::new(b"m", b'0', 4, POSIX), b"evil"),
        1 => member(&mut out, &Hb::new(b"m/", b'5', 0, POSIX), b""),
        2 => member(&mut out, &Hb::new(b"m", b'2', 0, POSIX).link(b"pre"), b""),
        3 => member(&mut out, &Hb::new(b"m", b'1', 0, POSIX).link(b"pre"), b""),
        _ => {}
    }
    if tail {
        file(&mut out, b"post", b"post");
    }
    end(&mut out);
    out
}

// --------------------------------------------------------------- ends

const END_FORMS: usize = 26;

fn end_form(out: &mut Vec<u8>, e: usize) {
    let zero = |o: &mut Vec<u8>, n: usize| o.resize(o.len() + n * BLOCK, 0);
    let hdr = |o: &mut Vec<u8>| file(o, b"LATE", b"late");
    let junk = |o: &mut Vec<u8>| o.extend_from_slice(&[b'J'; BLOCK]);
    match e {
        0 => {}
        1 => zero(out, 1),
        2 => zero(out, 2),
        3 => zero(out, 3),
        4 => {
            zero(out, 2);
            hdr(out);
        }
        5 => {
            zero(out, 2);
            junk(out);
        }
        6 => {
            zero(out, 2);
            out.extend_from_slice(&[b'J'; 100]);
        }
        7 => {
            zero(out, 2);
            out.extend_from_slice(&[0; 100]);
        }
        8 => {
            zero(out, 1);
            hdr(out);
            zero(out, 2);
        }
        9 => {
            zero(out, 1);
            junk(out);
        }
        10 => {
            zero(out, 1);
            out.extend_from_slice(&[0; 100]);
        }
        11 => out.extend_from_slice(&[b'J'; 100]),
        12 => out.extend_from_slice(&[0; 100]),
        13 => {
            zero(out, 2);
            let n = out.len().div_ceil(10240) * 10240;
            out.resize(n, 0);
        }
        14 => {
            zero(out, 2);
            let mut h = Hb::new(b"BAD", b'0', 0, POSIX);
            h.cs = Cs::Wrong;
            out.extend_from_slice(&h.finish());
        }
        15 => {
            zero(out, 3);
            hdr(out);
        }
        16 => {
            zero(out, 1);
            out.extend_from_slice(&[b'0'; BLOCK]);
            zero(out, 1);
        }
        17 => {
            junk(out);
            zero(out, 2);
        }
        18 => {
            hdr(out);
        }
        19 => {
            zero(out, 2);
            out.extend_from_slice(&[0; 511]);
        }
        20 => {
            zero(out, 2);
            junk(out);
            hdr(out);
        }
        21 => {
            zero(out, 1);
            let mut h = Hb::new(b"BAD", b'0', 0, POSIX);
            h.cs = Cs::Wrong;
            out.extend_from_slice(&h.finish());
        }
        22 => {
            out.extend_from_slice(&[0; 1023]);
        }
        23 => {
            zero(out, 2);
            meta(out, b'x', &pax_record(b"path", b"late"), POSIX);
        }
        24 => {
            zero(out, 2);
            meta(out, b'L', b"late\0", GNU);
            zero(out, 2);
        }
        _ => {
            zero(out, 2);
            let mut g = Vec::new();
            meta(&mut g, b'g', &pax_record(b"comment", b"c"), POSIX);
            out.extend_from_slice(&g);
        }
    }
}

fn ends(i: u64) -> Vec<u8> {
    let mut m = Mix(i);
    let last = m.take(6);
    let e = m.take(END_FORMS);
    let two = m.take(2) == 1;
    let mut out = Vec::new();
    if two {
        file(&mut out, b"pre", b"pre!");
    }
    match last {
        0 => file(&mut out, b"m", b"evil"),
        1 => file(&mut out, b"m", b""),
        2 => member(&mut out, &Hb::new(b"m/", b'5', 0, POSIX), b""),
        3 => member(&mut out, &Hb::new(b"m", b'2', 0, POSIX).link(b"pre"), b""),
        4 => file(&mut out, b"m", &[b'd'; 512]),
        _ => {
            // data whose padding is not zero
            out.extend_from_slice(&Hb::new(b"m", b'0', 5, POSIX).finish());
            let mut d = vec![b'P'; BLOCK];
            d[..5].copy_from_slice(b"evil!");
            out.extend_from_slice(&d);
        }
    }
    end_form(&mut out, e);
    out
}

// --------------------------------------------------------------- records

fn records(i: u64) -> Vec<u8> {
    let mut m = Mix(i);
    let blocks = 1 + m.take(24);
    let minus = m.take(2);
    let e = m.take(4);
    let mut out = Vec::new();
    // one file whose data takes `blocks` blocks (less `minus` bytes)
    let n = blocks * BLOCK - minus;
    file(&mut out, b"m", &vec![b'd'; n]);
    match e {
        0 => end(&mut out),
        1 => out.resize(out.len() + BLOCK, 0),
        2 => {}
        _ => {
            end(&mut out);
            out.resize(out.len().div_ceil(10240) * 10240, 0);
        }
    }
    out
}

// --------------------------------------------------------------- the union

pub struct Space {
    pub name: &'static str,
    pub count: u64,
    pub make: fn(u64) -> Vec<u8>,
}

pub const SPACES: [Space; 9] = [
    Space { name: "types", count: 256 * 8 * 3 * 2 * 2, make: types },
    Space { name: "numeric", count: 7 * NUM_ENCODINGS as u64 * 16 * 4 * 3, make: numeric },
    Space { name: "checksum", count: 12 * 2 * 4, make: checksum },
    Space { name: "strings", count: 24 * 9 * 7 * 4 * 3 * 2, make: strings },
    Space { name: "pax-keys", count: 40 * 32 * 3 * 2 * 2, make: pax_keys },
    Space { name: "pax-syntax", count: PAX_FORMS as u64 * 3 * 2 * 2, make: pax_syntax },
    Space { name: "chains", count: CHAINS as u64 * 5 * 2, make: chains },
    Space { name: "ends", count: 6 * END_FORMS as u64 * 2, make: ends },
    Space { name: "records", count: 24 * 2 * 4, make: records },
];

/// |B|
pub fn count() -> u64 {
    SPACES.iter().map(|s| s.count).sum()
}

/// Archive `i` of B (spaces in table order) and the space it belongs to.
pub fn generate(mut i: u64) -> (&'static str, Vec<u8>) {
    for s in &SPACES {
        if i < s.count {
            return (s.name, (s.make)(i));
        }
        i -= s.count;
    }
    panic!("index past |B|");
}
