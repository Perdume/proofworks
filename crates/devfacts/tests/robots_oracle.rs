//! robots_check against the real readers.
//!
//! - recorded: every file and query of robotsguard's oracle corpus
//!   (crates/robotsguard/tests/data/oracle.txt: answers of google/robotstxt at
//!   its pinned commit and of five pinned CPython interpreters) goes through
//!   the tool, half of the files as `robots` text and the rest (every file
//!   that is not UTF-8 among them) as `path` on disk. Every reader's verdict,
//!   Google's deciding line and named-group flag, Python's errors,
//!   crawl_delay() and request_rate() must equal the record.
//! - live: fresh random files and queries through the tool and through the
//!   python3 on PATH (its urllib.robotparser, `read()` fed by a stub
//!   urlopen), compared on the dialect that stands for that release.
//!   DEVFACTS_ORACLE_SEED and DEVFACTS_ROBOTS_FILES change the seed and size
//!   (`make verify-full`).

mod common;
use common::*;
use std::collections::BTreeMap;
use std::process::{Command, Stdio};

/// The output columns of the record, in order: google, then these readers.
const RECORDED_PY: [&str; 5] = ["python3.12", "python3.13.8", "python3.13.15", "python3.14.1", "python3.14.5"];

/// record.py's encoding: %XX for every byte outside 0x21..0x7E and for '%'.
fn unpct(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// One server for many calls; every structured result is checked against
/// the output schema.
struct Caller {
    server: mcpserve::Server,
    schema: Json,
}

impl Caller {
    fn new() -> Caller {
        let server = devfacts::server();
        let schema = server.tools().iter().find(|t| t.name == "robots_check").unwrap().output_schema.clone().unwrap();
        Caller { server, schema }
    }

    fn call(&self, args: Json) -> Json {
        let r = match self.server.call("robots_check", &args) {
            Ok(r) => r,
            Err(_) => panic!("robots_check is registered"),
        };
        assert!(!r.is_error, "robots_check failed: {}", r.summary);
        let v = r.structured.unwrap();
        if let Err(e) = mcpserve::schema::validate(&self.schema, &v) {
            panic!("result does not match the output schema: {e}");
        }
        v
    }
}

fn answer<'a>(result: &'a Json, dialect: &str) -> &'a Json {
    arr_of(result, "answers").iter().find(|a| str_of(a, "dialect") == dialect).unwrap()
}

fn opt_str(v: &Json, key: &str) -> Option<String> {
    match get(v, key) {
        Some(Json::String(t)) => Some(t.clone()),
        _ => None,
    }
}

/// A Python answer in py_probe.py's notation: `A <delay> <rate>`,
/// `D <delay> <rate>`, `E ValueError` (can_fetch raised) or `E read`.
fn py_notation(a: &Json) -> String {
    match get(a, "allowed") {
        Some(Json::Bool(allowed)) => format!(
            "{} {} {}",
            if *allowed { "A" } else { "D" },
            opt_str(a, "crawl_delay").unwrap_or_else(|| "-".into()),
            opt_str(a, "request_rate").unwrap_or_else(|| "-".into())
        ),
        _ if str_of(a, "error").starts_with("can_fetch()") => "E ValueError".into(),
        _ => "E read".into(),
    }
}

/// Google's answer as the record has it, `<allowed> <matching line> <named
/// group seen>`, rebuilt from the tool's fields. The record's matching line
/// also names a priority-0 rule (an empty pattern) that decides nothing; the
/// tool reports a line only for a rule that decided, so the line is compared
/// only then. A named group without a matching rule must be reported as such,
/// and only then.
fn google_notation(a: &Json, recorded: &str) -> String {
    let rec: Vec<&str> = recorded.split(' ').collect();
    let allowed = bool_of(a, "allowed") as u8;
    let (line, seen) = match str_of(a, "why") {
        "rule" => (num_of(a, "line").to_string(), rec[2].to_string()),
        "named_group_without_match" => (rec[1].to_string(), "1".to_string()),
        "no_matching_rule" | "no_group" => (rec[1].to_string(), "0".to_string()),
        other => (rec[1].to_string(), format!("why={other}")),
    };
    format!("{allowed} {line} {seen}")
}

