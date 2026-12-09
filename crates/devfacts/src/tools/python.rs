//! Python packaging: `python_requirement_check` (SELECTION-2.md P3).
//!
//! Answers from `verdiff::pep508` (PEP 508 requirements and environment
//! markers) and `verdiff::pep440` (specifier sets and ordering), both
//! compared with Python `packaging` 26.3, the version pip 26.3 vendors.

use mcpserve::{Json, Tool, ToolResult};
use verdiff::pep440::{self, SpecifierSet, Verdict};
use verdiff::pep508::{Comparison, Environment, EvalError, How, Marker, Requirement};

use crate::val::{arr, b, get, get_bool, get_str, get_strings, n, null, obj, opt_s, plural, s};

/// The tools of this group, in the order `tools/list` shows them.
pub fn tools() -> Vec<Tool> {
    vec![requirement_tool()]
}

const ENGINE: &str = "verdiff: Python packaging 26.3 semantics (pip 26.3 vendors it): PEP 508 parser and marker evaluation, PEP 440 specifiers and ordering";

// ===========================================================================
// python_requirement_check
// ===========================================================================

const REQ_DESCRIPTION: &str = "\
What a Python dependency line means to pip, decided exactly as Python packaging 26.3 (the version \
pip 26.3 vendors) decides it. Pass a PEP 508 requirement as it appears in requirements.txt, \
pyproject.toml `dependencies`, setup.cfg or a wheel's Requires-Dist (`requests[socks]>=2.8,<3 ; \
python_version < \"3.10\"`), or just a specifier set (`>=1.0,!=1.3.*,<2`). Returns whether it \
parses and why not, the name pip compares (canonical), extras, URL, the specifiers in packaging's \
normal form and as version ranges; with `versions`, which ones match and why each other one does \
not (the specifier that excludes it, or the pre-release rule) and the one pip would pick; with an \
environment (`python`, `platform`, `implementation` or `environment` values, plus `extras` the \
parent was installed with), whether the marker applies, with every comparison and the rule that \
decided it. Call this instead of reasoning about `~=`, `==1.*`, `!=`, local versions (`+cu121`), \
pre-releases or markers. Common mistakes it catches: `~=1.4.2` is `>=1.4.2,<1.5` not `<2`; \
`==1.0` matches `1.0+cu121`; `>1.0` does not match `1.0.post1`; `<2.0` does not match `2.0rc1`; \
`python_version in \"3.10 3.11\"` is a substring test that `3.1` also passes; `sys_platform > \"a\"` \
is always false; `requests >=2 <3` (no comma) and `^1.2` are not valid; a URL requirement needs a \
space before `;` or the marker becomes part of the URL.";

const REQ_INPUT: &str = r#"{
  "type": "object",
  "properties": {
    "requirement": {"type": "string", "maxLength": 4096,
      "description": "A PEP 508 requirement (name[extras] specifiers ; marker, or name @ URL ; marker), or a bare specifier set starting with an operator (>=1.0,<2)."},
    "versions": {"type": "array", "maxItems": 1000, "items": {"type": "string", "maxLength": 300},
      "description": "Candidate versions to test, e.g. the releases on PyPI."},
    "prereleases": {"type": "boolean",
      "description": "true = pip --pre (every pre-release in range allowed); false = never; absent = PEP 440 default (pre-releases only when the specifier names one, or when no final release matches)."},
    "python": {"type": "string", "maxLength": 40,
      "description": "Target Python, 3.12 or 3.12.4 (sets python_version, python_full_version when three numbers are given, and the implementation version for CPython)."},
    "implementation": {"type": "string", "enum": ["cpython", "pypy", "graalpy"],
      "description": "Target interpreter (default cpython when `python` is given)."},
    "platform": {"type": "string", "enum": ["linux", "linux-aarch64", "macos", "macos-x86_64", "windows", "windows-arm64", "windows-x86"],
      "description": "Target platform preset: sets sys_platform, platform_system, os_name and platform_machine (linux = x86_64, macos = arm64, windows = AMD64)."},
    "environment": {"type": "object", "properties": {
        "python_version": {"type": "string", "maxLength": 200},
        "python_full_version": {"type": "string", "maxLength": 200},
        "os_name": {"type": "string", "maxLength": 200},
        "sys_platform": {"type": "string", "maxLength": 200},
        "platform_system": {"type": "string", "maxLength": 200},
        "platform_machine": {"type": "string", "maxLength": 200},
        "platform_release": {"type": "string", "maxLength": 200},
        "platform_version": {"type": "string", "maxLength": 200},
        "platform_python_implementation": {"type": "string", "maxLength": 200},
        "implementation_name": {"type": "string", "maxLength": 200},
        "implementation_version": {"type": "string", "maxLength": 200}},
      "additionalProperties": false,
      "description": "Marker variables to set or override (values as Python reports them: sys_platform win32, platform_machine AMD64, platform_release 5.15.0-1057-azure)."},
    "extras": {"type": "array", "maxItems": 50, "items": {"type": "string", "maxLength": 200},
      "description": "Extras the parent package was installed with (pip install pkg[socks] -> [\"socks\"]), for markers that test `extra`. Default: none."}
  },
  "required": ["requirement"],
  "additionalProperties": false
}"#;

