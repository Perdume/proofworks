//! `proofkit mcp`: the checks as tools of a Model Context Protocol server,
//! so a coding assistant can ask instead of guessing how a parser reads
//! something, or what git, GitHub, cron, npm, Kubernetes or Chrome do.
//!
//! The protocol is the workspace's `mcpserve` layer (standard input and
//! output, one JSON-RPC message a line). Seven of proofkit's own nine tools
//! are thin wrappers over the functions the command line uses, so a tool and
//! its command give the same answer:
//!
//! | tool | command |
//! |---|---|
//! | `check_value` | `proofkit check <kind> <value>` |
//! | `scan_files` | `proofkit scan [PATH...]` |
//! | `scan_text` | `proofkit scan --as <kind> -` |
//! | `canonical_form` | `proofkit canon <form> <text>` |
//! | `explain_rule` | `proofkit explain <rule>` |
//! | `quote_shell_words` | `proofkit sh quote -- <word>...` |
//! | `split_shell_words` | `proofkit sh split <line>` |
//!
//! Two answer another question, whether a text carries a credential, with
//! the `secretscan` engine ([`crate::secrets`]): `find_secrets` tells a
//! secret from a documentation example by the checksum or the arithmetic the
//! format itself carries, and `mask_secrets` returns the text without its
//! secrets. No result of either carries a secret that was found: a finding
//! has a masked preview, and the map that would turn numbered placeholders
//! back into values is not kept.
//!
//! After them the server registers every read-only tool of the `devfacts`
//! crate (`gitignore_check`, `codeowners_lookup`, `cron_schedule`,
//! `lockfile_diff`, `cors_check` and the rest; [`devfacts::tools::all`]), so
//! one server answers both kinds of question. A devfacts tool that reads the
//! project takes a `root` argument; when a call leaves it out, the server
//! passes its own root, so `--root` means the same directory for every tool.
//!
//! What the server can touch is small on purpose. `scan_files` checks files
//! below one directory, the root, and refuses a path that leads out of it;
//! the devfacts tools that read files do the same below their root. Settings
//! those read where git and editors keep them, outside the root too: git's
//! configuration and ignore rules, and `.editorconfig` files above the root.
//! (To walk the root as git does, the walk also reads git's ignore rules and
//! index when the root is inside a repository; nothing of those is part of a
//! result.) No tool writes a file or opens a connection; the one program a
//! tool runs is `git`, read-only, when `lockfile_diff` reads a lockfile at a
//! revision. Values from `.env`, CSV and JSON files on disk never reach a
//! result of `scan_files`: its caller cannot ask for them. devfacts tools
//! that write files (`patch_apply`) are not registered here ([`served`]);
//! `devfacts mcp` serves them.
//!
//! One call does a bounded amount of work: a value and a text have a
//! longest length ([`MAX_VALUE_CHARS`], [`MAX_CONTENT_CHARS`],
//! [`MAX_SECRET_CHARS`], [`MAX_WORDS`]), and `scan_files` stops after [`MAX_FILES`] files or
//! [`MAX_BYTES`] bytes and says that it did.

use crate::json::{self, Json};
use crate::report::{visible, Finding, Severity, Verdict};
use crate::{canon, check, scan, secrets, shell, walk};
use mcpserve::{Server, Tool, ToolResult};
use std::path::{Path, PathBuf};

/// `scan_files` checks at most this many files in one call.
pub const MAX_FILES: usize = 10_000;

/// `scan_files` reads at most this many bytes in one call.
pub const MAX_BYTES: u64 = 64 << 20;

/// The longest `value` of `check_value`, `text` of `canonical_form` and
/// `line` of `split_shell_words`, and the most `quote_shell_words` quotes in
/// one call (its words together), in characters.
pub const MAX_VALUE_CHARS: usize = 100_000;

/// The most words `quote_shell_words` takes in one call.
pub const MAX_WORDS: usize = 10_000;

/// The longest `content` of `scan_text`, in characters: what `scan` reads
/// from a file it finds.
pub const MAX_CONTENT_CHARS: usize = 4 << 20;

/// The longest `text` of `find_secrets` and `mask_secrets`, in characters.
/// The engine takes longest over a text made of the first lines of private
/// keys with no line break between them: 2.4 seconds for this many
/// characters of it where this was measured, and a hundredth of that for
/// anything else that was tried.
pub const MAX_SECRET_CHARS: usize = 1 << 20;

/// How many findings `scan_files` and `find_secrets` list when the caller
/// does not say.
pub const DEFAULT_LIMIT: usize = 100;

/// What a client may add to the model's instructions: when these tools are
/// the right thing to reach for.
pub const INSTRUCTIONS: &str = "proofkit answers one question from recorded behaviour of real parsers, not from memory: do the programs that read this input read the same thing? \
Use check_value when one component validates a value and another one uses it: a URL before a fetch, a host or IP address against an allow-list, a cookie or Content-Type header behind a proxy, base64 or hex under a signature, a number at a limit, JSON passed between services, an email address that one library validates and another sends to. \
Use scan_files on a repository, and scan_text on file content you are about to write, for Dockerfile, .env, Terraform, TOML, JSON, CSV and git config files. \
A finding names a rule; explain_rule says what the rule means. canonical_form gives the spelling every reader agrees on. \
When a value goes into a line that a POSIX shell reads (sh -c, ssh host \"...\", subprocess with shell=True, a CI run step), build the line with quote_shell_words and check it with split_shell_words instead of escaping by hand. \
A clean result says that the listed readers agree. It does not say the input is valid or safe for a reader that is not listed. \
find_secrets and mask_secrets answer a second question with a computation instead of a guess: does this text carry a credential, and is it the form of a real one or a documentation example? Use find_secrets on text that is about to be committed, posted or pasted, and mask_secrets to pass a log or a config on without its credentials.";

/// The server instructions: proofkit's own ([`INSTRUCTIONS`]), the devfacts
/// tools' ([`devfacts::INSTRUCTIONS`]), and one line per tool.
pub fn instructions() -> String {
    let mut text = format!("{INSTRUCTIONS}\n\nThe devfacts tools of this server: {}", devfacts::INSTRUCTIONS);
    text.push_str("\n\nTools:");
    for tool in tools(Path::new(".")) {
        text.push_str(&format!("\n- {}: {}", tool.name, tool.title));
    }
    text
}

/// The names of proofkit's own tools, in the order of `tools/list`. The
/// devfacts tools follow them.
pub const OWN_TOOLS: [&str; 9] = ["check_value", "scan_files", "scan_text", "canonical_form", "explain_rule", "find_secrets", "mask_secrets", "quote_shell_words", "split_shell_words"];

/// Every tool of the server, in the order of `tools/list`: proofkit's own
/// ([`OWN_TOOLS`]), then the read-only devfacts tools with `root` defaulting
/// to `root`.
fn tools(root: &Path) -> Vec<Tool> {
    let mut tools = vec![check_value(), scan_files(root.to_path_buf()), scan_text(), canonical_form(), explain_rule(), find_secrets(), mask_secrets(), quote_shell_words(), split_shell_words()];
    tools.extend(devfacts::tools::all().into_iter().filter(served).map(|tool| rooted(tool, root)));
    tools
}

/// Whether this server registers a devfacts tool: only the read-only ones
/// (by their annotations, so a devfacts tool that writes, such as
/// `patch_apply`, stays out even when more are added). This server promises
/// that no tool writes a file; the writing tools are served by `devfacts mcp`.
pub fn served(tool: &Tool) -> bool {
    tool.annotations.read_only && !tool.annotations.destructive
}

/// A devfacts tool whose `root` argument, when a call leaves it out, is the
/// server's root (devfacts alone would take `$CLAUDE_PROJECT_DIR` or the
/// working directory, which `--root` is there to override). A tool without
/// a `root` argument is returned as it is.
fn rooted(mut tool: Tool, root: &Path) -> Tool {
    let takes_root = json::get(&tool.input_schema, "properties").and_then(|properties| json::get(properties, "root")).is_some();
    if !takes_root {
        return tool;
    }
    let root = root.to_string_lossy().into_owned();
    let inner = std::mem::replace(&mut tool.handler, Box::new(|_| ToolResult::error("unreachable")));
    tool.handler = Box::new(move |args| match args {
        Json::Object(pairs) if !pairs.iter().any(|(key, _)| key == "root") => {
            let mut pairs = pairs.clone();
            pairs.push(("root".to_string(), json::s(root.as_str())));
            inner(&Json::Object(pairs))
        }
        _ => inner(args),
    });
    tool
}

/// The server. `root` is the one directory `scan_files` checks files below,
/// and the default `root` of the devfacts tools; it must exist.
pub fn server(root: &Path) -> std::io::Result<Server> {
    let root = std::fs::canonicalize(root)?;
    if !root.is_dir() {
        return Err(std::io::Error::other("the root is not a directory"));
    }
    let mut server = Server::new("proofkit", crate::VERSION).title("proofkit").instructions(&instructions());
    for tool in tools(&root) {
        server = server.tool(tool);
    }
    Ok(server)
}

// ---- arguments ---------------------------------------------------------------

fn text<'a>(args: &'a Json, key: &str) -> &'a str {
    json::get(args, key).and_then(json::as_str).unwrap_or("")
}

fn flag(args: &Json, key: &str) -> bool {
    json::get(args, key).and_then(json::as_bool).unwrap_or(false)
}

fn texts(args: &Json, key: &str) -> Vec<String> {
    json::get(args, key).and_then(json::as_array).map(|items| items.iter().filter_map(json::as_str).map(str::to_string).collect()).unwrap_or_default()
}

/// `"a","b"`: names as the items of a JSON array.
fn quoted<'a>(names: impl Iterator<Item = &'a str>) -> String {
    names.map(|name| format!("\"{name}\"")).collect::<Vec<_>>().join(",")
}

fn plural(count: usize, word: &str) -> String {
    if count == 1 { format!("1 {word}") } else { format!("{count} {word}s") }
}

/// `3 high, 1 medium` for counts by severity (low, medium, high).
fn by_severity(counts: [usize; 3]) -> String {
    let parts: Vec<String> = [(2, "high"), (1, "medium"), (0, "low")].iter().filter(|(index, _)| counts[*index] > 0).map(|(index, name)| format!("{} {name}", counts[*index])).collect();
    parts.join(", ")
}

const SEVERITY_SCHEMA: &str = r#"{"type":"string","enum":["low","medium","high"]}"#;

// ---- check_value -------------------------------------------------------------

