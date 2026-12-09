# drawproof 1: draws anyone can re-run

This document fixes the format and the algorithm of a drawproof draw, so that a draw made by
one program can be checked by any other, in any language. It is complete: an implementation
needs SHA-256 and this text. Two implementations exist: the Rust crate in this directory and
the Python reference `research/drawproof/drawproof_ref.py`; the examples in section 12 are
produced by the Python one and reproduced byte for byte by the Rust one.

Words in **bold capitals** are requirements: MUST, MUST NOT, SHOULD.

## 1. How a draw works

1. **Announce.** Before the draw, the organizer fixes everything about it in an
   *announcement* (section 3): the title, what is drawn (winners, an order, groups, prize
   tiers, slots), the SHA-256 of the roster, the SHA-256 of a secret only the organizer knows
   (the *commitment*), and which future public value will be mixed in (for example the
   numbers of a lottery drawing that has not happened yet). The organizer publishes the
   announcement, its SHA-256 (the *fingerprint*) and the roster.
2. **Draw.** When the public value is known, the organizer reveals the secret. The *seed* is
   the SHA-256 of the fingerprint, the secret and the public value (section 4.2). The seed
   drives a fixed, unbiased shuffle (section 6) that decides the result (section 7).
3. **Publish the record.** The *record* (section 8) holds the announcement, the roster, the
   secret, the public value, the seed and the result, as plain text. Anyone re-runs it
   (section 9) and compares its fingerprint with the one published in step 1.

Nobody can steer the result: the roster and the secret are fixed by the fingerprint before
the public value exists, and the public value is not the organizer's to choose. Nobody can
learn the result early: it needs the secret, which is only revealed at the draw.

## 2. Text

### 2.1 Encoding

All text is UTF-8. Lines end with LF (U+000A) only, and every line, the last included, ends
with one. Hex digits are lower case.

### 2.2 Clean form (input)

Text typed or pasted by people (roster lines, title, notes, tier labels, the public value
description, `text` public values) is put in *clean form* before it is used:

1. If the text holds a *forbidden control* it is refused. Forbidden: U+0000..U+0008,
   U+000E..U+001F, U+007F..U+0084, U+0086..U+009F.
2. Unicode Normalization Form C, with the data of **Unicode 15.1.0**.
3. Every maximal run of *white space* becomes one U+0020 SPACE. White space is the Unicode
   `White_Space` property: U+0009..U+000D, U+0020, U+0085, U+00A0, U+1680, U+2000..U+200A,
   U+2028, U+2029, U+202F, U+205F, U+3000.
4. Leading and trailing spaces are removed.

The result may be empty. Nothing else is changed: letter case, full-width forms, zero-width
characters and U+FEFF inside the text stay as they are.

A cleaned string is NFC (no white space character composes with anything), and cleaning it
again changes nothing.

### 2.3 Well-formed line (record)

A verifier does not need Unicode tables. A *well-formed line* is a string that

- is not empty and has at most 1000 bytes,
- holds no forbidden control and no white space other than U+0020,
- does not start or end with U+0020 and holds no two U+0020 in a row.

Every non-empty value written by 2.2 with at most 1000 bytes is well-formed. A record whose
lines are well-formed but not NFC was made by a tool that skipped step 2 of 2.2; a verifier
**SHOULD** warn but **MUST NOT** fail on that alone.

### 2.4 Lists: the roster and the slot list

A list (the roster of people, or the slot list of `assign`: parking spaces, flats) is read
from text as follows:

1. One leading U+FEFF (byte order mark) is removed.
2. The text is split into lines at LF, CR LF and lone CR.
3. Every line is put in clean form (2.2); empty results are dropped.
4. Each entry **MUST** have at most 1000 bytes; the list **MUST** have 1 to 1,000,000
   entries.

The entries keep their order; the same text may appear twice (two people named 김민수); a
tool **SHOULD** point repeated entries out so the organizer can tell them apart.

The *canonical bytes* of a list are its entries, each followed by LF. The list's hash is the
SHA-256 of its canonical bytes: `sha256sum` of a file holding exactly those lines prints it.

## 3. The announcement

### 3.1 Canonical text

The announcement is a sequence of lines `key: value` (key, colon, one space, value) in exactly
this order; lines in brackets appear only when their condition holds:

