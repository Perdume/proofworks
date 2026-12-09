//! Properties that must hold for any input, however hostile:
//!
//! - a check never panics, and what it prints is safe to show and valid JSON;
//! - the verdict says what the engine says (the adapter adds wording, not
//!   judgement);
//! - a canonical form, when one is offered, is itself read consistently and
//!   is its own canonical form.

use proofkit::check::{check, KINDS};
use proofkit::json;
use proofkit::report::{Severity, Verdict};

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
        _ => b"abc",
    }
}

fn inputs(kind: &str, example: &str, count: usize) -> Vec<Vec<u8>> {
    let mut rng = Rng(kind.bytes().fold(7, |acc, b| acc * 131 + u64::from(b)));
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
