//! Properties that must hold for any input, however hostile:
//!
//! - a check never panics, and what it prints is safe to show and valid JSON;
//! - the verdict says what the engine says (the adapter adds wording, not
//!   judgement);
//! - a canonical form, when one is offered, is itself read consistently and
//!   is its own canonical form.

use proofkit::check::{check, KINDS};
use proofkit::json;
use proofkit::report::{Finding, Severity, Verdict};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Characters that steer each kind's parser into its interesting corners.
fn alphabet(kind: &str) -> &'static [u8] {
    match kind {
        "url" => b"http://HTtps:fle@\\/.:[]?#%0127x-_aZ \t",
        "ip" => b"0123456789.xXabcdefF:[]% 0127localhost-",
        "domain" => "abcXYZ.-0189xn--ßςÅéⅧ。．\u{200d}\u{1f600}".as_bytes(),
        "content-type" => b"text/html;charset=utf-8,\"\\ *gbkTEXT'%;  =",
        "data-url" => b"data:text/html;base64,charset=PGI+%3C AZ=\t/",
        "cookie" => b"a=1; b=2;\"\\ ,=$Version sid%3D__Host-\t",
        "base64" => b"aGk=AQ-_+/=\n !zZ09",
        "hex" => b"0123456789abcdefABCDEF x\n_",
        "int" => b"0123456789+-_xob \tabcXOBe.",
        "float" => b"0123456789+-_.eEpPxXinfINFnaNty ",
        "percent" => b"%0123456789abcdefABCDEF+ zZ/",
        "json" => b"{}[]\":,0123456789.-+eE tfnaNIy\\ud8D \n",
        "query" => b"a=b&c;d%20+=&&x",
        "image" => b"abcXYZ019./:@-_sha256",
        "version" => b"0123456789.v-+abrcpostdev!",
        "email" => "ab@.c\"()<>,;:\\[] %!=?-_INFOinfo1\t\r\né\u{ff20}\u{3002}xn--".as_bytes(),
        _ => b"abc",
    }
}

fn inputs(kind: &str, example: &str, count: usize) -> Vec<Vec<u8>> {
    let mut rng = Rng(kind.bytes().fold(7u64, |acc, b| acc.wrapping_mul(131).wrapping_add(u64::from(b))));
    let alphabet = alphabet(kind);
    let mut out = vec![Vec::new(), example.as_bytes().to_vec()];
    for i in 0..count {
        let len = rng.below(24);
        let mut input: Vec<u8> = match i % 4 {
            // text from the kind's own alphabet
            0 | 1 => (0..len).map(|_| alphabet[rng.below(alphabet.len())]).collect(),
            // the example with a few bytes changed
            2 => {
                let mut bytes = example.as_bytes().to_vec();
                for _ in 0..1 + rng.below(3) {
                    let at = rng.below(bytes.len() + 1);
                    match rng.below(3) {
                        0 if at < bytes.len() => bytes[at] = alphabet[rng.below(alphabet.len())],
                        1 if at < bytes.len() => drop(bytes.remove(at)),
                        _ => bytes.insert(at, alphabet[rng.below(alphabet.len())]),
                    }
                }
                bytes
            }
            // arbitrary bytes
            _ => (0..len).map(|_| rng.next() as u8).collect(),
        };
        if i % 97 == 0 {
            input.extend_from_slice("\u{202e}\u{1b}[31mé".as_bytes());
        }
        out.push(input);
    }
    out
}

#[test]
fn any_input_gives_a_printable_report_and_valid_json() {
    let mut total = 0;
    for kind in KINDS {
        for input in inputs(kind.name, kind.example, 6000) {
            // Text-only kinds refuse bytes that are not UTF-8; that is their whole answer.
            let Ok(report) = check(kind.name, &input) else {
                assert!(core::str::from_utf8(&input).is_err(), "{}: refused text {:?}", kind.name, input);
                continue;
            };
            let shown = report.render(false);
            assert!(shown.chars().all(|c| c == '\n' || !c.is_control()), "{}: control character in {shown:?}", kind.name);
            assert!(!shown.contains('\u{202e}'), "{}: bidi override in {shown:?}", kind.name);
            let line = json::to_string(&report.to_json());
            let back = json::parse(&line).unwrap_or_else(|| panic!("{}: not JSON: {line}", kind.name));
            assert_eq!(json::as_str(json::get(&back, "verdict").unwrap()), Some(report.verdict.as_str()));
            assert!(!line.contains('\n'));

            // The verdict and the findings tell the same story.
            let worst = report.findings.iter().map(|f| f.severity).max();
            match report.verdict {
                Verdict::Divergent => assert!(worst >= Some(Severity::Medium) || kind.name == "query", "{} {:?}: divergent without a reason", kind.name, input),
                Verdict::Consistent => assert!(worst <= Some(Severity::Low), "{} {:?}: consistent with {:?}", kind.name, input, worst),
                Verdict::Rejected => {}
                // Only the JSON and email checks have a limit below their readers', and they name it.
                Verdict::NotChecked => {
                    assert!(matches!(kind.name, "json" | "email") && report.findings.iter().any(|f| f.rule == format!("{}/not-checked", kind.name)), "{} {:?}: not checked without saying why", kind.name, input)
                }
            }
            total += 1;
        }
    }
    println!("robustness: {total} hostile inputs across {} kinds: no panic, printable output, valid JSON", KINDS.len());
}

#[test]
fn the_verdict_is_the_engines_verdict() {
    let mut total = 0;
    for kind in KINDS {
        for input in inputs(kind.name, kind.example, 6000) {
            let Ok(report) = check(kind.name, &input) else { continue };
            let divergent = report.verdict == Verdict::Divergent;
            let engine = match kind.name {
                "hex" => hexguard::is_divergent(&input),
                "int" => numguard::is_divergent(&input),
                "float" => floatparse::is_divergent(&input),
                "percent" => pctguard::is_divergent(&input),
                "query" => qsguard::diverges(&input),
                "url" => {
                    let verdict = urlguard::analyze(core::str::from_utf8(&input).unwrap()).verdict();
                    matches!(verdict, urlguard::Verdict::Divergent | urlguard::Verdict::PartiallyRejected)
                }
                "ip" => {
                    use ipresolve::{Form, Policy, Reason, Verdict as V};
                    let blocked = match ipresolve::check(&input, &Policy::default()) {
                        V::Block(Reason::NotPublic { ip, .. }) => ipresolve::form(&input, ip) == Form::Legacy,
                        V::Block(Reason::LegacyForm(_) | Reason::LibcsDisagree | Reason::InetAtonPrefix(_) | Reason::Nul | Reason::NumericName) => true,
                        _ => false,
                    };
                    // Or the table itself shows it: a URL parser reads an
                    // address that the C libraries, agreeing, do not dial.
                    // "dials 1.2.3.4" as it is; "asks DNS ..." and "fails (...)" by their first word.
                    let libcs: Vec<&str> = report
                        .readings
                        .iter()
                        .filter(|r| r.reader.contains("getaddrinfo"))
                        .map(|r| if r.result.starts_with("dials ") { r.result.as_str() } else { r.result.split(' ').next().unwrap() })
                        .collect();
                    let url_reads = report.readings.iter().find(|r| r.reader.starts_with("WHATWG")).and_then(|r| r.result.strip_prefix("reads "));
                    blocked || url_reads.is_some_and(|ip| libcs.windows(2).all(|w| w[0] == w[1]) && libcs[0] != format!("dials {ip}"))
                }
                "content-type" => {
                    // Every disagreement the engine reports, except "outside the model".
                    mimeguard::guard::analyze(&input).findings.iter().any(|f| f.kind != mimeguard::guard::Kind::Unmodeled)
                }
                "data-url" => {
                    let analysis = dataurlguard::check(core::str::from_utf8(&input).unwrap());
                    let nobody = analysis.browser.is_err() && analysis.backends.iter().all(|(_, decoded)| decoded.is_err());
                    !nobody && analysis.max_severity() >= Some(dataurlguard::Severity::Medium)
                }
                "domain" => {
                    use idnaguard::compare::{compare, Standard, Verdict as V};
                    let cmp = compare(core::str::from_utf8(&input).unwrap());
                    let only_strict = cmp.outcomes.iter().all(|o| o.result.is_ok() || o.standard == Standard::Idna2008Strict);
                    cmp.verdict == V::Divergent || (cmp.verdict == V::PartlyRejected && !only_strict)
                }
                "cookie" => {
                    let analysis = cookieguard::desync::analyze(&input);
                    let all_reject = cookieguard::models::Model::ALL.iter().all(|&m| analysis.view(m).is_none());
                    !analysis.differences.is_empty() && !all_reject
                }
                "base64" => {
                    let lint = b64strict::lint::lint(&input);
                    // Text no strict codec takes, which some decoder still accepts.
                    !lint.canonical() && lint.readings.iter().any(|r| r.bytes.is_some())
                }
                "email" => {
                    use emailguard::desync::Verdict as V;
                    use emailguard::models::Reading;
                    let text = core::str::from_utf8(&input).unwrap();
                    let analysis = emailguard::desync::analyze(text);
                    let accepted = analysis.accepting().count();
                    let refused = analysis.views.iter().filter(|view| view.reading == Reading::Reject).count();
                    let split = matches!(analysis.verdict(), V::LocalSplit | V::DomainSplit);
                    let hazard = emailguard::hazards::scan(text).iter().any(|hazard| hazard.kind.severity() >= emailguard::hazards::Severity::Medium);
                    // Somebody reads it, and: two read different mailboxes, or a
                    // parser does not read its own answer back, or somebody
                    // refuses it, or it has what mail software treats in its own way.
                    accepted > 0 && (split || !analysis.unstable().is_empty() || refused > 0 || hazard)
                }
                _ => continue,
            };
            assert_eq!(divergent, engine, "{} {:?}: report says {:?}", kind.name, String::from_utf8_lossy(&input), report.verdict);
            total += 1;
        }
    }
    println!("oracle: {total} inputs: every verdict equals the engine's own judgement");
}

