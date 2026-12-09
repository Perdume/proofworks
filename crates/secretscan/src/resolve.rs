//! Overlapping candidates: the more specific (higher priority), then the
//! longer, then the earlier one wins.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::{Cand, Finding};

pub fn resolve(text: &str, mut c: Vec<Cand>) -> Vec<Finding> {
    c.retain(|x| {
        x.start < x.end
            && x.end <= text.len()
            && text.is_char_boundary(x.start)
            && text.is_char_boundary(x.end)
    });
    c.sort_by(|a, b| {
        b.prio
            .cmp(&a.prio)
            .then((b.end - b.start).cmp(&(a.end - a.start)))
            .then(a.start.cmp(&b.start))
    });
    let mut taken: BTreeMap<usize, usize> = BTreeMap::new();
    let mut keep = Vec::with_capacity(c.len());
    for x in c {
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
