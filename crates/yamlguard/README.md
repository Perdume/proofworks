# yamlguard

A YAML 1.2 parser that gives the expected event stream on every case of the
official [yaml-test-suite](https://github.com/yaml/yaml-test-suite) and
rejects every error case, with a node tree (anchors and aliases kept as
references), YAML 1.2 core-schema JSON conversion and hard limits on alias
expansion and nesting. No dependencies, `no_std` + `alloc`,
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`.

YAML readers in wide use disagree with each other on ordinary-looking files,
and even parsers that pass the whole suite disagree on inputs just outside
it (below). yamlguard is the base layer for telling what a YAML 1.2 file
*is*, with the evidence written down, before asking how a given reader will
read it.

- **The whole suite.** yaml-test-suite data-2022-01-17 (commit `6e6c296`,
  vendored): 402 cases, 308 valid with exactly the expected events and 94
  error cases rejected, 0 mismatches and nothing skipped. All 279 `in.json`
  files equal the JSON conversion.
- **Checked against three other parsers beyond the suite.** On 3,000
  recorded mutants of the suite inputs, yamlguard gives the verdict (same
  events, or rejection) of the YAML reference parser, which is generated
  from the spec's grammar, on 2,979. Each of the other 21 was reviewed, and
  on every one libfyaml 0.9.6 or eemeli/yaml 2.9.1 agrees with yamlguard
  ([divergences.tsv](tests/data/divergences.tsv)). Both of those also pass
  the whole suite, yet agree with the reference parser less often (2,937
  and 2,872 of the 3,000).
- **Bounded.** The "billion laughs" document (ten lines that expand to
  1,234,567,909 nodes) is refused in under a millisecond: expansion sizes
  are computed while composing, saturating, without expanding anything.
  Recursive aliases (`&a [*a]`) are detected. Nesting depth is limited
  (default 512, an error of kind `limit`). With the limit raised, 200,000
  nested brackets parse and convert to JSON in well under a second without
  overflowing the stack: the parser, the composer and the JSON writer keep
  explicit stacks instead of recursing.
- **Exact positions.** Every event carries its byte span with line and
  column, and every error a position; a property test checks on 300,000
  mutants (5,000,000 in `verify-full`) that each mark is the line and
  column of its byte offset.

## Use

```rust
let events = yamlguard::parse_events("a: [1, &x b]\nc: *x\n")?;
assert_eq!(
    yamlguard::to_test_events(&events),
    "+STR\n+DOC\n+MAP\n=VAL :a\n+SEQ []\n=VAL :1\n=VAL &x :b\n-SEQ\n=VAL :c\n=ALI *x\n-MAP\n-DOC\n-STR\n"
);

// node tree: one Document per document, aliases point at their anchor
let docs = yamlguard::load("a: &x {k: v}\nb: *x\n")?;
let d = &docs[0];
let b = d.get(d.root, "b").unwrap();
assert_eq!(d.resolve(b), d.get(d.root, "a").unwrap());

// JSON under the YAML 1.2 core schema, with the default limits
let json = yamlguard::to_json("n: 0x1F\nf: .5\nt: true\nz: ~\n", 0, &yamlguard::Limits::default())?;
assert_eq!(json, vec![r#"{"n":31,"f":0.5,"t":true,"z":null}"#.to_string()]);
```

| Item | What it does |
|---|---|
| `Parser::new(text)` / `Parser::with_limits` | Iterator of `Result<Event>`; stops after the first error |
| `parse_events(text)`, `parse_events_bytes(bytes)` | All events or the first error; bytes may be UTF-8, UTF-16 or UTF-32 (YAML 1.2 §5.2 detection) |
| `to_test_events(&events)` | The yaml-test-suite text form (`+MAP {} &a <tag>`, `=VAL "text`, ...) |
| `load(text)`, `load_with_limits` | `Vec<Document>`; nodes in pre-order, `Alias { target }`, duplicate keys kept as written |
| `Document::expanded_size`, `check_expansion` | Node count of the alias-expanded tree (saturating), `None` when recursive |
| `to_json(text, indent, &limits)`, `json::to_json(&doc, ...)` | One JSON text per document; refuses alias bombs, recursion, collection keys, duplicate keys, `.inf`/`.nan`, tagged values that do not fit their tag |
| `resolve_scalar(value, style, tag)` | Core schema: `null`/`~`/empty, `true`/`false` (three spellings each), decimal/`0o`/`0x` integers of any size, floats, `.inf`/`.nan`, or string |
| `input::decode(bytes)` | The encoding detection and decoding on their own |
| `Error { kind, mark, message }` | `kind`: encoding, syntax, tab, directive, unknown-anchor, limit, not-json |

Tags are resolved: `!!str` is `tag:yaml.org,2002:str`, a `%TAG` handle is
replaced by its prefix, `!<...>` is kept verbatim, the non-specific `!` stays
`!`. An undeclared handle, a repeated `%YAML` or `%TAG`, and `%YAML 2.x` are
errors.

## Command line

```
yamlguard check [--json] [FILE...]   fail if a file is not valid YAML 1.2
yamlguard events [FILE]              parse events in yaml-test-suite format
yamlguard json [--pretty] [FILE]     each document as JSON (YAML 1.2 core schema)
          --max-depth N  --max-alias-expansion N
```

```
$ printf 'a: 1\n\tb: 2\n' | yamlguard check
-:2:2: tab character used as indentation
$ yamlguard check --json ok.yaml bad.yaml
{"input":"ok.yaml","ok":true,"findings":[],"documents":1}
{"input":"bad.yaml","ok":false,"findings":[],"error":"found end of stream inside a quoted scalar","kind":"syntax","line":2,"column":4,"offset":8}
$ yamlguard json billion-laughs.yaml
billion-laughs.yaml:1:1: aliases expand this document to 1234567909 nodes, more than the limit of 1000000 (an alias bomb)
```

Exit status 0 valid, 1 invalid YAML (or for `json`, not convertible), 2
usage or I/O error. The options, messages and JSON lines follow the
repository's [CLI.md](../../CLI.md); `check` also composes, so an alias to an
undefined anchor fails.

## Where the three reference parsers and yamlguard part ways

All four pass the whole suite. On mutants they differ, and each difference
in the record was settled against the spec's productions:

| Category | Rows | The reference parser | yamlguard (and who agrees) |
|---|---:|---|---|
| ref-malformed-directive | 7 | reads `%YAML 1.]` or `%YAML  # c` as a reserved directive | rejects, as suite case MUS6/00 does (libfyaml, eemeli/yaml) |
| ref-duplicate-tag | 4 | accepts two `%TAG` lines for one handle | rejects: spec 6.8.2 calls it an error |
| ref-empty-lines | 3 | k ≥ 2 empty lines in a folded or kept block scalar give 2k line feeds | 1 + k (productions 178, 181) |
| ref-auto-indent | 2 | detects block scalar indentation from a line less indented than the parent | that line ends the scalar |
| ref-alias-document | 2 | a document that is only an alias loses its `+DOC`/`-DOC` | keeps them |
| ref-escaped-break | 1 | an empty line after an escaped line break is a line feed | production s-double-escaped |
| ref-crash | 2 | throws a JavaScript exception (CR in a block scalar header) | answers |

On a fresh survey of 20,000 mutants (`make verify-full`, seed 2) yamlguard
agrees with the reference parser on 99.31%, with libfyaml on 97.06% and with
eemeli/yaml on 95.98%, and with none of the three on 4. Three of those are a
last line of only spaces, without a line break, inside a kept (`|+`) block
scalar: yamlguard counts it as an empty line, as all of them do when the
break is there (`- |+\n\n\n  `: yamlguard `\n\n\n`, libfyaml and eemeli/yaml
`\n\n`, the reference parser `\n\n\n\n`). The fourth is a top-level `|1+`,
where yamlguard and the reference parser take the spec's indentation n+m = 0
(libfyaml and eemeli/yaml take 1) and the reference parser then drops a line
feed.

## Verification

```sh
make verify.yamlguard        # from the repository root, about 30 s
make verify-full.yamlguard   # + the three parsers, the record, a 20,000 survey, drift, 5M mutants
make oracle-drift.yamlguard  # re-vendor the suite from the pinned commit and re-record the corpus
```

`verify` runs, without network: the suite (events, `in.json`, the vendored
files against [suite/MANIFEST](suite/MANIFEST)), the 3,000-mutant
differential record, the properties (event grammar, exact marks, `load`
succeeds exactly when the events do, the depth limit is exact, JSON output
parses and the indented and compact forms agree, UTF-16 and UTF-32 give the
same events), the limits, the API and the command line. The oracles and
scripts are in [research/yamlguard](../../research/yamlguard).

The vendored suite is
[yaml/yaml-test-suite](https://github.com/yaml/yaml-test-suite) data-2022-01-17
(MIT, [LICENSE](suite/yaml-test-suite/LICENSE)).
