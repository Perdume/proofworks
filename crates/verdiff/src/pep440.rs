//! PEP 440 acceptance — a faithful matcher of Python `packaging`'s
//! `VERSION_PATTERN` (case-insensitive, surrounding whitespace and a leading
//! `v` tolerated). Only *acceptance* is implemented (verified against the
//! Python core in research/round25); normalization/ordering are out of scope.
//!
//! Grammar (all segments after `release` optional):
//! ```text
//! v? (epoch: [0-9]+ '!')? release: [0-9]+ ('.' [0-9]+)*
//!   pre:  [-_.]? (a|b|c|rc|alpha|beta|pre|preview) [-_.]? [0-9]*
//!   post: ('-' [0-9]+) | ([-_.]? (post|rev|r) [-_.]? [0-9]*)
//!   dev:  [-_.]? dev [-_.]? [0-9]*
//!   local:'+' [0-9a-z]+ ([-_.] [0-9a-z]+)*
//! ```

use alloc::vec;
use alloc::vec::Vec;

fn is_sep(b: u8) -> bool {
    b == b'-' || b == b'_' || b == b'.'
}

/// End positions after an optional single `[-_.]` separator (always includes
/// `pos` for "no separator").
fn opt_sep(b: &[u8], pos: usize) -> Vec<usize> {
    if pos < b.len() && is_sep(b[pos]) {
        vec![pos, pos + 1]
    } else {
        vec![pos]
    }
}

/// End positions after `[0-9]*` (every count from 0 up to the full run).
fn opt_digits(b: &[u8], pos: usize) -> Vec<usize> {
    let mut end = pos;
    while end < b.len() && b[end].is_ascii_digit() {
        end += 1;
    }
    (pos..=end).collect()
}

fn digits1(b: &[u8], pos: usize) -> Option<usize> {
    let mut end = pos;
    while end < b.len() && b[end].is_ascii_digit() {
        end += 1;
    }
    if end > pos {
        Some(end)
    } else {
        None
    }
}

fn lit(b: &[u8], pos: usize, word: &str) -> Option<usize> {
    let w = word.as_bytes();
    if pos + w.len() <= b.len() && &b[pos..pos + w.len()] == w {
        Some(pos + w.len())
    } else {
        None
    }
}

/// `[0-9]+ ('.' [0-9]+)*` — all valid end positions (after each group).
fn release_ends(b: &[u8], pos: usize) -> Vec<usize> {
    let mut ends = Vec::new();
    let Some(mut cur) = digits1(b, pos) else {
        return ends;
    };
    ends.push(cur);
    while cur < b.len() && b[cur] == b'.' {
        if let Some(n) = digits1(b, cur + 1) {
            cur = n;
            ends.push(cur);
        } else {
            break;
        }
    }
    ends
}

const PRE_LABELS: &[&str] = &["alpha", "beta", "preview", "pre", "rc", "a", "b", "c"];
const POST_LABELS: &[&str] = &["post", "rev", "r"];

/// pre = `[-_.]? (label) [-_.]? [0-9]*` — present ends (absent handled by caller).
fn pre_ends(b: &[u8], pos: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for s1 in opt_sep(b, pos) {
        for label in PRE_LABELS {
            if let Some(after_label) = lit(b, s1, label) {
                for s2 in opt_sep(b, after_label) {
                    for e in opt_digits(b, s2) {
                        out.push(e);
                    }
                }
            }
        }
    }
    out
}

/// post = `('-' [0-9]+)` | `([-_.]? (post|rev|r) [-_.]? [0-9]*)`.
fn post_ends(b: &[u8], pos: usize) -> Vec<usize> {
    let mut out = Vec::new();
    // implicit post: '-' digits
    if pos < b.len() && b[pos] == b'-' {
        if let Some(e) = digits1(b, pos + 1) {
            out.push(e);
        }
    }
    for s1 in opt_sep(b, pos) {
        for label in POST_LABELS {
            if let Some(after_label) = lit(b, s1, label) {
                for s2 in opt_sep(b, after_label) {
                    for e in opt_digits(b, s2) {
                        out.push(e);
                    }
                }
            }
        }
    }
    out
}

/// dev = `[-_.]? dev [-_.]? [0-9]*`.
fn dev_ends(b: &[u8], pos: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for s1 in opt_sep(b, pos) {
        if let Some(after) = lit(b, s1, "dev") {
            for s2 in opt_sep(b, after) {
                for e in opt_digits(b, s2) {
                    out.push(e);
                }
            }
        }
    }
    out
}

/// local = `'+' [0-9a-z]+ ([-_.] [0-9a-z]+)*`.
fn local_end(b: &[u8], pos: usize) -> Option<usize> {
    if pos >= b.len() || b[pos] != b'+' {
        return None;
    }
    let alnum = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    let mut cur = pos + 1;
    let start = cur;
    while cur < b.len() && alnum(b[cur]) {
        cur += 1;
    }
    if cur == start {
        return None;
    }
    loop {
        if cur < b.len() && is_sep(b[cur]) {
            let seg = cur + 1;
            let mut c2 = seg;
            while c2 < b.len() && alnum(b[c2]) {
                c2 += 1;
            }
            if c2 == seg {
                return None; // separator with no following segment
            }
            cur = c2;
        } else {
            break;
        }
    }
    Some(cur)
}

/// Accept `s` as a PEP 440 version.
pub fn accepts(s: &str) -> bool {
    // ^\s* ... \s*$, case-insensitive, optional leading v.
    let trimmed = s.trim_matches(|c: char| c.is_ascii_whitespace());
    let lowered = trimmed.to_ascii_lowercase();
    let body = lowered.strip_prefix('v').unwrap_or(&lowered);
    let b = body.as_bytes();

    // optional epoch
    let mut start = 0usize;
    if let Some(bang) = body.find('!') {
        if digits1(b, 0) == Some(bang) {
            start = bang + 1;
        } else {
            // '!' present but not a clean epoch -> cannot match
            return false;
        }
    }

    let len = b.len();
    for rel in release_ends(b, start) {
        // pre: present or absent
        let mut after_pre = vec![rel];
        after_pre.extend(pre_ends(b, rel));
        for p1 in after_pre {
            let mut after_post = vec![p1];
            after_post.extend(post_ends(b, p1));
            for p2 in after_post {
                let mut after_dev = vec![p2];
                after_dev.extend(dev_ends(b, p2));
                for p3 in after_dev {
                    if p3 == len {
                        return true;
                    }
                    if let Some(e) = local_end(b, p3) {
                        if e == len {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}
