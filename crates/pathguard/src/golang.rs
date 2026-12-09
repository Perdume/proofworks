//! Go 1.24 `path/filepath` for `GOOS=linux` and `GOOS=windows`, and
//! `path.Clean`.
//!
//! Go strings are bytes; these functions only ever cut at ASCII bytes, so
//! the results stay valid UTF-8. `Clean` reproduces Go's lazy output buffer
//! exactly, including the Windows `postClean` pass that scans stale bytes
//! beyond the logical end of the buffer (`Clean("./y:/../z")` is `.\z`).

use alloc::string::String;
use alloc::vec::Vec;

/// Which `GOOS` the `filepath` semantics are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goos {
    /// Unix (`/` only, no volume names).
    Unix,
    /// Windows (`\` and `/`, drive letters, UNC and device prefixes).
    Windows,
}

/// `filepath.Rel` failed ("Rel: can't make ... relative to ...").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelError;

fn is_sep(os: Goos, c: u8) -> bool {
    match os {
        Goos::Unix => c == b'/',
        Goos::Windows => c == b'/' || c == b'\\',
    }
}

fn separator(os: Goos) -> u8 {
    match os {
        Goos::Unix => b'/',
        Goos::Windows => b'\\',
    }
}

fn from_slash(os: Goos, p: Vec<u8>) -> Vec<u8> {
    match os {
        Goos::Unix => p,
        Goos::Windows => p.into_iter().map(|c| if c == b'/' { b'\\' } else { c }).collect(),
    }
}

fn text(v: Vec<u8>) -> String {
    String::from_utf8(v).expect("only ASCII bytes are inserted or removed")
}

fn upper(c: u8) -> u8 {
    c.to_ascii_uppercase()
}

fn path_has_prefix_fold(s: &[u8], prefix: &[u8]) -> bool {
    if s.len() < prefix.len() {
        return false;
    }
    for (i, &p) in prefix.iter().enumerate() {
        if is_sep(Goos::Windows, p) {
            if !is_sep(Goos::Windows, s[i]) {
                return false;
            }
        } else if upper(p) != upper(s[i]) {
            return false;
        }
    }
    !(s.len() > prefix.len() && !is_sep(Goos::Windows, s[prefix.len()]))
}

fn unc_len(path: &[u8], prefix_len: usize) -> usize {
    let mut count = 0;
    for (i, &c) in path.iter().enumerate().skip(prefix_len) {
        if is_sep(Goos::Windows, c) {
            count += 1;
            if count == 2 {
                return i;
            }
        }
    }
    path.len()
}

fn cut_path(path: &[u8]) -> (&[u8], &[u8], bool) {
    match path.iter().position(|&c| is_sep(Goos::Windows, c)) {
        Some(i) => (&path[..i], &path[i + 1..], true),
        None => (path, &[], false),
    }
}

fn volume_name_len(os: Goos, path: &[u8]) -> usize {
    if os == Goos::Unix {
        return 0;
    }
    if path.len() >= 2 && path[1] == b':' {
        return 2;
    }
    if path.is_empty() || !is_sep(os, path[0]) {
        return 0;
    }
    if path_has_prefix_fold(path, b"\\\\.\\UNC") {
        return unc_len(path, b"\\\\.\\UNC\\".len());
    }
    if path_has_prefix_fold(path, b"\\\\.")
        || path_has_prefix_fold(path, b"\\\\?")
        || path_has_prefix_fold(path, b"\\??")
    {
        if path.len() == 3 {
            return 3;
        }
        let (_, rest, ok) = cut_path(&path[4..]);
        if !ok {
            return path.len();
        }
        return path.len() - rest.len() - 1;
    }
    if path.len() >= 2 && is_sep(os, path[1]) {
        return unc_len(path, 2);
    }
    0
}

/// Go's `lazybuf`: output aliases the input until the first divergent byte,
/// then is copied into a buffer of the input's length.
struct LazyBuf<'a> {
    path: &'a [u8],
    buf: Option<Vec<u8>>,
    w: usize,
    vol_and_path: &'a [u8],
    vol_len: usize,
}