const REQ_OUTPUT: &str = r#"{
  "type": "object",
  "properties": {
    "input": {"type": "string"},
    "kind": {"type": "string", "enum": ["requirement", "specifier_set"]},
    "valid": {"type": ["boolean", "null"], "description": "null when packaging accepts the string but this engine does not model it (error says why)."},
    "error": {"type": ["object", "null"], "properties": {
      "message": {"type": "string"}, "position": {"type": "integer"}, "fix": {"type": ["string", "null"]}},
      "required": ["message", "position", "fix"], "additionalProperties": false},
    "name": {"type": ["string", "null"]},
    "canonical_name": {"type": ["string", "null"]},
    "extras": {"type": "array", "items": {"type": "string"}},
    "url": {"type": ["string", "null"]},
    "specifier": {"type": ["string", "null"]},
    "specifiers": {"type": "array", "items": {"type": "object", "properties": {
      "text": {"type": "string"}, "operator": {"type": "string"}, "version": {"type": "string"},
      "rule": {"type": ["string", "null"]}},
      "required": ["text", "operator", "version", "rule"], "additionalProperties": false}},
    "ranges": {"type": ["string", "null"]},
    "unsatisfiable": {"type": ["boolean", "null"]},
    "prerelease_policy": {"type": ["string", "null"], "enum": ["allowed", "refused", "default", "allowed_by_specifier", null]},
    "results": {"type": "array", "items": {"type": "object", "properties": {
      "version": {"type": "string"}, "valid": {"type": "boolean"}, "normalized": {"type": ["string", "null"]},
      "matches": {"type": "boolean"},
      "reason": {"type": "string", "enum": ["matches", "matches_prerelease", "excluded", "prerelease_excluded", "invalid_version", "invalid_specifier"]},
      "excluded_by": {"type": ["string", "null"]}, "rule": {"type": ["string", "null"]}},
      "required": ["version", "valid", "normalized", "matches", "reason", "excluded_by", "rule"], "additionalProperties": false}},
    "kept": {"type": "array", "items": {"type": "string"}},
    "selected": {"type": ["string", "null"]},
    "marker": {"type": ["object", "null"], "properties": {
      "text": {"type": "string"},
      "variables": {"type": "array", "items": {"type": "string"}},
      "environment": {"type": "object"},
      "applies": {"type": ["boolean", "null"]},
      "error": {"type": ["string", "null"]},
      "missing": {"type": "array", "items": {"type": "string"}},
      "comparisons": {"type": "array", "items": {"type": "object", "properties": {
        "text": {"type": "string"}, "variable": {"type": "string"}, "extra": {"type": ["string", "null"]},
        "lhs": {"type": "string"}, "op": {"type": "string"}, "rhs": {"type": "string"},
        "how": {"type": "string", "enum": ["version", "string_equality", "string_order_false", "substring", "undefined", "missing", "crash"]},
        "result": {"type": ["boolean", "null"]}},
        "required": ["text", "variable", "extra", "lhs", "op", "rhs", "how", "result"], "additionalProperties": false}}},
      "required": ["text", "variables", "environment", "applies", "error", "missing", "comparisons"], "additionalProperties": false},
    "engine": {"type": "string"},
    "notes": {"type": "array", "items": {"type": "string"}}
  },
  "required": ["input", "kind", "valid", "error", "name", "canonical_name", "extras", "url", "specifier", "specifiers",
    "ranges", "unsatisfiable", "prerelease_policy", "results", "kept", "selected", "marker", "engine", "notes"],
  "additionalProperties": false
}"#;

fn requirement_tool() -> Tool {
    Tool::new(
        "python_requirement_check",
        "What a Python dependency line or version specifier means to pip",
        REQ_DESCRIPTION,
        REQ_INPUT,
        python_requirement_check,
    )
    .output_schema(REQ_OUTPUT)
    .read_only()
    .idempotent()
}

