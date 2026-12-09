//! Oracle: glob_match against the real programs.
//!
//! - globdiff's recorded corpora (answers of minimatch, picomatch, bash, git,
//!   EditorConfig core, CPython, Go and BuildKit for one pattern and many
//!   paths) go through the tool as JSON arguments: every answer is the
//!   recorded one.
//! - GitHub: every workflow github.com loaded or refused, and every recorded
//!   push (did the workflow run?), through `github_filter`; the Go-regexp
//!   model's seeded corpus; CODEOWNERS lines through GitHub's syntax check.
//! - git: random `.gitignore` files (comments, blank lines, `!`, `/`,
//!   escapes, trailing spaces) read from disk by the tool give, for every
//!   file and directory of a random tree, the verdict and the line that
//!   `git check-ignore -v -n --no-index` reports.
//! - BuildKit: 800 multi-line `.dockerignore` files recorded through
//!   moby/patternmatcher + fsutil (research/devfacts/glob/gen_dockerignore.py)
//!   read from disk by the tool: every file is left out of the build context
//!   exactly when BuildKit leaves it out, and a directory the tool calls left
//!   out is sent only for a re-included file inside it.

mod common;
use common::*;
use std::collections::BTreeMap;

/// The server, built once, and the tool's output schema.
struct Caller {
    server: mcpserve::Server,
    schema: Json,
}

impl Caller {
    fn new() -> Caller {
        let server = devfacts::server();
        let schema = server.tools().iter().find(|t| t.name == "glob_match").unwrap().output_schema.clone().unwrap();
        Caller { server, schema }
    }

    fn ok(&self, args: Json) -> Json {
        let r = self.server.call("glob_match", &args).unwrap_or_else(|_| panic!("glob_match is registered"));
        assert!(!r.is_error, "glob_match failed: {}\n{}", r.summary, mcpserve::json::to_string(&args));
        let v = r.structured.unwrap();
        if let Err(e) = mcpserve::schema::validate(&self.schema, &v) {
            panic!("result does not match the output schema: {e}");
        }
        v
    }
}

/// Per path: dialect id → (answer, line).
fn answers(r: &Json) -> Vec<BTreeMap<String, (String, Option<usize>)>> {
    arr_of(r, "results")
        .iter()
        .map(|res| {
            let mut m = BTreeMap::new();
            for g in arr_of(res, "answers") {
                let line = match get(g, "line") {
                    Some(Json::Number(x)) => Some(*x as usize),
                    _ => None,
                };
                for d in arr_of(g, "dialects") {
                    if let Json::String(id) = d {
                        m.insert(id.clone(), (str_of(g, "answer").to_string(), line));
                    }
                }
            }
            m
        })
        .collect()
}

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