| Key | Value | When |
|---|---|---|
| `drawproof` | `1` | always |
| `title` | the draw's name | always |
| `note` | a free line (date, place, organizer, rules) | 0 to 20 times |
| `kind` | `order`, `pick`, `tiers`, `groups` or `assign` | always |
| `count` | k, winners to pick | kind `pick` |
| `groups` | g, number of groups | kind `groups` |
| `tier` | `<size> <label>`: winners in this tier, one space, the tier's name | kind `tiers`, 1 to 1000 times, first tier first |
| `roster-count` | m, entries in the roster | always |
| `roster-sha256` | the roster's hash (2.4) | always |
| `slots-count` | n, entries in the slot list | kind `assign` |
| `slots-sha256` | the slot list's hash (2.4) | kind `assign` |
| `commitment` | SHA-256 of the secret (4.1) | always |
| `beacon-format` | `none`, `numbers` or `text` (section 5) | always |
| `beacon` | which public value will be used, in words | `beacon-format` is not `none` |

Text values (title, notes, labels, beacon) are in clean form and well-formed (2.2, 2.3).
Numbers are decimal, without sign or leading zeros. Hashes are 64 lower-case hex digits.

The fingerprint of the announcement is the SHA-256 of its text (all lines, each ending with
LF). A reader **MUST** refuse an announcement that is not exactly in this form, so that one
announcement has one text and one fingerprint.

### 3.2 Constraints

With m entries in the roster:

- `pick`: 1 ≤ k ≤ m.
- `groups`: 2 ≤ g ≤ m.
- `tiers`: every size ≥ 1, and the sizes add up to at most m.
- `assign`: 1 ≤ n ≤ 1,000,000.
- `order`: none.

## 4. The secret and the seed

### 4.1 Secret and commitment

The secret is 1 to 256 characters from U+0021..U+007E (printable ASCII without space); white
space around a typed secret is removed. Its commitment is the SHA-256 of its bytes:
`printf %s "$SECRET" | sha256sum`.

The secret **SHOULD** be 32 hex digits from a cryptographic random generator (128 bits). A
short or guessable secret can be found from the commitment by trying candidates, which tells
its finder the result as soon as the public value is out, before the organizer reveals it.
Verifiers warn on secrets shorter than 16 characters.

### 4.2 Seed

    seed = SHA-256( "drawproof-seed-v1" LF  fingerprint-hex LF  secret LF  public-value LF )

`fingerprint-hex` is the announcement's SHA-256 in 64 lower-case hex digits, `public-value`
is the canonical public value (5.2), or empty when `beacon-format` is `none`. The seed is 32
bytes. With a shell:

    printf 'drawproof-seed-v1\n%s\n%s\n%s\n' "$FINGERPRINT" "$SECRET" "$PUBLIC_VALUE" | sha256sum

## 5. The public value

### 5.1 Formats

- `none`: no public value. The organizer alone decides the seed, and could have tried
  secrets until the result suited them. Verifiers warn about it. Use it only where nobody
  doubts the organizer.
- `numbers`: only the numbers in the value count. For lottery numbers, an index close,
  a temperature reading.
- `text`: the whole value counts, ASCII letters folded to lower case. For a hash (a block
  hash) or a code.

The `beacon` line says in words which value: source, date and time, which numbers in which
order, for example `2027-01-09 동행복권 로또 6/45 당첨번호 6개와 보너스 번호`. Choose a value
that is published by someone else, after the announcement, and that the organizer cannot
influence.

### 5.2 Canonical value

The value as typed is written canonically before it enters the seed; the record holds the
canonical form.

- `numbers`: refuse forbidden controls (2.2). Full-width digits U+FF10..U+FF19 count as
  `0`..`9`. Every maximal run of digits is one number; leading zeros are removed (a run of
  zeros is `0`); the numbers are joined with one space. At least one number is required.
  `03, 11, 19, 27, 35, 42 + 보너스 07` becomes `3 11 19 27 35 42 7`;
  `2,612.31` becomes `2 612 31`.
- `text`: clean form (2.2), then ASCII `A`..`Z` to `a`..`z`. Must not be empty.

The result **MUST** have at most 1000 bytes. The canonical form removes the freedom to write
the same value in several ways (`03` or `3`, commas or spaces), which would otherwise let an
organizer pick among several seeds after seeing the value.

## 6. Random numbers

### 6.1 Stream

Number c of the stream of a seed (c = 0, 1, 2, …) is the first 8 bytes, read big-endian, of

    SHA-256( seed ‖ c as 8 bytes big-endian )

