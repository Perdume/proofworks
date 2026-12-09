//! The GitHub Actions dialect against what github.com did
//! (research/globdiff/github): every workflow GitHub refused to load is
//! refused here, every one it loaded loads, and for every recorded push the
//! workflow runs here exactly when GitHub created a run. Plus the Go-regexp
//! model of GitHub's matcher (research/globdiff/github/model), which
//! reproduces all of those records, on a seeded random corpus.

use globdiff::dialect::gha;
use globdiff::{Dialect, Options, PatternError, PatternList, matches};

fn unesc(s: &str) -> String {
    let mut o = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('\\') => o.push('\\'),
            Some('u') => {
                assert_eq!(it.next(), Some('{'));
                let h: String = it.by_ref().take_while(|&d| d != '}').collect();
                o.push(char::from_u32(u32::from_str_radix(&h, 16).unwrap()).unwrap());
            }
            x => panic!("bad escape {x:?}"),
        }
    }
    o
}

struct Case {
    id: String,
    key: String,
    pats: Vec<String>,
    refused: bool,
    on: Vec<(Vec<String>, bool)>,
}

fn parse(text: &str) -> Vec<Case> {
    let mut out = Vec::new();
    let mut cur: Option<Case> = None;
    for line in text.split('\n') {
        if line.starts_with('#') {
            continue;
        }
        if line.is_empty() {
            out.extend(cur.take());
            continue;
        }
        let (tag, rest) = line.split_once(' ').unwrap_or((line, ""));
        match tag {
            "case" => {
                let (id, key) = rest.split_once(' ').unwrap();
                cur = Some(Case {
                    id: id.into(),
                    key: key.into(),
                    pats: vec![],
                    refused: false,
                    on: vec![],
                });
            }
            "pat" => cur.as_mut().unwrap().pats.push(unesc(rest)),
            "refused" => cur.as_mut().unwrap().refused = true,
            "accepted" => {}
            "on" => {
                let (t, ran) = rest.rsplit_once(' ').unwrap();
                cur.as_mut()
                    .unwrap()
                    .on
                    .push((t.split('\t').map(unesc).collect(), ran == "1"));
            }
            _ => panic!("bad line {line:?}"),
        }
    }
    out.extend(cur.take());
    out
}

/// GitHub accepts `\Q` and `\p`/`\P`; globdiff answers Unsupported for them.
fn unmodelled(p: &str) -> bool {
    p.contains("\\Q") || p.contains("\\p") || p.contains("\\P")
}

#[test]
fn recorded_on_github() {
    let cases = parse(include_str!("corpus/github.txt"));
    let (mut loads, mut runs, mut skipped) = (0, 0, 0);
    for c in &cases {
        let errs: Vec<PatternError> = c
            .pats
            .iter()
            .filter_map(|p| matches(Dialect::GithubActions, p, "x", &Options::default()).err())
            .collect();
        if errs
            .iter()
            .any(|e| matches!(e, PatternError::Unsupported(_)))
        {
            assert!(
                c.pats.iter().any(|p| unmodelled(p)),
                "{} {:?}: {errs:?}",
                c.id,
                c.pats
            );
            assert!(
                !c.refused,
                "{}: GitHub refused what globdiff calls unmodelled",
                c.id
            );
            skipped += 1;
            continue;
        }
        let rejected = errs.iter().any(|e| matches!(e, PatternError::Rejected(_)));
        assert!(
            errs.iter().all(|e| matches!(e, PatternError::Rejected(_))),
            "{}: {errs:?}",
            c.id
        );
        assert_eq!(
            rejected,
            c.refused,
            "{} {:?}: GitHub {} it, globdiff {:?}",
            c.id,
            c.pats,
            if c.refused { "refused" } else { "loaded" },
            errs
        );
        loads += 1;
        if c.refused {
            continue;
        }
        let ignore = c.key.ends_with("-ignore");
        for (files, ran) in &c.on {
            let changed: Vec<&str> = files.iter().map(String::as_str).collect();
            let got = gha::triggers(&c.pats, ignore, &changed).unwrap();
            assert_eq!(
                got,
                *ran,
                "{} {} {:?} on {files:?}: GitHub {}",
                c.id,
                c.key,
                c.pats,
                if *ran { "ran" } else { "did not run" }
            );
            runs += 1;
        }
    }
    println!(
        "github: {} workflows ({loads} load/refuse answers, {skipped} unmodelled escapes), {runs} recorded pushes, all equal",
        cases.len()
    );
}

