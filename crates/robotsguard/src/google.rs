//! Google's robots.txt parser and matcher, ported from
//! [google/robotstxt](https://github.com/google/robotstxt) `robots.cc` at
//! commit `22b355ff` byte for byte (the code Googlebot runs).
//!
//! What it does, in the order `robots.cc` does it:
//!
//! - Lines end at CR, LF or CR LF; a UTF-8 byte order mark is skipped (and so
//!   is any prefix of one); a line keeps at most 16,663 bytes; a NUL byte ends
//!   the line as far as the parser is concerned.
//! - `#` starts a comment; ASCII whitespace around keys and values is dropped;
//!   a line without `:` still counts when it is exactly `key value`.
//! - Keys match by **prefix**, ASCII case-insensitively: `user-agent`, `allow`,
//!   `disallow`, `sitemap`, plus the typos Google accepts (`useragent`,
//!   `user agent`, `dissallow`, `dissalow`, `disalow`, `diasllow`, `disallaw`,
//!   `site-map`).
//! - Allow/Disallow values are percent-encoded where they hold non-ASCII bytes,
//!   and `%xx` escapes are upper-cased. URL paths are taken as given.
//! - A user-agent line names `*` when the value is `*` or starts with `*` and
//!   whitespace; otherwise only the leading `[A-Za-z_-]` run of the value is
//!   compared, ASCII case-insensitively, with the crawler's name.
//! - Consecutive user-agent lines share a group; groups for the same agent
//!   anywhere in the file merge. If any group names the crawler, `*` groups are
//!   ignored for it.
//! - The longest matching pattern wins (`*` matches any run, a final `$` anchors
//!   the end); on a tie Allow wins. An Allow ending in `/index.htm…` that does
//!   not match also tries the directory itself (`/dir/` + `$`).

use alloc::string::String;
use alloc::vec::Vec;

/// Longest line the parser keeps, in bytes (`kMaxLineLen - 1`).
pub const MAX_LINE_BYTES: usize = 2083 * 8 - 1;

/// Googlebot reads at most this many bytes of a robots.txt file (500 KiB,
/// documented in Google Search Central; the library itself has no limit).
pub const GOOGLEBOT_MAX_BYTES: usize = 500 * 1024;

/// The key of a directive line, as `GetKeyType` classifies it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    UserAgent,
    Allow,
    Disallow,
    Sitemap,
    Unknown,
}

/// `RobotsParseHandler::LineMetadata`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineMeta {
    pub is_empty: bool,
    pub has_comment: bool,
    pub is_comment: bool,
    pub has_directive: bool,
    pub is_acceptable_typo: bool,
    pub is_line_too_long: bool,
    pub is_missing_colon_separator: bool,
}

impl LineMeta {
    /// The bit layout the oracle driver prints (`gprobe.cc`).
    pub fn bits(&self) -> u8 {
        (self.is_empty as u8)
            | (self.has_comment as u8) << 1
            | (self.is_comment as u8) << 2
            | (self.has_directive as u8) << 3
            | (self.is_acceptable_typo as u8) << 4
            | (self.is_line_too_long as u8) << 5
            | (self.is_missing_colon_separator as u8) << 6
    }
}

/// A key/value pair the parser hands to its handler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directive {
    pub key: Key,
    /// The key as written (after trimming), e.g. `Dissallow`.
    pub raw_key: Vec<u8>,
    /// The value handed to the handler: escaped for every key but
    /// user-agent and sitemap.
    pub value: Vec<u8>,
    /// The value as written (trimmed, not escaped).
    pub raw_value: Vec<u8>,
}

/// One line of the file as the parser saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// 1-based line number (Google's numbering: CR, LF, CR LF).
    pub number: u32,
    pub directive: Option<Directive>,
    pub meta: LineMeta,
}

/// Split and classify every line (`RobotsTxtParser::Parse`).
pub fn parse(body: &[u8]) -> Vec<Line> {
    const BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];
    let mut out = Vec::new();
    let mut buf: Vec<u8> = Vec::new();
    let mut too_long = false;
    let mut line_num = 0u32;
    let mut bom_pos = 0usize;
    let mut last_was_cr = false;
    for &ch in body {
        if bom_pos < BOM.len() {
            let hit = ch == BOM[bom_pos];
            bom_pos += 1;
            if hit {
                continue;
            }
        }
        bom_pos = BOM.len();
        if ch != b'\n' && ch != b'\r' {
            if buf.len() < MAX_LINE_BYTES {
                buf.push(ch);
            } else {
                too_long = true;
            }
        } else {
            let crlf_continuation = buf.is_empty() && last_was_cr && ch == b'\n';
            if !crlf_continuation {
                line_num += 1;
                out.push(parse_line(line_num, &buf, too_long));
                too_long = false;
            }
            buf.clear();
            last_was_cr = ch == b'\r';
        }
    }
    line_num += 1;
    out.push(parse_line(line_num, &buf, too_long));
    out
}