#[test]
fn a_canonical_form_is_consistent_and_stable() {
    let mut total = 0;
    for kind in KINDS {
        for input in inputs(kind.name, kind.example, 6000) {
            let Ok(report) = check(kind.name, &input) else { continue };
            let Some(canonical) = report.canonical else { continue };
            let again = check(kind.name, canonical.as_bytes()).expect("a canonical form is text");
            assert_eq!(again.verdict, Verdict::Consistent, "{}: canonical form {canonical:?} of {:?} is not consistent: {}", kind.name, String::from_utf8_lossy(&input), again.summary);
            assert_eq!(again.canonical.as_deref(), Some(canonical.as_str()), "{}: canonical form of {:?} is not stable", kind.name, String::from_utf8_lossy(&input));
            total += 1;
        }
    }
    assert!(total > 1000, "too few canonical forms exercised: {total}");
    println!("robustness: {total} canonical forms re-checked: each is consistent and its own canonical form");
}

#[test]
fn canon_email_is_the_canonical_form_of_check_email() {
    let example = KINDS.iter().find(|k| k.name == "email").expect("the email kind").example;
    let mut texts: Vec<String> = inputs("email", example, 6000).into_iter().filter_map(|input| String::from_utf8(input).ok()).collect();
    // Addresses as people write them, in either case, sometimes with quotes
    // around a local part that needs none, an A-label or a one-label domain.
    let mut rng = Rng(0x0E3A_11CA_5E0F_D0E5);
    let word = |rng: &mut Rng, letters: &[u8], least: usize| -> String { (0..least + rng.below(7)).map(|_| letters[rng.below(letters.len())] as char).collect() };
    for _ in 0..1500 {
        let mut local = word(&mut rng, b"abcdeXYZ0189", 1);
        for _ in 0..rng.below(3) {
            local.push(['.', '+', '_', '-', '\'', '%', '!'][rng.below(7)]);
            local.push_str(&word(&mut rng, b"abcdeXYZ0189", 1));
        }
        if rng.below(5) == 0 {
            local = format!("\"{local}\"");
        }
        let mut domain: Vec<String> = (0..1 + rng.below(3)).map(|_| word(&mut rng, b"abcdeXYZ0189-", 1)).collect();
        domain.push(["com", "ORG", "example", "xn--bcher-kva", "c"][rng.below(5)].to_string());
        texts.push(format!("{local}@{}", domain.join(".")));
    }
    let (mut given, mut refused) = (0, 0);
    for text in texts {
        let report = check("email", text.as_bytes()).expect("text");
        match (proofkit::canon::canonicalize("email", &text), report.canonical) {
            (Ok(canonical), Some(reported)) => {
                assert_eq!(canonical, reported, "{text:?}");
                given += 1;
            }
            (Err(reason), None) => {
                assert!(reason.starts_with("email: ") && printable(&reason) && reason.len() < 600, "{text:?}: {reason:?}");
                refused += 1;
            }
            (canon, check) => panic!("{text:?}: canon email says {canon:?}, check email {check:?}"),
        }
    }
    assert!(given > 300 && refused > 1000, "too few addresses exercised: {given} given, {refused} refused");
    println!("robustness: {} addresses: canon email gives the canonical form of check email for {given} and the check's reason for the other {refused}", given + refused);
}

// ---- files (proofkit scan) ---------------------------------------------------

use proofkit::scan::{self, FileReport, FILE_KINDS};

/// A small file of each kind with something of everything in it.
fn file_sample(kind: &str) -> &'static [u8] {
    match kind {
        "dockerfile" => b"# syntax=docker/dockerfile:1\nFROM alpine AS base\nARG A=1\nENV K=v \\\n  x=2\nRUN <<EOF\necho hi\nUSER app\nEOF\nCOPY --from=0 a b\nONBUILD RUN x\nUSER +0\nHEALTHCHECK NONE\n",
        "env" => b"A=1\nexport B=\"two\"\nC='x'\nD=${A:-x}\nE=a#b\nF= # c\nG=$A\nH=\"multi\nline\"\n# comment\nI: yaml\n",
        "terraform" => b"resource \"a\" \"b\" {\n  x = 1e3\n  y = <<EOT\n${a}\nEOT\n  z = [for v in l : v if v]\n  w = <<-EOT\n  EOT\n  t = \"%{~ if c }x%{ endif }\"\n}\n",
        "toml" => b"a = 1\n[t]\nb = \"x\"\nc = [1, 2.5, 1979-05-27T07:32:00Z, \"s\"]\nd = { x = 1, }\n[[arr]]\ne = 0x1F\nf = 9007199254740993\n\"\" = 1\ng.h.i = -0.0\n",
        "json" => b"{\"a\": [1, 2.5e3, -0, 9007199254740993, \"\\ud83d\", 1e999], // c\n \"b\": null, \"n\": NaN,}",
        "csv" => b"id,name\r\n1,\"a\r\nb\"\r\n2,\"x\"\"y\"\n\n3;4\t5|6\n7,\"unclosed\n",
        _ => b"[core]\n\tbare = false ; c\n[remote \"origin\"]\n\turl = https://u:p@example.com/x.git\n[url \"git@x:\"]\n\tinsteadOf = https://x/\n[include]\n\tpath = ~/.gitconfig\n[alias]\n\tst = status\n[color]\n\tui = #fff\n",
    }
}

fn file_alphabet(kind: &str) -> &'static [u8] {
    match kind {
        "dockerfile" => b"FROMRUNUSERARGENVCOPYADD <<-EOF\n\\`#=\"' \t$[]{}:@,.0aZ\r",
        "env" => b"AB_c=:\"'`$#{}\\ \t\n\rexport-.0",
        "terraform" => b"ab_=\"{}[]()<>-~%$\n \t.,:?!|&*/+0123456789eE#",
        "toml" => b"ab_=.\"'[]{},#\n \t0123456789-+:TZeExobinfa\\\r",
        "json" => b"{}[]\":,0123456789.-+eE tfnaNIy\\ud8D \n/*",
        "csv" => b"a1,;\t|\"\r\n \\\0\xef\xbb\xbf",
        _ => b"[]\"\\=;# \t\n\rabcurlcoreinsteadOfpath.-0123:@/~",
    }
}

fn files(kind: &str, count: usize) -> Vec<Vec<u8>> {
    let mut rng = Rng(kind.bytes().fold(11u64, |acc, b| acc.wrapping_mul(131).wrapping_add(u64::from(b))));
    let (sample, alphabet) = (file_sample(kind), file_alphabet(kind));
    let lines: Vec<&[u8]> = sample.split_inclusive(|&b| b == b'\n').collect();
    let mut out = vec![Vec::new(), sample.to_vec()];
    for i in 0..count {
        let mut file: Vec<u8> = match i % 5 {
            // text from the kind's own alphabet
            0 => (0..rng.below(120)).map(|_| alphabet[rng.below(alphabet.len())]).collect(),
            // the sample with a few bytes changed
            1 => {
                let mut bytes = sample.to_vec();
                for _ in 0..1 + rng.below(4) {
                    let at = rng.below(bytes.len() + 1);
                    match rng.below(3) {
                        0 if at < bytes.len() => bytes[at] = alphabet[rng.below(alphabet.len())],
                        1 if at < bytes.len() => drop(bytes.remove(at)),
                        _ => bytes.insert(at, alphabet[rng.below(alphabet.len())]),
                    }
                }
                bytes
            }
            // lines of the sample, in any order and number
            2 => (0..rng.below(12)).flat_map(|_| lines[rng.below(lines.len())].to_vec()).collect(),
            // arbitrary bytes
            3 => (0..rng.below(60)).map(|_| rng.next() as u8).collect(),
            // one piece of the sample many times over
            _ => {
                let start = rng.below(sample.len());
                let piece = &sample[start..(start + 1 + rng.below(12)).min(sample.len())];
                let mut bytes = sample[..start].to_vec();
                for _ in 0..rng.below(60) {
                    bytes.extend_from_slice(piece);
                }
                bytes
            }
        };
        if i % 97 == 0 {
            file.extend_from_slice("\u{202e}\u{1b}[31m\u{e9}".as_bytes());
        }
        out.push(file);
    }
    out
}

