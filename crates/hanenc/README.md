# hanenc

Korean text encodings without dependencies, `no_std`, no `unsafe`, builds for wasm32.

A Korean CSV, text file or ZIP entry name arrives in one of four encodings: UTF-8, UTF-8
with a byte order mark (Excel's "CSV UTF-8"), CP949 (Korean Windows "ANSI": banks, public
data portals, older admin pages) or UTF-16 (Excel's "Unicode text"). Open it with the wrong
one and Hangul turns into `ÇÑ±Û` or `�Ѱ�`. Save it with the wrong one and characters are lost
without a word: Notepad's "save as ANSI" turns emoji, `—`, `•`, `✔` and `⑳` into `?`.

hanenc tells the encodings apart and says why, converts between them, and reports every
character it cannot keep. It is the engine of the 안올림 (Anollim) office tools: the CSV
fixer (`csvfix`), the PII masker and the ZIP name fixer.

```rust
use hanenc::{detect, decode_as, Encoding, Confidence};
use hanenc::cp949::{self, Fallback};

let bytes = std::fs::read("주문내역.csv")?;
let d = detect(&bytes);                 // Cp949, High, "not valid UTF-8; valid CP949 with 812 Hangul syllables (0 outside KS X 1001)"
let text = decode_as(&bytes, d.encoding).text;

let out = cp949::encode("확인✔︎ 배송—빠름 😀", Fallback::Similar);
// out.bytes decodes to "확인√ 배송-빠름 ?"; out.unmappable lists ✔︎, — and 😀 with their offsets
```

## What is in it

| Module | What it does |
|---|---|
| `detect` | `detect(bytes)`: UTF-8, CP949, UTF-16 LE/BE (with or without BOM), ASCII, or UTF-8 and CP949 mixed line by line; a `Reason`, a `Confidence` (certain, high, medium, low) and the other possible reading. `decode_as` decodes accordingly |
| `cp949` | Decoder identical to the WHATWG `euc-kr` decoder (what browsers do), error handling included. Encoder that returns every run it could not encode with the replacement used: `?`, nothing, a look-alike (`—`→`-`, `•`→`·`, `✔`→`√`, `⑳`→`20`, `é`→`e`, Mac NFD Hangul composed) or `&#NNNN;`. `is_ksx1001` flags the 8,822 syllables (such as `똠`, `햏`) that only CP949, not classic EUC-KR, has |
| `utf8`, `utf16`, `cp437` | The other codecs, with WHATWG error handling. CP437 is the old ZIP name encoding |
| `normalize` | Unicode 17.0 NFC, NFD, NFKC, NFKD, `is_nfc`, quick check. macOS writes Hangul names decomposed (`ᄒ ᅡ ᆫ`); `nfc` composes them |
| `winname` | What Windows refuses in a file name (`< > : " / \ | ? *`, control characters, `CON`/`NUL.txt`/`COM¹`, trailing space or period, over 255 UTF-16 units) and `sanitize` to a name it accepts |

## How it is checked

`make verify` (no network, about 20 s on 4 vCPU):

- **CP949 tables, exhaustively.** Decoding all 32,256 two-byte sequences (lead 0x81..=0xFE,
  any trail) and all 256 single bytes, and encoding all 1,112,064 Unicode scalar values,
  hash to the digests recorded from the WHATWG `index-euc-kr` through an independent port of
  the Encoding Standard's decoder, which Chromium's `TextDecoder('euc-kr')` reproduces
  bit for bit. Microsoft's CP949.TXT and Python's `cp949` agree with the index on all 17,048
  codes (`make verify-full` re-runs all of them).
- **Normalization, exhaustively.** NFC, NFD, NFKC and NFKD of every scalar value hash to the
  digests of ICU 78 (Node 22, Unicode 17.0); NormalizationTest-17.0.0 parts 0 and 2 to 5
  pass in the quick gate and the whole file (20,034 lines, plus the rule that every unlisted
  scalar value is invariant) in `make verify-full`.
- **Detection.** On generated Korean office text (names, addresses, order rows), 2,000
  samples per length: UTF-8 and CP949 are recognised 100% from a single word; UTF-16 without
  a byte order mark 100% from three words (with one Hangul-only word it is ambiguous and the
  detector does not guess UTF-16). Mixed and truncated files, 50,000 random inputs without a
  panic, about 120 MB/s detect plus decode and 170 MB/s encode.
- **Encoder accounting.** For 20,000 random strings, the encoded bytes are exactly the input
  with each reported run replaced, so nothing changes without a report.

`make verify-full` downloads the pinned sources (`research/hanenc/SOURCES.sha256`), re-runs
the oracles (drift fails), and regenerates the tables byte for byte.

## Command line

```console
$ hanenc detect orders.csv
orders.csv: cp949 (high confidence): not valid UTF-8; valid CP949 with 812 Hangul syllables (0 outside KS X 1001)
$ hanenc convert --to utf-8-bom orders.csv -o orders-excel.csv
$ hanenc convert --to cp949 --fallback similar memo.txt -o memo-ansi.txt
2 places CP949 cannot hold:
  ✔︎ (U+2714 U+FE0E) x1 -> "√"
  😀 (U+1F600) x1 -> "?"
$ hanenc winname '견적서: 최종?.xlsx'
"견적서: 최종?.xlsx": forbidden ':', forbidden '?' -> "견적서_ 최종_.xlsx"
```

## Limits

- Detection covers the encodings Korean files actually use. Latin-1, Shift_JIS or GBK files
  come out as damaged or low-confidence CP949, not as their real encoding.
- Unicode 17.0 (the version ICU 78 implements, so the oracle matches). Characters added in
  Unicode 18 pass through normalization unchanged.
- See [FINDINGS.md](FINDINGS.md) for what the oracle runs turned up.
