//! JSON in, JSON out: the interface the command line tool and the WASM product use.
//!
//! A plan request:
//!
//! ```json
//! {
//!   "target": "windows",
//!   "files": ["보고서 최종(1).hwp", {"name": "IMG_0001.jpg", "taken": "2026:03:02 14:05:09"}],
//!   "rules": [
//!     {"type": "strip_copy"},
//!     {"type": "replace", "find": "IMG_*", "with": "사진", "wildcard": true},
//!     {"type": "date", "from": "taken", "format": "YYYY-MM-DD", "at": "prefix", "sep": "_"},
//!     {"type": "number", "start": 1, "width": 2, "at": "suffix", "sep": "_", "sort": "name"},
//!     {"type": "template", "pattern": "{학번}_{이름}_{과제}"}
//!   ],
//!   "roster": [{"id": "10201", "name": "홍길동", "aliases": ["길동"], "fields": {"반": "2"}}],
//!   "vars": {"과제": "독후감"},
//!   "existing": [], "dir": null, "nfc": true, "replacement": "_", "via_temp": true
//! }
//! ```
//!
//! `roster` may also be CSV/TSV text (`"학번,이름\n10201,홍길동"`). Rule types: `replace`
//! (`find`, `with`, `wildcard`, `ignore_case`, `first_only`, `part`: stem/ext/name),
//! `insert` (`text`, `at`: prefix/suffix/replace), `number` (`start`, `step`, `width`, `at`,
//! `sep`, `sort`: name/taken/modified/input, `descending`), `date` (`from`:
//! taken/modified/either, `format`, `at`, `sep`), `ext_case` (`case`: lower/upper), `spaces`
//! (`to`), `underscores` (`to`), `strip_copy`, `trim` (`collapse`), `template` (`pattern`),
//! `map` (`pairs`: `[[old, new], ...]`).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::json::{self, Value, int, obj, s};
use crate::os::{self, Issue, Os};
use crate::plan::{self, Plan, Rename, Step};
use crate::roster::{self, Match, Person, Report, Roster};
use crate::rules::{At, Case, DateFrom, DateTime, FileIn, Meta, Part, Rule, Rules, SortBy};

fn get_str<'a>(v: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Str(t)) => Ok(Some(t)),
        Some(other) => Err(format!("'{key}' should be a string, not {}", other.type_name())),
    }
}

fn get_bool(v: &Value, key: &str, default: bool) -> Result<bool, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(other) => Err(format!("'{key}' should be true or false, not {}", other.type_name())),
    }
}

fn get_int(v: &Value, key: &str, default: i64) -> Result<i64, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Int(n)) => Ok(*n),
        Some(other) => Err(format!("'{key}' should be a whole number, not {}", other.type_name())),
    }
}

fn string_list(v: Option<&Value>, what: &str) -> Result<Vec<String>, String> {
    match v {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Arr(a)) => a
            .iter()
            .map(|x| match x {
                Value::Str(t) => Ok(t.clone()),
                other => Err(format!("'{what}' should hold strings, not {}", other.type_name())),
            })
            .collect(),
        Some(other) => Err(format!("'{what}' should be a list, not {}", other.type_name())),
    }
}

fn pairs(v: Option<&Value>, what: &str) -> Result<Vec<(String, String)>, String> {
    match v {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Obj(m)) => m
            .iter()
            .map(|(k, x)| match x {
                Value::Str(t) => Ok((k.clone(), t.clone())),
                Value::Int(n) => Ok((k.clone(), format!("{n}"))),
                other => Err(format!("'{what}.{k}' should be a string, not {}", other.type_name())),
            })
            .collect(),
        Some(Value::Arr(a)) => a
            .iter()
            .map(|x| match x {
                Value::Arr(p) if p.len() == 2 => match (&p[0], &p[1]) {
                    (Value::Str(a), Value::Str(b)) => Ok((a.clone(), b.clone())),
                    _ => Err(format!("'{what}' rows should be two strings")),
                },
                _ => Err(format!("'{what}' rows should be [old, new]")),
            })
            .collect(),
        Some(other) => Err(format!("'{what}' should be an object or a list of pairs, not {}", other.type_name())),
    }
}