/// The model corpus: random patterns and paths through the Go-regexp model
/// (the model answers whether the pattern after its `!` matches; globdiff's
/// list then says which pattern decided).
#[test]
fn model_corpus() {
    let text = include_str!("corpus/github-model.txt");
    let (mut n, mut unsupported, mut groups) = (0, 0, 0);
    let mut pat = String::new();
    let mut paths: Vec<String> = Vec::new();
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("P ") {
            pat = unesc(p);
        } else if let Some(f) = line.strip_prefix("F ") {
            paths = f.split('\t').map(unesc).collect();
        } else if let Some(r) = line.strip_prefix("R ") {
            groups += 1;
            for (path, want) in paths.iter().zip(r.chars()) {
                let list = PatternList::new(Dialect::GithubActions, &[pat.as_str()]);
                let got = list
                    .decide(path, &Options::default())
                    .map(|d| d.by.is_some());
                let ok = match (want, &got) {
                    (_, Err(PatternError::Unsupported(_))) => {
                        unsupported += 1;
                        assert!(
                            unmodelled(&pat) || pat.contains("\\\r"),
                            "{pat:?} {path:?}: {got:?}"
                        );
                        true
                    }
                    ('1', Ok(true)) | ('0', Ok(false)) | ('E', Err(PatternError::Rejected(_))) => {
                        true
                    }
                    _ => false,
                };
                assert!(ok, "{pat:?} {path:?}: model {want}, globdiff {got:?}");
                n += 1;
            }
        }
    }
    println!(
        "github model: {groups} patterns, {n} answers equal to the Go-regexp model ({unsupported} unmodelled escapes)"
    );
}

