# The YAML readers behind `yamlguard readers`

The 13 libraries whose reading of a YAML file `yamlguard readers` models, at
pinned versions, with a batch driver each, and the corpus they are run over.
`record.py` writes what they read to
[crates/yamlguard/tests/data/readers.tsv](../../../crates/yamlguard/tests/data/readers.tsv),
which `crates/yamlguard/tests/readers.rs` holds the models to. Nothing here
runs in the quick gate; `make -C crates/yamlguard readers` (part of
`verify-full`) and `make oracle-drift.yamlguard` re-run it.

| path | what |
|---|---|
| `install.sh` | installs the readers into `bin/` (gitignored) and writes `pins.txt`; needs python3, java 21, go, node 22 + npm, ruby 3.3, network on the first run |
| `py/batch.py`, `py/requirements.txt` | PyYAML 6.0.3 `safe_load_all`, ruamel.yaml 0.19.1 `YAML(typ='safe', pure=True).load_all` |
| `ruby/batch.rb` | Psych (bundled with Ruby 3.3, checked to be 5.1.2): each document of `Psych.parse_stream` read the way `YAML.load` reads (Psych 4+ defaults: symbols allowed, no aliases, no `Date`/`Time`) |
| `java/Batch.java` | SnakeYAML 2.7 `new Yaml().loadAll` (run as a single-file source program; the jar's sha256 is in `install.sh`) |
| `go/main.go`, `go.mod`, `go.sum` | go-yaml v2 and v3 `Decoder` into `interface{}`; kubectl's path (apimachinery `YAMLReader` splits the stream, sigs.k8s.io/yaml `YAMLToJSON` per piece); compose-go `LoadModelWithContext` with interpolation, normalization and validation off |
| `node/batch.mjs`, `package.json`, `package-lock.json` | js-yaml 4.1.1, 4.3.3 and 5.5.1 `loadAll`; eemeli/yaml 2.9.1 `parseAllDocuments` + `toJS`; GitHub's workflow parser (@actions/workflow-parser 0.3.62) `YamlObjectReader`, walked the way the workflow loader walks it |
| `corpus.py` | the streams (seeded, deterministic) |
| `record.py` | runs every reader over the corpus; `--check` re-runs and compares byte for byte; `--errors` lists each reader's error messages by class |
| `pins.txt` | what `install.sh` installed (also the `# pins:` line of the record) |

## Corpus (seed 1)

| group | streams | what |
|---|---:|---|
| value | 252 | `k: S` for curated plain scalars: booleans in every case variant, nulls, integers in every base, sexagesimal, floats and special floats, `<<` and `=`, symbols, versions |
| key | 251 | `S: v` for the same scalars as keys |
| random | 3,000 | `k: S` for random number-like tokens built to hit the edges of each reader's patterns: signs, underscores, prefixes, exponents, colons, case |
| time | 98 | timestamps in every form the readers know, and invalid ones |
| tagged | 74 | `k: !!tag S` for the standard tags, `!`, custom tags |
| struct | 120 | merge keys (every form), duplicate keys, keys that collide after conversion, anchors and aliases, documents and markers, empty and comment-only streams |
| file | 15 | whole files in the styles the readers meet: Kubernetes, Docker Compose, GitHub Actions, Ansible, Helm values, OpenAPI, CloudFormation-style tags, Home Assistant, pnpm, MkDocs/Jekyll |

3,810 streams; the 6 on which some reader reports a syntax error are left
out (the models start from a well-formed stream; where parsers draw the
line on malformed input is the differential record of `../diff`), so the
record has 3,804, of which 2,632 do not read the same in all 13.

## Canonical form

Every driver writes one line per stream: a JSON array with one value per
document, or `{"error":"<class>"}`.

| value | form |
|---|---|
| null, booleans | `null`, `true`, `false` |
| integer (a language with integer types) | `{"int":"-12"}` (decimal digits, any size) |
| float (a language with separate floats) | `{"float":"400921fb54442d18"}` (IEEE bits, hex), `{"float":"nan"}` |
| JavaScript number | `{"num":"..."}` (same encoding) |
| string | a JSON string (control characters as `\u00XX`) |
| bytes | `{"binary":"68656c6c6f"}` |
| point in time | `{"time":"2001-12-15T02:59:43.1Z"}` (UTC, fraction without trailing zeros) |
| date without time | `{"date":"2001-12-14"}` |
| Ruby symbol | `{"symbol":"name"}` |
| Python tuple | `{"pair":[...]}` |
| sequence | `[...]` |
| mapping | `{"map":["[key,value]", ...]}` with entries sorted by the bytes of their text |

Errors are reduced to a class (`ERROR_CLASSES` in `record.py`) so that the
record does not depend on message wording, and a message that matches no
class stops the run: `duplicate-key`, `aliases-disabled`,
`disallowed-class`, `merge`, `constructor` (a tag with no constructor),
`non-string-key`, `unsupported-key`, `json-unsupported` (NaN or infinity
to JSON), `nondeterministic`, `bad-value` (the reader fails to build the
value), `separator`, `multiple-documents`, `empty-file`, `top-level`.

Driver notes:

- kubectl: `YAMLToJSON` ranges over Go maps, so when two keys become the
  same string (`1` and `1.0`) the result depends on map order. The driver
  converts each piece 256 times and records `nondeterministic` when the
  results differ (16 runs missed it about one time in ten).
- compose: the driver passes a project name, which compose-go puts in the
  model as `name` in place of the file's own; the driver removes it. The
  model is otherwise the loader's output before the schema is applied,
  except that compose-go still rewrites `ports` to its long form (the 3
  reviewed rows of `reader-exceptions.tsv`).
- Actions: an empty stream gives no value at all (`empty-file`).
- SnakeYAML runs with `JAVA_TOOL_OPTIONS` and `_JAVA_OPTIONS` removed.

## Run

```sh
research/yamlguard/readers/install.sh
python3 -I research/yamlguard/readers/record.py --check    # byte-identical record
python3 -I research/yamlguard/readers/record.py --errors   # every message, by class
make verify.yamlguard                                       # the models against the record
```

## Results (2026-12-09)

- The models give the library's canonical result on 49,449 of the 49,452
  (stream, reader) results; the 3 others are compose-go's schema-level
  rewrites, reviewed in `reader-exceptions.tsv`.
- The node-by-node readings `yamlguard readers` reports (each scalar read
  on its own, keys in their loaded form) match on all 47,772 results of the
  one-entry streams.
