# yamlguard

A YAML 1.2 parser that gives the expected event stream on every case of the
official [yaml-test-suite](https://github.com/yaml/yaml-test-suite) and
rejects every error case, with a node tree (anchors and aliases kept as
references), YAML 1.2 core-schema JSON conversion and hard limits on alias
expansion and nesting. No dependencies, `no_std` + `alloc`,
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`.

YAML readers in wide use disagree with each other on ordinary-looking files,
and even parsers that pass the whole suite disagree on inputs just outside
it (below). yamlguard tells what a YAML 1.2 file *is*, with the evidence
written down, and then how 13 widely used readers will read it.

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
- **What each reader makes of it.** `yamlguard readers FILE` reads the file
  the way PyYAML, ruamel.yaml, Ruby's Psych, SnakeYAML, go-yaml v2 and v3,
  kubectl, Docker Compose, js-yaml 4.1, 4.3 and 5, eemeli/yaml and GitHub
  Actions do, and reports every place they disagree: `country: no`
  (`false` or `"no"`), `mode: 0755` (493 or 755), `1:30` (90, 5400 or a
  string), dates, `<<` merges, duplicate keys, the `on:` of a workflow. The
  models are checked against the real libraries at pinned versions: on
  3,804 recorded streams, 49,449 of 49,452 (stream, reader) results are
  byte-for-byte the library's, and the other 3 are reviewed (below).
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
| `readers::read(Reader, text)` | The documents as that reader loads them (`readers::Value`: its own types, `Time`, `Binary`, ...), or its refusal (`ReadError { refusal, mark, message }`); `readers::canonical` gives the recorded form |
| `readers::compare(text)`, `compare_with(text, &[Reader])` | `Report { findings }`: each `Finding` has a `Rule`, a position, a path and the readers grouped by `Reading` |
| `readers::scalar_readings(value, &[Reader])`, `scalar_rule` | One plain value, as `yamlguard scalar` shows it |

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
yamlguard readers [--json] [--readers LIST] [FILE...]   where 13 YAML readers disagree (below)
yamlguard readers --list                                 the readers and pinned versions
yamlguard scalar [--json] [--readers LIST] [VALUE...]   how each reader reads a plain value
yamlguard load --reader NAME [FILE]                      the documents as one reader loads them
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

## What YAML readers make of a file

```
$ yamlguard readers config.yaml
config.yaml:1:10: yaml11-bool [high] country = `no`
  YAML 1.1 readers take y/n/yes/no/on/off as booleans, YAML 1.2 readers keep the string
    false (bool)   pyyaml, psych, snakeyaml, goyaml-v2, k8s
    "no" (string)  ruamel, goyaml-v3, compose, js-yaml-4.1, js-yaml-4.3, js-yaml-5, yaml, actions
config.yaml:5:7: octal [high] mode = `0755`
  a leading zero is octal in YAML 1.1 and go-yaml v3, decimal or a string elsewhere
    493 (int)  pyyaml, psych, snakeyaml, goyaml-v2, goyaml-v3, k8s, compose
    755 (int)  ruamel, js-yaml-4.1, js-yaml-4.3, js-yaml-5, yaml, actions
config.yaml:16:3: merge-key [high] merged
  `<<` merge keys: YAML 1.1 readers merge (in different orders), YAML 1.2 readers keep a `<<` key or refuse
    {"x": 1, "y": 3}                  pyyaml, ruamel, snakeyaml, goyaml-v3, compose, js-yaml-4.1, js-yaml-4.3
    {"x": 1, true: 3}                 goyaml-v2
    {"x": 1, "true": 3}               k8s
    {"<<": {"x": 1, "y": 2}, "y": 3}  js-yaml-5, yaml, actions
config.yaml:19:3: duplicate-key [high] dup
  a key appears twice: some readers keep the last value, some the first, some refuse the file
    {"a": 2}                pyyaml, snakeyaml, goyaml-v2, k8s
    refused: duplicate-key  ruamel, goyaml-v3, compose, js-yaml-4.1, js-yaml-4.3, js-yaml-5, yaml, actions
...
config.yaml: 13 places where the 13 readers disagree
$ yamlguard scalar 1:30
1:30 (sexagesimal)
    90 (int)         pyyaml, snakeyaml
    "1:30" (string)  ruamel, goyaml-v2, goyaml-v3, k8s, compose, js-yaml-4.1, js-yaml-4.3, js-yaml-5, yaml, actions
    5400 (int)       psych
$ yamlguard load --reader k8s deploy.yaml     # the documents as kubectl sends them, canonical JSON
```

`readers` exits 1 when the readers disagree (0 when they all read the file
the same way, which it says), `scalar` when they disagree on a value, `load`
when the reader refuses the file. `--readers pyyaml,k8s,actions` compares
only the readers you deploy with. `--json` gives one line per file or value
in the repository's format ([CLI.md](../../CLI.md)); each finding carries
`line`, `column`, `document`, `path`, `source`, `key` and `readings`, each
reading the readers and the value in canonical form or the refusal.

| Name | Library (pinned) | YAML | Who reads files this way |
|---|---|---|---|
| `pyyaml` | PyYAML 6.0.3 `safe_load` | 1.1 | Ansible, Salt, MkDocs, pre-commit |
| `ruamel` | ruamel.yaml 0.19.1 `typ='safe'` | 1.2 | Python tools that need YAML 1.2 |
| `psych` | Psych 5.1.2 (Ruby 3.3) `YAML.load` | 1.1 | Rails, Jekyll, RuboCop, GitLab |
| `snakeyaml` | SnakeYAML 2.7 `Yaml().load` | 1.1 | Spring Boot, Jackson YAML |
| `goyaml-v2` | gopkg.in/yaml.v2 2.4.0 | 1.1 | older Go tools |
| `goyaml-v3` | gopkg.in/yaml.v3 3.0.1 | 1.2, with 1.1 octal | most Go tools |
| `k8s` | apimachinery's YAMLReader + sigs.k8s.io/yaml 1.6.0 `YAMLToJSON` | 1.1 | kubectl, Helm values |
| `compose` | compose-go 2.17.0 (go.yaml.in/yaml/v4) | 1.2, with 1.1 octal | `docker compose` |
| `js-yaml-4.1` | js-yaml 4.1.1 `load` | 1.2 + timestamps, merge | Node tools on an older lockfile |
| `js-yaml-4.3` | js-yaml 4.3.3 | as 4.1, no `_` in numbers | Node tools on js-yaml ^4 |
| `js-yaml-5` | js-yaml 5.5.1 | 1.2 core | Node tools on js-yaml 5 |
| `yaml` | eemeli/yaml 2.9.1 | 1.2 core | Prettier, VS Code YAML |
| `actions` | @actions/workflow-parser 0.3.62 | 1.2 core, keys without case | GitHub Actions workflows |

What a few values are to the 13 readers (`yamlguard scalar`):

| Value | Readings |
|---|---|
| `no`, `on`, `Off` | `false`/`true` to 5 (YAML 1.1: pyyaml, psych, snakeyaml, goyaml-v2, k8s), the string to 8 |
| `y` | `true` to goyaml-v2 and k8s only, the string to 11 |
| `010` | 8 to 7 (YAML 1.1, go-yaml v3, compose), 10 to 6 |
| `0o10` | the string to pyyaml, psych, snakeyaml; 8 to 10 |
| `1:30` | 90 to pyyaml and snakeyaml, 5400 to psych (its float rule), the string to 10 |
| `2001-12-14` | a date to 7, refused by psych (`YAML.load` does not allow `Date`), the string to 5 |
| `1_000` | 1000 to 9, the string to js-yaml 4.3, js-yaml 5, eemeli/yaml, actions |
| `1e3` | the string to pyyaml and psych, 1000 to 11 |
| `3.10` | 3.1 to all 13: reported as `version-float` |
| `.inf` | infinity to 12, refused by k8s (JSON has no infinity) |
| `12345678901234567891` | exact to 8, 12345678901234567000 to the 5 JavaScript readers |

Rules (`rule` in `--json`, as `yamlguard/<rule>`), by severity: **high**
`yaml11-bool`, `octal`, `sexagesimal`, `merge-key`, `duplicate-key`,
`documents` (readers find a different number of documents or refuse the
stream: kubectl's `---` handling, Actions' single document, compose's
mapping at the top); **medium** `underscore`, `timestamp`, `null`,
`number`, `alias` (Psych refuses aliases), `version-float`, `other`;
**low** `key-type` (`1:` is an int key to Python and Go, `"1"` to
JavaScript and Kubernetes), `tag`.

A scalar is reported where it is written, read on its own by each reader
(as a key or a value, the way it is used), so a reader that refuses the
file over one node still counts everywhere else. A mapping is reported only
for what is its own: a `<<` key, a key written twice, or keys that some
reader takes for the same key (`1` and `1.0`, `Key` and `key` to Actions).

### How the models are checked

[research/yamlguard/readers](../../research/yamlguard/readers) runs the 13
real libraries, at the pinned versions, over 3,810 streams: the Norway
values, 1.1 octal, sexagesimal, version-like floats, timestamps, null
spellings, `<<` merges, duplicate keys, keys of every type, tags, document
markers, real configuration files and 3,000 random tokens. It records each
reader's result in one canonical form (values with their type, floats by
their bits, mappings sorted; a refusal by its class) in
[tests/data/readers.tsv](tests/data/readers.tsv): 3,804 streams, the 6 that
some reader rejects as a syntax error left out. The models start from
yamlguard's YAML 1.2 tree and apply each library's own rules, from its
source: resolution regexes and their order, number conversion down to
integer overflow and float rounding, timestamp leniency, `!!binary` padding
in each runtime, merge order, which duplicate survives, key conversion,
stream splitting.

- [tests/readers.rs](tests/readers.rs): for every (stream, reader), the
  model's canonical result is the library's, byte for byte: 49,449 of
  49,452. The other 3 are reviewed in
  [reader-exceptions.tsv](tests/data/reader-exceptions.tsv): compose-go
  rewrites `ports` to its long form and takes the top-level `name` out
  after reading the YAML, which is where the model stops. An exception that
  starts to match fails the test, so the list cannot go stale.
- The same test holds the node-by-node readings that `readers` and
  `scalar` report against the recordings: 47,772 of 47,772.

The models cover what the readers do with a well-formed stream. Where a
reader's own parser rejects valid YAML 1.2 (ruamel on two `...` in a row),
that is parser territory, covered by the differential record below; compose
is modelled up to its YAML layer, Actions up to the workflow parser's YAML
reader (not the workflow schema).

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
make verify-full.yamlguard   # + the three parsers and the 13 readers re-recorded, a 20,000 survey, drift, 5M mutants
make oracle-drift.yamlguard  # re-vendor the suite from the pinned commit and re-record both corpora
```

`verify` runs, without network: the suite (events, `in.json`, the vendored
files against [suite/MANIFEST](suite/MANIFEST)), the 3,000-mutant
differential record, the properties (event grammar, exact marks, `load`
succeeds exactly when the events do, the depth limit is exact, JSON output
parses and the indented and compact forms agree, UTF-16 and UTF-32 give the
same events), the limits, the reader models against the recorded readers,
the API and the command line. The oracles and
scripts are in [research/yamlguard](../../research/yamlguard).

The vendored suite is
[yaml/yaml-test-suite](https://github.com/yaml/yaml-test-suite) data-2022-01-17
(MIT, [LICENSE](suite/yaml-test-suite/LICENSE)).
