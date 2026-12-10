//! Node.js 22 `path.posix` and `path.win32`.
//!
//! JavaScript strings are UTF-16, and `path.win32` slices and case-folds by
//! code unit, so these models work on UTF-16 code units. `resolve` takes the
//! current directory as an argument instead of calling `process.cwd()`; on
//! win32, drives other than the current one resolve to their root (no
//! `=D:` environment entries).

use alloc::string::String;
use alloc::vec::Vec;

type U = Vec<u16>;

const SLASH: u16 = b'/' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const DOT: u16 = b'.' as u16;
const COLON: u16 = b':' as u16;

fn u(s: &str) -> U {
    s.encode_utf16().collect()
}

fn s(v: &[u16]) -> String {
    String::from_utf16_lossy(v)
}

fn cat(parts: &[&[u16]]) -> U {
    parts.concat()
}

fn is_sep(c: u16) -> bool {
    c == SLASH || c == BACKSLASH
}

fn is_posix_sep(c: u16) -> bool {
    c == SLASH
}

fn last_index_of(v: &[u16], c: u16) -> isize {
    v.iter().rposition(|&x| x == c).map_or(-1, |i| i as isize)
}

fn index_of(v: &[u16], c: u16, from: usize) -> isize {
    v.iter().skip(from).position(|&x| x == c).map_or(-1, |i| (i + from) as isize)
}

fn lower(v: &[u16]) -> U {
    u(&s(v).to_lowercase())
}

/// `normalizeString(path, allowAboveRoot, separator, isPathSeparator)`.
fn normalize_string(path: &[u16], allow_above_root: bool, sep: u16, is_sep: fn(u16) -> bool) -> U {
    let mut res: U = Vec::new();
    let mut last_segment_length: isize = 0;
    let mut last_slash: isize = -1;
    let mut dots: i32 = 0;
    let mut code: u16 = 0;
    let n = path.len();
    let mut i = 0usize;
    while i <= n {
        if i < n {
            code = path[i];
        } else if is_sep(code) {
            break;
        } else {
            code = SLASH;
        }
        if is_sep(code) {
            if last_slash == i as isize - 1 || dots == 1 {
                // no-op
            } else if dots == 2 {
                let rl = res.len();
                if rl < 2 || last_segment_length != 2 || res[rl - 1] != DOT || res[rl - 2] != DOT {
                    if rl > 2 {
                        let last_slash_index = rl as isize - last_segment_length - 1;
                        if last_slash_index == -1 {
                            res.clear();
                            last_segment_length = 0;
                        } else {
                            res.truncate(last_slash_index as usize);
                            last_segment_length = res.len() as isize - 1 - last_index_of(&res, sep);
                        }
                        last_slash = i as isize;
                        dots = 0;
                        i += 1;
                        continue;
                    } else if rl != 0 {
                        res.clear();
                        last_segment_length = 0;
                        last_slash = i as isize;
                        dots = 0;
                        i += 1;
                        continue;
                    }
                }
                if allow_above_root {
                    if !res.is_empty() {
                        res.push(sep);
                    }
                    res.extend_from_slice(&[DOT, DOT]);
                    last_segment_length = 2;
                }
            } else {
                let seg = &path[(last_slash + 1) as usize..i];
                if !res.is_empty() {
                    res.push(sep);
                }
                res.extend_from_slice(seg);
                last_segment_length = i as isize - last_slash - 1;
            }
            last_slash = i as isize;
            dots = 0;
        } else if code == DOT && dots != -1 {
            dots += 1;
        } else {
            dots = -1;
        }
        i += 1;
    }
    res
}

/// `path.posix`.
pub mod posix {
    use super::*;

    /// `path.posix.normalize(p)`.
    pub fn normalize(p: &str) -> String {
        s(&normalize_u(&u(p)))
    }

