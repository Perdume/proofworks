# Findings

What differential testing of hangulkit against es-hangul found. Oracle: the published npm
packages es-hangul 2.4.0 and 1.5.0 (`research/hangulkit/SOURCES.sha256`) under Node 22.23.5
(ICU 78.3, Unicode 17.0); corpora: every call es-hangul's own spec files make (965), a seeded
random corpus (9,000 calls, committed) and a fresh one per `make verify-full` (150,000 calls).
Upstream issues were searched on 2026-12-09; "none found" means no issue or pull request in
toss/es-hangul mentions the case.

| # | Finding | es-hangul answer | hangulkit | Upstream |
|---|---|---|---|---|
| D6 | `amountToHangul` drops a 만/억/조 unit, so the words name a different amount | `amountToHangul(110000000)` → `일억천` (100,001,000) | `일억천만` | none found |
| D5 | `assemble`, `binaryAssemble` and `convertQwertyToHangul` throw when a compound vowel with no initial meets a consonant | `convertQwertyToHangul('hkr')` throws | `ㅘㄱ` | none found |
| D3 | `combineCharacter` with a one-character compound vowel returns a non-Hangul character | `combineCharacter('ㄱ', 'ㅘ')` → `ꯤ` (U+ABE4) | `과` | none found |
| D4 | `canBeJungseong` is true for `Object.prototype` names | `canBeJungseong('toString')` → `true` | `false` | none found |
| D2 | numbers JavaScript writes with an exponent are read as digit strings | `numberToHangul(1e21)` → `일만undefined백undefined십undefined`; `numberToHangul(1.5e-7)` → `일점오칠` | error | [#404](https://github.com/toss/es-hangul/issues/404) (open; the 1e21 side) |
| D1 | `removeLastCharacter` and the jamo functions cut surrogate pairs | `removeLastCharacter('a😀')` → `'a\ud83d'` | `a` | none found |
| — | `standardizePronunciation` and `romanize` throw on some text after a non-Hangul character | `romanize('?디귿앙이')` throws `Invalid hangul Characters: undefined, ㅣ, ` | same (faithful) | none found |
| — | `amountToHangul` drops the minus sign | `amountToHangul(-100)` → `일백` | same (faithful) | [#406](https://github.com/toss/es-hangul/issues/406) (open) |
| — | `numberToHangulMixed` output depends on the runtime locale (`toLocaleString()`) | `1,234만5,678` in en/ko, `1.234만5.678` under de-DE | always `,` | none found |

`tests/common/mod.rs` classifies each difference: a call counts as a documented divergence only
when es-hangul's answer has the shape described here and hangulkit's answer has the property
claimed (D6: the words read back to the amount; D5: every jamo kept in order; D1: es-hangul's
answer minus the half surrogate). Anything else fails the gate.

## D6. `amountToHangul` drops a group unit

`amountToHangul` reads an amount in groups of four digits. It writes a group's unit (만, 억, 조,
...) only after it has written a digit word, and it writes no word for a 1 in the tens,
hundreds or thousands place (`1100` → `일천백`, following the 국립국어원 reading). A group
other than the first whose digits are only 1s and 0s, with a 0 in the units place (`1000`,
`0100`, `0010`, `1100`, ...), therefore writes `천`/`백`/`십` and no unit:

```console
$ node -e "const h=require('es-hangul'); for (const n of [110000000, 210000000, 101000000, 1010000000000, 5130010089266335]) console.log(n, h.amountToHangul(n))"
110000000 일억천                      # 1억 1천만 read as 100,001,000
210000000 이억천                      # 200,001,000
101000000 일억백                      # 100,000,100
1010000000000 일조백                  # 1,000,000,000,100
5130010089266335 오천백삼십조백팔천구백이십육만육천삼백삼십오   # 억 missing
```

These are ordinary round amounts (1억 1천만 원, 2억 1천만 원), and the result is a well-formed
Korean number that names a different amount, so nothing downstream notices. hangulkit writes
the unit whenever the group is non-zero (`일억천만`, `오천백삼십조백억팔천...`), and the gate
checks that every amount it writes reads back to the input (`hangul_to_number`); es-hangul's
`일억천` reads back to 100,001,000. Inputs affected: 7 of every 10,000 nine-digit amounts (the
만 group is one of `1000`, `0100`, `0010`, `1100`, `1010`, `0110`, `1110`), which include the round
ones people write: every X억 1천만, X억 1백만 and X억 1십만, and the same one group up. In the
random corpora the class appears 9 times in 300 amounts (seed 1) and 132 times in 5,000 (seed 2).

The official-document form (`gongmun_amount`, 「행정 효율과 협업 촉진에 관한 규정 시행규칙」
제2조 제2항) speaks every 1 (`금110,000,000원(금일억일천만원)`) and is unaffected; it matches
crates/gongmun on their shared vectors.

## D5. `assemble` throws on a compound vowel without an initial

`binaryAssembleCharacters` throws when it cannot place the next jamo. After a compound vowel
standing alone (`ㅘ` typed as `ㅗ` `ㅏ`), a consonant cannot become its final, and es-hangul
throws instead of appending the consonant:

```console
$ node -e "const h=require('es-hangul'); h.convertQwertyToHangul('hkr')"
Error: Invalid hangul Characters: ㅗ, ㅗㅏ, ㄱ
$ node -e "const h=require('es-hangul'); console.log(h.convertQwertyToHangul('dhkr'))"
왁
```

Any keystroke sequence that starts a word with a compound vowel and a consonant (`hkr`, `npe`,
`nlr`), as when a user types without the initial ㅇ, makes `convertQwertyToHangul` throw. Of the
45 vowel-vowel-consonant triples ㅗ/ㅜ/ㅡ × ㅏ/ㅓ/ㅣ/ㅐ/ㅔ × ㄱ/ㄴ/ㅁ, all 21 whose vowels form a
compound vowel throw. hangulkit appends the consonant (`ㅘㄱ`), as es-hangul itself does after a
simple vowel (`assemble(['ㅏ', 'ㄱ'])` → `ㅏㄱ`).

## D3. `combineCharacter` with a one-character compound vowel

`combineCharacter(choseong, jungseong, jongseong)` looks the medial up in its table of
disassembled vowels (`ㅗㅏ`), so the composed `ㅘ` is not found, its index is -1, and the code
point lands outside the syllable block: `combineCharacter('ㄱ', 'ㅘ')` → `ꯤ` (U+ABE4, Meetei
Mayek), while `canBeJungseong('ㅘ')` is true. hangulkit accepts both spellings.

## D4. `Object.prototype` names

`canBeJungseong` checks membership with `in` on an object literal, so `toString`,
`constructor`, `valueOf`, `hasOwnProperty` and the other inherited names are "medials".
hangulkit answers false.

## D2. Exponent notation

`numberToHangul`, `numberToHangulMixed` and `seosusa` turn the number into a string with
`String(n)` and read its characters as digits. From 1e21 up, and below 1e-6, JavaScript writes
an exponent, so `numberToHangul(1e21)` is `일만undefined백undefined십undefined` and
`numberToHangul(1.5e-7)` is `일점오칠` (1.57). The large side is reported upstream as #404;
the small side has the same cause. hangulkit returns `ErrorKind::Unsupported` (`1e+21 is
written with an exponent in JavaScript; es-hangul does not read it`).

## D1. Surrogate pairs

es-hangul indexes strings by UTF-16 code unit in `removeLastCharacter` and a few helpers, so a
character outside the BMP (emoji, CJK extension B) is cut in half: `removeLastCharacter('a😀')`
returns `'a\ud83d'`, which is not valid UTF-16 text. Rust strings cannot hold half a
character; hangulkit removes the whole character.

## Other differences in behaviour (followed, not fixed)

- **Pronunciation after a non-Hangul character.** `standardizePronunciation` indexes the phrase
  by UTF-16 unit at the syllable's index among Hangul syllables (`transform16th`), so a
  non-Hangul character earlier in the phrase shifts the lookup and `디귿` + vowel throws
  `Invalid hangul Characters: undefined, ㅣ, ` (`?디귿앙이`). hangulkit reproduces the same
  lookup and the same error, so its output never differs from es-hangul's.
- **Negative amounts.** `amountToHangul(-100)` is `일백` (#406). hangulkit follows es-hangul;
  `number_to_hangul(-100.0)` keeps the sign (`마이너스백`), and `gongmun_amount` takes an
  unsigned amount.
- **Locale.** `numberToHangulMixed` groups thousands with `toLocaleString()`, so its output
  depends on the runtime's default locale (`1.234만5.678` with `LANG=de_DE.UTF-8`); hangulkit
  always uses `,`, as es-hangul does under en and ko locales.
- **Unknown josa pairs.** `josa('사과', 'foo/bar')` returns `사과bar`; the TypeScript type allows
  only the fourteen pairs. hangulkit's `Josa` enum has exactly those; the C and JS interfaces
  return error `UNKNOWN_JOSA` for anything else.

## Romanization against the official examples

`tests/data/romaja-official.tsv` holds the 94 examples of 「국어의 로마자 표기법」 from the
National Institute of Korean Language's page, with es-hangul's answer. hangulkit gives
es-hangul's answer for all 94. Of those, 57 equal the official romanization (ignoring capitals),
11 more do once the optional hyphen of 제3장 제2항 is dropped (`중앙` Jung-ang), and 26 differ
for rules es-hangul does not model, each recorded in the file:

| Rule | Examples | Why |
|---|---|---|
| 제3장 제8항 transliteration | 13 (`집` jib, `없었습니다` eobs-eoss-seubnida) | spells letters, not pronunciation |
| 제3장 제5항 administrative units | 5 (`삼죽면` Samjuk-myeon, `종로 2가` Jongno 2(i)-ga) | hyphen before the unit, no assimilation across it |
| 제3장 제4항 personal names | 4 (`민용하` Min Yongha; es-hangul `minnyongha`) | family name apart, no sound change in given names |
| 제3장 제1항 4 다만 | 3 (`묵호` Mukho, `집현전`, `오죽헌`) | in nouns ㅎ after ㄱ/ㄷ/ㅂ is written; es-hangul cannot tell nouns |
| 표준 발음법 제20항 다만 | 1 (`신문로` Sinmunno; es-hangul `sinmullo`) | ㄴ+ㄹ across a compound boundary is [ㄴㄴ]; needs morpheme boundaries |