fn check_value() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{
            "kind":{{"type":"string","enum":[{kinds}],"description":"What the value is. url: an absolute URL. ip: a host string that may be an IP address. domain: a host name with non-ASCII or unusual characters. query: a query string, without the '?'. cookie: the value of a Cookie request header. content-type: the value of a Content-Type header. data-url: a data: URL. base64, hex, percent: encoded text. int, float: a number as text. json: a JSON document. image: a container image reference. version: a version string. email: one email address, as a sign-up form or a mail header gives it."}},
            "value":{{"type":"string","maxLength":{MAX_VALUE_CHARS},"description":"The value exactly as the program receives it: no quotes around it, no shell escaping."}}
        }},"required":["kind","value"],"additionalProperties":false}}"#,
        kinds = quoted(check::KINDS.iter().map(|kind| kind.name)),
    );
    let output = format!(
        r#"{{"type":"object","properties":{{
            "kind":{{"type":"string"}},
            "ok":{{"type":"boolean","description":"false when readers disagree, the input is rejected or was not checked, or a finding is medium or high"}},
            "verdict":{{"type":"string","enum":["consistent","divergent","rejected","not-checked"]}},
            "summary":{{"type":"string"}},
            "findings":{{"type":"array","description":"most severe first; at most {per_rule} of one rule and severity","items":{{"type":"object","properties":{{"rule":{{"type":"string"}},"severity":{SEVERITY_SCHEMA},"message":{{"type":"string"}},"detail":{{"type":"string","description":"what the rule means and what to do"}}}},"required":["rule","severity","message"]}}}},
            "not_listed":{counted},
            "readings":{{"type":"array","description":"what each reader makes of the value, when the check models readers one by one","items":{{"type":"object","properties":{{"reader":{{"type":"string"}},"result":{{"type":"string"}}}},"required":["reader","result"]}}}},
            "canonical":{{"type":["string","null"],"description":"a spelling every reader agrees on, when there is one"}}
        }},"required":["kind","ok","verdict","summary","findings","readings","canonical"]}}"#,
        per_rule = crate::report::PER_RULE,
        counted = counted_schema(),
    );
    Tool::new(
        "check_value",
        "Check how parsers read a value",
        "How real parsers read one value, and whether they disagree. Call this instead of reasoning from memory when code validates a value with one parser and uses it with another: an allow-list for URLs or hosts (SSRF, open redirect), a signature or token check over base64 or hex, a numeric limit, cookies or a Content-Type header behind a proxy, JSON passed between services, an image reference or a version compared across tools, an email address that one library validates and another sends to. \
         Returns what each reader reads, findings with rule ids and what they mean, and the spelling every reader agrees on when there is one. \
         verdict: consistent (the readers agree), divergent (they read different things, or some accept what others reject), rejected (not valid input of this kind), not-checked (the readers may accept it and it is beyond what the engine reads, such as an email address longer than 1,024 bytes: nothing was compared, so do not treat it as safe).",
        &input,
        |args| {
            let (kind, value) = (text(args, "kind"), text(args, "value"));
            let report = match check::check(kind, value.as_bytes()) {
                Ok(report) => report,
                Err(message) => return ToolResult::error(message),
            };
            let ok = !report.fails(Severity::Medium);
            let mut summary = format!("{}: {}", report.verdict.label(), report.summary);
            if !report.findings.is_empty() {
                // Each rule and severity once, with how many findings it has in all.
                let mut groups: Vec<(&str, Severity, usize)> = Vec::new();
                for f in &report.findings {
                    match groups.iter_mut().find(|(rule, severity, _)| *rule == f.rule && *severity == f.severity) {
                        Some(group) => group.2 += 1,
                        None => groups.push((&f.rule, f.severity, 1)),
                    }
                }
                for (rule, severity, count) in &report.omitted {
                    if let Some(group) = groups.iter_mut().find(|(r, s, _)| r == rule && s == severity) {
                        group.2 += count;
                    }
                }
                let listed: Vec<String> = groups
                    .iter()
                    .take(6)
                    .map(|(rule, severity, count)| match count {
                        1 => format!("{rule} ({})", severity.as_str()),
                        _ => format!("{rule} ({}, {} findings)", severity.as_str(), scan::thousands(*count)),
                    })
                    .collect();
                let more = if groups.len() > listed.len() { ", ..." } else { "" };
                summary.push_str(&format!(" Findings: {}{more}.", listed.join(", ")));
            }
            let unlisted: usize = report.omitted.iter().map(|(_, _, count)| count).sum();
            if unlisted > 0 {
                summary.push_str(&format!(" {} of them are counted in not_listed, not listed.", scan::thousands(unlisted)));
            }
            if let (Some(canonical), true) = (&report.canonical, report.verdict != Verdict::Rejected) {
                let shown = if canonical.is_empty() { "(empty)".to_string() } else { visible(canonical, 200) };
                summary.push_str(&format!(" Canonical form: {shown}"));
            }
            let mut pairs = vec![("kind".to_string(), json::s(kind)), ("ok".to_string(), Json::Bool(ok))];
            if let Json::Object(rest) = report.to_json() {
                // What the command line calls omitted is not_listed in every tool here.
                pairs.extend(rest.into_iter().filter(|(key, _)| key != "kind" && key != "input").map(|(key, value)| (if key == "omitted" { "not_listed".to_string() } else { key }, value)));
            }
            ToolResult::ok(summary, Json::Object(pairs))
        },
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

// ---- scan_files, scan_text ---------------------------------------------------

const SEVERITIES: &str = "Severity: high = readers accept the file and read different things from it; medium = some readers reject what others accept, or the file could not be compared (a rule that ends in not-checked); low = a note, nothing reads the file two ways.";

fn finding_json(found: &Finding) -> Json {
    let mut pairs = Vec::new();
    if let Some(line) = found.line {
        pairs.push(("line", json::n(line)));
    }
    pairs.extend([("severity", json::s(found.severity.as_str())), ("rule", json::s(found.rule.as_str())), ("message", json::s(found.message.as_str()))]);
    json::obj(pairs)
}

fn finding_schema() -> String {
    format!(r#"{{"type":"object","properties":{{"line":{{"type":"integer"}},"severity":{SEVERITY_SCHEMA},"rule":{{"type":"string"}},"message":{{"type":"string"}}}},"required":["severity","rule","message"]}}"#)
}

fn counted_schema() -> String {
    format!(r#"{{"type":"array","items":{{"type":"object","properties":{{"rule":{{"type":"string"}},"severity":{SEVERITY_SCHEMA},"count":{{"type":"integer"}}}},"required":["rule","severity","count"]}}}}"#)
}

fn counted(groups: &[(String, Severity, usize)]) -> Json {
    json::arr(groups.iter().map(|(rule, severity, count)| json::obj(vec![("rule", json::s(rule.as_str())), ("severity", json::s(severity.as_str())), ("count", json::n(*count))])).collect())
}

/// `path` as a path below `root`, with `/` between its parts (`.` for the
/// root itself). `Err` is what to tell the caller.
fn below(root: &Path, path: &str) -> Result<String, String> {
    let shown = visible(path, 200);
    if path.is_empty() || path.contains('\0') {
        return Err("a path is empty; pass \".\" for the whole root".to_string());
    }
    let joined = if Path::new(path).is_absolute() { PathBuf::from(path) } else { root.join(path) };
    let canonical = std::fs::canonicalize(&joined).map_err(|error| format!("{shown}: {error} (paths are relative to the root, {})", visible(&root.to_string_lossy(), 300)))?;
    let inside = canonical.strip_prefix(root).map_err(|_| format!("{shown} is outside the root, {}; this server reads only below the directory it was started for ('proofkit mcp --root DIR' sets it)", visible(&root.to_string_lossy(), 300)))?;
    let parts: Vec<String> = inside.components().map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    Ok(if parts.is_empty() { ".".to_string() } else { parts.join("/") })
}

/// A rule id of `scan`, or the start of one and `*`.
fn rule_pattern(pattern: &str) -> bool {
    let of_a_kind = pattern.split_once('/').is_some_and(|(kind, _)| scan::find(kind).is_some());
    of_a_kind && (pattern.ends_with('*') || scan::explain(pattern).is_some())
}

fn scan_files(root: PathBuf) -> Tool {
    let kinds = quoted(scan::FILE_KINDS.iter().map(|kind| kind.name));
    let input = format!(
        r#"{{"type":"object","properties":{{
            "paths":{{"type":"array","items":{{"type":"string"}},"maxItems":100,"description":"Files and directories, relative to the root. Default: the whole root. A file that is named is checked even when git ignores it."}},
            "only":{{"type":"array","items":{{"type":"string","enum":[{kinds}]}},"description":"Check only these file kinds."}},
            "exclude":{{"type":"array","items":{{"type":"string"}},"maxItems":100,"description":"Leave out what these patterns match. The syntax is .gitignore's, anchored at each directory in paths."}},
            "disable":{{"type":"array","items":{{"type":"string"}},"maxItems":100,"description":"Leave out the findings of these rules: a rule id, or kind/* for every rule of a kind (csv/*)."}},
            "notes":{{"type":"boolean","description":"Also list low-severity notes. Default false."}},
            "limit":{{"type":"integer","minimum":1,"maximum":1000,"description":"List at most this many findings, the most severe first. Default {DEFAULT_LIMIT}. The counts always cover every finding."}}
        }},"additionalProperties":false}}"#
    );
    let output = format!(
        r#"{{"type":"object","properties":{{
            "ok":{{"type":"boolean","description":"true when the run is complete and no finding is medium or high"}},
            "complete":{{"type":"boolean","description":"false when files that should have been checked were not: see not_checked and errors"}},
            "checked":{{"type":"integer","description":"files read and checked"}},
            "counts":{{"type":"object","description":"every finding by severity, listed or not","properties":{{"high":{{"type":"integer"}},"medium":{{"type":"integer"}},"low":{{"type":"integer"}}}},"required":["high","medium","low"]}},
            "files":{{"type":"array","description":"the files with listed findings","items":{{"type":"object","properties":{{"path":{{"type":"string"}},"kind":{{"type":"string"}},"findings":{{"type":"array","items":{finding}}}}},"required":["path","kind","findings"]}}}},
            "not_listed":{counted},
            "skipped":{{"type":"array","description":"files left alone because of their size","items":{{"type":"object","properties":{{"path":{{"type":"string"}},"kind":{{"type":"string"}},"why":{{"type":"string"}}}},"required":["path","kind","why"]}}}},
            "unrecognized":{{"type":"array","description":"files named in paths whose name is no file kind of scan","items":{{"type":"string"}}}},
            "not_checked":{{"type":"integer","description":"files not reached before the limit of one call"}},
            "errors":{{"type":"array","items":{{"type":"object","properties":{{"path":{{"type":"string"}},"error":{{"type":"string"}}}},"required":["path","error"]}}}},
            "warnings":{{"type":"array","items":{{"type":"string"}}}}
        }},"required":["ok","complete","checked","counts","files"]}}"#,
        finding = finding_schema(),
        counted = counted_schema(),
    );
    let description = format!(
        "Check files of the project for content that the programs reading them read differently: Dockerfile (docker build against Dockerfile scanners), .env (six loaders), Terraform (terraform against the parsers of IaC scanners), TOML, JSON, CSV and git config (.gitmodules, .gitconfig). \
         Call it before committing a change to such a file, when reviewing a repository or a pull request, or when a setting behaves differently in two tools. \
         A directory is walked as git sees it: committed files, plus files that .gitignore does not leave out. \
         Returns findings with path, line, rule and severity. {SEVERITIES} \
         Values from .env, CSV and JSON files are never part of a finding. Paths are relative to the root the server was started for; a path outside it is refused."
    );
    Tool::new("scan_files", "Scan project files", &description, &input, move |args| scan_files_call(&root, args)).output_schema(&output).read_only().idempotent()
}

