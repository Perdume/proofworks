//! Certificates in research/collatz/srs/certs must pass; broken ones must fail.
use srscert::collatz::{SplitKind, split_rules, system_s, system_t};
use srscert::{Rule, check};
use std::path::PathBuf;

fn cert_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../research/collatz/srs/certs")
}

fn all_certs() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(cert_dir()).expect("cert dir") {
        let p = e.unwrap().path();
        if p.extension().map(|x| x == "cert").unwrap_or(false) {
            out.push((
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            ));
        }
    }
    out.sort();
    out
}

#[test]
fn committed_certificates_pass() {
    let certs = all_certs();
    assert!(
        certs.len() >= 11,
        "expected the 11 Table 1 certificates at least"
    );
    for (name, text) in &certs {
        match check(text) {
            Ok(r) => println!("certs: {name}: {}", r.statement),
            Err(e) => panic!("{name}: {e}"),
        }
    }
    println!("certs: {} certificates verified", certs.len());
}

/// The rules the paper prints (Section 3.3, 4.4, 4.5), spelled with B/E/D markers.
#[test]
fn generated_systems_match_the_paper() {
    let t: Vec<String> = system_t().unwrap().iter().map(Rule::text).collect();
    assert_eq!(&t[..2], &["fE>E", "tE>2E"]);
    let s: Vec<String> = system_s().unwrap().iter().map(Rule::text).collect();
    assert_eq!(&s[..3], &["ffD>0D", "tfD>D", "tD>2D"]);
    let ce: Vec<String> = split_rules(SplitKind::CEven, 3)
        .unwrap()
        .iter()
        .map(|(_, r, _)| r.text())
        .collect();
    assert_eq!(
        ce,
        ["fffE>ffE", "ftfE>ftE", "tffE>tfE", "ttfE>ttE", "tE>2fE"]
    );
    let to: Vec<String> = split_rules(SplitKind::TOdd, 3)
        .unwrap()
        .iter()
        .map(|(_, r, _)| r.text())
        .collect();
    assert_eq!(
        to,
        ["fftE>0tfE", "fttE>1ftE", "tftE>2ffE", "tttE>2ttE", "fE>E"]
    );
    let ce4: Vec<String> = split_rules(SplitKind::CEven, 2)
        .unwrap()
        .iter()
        .map(|(_, r, _)| r.text())
        .collect();
    assert_eq!(ce4, ["ffE>fE", "tfE>tE", "tE>2fE"]);
    let to4: Vec<String> = split_rules(SplitKind::TOdd, 2)
        .unwrap()
        .iter()
        .map(|(_, r, _)| r.text())
        .collect();
    assert_eq!(to4, ["ftE>1fE", "ttE>2tE", "fE>E"]);
    println!(
        "documented: generated T, S, CEven/4, CEven/8, TOdd/4, TOdd/8 equal the paper's rules"
    );
}

fn base() -> String {
    let p = cert_dir().join("T-minus-tE_2E.cert");
    std::fs::read_to_string(p).unwrap()
}

fn expect_fail(text: &str, what: &str) {
    match check(text) {
        Ok(_) => panic!("mutation accepted: {what}"),
        Err(e) => println!("rejects: {what}: {e}"),
    }
}

