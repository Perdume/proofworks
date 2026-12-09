# simdoc

Find the passages that documents share, every document against every other, without
dependencies: `no_std`, `forbid(unsafe_code)`, builds for wasm32.

A teacher collects forty essays and wants to know who copied from whom, offline, with the
`.hwp` files never leaving the computer. simdoc is the engine of the 안올림 (Anollim) app for
that (R8-04, 과제 서로 베낀 곳 찾기). It uses the method of MOSS: winnowing fingerprints
(Schleimer, Wilkerson, Aiken, "Winnowing: Local Algorithms for Document Fingerprinting",
SIGMOD 2003). It returns every pair of documents that shares text, the shared passages as
ranges of the original text, and how much of each document they cover.

```text
$ simdoc --exclude 안내문.txt 민수.txt 지아.txt 서준.txt
민수.txt and 지아.txt share 30 letters in 1 passage (61.2% of 민수.txt, 85.7% of 지아.txt; 5 fingerprints)
  민수.txt:2  지아.txt:3  30 letters: 기후 변화는 먼 미래의 일이 아니라 지금 우리 생활을 바꾸고 있는 현실이다
3 documents, 1 pair sharing passages (every shared passage of 19 or more letters is found; shorter matches with fewer than 2 fingerprints are hidden)
```

```rust
use simdoc::{Corpus, Options};

let mut c = Corpus::new(Options::default());          // k = 12, w = 8: guaranteed from 19 letters
c.exclude(assignment_text);                            // what everyone was given
for (name, text) in essays {
    c.add(name, text);
}
for p in c.pairs(2) {                                  // most shared text first
    println!("{} – {}: {} letters, {:.0}% / {:.0}%", c.id(p.a), c.id(p.b),
             p.shared_chars, 100.0 * p.score_a(), 100.0 * p.score_b());
    for s in &p.spans {
        // s.a, s.b: byte ranges in the original texts
        println!("  {:?} = {:?}", &c.text(p.a)[s.a.clone()], &c.text(p.b)[s.b.clone()]);
    }
    if let Some(z) = p.via { println!("  everything they share is also in {}", c.id(z)); }
}
```

## The guarantee

Text is normalized first: full-width ASCII to ASCII, lowercase (both on by default, both can be
turned off), Unicode NFC, then only letters and digits are kept (Python's `str.isalnum`,
Unicode 15.1). Every k-gram (12 letters) of the normalized text is hashed; in every window of
`w` (8) consecutive hashes the smallest is a fingerprint.

**Every passage of at least `t = w + k - 1` normalized letters (19 by default) that two
documents share is reported**, with a span that holds it on both sides. Two documents that
share such a passage share a whole window of `w` k-grams, and a window's fingerprint depends
only on its content, so both documents pick the same one. Spacing and punctuation do not
matter: a sentence copied with its spaces removed or its periods turned into commas is the same
normalized text; neither do upper and full-width letters, nor Hangul stored as separate jamo
(as macOS does).

Shorter passages may or may not be found: measured over 10,000 planted passages, 12 letters
are found 1% of the time, 15 letters 9%, 18 letters 44% (default settings, `make verify`).
P25 had the same shape: of 7 planted copies shorter than 19 letters, 1 was found.

What is *not* found: paraphrase, reordered sentences, synonyms, translation. simdoc finds text
that is the same letter for letter after normalization.

## What the pairs mean

