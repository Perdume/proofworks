//! Cross-dialect translation.
//!
//! Every source token is matched with the target dialect's shortest token
//! that prints the same text: first by [`Spec::canonical`] equality, then
//! by rendering both at a fixed sample of instants (every month, weekday
//! and hour, year ends, half-hour offsets, DST in both hemispheres) in the
//! requested locale. The finished pattern is rendered in both dialects at
//! the same sample and reported as verified only when every output agrees.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::civil::{Instant, Moment};
use crate::spec::Spec;
use crate::tz::Zone;
use crate::{Dialect, Family, Locale, PatternError, TokenKind, render, tokens_in};

/// A source token without an equivalent in the target dialect. It is copied
/// into the translation as a quoted literal of its source text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Untranslatable {
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub reason: String,
}

/// Result of [`translate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Translation {
    pub pattern: String,
    pub untranslatable: Vec<Untranslatable>,
    /// Both dialects print the same text for every sample instant (always
    /// false when a token is untranslatable).
    pub verified: bool,
}

/// Sample instants (seconds, nanoseconds, zone) the equivalence check and
/// the final verification render.
fn samples() -> Vec<(Instant, Zone)> {
    const ZONES: [&str; 9] =
        ["UTC", "America/New_York", "Asia/Kolkata", "America/St_Johns", "Europe/London", "Australia/Sydney", "Asia/Seoul", "Pacific/Chatham", "Europe/Dublin"];
    let mut out = Vec::new();
    let fixed: [(i64, u32, &str); 16] = [
        (1767013509, 123456789, "UTC"),              // 2025-12-29T13:05:09Z Mon, ISO week 2026-W01
        (1735484400, 0, "America/New_York"),         // 2024-12-29T15:00Z Sun
        (1609545599, 999000000, "Asia/Kolkata"),     // 2021-01-01T23:59:59.999Z
        (1709208000, 0, "America/St_Johns"),         // 2024-02-29T12:00Z
        (1672531200, 0, "Europe/London"),            // 2023-01-01T00:00Z
        (1798804800, 0, "Australia/Sydney"),         // 2027-01-01T12:00Z
        (1262541600, 0, "Asia/Seoul"),               // 2010-01-03T18:00Z
        (253402300799, 999999999, "UTC"),            // 9999-12-31T23:59:59.999999999Z
        (-11670965513, 6000000, "America/New_York"), // 1600-02-29T09:08:07.006Z, LMT -4:56:02
        (1230508800, 0, "Asia/Kolkata"),             // 2008-12-29T00:00Z
        (946684799, 1, "America/St_Johns"),          // 1999-12-31T23:59:59.000000001Z
        (0, 0, "Europe/London"),                     // 1970-01-01T00:00Z
        (1756635072, 10000000, "Australia/Sydney"),  // 2025-08-31T10:11:12.01Z
        (1757260800, 250000000, "Asia/Seoul"),       // 2025-09-07T16:00:00.25Z
        (1767182400, 0, "Pacific/Chatham"),          // 2025-12-31T12:00Z, 2026-01-01T01:45+13:45
        (1751587200, 0, "Europe/Dublin"),            // 2025-07-04T00:00Z, IST (negative DST)
    ];
    for &(s, n, z) in fixed.iter() {
        out.push((Instant::new(s, n), Zone::builtin(z).unwrap()));
    }
    // Every hour of the day, month and weekday, at varied minutes, seconds
    // and fractions, in every sample zone.
    let base = 1704067200; // 2024-01-01T00:00Z
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for i in 0..96i64 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let secs = base + i * (33 * 86_400 + 3_600 + 61) + (x % 3_600) as i64;
        let nanos = (x >> 20) as u32 % 1_000_000_000;
        out.push((Instant::new(secs, nanos), Zone::builtin(ZONES[i as usize % ZONES.len()]).unwrap()));
    }
    out
}

fn renders_equal(a: &Spec, b: &Spec, locale: Locale, samples: &[(Instant, Zone)]) -> bool {
    samples.iter().all(|(t, z)| {
        let m = Moment::new(*t, z);
        a.render(&m, locale) == b.render(&m, locale)
    })
}

/// `strict`: the same canonical meaning; otherwise the same output at every
/// sample instant.
fn equivalent(a: &Spec, b: &Spec, locale: Locale, samples: &[(Instant, Zone)], strict: bool) -> bool {
    if matches!(a, Spec::Literal(_)) || matches!(b, Spec::Literal(_)) {
        return false;
    }
    let (ca, cb) = (a.canonical(), b.canonical());
    // Zone names come from per-library tables that agree in most zones and
    // differ in some (java.time LHDT, tzdata +11): only the same table counts.
    if strict || matches!(ca, Spec::Zone(..)) || matches!(cb, Spec::Zone(..)) { ca == cb } else { renders_equal(&ca, &cb, locale, samples) }
}