fn scan_files_call(root: &Path, args: &Json) -> ToolResult {
    let mut paths = texts(args, "paths");
    if paths.is_empty() {
        paths.push(".".to_string());
    }
    let mut roots: Vec<String> = Vec::new();
    for path in &paths {
        match below(root, path) {
            Ok(inside) => roots.push(inside),
            Err(message) => return ToolResult::error(message),
        }
    }
    let disable = texts(args, "disable");
    if let Some(pattern) = disable.iter().find(|pattern| !rule_pattern(pattern)) {
        return ToolResult::error(format!("disable: '{}' is not a rule of scan_files; pass a rule id from a finding, or kind/* (csv/*) for every rule of a kind", visible(pattern, 100)));
    }
    let only = texts(args, "only");
    let exclude = texts(args, "exclude");
    let least = if flag(args, "notes") { Severity::Low } else { Severity::Medium };
    let limit = json::get(args, "limit").and_then(|limit| match limit {
        Json::Number(number) => Some(*number as usize),
        _ => None,
    });
    let limit = limit.unwrap_or(DEFAULT_LIMIT);

    let named: Vec<&str> = roots.iter().map(String::as_str).collect();
    let found = walk::collect(&named, walk::Options { honor_ignore: true, exclude: &exclude, base: Some(root) });
    let mut errors: Vec<(String, String)> = found.errors.iter().map(|(path, error)| (path.clone(), error.to_string())).collect();
    let mut reports: Vec<scan::FileReport> = Vec::new();
    let mut skipped: Vec<scan::Skipped> = Vec::new();
    let mut unrecognized: Vec<String> = Vec::new();
    let (mut bytes, mut not_checked) = (0u64, 0usize);
    for file in &found.files {
        let Some(kind) = scan::detect(&file.shown) else {
            if file.named {
                unrecognized.push(file.shown.clone());
            }
            continue;
        };
        if !only.is_empty() && !only.iter().any(|name| name == kind.name) {
            continue;
        }
        if reports.len() >= MAX_FILES || bytes > MAX_BYTES {
            not_checked += 1;
            continue;
        }
        // No way around the limits here: a file over them is said so.
        match scan::read(&file.path, &file.shown, file.size, kind, Some(""), false) {
            Err(error) => errors.push((file.shown.clone(), error.to_string())),
            Ok(scan::Outcome::Skipped(file)) => skipped.push(file),
            Ok(scan::Outcome::Checked(mut report)) => {
                bytes += file.size.min(scan::MAX_BYTES);
                report.disable(&disable);
                reports.push(report);
            }
        }
    }

    // Every finding counts; the most severe are listed, in file order.
    let mut counts = [0usize; 3];
    let mut order: Vec<(Severity, usize, usize)> = Vec::new();
    for (file, report) in reports.iter().enumerate() {
        for (index, found) in report.findings.iter().enumerate() {
            counts[found.severity as usize] += 1;
            if found.severity >= least {
                order.push((found.severity, file, index));
            }
        }
        for (_, severity, count) in &report.omitted {
            counts[*severity as usize] += count;
        }
    }
    order.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let cut: Vec<(Severity, usize, usize)> = order.split_off(order.len().min(limit));
    order.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)));
    let mut files: Vec<Json> = Vec::new();
    let mut listed = order.iter().peekable();
    while let Some(&&(_, file, _)) = listed.peek() {
        let mut findings = Vec::new();
        while let Some(&&(_, _, index)) = listed.peek().filter(|next| next.1 == file) {
            findings.push(finding_json(&reports[file].findings[index]));
            listed.next();
        }
        files.push(json::obj(vec![("path", json::s(reports[file].path.as_str())), ("kind", json::s(reports[file].kind)), ("findings", json::arr(findings))]));
    }
    // What the list leaves out at this level: beyond the limit, and beyond a
    // hundred of one rule in one file.
    let mut not_listed: Vec<(String, Severity, usize)> = Vec::new();
    let mut leave_out = |rule: &str, severity: Severity, count: usize| match not_listed.iter_mut().find(|(r, s, _)| r == rule && *s == severity) {
        Some(group) => group.2 += count,
        None => not_listed.push((rule.to_string(), severity, count)),
    };
    for (severity, file, index) in &cut {
        leave_out(&reports[*file].findings[*index].rule, *severity, 1);
    }
    for report in &reports {
        for (rule, severity, count) in report.omitted.iter().filter(|(_, severity, _)| *severity >= least) {
            leave_out(rule, *severity, *count);
        }
    }
    not_listed.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));

    // A data file that is left alone for its size is listed and does not
    // fail the run, as on the command line.
    let complete = not_checked == 0 && errors.is_empty();
    let ok = complete && counts[Severity::Medium as usize] == 0 && counts[Severity::High as usize] == 0;
    let failing = counts[Severity::Medium as usize] + counts[Severity::High as usize];
    let mut summary = if reports.is_empty() && skipped.is_empty() && unrecognized.is_empty() && errors.is_empty() {
        "No files to check: scan_files reads Dockerfile, .env, *.tf, *.toml, *.json, *.csv and git config files.".to_string()
    } else if failing == 0 {
        format!("{} checked: no findings.", plural(reports.len(), "file"))
    } else {
        let with = reports.iter().filter(|report| report.findings.iter().any(|f| f.severity >= Severity::Medium)).count();
        format!("{} in {} of {} checked: {}.", plural(failing, "finding"), with, plural(reports.len(), "file"), by_severity([0, counts[1], counts[2]]))
    };
    if counts[0] > 0 {
        summary.push_str(&format!(" {}{}.", plural(counts[0], "note"), if least == Severity::Low { "" } else { " not listed (notes: true lists them)" }));
    }
    let unlisted: usize = not_listed.iter().map(|(_, _, count)| count).sum();
    if unlisted > 0 {
        summary.push_str(&format!(" {} not listed (see not_listed; narrow paths or only, or raise limit).", plural(unlisted, "finding")));
    }
    if not_checked > 0 {
        summary.push_str(&format!(" INCOMPLETE: {} not reached, one call checks at most {MAX_FILES} files or {} MiB; narrow paths or only.", plural(not_checked, "file"), MAX_BYTES >> 20));
    }
    if !skipped.is_empty() {
        summary.push_str(&format!(" {} left alone (see skipped).", plural(skipped.len(), "file")));
    }
    if !unrecognized.is_empty() {
        summary.push_str(&format!(" {} of no known kind (see unrecognized; scan_text reads text as a kind you name).", plural(unrecognized.len(), "file")));
    }
    if !errors.is_empty() {
        summary.push_str(&format!(" {} not read (see errors).", plural(errors.len(), "path")));
    }

    let mut pairs = vec![
        ("ok", Json::Bool(ok)),
        ("complete", Json::Bool(complete)),
        ("checked", json::n(reports.len())),
        ("counts", json::obj(vec![("high", json::n(counts[2])), ("medium", json::n(counts[1])), ("low", json::n(counts[0]))])),
        ("files", json::arr(files)),
    ];
    if !not_listed.is_empty() {
        pairs.push(("not_listed", counted(&not_listed)));
    }
    if !skipped.is_empty() {
        let items = skipped.iter().map(|file| json::obj(vec![("path", json::s(file.path.as_str())), ("kind", json::s(file.kind)), ("why", json::s(file.why.as_str()))]));
        pairs.push(("skipped", json::arr(items.collect())));
    }
    if !unrecognized.is_empty() {
        pairs.push(("unrecognized", json::arr(unrecognized.iter().map(|path| json::s(path.as_str())).collect())));
    }
    if not_checked > 0 {
        pairs.push(("not_checked", json::n(not_checked)));
    }
    if !errors.is_empty() {
        let items = errors.iter().map(|(path, error)| json::obj(vec![("path", json::s(visible(path, 300))), ("error", json::s(visible(error, 300)))]));
        pairs.push(("errors", json::arr(items.collect())));
    }
    if !found.warnings.is_empty() {
        pairs.push(("warnings", json::arr(found.warnings.iter().map(|warning| json::s(visible(warning, 400))).collect())));
    }
    ToolResult::ok(summary, json::obj(pairs))
}