#[test]
fn any_file_gives_printable_findings_and_valid_reports() {
    let mut total = 0;
    let mut reports = Vec::new();
    for kind in FILE_KINDS {
        for file in files(kind.name, 3000) {
            for show_values in [false, true] {
                let found = scan::scan(kind.name, &file, show_values).expect("a known kind");
                let lines = 1 + file.iter().filter(|&&b| b == b'\n' || b == b'\r').count();
                for f in &found {
                    let shown = String::from_utf8_lossy(&file);
                    assert!(f.rule.starts_with(&format!("{}/", kind.name)), "{}: rule {}", kind.name, f.rule);
                    assert!(scan::explain(&f.rule).is_some(), "{} has no explanation ({shown:?})", f.rule);
                    assert!(f.line.is_none_or(|line| (1..=lines + 1).contains(&line)), "{}: line {:?} of {lines} in {shown:?}", f.rule, f.line);
                    // What was not compared never passes for a clean file; what nobody reads never fails one.
                    assert!(!f.rule.ends_with("/not-checked") || f.severity == Severity::Medium, "{}", f.rule);
                    assert!(!f.rule.ends_with("/invalid") || f.severity == Severity::Low, "{}", f.rule);
                }
                let report = FileReport::of("some dir/a file", kind.name, found);
                let text = report.render(Severity::Low, false);
                assert!(text.chars().all(|c| c == '\n' || !c.is_control()), "{}: control character in {text:?}", kind.name);
                assert!(!text.contains('\u{202e}'), "{}: bidi override in {text:?}", kind.name);
                let line = json::to_string(&report.to_json(Severity::Medium));
                assert!(json::parse(&line).is_some() && !line.contains('\n'), "{}: not one line of JSON: {line}", kind.name);
                for annotation in report.github(Severity::Low).lines() {
                    assert!(annotation.starts_with("::") && annotation.chars().all(|c| !c.is_control()), "{}: {annotation:?}", kind.name);
                }
                if total % 50 == 0 {
                    reports.push(report);
                }
                total += 1;
            }
        }
    }
    let log = json::to_string(&scan::sarif(&reports, &[], &[], Severity::Low));
    assert!(json::parse(&log).is_some() && log.chars().all(|c| !c.is_control()));
    println!("robustness: {total} hostile files across {} kinds: no panic, every finding explained, printable text, valid JSON and SARIF", FILE_KINDS.len());
}

/// Some readers drop a byte order mark and read what follows, so what they
/// part on there is reported behind a mark as without one, and the mark on top
/// of it. A document that nobody reads gains nothing by a mark.
#[test]
fn a_byte_order_mark_adds_a_finding_and_hides_none() {
    let example = KINDS.iter().find(|k| k.name == "json").expect("the json kind").example;
    // The findings without the mark's own, and the lines that one names.
    let split = |findings: &[Finding]| -> (Vec<(Option<usize>, String, String)>, Vec<Option<usize>>) {
        let (marks, others): (Vec<&Finding>, Vec<&Finding>) = findings.iter().partition(|f| f.rule == "json/byte-order-mark");
        let mut others: Vec<_> = others.iter().map(|f| (f.line, f.rule.clone(), f.message.clone())).collect();
        others.sort();
        (others, marks.iter().map(|f| f.line).collect())
    };
    let (mut read, mut unread) = (0, 0);
    for plain in inputs("json", example, 24000).into_iter().chain(files("json", 3000)) {
        // A mark of UTF-8 belongs to text in UTF-8, not to UTF-16.
        if core::str::from_utf8(&plain).is_err() || plain.contains(&0) {
            continue;
        }
        let marked = [b"\xef\xbb\xbf", plain.as_slice()].concat();
        let shown = String::from_utf8_lossy(&plain);
        let (value, value_marked) = (check("json", &plain).unwrap(), check("json", &marked).unwrap());
        let somebody_reads_it = value.verdict != Verdict::Rejected;
        assert_eq!(split(&value_marked.findings), (split(&value.findings).0, vec![None; usize::from(somebody_reads_it)]), "check json {shown:?}");
        assert_eq!(value_marked.verdict, if somebody_reads_it { Verdict::Divergent } else { Verdict::Rejected }, "check json {shown:?}");
        let (file, file_marked) = (scan::scan("json", &plain, true).unwrap(), scan::scan("json", &marked, true).unwrap());
        assert_eq!(split(&file_marked), (split(&file).0, vec![Some(1); usize::from(somebody_reads_it)]), "scan {shown:?}");
        if somebody_reads_it {
            read += 1;
        } else {
            unread += 1;
        }
    }
    assert!(read > 1000 && unread > 1000, "too few documents exercised: {read} read, {unread} not");
    println!("robustness: {} JSON documents behind a byte order mark: the findings are those without it, and the mark for the {read} that somebody reads", read + unread);
}

#[test]
fn a_file_finding_is_the_engines_finding() {
    let (mut total, mut compared, mut inside) = (0, 0, 0);
    for kind in FILE_KINDS {
        for file in files(kind.name, 3000) {
            total += 1;
            let found = scan::scan(kind.name, &file, false).expect("a known kind");
            if found.iter().any(|f| f.rule.ends_with("/not-checked")) && kind.name != "terraform" {
                continue;
            }
            let mut ours: Vec<(usize, &str)> = found.iter().map(|f| (f.line.unwrap_or(0), f.rule.split_once('/').unwrap().1)).collect();
            ours.sort();
            let text = core::str::from_utf8(&file);
            let shown = String::from_utf8_lossy(&file);
            match kind.name {
                // One finding for each finding of the engine, on the same line.
                "dockerfile" => {
                    let mut engine: Vec<(usize, &str)> = dockerguard::lint(&file).findings.iter().map(|f| (f.line.max(1), f.rule.name)).collect();
                    engine.sort();
                    assert_eq!(ours, engine, "{shown:?}");
                }
                "terraform" => {
                    let mut engine: Vec<(usize, &str)> = hclguard::lint::lint(&file).iter().map(|f| (f.line.max(1), if f.rule.name() == "nesting-limit" { "not-checked" } else { f.rule.name() })).collect();
                    engine.sort();
                    assert_eq!(ours, engine, "{shown:?}");
                }
                "toml" => {
                    let Ok(text) = text else { continue };
                    match tomlguard::lint(text) {
                        Ok(engine) => {
                            let mut engine: Vec<(usize, &str)> = engine.iter().map(|f| (f.line.max(1) as usize, f.rule.code())).collect();
                            engine.sort();
                            assert_eq!(ours, engine, "{shown:?}");
                        }
                        Err(error) => assert_eq!(ours, [(error.line.max(1) as usize, "invalid")], "{shown:?}"),
                    }
                }
                "gitconfig" => match gitconfig::lint::lint(&file) {
                    Ok(engine) => {
                        let mut engine: Vec<usize> = engine.iter().map(|f| f.line.max(1)).collect();
                        engine.sort();
                        assert_eq!(ours.iter().map(|(line, _)| *line).collect::<Vec<_>>(), engine, "{shown:?}");
                    }
                    Err(error) => assert_eq!(ours, [(error.line().max(1), "invalid")], "{shown:?}"),
                },
                // A hazard for each hazard of the engine, in JSON every strict parser takes.
                "json" => {
                    if jsonguard::parse(&file).is_err() {
                        continue;
                    }
                    assert_eq!(found.len(), jsonguard::hazards(&file).len(), "{shown:?}");
                    assert_eq!(found.is_empty(), !jsonguard::is_divergent(&file), "{shown:?}");
                }
                // High exactly when loaders that read the file read different
                // values; and nothing at all inside the portable grammar,
                // where the engine proves that they cannot.
                "env" => {
                    let Ok(text) = text else { continue };
                    let loads = dotenv_canon::Loader::new().load_all(text);
                    let split = dotenv_canon::format::disagreement(&loads, &[]);
                    let reading: Vec<usize> = (0..6).filter(|&i| loads[i].error.is_none()).collect();
                    let split_keys = split.keys.iter().filter(|key| reading.iter().any(|&i| key.values[i] != key.values[reading[0]])).count();
                    assert_eq!(found.iter().filter(|f| f.severity == Severity::High).count(), split_keys, "{shown:?}");
                    let refusing = split.errors.iter().filter(|error| error.is_some()).count();
                    assert_eq!(found.iter().any(|f| f.severity == Severity::Medium), (1..6).contains(&refusing), "{shown:?}");
                    if dotenv_canon::check(text).is_empty() {
                        assert!(found.is_empty(), "inside the portable grammar: {shown:?}: {found:?}");
                        inside += 1;
                    }
                }
                // Medium or high exactly when a reader ends up with another
                // table than RFC 4180's; nothing at all inside the profile.
                _ => {
                    if text.is_err() || found.iter().any(|f| f.rule == "csv/not-comma-separated") {
                        continue;
                    }
                    let report = csvguard::lint(&file, csvguard::Profile::default());
                    assert_eq!(found.iter().any(|f| f.severity >= Severity::Medium), report.disagreeing().next().is_some(), "{shown:?}: {found:?}");
                    if report.violations.is_empty() {
                        assert!(found.is_empty(), "inside the portable profile: {shown:?}: {found:?}");
                        inside += 1;
                    }
                }
            }
            compared += 1;
        }
    }
    assert!(compared > total * 2 / 3 && inside > 100, "{compared} of {total} compared, {inside} inside a profile");
    println!("oracle: {compared} generated files across {} kinds: every finding is the engine's (same rule, same line), and a file inside an engine's portable profile has none", FILE_KINDS.len());
}