/// Candidate tokens of a dialect, shortest and most familiar first.
fn candidates(d: Dialect, locale: Locale) -> Vec<(String, TokenKind)> {
    let mut texts: Vec<String> = Vec::new();
    match d.family() {
        Family::Ldml => {
            const LETTERS: &str = "yMdHmsSEahKkLcexXZzOGQqwWYuDFgABbVvnNrUlIiRtT";
            // Common widths first (yyyy before y, MM before M).
            for n in [4, 3, 2, 1, 5, 6] {
                for c in LETTERS.chars() {
                    texts.push(core::iter::repeat_n(c, n).collect());
                }
            }
            if d == Dialect::DateFns {
                for c in "dyMQqLwIDecihHKkms".chars() {
                    texts.push(format!("{c}o"));
                }
                for p in ["P", "PP", "PPP", "PPPP", "p", "pp", "ppp", "pppp", "Pp", "PPpp", "PPPppp", "PPPPpppp"] {
                    texts.push(String::from(p));
                }
            }
        }
        Family::Strftime => {
            const CONVS: &str = "YmdHMSjaAbBpPIlkeyCzZsuwUWVGgcDFTRrxXhfLNv";
            for f in ["", "-", "_", "0", "^", "#"] {
                for c in CONVS.chars() {
                    texts.push(format!("%{f}{c}"));
                }
            }
            for s in ["%:z", "%::z", "%:::z", "%1N", "%2N", "%3N", "%4N", "%5N", "%6N", "%7N", "%8N", "%1Y", "%4Y"] {
                texts.push(String::from(s));
            }
        }
        _ => {}
    }
    let mut out = Vec::new();
    for t in texts {
        if let Ok(toks) = tokens_in(d, &t, locale) {
            if toks.len() == 1 && matches!(toks[0].kind, TokenKind::Field(_) | TokenKind::Composite(_)) {
                out.push((t, toks[0].kind.clone()));
            }
        }
    }
    // java.time pads with `p`: `ppd` is the day of month padded with spaces.
    if d == Dialect::Java {
        for c in "dHhKkmsMD".chars() {
            let t = format!("pp{c}");
            if let Ok(toks) = tokens_in(d, &t, locale) {
                if let [_, crate::Token { kind: TokenKind::Field(Spec::Num { field, sign, .. }), .. }] = toks.as_slice() {
                    let s = Spec::Num { field: *field, min: 2, pad: Some(crate::spec::Pad::Space), two_digits: false, sign: *sign };
                    out.push((t, TokenKind::Field(s)));
                }
            }
        }
    }
    out
}

/// An untranslatable token, copied as one literal so the result shows it.
fn quoted_whole(d: Dialect, text: &str) -> String {
    match d.family() {
        Family::Strftime => text.replace('%', "%%"),
        Family::Ldml => format!("'{}'", text.replace('\'', "''")),
        _ => String::from(text),
    }
}

/// Literal text in the target dialect's syntax, or None when the dialect
/// cannot print it (date-fns drops line breaks).
fn literal(d: Dialect, s: &str) -> Option<String> {
    if s.is_empty() {
        return Some(String::new());
    }
    match d.family() {
        Family::Strftime => Some(s.replace('%', "%%")),
        Family::Ldml => {
            if d == Dialect::DateFns && s.chars().any(|c| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')) {
                return None;
            }
            let special = |c: char| c.is_ascii_alphabetic() || (d == Dialect::Java && matches!(c, '[' | ']' | '{' | '}' | '#'));
            let mut out = String::new();
            let mut run = String::new();
            let flush = |out: &mut String, run: &mut String| {
                if !run.is_empty() {
                    out.push('\'');
                    out.push_str(run);
                    out.push('\'');
                    run.clear();
                }
            };
            for c in s.chars() {
                if c == '\'' {
                    flush(&mut out, &mut run);
                    out.push_str("''");
                } else if special(c) {
                    run.push(c);
                } else {
                    flush(&mut out, &mut run);
                    out.push(c);
                }
            }
            flush(&mut out, &mut run);
            Some(out)
        }
        _ => None,
    }
}

/// The last letter of an LDML pattern piece outside quotes (adjacent runs
/// of one letter would merge into one field).
fn last_field_letter(piece: &str) -> Option<char> {
    let c = piece.chars().last()?;
    if c.is_ascii_alphabetic() { Some(c) } else { None }
}