fn at_of(v: &Value, default: At) -> Result<At, String> {
    Ok(match get_str(v, "at")? {
        None => default,
        Some("prefix") | Some("front") | Some("앞") => At::Prefix,
        Some("suffix") | Some("back") | Some("뒤") => At::Suffix,
        Some("replace") | Some("instead") => At::Replace,
        Some(o) => return Err(format!("unknown 'at': {o} (prefix, suffix or replace)")),
    })
}

fn date_of(v: &Value, key: &str) -> Result<Option<DateTime>, String> {
    match get_str(v, key)? {
        None => Ok(None),
        Some(t) if t.trim().is_empty() => Ok(None),
        Some(t) => DateTime::parse(t).map(Some).ok_or_else(|| format!("'{key}' is not a date: {t}")),
    }
}

/// One rule from its JSON object.
pub fn rule_from_value(v: &Value) -> Result<Rule, String> {
    let ty = get_str(v, "type")?.ok_or("every rule needs a 'type'")?;
    let text = |key: &str| -> Result<String, String> { Ok(get_str(v, key)?.unwrap_or("").to_string()) };
    Ok(match ty {
        "replace" => Rule::Replace {
            find: text("find")?,
            with: text("with")?,
            wildcard: get_bool(v, "wildcard", false)?,
            ignore_case: get_bool(v, "ignore_case", false)?,
            first_only: get_bool(v, "first_only", false)?,
            part: match get_str(v, "part")? {
                None | Some("stem") => Part::Stem,
                Some("ext") => Part::Ext,
                Some("name") => Part::Name,
                Some(o) => return Err(format!("unknown 'part': {o} (stem, ext or name)")),
            },
        },
        "insert" | "prefix" | "suffix" => {
            Rule::Insert { text: text("text")?, at: at_of(v, if ty == "prefix" { At::Prefix } else { At::Suffix })? }
        }
        "number" => Rule::Number {
            start: get_int(v, "start", 1)?.max(0) as u64,
            step: get_int(v, "step", 1)?.max(0) as u64,
            width: get_int(v, "width", 0)?.clamp(0, 20) as usize,
            at: at_of(v, At::Suffix)?,
            sep: get_str(v, "sep")?.unwrap_or("_").to_string(),
            sort: match get_str(v, "sort")? {
                None | Some("name") => SortBy::Name,
                Some("taken") => SortBy::Taken,
                Some("modified") => SortBy::Modified,
                Some("input") => SortBy::Input,
                Some(o) => return Err(format!("unknown 'sort': {o} (name, taken, modified or input)")),
            },
            descending: get_bool(v, "descending", false)?,
        },
        "date" => Rule::Date {
            from: match get_str(v, "from")? {
                None | Some("either") | Some("taken_or_modified") => DateFrom::TakenOrModified,
                Some("taken") => DateFrom::Taken,
                Some("modified") => DateFrom::Modified,
                Some(o) => return Err(format!("unknown 'from': {o} (taken, modified or either)")),
            },
            format: get_str(v, "format")?.unwrap_or("YYYY-MM-DD").to_string(),
            at: at_of(v, At::Prefix)?,
            sep: get_str(v, "sep")?.unwrap_or("_").to_string(),
        },
        "ext_case" => Rule::ExtCase(match get_str(v, "case")? {
            None | Some("lower") => Case::Lower,
            Some("upper") => Case::Upper,
            Some(o) => return Err(format!("unknown 'case': {o} (lower or upper)")),
        }),
        "spaces" => Rule::Spaces { to: get_str(v, "to")?.unwrap_or("_").to_string() },
        "underscores" => Rule::Underscores { to: get_str(v, "to")?.unwrap_or(" ").to_string() },
        "strip_copy" => Rule::StripCopy,
        "trim" => Rule::Trim { collapse: get_bool(v, "collapse", true)? },
        "template" => Rule::Template { pattern: text("pattern")? },
        "map" => Rule::Map { pairs: pairs(v.get("pairs"), "pairs")? },
        other => return Err(format!("unknown rule type: {other}")),
    })
}

