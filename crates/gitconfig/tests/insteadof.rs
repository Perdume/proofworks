//! URL rewriting and remote URLs, against git itself.
//!
//! research/gitconfig/insteadof/probe.py wrote 20,000 random cases (up to
//! four `url.<base>.insteadOf` / `pushInsteadOf` rules over a small set of
//! bases and prefixes, the empty one included, and a remote `origin` with
//! up to two `url` and two `pushurl` lines, empty values included) to a
//! repository's config and recorded `git remote get-url --all origin`,
//! `git remote get-url --push --all origin` and `git ls-remote --get-url
//! URL`, on git 2.43 and 2.52.0. gitconfig::remote must print the same.

use gitconfig::parse;
use gitconfig::remote::{EmptyUrl, fetch_url, remote};

const RECORDS: [(&str, EmptyUrl, &str); 2] = [
    (
        "2.43",
        EmptyUrl::Kept,
        include_str!("../../../research/gitconfig/insteadof/insteadof-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        EmptyUrl::Resets,
        include_str!("../../../research/gitconfig/insteadof/insteadof-git-2.52.tsv"),
    ),
];

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn quote(v: &[u8]) -> String {
    let mut out = String::from("\"");
    for &c in v {
        if c == b'"' || c == b'\\' {
            out.push('\\');
        }
        out.push(c as char);
    }
    out.push('"');
    out
}

/// The config the probe wrote for a case (after the `git init` lines).
fn config(rules: &str, remote: &str) -> String {
    let mut out = String::new();
    for r in rules.split(';').filter(|r| !r.is_empty()) {
        let f: Vec<&str> = r.split(':').collect();
        let name = if f[0] == "i" {
            "insteadOf"
        } else {
            "pushInsteadOf"
        };
        out += &format!(
            "[url {}]\n\t{name} = {}\n",
            quote(&unhex(f[1])),
            quote(&unhex(f[2]))
        );
    }
    out += "[remote \"origin\"]\n";
    for r in remote.split(';') {
        let (k, v) = r.split_once(':').unwrap();
        let name = match k {
            "u" => "url",
            "p" => "pushurl",
            _ => "fetch",
        };
        out += &format!("\t{name} = {}\n", quote(&unhex(v)));
    }
    out
}

/// A recorded result: the exit status and the lines printed.
fn result(field: &str) -> (i32, Vec<Vec<u8>>) {
    let mut f = field.splitn(3, '=');
    let (rc, n, lines) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
    let lines: Vec<Vec<u8>> = match n {
        "0" => Vec::new(),
        _ => lines.split(',').map(unhex).collect(),
    };
    assert_eq!(lines.len(), n.parse::<usize>().unwrap(), "{field}");
    (rc.parse().unwrap(), lines)
}

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, empty, record) in RECORDS {
        let (mut cases, mut rewritten, mut bad) = (0, 0, Vec::new());
        for line in record.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let text = config(f[0], f[1]);
            let cfg = parse(text.as_bytes()).unwrap();
            let url = unhex(f[2]);
            let (fetch, push, get) = (result(f[3]), result(f[4]), result(f[5]));
            cases += 1;
            let r = remote(&cfg, b"origin", empty).unwrap();
            let got_fetch = match &r {
                Some(r) => (0, r.urls.clone()),
                None => (2, Vec::new()),
            };
            let got_push = match &r {
                Some(r) => (0, r.push_urls.clone()),
                None => (2, Vec::new()),
            };
            let got_get = match fetch_url(&cfg, &url, empty).unwrap() {
                Some(u) => (0, vec![u]),
                None => (128, Vec::new()),
            };
            if fetch.0 != got_fetch.0 || fetch.1 != got_fetch.1 {
                bad.push(format!("get-url: {text}\ngit {fetch:?}\nwe {got_fetch:?}"));
            }
            if push.0 != got_push.0 || push.1 != got_push.1 {
                bad.push(format!(
                    "get-url --push: {text}\ngit {push:?}\nwe {got_push:?}"
                ));
            }
            if get.0 != got_get.0 || (get.0 == 0 && get.1 != got_get.1) {
                bad.push(format!(
                    "ls-remote --get-url {}: {text}\ngit {get:?}\nwe {got_get:?}",
                    String::from_utf8_lossy(&url)
                ));
            }
            rewritten += usize::from(get.1.first() != Some(&url));
        }
        assert!(
            bad.is_empty(),
            "git {version}: {} mismatches, first:\n{}",
            bad.len(),
            bad.iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n---\n")
        );
        summary.push(format!(
            "git {version}: {cases} cases, {rewritten} URLs rewritten"
        ));
    }
    eprintln!("url rewriting: {}", summary.join("; "));
}