/// What a platform preset sets.
fn platform_preset(name: &str) -> Option<[(&'static str, &'static str); 4]> {
    let (plat, system, os, machine) = match name {
        "linux" => ("linux", "Linux", "posix", "x86_64"),
        "linux-aarch64" => ("linux", "Linux", "posix", "aarch64"),
        "macos" => ("darwin", "Darwin", "posix", "arm64"),
        "macos-x86_64" => ("darwin", "Darwin", "posix", "x86_64"),
        "windows" => ("win32", "Windows", "nt", "AMD64"),
        "windows-arm64" => ("win32", "Windows", "nt", "ARM64"),
        "windows-x86" => ("win32", "Windows", "nt", "x86"),
        _ => return None,
    };
    Some([("sys_platform", plat), ("platform_system", system), ("os_name", os), ("platform_machine", machine)])
}

/// The marker environment the arguments describe, and notes on what was
/// assumed. `None` when no environment argument was given.
fn environment_from(args: &Json, notes: &mut Vec<String>) -> Result<Option<Environment>, String> {
    let python = get_str(args, "python");
    let implementation = get_str(args, "implementation");
    let platform = get_str(args, "platform");
    let explicit = match get(args, "environment") {
        Some(Json::Object(pairs)) => pairs.clone(),
        _ => Vec::new(),
    };
    if python.is_none() && implementation.is_none() && platform.is_none() && explicit.is_empty() {
        return Ok(None);
    }
    let mut env = Environment::new();
    if let Some(p) = platform.and_then(platform_preset) {
        for (k, v) in p {
            env.set(k, v);
        }
    }
    let implementation = match (implementation, python) {
        (Some(i), _) => Some(i),
        (None, Some(_)) => {
            notes.push("Assumed CPython (pass `implementation` for PyPy or GraalPy).".into());
            Some("cpython")
        }
        (None, None) => None,
    };
    if let Some(p) = python {
        let parts: Vec<&str> = p.trim().split('.').collect();
        let numeric = |x: &str| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
        if parts.len() < 2 || !numeric(parts[0]) || !numeric(parts[1]) {
            return Err(format!("python: expected a version such as 3.12 or 3.12.4, got '{p}'"));
        }
        env.set("python_version", &format!("{}.{}", parts[0], parts[1]));
        if parts.len() >= 3 {
            env.set("python_full_version", p.trim());
            if implementation == Some("cpython") {
                env.set("implementation_version", p.trim());
            }
        }
    }
    if let Some(i) = implementation {
        let (name, platform_impl) = match i {
            "pypy" => ("pypy", "PyPy"),
            "graalpy" => ("graalpy", "GraalVM"),
            _ => ("cpython", "CPython"),
        };
        env.set("implementation_name", name);
        env.set("platform_python_implementation", platform_impl);
    }
    for (k, v) in &explicit {
        if let Json::String(v) = v {
            env.set(k, v);
        }
    }
    Ok(Some(env))
}

/// CPython 3.12.8 on x86-64 Linux, the environment the trap notes are looked
/// for in when no environment is given.
fn typical_environment() -> Environment {
    let mut env = Environment::new();
    for (k, v) in platform_preset("linux").into_iter().flatten() {
        env.set(k, v);
    }
    for (k, v) in [
        ("python_version", "3.12"),
        ("python_full_version", "3.12.8"),
        ("implementation_version", "3.12.8"),
        ("implementation_name", "cpython"),
        ("platform_python_implementation", "CPython"),
        ("platform_release", "6.8.0"),
        ("platform_version", "#1 SMP"),
        ("extra", ""),
    ] {
        env.set(k, v);
    }
    env
}

const UNMODELLED: &str = "Python packaging 26.3 accepts this string, but this engine does not model it (\\N{...} escapes, lone surrogates, non-ASCII letters in ~= labels); no verdict is given.";

fn how_name(h: How) -> &'static str {
    match h {
        How::Version => "version",
        How::StringEquality => "string_equality",
        How::StringOrderFalse => "string_order_false",
        How::Substring => "substring",
        How::Undefined => "undefined",
        How::Missing => "missing",
        How::Crash => "crash",
    }
}

