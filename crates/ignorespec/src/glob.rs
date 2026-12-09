//! bash's pathname expansion, as bash 5.3 (with its 20 patches) does it in
//! the C locale with `shopt -s globstar nullglob` (see `GLOB.md`).
//!
//! - [`expand`] is the whole answer for one word: what
//!   `for f in WORD; do printf '%s\n' "$f"; done` prints. It runs
//!   [`shell_words`] (brace expansion, then backslash quoting, giving
//!   literal words and patterns) and [`glob_pattern`] on each pattern.
//! - [`glob_pattern`] is a faithful port of `lib/glob/glob.c`
//!   (`glob_filename`, `glob_vector`, the `GX_*` flags of `**`): the
//!   literal-segment shortcut through `lstat`, the dotfile and `.`/`..`
//!   rules, `**` recursion that does not follow symbolic links to
//!   directories, `dir/**` listing `dir/` itself, and bash's result order.
//! - [`strmatch`] is a port of bash's own matcher (`lib/glob/sm_loop.c`,
//!   single-byte path): `*`, `?`, bracket expressions with `!` and `^`,
//!   ranges in byte order (`globasciiranges`), the C-locale classes plus
//!   `[:word:]`, equivalence classes and collating symbols, backslash
//!   escapes, and bash's corner cases (an unterminated `[` matches itself,
//!   a reversed range is skipped, an unknown class matches nothing).
//! - [`brace_expand`] is a port of `braces.c`: `{a,b}`, nesting, and
//!   sequences `{1..10..2}`, `{01..10}`, `{a..e}`.
//! - [`Glob`] decides one path at a time without listing a tree, for
//!   filters and walkers. It agrees with [`glob_pattern`] on every recorded
//!   pattern without a `..` segment.
//!
//! The file system is a [`Tree`]: [`MemTree`] in memory, or `FsTree` (feature
//! `std`) for a real directory. Words are shell source without quotes, `$`
//! or `~`: a backslash quotes the next byte. The `extglob` operators and
//! locales other than C are out of scope.

use alloc::vec::Vec;

/// `FNM_PATHNAME`: wildcards and brackets do not match `/`.
pub const PATHNAME: u32 = 1;
/// `FNM_PERIOD`: a leading `.` must be matched by a literal `.`.
pub const PERIOD: u32 = 2;
/// `FNM_DOTDOT`: wildcards never match a leading `.` or `..`.
pub const DOTDOT: u32 = 4;
/// `FNM_CASEFOLD`: ASCII case-insensitive (`nocaseglob`).
pub const CASEFOLD: u32 = 8;

#[inline]
fn at(s: &[u8], i: usize) -> u8 {
    s.get(i).copied().unwrap_or(0)
}

#[inline]
fn fold(c: u8, flags: u32) -> u8 {
    if flags & CASEFOLD != 0 {
        c.to_ascii_lowercase()
    } else {
        c
    }
}

/// `SDOT_OR_DOTDOT`: the string at `n` is `.` or `..`.
fn sdot(s: &[u8], n: usize) -> bool {
    at(s, n) == b'.' && (n + 1 >= s.len() || (at(s, n + 1) == b'.' && n + 2 >= s.len()))
}

/// `PDOT_OR_DOTDOT`: `.` or `..` followed by `/` or the end.
fn pdot(s: &[u8], n: usize) -> bool {
    let sep = |i: usize| i >= s.len() || s[i] == b'/';
    at(s, n) == b'.' && (sep(n + 1) || (at(s, n + 1) == b'.' && sep(n + 2)))
}

/// Does `string` match `pattern`? bash's `strmatch` with the given flags.
pub fn strmatch(pattern: &[u8], string: &[u8], flags: u32) -> bool {
    let pattern = &pattern[..pattern
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(pattern.len())];
    gmatch(string, 0, 0, pattern, 0, None, flags)
}

/// Where a recursive call stopped at the next `*` (glibc's trick, kept so
/// that the control flow is bash's).
struct Ends {
    pattern: Option<usize>,
    string: usize,
}

#[allow(clippy::too_many_arguments)]
fn gmatch(
    s: &[u8],
    string: usize,
    mut n: usize,
    pat: &[u8],
    mut p: usize,
    mut ends: Option<&mut Ends>,
    flags: u32,
) -> bool {
    let se = s.len();
    let pe = pat.len();
    let leading = |n: usize| n == string || (flags & PATHNAME != 0 && n > 0 && s[n - 1] == b'/');
    let dotdot = |n: usize| {
        (n == string && sdot(s, n))
            || (flags & PATHNAME != 0 && n > string && s[n - 1] == b'/' && pdot(s, n))
    };
    while p < pe {
        let c = fold(pat[p], flags);
        p += 1;
        let sc = if n < se { s[n] } else { 0 };
        match c {
            b'?' => {
                if n >= se
                    || (flags & PATHNAME != 0 && sc == b'/')
                    || (flags & PERIOD != 0 && sc == b'.' && leading(n))
                    || (flags & DOTDOT != 0 && dotdot(n))
                {
                    return false;
                }
            }
            b'\\' => {
                if !(p == pe && sc == b'\\' && n + 1 == se) {
                    if p == pe {
                        return false;
                    }
                    let c = fold(pat[p], flags);
                    p += 1;
                    if n >= se || fold(sc, flags) != c {
                        return false;
                    }
                }
            }
            b'*' => {
                if let Some(e) = ends.as_deref_mut() {
                    e.pattern = Some(p - 1);
                    e.string = n;
                    return true;
                }
                if (flags & PERIOD != 0 && sc == b'.' && leading(n))
                    || (flags & DOTDOT != 0 && dotdot(n))
                {
                    return false;
                }
                if p == pe {
                    return true;
                }
                // collapse consecutive `*` and `?`; each `?` eats one byte
                let mut c = pat[p];
                p += 1;
                let mut sc = sc;
                while c == b'?' || c == b'*' {
                    if flags & PATHNAME != 0 && sc == b'/' {
                        return false;
                    }
                    if c == b'?' {
                        if n >= se {
                            return false;
                        }
                        n += 1;
                        sc = if n < se { s[n] } else { 0 };
                    }
                    if p == pe {
                        break;
                    }
                    c = pat[p];
                    p += 1;
                }
                if p == pe && (c == b'?' || c == b'*') {
                    return true;
                }
                if c == b'/' && flags & PATHNAME != 0 {
                    while n < se && s[n] != b'/' {
                        n += 1;
                    }
                    return n < se && gmatch(s, n + 1, n + 1, pat, p, None, flags);
                }
                let endp = if flags & PATHNAME != 0 {
                    s[n.min(se)..]
                        .iter()
                        .position(|&x| x == b'/')
                        .map_or(se, |k| n + k)
                } else {
                    se
                };
                let c1 = fold(if c == b'\\' { at(pat, p) } else { c }, flags);
                p -= 1;
                let mut end = Ends {
                    pattern: None,
                    string: 0,
                };
                let mut matched = false;
                while n < endp {
                    if c != b'[' && fold(s[n], flags) != c1 {
                        n += 1;
                        continue;
                    }
                    if gmatch(s, n, n, pat, p, Some(&mut end), flags & !(PERIOD | DOTDOT)) {
                        if end.pattern.is_none() {
                            return true;
                        }
                        matched = true;
                        break;
                    }
                    n += 1;
                }
                if matched {
                    if let Some(ep) = end.pattern {
                        p = ep;
                        n = end.string;
                        continue;
                    }
                }
                return false;
            }
            b'[' => {
                if n >= se
                    || (flags & PERIOD != 0 && sc == b'.' && leading(n))
                    || (sc == b'/' && flags & PATHNAME != 0)
                    || (flags & DOTDOT != 0 && dotdot(n))
                {
                    return false;
                }
                match brackmatch(pat, p, sc, flags) {
                    Some(np) => p = np,
                    None => return false,
                }
            }
            _ => {
                if n >= se || c != fold(sc, flags) {
                    return false;
                }
            }
        }
        n += 1;
    }
    n == se
}

