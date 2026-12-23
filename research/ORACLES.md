# Oracle drift

46 crates claim "0 mismatches against the reference implementation". Each such
claim rests on a corpus that a reference implementation (the *oracle*) produced
and that the crate's tests compare against. `make oracle-drift.<crate>` (also
the last step of `make verify-full.<crate>`) re-runs that oracle and checks
the committed corpus is exactly what it produces today.

```
make oracle-drift.base32      # one crate
make oracle-drift             # all of them
scripts/oracle-drift.sh --list
```

How a check runs (`scripts/oracle-drift.sh`):

1. The generator inputs under `research/` are copied into a scratch directory
   that mirrors the repository layout. Tracked files are never written.
2. The files the oracle must produce are deleted from the scratch copy, so a
   generator that silently skips one is caught.
3. The pinned oracle runs there: CPython / Go / Node stdlib, an npm, Go or PyPI
   package at a locked version, or an official test suite fetched at a pinned
   commit (the fetched files must equal the vendored copies byte for byte).
4. Every produced file is compared with the committed one.

| Exit | Last line | Meaning |
|---|---|---|
| 0 | `VERIFIED` | every re-derived file is byte-identical |
| 1 | `DRIFT` | a file differs or is missing, or the oracle run failed; a diff is printed |
| 2 | `UNVERIFIED` | the oracle could not run here (tool missing, interpreter not on the pinned line, no network); nothing was compared |

`UNVERIFIED` is a failure on purpose: a gate that cannot run its oracle has not
verified anything. Options: `ORACLE_DRIFT_ANY_VERSION=1` runs on a non-pinned
interpreter (reported `VERIFIED-UNPINNED`), `ORACLE_DRIFT_UPSTREAM=1` fetches
official suites from the default branch instead of the pinned commit,
`ORACLE_DRIFT_KEEP=1` keeps the scratch directory.

## Pins

- Interpreters: `scripts/oracle-pins.env` (CPython 3.13, Go 1.24, Node 22, JDK 21 for
  datefmt, pathguard and yamlguard, Ruby 3.3 for datefmt and yamlguard, and for datefmt PHP 8.3
  and the .NET 8.0 SDK, as major.minor lines; pathguard's
  `std::path` probes run on whatever `rustc` is installed and record its version; imgref's module oracles need Go 1.25, so that probe runs
  on the exact go1.25.0 toolchain the go command downloads).
- Chromium (corsguard, cspguard, httpcache): the Chrome for Testing build
  `ORACLE_CHROMIUM` in `scripts/oracle-pins.env`, downloaded and checked by sha256.
  Playwright, pinned by `package-lock.json`, only drives it: the browser it would
  download for itself is another version.
- C library probes: compiled with `-std=gnu17` (`ORACLE_CSTD`). The first CI run
  found why this matters: gcc 15 defaults to C23, and glibc >= 2.38 then maps
  `strtol` to the C23 version, whose base-0 parse also accepts a `0b` prefix
  (`"0b101"` -> 5 instead of 0). `"0b101"` is divergent under both, but the
  recorded output is the C17 one.
- npm packages: `package.json` + `package-lock.json` next to each probe, installed
  with `npm ci --ignore-scripts`.
- Go modules: `go.mod` + `go.sum` next to each probe (`GOFLAGS=-mod=readonly`,
  `GOTOOLCHAIN=local`).
- PyPI packages: `requirements.txt` with `==` pins, installed into a cached venv.
- Official suites: `SUITE_*` commits in `scripts/oracle-pins.env`.

CI: `.github/workflows/oracle-drift.yml` runs every check each Monday (and on
changes to the script, pins or workflow), one job per crate. It installs the
newest patch of each pinned line, so a stdlib change in a patch release shows
up as drift. A second, non-blocking job re-runs the six suite-based checks
against upstream HEAD to show when an official suite has moved past its pin.

## Crates