#[test]
fn broken_certificates_fail() {
    let good = base();
    assert!(check(&good).is_ok());

    // 1. drop the last step
    let idx = good.rfind("step ").unwrap();
    let cut = format!("{}qed\n", &good[..idx]);
    expect_fail(&cut, "last step dropped");

    // 2. claim a different left-out rule
    expect_fail(
        &good.replace("claim T-minus tE>2E", "claim T-minus fE>E"),
        "claim names another rule",
    );

    // 3. an extra rule (the left-out one) in the rule list
    expect_fail(
        &good.replace("rule fE E\n", "rule fE E\nrule tE 2E\n"),
        "extra rule",
    );

    // 4. remove a rule that is not strictly decreasing: claim every rule in step 1
    let mut lines: Vec<String> = good.lines().map(String::from).collect();
    let pos = lines.iter().position(|l| l.starts_with("remove ")).unwrap();
    lines[pos] = "remove fE>E tE>2E f0>0f f1>0t f2>1f t0>1t t1>2f t2>2t B0>Bt B1>Bff B2>Bft".into();
    expect_fail(&(lines.join("\n") + "\n"), "removes non-strict rules");

    // 5. every coefficient of every interpretation bumped or zeroed, one at a time: each result
    //    must either fail or still be a valid proof that the Python checker also accepts; here
    //    we only require that zeroing a monotonicity-critical entry fails.
    let mut lines: Vec<String> = good.lines().map(String::from).collect();
    let pos = lines
        .iter()
        .position(|l| l.starts_with("sym f mat "))
        .unwrap();
    let mut toks: Vec<String> = lines[pos].split(' ').map(String::from).collect();
    toks[3] = "0".into(); // M_f[0][0] = 0
    lines[pos] = toks.join(" ");
    expect_fail(&(lines.join("\n") + "\n"), "M[0][0] = 0 (not monotone)");

    // 6. -inf in a natural step
    let mut lines: Vec<String> = good.lines().map(String::from).collect();
    let pos = lines
        .iter()
        .position(|l| l.starts_with("sym ") && l.contains(" row "))
        .unwrap();
    let mut toks: Vec<String> = lines[pos].split(' ').map(String::from).collect();
    toks[3] = "-".into(); // r[0] = -inf
    lines[pos] = toks.join(" ");
    expect_fail(&(lines.join("\n") + "\n"), "-inf in a natural step");

    // 7. garbage
    expect_fail("srscert 1\nrule a b\n", "missing qed");
    expect_fail("hello", "bad header");
}

#[test]
fn nonterminating_system_rejected() {
    // 3n-1 analogue: odd n -> (3n-1)/2 is tE -> 1E (has the cycle 5 -> 7 -> 10 -> 5).
    // A natural interpretation cannot exist; a plausible-looking one must be rejected.
    let text = "srscert 1\nstartsym B\nendsym E\nrule fE E\nrule tE 1E\nrule f0 0f\nrule f1 0t\nrule f2 1f\nrule t0 1t\nrule t1 2f\nrule t2 2t\nrule B0 Bt\nrule B1 Bff\nrule B2 Bft\n\
step natural 1 L\nremove tE>1E\nsym B row 1\nsym E vec 0\nsym f mat 1 ; 1\nsym t mat 1 ; 2\nsym 0 mat 1 ; 1\nsym 1 mat 1 ; 1\nsym 2 mat 1 ; 2\nendstep\nqed\n";
    expect_fail(text, "3n-1 system");
}

#[test]
fn wrong_arithmetic_rejected() {
    // A dynamic rule with the wrong right-hand side (tttE should go to 2ttE) inside a claim.
    let good = std::fs::read_dir(cert_dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.to_string_lossy().contains("avoid_3_1.5"));
    if let Some(p) = good {
        let text = std::fs::read_to_string(p).unwrap();
        let bad = text.replace("rule tttE 2ttE", "rule tttE 2tfE");
        expect_fail(&bad, "wrong dynamic rule");
    }
    // overflow must be an error, not a panic or a wrap
    let big = "srscert 1\nstartsym B\nendsym E\nrule tE 2E\n\
step natural 1 L\nremove tE>2E\nsym B row 340282366920938463463374607431768211455\nsym E vec 340282366920938463463374607431768211455\nsym t mat 1 ; 1\nsym 2 mat 1 ; 0\nendstep\nqed\n";
    expect_fail(big, "overflow");
}

#[test]
fn graph_claims_match() {
    use srscert::graph::{MapName, prove};
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../research/collatz/srs/graph-claims.txt");
    let text = std::fs::read_to_string(path).unwrap();
    let (mut proved, mut open) = (0, 0);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let t: Vec<&str> = line.split_whitespace().collect();
        let map = MapName::parse(t[0]).unwrap();
        let k: u32 = t[1].parse().unwrap();
        let classes: Vec<u64> = t[2].split(',').map(|c| c.parse().unwrap()).collect();
        let r = prove(map, k, &classes);
        match (t[3], r) {
            ("proved", Ok(p)) => {
                proved += 1;
                println!(
                    "graph: {} (small values checked below {})",
                    p.statement, p.bound
                );
            }
            ("open", Err(_)) => open += 1,
            (want, got) => panic!(
                "{line}: expected {want}, got {:?}",
                got.map(|p| p.statement)
            ),
        }
    }
    println!("graph: {proved} claims proved, {open} open cases not decided, as expected");
}