- `pairs(min_shared)` reports a pair when it shares at least `min_shared` fingerprints, **or**
  a passage of at least `t` letters. So the guarantee holds whatever `min_shared` is, and
  `min_shared = 2` (the app's default) only hides pairs whose single match is short: in
  ordinary writing those are chance (two students writing the same dozen letters; P25's one
  chance match shared a single fingerprint). `min_shared = 1` shows them.
- `spans`: each shared passage, as byte ranges of the original texts (`a`, `b`, from the first
  shared letter to the last, the spaces and punctuation between them included) and as ranges
  of the normalized texts (`a_norm`, `b_norm`). A passage is the longest run of equal letters
  around a shared fingerprint. A passage that appears twice in one document is reported at
  both places.
- `shared_a`, `shared_b`: letters of each document inside a shared passage; `shared_chars` is
  the smaller. `len_a`, `len_b`: letters outside excluded text. `score_a()` = `shared_a / len_a`.
- `via: Some(c)`: everything `a` and `b` share is also in `c`, and `a`–`c` and `b`–`c` each
  share more than `a`–`b`. The likely story is a chain (`a` → `c` → `b`, or both from `c`),
  not copying between `a` and `b` ("다른 글을 거쳐"). `also_in` counts the documents that hold
  everything the pair shares.

## Excluded text

The assignment, a reading passage, a form everyone fills in. `exclude(text)` removes **every
k-gram** of it, before winnowing (those k-grams are never picked). Removing only the
fingerprints the excluded text has on its own is not enough: where a document's window straddles
the edge of the excluded text, it picks a k-gram of it that was not one of them. On the P25
corpus (40 essays that all start with the assignment):

| assignment | pairs reported | not planted |
|---|---|---|
| kept | 780 (every pair) | 750 |
| its own fingerprints removed | 68 | 43 |
| every k-gram removed (simdoc) | 24 | 1 (a chained copy, marked `via`) |

Shared passages are cut where excluded text begins (in either document); what is left must be
at least `k` letters. A passage that is excluded text plus at least `t` letters of one's own is
still guaranteed.

## Hashing and determinism

`hash(k-gram) = fmix64(FNV-1a 64(UTF-8 bytes of the normalized k-gram))` (MurmurHash3's 64-bit
finalizer spreads FNV's bits so that the window minimum is a fair pick). Window ties go to the
rightmost. Same input, same fingerprints and pairs on every platform; the order documents are
added in does not change which pairs share what. The Python oracle (`research/simdoc/oracle.py`)
rebuilds the fingerprints of the P25 corpus from this definition and gets the same 13,058.

## Measured

| | |
|---|---|
| guarantee | 100,000 random pairs with a planted passage of 19..69 letters written differently on each side (spacing, punctuation, case, full width, jamo, combining marks): 100,000 found on the right alignment (5 s); 10,000 more with five other (k, w); 1,000,000 in `verify-full` |
| brute force | 1,500 random corpora: every shared run of 19+ letters (109,649 runs, found by dynamic programming) inside the reported spans |
| P25 | 40 essays, 87,656 characters, 30 planted copies: the 23 of 19+ letters all found (2 of them with a single fingerprint, kept by their length), 1 unplanted pair, marked `via`; 2 ms |
| wasm32 (node) | 200 essays x 5,000 characters, 146 copies, assignment excluded, JSON included: 120–150 ms (bound 2 s) |
| native | the same: 120 ms; 200 identical essays (19,900 pairs): 0.9 s; two documents of 1,000,000 characters: 0.2 s |

## Limits

- A fingerprint that occurs more than 64 times in both documents of a pair (a refrain, a run of
  ㅋㅋㅋ) seeds passages from its first 64 occurrences on each side only, and a pair tries at
  most 65,536 seeds. Pairs are still found; spans inside such repetition may be incomplete.
- The normalization tables are Unicode 15.1 (Python 3.13's `unicodedata`,
  `research/simdoc/gen_tables.py`); characters assigned later are not letters to simdoc.

## Command line

```text
simdoc [options] FILE FILE...   the pairs that share passages, most shared text first
simdoc [options]                the FILEs are read from standard input, one path per line
simdoc --normalize FILE...      the normalized text of each FILE (what is compared)
simdoc --fingerprints FILE...   FILE, position, hash of every fingerprint

--exclude FILE   text everyone was given (repeatable)     --min-shared N   default 2
-k N, -w N       k-gram length, window                     --keep-case, --keep-width
--json           one JSON line (CLI.md): findings simdoc/shared-passage (medium) and
                 simdoc/shared-via-other (low), then options, docs, pairs with spans
exit status: 0 = no pair shares a passage, 1 = some do, 2 = usage error or unreadable file
```

The JSON report (`simdoc::json::report`, also what the app's WASM returns) gives every span's
offsets three ways: UTF-8 bytes (`a`, `b`), UTF-16 code units for JavaScript (`a16`, `b16`),
and normalized letters (`a_norm`, `b_norm`), plus the line each starts on.

## Gates

`make verify` (about 40 s on 4 vCPU from a cold build): no_std, wasm32, the guarantee
(100,000), P25, brute force, fuzz (20,000 corpora of combining marks, jamo, emoji, controls),
perf with 6 adversarial corpora, CLI, and the wasm32 timing under node. `make verify-full`
adds the Python oracle (normalization of 50,000 random strings over every assigned code point,
P25 fingerprints and pair counts), the tables and the P25 fixture re-derived byte for byte,
1,000,000 guarantee trials, 300,000 fuzz cases and 1,000 essays.
