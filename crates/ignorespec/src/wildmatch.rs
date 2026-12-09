//! A line-for-line port of git's `wildmatch.c` (git 2.43 to 2.52).
//!
//! The port keeps git's control flow on purpose, including the parts that
//! look like bugs, because the goal is to answer exactly as git does:
//!
//! - With [`CASEFOLD`], the text byte is lowercased but a byte after `\` and
//!   a single byte inside `[...]` are compared as written, so `\A` and `[A]`
//!   never match anything while `[a]` matches `a` and `A`. Ranges and
//!   `[:upper:]` do fold.
//! - `[:space:]` uses git's own ctype table: tab, LF, CR and space, but not
//!   vertical tab or form feed.
//! - `**` counts as "any number of directories" only when it is a whole
//!   path segment of the pattern string it is handed. Callers that strip a
//!   literal prefix first (git's `match_pathname` does) therefore turn
//!   `a**/b` into a real `**/` (see `SPEC.md`, rule 4.3).
//!
//! C strings end at NUL; [`at`] returns 0 past the end so the port can read
//! one byte beyond a slice exactly where the C code reads the terminator.

/// `WM_CASEFOLD`: ASCII case-insensitive matching (git's `core.ignoreCase`).
pub const CASEFOLD: u32 = 1;
/// `WM_PATHNAME`: `*`, `?` and `[...]` do not match `/`; `**` does.
pub const PATHNAME: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum R {
    Match,
    NoMatch,
    AbortAll,
    AbortToStarStar,
}

#[inline(always)]
fn at(s: &[u8], i: usize) -> u8 {
    if i < s.len() { s[i] } else { 0 }
}

/// git's `sane_ctype` classes (ctype.c). Bytes >= 0x80 belong to no class.
pub(crate) mod ctype {
    #[inline]
    pub fn is_glob_special(c: u8) -> bool {
        matches!(c, b'*' | b'?' | b'[' | b'\\')
    }
    #[inline]
    pub fn is_upper(c: u8) -> bool {
        c.is_ascii_uppercase()
    }
    #[inline]
    pub fn is_lower(c: u8) -> bool {
        c.is_ascii_lowercase()
    }
    #[inline]
    pub fn to_lower(c: u8) -> u8 {
        c.to_ascii_lowercase()
    }
    #[inline]
    pub fn to_upper(c: u8) -> u8 {
        c.to_ascii_uppercase()
    }
    /// git's `isspace`: `\t`, `\n`, `\r`, space. Not `\v`, not `\f`.
    #[inline]
    pub fn is_space(c: u8) -> bool {
        matches!(c, b'\t' | b'\n' | b'\r' | b' ')
    }
    #[inline]
    pub fn is_blank(c: u8) -> bool {
        c == b' ' || c == b'\t'
    }
    #[inline]
    pub fn is_cntrl(c: u8) -> bool {
        c < 0x20 || c == 0x7f
    }
    #[inline]
    pub fn is_print(c: u8) -> bool {
        (0x20..=0x7e).contains(&c)
    }
    #[inline]
    pub fn is_graph(c: u8) -> bool {
        (0x21..=0x7e).contains(&c)
    }
    #[inline]
    pub fn is_punct(c: u8) -> bool {
        c.is_ascii_punctuation()
    }
}
use ctype::*;

/// Classes accepted inside `[[:name:]]`.
fn class_matches(name: &[u8], t_ch: u8, flags: u32) -> Option<bool> {
    Some(match name {
        b"alnum" => t_ch.is_ascii_alphanumeric(),
        b"alpha" => t_ch.is_ascii_alphabetic(),
        b"blank" => is_blank(t_ch),
        b"cntrl" => is_cntrl(t_ch),
        b"digit" => t_ch.is_ascii_digit(),
        b"graph" => is_graph(t_ch),
        b"lower" => is_lower(t_ch),
        b"print" => is_print(t_ch),
        b"punct" => is_punct(t_ch),
        b"space" => is_space(t_ch),
        b"upper" => is_upper(t_ch) || (flags & CASEFOLD != 0 && is_lower(t_ch)),
        b"xdigit" => t_ch.is_ascii_hexdigit(),
        _ => return None,
    })
}