#[test]
fn documentation_examples() {
    // The "Filter pattern cheat sheet" of GitHub's workflow syntax page.
    let yes = |p: &str, s: &str| {
        assert_eq!(
            matches(Dialect::GithubActions, p, s, &Options::default()),
            Ok(true),
            "{p} {s}"
        )
    };
    let no = |p: &str, s: &str| {
        assert_eq!(
            matches(Dialect::GithubActions, p, s, &Options::default()),
            Ok(false),
            "{p} {s}"
        )
    };
    for s in ["feature/my-branch", "feature/your-branch"] {
        yes("feature/*", s);
    }
    no("feature/*", "feature/beta-a/my-branch");
    for s in [
        "feature/beta-a/my-branch",
        "feature/your-branch",
        "feature/mona/the/octocat",
    ] {
        yes("feature/**", s);
    }
    yes("main", "main");
    yes("releases/mona-the-octocat", "releases/mona-the-octocat");
    for s in ["main", "releases"] {
        yes("*", s);
    }
    for s in ["all/the/branches", "every/tag"] {
        yes("**", s);
    }
    for s in ["mona-feature", "feature", "ver-10-feature"] {
        yes("*feature", s);
    }
    for s in ["v2", "v2.0", "v2.9"] {
        yes("v2*", s);
    }
    for s in ["v1.10.1", "v2.0.0"] {
        yes("v[12].[0-9]+.[0-9]+", s);
    }
    for s in ["README.md", "server.rb"] {
        yes("*", s);
    }
    for s in ["page.js", "page.jsx"] {
        yes("*.jsx?", s);
    }
    yes("**", "all/the/files.md");
    for s in ["app.js", "index.js"] {
        yes("*.js", s);
    }
    for s in ["index.js", "js/index.js", "src/js/app.js"] {
        yes("**.js", s);
    }
    for s in ["docs/README.md", "docs/file.txt"] {
        yes("docs/*", s);
    }
    for s in ["docs/README.md", "docs/mona/octocat.txt"] {
        yes("docs/**", s);
    }
    for s in [
        "docs/README.md",
        "docs/mona/hello-world.md",
        "docs/a/markdown/file.md",
    ] {
        yes("docs/**/*.md", s);
    }
    for s in [
        "docs/hello.md",
        "dir/docs/my-file.txt",
        "space/docs/plan/space.doc",
    ] {
        yes("**/docs/**", s);
    }
    for s in ["README.md", "js/README.md"] {
        yes("**/README.md", s);
    }
    for s in ["a/src/app.js", "my-src/code/js/app.js"] {
        yes("**/*src/**", s);
    }
    for s in ["my-post.md", "path/their-post.md"] {
        yes("**/*-post.md", s);
    }
    for s in [
        "migrate-10909.sql",
        "db/migrate-v1.0.sql",
        "db/sept/migrate-v1.sql",
    ] {
        yes("**/migrate-*.sql", s);
    }
    let list = |ps: &[&str], s: &str| {
        PatternList::new(Dialect::GithubActions, ps)
            .decide(s, &Options::default())
            .unwrap()
            .selected
    };
    assert!(list(&["*.md", "!README.md"], "hello.md"));
    assert!(!list(&["*.md", "!README.md"], "README.md"));
    assert!(!list(&["*.md", "!README.md"], "docs/hello.md"));
    for s in ["hello.md", "README.md", "README.doc"] {
        assert!(list(&["*.md", "!README.md", "README*"], s), "{s}");
    }
    // ... and what the cheat sheet does not say (recorded on GitHub).
    yes("**/README.md", "xREADME.md");
    yes("?a", "xa");
    yes("a\\b", "a");
    no("a\\b", "a\\b");
}

/// CODEOWNERS: what GitHub's syntax check (`codeowners/errors`) refused.
#[test]
fn codeowners_recorded_on_github() {
    let o = Options::default();
    let mut n = 0;
    for line in include_str!("corpus/codeowners.txt").lines() {
        if line.starts_with('#') {
            continue;
        }
        let mut f = line.splitn(3, '\t');
        let (tag, _, pat) = (
            f.next().unwrap(),
            f.next().unwrap(),
            unesc(f.next().unwrap()),
        );
        let got = matches(Dialect::Codeowners, &pat, "a/b", &o);
        match tag {
            "R" => assert!(
                matches!(got, Err(PatternError::Rejected(_))),
                "{pat:?}: GitHub refuses it, globdiff {got:?}"
            ),
            "O" => assert!(
                matches!(got, Err(PatternError::Unsupported(_))),
                "{pat:?}: whitespace splits it, globdiff {got:?}"
            ),
            "W" => assert_eq!(got, Ok(false), "{pat:?}: GitHub warns it never matches"),
            "A" => assert!(
                !matches!(got, Err(PatternError::Rejected(_))),
                "{pat:?}: GitHub accepts it, globdiff {got:?}"
            ),
            _ => panic!("bad tag {tag}"),
        }
        n += 1;
    }
    println!("codeowners: {n} patterns, GitHub's syntax check reproduced");
}

