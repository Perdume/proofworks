//! Python wheels: `wheel_compat` (SELECTION-2.md P3).
//!
//! Answers from `wheeltags`: wheel file names read as
//! `packaging.utils.parse_wheel_filename` reads them, the tags a machine or a
//! `pip --platform` command accepts in pip's order, why a wheel is skipped,
//! and which wheel of a project pip installs. Every list and verdict of the
//! engine is compared with packaging 26.3 and pip 26.3 in its own gate.

use mcpserve::{Json, Tool, ToolResult};
use wheeltags::env::{implementation_code, parse_pip_python_version};
use wheeltags::{
    Checker, Environment, Host, Machine, PipTarget, Python, Reason, Target, Verdict, WheelName, parse_wheel_name,
    select,
};

use crate::val::{arr, b, get, get_bool, get_str, get_strings, get_usize, n, null, obj, opt_s, plural, s};

/// The tools of this group, in the order `tools/list` shows them.
pub fn tools() -> Vec<Tool> {
    vec![wheel_tool()]
}

const ENGINE: &str = "wheeltags: pip 26.3 / packaging 26.3 semantics: wheel file names, the tags a machine or pip --platform accepts in pip's order, compatibility verdicts with reasons, pip's choice among wheels";

const DEFAULT_TOP_TAGS: usize = 10;

const DESCRIPTION: &str = "\
Whether pip installs a Python wheel on a given machine, and why not, decided exactly as pip 26.3 \
(packaging 26.3 tags) decides it. Pass wheel file names, paths or download URLs (e.g. from a PyPI \
release page or a lockfile), the target Python (`3.12`, `3.13t` free-threaded) and the machine as \
the newest platform tag it accepts: `manylinux_2_28_x86_64` for Linux x86-64 with glibc 2.28 (find \
it with `ldd --version`), `manylinux2014_aarch64` (glibc 2.17), `musllinux_1_2_x86_64` (Alpine), \
`macosx_14_0_arm64` (an Apple-silicon Python on macOS 14), `win_amd64`. For each wheel: whether it \
installs, the tag that matched and its rank in pip's preference list, or every reason it is \
skipped (glibc too old, arm64 Python and an x86_64 wheel, abi3 on free-threaded CPython, a newer \
macOS, the wrong Python or ABI). For several wheels of one project: the one pip picks and why each \
other one loses. With `pip: true`, the options are read as `pip download/install --platform \
--python-version --implementation --abi`, which pip takes literally: `--platform \
manylinux_2_28_x86_64` does not accept a `manylinux_2_17` wheel. Call this instead of reasoning \
about manylinux/musllinux/macOS tags, abi3, cp313t or why pip says 'no matching distribution'.";

fn input_schema() -> String {
    r#"{
  "type": "object",
  "properties": {
    "wheels": {"type": "array", "minItems": 1, "maxItems": 1000, "items": {"type": "string", "minLength": 1, "maxLength": 2048},
      "description": "Wheel file names, paths or URLs. The last path component is read; a URL's ?query and #fragment are dropped and %XX escapes decoded."},
    "python": {"type": "string", "maxLength": 20,
      "description": "Target Python: 3.12; 3.13t = free-threaded, 3.12d = debug. Required for a machine; with pip, pip's --python-version (3, 312, 3.12, 3.12.1), else the Python that runs pip."},
    "implementation": {"type": "string", "maxLength": 40,
      "description": "cp (CPython, default), pp (PyPy), graalpy, ... (with pip: taken literally, as pip's --implementation)."},
    "platform": {"anyOf": [
        {"type": "string", "minLength": 1, "maxLength": 100},
        {"type": "array", "minItems": 1, "maxItems": 20, "items": {"type": "string", "minLength": 1, "maxLength": 100}}],
      "description": "The machine as the newest platform tag it accepts (manylinux_2_28_x86_64, musllinux_1_2_aarch64, macosx_14_0_arm64, win_amd64, ios_17_0_arm64_iphoneos, android_24_arm64_v8a). With pip, one or more --platform values."},
    "abis": {"type": "array", "maxItems": 20, "items": {"type": "string", "minLength": 1, "maxLength": 60},
      "description": "ABIs instead of the interpreter's own (pip --abi)."},
    "pip": {"type": "boolean",
      "description": "Read python, implementation, abis and platform as pip download/install --python-version, --implementation, --abi and --platform."},
    "host_python": {"type": "string", "maxLength": 20,
      "description": "With pip: the Python that runs pip, which pip consults for what the options leave out (default 3.13)."},
    "prereleases": {"type": "boolean", "description": "pip --pre: let a pre-release wheel win over a final release."},
    "top_tags": {"type": "integer", "minimum": 0, "maximum": 5000,
      "description": "How many of the accepted tags to list, most preferred first (default 10)."}
  },
  "required": ["wheels", "platform"],
  "additionalProperties": false
}"#
    .to_string()
}

