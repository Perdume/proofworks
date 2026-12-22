# vcardkit

vCard contact file writer, reader and checker for Korean contact lists
(연락처 .vcf 작성·판독·검사). Writes the `.vcf` files that iPhone, Android
(Samsung), Google, Naver and Outlook import the same way, reads any `.vcf`
(versions 2.1, 3.0 and 4.0, as Apple, Google, Samsung and Outlook export
them) into contacts, and reports in plain Korean what would make a phone
refuse a file, lose or duplicate contacts, or show garbled Korean.
`#![no_std]` (needs only `alloc`), `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`, **zero external dependencies**.

```rust
use vcardkit::{column_of, contact_from_row, Column, NewCards, Version};

// A spreadsheet: the first row names the columns, in Korean or English.
let head = ["이름", "휴대폰", "이메일", "소속", "생일", "그룹"];
let cols: Vec<Option<Column>> = head.iter().map(|h| column_of(h)).collect();
let mut cards = NewCards::new(Version::V30);
match contact_from_row(&cols, &["남궁민수", "010 1234 5678", "minsu@example.com", "가람초", "5월 3일", "학부모, 1반"]) {
    Ok(c) => cards.contacts.push(c),
    Err(problems) => { /* every problem of the row, in Korean */ }
}
let vcf = vcardkit::write(&cards).unwrap(); // N:남궁;민수;;; TEL;TYPE=CELL:010-1234-5678 ...

let report = vcardkit::read(vcf.as_bytes());
assert!(report.findings.is_empty());
```

## Writing

| | vCard 3.0 (default) | vCard 2.1 | vCard 4.0 |
|---|---|---|---|
| who reads it | every phone, Google, Naver, Outlook | old phones, old Outlook | newer apps |
| Korean text | UTF-8, folded at 75 octets between characters | `CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE` (as Android exports it), soft line breaks between characters | UTF-8, folded |
| number types | `TEL;TYPE=CELL` | `TEL;CELL` | `TEL;TYPE=cell` |
| birthday | `BDAY:1990-05-15`, `--05-15` | same | `BDAY:19900515`, `--0515` |
| UID | stable UUID (FNV-1a of name, first number, first email) | same | `urn:uuid:` + the same |

