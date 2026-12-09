# mimeword

Zero-dependency decoder for **RFC 2047 encoded-words** (`=?charset?B?...?=`
and `=?charset?Q?...?=`), the way non-ASCII text travels in email headers such
as `Subject:` and `From:`. Matches Python's `email.header.decode_header` byte
for byte. `#![no_std]` (uses `alloc`), `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`.

`decode_header` splits a header value into segments, each the decoded **bytes**
plus the declared **charset** (`None` for plain text between encoded-words). It
does not convert to UTF-8: it hands back the charset name, as Python does, so
the caller picks the converter.

Quirks reproduced from CPython:

- `B` is lenient base64: bytes outside the alphabet are skipped and missing
  padding is added, so damaged input still decodes.
- `Q` is RFC 2047's "Q", not quoted-printable: `_` is a space, `=XX` is a byte,
  and there are no soft line breaks.
- Whitespace between two adjacent encoded-words is dropped; whitespace around
  plain text is kept.
- Consecutive words with the same charset merge into one segment.
- An unknown encoding or a malformed `=?...?=` stays as literal text.

## Usage

```rust
use mimeword::{decode_header, Segment};

let segs = decode_header(b"=?utf-8?Q?caf=C3=A9?=").unwrap();
assert_eq!(segs, vec![Segment { bytes: b"caf\xc3\xa9".to_vec(), charset: Some("utf-8".into()) }]);

let segs = decode_header(b"a =?utf-8?B?Y2Fmw6k=?= b").unwrap();
assert_eq!(segs.len(), 3); // "a ", the word, " b"
```

## CLI

Reads one header value per line from stdin and prints each segment as
`charset<TAB>text` (`-` for plain text; bytes shown as lossy UTF-8):

```
$ printf 'Subject: =?utf-8?Q?caf=C3=A9?= and =?iso-8859-1?B?bWVyY2k=?=\n' | mimeword
-	Subject: 
utf-8	café
-	 and 
iso-8859-1	merci
--
```

## Guarantees checked by `make verify.mimeword`

- **Oracle**: 6,832 header values against CPython's `decode_header`.
- **Round trip**: 200k well-formed encoded-words decode to their payload.
- **Robustness**: 500k random `=?`-heavy strings decode without panicking.

Oracle generator: [`research/round47/mimeword`](../../research/round47/mimeword).
`make verify-full` regenerates it (needs Python 3).

## License

MIT OR Apache-2.0.
