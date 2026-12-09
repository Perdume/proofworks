# qsguard

Zero-dependency (`no_std` + `alloc`, `forbid(unsafe_code)`) parser for
`application/x-www-form-urlencoded` bodies and URL query strings, with an
**explicit** separator / blank-value policy and a detector for
**HTTP-parameter-pollution (HPP)** hazards — inputs that Go, Python and Node
standard libraries parse into *different* parameter sets.

## Why

A request often passes through several parsers (a Go/Rust gateway or WAF, then a
Python or Node application). When they disagree about what the parameters *are*,
an attacker can smuggle or hide parameters, poison a cache, or slip past a
filter. `qsguard` (research/round16) pins down three disagreements between
`net/url.ParseQuery`, `urllib.parse.parse_qs` and `querystring`/`URLSearchParams`:

| input        | Go                         | Python            | Node              |
|--------------|----------------------------|-------------------|-------------------|
| `a=1;b=2`    | **error** (`;` rejected)   | `a="1;b=2"`       | `a="1;b=2"`       |
| `a=1;b=2&c=3`| **error**, partial `{c:3}` | `a="1;b=2"`,`c=3` | `a="1;b=2"`,`c=3` |
| `a&b=2`      | `a=""`, `b=2`              | `b=2` (**drops a**)| `a=""`, `b=2`     |
| `a=&b=2`     | `a=""`, `b=2`              | `b=2` (**drops a**)| `a=""`, `b=2`     |

Each parser is the odd-one-out on a different axis: Go on `;`, Python on blanks.

## Use

```rust
use qsguard::{parse, hazards, diverges, Policy, Hazard};

// Parse with the safe default (URLSearchParams-aligned: ';' literal, keep blanks).
let p = parse(b"user=alice&tags=a&tags=b", Policy::strict());
assert_eq!(p.first(b"user"), Some(&b"alice"[..]));
assert_eq!(p.get_all(b"tags"), vec![&b"a"[..], &b"b"[..]]);

// Reproduce a specific stack when you must mirror it.
let _ = parse(b"a=1;b=2", Policy::go());     // rejected_semicolon = true
let _ = parse(b"a&b=2",   Policy::python()); // "a" dropped

// Detect HPP divergence before trusting a parameter.
assert_eq!(hazards(b"a=1;b=2"), vec![Hazard::SemicolonSeparator]);
assert_eq!(hazards(b"a&b=2"),   vec![Hazard::BlankDrop]);
assert!(hazards(b"user=alice").is_empty());
assert!(diverges(b"a&b=2"));   // Go/Node keep `a`, Python drops it
```

CLI (with the default `std` feature):

```
$ qsguard parse --policy python 'a&b=2'
b	2
$ qsguard detect 'a=1;b=2'
HAZARD	SemicolonSeparator      # exit 1
```

## Guarantees (`make verify`)

- zero external dependencies, `no_std` + `alloc`, `forbid(unsafe_code)`, builds for `wasm32-unknown-unknown`;
- the `go()`/`python()`/`node()` presets reproduce the parameter sets recorded
  from the real parsers (research/round16) on all 16 corpus cases;
- the fast `hazards()` heuristic agrees with `diverges()` (running all three
  presets) on every case.

Scope: Rust already has `form_urlencoded` and `serde_urlencoded`. The point here
is the **explicit cross-parser policy** plus the **HPP divergence detector**,
`no_std`, for defenders who must reason about what *another* layer will see.