const OUTPUT: &str = r#"{
  "type": "object",
  "properties": {
    "environment": {"type": "object", "properties": {
      "mode": {"type": "string", "enum": ["machine", "pip"]},
      "description": {"type": "string"},
      "python": {"type": ["string", "null"]},
      "platforms": {"type": "array", "items": {"type": "string"}},
      "tag_count": {"type": "integer"},
      "top_tags": {"type": "array", "items": {"type": "string"}},
      "host_platform_fallback": {"type": "boolean"}},
      "required": ["mode", "description", "python", "platforms", "tag_count", "top_tags", "host_platform_fallback"],
      "additionalProperties": false},
    "installable": {"type": "integer"},
    "results": {"type": "array", "items": {"type": "object", "properties": {
      "input": {"type": "string"},
      "file": {"type": "string"},
      "valid": {"type": "boolean"},
      "error": {"type": ["object", "null"], "properties": {
        "kind": {"type": "string"}, "message": {"type": "string"}},
        "required": ["kind", "message"], "additionalProperties": false},
      "name": {"type": ["string", "null"]},
      "version": {"type": ["string", "null"]},
      "build": {"type": ["string", "null"]},
      "tags": {"type": "array", "items": {"type": "string"}},
      "installable": {"type": ["boolean", "null"]},
      "tag": {"type": ["string", "null"]},
      "rank": {"type": ["integer", "null"]},
      "of": {"type": ["integer", "null"]},
      "reasons": {"type": "array", "items": {"type": "object", "properties": {
        "code": {"type": "string"}, "message": {"type": "string"},
        "tags": {"type": "array", "items": {"type": "string"}}},
        "required": ["code", "message", "tags"], "additionalProperties": false}}},
      "required": ["input", "file", "valid", "error", "name", "version", "build", "tags", "installable", "tag", "rank", "of", "reasons"],
      "additionalProperties": false}},
    "projects": {"type": "array", "items": {"type": "object", "properties": {
      "project": {"type": "string"},
      "chosen": {"type": ["string", "null"]},
      "ranked": {"type": "array", "items": {"type": "string"}},
      "others": {"type": "array", "items": {"type": "object", "properties": {
        "file": {"type": "string"}, "why": {"type": "string"}},
        "required": ["file", "why"], "additionalProperties": false}}},
      "required": ["project", "chosen", "ranked", "others"], "additionalProperties": false}},
    "engine": {"type": "string"},
    "notes": {"type": "array", "items": {"type": "string"}}
  },
  "required": ["environment", "installable", "results", "projects", "engine", "notes"],
  "additionalProperties": false
}"#;

fn wheel_tool() -> Tool {
    Tool::new(
        "wheel_compat",
        "Does this Python wheel install here with pip, and why not",
        DESCRIPTION,
        &input_schema(),
        wheel_compat,
    )
    .output_schema(OUTPUT)
    .read_only()
    .idempotent()
}

/// The file name in a wheel argument: the last path component of a path or
/// URL, without a URL's query and fragment, `%XX` decoded.
pub fn file_of(input: &str) -> String {
    let url = input.contains("://");
    let mut t = input;
    if url {
        t = t.split(['?', '#']).next().unwrap_or(t);
    }
    let last = t.rsplit(['/', '\\']).next().unwrap_or(t);
    if !url || !last.contains('%') {
        return last.to_string();
    }
    let bytes = last.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| last.to_string())
}

/// Notes on a machine tag that rarely means what was intended.
fn machine_notes(tag: &str, machine: &Machine, notes: &mut Vec<String>) {
    match machine {
        Machine::Other(t) => {
            for family in ["manylinux", "musllinux", "macosx", "ios_", "android_"] {
                if t.starts_with(family) {
                    notes.push(format!(
                        "`{tag}` is not a machine form the engine reads (manylinux_X_Y_ARCH, manylinux2014_ARCH, musllinux_X_Y_ARCH, macosx_X_Y_ARCH, ios_X_Y_MULTIARCH, android_API_ABI); it is taken as a machine that accepts exactly that one platform tag."
                    ));
                    break;
                }
            }
        }
        Machine::MacOs { arch, .. } if !["arm64", "x86_64"].contains(&arch.as_str()) => notes.push(format!(
            "`{tag}`: a Python process on macOS runs as arm64 or x86_64; `{arch}` describes wheels, not machines (macosx_14_0_arm64 is an Apple-silicon Python)."
        )),
        Machine::Linux { arch, .. } if arch == "amd64" || arch == "arm64" => notes.push(format!(
            "`{tag}`: Linux platform tags spell the architecture x86_64 or aarch64, not {arch}."
        )),
        _ => {}
    }
}

