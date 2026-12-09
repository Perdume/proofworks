//! The two hand-checkable corpora: one minimal witness per rule
//! (corpus/ambiguous/INDEX.tsv, picked from the oracle record by
//! `examples/corpus witness`) and the FINDINGS.md reproducers
//! (corpus/findings/INDEX.tsv, research/multiguard/findings/findings.py).
use multiguard::{Policy, Rule, diagnose, verify, verify_with};

/// Undoes the TSV escaping: `\\`, `\r`, `\n`, `\t`, `\xNN`.
fn unesc(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            match b[i + 1] {
                b'x' => {
                    out.push(u8::from_str_radix(&s[i + 2..i + 4], 16).unwrap());
                    i += 4;
                    continue;
                }
                b'r' => out.push(b'\r'),
                b'n' => out.push(b'\n'),
                b't' => out.push(b'\t'),
                c => out.push(c),
            }
            i += 2;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn rows(tsv: &str) -> Vec<Vec<&str>> {
    tsv.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').collect()).collect()
}

/// The rule fires on the request: as the framing error or among the findings.
fn fires(rule: Rule, ct: &[u8], body: &[u8]) -> bool {
    let d = diagnose(ct, body);
    match d.form {
        Err(r) => r.rule == rule,
        Ok(_) => d.findings.iter().any(|f| f.rule == rule),
    }
}

#[test]
fn every_rule_has_a_witness() {
    let rows = rows(include_str!("../corpus/ambiguous/INDEX.tsv"));
    assert_eq!(rows.len(), Rule::ALL.len());
    for (row, rule) in rows.iter().zip(Rule::ALL) {
        assert_eq!(row[0], rule.code());
        let (ct, body) = (unesc(row[2]), unesc(row[3]));
        assert!(fires(rule, &ct, &body), "{rule}: witness {} does not fire it", row[1]);
        let info = rule.info();
        if info.framing {
            // Framing rules apply whatever the targets.
            assert_eq!(verify_with(&ct, &body, &Policy::AMBIGUITY_ONLY).unwrap_err().rule, rule);
            assert!(verify_with(&ct, &body, &Policy::targets(multiguard::Targets::NONE)).is_err());
        } else if rule == Rule::P01UnsafeFilename {
            assert_eq!(verify(&ct, &body).unwrap_err().rule, rule);
            assert!(verify_with(&ct, &body, &Policy::AMBIGUITY_ONLY).is_ok());
        } else {
            // Semantic rules: rejected for the parsers the rule protects, the note
            // names those that read the witness differently.
            assert!(verify_with(&ct, &body, &Policy::targets(info.protects)).is_err(), "{rule}");
            let differ = row[4].strip_prefix("differ: ").unwrap();
            for name in differ.split(',') {
                assert!(info.protects.contains(multiguard::Target::from_name(name).unwrap()), "{rule}: {name}");
            }
        }
    }
    eprintln!("ambiguity corpus: {} rules, each with a witness that fires it", rows.len());
}

#[test]
fn findings_are_rejected() {
    let rows = rows(include_str!("../corpus/findings/INDEX.tsv"));
    assert_eq!(rows.len(), 18);
    for row in &rows {
        let rule = Rule::lookup(row[1]).unwrap();
        let (ct, body) = (unesc(row[2]), unesc(row[3]));
        assert!(fires(rule, &ct, &body), "{}: {rule} does not fire; {:?}", row[0], diagnose(&ct, &body).findings);
        assert!(verify(&ct, &body).is_err(), "{}", row[0]);
    }
    eprintln!("findings: {} reproducers, each rejected with its rule", rows.len());
}
