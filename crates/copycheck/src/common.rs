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
    let chars: Vec<Vec<char>> = (0..corpus.len()).map(|i| corpus.normalized(i).chars().collect()).collect();
    let mut found: Vec<Vec<char>> = Vec::new();
    let mut taken: BTreeSet<u64> = BTreeSet::new(); // their k-grams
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
        let before = found.len();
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
            found.push(passage);
        }
        if found.len() == before {
            break;
        }
        // All in one call, which sorts everything excluded so far. The letter between them (the
        // last ideograph of Unicode's extension H) is in no text, so nothing else goes.
        let new: Vec<String> = found[before..].iter().map(|p| p.iter().collect()).collect();
        corpus.exclude(&new.join("\u{323AF}"));
    }
    let mut out = places(corpus, &chars, &found, k);
    out.sort_by_key(|c| (Reverse(c.files.len()), Reverse(c.chars), c.files[0], c.at.start));
    out
}

/// The files that have each passage and its first place in the first of them, from one walk
/// through the texts.
fn places(corpus: &Corpus, chars: &[Vec<char>], passages: &[Vec<char>], k: usize) -> Vec<Common> {
    let mut starts: BTreeMap<&[char], Vec<usize>> = BTreeMap::new();
    for (i, p) in passages.iter().enumerate() {
        starts.entry(&p[..k]).or_default().push(i);
    }
    let mut out: Vec<Common> =
        passages.iter().map(|p| Common { files: Vec::new(), chars: p.len(), at: 0..0 }).collect();
    for (file, text) in chars.iter().enumerate() {
        let mut sources = None;
        for (from, gram) in text.windows(k).enumerate() {
            for &i in starts.get(gram).into_iter().flatten() {
                let (p, c) = (&passages[i], &mut out[i]);
                if c.files.last() == Some(&file) || !text[from..].starts_with(p) {
                    continue;
                }
                if c.files.is_empty() {
                    let src = sources.get_or_insert_with(|| corpus.normalized_sources(file));
                    c.at = src[from].start..src[from + p.len() - 1].end;
                }
                c.files.push(file);
            }
        }
    }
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
