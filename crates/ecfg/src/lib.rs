//! `ecfg` — a zero-dependency **EditorConfig** core: parse `.editorconfig`
//! files, match a target path against their sections (full EditorConfig glob
//! semantics), walk the file tree with `root = true`, and resolve the final
//! properties exactly as the reference implementations do.
//!
//! There is no `no_std`, zero-dependency EditorConfig core for Rust that a
//! formatter, language server or editor plugin can drop in. `ecfg` is verified
//! against the official EditorConfig Python core (research/round24): it
//! reproduces its glob matcher (including `**`, `{a,b}` braces, `{1..10}`
//! numeric ranges, `[seq]`/`[!seq]` classes and the escaping quirks), its INI
//! parser, and its property preprocessing (`indent_style`/`indent_size`/
//! `tab_width` interplay) byte for byte.
//!
//! ```
//! use ecfg::{resolve, EcFile};
//! let files = [EcFile { path: "/p/.editorconfig".into(),
//!     text: "root=true\n[*.rs]\nindent_style=space\nindent_size=4\n".into() }];
//! let props = resolve("/p/src/main.rs", &files);
//! assert_eq!(props.iter().find(|(k,_)| k=="indent_style").map(|(_,v)| v.as_str()), Some("space"));
//! assert_eq!(props.iter().find(|(k,_)| k=="tab_width").map(|(_,v)| v.as_str()), Some("4"));
//! ```

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::{String, ToString};
use alloc::vec::Vec;

// ---------------------------------------------------------------------------
// Glob: port of the EditorConfig Python core `fnmatch.translate` into a token
// AST, plus a backtracking matcher. The token set mirrors exactly what
// `translate` emits so that matching agrees with Python's compiled regex.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Tok {
    Lit(char),
    NotSlash,         // `[^/]`
    StarNotSlash,     // `[^/]*`
    StarAny,          // `.*`
    Class { neg: bool, ranges: Vec<(char, char)> },
    Alt(Vec<Vec<Tok>>),
    Num(i64, i64),    // `([+-]?\d+)` with inclusive range and the no-leading-zero rule
    SlashAltSlash,    // `(?:/|/.*/)`  from `/**/`
}

/// Count of `{` (resp `}`) not preceded by a backslash.
fn count_unescaped(s: &[char], ch: char) -> usize {
    let mut n = 0;
    for i in 0..s.len() {
        if s[i] == ch && (i == 0 || s[i - 1] != '\\') {
            n += 1;
        }
    }
    n
}

/// Parse a numeric range `N..M` out of brace contents, mirroring NUMERIC_RANGE.
fn numeric_range(inner: &[char]) -> Option<(i64, i64)> {
    // (?P<a>[+-]?\d+)\.\.(?P<b>[+-]?\d+), matched at the start, to end.
    let s: String = inner.iter().collect();
    let dots = s.find("..")?;
    let a = &s[..dots];
    let b = &s[dots + 2..];
    let ok = |t: &str| -> Option<i64> {
        let bytes = t.as_bytes();
        if bytes.is_empty() {
            return None;
        }
        let (sign, rest) = match bytes[0] {
            b'+' | b'-' => (1, &t[1..]),
            _ => (0, t),
        };
        if rest.is_empty() || !rest.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let _ = sign;
        t.parse::<i64>().ok()
    };
    // The whole a and whole b must be the numbers (NUMERIC_RANGE is anchored by .match + full inner here).
    Some((ok(a)?, ok(b)?))
}

struct AltFrame {
    branches: Vec<Vec<Tok>>,
}

