//! Grammar-aware tar archive generator for the differential soundness gate.
//!
//! Two sets, both deterministic:
//! - `exhaustive(i)` for i < EXHAUSTIVE: every combination of six knobs
//!   (typeflag x extension x declared size x field encoding x magic x end),
//!   one interesting member between two plain files. Bounded-exhaustive over
//!   these equivalence classes.
//! - `random(seed)`: 1-4 random members with low-probability corner cases
//!   on every header field, pax/GNU extensions, globals, links, and a final
//!   byte-mutation pass.
//! Member data is often a complete tar header ("smuggled" member), so that
//! any disagreement about where data ends shows up as a different listing.

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    /// true with probability `per_mille`/1000
    pub fn p(&mut self, per_mille: u64) -> bool {
        self.below(1000) < per_mille
    }
    pub fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Num {
    Canon,
    LeadSpace,
    SpaceNul,
    Full,
    B256,
    Empty,
    AfterNul,
    LeadNul,
    Plus,
    HighBit,
    Neg256,
}
const NUMS_ODD: &[Num] = &[
    Num::LeadSpace,
    Num::SpaceNul,
    Num::Full,
    Num::B256,
    Num::Empty,
    Num::AfterNul,
    Num::LeadNul,
    Num::Plus,
    Num::HighBit,
    Num::Neg256,
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Csum {
    Canon,
    SpaceNul,
    Seven,
    LeadSpace,
    Signed,
    Wrong,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Magic {
    Posix,
    Gnu,
    V7,
    Weird,
    OldUstar,
}

#[derive(Clone, Debug)]
pub struct H {
    pub name: Vec<u8>,
    pub mode: u64,
    pub uid: u64,
    pub gid: u64,
    pub size: u64,
    pub mtime: u64,
    pub enc: [Num; 7], // mode uid gid size mtime devmajor devminor
    pub typeflag: u8,
    pub linkname: Vec<u8>,
    pub magic: Magic,
    pub uname: Vec<u8>,
    pub gname: Vec<u8>,
    pub prefix: Vec<u8>,
    pub csum: Csum,
    /// (offset, byte) pokes applied before the checksum
    pub pokes: Vec<(usize, u8)>,
    pub dev: (u64, u64),
    /// GNU tar --format=v7 fills the device fields
    pub v7_dev: bool,
    /// node-tar writes atime/ctime after a short prefix
    pub node_times: bool,
}

impl H {
    pub fn new(name: &[u8], typeflag: u8, size: u64, magic: Magic) -> H {
        H {
            name: name.to_vec(),
            mode: if typeflag == b'5' { 0o755 } else { 0o644 },
            uid: 1000,
            gid: 1000,
            size,
            mtime: 1_700_000_000,
            enc: [Num::Canon; 7],
            typeflag,
            linkname: Vec::new(),
            magic,
            uname: b"user".to_vec(),
            gname: b"group".to_vec(),
            prefix: Vec::new(),
            csum: Csum::Canon,
            pokes: Vec::new(),
            dev: (0, 0),
            v7_dev: false,
            node_times: false,
        }
    }

    pub fn render(&self) -> [u8; 512] {
        let mut h = [0u8; 512];
        put(&mut h[0..100], &self.name);
        num(&mut h[100..108], self.mode, self.enc[0]);
        num(&mut h[108..116], self.uid, self.enc[1]);
        num(&mut h[116..124], self.gid, self.enc[2]);
        num(&mut h[124..136], self.size, self.enc[3]);
        num(&mut h[136..148], self.mtime, self.enc[4]);
        h[156] = self.typeflag;
        put(&mut h[157..257], &self.linkname);
        match self.magic {
            Magic::Posix => h[257..265].copy_from_slice(b"ustar\x0000"),
            Magic::Gnu => h[257..265].copy_from_slice(b"ustar  \x00"),
            Magic::V7 => {}
            Magic::Weird => h[257..265].copy_from_slice(b"ustar\x00  "),
            Magic::OldUstar => h[257..265].copy_from_slice(b"ustar\x00\x00\x00"),
        }
        if self.magic == Magic::V7 && self.v7_dev {
            h[329..345].copy_from_slice(b"0000000\x000000000\x00");
        }
        if self.magic != Magic::V7 {
            put(&mut h[265..297], &self.uname);
            put(&mut h[297..329], &self.gname);
            if self.magic != Magic::Gnu || self.enc[5] != Num::Empty {
                num(&mut h[329..337], self.dev.0, self.enc[5]);
            }
            if self.magic != Magic::Gnu || self.enc[6] != Num::Empty {
                num(&mut h[337..345], self.dev.1, self.enc[6]);
            }
            if self.magic == Magic::Posix {
                put(&mut h[345..500], &self.prefix);
                if self.node_times && self.prefix.len() <= 130 {
                    h[476..488].copy_from_slice(b"14000000000 ");
                    h[488..500].copy_from_slice(b"14000000001 ");
                }
            }
        }
        for &(o, b) in &self.pokes {
            h[o] = b;
        }
        h[148..156].copy_from_slice(b"        ");
        let u: u64 = h.iter().map(|&c| u64::from(c)).sum();
        let s: i64 = h.iter().map(|&c| i64::from(c as i8)).sum();
        let c = &mut h[148..156];
        match self.csum {
            Csum::Canon => c.copy_from_slice(format!("{u:06o}\0 ").as_bytes()),
            Csum::SpaceNul => c.copy_from_slice(format!("{u:06o} \0").as_bytes()),
            Csum::Seven => c.copy_from_slice(format!("{u:07o}\0").as_bytes()),
            Csum::LeadSpace => c.copy_from_slice(format!("{u:>6o}\0 ").as_bytes()),
            Csum::Signed => c.copy_from_slice(format!("{:06o}\0 ", s.max(0)).as_bytes()),
            Csum::Wrong => c.copy_from_slice(format!("{:06o}\0 ", u + 1).as_bytes()),
        }
        h
    }
}

fn put(dst: &mut [u8], s: &[u8]) {
    let n = s.len().min(dst.len());
    dst[..n].copy_from_slice(&s[..n]);
}

fn num(f: &mut [u8], v: u64, e: Num) {
    let w = f.len();
    let fits = |digits: usize| v < 8u64.saturating_pow(digits as u32);
    let s: Vec<u8> = match e {
        Num::Canon if fits(w - 1) => format!("{v:0width$o}\0", width = w - 1).into_bytes(),
        Num::Canon | Num::B256 => {
            let mut b = vec![0u8; w];
            b[0] = 0x80;
            let be = v.to_be_bytes();
            let k = (w - 1).min(8);
            b[w - k..].copy_from_slice(&be[8 - k..]);
            b
        }
        Num::LeadSpace => format!("{v:>width$o}\0", width = w - 1).into_bytes(),
        Num::SpaceNul => format!("{v:0width$o} \0", width = w - 2).into_bytes(),
        Num::Full => format!("{v:0width$o}", width = w).into_bytes(),
        Num::Empty => vec![0u8; w],
        Num::AfterNul => format!("{v:0width$o}\x007", width = w - 2).into_bytes(),
        Num::LeadNul => format!("\0{v:0width$o}", width = w - 1).into_bytes(),
        Num::Plus => format!("+{v:0width$o}", width = w - 2).into_bytes().into_iter().chain([0]).collect(),
        Num::HighBit => {
            let mut b = vec![0u8; w];
            b[0] = 0x81;
            b[w - 1] = v as u8;
            b
        }
        Num::Neg256 => vec![0xffu8; w],
    };
    let n = s.len().min(w);
    f[..n].copy_from_slice(&s[s.len() - n..]);
}

pub fn pad(v: &mut Vec<u8>) {
    v.resize(v.len().div_ceil(512) * 512, 0);
}

pub fn pax_record(k: &[u8], v: &[u8]) -> Vec<u8> {
    let body_len = k.len() + v.len() + 3; // ' ' '=' '\n'
    let mut n = body_len + 1;
    while n != n.to_string().len() + body_len {
        n = n.to_string().len() + body_len;
    }
    let mut r = n.to_string().into_bytes();
    r.push(b' ');
    r.extend_from_slice(k);
    r.push(b'=');
    r.extend_from_slice(v);
    r.push(b'\n');
    r
}

/// A plain file member: header + data.
pub fn plain(out: &mut Vec<u8>, name: &[u8], data: &[u8], magic: Magic) {
    out.extend_from_slice(&H::new(name, b'0', data.len() as u64, magic).render());
    out.extend_from_slice(data);
    pad(out);
}

/// Data that is itself a valid member header (+4 data bytes), so that any
/// reader that parses member data as headers lists "SMUG<i>".
pub fn smuggle(i: u64, magic: Magic) -> Vec<u8> {
    let mut v = Vec::new();
    plain(&mut v, format!("SMUG{i}").as_bytes(), b"evil", magic);
    v
}

fn meta(out: &mut Vec<u8>, typeflag: u8, name: &[u8], data: &[u8], magic: Magic) {
    let mut h = H::new(name, typeflag, data.len() as u64, magic);
    h.mode = 0o644;
    out.extend_from_slice(&h.render());
    out.extend_from_slice(data);
    pad(out);
}

fn end(out: &mut Vec<u8>, extra_zero_blocks: usize) {
    out.resize(out.len() + 1024 + 512 * extra_zero_blocks, 0);
}

// ---------------------------------------------------------------- exhaustive

const TYPES: &[u8] = b"0\x001234567";
const EXT: usize = 9;
const SIZES: usize = 3;
const ENCS: usize = 5;
const MAGICS: &[Magic] = &[Magic::Posix, Magic::Gnu, Magic::V7];
const ENDS: usize = 3;
pub const EXHAUSTIVE: u64 = (TYPES.len() * EXT * SIZES * ENCS * MAGICS.len() * ENDS) as u64;

pub fn exhaustive(i: u64) -> Vec<u8> {
    let mut k = i;
    let mut take = |n: usize| {
        let d = (k % n as u64) as usize;
        k /= n as u64;
        d
    };
    let t = TYPES[take(TYPES.len())];
    let ext = take(EXT);
    let sz = take(SIZES);
    let enc = take(ENCS);
    let mg = MAGICS[take(MAGICS.len())];
    let en = take(ENDS);

    let mut out = Vec::new();
    plain(&mut out, b"pre", b"pre!", Magic::Posix);
    let data = smuggle(i, Magic::Posix);
    let declared = match sz {
        0 => 0,
        1 => data.len() as u64,
        _ => data.len() as u64 + 512,
    };
    let short = format!("m{i}").into_bytes();
    let long = format!("{}/m{i}", "d".repeat(110)).into_bytes();
    let mut h = H::new(&short, t, declared, mg);
    if t == b'1' || t == b'2' {
        h.linkname = b"pre".to_vec();
    }
    if t == b'5' {
        h.name.push(b'/');
    }
    let pm = if mg == Magic::V7 { Magic::Posix } else { mg };
    match ext {
        0 => {}
        1 => meta(&mut out, b'x', b"PaxHeader/m", &pax_record(b"path", &long), pm),
        2 => meta(&mut out, b'x', b"PaxHeader/m", &pax_record(b"size", declared.to_string().as_bytes()), pm),
        3 => meta(&mut out, b'x', b"PaxHeader/m", &pax_record(b"size", (data.len() as u64 / 2).to_string().as_bytes()), pm),
        4 => {
            let mut n = long.clone();
            n.push(0);
            meta(&mut out, b'L', b"././@LongLink", &n, Magic::Gnu);
        }
        5 => {
            let mut n = format!("{}/target", "t".repeat(110)).into_bytes();
            n.push(0);
            meta(&mut out, b'K', b"././@LongLink", &n, Magic::Gnu);
        }
        6 => {
            meta(&mut out, b'x', b"PaxHeader/m", &pax_record(b"size", declared.to_string().as_bytes()), pm);
            let mut n = long.clone();
            n.push(0);
            meta(&mut out, b'L', b"././@LongLink", &n, Magic::Gnu);
        }
        7 => meta(&mut out, b'g', b"pax_global_header", &pax_record(b"comment", b"0123456789abcdef"), Magic::Posix),
        _ => meta(&mut out, b'g', b"pax_global_header", &pax_record(b"path", b"GLOBALNAME"), Magic::Posix),
    }
    match enc {
        0 => {}
        1 => h.enc[3] = Num::LeadSpace,
        2 => {
            h.uname = b"\xc3\xa9\xc3\xa9\xff\xfe".to_vec();
            h.csum = Csum::Signed;
        }
        3 => h.enc[3] = Num::LeadNul,
        _ => h.enc[3] = Num::B256,
    }
    out.extend_from_slice(&h.render());
    out.extend_from_slice(&data);
    pad(&mut out);
    plain(&mut out, b"post", b"post", Magic::Posix);
    match en {
        0 => end(&mut out, 0),
        1 => {
            out.resize(out.len() + 512, 0);
            plain(&mut out, b"AFTER", b"late", Magic::Posix);
            end(&mut out, 0);
        }
        _ => {}
    }
    out
}

// -------------------------------------------------------------------- random
//
// Two kinds of knobs. Benign knobs vary the encoding inside tarsync's
// canonical subset and are applied freely, so many accepted archives are
// structurally rich. Corner knobs each break one rule; an archive gets 0, 1
// or 2 of them. An accepted archive on which the oracles disagree is a
// soundness bug; that is what this set is built to find.

#[derive(Clone, Copy, PartialEq, Debug)]
enum Corner {
    OddNumeric,
    Checksum,
    UnsupportedType,
    SizeOnNonFile,
    DeclaredSize,
    LinkOnNonLink,
    EmptyLink,
    Magic,
    Reserved,
    StringGarbage,
    ModeBits,
    NonUtf8,
    TrailingSlash,
    DotDot,
    Absolute,
    EmptyName,
    PaxSyntax,
    PaxDup,
    PaxEmpty,
    PaxBadValue,
    PaxUnsupported,
    PaxSizeMismatch,
    PaxNewline,
    MetaMixed,
    MetaRepeated,
    MetaDangling,
    LongNameFormat,
    GlobalInsideMeta,
    GlobalOverride,
    LoneZero,
    NoEnd,
    AfterEnd,
    Partial,
    Truncated,
    Mutate,
    Duplicate,
    HardlinkMissing,
    ThroughSymlink,
    Backslash,
}

const ENTRY_CORNERS: &[Corner] = &[
    Corner::OddNumeric,
    Corner::Checksum,
    Corner::UnsupportedType,
    Corner::SizeOnNonFile,
    Corner::DeclaredSize,
    Corner::LinkOnNonLink,
    Corner::EmptyLink,
    Corner::Magic,
    Corner::Reserved,
    Corner::StringGarbage,
    Corner::ModeBits,
    Corner::NonUtf8,
    Corner::TrailingSlash,
    Corner::DotDot,
    Corner::Absolute,
    Corner::EmptyName,
    Corner::PaxSyntax,
    Corner::PaxDup,
    Corner::PaxEmpty,
    Corner::PaxBadValue,
    Corner::PaxUnsupported,
    Corner::PaxSizeMismatch,
    Corner::PaxNewline,
    Corner::MetaMixed,
    Corner::MetaRepeated,
    Corner::MetaDangling,
    Corner::LongNameFormat,
    Corner::GlobalInsideMeta,
    Corner::GlobalOverride,
    Corner::Duplicate,
    Corner::HardlinkMissing,
    Corner::ThroughSymlink,
    Corner::Backslash,
];
const ARCHIVE_CORNERS: &[Corner] =
    &[Corner::LoneZero, Corner::NoEnd, Corner::AfterEnd, Corner::Partial, Corner::Truncated, Corner::Mutate];

struct Ctx {
    files: Vec<Vec<u8>>,
    dirs: Vec<Vec<u8>>,
    symlinks: Vec<Vec<u8>>,
    names: Vec<Vec<u8>>,
    headers: Vec<usize>,
}

fn benign_num(r: &mut Rng, field: usize) -> Num {
    // field: 0 mode 1 uid 2 gid 3 size 4 mtime 5 devmajor 6 devminor
    match r.below(20) {
        0 => Num::LeadSpace,
        1 => Num::SpaceNul,
        2 => Num::Full,
        3 if (1..=4).contains(&field) => Num::B256,
        4 if field >= 5 => Num::Empty,
        _ => Num::Canon,
    }
}

fn benign_name(r: &mut Rng, i: u64) -> Vec<u8> {
    let base = format!("f{i}");
    match r.below(26) {
        20 => format!("e\u{301}-nfd/{base}").into(),
        21 => format!("tab\there/{base}").into(),
        22 => format!("{}/{base}", "p".repeat(131 + r.below(24) as usize)).into(),
        23 => format!("{base}{}", "x".repeat(100 - base.len())).into(),
        24 => format!("dir{}/sub dir/{base}", r.below(2)).into(),
        25 => format!("{}/{base}", "q".repeat(155)).into(),
        0..=8 => base.into(),
        9..=11 => format!("dir{}/{base}", r.below(3)).into(),
        12 => format!("./{base}").into(),
        13 => format!("a//{base}").into(),
        14 => format!("caf\u{e9}/\u{d55c}\u{ae00}-{base}").into(),
        15 => format!("sp ace/{base}.txt").into(),
        16..=18 => format!("{}/{base}", "long".repeat(r.below(40) as usize + 20)).into(),
        _ => format!("{}{base}", "n".repeat(95 - base.len().min(95))).into(),
    }
}

fn entry(r: &mut Rng, out: &mut Vec<u8>, i: u64, magic: Magic, corner: Option<Corner>, ctx: &mut Ctx) {
    use Corner as C;
    let c = |k: Corner| corner == Some(k);
    // kind
    let mut t = match r.below(100) {
        0..=54 => b'0',
        55..=57 => 0,
        58..=72 => b'5',
        73..=81 => b'2',
        82..=89 => b'1',
        90..=92 => b'3',
        93..=95 => b'4',
        _ => b'6',
    };
    if t == b'1' && ctx.files.is_empty() {
        t = b'0';
    }
    if c(C::UnsupportedType) {
        t = r.pick(b"7SDVAZMNIX");
    }
    if c(C::LinkOnNonLink) && (t == b'1' || t == b'2') {
        t = b'0';
    }
    if c(C::EmptyLink) && t != b'1' && t != b'2' {
        t = b'2';
    }
    let is_file = t == b'0' || t == 0 || !b"123456".contains(&t);
    // path
    let mut path = benign_name(r, i);
    if t == b'5' && r.p(600) {
        path.push(b'/');
    }
    if c(C::NonUtf8) {
        path.splice(0..0, b"bad\xff-".iter().copied());
    }
    if c(C::TrailingSlash) && t != b'5' {
        path.push(b'/');
    }
    if c(C::DotDot) {
        path.splice(0..0, b"../".iter().copied());
    }
    if c(C::Absolute) {
        path.splice(0..0, b"/abs/".iter().copied());
    }
    if c(C::Backslash) {
        path.splice(0..0, b"win\\".iter().copied());
    }
    if c(C::Duplicate) {
        if let Some(n) = ctx.names.last() {
            path = n.clone();
            if t == b'5' && !path.ends_with(b"/") {
                t = b'0';
            }
        }
    }
    if c(C::ThroughSymlink) {
        if let Some(s) = ctx.symlinks.last() {
            path = s.clone();
            path.extend_from_slice(format!("/x{i}").as_bytes());
        } else {
            // make one first
            let mut h = H::new(format!("ln{i}").as_bytes(), b'2', 0, magic);
            h.linkname = b"dir0".to_vec();
            out.extend_from_slice(&h.render());
            path = format!("ln{i}/x").into_bytes();
        }
    }
    if c(C::EmptyName) {
        path.clear();
    }
    // link target
    let mut link: Vec<u8> = Vec::new();
    if t == b'1' {
        link = ctx.files[r.below(ctx.files.len() as u64) as usize].clone();
    } else if t == b'2' {
        link = match r.below(6) {
            0 => b"../up/target".to_vec(),
            1 => format!("{}/target", "t".repeat(110)).into_bytes(),
            2 => b"/etc/absolute-symlink-target".to_vec(),
            _ => b"pre".to_vec(),
        };
    }
    if c(C::HardlinkMissing) {
        t = b'1';
        link = b"missing-target".to_vec();
    }
    if c(C::LinkOnNonLink) {
        link = b"pre".to_vec();
    }
    if c(C::EmptyLink) {
        link.clear();
    }
    // data
    let body = if is_file || c(C::SizeOnNonFile) {
        match r.below(10) {
            0..=4 => smuggle(i, magic),
            5 => Vec::new(),
            6 => {
                let mut v = smuggle(i, magic);
                v.extend_from_slice(&smuggle(i + 7000, magic));
                v
            }
            7 if r.p(400) => vec![0u8; 512 * (1 + r.below(3) as usize)],
            7 if r.p(500) => {
                let mut v = vec![0u8; 1024];
                v.extend_from_slice(&smuggle(i + 8000, magic));
                v
            }
            _ => (0..r.below(1500) as usize).map(|k| b'a' + ((k as u64 + i) % 26) as u8).collect(),
        }
    } else {
        Vec::new()
    };
    let mut declared = body.len() as u64;
    if c(C::DeclaredSize) {
        declared = if body.is_empty() || r.p(500) { body.len() as u64 + r.pick(&[1u64, 512]) } else { 0 };
    }
    let mut h = H::new(&path, t, declared, magic);
    h.linkname = link.clone();
    if t == b'3' || t == b'4' {
        h.dev = r.pick(&[(1u64, 3u64), (8, 0), (259, 65535), (0o7777777, 1)]);
    }
    for f in 0..7 {
        if r.p(250) {
            h.enc[f] = benign_num(r, f);
        }
    }
    if magic == Magic::Gnu && r.p(500) {
        h.enc[5] = Num::Empty;
        h.enc[6] = Num::Empty;
    }
    if r.p(40) {
        h.enc[4] = Num::Empty;
    }
    if r.p(30) {
        h.enc[1] = Num::Empty;
        h.enc[2] = Num::Empty;
    }
    h.v7_dev = r.p(300);
    h.node_times = r.p(150);
    if r.p(150) {
        h.uid = r.pick(&[0u64, 65534, 3_000_000_000]);
    }
    if r.p(100) {
        h.mtime = r.pick(&[0u64, 8_589_934_591, 9_000_000_000]);
    }
    if r.p(120) {
        h.uname = r.pick(&[b"\xc3\xa9t\xc3\xa9".as_slice(), b"\xfe\xff\x80", b""]).to_vec();
    }
    h.csum = match r.below(12) {
        0 => Csum::SpaceNul,
        1 => Csum::Seven,
        2 => Csum::LeadSpace,
        _ => Csum::Canon,
    };
    if r.p(100) {
        h.mode |= match t {
            b'0' | 0 | b'1' => 0o100000,
            b'5' => 0o040000,
            b'2' => 0o120000,
            b'3' => 0o020000,
            b'4' => 0o060000,
            b'6' => 0o010000,
            _ => 0,
        };
    }
    if r.p(80) {
        h.mode = r.pick(&[0o4755u64, 0o2755, 0o1777, 0o0, 0o7777]);
    }
    if c(C::OddNumeric) {
        let f = r.below(7) as usize;
        h.enc[f] = match f {
            0 => r.pick(&[Num::LeadNul, Num::AfterNul, Num::Plus, Num::HighBit, Num::Neg256, Num::Empty, Num::B256]),
            5 | 6 => r.pick(&[Num::LeadNul, Num::AfterNul, Num::Plus, Num::HighBit, Num::Neg256]),
            _ => r.pick(&[Num::LeadNul, Num::AfterNul, Num::Plus, Num::HighBit, Num::Neg256, Num::Empty]),
        };
    }
    if c(C::Checksum) {
        if r.p(600) {
            h.uname = b"\xfe\xff\x80\x81".to_vec();
            h.csum = Csum::Signed;
        } else {
            h.csum = Csum::Wrong;
        }
    }
    if c(C::Magic) {
        h.magic = Magic::Weird;
    }
    if c(C::Reserved) {
        let o = match magic {
            Magic::Posix => r.pick(&[500usize, 505, 508, 511]),
            Magic::Gnu => r.pick(&[345usize, 350, 400, 476, 483, 500]),
            _ => r.pick(&[265usize, 300, 329, 345, 476]),
        };
        h.pokes.push((o, b'7'));
    }
    if c(C::StringGarbage) {
        let o = r.pick(&[90usize, 250, 295, 327, 490]);
        h.pokes.push((o, b'Q'));
    }
    if c(C::ModeBits) {
        h.mode |= if t == b'5' { 0o100000 } else { 0o040000 };
    }

    // how the path and link travel
    let posix = magic == Magic::Posix;
    let mut want_pax = r.p(150);
    let mut want_l = false;
    let mut want_k = false;
    let long_path = path.len() > 100;
    if long_path || r.p(60) {
        let mut split = false;
        if posix && r.p(400) {
            let lim = path.len().min(156);
            if let Some(cut) = path[..lim].iter().rposition(|&ch| ch == b'/') {
                if cut > 0 && path.len() - cut - 1 <= 100 && path.len() - cut - 1 > 0 {
                    h.prefix = path[..cut].to_vec();
                    h.name = path[cut + 1..].to_vec();
                    split = true;
                }
            }
        }
        if !split && long_path {
            if magic == Magic::Gnu && r.p(600) || r.p(300) {
                want_l = true;
            } else {
                want_pax = true;
            }
        }
    }
    if link.len() > 100 {
        if !want_pax && (magic == Magic::Gnu || r.p(400)) { want_k = true } else { want_pax = true }
    }
    if long_path && !want_l && !want_pax && h.prefix.is_empty() {
        want_pax = true;
    }
    if c(C::MetaMixed) {
        want_pax = true;
        want_l = true;
    }
    if c(C::PaxSyntax) || c(C::PaxNewline) || c(C::PaxDup) || c(C::PaxEmpty) || c(C::PaxBadValue) || c(C::PaxUnsupported) || c(C::PaxSizeMismatch) {
        want_pax = true;
    }
    if c(C::LongNameFormat) {
        want_l = true;
    }
    let mut pm = if matches!(magic, Magic::V7 | Magic::OldUstar) { Magic::Posix } else { magic };
    if r.p(20) {
        pm = r.pick(&[Magic::V7, Magic::OldUstar]); // tar-rs ignores extension headers under these
    }
    if r.p(50) {
        meta(out, b'g', b"pax_global_header", &pax_record(b"comment", b"abc"), Magic::Posix);
    }
    if c(C::GlobalOverride) {
        let k: &[u8] = r.pick(&[b"path".as_slice(), b"mtime", b"uid", b"size", b"linkpath"]);
        meta(out, b'g', b"pax_global_header", &pax_record(k, b"7"), Magic::Posix);
    }
    let l_first = r.p(300);
    let emit_l = |out: &mut Vec<u8>, r: &mut Rng| {
        let mut d = path.clone();
        if c(C::LongNameFormat) {
            match r.below(3) {
                0 => d.extend_from_slice(b"\0\0"),
                1 => {}
                _ => {
                    d.insert(1, 0);
                    d.push(0);
                }
            }
        } else {
            d.push(0);
        }
        meta(out, b'L', b"././@LongLink", &d, if pm == Magic::Gnu || pm == Magic::Posix { Magic::Gnu } else { pm });
    };
    if want_l && l_first {
        emit_l(out, r);
        if c(C::MetaRepeated) {
            emit_l(out, r);
        }
    }
    if want_pax {
        let mut recs: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        if long_path || h.prefix.is_empty() && r.p(300) || c(C::PaxDup) {
            recs.push((b"path".to_vec(), path.clone()));
        }
        if link.len() > 100 && !want_k || !link.is_empty() && r.p(200) {
            recs.push((b"linkpath".to_vec(), link.clone()));
        }
        if r.p(300) {
            recs.push((b"size".to_vec(), declared.to_string().into_bytes()));
        }
        for _ in 0..r.below(3) {
            let kv: (&[u8], &[u8]) = r.pick(&[
                (b"uid".as_slice(), b"4242".as_slice()),
                (b"gid", b"0"),
                (b"mtime", b"1700000000.123456789"),
                (b"mtime", b"1700000000"),
                (b"atime", b"1700000001"),
                (b"uname", "\u{d55c}".as_bytes()),
                (b"comment", b"hello = world; next"),
                (b"SCHILY.xattr.user.k", b"\x00\x01binary\xff"),
                (b"LIBARCHIVE.creationtime", b"1700000000"),
                (b"charset", b"ISO-IR 10646 2000 UTF-8"),
            ]);
            if !recs.iter().any(|(k, _)| k == kv.0) {
                recs.push((kv.0.to_vec(), kv.1.to_vec()));
            }
        }
        if r.p(100) {
            recs.push((b"comment".to_vec(), "long comment ".repeat(150).into_bytes()));
            recs.dedup_by(|a, b| a.0 == b.0);
        }
        if t == b'5' && r.p(200) && !recs.iter().any(|(k, _)| k == b"size") {
            recs.push((b"size".to_vec(), b"0".to_vec()));
        }
        if recs.iter().any(|(k, _)| k == b"path") && r.p(300) {
            h.name = format!("junk-{i}").into_bytes();
            if t == b'5' {
                h.name.push(b'/');
            }
            if r.p(500) && magic == Magic::Posix {
                h.prefix = b"junkprefix".to_vec();
            }
        }
        if c(C::PaxDup) {
            recs.push((b"path".to_vec(), b"other-name".to_vec()));
        }
        if c(C::PaxEmpty) {
            recs.push((r.pick(&[b"size".as_slice(), b"path", b"uid", b"comment"]).to_vec(), Vec::new()));
        }
        if c(C::PaxBadValue) {
            let kv: (&[u8], &[u8]) = r.pick(&[
                (b"size".as_slice(), b"+12".as_slice()),
                (b"size", b" 12"),
                (b"size", b"1_2"),
                (b"uid", b"-1"),
                (b"gid", b"0x10"),
                (b"mtime", b"-5"),
                (b"mtime", b"1e9"),
                (b"path", b"nul\0inside"),
            ]);
            recs.retain(|(k, _)| k != kv.0);
            recs.push((kv.0.to_vec(), kv.1.to_vec()));
        }
        if c(C::PaxUnsupported) {
            let kv: (&[u8], &[u8]) = r.pick(&[
                (b"hdrcharset".as_slice(), b"BINARY".as_slice()),
                (b"GNU.sparse.size", b"10"),
                (b"GNU.sparse.major", b"1"),
                (b"SCHILY.filetype", b"directory"),
            ]);
            recs.push((kv.0.to_vec(), kv.1.to_vec()));
        }
        if c(C::PaxNewline) {
            recs.insert(0, (b"comment".to_vec(), b"line1\nline2".to_vec()));
            if !recs.iter().any(|(k, _)| k == b"size") {
                recs.push((b"size".to_vec(), declared.to_string().into_bytes()));
            }
        }
        if c(C::PaxSizeMismatch) {
            recs.retain(|(k, _)| k != b"size");
            let v = if declared == 0 { 1 + r.below(600) } else { r.pick(&[0, declared / 2, declared + 512]) };
            recs.push((b"size".to_vec(), v.to_string().into_bytes()));
        }
        if recs.is_empty() {
            recs.push((b"comment".to_vec(), b"x".to_vec()));
        }
        let mut d: Vec<u8> = recs.iter().flat_map(|(k, v)| pax_record(k, v)).collect();
        if c(C::PaxSyntax) {
            match r.below(5) {
                0 => d.extend_from_slice(b"\0\0"),
                1 => d.insert(0, b'0'),
                2 => {
                    if let Some(l) = d.last_mut() {
                        *l = b'X';
                    }
                }
                3 => d.splice(0..0, b"5 a=b\n".iter().copied()).for_each(drop),
                _ => d.splice(0..0, b"+9 a=bcd\n".iter().copied()).for_each(drop),
            }
        }
        meta(out, b'x', b"PaxHeader/x", &d, pm);
        if c(C::MetaRepeated) && !want_l {
            meta(out, b'x', b"PaxHeader/x", &pax_record(b"comment", b"second"), pm);
        }
        if c(C::GlobalInsideMeta) {
            meta(out, b'g', b"pax_global_header", &pax_record(b"comment", b"mid"), Magic::Posix);
        }
    }
    if want_l && !l_first {
        emit_l(out, r);
        if c(C::MetaRepeated) {
            emit_l(out, r);
        }
    }
    if want_k {
        let mut d = link.clone();
        d.push(0);
        meta(out, b'K', b"././@LongLink", &d, Magic::Gnu);
    }
    if c(C::GlobalInsideMeta) && !want_pax {
        meta(out, b'x', b"PaxHeader/x", &pax_record(b"comment", b"x"), pm);
        meta(out, b'g', b"pax_global_header", &pax_record(b"comment", b"mid"), Magic::Posix);
    }
    if c(C::MetaDangling) {
        if !(want_pax || want_l || want_k) {
            meta(out, b'x', b"PaxHeader/x", &pax_record(b"comment", b"dangling"), pm);
        }
        return;
    }
    if !want_l && !want_pax && h.prefix.is_empty() && path.len() > 100 {
        h.name.truncate(100);
    }
    ctx.headers.push(out.len());
    out.extend_from_slice(&h.render());
    out.extend_from_slice(&body);
    pad(out);
    let norm = path.clone();
    ctx.names.push(norm.clone());
    match t {
        b'0' | 0 => ctx.files.push(norm),
        b'5' => ctx.dirs.push(norm),
        b'2' => ctx.symlinks.push(norm),
        _ => {}
    }
}

pub fn random(seed: u64) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let magic = match r.below(10) {
        0..=5 => Magic::Posix,
        6..=8 => Magic::Gnu,
        _ => Magic::V7,
    };
    let corners = match r.below(20) {
        0..=6 => 0,
        7..=16 => 1,
        _ => 2,
    };
    let n = if r.p(80) { 5 + r.below(10) as usize } else { 1 + r.below(4) as usize };
    let mut slots: Vec<Option<Corner>> = vec![None; n];
    let mut archive_corner = None;
    for _ in 0..corners {
        if r.p(150) {
            archive_corner = Some(r.pick(ARCHIVE_CORNERS));
        } else {
            let k = r.below(n as u64) as usize;
            slots[k] = Some(r.pick(ENTRY_CORNERS));
        }
    }
    let mut ctx = Ctx { files: vec![b"pre".to_vec()], dirs: vec![], symlinks: vec![], names: vec![b"pre".to_vec()], headers: vec![] };
    let mut out = Vec::new();
    if r.p(150) {
        meta(&mut out, b'g', b"pax_global_header", &pax_record(b"comment", b"3c5ad1f0e2b4"), Magic::Posix);
    }
    ctx.headers.push(out.len());
    plain(&mut out, b"pre", b"pre!", magic);
    for (k, slot) in slots.iter().enumerate() {
        let m = if r.p(80) { r.pick(&[Magic::Posix, Magic::Gnu, Magic::V7, Magic::OldUstar]) } else { magic };
        entry(&mut r, &mut out, seed % 1_000_000 * 10 + k as u64, m, *slot, &mut ctx);
    }
    ctx.headers.push(out.len());
    plain(&mut out, b"post", b"post", magic);
    match archive_corner {
        Some(Corner::LoneZero) => {
            out.resize(out.len() + 512, 0);
            plain(&mut out, b"AFTER", b"late", magic);
            end(&mut out, 0);
        }
        Some(Corner::NoEnd) => {
            if r.p(500) {
                out.resize(out.len() + 512, 0);
            }
        }
        Some(Corner::AfterEnd) => {
            end(&mut out, r.below(3) as usize);
            out.extend_from_slice(&smuggle(9, magic));
        }
        Some(Corner::Partial) => {
            if r.p(500) {
                end(&mut out, 0);
                out.extend_from_slice(&[0u8; 100]);
                out.push(b'x');
            } else {
                out.extend_from_slice(&[0u8; 700]);
            }
        }
        Some(Corner::Truncated) => {
            let cut = out.len() - 1 - r.below(600) as usize;
            out.truncate(cut);
        }
        _ => {
            end(&mut out, if r.p(300) { r.below(18) as usize } else { 0 });
            if r.p(50) {
                out.extend_from_slice(&[0u8; 300]); // zero partial tail after the end marker
            }
            if r.p(40) {
                // stale buffer contents after the end marker (not a header)
                out.extend((0..1024u32).map(|k| b'a' + (k % 26) as u8));
            }
        }
    }
    if archive_corner == Some(Corner::Mutate) {
        let h = ctx.headers[r.below(ctx.headers.len() as u64) as usize];
        if h + 512 <= out.len() {
            for _ in 0..1 + r.below(3) {
                let o = h + r.below(512) as usize;
                let rb = r.below(256) as u8;
                out[o] = r.pick(&[0u8, b' ', b'0', b'7', b'/', b'x', 0x80, 0xff, rb]);
            }
            if r.p(700) {
                let blk = &mut out[h..h + 512];
                blk[148..156].copy_from_slice(b"        ");
                let u: u64 = blk.iter().map(|&c| u64::from(c)).sum();
                blk[148..156].copy_from_slice(format!("{u:06o}\0 ").as_bytes());
            }
        }
    }
    out
}
