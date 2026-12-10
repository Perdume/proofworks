//! `verdiff pep440 ...`: PEP 440 specifiers and ordering from the command line.
//! Included by src/bin/verdiff.rs (`#[path]`), not part of the no_std library.

use std::io::{BufRead, IsTerminal};
use std::process::exit;

use verdiff::pep440::{Pep440, SpecifierSet, Verdict, compare, parse, ranges};

pub const USAGE: &str = "\
verdiff pep440 - PEP 440 version specifiers and ordering, as pip 26.3 and
Python packaging 26.3 read them (checked against packaging on 70k cases)

usage:
  verdiff pep440 match [--pre|--no-pre] [--json] SPECIFIERS VERSION...
  verdiff pep440 filter [--pre|--no-pre] [--json] SPECIFIERS [VERSION...]
  verdiff pep440 range [--pre|--no-pre] [--json] SPECIFIERS
  verdiff pep440 compare [--json] VERSION VERSION

SPECIFIERS is a comma-separated set such as '>=1.0,!=1.3.*,<2' or '~=1.4.2'.

  match    one line per VERSION: 'match' or 'no match' and the rule that decides it.
           A lone pre-release matches unless --no-pre (packaging >= 26.0).
  filter   the VERSIONs (or standard input lines) an installer would choose from,
           in order: pre-releases only when no final release matches, unless
           SPECIFIERS name a pre-release (>=2.0b1) or --pre is given.
  range    packaging's normal form, the version intervals it accepts, the
           pre-release default, and whether anything can match at all.
  compare  VERSION < VERSION, == or > in PEP 440 order (1.0 == 1.0.0,
           1.0.dev0 < 1.0a1 < 1.0 < 1.0+local < 1.0.post1).

options:
  --pre          admit pre-releases (prereleases=True)
  --no-pre       refuse pre-releases (prereleases=False)
  --json         one JSON object per line
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 every VERSION matches / something kept / satisfiable / compared,
1 a VERSION does not match, nothing kept, unsatisfiable, or an invalid
specifier or version, 2 usage error
";

fn usage_error(msg: &str) -> ! {
    eprintln!("verdiff: {msg}");
    eprintln!("Try 'verdiff pep440 --help'.");
    exit(2)
}

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn json_opt(s: Option<String>) -> String {
    s.map_or_else(|| "null".into(), |s| json_str(&s))
}

fn json_list<S: AsRef<str>>(xs: &[S]) -> String {
    let parts: Vec<String> = xs.iter().map(|x| json_str(x.as_ref())).collect();
    format!("[{}]", parts.join(","))
}

fn pre_json(p: Option<bool>) -> &'static str {
    match p {
        None => "null",
        Some(true) => "true",
        Some(false) => "false",
    }
}

fn parse_set(text: &str, json: bool) -> SpecifierSet {
    match SpecifierSet::parse(text) {
        Ok(s) => s,
        Err(e) => {
            if json {
                println!(
                    "{{\"input\":{},\"ok\":false,\"error\":{}}}",
                    json_str(text),
                    json_str(&format!("invalid specifier set: {e}"))
                );
            } else {
                eprintln!("verdiff: invalid specifier set {text:?}: {e}");
            }
            exit(1)
        }
    }
}

/// Why `item` matches or not, in one line.
fn reason(set: &SpecifierSet, v: &Verdict) -> String {
    let Some(ver) = &v.version else {
        return if v.matches {
            "match (not a PEP 440 version; kept by an empty set or ===)".into()
        } else {
            "no match: not a PEP 440 version".into()
        };
    };
    if let Some(i) = v.excluded_by {
        let spec = &set.specifiers()[i];
        let mut s = format!("no match: excluded by {spec}");
        if !spec.is_wildcard() && spec.operator() != verdiff::pep440::Operator::Arbitrary {
            s.push_str(&format!(" (accepts {})", ranges::format(&spec.ranges())));
        }
        if let Some(rule) = spec.rule(ver) {
            s.push_str("; ");
            s.push_str(rule);
        }
        return s;
    }
    if v.prerelease_blocked {
        return "no match: a pre-release, and pre-releases are off".into();
    }
    if !v.matches {
        // Inside every specifier on its own, outside the intersection.
        return format!("no match: outside {}", ranges::format(set.ranges()));
    }
    let mut s = String::from("match");
    if v.prerelease_if_no_final {
        s.push_str(" (pre-release: an installer takes it only when no final release matches, or with --pre)");
    } else if ver.local.is_some() {
        // ==V and <=V quietly admit V+local; say so.
        let note = set
            .specifiers()
            .iter()
            .filter_map(|sp| sp.rule(ver))
            .find(|r| r.contains("local"));
        if let Some(n) = note {
            s.push_str(&format!(" ({n})"));
        }
    }
    s
}