    fn normalize_u(p: &[u16]) -> U {
        if p.is_empty() {
            return u(".");
        }
        let abs = p[0] == SLASH;
        let trailing = p[p.len() - 1] == SLASH;
        let mut path = normalize_string(p, !abs, SLASH, is_posix_sep);
        if path.is_empty() {
            if abs {
                return u("/");
            }
            return u(if trailing { "./" } else { "." });
        }
        if trailing {
            path.push(SLASH);
        }
        if abs { cat(&[&[SLASH], &path]) } else { path }
    }

    /// `path.posix.isAbsolute(p)`.
    pub fn is_absolute(p: &str) -> bool {
        p.starts_with('/')
    }

    /// `path.posix.join(...parts)`: joins with `/` and normalizes; an
    /// absolute part does not discard the parts before it.
    pub fn join(parts: &[&str]) -> String {
        let nonempty: Vec<&str> = parts.iter().copied().filter(|p| !p.is_empty()).collect();
        if nonempty.is_empty() {
            return String::from(".");
        }
        normalize(&nonempty.join("/"))
    }

    /// `path.posix.resolve(...parts)` with `process.cwd()` = `cwd`: the
    /// rightmost absolute part wins.
    pub fn resolve(cwd: &str, parts: &[&str]) -> String {
        s(&resolve_u(cwd, parts))
    }

    fn resolve_u(cwd: &str, parts: &[&str]) -> U {
        if parts.is_empty() || (parts.len() == 1 && (parts[0].is_empty() || parts[0] == ".")) {
            let c = u(cwd);
            if c.first() == Some(&SLASH) {
                return c;
            }
        }
        let mut resolved: U = Vec::new();
        let mut abs = false;
        for p in parts.iter().rev() {
            if abs {
                break;
            }
            if p.is_empty() {
                continue;
            }
            resolved = cat(&[&u(p), &[SLASH], &resolved]);
            abs = p.starts_with('/');
        }
        if !abs {
            resolved = cat(&[&u(cwd), &[SLASH], &resolved]);
            abs = cwd.starts_with('/');
        }
        let r = normalize_string(&resolved, !abs, SLASH, is_posix_sep);
        if abs {
            return cat(&[&[SLASH], &r]);
        }
        if r.is_empty() { u(".") } else { r }
    }

    /// `path.posix.relative(from, to)` with `process.cwd()` = `cwd`.
    pub fn relative(cwd: &str, from: &str, to: &str) -> String {
        if from == to {
            return String::new();
        }
        let from = resolve_u(cwd, &[from]);
        let to = resolve_u(cwd, &[to]);
        if from == to {
            return String::new();
        }
        let from_start = 1usize;
        let from_end = from.len();
        let from_len = from_end - from_start;
        let to_start = 1usize;
        let to_len = to.len() - to_start;
        let length = from_len.min(to_len);
        let mut last_common_sep: isize = -1;
        let mut i = 0usize;
        while i < length {
            let fc = from[from_start + i];
            if fc != to[to_start + i] {
                break;
            } else if fc == SLASH {
                last_common_sep = i as isize;
            }
            i += 1;
        }
        if i == length {
            if to_len > length {
                if to[to_start + i] == SLASH {
                    return s(&to[to_start + i + 1..]);
                }
                if i == 0 {
                    return s(&to[to_start + i..]);
                }
            } else if from_len > length {
                if from[from_start + i] == SLASH {
                    last_common_sep = i as isize;
                } else if i == 0 {
                    last_common_sep = 0;
                }
            }
        }
        let mut out: U = Vec::new();
        let mut j = (from_start as isize + last_common_sep + 1) as usize;
        while j <= from_end {
            if j == from_end || from[j] == SLASH {
                if out.is_empty() {
                    out.extend_from_slice(&[DOT, DOT]);
                } else {
                    out.extend_from_slice(&[SLASH, DOT, DOT]);
                }
            }
            j += 1;
        }
        let tail = &to[((to_start as isize) + last_common_sep) as usize..];
        s(&cat(&[&out, tail]))
    }
}

