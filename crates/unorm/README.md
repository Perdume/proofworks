# unorm

Zero-dependency, `no_std` Unicode normalization with the Unicode 18.0.0 tables
built in: NFC, NFD, NFKC and NFKD (UAX #15), the quick check, and the question
people actually ask: **are these two strings the same text?**

```rust
use unorm::{Equivalence, Form};

// A Korean file name as macOS writes it (NFD: separated jamo) and as Windows,
// Linux and the web usually have it (NFC: precomposed syllables).
let mac = "\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}.txt";
assert_ne!(mac, "한글.txt");                                 // different bytes
assert_eq!(unorm::nfc(mac), "한글.txt");                     // same text
assert_eq!(unorm::equivalence(mac, "한글.txt"), Equivalence::Canonical);
assert!(!unorm::is_normalized(Form::Nfc, mac));

// Compatibility normalization folds look-alikes. It is lossy: use it to match,
// not to store.
assert_eq!(unorm::nfkc("㈜ＡＢＣ①"), "(주)ABC1");
assert_eq!(unorm::equivalence("ﬁle", "file"), Equivalence::Compatibility);
```

- **Conformant.** Every line of the official
  [`NormalizationTest.txt`](https://www.unicode.org/Public/18.0.0/ucd/NormalizationTest.txt)
  18.0.0 passes for all four forms (20,171 lines, including Part 5, "chained
  primary composites"), and so does every code point the file does not list.
  The 17.0.0 file is a strict subset of the 18.0.0 one (checked line by line
  when the test data is generated), and the original 17.0.0 file passes too.
- **Checked against the implementations people use.** Node's
  `String.prototype.normalize` (ICU 78, Unicode 17.0) and CPython's
  `unicodedata` (Unicode 15.1) on every code point plus 200,000 random strings:
  identical results on every input whose code points the oracle knows (1.3
  million inputs, all four forms). The Rust crates `unicode-normalization`
  0.1.26 and ICU4X `icu_normalizer` 2.4.0 (both Unicode 18.0.0) agree on every
  code point and every recorded input. See [`FINDINGS.md`](FINDINGS.md).
- **Answers, not just transforms.** `equivalence(a, b)` says identical /
  canonical (same text) / compatibility (look-alike) / different.
  `explain(form, s)` returns the byte ranges a form changes and why
  (decomposes, composes, reordered). `char_info(c)` gives the combining class,
  every normal form, the decomposition type (`<wide>`, `<compat>`, ...) and the
  quick check values of one character. `is_stable(s)` says whether the result
  is guaranteed not to change in a later Unicode version.
- **Small and safe.** No dependencies, `no_std` + `alloc`,
  `forbid(unsafe_code)`, builds for `wasm32-unknown-unknown`. Tables are
  generated from sha256-pinned UCD files and regenerate byte for byte
  (`make tables-check`); the generator refuses to write them unless the four
  quick check properties it derives equal the published
  `DerivedNormalizationProps.txt` for every code point.

## The Korean file name problem

macOS has stored file names in NFD for decades (HFS+ decomposes every name),
and names made on a Mac still often reach other systems in NFD: zip archives,
browser uploads, cloud drives, USB sticks. Each Hangul syllable then arrives as
two or three conjoining jamo. Programs that do not compose them show
`ㅎㅏㄴㄱㅡㄹ.txt` instead of `한글.txt`, search does not find the file, and a
second copy with the NFC name can sit next to it on Linux or Windows.

```text
$ unorm check 한글.txt 한글.txt
not-NFC  한글.txt  NFC no  NFD yes NFKC no  NFKD yes  (U+1112 U+1161 U+11AB U+1100 U+1173 U+11AF U+002E U+0074 U+0078 U+0074 -> NFC: U+D55C U+AE00 U+002E U+0074 U+0078 U+0074)
ok       한글.txt  NFC yes NFD no  NFKC yes NFKD no

$ unorm names -r ~/Downloads/from-mac        # report, exit 1 if anything is found
/home/me/Downloads/from-mac/한글.txt: not NFC (U+1112 U+1161 U+11AB ...) -> '한글.txt'
/home/me/Downloads/from-mac/sub/카페.txt: same name as '카페.txt' after NFC (...); on macOS and in most archives and sync tools only one survives
names: 5 checked, 2 not NFC, 1 collisions

$ unorm names -r --fix ~/Downloads/from-mac  # rename to NFC; never overwrites
```

The two lines of `check` look the same on screen; only the code points show the
difference, which is why every command prints them. `names --fix` renames a
name only when no other entry in the directory already has the target name;
collisions are reported and left for you to decide.

Two traps that are specific to Korean text:

- **NFKC does not mean "clean up Hangul".** Compatibility jamo (`ㄱ`, `ㅏ`, the
  ones a keyboard types alone) become conjoining jamo under NFKC, and those
  then compose: `unorm nfkc 'ㅎㅏㄴ'` gives `하ᄂ` (U+D558 U+1102), a syllable
  followed by a leading consonant, not `한`. Python identifiers, many search
  analyzers and some username rules apply NFKC.
- **NFC changes all 268 KS X 1001 compatibility Hanja** (U+F900 to U+FA0B):
  each is a canonical singleton, so `樂` U+F914 (read 락) becomes U+6A02, the
  same code point as the other readings. Normalizing a Hanja dictionary or a
  legal text to NFC loses that distinction; compare with `equivalence` before
  you rewrite stored text.

## Command line

```text
$ unorm nfc 한글                  # also nfd, nfkc, nfkd; no TEXT = normalize stdin
한글
$ unorm nfd -u 한                       # -u: code points instead of text
U+1112 U+1161 U+11AB

$ unorm compare ＡＢＣ ABC          # exit 0 for identical/canonical, 1 otherwise
compatibility: different text that is equal only after NFKC (look-alike or formatting variant)
  A       U+FF21 U+FF22 U+FF23
  B       U+0041 U+0042 U+0043
  NFC A   U+FF21 U+FF22 U+FF23
  NFC B   U+0041 U+0042 U+0043
  NFKC    U+0041 U+0042 U+0043

$ unorm explain é                   # e + U+0301
U+0065  ccc 0   none       QC NFC=Y NFD=Y NFKC=Y NFKD=Y
U+0301  ccc 230 none       QC NFC=M NFD=Y NFKC=M NFKD=Y
NFC: bytes 0..3 U+0065 U+0301 -> U+00E9 (composes)

$ unorm check -f nfd --json 한    # one JSON object per input
{"input":"한","ok":false,"form":"NFD","codepoints":"U+D55C",...,"findings":[{"rule":"unorm/not-nfd",...}]}
```

Commands: `nfc|nfd|nfkc|nfkd`, `check`, `compare`, `explain`, `names`,
`conformance FILE` (any NormalizationTest.txt), `batch` (hex in, four forms
out, for oracles), `bench`, `stress`. The tool follows the repository's
[command line rules](../../CLI.md) (shared `src/cli_std.rs`, checked by
`make cli`): `--help` and `--version` anywhere, `--` before text that starts
with `-`, exit 0 for "yes", 1 for "no" (not normalized, not the same text, a
name to fix), 2 for usage and I/O errors, and `--json` as JSON Lines with
`input`, `ok` and `findings` (`unorm/not-nfc`, `unorm/collision`,
`unorm/compatibility-only`, `unorm/decomposes`, ...).

## Library

| Function | Returns |
|---|---|
| `nfc`, `nfd`, `nfkc`, `nfkd`, `normalize(form, s)` | `String` |
| `normalize_cow(form, s)` | `Cow<str>`, borrowed when `s` is already in `form` |
| `is_normalized(form, s)` | quick check, then the full algorithm only for `Maybe` |
| `quick_check(form, s)` | `IsNormalized::{Yes, No, Maybe}` (UAX #15 §9) |
| `equivalence(a, b)` | `Identical`, `Canonical`, `Compatibility` or `Different` |
| `canonically_equivalent`, `compatibility_equivalent` | `bool` |
| `explain(form, s)` | `Vec<Change>`: byte range, normalized text, reason |
| `chunks(form, s)` | pieces that normalize independently (concatenation property) |
| `char_info(c)` | ccc, NFD/NFKD/NFC/NFKC, decomposition type, quick checks, exclusion, unassigned |
| `is_stable(s)` | no code point unassigned in 18.0.0 (UAX #15 §11) |
| `ccc(c)`, `UNICODE_VERSION`, `conformance::run(text)` | |

`unorm` is a separate crate rather than a module of `textmeasure` (brief T2:
whichever thread started first decides). Length and width tools that need
normalization can depend on it.

## Performance

Single thread, MB/s of input, median of 5 runs of `make ecosystem` (same
process, same text as `unorm bench`). Each cell is unorm /
`unicode-normalization` 0.1.26 / ICU4X `icu_normalizer` 2.4.0:

| input | NFC | NFD | NFKC | NFKD |
|---|---|---|---|---|
| ASCII | 6,864 / 75 / 3,251 | 15,009 / 158 / 3,342 | 14,374 / 100 / 3,303 | 14,343 / 158 / 3,287 |
| Korean, NFC | 873 / 121 / 1,089 | 448 / 163 / 275 | 909 / 123 / 1,062 | 467 / 163 / 274 |
| Korean, NFD (macOS names) | 395 / 236 / 278 | 798 / 301 / 816 | 393 / 226 / 278 | 783 / 272 / 857 |
| Latin with accents, NFC | 764 / 80 / 2,630 | 237 / 127 / 381 | 753 / 85 / 1,265 | 228 / 128 / 393 |
| Latin with accents, NFD | 195 / 98 / 208 | 783 / 153 / 528 | 187 / 101 / 205 | 787 / 153 / 529 |

unorm is faster than `unicode-normalization` in every cell (1.7 to 140
times). Against ICU4X it is faster on ASCII, on turning Korean syllables into
jamo and jamo back into syllables (the macOS file name case), and on Latin text
that is already NFD; it is within 20% on the other Korean cells and slower on
Latin text that is already NFC (ICU4X's Latin-1 quick check) and on
decomposing Latin. Numbers on a shared 4 vCPU machine move by about 20%
between runs.

## Limits

- **Unicode 18.0.0 only.** Results for code points unassigned in 18.0.0 may
  change in a later version; `is_stable` tells you whether that can happen.
- **Not Apple's HFS+ variant.** HFS+ decomposes with Unicode 3.2 data and leaves
  U+2000 to U+2FFF, U+F900 to U+FAFF and U+2F800 to U+2FAFF alone, so for those
  ranges `nfd` differs from what HFS+ stores. It matches what APFS-era software
  and every other platform call NFD.
- **No case folding** (`NFKC_Casefold`) and no UTS #39 confusable detection:
  `Compatibility` means "equal after NFKC", not "looks the same".

## Verification

```text
make verify        # under 20 s with the build: hygiene, no_std, wasm32, tests,
                   # conformance, 200k-string stress, speed floor
make verify-full   # + tables regenerate byte for byte, original 17.0.0 and
                   # 18.0.0 files, live Node/Python sweep, 5M-string stress
make ecosystem     # unicode-normalization and icu_normalizer (crates.io)
make oracle-drift.unorm   # from the root: re-record Node and Python answers
```

Sources and scripts: [`research/unorm`](../../research/unorm).