/// A fix for the common non-PEP 440 spellings of a specifier.
fn specifier_fix(piece: &str) -> Option<String> {
    let p = piece.trim();
    let numeric = |x: &str| !x.is_empty() && x.split('.').all(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()));
    if let Some(v) = p.strip_prefix('^') {
        let v = v.trim();
        if numeric(v) {
            let parts: Vec<&str> = v.split('.').collect();
            let upper = match parts.iter().position(|x| x.trim_start_matches('0') != "") {
                Some(i) => {
                    let mut up: Vec<String> = parts[..=i].iter().map(|x| x.to_string()).collect();
                    up[i] = (parts[i].parse::<u64>().unwrap_or(0) + 1).to_string();
                    up.join(".")
                }
                None => "1".to_string(),
            };
            return Some(format!("PEP 440 has no ^. npm's ^{v} is >={v},<{upper} here."));
        }
        return Some("PEP 440 has no ^: write >=X.Y,<NEXT.".into());
    }
    if let Some(v) = p.strip_prefix('~') {
        if !v.starts_with('=') {
            let v = v.trim();
            if numeric(v) && v.contains('.') {
                return Some(format!("PEP 440 has no ~ alone. npm's ~{v} (same minor) is ~={v}{} here.", if v.split('.').count() == 2 { ".0" } else { "" }));
            }
            return Some("PEP 440 has no ~ alone: ~= is the compatible-release operator (~=1.4.2 means >=1.4.2,<1.5).".into());
        }
    }
    if numeric(p) {
        return Some(format!("Every PEP 440 specifier needs an operator: `{p}` alone is not one; write =={p} (or =={p}.* for the whole series)."));
    }
    if let Some(v) = p.strip_prefix('=') {
        if !v.starts_with('=') {
            return Some(format!("A single = is not an operator: write =={}.", v.trim()));
        }
    }
    if p.contains("||") {
        return Some("PEP 440 has no ||: a specifier set is an AND of comma-separated clauses; exclude the gap with != or use two requirements with markers.".into());
    }
    if p.ends_with(".x") || p.ends_with(".X") {
        return Some(format!("PEP 440 has no x-ranges: write =={}.*", &p[..p.len() - 2].trim_start_matches(['=', ' '])));
    }
    let words: Vec<&str> = p.split_whitespace().collect();
    if words.len() > 1 && words.iter().all(|w| w.starts_with(['<', '>', '=', '!', '~'])) {
        return Some(format!("Specifiers are joined with commas, not spaces: {}.", words.join(",")));
    }
    None
}

fn specifiers_json(set: &SpecifierSet) -> Json {
    // A specifier's rule is printed with a version that triggers it, or with
    // its own version when it is general (~=).
    arr(set
        .specifiers()
        .iter()
        .map(|sp| {
            let rule = sp.parsed().and_then(|v| sp.rule(v)).or_else(|| match sp.operator() {
                pep440::Operator::Equal if !sp.is_wildcard() => {
                    Some("==V without a local label also matches every V+local (1.0 matches 1.0+cu121)")
                }
                pep440::Operator::Greater => Some(">V does not match V's post-releases or local versions (PEP 440)"),
                pep440::Operator::Less => Some("<V does not match pre-releases of V itself unless V is one (PEP 440)"),
                pep440::Operator::Arbitrary => Some("=== compares the text as a case-insensitive string, not as a version"),
                _ => None,
            });
            obj(vec![
                ("text", s(sp.to_string())),
                ("operator", s(sp.operator().as_str())),
                ("version", s(sp.version())),
                ("rule", opt_s(rule)),
            ])
        })
        .collect())
}

fn prerelease_policy(set: &SpecifierSet, arg: Option<bool>) -> &'static str {
    match arg {
        Some(true) => "allowed",
        Some(false) => "refused",
        None if set.prereleases() == Some(true) => "allowed_by_specifier",
        None => "default",
    }
}

/// Per-version verdicts, `filter()` and pip's pick.
fn check_versions(set: &SpecifierSet, versions: &[&str], pre: Option<bool>) -> (Vec<Json>, Vec<String>, Option<String>, Vec<String>) {
    let mut notes = Vec::new();
    let mut results = Vec::new();
    let (mut pre_blocked, mut pre_if_no_final) = (Vec::new(), Vec::new());
    for &v in versions {
        let Verdict { matches, version, excluded_by, prerelease_blocked, prerelease_if_no_final } = set.check(v, pre);
        let reason = if version.is_none() && !matches {
            "invalid_version"
        } else if matches && prerelease_if_no_final {
            pre_if_no_final.push(v.to_string());
            "matches_prerelease"
        } else if matches {
            "matches"
        } else if prerelease_blocked {
            pre_blocked.push(v.to_string());
            "prerelease_excluded"
        } else {
            "excluded"
        };
        let excl = excluded_by.map(|i| set.specifiers()[i].to_string());
        let rule = match (&version, excluded_by) {
            (Some(pv), Some(i)) => set.specifiers()[i].rule(pv),
            (Some(pv), None) => set.specifiers().iter().find_map(|sp| sp.rule(pv)).filter(|r| !r.starts_with("~=")),
            _ => None,
        };
        results.push(obj(vec![
            ("version", s(v)),
            ("valid", b(version.is_some())),
            ("normalized", opt_s(version.as_ref().map(|x| x.to_string()))),
            ("matches", b(matches)),
            ("reason", s(reason)),
            ("excluded_by", opt_s(excl)),
            ("rule", opt_s(rule)),
        ]));
    }
    let kept: Vec<String> = set.filter(versions.iter().copied(), pre).into_iter().map(String::from).collect();
    let selected = kept
        .iter()
        .filter_map(|k| pep440::parse(k).map(|p| (k, p)))
        .max_by(|a, b| pep440::compare(&a.1, &b.1))
        .map(|(k, _)| k.clone())
        .or_else(|| kept.first().cloned());
    if !pre_blocked.is_empty() {
        notes.push(format!(
            "{} {} in range but {} pre-release{}, refused by the pre-release policy you passed.",
            pre_blocked.join(", "),
            if pre_blocked.len() == 1 { "is" } else { "are" },
            if pre_blocked.len() == 1 { "a" } else { "" },
            if pre_blocked.len() == 1 { "" } else { "s" }
        ));
    }
    if !pre_if_no_final.is_empty() {
        let any_final = kept.iter().any(|k| pep440::parse(k).is_some_and(|p| !p.is_prerelease()));
        notes.push(if any_final {
            format!(
                "{} match{} on {} own but {} pre-release{}: pip installs a pre-release only with --pre, when the specifier names a pre-release (>=2.0b1), or when no final release matches. Here a final release matches, so pip skips {}.",
                pre_if_no_final.join(", "),
                if pre_if_no_final.len() == 1 { "es" } else { "" },
                if pre_if_no_final.len() == 1 { "its" } else { "their" },
                if pre_if_no_final.len() == 1 { "is a" } else { "are" },
                if pre_if_no_final.len() == 1 { "" } else { "s" },
                if pre_if_no_final.len() == 1 { "it" } else { "them" }
            )
        } else {
            "No final release matches, so pip falls back to the matching pre-releases (PEP 440).".to_string()
        });
    }
    (results, kept, selected, notes)
}