fn corpus(name: &str) -> String {
    let path = format!("{}/../globdiff/tests/corpus/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

// ---------------------------------------------------------------------------
// globdiff's recorded corpora
// ---------------------------------------------------------------------------

struct Group {
    pattern: String,
    opts: Vec<(&'static str, bool)>,
    paths: Vec<String>,
    /// dialect id → one answer per path (1, 0, E, -).
    results: Vec<(String, String)>,
}

fn parse_groups(text: &str, default_dialect: &str) -> Vec<Group> {
    let mut out = Vec::new();
    let mut cur: Option<Group> = None;
    for line in text.lines() {
        if line.starts_with('#') {
            continue;
        }
        if line.is_empty() {
            out.extend(cur.take());
            continue;
        }
        let (tag, rest) = line.split_at(2);
        match tag {
            "P " => cur = Some(Group { pattern: unesc(rest), opts: vec![], paths: vec![], results: vec![] }),
            "O " => {
                let g = cur.as_mut().unwrap();
                g.opts = vec![
                    ("dot", rest.contains('d')),
                    ("nocase", rest.contains('n')),
                    ("match_base", rest.contains('b')),
                    ("posix", rest.contains('p')),
                ];
            }
            "F " => cur.as_mut().unwrap().paths = rest.split('\t').map(unesc).collect(),
            "R " => {
                let (d, r) = rest.split_once(' ').unwrap_or((default_dialect, rest));
                cur.as_mut().unwrap().results.push((d.to_string(), r.to_string()));
            }
            _ => panic!("bad line {line:?}"),
        }
    }
    out.extend(cur.take());
    out
}

/// A path the recorded tree holds as a directory although written without
/// a trailing `/` (a prefix of another path of the group).
fn is_dir_without_slash(path: &str, all: &[String]) -> bool {
    !path.ends_with('/') && all.iter().any(|q| q.len() > path.len() && q.starts_with(path) && q.as_bytes()[path.len()] == b'/')
}

#[derive(Default)]
struct Tally {
    answers: BTreeMap<String, usize>,
    declined: usize,
    raises: usize,
    bad: Vec<String>,
}

fn replay(c: &Caller, name: &str, text: &str, default_dialect: &str, tally: &mut Tally) -> usize {
    let groups = parse_groups(text, default_dialect);
    for g in &groups {
        let ids: Vec<&str> = g.results.iter().map(|(d, _)| d.as_str()).collect();
        for dir in [false, true] {
            let idx: Vec<usize> = (0..g.paths.len()).filter(|&k| is_dir_without_slash(&g.paths[k], &g.paths) == dir).collect();
            if idx.is_empty() {
                continue;
            }
            let mut opts: Vec<(&str, Json)> = g.opts.iter().map(|(k, v)| (*k, b(*v))).collect();
            opts.push(("dir", b(dir)));
            let args = obj(vec![
                ("patterns", arr(vec![s(g.pattern.as_str())])),
                ("paths", arr(idx.iter().map(|&k| s(g.paths[k].as_str())).collect())),
                ("dialects", strings(&ids)),
                ("options", obj(opts)),
            ]);
            let r = c.ok(args);
            if mcpserve::json::to_string(&r).contains("not run: ") {
                tally.bad.push(format!("{name} cost-guard {:?}: a dialect declined for its cost", g.pattern));
            }
            let got = answers(&r);
            for (slot, &k) in idx.iter().enumerate() {
                for (d, r) in &g.results {
                    let want = r.as_bytes()[k] as char;
                    if want == '-' {
                        continue;
                    }
                    let (answer, _) = &got[slot][d];
                    if d == "editorconfig" && want == 'E' {
                        // The EditorConfig Python core raises re.error here (globdiff FINDINGS).
                        tally.raises += 1;
                        continue;
                    }
                    if d == "editorconfig" && answer == "not_modelled" {
                        tally.declined += 1;
                        continue;
                    }
                    if d == "gha" && answer == "not_modelled" && (g.pattern.contains("\\Q") || g.pattern.contains("\\p") || g.pattern.contains("\\P")) {
                        tally.declined += 1;
                        continue;
                    }
                    let line = got[slot][d].1;
                    let ok = if name == "github-model.txt" {
                        // The model answers whether the pattern (after its `!`) matches: a decided line.
                        if answer == "not_modelled" && g.pattern.contains("\\\r") {
                            tally.declined += 1;
                            continue;
                        }
                        matches!((want, answer.as_str(), line), ('1', "yes" | "no", Some(_)) | ('0', "no", None) | ('E', "rejected", _))
                    } else {
                        matches!((want, answer.as_str()), ('1', "yes") | ('0', "no") | ('E', "rejected"))
                    };
                    *tally.answers.entry(d.clone()).or_default() += 1;
                    if !ok {
                        tally.bad.push(format!("{name} {d} {:?} {:?} dir={dir} opts={:?}: want {want}, got {answer}", g.pattern, g.paths[k], g.opts));
                    }
                }
            }
        }
    }
    groups.len()
}

#[test]
fn globdiff_recorded_corpora() {
    let c = Caller::new();
    let mut tally = Tally::default();
    let mut groups = 0;
    for name in ["random.txt", "suites.txt", "findings.txt"] {
        groups += replay(&c, name, &corpus(name), "", &mut tally);
    }
    let model = replay(&c, "github-model.txt", &corpus("github-model.txt"), "gha", &mut tally);
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for b in &tally.bad {
        let k: Vec<&str> = b.splitn(3, ' ').collect();
        *kinds.entry(format!("{} {}", k[0], k[1])).or_default() += 1;
    }
    println!("mismatches by corpus and dialect: {kinds:?}");
    for b in tally.bad.iter().take(40) {
        println!("MISMATCH {b}");
    }
    let total: usize = tally.answers.values().sum();
    assert!(tally.bad.is_empty(), "{} of {total} answers differ from the recorded programs", tally.bad.len());
    assert!(total > 900_000, "the corpora are all there ({total})");
    println!(
        "oracle: glob_match equals globdiff's recordings of minimatch, picomatch, bash, git, EditorConfig core, CPython, Go and BuildKit on {groups} patterns ({} answers), and the GitHub Actions Go-regexp model on {model} patterns ({} answers); {} EditorConfig answers declined, {} where core-py raises",
        total - tally.answers.get("gha").copied().unwrap_or(0),
        tally.answers.get("gha").copied().unwrap_or(0),
        tally.declined,
        tally.raises
    );
}

// ---------------------------------------------------------------------------
// GitHub
// ---------------------------------------------------------------------------

struct Case {
    id: String,
    key: String,
    pats: Vec<String>,
    refused: bool,
    on: Vec<(Vec<String>, bool)>,
}

fn parse_cases(text: &str) -> Vec<Case> {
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
                cur = Some(Case { id: id.into(), key: key.into(), pats: vec![], refused: false, on: vec![] });
            }
            "pat" => cur.as_mut().unwrap().pats.push(unesc(rest)),
            "refused" => cur.as_mut().unwrap().refused = true,
            "accepted" => {}
            "on" => {
                let (t, ran) = rest.rsplit_once(' ').unwrap();
                cur.as_mut().unwrap().on.push((t.split('\t').map(unesc).collect(), ran == "1"));
            }
            _ => panic!("bad line {line:?}"),
        }
    }
    out.extend(cur.take());
    out
}