fn scan_text() -> Tool {
    let kinds = quoted(scan::FILE_KINDS.iter().map(|kind| kind.name));
    let input = format!(
        r#"{{"type":"object","properties":{{
            "kind":{{"type":"string","enum":[{kinds}],"description":"How to read the text. dockerfile: a Dockerfile or Containerfile. env: a .env file. terraform: Terraform or other HCL (.tf, .tfvars, .hcl). toml, json, csv: that format. gitconfig: a git config file (.gitmodules, .gitconfig)."}},
            "content":{{"type":"string","maxLength":{MAX_CONTENT_CHARS},"description":"The whole text of the file, with its line breaks as they are."}},
            "show_values":{{"type":"boolean","description":"Let findings quote values from the text (a .env value, a CSV cell) where they otherwise give lengths. Default false."}}
        }},"required":["kind","content"],"additionalProperties":false}}"#
    );
    let output = format!(
        r#"{{"type":"object","properties":{{
            "kind":{{"type":"string"}},
            "ok":{{"type":"boolean","description":"false when a finding is medium or high"}},
            "counts":{{"type":"object","properties":{{"high":{{"type":"integer"}},"medium":{{"type":"integer"}},"low":{{"type":"integer"}}}},"required":["high","medium","low"]}},
            "findings":{{"type":"array","description":"in the order of the lines; at most a hundred of one rule","items":{finding}}},
            "not_listed":{counted}
        }},"required":["kind","ok","counts","findings"]}}"#,
        finding = finding_schema(),
        counted = counted_schema(),
    );
    let description = format!(
        "Check the text of one file without reading the disk: content you are about to write or have just changed, a file from a diff, a file on another system. The same checks as scan_files: lines that the programs reading the file read differently, with line, rule and severity. \
         {SEVERITIES} Low-severity notes are included."
    );
    Tool::new("scan_text", "Check the text of a file", &description, &input, |args| {
        let Some(kind) = scan::find(text(args, "kind")) else {
            return ToolResult::error("kind: not a file kind");
        };
        let content = text(args, "content").as_bytes();
        if let Some(why) = kind.too_much(content) {
            return ToolResult::error(format!("not checked: the text has {why}, and one call compares the tables of eight readers; check a part of it"));
        }
        let report = scan::FileReport::new("text", kind, content, flag(args, "show_values"));
        let mut counts = [0usize; 3];
        for found in &report.findings {
            counts[found.severity as usize] += 1;
        }
        for (_, severity, count) in &report.omitted {
            counts[*severity as usize] += count;
        }
        let total: usize = counts.iter().sum();
        let summary = if total == 0 {
            format!("No findings: the readers of a {} file read this text alike ({}).", kind.name, kind.readers)
        } else {
            format!("{}: {}.", plural(total, "finding"), by_severity(counts))
        };
        let mut pairs = vec![
            ("kind", json::s(kind.name)),
            ("ok", Json::Bool(!report.fails(Severity::Medium))),
            ("counts", json::obj(vec![("high", json::n(counts[2])), ("medium", json::n(counts[1])), ("low", json::n(counts[0]))])),
            ("findings", json::arr(report.findings.iter().map(finding_json).collect())),
        ];
        if !report.omitted.is_empty() {
            pairs.push(("not_listed", counted(&report.omitted)));
        }
        ToolResult::ok(summary, json::obj(pairs))
    })
    .output_schema(&output)
    .read_only()
    .idempotent()
}

// ---- canonical_form, explain_rule ----------------------------------------------

fn canonical_form() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{
            "form":{{"type":"string","enum":[{forms}],"description":"json: RFC 8785 JSON Canonicalization Scheme. url: WHATWG serialization, as a browser's location.href. ip: RFC 5952 text for IPv6, strict dotted quad for IPv4. cidr: address/prefix with the address in canonical text. image: a container image reference as distribution resolves it. email: RFC 5321 preferred form with the domain in lowercase, for an address that twelve mail libraries read as one mailbox (refused, with the reason, where they part ways or one of them could not be compared: email-validator, for a domain with an xn-- label)."}},
            "text":{{"type":"string","maxLength":{MAX_VALUE_CHARS},"description":"The value to rewrite."}}
        }},"required":["form","text"],"additionalProperties":false}}"#,
        forms = quoted(canon::FORMS.iter().map(|form| form.name)),
    );
    Tool::new(
        "canonical_form",
        "Canonical spelling of a value",
        "The one spelling of a value that every reader agrees on. Use it before comparing, signing, hashing, caching or de-duplicating values that can be written in more than one way (two URLs, two IP addresses, two JSON documents, two image references, two email addresses), instead of normalising by hand. Fails with the reason when the text has no canonical form.",
        &input,
        |args| {
            let (form, value) = (text(args, "form"), text(args, "text"));
            match canon::canonicalize(form, value) {
                Ok(canonical) => {
                    let summary = if canonical == value { format!("Already canonical: {}", visible(&canonical, 300)) } else { format!("Canonical {form}: {}", visible(&canonical, 300)) };
                    ToolResult::ok(summary, json::obj(vec![("form", json::s(form)), ("canonical", json::s(canonical.as_str())), ("changed", Json::Bool(canonical != value))]))
                }
                Err(message) => ToolResult::error(format!("{form}: no canonical form: {message}")),
            }
        },
    )
    .output_schema(r#"{"type":"object","properties":{"form":{"type":"string"},"canonical":{"type":"string"},"changed":{"type":"boolean","description":"false when the text was already canonical"}},"required":["form","canonical","changed"]}"#)
    .read_only()
    .idempotent()
}

fn explain_rule() -> Tool {
    let output = format!(
        r#"{{"type":"object","properties":{{"rules":{{"type":"array","items":{{"type":"object","properties":{{"rule":{{"type":"string"}},"severity":{SEVERITY_SCHEMA},"title":{{"type":"string"}},"detail":{{"type":"string"}}}},"required":["rule","title","detail"]}}}}}},"required":["rules"]}}"#
    );
    Tool::new(
        "explain_rule",
        "Explain a rule",
        "What a rule id from a finding means: who reads the input how, and why that matters. Pass the id (url/host-mismatch, env/unquoted-hash), or kind/* to list every rule of a kind (cookie/*, dockerfile/*). A file rule has no severity of its own: it has the severity of the finding it is reported with.",
        r#"{"type":"object","properties":{"rule":{"type":"string","maxLength":200,"description":"A rule id, or kind/* for every rule of a kind."}},"required":["rule"],"additionalProperties":false}"#,
        |args| {
            let id = text(args, "rule");
            let rules: Vec<scan::Explanation> = match id.strip_suffix("/*") {
                Some(kind) => scan::all_rules().into_iter().filter(|rule| rule.id.split('/').next() == Some(kind)).collect(),
                None => scan::explain(id).into_iter().collect(),
            };
            if rules.is_empty() {
                let kind = id.split('/').next().unwrap_or("");
                let nearby: Vec<String> = scan::all_rules().into_iter().filter(|rule| rule.id.split('/').next() == Some(kind)).map(|rule| rule.id).collect();
                let hint = if nearby.is_empty() {
                    let mut kinds: Vec<&str> = check::KINDS.iter().map(|kind| kind.name).chain(scan::FILE_KINDS.iter().map(|kind| kind.name)).collect();
                    kinds.sort_unstable();
                    kinds.dedup();
                    format!("a rule id is kind/name, and the kinds are {}; kind/* lists the rules of one", kinds.join(", "))
                } else {
                    format!("the rules of {kind}: {}", nearby.join(", "))
                };
                return ToolResult::error(format!("no rule '{}' ({hint})", visible(id, 100)));
            }
            let summary = match rules.as_slice() {
                [rule] => format!("{}: {}", rule.id, rule.title),
                _ => format!("{} of {}.", plural(rules.len(), "rule"), id.trim_end_matches("/*")),
            };
            ToolResult::ok(summary, json::obj(vec![("rules", json::arr(rules.iter().map(scan::Explanation::to_json).collect()))]))
        },
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

// ---- find_secrets, mask_secrets ------------------------------------------------

const VERDICTS: &str = "verdict: valid = a checksum or the key's own arithmetic holds, the form of a real secret; unverifiable = the form of a secret with nothing in it to verify offline, to be treated as real; invalid = a placeholder, a documented example or a value whose checksum or structure is broken, not a secret.";

const VERDICT_SCHEMA: &str = r#"{"type":"string","enum":["valid","unverifiable","invalid"]}"#;

fn secret_kinds() -> String {
    quoted(secretscan::Kind::ALL.iter().map(|kind| kind.id()))
}

fn only_schema() -> String {
    format!(r#"{{"type":"array","items":{{"type":"string","enum":[{}]}},"description":"Look only for these kinds. Default: every kind."}}"#, secret_kinds())
}

/// A finding as a tool shows it: place, kind, verdict and a masked preview.
/// `shown` is what stands in its place after masking.
fn secret_json(found: &secrets::Found, shown: Option<&str>) -> Json {
    let mut pairs = vec![
        ("line", json::n(found.line)),
        ("column", json::n(found.column)),
        ("start", json::n(found.start)),
        ("end", json::n(found.end)),
        ("kind", json::s(found.kind.id())),
        ("label", json::s(found.label())),
        ("verdict", json::s(found.verdict.id())),
        ("code", json::s(found.code)),
        ("why", json::s(found.why())),
    ];
    pairs.push(match shown {
        Some(shown) => ("as", json::s(shown)),
        None => ("preview", json::s(found.preview.as_str())),
    });
    json::obj(pairs)
}

/// The schema of [`secret_json`], with `last` as its last member.
fn secret_schema(last: &str) -> String {
    format!(
        r#"{{"type":"object","properties":{{
            "line":{{"type":"integer","description":"line of its first character, from 1"}},
            "column":{{"type":"integer","description":"character of that line, from 1"}},
            "start":{{"type":"integer","description":"offset of its first byte in the text as UTF-8"}},
            "end":{{"type":"integer","description":"offset after its last byte"}},
            "kind":{{"type":"string","enum":[{kinds}]}},
            "label":{{"type":"string"}},
            "verdict":{VERDICT_SCHEMA},
            "code":{{"type":"string","description":"the check behind the verdict: crc32, rsa-math, placeholder, format, ..."}},
            "why":{{"type":"string"}},
            {last}
        }},"required":["line","column","start","end","kind","label","verdict","code","why"]}}"#,
        kinds = secret_kinds(),
    )
}

/// Counts by verdict: valid, unverifiable, invalid.
fn by_verdict<'a>(found: impl Iterator<Item = &'a secrets::Found>) -> [usize; 3] {
    let mut counts = [0usize; 3];
    for one in found {
        counts[verdict_rank(one.verdict)] += 1;
    }
    counts
}

fn verdict_rank(verdict: secretscan::Verdict) -> usize {
    match verdict {
        secretscan::Verdict::Valid => 0,
        secretscan::Verdict::Unverifiable => 1,
        secretscan::Verdict::Invalid => 2,
    }
}

fn verdict_counts(counts: [usize; 3]) -> Json {
    json::obj(vec![("valid", json::n(counts[0])), ("unverifiable", json::n(counts[1])), ("invalid", json::n(counts[2]))])
}

const VERDICT_COUNTS_SCHEMA: &str = r#"{"type":"object","properties":{"valid":{"type":"integer"},"unverifiable":{"type":"integer"},"invalid":{"type":"integer"}},"required":["valid","unverifiable","invalid"]}"#;

/// `1 valid, 2 unverifiable` for the counts that are not zero.
fn verdicts_in_words(counts: [usize; 3]) -> String {
    let parts: Vec<String> = ["valid", "unverifiable", "invalid"].iter().zip(counts).filter(|(_, count)| *count > 0).map(|(name, count)| format!("{count} {name}")).collect();
    parts.join(", ")
}