impl LazyBuf<'_> {
    fn index(&self, i: usize) -> u8 {
        match &self.buf {
            Some(b) => b[i],
            None => self.path[i],
        }
    }

    fn append(&mut self, c: u8) {
        if self.buf.is_none() {
            if self.w < self.path.len() && self.path[self.w] == c {
                self.w += 1;
                return;
            }
            let mut b = alloc::vec![0u8; self.path.len()];
            b[..self.w].copy_from_slice(&self.path[..self.w]);
            self.buf = Some(b);
        }
        let b = self.buf.as_mut().unwrap();
        b[self.w] = c;
        self.w += 1;
    }

    fn prepend(&mut self, prefix: &[u8]) {
        let b = self.buf.as_mut().expect("prepend only after a copy");
        b.splice(0..0, prefix.iter().copied());
        self.w += prefix.len();
    }

    fn string(&self) -> Vec<u8> {
        let mut out = self.vol_and_path[..self.vol_len].to_vec();
        match &self.buf {
            None => out.extend_from_slice(&self.vol_and_path[self.vol_len..self.vol_len + self.w]),
            Some(b) => out.extend_from_slice(&b[..self.w]),
        }
        out
    }
}

fn post_clean(os: Goos, out: &mut LazyBuf<'_>) {
    if os == Goos::Unix || out.vol_len != 0 || out.buf.is_none() {
        return;
    }
    // Scans the whole buffer, including bytes past `w`.
    let b = out.buf.as_ref().unwrap();
    for &c in b {
        if is_sep(os, c) {
            break;
        }
        if c == b':' {
            out.prepend(b".\\");
            return;
        }
    }
    if b.len() >= 3 && is_sep(os, b[0]) && b[1] == b'?' && b[2] == b'?' {
        out.prepend(b"\\.");
    }
}

fn clean_bytes(os: Goos, original: &[u8]) -> Vec<u8> {
    let vol_len = volume_name_len(os, original);
    let path = &original[vol_len..];
    if path.is_empty() {
        if vol_len > 1 && is_sep(os, original[0]) && is_sep(os, original[1]) {
            return from_slash(os, original.to_vec());
        }
        let mut v = original.to_vec();
        v.push(b'.');
        return v;
    }
    let rooted = is_sep(os, path[0]);
    let n = path.len();
    let sep = separator(os);
    let mut out = LazyBuf { path, buf: None, w: 0, vol_and_path: original, vol_len };
    let (mut r, mut dotdot) = (0usize, 0usize);
    if rooted {
        out.append(sep);
        r = 1;
        dotdot = 1;
    }
    while r < n {
        if is_sep(os, path[r]) || (path[r] == b'.' && (r + 1 == n || is_sep(os, path[r + 1]))) {
            // Empty element or `.` element.
            r += 1;
        } else if path[r] == b'.' && path[r + 1] == b'.' && (r + 2 == n || is_sep(os, path[r + 2])) {
            r += 2;
            if out.w > dotdot {
                out.w -= 1;
                while out.w > dotdot && !is_sep(os, out.index(out.w)) {
                    out.w -= 1;
                }
            } else if !rooted {
                if out.w > 0 {
                    out.append(sep);
                }
                out.append(b'.');
                out.append(b'.');
                dotdot = out.w;
            }
        } else {
            if (rooted && out.w != 1) || (!rooted && out.w != 0) {
                out.append(sep);
            }
            while r < n && !is_sep(os, path[r]) {
                out.append(path[r]);
                r += 1;
            }
        }
    }
    if out.w == 0 {
        out.append(b'.');
    }
    post_clean(os, &mut out);
    from_slash(os, out.string())
}

/// `filepath.Clean(p)`.
pub fn clean(os: Goos, p: &str) -> String {
    text(clean_bytes(os, p.as_bytes()))
}

/// `path.Clean(p)` (slash-separated on every OS; same as Unix `filepath.Clean`).
pub fn path_clean(p: &str) -> String {
    clean(Goos::Unix, p)
}