fn dowild(pat: &[u8], p0: usize, text: &[u8], t0: usize, flags: u32) -> R {
    let pattern = p0; // start of the pattern string of *this* call
    let mut p = p0;
    let mut t = t0;
    loop {
        let mut p_ch = at(pat, p);
        if p_ch == 0 {
            break;
        }
        let mut t_ch = at(text, t);
        if t_ch == 0 && p_ch != b'*' {
            return R::AbortAll;
        }
        if flags & CASEFOLD != 0 && is_upper(t_ch) {
            t_ch = to_lower(t_ch);
        }
        if flags & CASEFOLD != 0 && is_upper(p_ch) {
            p_ch = to_lower(p_ch);
        }
        match p_ch {
            b'\\' => {
                // Literal match with the following byte, compared as written.
                p += 1;
                p_ch = at(pat, p);
                if t_ch != p_ch {
                    return R::NoMatch;
                }
            }
            b'?' => {
                if flags & PATHNAME != 0 && t_ch == b'/' {
                    return R::NoMatch;
                }
            }
            b'*' => {
                let match_slash;
                p += 1;
                if at(pat, p) == b'*' {
                    let prev_p = p as isize - 2;
                    loop {
                        p += 1;
                        if at(pat, p) != b'*' {
                            break;
                        }
                    }
                    if flags & PATHNAME == 0 {
                        match_slash = true;
                    } else if (prev_p < pattern as isize || pat[prev_p as usize] == b'/')
                        && (at(pat, p) == 0
                            || at(pat, p) == b'/'
                            || (at(pat, p) == b'\\' && at(pat, p + 1) == b'/'))
                    {
                        if at(pat, p) == b'/' && dowild(pat, p + 1, text, t, flags) == R::Match {
                            return R::Match;
                        }
                        match_slash = true;
                    } else {
                        match_slash = false;
                    }
                } else {
                    match_slash = flags & PATHNAME == 0;
                }
                if at(pat, p) == 0 {
                    // Trailing "**" matches everything; trailing "*" only
                    // when no slash is left.
                    if !match_slash && text[t..].contains(&b'/') {
                        return R::NoMatch;
                    }
                    return R::Match;
                } else if !match_slash && at(pat, p) == b'/' {
                    // One asterisk followed by a slash matches the rest of
                    // this directory name; the slash is consumed below.
                    match text[t..].iter().position(|&c| c == b'/') {
                        None => return R::NoMatch,
                        Some(off) => {
                            t += off;
                            t += 1;
                            p += 1;
                            continue;
                        }
                    }
                }
                loop {
                    if t_ch == 0 {
                        break;
                    }
                    // Advance fast when the star is followed by a literal.
                    if !is_glob_special(at(pat, p)) {
                        let mut lit = at(pat, p);
                        if flags & CASEFOLD != 0 && is_upper(lit) {
                            lit = to_lower(lit);
                        }
                        loop {
                            t_ch = at(text, t);
                            if t_ch == 0 || !(match_slash || t_ch != b'/') {
                                break;
                            }
                            if flags & CASEFOLD != 0 && is_upper(t_ch) {
                                t_ch = to_lower(t_ch);
                            }
                            if t_ch == lit {
                                break;
                            }
                            t += 1;
                        }
                        if t_ch != lit {
                            return R::NoMatch;
                        }
                    }
                    let matched = dowild(pat, p, text, t, flags);
                    if matched != R::NoMatch {
                        if !match_slash || matched != R::AbortToStarStar {
                            return matched;
                        }
                    } else if !match_slash && t_ch == b'/' {
                        return R::AbortToStarStar;
                    }
                    t += 1;
                    t_ch = at(text, t);
                }
                return R::AbortAll;
            }
            b'[' => {
                p += 1;
                p_ch = at(pat, p);
                if p_ch == b'^' {
                    p_ch = b'!';
                }
                let negated = p_ch == b'!';
                if negated {
                    p += 1;
                    p_ch = at(pat, p);
                }
                let mut prev_ch: u8 = 0;
                let mut matched = false;
                loop {
                    // do { ... } while (prev_ch = p_ch, (p_ch = *++p) != ']')
                    'body: {
                        if p_ch == 0 {
                            return R::AbortAll;
                        }
                        if p_ch == b'\\' {
                            p += 1;
                            p_ch = at(pat, p);
                            if p_ch == 0 {
                                return R::AbortAll;
                            }
                            if t_ch == p_ch {
                                matched = true;
                            }
                        } else if p_ch == b'-'
                            && prev_ch != 0
                            && at(pat, p + 1) != 0
                            && at(pat, p + 1) != b']'
                        {
                            p += 1;
                            p_ch = at(pat, p);
                            if p_ch == b'\\' {
                                p += 1;
                                p_ch = at(pat, p);
                                if p_ch == 0 {
                                    return R::AbortAll;
                                }
                            }
                            if t_ch <= p_ch && t_ch >= prev_ch {
                                matched = true;
                            } else if flags & CASEFOLD != 0 && is_lower(t_ch) {
                                let up = to_upper(t_ch);
                                if up <= p_ch && up >= prev_ch {
                                    matched = true;
                                }
                            }
                            p_ch = 0; // makes prev_ch 0: no range may follow
                        } else if p_ch == b'[' && at(pat, p + 1) == b':' {
                            p += 2;
                            let s = p;
                            loop {
                                p_ch = at(pat, p);
                                if p_ch == 0 || p_ch == b']' {
                                    break;
                                }
                                p += 1;
                            }
                            if p_ch == 0 {
                                return R::AbortAll;
                            }
                            let i = p as isize - s as isize - 1;
                            if i < 0 || pat[p - 1] != b':' {
                                // No ":]": the '[' is an ordinary member.
                                p = s - 2;
                                p_ch = b'[';
                                if t_ch == p_ch {
                                    matched = true;
                                }
                                break 'body;
                            }
                            match class_matches(&pat[s..s + i as usize], t_ch, flags) {
                                None => return R::AbortAll,
                                Some(true) => matched = true,
                                Some(false) => {}
                            }
                            p_ch = 0;
                        } else if t_ch == p_ch {
                            matched = true;
                        }
                    }
                    prev_ch = p_ch;
                    p += 1;
                    p_ch = at(pat, p);
                    if p_ch == b']' {
                        break;
                    }
                }
                if matched == negated || (flags & PATHNAME != 0 && t_ch == b'/') {
                    return R::NoMatch;
                }
            }
            _ => {
                if t_ch != p_ch {
                    return R::NoMatch;
                }
            }
        }
        t += 1;
        p += 1;
    }
    if at(text, t) != 0 {
        R::NoMatch
    } else {
        R::Match
    }
}