fn is_ascii_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

fn strip(s: &[u8]) -> &[u8] {
    let mut a = 0;
    let mut b = s.len();
    while a < b && is_ascii_ws(s[a]) {
        a += 1;
    }
    while b > a && is_ascii_ws(s[b - 1]) {
        b -= 1;
    }
    &s[a..b]
}

fn starts_with_ignore_case(s: &[u8], prefix: &str) -> bool {
    s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

/// `GetKeyType`, with the typo flag.
pub fn key_type(key: &[u8]) -> (Key, bool) {
    let sw = |p: &str| starts_with_ignore_case(key, p);
    let ua_typo = sw("useragent") || sw("user agent");
    if sw("user-agent") || ua_typo {
        return (Key::UserAgent, ua_typo);
    }
    if sw("allow") {
        return (Key::Allow, false);
    }
    let dis_typo = sw("dissallow") || sw("dissalow") || sw("disalow") || sw("diasllow") || sw("disallaw");
    if sw("disallow") || dis_typo {
        return (Key::Disallow, dis_typo);
    }
    let sm_typo = sw("site-map");
    if sw("sitemap") || sm_typo {
        return (Key::Sitemap, sm_typo);
    }
    (Key::Unknown, false)
}

fn parse_line(number: u32, raw: &[u8], too_long: bool) -> Line {
    // The rest of the parser works on a C string.
    let line = match raw.iter().position(|&b| b == 0) {
        Some(i) => &raw[..i],
        None => raw,
    };
    let mut meta = LineMeta { is_line_too_long: too_long, ..LineMeta::default() };
    let mut line = line;
    if let Some(i) = line.iter().position(|&b| b == b'#') {
        meta.has_comment = true;
        line = &line[..i];
    }
    let line = strip(line);
    if line.is_empty() {
        if meta.has_comment {
            meta.is_comment = true;
        } else {
            meta.is_empty = true;
        }
        return Line { number, directive: None, meta };
    }
    let mut sep = line.iter().position(|&b| b == b':');
    if sep.is_none() {
        sep = line.iter().position(|&b| b == b' ' || b == b'\t');
        if let Some(s) = sep {
            let mut v = s;
            while v < line.len() && (line[v] == b' ' || line[v] == b'\t') {
                v += 1;
            }
            if line[v..].iter().any(|&b| b == b' ' || b == b'\t') {
                return Line { number, directive: None, meta };
            }
            meta.is_missing_colon_separator = true;
        }
    }
    let Some(sep) = sep else {
        return Line { number, directive: None, meta };
    };
    let key = strip(&line[..sep]);
    if key.is_empty() {
        return Line { number, directive: None, meta };
    }
    let value = strip(&line[sep + 1..]);
    meta.has_directive = true;
    let (kind, typo) = key_type(key);
    meta.is_acceptable_typo = typo;
    let raw_value = value.to_vec();
    let value = match kind {
        Key::UserAgent | Key::Sitemap => raw_value.clone(),
        _ => escape_pattern(&raw_value),
    };
    Line { number, directive: Some(Directive { key: kind, raw_key: key.to_vec(), value, raw_value }), meta }
}

/// `MaybeEscapePattern`: percent-encode bytes >= 0x80 and upper-case the hex
/// digits of existing `%xx` escapes.
pub fn escape_pattern(src: &[u8]) -> Vec<u8> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = Vec::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        let c = src[i];
        if c == b'%' && i + 2 < src.len() && src[i + 1].is_ascii_hexdigit() && src[i + 2].is_ascii_hexdigit() {
            out.push(b'%');
            out.push(src[i + 1].to_ascii_uppercase());
            out.push(src[i + 2].to_ascii_uppercase());
            i += 3;
        } else if c >= 0x80 {
            out.push(b'%');
            out.push(HEX[(c >> 4) as usize]);
            out.push(HEX[(c & 15) as usize]);
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// `GetPathParamsQuery`: the path, params and query of a URL (no fragment),
/// always starting with `/`.
pub fn path_params_query(url: &[u8]) -> Vec<u8> {
    const NPOS: usize = usize::MAX;
    let find_first_of = |set: &[u8], from: usize| -> usize {
        url.iter().skip(from).position(|b| set.contains(b)).map_or(NPOS, |p| p + from)
    };
    let find = |pat: &[u8], from: usize| -> usize {
        if from > url.len() {
            return NPOS;
        }
        url[from..].windows(pat.len()).position(|w| w == pat).map_or(NPOS, |p| p + from)
    };
    let search_start = if url.len() >= 2 && url[0] == b'/' && url[1] == b'/' { 2 } else { 0 };
    let early_path = find_first_of(b"/?;", search_start);
    let mut protocol_end = find(b"://", search_start);
    if early_path < protocol_end {
        protocol_end = NPOS;
    }
    if protocol_end == NPOS {
        protocol_end = search_start;
    } else {
        protocol_end += 3;
    }
    let path_start = find_first_of(b"/?;", protocol_end);
    if path_start != NPOS {
        let hash_pos = find(b"#", search_start);
        if hash_pos < path_start {
            return b"/".to_vec();
        }
        let path_end = if hash_pos == NPOS { url.len() } else { hash_pos };
        let mut out = Vec::new();
        if url[path_start] != b'/' {
            out.push(b'/');
        }
        out.extend_from_slice(&url[path_start..path_end]);
        return out;
    }
    b"/".to_vec()
}

/// `RobotsMatchStrategy::Matches`: does `pattern` match a prefix of `path`
/// (`*` any run, `$` at the very end anchors)?
pub fn matches(path: &[u8], pattern: &[u8]) -> bool {
    let pathlen = path.len();
    let mut pos: Vec<usize> = Vec::with_capacity(pathlen + 1);
    pos.push(0);
    for (k, &p) in pattern.iter().enumerate() {
        if p == b'$' && k + 1 == pattern.len() {
            return *pos.last().unwrap_or(&0) == pathlen;
        }
        if p == b'*' {
            let first = pos[0];
            pos.clear();
            pos.extend(first..=pathlen);
        } else {
            pos.retain_mut(|q| {
                if *q < pathlen && path[*q] == p {
                    *q += 1;
                    true
                } else {
                    false
                }
            });
            if pos.is_empty() {
                return false;
            }
        }
    }
    true
}

/// The leading `[A-Za-z_-]` run of a user-agent value (`ExtractUserAgent`).
pub fn extract_user_agent(ua: &[u8]) -> &[u8] {
    let n = ua.iter().take_while(|&&b| b.is_ascii_alphabetic() || b == b'-' || b == b'_').count();
    &ua[..n]
}

/// Whether a crawler name is one Google's matcher can ever match
/// (`IsValidUserAgentToObey`): non-empty and only `[A-Za-z_-]`.
pub fn is_valid_user_agent_to_obey(ua: &[u8]) -> bool {
    !ua.is_empty() && extract_user_agent(ua).len() == ua.len()
}

/// A rule that matched: its line, priority (pattern length) and pattern.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub priority: i64,
    pub line: u32,
    /// The pattern that matched (escaped); for the index.htm fallback this is
    /// the derived `/dir/$` pattern.
    pub pattern: Vec<u8>,
}

/// The matcher's answer for one URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub allowed: bool,
    /// `RobotsMatcher::matching_line()`: 0 when no rule matched.
    pub matching_line: u32,
    /// Some group in the file named this crawler (then `*` groups are ignored).
    pub ever_seen_specific_agent: bool,
    /// The rule behind the verdict, if one decided it (`allowed` follows from
    /// it; `None` means no rule applied and the default, allowed, stands).
    pub decided_by: Option<(bool, Match)>,
    /// The path the rules were matched against (`GetPathParamsQuery`).
    pub path: Vec<u8>,
}