/// Translate an EditorConfig glob into a token sequence.
fn translate(pat: &str) -> Vec<Tok> {
    let chars: Vec<char> = pat.chars().collect();
    let length = chars.len();
    let matching_braces = count_unescaped(&chars, '{') == count_unescaped(&chars, '}');

    let mut root: Vec<Tok> = Vec::new();
    let mut stack: Vec<AltFrame> = Vec::new();
    let mut in_brackets = false;
    let mut is_escaped = false;
    let mut index = 0usize;

    // Current bracket-class accumulator (when in_brackets).
    let mut class_neg = false;
    let mut class_items: Vec<char> = Vec::new();

    macro_rules! sink {
        () => {
            match stack.last_mut() {
                Some(f) => f.branches.last_mut().unwrap(),
                None => &mut root,
            }
        };
    }

    while index < length {
        let current = chars[index];
        index += 1;

        if in_brackets {
            // Inside a character class: accumulate until the closing ']'.
            if current == ']' && chars.get(index.wrapping_sub(2)).copied() != Some('\\') {
                // close the class
                let ranges = build_ranges(&class_items);
                sink!().push(Tok::Class { neg: class_neg, ranges });
                in_brackets = false;
                class_items.clear();
                class_neg = false;
            } else {
                class_items.push(current);
            }
            is_escaped = current == '\\' && !is_escaped;
            continue;
        }

        match current {
            '*' => {
                let star_star = index < length && chars[index] == '*';
                if star_star {
                    sink!().push(Tok::StarAny);
                } else {
                    sink!().push(Tok::StarNotSlash);
                }
            }
            '?' => sink!().push(Tok::NotSlash),
            '[' => {
                // Detect an unescaped '/' before the closing ']': EditorConfig
                // then treats the '[' as a literal.
                let mut pos = index;
                let mut has_slash = false;
                while pos < length && chars[pos] != ']' {
                    if chars[pos] == '/' && chars[pos - 1] != '\\' {
                        has_slash = true;
                        break;
                    }
                    pos += 1;
                }
                if has_slash {
                    // Literal '[' plus the raw span up to and including the '/'.
                    sink!().push(Tok::Lit('['));
                    for &c in &chars[index..(pos + 1)] {
                        sink!().push(Tok::Lit(c));
                    }
                    index = pos + 1;
                } else {
                    in_brackets = true;
                    class_neg = false;
                    class_items.clear();
                    if index < length && (chars[index] == '!' || chars[index] == '^') {
                        class_neg = true;
                        index += 1;
                    }
                }
            }
            '-' => sink!().push(Tok::Lit('-')),
            ']' => sink!().push(Tok::Lit(']')),
            '{' => {
                // Scan for a top-level comma (not escaped) before a '}'.
                let mut pos = index;
                let mut has_comma = false;
                let mut esc = is_escaped;
                while pos < length && (chars[pos] != '}' || esc) {
                    if chars[pos] == ',' && !esc {
                        has_comma = true;
                        break;
                    }
                    esc = chars[pos] == '\\' && !esc;
                    pos += 1;
                }
                if !has_comma && pos < length {
                    let inner = &chars[index..pos];
                    if let Some((a, b)) = numeric_range(inner) {
                        sink!().push(Tok::Num(a, b));
                    } else {
                        // literal `{` + translated inner + literal `}`
                        let inner_pat: String = inner.iter().collect();
                        let inner_toks = translate(&inner_pat);
                        sink!().push(Tok::Lit('{'));
                        for t in inner_toks {
                            sink!().push(t);
                        }
                        sink!().push(Tok::Lit('}'));
                    }
                    index = pos + 1;
                } else if matching_braces {
                    stack.push(AltFrame { branches: alloc::vec![Vec::new()] });
                } else {
                    sink!().push(Tok::Lit('{'));
                }
            }
            ',' => {
                if !stack.is_empty() && !is_escaped {
                    stack.last_mut().unwrap().branches.push(Vec::new());
                } else {
                    sink!().push(Tok::Lit(','));
                }
            }
            '}' => {
                if !stack.is_empty() && !is_escaped {
                    let frame = stack.pop().unwrap();
                    sink!().push(Tok::Alt(frame.branches));
                } else {
                    sink!().push(Tok::Lit('}'));
                }
            }
            '/' => {
                if index + 3 <= length
                    && chars[index] == '*'
                    && chars[index + 1] == '*'
                    && chars[index + 2] == '/'
                {
                    sink!().push(Tok::SlashAltSlash);
                    index += 3;
                } else {
                    sink!().push(Tok::Lit('/'));
                }
            }
            '\\' => {
                if is_escaped {
                    sink!().push(Tok::Lit('\\'));
                }
            }
            c => sink!().push(Tok::Lit(c)),
        }

        if current == '\\' {
            is_escaped = !is_escaped;
        } else {
            is_escaped = false;
        }
    }

    // Unterminated groups (malformed pattern): flatten what we have so matching
    // simply fails rather than panicking.
    while let Some(frame) = stack.pop() {
        // Turn the dangling frame back into a literal '{' + its first branch.
        let mut lit = alloc::vec![Tok::Lit('{')];
        if let Some(first) = frame.branches.into_iter().next() {
            lit.extend(first);
        }
        match stack.last_mut() {
            Some(f) => f.branches.last_mut().unwrap().extend(lit),
            None => root.extend(lit),
        }
    }
    root
}