/// `path.win32`.
pub mod win32 {
    use super::*;

    const RESERVED: [&str; 28] = [
        "CON",
        "PRN",
        "AUX",
        "NUL",
        "COM1",
        "COM2",
        "COM3",
        "COM4",
        "COM5",
        "COM6",
        "COM7",
        "COM8",
        "COM9",
        "LPT1",
        "LPT2",
        "LPT3",
        "LPT4",
        "LPT5",
        "LPT6",
        "LPT7",
        "LPT8",
        "LPT9",
        "COM\u{b9}",
        "COM\u{b2}",
        "COM\u{b3}",
        "LPT\u{b9}",
        "LPT\u{b2}",
        "LPT\u{b3}",
    ];

    /// `isWindowsReservedName(path, colonIndex)`: `path.slice(0, colonIndex)`
    /// upper-cased is a device name. `colonIndex` -1 slices off the last
    /// code unit, as JavaScript does.
    fn is_reserved(path: &[u16], colon_index: isize) -> bool {
        let end = if colon_index < 0 {
            (path.len() as isize + colon_index).max(0) as usize
        } else {
            (colon_index as usize).min(path.len())
        };
        let part = &path[..end];
        // A slice ending in half a surrogate pair is never a device name.
        if part.last().is_some_and(|&c| (0xd800..0xdc00).contains(&c)) {
            return false;
        }
        let up = s(part).to_uppercase();
        RESERVED.contains(&up.as_str())
    }

    fn is_device_root(c: u16) -> bool {
        (b'A' as u16..=b'Z' as u16).contains(&c) || (b'a' as u16..=b'z' as u16).contains(&c)
    }

    /// The UNC / device root scan shared by `resolve` and `normalize`:
    /// returns (firstPart, last, j) when `\\first\second` matched.
    fn unc_scan(path: &[u16]) -> Option<(U, usize, usize)> {
        let len = path.len();
        let mut j = 2;
        let mut last = j;
        while j < len && !is_sep(path[j]) {
            j += 1;
        }
        if j < len && j != last {
            let first = path[last..j].to_vec();
            last = j;
            while j < len && is_sep(path[j]) {
                j += 1;
            }
            if j < len && j != last {
                last = j;
                while j < len && !is_sep(path[j]) {
                    j += 1;
                }
                if j == len || j != last {
                    return Some((first, last, j));
                }
            }
        }
        None
    }

    /// `path.win32.resolve(...parts)` with `process.cwd()` = `cwd`.
    pub fn resolve(cwd: &str, parts: &[&str]) -> String {
        s(&resolve_u(cwd, parts))
    }