/// What was looked for, for a result that found none of it.
fn looked_for(only: &[String]) -> String {
    if only.is_empty() {
        format!("none of the {} kinds this tool knows is in the text (provider tokens and keys, private keys, JWTs, passwords in URLs, assignments and headers)", secretscan::Kind::ALL.len())
    } else {
        format!("none of the kinds asked for is in the text ({})", only.join(", "))
    }
}

const NOT_EVERY_FORM: &str = "A secret in a form that is not among them is not found.";

/// What to add to a result when the caller narrowed the kinds: the rest of
/// the text was not looked at for the others.
fn only_looked_for(only: &[String]) -> String {
    format!(" Looked only for: {}.", only.join(", "))
}

/// Findings beyond a list's limit, counted by kind and verdict.
fn secrets_not_listed<'a>(cut: impl Iterator<Item = &'a secrets::Found>) -> Json {
    let mut groups: Vec<(&secrets::Found, usize)> = Vec::new();
    for one in cut {
        match groups.iter_mut().find(|(group, _)| group.kind == one.kind && group.verdict == one.verdict) {
            Some(group) => group.1 += 1,
            None => groups.push((one, 1)),
        }
    }
    groups.sort_by(|a, b| verdict_rank(a.0.verdict).cmp(&verdict_rank(b.0.verdict)).then(b.1.cmp(&a.1)).then(a.0.kind.id().cmp(b.0.kind.id())));
    json::arr(groups.iter().map(|(group, count)| json::obj(vec![("kind", json::s(group.kind.id())), ("verdict", json::s(group.verdict.id())), ("count", json::n(*count))])).collect())
}

fn secrets_not_listed_schema() -> String {
    format!(r#"{{"type":"array","description":"findings beyond the limit","items":{{"type":"object","properties":{{"kind":{{"type":"string"}},"verdict":{VERDICT_SCHEMA},"count":{{"type":"integer"}}}},"required":["kind","verdict","count"]}}}}"#)
}

fn find_secrets() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{
            "text":{{"type":"string","maxLength":{MAX_SECRET_CHARS},"description":"The text to search, as it is: a file, a log, an error message, a diff, a command line."}},
            "only":{only},
            "limit":{{"type":"integer","minimum":1,"maximum":1000,"description":"List at most this many findings, secrets before examples. Default {DEFAULT_LIMIT}. The counts always cover every finding."}}
        }},"required":["text"],"additionalProperties":false}}"#,
        only = only_schema(),
    );
    let output = format!(
        r#"{{"type":"object","properties":{{
            "ok":{{"type":"boolean","description":"true when no finding is valid or unverifiable: nothing found here needs to be hidden"}},
            "counts":{counts},
            "findings":{{"type":"array","description":"in the order of the text; never the secret itself","items":{finding}}},
            "not_listed":{not_listed}
        }},"required":["ok","counts","findings"]}}"#,
        counts = VERDICT_COUNTS_SCHEMA,
        finding = secret_schema(r#""preview":{"type":"string","description":"the value masked: the public prefix and the last four characters of a long token, the header of a JWT, the BEGIN and END lines of a key, nothing of a password"}"#),
        not_listed = secrets_not_listed_schema(),
    );
    let description = format!(
        "Find API keys, tokens, private keys and passwords in a text, and tell the form of a real secret from a documentation example by the check the format itself carries: the CRC-32 in GitHub and npm tokens, the Bech32 checksum of age keys, the CRC-24 of PGP blocks, the arithmetic of RSA and DSA keys, the structure of JWTs and PyPI tokens. \
         Call it on text that is about to be committed, posted or pasted (a file, a log, an error message, a config example), and instead of judging by eye whether a token is real. \
         {VERDICTS} \
         A finding gives the place, the kind and a masked preview, never the secret. Nothing is sent anywhere, so no verdict says whether a secret is still in use. \
         A clean result covers the kinds listed in `only` and no other form of secret."
    );
    Tool::new("find_secrets", "Find secrets in a text", &description, &input, |args| {
        let only = texts(args, "only");
        let found = secrets::find(text(args, "text"), secrets::kinds(&only));
        let counts = by_verdict(found.iter());
        let secret = counts[0] + counts[1];
        // Secrets before examples when the list is cut; the list itself in the order of the text.
        let mut order: Vec<usize> = (0..found.len()).collect();
        order.sort_by_key(|index| (verdict_rank(found[*index].verdict), *index));
        let mut cut = order.split_off(order.len().min(limit_of(args)));
        order.sort_unstable();
        cut.sort_unstable();
        let places = |least: usize, most: usize| {
            let named: Vec<String> = found.iter().filter(|one| (least..=most).contains(&verdict_rank(one.verdict))).take(4).map(|one| format!("{} at {}:{}", one.kind.id(), one.line, one.column)).collect();
            let more = if (least..=most).map(|rank| counts[rank]).sum::<usize>() > named.len() { ", ..." } else { "" };
            format!("{}{more}", named.join(", "))
        };
        let mut summary = match (secret, counts[2]) {
            (0, 0) => format!("No secret found: {}. {NOT_EVERY_FORM}", looked_for(&only)),
            (0, 1) => format!("No secret found: the one value of a secret's form in the text is an example or a placeholder ({}; verdict invalid).", places(2, 2)),
            (0, invalid) => format!("No secret found: the {invalid} values of a secret's form in the text are examples or placeholders ({}; verdict invalid).", places(2, 2)),
            (_, invalid) => {
                let also = match invalid {
                    0 => String::new(),
                    1 => " Also 1 example or placeholder (invalid), which is not a secret.".to_string(),
                    _ => format!(" Also {invalid} examples or placeholders (invalid), which are not secrets."),
                };
                format!("{}: {} ({}).{also}", plural(secret, "secret"), verdicts_in_words([counts[0], counts[1], 0]), places(0, 1))
            }
        };
        if !only.is_empty() && secret + counts[2] > 0 {
            summary.push_str(&only_looked_for(&only));
        }
        let mut pairs = vec![("ok", Json::Bool(secret == 0)), ("counts", verdict_counts(counts)), ("findings", json::arr(order.iter().map(|index| secret_json(&found[*index], None)).collect()))];
        if !cut.is_empty() {
            pairs.push(("not_listed", secrets_not_listed(cut.iter().map(|index| &found[*index]))));
        }
        ToolResult::ok(summary, json::obj(pairs))
    })
    .output_schema(&output)
    .read_only()
    .idempotent()
}

fn mask_secrets() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{
            "text":{{"type":"string","maxLength":{MAX_SECRET_CHARS},"description":"The text to mask, as it is."}},
            "mode":{{"type":"string","enum":["partial","full","token"],"description":"What stands in a secret's place. partial (default): the public prefix and the last four characters of a long token, as a provider's dashboard shows it, and nothing of a password. full: the kind, [GITHUB_TOKEN]. token: the kind and a number, [GITHUB_TOKEN_1], the same number wherever the same value stood."}},
            "only":{only},
            "mask_invalid":{{"type":"boolean","description":"Also replace what the checks call invalid: placeholders, documented examples, values with a broken checksum. Default false: they are not secrets and stay readable."}}
        }},"required":["text"],"additionalProperties":false}}"#,
        only = only_schema(),
    );
    let output = format!(
        r#"{{"type":"object","properties":{{
            "masked":{{"type":"string","description":"the text with the replacements made"}},
            "changed":{{"type":"boolean","description":"false when nothing was replaced"}},
            "counts":{counts},
            "replaced":{{"type":"array","description":"what was replaced, by its place in the text as it was sent; at most {DEFAULT_LIMIT} are listed","items":{finding}}},
            "not_listed":{not_listed},
            "left":{{"type":"integer","description":"invalid findings left as written; find_secrets lists them, mask_invalid replaces them too"}}
        }},"required":["masked","changed","counts","replaced","left"]}}"#,
        counts = VERDICT_COUNTS_SCHEMA.replacen(r#"{"type":"object","#, r#"{"type":"object","description":"what was replaced, by verdict","#, 1),
        finding = secret_schema(r#""as":{"type":"string","description":"what stands in its place now"}"#),
        not_listed = secrets_not_listed_schema(),
    );
    let description = "The same text with every secret in it replaced, to pass on a log, a config file or an error message without its credentials. \
         What is replaced is what find_secrets calls valid or unverifiable; placeholders and documented examples stay readable unless mask_invalid is set. \
         mode partial keeps the public prefix and the last four characters of a long token (ghp_********Ab12) and nothing of a password; full writes the kind ([GITHUB_TOKEN]); token adds a number ([GITHUB_TOKEN_1]), the same for the same value, so the text still shows which lines share a credential. \
         No part of the result carries a replaced value, and the numbers cannot be turned back into values here. \
         Only the kinds of find_secrets are found: a secret in another form stays in the text.";
    Tool::new("mask_secrets", "Mask secrets in a text", description, &input, |args| {
        let only = texts(args, "only");
        let mode = secretscan::Mode::from_id(text(args, "mode")).unwrap_or(secretscan::Mode::Partial);
        let masked = secrets::mask(text(args, "text"), secrets::kinds(&only), mode, flag(args, "mask_invalid"));
        let counts = by_verdict(masked.replaced.iter().map(|(found, _)| found));
        let (replaced, left) = (masked.replaced.len(), masked.left.len());
        let leaving = |left: usize| if left == 1 { "1 example or placeholder is left as written".to_string() } else { format!("{left} examples or placeholders are left as written") };
        let mut summary = match (replaced, left) {
            (0, 0) => format!("Nothing masked: {}. {NOT_EVERY_FORM}", looked_for(&only)),
            (0, left) => format!("Nothing masked: {} (mask_invalid: true replaces them too).", leaving(left)),
            (replaced, left) => {
                let rest = if left == 0 { String::new() } else { format!(" {} (mask_invalid: true replaces them too).", capitalized(&leaving(left))) };
                format!("{} masked: {}.{rest}", plural(replaced, "value"), verdicts_in_words(counts))
            }
        };
        if !only.is_empty() && replaced + left > 0 {
            summary.push_str(&only_looked_for(&only));
        }
        let listed = masked.replaced.iter().take(DEFAULT_LIMIT).map(|(found, shown)| secret_json(found, Some(shown))).collect();
        let mut pairs = vec![("masked", json::s(masked.text.as_str())), ("changed", Json::Bool(replaced > 0)), ("counts", verdict_counts(counts)), ("replaced", json::arr(listed))];
        if replaced > DEFAULT_LIMIT {
            pairs.push(("not_listed", secrets_not_listed(masked.replaced[DEFAULT_LIMIT..].iter().map(|(found, _)| found))));
        }
        pairs.push(("left", json::n(left)));
        ToolResult::ok(summary, json::obj(pairs))
    })
    .output_schema(&output)
    .read_only()
    .idempotent()
}

