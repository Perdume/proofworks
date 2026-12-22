# pwko

Password strength for Korean users (한국 사용자에 맞춘 비밀번호 강도 검사).
pwko counts how many guesses an attacker who knows the usual patterns needs,
scores the password from 0 to 4 the way zxcvbn does, and says in Korean what
makes it easy to guess, with the characters each finding covers. On top of
zxcvbn's patterns it finds what Korean passwords are made of: Hangul typed
with the keyboard in English mode (`dkssud` = 안녕), Korean names and words in
Hangul or romanized, Korean-order birthdays, phone and resident registration
numbers, and the keyboard walks Korean users favour. **No leaked-password
list is used**: a common password is recognised by these patterns or as one of
50 hand-picked words (`password`, `admin`, `iloveyou`), and
[others can pass](#word-lists-and-where-they-come-from). `#![no_std]` (needs
only `alloc`), `#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`,
**zero external dependencies**.

```rust
let pw = pwko::Pwko::new();
let r = pw.check("dkssud950315");
assert_eq!(r.score, 1); // 0..=4, zxcvbn's thresholds
println!("{:.1}", r.guesses_log10); // 5.9
for f in r.findings(3) {
    // pwko/weak         점수 1/4로 기준 3에 못 미쳐요: 약 10^5.9번이면 맞혀요 (...)
    // pwko/korean-keyboard  0..6 'dkssud': 한글 '안녕'을 영문 자판으로 친 것이에요
    // pwko/birthday     6..12 '950315': 생년월일(YYMMDD) 모양이에요
    println!("{} {:?} {}", f.rule, f.span, f.message);
}
println!("{}", r.warning); // 한글 '안녕'을 영문 자판으로 친 것이에요. 한/영 전환만으로는 어려워지지 않아요.
println!("{}", r.crack_times.offline_slow); // seconds at 10^4 guesses a second
println!("{}", pwko::beolsik::decode("tkfkdgo")); // 사랑해
```

The demo page is [apps/pwko](../../apps/pwko) (one offline HTML file, the
engine as WebAssembly through [pwko-demo](../pwko-demo)).

## How a password is scored

The estimate is zxcvbn's (Dan Wheeler, USENIX Security 2016), ported match
for match from the Python package zxcvbn 4.5.0: every dictionary word (with
capitals, l33t and reversed spellings), keyboard pattern (QWERTY, Dvorak,
keypads), repeat, sequence, recent year and date anywhere in the password
is a match with a guess count, and the password's guesses are those of the
cheapest cover, `l! · Π guesses + 10000^(l-1)` for `l` matches, with
unmatched runs counted as 10 guesses a character. The score is zxcvbn's:
below 10³+5 guesses 0, 10⁶+5 1, 10⁸+5 2, 10¹⁰+5 3, else 4. Crack times are
guesses at 100 an hour (a site that throttles logins), 10 a second, 10⁴ a
second (a stolen database with a slow hash) and 10¹⁰ a second (a fast hash),
written in Korean (`3시간`, `100년 이상`).

`Pwko::zxcvbn()` runs exactly that (`--zxcvbn` on the command line), with
pwko's four English lists; zxcvbn's own password list is not among them, so a
score can be higher than zxcvbn's. It cannot see Korean patterns: zxcvbn
itself scores `dkssud950315` (안녕 typed in English mode and a birthday) 4 out
of 4, at 10^10.2 guesses. `Pwko::new()` (the Korean profile, the default)
scores it 1 and adds:

| Pattern | Examples | Guesses |
|---|---|---|
| Hangul typed in English mode | `dkssud` 안녕, `tkfkdgo` 사랑해, `qlalfqjsgh` 비밀번호, `rlaalstn` 김민수 | the Korean word or name the keys spell, ×2 (trying the other mode), × the capitals that are not Shift jamo |
| English typed in Hangul mode | `ㅂㅈㄷㄱ1234` qwer1234, `ㅁㄴㅇㄹ` asdf, `ㅔㅁㄴㄴ잭ㅇ` password | the pattern or word the keys make, ×2 |
| Korean words | `사랑해`, `대한민국`, `saranghae`, `gomawo` | rank in a hand-written list of 489 words (romanized: Revised Romanization, 4 letters or more) |
| Words people pick as a password | `password`, `admin`, `iloveyou`, `letmein` | rank in a hand-written list of 50 words, with zxcvbn's counts for capitals, l33t and reversed spellings |
| Korean names | `김민수`, `kimminsu`, `minsukim`, `leejihoon`, `parkjisung` | surname rank × the ranks of the two given-name syllables, each weighted by how usual its spelling is; ×2 for the given name first; a given name alone needs 4 Latin letters or 2 syllables |
| Birthdays and dates | `950315`, `19950315`, `1995.03.15`, `0315`, `95년3월15일`, `3월15일` | zxcvbn's date count: years from 2017 (at least 20) × 365, ×4 with separators; 366 for month and day alone |
| Years 2020 to 2029 | `samsung2024` | as zxcvbn counts the years 1900 to 2019, where its pattern ends: years from 2017, at least 20 |
| Phone numbers | `01012345678`, `010-1234-5678`, `02-123-4567` | 10⁴: known to everyone around you |
| Resident registration numbers | `9503151234567`, `950315-1234567` | 10⁴, always a high finding |
| Keyboard walks | `1q2w3e4r`, `1qaz2wsx`, `qwer1234`, `asdfqwer`, `!@#$qwer` | columns: 10 starts × 12 row orders × 2 directions × length; blocks of rows: 10 × 8 × 2 × 5 per block |
| Hangul sequences | `가나다라`, `ㄱㄴㄷㄹ`, `ㅏㅑㅓㅕ`, `일이삼사` | zxcvbn's sequence count over the Hangul orders: 4 when it starts at 가, ㄱ, ㅏ or 일, else the order's size; ×2 backwards; × length |
| Hangul not matched | `검은 고양이가` | 10 per **key** (각 = 3 keys = 10³), where zxcvbn counts 10 per character |

Matches typed in the other mode are found on what the keys spell, so
`dkssud1234` is 안녕 (typed) + 1234 (sequence), and every finding keeps the
span of the characters the user typed. Hangul typed in English mode is found
by its keys, also in capitals and with any letter after it: `Tkfkdgo` is 사랑해
with a capital, `dkssudkim` is 안녕 + `kim`, and in `Ekfrl` 딸기 the capital is
the Shift of ㄸ and costs nothing. Only the first 100 characters are
scored (`LIMIT`); characters after them do not change the score and
`pwko/truncated` says so. An empty password is 1 guess, score 0.

## Findings

`Report::findings(min_score)` lists the reasons, `pwko/weak` first when the
score is below the bar. Pattern findings are high when the whole password
scores 0 or 1, medium at 2 and low above; phone and resident numbers are
always high. `pwko rules` prints this table:

| Rule | Severity | Meaning |
|---|---|---|
| `pwko/weak` | high (score ≤ 1) or medium | the score is below the minimum asked for (`--min-score`, default 3) |
| `pwko/word` | by score | a common English word (English Wikipedia list) or a word people pick as a password (password, admin, iloveyou) |
| `pwko/name` | by score | a person's name: Korean in Hangul, romanized or typed in English mode, or a US census name |
| `pwko/korean-word` | by score | a common Korean word, in Hangul or romanized |
| `pwko/korean-keyboard` | by score | Hangul typed in English mode (dkssud = 안녕) or English typed in Hangul mode |
| `pwko/keyboard` | by score | keys next to each other (qwerty, 1q2w3e4r, qwer1234, ㅂㅈㄷㄱ) |
| `pwko/repeat` | by score | the same characters again (aaa, abcabc) |
| `pwko/sequence` | by score | characters in order (abcd, 9876, 가나다라, 일이삼사) |
| `pwko/year` | by score | a recent year |
| `pwko/date` | by score | a date |
| `pwko/birthday` | by score | a Korean-order birthday: YYMMDD, YYYYMMDD, MMDD, 95년3월15일 |
| `pwko/phone` | high | a Korean phone number, whole or in part |
| `pwko/rrn` | high | a resident registration number (주민등록번호) |
| `pwko/truncated` | low | only the first 100 characters were scored |

The warning and suggestions are zxcvbn's feedback rules in Korean, with
Korean ones for the Korean patterns ("전화번호는 비밀번호에 넣지 마세요").

## Command line

```console
$ pwko check dkssud950315
dkssud950315: 점수 1/4 (약함, 기준 미달), 추측 약 10^5.9번
  0-6 'dkssud': 한글 '안녕'을 영문 자판으로 친 것이에요 [pwko/korean-keyboard]
  6-12 '950315': 생년월일(YYMMDD) 모양이에요 [pwko/birthday]
  경고: 한글 '안녕'을 영문 자판으로 친 것이에요. 한/영 전환만으로는 어려워지지 않아요.
  ...
$ pwko check --json --min-score 3 < passwords.txt     # one JSON line per password
$ pwko decode dkssud      # 안녕
$ pwko encode 사랑해      # tkfkdgo
```