/// The target the arguments describe, and notes on what was assumed.
fn target_from(args: &Json, notes: &mut Vec<String>) -> Result<Target, String> {
    let platforms: Vec<String> = match get(args, "platform") {
        Some(Json::String(p)) => vec![p.clone()],
        Some(Json::Array(_)) => get_strings(args, "platform").into_iter().map(String::from).collect(),
        _ => Vec::new(),
    };
    if platforms.is_empty() {
        return Err("platform is required: the machine's newest platform tag, e.g. manylinux_2_28_x86_64, macosx_14_0_arm64, win_amd64".into());
    }
    let python = get_str(args, "python");
    let implementation = get_str(args, "implementation");
    let abis: Vec<String> = get_strings(args, "abis").into_iter().map(String::from).collect();
    let pip = get_bool(args, "pip").unwrap_or(false);
    let host_python = get_str(args, "host_python");
    if pip {
        let python_version = match python {
            Some(v) => Some(parse_pip_python_version(v).map_err(|e| format!("python: {e}"))?),
            None => {
                notes.push("No `python`: pip uses the version of the Python that runs it (`host_python`, 3.13 unless given).".into());
                None
            }
        };
        if let Some(i) = implementation {
            let code = implementation_code(i);
            if code != i {
                notes.push(format!(
                    "pip takes --implementation literally: `{i}` only matches wheels tagged `{i}…`; CPython is cp, PyPy is pp."
                ));
            }
        }
        let host = match host_python {
            None => Host::default(),
            Some(spec) => {
                let p = Python::parse(spec, "cp").map_err(|e| format!("host_python: {e}"))?;
                Host { version: p.version, free_threaded: p.free_threaded, debug: p.debug }
            }
        };
        let t = PipTarget {
            python_version,
            implementation: implementation.map(String::from),
            abis: if abis.is_empty() { None } else { Some(abis) },
            platforms: platforms.clone(),
            host,
        };
        let tags = t.supported();
        if tags.host_platform_fallback {
            notes.push(format!(
                "--platform {} widens to no platform at all, so pip 26.3 falls back to the platforms of the machine running pip; platform-specific wheels are judged as not installable here.",
                platforms.join(" ")
            ));
        }
        if let Some(host_abis) = &tags.abis_from_host {
            if t.implementation.as_deref().is_some_and(|i| i != "cp") {
                notes.push(format!(
                    "No `abis`: for --implementation {} pip uses the ABI of the Python that runs pip ({}); pass `abis` (e.g. pypy310_pp73) to match the target's.",
                    t.implementation.as_deref().unwrap_or(""),
                    host_abis.join(", ")
                ));
            }
        }
        return Ok(Target::Pip(t));
    }
    if host_python.is_some() {
        return Err("host_python only applies with pip: true".into());
    }
    if platforms.len() > 1 {
        return Err("give one platform for a machine (several platforms are only meaningful with pip: true, as repeated --platform options)".into());
    }
    let Some(python) = python else {
        return Err("python is required for a machine, e.g. \"3.12\" (\"3.13t\" for free-threaded)".into());
    };
    let python = Python::parse(python, implementation.unwrap_or("cp")).map_err(|e| format!("python: {e}"))?;
    let machine = Machine::from_tag(&platforms[0]);
    machine_notes(&platforms[0], &machine, notes);
    if python.implementation != "cp" && python.implementation != "pp" && abis.is_empty() {
        notes.push(format!(
            "No `abis` for {}: only ABI `none` is assumed; pass its ABI (e.g. graalpy242_311_native).",
            python.implementation
        ));
    }
    Ok(Target::Machine(Environment { python, abis: if abis.is_empty() { None } else { Some(abis) }, machine }))
}