/// Per push or ref: (runs, error).
fn github_runs(r: &Json) -> Vec<(Option<bool>, Option<String>)> {
    let g = get(r, "github").unwrap();
    arr_of(g, "runs")
        .iter()
        .map(|x| {
            let runs = match get(x, "runs") {
                Some(Json::Bool(v)) => Some(*v),
                _ => None,
            };
            let error = match get(x, "error") {
                Some(Json::String(e)) => Some(e.clone()),
                _ => None,
            };
            (runs, error)
        })
        .collect()
}

#[test]
fn github_workflows_and_pushes() {
    let c = Caller::new();
    let cases = parse_cases(&corpus("github.txt"));
    let (mut loads, mut pushes, mut skipped) = (0usize, 0usize, 0usize);
    let mut bad = Vec::new();
    for case in &cases {
        let call = |paths: Vec<String>| {
            c.ok(obj(vec![
                ("patterns", arr(case.pats.iter().map(|p| s(p.as_str())).collect())),
                ("paths", arr(paths.into_iter().map(s).collect())),
                ("github_filter", s(case.key.as_str())),
            ]))
        };
        // Load: one call for a probe path.
        let probe = github_runs(&call(vec!["x".into()]));
        if probe[0].1.as_deref().is_some_and(|e| e.starts_with("unsupported")) {
            let unmodelled = case.pats.iter().any(|p| p.contains("\\Q") || p.contains("\\p") || p.contains("\\P"));
            assert!(unmodelled && !case.refused, "{}: declined, but it has no \\Q or \\p escape or GitHub refused it", case.id);
            skipped += 1;
            continue;
        }
        if probe[0].1.is_some() != case.refused {
            bad.push(format!("{} {:?}: GitHub {} it, glob_match {:?}", case.id, case.pats, if case.refused { "refused" } else { "loaded" }, probe[0]));
        }
        loads += 1;
        if case.refused {
            continue;
        }
        if case.key.starts_with("paths") {
            for (files, ran) in &case.on {
                let got = github_runs(&call(files.clone()));
                if got != vec![(Some(*ran), None)] {
                    bad.push(format!("{} {:?} push {files:?}: GitHub ran={ran}, glob_match {got:?}", case.id, case.pats));
                }
                pushes += 1;
            }
        } else if !case.on.is_empty() {
            let refs: Vec<String> = case.on.iter().map(|(f, _)| f[0].clone()).collect();
            let got = github_runs(&call(refs.clone()));
            for ((r, (_, ran)), g) in refs.iter().zip(&case.on).zip(&got) {
                if *g != (Some(*ran), None) {
                    bad.push(format!("{} {:?} ref {r:?}: GitHub ran={ran}, glob_match {g:?}", case.id, case.pats));
                }
                pushes += 1;
            }
        }
    }
    for b in bad.iter().take(30) {
        println!("MISMATCH {b}");
    }
    assert!(bad.is_empty(), "{} answers differ from github.com", bad.len());
    assert!(loads > 400 && pushes > 8000, "the corpus is all there ({loads}, {pushes})");
    println!(
        "oracle: glob_match github_filter equals github.com on {loads} workflows (loaded or refused) and {pushes} recorded pushes and refs (did the workflow run?); {skipped} with \\Q or \\p declined"
    );
}