`check` reads one password per line of standard input when none is given
(prefer that: arguments stay in the shell history). `--json` writes
`{"input", "ok", "findings": [{"rule", "severity", "message", "start",
"end", "token"}], "score", "guesses_log10", "guesses", "crack_times",
"warning", "suggestions", "sequence", "chars", "analyzed"}`. Exit status 0
when every password reaches `--min-score` (0 to 4, default 3), 1 when one
does not, 2 on a usage error. The command line follows [CLI.md](../../CLI.md).

## Word lists and where they come from

Embedded with `include_str!`, 385 KB in all. No list of leaked or collected
passwords is used, directly or to rank anything.

| File | Words | Source | License |
|---|---|---|---|
| `data/english_wikipedia.txt` | 30,000 | zxcvbn's count of English Wikipedia (`data/english_wikipedia.txt` in [dropbox/zxcvbn](https://github.com/dropbox/zxcvbn) at commit `67c4ece9`), filtered with zxcvbn's own rules (`build_frequency_lists.py`) over the four lists below only | MIT ([LICENSE-zxcvbn](LICENSE-zxcvbn), Dan Wheeler and Dropbox, Inc.) |
| `data/female_names.txt`, `data/male_names.txt` | 3,803, 1,010 | US Census 1990 name files as zxcvbn counted them (same commit), same rules | US government work (public domain), via zxcvbn (MIT) |
| `data/surnames.txt` | 10,000 | US Census 1990 surnames, same commit and rules | same |
| `src/graphs.rs` | 4 keyboards | `adjacency_graphs.py` of the Python package zxcvbn 4.5.0 (QWERTY, Dvorak, keypad, Mac keypad) | MIT (LICENSE-zxcvbn, Daniel Wolf) |
| `data/password_words.txt` | 50 | written by hand for pwko, chosen for what the words mean: the word *password* itself, signing in, the accounts systems come with, a greeting, *I love you*; no password list was consulted for the words or their order | MIT OR Apache-2.0 |
| `data/korean_words.txt` | 489 | written by hand for pwko: everyday words, greetings, words for a password and for signing in, family, school, food, places, numbers read as Hangul; the order is a judgement of how likely each is in a password | MIT OR Apache-2.0 |
| `data/korean_surnames.txt` | 91 | written by hand: surnames in the order Statistics Korea's census tables give (김 이 박 최 정 ...), with the usual Latin spellings (`kim gim`, `lee yi rhee ri`, `park bak pak`) | MIT OR Apache-2.0 |
| `data/korean_given.txt` | 100 | written by hand: syllables of given names, with their Latin spellings | MIT OR Apache-2.0 |

`research/pwko/extract_lists.py` rebuilds the first four from the pinned raw
files (SHA-256 checked) and `--check` proves the committed files are what
they give. Left out on purpose:

- zxcvbn's `passwords` list (30,000 passwords from leaked and collected
  password corpora): pwko uses no leaked-password list. Because zxcvbn keeps
  a word only in the list where it ranks best, its shipped English list lacks
  everyday words such as *hello*, *master*, *dragon*, *welcome* (the
  passwords list took them). pwko rebuilds the lists without it, so they keep
  their Wikipedia rank (*dragon* is word 3,079).
- zxcvbn's `us_tv_and_film` list (Wiktionary frequency lists, CC BY-SA),
  whose share-alike license would carry over to the data.
- NIKL's word frequency survey (국립국어원 현대 국어 사용 빈도 조사, 2002 and
  2005): it states no license that allows redistribution in an MIT/Apache
  crate, so the Korean lists are written by hand instead.

The cost: a password that is common only *as a password* is recognised only by
the 50 words of `data/password_words.txt` and the Korean lists (`iloveyou1`
scores 1, `Password123!` and `비번1234!` 2, below the default bar of 3). Any other
is counted by its parts and can pass: `Dragon123!` scores 3 here, where zxcvbn
with its password list gives it 1. The zxcvbn profile does without the 50 words
too, and scores `iloveyou1` and `Password123!` 3. Where that matters, also check
passwords against a list of leaked ones.

## How it is checked

`make verify` (in this directory, or `make verify.pwko` at the root):

- **oracle**: zxcvbn 4.5.0 in Python, given pwko's English lists, scored 2,062
  passwords (zxcvbn's demo examples and 2,000 generated ones with words, l33t,
  capitals, reversals, keyboard pieces, sequences, dates, repeats and random
  characters; `tests/data/oracle/zxcvbn.tsv`). pwko's zxcvbn profile gives
  the same score and guesses (|Δ log10| < 10⁻⁹) for all of them and the same
  cheapest sequence (pattern, span, list, rank, reversal, l33t table,
  keyboard, turns, shifts) for 2,060; the other 2 are ties: Python adds in
  28-digit decimals, pwko in f64, and the test accepts a different sequence
  only when its cost recomputed from pwko's own matches equals pwko's guesses
  (relative 10⁻¹²). An independent Python 2-beolsik decoder
  (`research/pwko/beolsik.py`: Unicode decomposition and jamo names instead
  of tables, a look-ahead parse instead of an automaton) gave the keys of all
  11,172 syllables 가..힣 and the decoding of 3,000 random key strings; pwko
  agrees on every one, both ways.
