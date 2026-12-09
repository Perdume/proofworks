//! GNU tar 1.35 as Ubuntu 24.04 ships it (`1.35+dfsg-3ubuntu0.4`, which
//! carries the CVE-2026-5704 patches: symlinks, hard links, devices, fifos
//! and directories have no data whatever their size field says), as driven
//! by `research/tarsync/oracles/gnu/oracle.py`:
//! `tar -xvvO --numeric-owner --full-time --quoting-style=c -f p`, an error
//! iff the exit status is nonzero, the listing parsed from stderr, regular
//! members' contents split from stdout by their listed sizes.
//!
//! Transcribed from `src/list.c` (`read_and`, `read_header`, `tar_checksum`,
//! `decode_header`, `from_header`, `simple_print_header`, `skim_file`),
//! `src/buffer.c` (record reads, `seek_archive`, `check_compressed_archive`),
//! `src/xheader.c` (`decode_record`, the keyword table, global overrides),
//! `src/sparse.c` (old GNU, star and pax sparse maps, extraction to a pipe),
//! `src/extract.c` (`extract_archive`, `prepare_to_extract`, `extract_file`)
//! and `lib/paxnames.c` / `src/names.c` (`safer_name_suffix`,
//! `contains_dot_dot`), with `debian/patches/CVE-2026-5704*.patch` applied.
//! Every `ERROR` or `FATAL_ERROR` makes the exit status 2, which the oracle
//! reports as a failure, so the model stops at the first.
use super::*;
use std::collections::HashSet;

/// Blocks per record (`-b 20`, the default) and the record size in bytes.
const BF: i64 = 20;
const RECORD: i64 = 10240;
const INTMAX_MAX: u64 = i64::MAX as u64;
/// `uid_t` / `gid_t` are 32-bit unsigned; `major_t` / `minor_t` are `int`.
const ID_MAX: u64 = u32::MAX as u64;
/// Largest `xcalloc` the model lets succeed (sparse map entries of 16 bytes).
const ALLOC_ENTRIES: u64 = 1 << 32;
/// Largest sparse hole the model writes out.
const HOLE_LIMIT: u64 = 1 << 28;

/// `Err` = GNU tar printed an error and will exit with status 2.
type R<T> = Result<T, String>;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fmt {
    V7,
    OldGnu,
    Gnu,
    Ustar,
    Posix,
    Star,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum St {
    Success,
    Zero,
    Eof,
    Failure,
}

#[derive(Clone, Copy, PartialEq)]
enum Add {
    Ok,
    Finish,
    Fail,
}

/// `sparse_map` / `sparse_map_size` / `sparse_map_avail`; entries past `v`
/// are the zeros `xcalloc` left.
#[derive(Clone, Default, Debug)]
struct SMap {
    size: u64,
    v: Vec<(u64, u64)>,
    avail: usize,
}

impl SMap {
    fn get(&self, i: usize) -> (u64, u64) {
        self.v.get(i).copied().unwrap_or((0, 0))
    }
    fn set(&mut self, i: usize, e: (u64, u64)) {
        while self.v.len() <= i {
            self.v.push((0, 0));
        }
        self.v[i] = e;
    }
    /// `sparse_add_map`
    fn add(&mut self, e: (u64, u64)) {
        if self.avail as u64 == self.size {
            self.size = self.size.max(1) * 2;
        }
        self.set(self.avail, e);
        self.avail += 1;
    }
}

/// The parts of `struct tar_stat_info` the listing depends on.
#[derive(Clone, Default, Debug)]
struct Info {
    orig_name: Option<Vec<u8>>,
    file_name: Vec<u8>,
    had_slash: bool,
    link: Vec<u8>,
    size: i64,
    archive_size: i64,
    real_size: Option<u64>,
    mode: u64,
    uid: u64,
    gid: u64,
    rdev: (u64, u64),
    xhdr: Option<Vec<u8>>,
    sparse_name_done: bool,
    sparse_major: u64,
    map: SMap,
    is_sparse: bool,
}

/// What GNU tar wrote to stderr, as far as the oracle can see it.
enum Line {
    /// a verbose member line
    M { tc: u8, name: Vec<u8>, link: Option<Vec<u8>>, mode: u64, uid: u64, gid: u64, size: String },
    /// a warning that quotes raw archive bytes (it may contain line breaks)
    Warn(Vec<u8>),
}

struct Gnu<'a> {
    a: &'a [u8],
    // buffer.c state, in block ordinals
    cur: i64,
    rs: i64,
    rend: i64,
    fpos: i64,
    hit_eof: bool,
    current_header: i64,
    // global state
    current_format: Fmt,
    /// `global_header_override_list`, in the order it is applied
    global: Vec<(Vec<u8>, Vec<u8>)>,
    recent_global: Option<[u8; BLOCK]>,
    volume_label: Option<Vec<u8>>,
    volume_label_printed: bool,
    prefixes: [HashSet<Vec<u8>>; 2],
    // output
    lines: Vec<Line>,
    out: Vec<u8>,
}

pub fn read(a: &[u8]) -> Listing {
    let mut g = Gnu {
        a,
        cur: 0,
        rs: -BF,
        rend: 0,
        fpos: 0,
        hit_eof: false,
        current_header: 0,
        current_format: Fmt::V7,
        global: Vec::new(),
        recent_global: None,
        volume_label: None,
        volume_label_printed: false,
        prefixes: [HashSet::new(), HashSet::new()],
        lines: Vec::new(),
        out: Vec::new(),
    };
    let res = g.run();
    g.oracle(res)
}

fn is_odigit(c: u8) -> bool {
    (b'0'..=b'7').contains(&c)
}

/// C `isspace` in the C locale.
fn c_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

