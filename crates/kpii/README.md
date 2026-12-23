# kpii

Korean personal-data finder and masker. Hand-written scanners and validators
(no regex engine), `#![no_std]` (needs only `alloc`), `#![forbid(unsafe_code)]`,
builds for `wasm32-unknown-unknown`, **zero external dependencies**. It is the
engine of [kmask](../kmask) (개인정보 가리개) and of the Anollim office tools.

```rust
use kpii::{scan, mask, restore, Options, Style};
let text = "고객 홍길동님 연락처 010-1234-5678, 주민번호 900101-1234568";
let found = scan(text, &Options::default());
let partial = mask(text, &found, Style::Partial);
assert_eq!(partial.text, "고객 홍*동님 연락처 010-****-5678, 주민번호 900101-1******");
let tokens = mask(text, &found, Style::Token);
assert_eq!(tokens.text, "고객 [이름_1]님 연락처 [전화번호_1], 주민번호 [주민번호_1]");
assert_eq!(restore(&tokens.text, &tokens.table).text, text);
```

## Why validate

Tools that mask text before it goes to a chat assistant match Korean numbers
with plain patterns. Korean documents are full of numbers with the same shape:
product barcodes start with `880` and read as a 1988 birth date, tracking and
order numbers are 12 to 16 digits, ISBNs, dates, amounts. On the 60,000
look-alike numbers of the test corpus the simple patterns those tools use
(`\d{6}-?\d{7}`, `01\d[-. ]?\d{3,4}[-. ]?\d{4}`, `\d{4}-?\d{4}-?\d{4}-?\d{4}`)
flag **55.4%**; kpii flags **0.20%** as resident, phone or card numbers, while
finding **100%** of 30,000 synthetic documents of real personal data.

The second trap goes the other way: resident registration numbers issued since
October 2020 have random last six digits, so a scanner that *requires* the
check digit misses them. kpii takes the date and sex digit as the shape, the
check digit as evidence, and context words as the tie-breaker.

## What it finds

| kind | rule | confidence |
|---|---|---|
| 주민등록번호 `rrn`, 외국인등록번호 `frn` | valid date, sex digit 1-8 (9, 0 for births 1860-1899 with check digit), check digit (`(11 - Σ mod 11) mod 10`, foreigners `(13 - Σ mod 11) mod 10`); separator `-`, space or none; next to 주민번호 also halves in two columns or lines and digits set apart one by one (`9 0 0 1 0 1 1 …`); 880 EAN-13 barcodes excluded; 법인등록번호 (same shape) excluded by its label, or by its own check digit where the person would be born before 1929; 10-12 digits under a 주민번호 header (a spreadsheet dropped the leading zeros) | high with check digit or context word; medium with a separator, or with a hyphen and the check digit next to a word such as 고객번호; bare 13 digits without either: low |
| 전화번호 `phone` | 010 (4-digit middle), 011/016-019, area codes 02, 031-064, 070, 050x safe numbers, `(02) 123-4567`, `+82 10-…`, `+82 (0)2 …`; 10-digit cells under a phone header | mobile with separators: high |
| 이메일 `email` | local@labels.tld | high |
| 카드번호 `card` | Luhn + issuer range and length (Visa, Mastercard incl. 2221-2720, Amex, JCB, Diners, Discover, UnionPay, Korean domestic 94xx); 4-4-4-4, 4-6-5, 4-6-4, 4-4-4-4-3 | grouped: medium; bare digits need a context word |
| 계좌번호 `account` | dash groups of 10-16 digits next to an account word or bank name (before, or bank name after); known bank layouts (국민 6-2-6, 신한 3-3-6, 우리 4-3-6, 하나 3-6-5, 농협 3-4-4-2, 기업 3-6-2-3, 카카오 4-2-7, 토스 4-4-4, …) | known layout + context: high |
| 사업자등록번호 `bizno` | 3-2-5 with check digit; **off by default** (usually public) | medium |
| 여권번호 `passport` | `M12345678`, new `M123A4567` (M, S, R, G, D, T) | needs 여권/passport |
| 운전면허번호 `license` | `11-12-345678-90` with region code 11-26, 28; `서울 12-345678-90` | medium, high with 면허 |
| 차량번호 `plate` | `12가 3456`, `123가 4567`, optional region; Korean use letters only | medium |
| IP `ip` | IPv4 dotted quad without leading zeros; IPv6 (8 groups, or `::` with 3+ groups) | medium |
| 주소 `address` | road name (…로, …길, …번길) + building number, or 동·리·가 + lot number; administrative units before it (시·도, 시·군·구, 읍·면) and details after it (`101동 1001호`, `3층`, `(역삼동)`) | high with an administrative unit |
| 이름 `name` | after a label (`성명:`, `이름은`, `예금주`, …), before 님/씨, before a title (`과장`, `고객님`, …), or a whole cell under a name header; must start with a surname and not be a common noun | high after a strong label |