fn describe(t: &Target) -> String {
    match t {
        Target::Machine(e) => format!("{} on {}", e.python, e.machine),
        Target::Pip(p) => {
            let mut d = String::from("pip");
            if let Some(v) = &p.python_version {
                d.push_str(&format!(" --python-version {}", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(".")));
            }
            if let Some(i) = &p.implementation {
                d.push_str(&format!(" --implementation {i}"));
            }
            for a in p.abis.iter().flatten() {
                d.push_str(&format!(" --abi {a}"));
            }
            for pl in &p.platforms {
                d.push_str(&format!(" --platform {pl}"));
            }
            d
        }
    }
}

fn reason_json(r: &Reason) -> Json {
    obj(vec![
        ("code", s(r.code)),
        ("message", s(&r.message)),
        ("tags", arr(r.tags.iter().map(|t| s(t.to_string())).collect())),
    ])
}

/// Why pip does not install `w` when `chosen` wins (the CLI's wording).
fn why_not(w: &WheelName, i: usize, chosen: Option<&WheelName>, checker: &Checker, skipped_pre: &[usize]) -> String {
    match checker.check(w) {
        Verdict::NotInstallable { reasons } => {
            format!("not installable: {}", reasons.first().map(|r| r.message.clone()).unwrap_or_default())
        }
        Verdict::Installable { priority, .. } => {
            if skipped_pre.contains(&i) {
                format!("pre-release {} skipped because a final release installs (prereleases: true allows it)", w.version)
            } else if let Some(c) = chosen {
                let cp = checker.best(&c.tags).map(|(p, _)| p).unwrap_or(0);
                if w.version < c.version {
                    format!("lower version ({} < {})", w.version, c.version)
                } else if priority > cp {
                    format!("same version, less preferred tag (#{} vs #{})", priority + 1, cp + 1)
                } else if w.build < c.build {
                    "same version and tag priority, lower build tag".to_string()
                } else {
                    "equal in every respect; pip keeps the first one listed".to_string()
                }
            } else {
                "not chosen".to_string()
            }
        }
    }
}

