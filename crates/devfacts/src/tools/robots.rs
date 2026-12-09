//! robots.txt: whether a crawler may fetch a URL, as Googlebot and each
//! CPython `urllib.robotparser` release line decide it.
//!
//! - `robots_check`: for each URL and crawler, every reader's verdict, the
//!   line that decided, whether the readers disagree, and the lines of the
//!   file that the readers read differently.
//!
//! Engine: `robotsguard` (google/robotstxt ported byte for byte and checked
//! against the C++ library at its pinned commit on every gate run; the
//! CPython models checked against five pinned interpreters).

use crate::root::{read_file, Root, MAX_FILE_BYTES, ROOT_DESCRIPTION};
use crate::val::{arr, b, get_array, get_bool, get_str, get_strings, n, null, obj, opt_s, plural, s};
use mcpserve::{Json, Tool, ToolResult};
use robotsguard::lint::{self, Severity};
use robotsguard::{google, python, Answer, Dialect, Why};

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![robots_check()]
}

/// Most URLs in one call.
const MAX_URLS: usize = 1000;
/// Most crawlers in one call.
const MAX_AGENTS: usize = 50;
/// Most URL × crawler pairs in one call (each pair has one answer per reader).
pub const MAX_PAIRS: usize = 1000;
/// Most lint findings listed (the counts cover all of them).
pub const MAX_LINT: usize = 100;
/// Longest rule text quoted in an explanation.
const MAX_QUOTE: usize = 200;

/// Where sites keep a static robots.txt, searched in this order when the call
/// names neither `path` nor `robots`.
pub const SEARCH: &[&str] = &[
    "robots.txt",
    "public/robots.txt",
    "static/robots.txt",
    "app/robots.txt",
    "src/robots.txt",
    "src/app/robots.txt",
    "web/robots.txt",
    "www/robots.txt",
    "wwwroot/robots.txt",
    "site/robots.txt",
    "docs/robots.txt",
    "assets/robots.txt",
    "src/main/resources/static/robots.txt",
    "src/main/resources/public/robots.txt",
];

/// Source files that produce robots.txt when the site is built or served
/// (Next.js metadata routes, Astro endpoints): there is no text to read.
pub const GENERATORS: &[&str] = &[
    "app/robots.ts",
    "app/robots.js",
    "src/app/robots.ts",
    "src/app/robots.js",
    "src/pages/robots.txt.ts",
    "src/pages/robots.txt.js",
];

const DIALECT_NAMES: &str =
    r#"["google","python3.12","python3.13.8","python3.14.1","python3.13.15","python3.14.5","python","python-legacy"]"#;

fn tool_error(message: impl Into<String>) -> ToolResult {
    ToolResult::error(message)
}

