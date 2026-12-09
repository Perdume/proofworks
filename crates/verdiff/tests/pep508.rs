//! Oracle test: verdiff::pep508 against Python `packaging` 26.3 (the version
//! pip 26.3 vendors), from the corpus research/verdiff/pep508/gen.py writes
//! to tests/data/: real `requires_dist` lines of the 2,000 most-downloaded
//! PyPI projects, hand-written edge cases and seeded random strings.
use verdiff::pep508::{Environment, EvalError, Marker, Requirement};

const REQS: &str = include_str!("data/pep508-reqs.tsv");
const MARKERS: &str = include_str!("data/pep508-markers.tsv");
const ENVS: &str = include_str!("data/pep508-envs.tsv");

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('\\') => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('u') => {
                assert_eq!(it.next(), Some('{'));
                let hex: String = it.by_ref().take_while(|&c| c != '}').collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
            }
            other => panic!("bad escape {other:?} in {s:?}"),
        }
    }
    out
}

fn rows(data: &str) -> impl Iterator<Item = Vec<&str>> {
    data.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').collect())
}

fn envs(data: &str) -> Vec<Environment> {
    rows(data)
        .map(|r| {
            let mut env = Environment::new();
            for kv in r {
                let (k, v) = kv.split_once('=').unwrap();
                env.set(k, &unesc(v));
            }
            env
        })
        .collect()
}

fn verdict(r: &Result<bool, EvalError>) -> char {
    match r {
        Ok(true) => 'T',
        Ok(false) => 'F',
        Err(EvalError::UndefinedComparison { .. }) => 'C',
        Err(EvalError::UndefinedName { .. }) => 'N',
        Err(EvalError::Crash { .. }) => 'X',
    }
}

#[test]
fn requirements_match_packaging() {
    check_requirements(REQS);
}

#[test]
fn markers_match_packaging() {
    check_markers(MARKERS, ENVS);
}

/// A larger corpus from `gen.py --fuzz N SEED DIR` (random and mutated
/// strings), outside the repository:
/// `VERDIFF_PEP508_FUZZ=DIR cargo test --release -p verdiff --test pep508 -- --ignored`.
#[test]
#[ignore]
fn fuzz_corpus_from_env() {
    let dir = std::env::var("VERDIFF_PEP508_FUZZ").expect("VERDIFF_PEP508_FUZZ=<dir written by gen.py --fuzz>");
    let read = |n: &str| std::fs::read_to_string(format!("{dir}/{n}")).unwrap();
    check_requirements(&read("pep508-reqs.tsv"));
    check_markers(&read("pep508-markers.tsv"), &read("pep508-envs.tsv"));
}

