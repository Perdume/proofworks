# hexguard

Zero-dependency (`no_std` + `alloc`, `forbid(unsafe_code)`) **strict** hex
decoder plus a detector for hex strings that Go, Python and Node decode into
*different* bytes.

## Why

Decoding a hex token, hash, key or signature is routine, and the three standard
decoders follow three different philosophies (research/round21):

| input       | Go `hex.DecodeString` | Python `bytes.fromhex` | Node `Buffer.from(_, 'hex')` |
|-------------|-----------------------|------------------------|------------------------------|
| `dead beef` | error                 | `deadbeef` (skips ws)  | `dead` (**truncates** at space) |
| `dea` (odd) | error                 | error                  | `de` (**drops last nibble**) |
| `de_ad`     | error                 | error                  | `de` (**truncates** at junk) |
| `  dead`    | error                 | `dead`                 | `` (empty) |

Go is strict, Python skips ASCII whitespace, Node truncates at the first
problem. A signature or key that one service decodes to different bytes than
another — or silently truncates — is an authentication-bypass class.

## Use

```rust
use hexguard::{decode_strict, hazards, is_divergent, Hazard, HexError};

// One canonical decoding; rejects anything read differently.
assert_eq!(decode_strict(b"deadbeef"), Ok(vec![0xde, 0xad, 0xbe, 0xef]));
assert_eq!(decode_strict(b"dea"), Err(HexError::OddLength));
assert_eq!(decode_strict(b"dead beef"), Err(HexError::InvalidChar));

// Explain why a string is risky before another layer decodes it.
assert_eq!(hazards(b"dead beef"), vec![Hazard::Whitespace]);
assert_eq!(hazards(b"dea"), vec![Hazard::OddLength]);
assert_eq!(hazards(b"de_ad"), vec![Hazard::InvalidChar]);
assert!(hazards(b"deadbeef").is_empty());
assert!(is_divergent(b"  dead")); // Python "dead", Go error, Node empty
```

CLI (`std` feature):

```
$ hexguard decode 'deadbeef'    # deadbeef
$ hexguard decode 'dead beef'   # ERROR: InvalidChar   (exit 1)
$ hexguard detect 'dead beef'
HAZARD	Whitespace                 # exit 1
```

## Guarantees (`make verify`)

- zero external dependencies, `no_std` + `alloc`, `forbid(unsafe_code)`, builds for `wasm32-unknown-unknown`;
- `hazards()` flags exactly the 11 corpus strings Go/Python/Node decode
  differently, and none of the convergent ones;
- 200k random inputs never panic, and `decode_strict` succeeds exactly when
  `hazards()` is empty; 50k random byte strings round-trip.

Scope: sibling to `b64strict` (base64). The point is a `no_std`, zero-dep
canonical decoder plus a divergence detector for the whitespace/odd-length/
truncation gaps between the three common hex decoders.
