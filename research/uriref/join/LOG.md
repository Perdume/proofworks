# uriref join models: Python `urljoin` and Go `ResolveReference`

Date: 2026-12-09. Used by `crates/uriref/src/{python,go}.rs` and the devfacts
tool `url_resolve`.

## Question

What does a relative reference resolve to in the resolvers programs actually
run? RFC 3986 §5.2 (`uriref::resolve`) and WHATWG (`urlguard`) were already in
the repo; this adds the two other common readers:

- CPython 3.13 `urllib.parse.urljoin(base, url)`;
- Go 1.24 `url.Parse(base)`, `url.Parse(ref)`, `base.ResolveReference(ref).String()`.

## Oracles

| reader | version | script | output |
|---|---|---|---|
| CPython | 3.13.18 | `oracle_py.py` | `py.jsonl` |
| Go | go1.24.13 | `oracle.go` | `go.jsonl` |

Each line is `{"ok": result}` or `{"err": "base:<kind>" | "ref:<kind>"}`, the
kind being the stable name of the model's error enum (`invalid_ipv6_url`,
`bracketed_host`, `nfkc_netloc` for Python; `invalid_escape`,
`colon_in_first_segment`, `control_character`, ... for Go). Versions are
pinned in `scripts/oracle-pins.env`.

## Corpus

`gen_cases.py` (seed 20261209) writes `cases.jsonl`:

- 43 hand-picked bases x 153 hand-picked references: the RFC 3986 §5.4
  table, and traps that separate the four readers (unknown schemes, `http:g`,
  `//h/../x`, `a//../b`, encoded dots, backslashes, tabs and newlines, empty
  query and fragment, opaque bases, IPv6 and bad hosts, NFKC netlocs,
  non-ASCII, bad escapes);
- 2,500 random references (1 to 7 trap pieces) against the hand-picked bases;
- 1,500 random bases against hand-picked or random references;
- 59 hosts in or around brackets (IPv6 groups, `::`, IPv4 tails, zones, IPvFuture,
  text before `[` and after `]`) against the first base.

After de-duplication: 10,480 pairs. CPython raises on 388 of them, Go on
2,754; the two agree on 3,233. `build.py` writes the recorded answers to
`crates/uriref/tests/join_corpus.rs`.

```
python3 -I gen_cases.py && python3 -I oracle_py.py && go run oracle.go && python3 -I build.py
```

`make oracle-drift.uriref` re-runs exactly this and diffs `join_corpus.rs`.

## Results

- `cargo test -p uriref --test join`: both models equal the recorded output on
  10,480 of 10,480 pairs, errors included.
- `make -C crates/uriref live LIVE_N=300000`: 300,000 fresh random pairs
  (seed = the current hour) through CPython 3.13.18 and go1.24.13, 0 mismatches
  (2026-12-22).
- `tests/robustness.rs`: 300k random pairs through both models, no panic.
- For scale: strict RFC 3986 equals CPython on 4,905 and Go on 3,758 of the
  9,841 pairs with an absolute base.

## Model notes

Python, the behaviour that needed care:

- `urlsplit` strips leading C0 and space, and removes tab, CR and LF
  everywhere, before anything else.
- A base scheme outside `uses_relative` returns the reference unchanged, and
  so does a reference with a different scheme; a reference whose scheme
  equals the base scheme (`http:g`) is resolved as relative.
- A merged path drops empty middle segments before dot removal, so the `//`
  of `a//../b` disappears and `..` climbs one level further than RFC 3986.
- A network-path reference keeps its dot segments.
- An empty reference returns the base verbatim, fragment included.
- `ValueError`s: bad bracketed hosts (3.13's IPv6/IPvFuture check) and
  netlocs containing a character whose NFKC form is a delimiter. The NFKC
  table in `python.rs` lists every such code point in Unicode 15.1, the
  `unicodedata` of CPython 3.13.

Go, the behaviour that needed care:

- Everything is bytes; the path is unescaped and re-escaped
  (`EscapedPath` keeps `RawPath` only when it is a valid encoding of `Path`).
- `ForceQuery`, `OmitHost`, opaque URLs (`mailto:x`), lower-cased scheme.
- An empty reference keeps the base fragment; `#` inside a fragment is
  written `%23`.
- `Parse` errors: control characters, bad escapes (also in the host), a colon
  in the first segment of a relative path, invalid host characters and ports,
  invalid userinfo.
- Since a 1.24 patch release (go1.24.7 did not, go1.24.13 does) `parseHost`
  requires an address `netip.ParseAddr` accepts between the brackets and drops
  what stands before the last `[`: `//x[::1]/` is host `[::1]`, `//[::1]x/`
  and `//[1.2.3]/` are errors. The corpus was recorded again on 2026-12-22.

WHATWG is not recorded here: `urlguard` is checked against the WPT
`urltestdata.json` suite in its own crate.