// ---- quote_shell_words, split_shell_words --------------------------------------

/// A character that a summary does not show as it is: a control character,
/// or one that is invisible or turns the text around (as in [`visible`]).
fn hidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// `text` as a JSON string with every [`hidden`] character escaped, cut
/// after `max_chars` characters. Unlike [`visible`] it tells a backslash
/// and an `n` from a line break, which is what a shell word is about.
fn json_shown(text: &str, max_chars: usize) -> String {
    let mut out = String::from("\"");
    for (count, c) in text.chars().enumerate() {
        if count == max_chars {
            out.push('…');
            break;
        }
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if hidden(c) => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The commands of a line for a summary, each as a JSON array of its words:
/// `["rm", "-rf", "a b"], then ["ls"]`, the first twenty words of many.
fn commands_shown(commands: &[Vec<String>]) -> String {
    const SHOWN: usize = 20;
    let mut room = SHOWN;
    let mut shown = Vec::new();
    for words in commands {
        if room == 0 {
            shown.push(format!("{} more", plural(commands.len() - shown.len(), "command")));
            break;
        }
        let mut some: Vec<String> = words.iter().take(room).map(|word| json_shown(word, 100)).collect();
        if words.len() > room {
            some.push(format!("and {} more", words.len() - room));
        }
        room = room.saturating_sub(words.len());
        shown.push(format!("[{}]", some.join(", ")));
    }
    shown.join(", then ")
}

fn quote_shell_words() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{
            "words":{{"type":"array","minItems":1,"maxItems":{MAX_WORDS},"items":{{"type":"string","maxLength":{MAX_VALUE_CHARS}}},"description":"The words exactly as the program is to receive them: the name of the command, then each argument. A value from a variable or from a user is one word, whatever it contains. At most {MAX_VALUE_CHARS} characters in all."}}
        }},"required":["words"],"additionalProperties":false}}"#
    );
    Tool::new(
        "quote_shell_words",
        "Quote words into one shell command line",
        "One command line that a POSIX shell (sh, dash, bash, zsh, ksh, mksh, busybox sh, yash) splits back into exactly these words: the first as the name of the command, the others as its arguments. \
         Use it whenever a value goes into text that a shell reads (subprocess with shell=True, os.system, sh -c, ssh host \"...\", docker exec, a CI run step, a Makefile recipe) instead of escaping by hand. For each level of nesting, quote the inner line again as one word of the outer command, and check every level with split_shell_words. \
         Quoting is Python's shlex.quote, plus single quotes around the bare words that a shell still reads as something else: a word that starts with = (zsh), and in the place of the command name an assignment (A=b), a reserved word (if, time), a job (%1) or an option of the shell's own (-x, +x under sh -c). bash takes a first word that starts with % for a job even in quotes: put env in front of it. The name of an alias is left to the shell that defines it. Not for PowerShell, cmd.exe, fish or csh.",
        &input,
        |args| {
            let words = texts(args, "words");
            let total: usize = words.iter().map(|word| word.chars().count()).sum();
            if total > MAX_VALUE_CHARS {
                return ToolResult::error(format!("The words have {total} characters in all; this tool quotes at most {MAX_VALUE_CHARS} in one call."));
            }
            let line = match shell::join(&words) {
                Ok(line) => line,
                Err(reason) => return ToolResult::error(format!("These words make no command line: {reason}.")),
            };
            let summary = if line.chars().any(hidden) {
                format!("{} as one command line, here as a JSON string because it holds characters that cannot be shown: {}", plural(words.len(), "word"), json_shown(&line, 300))
            } else {
                format!("{} as one command line: {}", plural(words.len(), "word"), visible(&line, 300))
            };
            ToolResult::ok(summary, json::obj(vec![("line", json::s(line.as_str()))]))
        },
    )
    .output_schema(r#"{"type":"object","properties":{"line":{"type":"string","description":"the command line; a POSIX shell splits it into exactly the words given"}},"required":["line"]}"#)
    .read_only()
    .idempotent()
}

fn split_shell_words() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{
            "line":{{"type":"string","maxLength":{MAX_VALUE_CHARS},"description":"The command line, as the shell will read it."}}
        }},"required":["line"],"additionalProperties":false}}"#
    );
    Tool::new(
        "split_shell_words",
        "Split a shell command line into its words",
        "The words that a POSIX shell passes to the program for this command line, with single quotes, double quotes, backslashes and line breaks read as sh reads them. \
         Use it to show that a line built with quote_shell_words, or found in code or a config, gives exactly the words meant before it runs, and report those words rather than a reading of the quotes by eye. \
         A line break outside quotes ends a command: a line with more than one has the words of each in `commands`. \
         It models quoting and nothing else: $variables, $(...), backquotes, $'...', ~, globs and # comments stay as written; ;, |, &&, > and the like are not operators here, so they stay inside a word or are words of their own; and a bare first word that the shell reads as an assignment, a reserved word or an alias (A=b, if, ll) is not told apart from the same word in quotes. For a line written by hand that relies on any of these, run it in the shell that will read it with printf '[%s]\\n' in place of the program.",
        &input,
        |args| match shell::commands(text(args, "line")) {
            Ok(commands) => {
                let words = commands.concat();
                let listed = |words: &[String]| json::arr(words.iter().map(|word| json::s(word.as_str())).collect());
                let mut pairs = vec![("words", listed(&words))];
                let summary = match commands.len() {
                    0 => "No words: the line is empty or white space.".to_string(),
                    1 => format!("{}: {}", plural(words.len(), "word"), commands_shown(&commands)),
                    several => {
                        pairs.push(("commands", json::arr(commands.iter().map(|words| listed(words)).collect())));
                        format!("{} in {several} commands, because a line break outside quotes ends a command: {}", plural(words.len(), "word"), commands_shown(&commands))
                    }
                };
                ToolResult::ok(summary, json::obj(pairs))
            }
            Err(reason) => ToolResult::error(format!("The line does not split into words: {reason}.")),
        },
    )
    .output_schema(r#"{"type":"object","properties":{"words":{"type":"array","items":{"type":"string"},"description":"the words in order, the first where the name of the command stands"},"commands":{"type":"array","items":{"type":"array","items":{"type":"string"}},"description":"only when line breaks outside quotes make it more than one command: the words of each"}},"required":["words"]}"#)
    .read_only()
    .idempotent()
}

/// The `limit` argument, or the default.
fn limit_of(args: &Json) -> usize {
    match json::get(args, "limit") {
        Some(Json::Number(number)) => *number as usize,
        _ => DEFAULT_LIMIT,
    }
}