#[test]
fn codeowners_syntax_on_github() {
    let c = Caller::new();
    let mut n = 0;
    for line in corpus("codeowners.txt").lines() {
        if line.starts_with('#') {
            continue;
        }
        let mut f = line.splitn(3, '\t');
        let (tag, _, pat) = (f.next().unwrap(), f.next().unwrap(), unesc(f.next().unwrap()));
        let r = c.ok(obj(vec![("patterns", strings(&[&pat])), ("paths", strings(&["a/b"])), ("dialects", strings(&["codeowners"]))]));
        let (answer, _) = &answers(&r)[0]["codeowners"];
        let ok = match tag {
            "R" => answer == "rejected",
            // whitespace splits the pattern: what follows is read as owners
            "O" => answer == "not_modelled" || answer == "rejected",
            "W" => answer == "no",
            "A" => answer != "rejected",
            _ => panic!("bad tag {tag}"),
        };
        assert!(ok, "{tag} {pat:?}: glob_match says {answer}");
        n += 1;
    }
    println!("oracle: glob_match codeowners reproduces GitHub's syntax check on {n} recorded lines");
}

// ---------------------------------------------------------------------------
// git
// ---------------------------------------------------------------------------

const NAMES: &[&str] = &[
    "a", "b", "c", "src", "build", "lib", "x.o", "y.c", "keep.txt", "app.log", "d e", "#h", "!b", "CAPS", "node_modules",
    "dist", "foo.bar", "k.o", "out", "y.c ",
];

/// gitignore lines; no `**` glued to other characters (git 2.52 changed
/// that case, and the git here may be older).
const LINES: &[&str] = &[
    "*.o", "build/", "!build/keep.txt", "*.log", "!app.log", "/a", "a/", "**/c", "src/**/*.c", "d*", "!d e", "*.[oc]",
    "x?o", "\\#h", "\\!b", "lib/*", "!lib/keep.txt", "b/**", "**/keep.txt", "CAPS", "dist", "/node_modules/", "foo.*",
    "!*.bar", "a/**/b", "build/*", "!build/x.o", "# comment", "", "  ", "*.txt ", "y.c\\ ", "src/", "!src/", "out/",
    "!out/k.o", "/b/c", "**/", "!keep.txt", "*", "!*/", "c/", "#h", "!b", "[!a-c]*", "*/", "/*/x.o", "a/b/",
];