#[test]
fn values_do_not_reach_a_report_unless_asked_for() {
    const MARK: &str = "Zq9xVal";
    let mut rng = Rng(0x5eed);
    let mut total = 0;
    let mut with_findings = 0;
    // Shapes of a value that make readers disagree, around the marker.
    let decorations = ["{m}#tail", "{m} # c", "\"{m}", "'{m}\\n'", "${{A}}{m}", "$A{m}", " {m} ", "\"{m}\\n\"", "{m}\\", "`{m}`", "{m}\"x\"", "'{m}", "{m}$", "\"a\\${m}\""];
    for _ in 0..3000 {
        let mut env = String::from("A=1\n");
        let mut csv = String::from("id,name\r\n");
        for row in 0..1 + rng.below(4) {
            let value = decorations[rng.below(decorations.len())].replace("{m}", MARK).replace("{{", "{").replace("}}", "}");
            env.push_str(&format!("KEY{row}={value}\n"));
            let cell = ["{m}\r\nx", "{m}\rx", "\"{m}\"\"", "{m}\"q", "\"{m}\nx\"", " {m} ", "{m};x", "\"{m}\" x"][rng.below(8)].replace("{m}", MARK);
            csv.push_str(&format!("{row},{cell}\r\n"));
        }
        let number = format!("9007199254740993{}", 1000 + rng.below(9000));
        let json = format!("{{\"id\": {number}, \"text\": \"{MARK}\\ud83d\", \"zero\": -0{}}}", if rng.below(2) == 0 { ", \"n\": NaN" } else { "" });
        let git = format!("[remote \"o\"]\n\turl = https://user:{MARK}@example.com/x.git\n[credential]\n\thelper = store --file {MARK}\n[user]\n\ttoken = {MARK} ; c\n");
        for (kind, file, secret) in [("env", env.as_str(), MARK), ("csv", csv.as_str(), MARK), ("json", json.as_str(), MARK), ("json", json.as_str(), &number[10..]), ("gitconfig", git.as_str(), MARK)] {
            let found = scan::scan(kind, file.as_bytes(), false).expect("a known kind");
            with_findings += usize::from(!found.is_empty());
            for f in &found {
                assert!(!f.message.contains(secret), "{kind}: {} quotes a value: {:?} (file {file:?})", f.rule, f.message);
            }
            total += 1;
        }
        // The password of a URL stays out even then.
        for f in scan::scan("gitconfig", git.as_bytes(), true).expect("a known kind") {
            assert!(!f.message.contains(MARK), "gitconfig: {} quotes a value: {:?}", f.rule, f.message);
        }
    }
    assert!(with_findings > total * 3 / 4, "{with_findings} of {total} files had findings");
    println!("robustness: {total} generated .env, CSV, JSON and git config files with a marked value ({with_findings} with findings): no finding quotes it");
}

/// What `scan` reports for a file, on a thread with a stack of 1 MiB: the
/// main thread of a Windows program and the default of a WebAssembly module.
fn on_a_small_stack(kind: &'static str, file: Vec<u8>) -> Vec<String> {
    let run = move || scan::scan(kind, &file, false).expect("a known kind").into_iter().map(|f| f.rule).collect();
    std::thread::Builder::new().stack_size(1 << 20).spawn(run).expect("a thread").join().expect("no panic")
}

#[test]
fn files_built_to_exhaust_the_stack_end_in_a_report() {
    let nest = |open: &str, middle: &str, close: &str, depth: usize| format!("{}{middle}{}", open.repeat(depth), close.repeat(depth)).into_bytes();
    let mut total = 0;
    let mut not_checked = 0;
    let mut run = |kind: &'static str, file: Vec<u8>, expect_not_checked: Option<bool>| {
        let rules = on_a_small_stack(kind, file);
        let refused = rules.iter().any(|rule| rule.ends_with("/not-checked"));
        if let Some(expected) = expect_not_checked {
            assert_eq!(refused, expected, "{kind}: {rules:?}");
        }
        not_checked += usize::from(refused);
        total += 1;
    };
    for depth in [1usize, 31, 32, 33, 63, 64, 65, 127, 128, 129, 1000, 100_000, 1_000_000] {
        // At a limit and just inside it the file is compared; past it, said not to be.
        // JSON has no such limit: a file of any depth is compared (and past
        // the depth all three read, json/deep-nesting says so; see below).
        run("json", nest("[", "1", "]", depth), Some(false));
        run("json", nest("{\"a\":", "1", "}", depth), Some(false));
        // Never closed: nobody reads it.
        run("json", nest("[", "", "", depth), Some(false));
        run("env", [b"K=".to_vec(), nest("${A:-", "x", "}", depth)].concat(), Some(depth > 32));
        run("env", format!("A=1\n{}B=2\n", "# c\n".repeat(depth)).into_bytes(), Some(depth > 1000));
        run("toml", format!("{} = 1\n", vec!["a"; depth].join(".")).into_bytes(), Some(depth > 64));
        run("toml", format!("[{}]\n", vec!["a"; depth].join(".")).into_bytes(), Some(depth > 64));
        run("toml", format!("[[{}]]\n", vec!["\"a.b\""; depth].join(" . ")).into_bytes(), Some(depth > 64));
        run("toml", format!("a = {{ {} = 1 }}\n", vec!["b"; depth].join(".")).into_bytes(), Some(depth > 64));
        // The engines' own limits take these: any report will do.
        run("toml", [b"a = ".to_vec(), nest("[", "1", "]", depth), b"\n".to_vec()].concat(), None);
        run("toml", [b"a = ".to_vec(), nest("{ b = ", "1", " }", depth), b"\n".to_vec()].concat(), None);
        run("terraform", [b"x = ".to_vec(), nest("[", "1", "]", depth), b"\n".to_vec()].concat(), None);
        run("terraform", [b"x = ".to_vec(), nest("(", "1", ")", depth), b"\n".to_vec()].concat(), None);
        run("terraform", nest("b {\n", "", "}\n", depth), None);
        run("terraform", [b"x = \"".to_vec(), nest("${\"", "a", "\"}", depth), b"\"\n".to_vec()].concat(), None);
        run("terraform", format!("x = {}1\n", "-".repeat(depth)).into_bytes(), None);
        run("terraform", format!("x = {}1\n", "1 + ".repeat(depth)).into_bytes(), None);
        run("dockerfile", format!("FROM alpine\n{}", "RUN <<EOF\nUSER app\nEOF\n".repeat(depth.min(100_000))).into_bytes(), Some(false));
        run("dockerfile", format!("FROM alpine\nRUN a{}\n", " \\\n  && b".repeat(depth.min(200_000))).into_bytes(), Some(false));
        run("csv", format!("{}\n", "\"".repeat(depth)).into_bytes(), Some(false));
        run("csv", format!("a{}\n", ",".repeat(depth.min(200_000))).into_bytes(), Some(false));
        run("gitconfig", format!("[a \"{}\"]\n\tb = c\n", "\\\\".repeat(depth)).into_bytes(), Some(false));
        run("gitconfig", format!("[url \"https://e.example/\"]\n{}", (0..depth.min(120_000)).map(|i| format!("\tinsteadOf = x{i}\n")).collect::<String>()).into_bytes(), Some(depth > 2000));
    }
    assert!(not_checked > 50, "{not_checked}");
    // What the JSON files above came to, on the same stack.
    for depth in [jsonguard::NESTING_ALL_READ, jsonguard::NESTING_ALL_READ + 1, 1_000_000] {
        let deep = depth > jsonguard::NESTING_ALL_READ;
        assert_eq!(on_a_small_stack("json", nest("{\"a\":", "1", "}", depth)), if deep { vec!["json/deep-nesting"] } else { vec![] }, "{depth}");
        assert_eq!(on_a_small_stack("json", nest("[", "", "", depth)), ["json/invalid"], "{depth}");
    }
    println!("robustness: {total} files built to exhaust a parser, on a 1 MiB stack: every one ends in a report ({not_checked} as not-checked)");
}