#[derive(Default)]
struct Hier {
    global: Option<Match>,
    specific: Option<Match>,
}

fn prio(m: &Option<Match>) -> i64 {
    m.as_ref().map_or(-1, |m| m.priority)
}

/// `RobotsMatcher::AllowedByRobots` for a parsed file.
pub fn check_lines(lines: &[Line], agents: &[&[u8]], url: &[u8]) -> Verdict {
    let mut path = path_params_query(url);
    if let Some(i) = path.iter().position(|&b| b == 0) {
        path.truncate(i); // the matcher keeps the path as a C string
    }
    let mut allow = Hier::default();
    let mut disallow = Hier::default();
    let (mut seen_global, mut seen_specific, mut ever_specific, mut seen_separator) = (false, false, false, false);

    fn record(h: &mut Hier, specific: bool, m: Match) {
        let slot = if specific { &mut h.specific } else { &mut h.global };
        if prio(slot) < m.priority {
            *slot = Some(m);
        }
    }

    for line in lines {
        let Some(d) = &line.directive else { continue };
        match d.key {
            Key::UserAgent => {
                if seen_separator {
                    seen_specific = false;
                    seen_global = false;
                    seen_separator = false;
                }
                let v = &d.value;
                if !v.is_empty() && v[0] == b'*' && (v.len() == 1 || is_c_space(v[1])) {
                    seen_global = true;
                } else {
                    let token = extract_user_agent(v);
                    if agents.iter().any(|a| a.eq_ignore_ascii_case(token)) {
                        ever_specific = true;
                        seen_specific = true;
                    }
                }
            }
            Key::Allow | Key::Disallow => {
                if !(seen_global || seen_specific) {
                    continue;
                }
                seen_separator = true;
                let is_allow = d.key == Key::Allow;
                let target = if is_allow { &mut allow } else { &mut disallow };
                if matches(&path, &d.value) {
                    let m = Match { priority: d.value.len() as i64, line: line.number, pattern: d.value.clone() };
                    record(target, seen_specific, m);
                } else if is_allow {
                    // HandleAllow: "/dir/index.htm*" also allows "/dir/" exactly.
                    if let Some(slash) = d.value.iter().rposition(|&b| b == b'/') {
                        if d.value[slash..].starts_with(b"/index.htm") {
                            let mut pat = d.value[..=slash].to_vec();
                            pat.push(b'$');
                            if matches(&path, &pat) {
                                let m = Match { priority: pat.len() as i64, line: line.number, pattern: pat };
                                record(target, seen_specific, m);
                            }
                        }
                    }
                }
            }
            Key::Sitemap | Key::Unknown => {}
        }
    }

    // RobotsMatcher::disallow() and matching_line().
    let (a, d) = if ever_specific { (&allow.specific, &disallow.specific) } else { (&allow.global, &disallow.global) };
    let decided_disallow = if prio(&allow.specific) > 0 || prio(&disallow.specific) > 0 {
        Some(prio(&disallow.specific) > prio(&allow.specific))
    } else if ever_specific {
        None
    } else if prio(&disallow.global) > 0 || prio(&allow.global) > 0 {
        Some(prio(&disallow.global) > prio(&allow.global))
    } else {
        None
    };
    let higher_is_disallow = prio(d) > prio(a);
    let matching_line =
        if higher_is_disallow { d.as_ref().map_or(0, |m| m.line) } else { a.as_ref().map_or(0, |m| m.line) };
    let decided_by = match decided_disallow {
        Some(true) => d.clone().map(|m| (false, m)),
        Some(false) => a.clone().map(|m| (true, m)),
        None => None,
    };
    Verdict {
        allowed: decided_disallow != Some(true),
        matching_line,
        ever_seen_specific_agent: ever_specific,
        decided_by,
        path,
    }
}