/// `PARSE_SUBBRACKET`: `p` is at the `=`, `:` or `.` after a `[`; the
/// index of the closing `=]`, `:]` or `.]`.
fn parse_subbracket(pat: &[u8], mut p: usize, flags: u32) -> Option<usize> {
    let ty = at(pat, p);
    loop {
        p += 1;
        let c = at(pat, p);
        if c == 0 || (c == b'/' && flags & PATHNAME != 0) || (ty != b'.' && c == b']') {
            return None;
        }
        if c == ty && at(pat, p + 1) == b']' {
            return Some(p);
        }
    }
}

/// Collating symbol names of `collsyms.h` (POSIX portable character set).
const COLLSYMS: &[(&[u8], u8)] = &[
    (b"NUL", 0),
    (b"SOH", 1),
    (b"STX", 2),
    (b"ETX", 3),
    (b"EOT", 4),
    (b"ENQ", 5),
    (b"ACK", 6),
    (b"alert", 7),
    (b"BS", 8),
    (b"backspace", 8),
    (b"HT", 9),
    (b"tab", 9),
    (b"LF", 10),
    (b"newline", 10),
    (b"VT", 11),
    (b"vertical-tab", 11),
    (b"FF", 12),
    (b"form-feed", 12),
    (b"CR", 13),
    (b"carriage-return", 13),
    (b"SO", 14),
    (b"SI", 15),
    (b"DLE", 16),
    (b"DC1", 17),
    (b"DC2", 18),
    (b"DC3", 19),
    (b"DC4", 20),
    (b"NAK", 21),
    (b"SYN", 22),
    (b"ETB", 23),
    (b"CAN", 24),
    (b"EM", 25),
    (b"SUB", 26),
    (b"ESC", 27),
    (b"IS4", 28),
    (b"FS", 28),
    (b"IS3", 29),
    (b"GS", 29),
    (b"IS2", 30),
    (b"RS", 30),
    (b"IS1", 31),
    (b"US", 31),
    (b"space", b' '),
    (b"exclamation-mark", b'!'),
    (b"quotation-mark", b'"'),
    (b"number-sign", b'#'),
    (b"dollar-sign", b'$'),
    (b"percent-sign", b'%'),
    (b"ampersand", b'&'),
    (b"apostrophe", b'\''),
    (b"left-parenthesis", b'('),
    (b"right-parenthesis", b')'),
    (b"asterisk", b'*'),
    (b"plus-sign", b'+'),
    (b"comma", b','),
    (b"hyphen", b'-'),
    (b"hyphen-minus", b'-'),
    (b"minus", b'-'),
    (b"dash", b'-'),
    (b"period", b'.'),
    (b"full-stop", b'.'),
    (b"slash", b'/'),
    (b"solidus", b'/'),
    (b"zero", b'0'),
    (b"one", b'1'),
    (b"two", b'2'),
    (b"three", b'3'),
    (b"four", b'4'),
    (b"five", b'5'),
    (b"six", b'6'),
    (b"seven", b'7'),
    (b"eight", b'8'),
    (b"nine", b'9'),
    (b"colon", b':'),
    (b"semicolon", b';'),
    (b"less-than-sign", b'<'),
    (b"equals-sign", b'='),
    (b"greater-than-sign", b'>'),
    (b"question-mark", b'?'),
    (b"commercial-at", b'@'),
    (b"left-square-bracket", b'['),
    (b"backslash", b'\\'),
    (b"reverse-solidus", b'\\'),
    (b"right-square-bracket", b']'),
    (b"circumflex", b'^'),
    (b"circumflex-accent", b'^'),
    (b"underscore", b'_'),
    (b"low-line", b'_'),
    (b"grave-accent", b'`'),
    (b"left-brace", b'{'),
    (b"left-curly-bracket", b'{'),
    (b"vertical-line", b'|'),
    (b"right-brace", b'}'),
    (b"right-curly-bracket", b'}'),
    (b"tilde", b'~'),
    (b"DEL", 127),
];

/// `collsym`: a name from the table, a single byte as itself, otherwise
/// bash's `INVALID` (-1), which becomes 0xFF once stored in a byte.
fn collsym(name: &[u8]) -> u8 {
    if let Some(&(_, c)) = COLLSYMS.iter().find(|(n, _)| *n == name) {
        return c;
    }
    if name.len() == 1 { name[0] } else { 0xFF }
}

/// `is_cclass` in the C locale: `Some(matches)`, or `None` for an unknown name.
fn cclass(c: u8, name: &[u8]) -> Option<bool> {
    Some(match name {
        b"ascii" => c <= 0x7f,
        b"alnum" => c.is_ascii_alphanumeric(),
        b"alpha" => c.is_ascii_alphabetic(),
        b"blank" => c == b' ' || c == b'\t',
        b"cntrl" => c < 0x20 || c == 0x7f,
        b"digit" => c.is_ascii_digit(),
        b"graph" => (0x21..=0x7e).contains(&c),
        b"lower" => c.is_ascii_lowercase(),
        b"print" => (0x20..=0x7e).contains(&c),
        b"punct" => c.is_ascii_punctuation(),
        b"space" => matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'),
        b"upper" => c.is_ascii_uppercase(),
        b"word" => c.is_ascii_alphanumeric() || c == b'_',
        b"xdigit" => c.is_ascii_hexdigit(),
        _ => return None,
    })
}

