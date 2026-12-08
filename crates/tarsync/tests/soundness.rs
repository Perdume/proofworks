//! Soundness gate, replayed without the oracles.
//!
//! `tests/data/oracle-record.tsv` holds, for every archive of the generated
//! sets (bounded-exhaustive `x` and random `r`), the member-list digest each
//! of the six reader builds produced (research/tarsync/record.py). This test
//! regenerates the archives, checks they are byte-identical to what was
//! recorded, and requires: every archive tarsync accepts was read by all six
//! readers without error and with exactly tarsync's member list.
mod common;

use tarsync::{verify_with, Policy};

#[test]
fn every_accepted_archive_is_read_identically_by_all_recorded_readers() {
    let rec = include_str!("data/oracle-record.tsv");
    let (mut set, mut index) = (String::new(), 0u64);
    let (mut total, mut accepted, mut desync, mut desync_rejected, mut consensus_rejected) = (0, 0, 0, 0, 0);
    let mut failures = Vec::new();
    for line in rec.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if let Some(h) = line.strip_prefix('@') {
            let mut f = h.split(' ');
            set = f.next().unwrap().to_string();
            index = f.next().unwrap().parse().unwrap();
            continue;
        }
        let i = index;
        index += 1;
        total += 1;
        let (aid, groups) = line.split_once('\t').unwrap();
        let a = common::generate(&set, i);
        assert_eq!(common::archive_id(&a), aid, "generator drift at {set}{i}: re-record");
        let mut digests = Vec::new();
        let mut errored = "";
        for g in groups.split(' ') {
            let (d, who) = g.split_once('=').unwrap();
            if d == "E" { errored = who } else { digests.push(d) }
        }
        let split = digests.len() > 1 || (!errored.is_empty() && !digests.is_empty());
        if split {
            desync += 1;
        }
        match verify_with(&a, Policy::AMBIGUITY_ONLY) {
            Ok(c) => {
                accepted += 1;
                let mine = common::digest(&common::listing_text(&a, &c));
                if !errored.is_empty() || digests.iter().any(|d| *d != mine) {
                    failures.push(format!("{set}{i}: tarsync {mine}, readers {groups}"));
                }
            }
            Err(_) if split => desync_rejected += 1,
            Err(_) => consensus_rejected += 1,
        }
    }
    eprintln!(
        "soundness replay: {total} archives, {accepted} accepted (all agreed), {desync} reader splits \
         ({desync_rejected} rejected), {consensus_rejected} rejected although readers agreed"
    );
    assert!(failures.is_empty(), "{} soundness violations:\n{}", failures.len(), failures.join("\n"));
    assert_eq!(desync, desync_rejected);
    assert!(total >= 30_000 && accepted >= 8_000, "record too small to mean anything");
}