| Crate | Oracle (pinned) | Re-derived and compared |
|---|---|---|
| base32 | CPython `base64` | `crates/base32/tests/corpus.rs` |
| base85 | CPython `base64.a85/b85`; Go `encoding/ascii85` cross-check | `crates/base85/tests/corpus.rs` |
| cbor | RFC 8949 vectors, cbor/test-vectors@aba89b6 | `suite/appendix_a.json`, `tests/corpus.rs` |
| checksum | Go `hash/*` + CPython `zlib` | `tests/corpus.rs` |
| codeowners | Go hmarr/codeowners v1.2.1 + npm codeowners-utils 1.0.2 | `tests/corpus.rs` |
| datefmt | JDK 21 `java.time` + `SimpleDateFormat`, ICU4J 78.3 (Maven Central, sha256-checked), npm date-fns 4.4.0, glibc `strftime` (gcc, C locale), CPython 3.13 / Ruby 3.3 / PHP 8.3 `strftime`; TZif footers of the system tz database | 16 `tests/data/{,sweep-}<dialect>.tsv`, `tests/data/zonenames.tsv`, `src/zonenames.rs` |
| ecfg | PyPI editorconfig 0.17.1 + editorconfig-core-test@895b3a6 | `tests/corpus.rs` |
| floatparse | Go `ParseFloat`, Python `float`, Node `Number`/`parseFloat`, C17 `strtod` | `o_{go,py,node,c}.txt`, `tests/oracle.rs` |
| fnv | Go `hash/fnv` | `tests/corpus.rs` |
| ghaflow | github.com workflow runs (recorded once; re-run by hand, research/ghaflow/README.md) | `research/ghaflow/oracle/{cases.json,workflows/*.yml,observed.json}` re-derived from `cases.py` and the stored API answers in `raw/` |
| globdiff | npm minimatch 9.0.9/10.2.6/11.0.12, picomatch 4.0.7/4.0.3/2.3.2 (Node 22); bash 5.3 + patches 001-020 and git 2.56.1 built from release tarballs; PyPI editorconfig 0.17.1; CPython 3.13 (repo pin) + 3.11.15/3.12.13 recorded and 3.14.6/3.15.0b4 compared (uv, `research/globdiff/pins.env`); Go 1.27.5 toolchain with moby/patternmatcher 0.6.1 + fsutil (`research/globdiff/go/go.mod`, BuildKit v0.35.1 pins); github.com workflow runs and CODEOWNERS syntax check (recorded once; re-run by hand, research/globdiff/github/README.md) and a Go 1.24 `regexp` model that must agree with every recorded run | `tests/corpus/{random,suites,findings}.txt`; `tests/corpus/{github,codeowners}.txt` re-derived from the stored API answers in `research/globdiff/github/raw/`, `tests/corpus/github-model.txt` from the model |
| hexguard | Go `encoding/hex`, Python `bytes.fromhex`, Node `Buffer` | `o_{go,py,node}.txt`, `tests/oracle.rs` |
| httpdate | Go `net/http` | `tests/corpus.rs` |
| imgref | Go distribution/reference v0.6.0, containerd v1.7.36, go-containerregistry v0.22.1 | `golden.tsv`, `tests/golden.rs` |
| ipcanon | CPython `ipaddress` | `tests/corpus.rs`, `tests/prefix_corpus.rs` |
| jcs | RFC 8785 vectors, cyberphone/json-canonicalization@32a4819; Node number formatting | 12 suite files, `numbers.tsv`, `tests/corpus.rs` |
| jsonguard | Go `encoding/json`, Python `json`, Node `JSON.parse`; for documents as bytes also Go's `json.Decoder`, Python `json.loads` of bytes, Node `TextDecoder`, `Response.json()` and `require()` | `cases.json`, `o_{go,py,node}.json`, `tests/oracle.rs`; nesting: `n_{go,py,node}.tsv`, `tests/data/nesting-record.tsv`; bytes: `bytes/cases.json`, `bytes/b_{go,py,node}.tsv`, `tests/data/bytes-record.tsv` |
| jsonpatch | RFC 6902 suite, json-patch/json-patch-tests@2a928f9; npm json-merge-patch 1.0.2 | 2 suite files, `out.json`, `tests/corpus.rs`, `tests/merge_corpus.rs` |
| lockdiff | npm 12.2.3 (`@npmcli/arborist` loadVirtual, bundled node-semver 7.8.6) | 25 `tests/data/oracle/*/*.tsv`, 13 `tests/data/signals/*`, `changes.tsv`, `semver.tsv` |
| maildate | CPython `email.utils`; Go `net/mail` cross-check | `tests/corpus.rs` |
| mimeword | CPython `email.header` | `tests/corpus.rs` |
| numguard | Go `Atoi`/`ParseInt`, Python `int`, Node `parseInt`/`Number`, C17 `strtol` | `o_{go,py,node,c}.txt`, `tests/oracle.rs` |
| pathguard | CPython `posixpath`/`ntpath`/`pathlib`, Node `path.posix`/`path.win32`, Go `path/filepath` (Windows code extracted from GOROOT), JDK `java.nio.file`/`URLDecoder`, Rust `std::path`; the same five run the escape checks | `cases.txt`, `winpath.go`, 5 API tables, 5 idiom replay tables |
| pctguard | Go `QueryUnescape`/`PathUnescape`, Python `unquote`, Node `decodeURIComponent` | `o_{go,py,node}.txt`, `tests/oracle.rs` |
| punycode | CPython `punycode` codec | `tests/corpus.rs` |
| purl | Go packageurl-go v0.1.7 | `tests/corpus.rs` |
| qprint | CPython `binascii` | `tests/corpus.rs` |
| qsguard | Go `ParseQuery`, Python `parse_qs`, Node `querystring` | `cases.json`, `o_{go,py,node}.json`, `tests/oracle.rs` |
| robotsguard | google/robotstxt@22b355f (abseil 20260107.1) + CPython `urllib.robotparser` 3.12.13, 3.13 pin, 3.13.13, 3.14.4, 3.14.6 | `tests/data/oracle.txt`, `src/pytables.rs` |
| semverreq | npm semver 7.8.6 | `tests/corpus.rs`, `tests/data/desugar.tsv` |
| sfield | RFC 8941 suite, httpwg/structured-field-tests@d263143 | 11 suite files, `tests/corpus.rs` |
| shlex | CPython `shlex` | `tests/corpus.rs` |
| spdx | npm spdx-expression-parse 5.0.0, spdx-satisfies 6.0.1 (spdx-license-ids 3.0.24) | `tests/corpus.rs`, `tests/satisfies_corpus.rs`, `src/data.rs`, `src/ranges.rs` |
| uriref | Go `net/url` (go1.24.13), CPython 3.13 `urljoin` | `tests/corpus.rs`, `tests/join_corpus.rs` |
| uritemplate | RFC 6570 suite, uri-templates/uritemplate-test@4171dac | 4 suite files, `tests/corpus.rs` |
| uucode | CPython `binascii` | `tests/corpus.rs` |
| verdiff | npm semver 7.8.6, PyPI packaging 26.3, Go golang.org/x/mod v0.33.0 | `tests/corpus.rs`, `tests/data/spec-{sets,contains,filter}.tsv`, `tests/data/pep440-order.tsv`, `tests/data/pep508-{reqs,markers,envs}.tsv` (PEP 508 requirements and markers; `requires_dist.txt` is a committed PyPI snapshot, not re-fetched) |
| wheeltags | PyPI packaging 26.3 + pip 26.3 (`packaging.tags`, `pip install --dry-run` on built wheels), CPython 3.13 `str` tables | 7 `tests/data/*.tsv`, `src/unicode.rs` |

The seven crates whose tests used hand-transcribed tables (floatparse,
hexguard, imgref, jsonguard, numguard, pctguard, qsguard) now have a generated
`tests/oracle.rs` (imgref: `tests/golden.rs`) derived from the recorded parser
outputs, and a test that requires the hand-written cases to equal it: same
inputs in the same order, and "has hazards" exactly when the reference parsers
disagree. jsonguard had dropped one recorded document (`bom_prefix`, rejected
by all three parsers); it is back in the test.

Checked on 2026-12-09 (CPython 3.13.18, Go 1.24.7, Node 22.23.5, gcc 13 /
glibc 2.39): all 31 `VERIFIED`; changing one byte in any of the 91 compared
files makes its check exit 1 with the diff.

datefmt was added on 2026-12-09 and checked the same day (JDK 21.0.13,
ICU4J 78.3, date-fns 4.4.0, glibc 2.39, CPython 3.13.18, Ruby 3.3.6, PHP 8.3.6,
tzdata 2026e): `VERIFIED`, 18 files, about 8 s with a warm ICU4J download.

pathguard joined on 2026-12-09 (JDK 21.0.13.1, rustc 1.97.0 added to the
above): `VERIFIED`, 12 files.