/// The example CODEOWNERS file of GitHub's documentation.
#[test]
fn codeowners_documentation_example() {
    let o = Options::default();
    let yes =
        |p: &str, s: &str| assert_eq!(matches(Dialect::Codeowners, p, s, &o), Ok(true), "{p} {s}");
    let no =
        |p: &str, s: &str| assert_eq!(matches(Dialect::Codeowners, p, s, &o), Ok(false), "{p} {s}");
    yes("*.js", "a.js");
    yes("*.js", "src/a.js");
    yes("/build/logs/", "build/logs/a.log");
    yes("/build/logs/", "build/logs/x/a.log");
    no("/build/logs/", "x/build/logs/a.log");
    yes("docs/*", "docs/getting-started.md");
    no("docs/*", "docs/build-app/troubleshooting.md");
    yes("apps/", "apps/a");
    yes("apps/", "x/apps/a");
    for s in ["build/logs/a", "scripts/logs/a", "deeply/nested/logs/a"] {
        yes("**/logs", s);
    }
    let file = ["/apps/ @octocat", "/apps/github"];
    let d = PatternList::new(Dialect::Codeowners, &file);
    assert!(d.decide("apps/x.rb", &o).unwrap().selected);
    let gh = d.decide("apps/github/x.rb", &o).unwrap();
    assert!(!gh.selected && gh.by == Some(1), "{gh:?}");
    // The gitignore reading of the same line differs (crates/codeowners).
    assert_eq!(
        matches(
            Dialect::Gitignore,
            "docs/*",
            "docs/build-app/troubleshooting.md",
            &o
        ),
        Ok(true)
    );
}

/// Backticked spans of a table cell.
fn ticks(cell: &str) -> Vec<String> {
    cell.split('`').skip(1).step_by(2).map(String::from).collect()
}

/// FINDINGS.md's GitHub table: every row is a recorded answer, and on the
/// rows marked † no non-GitHub dialect gives GitHub's answer.
#[test]
fn findings_github_table() {
    let corpus = parse(include_str!("corpus/github.txt"));
    let doc = include_str!("../FINDINGS.md");
    let (begin, end) = ("<!-- github-table:begin -->\n", "<!-- github-table:end -->");
    let a = doc.find(begin).expect("FINDINGS.md: github table begin") + begin.len();
    let b = doc.find(end).expect("FINDINGS.md: github table end");
    let o = Options::default();
    let mut rows = 0;
    for line in doc[a..b].lines().skip(2) {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        let (id, key, pats, push, answer) = (cells[0], cells[1], ticks(cells[2]), ticks(cells[3]), cells[4]);
        let only = answer.ends_with('†');
        let answer = answer.trim_end_matches('†').trim();
        let case = corpus
            .iter()
            .find(|c| c.id == id && c.key == key && c.pats == pats)
            .unwrap_or_else(|| panic!("FINDINGS.md row {id}: no recorded case with these patterns"));
        let path = push.first().cloned();
        let recorded = match &path {
            None => "refused",
            Some(p) => match case.on.iter().find(|(files, _)| files.len() == 1 && files[0] == *p) {
                Some((_, true)) => "runs",
                Some((_, false)) => "no run",
                None => panic!("FINDINGS.md row {id}: no recorded push of {p:?}"),
            },
        };
        assert!(!case.refused || recorded == "refused", "row {id}: GitHub refused this workflow");
        assert_eq!(answer, recorded, "FINDINGS.md row {id} {pats:?} {path:?}");
        if only {
            assert_eq!(pats.len(), 1, "row {id}: † compares one pattern");
            let probe = path.clone().unwrap_or_else(|| "b".into());
            let gh = matches(Dialect::GithubActions, &pats[0], &probe, &o);
            // CODEOWNERS is GitHub too (and refuses the same brackets).
            for d in Dialect::all().filter(|&d| d != Dialect::GithubActions && d != Dialect::Codeowners) {
                let other = matches(d, &pats[0], &probe, &o);
                let same = match (&gh, &other) {
                    (Err(PatternError::Rejected(_)), Err(PatternError::Rejected(_))) => true,
                    (Ok(x), Ok(y)) => x == y,
                    _ => false,
                };
                assert!(!same, "row {id}: {} answers like GitHub ({other:?}); drop the †", d.id());
            }
        }
        rows += 1;
    }
    assert!(rows >= 20, "FINDINGS.md github table has {rows} rows");
    eprintln!("findings: {rows} GitHub rows equal to the recorded runs");
}
