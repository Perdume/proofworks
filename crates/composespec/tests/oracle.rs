//! The recorded corpus: every case of tests/data/cases.jsonl (research/composespec/gen.py)
//! through the engine, against what docker compose v5.8.1's own `config` command (with the
//! compose-go v2.17.0 loader it embeds) printed for it, recorded in tests/data/oracle.jsonl
//! by research/composespec/record.py.
//!
//! A supported case must give the same YAML (byte for byte) or the same error message, and
//! the same warnings. The only cases the engine may report as unsupported are those whose
//! compose files hold a raw U+2028 / U+2029 (go-yaml reads them as line breaks that keep
//! their character; see `goyaml::check_line_separators`).

#[path = "support/json.rs"]
mod json;
#[path = "support/cases.rs"]
mod cases;

use std::time::Instant;

const DECODE: &str = "decoding failed due to the following error(s):\n\n";

/// What record.py normalizes: docker compose ranges over Go maps when it logs warnings and
/// when it lists decode errors.
fn normalize_error(e: &str) -> String {
    match e.strip_prefix(DECODE) {
        Some(rest) => {
            let mut lines: Vec<&str> = rest.split('\n').collect();
            lines.sort_unstable();
            format!("{DECODE}{}", lines.join("\n"))
        }
        None => String::from(e),
    }
}

fn lines(path: &str) -> Vec<json::J> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    text.split('\n').filter(|l| !l.is_empty()).map(|l| json::parse(l).unwrap_or_else(|e| panic!("{path}: {e}"))).collect()
}

#[test]
fn recorded_oracle() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");
    let cases = lines(&format!("{dir}/cases.jsonl"));
    let oracle = lines(&format!("{dir}/oracle.jsonl"));
    assert_eq!(cases.len(), oracle.len(), "cases.jsonl and oracle.jsonl differ in length");
    assert!(cases.len() >= 4_600, "corpus too small: {}", cases.len());
    let t = Instant::now();
    let (mut ok, mut errors, mut unsupported) = (0usize, 0usize, 0usize);
    let mut bad: Vec<String> = Vec::new();
    for (c, o) in cases.iter().zip(&oracle) {
        let id = c.str("id");
        assert_eq!(id, o.str("id"), "corpus order");
        let separators = c.map("files").values().any(|t| t.contains(['\u{2028}', '\u{2029}']));
        let got = cases::run(c);
        if got.unsupported {
            unsupported += 1;
            if !separators {
                bad.push(format!("{id}: reported unsupported: {}", got.error));
            }
            continue;
        }
        if separators {
            bad.push(format!("{id}: a raw line separator must be reported as unsupported"));
            continue;
        }
        let mut want_w = o.strs("warnings");
        want_w.sort();
        let mut got_w = got.warnings.clone();
        got_w.sort();
        if o.bool("ok") {
            ok += 1;
            if !got.ok {
                bad.push(format!("{id}: oracle ok, engine error: {}", got.error));
            } else if got.yaml != o.str("yaml") {
                bad.push(format!("{id}: YAML differs\n--- oracle\n{}--- engine\n{}", o.str("yaml"), got.yaml));
            }
        } else {
            errors += 1;
            let want = o.str("error");
            if got.ok {
                bad.push(format!("{id}: oracle error {want:?}, engine ok"));
            } else if normalize_error(&got.error) != want {
                bad.push(format!("{id}: error differs\n  oracle: {want:?}\n  engine: {:?}", got.error));
            }
        }
        if want_w != got_w && !bad.last().is_some_and(|b| b.starts_with(&format!("{id}:"))) {
            bad.push(format!("{id}: warnings differ\n  oracle: {want_w:?}\n  engine: {got_w:?}"));
        }
    }
    println!(
        "oracle: {} cases ({} ok, {} errors, {} unsupported), {} mismatches, {} ms",
        cases.len(),
        ok,
        errors,
        unsupported,
        bad.len(),
        t.elapsed().as_millis()
    );
    for b in bad.iter().take(10) {
        println!("{b}");
    }
    assert!(bad.is_empty(), "{} of {} cases differ from docker compose", bad.len(), cases.len());
}
