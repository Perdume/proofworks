//! The manual's own examples: wrong forms are found and fixed to the manual's
//! right forms; right forms raise nothing.
mod common;

use common::examples;
use gongmun::{check, fix_all_with, rule};

#[test]
fn manual_examples() {
    let mut pos = 0;
    let mut flag = 0;
    let mut neg = 0;
    let mut fails = Vec::new();
    for ex in examples() {
        let found = check(&ex.input, &ex.opts);
        match ex.kind.as_str() {
            "pos" => {
                assert!(
                    rule(&ex.rule).is_some(),
                    "line {}: unknown rule {}",
                    ex.line,
                    ex.rule
                );
                if !found.iter().any(|f| f.rule_id == ex.rule) {
                    fails.push(format!(
                        "line {}: {} not found in {:?}: {:?}",
                        ex.line, ex.rule, ex.input, found
                    ));
                    continue;
                }
                let fixed = fix_all_with(&ex.input, &[ex.rule.as_str()], &ex.opts);
                if fixed != ex.expected {
                    fails.push(format!(
                        "line {}: fix {:?} -> {:?}, want {:?}",
                        ex.line, ex.input, fixed, ex.expected
                    ));
                    continue;
                }
                let again = check(&fixed, &ex.opts);
                if let Some(f) = again.iter().find(|f| f.rule_id == ex.rule) {
                    fails.push(format!(
                        "line {}: {} still fires after the fix: {:?}",
                        ex.line, ex.rule, f
                    ));
                    continue;
                }
                pos += 1;
            }
            "flag" => match found.iter().find(|f| f.rule_id == ex.rule) {
                Some(f) if f.fix.is_none() && f.message.contains(&ex.expected) => flag += 1,
                other => fails.push(format!(
                    "line {}: want {} without fix mentioning {:?}, got {:?}",
                    ex.line, ex.rule, ex.expected, other
                )),
            },
            "neg" => {
                if found.is_empty() {
                    neg += 1;
                } else {
                    fails.push(format!(
                        "line {}: false alarm on {:?}: {:?}",
                        ex.line, ex.input, found
                    ));
                }
            }
            k => panic!("line {}: kind {k}", ex.line),
        }
    }
    for f in &fails {
        eprintln!("{f}");
    }
    assert!(fails.is_empty(), "{} example(s) failed", fails.len());
    println!(
        "manual examples: {pos} wrong forms fixed to the manual's right form, {flag} flagged for a person, {neg} right forms with 0 false alarms"
    );
}

#[test]
fn every_rule_has_an_example() {
    let exs = examples();
    let mut missing = Vec::new();
    for r in gongmun::RULES {
        if !exs.iter().any(|e| e.rule == r.id) {
            missing.push(r.id);
        }
    }
    assert!(
        missing.is_empty(),
        "rules without a manual example: {missing:?}"
    );
    println!(
        "coverage: all {} rules have a manual example",
        gongmun::RULES.len()
    );
}