/// C `isspace` in the C locale.
fn is_c_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// Parse and match in one step: Google's verdict for `agent` fetching `url`.
pub fn check(body: &[u8], agent: &str, url: &str) -> Verdict {
    check_lines(&parse(body), &[agent.as_bytes()], url.as_bytes())
}

/// The parse callbacks in `gprobe.cc`'s format, for oracle comparison.
pub fn events(lines: &[Line]) -> String {
    use core::fmt::Write;
    let mut s = String::new();
    let hex = |v: &[u8]| -> String {
        let mut h = String::with_capacity(v.len() * 2);
        for b in v {
            let _ = write!(h, "{b:02x}");
        }
        h
    };
    for l in lines {
        if let Some(d) = &l.directive {
            let t = match d.key {
                Key::UserAgent => 'U',
                Key::Allow => 'A',
                Key::Disallow => 'D',
                Key::Sitemap => 'S',
                Key::Unknown => 'X',
            };
            if t == 'X' {
                let _ = write!(s, " X{}:{}:{}", l.number, hex(&d.raw_key), hex(&d.value));
            } else {
                let _ = write!(s, " {}{}:{}", t, l.number, hex(&d.value));
            }
        }
        let _ = write!(s, " M{}:{}", l.number, l.meta.bits());
    }
    s
}