/// The marker's JSON, whether it applies, and the notes on comparisons that
/// rarely mean what was intended (also appended to `notes`).
fn marker_json(
    marker: &Marker,
    env: Option<&Environment>,
    extras: &[&str],
    notes: &mut Vec<String>,
) -> (Json, Option<bool>, Vec<String>) {
    let text = marker.to_string();
    let variables = marker.variables();
    let Some(env) = env else {
        notes.push(format!(
            "The marker reads {}; pass `python`, `platform` or `environment` to know whether it applies.",
            variables.join(", ")
        ));
        // The traps are in the marker's text, not in the environment: look
        // for them in a typical one (CPython 3.12 on Linux).
        let mut traps = Vec::new();
        marker_notes(marker, &typical_environment(), &mut traps);
        notes.extend(traps.iter().cloned());
        return (
            obj(vec![
                ("text", s(text)),
                ("variables", arr(variables.iter().map(s).collect())),
                ("environment", obj(vec![])),
                ("applies", null()),
                ("error", null()),
                ("missing", arr(vec![])),
                ("comparisons", arr(vec![])),
            ]),
            None,
            traps,
        );
    };
    // pip evaluates the marker once per requested extra ("" when none) and
    // installs the requirement when any evaluation is true.
    let runs: Vec<&str> = if extras.is_empty() { vec![""] } else { extras.to_vec() };
    let uses_extra = variables.iter().any(|v| v == "extra");
    let mut comparisons = Vec::new();
    let mut applies = Some(false);
    let mut error: Option<String> = None;
    let mut missing: Vec<String> = Vec::new();
    for extra in &runs {
        let mut e = env.clone();
        e.set("extra", extra);
        let (result, trace) = marker.trace(&e);
        for c in &trace {
            let Comparison { text, variable, lhs, op, rhs, how, result } = c;
            if *how == How::Missing && !missing.contains(variable) {
                missing.push(variable.clone());
            }
            comparisons.push(obj(vec![
                ("text", s(text)),
                ("variable", s(variable)),
                ("extra", if uses_extra { s(*extra) } else { null() }),
                ("lhs", s(lhs)),
                ("op", s(op)),
                ("rhs", s(rhs)),
                ("how", s(how_name(*how))),
                ("result", result.map(b).unwrap_or(Json::Null)),
            ]));
        }
        match result {
            Ok(true) => {
                if applies.is_some() {
                    applies = Some(true);
                }
            }
            Ok(false) => {}
            Err(e) => {
                applies = None;
                if error.is_none() {
                    error = Some(e.to_string());
                }
                if let EvalError::UndefinedName { name } = &e {
                    if name == "extras" || name == "dependency_groups" {
                        notes.push(format!("`{name}` exists only when a lock file (pylock.toml, PEP 751) is evaluated; in a requirement or Requires-Dist, pip raises."));
                    }
                }
            }
        }
        if !uses_extra {
            break;
        }
    }
    if !missing.is_empty() {
        notes.push(format!(
            "The environment has no {}: pass it in `environment` (or `python` / `platform`) to decide the marker.",
            missing.join(", ")
        ));
    }
    let mut traps = Vec::new();
    marker_notes(marker, env, &mut traps);
    notes.extend(traps.iter().cloned());
    let env_json = obj(env.pairs().iter().map(|(k, v)| (k.as_str(), s(v))).collect());
    (
        obj(vec![
            ("text", s(text)),
            ("variables", arr(variables.iter().map(s).collect())),
            ("environment", env_json),
            ("applies", applies.map(b).unwrap_or(Json::Null)),
            ("error", opt_s(error)),
            ("missing", arr(missing.iter().map(s).collect())),
            ("comparisons", arr(comparisons)),
        ]),
        applies,
        traps,
    )
}