/// Remove backslashes, each keeping the byte after it (`udequote_pathname`).
pub fn dequote(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'\\' && i + 1 < s.len() {
            i += 1;
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

/// `BRACKMATCH`: `p` is just after the `[`. The index after the bracket
/// expression if `test` matches it; for a bracket with no closing `]`, the
/// `[` is a literal and the answer is `p` itself when `test` is `[`.
fn brackmatch(pat: &[u8], mut p: usize, orig_test: u8, flags: u32) -> Option<usize> {
    let test = fold(orig_test, flags);
    let savep = p;
    let invalid = if test == b'[' { Some(savep) } else { None };
    let pathname = flags & PATHNAME != 0;
    let not = matches!(at(pat, p), b'!' | b'^');
    if not {
        p += 1;
    }
    let mut c = at(pat, p);
    p += 1;
    let found = 'scan: loop {
        let mut cstart;
        let mut cend;
        let mut forcecoll = false;
        let _ = forcecoll;
        // [=c=]
        if c == b'[' && at(pat, p) == b'=' {
            if let Some(close) = parse_subbracket(pat, p, flags) {
                let pc = fold(collsym(&pat[p + 1..close]), flags);
                p = close + 2;
                if test == pc {
                    p += 1;
                    break 'scan true;
                }
                c = at(pat, p);
                p += 1;
                if c == 0 || (c == b'/' && pathname) {
                    return invalid;
                }
                if c == b']' {
                    break 'scan false;
                }
                c = fold(c, flags);
                continue;
            }
        }
        // [:class:]
        if c == b'[' && at(pat, p) == b':' {
            if let Some(close) = parse_subbracket(pat, p, flags) {
                let name = dequote(&pat[p + 1..close]);
                let pc = cclass(orig_test, &name).unwrap_or(false);
                p = close + 2;
                if pc {
                    p += 1;
                    break 'scan true;
                }
                c = at(pat, p);
                p += 1;
                if c == 0 || (c == b'/' && pathname) {
                    return invalid;
                }
                if c == b']' {
                    break 'scan false;
                }
                c = fold(c, flags);
                continue;
            }
        }
        cstart = c;
        // [.sym.]
        if c == b'[' && at(pat, p) == b'.' {
            if let Some(close) = parse_subbracket(pat, p, flags) {
                cstart = collsym(&pat[p + 1..close]);
                p = close + 2;
                forcecoll = true;
            }
        }
        if c == b'\\' {
            if at(pat, p) == 0 || (at(pat, p) == b'/' && pathname) {
                return invalid;
            }
            cstart = at(pat, p);
            p += 1;
        }
        cstart = fold(cstart, flags);
        cend = cstart;
        let mut isrange = false;
        if c == 0 || (c == b'/' && pathname) {
            return invalid;
        }
        c = fold(at(pat, p), flags);
        p += 1;
        if c == 0 || (c == b'/' && pathname) {
            return invalid;
        }
        if c == b'-' && at(pat, p) != b']' {
            cend = at(pat, p);
            p += 1;
            if cend == b'\\' {
                cend = at(pat, p);
                p += 1;
            }
            if cend == 0 || (cend == b'/' && pathname) {
                return invalid;
            }
            if cend == b'[' && at(pat, p) == b'.' {
                if let Some(close) = parse_subbracket(pat, p, flags) {
                    cend = collsym(&pat[p + 1..close]);
                    p = close + 2;
                    forcecoll = true;
                }
            }
            cend = fold(cend, flags);
            c = at(pat, p);
            p += 1;
            // a reversed range is skipped, the rest of the bracket still counts
            if cstart > cend {
                if c == b']' {
                    break 'scan false;
                }
                c = fold(c, flags);
                continue;
            }
            isrange = true;
        }
        let _ = forcecoll;
        if (!isrange && test == cstart) || (isrange && test >= cstart && test <= cend) {
            break 'scan true;
        }
        if c == b']' {
            break 'scan false;
        }
    };
    if !found {
        return if not { Some(p) } else { None };
    }
    // skip the rest of a bracket that already matched
    p -= 1;
    let mut c = at(pat, p);
    loop {
        if c == 0 || (c == b'/' && pathname) {
            return invalid;
        }
        c = at(pat, p);
        p += 1;
        if c == b'[' && matches!(at(pat, p), b'=' | b':' | b'.') {
            if let Some(close) = parse_subbracket(pat, p, flags) {
                p = close + 2;
            }
        } else if c == b']' {
            break;
        } else if c == b'\\' {
            if at(pat, p) == 0 || (at(pat, p) == b'/' && pathname) {
                return invalid;
            }
            p += 1;
        }
    }
    if not { None } else { Some(p) }
}

/// `glob_pattern_p` for one segment: `*`, `?`, or a `[` with a `]` after
/// it (backslash-escaped bytes do not count). bash also counts `+(`, `@(`
/// and `!(`, which match literally without `extglob`.
fn segment_has_glob(seg: &[u8]) -> bool {
    let mut open = false;
    let mut i = 0;
    while i < seg.len() {
        match seg[i] {
            b'?' | b'*' => return true,
            b'[' => open = true,
            b']' if open => return true,
            b'+' | b'@' | b'!' if at(seg, i + 1) == b'(' => return true,
            b'\\' => {
                if i + 1 >= seg.len() {
                    return false;
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

/// `glob_pattern_p` over a whole string: unlike [`is_pattern`], a `[` and
/// a `]` in different segments still count.
fn glob_pattern_p(s: &[u8]) -> bool {
    let mut open = false;
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'?' | b'*' => return true,
            b'[' => open = true,
            b']' if open => return true,
            b'+' | b'@' | b'!' if at(s, i + 1) == b'(' => return true,
            b'\\' => {
                if i + 1 >= s.len() {
                    return false;
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

/// `unquoted_glob_pattern_p` (extglob off): does bash expand this word at
/// all? A `[` only counts with a later `]` before the next `/`.
pub fn is_pattern(word: &[u8]) -> bool {
    let mut open = false;
    let mut i = 0;
    while i < word.len() {
        match word[i] {
            b'?' | b'*' => return true,
            b'[' => open = true,
            b']' if open => return true,
            b'/' => open = false,
            b'\\' => {
                if i + 1 >= word.len() {
                    return false;
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

/// The shell options that change pathname expansion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// `**` matches any number of directories (`shopt -s globstar`).
    pub globstar: bool,
    /// Wildcards also match names that start with `.` (`shopt -s dotglob`).
    pub dotglob: bool,
    /// Case-insensitive wildcard segments (`shopt -s nocaseglob`).
    pub nocaseglob: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            globstar: true,
            dotglob: false,
            nocaseglob: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Seg {
    /// `**` (globstar).
    Any,
    /// A leading `**//`: one or more directories.
    AnyPlus,
    /// No special characters: compared byte for byte after dequoting.
    Lit(Vec<u8>),
    Pat(Vec<u8>),
}

/// One glob pattern (one word after brace expansion).
#[derive(Clone, Debug)]
pub struct Glob {
    opts: Options,
    /// A word bash does not expand: it stands for itself.
    literal: Option<Vec<u8>>,
    absolute: bool,
    segs: Vec<Seg>,
    dir_only: bool,
    /// A final `**` also lists the directory it starts from. bash prints it
    /// as `dir/` when the directory part of the pattern (everything up to the
    /// last `/`) has no glob characters, and as `dir` when that part had to
    /// be globbed itself (`*/**`, `a/**/**`).
    curdir_slash: bool,
}

/// How bash prints a match: the path, with a `/` after it for a directory
/// matched by a trailing `/` or by a final `**` that matched nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    No,
    Yes,
    WithSlash,
}

impl Glob {
    pub fn new(pattern: &[u8], opts: Options) -> Glob {
        let pattern = &pattern[..pattern
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(pattern.len())];
        if !is_pattern(pattern) {
            return Glob {
                opts,
                literal: Some(dequote(pattern)),
                absolute: false,
                segs: Vec::new(),
                dir_only: false,
                curdir_slash: false,
            };
        }
        let dir_part = &pattern[..pattern
            .iter()
            .rposition(|&c| c == b'/')
            .map_or(0, |i| i + 1)];
        let curdir_slash = !glob_pattern_p(dir_part);
        // `..` cannot be answered per path; treat such a pattern like an
        // absolute one (it matches nothing here).
        let absolute = pattern.first() == Some(&b'/')
            || pattern.split(|&c| c == b'/').any(|s| dequote(s) == b"..");
        let dir_only = pattern.last() == Some(&b'/');
        // A leading run of `**` whose last `**` is followed by `//` skips the
        // starting directory itself: bash globs the `**/` part as a pattern
        // ending in `/`, which lists directories below it only.
        let mut plus = false;
        if opts.globstar {
            let mut k = 0;
            while pattern[k..].starts_with(b"**") && matches!(pattern.get(k + 2), None | Some(b'/'))
            {
                plus = pattern.get(k + 2) == Some(&b'/') && pattern.get(k + 3) == Some(&b'/');
                k += 3;
                while pattern.get(k) == Some(&b'/') {
                    k += 1;
                }
                if k >= pattern.len() {
                    break;
                }
            }
        }
        let mut segs: Vec<Seg> = Vec::new();
        for s in pattern.split(|&c| c == b'/') {
            if s.is_empty() {
                continue;
            }
            let seg = if opts.globstar && s == b"**" {
                if matches!(segs.last(), Some(Seg::Any | Seg::AnyPlus)) {
                    continue;
                }
                if segs.is_empty() && plus {
                    Seg::AnyPlus
                } else {
                    Seg::Any
                }
            } else if segment_has_glob(s) {
                Seg::Pat(s.to_vec())
            } else {
                Seg::Lit(dequote(s))
            };
            segs.push(seg);
        }
        Glob {
            opts,
            literal: None,
            absolute,
            segs,
            dir_only,
            curdir_slash,
        }
    }

    /// Is `path` (relative to where the pattern is expanded, `/`-separated,
    /// no `.` or `..` components) in bash's expansion of the pattern?
    pub fn matches(&self, path: &[u8], is_dir: bool) -> bool {
        self.hit(path, is_dir) != Hit::No
    }

    /// Like [`matches`](Self::matches), with the form bash prints.
    pub fn hit(&self, path: &[u8], is_dir: bool) -> Hit {
        if let Some(l) = &self.literal {
            return if l == path { Hit::Yes } else { Hit::No };
        }
        if self.absolute || path.is_empty() {
            return Hit::No;
        }
        let comps: Vec<&[u8]> = path.split(|&c| c == b'/').collect();
        if comps.iter().any(|c| c.is_empty()) {
            return Hit::No;
        }
        self.walk(0, &comps, 0, is_dir)
    }

    fn visible(&self, name: &[u8]) -> bool {
        self.opts.dotglob || name.first() != Some(&b'.')
    }

    /// `skipname`: may a segment pattern see this name at all?
    fn skip(&self, pat: &[u8], name: &[u8]) -> bool {
        let explicit = pat.first() == Some(&b'.')
            || (pat.first() == Some(&b'\\') && pat.get(1) == Some(&b'.'));
        if name == b"." || name == b".." {
            return true;
        }
        !self.opts.dotglob && name.first() == Some(&b'.') && !explicit
    }

    fn walk_any(&self, i: usize, comps: &[&[u8]], j: usize, is_dir: bool) -> Hit {
        let n = comps.len();
        if i + 1 == self.segs.len() {
            if j == n {
                // `dir/**` lists dir/ itself
                return match (j > 0 && is_dir, self.curdir_slash || self.dir_only) {
                    (false, _) => Hit::No,
                    (true, true) => Hit::WithSlash,
                    (true, false) => Hit::Yes,
                };
            }
            if comps[j..].iter().all(|c| self.visible(c)) && (!self.dir_only || is_dir) {
                return if self.dir_only {
                    Hit::WithSlash
                } else {
                    Hit::Yes
                };
            }
            return Hit::No;
        }
        for k in j..n {
            let h = self.walk(i + 1, comps, k, is_dir);
            if h != Hit::No {
                return h;
            }
            if !self.visible(comps[k]) {
                return Hit::No;
            }
        }
        self.walk(i + 1, comps, n, is_dir)
    }

    fn walk(&self, i: usize, comps: &[&[u8]], j: usize, is_dir: bool) -> Hit {
        let n = comps.len();
        let Some(seg) = self.segs.get(i) else {
            return if j == n && (!self.dir_only || is_dir) {
                if self.dir_only {
                    Hit::WithSlash
                } else {
                    Hit::Yes
                }
            } else {
                Hit::No
            };
        };
        match seg {
            Seg::AnyPlus if i + 1 < self.segs.len() => {
                // at least one visible directory, then as `**`
                if j >= n || !self.visible(comps[j]) || (j + 1 == n && !is_dir) {
                    return Hit::No;
                }
                self.walk_any(i, comps, j + 1, is_dir)
            }
            Seg::Any | Seg::AnyPlus => self.walk_any(i, comps, j, is_dir),
            Seg::Lit(l) if l == b"." => {
                // `dir/.` is dir itself
                if j == n && !(j > 0 && is_dir) {
                    return Hit::No;
                }
                self.walk(i + 1, comps, j, is_dir)
            }
            Seg::Lit(l) => {
                if j < n && comps[j] == &l[..] {
                    self.walk(i + 1, comps, j + 1, is_dir)
                } else {
                    Hit::No
                }
            }
            Seg::Pat(p) => {
                if j >= n || self.skip(p, comps[j]) {
                    return Hit::No;
                }
                let mut flags = PATHNAME | if self.opts.dotglob { DOTDOT } else { PERIOD };
                if self.opts.nocaseglob {
                    flags |= CASEFOLD;
                }
                if strmatch(p, comps[j], flags) {
                    self.walk(i + 1, comps, j + 1, is_dir)
                } else {
                    Hit::No
                }
            }
        }
    }
}

// ---- the shell word (subst.c, pathexp.c) ----

/// One word after brace expansion, as pathname expansion receives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Word {
    /// No unquoted pattern characters: the word stands for itself, quotes
    /// removed, whether or not such a file exists.
    Literal(Vec<u8>),
    /// A glob pattern (backslash escapes, as `quote_string_for_globbing`
    /// writes them), expanded against the file system.
    Pattern(Vec<u8>),
}

/// `glob_char_p` (bash is built with `extglob` support) or `%` / `#`: the
/// quoted bytes that stay backslash-escaped in the pattern.
fn glob_quote_char(c: u8, next: u8) -> bool {
    match c {
        b'+' | b'@' => next == b'(',
        b'(' | b'|' | b')' | b'!' | b'^' | b'-' | b'.' | b':' | b'=' | b'*' | b'[' | b']'
        | b'?' | b'\\' | b'%' | b'#' => true,
        _ => false,
    }
}

/// The words bash's word expansion makes of `word` (shell source with no
/// quotes or `$`: backslashes quote, `{}` brace-expand): brace expansion,
/// then quote handling per word. An empty word disappears, unless it was a
/// trailing backslash (a quoted null): that one is an empty literal.
pub fn shell_words(word: &[u8]) -> Vec<Word> {
    let mut out = Vec::new();
    for w in brace_expand(word) {
        // expand_word_internal: `\x` is x quoted; a final `\` (only a
        // sequence expression can put one there) is a quoted null, so the
        // word survives even if it is otherwise empty
        let mut q: Vec<(u8, bool)> = Vec::with_capacity(w.len());
        let mut quoted_null = false;
        let mut i = 0;
        while i < w.len() {
            if w[i] == b'\\' {
                if i + 1 < w.len() {
                    q.push((w[i + 1], true));
                } else {
                    quoted_null = true;
                }
                i += 2;
                continue;
            }
            q.push((w[i], false));
            i += 1;
        }
        if q.is_empty() {
            if quoted_null {
                out.push(Word::Literal(Vec::new()));
            }
            continue;
        }
        // unquoted_glob_pattern_p
        let mut open = false;
        let mut pattern = false;
        for &(c, quoted) in &q {
            if quoted {
                continue;
            }
            match c {
                b'?' | b'*' => {
                    pattern = true;
                    break;
                }
                b'[' => open = true,
                b']' if open => {
                    pattern = true;
                    break;
                }
                b'/' => open = false,
                _ => {}
            }
        }
        if !pattern {
            out.push(Word::Literal(q.iter().map(|&(c, _)| c).collect()));
            continue;
        }
        // quote_string_for_globbing (QGLOB_FILENAME)
        let mut p = Vec::with_capacity(q.len() * 2);
        for (k, &(c, quoted)) in q.iter().enumerate() {
            let next = q.get(k + 1).map_or(0, |&(n, _)| n);
            if quoted && c != b'/' && glob_quote_char(c, next) {
                p.push(b'\\');
            }
            p.push(c);
        }
        out.push(Word::Pattern(p));
    }
    out
}

// ---- pathname expansion (glob.c) ----

/// What `stat` or `lstat` says is at a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dir,
    File,
    /// Only from `lstat`.
    Symlink,
}

/// The file system a pattern is expanded in, seen the way bash sees it.
/// Paths are relative to the starting directory and spelled the way bash
/// builds them: `.`, `a/`, `a/./b`, `a/b`.
pub trait Tree {
    /// `opendir` + `readdir`, without `.` and `..`; `None` if `dir` cannot
    /// be opened.
    fn read_dir(&self, dir: &[u8]) -> Option<Vec<Vec<u8>>>;
    /// `stat` (`follow`) or `lstat`; `None` if nothing is there.
    fn stat(&self, path: &[u8], follow: bool) -> Option<Kind>;
}

/// An in-memory [`Tree`]: files and directories, no symbolic links.
#[derive(Clone, Debug, Default)]
pub struct MemTree {
    /// Every directory (`""` is the root) with the names in it.
    dirs: alloc::collections::BTreeMap<Vec<u8>, Vec<Vec<u8>>>,
    files: alloc::collections::BTreeSet<Vec<u8>>,
}

impl MemTree {
    /// A tree holding `paths` (`(path, is_dir)`, `/`-separated, relative)
    /// and their parent directories.
    pub fn new<'a, I: IntoIterator<Item = (&'a [u8], bool)>>(paths: I) -> MemTree {
        let mut t = MemTree::default();
        t.dirs.insert(Vec::new(), Vec::new());
        for (path, is_dir) in paths {
            let comps: Vec<&[u8]> = path
                .split(|&c| c == b'/')
                .filter(|c| !c.is_empty())
                .collect();
            let mut cur: Vec<u8> = Vec::new();
            for (k, c) in comps.iter().enumerate() {
                let parent = cur.clone();
                if !cur.is_empty() {
                    cur.push(b'/');
                }
                cur.extend_from_slice(c);
                let dir = k + 1 < comps.len() || is_dir;
                let known = t.dirs.contains_key(&cur) || t.files.contains(&cur);
                if !known {
                    t.dirs
                        .get_mut(&parent)
                        .expect("parent is a directory")
                        .push(c.to_vec());
                    if dir {
                        t.dirs.insert(cur.clone(), Vec::new());
                    } else {
                        t.files.insert(cur.clone());
                    }
                }
            }
        }
        t
    }

    /// The path without `.` components and with `..` applied; `None` if it
    /// leaves the tree or goes through something that is not a directory.
    fn resolve(&self, path: &[u8]) -> Option<Vec<u8>> {
        if path.is_empty() || path[0] == b'/' {
            return None; // stat("") fails; the tree has no absolute paths
        }
        let mut cur: Vec<u8> = Vec::new();
        for c in path.split(|&c| c == b'/') {
            if c.is_empty() || c == b"." || c == b".." {
                if !self.dirs.contains_key(&cur) {
                    return None;
                }
                if c == b".." {
                    let cut = cur.iter().rposition(|&b| b == b'/').map_or(0, |i| i);
                    if cur.is_empty() {
                        return None;
                    }
                    cur.truncate(cut);
                }
                continue;
            }
            if !self.dirs.contains_key(&cur) {
                return None;
            }
            if !cur.is_empty() {
                cur.push(b'/');
            }
            cur.extend_from_slice(c);
        }
        Some(cur)
    }
}

impl Tree for MemTree {
    fn read_dir(&self, dir: &[u8]) -> Option<Vec<Vec<u8>>> {
        let r = self.resolve(dir)?;
        self.dirs.get(&r).cloned()
    }

    fn stat(&self, path: &[u8], _follow: bool) -> Option<Kind> {
        let r = self.resolve(path)?;
        if self.dirs.contains_key(&r) {
            Some(Kind::Dir)
        } else if self.files.contains(&r) {
            Some(Kind::File)
        } else {
            None
        }
    }
}

/// The real file system as a [`Tree`], relative paths taken from `root`.
#[cfg(feature = "std")]
#[derive(Clone, Debug)]
pub struct FsTree {
    pub root: std::path::PathBuf,
}

#[cfg(feature = "std")]
impl FsTree {
    pub fn new(root: impl Into<std::path::PathBuf>) -> FsTree {
        FsTree { root: root.into() }
    }

    fn path(&self, p: &[u8]) -> std::path::PathBuf {
        #[cfg(unix)]
        let p = {
            use std::os::unix::ffi::OsStrExt;
            std::path::Path::new(std::ffi::OsStr::from_bytes(p)).to_path_buf()
        };
        #[cfg(not(unix))]
        let p = std::path::PathBuf::from(alloc::string::String::from_utf8_lossy(p).into_owned());
        if p.is_absolute() {
            p
        } else {
            self.root.join(p)
        }
    }
}

#[cfg(feature = "std")]
impl Tree for FsTree {
    fn read_dir(&self, dir: &[u8]) -> Option<Vec<Vec<u8>>> {
        if dir.is_empty() {
            return None;
        }
        let rd = std::fs::read_dir(self.path(dir)).ok()?;
        Some(
            rd.filter_map(|e| e.ok())
                .map(|e| {
                    #[cfg(unix)]
                    {
                        use std::os::unix::ffi::OsStrExt;
                        e.file_name().as_bytes().to_vec()
                    }
                    #[cfg(not(unix))]
                    {
                        e.file_name().to_string_lossy().into_owned().into_bytes()
                    }
                })
                .collect(),
        )
    }

    fn stat(&self, path: &[u8], follow: bool) -> Option<Kind> {
        if path.is_empty() {
            return None;
        }
        let p = self.path(path);
        let m = if follow {
            std::fs::metadata(&p)
        } else {
            std::fs::symlink_metadata(&p)
        }
        .ok()?;
        Some(if m.file_type().is_symlink() {
            Kind::Symlink
        } else if m.is_dir() {
            Kind::Dir
        } else {
            Kind::File
        })
    }
}

const GX_ALLDIRS: u32 = 0x010;
const GX_NULLDIR: u32 = 0x100;
const GX_ADDCURDIR: u32 = 0x200;
const GX_GLOBSTAR: u32 = 0x400;
const GX_RECURSE: u32 = 0x800;
const MP_RMDOT: u32 = 0x04;
const MP_IGNDOT: u32 = 0x08;

/// `sh_makepath` without tilde expansion or `$PWD`.
fn makepath(path: &[u8], dir: &[u8], flags: u32) -> Vec<u8> {
    let xpath: &[u8] = if path.is_empty() {
        b"."
    } else if flags & MP_IGNDOT != 0 && (path == b"." || path == b"./") {
        b""
    } else {
        path
    };
    let xdir = if flags & MP_RMDOT != 0 && dir.starts_with(b"./") {
        &dir[2..]
    } else {
        dir
    };
    let mut r = Vec::with_capacity(xpath.len() + xdir.len() + 1);
    r.extend_from_slice(xpath);
    if !xpath.is_empty() && !xpath.ends_with(b"/") {
        r.push(b'/');
    }
    r.extend_from_slice(xdir);
    r
}

/// `glob_dir_to_array`: prefix every name with `dir`.
fn dir_to_array(dir: &[u8], array: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    if dir.is_empty() {
        return array;
    }
    let add_slash = !dir.ends_with(b"/");
    array
        .into_iter()
        .map(|name| {
            let mut r = dir.to_vec();
            if add_slash {
                r.push(b'/');
            }
            r.extend_from_slice(&name);
            r
        })
        .collect()
}

struct Globber<'t, T: Tree + ?Sized> {
    tree: &'t T,
    opts: Options,
}

impl<T: Tree + ?Sized> Globber<'_, T> {
    /// `glob_testdir`: 0 for a directory, -2 for a symbolic link (only
    /// with `GX_ALLDIRS`, which uses `lstat`), -1 otherwise.
    fn testdir(&self, dir: &[u8], flags: u32) -> i32 {
        match self.tree.stat(dir, flags & GX_ALLDIRS == 0) {
            Some(Kind::Dir) => 0,
            Some(Kind::Symlink) => -2,
            _ => -1,
        }
    }

    /// `skipname` (globskipdots is on).
    fn skipname(&self, pat: &[u8], name: &[u8]) -> bool {
        if name == b"." || name == b".." {
            return true;
        }
        let explicit = at(pat, 0) == b'.' || (at(pat, 0) == b'\\' && at(pat, 1) == b'.');
        !self.opts.dotglob && name.first() == Some(&b'.') && !explicit
    }

    /// `glob_vector`: the names in `dir` that `pat` matches. `None` is
    /// `glob_error_return`. The order is bash's (the reverse of the order
    /// found), which matters only for the place of the `GX_ADDCURDIR` entry.
    fn vector(&self, pat: &[u8], dir: &[u8], flags: u32) -> Option<Vec<Vec<u8>>> {
        let mut found: Vec<Vec<u8>> = Vec::new();
        if pat.is_empty() {
            if self.testdir(dir, 0) < 0 {
                return None;
            }
            found.push(Vec::new());
        } else if !glob_pattern_p(pat) {
            if self.testdir(dir, 0) < 0 {
                return None;
            }
            let npat = dequote(pat);
            let mut name = dir.to_vec();
            name.push(b'/');
            name.extend_from_slice(&npat);
            if self.tree.stat(&name, false).is_some() {
                found.push(npat);
            }
        } else {
            let names = self.tree.read_dir(dir)?;
            let mut mflags = PATHNAME | if self.opts.dotglob { DOTDOT } else { PERIOD };
            if self.opts.nocaseglob {
                mflags |= CASEFOLD;
            }
            let add_current = flags & (GX_ALLDIRS | GX_ADDCURDIR) == GX_ALLDIRS | GX_ADDCURDIR;
            for name in names {
                if self.skipname(pat, &name) {
                    continue;
                }
                if flags & GX_ALLDIRS != 0 {
                    let mut pflags = MP_RMDOT;
                    if flags & GX_NULLDIR != 0 {
                        pflags |= MP_IGNDOT;
                    }
                    let subdir = makepath(dir, &name, pflags);
                    if self.testdir(&subdir, flags) == 0 {
                        // finddirs
                        if let Some(r) = self.vector(pat, &subdir, flags & !GX_ADDCURDIR) {
                            found.extend(r);
                        }
                    }
                    found.push(subdir);
                    continue;
                }
                if strmatch(pat, &name, mflags) {
                    found.push(name);
                }
            }
            if add_current {
                found.push(if flags & GX_NULLDIR != 0 {
                    Vec::new()
                } else {
                    dir.to_vec()
                });
            }
        }
        found.reverse();
        Some(found)
    }

    /// `glob_filename`. `None` is `glob_error_return`.
    fn filename(&self, pathname: &[u8], flags: u32) -> Option<Vec<Vec<u8>>> {
        let (directory_name, filename): (&[u8], &[u8]) =
            match pathname.iter().rposition(|&c| c == b'/') {
                None => (b"", pathname),
                Some(i) => (&pathname[..=i], &pathname[i + 1..]),
            };
        let is_starstar = |f: &[u8]| f == b"**";
        if !directory_name.is_empty() && glob_pattern_p(directory_name) {
            let mut d: &[u8] = directory_name;
            let mut all_starstar = false;
            let mut last_starstar = false;
            let mut dflags = flags;
            let mut directory_len = d.len();
            let starstar_at = |d: &[u8], k: usize| {
                at(d, k) == b'*'
                    && at(d, k + 1) == b'*'
                    && (at(d, k + 2) == b'/' || k + 2 >= d.len())
            };
            if flags & GX_GLOBSTAR != 0 && starstar_at(d, 0) {
                let mut k = 0;
                let mut p = 0;
                while starstar_at(d, k) {
                    p = k;
                    if k + 2 < d.len() {
                        k += 3;
                        while at(d, k) == b'/' && k < d.len() {
                            k += 1;
                        }
                        if k >= d.len() {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                if k >= d.len() {
                    all_starstar = true;
                }
                d = &d[p..];
                dflags |= GX_ALLDIRS | GX_ADDCURDIR;
                directory_len = d.len();
            }
            if flags & GX_GLOBSTAR != 0 && !all_starstar {
                let (mut dl, mut prev) = (directory_len, directory_len);
                while dl >= 4
                    && d[dl - 1] == b'/'
                    && d[dl - 2] == b'*'
                    && d[dl - 3] == b'*'
                    && d[dl - 4] == b'/'
                {
                    prev = dl;
                    dl -= 3;
                }
                if dl != directory_len {
                    last_starstar = true;
                }
                directory_len = prev;
            }
            if last_starstar && directory_len > 4 && is_starstar(filename) {
                directory_len -= 3;
            }
            if d[directory_len - 1] == b'/' {
                d = &d[..directory_len - 1];
            }
            let directories = self.filename(d, dflags | GX_RECURSE)?;
            if directories.is_empty() {
                return None;
            }
            if all_starstar && is_starstar(filename) {
                return self.only_filename(b"", filename, flags);
            }
            let mut result: Vec<Vec<u8>> = Vec::new();
            for dir in &directories {
                let mut dname: &[u8] = dir;
                let mut dflags = flags & !(GX_ALLDIRS | GX_ADDCURDIR);
                if flags & GX_GLOBSTAR != 0 && is_starstar(filename) {
                    dflags |= GX_ALLDIRS | GX_ADDCURDIR;
                }
                if dname.is_empty() && !filename.is_empty() {
                    dflags |= GX_NULLDIR;
                    dname = b".";
                }
                let mut symlink = false;
                let temp = if all_starstar
                    && dflags & GX_NULLDIR == 0
                    && self.testdir(dname, flags | GX_ALLDIRS) == -2
                    && self.testdir(dname, 0) == 0
                {
                    symlink = true;
                    if !filename.is_empty() {
                        None
                    } else {
                        Some(alloc::vec![Vec::new()])
                    }
                } else {
                    self.vector(filename, dname, dflags)
                };
                let _ = symlink;
                let Some(mut temp) = temp else { continue };
                let mut shouldbreak = false;
                let array = if dflags & GX_ALLDIRS != 0 && is_starstar(filename) {
                    if dflags & GX_NULLDIR != 0
                        && flags & GX_NULLDIR == 0
                        && temp.first().is_some_and(|f| f.is_empty())
                    {
                        let n = temp.iter().take_while(|f| f.is_empty()).count();
                        temp.drain(..n);
                        shouldbreak = true;
                    }
                    temp
                } else {
                    dir_to_array(dir, temp)
                };
                result.extend(array);
                if shouldbreak {
                    break;
                }
            }
            return Some(result);
        }
        self.only_filename(directory_name, filename, flags)
    }

    /// The end of `glob_filename`: the directory part has no pattern.
    fn only_filename(
        &self,
        directory_name: &[u8],
        filename: &[u8],
        flags: u32,
    ) -> Option<Vec<Vec<u8>>> {
        if filename.is_empty() {
            return Some(alloc::vec![directory_name.to_vec()]);
        }
        let dir = dequote(directory_name);
        let mut dflags = flags;
        if dir.is_empty() {
            dflags |= GX_NULLDIR;
        }
        if flags & GX_GLOBSTAR != 0 && filename == b"**" {
            dflags |= GX_ALLDIRS | GX_ADDCURDIR;
            if dir.is_empty() && flags & GX_ALLDIRS == 0 {
                dflags &= !GX_ADDCURDIR;
            }
        }
        let temp = self.vector(filename, if dir.is_empty() { b"." } else { &dir }, dflags)?;
        Some(dir_to_array(
            if dflags & GX_ALLDIRS != 0 { b"" } else { &dir },
            temp,
        ))
    }
}

/// bash's pathname expansion of one glob pattern ([`Word::Pattern`]) in
/// `tree`: the paths, sorted, or nothing (`nullglob`).
pub fn glob_pattern(pattern: &[u8], opts: Options, tree: &(impl Tree + ?Sized)) -> Vec<Vec<u8>> {
    let g = Globber { tree, opts };
    let flags = if opts.globstar { GX_GLOBSTAR } else { 0 };
    let mut r = g.filename(pattern, flags).unwrap_or_default();
    r.sort();
    r
}

/// What `for f in WORD` gives in bash (C locale, `nullglob`, the shell
/// options in `opts`) with the current directory at the root of `tree`:
/// brace expansion, then each word either literally or expanded and sorted.
pub fn expand(word: &[u8], opts: Options, tree: &(impl Tree + ?Sized)) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for w in shell_words(word) {
        match w {
            Word::Literal(l) => out.push(l),
            Word::Pattern(p) => out.extend(glob_pattern(&p, opts, tree)),
        }
    }
    out
}

// ---- brace expansion (braces.c) ----

#[derive(Clone, Copy, PartialEq, Eq)]
enum BraceType {
    None,
    Comma,
    Seq,
}

fn brace_whitespace(c: u8) -> bool {
    c == 0 || c == b' ' || c == b'\t' || c == b'\n'
}

/// `brace_gobbler`: from `*i`, find `satisfy` outside nested braces and
/// past backslash escapes; returns the byte found (0 at the end).
fn brace_gobbler(text: &[u8], i: &mut usize, typep: Option<&mut BraceType>, satisfy: u8) -> u8 {
    let mut level = 0usize;
    let mut pass_next = false;
    let mut btype = BraceType::None;
    let mut commas = if satisfy == b'}' { 0 } else { 1 };
    let mut k = *i;
    let mut c = 0;
    while k < text.len() {
        c = text[k];
        if pass_next {
            pass_next = false;
            k += 1;
            continue;
        }
        if c == b'\\' {
            pass_next = true;
            k += 1;
            continue;
        }
        if c == satisfy && level == 0 && commas > 0 {
            if c == b'{'
                && (k == 0 || brace_whitespace(text[k - 1]))
                && (brace_whitespace(at(text, k + 1)) || at(text, k + 1) == b'}')
            {
                k += 1;
                continue;
            }
            break;
        }
        if c == b'{' {
            level += 1;
        } else if c == b'}' && level > 0 {
            level -= 1;
        } else if satisfy == b'}' && c == b',' && level == 0 {
            btype = BraceType::Comma;
            commas += 1;
        } else if satisfy == b'}'
            && text[k..].starts_with(b"..")
            && at(text, k + 2) != satisfy
            && level == 0
            && btype == BraceType::None
        {
            btype = BraceType::Seq;
            commas += 1;
        }
        k += 1;
    }
    if k >= text.len() {
        c = 0;
    }
    *i = k;
    if let Some(t) = typep {
        *t = btype;
    }
    c
}

/// `valid_seqterm`: does `{lhs..rhs[..incr]}` look like a sequence?
fn valid_seqterm(text: &[u8]) -> bool {
    let Some(t) = text.windows(2).position(|w| w == b"..") else {
        return false;
    };
    let lhs = text;
    let rhs = &text[t + 2..];
    if at(lhs, 0) == b'.' || at(rhs, 0) == b'}' {
        return false;
    }
    let int = |s: &[u8]| {
        at(s, 0).is_ascii_digit() || (matches!(at(s, 0), b'+' | b'-') && at(s, 1).is_ascii_digit())
    };
    let lt = if int(lhs) {
        1
    } else if at(lhs, 0).is_ascii_alphabetic() && at(lhs, 1) == b'.' {
        2
    } else {
        0
    };
    let rt = if int(rhs) {
        1
    } else if at(rhs, 0).is_ascii_alphabetic() && matches!(at(rhs, 1), b'}' | b'.' | 0) {
        2
    } else {
        0
    };
    lt != 0 && lt == rt
}

/// `strtoimax` on a whole string: optional sign and digits (leading
/// blanks allowed, as `legal_number`).
fn parse_int(s: &[u8]) -> Option<(i64, usize)> {
    let mut i = 0;
    while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let neg = match at(s, i) {
        b'-' => {
            i += 1;
            true
        }
        b'+' => {
            i += 1;
            false
        }
        _ => false,
    };
    let start = i;
    let mut v: i64 = 0;
    while i < s.len() && s[i].is_ascii_digit() {
        let d = i64::from(s[i] - b'0');
        v = v.checked_mul(10)?;
        v = if neg {
            v.checked_sub(d)?
        } else {
            v.checked_add(d)?
        };
        i += 1;
    }
    if i == start {
        return None;
    }
    Some((v, i))
}

fn itos(n: i64) -> Vec<u8> {
    let mut v = Vec::new();
    let neg = n < 0;
    let mut u = n.unsigned_abs();
    loop {
        v.push(b'0' + (u % 10) as u8);
        u /= 10;
        if u == 0 {
            break;
        }
    }
    if neg {
        v.push(b'-');
    }
    v.reverse();
    v
}

/// `expand_seqterm` + `mkseq`.
fn expand_seqterm(text: &[u8]) -> Option<Vec<Vec<u8>>> {
    let t = text.windows(2).position(|w| w == b"..")?;
    let lhs = &text[..t];
    let rhs = &text[t + 2..];
    if lhs.is_empty() || rhs.is_empty() {
        return None;
    }
    // lhs: an integer (legal_number: blanks around allowed) or one letter
    let lhs_int = {
        let mut end = lhs.len();
        while end > 0 && matches!(lhs[end - 1], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
            end -= 1;
        }
        parse_int(&lhs[..end])
            .filter(|&(_, k)| k == end)
            .map(|(v, _)| v)
    };
    let lhs_t = if lhs_int.is_some() {
        1
    } else if lhs.len() == 1 && lhs[0].is_ascii_alphabetic() {
        2
    } else {
        0
    };
    let (mut rhs_t, rhs_v, mut ep) = if at(rhs, 0).is_ascii_digit()
        || (matches!(at(rhs, 0), b'+' | b'-') && at(rhs, 1).is_ascii_digit())
    {
        match parse_int(rhs) {
            Some((v, k)) if k == rhs.len() || rhs[k] == b'.' => (1, v, k),
            Some((v, k)) => (0, v, k),
            None => (0, 0, 0),
        }
    } else if at(rhs, 0).is_ascii_alphabetic() && (rhs.len() == 1 || rhs[1] == b'.') {
        (2, i64::from(rhs[0]), 1)
    } else {
        (0, 0, 0)
    };
    let mut incr: i64 = 1;
    let mut rhs_len = rhs.len();
    if rhs_t != 0 {
        let oep = ep;
        if at(rhs, ep) == b'.' && at(rhs, ep + 1) == b'.' && ep + 2 < rhs.len() {
            match parse_int(&rhs[ep + 2..]) {
                Some((v, k)) => {
                    incr = v;
                    ep += 2 + k;
                }
                None => {
                    // strtoimax consumed nothing: endptr is ep + 2
                    incr = 0;
                    ep += 2;
                }
            }
        }
        if ep != rhs.len() {
            rhs_t = 0;
        }
        rhs_len -= ep - oep;
    }
    if lhs_t != rhs_t || lhs_t == 0 {
        return None;
    }
    let (start, end, ty, width) = if lhs_t == 2 {
        (i64::from(lhs[0]), rhs_v, 2, 0)
    } else {
        let lhs_l = lhs.len();
        let rhs_l = rhs_len;
        let mut width = 0;
        let mut ty = 1;
        if lhs_l > 1 && lhs[0] == b'0' {
            width = lhs_l;
            ty = 3;
        }
        if lhs_l > 2 && lhs[0] == b'-' && lhs[1] == b'0' {
            width = lhs_l;
            ty = 3;
        }
        if rhs_l > 1 && rhs[0] == b'0' && width < rhs_l {
            width = rhs_l;
            ty = 3;
        }
        if rhs_l > 2 && rhs[0] == b'-' && rhs[1] == b'0' && width < rhs_l {
            width = rhs_l;
            ty = 3;
        }
        if ty == 3 && width < lhs_l {
            width = lhs_l;
        }
        if ty == 3 && width < rhs_l {
            width = rhs_l;
        }
        (lhs_int?, rhs_v, ty, width)
    };
    mkseq(start, end, incr, ty, width)
}

fn mkseq(start: i64, end: i64, incr: i64, ty: u8, width: usize) -> Option<Vec<Vec<u8>>> {
    let mut incr = if incr == 0 { 1 } else { incr };
    let abs_incr = incr.checked_abs()?;
    if (start < end) == (incr < 0) {
        incr = incr.checked_neg()?;
    }
    let span = if start < end {
        end.checked_sub(start)?
    } else {
        start.checked_sub(end)?
    };
    let nelem = (span / abs_incr).checked_add(2)?;
    // bash would allocate this many strings; stay well within memory
    if nelem > 1 << 20 {
        return None;
    }
    let mut out = Vec::new();
    let mut n = start;
    loop {
        let t = match ty {
            1 => itos(n),
            3 => {
                let mut t = itos(n);
                if t.len() < width {
                    let pad = width - t.len();
                    let at = usize::from(n < 0);
                    for _ in 0..pad {
                        t.insert(at, b'0');
                    }
                }
                t
            }
            _ => alloc::vec![n as u8],
        };
        out.push(t);
        if out.len() as i64 >= nelem - 1 {
            break;
        }
        n = n.checked_add(incr)?;
    }
    Some(out)
}

fn array_concat(a: Vec<Vec<u8>>, b: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    if a.len() == 1 && a[0].is_empty() {
        return b;
    }
    if b.len() == 1 && b[0].is_empty() {
        return a;
    }
    let mut out = Vec::with_capacity(a.len() * b.len());
    for x in &a {
        for y in &b {
            let mut v = x.clone();
            v.extend_from_slice(y);
            out.push(v);
        }
    }
    out
}

fn expand_amble(text: &[u8]) -> Vec<Vec<u8>> {
    let mut result: Vec<Vec<u8>> = Vec::new();
    let mut start = 0;
    let mut i = 0;
    loop {
        let c = brace_gobbler(text, &mut i, None, b',');
        result.extend(brace_expand(&text[start..i.min(text.len())]));
        if c == 0 {
            break;
        }
        i += 1;
        start = i;
    }
    result
}

/// bash's brace expansion of one word.
pub fn brace_expand(text: &[u8]) -> Vec<Vec<u8>> {
    let tlen = text.len();
    let mut i = 0;
    let mut c;
    loop {
        c = brace_gobbler(text, &mut i, None, b'{');
        if i >= tlen {
            break;
        }
        let c1 = c;
        if c != 0 {
            let start = i + 1;
            let mut j = start;
            let mut ty = BraceType::None;
            c = brace_gobbler(text, &mut j, Some(&mut ty), b'}');
            if ty == BraceType::Seq && !valid_seqterm(&text[start..j.min(tlen)]) {
                c = 0;
            }
            if c == 0 {
                i += 1;
                c = c1;
                if c == 0 {
                    break;
                }
                continue;
            }
            c = c1;
            break;
        } else {
            break;
        }
    }
    let preamble = text[..i.min(tlen)].to_vec();
    let mut result = alloc::vec![preamble];
    if c != b'{' {
        return result;
    }
    i += 1;
    let start = i;
    let mut ty = BraceType::None;
    let c = brace_gobbler(text, &mut i, Some(&mut ty), b'}');
    if c == 0 {
        return alloc::vec![text.to_vec()];
    }
    let amble = &text[start..i];
    // an unquoted comma at the top level of the amble?
    let mut j = 0;
    let mut has_comma = false;
    while j < amble.len() {
        if amble[j] == b'\\' {
            j += 2;
            continue;
        }
        if amble[j] == b',' && ty == BraceType::Comma {
            has_comma = true;
            break;
        }
        j += 1;
    }
    let tack = if !has_comma && ty == BraceType::Seq {
        match expand_seqterm(amble) {
            Some(t) => t,
            None if i < tlen && at(text, i + 1) != 0 => alloc::vec![text[start - 1..=i].to_vec()],
            None => return alloc::vec![text.to_vec()],
        }
    } else {
        expand_amble(amble)
    };
    result = array_concat(result, tack);
    let post = &text[i + 1..];
    if !post.is_empty() {
        result = array_concat(result, brace_expand(post));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn s(v: &[Vec<u8>]) -> Vec<&str> {
        v.iter().map(|x| core::str::from_utf8(x).unwrap()).collect()
    }

    #[test]
    fn braces() {
        assert_eq!(s(&brace_expand(b"a{b,c}d")), ["abd", "acd"]);
        assert_eq!(s(&brace_expand(b"{a,b}{1,2}")), ["a1", "a2", "b1", "b2"]);
        assert_eq!(s(&brace_expand(b"{a,{b,c}}")), ["a", "b", "c"]);
        assert_eq!(s(&brace_expand(b"{a}")), ["{a}"]);
        assert_eq!(s(&brace_expand(b"{}")), ["{}"]);
        assert_eq!(s(&brace_expand(b"{1..3}")), ["1", "2", "3"]);
        assert_eq!(s(&brace_expand(b"{3..1}")), ["3", "2", "1"]);
        assert_eq!(s(&brace_expand(b"{01..3}")), ["01", "02", "03"]);
        assert_eq!(s(&brace_expand(b"{a..e..2}")), ["a", "c", "e"]);
        assert_eq!(s(&brace_expand(b"{1..2..0}")), ["1", "2"]);
        assert_eq!(s(&brace_expand(b"x\\{a,b}")), ["x\\{a,b}"]);
    }

    #[test]
    fn matching() {
        let o = Options::default();
        assert!(strmatch(b"[!a]", b"b", PATHNAME | PERIOD));
        assert!(!strmatch(b"[!a]", b"a", PATHNAME | PERIOD));
        assert!(!strmatch(b"*", b".a", PATHNAME | PERIOD));
        assert!(strmatch(b"[a", b"[a", 0));
        assert!(strmatch(b"[[:word:]]", b"_", 0));
        let g = Glob::new(b"a/**", o);
        assert_eq!(g.hit(b"a", true), Hit::WithSlash);
        assert_eq!(g.hit(b"a/b/c", false), Hit::Yes);
        assert_eq!(g.hit(b"a/.b/c", false), Hit::No);
        let g = Glob::new(b"**/", o);
        assert_eq!(g.hit(b"a/b", true), Hit::WithSlash);
        assert_eq!(g.hit(b"a/b", false), Hit::No);
        assert!(Glob::new(b"**/.e", o).matches(b"a/.e", false));
        assert!(!Glob::new(b"[.]e", o).matches(b".e", false));
        assert_eq!(expand(b"x\\*", o, &MemTree::new([])), vec![b"x*".to_vec()]);
    }
}
