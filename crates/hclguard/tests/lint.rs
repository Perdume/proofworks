//! Lint rules, autofix, and the CANDIDATES-4 Checkov bypass.
//!
//! `tests/bypass/base.tf` is a deliberately insecure configuration (a
//! public-read S3 bucket and SSH open to 0.0.0.0/0); Checkov 3.4.14 fails it
//! on 11 checks. `exp.tf` adds `retry_ms = 1e3` and `heredoc.tf` adds an
//! empty heredoc. Terraform accepts both, but Checkov's HCL parser
//! (bc-python-hcl2 0.4.5) rejects them, so Checkov reports a parsing error
//! and 0 failed checks: the misconfigurations pass silently.
//! `make verify-full` (checkov step) reproduces that with Checkov itself;
//! this test checks that hclguard warns about exactly those lines first, and
//! that `fix` turns them into the same configuration Checkov can read.

use hclguard::canon::{eval_field, parse_field};
use hclguard::lint::{Rule, fix, lint};
use std::fs;
use std::path::PathBuf;

fn bypass(name: &str) -> Vec<u8> {
    fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/bypass")
            .join(name),
    )
    .unwrap()
}

fn ids(src: &[u8]) -> Vec<&'static str> {
    lint(src).iter().map(|f| f.rule.id()).collect()
}

/// Canonical tree and evaluated attribute values (the oracle's fields).
fn meaning(src: &[u8]) -> (String, String) {
    let (p, body) = parse_field(src);
    (p, body.map(|b| eval_field(&b)).unwrap_or_default())
}

#[test]
fn checkov_bypass_is_flagged_first() {
    let base = bypass("base.tf");
    assert!(lint(&base).is_empty(), "base.tf must be clean");
    let mut flagged = 0;
    for (name, rule, line, fixed_text) in [
        ("exp.tf", Rule::ExponentNumber, 19, "retry_ms = 1000"),
        ("heredoc.tf", Rule::EmptyHeredoc, 19, "banner = \"\""),
    ] {
        let src = bypass(name);
        assert!(
            src.starts_with(&base[..base.len() - 1]),
            "{name} must extend base.tf"
        );
        assert!(
            parse_field(&src).0.starts_with('A'),
            "{name}: Terraform accepts it"
        );
        let f = lint(&src);
        assert_eq!(f.len(), 1, "{name}: {f:?}");
        assert_eq!((f[0].rule, f[0].line), (rule, line), "{name}");
        assert!(f[0].rule.impact().contains("bc-python-hcl2 0.4.5"));
        let r = fix(&src);
        assert_eq!((r.applied, r.remaining.len()), (1, 0), "{name}");
        let out = String::from_utf8(r.source.clone()).unwrap();
        assert!(out.contains(fixed_text), "{name}: {out}");
        assert!(
            lint(&r.source).is_empty(),
            "{name}: fixed file must be clean"
        );
        assert_eq!(
            meaning(&r.source),
            meaning(&src),
            "{name}: fix changed the configuration"
        );
        flagged += 1;
    }
    println!(
        "bypass regression: base.tf clean; hclguard flags the line that hides the Checkov 3.4.14 \
         findings in {flagged}/2 bypass files (HG001, HG002), and fix restores them value-for-value"
    );
}