/// Build inclusive ranges from class items, treating `a-z` as a range.
fn build_ranges(items: &[char]) -> Vec<(char, char)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < items.len() {
        // skip an escape backslash, treat next char literally
        let c = if items[i] == '\\' && i + 1 < items.len() {
            i += 1;
            items[i]
        } else {
            items[i]
        };
        if i + 2 < items.len() && items[i + 1] == '-' && items[i + 2] != ']' {
            let hi = if items[i + 2] == '\\' && i + 3 < items.len() {
                items[i + 3]
            } else {
                items[i + 2]
            };
            out.push((c, hi));
            i += if items[i + 2] == '\\' { 4 } else { 3 };
        } else {
            out.push((c, c));
            i += 1;
        }
    }
    out
}

fn class_hit(neg: bool, ranges: &[(char, char)], c: char) -> bool {
    let inside = ranges.iter().any(|&(lo, hi)| lo <= c && c <= hi);
    inside != neg
}

/// A captured numeric group: the matched span and its allowed range. Validation
/// is deferred to the end of a full structural match, exactly like the Python
/// core (which matches the regex greedily, then checks the groups once, with no
/// backtracking to satisfy the range).
struct Capture {
    start: usize,
    end: usize,
    min: i64,
    max: i64,
}

fn validate_num(text: &[char], c: &Capture) -> bool {
    let cap = &text[c.start..c.end];
    if cap.is_empty() || cap[0] == '0' {
        return false;
    }
    let s: String = cap.iter().collect();
    match s.parse::<i64>() {
        Ok(n) => c.min <= n && n <= c.max,
        Err(_) => false,
    }
}

/// Match `toks` against `text` exactly as Python's compiled regex would: find
/// the greedy-leftmost *structural* match to the end, then validate every
/// captured numeric group once. No retry to satisfy the numeric ranges.
fn full_match(toks: &[Tok], text: &[char]) -> bool {
    let mut caps: Vec<Capture> = Vec::new();
    if !match_here(toks, 0, text, 0, &mut caps) {
        return false;
    }
    caps.iter().all(|c| validate_num(text, c))
}