fn base64(c: u8) -> u64 {
    match c {
        b'A'..=b'Z' => u64::from(c - b'A'),
        b'a'..=b'z' => u64::from(c - b'a') + 26,
        b'0'..=b'9' => u64::from(c - b'0') + 52,
        b'+' => 62,
        b'/' => 63,
        _ => 64,
    }
}

/// gnulib `strip_trailing_slashes`: drop trailing slashes, keeping one
/// character of an all-slash name.
fn strip_trailing_slashes(s: &[u8]) -> (Vec<u8>, bool) {
    let mut n = s.len();
    while n > 1 && s[n - 1] == b'/' {
        n -= 1;
    }
    (s[..n].to_vec(), n < s.len())
}

fn at(s: &[u8], i: usize) -> u8 {
    s.get(i).copied().unwrap_or(0)
}

/// `contains_dot_dot`
fn contains_dot_dot(name: &[u8]) -> bool {
    let mut p = 0;
    loop {
        if at(name, p) == b'.' && at(name, p + 1) == b'.' && matches!(at(name, p + 2), b'/' | 0) {
            return true;
        }
        while at(name, p) != b'/' {
            if at(name, p) == 0 {
                return false;
            }
            p += 1;
        }
        p += 1;
    }
}

/// Decimal digits of a C string from `i`: (value or `None` past `u64`, end).
fn digits(s: &[u8], i: usize) -> (Option<u64>, usize) {
    let mut v: Option<u64> = Some(0);
    let mut j = i;
    while at(s, j).is_ascii_digit() {
        v = v.and_then(|v| v.checked_mul(10)).and_then(|v| v.checked_add(u64::from(at(s, j) - b'0')));
        j += 1;
    }
    (v, j)
}

/// xheader.c `decode_signed_num` (via `strtosysint`) on a C-string value.
fn decode_signed_num(v: &[u8], minval: i128, maxval: u64) -> R<i128> {
    let bad = || Err::<i128, String>(format!("Malformed extended header: invalid value {:?}", String::from_utf8_lossy(v)));
    if maxval <= INTMAX_MAX {
        let neg = at(v, 0) == b'-';
        let i0 = usize::from(neg);
        if !at(v, i0).is_ascii_digit() {
            return bad();
        }
        let (mag, end) = digits(v, i0);
        if end != v.len() {
            return bad();
        }
        let val = match mag {
            Some(m) if neg => -(m as i128),
            Some(m) => m as i128,
            None => return Err("Extended header value out of range".into()),
        };
        if val < minval || val > maxval as i128 {
            return Err("Extended header value out of range".into());
        }
        Ok(val)
    } else {
        if !at(v, 0).is_ascii_digit() {
            return bad();
        }
        let (mag, end) = digits(v, 0);
        if end != v.len() {
            return bad();
        }
        match mag {
            Some(m) if m <= maxval => Ok(m as i128),
            _ => Err("Extended header value out of range".into()),
        }
    }
}

fn decode_num(v: &[u8], maxval: u64) -> R<u64> {
    decode_signed_num(v, 0, maxval).map(|x| x as u64)
}

/// xheader.c `decode_time` (`decode_timespec` with fractions).
fn decode_time(v: &[u8]) -> R<()> {
    let bad = || Err::<(), String>("Malformed extended header: invalid time".into());
    let neg = at(v, 0) == b'-';
    if !at(v, usize::from(neg)).is_ascii_digit() {
        return bad();
    }
    let (mag, mut p) = digits(v, usize::from(neg));
    let in_range = match mag {
        Some(m) if neg => m <= 1 << 63,
        Some(m) => m <= INTMAX_MAX,
        None => false,
    };
    let mut frac_nonzero = false;
    if at(v, p) == b'.' {
        p += 1;
        while at(v, p).is_ascii_digit() {
            frac_nonzero |= at(v, p) != b'0';
            p += 1;
        }
    }
    if !in_range || (neg && mag == Some(1 << 63) && frac_nonzero) {
        return Err("Extended header time out of range".into());
    }
    if p != v.len() {
        return bad();
    }
    Ok(())
}

/// sparse.c `decode_num` (a whole C string of decimal digits).
fn sparse_decode_num(v: &[u8], maxval: u64) -> Option<u64> {
    let v = cstr(v);
    if !at(v, 0).is_ascii_digit() {
        return None;
    }
    let (m, end) = digits(v, 0);
    match m {
        Some(m) if m <= maxval && end == v.len() => Some(m),
        _ => None,
    }
}

/// Python `str.splitlines` on latin-1 text.
fn py_lines(t: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let (mut s, mut i) = (0, 0);
    while i < t.len() {
        match t[i] {
            b'\r' if at(t, i + 1) == b'\n' => {
                out.push(&t[s..i]);
                i += 2;
                s = i;
            }
            b'\n' | b'\r' | 0x0b | 0x0c | 0x1c | 0x1d | 0x1e | 0x85 => {
                out.push(&t[s..i]);
                i += 1;
                s = i;
            }
            _ => i += 1,
        }
    }
    if s < t.len() {
        out.push(&t[s..]);
    }
    out
}