fn wheel_compat(args: &Json) -> ToolResult {
    let inputs = get_strings(args, "wheels");
    let pre = get_bool(args, "prereleases").unwrap_or(false);
    let top = get_usize(args, "top_tags").unwrap_or(DEFAULT_TOP_TAGS);
    let mut notes: Vec<String> = Vec::new();
    let target = match target_from(args, &mut notes) {
        Ok(t) => t,
        Err(e) => return ToolResult::error(e),
    };
    let description = describe(&target);
    let (mode, python, platforms) = match &target {
        Target::Machine(e) => ("machine", Some(e.python.to_string()), e.machine.platforms()),
        Target::Pip(p) => (
            "pip",
            p.python_version.as_ref().map(|v| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(".")),
            p.platforms.clone(),
        ),
    };
    let checker = Checker::new(target);
    let fallback = checker.pip_tags().is_some_and(|t| t.host_platform_fallback);
    let tag_count = checker.tags().len();
    let top_tags: Vec<Json> = checker.tags().iter().take(top).map(|t| s(t.to_string())).collect();

    // Each wheel.
    let mut results = Vec::new();
    let mut parsed: Vec<(usize, WheelName)> = Vec::new();
    let mut installable = 0;
    let mut first_refusal: Option<(String, String)> = None;
    let mut refused = 0;
    let mut invalid = 0;
    for (i, input) in inputs.iter().enumerate() {
        let file = file_of(input);
        match parse_wheel_name(&file) {
            Err(e) => {
                invalid += 1;
                results.push(obj(vec![
                    ("input", s(*input)),
                    ("file", s(&file)),
                    ("valid", b(false)),
                    ("error", obj(vec![("kind", s(e.kind())), ("message", s(e.to_string()))])),
                    ("name", null()),
                    ("version", null()),
                    ("build", null()),
                    ("tags", arr(vec![])),
                    ("installable", null()),
                    ("tag", null()),
                    ("rank", null()),
                    ("of", null()),
                    ("reasons", arr(vec![])),
                ]));
            }
            Ok(w) => {
                let (inst, tag, rank, of, reasons) = match checker.check(&w) {
                    Verdict::Installable { tag, priority, of } => {
                        installable += 1;
                        (true, Some(tag.to_string()), Some(priority + 1), Some(of), Vec::new())
                    }
                    Verdict::NotInstallable { reasons } => {
                        refused += 1;
                        if first_refusal.is_none() {
                            first_refusal = Some((file.clone(), reasons.first().map(|r| r.message.clone()).unwrap_or_default()));
                        }
                        (false, None, None, None, reasons)
                    }
                };
                results.push(obj(vec![
                    ("input", s(*input)),
                    ("file", s(&file)),
                    ("valid", b(true)),
                    ("error", null()),
                    ("name", s(&w.name)),
                    ("version", s(w.version.to_string())),
                    ("build", opt_s(w.build.as_ref().map(|x| format!("{}{}", x.number, x.rest)))),
                    ("tags", arr(w.tags.iter().map(|t| s(t.to_string())).collect())),
                    ("installable", b(inst)),
                    ("tag", opt_s(tag)),
                    ("rank", rank.map(n).unwrap_or(Json::Null)),
                    ("of", of.map(n).unwrap_or(Json::Null)),
                    ("reasons", arr(reasons.iter().map(reason_json).collect())),
                ]));
                parsed.push((i, w));
            }
        }
    }

    // pip's choice per project.
    let mut groups: Vec<(String, Vec<WheelName>)> = Vec::new();
    for (_, w) in &parsed {
        match groups.iter_mut().find(|(p, _)| *p == w.name) {
            Some((_, ws)) => ws.push(w.clone()),
            None => groups.push((w.name.clone(), vec![w.clone()])),
        }
    }
    let mut projects = Vec::new();
    let mut picks: Vec<String> = Vec::new();
    let mut nothing: Vec<String> = Vec::new();
    for (project, wheels) in &groups {
        let sel = select(wheels, &checker, pre);
        let chosen = sel.chosen.map(|i| &wheels[i]);
        let others: Vec<Json> = wheels
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != sel.chosen)
            .map(|(i, w)| {
                obj(vec![("file", s(&w.filename)), ("why", s(why_not(w, i, chosen, &checker, &sel.prerelease_skipped)))])
            })
            .collect();
        match chosen {
            Some(c) if wheels.len() > 1 => picks.push(format!("pip picks {} for {project}", c.filename)),
            Some(_) => {}
            None => nothing.push(project.clone()),
        }
        projects.push(obj(vec![
            ("project", s(project)),
            ("chosen", opt_s(chosen.map(|c| c.filename.clone()))),
            ("ranked", arr(sel.ranked.iter().map(|&i| s(&wheels[i].filename)).collect())),
            ("others", arr(others)),
        ]));
    }
    for p in &nothing {
        notes.push(format!(
            "No {p} wheel here installs: pip falls back to the source distribution if there is one (and needs a compiler for compiled code), or reports `No matching distribution found` with --only-binary :all:."
        ));
    }

    // Summary.
    let total = inputs.len();
    let mut summary = format!("{description}: ");
    if total == 1 && invalid == 0 {
        let r = &results[0];
        match (&first_refusal, get_str(r, "tag"), get(r, "rank"), get(r, "of")) {
            (Some((file, why)), ..) => summary.push_str(&format!("{file} does not install: {why}")),
            (None, Some(tag), Some(rank), Some(of)) => summary.push_str(&format!(
                "{} installs, as {tag} (#{} of {} accepted tags)",
                get_str(r, "file").unwrap_or(""),
                mcpserve::json::to_string(rank),
                mcpserve::json::to_string(of)
            )),
            _ => {}
        }
    } else {
        summary.push_str(&format!("{installable} of {} {}", plural(total, "wheel", "wheels"), if total == 1 { "installs" } else { "install" }));
        if let Some((file, why)) = &first_refusal {
            if refused == 1 {
                summary.push_str(&format!("; {file} does not: {why}"));
            } else {
                summary.push_str(&format!("; {refused} do not, the first ({file}): {why}"));
            }
        }
        if invalid > 0 {
            summary.push_str(&format!("; {} not a valid wheel file name", plural(invalid, "is", "are")));
        }
    }
    summary.push('.');
    if !picks.is_empty() {
        summary.push_str(&format!(" {}.", picks.join("; ")));
    }
    if let Some(note) = notes.first() {
        summary.push(' ');
        summary.push_str(note);
    }

    ToolResult::ok(
        summary,
        obj(vec![
            (
                "environment",
                obj(vec![
                    ("mode", s(mode)),
                    ("description", s(&description)),
                    ("python", opt_s(python)),
                    ("platforms", arr(platforms.iter().map(s).collect())),
                    ("tag_count", n(tag_count)),
                    ("top_tags", arr(top_tags)),
                    ("host_platform_fallback", b(fallback)),
                ]),
            ),
            ("installable", n(installable)),
            ("results", arr(results)),
            ("projects", arr(projects)),
            ("engine", s(ENGINE)),
            ("notes", arr(notes.into_iter().map(s).collect())),
        ]),
    )
}
