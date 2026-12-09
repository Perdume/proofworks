//! What the preview shows besides the plan: for each file the marks that colour its row,
//! the counts above the table, who on the roster handed nothing in, and the notes that
//! belong to no one file.
//!
//! Marks, from fname's issue codes:
//!
//! | mark | codes | shown as |
//! |---|---|---|
//! | `fix` | `forbidden_char`, `reserved_name`, `trailing_dot_space`, `leading_space`, `control_char`, `too_long`, `onedrive_*`, `dot_name`, `empty`, `empty_result` | 고친 이름 (a character or name the target refuses was replaced) |
//! | `clash` | `duplicate_name`, `existing_conflict`, `input_collision`, `input_duplicate` | 겹침 (`_2` added) |
//! | `none` | `roster_none` | 명단에 없음 |
//! | `check` | `roster_check` | 확인 필요 (two people fit, or a weak match) |
//! | `twice` | `roster_duplicate` | 두 번 낸 사람 |
//! | `nodate` | `no_date` | 날짜 없음 |
//! | `long` | `path_too_long` | 경로가 긺 |
//! | `mac` | `not_nfc` | 맥 한글 |
//! | `hidden` | `hidden` | 숨김 파일 |
//!
//! `via_temp` and `cycle` are how the steps run, not a problem, and are not marks.

use fname::json::{Value, int, obj, s};
use fname::{Issue, Plan, Roster};

/// Marks in display order.
pub const MARKS: &[&str] = &["fix", "clash", "none", "check", "twice", "nodate", "long", "mac", "hidden"];

/// The mark of an issue code, if it has one.
pub fn mark(code: &str) -> Option<&'static str> {
    Some(match code {
        "forbidden_char" | "reserved_name" | "trailing_dot_space" | "leading_space" | "control_char" | "too_long"
        | "onedrive_name" | "onedrive_prefix" | "onedrive_vti" | "onedrive_forms" | "dot_name" | "empty"
        | "empty_result" => "fix",
        "duplicate_name" | "existing_conflict" | "input_collision" | "input_duplicate" => "clash",
        "roster_none" => "none",
        "roster_check" => "check",
        "roster_duplicate" => "twice",
        "no_date" => "nodate",
        "path_too_long" => "long",
        "not_nfc" => "mac",
        "hidden" => "hidden",
        _ => return None,
    })
}

fn person(r: Option<&Roster>, p: usize) -> Value {
    let (id, name) = r.and_then(|r| r.people.get(p)).map_or(("", ""), |x| (x.id.as_str(), x.name.as_str()));
    obj([("person", int(p)), ("id", s(id)), ("name", s(name))])
}

/// The preview's view of a plan: `files[i].marks` and `.notes` (the messages of the file's
/// issues), `counts` (changed, unchanged, and files per mark), `missing` and `twice`
/// (people), and `notes` that belong to no file (bad rules, unused table rows).
pub fn view(p: &Plan, roster: Option<&Roster>) -> Value {
    let n = p.files.len();
    let mut marks: Vec<Vec<&'static str>> = vec![Vec::new(); n];
    let mut notes: Vec<Vec<Value>> = vec![Vec::new(); n];
    let mut general = Vec::new();
    let mut missing = Vec::new();
    let mut twice: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut errors = 0usize;
    for i in &p.issues {
        let Issue { code, level, file, person: who, message, .. } = i;
        let m = mark(code.name());
        match (file, who) {
            (Some(f), _) if *f < n => {
                if let Some(m) = m {
                    if !marks[*f].contains(&m) {
                        marks[*f].push(m);
                    }
                    if m == "twice" {
                        if let Some(w) = who {
                            match twice.iter_mut().find(|(p, _)| p == w) {
                                Some((_, fs)) => fs.push(*f),
                                None => twice.push((*w, vec![*f])),
                            }
                        }
                    }
                }
                if code.name() != "via_temp" && code.name() != "cycle" {
                    notes[*f].push(obj([
                        ("code", s(code.name())),
                        ("level", s(level.name())),
                        ("message", s(message)),
                    ]));
                }
                if level.name() == "error" {
                    errors += 1;
                }
            }
            (None, Some(w)) if code.name() == "roster_missing" => missing.push(*w),
            _ => {
                if code.name() != "via_temp" && code.name() != "cycle" {
                    general.push(obj([("code", s(code.name())), ("level", s(level.name())), ("message", s(message))]));
                }
            }
        }
    }
    for m in &mut marks {
        m.sort_by_key(|x| MARKS.iter().position(|y| y == x));
    }
    let changed = p.files.iter().filter(|r| r.changed()).count();
    let mut counts = vec![("changed", int(changed)), ("unchanged", int(n - changed)), ("errors", int(errors))];
    for m in MARKS {
        counts.push((m, int(marks.iter().filter(|x| x.contains(m)).count())));
    }
    counts.push(("missing", int(missing.len())));
    counts.push(("steps", int(p.steps.len())));
    counts.push(("temp_steps", int(p.steps.iter().filter(|st| st.temp).count())));
    let counts = Value::Obj(counts.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
    let files = (0..n)
        .map(|f| {
            obj([
                ("marks", Value::Arr(marks[f].iter().map(|m| s(m)).collect())),
                ("notes", Value::Arr(core::mem::take(&mut notes[f]))),
            ])
        })
        .collect();
    obj([
        ("counts", counts),
        ("files", Value::Arr(files)),
        ("missing", Value::Arr(missing.iter().map(|&w| person(roster, w)).collect())),
        (
            "twice",
            Value::Arr(
                twice
                    .iter()
                    .map(|(w, fs)| {
                        let mut o = person(roster, *w);
                        if let Value::Obj(v) = &mut o {
                            v.push(("files".into(), Value::Arr(fs.iter().map(|&f| int(f)).collect())));
                        }
                        o
                    })
                    .collect(),
            ),
        ),
        ("notes", Value::Arr(general)),
    ])
}