Context words decide close calls: the nearest word in the 48 bytes before a
number on the same line wins. `주민`, `카드`, `계좌`, `여권` and the like support a
finding; `주문`, `운송장`, `송장`, `바코드`, `상품`, `일련번호`, `쿠폰`, `승인번호`,
`버전` and the like suppress it. A table header (`scan_with_hint`, `scan_cell`,
`scan_csv`) counts as context for every cell under it.

`Options::min_confidence` defaults to medium. Low findings are suggestions: a
user interface can show them unchecked.

A header that names 주민번호 next to something else (`주민번호/학번`) still counts for it.

Numbers are read as they are typed: full-width digits (`０１０`), any dash
(`–`, `‑`, `−`, `－`, `ㅡ`, a soft hyphen) also with spaces around it or a line
break after it (`900101 - 1234568`), no-break and fixed-width spaces, and
zero-width marks between digits all count as their ASCII equals, for every
kind. Findings and masks keep the offsets and the characters of the text as
given.

## Masking

| style | example |
|---|---|
| `Partial` (표시제한) | `홍*동`, `남궁*수`, `010-****-5678`, `900101-1******`, `4558-12**-****-3872`, `ma*******@abcd.com`, `123.123.***.123`, `…:8a2e:370:****`, `123***-**-***234`, `M1234****`, `11-12-******-90`, `12가 ****`, `서울 영등포구 영등포로3길 **, **** *****` |
| `Full` | `[주민번호]`, `[전화번호]`, `[주소]`, `[이름]` |
| `Token` | `[이름_1]`, `[전화번호_2]`; the same value always gets the same token; the [`Table`] maps tokens back |

The name, phone, e-mail, card, IP and address shapes follow the ISMS-P 표시제한
examples; registration numbers hide the last six digits.

Token numbers skip any token-like text already in the document, so
`restore(mask(x)) == x` holds exactly (tested on 100,000 random documents
built to collide). [`restore`] accepts what chat assistants do to tokens:
`[이름 1]`, `［이름_1］`, `【이름-1】`, `[ 이름_1 ]`, `[이름#1]`, `(이름_1)`,
`[NAME_1]`, full-width digits, and bare `이름_1`. Tokens that are not in the
table are left alone and reported.

`Table::to_text` / `Table::from_text` store the table as text (one
`kind<TAB>n<TAB>value` line per entry). Keep it private: it undoes the masking.

## CLI (`std` feature, on by default)

```console
$ printf '고객 홍길동님 010-1234-5678\n' | kpii scan
7	16	name	medium	name-honorific	홍길동
20	33	phone	high	mobile	010-1234-5678
$ kpii mask --style token --table map.tsv notes.txt > masked.txt
$ kpii restore --table map.tsv reply.txt
$ kpii scan --csv customers.csv
```

`--kinds rrn,phone,…|all|default`, `--min low|medium|high`, `--csv` (first row
is the header), `--style partial|full|token`, `--year` (latest possible birth
year; the current year by default).

## Gate

`make verify` (about 30 s): recall 100% on 15 classes; false alarms on 31
look-alike classes at or below exact recorded ceilings
([tests/data/fp-limits.tsv](tests/data/fp-limits.tsv)); the naive baseline; the
100,000-document round trip with assistant-style rewrites; check digits and
dates against an independent Python reference
([research/kpii/checkdigits.py](../../research/kpii/checkdigits.py), 16,000
cases); display-limit shapes; tables; CLI; 300,000 random texts and linear time
on adversarial input; throughput (about 90 MB/s native on the counseling-notes
corpus). `make verify-full` re-derives the Python oracle and runs a million
documents through the round trip.

Known limits: names are only found with a label, honorific, title or header (a
bare list of names is not); foreign names only under a name header; the
880-barcode exclusion can hide a bare 13-digit 1988-born resident number that
happens to pass the EAN-13 check (one in ten) unless a context word is near; a
법인등록번호 without a label is taken for a resident number when it reads as a
birth since 2011 (`110111-3…`, `-4…`, `-7…`, `-8…`), as such a number issued
since 2020-10 has random digits, or when it happens to pass that check digit
too (one in ten).