/// Every URL the probe used, and the remote's name.
const URLS: [&str; 11] = [
    "https://a/b",
    "https://a/b/c",
    "git@a:b",
    "ssh://a/b",
    "a/b",
    "HTTPS://a/b",
    "https://a",
    "X:q",
    "git@z:r",
    "",
    "origin",
];

/// What git does with every URL under `cfg`.
fn behaviour(cfg: &gitconfig::Config) -> Vec<String> {
    let mut out = vec![format!("{:?}", remote(cfg, b"origin", EmptyUrl::Resets))];
    for u in URLS {
        out.push(format!(
            "{:?}",
            fetch_url(cfg, u.as_bytes(), EmptyUrl::Resets)
        ));
        let r = gitconfig::remote::Rewrites::new(cfg).unwrap();
        out.push(format!("{:?}", r.rewrite_push(u.as_bytes())));
    }
    out
}

#[test]
fn lint_rules() {
    use gitconfig::lint::{Hazard, lint};
    let record = RECORDS[1].2;
    let (mut shadowed, mut empty, mut empty_rewritten) = (0, 0, 0);
    for line in record.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let text = config(f[0], f[1]);
        let cfg = parse(text.as_bytes()).unwrap();
        let found = lint(text.as_bytes()).unwrap();
        let reported =
            |h: Hazard, line: usize| found.iter().any(|x| x.hazard == h && x.line == line);
        // A shadowed rule: removing it changes nothing git does.
        let rules = gitconfig::remote::shadowed_rules(cfg.entries());
        for &(s, _) in &rules {
            let e = &cfg.entries()[s];
            assert!(reported(Hazard::ShadowedInsteadOf, e.line()), "{text}");
            // Entry s is rule s: the headers are not entries.
            let kept: Vec<&str> = f[0]
                .split(';')
                .enumerate()
                .filter(|&(i, _)| i != s)
                .map(|(_, r)| r)
                .collect();
            let without = parse(config(&kept.join(";"), f[1]).as_bytes()).unwrap();
            assert_eq!(behaviour(&cfg), behaviour(&without), "{text}");
            shadowed += 1;
        }
        let n = cfg
            .entries()
            .iter()
            .filter(|e| e.section() == b"url" && e.subsection().is_some())
            .count();
        let flagged = found
            .iter()
            .filter(|x| x.hazard == Hazard::ShadowedInsteadOf)
            .count();
        assert_eq!(flagged, rules.len(), "{text}");
        assert!(rules.len() <= n);
        // An empty insteadOf prefix under a base: reported, and git rewrote
        // the URL it was given (to the base, or by a longer prefix).
        let has_empty = cfg.entries().iter().any(|e| {
            e.section() == b"url"
                && e.name() == b"insteadof"
                && e.value() == Some(b"".as_slice())
                && e.subsection().is_some_and(|b| !b.is_empty())
        });
        if has_empty {
            empty += 1;
            assert!(
                found.iter().any(|x| x.hazard == Hazard::RewritesEveryUrl),
                "{text}"
            );
            let (_, got) = result(f[5]);
            empty_rewritten += usize::from(got.first() != Some(&unhex(f[2])));
        }
    }
    eprintln!(
        "url rewriting lint: {shadowed} shadowed rules reported; {empty} cases with an empty \
         insteadOf, git rewrote the URL in {empty_rewritten}"
    );
}