#[test]
fn gitignore_files_against_git() {
    let c = Caller::new();
    let version = git_version();
    let seed = std::env::var("DEVFACTS_ORACLE_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(20261209u64);
    let mut rng = Rng::new(seed ^ 0x61_6c_6f_62);
    let (mut checked, mut ignored, mut via_parent, mut files) = (0usize, 0usize, 0usize, 0usize);
    for _ in 0..80 {
        let root = tmpdir("glob-git");
        git(&root, &["init", "-q"]);
        let mut paths: Vec<String> = Vec::new();
        let mut dirs: std::collections::BTreeSet<String> = Default::default();
        for _ in 0..6 + rng.below(12) {
            let parts: Vec<&str> = (0..1 + rng.below(3)).map(|_| *rng.pick(NAMES)).collect();
            let p = parts.join("/");
            if (1..parts.len()).any(|k| paths.contains(&parts[..k].join("/"))) || dirs.contains(&p) || paths.contains(&p) {
                continue;
            }
            for k in 1..parts.len() {
                dirs.insert(parts[..k].join("/"));
            }
            write(&root, &p, b"x\n");
            paths.push(p);
        }
        let mut text = String::new();
        for _ in 0..2 + rng.below(7) {
            text.push_str(rng.pick(LINES));
            text.push('\n');
        }
        write(&root, ".gitignore", text.as_bytes());
        files += 1;
        let asked: Vec<String> = paths.iter().cloned().chain(dirs.iter().map(|d| format!("{d}/"))).collect();
        let bare: Vec<String> = asked.iter().map(|p| p.trim_end_matches('/').to_string()).collect();
        let mut input = Vec::new();
        for p in &bare {
            input.extend_from_slice(p.as_bytes());
            input.push(0);
        }
        let out = git_in(&root, &["check-ignore", "-v", "-n", "--no-index", "-z", "--stdin"], Some(&input));
        let fields: Vec<&[u8]> = out.split(|&x| x == 0).collect();
        let want: Vec<Option<(usize, String)>> = fields
            .chunks(4)
            .filter(|ch| ch.len() == 4)
            .map(|ch| {
                if ch[0].is_empty() {
                    None
                } else {
                    assert_eq!(ch[0], b".gitignore", "a global excludes file answered; unset core.excludesFile for this test");
                    Some((String::from_utf8_lossy(ch[1]).parse().unwrap(), String::from_utf8_lossy(ch[2]).into_owned()))
                }
            })
            .collect();
        assert_eq!(want.len(), asked.len());
        let r = c.ok(obj(vec![
            ("file", s(".gitignore")),
            ("root", s(root.to_string_lossy())),
            ("paths", arr(asked.iter().map(|p| s(p.as_str())).collect())),
        ]));
        let got = answers(&r);
        let results = arr_of(&r, "results");
        for (k, p) in asked.iter().enumerate() {
            let (answer, line) = &got[k]["gitignore"];
            let want_ignored = want[k].as_ref().is_some_and(|(_, pat)| !pat.starts_with('!'));
            assert_eq!(answer == "yes", want_ignored, "{p}: git {:?}, glob_match {answer}\n{text}", want[k]);
            assert_eq!(*line, want[k].as_ref().map(|(l, _)| *l), "{p}: deciding line\n{text}");
            checked += 1;
            ignored += want_ignored as usize;
            let parent = arr_of(&results[k], "answers").iter().any(|g| !matches!(get(g, "excluded_parent"), Some(Json::Null)));
            via_parent += parent as usize;
        }
        let _ = std::fs::remove_dir_all(&root);
    }
    assert!(ignored > 200 && via_parent > 20, "the generator exercises the traps ({ignored}, {via_parent})");
    println!(
        "oracle: glob_match on .gitignore files read from disk == {version} check-ignore -v -n --no-index: {checked} paths of {files} files, verdict and deciding line ({ignored} ignored, {via_parent} inside an excluded directory)"
    );
}

// ---------------------------------------------------------------------------
// BuildKit
// ---------------------------------------------------------------------------

#[test]
fn dockerignore_files_against_buildkit() {
    let c = Caller::new();
    let path = std::env::var("DEVFACTS_DOCKERIGNORE_DATA")
        .unwrap_or_else(|_| format!("{}/tests/data/glob/dockerignore-lists.txt", env!("CARGO_MANIFEST_DIR")));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let header = text.lines().next().unwrap_or_default().to_string();
    let (mut groups, mut answers_n, mut left_out, mut dir_sent_for_child) = (0usize, 0usize, 0usize, 0usize);
    let mut lines: Vec<String> = Vec::new();
    let mut paths: Vec<String> = Vec::new();
    let root = tmpdir("glob-docker");
    for line in text.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let (tag, rest) = line.split_at(2);
        match tag {
            "L " => lines.push(unesc(rest)),
            "F " => paths = rest.split('\t').map(unesc).collect(),
            "R " => {
                let mut body = lines.join("\n");
                body.push('\n');
                write(&root, ".dockerignore", body.as_bytes());
                let r = c.ok(obj(vec![
                    ("file", s(".dockerignore")),
                    ("root", s(root.to_string_lossy())),
                    ("paths", arr(paths.iter().map(|p| s(p.as_str())).collect())),
                ]));
                let got = answers(&r);
                let want: Vec<char> = rest.chars().collect();
                for (k, p) in paths.iter().enumerate() {
                    let (answer, _) = &got[k]["dockerignore"];
                    let ctx = format!("{p:?} in\n{body}");
                    match (want[k], p.ends_with('/')) {
                        ('E', _) => assert_eq!(answer, "rejected", "{ctx}"),
                        (w, false) => assert_eq!(answer == "yes", w == '1', "file {ctx}"),
                        ('1', true) => assert_eq!(answer, "yes", "left-out directory {ctx}"),
                        (_, true) => {
                            if answer == "yes" {
                                // BuildKit sends a left-out directory to hold a re-included file.
                                let below = paths.iter().zip(&want).any(|(q, w)| *w == '0' && !q.ends_with('/') && q.starts_with(p.as_str()));
                                assert!(below, "directory sent with nothing re-included below it: {ctx}");
                                dir_sent_for_child += 1;
                            }
                        }
                    }
                    answers_n += 1;
                    left_out += (want[k] == '1') as usize;
                }
                groups += 1;
                lines.clear();
            }
            _ => panic!("bad line {line:?}"),
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    assert!(groups >= 800 || std::env::var("DEVFACTS_DOCKERIGNORE_DATA").is_ok(), "the corpus is all there");
    println!(
        "oracle: glob_match on .dockerignore files read from disk == BuildKit (patternmatcher + fsutil walk) on {groups} files, {answers_n} paths ({left_out} left out, {dir_sent_for_child} left-out directories sent to hold a re-included file); {}",
        header.trim_start_matches("# ")
    );
}
