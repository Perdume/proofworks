//! Soundness gate, replayed without the oracles.
//!
//! `tests/data/oracle-record.tsv` holds, for every request of the generated
//! sets (bounded-exhaustive `x`, random `r`, random well-formed `c`) and the real producer corpus
//! (`p`), the digest of the view each of the eleven parser configurations
//! produced (research/multiguard/record.py). This test regenerates the
//! requests, checks they are byte-identical to what was recorded, and
//! requires, for every target parser T: every body multiguard accepts under
//! `Policy::targets(T)` was read by T exactly as multiguard reads it.
//! Acceptance under a larger target set implies acceptance under each of its
//! members, so this covers every target set, `Targets::ALL` included.
mod common;

use common::{cases, view};
use multiguard::{Target, diagnose};

#[test]
fn every_accepted_body_is_read_identically_by_every_target() {
    let rec = common::record();
    let xs = cases::x_set();
    let real = common::real();
    let mut accepted = [0usize; 11];
    let (mut total, mut framing, mut framing_split, mut all_ok, mut all_split_rejected, mut splits, mut consensus_rejected) = (0, 0, 0, 0, 0, 0, 0);
    let mut failures = Vec::new();
    for e in &rec {
        total += 1;
        let (name, ct, body) = match e.set {
            'x' => {
                let (ct, b) = xs[e.index].render();
                (cases::case_id(&ct, &b), ct, b)
            }
            'r' => {
                let (ct, b) = cases::r_case(e.index as u64).render();
                (cases::case_id(&ct, &b), ct, b)
            }
            'c' => {
                let (ct, b) = cases::c_case(e.index as u64).render();
                (cases::case_id(&ct, &b), ct, b)
            }
            'p' => real[e.index].clone(),
            s => panic!("unknown set {s}"),
        };
        assert_eq!(name, e.id, "generator drift at {}{}: re-record", e.set, e.index);
        let split = e.split();
        splits += split as usize;
        let d = diagnose(&ct, &body);
        let form = match d.form {
            Err(_) => {
                framing += 1;
                framing_split += split as usize;
                consensus_rejected += !split as usize;
                continue;
            }
            Ok(f) => f,
        };
        let (l, m) = (view::digest(&view::l_view(&form, &body)), view::digest(&view::m_view(&form, &body)));
        let mut all = true;
        for t in Target::ALL {
            if d.findings.iter().any(|f| f.rule.info().protects.contains(t)) {
                all = false;
                continue;
            }
            accepted[t as usize] += 1;
            let mine = if t.ordered() { &l } else { &m };
            if e.get(t) != mine.as_str() {
                failures.push(format!("{}{} ({}): {} read {} , multiguard {}", e.set, e.index, e.id, t.name(), e.get(t), mine));
            }
        }
        if all {
            all_ok += 1;
        } else if split {
            all_split_rejected += 1;
        } else {
            consensus_rejected += 1;
        }
    }
    eprintln!(
        "soundness replay: {total} requests, {splits} parser splits; {all_ok} accepted for all 11 targets (0 splits among them), \
         {framing} rejected by framing rules ({framing_split} splits), {all_split_rejected} more splits rejected by semantic rules, \
         {consensus_rejected} rejected although the parsers agreed"
    );
    let per: Vec<String> = Target::ALL.iter().map(|t| format!("{} {}", t.name(), accepted[*t as usize])).collect();
    eprintln!("soundness replay: accepted per single target: {}", per.join(", "));
    assert!(failures.is_empty(), "{} soundness violations:\n{}", failures.len(), failures[..failures.len().min(40)].join("\n"));
    assert_eq!(splits, framing_split + all_split_rejected, "a parser split was accepted for all targets");
    assert!(total >= 32_000 && all_ok >= 8_000, "record too small to mean anything");
}