(a 40-byte message). Every draw starts at c = 0 and takes numbers in order.

### 6.2 uniform(n)

For n ≥ 1, `uniform(n)` gives a number in 0..n−1, each equally likely:

    limit = 2^64 − (2^64 mod n)
    repeat: x = next number of the stream
            if x < limit: return x mod n

`limit` is the largest multiple of n not above 2^64, so every value 0..n−1 has exactly
limit / n accepted x. Taking `x mod n` without the test would favour small values (by up
to n / 2^64 for 64-bit x; taking one byte modulo 100 makes 0..55 50% likelier than
56..99). In 64-bit arithmetic `2^64 mod n` is `(2^64 − n) mod n`, i.e. `(-n) % n` on
unsigned words.

### 6.3 shuffle(N, L)

The first L places (L ≤ N) of a random order of 0..N−1 (Fisher–Yates from the front):

    a = [0, 1, …, N−1]
    for i = 0, 1, …, min(L, N−1) − 1:
        j = i + uniform(N − i)
        swap a[i] and a[j]
    return a[0..L)

`uniform` is only ever called with N − i ≥ 2. The first L places do not depend on how many
more places would follow: shuffle(N, L) is the start of shuffle(N, N).

## 7. What each kind decides

m is the roster count, n the slot count; positions are 0-based here and 1-based in the
record.

- `order`: P = shuffle(m, m); place r goes to roster entry P[r].
- `pick`: P = shuffle(m, k); winners P[0], P[1], …, in the order drawn. They are the first
  k places of the `order` of the same seed.
- `tiers`: P = shuffle(m, S) with S the sum of the sizes; the first tier gets the first
  size₁ places of P, the next tier the next size₂, and so on.
- `groups`: P = shuffle(m, m); with q = m div g and r = m mod g, groups 1..r get q + 1
  members and the others q; group 1 takes the first places of P, group 2 the next, and so on.
- `assign`:
  - n ≥ m: Q = shuffle(n, m) over the slots; roster entry i gets slot Q[i]. Every person
    gets a uniformly random slot, and every slot is equally likely to stay free.
  - n < m: P = shuffle(m, m) over the people; P[r] gets slot r for r < n, and the remaining
    people form the waiting list in order (P[n] first).

## 8. The record

### 8.1 Layout

    drawproof record 1
    == announcement ==
    <the announcement text, 3.1>
    == roster ==
    <the m roster entries, one per line>
    == slots ==                       (kind assign only)
    <the n slot entries>
    == reveal ==
    announcement-sha256: <fingerprint>
    secret: <secret>
    beacon-value: <canonical public value>     (beacon-format not none)
    seed: <seed in hex>
    == result ==
    <result lines, 8.2>

Every line ends with LF. The roster section holds exactly `roster-count` lines and the slot
section exactly `slots-count`, so an entry that happens to read `== reveal ==` is not a
section marker.

### 8.2 Result lines

`#i` is the 1-based roster position, `@j` the 1-based slot position; `<entry>` and `<slot>`
are the list texts.

- `order`, `pick`: `<rank>. #i <entry>` for rank 1, 2, ….
- `tiers`: for each tier t, the line `tier <t>: <label>`, then `<k>. #i <entry>` for its
  winners (k from 1 in each tier).
- `groups`: for each group g, the line `group <g>`, then `<k>. #i <entry>` for its members.
- `assign`, n ≥ m: `#i <entry> -> @j <slot>` for i = 1..m.
- `assign`, n < m: `<r>. #i <entry> -> @<r> <slot>` for r = 1..n, then
  `<r>. #i <entry> -> waitlist <w>` for r = n+1..m and w = r − n.

## 9. Verification

### 9.1 Repair

Messengers, mail and web forms change text without changing its meaning. Before reading a
record a verifier **MAY** remove a leading U+FEFF, turn CR LF and CR into LF, remove white
space at the end of lines, remove blank lines before and after the record, and add a missing
final LF. If the record then fails, it **MAY** apply NFC to the whole text and try again
(macOS and some messengers decompose Hangul). None of these changes a record written by a
conforming tool, so no two different records become the same. A verifier that repaired
**SHOULD** say so.

### 9.2 Checks

1. **format**: the layout of 8.1; the announcement is canonical (3.1) and satisfies 3.2;
   the list lines and text values are well-formed (2.3); the secret follows 4.1.