    fn resolve_u(cwd: &str, parts: &[&str]) -> U {
        let mut resolved_device: U = Vec::new();
        let mut resolved_tail: U = Vec::new();
        let mut resolved_abs = false;
        let mut i = parts.len() as isize - 1;
        while i >= -1 {
            let path: U;
            if i >= 0 {
                path = u(parts[i as usize]);
                if path.is_empty() {
                    i -= 1;
                    continue;
                }
            } else if resolved_device.is_empty() {
                let c = u(cwd);
                if parts.is_empty()
                    || (parts.len() == 1
                        && (parts[0].is_empty() || parts[0] == ".")
                        && c.first().is_some_and(|&x| is_sep(x)))
                {
                    // Node replaces `/` with `\` here on non-Windows hosts.
                    return c.iter().map(|&x| if x == SLASH { BACKSLASH } else { x }).collect();
                }
                path = c;
            } else {
                let c = u(cwd);
                let mismatch = lower(&c[..c.len().min(2)]) != lower(&resolved_device) && c.get(2) == Some(&BACKSLASH);
                path = if mismatch { cat(&[&resolved_device, &[BACKSLASH]]) } else { c };
            }
            let len = path.len();
            let mut root_end = 0usize;
            let mut device: U = Vec::new();
            let mut is_abs = false;
            let code = path[0];
            if len == 1 {
                if is_sep(code) {
                    root_end = 1;
                    is_abs = true;
                }
            } else if is_sep(code) {
                is_abs = true;
                if is_sep(path[1]) {
                    if let Some((first, last, j)) = unc_scan(&path) {
                        if first != u(".") && first != u("?") {
                            device = cat(&[&u("\\\\"), &first, &[BACKSLASH], &path[last..j]]);
                            root_end = j;
                        } else {
                            device = cat(&[&u("\\\\"), &first]);
                            root_end = 4;
                        }
                    }
                } else {
                    root_end = 1;
                }
            } else if is_device_root(code) && path[1] == COLON {
                device = path[..2].to_vec();
                root_end = 2;
                if len > 2 && is_sep(path[2]) {
                    is_abs = true;
                    root_end = 3;
                }
            }
            if !device.is_empty() {
                if !resolved_device.is_empty() {
                    if lower(&device) != lower(&resolved_device) {
                        i -= 1;
                        continue;
                    }
                } else {
                    resolved_device = device;
                }
            }
            if resolved_abs {
                if !resolved_device.is_empty() {
                    break;
                }
            } else {
                resolved_tail = cat(&[&path[root_end..], &[BACKSLASH], &resolved_tail]);
                resolved_abs = is_abs;
                if is_abs && !resolved_device.is_empty() {
                    break;
                }
            }
            i -= 1;
        }
        let tail = normalize_string(&resolved_tail, !resolved_abs, BACKSLASH, is_sep);
        if resolved_abs {
            cat(&[&resolved_device, &[BACKSLASH], &tail])
        } else {
            let r = cat(&[&resolved_device, &tail]);
            if r.is_empty() { u(".") } else { r }
        }
    }

    /// `path.win32.normalize(p)`, including the CVE-2024-36139 and
    /// CVE-2025-27210 guards (a relative result that would read as `C:x` or a
    /// device name gets a `.\` prefix).
    pub fn normalize(p: &str) -> String {
        s(&normalize_u(&u(p)))
    }

    fn normalize_u(path: &[u16]) -> U {
        let len = path.len();
        if len == 0 {
            return u(".");
        }
        let mut root_end = 0usize;
        let mut device: Option<U> = None;
        let mut is_abs = false;
        let code = path[0];
        if len == 1 {
            return if is_posix_sep(code) { u("\\") } else { path.to_vec() };
        }
        if is_sep(code) {
            is_abs = true;
            if is_sep(path[1]) {
                if let Some((first, last, j)) = unc_scan(path) {
                    if first == u(".") || first == u("?") {
                        device = Some(cat(&[&u("\\\\"), &first]));
                        root_end = 4;
                        let colon_index = index_of(path, COLON, 0);
                        let end = ((colon_index + 1) as usize).max(4);
                        let possible = if end > 4 { &path[4..end.min(len)] } else { &path[0..0] };
                        if is_reserved(possible, possible.len() as isize - 1) {
                            device = Some(cat(&[&u("\\\\?\\"), possible]));
                            root_end = 4 + possible.len();
                        }
                    } else if j == len {
                        return cat(&[&u("\\\\"), &first, &[BACKSLASH], &path[last..], &[BACKSLASH]]);
                    } else {
                        device = Some(cat(&[&u("\\\\"), &first, &[BACKSLASH], &path[last..j]]));
                        root_end = j;
                    }
                }
            } else {
                root_end = 1;
            }
        } else {
            let colon_index = index_of(path, COLON, 0);
            if colon_index > 0 {
                if is_device_root(code) && colon_index == 1 {
                    device = Some(path[..2].to_vec());
                    root_end = 2;
                    if len > 2 && is_sep(path[2]) {
                        is_abs = true;
                        root_end = 3;
                    }
                } else if is_reserved(path, colon_index) {
                    device = Some(path[..colon_index as usize + 1].to_vec());
                    root_end = colon_index as usize + 1;
                }
            }
        }
        let mut tail =
            if root_end < len { normalize_string(&path[root_end..], !is_abs, BACKSLASH, is_sep) } else { Vec::new() };
        if tail.is_empty() && !is_abs {
            tail = u(".");
        }
        if !tail.is_empty() && is_sep(path[len - 1]) {
            tail.push(BACKSLASH);
        }
        if !is_abs && device.is_none() && path.contains(&COLON) {
            if tail.len() >= 2 && is_device_root(tail[0]) && tail[1] == COLON {
                return cat(&[&u(".\\"), &tail]);
            }
            let mut index = index_of(path, COLON, 0);
            loop {
                let ix = index as usize;
                if ix == len - 1 || is_sep(path[ix + 1]) {
                    return cat(&[&u(".\\"), &tail]);
                }
                index = index_of(path, COLON, ix + 1);
                if index == -1 {
                    break;
                }
            }
        }
        let colon_index = index_of(path, COLON, 0);
        if is_reserved(path, colon_index) {
            return cat(&[&u(".\\"), device.as_deref().unwrap_or(&[]), &tail]);
        }
        match device {
            None => {
                if is_abs {
                    cat(&[&[BACKSLASH], &tail])
                } else {
                    tail
                }
            }
            Some(d) => {
                if is_abs {
                    cat(&[&d, &[BACKSLASH], &tail])
                } else {
                    cat(&[&d, &tail])
                }
            }
        }
    }

