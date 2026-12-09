//! Options as a query string (`remove=recommended&mask=hidden&year=2026`), the
//! form the WebAssembly calls take (`new URLSearchParams(obj).toString()`).
//!
//! | key | values |
//! |---|---|
//! | `remove` | `recommended` (default), `all`, `none`, or comma-separated action ids |
//! | `keep` | comma-separated action ids taken out of `remove` |
//! | `mask` | `hidden` (default), `all`, `off` |
//! | `style` | `partial` (default, `홍*동`), `full` (`[이름]`) |
//! | `year` | current year, for impossible birth dates (default 2099) |
//! | `min` | lowest confidence: `low`, `medium` (default), `high` |
//! | `kinds` | `default`, `all`, or comma-separated kpii kind ids |

use std::string::String;
use std::vec::Vec;

use crate::{CopyOptions, MaskScope};
use ooxmlscan::clean::Options as CleanOptions;

fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let hex = |c: u8| (c as char).to_digit(16);
                match (hex(b[i + 1]), hex(b[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push((h * 16 + l) as u8);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `(key, value)` pairs of a query string.
pub fn pairs(q: &str) -> Vec<(String, String)> {
    q.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (unescape(k), unescape(v)),
            None => (unescape(p), String::new()),
        })
        .collect()
}

fn set_list(o: &mut CleanOptions, list: &str, on: bool) -> Result<(), String> {
    for id in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if !o.set(id, on) {
            return Err(std::format!("unknown action `{id}`"));
        }
    }
    Ok(())
}

/// Read options; unknown keys and values are errors.
pub fn parse(q: &str) -> Result<CopyOptions, String> {
    let mut o = CopyOptions::recommended();
    let mut keep = Vec::new();
    for (k, v) in pairs(q) {
        match k.as_str() {
            "remove" => {
                o.remove = match v.as_str() {
                    "recommended" | "" => CopyOptions::recommended().remove,
                    "all" => CleanOptions::all(),
                    "none" => CleanOptions::none(),
                    list => {
                        let mut r = CleanOptions::none();
                        set_list(&mut r, list, true)?;
                        r
                    }
                }
            }
            "keep" => keep.push(v),
            "mask" => o.mask = MaskScope::from_id(&v).ok_or_else(|| std::format!("bad mask `{v}`"))?,
            "style" => {
                o.style = match kpii::Style::from_id(&v) {
                    Some(kpii::Style::Token) | None => return Err(std::format!("bad style `{v}`")),
                    Some(s) => s,
                }
            }
            "year" => {
                o.settings.pii.latest_birth_year = v.parse().map_err(|_| std::format!("bad year `{v}`"))?;
            }
            "min" => {
                o.settings.pii.min_confidence =
                    kpii::Confidence::from_id(&v).ok_or_else(|| std::format!("bad min `{v}`"))?;
            }
            "kinds" => {
                o.settings.pii.kinds = match v.as_str() {
                    "default" | "" => kpii::KindSet::default_set(),
                    "all" => kpii::KindSet::all(),
                    list => {
                        let mut set = kpii::KindSet::EMPTY;
                        for id in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                            set = set.with(kpii::Kind::from_id(id).ok_or_else(|| std::format!("bad kind `{id}`"))?);
                        }
                        set
                    }
                }
            }
            "" => {}
            other => return Err(std::format!("unknown option `{other}`")),
        }
    }
    for list in keep {
        set_list(&mut o.remove, &list, false)?;
    }
    Ok(o)
}