- **fixtures**: 53 reviewed passwords (`tests/fixtures.rs`) give their score
  range and their findings at the expected spans with the expected words;
  2,700 Korean words and names typed in English mode are found with a capital
  first letter, in capitals and with each of seven letters after them; 66
  words for a password score 0 alone and at most 2 with ten usual endings
  (`1!`, `123`, `2024`); the zxcvbn profile never reports a Korean pattern;
  the word lists are clean (no duplicates, Hangul only, spellings in
  lowercase). On the reviewed ASCII passwords the Korean profile estimates no
  more guesses than the zxcvbn profile. That is not a rule: zxcvbn's search
  drops a cover when one of fewer matches ends at the same character for
  less, so a pattern only the Korean profile knows can cost a little more
  further on (`01012345678wkdakcl`: 10^11.30 guesses, 10^11.18 in the zxcvbn
  profile).
- **robustness**: 20,000 random and mutated passwords (Hangul, jamo,
  conjoining jamo, emoji, controls, every plane) in both profiles: no panic,
  the sequence covers exactly the scored characters, every finding is a known
  rule inside the password, the JSON is one valid line, the same input gives
  the same report. 19 inputs built to be slow (repeats, l33t-heavy strings,
  100 Hangul syllables, walks) take at most ~15 ms, and a 7 MB password costs
  what its first 100 characters cost plus one pass to count them.
- **cli**: check (text, `--json`, `--min-score`, `--zxcvbn`, standard
  input), decode, encode, rules, exit codes; `python3
  scripts/cli-conformance.py pwko` passes.

`make verify-full` adds `research/pwko/compare.sh` (the data files are what
zxcvbn's pinned data gives; zxcvbn re-scores the committed corpus byte for
byte; pwko and zxcvbn agree on 20,000 fresh passwords, about 0.1% of them
equal-cost ties; the Python decoder re-makes both recordings and agrees on
20,000 fresh key strings) and 500,000 fuzz passwords.

## Size

The library is about 4,300 lines of Rust (with the generated keyboard
graphs and the shared command-line module) and 385 KB of word lists. The demo's
WebAssembly module (pwko-demo, which is pwko plus the exports) is 655 KB
with custom sections stripped; the single-file page with it in base64 is
902 KB.

## Limits

- The guess counts are zxcvbn's model, not a measurement: they rank
  passwords sensibly and are not a promise about any one attacker.
- The Korean lists are short and hand-ranked: a rare Korean word typed in
  English mode is counted by its keys, not found as a word. Names are built
  from 91 surnames and 100 given-name syllables; a given name of other
  syllables is not found. ㅃ ㅉ ㄸ ㄲ ㅆ ㅒ ㅖ typed without Shift (`ekfrl` for
  딸기) spell another word (달기), so the word meant is not found.
- Decoding follows the 2-beolsik standard (KS X 5002); a consonant typed
  after a lone consonant starts a new letter (`rt` is ㄱㅅ, as macOS shows it,
  where some Windows input methods show ㄳ). Other layouts (3-beolsik) are not
  modelled.
- Dates follow zxcvbn (years 1000-2050, reference year 2017) and, in the
  Korean profile, Korean order and Korean date words. A birthday with its
  year counts 365 guesses for every year between it and 2017, at least 20
  years (`19900315` 9,855, `19500315` 24,455), though someone who knows how
  old the person is needs far fewer; month and day alone count 366.
- Matching is on Unicode scalar values: a decomposed Hangul syllable
  (conjoining jamo, as macOS may send it) is counted character by character.

## License

MIT OR Apache-2.0, except for what comes from zxcvbn, which is MIT: the
matchers, the scoring, the feedback rules and the keyboard graphs are ported
from the Python package zxcvbn 4.5.0 (Copyright (c) 2016 Daniel Wolf), itself
a port of Dropbox's zxcvbn (Copyright (c) 2012-2016 Dan Wheeler and Dropbox,
Inc.), whose word counts the four English lists are made from. Both notices
with the MIT text are in [LICENSE-zxcvbn](LICENSE-zxcvbn) and in the demo page;
keep that file with copies of pwko.