/// `filepath.Join(elems...)`: joins with the separator and cleans. An
/// absolute element does not discard the elements before it.
pub fn join(os: Goos, elems: &[&str]) -> String {
    match os {
        Goos::Unix => match elems.iter().position(|e| !e.is_empty()) {
            Some(i) => clean(os, &elems[i..].join("/")),
            None => String::new(),
        },
        Goos::Windows => {
            let mut b: Vec<u8> = Vec::new();
            let mut last: u8 = 0;
            for e in elems {
                let mut e = e.as_bytes();
                if b.is_empty() {
                } else if is_sep(os, last) {
                    while !e.is_empty() && is_sep(os, e[0]) {
                        e = &e[1..];
                    }
                    if b.len() == 1 && e.starts_with(b"??") && (e.len() == 2 || is_sep(os, e[2])) {
                        b.extend_from_slice(b".\\");
                    }
                } else if last == b':' {
                } else {
                    b.push(b'\\');
                    last = b'\\';
                }
                if !e.is_empty() {
                    b.extend_from_slice(e);
                    last = e[e.len() - 1];
                }
            }
            if b.is_empty() {
                return String::new();
            }
            text(clean_bytes(os, &b))
        }
    }
}

/// `filepath.IsAbs(p)`. On Windows `\x` is not absolute, `C:\x`, `\\h\s`
/// and `\\?\x` are.
pub fn is_abs(os: Goos, p: &str) -> bool {
    let b = p.as_bytes();
    match os {
        Goos::Unix => p.starts_with('/'),
        Goos::Windows => {
            let l = volume_name_len(os, b);
            if l == 0 {
                return false;
            }
            if is_sep(os, b[0]) && is_sep(os, b[1]) {
                return true;
            }
            let rest = &b[l..];
            !rest.is_empty() && is_sep(os, rest[0])
        }
    }
}

/// `filepath.VolumeName(p)` (always empty on Unix).
pub fn volume_name(os: Goos, p: &str) -> String {
    let b = p.as_bytes();
    text(from_slash(os, b[..volume_name_len(os, b)].to_vec()))
}

/// How a Windows path element relates to the DOS device names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reserved {
    No,
    /// `NUL`, `com1`, `CONIN$`, `nul ` ...
    Exact,
    /// `NUL.txt`, `com1:x`: a device on some Windows versions only (Go asks
    /// `syscall.FullPath`).
    WithExtension,
}

fn reserved_base_name(name: &[u8]) -> bool {
    if name.len() == 3 {
        let u = [upper(name[0]), upper(name[1]), upper(name[2])];
        if matches!(&u, b"CON" | b"PRN" | b"AUX" | b"NUL") {
            return true;
        }
    }
    if name.len() >= 4 {
        let u = [upper(name[0]), upper(name[1]), upper(name[2])];
        if matches!(&u, b"COM" | b"LPT") {
            if name.len() == 4 && (b'1'..=b'9').contains(&name[3]) {
                return true;
            }
            return matches!(&name[3..], [0xc2, 0xb2] | [0xc2, 0xb3] | [0xc2, 0xb9]);
        }
    }
    if name.len() == 6 && name[5] == b'$' && name.eq_ignore_ascii_case(b"CONIN$") {
        return true;
    }
    name.len() == 7 && name[6] == b'$' && name.eq_ignore_ascii_case(b"CONOUT$")
}

fn reserved_name(name: &[u8]) -> Reserved {
    let mut base = name;
    if let Some(i) = base.iter().position(|&c| c == b':' || c == b'.') {
        base = &base[..i];
    }
    while base.last() == Some(&b' ') {
        base = &base[..base.len() - 1];
    }
    if !reserved_base_name(base) {
        Reserved::No
    } else if base.len() == name.len() {
        Reserved::Exact
    } else {
        Reserved::WithExtension
    }
}

/// `filepath.IsLocal(p)`: relative, non-empty, cannot climb out with `..`,
/// and on Windows has no root, no colon and no device name.
///
/// `None`: Go asks Windows whether an element like `NUL.txt` is a device,
/// and Windows versions disagree, so the answer is version-dependent
/// (true where `NUL.txt` is a plain file name, false where it is a device).
pub fn is_local(os: Goos, p: &str) -> Option<bool> {
    let b = p.as_bytes();
    match os {
        Goos::Unix => {
            if p.starts_with('/') || p.is_empty() {
                return Some(false);
            }
            let has_dots = p.split('/').any(|part| part == "." || part == "..");
            let c;
            let q = if has_dots {
                c = clean(os, p);
                c.as_str()
            } else {
                p
            };
            Some(!(q == ".." || q.starts_with("../")))
        }
        Goos::Windows => {
            if b.is_empty() || is_sep(os, b[0]) || b.contains(&b':') {
                return Some(false);
            }
            let mut has_dots = false;
            let mut version_dependent = false;
            let mut rest = b;
            while !rest.is_empty() {
                let (part, after, _) = cut_path(rest);
                rest = after;
                if part == b"." || part == b".." {
                    has_dots = true;
                }
                match reserved_name(part) {
                    Reserved::Exact => return Some(false),
                    Reserved::WithExtension => version_dependent = true,
                    Reserved::No => {}
                }
            }
            let c;
            let q = if has_dots {
                c = clean_bytes(os, b);
                &c[..]
            } else {
                b
            };
            if q == b".." || q.starts_with(b"..\\") {
                return Some(false);
            }
            if version_dependent { None } else { Some(true) }
        }
    }
}