/// Structural backtracking match; records numeric captures but does not
/// validate their ranges (deferred to [`full_match`]).
fn match_here(toks: &[Tok], ti: usize, text: &[char], pos: usize, caps: &mut Vec<Capture>) -> bool {
    if ti == toks.len() {
        return pos == text.len();
    }
    match &toks[ti] {
        Tok::Lit(c) => {
            pos < text.len() && text[pos] == *c && match_here(toks, ti + 1, text, pos + 1, caps)
        }
        Tok::NotSlash => {
            pos < text.len() && text[pos] != '/' && match_here(toks, ti + 1, text, pos + 1, caps)
        }
        Tok::Class { neg, ranges } => {
            pos < text.len()
                && class_hit(*neg, ranges, text[pos])
                && match_here(toks, ti + 1, text, pos + 1, caps)
        }
        Tok::StarNotSlash => {
            let mut k = 0;
            while pos + k < text.len() && text[pos + k] != '/' {
                k += 1;
            }
            loop {
                if match_here(toks, ti + 1, text, pos + k, caps) {
                    return true;
                }
                if k == 0 {
                    return false;
                }
                k -= 1;
            }
        }
        Tok::StarAny => {
            let mut k = text.len() - pos;
            loop {
                if match_here(toks, ti + 1, text, pos + k, caps) {
                    return true;
                }
                if k == 0 {
                    return false;
                }
                k -= 1;
            }
        }
        Tok::SlashAltSlash => {
            if pos >= text.len() || text[pos] != '/' {
                return false;
            }
            if match_here(toks, ti + 1, text, pos + 1, caps) {
                return true;
            }
            let mut q = text.len();
            while q > pos + 1 {
                q -= 1;
                if text[q] == '/' && match_here(toks, ti + 1, text, q + 1, caps) {
                    return true;
                }
            }
            false
        }
        Tok::Alt(branches) => {
            let base = caps.len();
            for br in branches {
                let mut combined: Vec<Tok> = br.clone();
                combined.extend_from_slice(&toks[ti + 1..]);
                if match_here(&combined, 0, text, pos, caps) {
                    return true;
                }
                caps.truncate(base);
            }
            false
        }
        Tok::Num(min, max) => {
            let mut p = pos;
            if p < text.len() && (text[p] == '+' || text[p] == '-') {
                p += 1;
            }
            let dstart = p;
            while p < text.len() && text[p].is_ascii_digit() {
                p += 1;
            }
            if p == dstart {
                return false;
            }
            // `\d+` requires at least one digit; try the longest run first.
            let mut end = p;
            while end > dstart {
                caps.push(Capture { start: pos, end, min: *min, max: *max });
                if match_here(toks, ti + 1, text, end, caps) {
                    return true;
                }
                caps.pop();
                end -= 1;
            }
            false
        }
    }
}

/// Posix `os.path.normpath`-style normalization of an absolute-ish path.
fn normpath(path: &str) -> String {
    if path.is_empty() {
        return ".".to_string();
    }
    let is_abs = path.starts_with('/');
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if let Some(&last) = out.last() {
                    if last != ".." {
                        out.pop();
                        continue;
                    }
                }
                if !is_abs {
                    out.push("..");
                }
            }
            p => out.push(p),
        }
    }
    let joined = out.join("/");
    if is_abs {
        let mut s = String::from("/");
        s.push_str(&joined);
        s
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

fn posix_dirname(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(i) => &path[..i],
        None => "",
    }
}

/// Reproduce `EditorConfigParser.matches_filename`: build the effective glob
/// from the section pattern and the config file's directory, then match.
fn section_matches(config_path: &str, pattern: &str, target: &str) -> bool {
    let config_dir = normpath(posix_dirname(config_path));
    let mut glob = pattern.replace("\\#", "#").replace("\\;", ";");
    if glob.contains('/') {
        if glob.starts_with('/') {
            glob = glob[1..].to_string();
        }
        glob = posix_join(&config_dir, &glob);
    } else {
        glob = posix_join("**/", &glob);
    }
    let toks = translate(&glob);
    let text: Vec<char> = normpath(target).chars().collect();
    full_match(&toks, &text)
}

fn posix_join(a: &str, b: &str) -> String {
    if b.starts_with('/') {
        return b.to_string();
    }
    if a.is_empty() {
        return b.to_string();
    }
    let mut s = String::from(a);
    if !a.ends_with('/') {
        s.push('/');
    }
    s.push_str(b);
    s
}

// ---------------------------------------------------------------------------
// INI parsing (port of EditorConfigParser), target-aware.
// ---------------------------------------------------------------------------

struct Parsed {
    // in order, last write per key wins; the third field is the header of the
    // section that wrote the value
    options: Vec<(String, String, String)>,
    root: bool,
}

fn optval_strip_comment(mut v: &str) -> &str {
    // ';' and '#' are comment delimiters only if preceded by a space.
    if v.contains(';') || v.contains('#') {
        let bytes = v.as_bytes();
        for i in 1..bytes.len() {
            if (bytes[i] == b';' || bytes[i] == b'#') && bytes[i - 1] == b' ' {
                v = &v[..i - 1];
                break;
            }
        }
    }
    v
}