/// A roster from JSON: a list of people, `{"people": [...]}`, or CSV/TSV text.
pub fn roster_from_value(v: &Value) -> Result<Roster, String> {
    let list = match v {
        Value::Str(t) => return Ok(Roster::from_csv(t)),
        Value::Arr(a) => a,
        Value::Obj(_) => match v.get("people") {
            Some(Value::Arr(a)) => a,
            _ => return Err(String::from("'roster' needs a 'people' list")),
        },
        other => return Err(format!("'roster' should be a list or CSV text, not {}", other.type_name())),
    };
    let mut people = Vec::new();
    for p in list {
        let id = match p.get("id") {
            Some(Value::Int(n)) => format!("{n}"),
            _ => get_str(p, "id")?.unwrap_or("").to_string(),
        };
        people.push(Person {
            id,
            name: get_str(p, "name")?.unwrap_or("").to_string(),
            aliases: string_list(p.get("aliases"), "aliases")?,
            fields: pairs(p.get("fields"), "fields")?,
        });
    }
    Ok(Roster { people })
}

/// Files, rules and target of a plan request.
pub fn request_from_value(v: &Value) -> Result<(Vec<FileIn>, Rules, Os), String> {
    if !matches!(v, Value::Obj(_)) {
        return Err(format!("a request should be an object, not {}", v.type_name()));
    }
    let target = match get_str(v, "target")? {
        None => Os::All,
        Some(t) => {
            Os::parse(t).ok_or_else(|| format!("unknown target: {t} (windows, macos, linux, onedrive or all)"))?
        }
    };
    let mut files = Vec::new();
    match v.get("files") {
        Some(Value::Arr(a)) => {
            for f in a {
                files.push(match f {
                    Value::Str(n) => FileIn::new(n),
                    Value::Obj(_) => FileIn {
                        name: get_str(f, "name")?.ok_or("every file needs a 'name'")?.to_string(),
                        meta: Meta { taken: date_of(f, "taken")?, modified: date_of(f, "modified")? },
                    },
                    other => return Err(format!("a file should be a name or an object, not {}", other.type_name())),
                });
            }
        }
        None | Some(Value::Null) => {}
        Some(other) => return Err(format!("'files' should be a list, not {}", other.type_name())),
    }
    let mut rules = Rules::default();
    match v.get("rules") {
        Some(Value::Arr(a)) => {
            for r in a {
                rules.rules.push(rule_from_value(r)?);
            }
        }
        None | Some(Value::Null) => {}
        Some(other) => return Err(format!("'rules' should be a list, not {}", other.type_name())),
    }
    if let Some(r) = v.get("roster").filter(|r| **r != Value::Null) {
        rules.roster = Some(roster_from_value(r)?);
    }
    rules.vars = pairs(v.get("vars"), "vars")?;
    rules.nfc = get_bool(v, "nfc", true)?;
    if let Some(r) = get_str(v, "replacement")? {
        let mut cs = r.chars();
        rules.replacement = match (cs.next(), cs.next()) {
            (Some(c), None) => c,
            _ => return Err(String::from("'replacement' should be one character")),
        };
    }
    rules.existing = string_list(v.get("existing"), "existing")?;
    rules.dir = get_str(v, "dir")?.map(ToString::to_string);
    rules.via_temp = get_bool(v, "via_temp", true)?;
    Ok((files, rules, target))
}

fn opt_int(x: Option<usize>) -> Value {
    x.map_or(Value::Null, int)
}

/// An issue as JSON.
pub fn issue_value(i: &Issue) -> Value {
    obj([
        ("code", s(i.code.name())),
        ("level", s(i.level.name())),
        ("os", i.os.map_or(Value::Null, |o| s(o.name()))),
        ("file", opt_int(i.file)),
        ("person", opt_int(i.person)),
        ("at", opt_int(i.at)),
        ("message", s(&i.message)),
    ])
}

fn utf16_at(text: &str, byte: usize) -> usize {
    os::utf16_len(&text[..byte.min(text.len())])
}