impl Gnu<'_> {
    // ------------------------------------------------------------ buffer.c

    fn blk(&self, b: i64) -> [u8; BLOCK] {
        let o = b as usize * BLOCK;
        self.a[o..o + BLOCK].try_into().unwrap()
    }

    /// `flush_archive` + `simple_flush_read` + `short_read` on a regular
    /// file: a record is whatever whole blocks one read returns.
    fn flush_read(&mut self) {
        self.rs = self.rend;
        self.cur = self.rs;
        let got = (self.a.len() as i64 - self.fpos).clamp(0, RECORD);
        self.fpos += got;
        self.rend = self.rs + got / BLOCK as i64;
    }

    fn find_next_block(&mut self) -> Option<i64> {
        if self.cur == self.rend {
            if self.hit_eof {
                return None;
            }
            self.flush_read();
            if self.cur == self.rend {
                self.hit_eof = true;
                return None;
            }
        }
        Some(self.cur)
    }

    fn set_next_block_after(&mut self, b: i64) {
        if b >= self.cur {
            self.cur = b + 1;
        }
    }

    /// `seek_archive`: skips whole records with `lseek`, which does not
    /// check that they exist.
    fn seek_archive(&mut self, size: i64) -> R<i64> {
        let skipped = (BF - (self.cur - self.rs)) * BLOCK as i64;
        if size <= skipped {
            return Ok(0);
        }
        let nrec = (size - skipped) / RECORD;
        if nrec == 0 {
            return Ok(0);
        }
        let offset = i128::from(self.fpos) + i128::from(nrec) * i128::from(RECORD);
        if offset > i128::from(i64::MAX) {
            return Ok(-1);
        }
        let offset = offset as i64;
        if offset % RECORD != 0 {
            return Err("rmtlseek not stopped at a record boundary".into());
        }
        let ob = offset / BLOCK as i64;
        let nblk = ob - self.cur;
        self.rs = ob - BF;
        self.rend = ob;
        self.cur = ob;
        self.fpos = offset;
        Ok(nblk)
    }

    /// list.c `skim_file` on a seekable archive.
    fn skim_file(&mut self, mut size: i64) -> R<()> {
        let nblk = self.seek_archive(size)?;
        if nblk >= 0 {
            size -= nblk * BLOCK as i64;
        }
        while size > 0 {
            let Some(b) = self.find_next_block() else {
                return Err("Unexpected EOF in archive".into());
            };
            self.set_next_block_after(b);
            size -= BLOCK as i64;
        }
        Ok(())
    }

    /// Copy `n` bytes of the following blocks the way `extract_file` and
    /// `read_header` do (`available_space_after` chunks).
    fn copy_data(&mut self, mut n: i64, into_out: bool) -> R<Vec<u8>> {
        let mut buf = Vec::new();
        while n > 0 {
            let Some(b) = self.find_next_block() else {
                return Err("Unexpected EOF in archive".into());
            };
            let w = ((self.rend - b) * BLOCK as i64).min(n);
            let o = b as usize * BLOCK;
            let bytes = &self.a[o..o + w as usize];
            if into_out {
                self.out.extend_from_slice(bytes);
            } else {
                buf.extend_from_slice(bytes);
            }
            n -= w;
            self.set_next_block_after(b + (w - 1) / BLOCK as i64);
        }
        Ok(buf)
    }

    // ------------------------------------------------------------ list.c

    /// `from_header`. `ty` is `None` only for the checksum, whose failures
    /// are silent (`Ok(None)`); every typed failure is an `ERROR`.
    fn from_header(&self, f: &[u8], ty: Option<&str>, minval: i128, maxval: u64, octal_only: bool) -> R<Option<i128>> {
        let fail = |msg: &str| -> R<Option<i128>> {
            match ty {
                Some(t) => Err(format!("{msg} ({t})")),
                None => Ok(None),
            }
        };
        let lim = f.len();
        let minus_minval = (minval as i64 as u64).wrapping_neg();
        let mut w = usize::from(f[0] == 0);
        loop {
            if w == lim {
                return fail("Blanks in header where numeric value expected");
            }
            if !c_space(f[w]) {
                break;
            }
            w += 1;
        }
        let mut value: u64 = 0;
        let mut negative = false;
        if is_odigit(f[w]) {
            let w1 = w;
            let mut overflow = false;
            loop {
                value = value.wrapping_add(u64::from(f[w] - b'0'));
                w += 1;
                if w == lim || !is_odigit(f[w]) {
                    break;
                }
                overflow |= value != (value << 3 >> 3);
                value <<= 3;
            }
            if (overflow || maxval < value) && b'2' <= f[w1] && ty.is_some() {
                let mut digit = u64::from((f[w1] - b'0') | 4);
                overflow = false;
                value = 0;
                w = w1;
                loop {
                    value = value.wrapping_add(7 - digit);
                    w += 1;
                    if w == lim || !is_odigit(f[w]) {
                        break;
                    }
                    digit = u64::from(f[w] - b'0');
                    overflow |= value != (value << 3 >> 3);
                    value <<= 3;
                }
                value = value.wrapping_add(1);
                overflow |= value == 0;
                if !overflow && value <= minus_minval {
                    negative = true;
                }
            }
            if overflow {
                return fail("Archive octal value is out of range");
            }
        } else if octal_only {
            // the other GNU extensions are suppressed
        } else if f[w] == b'-' || f[w] == b'+' {
            negative = f[w] == b'-';
            w += 1;
            while w != lim {
                let dig = base64(f[w]);
                if dig >= 64 {
                    break;
                }
                if value << 6 >> 6 != value {
                    return fail("Archive signed base-64 string is out of range");
                }
                value = (value << 6) | dig;
                w += 1;
            }
        } else if w + 2 <= lim && (f[w] == 0x80 || f[w] == 0xff) {
            let signbit = u64::from(f[w] & 0x40);
            let topbits = signbit.wrapping_neg() << (64 - 8 - 6);
            value = u64::from(f[w] & 0x3f).wrapping_sub(signbit);
            w += 1;
            loop {
                value = (value << 8).wrapping_add(u64::from(f[w]));
                w += 1;
                if w == lim {
                    break;
                }
                if ((value << 8 >> 8) | topbits) != value {
                    return fail("Archive base-256 value is out of range");
                }
            }
            negative = signbit != 0;
            if negative {
                value = value.wrapping_neg();
            }
        }
        if w != lim && f[w] != 0 && !c_space(f[w]) {
            return fail("Archive contains garbage where numeric value expected");
        }
        if value <= if negative { minus_minval } else { maxval } {
            return Ok(Some(if negative { -(value as i128) } else { value as i128 }));
        }
        fail("Archive value is out of range")
    }

    fn typed(&self, f: &[u8], ty: &str, minval: i128, maxval: u64) -> R<i128> {
        Ok(self.from_header(f, Some(ty), minval, maxval, false)?.expect("typed from_header"))
    }
    fn off_from(&self, f: &[u8]) -> R<i64> {
        self.typed(f, "off_t", 0, INTMAX_MAX).map(|v| v as i64)
    }
    fn time_from(&self, f: &[u8]) -> R<()> {
        self.typed(f, "time_t", i128::from(i64::MIN), INTMAX_MAX).map(|_| ())
    }
    fn id_from(&self, f: &[u8], ty: &str) -> R<u64> {
        self.typed(f, ty, 0, ID_MAX).map(|v| v as u64)
    }
    /// `major_t` / `minor_t` are `int`; `major()` / `minor()` print the
    /// value back as `unsigned int`.
    fn dev_from(&self, f: &[u8], ty: &str) -> R<u64> {
        self.typed(f, ty, i128::from(i32::MIN), i32::MAX as u64).map(|v| u64::from(v as i32 as u32))
    }

    fn tar_checksum(&self, h: &[u8; BLOCK]) -> St {
        if is_zero(h) {
            return St::Zero;
        }
        let (u, s) = sums(h);
        match self.from_header(&h[148..156], None, 0, i32::MAX as u64, true) {
            Ok(Some(p)) if p as i64 == u || p as i64 == s => St::Success,
            _ => St::Failure,
        }
    }

    /// `xheader_read`: the header block and `size` bytes after it.
    fn xheader_read(&mut self, hb: i64, size: i64) -> R<Vec<u8>> {
        let mut rem = size.max(0) as u64 + BLOCK as u64;
        let mut buf = Vec::new();
        let mut p = Some(hb);
        loop {
            let len = rem.min(BLOCK as u64) as usize;
            let Some(b) = p else {
                return Err("Unexpected EOF in archive".into());
            };
            buf.extend_from_slice(&self.blk(b)[..len]);
            self.set_next_block_after(b);
            p = self.find_next_block();
            rem -= len as u64;
            if rem == 0 {
                return Ok(buf);
            }
        }
    }

    /// `read_header` in `read_header_auto` mode.
    fn read_header(&mut self, info: &mut Info) -> R<St> {
        let mut next_long_name: Option<Vec<u8>> = None;
        let mut next_long_link: Option<Vec<u8>> = None;
        loop {
            let Some(hb) = self.find_next_block() else {
                return Ok(St::Eof);
            };
            self.current_header = hb;
            let h = self.blk(hb);
            let st = self.tar_checksum(&h);
            if st != St::Success {
                return Ok(st);
            }
            let t = h[156];
            info.size = self.off_from(&h[124..136])?;
            match t {
                b'L' | b'K' => {
                    self.set_next_block_after(hb);
                    let data = self.copy_data(round_up(info.size as u64) as i64, false)?;
                    if t == b'L' {
                        next_long_name = Some(data);
                    } else {
                        next_long_link = Some(data);
                    }
                }
                b'x' | b'X' => {
                    let size = self.off_from(&h[124..136])?;
                    info.xhdr = Some(self.xheader_read(hb, size)?);
                }
                b'g' => {
                    self.recent_global = Some(h);
                    let size = self.off_from(&h[124..136])?;
                    let x = self.xheader_read(hb, size)?;
                    self.xheader_decode_global(&x)?;
                }
                _ => {
                    // CVE-2026-5704: these types carry no data
                    if matches!(t, b'4' | b'3' | b'6' | b'1' | b'2' | b'5') {
                        info.size = 0;
                    }
                    let name = match next_long_name {
                        Some(n) => cstr(&n).to_vec(),
                        None => {
                            let mut n = Vec::new();
                            if h[345] != 0 && &h[257..263] == b"ustar\0" {
                                n.extend_from_slice(cstr(&h[345..500]));
                                n.push(b'/');
                            }
                            n.extend_from_slice(cstr(&h[..100]));
                            n
                        }
                    };
                    let (f, had) = strip_trailing_slashes(&name);
                    info.orig_name = Some(name);
                    info.file_name = f;
                    info.had_slash = had;
                    info.link = match next_long_link {
                        Some(l) => cstr(&l).to_vec(),
                        None => cstr(&h[157..257]).to_vec(),
                    };
                    return Ok(St::Success);
                }
            }
        }
    }

    /// `decode_header`; `real` is false for the volume-label pseudo header,
    /// whose format goes to a dummy.
    fn decode_header(&mut self, h: &[u8; BLOCK], info: &mut Info, real: bool) -> R<()> {
        let u = self.typed(&h[100..108], "mode_t", i128::from(i64::MIN), u64::MAX)? as u64;
        let hbits = u & !0o7777 != 0;
        let fmt = if &h[257..263] == b"ustar\0" {
            if h[475] == 0 && is_odigit(h[476]) && h[487] == b' ' && is_odigit(h[488]) && h[499] == b' ' {
                Fmt::Star
            } else if info.xhdr.is_some() {
                Fmt::Posix
            } else {
                Fmt::Ustar
            }
        } else if &h[257..265] == b"ustar  \0" {
            if hbits { Fmt::OldGnu } else { Fmt::Gnu }
        } else {
            Fmt::V7
        };
        if real {
            self.current_format = fmt;
        }
        info.mode = u & 0o7777;
        self.time_from(&h[136..148])?;
        if fmt == Fmt::Star {
            self.time_from(&h[476..488])?;
            self.time_from(&h[488..500])?;
        }
        info.uid = self.id_from(&h[108..116], "uid_t")?;
        info.gid = self.id_from(&h[116..124], "gid_t")?;
        info.rdev = (0, 0);
        if fmt != Fmt::V7 && matches!(h[156], b'3' | b'4') {
            info.rdev = (self.dev_from(&h[329..337], "major_t")?, self.dev_from(&h[337..345], "minor_t")?);
        }
        self.xheader_decode(info)?;
        let sparse = match self.current_format {
            Fmt::V7 | Fmt::Ustar => false,
            Fmt::OldGnu | Fmt::Gnu | Fmt::Star => self.blk(self.current_header)[156] == b'S',
            Fmt::Posix => info.map.avail > 0 || info.sparse_major > 0,
        };
        if sparse && real {
            let realsize = match self.current_format {
                Fmt::OldGnu | Fmt::Gnu => Some(self.off_from(&h[483..495])?),
                Fmt::Star => Some(self.off_from(&h[452..464])?),
                _ => None,
            };
            if let Some(r) = realsize {
                info.archive_size = info.size;
                info.size = r.max(0);
            }
            info.is_sparse = true;
        }
        Ok(())
    }

    // ------------------------------------------------------------ xheader.c

    /// `decode_record`: `Ok(None)` at the end of the records.
    fn decode_record(buf: &[u8], start: usize) -> R<Option<(Vec<u8>, Vec<u8>, usize)>> {
        let mut p = start;
        while matches!(at(buf, p), b' ' | b'\t') {
            p += 1;
        }
        if !at(buf, p).is_ascii_digit() {
            if at(buf, p) != 0 {
                return Err("Malformed extended header: missing length".into());
            }
            return Ok(None);
        }
        let (len, len_lim) = digits(buf, p);
        let len_max = (buf.len() - start) as u64;
        let len = len.unwrap_or(u64::MAX);
        if len_max < len {
            return Err("Extended header length is out of range".into());
        }
        let nextp = start + len as usize;
        let mut p = len_lim;
        while matches!(at(buf, p), b' ' | b'\t') {
            p += 1;
        }
        if p == len_lim {
            return Err("Malformed extended header: missing blank after length".into());
        }
        let kw = p;
        let mut e = p;
        while !matches!(at(buf, e), b'=' | 0) {
            e += 1;
        }
        if at(buf, e) != b'=' || e >= nextp {
            return Err("Malformed extended header: missing equal sign".into());
        }
        if at(buf, nextp - 1) != b'\n' {
            return Err("Malformed extended header: missing newline".into());
        }
        Ok(Some((buf[kw..e].to_vec(), cstr(&buf[e + 1..nextp - 1]).to_vec(), nextp)))
    }

    fn xheader_decode_global(&mut self, x: &[u8]) -> R<()> {
        self.global.clear();
        let mut p = BLOCK;
        while let Some((k, v, next)) = Self::decode_record(x, p)? {
            if matches!(&k[..], b"GNU.volume.label" | b"GNU.volume.filename" | b"GNU.volume.size" | b"GNU.volume.offset") {
                let mut scratch = Info::default();
                self.decoder(&mut scratch, &k, &v)?;
            } else {
                self.global.insert(0, (k, v));
            }
            p = next;
        }
        Ok(())
    }

    fn xheader_decode(&mut self, info: &mut Info) -> R<()> {
        for (k, v) in self.global.clone() {
            if Self::known(&k) {
                self.decoder(info, &k, &v)?;
            }
        }
        if let Some(x) = info.xhdr.clone() {
            let mut p = BLOCK;
            while let Some((k, v, next)) = Self::decode_record(&x, p)? {
                if Self::known(&k) {
                    self.decoder(info, &k, &v)?;
                } else {
                    let mut w = b"tar: Ignoring unknown extended header keyword '".to_vec();
                    w.extend_from_slice(&k);
                    w.push(b'\'');
                    self.lines.push(Line::Warn(w));
                }
                p = next;
            }
        }
        info.archive_size = info.size;
        if let Some(r) = info.real_size {
            info.size = r as i64;
        }
        Ok(())
    }

    /// `locate_handler` finds a handler.
    fn known(k: &[u8]) -> bool {
        const KEYS: &[&[u8]] = &[
            b"atime",
            b"comment",
            b"charset",
            b"ctime",
            b"gid",
            b"gname",
            b"linkpath",
            b"mtime",
            b"path",
            b"size",
            b"uid",
            b"uname",
            b"GNU.sparse.name",
            b"GNU.sparse.major",
            b"GNU.sparse.minor",
            b"GNU.sparse.realsize",
            b"GNU.sparse.numblocks",
            b"GNU.sparse.size",
            b"GNU.sparse.offset",
            b"GNU.sparse.numbytes",
            b"GNU.sparse.map",
            b"GNU.dumpdir",
            b"GNU.volume.label",
            b"GNU.volume.filename",
            b"GNU.volume.size",
            b"GNU.volume.offset",
            b"RHT.security.selinux",
            b"SCHILY.acl.access",
            b"SCHILY.acl.default",
        ];
        KEYS.contains(&k) || (k.starts_with(b"SCHILY.xattr") && at(k, 12) == b'.')
    }

    fn raw_path(info: &mut Info, v: &[u8]) {
        if !v.is_empty() {
            let (f, had) = strip_trailing_slashes(v);
            info.orig_name = Some(v.to_vec());
            info.file_name = f;
            info.had_slash = had;
        }
    }

    /// The decoders of `xhdr_tab`.
    fn decoder(&mut self, info: &mut Info, k: &[u8], v: &[u8]) -> R<()> {
        match k {
            b"atime" | b"ctime" | b"mtime" => decode_time(v)?,
            b"gid" => info.gid = decode_signed_num(v, 0, ID_MAX)? as u64,
            b"uid" => info.uid = decode_signed_num(v, 0, ID_MAX)? as u64,
            b"linkpath" => info.link = v.to_vec(),
            b"path" => {
                if !info.sparse_name_done {
                    Self::raw_path(info, v);
                }
            }
            b"size" => info.size = decode_num(v, INTMAX_MAX)? as i64,
            b"GNU.sparse.name" => {
                info.sparse_name_done = true;
                Self::raw_path(info, v);
            }
            b"GNU.sparse.major" => info.sparse_major = decode_num(v, ID_MAX)?,
            b"GNU.sparse.minor" => {
                decode_num(v, ID_MAX)?;
            }
            b"GNU.sparse.realsize" | b"GNU.sparse.size" => info.real_size = Some(decode_num(v, INTMAX_MAX)?),
            b"GNU.sparse.numblocks" => {
                let u = decode_num(v, u64::MAX)?;
                if u > ALLOC_ENTRIES {
                    return Err("memory exhausted".into());
                }
                info.map = SMap { size: u, v: Vec::new(), avail: 0 };
            }
            b"GNU.sparse.offset" => {
                let u = decode_num(v, INTMAX_MAX)?;
                if (info.map.avail as u64) < info.map.size {
                    let e = info.map.get(info.map.avail);
                    info.map.set(info.map.avail, (u, e.1));
                } else {
                    return Err("Malformed extended header: excess GNU.sparse.offset".into());
                }
            }
            b"GNU.sparse.numbytes" => {
                let u = decode_num(v, INTMAX_MAX)?;
                if (info.map.avail as u64) < info.map.size {
                    let e = info.map.get(info.map.avail);
                    info.map.set(info.map.avail, (e.0, u));
                    info.map.avail += 1;
                } else {
                    return Err("Malformed extended header: excess GNU.sparse.numbytes".into());
                }
            }
            b"GNU.sparse.map" => Self::sparse_map_decoder(info, v)?,
            b"GNU.volume.label" => self.volume_label = Some(v.to_vec()),
            b"GNU.volume.size" | b"GNU.volume.offset" => {
                decode_num(v, u64::MAX)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn sparse_map_decoder(info: &mut Info, v: &[u8]) -> R<()> {
        let bad = || Err::<(), String>("Malformed extended header: invalid GNU.sparse.map".into());
        info.map.avail = 0;
        let mut offset = true;
        let mut e = (0u64, 0u64);
        let mut i = 0;
        loop {
            if !at(v, i).is_ascii_digit() {
                return bad();
            }
            let (u, delim) = digits(v, i);
            let Some(u) = u.filter(|&u| u <= INTMAX_MAX) else {
                return bad();
            };
            if offset {
                e.0 = u;
            } else {
                e.1 = u;
                if (info.map.avail as u64) < info.map.size {
                    info.map.set(info.map.avail, e);
                    info.map.avail += 1;
                } else {
                    return bad();
                }
            }
            offset = !offset;
            match at(v, delim) {
                0 => break,
                b',' => i = delim + 1,
                _ => return bad(),
            }
        }
        if !offset {
            return bad();
        }
        Ok(())
    }

    // ------------------------------------------------------------ sparse.c

    fn oldgnu_add_sparse(&self, info: &mut Info, s: &[u8]) -> R<Add> {
        if s[12] == 0 {
            return Ok(Add::Finish);
        }
        let o = self.off_from(&s[..12])?;
        let n = self.off_from(&s[12..24])?;
        match o.checked_add(n) {
            Some(end) if info.size >= end && info.archive_size >= 0 => {
                info.map.add((o as u64, n as u64));
                Ok(Add::Ok)
            }
            _ => Ok(Add::Fail),
        }
    }

    fn oldgnu_get_sparse_info(&mut self, info: &mut Info, h: &[u8; BLOCK]) -> R<()> {
        info.map.avail = 0;
        let mut rc = Add::Ok;
        for i in 0..4 {
            rc = self.oldgnu_add_sparse(info, &h[386 + 24 * i..410 + 24 * i])?;
            if rc != Add::Ok {
                break;
            }
        }
        let mut ext = h[482] != 0;
        while rc == Add::Ok && ext {
            let Some(b) = self.find_next_block() else {
                return Err("Unexpected EOF in archive".into());
            };
            self.set_next_block_after(b);
            let e = self.blk(b);
            let mut i = 0;
            while i < 21 && rc == Add::Ok {
                rc = self.oldgnu_add_sparse(info, &e[24 * i..24 * i + 24])?;
                i += 1;
            }
            ext = e[504] != 0;
        }
        if rc == Add::Fail {
            return Err("invalid sparse archive member".into());
        }
        Ok(())
    }

    fn star_get_sparse_info(&mut self, info: &mut Info, h: &[u8; BLOCK], dumped: &mut i64) -> R<()> {
        info.map.avail = 0;
        let mut rc = Add::Ok;
        let mut ext = true;
        if h[345] == 0 && h[356 + 10] != 0 {
            for i in 0..4 {
                rc = self.oldgnu_add_sparse(info, &h[356 + 24 * i..380 + 24 * i])?;
                if rc != Add::Ok {
                    break;
                }
            }
            ext = h[355] != 0;
        }
        while rc == Add::Ok && ext {
            let Some(b) = self.find_next_block() else {
                return Err("Unexpected EOF in archive".into());
            };
            self.set_next_block_after(b);
            let e = self.blk(b);
            let mut i = 0;
            while i < 21 && rc == Add::Ok {
                rc = self.oldgnu_add_sparse(info, &e[24 * i..24 * i + 24])?;
                i += 1;
            }
            *dumped += BLOCK as i64;
            ext = e[504] != 0;
        }
        if rc == Add::Fail {
            return Err("invalid sparse archive member".into());
        }
        Ok(())
    }

    /// `COPY_BUF`: the next line of the in-data sparse map.
    fn copy_buf(&mut self, b: &mut i64, p: &mut usize) -> R<Vec<u8>> {
        let mut dst = Vec::new();
        loop {
            if dst.len() == 20 {
                return Err("numeric overflow in sparse archive member".into());
            }
            if *p == BLOCK {
                self.set_next_block_after(*b);
                *b = self.find_next_block().ok_or("Unexpected EOF in archive")?;
                *p = 0;
            }
            let c = self.blk(*b)[*p];
            *p += 1;
            dst.push(c);
            if c == b'\n' {
                dst.pop();
                return Ok(dst);
            }
        }
    }

    fn pax_decode_header(&mut self, info: &mut Info, dumped: &mut i64) -> R<()> {
        if info.sparse_major == 0 {
            return Ok(());
        }
        let bad = || Err::<(), String>("malformed sparse archive member".into());
        let start = self.cur;
        let mut b = self.find_next_block().ok_or("Unexpected EOF in archive")?;
        let mut p = 0;
        let line = self.copy_buf(&mut b, &mut p)?;
        let Some(n) = sparse_decode_num(&line, u64::MAX) else {
            return bad();
        };
        if n > ALLOC_ENTRIES {
            return Err("memory exhausted".into());
        }
        info.map = SMap { size: n, v: Vec::new(), avail: 0 };
        for _ in 0..n {
            let line = self.copy_buf(&mut b, &mut p)?;
            let Some(o) = sparse_decode_num(&line, INTMAX_MAX) else {
                return bad();
            };
            let line = self.copy_buf(&mut b, &mut p)?;
            match sparse_decode_num(&line, INTMAX_MAX) {
                Some(u) if o.checked_add(u).is_some_and(|e| e <= INTMAX_MAX && e as i64 <= info.size) => {
                    info.map.add((o, u));
                }
                _ => return bad(),
            }
        }
        self.set_next_block_after(b);
        *dumped += BLOCK as i64 * (self.cur - start);
        Ok(())
    }

    /// `sparse_extract_file` to a pipe (`dump_zeros` instead of `lseek`).
    fn sparse_extract(&mut self, info: &mut Info, h: &[u8; BLOCK]) -> R<()> {
        let mut dumped: i64 = 0;
        match self.current_format {
            Fmt::OldGnu | Fmt::Gnu => self.oldgnu_get_sparse_info(info, h)?,
            Fmt::Star => self.star_get_sparse_info(info, h, &mut dumped)?,
            Fmt::Posix => self.pax_decode_header(info, &mut dumped)?,
            Fmt::V7 | Fmt::Ustar => unreachable!(),
        }
        let mut off: u64 = 0;
        for i in 0..info.map.avail {
            let (o, n) = info.map.get(i);
            if o < off {
                return Err("Cannot seek (sparse member)".into());
            }
            if o - off > HOLE_LIMIT {
                return Err("unmodelled: huge sparse hole".into());
            }
            self.out.resize(self.out.len() + (o - off) as usize, 0);
            off = o;
            let mut ws = n;
            while ws > 0 {
                let wr = ws.min(BLOCK as u64);
                let b = self.find_next_block().ok_or("Unexpected EOF in archive")?;
                self.set_next_block_after(b);
                dumped += BLOCK as i64;
                let bytes = self.blk(b);
                self.out.extend_from_slice(&bytes[..wr as usize]);
                ws -= wr;
                off += wr;
            }
        }
        self.skim_file(info.archive_size - dumped)
    }

    // ------------------------------------------------------------ names, extract.c

    /// `safer_name_suffix` (not `--absolute-names`).
    fn safer_name_suffix(&mut self, name: &[u8], link_target: bool) -> Vec<u8> {
        let len = name.len();
        let mut prefix_len = 0;
        let mut p = 0;
        while p < len {
            if name[p] == b'.' && at(name, p + 1) == b'.' && matches!(at(name, p + 2), b'/' | 0) {
                prefix_len = p + 2;
            }
            loop {
                let c = name[p];
                p += 1;
                if c == b'/' || p >= len {
                    break;
                }
            }
        }
        let mut q = prefix_len;
        while at(name, q) == b'/' {
            q += 1;
        }
        if q > 0 && self.prefixes[usize::from(link_target)].insert(name[..q].to_vec()) {
            let mut w = b"tar: Removing leading `".to_vec();
            w.extend_from_slice(&name[..q]);
            w.extend_from_slice(if link_target { b"' from hard link targets" } else { b"' from member names" });
            self.lines.push(Line::Warn(w));
        }
        if q == len {
            return b".".to_vec();
        }
        name[q..].to_vec()
    }

    fn print_line(&mut self, info: &Info, tc: u8, typeflag: u8) {
        let name = info.orig_name.clone().unwrap_or_else(|| info.file_name.clone());
        let size = if matches!(typeflag, b'3' | b'4') {
            format!("{},{}", info.rdev.0, info.rdev.1)
        } else {
            info.size.to_string()
        };
        let link = matches!(typeflag, b'1' | b'2').then(|| info.link.clone());
        self.lines.push(Line::M { tc, name, link, mode: info.mode, uid: info.uid, gid: info.gid, size });
    }

    /// `print_header`: the pending volume label first, then the member.
    fn print_header(&mut self, h: &[u8; BLOCK], info: &Info) -> R<()> {
        if self.current_format == Fmt::Posix && !self.volume_label_printed && self.volume_label.is_some() {
            let mut vblk = [0u8; BLOCK];
            vblk[156] = b'V';
            if let Some(g) = self.recent_global {
                vblk[136..148].copy_from_slice(&g[136..148]);
            }
            let mut vstat = Info { file_name: b".".to_vec(), ..Info::default() };
            self.decode_header(&vblk, &mut vstat, false)?;
            vstat.file_name = self.volume_label.clone().unwrap();
            self.print_line(&vstat, b'V', b'V');
            self.volume_label_printed = true;
        }
        let t = h[156];
        let tc = match t {
            b'V' => b'V',
            b'M' => b'M',
            b'L' | b'K' => return Err("Unexpected long name header".into()),
            b'S' | b'0' | 0 => {
                if info.had_slash {
                    b'd'
                } else {
                    b'-'
                }
            }
            b'1' => b'h',
            b'D' | b'5' => b'd',
            b'2' => b'l',
            b'4' => b'b',
            b'3' => b'c',
            b'6' => b'p',
            b'7' => b'C',
            _ => b'?',
        };
        self.print_line(info, tc, t);
        Ok(())
    }

    /// One member, from `decode_header` through `extract_archive`.
    fn member(&mut self, mut info: Info) -> R<()> {
        let hb = self.current_header;
        let h = self.blk(hb);
        self.decode_header(&h, &mut info, true)?;
        let t = h[156];
        if t != b'V' {
            info.file_name = self.safer_name_suffix(&info.file_name.clone(), false);
            if t == b'1' {
                info.link = self.safer_name_suffix(&info.link.clone(), true);
            }
        }
        self.set_next_block_after(hb);
        if contains_dot_dot(info.orig_name.as_deref().unwrap_or(&[])) {
            return Err("Member name contains '..'".into());
        }
        self.print_header(&h, &info)?;
        let typeflag = if info.is_sparse { b'S' } else { t };
        let extract = match typeflag {
            b'S' => true,
            b'0' | 0 | b'7' => !info.had_slash,
            b'1' | b'2' | b'3' | b'4' | b'5' | b'6' | b'D' | b'V' => false,
            b'M' => return Err("Cannot extract -- file is continued from another volume".into()),
            b'L' | b'K' => return Err("Unexpected long name header".into()),
            t => {
                let mut w = b"tar: \"\": Unknown file type '".to_vec();
                w.push(t);
                w.extend_from_slice(b"', extracted as normal file");
                self.lines.push(Line::Warn(w));
                true
            }
        };
        if !extract {
            return self.skim_file(info.size);
        }
        if info.is_sparse {
            return self.sparse_extract(&mut info, &h);
        }
        self.copy_data(info.size, true)?;
        Ok(())
    }

    /// `open_archive` (compression sniffing) and `read_and`.
    fn run(&mut self) -> R<()> {
        let Some(b) = self.find_next_block() else {
            return Err("This does not look like a tar archive".into());
        };
        let h = self.blk(b);
        let tar = (&h[257..263] == b"ustar\0" || &h[257..265] == b"ustar  \0") && self.tar_checksum(&h) == St::Success;
        if !tar {
            const MAGIC: &[&[u8]] = &[
                b"\x1f\x9d",
                b"\x1f\x8b",
                b"BZh",
                b"LZIP",
                b"\xffLZMA\0",
                b"\x5d\x00\x00",
                b"\x89LZO",
                b"\xfd7zXZ\0",
                b"\x28\xb5\x2f\xfd",
            ];
            if MAGIC.iter().any(|m| h.starts_with(m)) {
                return Err("compressed archive: decompressor failed".into());
            }
        }
        loop {
            let mut info = Info::default();
            match self.read_header(&mut info)? {
                St::Success => self.member(info)?,
                St::Zero => {
                    // the next block is read only to warn about a lone zero
                    // block, but reading it can still fail
                    self.set_next_block_after(self.current_header);
                    self.read_header(&mut Info::default())?;
                    return Ok(());
                }
                St::Eof => return Ok(()),
                St::Failure => return Err("Skipping to next header".into()),
            }
        }
    }

    // ------------------------------------------------------------ oracle.py

    fn oracle(&self, res: R<()>) -> Listing {
        let l = Listing::default();
        if let Err(e) = res {
            return l.fail(e);
        }
        let mut m = Vec::new();
        let mut off = 0usize;
        for line in &self.lines {
            match line {
                Line::Warn(t) => {
                    for piece in py_lines(t).into_iter().skip(1) {
                        if piece.starts_with(b"tar: ") {
                            continue;
                        }
                        if piece.len() < 10 || !piece.windows(2).any(|w| w == b" \"") {
                            return l.fail("unparsed stderr line");
                        }
                        return l.fail("unmodelled: stderr line parsed as a member");
                    }
                }
                Line::M { tc, name, link, mode, uid, gid, size } => {
                    let kind = match tc {
                        b'-' => "F".to_string(),
                        b'd' => "D".into(),
                        b'l' => "S".into(),
                        b'h' => "H".into(),
                        b'c' => "C".into(),
                        b'b' => "B".into(),
                        b'p' => "P".into(),
                        c => format!("?{}", *c as char),
                    };
                    let mut r = Rec::new(kind, name, link.as_deref().unwrap_or(b""), *mode as i64, *uid as i64, *gid as i64);
                    if r.kind == "F" {
                        let n: usize = size.parse().unwrap_or(0);
                        let s = off.min(self.out.len());
                        let e = off.saturating_add(n).min(self.out.len());
                        r.data = self.out[s..e].to_vec();
                        off = off.saturating_add(n);
                    }
                    if r.kind == "C" || r.kind == "B" {
                        r.dev = size.clone();
                    }
                    m.push(r);
                }
            }
        }
        if off != self.out.len() {
            return l.fail("content split mismatch");
        }
        Listing { m, err: None }
    }
}