#[test]
fn rule_fixtures() {
    // (document, expected rule ids, expected text after `fix`)
    let cases: &[(&str, &[&str], Option<&str>)] = &[
        ("a = 1000\n", &[], None),
        ("a = \"1e3\"\n", &[], None),
        ("a = e3\n", &[], None),
        ("a = 1e3\n", &["HG001"], Some("a = 1000\n")),
        ("a = 1E3\n", &["HG001"], Some("a = 1000\n")),
        ("a = 2.5e-3\n", &["HG001"], Some("a = 0.0025\n")),
        ("a = 1e+2\n", &["HG001"], Some("a = 100\n")),
        (
            "a = [1e1, 2e1]\n",
            &["HG001", "HG001"],
            Some("a = [10, 20]\n"),
        ),
        // 401 digits: no decimal rewrite offered, the finding stays
        ("a = 1e400\n", &["HG001"], None),
        // 0.1e1 is 1 exactly; 1e-1 is not a finite binary fraction but
        // still the same 512-bit value as 0.1
        ("a = 0.1e1\n", &["HG001"], Some("a = 1\n")),
        ("a = 1e-1\n", &["HG001"], Some("a = 0.1\n")),
        ("a = <<EOT\nEOT\n", &["HG002"], Some("a = \"\"\n")),
        ("a = <<-EOT\n    EOT\n", &["HG002"], Some("a = \"\"\n")),
        ("a = <<EOT\n\nEOT\n", &[], None),
        ("a = <<EOT\nx\nEOT\n", &[], None),
        ("a = \"${~ x}\"\n", &["HG003"], None),
        ("a = \"${x ~}\"\n", &["HG003"], None),
        ("a = \"%{~ if x}y%{ endif ~}\"\n", &["HG003", "HG003"], None),
        ("a = \"${x}\"\n", &[], None),
        ("a = \"~${x}~\"\n", &[], None),
        ("a = \n", &["HG000"], None),
        ("a = 1\na = 2\n", &["HG000"], None),
        ("a = 1e3 +\n", &["HG000"], None),
    ];
    for (doc, want, fixed) in cases {
        let src = doc.as_bytes();
        assert_eq!(ids(src), *want, "{doc:?}");
        let r = fix(src);
        match fixed {
            Some(t) => {
                assert_eq!(String::from_utf8(r.source.clone()).unwrap(), *t, "{doc:?}");
                assert_eq!(meaning(&r.source), meaning(src), "{doc:?}");
                assert!(r.remaining.is_empty(), "{doc:?}");
            }
            None => assert_eq!(r.source, src, "{doc:?}: nothing to fix"),
        }
    }
    let deep = format!("a = {}1{}\n", "(".repeat(200), ")".repeat(200));
    assert_eq!(ids(deep.as_bytes()), ["HG100"]);
    println!(
        "rule fixtures: {} documents, HG000-HG003 and HG100 as expected, fixes value-preserving",
        cases.len() + 1
    );
}

fn corpus(family: &str) -> Vec<Vec<u8>> {
    let raw = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/data/{family}.docs")),
    )
    .unwrap();
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let n = u32::from_le_bytes(raw[i..i + 4].try_into().unwrap()) as usize;
        out.push(raw[i + 4..i + 4 + n].to_vec());
        i += 4 + n;
    }
    out
}

/// On every recorded document: a fix never changes what Terraform reads.
#[test]
fn fix_preserves_meaning_on_the_corpus() {
    let (mut docs, mut findings, mut applied) = (0, 0, 0);
    for fam in ["c1500", "regress", "heredoc", "parse", "eval"] {
        for d in corpus(fam) {
            let f = lint(&d);
            let r = fix(&d);
            assert_eq!(
                r.applied + r.remaining.len(),
                f.len(),
                "{:?}",
                String::from_utf8_lossy(&d)
            );
            if r.applied > 0 {
                assert_eq!(
                    meaning(&r.source),
                    meaning(&d),
                    "{:?}",
                    String::from_utf8_lossy(&d)
                );
                let after = lint(&r.source);
                assert!(
                    after
                        .iter()
                        .all(|x| x.fix.is_none() || matches!(x.rule, Rule::StripMarker)),
                    "{:?}",
                    String::from_utf8_lossy(&d)
                );
            }
            docs += 1;
            findings += f.len();
            applied += r.applied;
        }
    }
    println!(
        "fix: {docs} recorded documents, {findings} findings, {applied} fixes applied, \
         every fixed document has the same syntax tree and values"
    );
}