#[test]
fn recorded_oracles_through_the_tool() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../robotsguard/tests/data/oracle.txt");
    let text = std::fs::read_to_string(path).expect("robotsguard's oracle corpus");
    let dir = tmpdir("robots-corpus");
    let caller = Caller::new();

    // (body, [(agent, url, recorded columns)])
    type Query = (String, String, Vec<String>);
    let mut files: Vec<(Vec<u8>, Vec<Query>)> = Vec::new();
    for rec in text.lines() {
        let cols: Vec<&str> = rec.split('\t').collect();
        assert_eq!(cols.len(), 7, "{rec}");
        if let Some(h) = cols[0].strip_prefix("F ") {
            files.push((unpct(h), Vec::new()));
        } else {
            let mut it = cols[0][2..].split(' ');
            let agent = String::from_utf8(unpct(it.next().unwrap())).unwrap();
            let url = String::from_utf8(unpct(it.next().unwrap_or(""))).unwrap();
            files.last_mut().unwrap().1.push((agent, url, cols[1..].iter().map(|c| c.to_string()).collect()));
        }
    }

    let (mut queries, mut as_path, mut disagree, mut calls) = (0usize, 0usize, 0usize, 0usize);
    let mut mismatches: Vec<String> = Vec::new();
    for (k, (body, qs)) in files.iter().enumerate() {
        let source: Vec<(&str, Json)> = match std::str::from_utf8(body) {
            Ok(t) if k % 2 == 0 => vec![("robots", s(t))],
            _ => {
                let name = format!("robots-{k}.txt");
                write(&dir, &name, body);
                as_path += 1;
                vec![("root", s(dir.to_string_lossy())), ("path", s(name))]
            }
        };
        // One call per crawler, its URLs in record order.
        let mut by_agent: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, q) in qs.iter().enumerate() {
            by_agent.entry(q.0.as_str()).or_default().push(i);
        }
        for (agent, idx) in by_agent {
            for chunk in idx.chunks(devfacts::tools::robots::MAX_PAIRS) {
                let mut args = source.clone();
                args.push(("urls", arr(chunk.iter().map(|&i| s(&qs[i].1)).collect())));
                args.push(("user_agents", arr(vec![s(agent)])));
                args.push(("googlebot_size_limit", b(false)));
                args.push(("lint", b(calls % 7 == 0)));
                let v = caller.call(obj(args));
                calls += 1;
                let results = arr_of(&v, "results");
                assert_eq!(results.len(), chunk.len());
                for (r, &i) in results.iter().zip(chunk) {
                    let (agent, url, want) = &qs[i];
                    queries += 1;
                    assert_eq!(str_of(r, "url"), url);
                    let mut got = vec![google_notation(answer(r, "google"), &want[0])];
                    got.extend(RECORDED_PY.iter().map(|d| py_notation(answer(r, d))));
                    if !bool_of(r, "agree") {
                        disagree += 1;
                    }
                    for (c, (g, w)) in got.iter().zip(want).enumerate() {
                        if g != w && mismatches.len() < 20 {
                            let who = if c == 0 { "google" } else { RECORDED_PY[c - 1] };
                            mismatches.push(format!(
                                "file {k} agent {agent:?} url {url:?} {who}: tool {g:?}, recorded {w:?}"
                            ));
                        }
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(mismatches.is_empty(), "robots_check differs from the record:\n{}", mismatches.join("\n"));
    assert!(files.len() > 4000 && queries > 27_000, "{} files, {queries} queries", files.len());
    println!(
        "oracle: robots_check = the recorded answers of google/robotstxt and CPython 3.12.13, 3.13.13, 3.13.18, 3.14.4, 3.14.6 \
         on {} files ({as_path} read from disk), {queries} queries ({disagree} where the readers disagree), {calls} calls",
        files.len()
    );
}

// ---------------------------------------------------------------------------
// live: the python3 on PATH
// ---------------------------------------------------------------------------

const PROBE: &str = r#"
import sys, urllib.request, urllib.robotparser
class R:
    def __init__(self, b): self.b = b
    def read(self): return self.b
cur = None
for line in sys.stdin:
    kind, _, rest = line.rstrip('\n').partition(' ')
    if kind == 'F':
        body = bytes.fromhex(rest.strip())
        urllib.request.urlopen = lambda url, body=body: R(body)
        rp = urllib.robotparser.RobotFileParser('http://example.com/robots.txt')
        try:
            rp.read()
        except Exception as e:
            cur = None
            continue
        cur = rp
    else:
        a, _, u = rest.partition(' ')
        if cur is None:
            print('E read'); continue
        agent = bytes.fromhex(a).decode('utf-8'); url = bytes.fromhex(u.strip()).decode('utf-8')
        try:
            ok = cur.can_fetch(agent, url)
        except Exception as e:
            print('E ' + type(e).__name__); continue
        d = cur.crawl_delay(agent); r = cur.request_rate(agent)
        print('%s %s %s' % ('A' if ok else 'D', '-' if d is None else d, '-' if r is None else '%d/%d' % (r.requests, r.seconds)))
"#;

/// The dialect that stands for a CPython release (robotsguard's table);
/// None for releases it does not claim (3.13.14 differs from 3.13.15+ on
/// non-ASCII Crawl-delay digits, which the generator does not avoid).
fn dialect_of(major: u32, minor: u32, micro: u32) -> Option<&'static str> {
    match (major, minor, micro) {
        (3, 12, _) | (3, 13, 0..=7) | (3, 14, 0) => Some("python3.12"),
        (3, 13, 8..=13) => Some("python3.13.8"),
        (3, 13, 15..) => Some("python3.13.15"),
        (3, 14, 1..=4) => Some("python3.14.1"),
        (3, 14, 5..) => Some("python3.14.5"),
        _ => None,
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

const KEYS_AGENT: &[&str] = &["User-agent", "user-agent", "USER-AGENT", "Useragent", "User agent"];
const KEYS_RULE: &[&str] = &["Allow", "allow", "Disallow", "disallow", "DISALLOW", "Dissallow", "Disalow"];
const KEYS_OTHER: &[&str] = &["Crawl-delay", "crawl-delay", "Request-rate", "Sitemap", "Noindex", "Host"];
const FILE_AGENTS: &[&str] =
    &["*", "*", "*", "Googlebot", "googlebot", "GPTBot", "Bingbot", "Googlebot-Image", "* foo", "", "bot", "FooBot/1.0", "ClaudeBot"];
const PATTERNS: &[&str] = &[
    "/", "", "/private", "/private/", "/*.html", "/*.html$", "/a$", "/fish*", "/*?", "/p%41th", "/%7Ea", "/~a", "/한",
    "/a b", "/index.htm", "/dir/index.html", "*", "/$", "/*/x", "/a%2Fb", "/A", "/a?b=c", "/private/public", "/a", "/p",
    "/x", "/a/", "/*", "/private/*.html",
];
const DELAYS: &[&str] = &["1", "2.5", "10", "x", "0", " 3 ", "1e3", "-1"];
const RATES: &[&str] = &["1/10", "3/1", "x/y", "1/0", "2/5s"];
const QUERY_AGENTS: &[&str] = &[
    "Googlebot", "googlebot", "GPTBot", "Bingbot", "Googlebot-Image", "FooBot", "ClaudeBot",
    "Mozilla/5.0 (compatible; Googlebot/2.1)", "bot", "",
];
const URLS: &[&str] = &[
    "/", "/private", "/private/a.html", "/private-notes", "/a", "/a.html", "/fish/salmon", "/p%41th", "/pAth",
    "https://example.com/private/x?y=1", "/x?y", "/index.html", "", "/%7Ea", "/~a", "/한", "/%ED%95%9C", "/a%20b",
    "/a b", "http://[::1/x", "/a#frag", "/dir/", "/a/x", "/A", "/a?b=c", "/private/public/x", "/robots.txt",
    "/a%2Fb", "/a/b",
];

fn random_file(rng: &mut Rng) -> Vec<u8> {
    let eol = match rng.below(10) {
        0 => "\r\n",
        1 => "\r",
        _ => "\n",
    };
    let mut out = String::new();
    if rng.chance(5) {
        out.push('\u{feff}');
    }
    for _ in 0..1 + rng.below(4) {
        for _ in 0..1 + rng.below(2) {
            out.push_str(&format!("{}: {}{eol}", rng.pick(KEYS_AGENT), rng.pick(FILE_AGENTS)));
        }
        for _ in 0..1 + rng.below(5) {
            let key = rng.pick(KEYS_RULE);
            let sep = *rng.pick(&[": ", ":", " : ", " "]);
            out.push_str(&format!("{key}{sep}{}", rng.pick(PATTERNS)));
            if rng.chance(10) {
                out.push_str(" # comment");
            }
            out.push_str(eol);
            if rng.chance(8) {
                out.push_str(eol);
            }
        }
        if rng.chance(25) {
            let key = rng.pick(KEYS_OTHER);
            let value = match *key {
                "Crawl-delay" | "crawl-delay" => rng.pick(DELAYS).to_string(),
                "Request-rate" => rng.pick(RATES).to_string(),
                "Sitemap" => "https://example.com/sitemap.xml".to_string(),
                _ => "x".to_string(),
            };
            out.push_str(&format!("{key}: {value}{eol}"));
        }
        if rng.chance(70) {
            out.push_str(eol);
        }
        if rng.chance(10) {
            out.push_str(&format!("# a comment{eol}"));
        }
    }
    let mut bytes = out.into_bytes();
    if rng.chance(3) {
        bytes.push(0xFF); // not UTF-8
    }
    bytes
}

#[test]
fn live_python_robotparser() {
    let version = Command::new("python3")
        .args(["-I", "-c", "import sys; print(*sys.version_info[:3])"])
        .output()
        .expect("python3 must be on PATH for the README examples and this oracle");
    let v: Vec<u32> = String::from_utf8(version.stdout).unwrap().split_whitespace().map(|x| x.parse().unwrap()).collect();
    let Some(dialect) = dialect_of(v[0], v[1], v[2]) else {
        println!("oracle: skipped live robotparser check: CPython {}.{}.{} is not one robotsguard claims", v[0], v[1], v[2]);
        return;
    };
    let seed: u64 = std::env::var("DEVFACTS_ORACLE_SEED").ok().and_then(|x| x.parse().ok()).unwrap_or(20261209);
    let count: usize = std::env::var("DEVFACTS_ROBOTS_FILES").ok().and_then(|x| x.parse().ok()).unwrap_or(400);
    let mut rng = Rng::new(seed ^ 0x726f626f7473);
    let mut cases: Vec<(Vec<u8>, Vec<&str>, Vec<&str>)> = Vec::new();
    let mut input = String::new();
    for _ in 0..count {
        let body = random_file(&mut rng);
        let urls: Vec<&str> = (0..6).map(|_| *rng.pick(URLS)).collect();
        let agents: Vec<&str> = (0..2).map(|_| *rng.pick(QUERY_AGENTS)).collect();
        input.push_str(&format!("F {}\n", hex(&body)));
        for u in &urls {
            for a in &agents {
                input.push_str(&format!("Q {} {}\n", hex(a.as_bytes()), hex(u.as_bytes())));
            }
        }
        cases.push((body, urls, agents));
    }
    let dir = tmpdir("robots-live");
    std::fs::write(dir.join("probe.py"), PROBE).unwrap();
    // The records go in from a file, so a large run cannot fill both pipes.
    std::fs::write(dir.join("records.txt"), &input).unwrap();
    let out = Command::new("python3")
        .arg("-I")
        .arg(dir.join("probe.py"))
        .stdin(Stdio::from(std::fs::File::open(dir.join("records.txt")).unwrap()))
        .output()
        .unwrap();
    assert!(out.status.success(), "probe failed: {}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).unwrap();
    let mut python = text.lines();

    let caller = Caller::new();
    let (mut queries, mut disallowed, mut errors) = (0usize, 0usize, 0usize);
    let mut mismatches = Vec::new();
    for (k, (body, urls, agents)) in cases.iter().enumerate() {
        let name = format!("r{k}.txt");
        write(&dir, &name, body);
        let v = caller.call(obj(vec![
            ("root", s(dir.to_string_lossy())),
            ("path", s(&name)),
            ("urls", arr(urls.iter().map(|u| s(*u)).collect())),
            ("user_agents", arr(agents.iter().map(|a| s(*a)).collect())),
            ("dialects", arr(vec![s(dialect)])),
        ]));
        for r in arr_of(&v, "results") {
            queries += 1;
            let want = python.next().expect("one probe line per query");
            let got = py_notation(&arr_of(r, "answers")[0]);
            disallowed += got.starts_with('D') as usize;
            errors += got.starts_with('E') as usize;
            if got != want && mismatches.len() < 20 {
                mismatches.push(format!(
                    "file {k} {:?} agent {:?} url {:?}: tool {got:?}, python {want:?}",
                    String::from_utf8_lossy(body),
                    str_of(r, "user_agent"),
                    str_of(r, "url")
                ));
            }
        }
    }
    assert!(python.next().is_none(), "the probe printed more lines than there are queries");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(mismatches.is_empty(), "robots_check ({dialect}) differs from CPython {}.{}.{}:\n{}", v[0], v[1], v[2], mismatches.join("\n"));
    println!(
        "oracle: robots_check {dialect} = CPython {}.{}.{} urllib.robotparser on {count} fresh files, {queries} queries \
         ({disallowed} disallowed, {errors} raise), seed {seed}",
        v[0], v[1], v[2]
    );
}
