# base85

Zero-dependency **base-85** binary-to-text codecs for Rust: **Ascii85** (the
Adobe/btoa form used by PostScript, PDF and `git` binary diffs) and
**base85/RFC 1924** (as Python's `base64.b85`). `#![no_std]`, no `unsafe`, no
external crates, builds for `wasm32-unknown-unknown`.

Base-85 packs four bytes into five printable characters — denser than base-64's
three-into-four — while staying ASCII-safe. Both codecs match their references
bit for bit:

| function                                | matches                                                   |
|-----------------------------------------|-----------------------------------------------------------|
| `ascii85_encode` / `ascii85_decode`     | Python `base64.a85encode`/`a85decode` (defaults), Go `encoding/ascii85` |
| `base85_encode` / `base85_decode`       | Python `base64.b85encode`/`b85decode` (RFC 1924 alphabet) |

## Usage

```rust
use base85::{ascii85_encode, ascii85_decode, base85_encode, base85_decode};

assert_eq!(ascii85_encode(b"Man "), "9jqo^");
assert_eq!(ascii85_encode(&[0, 0, 0, 0]), "z");          // all-zero group -> 'z'
assert_eq!(ascii85_decode("9jqo^").unwrap(), b"Man ");
assert!(ascii85_decode("uuuuu").is_err());               // overlong, rejected

assert_eq!(base85_encode(b"Man"), "O<`^");
assert_eq!(base85_decode("O<`^").unwrap(), b"Man");
```

## Ascii85 rules (faithful to Python's defaults)

- A four-byte all-zero group encodes to **`z`** (and `z` decodes to four zero
  bytes) — but only at a group boundary; a `z` inside a group is rejected.
- Decoding **skips** the whitespace bytes `\t \n \v \r` and space (but *not*
  form-feed), exactly as Python does.
- A group that would exceed `0xFFFF_FFFF` (e.g. `"uuuuu"`) is **rejected** as
  overlong. Go's decoder instead overflows silently — this crate follows
  Python, which is correct. The partial-group check matters too: `"!"` decodes
  to nothing, but `"t"` (which pads to an overflowing group) is rejected.
- The Adobe `<~ … ~>` framing and the btoa `y`/space-fold are **not** part of
  the default form and are not accepted.

base85/RFC 1924 uses a different 85-character alphabet, has no `z`/`y`
shortcuts, and does not skip whitespace.

## CLI

```
$ printf 'Man ' | base85 a85
9jqo^
$ printf '9jqo^' | base85 a85d | xxd
00000000: 4d61 6e20                                Man
```

## Guarantees checked by `make verify.base85`

- **Oracle** — a differential against Python `base64.a85*` and `base64.b85*`
  over structured + random encode inputs and ~3000 decode strings (valid and
  malformed, so rejection is checked too).
- **Robustness** — 200k byte strings round-trip through both codecs; 400k random
  ASCII strings decode without panic.
- **Go cross-check** (`verify-full`) — the Ascii85 encoder is byte-identical to
  Go `encoding/ascii85` on every input.

Oracle generator + cross-check: [`research/round45/base85`](../../research/round45/base85).

## License

MIT OR Apache-2.0.