fn parse_section_header(line_trimmed: &str) -> Option<&str> {
    // \s*\[ header \]  where header excludes unescaped # and ;
    let s = line_trimmed;
    if !s.starts_with('[') {
        return None;
    }
    let close = s.rfind(']')?;
    if close <= 0 {
        return None;
    }
    let header = &s[1..close];
    // reject if it contains an unescaped # or ;
    let b = header.as_bytes();
    for i in 0..b.len() {
        if (b[i] == b'#' || b[i] == b';') && (i == 0 || b[i - 1] != b'\\') {
            return None;
        }
    }
    Some(header)
}

fn parse_option(line: &str) -> Option<(String, String)> {
    // \s*(name)\s*[:=]\s*(value)$   name = [^:=\s][^:=]*
    let trimmed = line.trim_start();
    let bytes = trimmed.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    // first char must not be : = or whitespace
    let first = bytes[0];
    if first == b':' || first == b'=' || first.is_ascii_whitespace() {
        return None;
    }
    // find first : or =
    let mut sep = None;
    for (i, &c) in bytes.iter().enumerate() {
        if c == b':' || c == b'=' {
            sep = Some(i);
            break;
        }
    }
    let sep = sep?;
    let name = trimmed[..sep].trim_end();
    if name.is_empty() {
        return None;
    }
    let value = trimmed[sep + 1..].trim_start();
    let value = optval_strip_comment(value).trim();
    let value = if value == "\"\"" { "" } else { value };
    Some((name.to_ascii_lowercase(), value.to_string()))
}

fn parse_config(config_path: &str, text: &str, target: &str) -> Parsed {
    let mut options: Vec<(String, String, String)> = Vec::new();
    let mut root = false;
    let mut in_section = false;
    let mut matching = false;
    let mut section = "";

    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let line = line.strip_prefix('\u{feff}').unwrap_or(line);
        if line.trim().is_empty() {
            continue;
        }
        let first = line.chars().next().unwrap();
        if first == '#' || first == ';' {
            continue;
        }
        let trimmed = line.trim_start();
        if let Some(header) = parse_section_header(trimmed) {
            in_section = true;
            matching = section_matches(config_path, header, target);
            section = header;
            continue;
        }
        if let Some((name, value)) = parse_option(line) {
            if !in_section && name == "root" {
                root = value.eq_ignore_ascii_case("true");
            }
            if matching {
                // last write wins: remove existing, push
                if let Some(slot) = options.iter_mut().find(|(k, _, _)| *k == name) {
                    slot.1 = value;
                    slot.2 = section.to_string();
                } else {
                    options.push((name, value, section.to_string()));
                }
            }
        }
    }
    Parsed { options, root }
}

// ---------------------------------------------------------------------------
// Resolution.
// ---------------------------------------------------------------------------

/// An EditorConfig file: its absolute path and its contents.
#[derive(Clone, Debug)]
pub struct EcFile {
    pub path: String,
    pub text: String,
}

fn is_ancestor_dir(dir: &str, target_dir: &str) -> bool {
    // dir applies to target_dir iff dir == target_dir or dir is a prefix
    // component-wise.
    if dir == target_dir {
        return true;
    }
    if dir == "/" {
        return target_dir.starts_with('/');
    }
    target_dir.starts_with(dir)
        && target_dir.as_bytes().get(dir.len()) == Some(&b'/')
}

/// Resolve EditorConfig properties for `target` given the `.editorconfig` files
/// discovered on the path (any order; only those in an ancestor directory of
/// `target` apply). Returns the final key/value pairs.
pub fn resolve(target: &str, files: &[EcFile]) -> Vec<(String, String)> {
    resolve_traced(target, files).properties
}