/// Notes on marker comparisons that rarely mean what was intended.
fn marker_notes(marker: &Marker, env: &Environment, notes: &mut Vec<String>) {
    let (_, trace) = marker.trace(env);
    let mut seen = Vec::new();
    for c in &trace {
        let key = (c.how, c.variable.clone());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let version_var = verdiff::pep508::VERSION_VARIABLES.contains(&c.variable.as_str());
        match c.how {
            How::Substring if version_var => notes.push(format!(
                "`{}` is a substring test, not a version test: \"3.1\" is in \"3.10\". Use comparisons (python_version >= \"3.10\" and python_version < \"3.12\") or ==.",
                c.text
            )),
            How::StringOrderFalse => notes.push(format!(
                "`{}` compares {} as a string, and < and > are never true for strings in markers (<= and >= mean ==).",
                c.text, c.variable
            )),
            How::StringEquality if version_var && (c.op == "<=" || c.op == ">=") => notes.push(format!(
                "`{}`: the value is not a valid PEP 440 version, so packaging falls back to string equality ({} means ==).",
                c.text, c.op
            )),
            How::Undefined => notes.push(format!(
                "`{}`: {} is compared as a string, and {} is not defined for strings; pip raises an error on this marker.",
                c.text, c.variable, c.op
            )),
            _ => {}
        }
        if c.variable == "python_version" && c.how == How::Version {
            let literal = if c.lhs == env.get("python_version").unwrap_or("") { &c.rhs } else { &c.lhs };
            if literal.trim_end_matches(".*").split('.').count() >= 3 {
                notes.push(format!(
                    "python_version is only major.minor (\"3.8\"), so `{}` treats 3.8.x as 3.8; compare python_full_version for a patch release.",
                    c.text
                ));
            }
        }
        if matches!(c.variable.as_str(), "sys_platform" | "platform_system" | "platform_machine" | "os_name")
            && c.how == How::StringEquality
            && c.result == Some(false)
        {
            let typical: &[&str] = match c.variable.as_str() {
                "sys_platform" => &["linux", "darwin", "win32", "cygwin", "emscripten"],
                "platform_system" => &["Linux", "Darwin", "Windows", "Java", "Emscripten"],
                "os_name" => &["posix", "nt", "java"],
                _ => &["x86_64", "AMD64", "aarch64", "arm64", "ARM64", "x86", "i686"],
            };
            let literal = if Some(c.lhs.as_str()) == env.get(&c.variable) { &c.rhs } else { &c.lhs };
            if !typical.contains(&literal.as_str()) {
                if let Some(t) = typical.iter().find(|t| t.eq_ignore_ascii_case(literal)) {
                    notes.push(format!(
                        "`{}`: marker strings are case-sensitive; {} is \"{t}\", never \"{literal}\".",
                        c.text, c.variable
                    ));
                }
            }
        }
    }
}