    /// `path.win32.isAbsolute(p)`: `\x`, `/x` and `C:\x` are absolute.
    pub fn is_absolute(p: &str) -> bool {
        let v = u(p);
        match v.len() {
            0 => false,
            n => is_sep(v[0]) || (n > 2 && is_device_root(v[0]) && v[1] == COLON && is_sep(v[2])),
        }
    }

    /// `path.win32.join(...parts)`: joins with `\` and normalizes; an
    /// absolute part (`C:\x`, `\x`) does not discard the parts before it.
    pub fn join(parts: &[&str]) -> String {
        let nonempty: Vec<U> = parts.iter().filter(|p| !p.is_empty()).map(|p| u(p)).collect();
        if nonempty.is_empty() {
            return String::from(".");
        }
        let first = &nonempty[0];
        let mut joined: U = Vec::new();
        for (k, p) in nonempty.iter().enumerate() {
            if k > 0 {
                joined.push(BACKSLASH);
            }
            joined.extend_from_slice(p);
        }
        let mut needs_replace = true;
        let mut slash_count = 0usize;
        if is_sep(first[0]) {
            slash_count += 1;
            if first.len() > 1 && is_sep(first[1]) {
                slash_count += 1;
                if first.len() > 2 {
                    if is_sep(first[2]) {
                        slash_count += 1;
                    } else {
                        needs_replace = false;
                    }
                }
            }
        }
        if needs_replace {
            while slash_count < joined.len() && is_sep(joined[slash_count]) {
                slash_count += 1;
            }
            if slash_count >= 2 {
                joined = cat(&[&[BACKSLASH], &joined[slash_count..]]);
            }
        }
        // Parts split on backslash only (forward slashes stay inside parts).
        let reserved_part = joined.split(|&c| c == BACKSLASH).filter(|p| !p.is_empty()).any(|p| {
            let ci = index_of(p, COLON, 0);
            ci != -1 && is_reserved(p, ci)
        });
        if reserved_part {
            return s(&joined.iter().map(|&c| if c == SLASH { BACKSLASH } else { c }).collect::<U>());
        }
        s(&normalize_u(&joined))
    }

