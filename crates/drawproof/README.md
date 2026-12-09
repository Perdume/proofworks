# drawproof

Draws anyone can re-run, without dependencies: `no_std`, `forbid(unsafe_code)`, builds for
wasm32. The format and the algorithm are written down in [SPEC.md](SPEC.md), with example
records, so a draw can be checked in any language; `research/drawproof/drawproof_ref.py` is a
second, independent implementation in plain Python.

Parking spaces in an apartment block, the order of flats, raffle prizes, school and club
draws: whoever runs the draw is suspected of rigging it (the national lottery draws live in
front of an audience for that reason). Raffle web sites show a result nobody can reproduce,
and the common shortcut `random byte % 100` makes numbers 0 to 55 half again as likely as
56 to 99. drawproof is the engine of the 안올림 (Anollim) draw app (`fairdraw`), which runs in
the browser with nothing uploaded.

## How it works

1. **Before the draw** the organizer publishes an announcement: what is drawn, the SHA-256 of
   the roster, the SHA-256 of a secret (the commitment), and which future public value will
   be mixed in (a lottery result, an index close). Its SHA-256 is the draw's fingerprint.
2. **At the draw** the secret is revealed and the public value is known. The seed is
   SHA-256 of the fingerprint, the secret and the public value; the result follows from the
   seed by rejection sampling over a SHA-256 counter stream and a Fisher-Yates shuffle.
3. **After the draw** the organizer publishes the record (plain text). Anyone recomputes every
   hash and the result, and compares the fingerprint with the one published in step 1.

The organizer cannot steer the result (the secret is fixed before the public value exists),
and nobody can know it early (it needs the secret). Every hash in a record can also be
checked with `sha256sum` (SPEC.md section 11).

```rust
use drawproof::*;

let roster = Roster::parse("김민수\n이서연\n박지훈\n최유진\n정하은\n")?;  // NFC, spaces, blank lines
let secret = "5f0c2a7e9b4d1386e2a0c7f4b9d3e518";                          // 128 random bits, kept private
let plan = Plan {
    title: "3층 회의실 경품 추첨".into(),
    notes: vec!["2027-01-09 20:00, 진행 총무팀".into()],
    kind: Kind::Tiers(vec![Tier { size: 1, label: "1등".into() }, Tier { size: 2, label: "2등".into() }]),
    beacon_format: BeaconFormat::Numbers,
    beacon: "2027-01-09 로또 6/45 당첨번호 6개와 보너스 번호".into(),
};
let ann = Announcement::new(&plan, &roster, None, commitment(secret)?)?;
// publish ann.text(), hex(&ann.sha256()) and the roster ...
let draw = Draw::new(&ann, &roster, None, secret, Some("3, 11, 19, 27, 35, 42 + 7"))?;
let record = draw.record();                                               // publish this
let v = verify_published(&record, &hex(&ann.sha256())[..16]);
assert!(v.ok);
```

## What is in it

| Item | What it does |
|---|---|
| `Roster::parse(text)` | A list from pasted text: byte order mark, CR LF / CR, Unicode NFC (15.1.0), white space runs, blank lines; `duplicates()` lists repeated names; `canonical()` and `sha256()` |
| `Kind` | `Order` (everyone's order), `Pick(k)` (k winners), `Tiers` (1등 1명, 2등 3명, ...), `Groups(g)` (g groups as equal as possible), `Assign` (a slot list: parking spaces, flats; with fewer slots than people, a waiting list) |
| `Announcement::new(plan, roster, slots, commitment)` | The canonical announcement (`text()`, `sha256()`), checked against the roster; `Announcement::parse(text)` reads one back |
| `commitment(secret)`, `seed(...)` | SHA-256 of the secret; the seed of SPEC.md 4.2 |
| `canonical_beacon(format, value)` | The public value written one way only: `03, 11 + 07` is `3 11 7` |
| `Draw::new(announcement, roster, slots, secret, value)` | Checks the lists and the secret against the announcement, runs the draw: `outcome`, `result_text()`, `record()` |
| `verify(record)`, `verify_published(record, fingerprint)` | Repairs transport damage (CR LF, NFD Hangul, trailing spaces), recomputes every hash, the seed and the result; checks and warnings with stable ids |
| `Stream`, `reduce`, `shuffle_prefix`, `run` | The random stream, the rejection rule, the shuffle, the kinds (SPEC.md 6, 7) |
| `sha256`, `Sha256`, `nfc` | SHA-256 (FIPS 180-4) and NFC, written for this crate |
| `json::{announcement, roster, draw, verdict}` | JSON for user interfaces; roster and slot numbers 1-based |

Errors have a stable `code()` (`range`, `list-mismatch`, `commitment-mismatch`, ...);
verification checks have ids `format`, `announcement-hash`, `roster-hash`, `slots-hash`,
`commitment`, `beacon-value`, `seed`, `result`, `published`, and warnings `no-beacon`,
`short-secret`, `duplicates`, `not-nfc`, `repaired`.

## Command line

```
drawproof secret                                    # 32 random hex digits
drawproof roster names.txt                          # count, sha256, repeated names
drawproof announce --title "경품 추첨" --roster names.txt --secret $S \
                   --tier "1 1등" --tier "2 2등" --beacon "2027-01-09 로또 당첨번호" > announcement.txt
drawproof draw announcement.txt --roster names.txt --secret $S --beacon-value "3, 11, 19, 27, 35, 42 + 7" > record.txt
drawproof verify record.txt --published 9aa246e1e5f82565      # exit 0 = VERIFIED
```

`--json` (roster, announce, draw, verify) writes one line as in [CLI.md](../../CLI.md): `input`,
`ok`, `findings` (verify: each failed check as `drawproof/<id>` `high`, each warning `low`;
roster: repeated names), then the `json::*` report. `--help` and `--version` work after any argument.

## How it is checked

`make verify` (about 30 s on 4 vCPU, no network, no Python): SHA-256 on the FIPS 180-2 and
NIST CAVP vectors and on 100,000 random inputs against Python `hashlib`; NFC on 100,000
random strings against `unicodedata`; 10,000 random draws (every kind, every public value
format, rosters with NFD Hangul, CR LF, byte order marks, tabs and full-width spaces)
byte-identical to the Python reference; the rejection rule exact for 200,000 values of n
and exhaustively at 16 bits; chi-square on the real stream for every n from 2 to 1000
(15 million draws, p-values uniform by Kolmogorov-Smirnov) and on every order of 2 to 6
entries, with a control showing the same test catches `byte % 100`; SPEC.md's examples made
byte for byte; a changed name, seed digit, secret, public value or title and swapped result
lines refused by the right check; 25,000 fuzzed records without a panic or a false accept;
the command line end to end; a 100,000-entry draw.

`make verify-full` adds: every corpus, the NFC tables and SPEC.md's examples re-derived by
Python (drift), fresh corpora compared case by case, the Python reference verifying records
of the command line, and a 1,000,000-entry draw (about 0.7 s to draw, 1.3 s to verify).
