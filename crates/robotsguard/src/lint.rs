//! Lines that Google and CPython's `urllib.robotparser` read differently, or
//! that do not do what they look like they do.
//!
//! Every finding names the readers it is about. Each kind has an example in
//! `tests/lint.rs` where the models (which match the real parsers on the
//! oracle corpus) confirm the message.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::google::{self, Key};
use crate::python::{self, PyError, Version, pystr};

/// How much a finding matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Readers disagree, or a line is silently lost.
    Warning,
    /// Worth knowing; nothing is lost.
    Note,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Severity::Warning => "warning",
            Severity::Note => "note",
        }
    }
}

/// One lint finding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Stable identifier, e.g. `typo-key`.
    pub id: &'static str,
    /// 1-based line (Google's numbering: CR, LF, CR LF); 0 for the whole file.
    pub line: u32,
    pub severity: Severity,
    pub message: String,
}

/// Every lint id with a one-line description (for `--help` and the README).
pub const IDS: &[(&str, &str)] = &[
    ("bom-first-line", "UTF-8 byte order mark: Python reads it as part of the first line"),
    ("not-utf8", "bytes that are not UTF-8: Python 3.12 read() raises"),
    ("size-over-500kib", "Googlebot reads only the first 500 KiB"),
    ("line-too-long", "Google keeps only the first 16,663 bytes of a line"),
    ("nul-byte", "Google stops reading a line at a NUL byte"),
    ("python-line-break", "a character Python treats as a line break and Google does not"),
    ("unicode-space", "non-ASCII space around a key or value: Python strips it, Google does not"),
    ("typo-key", "a misspelled key Google accepts and Python ignores"),
    ("prefix-key", "a key Google accepts because it starts with a known key; Python ignores it"),
    ("missing-colon", "`key value` without a colon: Google reads it, Python ignores it"),
    ("unknown-key", "a directive Google ignores"),
    ("rule-before-agent", "Allow/Disallow before any User-agent line: every reader ignores it"),
    ("blank-line-in-group", "a blank line inside a group: Python before 3.13.14 ends the group there"),
    ("agent-not-token", "a user-agent value Google cuts to its leading letters"),
    ("empty-agent", "an empty user-agent: Google matches nothing, Python matches every crawler"),
    ("star-with-text", "`* something`: Google reads `*`, Python a crawler named `* something`"),
    ("dollar-inside", "`$` before the end of a pattern"),
    ("wildcard-old-python", "`*` or `$` in a pattern: Python before 3.13.14 compares them literally"),
    ("wildcard-ranking", "a wildcard rule next to opposite rules: Google and Python 3.13.14+ rank them differently"),
    ("index-htm", "Allow ending in /index.htm: Google also allows the directory itself"),
    ("group-repeated", "the same crawler in two groups: Python before 3.13.14 uses only the first"),
    ("delay-crash", "Crawl-delay/Request-rate numbers that make Python's read() raise ValueError"),
    ("sitemap-not-absolute", "Sitemap value that is not an absolute http(s) URL"),
    ("first-match-order", "a longer rule after a shorter opposite one: Python before 3.13.14 never reaches it"),
    ("agent-substring", "a crawler name that is part of other names: Python applies the group to those too"),
    ("percent-unreserved", "`%XX` for a plain character: Python decodes it, Google compares bytes"),
    ("python-read-error", "a line that makes Python's read() raise ValueError"),
];

/// Crawler names for `agent-substring` (product tokens as the crawlers send them).
#[rustfmt::skip]
const KNOWN_CRAWLERS: &[&str] = &[
    "Googlebot", "Googlebot-Image", "Googlebot-News", "Googlebot-Video", "Storebot-Google", "Google-Extended",
    "AdsBot-Google", "Mediapartners-Google", "Bingbot", "MSNBot", "AdIdxBot", "Slurp", "DuckDuckBot",
    "Baiduspider", "YandexBot", "Applebot", "Applebot-Extended", "facebookexternalhit", "Twitterbot",
    "LinkedInBot", "GPTBot", "ChatGPT-User", "OAI-SearchBot", "ClaudeBot", "Claude-User", "Claude-SearchBot",
    "CCBot", "PerplexityBot", "Bytespider", "Amazonbot", "PetalBot", "SemrushBot", "AhrefsBot", "MJ12bot",
    "DotBot", "SeznamBot", "Sogou", "ia_archiver", "archive.org_bot",
];