/// A roster match as JSON. Hit offsets are given in bytes and in UTF-16 units of the NFC form
/// of `name`.
pub fn match_value(m: &Match, name: &str) -> Value {
    let nfc = crate::norm::nfc(name);
    obj([
        ("kind", s(m.kind.name())),
        ("person", opt_int(m.person)),
        ("candidates", Value::Arr(m.candidates.iter().map(|&c| int(c)).collect())),
        ("reason", s(&m.reason)),
        (
            "hits",
            Value::Arr(
                m.hits
                    .iter()
                    .map(|h| {
                        obj([
                            ("person", int(h.person)),
                            ("field", s(h.field.name())),
                            ("start", int(h.start)),
                            ("end", int(h.end)),
                            ("start16", int(utf16_at(&nfc, h.start))),
                            ("end16", int(utf16_at(&nfc, h.end))),
                            ("bounded", Value::Bool(h.bounded)),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

fn report_value(r: &Report, names: &[&str]) -> Value {
    obj([
        ("matches", Value::Arr(r.matches.iter().zip(names).map(|(m, n)| match_value(m, n)).collect())),
        ("missing", Value::Arr(r.missing.iter().map(|&p| int(p)).collect())),
        (
            "duplicates",
            Value::Arr(
                r.duplicates
                    .iter()
                    .map(|(p, fs)| Value::Arr(alloc::vec![int(*p), Value::Arr(fs.iter().map(|&f| int(f)).collect())]))
                    .collect(),
            ),
        ),
    ])
}

/// A plan as JSON.
pub fn plan_value(p: &Plan) -> Value {
    let names: Vec<&str> = p.files.iter().map(|r| r.from.as_str()).collect();
    obj([
        ("target", s(p.target.name())),
        ("order_key", s(p.order_key.name())),
        ("changed", int(p.changed())),
        (
            "files",
            Value::Arr(
                p.files
                    .iter()
                    .map(|r| {
                        obj([
                            ("from", s(&r.from)),
                            ("to", s(&r.to)),
                            ("changed", Value::Bool(r.changed())),
                            ("reasons", Value::Arr(r.reasons.iter().map(|x| s(x)).collect())),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "steps",
            Value::Arr(
                p.steps
                    .iter()
                    .map(|st| {
                        obj([
                            ("from", s(&st.from)),
                            ("to", s(&st.to)),
                            ("file", int(st.file)),
                            ("temp", Value::Bool(st.temp)),
                            ("reason", s(&st.reason)),
                        ])
                    })
                    .collect(),
            ),
        ),
        ("issues", Value::Arr(p.issues.iter().map(issue_value).collect())),
        ("roster", p.roster.as_ref().map_or(Value::Null, |r| report_value(r, &names))),
    ])
}

/// A plan back from [`plan_value`] JSON (files, steps, target and order key; issues and
/// roster are not read back).
pub fn plan_from_value(v: &Value) -> Result<Plan, String> {
    let target = Os::parse(get_str(v, "target")?.unwrap_or("all")).ok_or("unknown target")?;
    let order_key = Os::parse(get_str(v, "order_key")?.unwrap_or("linux")).ok_or("unknown order_key")?;
    let mut files = Vec::new();
    if let Some(Value::Arr(a)) = v.get("files") {
        for f in a {
            files.push(Rename {
                from: get_str(f, "from")?.unwrap_or("").to_string(),
                to: get_str(f, "to")?.unwrap_or("").to_string(),
                reasons: string_list(f.get("reasons"), "reasons")?,
            });
        }
    }
    let mut steps = Vec::new();
    if let Some(Value::Arr(a)) = v.get("steps") {
        for st in a {
            steps.push(Step {
                from: get_str(st, "from")?.unwrap_or("").to_string(),
                to: get_str(st, "to")?.unwrap_or("").to_string(),
                file: get_int(st, "file", 0)?.max(0) as usize,
                temp: get_bool(st, "temp", false)?,
                reason: get_str(st, "reason")?.unwrap_or("").to_string(),
            });
        }
    }
    Ok(Plan { target, files, steps, issues: Vec::new(), roster: None, order_key })
}

fn parse(text: &str) -> Result<Value, String> {
    json::parse(text).map_err(|e| format!("{e}"))
}

/// `plan` request JSON → plan JSON.
pub fn plan_json(request: &str) -> Result<String, String> {
    let (files, rules, target) = request_from_value(&parse(request)?)?;
    Ok(json::to_string(&plan_value(&plan::plan(&files, &rules, target))))
}

/// Plan JSON → its undo plan JSON.
pub fn undo_json(plan: &str) -> Result<String, String> {
    Ok(json::to_string(&plan_value(&plan_from_value(&parse(plan)?)?.undo())))
}

/// `{"name": ..., "target": ..., "dir": ...}` → `{"issues": [...]}`.
pub fn check_json(request: &str) -> Result<String, String> {
    let v = parse(request)?;
    let name = get_str(&v, "name")?.ok_or("'name' is missing")?;
    let target = Os::parse(get_str(&v, "target")?.unwrap_or("all")).ok_or("unknown target")?;
    let issues = os::check_in(name, target, get_str(&v, "dir")?);
    Ok(json::to_string(&obj([
        ("valid", Value::Bool(issues.iter().all(|i| i.level != os::Level::Error))),
        ("issues", Value::Arr(issues.iter().map(issue_value).collect())),
    ])))
}

/// `{"names": [...], "roster": ...}` → roster report JSON.
pub fn match_json(request: &str) -> Result<String, String> {
    let v = parse(request)?;
    let r = roster_from_value(v.get("roster").ok_or("'roster' is missing")?)?;
    let names = string_list(v.get("names"), "names")?;
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    Ok(json::to_string(&report_value(&roster::report(refs.iter().copied(), &r), &refs)))
}

/// The rule table with its sources, as JSON.
pub fn table_json() -> String {
    let rows = os::TABLE
        .iter()
        .map(|r| {
            let test = match r.test {
                os::Test::Empty => obj([("kind", s("empty"))]),
                os::Test::DotNames => obj([("kind", s("dot_names"))]),
                os::Test::Chars(cs) => obj([("kind", s("chars")), ("chars", s(&cs.iter().collect::<String>()))]),
                os::Test::CharRange(a, b) => obj([("kind", s("char_range")), ("from", int(a)), ("to", int(b))]),
                os::Test::DeviceStem(l) => {
                    obj([("kind", s("device_stem")), ("names", Value::Arr(l.iter().map(|x| s(x)).collect()))])
                }
                os::Test::WholeName(l) => {
                    obj([("kind", s("whole_name")), ("names", Value::Arr(l.iter().map(|x| s(x)).collect()))])
                }
                os::Test::Prefix(p) => obj([("kind", s("prefix")), ("text", s(p))]),
                os::Test::Contains(p) => obj([("kind", s("contains")), ("text", s(p))]),
                os::Test::EndsWith(cs) => obj([("kind", s("ends_with")), ("chars", s(&cs.iter().collect::<String>()))]),
                os::Test::StartsWith(cs) => {
                    obj([("kind", s("starts_with")), ("chars", s(&cs.iter().collect::<String>()))])
                }
                os::Test::MaxUtf16(m) => obj([("kind", s("max_utf16")), ("max", int(m))]),
                os::Test::MaxUtf8(m) => obj([("kind", s("max_utf8")), ("max", int(m))]),
                os::Test::MaxPathUtf16(m) => obj([("kind", s("max_path_utf16")), ("max", int(m))]),
                os::Test::NotNfc => obj([("kind", s("not_nfc"))]),
                os::Test::Hidden => obj([("kind", s("hidden"))]),
            };
            obj([
                ("os", s(r.os.name())),
                ("code", s(r.code.name())),
                ("level", s(r.level.name())),
                ("test", test),
                ("source", s(r.source)),
            ])
        })
        .collect();
    let sources =
        os::SOURCES.iter().map(|src| obj([("id", s(src.id)), ("title", s(src.title)), ("url", s(src.url))])).collect();
    json::to_string(&obj([("rules", Value::Arr(rows)), ("sources", Value::Arr(sources))]))
}
