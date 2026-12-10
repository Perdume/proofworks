# hangulkit

A Hangul toolkit with the behaviour of [es-hangul](https://github.com/toss/es-hangul) 2.4.0, in
Rust with no dependencies: `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`, and builds for
wasm32. The same engine is exposed to C and JavaScript by [hangulkit-ffi](../hangulkit-ffi).

- **Jamo**: `disassemble` (`값` → `ㄱㅏㅂㅅ`), `assemble`, `combine_character`, `remove_last_character`,
  `get_choseong`/`get_jungseong`/`get_jongseong`, `has_batchim`, `can_be_*`, `is_hangul*`
- **Search**: `choseong_includes` (`ㄱㅅ` finds `검색`), `hangul_includes` (`사ㄱ` finds `사과`)
- **Particles**: `josa` (`사과` + 이/가 → `사과가`, `URL` + 으로/로 → `URL로`), `josa_pick`
- **Numbers**: `number_to_hangul` (`12345` → `일만이천삼백사십오`), `number_to_hangul_mixed`
  (`1,234만5,678`), `amount_to_hangul`, `days`, `susa`, `seosusa`, and back again with
  `hangul_to_number` (`금일억이천만원` → 120000000)
- **Official-document amounts**: `gongmun_amount` (`113560` → `금113,560원(금일십일만삼천오백육십원)`)
- **Pronunciation**: `standardize_pronunciation` (표준 발음법: `굳이` → `구지`), `romanize`
  (국어의 로마자 표기법: `백마` → `baengma`)
- **Keyboard**: `convert_qwerty_to_hangul` (`dkssud` → `안녕`), `convert_hangul_to_qwerty`

Every function is checked against es-hangul itself: every call its own test suite makes and a
seeded random corpus, both recorded from the published npm package, must give the same answer,
except in a few cases where hangulkit answers differently by design and the tests check a
property of its answer instead: it works on whole characters, reads numbers only in plain
decimal spelling, keeps the unit of every non-zero amount group (its words always read back to
the amount), composes `combineCharacter` with either spelling of a compound vowel, and writes a
consonant that cannot join the syllable before it after that syllable.

## Rust

```rust
use hangulkit::*;

assert_eq!(disassemble("값"), "ㄱㅏㅂㅅ");
assert_eq!(assemble(&["ㄱ", "ㅏ", "ㅂ", "ㅅ"]).unwrap(), "값");
assert!(choseong_includes("프론트엔드", "ㅍㄹㅌ"));
assert_eq!(josa("칫솔", Josa::EulReul), "칫솔을");
assert_eq!(josa("URL", "으로/로".parse().unwrap()), "URL로");
assert_eq!(number_to_hangul(12345, true).unwrap(), "일만 이천삼백사십오");
assert_eq!(amount_to_hangul("110,000,000").unwrap(), "일억천만");
assert_eq!(gongmun_amount(113560).unwrap(), "금113,560원(금일십일만삼천오백육십원)");
assert_eq!(hangul_to_number("금일억이천만원"), Some(120_000_000));
assert_eq!(standardize_pronunciation("굳이", true).unwrap(), "구지");
assert_eq!(romanize("신라").unwrap(), "silla");
assert_eq!(convert_qwerty_to_hangul("dkssud"), "안녕");
```

Functions that throw in es-hangul return `Result<_, Error>`; `Error::message()` is es-hangul's
message and `Error::kind()` says which kind of failure it is.

| es-hangul | Rust | Notes |
|---|---|---|
| `disassemble`, `disassembleToGroups`, `disassembleCompleteCharacter` | `disassemble`, `disassemble_to_groups`, `disassemble_complete_character` | compound jamo come apart (`ㅘ` → `ㅗㅏ`, `ㄳ` → `ㄱㅅ`) |
| `assemble`, `binaryAssemble`, `combineCharacter`, `combineVowels` | `assemble` / `assemble_str`, `binary_assemble`, `combine_character`, `combine_vowels` | |
| `getChoseong(word, { keepNonHangul })`, `getJungseong`, `getJongseong` | `get_choseong(word, keep_non_hangul)`, ... | NFD-based, like es-hangul |
| `hasBatchim(s, { only })` | `has_batchim(s, BatchimKind::{Any, Single, Double})` | |
| `josa(word, pair)`, `josa.pick` | `josa(word, Josa)`, `josa_pick` | `Josa` has the 14 pairs; `"이/가".parse()` |
| `numberToHangul(n, { spacing })`, `numberToHangulMixed` | `number_to_hangul(n, spacing)`, `number_to_hangul_mixed` | |
| `amountToHangul` | `amount_to_hangul(&str)`, `amount_to_hangul_number(f64)` | every non-zero group keeps its unit |
| `days`, `susa(n, classifier)`, `seosusa` | `days`, `susa`, `seosusa` | |
| `standardizePronunciation(s, { hardConversion })`, `romanize` | `standardize_pronunciation(s, hard_conversion)`, `romanize` | |
| `convertQwertyToHangul`, `convertQwertyToAlphabet`, `convertHangulToQwerty` | same names in snake case | |
| `chosungIncludes`, `hangulIncludes` (es-hangul 1.x) | `choseong_includes`, `hangul_includes` | dropped from es-hangul 2.x |
| — | `hangul_to_number`, `gongmun_words`, `gongmun_amount` | additions |

## Official-document amounts

`gongmun_amount(n)` writes the form that 「행정 효율과 협업 촉진에 관한 규정 시행규칙」 제2조
제2항 asks for: the amount in digits, then in Korean words in parentheses, with every 1 spoken
(`일천일백`, not es-hangul's reading `천백`):

```text
gongmun_amount(1100)        금1,100원(금일천일백원)
gongmun_amount(110000000)   금110,000,000원(금일억일천만원)
```

The vectors in `tests/data/amount_gongmun.tsv` are shared with [crates/gongmun](../gongmun),
which implements the same rule independently; each crate's tests read the other's vectors when
both are present, and they agree.

## C and JavaScript

[hangulkit-ffi](../hangulkit-ffi) builds a static or shared library with the header
[`include/hangulkit.h`](../hangulkit-ffi/include/hangulkit.h), and `hangulkit_ffi.wasm` with the
JavaScript wrapper [`js/hangulkit.mjs`](../hangulkit-ffi/js/hangulkit.mjs), which keeps
es-hangul's function names:

```c
#include "hangulkit.h"
char out[256];
int64_t n = hk_disassemble((const uint8_t *)"값", strlen("값"), (uint8_t *)out, sizeof out);
/* n = 12, out = "ㄱㅏㅂㅅ"; n < 0 is an error: HK_ERROR_CODE(n), HK_ERROR_LEN(n) bytes of message in out */
```

```js
import { load } from './hangulkit.mjs';
const hangul = await load(await fetch('hangulkit_ffi.wasm'));
hangul.josa('사과', '이/가');                         // '사과가'
hangul.numberToHangul(12345, { spacing: true });     // '일만 이천삼백사십오'
hangul.getChoseong('띄어 쓰기');                      // 'ㄸㅇ ㅆㄱ'
```

## Command line

```console
$ cargo run -q --release -p hangulkit -- disassemble 값
ㄱㅏㅂㅅ
$ printf '검색\n사과\n고생\n' | hangulkit search ㄱㅅ
검색
고생
$ hangulkit josa 으로/로 URL
URL로
$ hangulkit gongmun 113560
금113,560원(금일십일만삼천오백육십원)
$ hangulkit to-number 금일억이천만원
120000000
$ hangulkit romanize 신라
silla
```

`hangulkit --help` lists every command. Each text argument is one input; with none, each
non-blank line of stdin is one. Exit status 0 means every input converted (for `search`: a line
matched), 1 that an input was refused, with the reason on stderr, and 2 a usage error.

## Gates

`make verify.hangulkit` (about 25 s on 4 vCPU from a cold build, no network):

- es-hangul's own spec calls (965) and the seeded random corpus (9,000 calls over every
  function): identical, or one of the deliberate differences above, each checked for
  hangulkit's property (such as the words reading back to the amount)
- all 11,172 syllables round-trip through disassemble/assemble, combine and the extractors;
  280,000 josa calls on random text are deterministic and well-formed; 30,000 numbers read back
  from their words; NFD equals Node's on every Unicode scalar value; random input never panics
- the 94 examples of 「국어의 로마자 표기법」 (`tests/data/romaja-official.tsv`): es-hangul's answer
  for every one; 68 equal the official romanization, and the 26 that differ carry the rule
  es-hangul does not model (names, administrative units, transliteration, nouns with ㅎ)
- hangulkit-ffi: C ABI unit test, the header regenerated and compared, the C example built and
  run, and every native answer replayed through the wasm build and `js/hangulkit.mjs`

`make verify-full.hangulkit` also re-derives every committed oracle file from the pinned
packages (`research/hangulkit/fetch.sh`), checks a fresh 150,000-call corpus natively and
through wasm, and runs 400,000 rounds of the panic property.

## License

MIT OR Apache-2.0. hangulkit follows the behaviour of es-hangul (MIT License, Copyright (c) 2024
Viva Republica, Inc); its tables of jamo, josa pairs, numerals and pronunciation rules are taken
from es-hangul's source.