fn same_word(os: Goos, a: &[u8], b: &[u8]) -> bool {
    match os {
        Goos::Unix => a == b,
        // strings.EqualFold: Unicode simple case folding.
        Goos::Windows => match (core::str::from_utf8(a), core::str::from_utf8(b)) {
            (Ok(x), Ok(y)) => equal_fold(x, y),
            _ => a == b,
        },
    }
}

/// `strings.EqualFold` for valid UTF-8: compares characters under simple
/// case folding (approximated by mapping both sides to lowercase, then to
/// uppercase, character by character when the mapping is one character).
fn equal_fold(a: &str, b: &str) -> bool {
    let fold = |c: char| {
        let mut l = c.to_lowercase();
        let lc = match (l.next(), l.next()) {
            (Some(x), None) => x,
            _ => c,
        };
        let mut u = lc.to_uppercase();
        match (u.next(), u.next()) {
            (Some(x), None) => x,
            _ => lc,
        }
    };
    a.chars().count() == b.chars().count() && a.chars().zip(b.chars()).all(|(x, y)| x == y || fold(x) == fold(y))
}

/// `filepath.Rel(base, targ)`.
pub fn rel(os: Goos, basepath: &str, targpath: &str) -> Result<String, RelError> {
    let sep = separator(os);
    let base_vol_len = volume_name_len(os, basepath.as_bytes());
    let targ_vol_len = volume_name_len(os, targpath.as_bytes());
    let base_vol = from_slash(os, basepath.as_bytes()[..base_vol_len].to_vec());
    let targ_vol = from_slash(os, targpath.as_bytes()[..targ_vol_len].to_vec());
    let base_c = clean_bytes(os, basepath.as_bytes());
    let targ_c = clean_bytes(os, targpath.as_bytes());
    if same_word(os, &targ_c, &base_c) {
        return Ok(String::from("."));
    }
    let mut base: &[u8] = &base_c[base_vol.len()..];
    let targ: &[u8] = &targ_c[targ_vol.len()..];
    let sep_buf = [sep];
    if base == b"." {
        base = b"";
    } else if base.is_empty() && volume_name_len(os, &base_vol) > 2 {
        base = &sep_buf;
    }
    let base_slashed = base.first() == Some(&sep);
    let targ_slashed = targ.first() == Some(&sep);
    if base_slashed != targ_slashed || !same_word(os, &base_vol, &targ_vol) {
        return Err(RelError);
    }
    let (bl, tl) = (base.len(), targ.len());
    let (mut b0, mut bi, mut t0, mut ti) = (0, 0, 0, 0);
    loop {
        while bi < bl && base[bi] != sep {
            bi += 1;
        }
        while ti < tl && targ[ti] != sep {
            ti += 1;
        }
        if !same_word(os, &targ[t0..ti], &base[b0..bi]) {
            break;
        }
        if bi < bl {
            bi += 1;
        }
        if ti < tl {
            ti += 1;
        }
        b0 = bi;
        t0 = ti;
    }
    if &base[b0..bi] == b".." {
        return Err(RelError);
    }
    if b0 != bl {
        let seps = base[b0..bl].iter().filter(|&&c| c == sep).count();
        let mut buf: Vec<u8> = b"..".to_vec();
        for _ in 0..seps {
            buf.push(sep);
            buf.extend_from_slice(b"..");
        }
        if t0 != tl {
            buf.push(sep);
            buf.extend_from_slice(&targ[t0..]);
        }
        return Ok(text(buf));
    }
    Ok(text(targ[t0..].to_vec()))
}