/// `text` with its first letter in upper case.
fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(server: &Server, tool: &str, arguments: &str) -> ToolResult {
        server.call(tool, &json::parse(arguments).expect("the test's arguments are JSON")).expect("the tool exists")
    }

    fn here() -> Server {
        server(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    #[test]
    fn the_tools_are_the_documented_nine_and_read_only() {
        let server = here();
        let names: Vec<&str> = server.tools().iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(OWN_TOOLS, ["check_value", "scan_files", "scan_text", "canonical_form", "explain_rule", "find_secrets", "mask_secrets", "quote_shell_words", "split_shell_words"]);
        assert_eq!(names[..OWN_TOOLS.len()], OWN_TOOLS);
        // Then every read-only devfacts tool, as devfacts registers it; each declares its own hints.
        let devfacts: Vec<String> = devfacts::tools::all().into_iter().filter(served).map(|tool| tool.name).collect();
        assert_eq!(names[OWN_TOOLS.len()..], devfacts);
        // No tool of this server writes: devfacts' patch_apply stays out, its read-only diff_unique is in.
        for tool in server.tools() {
            assert!(tool.annotations.read_only && !tool.annotations.destructive, "{} is not read-only", tool.name);
        }
        assert!(!names.contains(&"patch_apply") && names.contains(&"diff_unique"));
        for tool in &server.tools()[..OWN_TOOLS.len()] {
            assert!(tool.annotations.read_only && tool.annotations.idempotent && !tool.annotations.destructive && !tool.annotations.open_world, "{}", tool.name);
            assert!(tool.output_schema.is_some(), "{}", tool.name);
            assert!(tool.description.len() < 1500, "{}: a description is read on every turn", tool.name);
        }
    }

    #[test]
    fn a_value_check_is_the_command_lines() {
        let server = here();
        let result = call(&server, "check_value", r#"{"kind":"url","value":"http://127.0.0.1:80\\@example.com/"}"#);
        assert!(!result.is_error);
        assert_eq!(result.summary, "DIVERGENT: Parsers do not agree on where this URL points. Findings: url/host-mismatch (high), url/backend-rejects (medium).");
        let structured = result.structured.unwrap();
        assert_eq!(json::get(&structured, "ok"), Some(&Json::Bool(false)));
        assert_eq!(json::get(&structured, "verdict").and_then(json::as_str), Some("divergent"));
        // Every member of the command line's report but the echo of the input.
        let report = check::check("url", b"http://127.0.0.1:80\\@example.com/").unwrap().to_json();
        for key in ["summary", "findings", "readings", "canonical"] {
            assert_eq!(json::get(&structured, key), json::get(&report, key), "{key}");
        }
        assert_eq!(json::get(&structured, "input"), None);

        // What the engine does not read is said, and is not `ok`.
        let long = format!(r#"{{"kind":"email","value":"{}@example.org"}}"#, "a".repeat(1_100));
        let unread = call(&server, "check_value", &long);
        assert!(!unread.is_error && unread.summary.starts_with("NOT CHECKED: Longer than the 1024 bytes") && unread.summary.contains("email/not-checked (medium)"), "{}", unread.summary);
        let structured = unread.structured.expect("structured content");
        assert_eq!(json::get(&structured, "verdict").and_then(json::as_str), Some("not-checked"));
        assert_eq!(json::get(&structured, "ok").and_then(json::as_bool), Some(false));
        // JSON is read at any depth, and a depth that some readers refuse is a finding.
        let deep = format!(r#"{{"kind":"json","value":"{}{}"}}"#, "[".repeat(10_000), "]".repeat(10_000));
        let refused = call(&server, "check_value", &deep);
        assert!(!refused.is_error && refused.summary.starts_with("DIVERGENT: Valid JSON, nested deeper than") && refused.summary.contains("json/deep-nesting (medium)"), "{}", refused.summary);
        assert_eq!(json::get(refused.structured.as_ref().unwrap(), "verdict").and_then(json::as_str), Some("divergent"));

        let agreed = call(&server, "check_value", r#"{"kind":"url","value":"HTTPS://Example.COM:443/a"}"#);
        assert_eq!(agreed.summary, "OK: Browsers and the server-side parsers extract the same host and port. Canonical form: https://example.com/a");
        assert_eq!(json::get(agreed.structured.as_ref().unwrap(), "ok"), Some(&Json::Bool(true)));
        assert_eq!(json::get(agreed.structured.as_ref().unwrap(), "not_listed"), None);
    }

    #[test]
    fn the_longest_value_gets_a_report_of_a_size_to_read() {
        // Base64 has a finding for every byte that is not base64. A value of
        // the longest length made of nothing else used to come back as a
        // list of a hundred thousand of them, after minutes.
        let server = here();
        let started = std::time::Instant::now();
        let value = "!".repeat(MAX_VALUE_CHARS);
        let result = call(&server, "check_value", &format!(r#"{{"kind":"base64","value":"{value}"}}"#));
        assert!(!result.is_error, "{}", result.summary);
        assert_eq!(
            result.summary,
            "DIVERGENT: Lenient decoders accept this spelling; strict decoders reject it. Findings: base64/non-canonical (medium), base64/stray-byte (low, 100,000 findings). 99,990 of them are counted in not_listed, not listed. Canonical form: (empty)"
        );
        let structured = result.structured.unwrap();
        let findings = json::get(&structured, "findings").and_then(json::as_array).unwrap();
        let stray = findings.iter().filter(|f| json::get(f, "rule").and_then(json::as_str) == Some("base64/stray-byte")).count();
        assert_eq!(stray, crate::report::PER_RULE);
        assert_eq!(json::to_string(json::get(&structured, "not_listed").unwrap()), r#"[{"rule":"base64/stray-byte","severity":"low","count":99990}]"#);
        // The whole answer, not only the list: a few kilobytes.
        let size = json::to_string(&structured).len();
        assert!(size < 16_384, "{size} bytes");
        assert!(started.elapsed() < std::time::Duration::from_secs(20), "{:?}", started.elapsed());
    }

    #[test]
    fn arguments_outside_the_schema_come_back_as_something_to_fix() {
        let server = here();
        for (tool, arguments, says) in [
            ("check_value", r#"{"kind":"uri","value":"x"}"#, "$.kind"),
            ("check_value", r#"{"kind":"url"}"#, "value"),
            ("check_value", r#"{"kind":"url","value":"x","strict":true}"#, "strict"),
            ("scan_text", r#"{"kind":"yaml","content":""}"#, "$.kind"),
            ("scan_files", r#"{"paths":"."}"#, "$.paths"),
            ("scan_files", r#"{"limit":0}"#, "$.limit"),
            ("scan_files", r#"{"show_values":true}"#, "show_values"),
            ("canonical_form", r#"{"form":"yaml","text":"a"}"#, "$.form"),
        ] {
            let result = call(&server, tool, arguments);
            assert!(result.is_error && result.summary.contains(says), "{tool} {arguments}: {}", result.summary);
        }
    }

    #[test]
    fn text_is_checked_without_the_disk() {
        let server = here();
        let result = call(&server, "scan_text", r#"{"kind":"env","content":"DB_PASS=p@ss#word\nA=1\n"}"#);
        assert_eq!(result.summary, "1 finding: 1 high.");
        let structured = json::to_string(result.structured.as_ref().unwrap());
        assert_eq!(
            structured,
            r#"{"kind":"env","ok":false,"counts":{"high":1,"medium":0,"low":0},"findings":[{"line":1,"severity":"high","rule":"env/unquoted-hash","message":"DB_PASS: python, godotenv, compose, dotenvy read 9 characters; npm, node read 4 characters"}]}"#
        );
        let shown = call(&server, "scan_text", r#"{"kind":"env","content":"DB_PASS=p@ss#word\n","show_values":true}"#);
        assert!(json::to_string(shown.structured.as_ref().unwrap()).contains(r#"DB_PASS is \"p@ss#word\" for python"#));
        let clean = call(&server, "scan_text", r#"{"kind":"toml","content":"a = 1\n"}"#);
        assert!(clean.summary.starts_with("No findings: the readers of a toml file read this text alike (TOML 1.0 and 1.1 against 14 recorded parsers"), "{}", clean.summary);
        assert_eq!(json::get(clean.structured.as_ref().unwrap(), "ok"), Some(&Json::Bool(true)));
        // What one call cannot take in is an error, not a clean result.
        let cells = format!(r#"{{"kind":"csv","content":"{}"}}"#, "a\\n".repeat(scan::CSV_MAX_CELLS + 1));
        let refused = call(&server, "scan_text", &cells);
        assert!(refused.is_error && refused.summary.starts_with("not checked: the text has more than 250,000 cells"), "{}", refused.summary);
    }

    /// Whether `text` holds `secret`, or the part of it that no preview shows:
    /// everything between the first four and the last four characters.
    fn shows(text: &str, secret: &str) -> bool {
        text.contains(secret) || text.contains(&secret[4..secret.len() - 4])
    }

    #[test]
    fn secrets_are_found_with_their_place_and_never_shown() {
        use crate::secrets::fixtures::{edited, random, token};
        let server = here();
        let (real, password, bearer) = (token("ghp_", 11), random(16, 12), random(40, 13));
        let example = edited(&token("ghp_", 14));
        let text = format!("# notes\nexport GITHUB_TOKEN={real}\n# from the docs: {example}\nDATABASE_URL=postgres://app:{password}@db.internal/app\npassword = changeme\ncurl -H \"Authorization: Bearer {bearer}\" https://api.example.com/\n");
        let arguments = |extra: &str| format!(r#"{{"text":{}{extra}}}"#, json::to_string(&json::s(text.as_str())));

        let result = call(&server, "find_secrets", &arguments(""));
        assert!(!result.is_error);
        assert_eq!(result.summary, "3 secrets: 1 valid, 2 unverifiable (github at 2:21, db_password at 4:29, secret at 6:32). Also 2 examples or placeholders (invalid), which are not secrets.");
        let structured = result.structured.unwrap();
        assert_eq!(json::get(&structured, "ok"), Some(&Json::Bool(false)));
        assert_eq!(json::to_string(json::get(&structured, "counts").unwrap()), r#"{"valid":1,"unverifiable":2,"invalid":2}"#);
        let findings = json::get(&structured, "findings").and_then(json::as_array).unwrap().to_vec();
        assert_eq!(findings.len(), 5);
        assert_eq!(
            json::to_string(&findings[0]),
            format!(
                r#"{{"line":2,"column":21,"start":28,"end":68,"kind":"github","label":"GitHub token","verdict":"valid","code":"crc32","why":"the last six characters are the CRC-32 of the thirty before them, as in a token the provider issued","preview":"ghp_********{}"}}"#,
                &real[36..]
            )
        );
        let verdicts: Vec<&str> = findings.iter().filter_map(|finding| json::get(finding, "verdict").and_then(json::as_str)).collect();
        assert_eq!(verdicts, ["valid", "invalid", "unverifiable", "invalid", "unverifiable"]);
        // No part of the answer carries a value: not a secret, not an example.
        let answer = format!("{} {}", result.summary, json::to_string(&structured));
        for value in [&real, &example, &password, &bearer] {
            assert!(!shows(&answer, value), "{value}");
        }

        // Narrowed to kinds: said so, and a clean result says what it covers.
        let narrowed = call(&server, "find_secrets", &arguments(r#","only":["github"]"#));
        assert_eq!(narrowed.summary, "1 secret: 1 valid (github at 2:21). Also 1 example or placeholder (invalid), which is not a secret. Looked only for: github.");
        let none = call(&server, "find_secrets", &arguments(r#","only":["npm","age"]"#));
        assert_eq!(none.summary, "No secret found: none of the kinds asked for is in the text (npm, age). A secret in a form that is not among them is not found.");
        assert_eq!(json::to_string(none.structured.as_ref().unwrap()), r#"{"ok":true,"counts":{"valid":0,"unverifiable":0,"invalid":0},"findings":[]}"#);
        let clean = call(&server, "find_secrets", r#"{"text":"fn main() {}\n"}"#);
        assert!(clean.summary.starts_with("No secret found: none of the 22 kinds this tool knows is in the text (") && clean.summary.ends_with("A secret in a form that is not among them is not found."), "{}", clean.summary);
        let examples = call(&server, "find_secrets", r#"{"text":"password = changeme\n"}"#);
        assert_eq!(examples.summary, "No secret found: the one value of a secret's form in the text is an example or a placeholder (password at 1:12; verdict invalid).");
        assert_eq!(json::get(examples.structured.as_ref().unwrap(), "ok"), Some(&Json::Bool(true)));
    }

    #[test]
    fn a_long_list_of_secrets_is_cut_with_the_secrets_first() {
        use crate::secrets::fixtures::token;
        let server = here();
        let mut text = "password = changeme\n".repeat(120);
        let tokens: Vec<String> = (0..30).map(|seed| token("npm_", 100 + seed)).collect();
        for token in &tokens {
            text.push_str(&format!("//registry.npmjs.org/:_authToken={token}\n"));
        }
        let result = call(&server, "find_secrets", &format!(r#"{{"text":{},"limit":50}}"#, json::to_string(&json::s(text.as_str()))));
        assert!(result.summary.starts_with("30 secrets: 30 valid (npm at 121:34, npm at 122:34, npm at 123:34, npm at 124:34, ...). Also 120 examples or placeholders (invalid)"), "{}", result.summary);
        let structured = result.structured.unwrap();
        let findings = json::get(&structured, "findings").and_then(json::as_array).unwrap().to_vec();
        let lines: Vec<f64> = findings.iter().filter_map(|finding| match json::get(finding, "line") {
            Some(Json::Number(line)) => Some(*line),
            _ => None,
        }).collect();
        // Every secret, the first examples, and all of it in the order of the text.
        assert_eq!(lines.len(), 50);
        assert!(lines.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!((lines[19], lines[20], lines[49]), (20.0, 121.0, 150.0));
        assert_eq!(json::to_string(json::get(&structured, "not_listed").unwrap()), r#"[{"kind":"password","verdict":"invalid","count":100}]"#);
        assert_eq!(json::to_string(json::get(&structured, "counts").unwrap()), r#"{"valid":30,"unverifiable":0,"invalid":120}"#);
        assert!(tokens.iter().all(|token| !shows(&json::to_string(&structured), token)));
    }

    #[test]
    fn a_text_is_masked_and_the_values_are_gone() {
        use crate::secrets::fixtures::{edited, random, token};
        let server = here();
        let (real, password) = (token("ghp_", 21), random(16, 22));
        let example = edited(&token("ghp_", 23));
        let text = format!("token={real}\ndocs: {example}\nredis://cache:{password}@10.0.0.5:6379/0\nagain: {real}\n");
        let arguments = |extra: &str| format!(r#"{{"text":{}{extra}}}"#, json::to_string(&json::s(text.as_str())));
        let masked = |result: &ToolResult| json::get(result.structured.as_ref().unwrap(), "masked").and_then(json::as_str).unwrap().to_string();

        let partial = call(&server, "mask_secrets", &arguments(""));
        assert_eq!(partial.summary, "3 values masked: 2 valid, 1 unverifiable. 1 example or placeholder is left as written (mask_invalid: true replaces them too).");
        let last = &real[36..];
        assert_eq!(masked(&partial), format!("token=ghp_********{last}\ndocs: {example}\nredis://cache:********@10.0.0.5:6379/0\nagain: ghp_********{last}\n"));
        let structured = partial.structured.as_ref().unwrap();
        assert_eq!(json::get(structured, "changed"), Some(&Json::Bool(true)));
        assert_eq!(json::get(structured, "left"), Some(&json::n(1)));
        let replaced = json::get(structured, "replaced").and_then(json::as_array).unwrap();
        assert_eq!(replaced.len(), 3);
        assert_eq!(json::get(&replaced[2], "as").and_then(json::as_str), Some(format!("ghp_********{last}").as_str()));
        assert_eq!((json::get(&replaced[2], "line"), json::get(&replaced[2], "column")), (Some(&json::n(4)), Some(&json::n(8))));

        let numbered = call(&server, "mask_secrets", &arguments(r#","mode":"token","mask_invalid":true"#));
        assert_eq!(numbered.summary, "4 values masked: 2 valid, 1 unverifiable, 1 invalid.");
        assert_eq!(masked(&numbered), "token=[GITHUB_TOKEN_1]\ndocs: [GITHUB_TOKEN_2]\nredis://cache:[DB_PASSWORD_1]@10.0.0.5:6379/0\nagain: [GITHUB_TOKEN_1]\n");
        let full = call(&server, "mask_secrets", &arguments(r#","mode":"full","only":["db_password"]"#));
        assert_eq!(full.summary, "1 value masked: 1 unverifiable. Looked only for: db_password.");
        assert_eq!(masked(&full), format!("token={real}\ndocs: {example}\nredis://cache:[DB_PASSWORD]@10.0.0.5:6379/0\nagain: {real}\n"));

        // What was replaced is nowhere in an answer; an example that was left is, in the text.
        for result in [&partial, &numbered] {
            let answer = format!("{} {}", result.summary, json::to_string(result.structured.as_ref().unwrap()));
            assert!(!shows(&answer, &real) && !shows(&answer, &password));
        }
        assert!(masked(&partial).contains(&example) && !shows(&json::to_string(numbered.structured.as_ref().unwrap()), &example));
        // The map from numbers to values is not offered.
        for extra in [r#","return_map":true"#, r#","map":true"#, r#","mode":"reversible""#, r#","only":["tokens"]"#] {
            let refused = call(&server, "mask_secrets", &arguments(extra));
            assert!(refused.is_error && refused.structured.is_none(), "{extra}: {}", refused.summary);
        }

        let nothing = call(&server, "mask_secrets", r#"{"text":"plain text\n"}"#);
        assert!(nothing.summary.starts_with("Nothing masked: none of the 22 kinds this tool knows is in the text"), "{}", nothing.summary);
        assert_eq!(json::to_string(nothing.structured.as_ref().unwrap()), r#"{"masked":"plain text\n","changed":false,"counts":{"valid":0,"unverifiable":0,"invalid":0},"replaced":[],"left":0}"#);
        // Longer than one call takes: refused, not passed.
        let long = format!(r#"{{"text":"{}"}}"#, "a".repeat(MAX_SECRET_CHARS + 1));
        for tool in ["find_secrets", "mask_secrets"] {
            let refused = call(&server, tool, &long);
            assert!(refused.is_error && refused.summary.contains("text"), "{tool}: {}", refused.summary);
        }
    }

    #[test]
    fn canonical_forms_and_rules() {
        let server = here();
        let result = call(&server, "canonical_form", r#"{"form":"url","text":"HTTP://EXAMPLE.com:80/a/../b"}"#);
        assert_eq!(result.summary, "Canonical url: http://example.com/b");
        assert_eq!(json::to_string(result.structured.as_ref().unwrap()), r#"{"form":"url","canonical":"http://example.com/b","changed":true}"#);
        assert_eq!(call(&server, "canonical_form", r#"{"form":"ip","text":"::1"}"#).summary, "Already canonical: ::1");
        let refused = call(&server, "canonical_form", r#"{"form":"ip","text":"0177.0.0.1"}"#);
        assert!(refused.is_error && refused.summary.starts_with("ip: no canonical form: "), "{}", refused.summary);

        let one = call(&server, "explain_rule", r#"{"rule":"url/host-mismatch"}"#);
        assert!(one.summary.starts_with("url/host-mismatch: "), "{}", one.summary);
        let rules = json::get(one.structured.as_ref().unwrap(), "rules").and_then(json::as_array).unwrap().to_vec();
        assert_eq!(rules.len(), 1);
        assert_eq!(json::get(&rules[0], "severity").and_then(json::as_str), Some("high"));
        let kind = call(&server, "explain_rule", r#"{"rule":"env/*"}"#);
        let listed = json::get(kind.structured.as_ref().unwrap(), "rules").and_then(json::as_array).unwrap().len();
        assert!(listed > 10 && kind.summary == format!("{listed} rules of env."), "{}", kind.summary);
        let unknown = call(&server, "explain_rule", r#"{"rule":"url/nope"}"#);
        assert!(unknown.is_error && unknown.summary.starts_with("no rule 'url/nope' (the rules of url: url/"), "{}", unknown.summary);
        let nowhere = call(&server, "explain_rule", r#"{"rule":"nope"}"#);
        assert!(nowhere.is_error && nowhere.summary.contains("the kinds are base64, content-type, cookie, csv, "), "{}", nowhere.summary);
    }
    #[test]
    fn shell_words_are_quoted_and_split_as_the_command_line_does() {
        let server = here();
        let quoted = call(&server, "quote_shell_words", r#"{"words":["rm","-rf","my file; echo pwned","it's",""]}"#);
        assert_eq!(quoted.summary, r#"5 words as one command line: rm -rf 'my file; echo pwned' 'it'"'"'s' ''"#);
        let line = json::get(quoted.structured.as_ref().unwrap(), "line").and_then(json::as_str).unwrap().to_string();
        assert_eq!(Ok(line.clone()), crate::shell::join(&["rm", "-rf", "my file; echo pwned", "it's", ""].map(String::from)));
        let split = call(&server, "split_shell_words", &json::to_string(&json::obj(vec![("line", json::s(line.as_str()))])));
        assert_eq!(split.summary, r#"5 words: ["rm", "-rf", "my file; echo pwned", "it's", ""]"#);
        assert_eq!(json::to_string(split.structured.as_ref().unwrap()), r#"{"words":["rm","-rf","my file; echo pwned","it's",""]}"#);

        // The bare words that shlex.quote leaves and a shell reads otherwise.
        let quoted = call(&server, "quote_shell_words", r#"{"words":["A=b","=ls","if"]}"#);
        assert_eq!(json::get(quoted.structured.as_ref().unwrap(), "line").and_then(json::as_str), Some("'A=b' '=ls' if"));
        // A summary tells a backslash and an n from a line break; the data is the words.
        let split = call(&server, "split_shell_words", r#"{"line":"printf '%s\\n' 'a\nb\u202e'"}"#);
        assert_eq!(split.summary, r#"3 words: ["printf", "%s\\n", "a\nb\u202e"]"#);
        assert_eq!(json::to_string(split.structured.as_ref().unwrap()), "{\"words\":[\"printf\",\"%s\\\\n\",\"a\\nb\u{202e}\"]}");
        let quoted = call(&server, "quote_shell_words", r#"{"words":["printf","%s\\n","a\nb"]}"#);
        assert_eq!(quoted.summary, r#"3 words as one command line, here as a JSON string because it holds characters that cannot be shown: "printf '%s\\n' 'a\nb'""#);
        assert_eq!(call(&server, "split_shell_words", r#"{"line":"  "}"#).summary, "No words: the line is empty or white space.");

        // As sh reads it: \$ and \` in double quotes, and a carriage return.
        let split = call(&server, "split_shell_words", r#"{"line":"printf \"a\\$b \\`c\" d\re"}"#);
        assert_eq!(json::to_string(split.structured.as_ref().unwrap()), r#"{"words":["printf","a$b `c","d\re"]}"#);
        // A line break outside quotes: two commands, and the answer says so.
        let split = call(&server, "split_shell_words", r#"{"line":"rm -rf a\nb c"}"#);
        assert_eq!(split.summary, r#"5 words in 2 commands, because a line break outside quotes ends a command: ["rm", "-rf", "a"], then ["b", "c"]"#);
        assert_eq!(json::to_string(split.structured.as_ref().unwrap()), r#"{"words":["rm","-rf","a","b","c"],"commands":[["rm","-rf","a"],["b","c"]]}"#);

        // No argument can hold NUL, and shells drop it from a line.
        let refused = call(&server, "quote_shell_words", r#"{"words":["rm","a\u0000b"]}"#);
        assert!(refused.is_error && refused.summary.contains("NUL"), "{}", refused.summary);
        let refused = call(&server, "split_shell_words", r#"{"line":"rm 'a\u0000b'"}"#);
        assert!(refused.is_error && refused.summary.contains("NUL"), "{}", refused.summary);

        for (line, reason) in [("echo 'unclosed", "a quoted string is never closed"), ("echo \\", "the line ends with a backslash that escapes nothing")] {
            let refused = call(&server, "split_shell_words", &json::to_string(&json::obj(vec![("line", json::s(line))])));
            assert!(refused.is_error && refused.summary == format!("The line does not split into words: {reason}."), "{line:?}: {}", refused.summary);
        }
        let many = json::to_string(&json::obj(vec![("words", json::arr(vec![json::s("x".repeat(60_000).as_str()), json::s("y".repeat(60_000).as_str())]))]));
        let refused = call(&server, "quote_shell_words", &many);
        assert!(refused.is_error && refused.summary.starts_with("The words have 120000 characters in all"), "{}", refused.summary);
    }
}