2. **announcement-hash**: SHA-256 of the announcement text equals `announcement-sha256`.
3. **roster-hash** (and **slots-hash**): the list hashes equal the announced ones.
4. **commitment**: SHA-256 of the secret equals `commitment`.
5. **beacon-value**: present exactly when `beacon-format` is not `none`, and already
   canonical (5.2). A verifier checks `numbers` values exactly and `text` values as
   well-formed lines without upper-case ASCII.
6. **seed**: 4.2 recomputed equals `seed`.
7. **result**: section 7 and 8.2, run on the recomputed seed, give exactly the result
   lines.

### 9.3 What only people can check

A record proves that it is consistent. Someone could make up a whole new record, with a new
announcement, roster and secret, and it would pass 9.2. What ties a record to the real
draw is what was published before it:

- the record's fingerprint (`announcement-sha256`) **MUST** be compared with the one
  published before the draw (the first 16 hex digits are enough; fewer are not: 8 hex
  digits can be matched by trying a few billion announcements);
- the `beacon-value` **MUST** be compared with the source the `beacon` line names.

## 10. Security notes

- **Grinding.** Without a public value (`none`) the organizer can try secrets offline until
  the result suits them, then announce. With a public value they cannot: the commitment is
  fixed before the value exists.
- **Withholding.** An organizer who dislikes the result could claim to have lost the secret.
  The announcement **SHOULD** say what happens then (a `note`), and participants should
  treat a missing reveal as a failed draw by the organizer.
- **The source of the public value.** Its publisher could in principle steer it; a value
  with many independent observers (a national lottery, an exchange's closing index, a block
  hash) is hard to steer. Numbers with little entropy (one die) do not protect against
  someone who knows the secret.
- **Roster.** Who is on the roster is fixed by its hash; whether the roster is fair (nobody
  left out, nobody entered twice) is for people to check before the draw, which is why it is
  published with the announcement.
- **SHA-256** is used as a commitment and as a random function; nothing else is assumed.

## 11. Checking with a shell

Every hash in a record can be checked with coreutils (the result needs the shuffle, section
6):

    sed -n '/^== announcement ==$/,/^== roster ==$/p' record.txt | sed '1d;$d' | sha256sum   # fingerprint
    printf %s "$SECRET" | sha256sum                                                          # commitment
    printf 'drawproof-seed-v1\n%s\n%s\n%s\n' "$FINGERPRINT" "$SECRET" "$PUBLIC_VALUE" | sha256sum

and the roster hash is `sha256sum` of the roster lines.

## 12. Examples

These records are generated by `research/drawproof/vectors.py` with the Python reference
implementation, and `tests/vectors.rs` checks that the Rust engine makes exactly the same
ones. The public values are made up for the examples.

### 12.1 pick: 3 winners of 12, lottery numbers

Typed public value: `3, 11, 19, 27, 35, 42 + 보너스 7`.

<!-- vector pick -->
```text
drawproof record 1
== announcement ==
drawproof: 1
title: 2026 송년회 경품 추첨
note: 2027-01-09 20:00 3층 회의실, 진행 총무팀
kind: pick
count: 3
roster-count: 12
roster-sha256: d6dadb1d6f306c48ffa30965c42b8ef09e39ad663d1530d8a18aa210d55dd097
commitment: b8e237db65f0dcd863ec282b06fcc9584371e780101af78804d96593bb90547c
beacon-format: numbers
beacon: 2027-01-09 동행복권 로또 6/45 당첨번호 6개와 보너스 번호 (예시 값)
== roster ==
김민수
이서연
박지훈
최유진
정하은
강도윤
조서윤
윤지호
장하준
임수아
한예준
오지민
== reveal ==
announcement-sha256: b97d2b001efdc8992d6ce611912df02199e383163707b96592de1b2a17dae65f
secret: 5f0c2a7e9b4d1386e2a0c7f4b9d3e518
beacon-value: 3 11 19 27 35 42 7
seed: 99c63265bde7d53909a6b661bbade1b15cb28a2e9a8295c03204d2c550ce5cf2
== result ==
1. #11 한예준
2. #2 이서연
3. #8 윤지호
```

Stream and shuffle of this example (section 6), and a rejection:

<!-- vector trace -->
```text
seed 99c63265bde7d53909a6b661bbade1b15cb28a2e9a8295c03204d2c550ce5cf2

c  number (hex)      i  n   number mod n  j
-- ----------------  -  --  ------------  --
0  a051eaa8e035d346  0  12  10            10
1  74d0c9e26eeedd20  1  11  0             1
2  0b65e568b7bea24b  2  10  5             7

winners (0-based): [10, 1, 7]

uniform(2^63 + 1) on a fresh stream of the same seed: limit = 2^63 + 1
0  a051eaa8e035d346  rejected (not below the limit)
1  74d0c9e26eeedd20  accepted, value 8417449677916396832
```

### 12.2 order: presentation order of 6 teams, no public value

<!-- vector order -->
```text
drawproof record 1
== announcement ==
drawproof: 1
title: 동아리 발표 순서
kind: order
roster-count: 6
roster-sha256: e297dfd22ac28f0222b25e9b8b4cc252fdb8b01d68fa85dfa469cc67f8ea6236
commitment: a2f27c2069eebbd2c9016527fb466ae0307b2fe3d5a7b9fafc876e8f1b03d27a
beacon-format: none
== roster ==
1조 로봇팔
2조 날씨 앱
3조 급식 설문
4조 화분 센서
5조 도서 추천
6조 버스 알림
== reveal ==
announcement-sha256: d4a570c26459fedd3e58f575224510d8fa97f7e7d678746e997e2c38c5c03336
secret: c41d7e0b9a2f5836
seed: 2691b31e568386cc7f1e682ec7b4bcc4076d77f991c84a1c2f24567c8fccc6a2
== result ==
1. #2 2조 날씨 앱
2. #3 3조 급식 설문
3. #4 4조 화분 센서
4. #1 1조 로봇팔
5. #6 6조 버스 알림
6. #5 5조 도서 추천
```

### 12.3 groups: 10 people in 3 groups, a hash as public value

The roster was typed with a byte order mark, CR LF line ends, spaces around a name and a blank
line; 2.4 removes them. Typed public value:
`00000000000000000001A7C4E2B9D06F53C8A1E7B4D2F9063C5E8A1B7D4F2C90`.

<!-- vector groups -->
```text
drawproof record 1
== announcement ==
drawproof: 1
title: 신입 연수 조 편성
kind: groups
groups: 3
roster-count: 10
roster-sha256: 5170a2bf94547838db02a8788966feceff8386648bda8505c66f16934ea42dc4
commitment: 597f1ced2fb62d16394bcc6b2023596874c08341738e993168dfba11a9c284a3
beacon-format: text
beacon: 2027-01-02 09:00 KST 이후 첫 비트코인 블록의 해시 (예시 값)
== roster ==
김하늘
이준서
박서진
최도현
정유나
강민재
조은우
윤서아
장태윤
임채원
== reveal ==
announcement-sha256: eb8e253c99bfecbd796f78f8d26414afa89eb332b6dcbfdc42c947e1dd4b2d63
secret: 8e1f3a6c0d9b2475a1c6e3f8b0d4972c
beacon-value: 00000000000000000001a7c4e2b9d06f53c8a1e7b4d2f9063c5e8a1b7d4f2c90
seed: 012754fab2b6d3636bc1d551ff6804a460faf5760e796d4c220356e24694eaf3
== result ==
group 1
1. #7 조은우
2. #5 정유나
3. #3 박서진
4. #8 윤서아
group 2
1. #9 장태윤
2. #1 김하늘
3. #2 이준서
group 3
1. #6 강민재
2. #4 최도현
3. #10 임채원
```

### 12.4 tiers: 1등 1, 2등 2, 3등 3 of 15 flats, an index close

Typed public value: `2,612.31`.

<!-- vector tiers -->
```text
drawproof record 1
== announcement ==
drawproof: 1
title: 아파트 입주민 경품
note: 1등 상품권 30만원, 2등 10만원, 3등 3만원
kind: tiers
tier: 1 1등
tier: 2 2등
tier: 3 3등
roster-count: 15
roster-sha256: 4fa11bdda8dc2528c41a9f33cd8b1334333818f5e091498b842454cf80451cff
commitment: 2ef2503d964e9668092e6878d3c390ca7909bbbffabd781857115e3be4bb3e5a
beacon-format: numbers
beacon: 2027-01-08 코스피 종가 (예시 값)
== roster ==
101동 101호
101동 102호
101동 201호
101동 202호
101동 301호
102동 101호
102동 102호
102동 201호
102동 202호
102동 301호
103동 101호
103동 102호
103동 201호
103동 202호
103동 301호
== reveal ==
announcement-sha256: 5eac27dbc79d79beae3ac91c4e449176621ad3007b091fab459acb49232dabed
secret: 2b7e151628aed2a6abf7158809cf4f3c
beacon-value: 2 612 31
seed: 615f5c60378e3acb028b316a4a791937a6afbd1c985bedce5377b277ee4e4b18
== result ==
tier 1: 1등
1. #12 103동 102호
tier 2: 2등
1. #3 101동 201호
2. #15 103동 301호
tier 3: 3등
1. #7 102동 102호
2. #4 101동 202호
3. #6 102동 101호
```