/// Translate `pattern` from one dialect to another for `locale` (names and
/// week rules differ between locales, so a translation can hold in en-GB and
/// not in en-US).
pub fn translate(from: Dialect, to: Dialect, src: &str, locale: Locale) -> Result<Translation, PatternError> {
    let toks = tokens_in(from, src, locale)?;
    let samples = samples();
    let cands = candidates(to, locale);
    let find = |s: &Spec| -> Option<String> {
        [true, false].into_iter().find_map(|strict| {
            cands.iter().find(|(_, k)| matches!(k, TokenKind::Field(t) if equivalent(s, t, locale, &samples, strict))).map(|(t, _)| t.clone())
        })
    };
    let find_composite = |parts: &[Spec]| -> Option<String> {
        cands
            .iter()
            .find(|(_, k)| match k {
                TokenKind::Composite(q) => {
                    q.len() == parts.len()
                        && q.iter().zip(parts).all(|(a, b)| match (a, b) {
                            (Spec::Literal(x), Spec::Literal(y)) => x == y,
                            _ => equivalent(a, b, locale, &samples, false),
                        })
                }
                _ => false,
            })
            .map(|(t, _)| t.clone())
    };
    let mut pieces: Vec<String> = Vec::new();
    let mut bad: Vec<Untranslatable> = Vec::new();
    let push = |pieces: &mut Vec<String>, bad: &mut Vec<Untranslatable>, piece: String, tok: &crate::Token| {
        if to.family() == Family::Ldml {
            if let (Some(prev), Some(first)) = (pieces.last().and_then(|p| last_field_letter(p)), piece.chars().next()) {
                if prev == first {
                    bad.push(Untranslatable {
                        start: tok.start,
                        end: tok.end,
                        text: tok.text.clone(),
                        reason: format!("{to} would read it together with the field before it ({prev} runs merge)"),
                    });
                    pieces.push(quoted_whole(to, &tok.text));
                    return;
                }
            }
        }
        pieces.push(piece);
    };
    for tok in &toks {
        let mark = |bad: &mut Vec<Untranslatable>, reason: String| {
            bad.push(Untranslatable { start: tok.start, end: tok.end, text: tok.text.clone(), reason });
        };
        match &tok.kind {
            TokenKind::Literal(s) => match literal(to, s) {
                Some(l) => pieces.push(l),
                None => mark(&mut bad, format!("{to} cannot print line breaks")),
            },
            TokenKind::Optional => {}
            TokenKind::PadNext(_) => {
                if to == Dialect::Java {
                    pieces.push(tok.text.clone());
                } else {
                    mark(&mut bad, format!("{to} has no pad modifier"));
                }
            }
            TokenKind::Quirk { note, .. } => {
                mark(&mut bad, format!("{from} quirk: {note}"));
                pieces.push(quoted_whole(to, &tok.text));
            }
            TokenKind::Field(s) => match find(s) {
                Some(t) => push(&mut pieces, &mut bad, t, tok),
                None => {
                    // Locale week fields are ISO weeks in en-GB: say so when
                    // that is what the source needs.
                    let gb = if locale == Locale::EnGb {
                        None
                    } else {
                        let gb_cands = candidates(to, Locale::EnGb);
                        gb_cands
                            .iter()
                            .find(|(_, k)| matches!(k, TokenKind::Field(t) if equivalent(s, t, Locale::EnGb, &samples, false)))
                            .map(|(t, _)| format!("; in en-GB {t} does"))
                    };
                    mark(&mut bad, format!("no {to} token prints the {}{}", s.describe(), gb.unwrap_or_default()));
                    pieces.push(quoted_whole(to, &tok.text));
                }
            },
            TokenKind::Composite(parts) => {
                if let Some(t) = find_composite(parts) {
                    push(&mut pieces, &mut bad, t, tok);
                    continue;
                }
                let mut sub = Vec::new();
                let mut missing = None;
                for p in parts {
                    match p {
                        Spec::Literal(s) => match literal(to, s) {
                            Some(l) => sub.push(l),
                            None => missing = Some(String::from("line break")),
                        },
                        s => match find(s) {
                            Some(t) => sub.push(t),
                            None => missing = Some(s.describe()),
                        },
                    }
                }
                match missing {
                    None => {
                        for s in sub {
                            push(&mut pieces, &mut bad, s, tok);
                        }
                    }
                    Some(what) => {
                        mark(&mut bad, format!("no {to} token prints the {what} inside {}", tok.text));
                        pieces.push(quoted_whole(to, &tok.text));
                    }
                }
            }
        }
    }
    // Merge adjacent quoted literals ('a''b' would read as a'b).
    let mut out = String::new();
    for p in pieces {
        if to.family() == Family::Ldml && out.ends_with('\'') && p.starts_with('\'') && !out.ends_with("''") && !p.starts_with("''") {
            out.pop();
            out.push_str(&p[1..]);
        } else {
            out.push_str(&p);
        }
    }
    let verified = bad.is_empty() && differs(from, src, to, &out, locale, &samples).is_none();
    Ok(Translation { pattern: out, untranslatable: bad, verified })
}

fn differs(from: Dialect, src: &str, to: Dialect, dst: &str, locale: Locale, samples: &[(Instant, Zone)]) -> Option<String> {
    for (t, z) in samples {
        let a = render(from, src, *t, z, locale);
        let b = render(to, dst, *t, z, locale);
        if a != b {
            return Some(format!("{} in {}", t.to_rfc3339(), z.id()));
        }
    }
    None
}

/// Render the source and the translation at every sample instant; `None`
/// when they agree, else the first instant (RFC 3339) where they differ.
pub fn check(from: Dialect, src: &str, to: Dialect, dst: &str, locale: Locale) -> Option<String> {
    differs(from, src, to, dst, locale, &samples())
}