#[test]
fn addresses_built_to_exhaust_the_stack_end_in_a_verdict() {
    // The email engine goes one level down for every nested comment and for
    // every colon. proofkit runs it on at most 1,024 bytes; here every such
    // address made of one or two repeated characters is checked on a stack
    // of 512 KiB, half of the smallest a program or a WebAssembly module has.
    fn on_a_small_stack(values: Vec<String>) -> Vec<Verdict> {
        let run = move || values.iter().map(|value| check("email", value.as_bytes()).expect("text").verdict).collect();
        std::thread::Builder::new().stack_size(512 << 10).spawn(run).expect("a thread").join().expect("no panic")
    }
    let special = "()<>[]:;@,.\\\" \t\r\na=?%!";
    let mut units: Vec<String> = special.chars().map(String::from).collect();
    units.extend(special.chars().flat_map(|a| special.chars().map(move |b| format!("{a}{b}"))));
    let mut values = Vec::new();
    for unit in &units {
        let filled = unit.repeat(1000 / unit.len());
        // Alone, in front of an address, behind one, inside angle brackets, and closed again.
        values.push(filled.clone());
        values.push(format!("{filled}a@b.c"));
        values.push(format!("a@b.c{filled}"));
        values.push(format!("x <{filled}a@b.c>"));
        if unit == "(" {
            values.push(format!("{}{}a@b.c", "(".repeat(500), ")".repeat(500)));
            values.push(format!("a@b.c{}{}", "(".repeat(500), ")".repeat(500)));
        }
    }
    assert!(values.iter().all(|value| value.len() <= 1024));
    let count = values.len();
    let verdicts = on_a_small_stack(values);
    assert!(verdicts.iter().all(|verdict| *verdict != Verdict::NotChecked), "within the limit, every address is compared");
    // Past the limit nothing is run, whatever the shape, on the same stack.
    let past: Vec<String> = units.iter().map(|unit| format!("{}a@b.c", unit.repeat(3_000_000 / unit.len()))).collect();
    let past_count = past.len();
    assert!(on_a_small_stack(past).iter().all(|verdict| *verdict == Verdict::NotChecked));
    println!("robustness: {count} addresses of repeated characters at the 1,024-byte limit, on a 512 KiB stack: every one ends in a verdict; {past_count} of three million bytes are not checked");
}

#[test]
fn values_built_to_exhaust_the_stack_end_in_a_verdict() {
    // The value check, the canonical form and proofkit's own JSON reader, on
    // the same 1 MiB stack: what each says at this depth, and that each gave
    // an answer rather than the end of the process.
    fn on_a_small_stack(value: Vec<u8>) -> (Verdict, Vec<String>, Result<String, String>, bool) {
        let run = move || {
            let text = String::from_utf8(value.clone()).expect("text");
            let report = check("json", &value).expect("json takes any bytes");
            let rules = report.findings.iter().map(|f| f.rule.clone()).collect();
            (report.verdict, rules, proofkit::canon::canonicalize("json", &text), json::parse(&text).is_some())
        };
        std::thread::Builder::new().stack_size(1 << 20).spawn(run).expect("a thread").join().expect("no panic")
    }
    let nest = |open: &str, middle: &str, close: &str, depth: usize| format!("{}{middle}{}", open.repeat(depth), close.repeat(depth)).into_bytes();
    let all_read = jsonguard::NESTING_ALL_READ;
    let (mut total, mut deep) = (0, 0);
    for depth in [1usize, 64, 127, 128, 129, 130, 1000, all_read, all_read + 1, 100_000, 1_000_000, 5_000_000] {
        // The check reads any depth; past the depth all three read, some of
        // them refuse the document, with NaN in it or without. canon and
        // proofkit's own reader build the value: 128 levels.
        for (value, plain) in [(nest("[", "1", "]", depth), true), (nest("{\"a\":", "1", "}", depth), true), (nest("[\"]\",", "1", "]", depth), true), (nest("[", "NaN", "]", depth), false)] {
            let (verdict, rules, canonical, parsed) = on_a_small_stack(value);
            let want = match (plain, depth > all_read) {
                (true, false) => (Verdict::Consistent, vec![]),
                (true, true) => (Verdict::Divergent, vec!["json/deep-nesting".to_string()]),
                (false, false) => (Verdict::Divergent, vec!["json/nan-infinity-literal".to_string()]),
                (false, true) => (Verdict::Divergent, vec!["json/nan-infinity-literal".to_string(), "json/deep-nesting".to_string()]),
            };
            assert_eq!((verdict, rules), want, "{depth} levels");
            if depth > 128 {
                assert!(canonical.is_err_and(|error| error.contains("nested deeper than 128 levels")) && !parsed, "{depth} levels");
            } else {
                assert_eq!((canonical.is_ok(), parsed), (plain, plain), "{depth} levels");
            }
            deep += usize::from(depth > all_read);
            total += 1;
        }
        // Never closed: nobody reads it, at any depth.
        for value in [nest("[", "", "", depth), nest("{\"a\":", "", "", depth), nest("[", "NaN", "", depth)] {
            let (verdict, rules, canonical, parsed) = on_a_small_stack(value);
            assert_eq!((verdict, rules), (Verdict::Rejected, vec![]), "{depth} levels, never closed");
            assert!(canonical.is_err() && !parsed);
            total += 1;
        }
    }
    println!("robustness: {total} JSON values built to exhaust a parser, on a 1 MiB stack: check, canon and proofkit's own reader all answer ({deep} as deeper than all three read)");
}

// ---- the MCP server (proofkit mcp) ---------------------------------------------

/// What a tool call came to: the summary, the structured result (`Null`
/// when there is none) and whether the tool reported an error. A call that
/// the server could not answer with a result (a handler that panicked, a
/// result outside the tool's own output schema) fails the test here.
fn tool_call(server: &mut mcpserve::Server, tool: &str, arguments: json::Json) -> (String, json::Json, bool) {
    let version = json::obj(vec![("io.modelcontextprotocol/protocolVersion", json::s("2026-07-28"))]);
    let params = json::obj(vec![("_meta", version), ("name", json::s(tool)), ("arguments", arguments)]);
    let request = json::obj(vec![("jsonrpc", json::s("2.0")), ("id", json::n(1)), ("method", json::s("tools/call")), ("params", params)]);
    let request = json::to_string(&request);
    let reply = server.handle(&request).expect("a request is answered");
    assert!(!reply.contains('\n'), "{tool}: an answer is one line");
    let message = json::parse(&reply).unwrap_or_else(|| panic!("{tool}: the answer is not JSON: {reply}"));
    let result = json::get(&message, "result").unwrap_or_else(|| panic!("{tool}: no result for {request}: {reply}"));
    let content = json::get(result, "content").and_then(json::as_array).expect("content");
    let summary = json::get(&content[0], "text").and_then(json::as_str).expect("a summary").to_string();
    let structured = json::get(result, "structuredContent").cloned().unwrap_or(json::Json::Null);
    (summary, structured, json::get(result, "isError").and_then(json::as_bool).expect("isError"))
}

fn printable(text: &str) -> bool {
    text.chars().all(|c| !c.is_control()) && !text.contains('\u{202e}')
}

