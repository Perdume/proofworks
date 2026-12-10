//! Overlapping candidates: the more specific (higher priority), then the
//! longer, then the earlier one wins.
//!
//! One rule comes first. An Invalid candidate says of its own text that it is
//! no secret: a key block that does not parse, a string in the form of a token
//! whose checksum or structure fails. It does not say so of a secret that
//! begins inside it: a token between a BEGIN and an END line, the value after
//! a name such as `pypi-upload-token=`. An Invalid candidate with a secret
//! beginning inside it gives way: what is inside is judged on its own, and
//! the Invalid candidate is reported only where none of it was kept. A
//! candidate that begins where the Invalid one does, or before it, is the
//! same string under another name (`TOKEN=<documented example>`) and stays
//! behind it as before.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::{Cand, Finding, Verdict};

pub fn resolve(text: &str, mut c: Vec<Cand>) -> Vec<Finding> {
    c.retain(|x| {
        x.start < x.end
            && x.end <= text.len()
            && text.is_char_boundary(x.start)
            && text.is_char_boundary(x.end)
    });
    let mut secrets: Vec<usize> = c
        .iter()
        .filter(|x| x.verdict != Verdict::Invalid)
        .map(|x| x.start)
        .collect();
    secrets.sort_unstable();
    // Invalid candidates with a secret beginning inside them wait until the
    // others are placed
    let (mut c, mut hollow): (Vec<Cand>, Vec<Cand>) = c.into_iter().partition(|x| {
        x.verdict != Verdict::Invalid || {
            // the first secret that begins after this candidate does
            let next = secrets.partition_point(|&s| s <= x.start);
            secrets.get(next).is_none_or(|&s| s >= x.end)
        }
    });
    let order = |a: &Cand, b: &Cand| {
        b.prio
            .cmp(&a.prio)
            .then((b.end - b.start).cmp(&(a.end - a.start)))
            .then(a.start.cmp(&b.start))
    };
    c.sort_by(order);
    hollow.sort_by(order);
    let mut taken: BTreeMap<usize, usize> = BTreeMap::new();
    let mut keep = Vec::with_capacity(c.len());
    // first the candidates as before, then the waiting ones where none of
    // the secrets inside them was kept: those are reported as they were
    for x in c.into_iter().chain(hollow) {
        // the last interval starting before x.end must end at or before x.start
        let clash = taken
            .range(..x.end)
            .next_back()
            .is_some_and(|(_, &e)| e > x.start);
        if clash {
            continue;
        }
        taken.insert(x.start, x.end);
        keep.push(x);
    }
    keep.sort_by_key(|x| x.start);
    keep.into_iter()
        .map(|x| Finding {
            span: x.start..x.end,
            kind: x.kind,
            verdict: x.verdict,
            code: x.code,
            why: x.why,
        })
        .collect()
}