### 12.5 assign: 5 parking spaces for 7 flats (waiting list)

<!-- vector assign-waitlist -->
```text
drawproof record 1
== announcement ==
drawproof: 1
title: 지하주차장 지정석 배정
note: 지정석 5면, 신청 7세대; 못 받은 세대는 대기 순번
kind: assign
roster-count: 7
roster-sha256: 484ff0348a7fcbd2e75f83506143dfdeddef72f0b2167945a7d72f199b09ca75
slots-count: 5
slots-sha256: ad406c1d9ca5cc19776d5b2ebbca6aa353b705aaa89d31d2f755cfa4a84538cc
commitment: 538a991df34b6ebc3427317866da1dfbd31328c6adb8cea437f5e9a246845701
beacon-format: numbers
beacon: 2027-01-09 동행복권 로또 6/45 당첨번호 6개와 보너스 번호 (예시 값)
== roster ==
101동 1203호
101동 704호
102동 1501호
102동 302호
103동 905호
103동 1102호
104동 201호
== slots ==
B1-01
B1-02
B1-03
B2-11
B2-12
== reveal ==
announcement-sha256: 07e9a3781e46003210e52c18f944a3025a4ae6ccff73ca9b9ee723352c6377af
secret: a9f3c2e17b5d0846c3e9f1a27b5d8046
beacon-value: 3 11 19 27 35 42 7
seed: 87445e101d94b088a4d9443902858c9801e6bd0b041f7390d755ff7512d4a2ea
== result ==
1. #7 104동 201호 -> @1 B1-01
2. #2 101동 704호 -> @2 B1-02
3. #1 101동 1203호 -> @3 B1-03
4. #6 103동 1102호 -> @4 B2-11
5. #5 103동 905호 -> @5 B2-12
6. #4 102동 302호 -> waitlist 1
7. #3 102동 1501호 -> waitlist 2
```

### 12.6 assign: 6 flats for 4 households

<!-- vector assign-flats -->
```text
drawproof record 1
== announcement ==
drawproof: 1
title: 임대주택 동호수 추첨
kind: assign
roster-count: 4
roster-sha256: e3bedcf4717928d8425f242f00518864765cea9118387e99240c6ffb8569786f
slots-count: 6
slots-sha256: 847c4b01e4ece786b7eae99356e4adbe6b47fa76d37d3f018a84ec5b83078007
commitment: 5ae28399dee7040d66c7993ec6972abf1ca69cdfde2755508c8b17032e3a0910
beacon-format: numbers
beacon: 2027-01-09 동행복권 로또 6/45 당첨번호 6개와 보너스 번호 (예시 값)
== roster ==
김민수
이서연
박지훈
최유진
== slots ==
201동 101호
201동 102호
201동 201호
201동 202호
201동 301호
201동 302호
== reveal ==
announcement-sha256: 04c610aaab0b17e2c489135d0a2807d1061b9069bc0187a1ef5f24373c59dafc
secret: e4d909c290d0fb1ca068ffaddf22cbd0
beacon-value: 3 11 19 27 35 42 7
seed: 55225f1e8d7c7c6b523faafabe0c2aeaa4e1d77bc13597f4117cc786d8c3dad3
== result ==
#1 김민수 -> @3 201동 201호
#2 이서연 -> @4 201동 202호
#3 박지훈 -> @1 201동 101호
#4 최유진 -> @5 201동 301호
```

## 13. Versions

This is version 1: the `drawproof: 1` line, the `drawproof record 1` header and the
`drawproof-seed-v1` prefix. A change to any rule above gets a new version number in all
three. Unicode versions after 15.1.0 give the same clean form for every text made only of
characters assigned in 15.1.0 (Unicode normalization stability); a tool on a newer version
may clean text with newer characters differently, which only matters before the
announcement is published, since the record holds the cleaned text.