#[test]
fn any_tool_call_is_answered_within_its_schema() {
    let mut server = proofkit::mcp::server(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/demo"))).expect("the demo directory");
    let (mut calls, mut refused) = (0, 0);

    // check_value says what `check` says.
    for kind in KINDS {
        for input in inputs(kind.name, kind.example, 1500) {
            let Ok(value) = String::from_utf8(input) else { continue };
            let (summary, structured, is_error) = tool_call(&mut server, "check_value", json::obj(vec![("kind", json::s(kind.name)), ("value", json::s(value.as_str()))]));
            let report = check(kind.name, value.as_bytes()).expect("text is checked");
            assert!(!is_error && printable(&summary), "{} {value:?}: {summary:?}", kind.name);
            assert_eq!(json::get(&structured, "verdict").and_then(json::as_str), Some(report.verdict.as_str()), "{} {value:?}", kind.name);
            assert_eq!(json::get(&structured, "ok").and_then(json::as_bool), Some(!report.fails(Severity::Medium)), "{} {value:?}", kind.name);
            assert_eq!(json::get(&structured, "findings").and_then(json::as_array).map(<[json::Json]>::len), Some(report.findings.len()));
            calls += 1;
        }
    }

    // scan_text finds what `scan` finds.
    for kind in FILE_KINDS {
        for file in files(kind.name, 1200) {
            let Ok(content) = String::from_utf8(file) else { continue };
            for show_values in [false, true] {
                let arguments = json::obj(vec![("kind", json::s(kind.name)), ("content", json::s(content.as_str())), ("show_values", json::Json::Bool(show_values))]);
                let (summary, structured, is_error) = tool_call(&mut server, "scan_text", arguments);
                assert!(!is_error && printable(&summary), "{} {content:?}: {summary:?}", kind.name);
                let report = FileReport::new("text", kind, content.as_bytes(), show_values);
                let listed = json::get(&structured, "findings").and_then(json::as_array).expect("findings");
                assert_eq!(listed.len(), report.findings.len(), "{} {content:?}", kind.name);
                for (shown, found) in listed.iter().zip(&report.findings) {
                    assert_eq!(json::get(shown, "rule").and_then(json::as_str), Some(found.rule.as_str()));
                    assert_eq!(json::get(shown, "message").and_then(json::as_str), Some(found.message.as_str()));
                    assert!(printable(&found.message), "{}: {:?}", found.rule, found.message);
                }
                assert_eq!(json::get(&structured, "ok").and_then(json::as_bool), Some(!report.fails(Severity::Medium)));
                calls += 1;
            }
        }
    }

    // canonical_form gives a form or a reason.
    for (form, kind) in [("json", "json"), ("url", "url"), ("ip", "ip"), ("cidr", "ip"), ("image", "image"), ("email", "email")] {
        let example = KINDS.iter().find(|k| k.name == kind).expect("a kind").example;
        for input in inputs(kind, example, 1200) {
            let Ok(mut value) = String::from_utf8(input) else { continue };
            if form == "cidr" {
                value.push_str(["/8", "/64", "/129", "/", ""][value.len() % 5]);
            }
            let (summary, structured, is_error) = tool_call(&mut server, "canonical_form", json::obj(vec![("form", json::s(form)), ("text", json::s(value.as_str()))]));
            assert!(printable(&summary), "{form} {value:?}: {summary:?}");
            match proofkit::canon::canonicalize(form, &value) {
                Ok(canonical) => assert_eq!((is_error, json::get(&structured, "canonical").and_then(json::as_str)), (false, Some(canonical.as_str())), "{form} {value:?}"),
                Err(_) => {
                    assert!(is_error && summary.starts_with(&format!("{form}: no canonical form: ")), "{form} {value:?}: {summary}");
                    refused += 1;
                }
            }
            calls += 1;
        }
    }

    // quote_shell_words gives the line of `sh quote` and split_shell_words the
    // words of `sh split`: a quoted line splits back into its words, one with
    // several commands names them, and a line that does not split is refused
    // with the reason, as are words that no line can hold.
    let mut rng = Rng(0x5E11_5A1D_0F0A_57ED);
    let letters: Vec<char> = "ab =-~#$`'\"\\;|&<>()*?[]{}!%^\n\r\t\0\u{e9}\u{202e}\u{1b}".chars().collect();
    let word = |rng: &mut Rng| -> String { (0..rng.below(6)).map(|_| letters[rng.below(letters.len())]).collect() };
    let listed = |words: &json::Json| -> Option<Vec<String>> { json::as_array(words).map(|items| items.iter().filter_map(json::as_str).map(str::to_string).collect()) };
    let mut several = 0;
    for _ in 0..3000 {
        let words: Vec<String> = (0..1 + rng.below(4)).map(|_| word(&mut rng)).collect();
        let (summary, structured, is_error) = tool_call(&mut server, "quote_shell_words", json::obj(vec![("words", json::arr(words.iter().map(|word| json::s(word.as_str())).collect()))]));
        assert!(printable(&summary), "{words:?}: {summary:?}");
        match proofkit::shell::join(&words) {
            Ok(line) => {
                assert!(!is_error && json::get(&structured, "line").and_then(json::as_str) == Some(line.as_str()), "{words:?}: {summary:?}");
                let (summary, structured, is_error) = tool_call(&mut server, "split_shell_words", json::obj(vec![("line", json::s(line.as_str()))]));
                assert!(!is_error && printable(&summary) && json::get(&structured, "words").and_then(listed).as_ref() == Some(&words), "{line:?}: {summary:?}");
                assert!(json::get(&structured, "commands").is_none(), "{line:?}: {summary:?}");
                calls += 1;
            }
            Err(reason) => {
                assert!(is_error && words.iter().any(|word| word.contains('\0')) && summary == format!("These words make no command line: {reason}."), "{words:?}: {summary}");
                refused += 1;
            }
        }
        // The same characters as a line of their own.
        let line = words.concat();
        let (summary, structured, is_error) = tool_call(&mut server, "split_shell_words", json::obj(vec![("line", json::s(line.as_str()))]));
        assert!(printable(&summary), "{line:?}: {summary:?}");
        match proofkit::shell::commands(&line) {
            Ok(commands) => {
                assert!(!is_error && json::get(&structured, "words").and_then(listed) == Some(commands.concat()), "{line:?}: {summary}");
                let shown = json::get(&structured, "commands").and_then(json::as_array).map(|items| items.iter().filter_map(listed).collect::<Vec<_>>());
                several += usize::from(shown.is_some());
                assert_eq!(shown, (commands.len() > 1).then_some(commands), "{line:?}: {summary}");
            }
            Err(reason) => {
                assert!(is_error && summary == format!("The line does not split into words: {reason}."), "{line:?}: {summary}");
                refused += 1;
            }
        }
        calls += 2;
    }
    assert!(several > 100, "only {several} lines with more than one command");

    // explain_rule knows every rule that can be reported, and says so when it does not know one.
    let rules = scan::all_rules();
    for rule in &rules {
        let (summary, structured, is_error) = tool_call(&mut server, "explain_rule", json::obj(vec![("rule", json::s(rule.id.as_str()))]));
        assert!(!is_error && summary.starts_with(&rule.id), "{summary}");
        assert_eq!(json::get(&structured, "rules").and_then(json::as_array).map(<[json::Json]>::len), Some(1));
        let mangled: String = rule.id.chars().rev().collect();
        for id in [mangled, format!("{}/*", rule.id.split('/').next().unwrap()), format!("{}\u{202e}\u{1b}[31m", rule.id), "/*".to_string(), String::new()] {
            let (summary, _, _) = tool_call(&mut server, "explain_rule", json::obj(vec![("rule", json::s(id.as_str()))]));
            assert!(printable(&summary), "{id:?}: {summary:?}");
            calls += 1;
        }
        calls += 1;
    }

    // Arguments of any shape are for the model to fix: a tool error, never a failed request.
    let mut rng = Rng(2026);
    let pieces = [
        json::Json::Null,
        json::Json::Bool(true),
        json::n(0),
        json::n(1 << 40),
        json::s(""),
        json::s("url"),
        json::s("../../.."),
        json::s("\u{202e}\u{1b}[31m\0"),
        json::arr(vec![]),
        json::arr(vec![json::s("."), json::n(1)]),
        json::arr(vec![json::s("/"), json::s("..")]),
        json::arr(vec![json::s("csv/*"), json::s("x/y")]),
        json::obj(vec![("a", json::n(1))]),
    ];
    let keys = ["kind", "value", "content", "show_values", "paths", "only", "exclude", "disable", "notes", "limit", "form", "text", "rule", "mode", "mask_invalid", "words", "line", "extra"];
    for round in 0..8400 {
        let tool = proofkit::mcp::OWN_TOOLS[round % proofkit::mcp::OWN_TOOLS.len()];
        let arguments: Vec<(&str, json::Json)> = (0..rng.below(4)).map(|_| (keys[rng.below(keys.len())], pieces[rng.below(pieces.len())].clone())).collect();
        let (summary, _, is_error) = tool_call(&mut server, tool, json::obj(arguments));
        // Arguments outside the schema are refused by the protocol layer, in
        // its words: it escapes control characters and quotes the rest.
        let by_the_layer = summary.starts_with("Invalid arguments for tool ");
        assert!(if by_the_layer { is_error && summary.chars().all(|c| !c.is_control()) } else { printable(&summary) }, "{tool}: {summary:?}");
        refused += usize::from(is_error);
        calls += 1;
    }
    println!("robustness: {calls} tool calls of the MCP server ({refused} refused with a reason): every one answered with a result inside the tool's schema, as the command line answers");
}

// ---- secrets (find_secrets, mask_secrets) ---------------------------------------

/// `least` characters of `alphabet`, and up to `spread` - 1 more.
fn drawn(rng: &mut Rng, alphabet: &[u8], least: usize, spread: usize) -> String {
    let length = least + rng.below(spread.max(1));
    (0..length).map(|_| alphabet[rng.below(alphabet.len())] as char).collect()
}

const BASE62: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// One piece of a text: something of a secret's form, made here (no
/// credential of any form is written in this repository), or filler.
fn secret_piece(rng: &mut Rng) -> String {
    let token = |rng: &mut Rng, prefix: &str| {
        let body = drawn(rng, BASE62, 30, 1);
        format!("{prefix}{body}{}", String::from_utf8_lossy(&secretscan::check::base62_6(secretscan::check::crc32(body.as_bytes()))))
    };
    let base64 = |rng: &mut Rng, length: usize| drawn(rng, b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/", length, 1);
    let begin = |label: &str| ["-----BEGIN ", label, " KEY-----"].concat();
    match rng.below(22) {
        0 => token(rng, "ghp_"),
        1 => token(rng, "npm_"),
        2 => {
            let prefix = ["gho_", "ghu_", "ghr_"][rng.below(3)];
            token(rng, prefix)
        }
        // The checksum broken in one place, in two, and cut off.
        3 => {
            let mut bytes = token(rng, "ghp_").into_bytes();
            for _ in 0..1 + rng.below(2) {
                let at = 4 + rng.below(36);
                bytes[at] = if bytes[at] == b'x' { b'y' } else { b'x' };
            }
            String::from_utf8(bytes).expect("ASCII")
        }
        4 => {
            let kept = 34 + rng.below(6);
            token(rng, "npm_")[..kept].to_string()
        }
        5 => format!("postgres://app:{}@db.internal:5432/prod", drawn(rng, BASE62, 8, 20)),
        6 => format!("https://deploy:{}@git.example.com/app.git", drawn(rng, BASE62, 12, 12)),
        7 => format!("{} = {}", ["password", "DB_PASSWORD", "api_key", "SECRET_KEY", "client_secret", "auth_token"][rng.below(6)], drawn(rng, BASE62, 12, 28)),
        8 => format!("\"{}\": \"{}\"", ["password", "secret", "apiKey", "token"][rng.below(4)], drawn(rng, BASE62, 16, 24)),
        9 => format!("Authorization: Bearer {}", drawn(rng, BASE62, 24, 24)),
        10 => format!("비밀번호: {}", drawn(rng, BASE62, 8, 12)),
        // Placeholders and published examples.
        11 => ["password = changeme", "api_key = your-api-key", "token: xxxxxxxxxxxxxxxxxxxx", "postgres://postgres:postgres@localhost/db", "AKIAIOSFODNN7EXAMPLE", "password = ********"][rng.below(6)].to_string(),
        // Key blocks: cut off, whole with a body that is no key, and a first line alone.
        12 => format!("{}\n{}\n{}\n", begin("RSA PRIVATE"), base64(rng, 64), base64(rng, 64)),
        13 => format!("{}\n{}\n{}\n-----END {} KEY-----\n", begin("PRIVATE"), base64(rng, 64), base64(rng, 40), "PRIVATE"),
        14 => begin(["OPENSSH PRIVATE", "EC PRIVATE", "ENCRYPTED PRIVATE", "DSA PRIVATE"][rng.below(4)]),
        15 => format!("{}\\n{}\\n{}", begin("RSA PRIVATE"), base64(rng, 64), base64(rng, 30)),
        // The shape of a JWT.
        16 => format!("eyJhbGciOiJIUzI1NiJ9.{}.{}", drawn(rng, BASE62, 20, 40), drawn(rng, BASE62, 43, 1)),
        17 => format!("{}{}", ["xoxb-", "sk_live_", "sk-ant-api03-", "glpat-", "hf_", "AKIA", "AIza", "SG.", "sk-proj-", "pypi-AgE", "AGE-SECRET-KEY-1"][rng.below(11)], drawn(rng, BASE62, 10, 60)),
        // Filler: words, punctuation, what a terminal must not be sent raw.
        18 => drawn(rng, b"abc xyz = : / @ . - _ \" ' [ ] { } # \\ \t", 0, 30),
        19 => ["\u{202e}\u{1b}[31m", "한글 텍스트", "\u{0}\u{7f}", "é", "\r\n", "［GITHUB TOKEN 1］", "[GITHUB_TOKEN_1]", "[PASSWORD_2]", "😀"][rng.below(9)].to_string(),
        20 => "\n".repeat(1 + rng.below(3)),
        _ => drawn(rng, BASE62, 0, 50),
    }
}

/// Every string in a JSON value.
fn strings_of<'a>(value: &'a json::Json, out: &mut Vec<&'a str>) {
    match value {
        json::Json::String(text) => out.push(text),
        json::Json::Array(items) => items.iter().for_each(|item| strings_of(item, out)),
        json::Json::Object(pairs) => pairs.iter().for_each(|(_, value)| strings_of(value, out)),
        _ => {}
    }
}

/// The part of a value that no answer may show, when it is long and varied
/// enough that meeting it in an answer is no coincidence: a line of the
/// body of a key (its BEGIN and END lines are not secret), a JWT after its
/// header, and of anything else what lies between the first four and the
/// last four characters.
fn hidden(kind: secretscan::Kind, value: &str) -> Option<String> {
    let part: String = match kind {
        secretscan::Kind::PrivateKey => value.replace("\\n", "\n").lines().map(str::trim).filter(|line| !line.starts_with("-----")).max_by_key(|line| line.len())?.to_string(),
        secretscan::Kind::Jwt => value.split_once('.')?.1.to_string(),
        _ => value.chars().skip(4).take(value.chars().count().saturating_sub(8)).collect(),
    };
    let mut letters: Vec<char> = part.chars().collect();
    letters.sort_unstable();
    letters.dedup();
    (part.len() >= 12 && letters.len() >= 8).then_some(part)
}

/// The first of `said` that shows `part`.
fn showing<'a>(said: &[&'a str], part: &str) -> Option<&'a str> {
    said.iter().copied().find(|text| text.contains(part))
}