    /// `path.win32.relative(from, to)` with `process.cwd()` = `cwd`.
    pub fn relative(cwd: &str, from: &str, to: &str) -> String {
        if from == to {
            return String::new();
        }
        let from_orig = resolve_u(cwd, &[from]);
        let to_orig = resolve_u(cwd, &[to]);
        if from_orig == to_orig {
            return String::new();
        }
        let from = lower(&from_orig);
        let to = lower(&to_orig);
        if from == to {
            return String::new();
        }
        if from_orig.len() != from.len() || to_orig.len() != to.len() {
            let mut fs: Vec<&[u16]> = from_orig.split(|&c| c == BACKSLASH).collect();
            let mut ts: Vec<&[u16]> = to_orig.split(|&c| c == BACKSLASH).collect();
            if fs.last().is_some_and(|x| x.is_empty()) {
                fs.pop();
            }
            if ts.last().is_some_and(|x| x.is_empty()) {
                ts.pop();
            }
            let (fl, tl) = (fs.len(), ts.len());
            let length = fl.min(tl);
            let mut i = 0;
            while i < length {
                if lower(fs[i]) != lower(ts[i]) {
                    break;
                }
                i += 1;
            }
            let join = |v: &[&[u16]]| -> U {
                let mut out = Vec::new();
                for (k, p) in v.iter().enumerate() {
                    if k > 0 {
                        out.push(BACKSLASH);
                    }
                    out.extend_from_slice(p);
                }
                out
            };
            if i == 0 {
                return s(&to_orig);
            } else if i == length {
                if tl > length {
                    return s(&join(&ts[i..]));
                }
                if fl > length {
                    let mut out = u(&"..\\".repeat(fl - 1 - i));
                    out.extend_from_slice(&[DOT, DOT]);
                    return s(&out);
                }
                return String::new();
            }
            let mut out = u(&"..\\".repeat(fl - i));
            out.extend_from_slice(&join(&ts[i..]));
            return s(&out);
        }
        let mut from_start = 0usize;
        while from_start < from.len() && from[from_start] == BACKSLASH {
            from_start += 1;
        }
        let mut from_end = from.len();
        while from_end > from_start + 1 && from[from_end - 1] == BACKSLASH {
            from_end -= 1;
        }
        let from_len = from_end - from_start;
        let mut to_start = 0usize;
        while to_start < to.len() && to[to_start] == BACKSLASH {
            to_start += 1;
        }
        let mut to_end = to.len();
        while to_end > to_start + 1 && to[to_end - 1] == BACKSLASH {
            to_end -= 1;
        }
        let to_len = to_end - to_start;
        let length = from_len.min(to_len);
        let mut last_common_sep: isize = -1;
        let mut i = 0usize;
        while i < length {
            let fc = from[from_start + i];
            if fc != to[to_start + i] {
                break;
            } else if fc == BACKSLASH {
                last_common_sep = i as isize;
            }
            i += 1;
        }
        if i != length {
            if last_common_sep == -1 {
                return s(&to_orig);
            }
        } else {
            if to_len > length {
                if to[to_start + i] == BACKSLASH {
                    return s(&to_orig[to_start + i + 1..]);
                }
                if i == 2 {
                    return s(&to_orig[to_start + i..]);
                }
            }
            if from_len > length {
                if from[from_start + i] == BACKSLASH {
                    last_common_sep = i as isize;
                } else if i == 2 {
                    last_common_sep = 3;
                }
            }
            if last_common_sep == -1 {
                last_common_sep = 0;
            }
        }
        let mut out: U = Vec::new();
        let mut j = (from_start as isize + last_common_sep + 1) as usize;
        while j <= from_end {
            if j == from_end || from[j] == BACKSLASH {
                if out.is_empty() {
                    out.extend_from_slice(&[DOT, DOT]);
                } else {
                    out.extend_from_slice(&[BACKSLASH, DOT, DOT]);
                }
            }
            j += 1;
        }
        let mut ts = (to_start as isize + last_common_sep) as usize;
        if !out.is_empty() {
            return s(&cat(&[&out, &to_orig[ts..to_end]]));
        }
        if to_orig.get(ts) == Some(&BACKSLASH) {
            ts += 1;
        }
        s(&to_orig[ts..to_end])
    }
}