fn cmd_match(set_text: &str, items: &[String], pre: Option<bool>, json: bool) {
    let set = parse_set(set_text, json);
    // Once, not for every VERSION.
    let normalized = if json {
        json_str(&set.to_string())
    } else {
        String::new()
    };
    let mut all = true;
    for item in items {
        let v = set.check(item, pre);
        all &= v.matches;
        if json {
            let rule = v.excluded_by.and_then(|i| {
                v.version
                    .as_ref()
                    .and_then(|ver| set.specifiers()[i].rule(ver))
            });
            println!(
                "{{\"input\":{},\"ok\":{},\"specifiers\":{},\"version\":{},\"excluded_by\":{},\"rule\":{},\"prerelease\":{},\"prerelease_blocked\":{},\"prerelease_if_no_final\":{},\"reason\":{}}}",
                json_str(item),
                v.matches,
                normalized,
                json_opt(v.version.as_ref().map(Pep440::to_string)),
                json_opt(v.excluded_by.map(|i| set.specifiers()[i].to_string())),
                json_opt(rule.map(String::from)),
                v.version.as_ref().is_some_and(Pep440::is_prerelease),
                v.prerelease_blocked,
                v.prerelease_if_no_final,
                json_str(&reason(&set, &v)),
            );
        } else {
            println!("{item}\t{}", reason(&set, &v));
        }
    }
    if !all {
        exit(1);
    }
}

fn cmd_filter(set_text: &str, items: &[String], pre: Option<bool>, json: bool) {
    let set = parse_set(set_text, json);
    let kept = set.filter(items.iter().map(String::as_str), pre);
    if json {
        // A set of the kept strings: searching the kept list for every item
        // cost the square of the number of items.
        let kept_set: std::collections::BTreeSet<&str> = kept.iter().copied().collect();
        let dropped: Vec<&str> = items
            .iter()
            .map(String::as_str)
            .filter(|i| !kept_set.contains(i))
            .collect();
        println!(
            "{{\"input\":{},\"ok\":{},\"specifiers\":{},\"prereleases\":{},\"kept\":{},\"dropped\":{}}}",
            json_list(items),
            !kept.is_empty(),
            json_str(&set.to_string()),
            pre_json(pre.or(set.prereleases())),
            json_list(&kept),
            json_list(&dropped)
        );
    } else {
        for k in &kept {
            println!("{k}");
        }
    }
    if kept.is_empty() {
        exit(1);
    }
}

fn pre_text(p: Option<bool>) -> &'static str {
    match p {
        None => "excluded when a final release also matches (PEP 440 default)",
        Some(true) => "admitted",
        Some(false) => "refused",
    }
}

fn cmd_range(set_text: &str, pre: Option<bool>, json: bool) {
    let set = parse_set(set_text, json).with_prereleases(pre);
    let unsat = set.is_unsatisfiable();
    let accepts = if set.specifiers().is_empty() {
        "(-inf, +inf)".to_string()
    } else if set.ranges().is_empty() {
        "(empty)".to_string()
    } else {
        ranges::format(set.ranges())
    };
    let arbitrary: Vec<String> = set
        .specifiers()
        .iter()
        .filter(|s| s.operator() == verdiff::pep440::Operator::Arbitrary)
        .map(|s| s.version().to_string())
        .collect();
    if json {
        let per: Vec<String> = set
            .specifiers()
            .iter()
            .map(|s| {
                format!(
                    "{{\"specifier\":{},\"accepts\":{}}}",
                    json_str(&s.to_string()),
                    json_str(&ranges::format(&s.ranges()))
                )
            })
            .collect();
        println!(
            "{{\"input\":{},\"ok\":{},\"normalized\":{},\"accepts\":{},\"arbitrary\":{},\"prereleases\":{},\"satisfiable\":{},\"specifiers\":[{}]}}",
            json_str(set_text),
            !unsat,
            json_str(&set.to_string()),
            json_str(&accepts),
            json_list(&arbitrary),
            pre_json(set.prereleases()),
            !unsat,
            per.join(",")
        );
    } else {
        println!("normalized: {}", set);
        println!("accepts: {accepts}");
        if !arbitrary.is_empty() {
            println!(
                "===: only the exact string{} {} (case-insensitive)",
                if arbitrary.len() > 1 { "s" } else { "" },
                arbitrary.join(", ")
            );
        }
        for s in set.specifiers() {
            if s.operator() != verdiff::pep440::Operator::Arbitrary {
                println!("  {s}\t{}", ranges::format(&s.ranges()));
            }
        }
        println!("pre-releases: {}", pre_text(set.prereleases()));
        println!(
            "satisfiable: {}",
            if unsat {
                "no, no version can match"
            } else {
                "yes"
            }
        );
    }
    if unsat {
        exit(1);
    }
}

