//! Passages that many files share: a form or an instruction nobody gave as the handout, a page
//! header printed into every PDF, a paragraph half of the class took from one place. Every two
//! of the files would be a pair for it (30 essays on one form: 435 pairs, the real copies lost
//! among them), so it is said once, with its files, and left out of the pairs, as MOSS ignores
//! a passage that is in more than 10 files (`-m 10`).

use crate::Options;
use simdoc::{Corpus, hash_text};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Range;

/// A passage many files share, left out of the pairs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Common {
    /// The files that have it, as indices of [`crate::Check::docs`].
    pub files: Vec<usize>,
    /// Its normalized characters.
    pub chars: usize,
    /// Where it is in the text of the first of the files (bytes).
    pub at: Range<usize>,
}

/// In how many files a passage must be to be common to them, for a class of `files`
/// ([`Options::common`]); `None` when none can be.
pub fn limit(files: usize, opts: &Options) -> Option<usize> {
    let n = opts.common.unwrap_or(files.div_ceil(2).clamp(6, 10));
    (n > 0 && n <= files).then_some(n.max(3))
}

/// A fingerprint, a file that has it and its first place there.
type Place = (u64, usize, usize);

/// Finds the passages that `limit` files or more share and excludes them from the corpus, most
/// files first. A passage must be what makes a pair: of the guaranteed length, or with
/// `min_shared` fingerprints that so many files share.
pub fn take_out(corpus: &mut Corpus, limit: usize, min_shared: usize) -> Vec<Common> {
    let (k, long) = (corpus.options().k, corpus.options().guarantee());
    let texts: Vec<String> = (0..corpus.len()).map(|i| corpus.normalized(i)).collect();
    let chars: Vec<Vec<char>> = texts.iter().map(|t| t.chars().collect()).collect();
    let mut taken: BTreeSet<u64> = BTreeSet::new(); // the k-grams of the passages found
    let mut out: Vec<Common> = Vec::new();
    // Once a passage is excluded the windows at its ends pick other fingerprints: look again
    // until nothing new is common.
    loop {
        let mut places: Vec<Place> = Vec::new();
        for i in 0..corpus.len() {
            places.extend(corpus.fingerprints(i).into_iter().map(|(h, p)| (h, i, p)));
        }
        places.sort_unstable();
        places.dedup_by_key(|x| (x.0, x.1));
        let mut anchors: Vec<&[Place]> = places.chunk_by(|x, y| x.0 == y.0).filter(|c| c.len() >= limit).collect();
        anchors.sort_by_key(|c| (Reverse(c.len()), c[0].1, c[0].2));
        let marks: BTreeSet<u64> = anchors.iter().map(|c| c[0].0).collect();
        let before = out.len();
        for a in anchors {
            if taken.contains(&a[0].0) {
                continue;
            }
            let passage = grow(&chars, a, k, limit, &taken);
            let grams: Vec<u64> = passage.windows(k).map(hash).collect();
            if passage.len() < long && grams.iter().filter(|h| marks.contains(h)).count() < min_shared {
                continue;
            }
            taken.extend(grams);
            let passage: String = passage.iter().collect();
            let files: Vec<usize> = (0..texts.len()).filter(|&i| texts[i].contains(&passage)).collect();
            let first = files[0];
            let from = texts[first].find(&passage).map_or(0, |b| texts[first][..b].chars().count());
            let n = passage.chars().count();
            let src = &corpus.normalized_sources(first)[from..from + n];
            out.push(Common { files, chars: n, at: src[0].start..src[n - 1].end });
            corpus.exclude(&passage);
        }
        if out.len() == before {
            break;
        }
    }
    out.sort_by_key(|c| (Reverse(c.files.len()), Reverse(c.chars), c.files[0], c.at.start));
    out
}

fn hash(gram: &[char]) -> u64 {
    hash_text(&gram.iter().collect::<String>())
}

/// The passage around an anchor: its k-gram made longer to the right and to the left as long
/// as `limit` files, and four fifths of those that have the anchor, go on alike. Where fewer
/// do (ten students' copy right after a line of the form thirty have) the passage ends and the
/// rest is one of its own; so does it where a passage found before begins.
fn grow(chars: &[Vec<char>], anchor: &[Place], k: usize, limit: usize, taken: &BTreeSet<u64>) -> Vec<char> {
    let mut at: Vec<(usize, usize)> = anchor.iter().map(|&(_, file, p)| (file, p)).collect();
    let least = limit.max(at.len() * 4 / 5);
    let (file, p) = at[0];
    let mut text: VecDeque<char> = chars[file][p..p + k].iter().copied().collect();
    for right in [true, false] {
        for n in 0.. {
            let next = |&(file, p): &(usize, usize)| match right {
                true => chars[file].get(p + k + n).copied(),
                false => p.checked_sub(n + 1).map(|i| chars[file][i]),
            };
            let mut votes: BTreeMap<char, usize> = BTreeMap::new();
            at.iter().filter_map(next).for_each(|c| *votes.entry(c).or_default() += 1);
            let Some((&c, _)) = votes.iter().find(|(_, v)| **v >= least) else { break };
            let gram: String = match right {
                true => text.iter().skip(text.len() + 1 - k).chain([&c]).collect(),
                false => [&c].into_iter().chain(text.iter().take(k - 1)).collect(),
            };
            if taken.contains(&hash_text(&gram)) {
                break;
            }
            at.retain(|x| next(x) == Some(c));
            if right { text.push_back(c) } else { text.push_front(c) }
        }
    }
    text.into()
}