fn robots_check() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{
"root":{{"type":"string","description":"{ROOT_DESCRIPTION}"}},
"path":{{"type":"string","minLength":1,"description":"The robots.txt file, relative to the root (e.g. public/robots.txt). Without path or robots the tool looks for robots.txt in the root, public/, static/, app/, src/, web/, www/, wwwroot/, site/, docs/, assets/ and Spring Boot's src/main/resources/static/ and public/."}},
"robots":{{"type":"string","maxLength":{MAX_FILE_BYTES},"description":"The robots.txt text itself, instead of a file: for a live site, the text it serves at /robots.txt. The tool does not fetch anything."}},
"urls":{{"type":"array","items":{{"type":"string"}},"minItems":1,"maxItems":{MAX_URLS},"description":"URLs or site paths to check, e.g. https://example.com/a/b?c=1 or /a/b?c=1. Give them percent-encoded, as crawlers request them."}},
"user_agents":{{"type":"array","items":{{"type":"string"}},"minItems":1,"maxItems":{MAX_AGENTS},"description":"Crawler product tokens as robots.txt groups name them: Googlebot, Googlebot-Image, Bingbot, GPTBot, ClaudeBot, CCBot, Google-Extended, PerplexityBot, ... (not the full User-Agent header). Default: [\"Googlebot\"]."}},
"dialects":{{"type":"array","items":{{"type":"string","enum":{DIALECT_NAMES}}},"minItems":1,"description":"Readers to ask. google = google/robotstxt (Googlebot; the RFC 9309 reference). python3.12 = CPython 3.12.x, 3.13.0-3.13.7, 3.14.0; python3.13.8 = 3.13.8-3.13.13; python3.14.1 = 3.14.1-3.14.4 (these three: first matching rule, no wildcards); python3.13.15 = 3.13.14 and later 3.13; python3.14.5 = 3.14.5 and later (longest match, * and $). python = python3.13.15, python-legacy = python3.12. Default: all six."}},
"googlebot_size_limit":{{"type":"boolean","description":"google: read only the first 500 KiB, as Googlebot does (default true). false reads the whole file, as the google/robotstxt library does."}},
"lint":{{"type":"boolean","description":"Also list the lines of the file that the readers read differently or that do not do what they look like (default true)."}}
}},"required":["urls"],"additionalProperties":false}}"#
    );
    let output = format!(
        r#"{{"type":"object","properties":{{
"source":{{"type":"object","description":"The robots.txt that was read: its root-relative path (null for robots text), its size, and whether Googlebot's 500 KiB limit cut it.","properties":{{"path":{{"type":["string","null"]}},"bytes":{{"type":"integer"}},"googlebot_truncated":{{"type":"boolean"}}}},"required":["path","bytes","googlebot_truncated"],"additionalProperties":false}},
"dialects":{{"type":"array","items":{{"type":"object","properties":{{"name":{{"type":"string"}},"covers":{{"type":"string"}}}},"required":["name","covers"],"additionalProperties":false}},"description":"The readers asked, and the releases each one stands for."}},
"results":{{"type":"array","description":"One entry per URL and crawler, URLs in the order given, crawlers within each URL in the order given.","items":{{"type":"object","properties":{{
"url":{{"type":"string"}},
"user_agent":{{"type":"string"}},
"verdict":{{"type":"string","enum":["allowed","disallowed","readers_disagree","error"],"description":"allowed / disallowed: every reader asked says so; readers_disagree: they do not all give the same answer; error: every reader raised an error."}},
"agree":{{"type":"boolean"}},
"explanation":{{"type":"string"}},
"answers":{{"type":"array","items":{{"type":"object","properties":{{
"dialect":{{"type":"string"}},
"allowed":{{"type":["boolean","null"],"description":"null when the reader raises an error instead of answering."}},
"why":{{"type":"string","enum":["rule","no_matching_rule","named_group_without_match","no_group","robots_txt","error"],"description":"rule: a rule decided. no_matching_rule: a group applies and none of its rules matches (allowed). named_group_without_match: Google, a group names this crawler so * groups are ignored, and none of the named group's rules matches (allowed). no_group: no group applies (allowed). robots_txt: /robots.txt itself is always allowed (Python 3.13.14+). error: the reader raises."}},
"explanation":{{"type":"string"}},
"error":{{"type":["string","null"]}},
"line":{{"type":["integer","null"],"description":"The deciding rule's line, in this reader's own line numbering (Python also splits lines at \\v, \\f, \\x1c-\\x1e, \\x85, U+2028 and U+2029)."}},
"rule":{{"type":["string","null"],"description":"That line's text, trimmed."}},
"rule_allows":{{"type":["boolean","null"]}},
"pattern":{{"type":["string","null"],"description":"The pattern as the reader compared it (Google percent-escapes it; Python normalizes it)."}},
"group_lines":{{"type":"array","items":{{"type":"integer"}},"description":"User-agent lines of the group or groups that applied."}},
"compared":{{"type":"string","description":"The part of the URL the rules were compared with."}},
"crawl_delay":{{"type":["string","null"],"description":"Python: crawl_delay() for this crawler. Google ignores Crawl-delay."}},
"request_rate":{{"type":["string","null"],"description":"Python: request_rate() as requests/seconds."}}
}},"required":["dialect","allowed","why","explanation","error","line","rule","rule_allows","pattern","group_lines","compared","crawl_delay","request_rate"],"additionalProperties":false}}}}
}},"required":["url","user_agent","verdict","agree","explanation","answers"],"additionalProperties":false}}}},
"lint":{{"type":["object","null"],"description":"null when lint is false. warnings and notes count every finding; at most {MAX_LINT} are listed, in line order.","properties":{{"warnings":{{"type":"integer"}},"notes":{{"type":"integer"}},"findings":{{"type":"array","items":{{"type":"object","properties":{{"id":{{"type":"string"}},"line":{{"type":"integer","description":"Google's line numbering; 0 for the whole file."}},"severity":{{"type":"string","enum":["warning","note"]}},"message":{{"type":"string"}}}},"required":["id","line","severity","message"],"additionalProperties":false}}}}}},"required":["warnings","notes","findings"],"additionalProperties":false}},
"notes":{{"type":"array","description":"Problems with the question rather than the file: a crawler name that is not a product token, URLs that are not percent-encoded or name different hosts, Googlebot's size limit.","items":{{"type":"object","properties":{{"id":{{"type":"string","enum":["agent-not-token","url-not-encoded","hosts-differ","googlebot-500kib"]}},"message":{{"type":"string"}}}},"required":["id","message"],"additionalProperties":false}}}}
}},"required":["source","dialects","results","lint","notes"],"additionalProperties":false}}"#
    );
    Tool::new(
        "robots_check",
        "May this crawler fetch this URL under robots.txt",
        "Answers whether a crawler may fetch each URL under a robots.txt file, the way Googlebot (google/robotstxt, the RFC 9309 reference parser) and each CPython urllib.robotparser release line (used by many crawlers and SEO tools) actually decide it, with the line that decided and whether the readers disagree. Call it before writing, reviewing or debugging robots.txt (blocking AI crawlers such as GPTBot or ClaudeBot, \"is this page blocked for Google?\") instead of reasoning it out: Google takes the longest matching rule and lets Allow win ties, Python before 3.13.14 takes the first matching rule and has no wildcards, `Disallow: /private` also blocks /private-notes, and a group that names a crawler replaces the `*` group for it entirely. Reads the project's robots.txt (or the text given) and does not fetch anything; also lints the lines the readers read differently.",
        &input,
        robots_handler,
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

// ---------------------------------------------------------------------------
// the robots.txt to read
// ---------------------------------------------------------------------------

/// The robots.txt body and the root-relative path it came from.
fn load(args: &Json) -> Result<(Vec<u8>, Option<String>), String> {
    let text = get_str(args, "robots");
    let path = get_str(args, "path");
    if text.is_some() && path.is_some() {
        return Err("give either robots (the text) or path (a file in the project), not both".into());
    }
    if let Some(t) = text {
        return Ok((t.as_bytes().to_vec(), None));
    }
    let root = Root::from_args(args)?;
    if let Some(p) = path {
        let rp = root.resolve(p)?;
        if rp.rel.is_empty() || rp.trailing_slash {
            return Err(format!("{p}: give the robots.txt file, not a directory"));
        }
        return match read_file(&root.abs(&rp), true) {
            Ok(Some(body)) => Ok((body, Some(rp.rel))),
            Ok(None) => Err(format!("{p}: no such file under {}", root.dir.display())),
            Err(e) => Err(format!("{p}: {e}")),
        };
    }
    let mut found = Vec::new();
    for cand in SEARCH {
        if let Ok(rp) = root.resolve(cand) {
            if root.abs(&rp).is_file() {
                found.push(rp);
            }
        }
    }
    match found.len() {
        1 => {
            let rp = found.pop().expect("one");
            match read_file(&root.abs(&rp), true) {
                Ok(Some(body)) => Ok((body, Some(rp.rel))),
                Ok(None) => Err(format!("{}: cannot read it", rp.rel)),
                Err(e) => Err(format!("{}: {e}", rp.rel)),
            }
        }
        0 => {
            let generators: Vec<&str> =
                GENERATORS.iter().copied().filter(|g| root.resolve(g).is_ok_and(|rp| root.abs(&rp).is_file())).collect();
            if let Some(g) = generators.first() {
                Err(format!(
                    "this project has no static robots.txt; {g} generates it when the site is built or served. Build or run the site and pass the text it serves at /robots.txt as robots."
                ))
            } else {
                Err(format!(
                    "no robots.txt found under {} (looked for {}); pass path, or the text as robots",
                    root.dir.display(),
                    SEARCH.join(", ")
                ))
            }
        }
        _ => Err(format!(
            "found {} robots.txt files ({}); pass path to choose the one the site serves",
            found.len(),
            found.iter().map(|r| r.rel.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// The readers asked, in [`Dialect::ALL`] order.
fn dialects(args: &Json) -> Result<Vec<Dialect>, String> {
    let names = get_strings(args, "dialects");
    if names.is_empty() {
        return Ok(Dialect::ALL.to_vec());
    }
    let mut chosen = Vec::new();
    for name in names {
        match Dialect::from_name(name) {
            Some(d) => chosen.push(d),
            None => return Err(format!("unknown dialect {name:?}")),
        }
    }
    Ok(Dialect::ALL.into_iter().filter(|d| chosen.contains(d)).collect())
}

// ---------------------------------------------------------------------------
// explanations
// ---------------------------------------------------------------------------

fn why_name(w: &Why) -> &'static str {
    match w {
        Why::Rule => "rule",
        Why::NoMatchingRule => "no_matching_rule",
        Why::NamedGroupWithoutMatch => "named_group_without_match",
        Why::NoGroup => "no_group",
        Why::RobotsTxt => "robots_txt",
        Why::Error(_) => "error",
    }
}

fn quote(text: &str) -> String {
    let t = text.trim();
    if t.chars().count() > MAX_QUOTE {
        let cut: String = t.chars().take(MAX_QUOTE).collect();
        format!("`{cut}…`")
    } else {
        format!("`{t}`")
    }
}

fn line_list(lines: &[u32]) -> String {
    lines.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ")
}

fn agent_shown(agent: &str) -> String {
    if agent.is_empty() { "the empty user-agent".into() } else { agent.to_string() }
}

/// The deciding rule's text, as that reader numbers its lines.
fn rule_text(a: &Answer, body: &[u8]) -> Option<String> {
    let r = a.rule.as_ref()?;
    robotsguard::line_text(body, a.dialect, r.line).map(|t| t.trim().to_string())
}

/// Why one reader answered as it did, in a phrase.
fn explain(a: &Answer, body: &[u8], agent: &str) -> String {
    match &a.why {
        Why::Rule => {
            let r = a.rule.as_ref().expect("a rule decided");
            let text = rule_text(a, body).unwrap_or_default();
            let mut out = format!("line {} {}", r.line, quote(&text));
            if a.dialect == Dialect::Google && r.pattern.ends_with('$') && !text.contains(r.pattern.as_str()) {
                out.push_str(&format!(
                    ", read as `{}`: Google also allows the directory of an Allow rule for index.htm",
                    r.pattern
                ));
            }
            out
        }
        Why::NoMatchingRule if a.group_lines.is_empty() => "no rule matches".into(),
        Why::NoMatchingRule => format!("no rule of the group at line {} matches", line_list(&a.group_lines)),
        Why::NamedGroupWithoutMatch => format!(
            "a group names {} (line {}), so `*` groups do not apply to it, and none of its rules matches",
            agent_shown(agent),
            line_list(&a.group_lines)
        ),
        Why::NoGroup => format!("no group applies to {}", agent_shown(agent)),
        Why::RobotsTxt => "/robots.txt itself is always allowed".into(),
        Why::Error(e) => (*e).to_string(),
    }
}

fn verb(allowed: Option<bool>, many: bool) -> &'static str {
    match (allowed, many) {
        (Some(true), false) => "allows",
        (Some(true), true) => "allow",
        (Some(false), false) => "disallows",
        (Some(false), true) => "disallow",
        (None, _) => "cannot answer",
    }
}

/// One sentence for one URL and crawler over every reader's answer.
fn explain_pair(url: &str, agent: &str, answers: &[Answer], explanations: &[String]) -> String {
    // Group readers by (verdict, reason), in order of first appearance.
    let mut groups: Vec<(Option<bool>, &str, Vec<&'static str>)> = Vec::new();
    for (a, e) in answers.iter().zip(explanations) {
        match groups.iter_mut().find(|(al, ex, _)| *al == a.allowed && *ex == e.as_str()) {
            Some(g) => g.2.push(a.dialect.name()),
            None => groups.push((a.allowed, e.as_str(), vec![a.dialect.name()])),
        }
    }
    let shown = if url.is_empty() { "the empty URL" } else { url };
    let agree = answers.windows(2).all(|w| w[0].allowed == w[1].allowed);
    if agree {
        let allowed = answers[0].allowed;
        // "Every reader" takes a singular verb too.
        let who = if answers.len() == 1 { answers[0].dialect.name() } else { "Every reader" };
        let what = match allowed {
            None => format!("{who} {} for {shown}", verb(None, false)),
            Some(_) => format!("{who} {} {shown} for {}", verb(allowed, false), agent_shown(agent)),
        };
        if groups.len() == 1 {
            return format!("{what}: {}.", groups[0].1);
        }
        let parts: Vec<String> = groups.iter().map(|(_, e, names)| format!("{}: {e}", names.join(", "))).collect();
        return format!("{what} ({}).", parts.join("; "));
    }
    let parts: Vec<String> = groups
        .iter()
        .map(|(al, e, names)| {
            let v = verb(*al, names.len() > 1);
            match al {
                None => format!("{} {v} ({e})", names.join(", ")),
                Some(_) => format!("{} {v} it ({e})", names.join(", ")),
            }
        })
        .collect();
    format!("The readers disagree on {shown} for {}: {}.", agent_shown(agent), parts.join("; "))
}

fn answer_json(a: &Answer, explanation: String, body: &[u8]) -> Json {
    let rule = a.rule.as_ref();
    obj(vec![
        ("dialect", s(a.dialect.name())),
        ("allowed", a.allowed.map_or(null(), b)),
        ("why", s(why_name(&a.why))),
        ("explanation", s(explanation)),
        ("error", match &a.why {
            Why::Error(e) => s(*e),
            _ => null(),
        }),
        ("line", rule.map_or(null(), |r| n(r.line as usize))),
        ("rule", opt_s(rule_text(a, body))),
        ("rule_allows", rule.map_or(null(), |r| b(r.allow))),
        ("pattern", opt_s(rule.map(|r| r.pattern.clone()))),
        ("group_lines", arr(a.group_lines.iter().map(|&l| n(l as usize)).collect())),
        ("compared", s(&a.compared)),
        ("crawl_delay", opt_s(a.crawl_delay.clone())),
        ("request_rate", opt_s(a.request_rate.clone())),
    ])
}

// ---------------------------------------------------------------------------
// notes about the question
// ---------------------------------------------------------------------------

/// `url` with every byte outside printable ASCII percent-encoded, as a
/// crawler requests it; `None` when nothing needs encoding.
pub fn percent_encoded(url: &str) -> Option<String> {
    if url.bytes().all(|c| (0x21..0x7F).contains(&c)) {
        return None;
    }
    let mut out = String::new();
    for c in url.bytes() {
        if (0x21..0x7F).contains(&c) {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    Some(out)
}

/// `scheme://host[:port]` of an absolute URL, lower-cased.
fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.is_empty() || !scheme.bytes().all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c)) {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    Some(format!("{}://{}", scheme.to_ascii_lowercase(), host.to_ascii_lowercase()))
}

fn note(id: &str, message: String) -> Json {
    obj(vec![("id", s(id)), ("message", s(message))])
}

fn notes(
    urls: &[&str],
    agents: &[&str],
    chosen: &[Dialect],
    truncated: bool,
    bytes: usize,
) -> (Vec<Json>, Vec<String>) {
    let mut out = Vec::new();
    let mut said = Vec::new();
    let mut add = |id: &str, message: String| {
        said.push(message.clone());
        out.push(note(id, message));
    };
    let google = chosen.contains(&Dialect::Google);
    if google {
        for agent in agents {
            if google::is_valid_user_agent_to_obey(agent.as_bytes()) {
                continue;
            }
            if agent.is_empty() {
                add(
                    "agent-not-token",
                    "The empty user-agent is not a crawler name: Google matches it with no named group, so only `*` groups apply. Pass a crawler's product token such as Googlebot.".into(),
                );
                continue;
            }
            let token = String::from_utf8_lossy(google::extract_user_agent(agent.as_bytes())).into_owned();
            let suggest = if !token.is_empty() && !agent.contains(' ') { token } else { "Googlebot".into() };
            add(
                "agent-not-token",
                format!(
                    "{agent} is not a product token: Google compares the whole string with each group's User-agent name, so no named group matches it and only `*` groups apply. Pass the crawler's token (letters, `-` and `_`), such as {suggest}."
                ),
            );
        }
    }
    for url in urls {
        if let Some(enc) = percent_encoded(url) {
            add(
                "url-not-encoded",
                format!(
                    "{url} has characters that crawlers send percent-encoded. Google compared the bytes as given; the URL a crawler requests is {enc}, so check that too."
                ),
            );
        }
    }
    let mut origins: Vec<String> = Vec::new();
    for o in urls.iter().filter_map(|u| origin(u)) {
        if !origins.contains(&o) {
            origins.push(o);
        }
    }
    if origins.len() > 1 {
        add(
            "hosts-differ",
            format!(
                "The URLs name {} different hosts ({}). A robots.txt governs only URLs on the protocol, host and port it is served from; each path was checked as if this file were that host's.",
                origins.len(),
                origins.join(", ")
            ),
        );
    }
    if truncated && google {
        add(
            "googlebot-500kib",
            format!(
                "The file is {bytes} bytes and Googlebot reads only the first 500 KiB ({} bytes); google ignored the rest (googlebot_size_limit: false reads it all).",
                google::GOOGLEBOT_MAX_BYTES
            ),
        );
    }
    (out, said)
}

// ---------------------------------------------------------------------------
// robots_check
// ---------------------------------------------------------------------------

/// Up to this many URL × crawler pairs, the summary has a sentence for each.
const SUMMARY_SENTENCES: usize = 5;

fn pair_name(url: &str, agent: &str) -> String {
    format!("{} for {}", if url.is_empty() { "the empty URL" } else { url }, agent_shown(agent))
}

/// The first five items and how many more.
fn some(items: &[String]) -> String {
    let mut shown: Vec<String> = items.iter().take(5).cloned().collect();
    if items.len() > 5 {
        shown.push(format!("{} more", items.len() - 5));
    }
    shown.join(", ")
}

fn robots_handler(args: &Json) -> ToolResult {
    let chosen = match dialects(args) {
        Ok(d) => d,
        Err(e) => return tool_error(e),
    };
    let urls = get_strings(args, "urls");
    let mut agents = get_strings(args, "user_agents");
    if get_array(args, "user_agents").is_empty() {
        agents = vec!["Googlebot"];
    }
    if urls.len() * agents.len() > MAX_PAIRS {
        return tool_error(format!(
            "{} URLs × {} crawlers is {} checks; at most {MAX_PAIRS} per call",
            urls.len(),
            agents.len(),
            urls.len() * agents.len()
        ));
    }
    let (body, path) = match load(args) {
        Ok(x) => x,
        Err(e) => return tool_error(e),
    };
    let size_limit = get_bool(args, "googlebot_size_limit").unwrap_or(true);
    let truncated = size_limit && body.len() > google::GOOGLEBOT_MAX_BYTES;

    // Parse once per reader.
    let google_lines = chosen.contains(&Dialect::Google).then(|| {
        let cut = if truncated { &body[..google::GOOGLEBOT_MAX_BYTES] } else { &body[..] };
        google::parse(cut)
    });
    let parsed: Vec<(Dialect, Option<python::Parsed>)> = chosen
        .iter()
        .map(|&d| match d {
            Dialect::Google => (d, None),
            Dialect::Python(v) => (d, Some(python::parse(&body, v))),
        })
        .collect();

    let mut results = Vec::new();
    let mut sentences = Vec::new();
    let (mut all_allowed, mut all_disallowed, mut errors) = (0usize, 0usize, 0usize);
    let mut disagree: Vec<String> = Vec::new();
    let mut blocked: Vec<String> = Vec::new();
    for url in &urls {
        for agent in &agents {
            let answers: Vec<Answer> = parsed
                .iter()
                .map(|(d, p)| match (d, p) {
                    (Dialect::Google, _) => robotsguard::answer_google(
                        google_lines.as_deref().expect("parsed for google"),
                        agent,
                        url,
                        truncated,
                    ),
                    (_, Some(p)) => robotsguard::answer_python(p, agent, url),
                    (_, None) => unreachable!("every Python reader is parsed"),
                })
                .collect();
            let explanations: Vec<String> = answers.iter().map(|a| explain(a, &body, agent)).collect();
            let agree = answers.windows(2).all(|w| w[0].allowed == w[1].allowed);
            let verdict = match (agree, answers[0].allowed) {
                (false, _) => {
                    disagree.push(pair_name(url, agent));
                    "readers_disagree"
                }
                (true, Some(true)) => {
                    all_allowed += 1;
                    "allowed"
                }
                (true, Some(false)) => {
                    all_disallowed += 1;
                    blocked.push(pair_name(url, agent));
                    "disallowed"
                }
                (true, None) => {
                    errors += 1;
                    "error"
                }
            };
            let sentence = explain_pair(url, agent, &answers, &explanations);
            sentences.push(sentence.clone());
            let answers_json: Vec<Json> =
                answers.iter().zip(explanations).map(|(a, e)| answer_json(a, e, &body)).collect();
            results.push(obj(vec![
                ("url", s(*url)),
                ("user_agent", s(*agent)),
                ("verdict", s(verdict)),
                ("agree", b(agree)),
                ("explanation", s(sentence)),
                ("answers", arr(answers_json)),
            ]));
        }
    }

    let lint_json = if get_bool(args, "lint").unwrap_or(true) {
        let findings = lint::lint(&body);
        let warnings = findings.iter().filter(|f| f.severity == Severity::Warning).count();
        let listed: Vec<Json> = findings
            .iter()
            .take(MAX_LINT)
            .map(|f| {
                obj(vec![
                    ("id", s(f.id)),
                    ("line", n(f.line as usize)),
                    ("severity", s(f.severity.name())),
                    ("message", s(&f.message)),
                ])
            })
            .collect();
        Some((warnings, findings.len() - warnings, listed))
    } else {
        None
    };
    let (notes_json, note_text) = notes(&urls, &agents, &chosen, truncated, body.len());

    // The summary: each answer when there are few, else the counts.
    let mut summary = String::new();
    if let Some(p) = &path {
        summary.push_str(&format!("{p}: "));
    }
    if results.len() <= SUMMARY_SENTENCES {
        summary.push_str(&sentences.join(" "));
    } else {
        let who = if chosen.len() == 1 { chosen[0].name() } else { "every reader" };
        let mut parts = Vec::new();
        if all_allowed > 0 {
            parts.push(format!("{all_allowed} allowed by {who}"));
        }
        if all_disallowed > 0 {
            parts.push(format!("{all_disallowed} disallowed by {who} ({})", some(&blocked)));
        }
        if !disagree.is_empty() {
            parts.push(format!("{} where the readers disagree ({})", disagree.len(), some(&disagree)));
        }
        if errors > 0 {
            parts.push(format!("{errors} no reader could answer"));
        }
        summary.push_str(&format!(
            "{} ({} × {}): {}.",
            plural(results.len(), "check", "checks"),
            plural(urls.len(), "URL", "URLs"),
            plural(agents.len(), "crawler", "crawlers"),
            parts.join(", ")
        ));
    }
    if let Some((w, nn, _)) = &lint_json {
        if w + nn > 0 {
            summary.push_str(&format!(
                " Lint: {} and {} about lines the readers read differently.",
                plural(*w, "warning", "warnings"),
                plural(*nn, "note", "notes")
            ));
        }
    }
    for t in note_text {
        summary.push(' ');
        summary.push_str(&t);
    }

    let structured = obj(vec![
        (
            "source",
            obj(vec![("path", opt_s(path)), ("bytes", n(body.len())), ("googlebot_truncated", b(truncated))]),
        ),
        (
            "dialects",
            arr(chosen.iter().map(|d| obj(vec![("name", s(d.name())), ("covers", s(d.covers()))])).collect()),
        ),
        ("results", arr(results)),
        (
            "lint",
            match lint_json {
                Some((w, nn, listed)) => obj(vec![("warnings", n(w)), ("notes", n(nn)), ("findings", arr(listed))]),
                None => null(),
            },
        ),
        ("notes", arr(notes_json)),
    ]);
    ToolResult::ok(summary, structured)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding() {
        assert_eq!(percent_encoded("/a/b?c=d"), None);
        assert_eq!(percent_encoded("/한").as_deref(), Some("/%ED%95%9C"));
        assert_eq!(percent_encoded("/a b").as_deref(), Some("/a%20b"));
    }

    #[test]
    fn origins() {
        assert_eq!(origin("https://Example.com/a").as_deref(), Some("https://example.com"));
        assert_eq!(origin("http://u@h:8080?x").as_deref(), Some("http://h:8080"));
        assert_eq!(origin("/a://b"), None);
        assert_eq!(origin("/a"), None);
    }

    #[test]
    fn quoting() {
        assert_eq!(quote("  Disallow: /x  "), "`Disallow: /x`");
        let long = "a".repeat(MAX_QUOTE + 5);
        assert!(quote(&long).ends_with("…`"));
    }
}