/// Where a resolved property came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Written in `files[file]`, in the section whose header is `section`.
    Section { file: usize, section: String },
    /// Not written anywhere: derived from another property by the reference
    /// preprocessing (`tab_width` from `indent_size`, `indent_size` from
    /// `indent_style = tab` and `tab_width`).
    Derived,
}

/// The result of [`resolve_traced`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolution {
    /// The final properties, exactly as [`resolve`] returns them.
    pub properties: Vec<(String, String)>,
    /// For each entry of `properties` (same order), where its value came from.
    /// A value the preprocessing rewrote in place (lowercased, or
    /// `indent_size = tab` replaced by the `tab_width` value) still points at
    /// the section that wrote the key.
    pub origins: Vec<Origin>,
    /// Indexes into `files` of the files that were read, nearest first, up to
    /// and including the one that says `root = true`.
    pub used: Vec<usize>,
    /// Index into `files` of the file that stopped the walk with `root = true`.
    pub root: Option<usize>,
}

/// Like [`resolve`], and also say which file and section set each property and
/// which files were consulted.
pub fn resolve_traced(target: &str, files: &[EcFile]) -> Resolution {
    let target = normpath(target);
    let target_dir = posix_dirname(&target).to_string();

    // Applicable files, nearest directory first.
    let mut applicable: Vec<usize> = (0..files.len())
        .filter(|&i| {
            let d = normpath(posix_dirname(&files[i].path));
            is_ancestor_dir(&d, &target_dir)
        })
        .collect();
    applicable.sort_by(|&a, &b| {
        let da = normpath(posix_dirname(&files[a].path));
        let db = normpath(posix_dirname(&files[b].path));
        db.len().cmp(&da.len())
    });

    let mut acc: Vec<(String, String)> = Vec::new();
    let mut origins: Vec<Origin> = Vec::new();
    let mut used = Vec::new();
    let mut root = None;
    for i in applicable {
        let f = &files[i];
        used.push(i);
        let parsed = parse_config(&f.path, &f.text, &target);
        // nearer (already in acc) wins: add only keys not present.
        for (k, v, section) in parsed.options {
            if !acc.iter().any(|(ak, _)| *ak == k) {
                acc.push((k, v));
                origins.push(Origin::Section { file: i, section });
            }
        }
        if parsed.root {
            root = Some(i);
            break;
        }
    }

    // preprocessing rewrites values in place and appends derived keys; it
    // never removes or reorders a key
    preprocess(&mut acc);
    origins.resize(acc.len(), Origin::Derived);
    Resolution { properties: acc, origins, used, root }
}

fn get<'a>(opts: &'a [(String, String)], k: &str) -> Option<&'a str> {
    opts.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.as_str())
}
fn set(opts: &mut Vec<(String, String)>, k: &str, v: String) {
    if let Some(slot) = opts.iter_mut().find(|(kk, _)| kk == k) {
        slot.1 = v;
    } else {
        opts.push((k.to_string(), v));
    }
}

fn preprocess(opts: &mut Vec<(String, String)>) {
    for name in [
        "end_of_line",
        "indent_style",
        "indent_size",
        "insert_final_newline",
        "trim_trailing_whitespace",
        "charset",
    ] {
        if let Some(v) = get(opts, name) {
            let lowered = v.to_ascii_lowercase();
            set(opts, name, lowered);
        }
    }
    if get(opts, "indent_style") == Some("tab") && get(opts, "indent_size").is_none() {
        set(opts, "indent_size", "tab".to_string());
    }
    if let Some(isz) = get(opts, "indent_size") {
        if isz != "tab" && get(opts, "tab_width").is_none() {
            let v = isz.to_string();
            set(opts, "tab_width", v);
        }
    }
    if get(opts, "indent_size") == Some("tab") {
        if let Some(tw) = get(opts, "tab_width") {
            let v = tw.to_string();
            set(opts, "indent_size", v);
        }
    }
}

/// Convenience: match a single section pattern (from a config at `config_path`)
/// against `target`. Exposed for tooling and tests.
pub fn matches(config_path: &str, pattern: &str, target: &str) -> bool {
    section_matches(config_path, pattern, target)
}