/// git's `wildmatch(pattern, text, flags) == WM_MATCH`.
///
/// Both slices are treated as C strings: matching stops at the first NUL
/// byte. Patterns produced by [`crate::Pattern`] never contain NUL.
pub fn wildmatch(pattern: &[u8], text: &[u8], flags: u32) -> bool {
    let pattern = cut_nul(pattern);
    let text = cut_nul(text);
    dowild(pattern, 0, text, 0, flags) == R::Match
}

#[inline]
pub(crate) fn cut_nul(s: &[u8]) -> &[u8] {
    match s.iter().position(|&c| c == 0) {
        Some(i) => &s[..i],
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(p: &str, t: &str) -> bool {
        wildmatch(p.as_bytes(), t.as_bytes(), PATHNAME)
    }

    #[test]
    fn basics() {
        assert!(m("foo", "foo"));
        assert!(!m("foo", "bar"));
        assert!(m("*", "foo"));
        assert!(!m("*", "foo/bar"));
        assert!(m("**", "foo/bar"));
        assert!(m("**/foo", "foo"));
        assert!(m("**/foo", "a/b/foo"));
        assert!(m("a/**/b", "a/b"));
        assert!(m("a/**/b", "a/x/y/b"));
        assert!(!m("a/**/b", "ab"));
        assert!(m("a/**", "a/b/c"));
        assert!(!m("a/**", "a"));
        assert!(m("*/b", "a/b"));
        assert!(!m("*/b", "a/c/b"));
        assert!(m("[ab]", "a"));
        assert!(!m("[!ab]", "a"));
        assert!(m("[^ab]", "c"));
        assert!(m("[]]", "]"));
        assert!(m("[a-]", "-"));
        assert!(m("[[:alpha:]]", "q"));
        assert!(!m("[[:space:]]", "\x0b"));
        assert!(m("[[:space:]]", "\r"));
        assert!(!m("a\\", "a"));
        assert!(!m("[a", "a"));
        assert!(m("\\*", "*"));
        assert!(!m("?", "/"));
        assert!(!m("[/]", "/"));
    }

    #[test]
    fn casefold_quirks() {
        let f = PATHNAME | CASEFOLD;
        assert!(wildmatch(b"ABC", b"abc", f));
        assert!(wildmatch(b"[a]", b"A", f));
        assert!(!wildmatch(b"[A]", b"A", f));
        assert!(!wildmatch(b"\\A", b"A", f));
        assert!(wildmatch(b"[A-Z]", b"q", f));
        assert!(wildmatch(b"[[:upper:]]", b"q", f));
    }
}