const UNSUPPORTED: &[&str] = &[
    "clean-param",
    "content-signal",
    "content-usage",
    "crawl-delay",
    "domain",
    "host",
    "noarchive",
    "nofollow",
    "noindex",
    "request-rate",
    "revisit-after",
    "visit-time",
];

fn show(b: &[u8]) -> String {
    let s = String::from_utf8_lossy(b);
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_control() || (ch as u32) > 0x7E && !ch.is_alphanumeric() {
            out.push_str(&format!("\\u{{{:x}}}", ch as u32));
        } else {
            out.push(ch);
        }
    }
    out
}

fn has_wildcard(p: &[u8]) -> bool {
    p.contains(&b'*') || p.last() == Some(&b'$')
}

/// Raw line contents in Google's numbering (bytes between CR/LF).
fn raw_lines(body: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < body.len() {
        if body[i] == b'\r' || body[i] == b'\n' {
            out.push(&body[start..i]);
            if body[i] == b'\r' && body.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
            start = i + 1;
        }
        i += 1;
    }
    out.push(&body[start..]);
    out
}

/// All findings, ordered by line.
pub fn lint(body: &[u8]) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut add = |id: &'static str, line: u32, severity: Severity, message: String| {
        out.push(Finding { id, line, severity, message });
    };

    if body.starts_with(b"\xEF\xBB\xBF") {
        add(
            "bom-first-line",
            1,
            Severity::Warning,
            "the file starts with a UTF-8 byte order mark. Google skips it, but Python's robotparser keeps it as part of \
             line 1, so it does not recognise the key on that line (a first `User-agent: *` is lost, and the rules \
             under it then belong to no group). Save the file as UTF-8 without BOM."
                .into(),
        );
    }
    let raws = raw_lines(body);
    if pystr::decode_utf8(body, pystr::Errors::Strict).is_none() {
        let line = raws.iter().position(|l| core::str::from_utf8(l).is_err()).map_or(0, |i| i as u32 + 1);
        add(
            "not-utf8",
            line,
            Severity::Warning,
            "bytes that are not UTF-8: Python 3.12 (and 3.13.0-3.13.7) raises UnicodeDecodeError in read(); Google \
             and later Pythons read the bytes as they are. Save the file as UTF-8."
                .into(),
        );
    }
    if body.len() > google::GOOGLEBOT_MAX_BYTES {
        let mut acc = 0usize;
        let mut line = 1u32;
        for (i, l) in raws.iter().enumerate() {
            acc += l.len() + 1;
            if acc > google::GOOGLEBOT_MAX_BYTES {
                line = i as u32 + 1;
                break;
            }
        }
        add(
            "size-over-500kib",
            line,
            Severity::Warning,
            format!(
                "the file is {} bytes; Googlebot reads only the first 512,000 (500 KiB) and ignores the rest, from line {line} on.",
                body.len()
            ),
        );
    }

    let lines = google::parse(body);
    let python_breaks: &[u32] = &[0x0B, 0x0C, 0x1C, 0x1D, 0x1E, 0x85, 0x2028, 0x2029];
    // Group bookkeeping in Google's terms.
    let mut in_group = false; // saw a user-agent line and no user-agent line since
    let mut after_rules = false; // the current group already has a rule
    let mut seen_agent = false;
    let mut pending_blank: Option<u32> = None;
    let mut group_rules: Vec<(u32, bool, Vec<u8>)> = Vec::new(); // (line, allow, pattern)
    let mut groups: Vec<Vec<(u32, bool, Vec<u8>)>> = Vec::new();
    let mut agents_seen: Vec<(Vec<u8>, u32)> = Vec::new(); // lower-cased token, first line
    let mut star_groups: Vec<u32> = Vec::new();
    let mut group_index = 0usize;
    let mut agent_lines: Vec<(Vec<u8>, Vec<u8>, u32, usize)> = Vec::new(); // (lower value, value, line, group)
    let flush = |rules: &mut Vec<(u32, bool, Vec<u8>)>, groups: &mut Vec<Vec<(u32, bool, Vec<u8>)>>| {
        if !rules.is_empty() {
            groups.push(core::mem::take(rules));
        }
    };

    for (k, l) in lines.iter().enumerate() {
        let n = l.number;
        let raw = raws.get(k).copied().unwrap_or(&[]);
        if l.meta.is_line_too_long {
            add(
                "line-too-long",
                n,
                Severity::Warning,
                format!(
                    "line {n} is longer than {} bytes; Google keeps only the first {} and drops the rest.",
                    google::MAX_LINE_BYTES,
                    google::MAX_LINE_BYTES
                ),
            );
        }
        if raw.contains(&0) {
            add("nul-byte", n, Severity::Warning, "a NUL byte: Google stops reading this line at it.".into());
        }
        if let Ok(s) = core::str::from_utf8(raw) {
            let cps: Vec<u32> = s.chars().map(|c| c as u32).collect();
            if let Some(c) = cps.iter().find(|c| python_breaks.contains(c)) {
                add(
                    "python-line-break",
                    n,
                    Severity::Warning,
                    format!(
                        "U+{c:04X} on this line: Python's splitlines() starts a new line there, Google does not, so the two \
                     read different keys and values. Use a plain line break."
                    ),
                );
            }
            let first_nonspace = cps.iter().position(|&c| !(c == 0x20 || c == 0x09));
            let lead = first_nonspace.map(|i| cps[i]);
            let trail = cps.iter().rev().find(|&&c| c != 0x20 && c != 0x09 && c != 0x0D).copied();
            let non_ascii_space = |c: u32| c > 0x7F && pystr::is_space(c);
            if lead.is_some_and(non_ascii_space) || trail.is_some_and(non_ascii_space) {
                add(
                    "unicode-space",
                    n,
                    Severity::Warning,
                    "a non-ASCII space (such as U+00A0 or U+3000) at the start or end of the line: Python strips it, \
                     Google keeps it as part of the key or value."
                        .into(),
                );
            }
        }
        if raw.is_empty() {
            if in_group {
                pending_blank = Some(n);
            }
            continue;
        }
        let Some(d) = &l.directive else {
            continue;
        };
        let key_lower: Vec<u8> = d.raw_key.to_ascii_lowercase();
        let canonical = matches!(key_lower.as_slice(), b"user-agent" | b"allow" | b"disallow" | b"sitemap");
        if l.meta.is_acceptable_typo {
            let as_ = match d.key {
                Key::UserAgent => "User-agent",
                Key::Disallow => "Disallow",
                _ => "Sitemap",
            };
            add(
                "typo-key",
                n,
                Severity::Warning,
                format!(
                    "`{}` is a misspelling Google accepts as {as_}; Python ignores the line. Write `{as_}`.",
                    show(&d.raw_key)
                ),
            );
        } else if d.key != Key::Unknown && !canonical {
            let as_ = match d.key {
                Key::UserAgent => "User-agent",
                Key::Allow => "Allow",
                Key::Disallow => "Disallow",
                _ => "Sitemap",
            };
            add(
                "prefix-key",
                n,
                Severity::Warning,
                format!(
                    "`{}` is not a robots.txt key, but Google reads it as {as_} because it starts with `{}`; Python \
                 ignores the line.",
                    show(&d.raw_key),
                    as_.to_ascii_lowercase()
                ),
            );
        }
        if l.meta.is_missing_colon_separator {
            add(
                "missing-colon",
                n,
                Severity::Warning,
                "no `:` after the key: Google still reads this line, Python ignores it. Add the colon.".into(),
            );
        }
        match d.key {
            Key::Unknown => {
                let lk = String::from_utf8_lossy(&key_lower).into_owned();
                let msg = if lk == "crawl-delay" {
                    "Google ignores Crawl-delay (Python's crawl_delay() and Bing read it).".into()
                } else if lk == "noindex" || lk == "nofollow" || lk == "noarchive" {
                    format!(
                        "Google does not support `{}` in robots.txt (use a robots meta tag or X-Robots-Tag header).",
                        show(&d.raw_key)
                    )
                } else if UNSUPPORTED.contains(&lk.as_str()) {
                    format!("Google ignores `{}`.", show(&d.raw_key))
                } else {
                    format!("`{}` is not a directive Google knows; it is ignored.", show(&d.raw_key))
                };
                add("unknown-key", n, Severity::Note, msg);
                if lk == "crawl-delay" || lk == "request-rate" {
                    let v = pystr::from_str(&String::from_utf8_lossy(&d.raw_value));
                    let parts: Vec<&[u32]> = if lk == "request-rate" {
                        v.split(|&c| c == b'/' as u32).collect()
                    } else {
                        alloc::vec![v.as_slice()]
                    };
                    let crash = (lk == "crawl-delay" || parts.len() == 2)
                        && parts.iter().all(|p| pystr::is_all_digits(pystr::strip(p), false))
                        && parts.iter().any(|p| !pystr::is_all_digits(pystr::strip(p), true));
                    let too_long = (lk == "crawl-delay" || parts.len() == 2)
                        && parts.iter().all(|p| pystr::is_all_digits(pystr::strip(p), false))
                        && parts.iter().any(|p| pystr::strip(p).len() > 4300);
                    if too_long && in_group {
                        add(
                            "delay-crash",
                            n,
                            Severity::Warning,
                            "a number of more than 4300 digits here makes Python's read() raise ValueError \
                             (int() refuses longer strings), so Python cannot use the file at all."
                                .into(),
                        );
                    } else if crash && in_group {
                        add("delay-crash", n, Severity::Warning,
                            "digits such as superscripts or circled numbers here make Python's read() raise ValueError \
                             (every release except 3.13.15 and later 3.13), so Python cannot use the file at all. Use 0-9."
                                .into());
                    }
                }
            }
            Key::Sitemap => {
                let v = d.value.to_ascii_lowercase();
                if !(v.starts_with(b"http://") || v.starts_with(b"https://")) {
                    add(
                        "sitemap-not-absolute",
                        n,
                        Severity::Note,
                        "Sitemap must be a full URL (https://...); Google ignores relative ones.".into(),
                    );
                }
            }
            Key::UserAgent => {
                if after_rules || !in_group {
                    flush(&mut group_rules, &mut groups);
                    group_index += 1;
                }
                if after_rules {
                    after_rules = false;
                }
                in_group = true;
                seen_agent = true;
                pending_blank = None;
                let v = &d.value;
                let star =
                    !v.is_empty() && v[0] == b'*' && (v.len() == 1 || matches!(v[1], b' ' | b'\t' | 0x0B | 0x0C));
                if v.is_empty() {
                    add("empty-agent", n, Severity::Warning,
                        "empty User-agent: Google applies this group to no crawler; Python treats the empty name as \
                         part of every crawler's name, so it applies the group to crawlers that have no group of their own."
                            .into());
                } else if star && v.len() > 1 {
                    add(
                        "star-with-text",
                        n,
                        Severity::Warning,
                        format!(
                            "`{}`: Google reads this as `*` (every crawler); Python reads a crawler named `{}`, which matches almost none.",
                            show(v),
                            show(v)
                        ),
                    );
                } else if !star {
                    let token = google::extract_user_agent(v);
                    if token.len() != v.len() {
                        if token.is_empty() {
                            add(
                                "agent-not-token",
                                n,
                                Severity::Warning,
                                format!(
                                    "`{}` does not start with a letter: Google never matches this line; Python matches it \
                                 as a substring of the crawler name.",
                                    show(v)
                                ),
                            );
                        } else {
                            add(
                                "agent-not-token",
                                n,
                                Severity::Warning,
                                format!(
                                    "Google compares only `{}` (letters, `-` and `_`) and ignores the rest of `{}`; Python \
                                 compares the whole value. Use just the product token, e.g. `{}`.",
                                    show(token),
                                    show(v),
                                    show(token)
                                ),
                            );
                        }
                    }
                }
                if star {
                    star_groups.push(n);
                    if star_groups.len() == 2 {
                        add(
                            "group-repeated",
                            n,
                            Severity::Note,
                            format!(
                                "a second `User-agent: *` group (the first is on line {}): Google and Python 3.13.14+ merge \
                             them; older Pythons use only the first.",
                                star_groups[0]
                            ),
                        );
                    }
                } else if !v.is_empty() {
                    let vl = v.to_ascii_lowercase();
                    let earlier =
                        agent_lines.iter().find(|(ul, _, _, g)| *g != group_index && *ul != vl && find_bytes(&vl, ul));
                    if let Some((_, u, m, _)) = earlier {
                        add(
                            "agent-substring",
                            n,
                            Severity::Warning,
                            format!(
                                "Python before 3.13.14 gives the crawler `{}` the group on line {m} instead, because \
                                 `{}` is part of its name and comes first; Google and 3.13.14+ use this group. Put this \
                                 group before line {m}.",
                                show(v),
                                show(u)
                            ),
                        );
                    } else {
                        let wider: Vec<&str> = KNOWN_CRAWLERS
                            .iter()
                            .filter(|k| {
                                let kl = k.to_ascii_lowercase().into_bytes();
                                kl != vl
                                    && find_bytes(&kl, &vl)
                                    && !(kl.starts_with(&vl) && kl.get(vl.len()) == Some(&b'-'))
                            })
                            .copied()
                            .collect();
                        if !wider.is_empty() {
                            let mut shown: Vec<&str> = Vec::new();
                            for k in &wider {
                                let family = shown.iter().any(|f| {
                                    k.len() > f.len()
                                        && k[..f.len()].eq_ignore_ascii_case(f)
                                        && k.as_bytes()[f.len()] == b'-'
                                });
                                if !family && shown.len() < 3 {
                                    shown.push(k);
                                }
                            }
                            add(
                                "agent-substring",
                                n,
                                Severity::Warning,
                                format!(
                                    "Python applies this group to every crawler whose name contains `{}`, such as {}{}; \
                                     Google applies it only to a crawler named exactly `{}`.",
                                    show(v),
                                    shown.join(", "),
                                    if wider.len() > shown.len() { " and more" } else { "" },
                                    show(v)
                                ),
                            );
                        }
                    }
                    agent_lines.push((vl, v.clone(), n, group_index));
                    let lower = google::extract_user_agent(v).to_ascii_lowercase();
                    let key = if lower.is_empty() { v.to_ascii_lowercase() } else { lower };
                    if let Some((_, first)) = agents_seen.iter().find(|(a, _)| *a == key) {
                        if *first != n {
                            add(
                                "group-repeated",
                                n,
                                Severity::Note,
                                format!(
                                    "`{}` already has a group (line {first}): Google and Python 3.13.14+ merge the groups; \
                                 older Pythons use only the first one.",
                                    show(v)
                                ),
                            );
                        }
                    } else {
                        agents_seen.push((key, n));
                    }
                }
            }
            Key::Allow | Key::Disallow => {
                let allow = d.key == Key::Allow;
                if !seen_agent {
                    add("rule-before-agent", n, Severity::Warning,
                        "this rule comes before any User-agent line, so no crawler follows it. Put it under `User-agent: *`."
                            .into());
                    continue;
                }
                if let Some(b) = pending_blank.take() {
                    add(
                        "blank-line-in-group",
                        b,
                        Severity::Warning,
                        format!(
                            "a blank line inside a group: Google keeps reading the group, but Python before 3.13.14 \
                         (3.12, 3.13.0-3.13.13, 3.14.0-3.14.4) ends the group here and ignores the rule on line {n}."
                        ),
                    );
                }
                after_rules = true;
                let p = &d.value;
                if let Some(i) = p.iter().position(|&b| b == b'$') {
                    if i + 1 != p.len() {
                        add(
                            "dollar-inside",
                            n,
                            Severity::Warning,
                            format!(
                                "`$` is special only at the end of a pattern: Google matches this `$` literally, Python \
                             3.13.14+ drops the rule, older Pythons compare `%24`. Pattern: `{}`.",
                                show(p)
                            ),
                        );
                    }
                }
                if has_wildcard(p) {
                    add(
                        "wildcard-old-python",
                        n,
                        Severity::Note,
                        format!(
                            "Python before 3.13.14 has no wildcards: it compares `*` and `$` in `{}` literally, so the rule \
                         only matches URLs that contain them.",
                            show(p)
                        ),
                    );
                }
                if allow {
                    if let Some(slash) = p.iter().rposition(|&b| b == b'/') {
                        if p[slash..].starts_with(b"/index.htm") {
                            add(
                                "index-htm",
                                n,
                                Severity::Note,
                                format!(
                                    "Google also allows the directory itself (`{}`), as if `Allow: {}$` were written.",
                                    show(&p[..=slash]),
                                    show(&p[..=slash])
                                ),
                            );
                        }
                    }
                }
                let mut i = 0;
                while i + 2 < p.len() {
                    if p[i] == b'%' {
                        if let (Some(h), Some(l)) = (hex(p[i + 1]), hex(p[i + 2])) {
                            let c = h * 16 + l;
                            if c.is_ascii_alphanumeric() || b"-._~/".contains(&c) {
                                let advice = if c == b'/' {
                                    String::from(
                                        "No spelling makes the two agree (RFC 3986 treats `%2F` and `/` as different).",
                                    )
                                } else {
                                    format!("Write `{}`.", c as char)
                                };
                                add(
                                    "percent-unreserved",
                                    n,
                                    Severity::Warning,
                                    format!(
                                        "`%{}` in `{}` stands for `{}`: Python decodes it on both sides, so the rule \
                                         also matches URLs with a plain `{}`; Google compares bytes and matches only \
                                         URLs that contain `%{}` itself. {advice}",
                                        show(&p[i + 1..i + 3]),
                                        show(p),
                                        c as char,
                                        c as char,
                                        show(&p[i + 1..i + 3]),
                                    ),
                                );
                                break;
                            }
                        }
                    }
                    i += 1;
                }
                group_rules.push((n, allow, p.clone()));
            }
        }
    }
    flush(&mut group_rules, &mut groups);
    for g in &groups {
        for (n, allow, p) in g {
            if p.contains(&b'*') && g.iter().any(|(_, a, q)| a != allow && !q.is_empty() && !q.contains(&b'*')) {
                add(
                    "wildcard-ranking",
                    *n,
                    Severity::Note,
                    format!(
                        "Google ranks rules by pattern length; Python 3.13.14+ ranks `{}` by how much of the URL it \
                     matched. Next to a {} rule they can decide differently: check the URLs you care about with \
                     `robotsguard check`.",
                        show(p),
                        if *allow { "Disallow" } else { "Allow" }
                    ),
                );
                break;
            }
        }
    }
    for g in &groups {
        for (j, (n2, a2, p2)) in g.iter().enumerate() {
            if p2.is_empty() || has_wildcard(p2) {
                continue;
            }
            // Python before 3.13.14 reads an empty Disallow as "allow everything".
            let earlier = g[..j].iter().find(|(_, a1, p1)| {
                !has_wildcard(p1) && (*a1 || p1.is_empty()) != *a2 && p2.starts_with(p1) && (p2.len() > p1.len() || *a2)
            });
            let Some((n1, a1, p1)) = earlier else { continue };
            let kind = |a: bool| if a { "Allow" } else { "Disallow" };
            let msg = if p1.is_empty() {
                format!(
                    "the empty `{}:` on line {n1} means \"allow everything\" to Python before 3.13.14, which uses the \
                     first matching rule, so this Disallow never applies there; Google and 3.13.14+ ignore the empty \
                     rule. Remove it.",
                    kind(*a1)
                )
            } else {
                format!(
                    "Python before 3.13.14 uses the first matching rule, so for URLs starting with `{}` it follows \
                     line {n1} (`{}: {}`) and never reaches this rule; Google and 3.13.14+ use the longest match{}. \
                     Put this line first to get the same answer everywhere.",
                    show(p2),
                    kind(*a1),
                    show(p1),
                    if p2.len() == p1.len() { ", and Allow wins a tie" } else { "" }
                )
            };
            add("first-match-order", *n2, Severity::Warning, msg);
        }
    }
    let failing: Vec<Version> = Version::ALL
        .iter()
        .copied()
        .filter(|&v| matches!(python::parse(body, v).error, Some(PyError::ReadValueError | PyError::UrlValueError)))
        .collect();
    if let Some(&first) = failing.first() {
        // The parse stops at the line that raises, so the failing prefixes are
        // exactly those that contain it: search for the shortest one.
        let ends: Vec<usize> = line_ends(body);
        let (mut lo, mut hi) = (0usize, ends.len() - 1);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if python::parse(&body[..ends[mid]], first).error.is_some() {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        let line = lo as u32 + 1;
        if !out.iter().any(|f| f.id == "delay-crash" && f.line == line) {
            let names: Vec<&str> = failing.iter().map(|&v| crate::Dialect::Python(v).name()).collect();
            out.push(Finding {
                id: "python-read-error",
                line,
                severity: Severity::Warning,
                message: format!(
                    "read() raises ValueError on this line in {}, so Python cannot use the file at all (a rule path \
                     that urlparse rejects, or a number int() cannot read); Google reads it.",
                    names.join(", ")
                ),
            });
        }
    }
    out.sort_by_key(|f| f.line);
    out
}

/// Byte offset just past each line terminator (the end of the body for the last line).
fn line_ends(body: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < body.len() {
        if body[i] == b'\r' || body[i] == b'\n' {
            if body[i] == b'\r' && body.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
            out.push(i + 1);
        }
        i += 1;
    }
    out.push(body.len());
    out
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || hay.windows(needle.len()).any(|w| w == needle)
}