fn python_requirement_check(args: &Json) -> ToolResult {
    let input = get_str(args, "requirement").unwrap_or("");
    let versions = get_strings(args, "versions");
    let pre = get_bool(args, "prereleases");
    let extras_arg = get_strings(args, "extras");
    let mut notes: Vec<String> = Vec::new();
    let env = match environment_from(args, &mut notes) {
        Ok(e) => e,
        Err(e) => return ToolResult::error(e),
    };

    // Python's str.strip() set: Unicode whitespace plus U+001C..U+001F.
    let trimmed = input.trim_start_matches(|c: char| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c));
    let bare = trimmed.is_empty() || trimmed.starts_with(['<', '>', '=', '!', '~', '^', ',']);
    let kind = if bare { "specifier_set" } else { "requirement" };

    // Parse.
    let mut name = None;
    let mut canonical = None;
    let mut extras: Vec<String> = Vec::new();
    let mut url = None;
    let mut marker: Option<Marker> = None;
    // An error is (message, position, fix, unsupported): `unsupported` when
    // packaging accepts the string but the engine does not model it.
    let parsed: Result<SpecifierSet, (String, usize, Option<String>, bool)> = if bare {
        SpecifierSet::parse(input).map_err(|e| {
            let unsupported = e == pep440::SpecifierError::NonAsciiLabel;
            let mut pos = 0;
            let mut bad = input;
            for piece in input.split(',') {
                if !piece.trim().is_empty() && pep440::Specifier::parse(piece).is_err() {
                    bad = piece;
                    break;
                }
                pos += piece.chars().count() + 1;
            }
            let fix = if unsupported { Some(UNMODELLED.to_string()) } else { specifier_fix(bad) };
            (format!("`{}`: {e}", bad.trim()), pos, fix, unsupported)
        })
    } else {
        match Requirement::parse(input) {
            Ok(r) => {
                name = Some(r.name.clone());
                canonical = Some(r.canonical_name());
                extras = r.sorted_extras();
                url = r.url.clone();
                marker = r.marker.clone();
                Ok(r.specifier)
            }
            Err(e) => {
                let mut fix = None;
                // pip's requirements-file options are not part of PEP 508.
                let option = input
                    .split_whitespace()
                    .find(|w| w.starts_with('-') && w.trim_start_matches('-').starts_with(|c: char| c.is_ascii_alphabetic()));
                if let Some(o) = option {
                    let o = o.split('=').next().unwrap_or(o);
                    fix = Some(format!(
                        "`{o}` is an option of pip's requirements-file reader (-r, -c, -e, --hash, --index-url, ...), not part of a PEP 508 requirement: check the requirement without it."
                    ));
                }
                // Name the specifier clause that is wrong, when there is one.
                let after_name = input.trim_start().trim_start_matches(|c: char| c.is_ascii_alphanumeric() || "._-".contains(c));
                let spec_part = after_name.split(';').next().unwrap_or("");
                let spec_part = spec_part.trim().trim_start_matches('(').trim_end_matches(')');
                if fix.is_none() && !spec_part.starts_with('[') && !spec_part.starts_with('@') {
                    for piece in spec_part.split(',') {
                        if let Some(f) = specifier_fix(piece) {
                            fix = Some(f);
                            break;
                        }
                    }
                }
                if fix.is_none() && e.message.contains("semicolon") && spec_part.split_whitespace().count() > 1 {
                    fix = Some("Specifiers are joined with commas, not spaces (requests>=2,<3), and a marker starts with ';'.".into());
                }
                if e.unsupported {
                    fix = Some(UNMODELLED.to_string());
                }
                Err((e.message.clone(), e.span.0, fix, e.unsupported))
            }
        }
    };

    let set = match parsed {
        Ok(set) => set,
        Err((message, position, fix, unsupported)) => {
            let summary = if unsupported {
                format!("`{input}` cannot be checked here: {message}. {UNMODELLED}")
            } else {
                format!(
                    "`{input}` is not a valid {}: {message}.{}",
                    if bare { "PEP 440 specifier set" } else { "PEP 508 requirement" },
                    fix.as_ref().map(|f| format!(" {f}")).unwrap_or_default()
                )
            };
            let results: Vec<Json> = versions
                .iter()
                .map(|v| {
                    let p = pep440::parse(v);
                    obj(vec![
                        ("version", s(*v)),
                        ("valid", b(p.is_some())),
                        ("normalized", opt_s(p.map(|x| x.to_string()))),
                        ("matches", b(false)),
                        ("reason", s("invalid_specifier")),
                        ("excluded_by", null()),
                        ("rule", null()),
                    ])
                })
                .collect();
            return ToolResult::ok(
                summary,
                obj(vec![
                    ("input", s(input)),
                    ("kind", s(kind)),
                    ("valid", if unsupported { null() } else { b(false) }),
                    ("error", obj(vec![("message", s(message)), ("position", n(position)), ("fix", opt_s(fix))])),
                    ("name", null()),
                    ("canonical_name", null()),
                    ("extras", arr(vec![])),
                    ("url", null()),
                    ("specifier", null()),
                    ("specifiers", arr(vec![])),
                    ("ranges", null()),
                    ("unsatisfiable", null()),
                    ("prerelease_policy", null()),
                    ("results", arr(results)),
                    ("kept", arr(vec![])),
                    ("selected", null()),
                    ("marker", null()),
                    ("engine", s(ENGINE)),
                    ("notes", arr(notes.into_iter().map(s).collect())),
                ]),
            );
        }
    };

    let unsatisfiable = set.is_unsatisfiable();
    let ranges = pep440::ranges::format(set.ranges());
    let (results, kept, selected, mut version_notes) = check_versions(&set, &versions, pre);

    // Notes on the requirement itself.
    if let Some(u) = &url {
        if u.contains(';') {
            notes.push(format!(
                "The URL `{u}` contains ';': without whitespace before ';' packaging reads the marker as part of the URL. Write `name @ URL ; marker`."
            ));
        }
    }
    if let Some(nm) = &name {
        if nm.starts_with(|c: char| c.is_ascii_digit()) && pep440::parse(nm).is_some() {
            notes.push(format!(
                "`{nm}` reads as a package named {nm}, not a version: a version constraint needs an operator (=={nm}), and a requirement starts with the package name (pkg=={nm})."
            ));
        }
    }
    if let (Some(nm), Some(c)) = (&name, &canonical) {
        if nm != c {
            notes.push(format!("pip and PyPI compare names after normalization: `{nm}` is `{c}`."));
        }
    }
    if unsatisfiable {
        notes.push("No version can satisfy every specifier (the ranges do not intersect); pip reports no matching distribution.".into());
    }
    if set.prereleases() == Some(true) && pre.is_none() {
        notes.push("A specifier names a pre-release, so every pre-release in range is allowed (PEP 440), not only that one.".into());
    }
    notes.append(&mut version_notes);

    let (marker_json, applies, traps) = match &marker {
        Some(m) => marker_json(m, env.as_ref(), &extras_arg, &mut notes),
        None => {
            if env.is_some() {
                notes.push("The requirement has no marker, so it applies everywhere.".into());
            }
            (null(), None, Vec::new())
        }
    };

    // Summary.
    let spec_text = set.to_string();
    let mut summary = match (&name, &url) {
        (Some(nm), Some(u)) => format!("`{input}` is valid: {nm} from {u}"),
        (Some(nm), None) if spec_text.is_empty() => format!("`{input}` is valid: {nm}, any version"),
        (Some(nm), None) => format!("`{input}` is valid: {nm} {spec_text}, versions {}", if ranges.is_empty() { "none".into() } else { ranges.clone() }),
        (None, _) if spec_text.is_empty() => format!("`{input}` is an empty specifier set: every version"),
        (None, _) => format!("`{input}` is {spec_text} in packaging's normal form, versions {}", if ranges.is_empty() { "none".into() } else { ranges.clone() }),
    };
    if !extras.is_empty() {
        summary.push_str(&format!(" (extras: {})", extras.join(", ")));
    }
    summary.push('.');
    if !versions.is_empty() {
        // Versions that match the specifiers but that pip leaves out: the
        // pre-releases it skips while a final release matches.
        let skipped: Vec<&str> = versions
            .iter()
            .zip(&results)
            .filter(|(v, r)| matches!(get(r, "matches"), Some(Json::Bool(true))) && !kept.iter().any(|k| k == *v))
            .map(|(v, _)| *v)
            .collect();
        summary.push_str(&format!(" Allowed: {} of {}", kept.len(), plural(versions.len(), "version", "versions")));
        if !skipped.is_empty() {
            summary.push_str(&format!(
                " ({} also match{} but {} pre-release{}, which pip skips while a final release matches)",
                skipped.join(", "),
                if skipped.len() == 1 { "es" } else { "" },
                if skipped.len() == 1 { "is a" } else { "are" },
                if skipped.len() == 1 { "" } else { "s" }
            ));
        }
        match &selected {
            Some(v) if pre.is_none() && set.prereleases() != Some(true) && pep440::parse(v).is_some_and(|p| p.is_prerelease()) => {
                summary.push_str(&format!("; pip picks {v}, a pre-release, because no final release matches."))
            }
            Some(v) => summary.push_str(&format!("; pip picks {v}.")),
            None => summary.push_str("; pip finds no matching version."),
        }
    }
    if let Some(m) = &marker {
        match applies {
            Some(true) => summary.push_str(&format!(" The marker `{m}` is true here, so pip installs it.")),
            Some(false) => summary.push_str(&format!(" The marker `{m}` is false here, so pip skips this requirement.")),
            None if env.is_some() => summary.push_str(&format!(" The marker `{m}` cannot be decided here (see marker.error / marker.missing).")),
            None => summary.push_str(&format!(" It applies only where `{m}` holds.")),
        }
        for trap in &traps {
            summary.push(' ');
            summary.push_str(trap);
        }
    }

    ToolResult::ok(
        summary,
        obj(vec![
            ("input", s(input)),
            ("kind", s(kind)),
            ("valid", b(true)),
            ("error", null()),
            ("name", opt_s(name)),
            ("canonical_name", opt_s(canonical)),
            ("extras", arr(extras.iter().map(s).collect())),
            ("url", opt_s(url)),
            ("specifier", s(spec_text)),
            ("specifiers", specifiers_json(&set)),
            ("ranges", s(ranges)),
            ("unsatisfiable", b(unsatisfiable)),
            ("prerelease_policy", s(prerelease_policy(&set, pre))),
            ("results", arr(results)),
            ("kept", arr(kept.iter().map(s).collect())),
            ("selected", opt_s(selected)),
            ("marker", marker_json),
            ("engine", s(ENGINE)),
            ("notes", arr(notes.into_iter().map(s).collect())),
        ]),
    )
}