Outlook for Windows imports only the first contact of a `.vcf` that holds
several (a long-standing Outlook limit; the Outlook mobile app offers "Add
all contacts"). For Outlook, write one file per contact: one `NewCards` per
contact gives the same bytes for that contact, UID included, as long as no
two contacts share name, first number and first email.

* Names: `split_korean_name` gives `N` for sorting: 홍길동 is 홍 + 길동,
  남궁민수 is 남궁 + 민수 (all 15 two-syllable family names). Three
  syllables starting with 황보, 서문 or 선우 are read 황 + 보람 (황, 서 and 선
  are far more common, and most given names have two syllables) and marked
  not `sure`; four are 황보 + 민수. FN always keeps the whole name.
* Numbers: `parse_phone` reads `01012345678`, `010.1234.5678`,
  `+82 10-1234-5678`, `+82 (0)10 …`, `0082-…`, `02)123-4567`, full-width
  digits, `tel:`, extensions (`내선 12`, `ext. 12`, `;ext=12`), special
  numbers with an area code (`02-120`, `+82 2 1330`) and writes one form:
  `010-1234-5678`, `02-123-4567`, `031-1234-5678`, `0505-123-4567`,
  `1588-1234`, `+12025550123` (`PhoneStyle::International`:
  `+82-10-1234-5678`). A value that is not a number is refused with the
  reason (`010 휴대폰 번호는 11자리여야 해요`, `지역번호(02, 031 등)가 없어요`,
  `없는 지역번호예요`, `맨 앞의 0이 빠졌어요`, ...).
* Text: every TEXT escape (`\\ \, \; \n`; 2.1 escapes only `\\` and `\;`),
  control characters dropped, CRLF line ends, the same input gives the same
  bytes. In 2.1 a line after a soft line break starts with `=XX`: a note that
  quotes `END:VCARD` does not end the card for a reader that goes line by line.
* `write` refuses a file with the list of every contact it cannot write and
  why (`WriteError { contact, message }`); `problems(&NewContact)` gives the
  same list for one contact, and `contact_from_row` adds birthdays it cannot
  read (`1990.5.15`, `1990년 5월 15일`, `5월 15일`, `0515` are read).

## Tables

`column_of` tells what a heading names, `contact_from_row` makes one row a
contact, and `vcardkit make` does both for a whole table.

* Headings are read in Korean or English, also when they only contain the word
  (`보호자 휴대폰 번호`). A column no heading explains is left out, and `make`
  names it. 번호 is such a column: it usually numbers the rows (name it
  전화번호 if it holds phone numbers). So are 우편번호, 회사 내선번호 and
  사업자등록번호.
* Two columns of one kind: numbers, email addresses, addresses, links, notes
  and groups are all written. A contact holds one name, 회사, 부서, 직책,
  birthday and UID: the first filled column counts, so 직급 is the title only
  where 직책 is empty. `left_out` gives the cells a contact does not hold, and
  `make` lists them by column (`column 4 '직급' is not used where column 3
  '직책' is filled in (2 rows)`, `column 9 has no heading and is not used`).
* A number cell that says whose it is (`010-1234-5678(모)`) goes into the note
  as well, so nothing in the brackets is lost.
* What a spreadsheet makes of a cell is read back: `1012345678`, a mobile
  number that lost its 0, is 010-1234-5678, and `33008`, a date shown as a
  number, is 1990-05-15. Other numbers without their 0 are refused.
* Birthdays are solar, as BDAY is. A 음력 생일 or 생일(음) column is left out
  and `make` says why; a cell such as `1990-05-15(음)` is refused. Written as
  BDAY, a lunar date would show on the wrong day.
* 회사 주소, 학교 전화 and 사무실 번호 are written as `WORK`, 집 주소 and
  addresses with no place in the heading as `HOME`.
* 성 and 이름 in two columns: 이름 is the given name (유 and 유진 are 유유진).
  It is the whole name when it has three syllables or more and starts with 성
  (김 and 김민수, 남궁 and 남궁민), when a space sets 성 apart (김 and `김 진`),
  or when it only repeats 성. A whole name of two syllables beside its 성 (김
  and 김진) looks like a given name: write 진, or leave 성 empty.

## Reading

`read(bytes) -> Report { contacts, findings, layout }` never fails and never
panics. UTF-8, or UTF-16 (old macOS Address Book exports, Notepad's
"유니코드"; read and reported as `utf16`). Unfolding (space or tab),
quoted-printable soft line breaks (also
inside a character, and with transport padding), `CHARSET`, groups
(`item1.TEL` with `item1.X-ABLabel:학원` gives the label), bare 2.1
parameters (`TEL;CELL;PREF`), RFC 6868 caret escapes, base64 photos (skipped
but counted: `photos`, `photo_bytes`; 2.1 continuation lines without a space
too). `Contact` has `full_name`, `name` (five parts), `nickname`, `tels`
(value as written, `phone` parsed, `types`, `label`), `emails`, `org`,
`title`, `notes`, `bday`, `categories`, `urls`, `uid`, `adrs`, and
`display_name()`.

Legacy character sets (`CHARSET=EUC-KR`, `ks_c_5601-1987`, octets that are
not UTF-8): the engine has no conversion tables. `read` keeps U+FFFD for the
octets it cannot read; `read_with(bytes, &decode)` passes `(charset,
octets)` to a decoder the caller has (hanenc, a browser's `TextDecoder`).
The finding stays either way: phones read the file as UTF-8. Some CP949 text
is valid UTF-8 as well: 홍창호 reads as `ȫâȣ`. Such a value counts as CP949
(`looks_cp949`) unless the file is UTF-16 or has text that can only be UTF-8.

## Checks

Rule ids are `vcardkit/<id>`. At most 50 findings per check, then one
`같은 문제가 n건 더 있어요`.

| id | severity | what it means |
|---|---|---|
| `utf16` | high | UTF-16으로 저장한 파일(메모장·엑셀의 '유니코드'): 안드로이드에서 가져오지 못함 |
| `not-utf8` | high | UTF-8이 아닌 글자(옛 한글 CP949·EUC-KR 등): 휴대폰 연락처에서 이름이 깨짐 |
| `split-utf8` | high | 줄 접기가 한글 글자를 바이트 중간에서 자름: 줄마다 읽는 앱에서 글자가 깨짐 |
| `legacy-charset` | high | CHARSET=EUC-KR·ks_c_5601-1987 같은 옛 문자 집합: 아이폰·구글에서 한글이 깨짐 |
| `no-vcard` | high | BEGIN:VCARD 없음: 연락처 파일이 아님 |
| `unbalanced` | high | BEGIN:VCARD와 END:VCARD의 짝이 맞지 않음: 연락처가 빠짐 |
| `bad-version` | high | VERSION이 2.1·3.0·4.0이 아님: 휴대폰이 거부 |
| `bad-qp` | high | 틀린 QUOTED-PRINTABLE 값: 글자가 빠지거나 깨짐 |
| `missing-version` | medium | VERSION 없는 연락처: 일부 앱이 거부 |
| `no-name` | medium | 이름(FN·N)도 회사(ORG)도 없는 연락처: '이름 없음'으로 보임 |
| `missing-fn` | medium | 표시 이름(FN) 없음: vCard 3.0·4.0의 필수 항목 |
| `missing-n` | medium | 이름 칸(N) 없음: vCard 2.1·3.0의 필수 항목, 아이폰에서 이름이 빌 수 있음 |
| `empty-contact` | medium | 내용이 하나도 없는 빈 연락처 |
| `bad-phone` | medium | 전화번호로 읽을 수 없는 값(글자, 자리 수, 없는 지역번호) |
| `duplicate-contact` | medium | 휴대폰 번호가 같은 연락처: 가져오면 중복됨 |
| `no-charset` | medium | vCard 2.1에서 CHARSET 없이 쓴 한글: 옛 안드로이드·아웃룩에서 깨짐 |
| `bad-bday` | medium | 읽을 수 없는 생일 날짜: 생일이 표시되지 않음 |
| `bad-email` | medium | 이메일 주소가 아닌 값 |
| `huge-photo` | medium | 1MB가 넘는 사진: 사진이 빠지거나 가져오기가 실패할 수 있음 |
| `bad-line` | medium | 형식이 틀린 줄: 읽지 않고 건너뜀 |
| `stray-line` | medium | 연락처 밖의 줄: 읽지 않고 건너뜀 |
| `control-char` | medium | 값에 제어 문자: 일부 앱이 거부 |
| `bom` | low | 파일 맨 앞의 BOM |
| `bare-lf` | low | 줄바꿈이 CRLF가 아님 |
| `long-line` | low | 75바이트가 넘는 줄(접지 않음) |
| `qp-split-char` | low | QUOTED-PRINTABLE 줄 나눔이 글자 하나를 가름 |
| `old-encoding` | low | vCard 3.0·4.0에서 쓴 2.1 방식(QUOTED-PRINTABLE·CHARSET) |
| `bare-param` | low | vCard 3.0·4.0에서 TYPE= 없이 쓴 매개변수(TEL;CELL) |
| `bad-escape` | low | 규격에 없는 \ 이스케이프 |
| `unescaped-text` | low | 글에 \ 없이 쓴 쉼표·세미콜론 |

Android and Outlook exports carry `long-line` and `qp-split-char` (low):
their quoted-printable lines run past 75 octets and their soft breaks fall
inside characters. Apple and Google exports give no finding.

## Command line

```
vcardkit check [--json] [--fail-on low|medium|high|never] FILE...
vcardkit show [--json] FILE
vcardkit make [--vcard 3.0|2.1|4.0] [--intl] [--no-uid] [-o OUT] [TABLE | -]
vcardkit checks
```

`make` reads a table as Excel copies or saves it: tab-separated (copied
cells, "유니코드 텍스트" in UTF-16) or comma-separated ("CSV UTF-8"), quoted
cells with separators, line breaks and doubled quotes included. A cell that
opens a quote and does not end with one is an error that names its row: the
rows after it would be read into that cell. `make` lists every problem of every
row (`row 4: 전화번호로 읽을 수 없어요(값: 010-123-456): ...`), counting rows as
the spreadsheet does, and writes nothing until all rows can be written. The
version option is `--vcard` because `--version` prints the tool's version in
every proofworks tool (CLI.md).

## Tests

`make verify.vcardkit` (repository root) or `make verify` here; see the
Makefile for what each part covers. `make verify-full` adds the oracle
(Python's vobject 0.9.12, `research/vcardkit/compare.sh`: the committed
corpus re-read byte for byte, and 300 fresh files from each writer read the
same way) and a deep run (a million fuzz inputs, 30,000 round-trip files).

## Limits

* No character set tables: EUC-KR/CP949 text needs a decoder from the caller.
* `PHOTO` is counted, not decoded; `LOGO`, `SOUND`, `LABEL`, `GEO`, `TZ`,
  `KEY`, `IMPP`, `RELATED` and `X-*` other than `X-ABLabel` are not read.
* vCard 4.0 `ALTID`/`PID` alternatives are not merged; the first FN, N, ORG,
  TITLE, BDAY, UID and NICKNAME are used.
* A birthday without a year is written `--05-15` (`--0515` in 4.0), the
  form Android and Google Contacts use; iPhone may not show it (Apple writes
  the year 1604 with `X-APPLE-OMIT-YEAR`, which other phones show as 1604).
  Apple's `BDAY;X-APPLE-OMIT-YEAR=1604:1604-05-15` is read as written.
* `duplicate-contact` compares mobile numbers only (home and office numbers
  are often shared on purpose).