#[test]
fn secrets_are_found_and_masked_as_the_engine_says_and_never_shown() {
    use secretscan::{Map, MaskOptions, Mode, Options, Verdict};
    let mut server = proofkit::mcp::server(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/demo"))).expect("the demo directory");
    let mut rng = Rng(20_261_209);
    let (mut texts, mut calls, mut found_in_all, mut replaced_in_all) = (0, 0, 0, 0);
    let rank = |verdict: Verdict| match verdict {
        Verdict::Valid => 0,
        Verdict::Unverifiable => 1,
        Verdict::Invalid => 2,
    };
    let count = |structured: &json::Json, list: &str| json::get(structured, list).and_then(json::as_array).map_or(0, <[json::Json]>::len);
    let number = |value: &json::Json, key: &str| match json::get(value, key) {
        Some(json::Json::Number(number)) => *number as usize,
        other => panic!("{key}: {other:?}"),
    };
    for round in 0..2500 {
        let mut text = String::new();
        for _ in 0..rng.below(if round % 50 == 0 { 400 } else { 12 }) {
            text.push_str(&secret_piece(&mut rng));
            text.push_str(["\n", " ", "", "\r\n", "\t", ", ", "\"\n"][rng.below(7)]);
        }
        let engine = secretscan::scan(&text, &Options::default());
        let mut by_verdict = [0usize; 3];
        for finding in &engine {
            by_verdict[rank(finding.verdict)] += 1;
        }
        let values: Vec<&str> = engine.iter().map(|finding| &text[finding.span.clone()]).collect();

        // find_secrets: the engine's findings, each at its place, and no value.
        let (summary, structured, is_error) = tool_call(&mut server, "find_secrets", json::obj(vec![("text", json::s(text.as_str())), ("limit", json::n(1000))]));
        assert!(!is_error && printable(&summary), "{text:?}: {summary:?}");
        let counts = json::get(&structured, "counts").expect("counts");
        assert_eq!([number(counts, "valid"), number(counts, "unverifiable"), number(counts, "invalid")], by_verdict, "{text:?}");
        assert_eq!(json::get(&structured, "ok").and_then(json::as_bool), Some(by_verdict[0] + by_verdict[1] == 0));
        let listed = json::get(&structured, "findings").and_then(json::as_array).expect("findings");
        assert_eq!(listed.len(), engine.len().min(1000), "{text:?}");
        if engine.len() <= 1000 {
            for (shown, finding) in listed.iter().zip(&engine) {
                let before = &text[..finding.span.start];
                let line = before.matches('\n').count() + 1;
                let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
                assert_eq!((number(shown, "line"), number(shown, "column"), number(shown, "start"), number(shown, "end")), (line, column, finding.span.start, finding.span.end), "{text:?}");
                assert_eq!(json::get(shown, "kind").and_then(json::as_str), Some(finding.kind.id()));
                assert_eq!(json::get(shown, "verdict").and_then(json::as_str), Some(finding.verdict.id()));
                assert_eq!(json::get(shown, "code").and_then(json::as_str), Some(finding.code));
            }
        }
        let mut said = vec![summary.as_str()];
        strings_of(&structured, &mut said);
        assert_eq!(said.iter().copied().find(|text| !printable(text)), None);
        for (finding, value) in engine.iter().zip(&values) {
            if let Some(part) = hidden(finding.kind, value) {
                assert_eq!(showing(&said, &part), None, "{:?} {value:?}", finding.kind);
            }
        }
        found_in_all += engine.len();
        calls += 1;

        // mask_secrets: the engine's text, and no value that it replaced.
        for (mode, invalid) in [(Mode::Partial, false), (Mode::Full, round % 2 == 0), (Mode::Token, round % 3 == 0)] {
            let arguments = json::obj(vec![("text", json::s(text.as_str())), ("mode", json::s(mode.id())), ("mask_invalid", json::Json::Bool(invalid))]);
            let (summary, structured, is_error) = tool_call(&mut server, "mask_secrets", arguments);
            assert!(!is_error && printable(&summary), "{text:?}: {summary:?}");
            let by_engine = secretscan::mask_opts(&text, &engine, &MaskOptions { mode, mask_invalid: invalid }, &Map::default());
            let masked = json::get(&structured, "masked").and_then(json::as_str).expect("masked");
            assert_eq!(masked, by_engine.text, "{text:?}");
            let replaced = engine.len() - by_engine.skipped.len();
            assert_eq!(number(&structured, "left"), by_engine.skipped.len());
            assert_eq!(json::get(&structured, "changed").and_then(json::as_bool), Some(replaced > 0));
            let unlisted: usize = json::get(&structured, "not_listed").and_then(json::as_array).map_or(0, |groups| groups.iter().map(|group| number(group, "count")).sum());
            assert_eq!(count(&structured, "replaced") + unlisted, replaced, "{text:?}");
            let counts = json::get(&structured, "counts").expect("counts");
            assert_eq!(number(counts, "valid") + number(counts, "unverifiable") + number(counts, "invalid"), replaced);
            // What the answer says beside the text itself.
            let mut said = vec![summary.as_str()];
            for (key, value) in match &structured {
                json::Json::Object(pairs) => pairs.as_slice(),
                _ => panic!("an object"),
            } {
                if key != "masked" {
                    strings_of(value, &mut said);
                }
            }
            assert_eq!(said.iter().copied().find(|text| !printable(text)), None);
            for (index, (finding, value)) in engine.iter().zip(&values).enumerate() {
                let Some(part) = hidden(finding.kind, value) else { continue };
                assert_eq!(showing(&said, &part), None, "{:?} {value:?}", finding.kind);
                // In the text, what was replaced is gone, when the engine found every place it stood at.
                if !by_engine.skipped.contains(&index) && text.matches(part.as_str()).count() == values.iter().filter(|other| other.contains(part.as_str())).count() {
                    assert!(!masked.contains(part.as_str()), "{:?} {value:?} is still in the masked text", finding.kind);
                }
            }
            replaced_in_all += replaced;
            calls += 1;
        }
        texts += 1;
    }
    assert!(found_in_all > 10_000 && replaced_in_all > 10_000, "the texts no longer exercise the tools: {found_in_all} found, {replaced_in_all} replaced");
    println!("robustness: {texts} generated texts with {found_in_all} values of a secret's form, {calls} calls of find_secrets and mask_secrets: findings and masked text are the engine's, every place is right, and no answer shows a value");
}

/// A secret where the engine once did not look: behind a finding that is
/// itself invalid (a key block that does not parse, a name that starts like
/// a token's prefix), and a key in the lines of other text. The tools answer
/// with the engine they are built on, so this fails if that engine goes back.
#[test]
fn a_secret_inside_other_text_is_found_and_masked() {
    let mut server = proofkit::mcp::server(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/demo"))).expect("the demo directory");
    let mut rng = Rng(20_261_210);
    let begin = ["-----BEGIN RSA PRIVATE", " KEY-----"].concat();
    let end = ["-----END RSA PRIVATE", " KEY-----"].concat();
    let (mut texts, mut hidden_in_all) = (0, 0);
    for round in 0..150 {
        let prefix = ["ghp_", "npm_", "gho_"][round % 3];
        let kind = if prefix == "npm_" { "npm" } else { "github" };
        let body = drawn(&mut rng, BASE62, 30, 1);
        let secret = format!("{prefix}{body}{}", String::from_utf8_lossy(&secretscan::check::base62_6(secretscan::check::crc32(body.as_bytes()))));
        let lines: Vec<String> = (0..3).map(|_| drawn(&mut rng, b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/", 64, 1)).collect();
        let (l1, l2, l3) = (&lines[0], &lines[1], &lines[2]);
        let token = vec![secret.as_str()];
        let key = vec![l1.as_str(), l2.as_str(), l3.as_str()];
        // The text, the finding it must have, and what must be gone after masking.
        let cases: Vec<(String, &str, &str, &Vec<&str>)> = vec![
            // A token between the lines of an example key block, and after a BEGIN line alone.
            (format!("{begin}\n<your key here>\n{secret}\n{end}\n"), kind, "valid", &token),
            (format!("{begin}\ntoken: {secret}\n"), kind, "valid", &token),
            // After a name, and in a path, that starts like a PyPI token.
            (format!("pypi-upload-token={secret}\n"), kind, "valid", &token),
            (format!("https://mirror.example.com/pypi-simple-index/{secret}\n"), kind, "valid", &token),
            // In the shape of a JWT that does not decode.
            (format!("eyJhbGciOiJIUzI1NiJ9.{secret}.c2ln\n"), kind, "valid", &token),
            // A key that was cut off, after a sentence that names its first line.
            (format!("The file starts with {begin} and holds the key.\n\n{begin}\n{l1}\n{l2}\n{l3}\n"), "private_key", "unverifiable", &key),
            // The same key in the added lines of a diff, in quoted mail, behind a line number,
            // and behind the name a log tool gives each line.
            (format!("+{begin}\n+{l1}\n+{l2}\n+{l3}\n"), "private_key", "unverifiable", &key),
            (format!("> {begin}\n> {l1}\n> {l2}\n> {l3}\n"), "private_key", "unverifiable", &key),
            (format!("7: {begin}\n8: {l1}\n9: {l2}\n10: {l3}\n"), "private_key", "unverifiable", &key),
            (format!("web-1  | Loaded key: {begin}\nweb-1  | {l1}\nweb-1  | {l2}\nweb-1  | {l3}\n"), "private_key", "unverifiable", &key),
        ];
        for (text, kind, verdict, gone) in &cases {
            let (summary, structured, is_error) = tool_call(&mut server, "find_secrets", json::obj(vec![("text", json::s(text.as_str()))]));
            assert!(!is_error, "{summary}");
            assert_eq!(json::get(&structured, "ok").and_then(json::as_bool), Some(false), "{text:?}");
            let findings = json::get(&structured, "findings").and_then(json::as_array).expect("findings");
            let it = findings.iter().find(|finding| json::get(finding, "kind").and_then(json::as_str) == Some(kind) && json::get(finding, "verdict").and_then(json::as_str) == Some(verdict));
            assert!(it.is_some(), "no {verdict} {kind} in {text:?}: {summary}");
            let mut said = vec![summary.as_str()];
            strings_of(&structured, &mut said);
            for part in gone.iter() {
                assert_eq!(showing(&said, part), None, "{text:?}");
            }
            for mode in ["partial", "full", "token"] {
                let (summary, structured, is_error) = tool_call(&mut server, "mask_secrets", json::obj(vec![("text", json::s(text.as_str())), ("mode", json::s(mode))]));
                assert!(!is_error, "{summary}");
                let mut said = vec![summary.as_str()];
                strings_of(&structured, &mut said);
                for part in gone.iter() {
                    assert_eq!(showing(&said, part), None, "{mode}: {text:?}");
                    hidden_in_all += 1;
                }
                assert_eq!(json::get(&structured, "changed").and_then(json::as_bool), Some(true));
            }
            texts += 1;
        }
    }
    println!("robustness: {texts} texts with a secret behind an invalid finding or in the lines of a diff, a quote or a log: found by find_secrets with the verdict it has alone, and gone from every answer of mask_secrets ({hidden_in_all} checks)");
}