fn check_requirements(data: &str) {
    let (mut n, mut ok, mut unsupported) = (0, 0, 0);
    let mut bad = Vec::new();
    for r in rows(data) {
        n += 1;
        let input = unesc(r[1]);
        let got = Requirement::parse(&input);
        if let Err(e) = &got {
            if e.unsupported {
                unsupported += 1;
                assert_eq!(r[2], "ok", "unsupported but packaging rejects: {input:?}");
                continue;
            }
        }
        let want_ok = r[2] == "ok";
        if got.is_ok() != want_ok {
            bad.push(format!("{input:?}: packaging {}, verdiff {:?}", r[2], got.as_ref().err()));
            continue;
        }
        let Ok(req) = got else { continue };
        ok += 1;
        let marker = match &req.marker {
            None => "-".to_string(),
            Some(m) => m.to_text().unwrap_or_else(|| "!".into()),
        };
        let fields = [
            ("name", req.name.clone(), unesc(r[3])),
            ("canonical", req.canonical_name(), unesc(r[4])),
            ("extras", req.sorted_extras().join(","), unesc(r[5])),
            ("specifier", req.specifier.to_string(), unesc(r[6])),
            ("url", req.url.clone().unwrap_or_default(), unesc(r[7])),
            ("marker", marker, if r[8] == "!" { "!".into() } else { unesc(r[8]) }),
            ("str", req.to_text().unwrap_or_else(|| "!".into()), if r[9] == "!" { "!".into() } else { unesc(r[9]) }),
        ];
        for (what, got, want) in fields {
            if got != want {
                bad.push(format!("{input:?}: {what} packaging {want:?}, verdiff {got:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{} of {n} requirements differ:\n{}", bad.len(), bad[..bad.len().min(40)].join("\n"));
    println!("oracle: pep508 Requirement == packaging 26.3 on {n} strings ({ok} valid; {unsupported} unmodelled, see pep508.rs)");
}

fn check_markers(data: &str, env_data: &str) {
    let envs = envs(env_data);
    let (mut n, mut evals, mut unsupported) = (0, 0, 0);
    let mut bad = Vec::new();
    for r in rows(data) {
        n += 1;
        let input = unesc(r[1]);
        let got = Marker::parse(&input);
        if let Err(e) = &got {
            if e.unsupported {
                unsupported += 1;
                assert_eq!(r[2], "ok", "unsupported but packaging rejects: {input:?}");
                continue;
            }
        }
        if got.is_ok() != (r[2] == "ok") {
            bad.push(format!("{input:?}: packaging {}, verdiff {:?}", r[2], got.as_ref().err()));
            continue;
        }
        let Ok(m) = got else { continue };
        let text = m.to_text().unwrap_or_else(|| "!".into());
        let want_text = if r[3] == "!" { "!".to_string() } else { unesc(r[3]) };
        if text != want_text {
            bad.push(format!("{input:?}: str packaging {want_text:?}, verdiff {text:?}"));
        }
        let results: String = envs.iter().map(|e| verdict(&m.evaluate(e))).collect();
        evals += envs.len();
        if results != r[4] {
            bad.push(format!("{input:?}: evaluate packaging {}, verdiff {results}", r[4]));
        }
    }
    assert!(bad.is_empty(), "{} of {n} markers differ:\n{}", bad.len(), bad[..bad.len().min(40)].join("\n"));
    println!(
        "oracle: pep508 Marker parse, str() and evaluate() == packaging 26.3 on {n} markers, {evals} evaluations in {} environments ({unsupported} skipped)",
        envs.len()
    );
}

#[test]
fn trace_names_the_rule() {
    use verdiff::pep508::How;
    let env = Environment::from_pairs(&[
        ("python_version", "3.10"),
        ("sys_platform", "linux"),
        ("platform_release", "5.15.0-1057-azure"),
    ]);
    let m = Marker::parse("python_version in '3.1' and sys_platform > 'a' or platform_release >= '5.10'").unwrap();
    let (result, trace) = m.trace(&env);
    assert_eq!(result, Ok(false));
    let hows: Vec<How> = trace.iter().map(|c| c.how).collect();
    assert_eq!(hows, [How::Substring, How::StringOrderFalse, How::Version]);
    // 5.15.0-1057-azure is not a PEP 440 version, so >=5.10 does not hold.
    assert_eq!(trace[2].result, Some(false));
    let m = Marker::parse("sys_platform ~= 'linux'").unwrap();
    assert!(matches!(m.evaluate(&env), Err(EvalError::UndefinedComparison { .. })));
    let m = Marker::parse("'x' in extras").unwrap();
    assert_eq!(m.evaluate(&env), Err(EvalError::UndefinedName { name: "extras".into() }));
}

/// Random strings over the characters the grammar cares about never panic,
/// and every marker that parses evaluates or reports an error.
#[test]
fn random_strings_never_panic() {
    const ALPHABET: &[&str] = &[
        "a", "Z", "0", "9", " ", "\t", "(", ")", "[", "]", ",", ";", "@", "'", "\"", "\\", "=", "<", ">", "!", "~", ".",
        "*", "+", "-", "_", "\u{a0}", "\u{e9}", "\u{131}", "\u{17f}", "\u{345}", "\n", "\r", "\0", "and", "or", "in",
        "not", "extra", "python_version", "os.name", "===", "~=", "1.0", "\\x4", "\\u00", "\\U0001F600", "\\N{", "}",
        "\\777", "\\ud800", "post", "dev", "rc", "+cu121", ".*",
    ];
    let env = Environment::from_pairs(&[
        ("python_version", "3.12"),
        ("python_full_version", "3.12.1+"),
        ("os_name", "posix"),
        ("sys_platform", "linux"),
        ("extra", "Test"),
    ]);
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let (mut parsed, mut markers) = (0, 0);
    for _ in 0..200_000 {
        let len = (next() % 14) as usize;
        let s: String = (0..len).map(|_| ALPHABET[(next() % ALPHABET.len() as u64) as usize]).collect();
        if let Ok(r) = Requirement::parse(&s) {
            parsed += 1;
            let _ = r.to_string();
            if let Some(m) = &r.marker {
                let _ = m.trace(&env);
            }
        }
        if let Ok(m) = Marker::parse(&s) {
            markers += 1;
            let _ = (m.to_string(), m.variables(), m.trace(&env));
        }
    }
    println!("robustness: 200000 random requirement/marker strings ({parsed} requirements, {markers} markers parsed), no panic");
}