fn cmd_compare(a: &str, b: &str, json: bool) {
    let parsed: Vec<Pep440> = [a, b]
        .iter()
        .map(|s| {
            parse(s).unwrap_or_else(|| {
                if json {
                    println!(
                        "{{\"input\":{},\"ok\":false,\"error\":{}}}",
                        json_list(&[a, b]),
                        json_str(&format!("{s:?} is not a PEP 440 version"))
                    );
                } else {
                    eprintln!("verdiff: {s:?} is not a PEP 440 version");
                }
                exit(1)
            })
        })
        .collect();
    let op = match compare(&parsed[0], &parsed[1]) {
        std::cmp::Ordering::Less => "<",
        std::cmp::Ordering::Equal => "==",
        std::cmp::Ordering::Greater => ">",
    };
    if json {
        println!(
            "{{\"input\":{},\"ok\":true,\"order\":{},\"normalized\":{}}}",
            json_list(&[a, b]),
            json_str(op),
            json_list(&[parsed[0].to_string(), parsed[1].to_string()])
        );
    } else {
        println!("{} {op} {}", parsed[0], parsed[1]);
    }
}

/// `verdiff pep440 ARGS...` (ARGS without the leading `pep440`).
pub fn main(args: &[String]) -> ! {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        exit(0);
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("verdiff {}", env!("CARGO_PKG_VERSION"));
        exit(0);
    }
    let (mut pre, mut json, mut ops) = (None, false, Vec::new());
    let mut dashdash = false;
    for a in args {
        match a.as_str() {
            _ if dashdash => ops.push(a.clone()),
            "--" => dashdash = true,
            "--pre" => pre = Some(true),
            "--no-pre" => pre = Some(false),
            "--json" => json = true,
            s if s.starts_with("--") => usage_error(&format!("unknown option '{s}'")),
            _ => ops.push(a.clone()),
        }
    }
    let Some((cmd, rest)) = ops.split_first() else {
        eprint!("{USAGE}");
        exit(2)
    };
    match (cmd.as_str(), rest) {
        ("match", [set, items @ ..]) if !items.is_empty() => cmd_match(set, items, pre, json),
        ("match", _) => usage_error("match needs SPECIFIERS and at least one VERSION"),
        ("filter", [set, items @ ..]) => {
            let items: Vec<String> = if items.is_empty() {
                if std::io::stdin().is_terminal() {
                    usage_error("filter needs VERSIONs as arguments or on standard input");
                }
                std::io::stdin()
                    .lock()
                    .lines()
                    .map_while(Result::ok)
                    .map(|l| l.trim_end_matches('\r').to_string())
                    .filter(|l| !l.is_empty())
                    .collect()
            } else {
                items.to_vec()
            };
            cmd_filter(set, &items, pre, json)
        }
        ("filter", _) => usage_error("filter needs SPECIFIERS"),
        ("range", [set]) => cmd_range(set, pre, json),
        ("range", _) => usage_error("range needs exactly one SPECIFIERS argument"),
        ("compare", [a, b]) => cmd_compare(a, b, json),
        ("compare", _) => usage_error("compare needs exactly two VERSIONs"),
        (c, _) => usage_error(&format!(
            "unknown command '{c}' (match, filter, range, compare)"
        )),
    }
    exit(0)
}
