# idnaguard

Zero-dependency, `no_std` internationalized domain names, with the Unicode
18.0.0 tables built in. Converts a domain the way a browser does, the way
IDNA2003 software does (Python's `"idna"` codec, Java's `IDN`), and the way
IDNA2008 software does (libidn2, Python's `idna` package), and tells you when
those answers disagree.

The disagreement is the security problem. `faß.de` is `xn--fa-hia.de` in a
browser and `fass.de` in Python's built-in codec. A server that checks
`"faß.de".encode("idna")` against an allowlist containing `fass.de` lets the
request through, and the browser then talks to a different registrable domain.
`idnaguard check` and `idnaguard scan` find such inputs.

- **Browser-exact.** `whatwg::domain_to_ascii` is the current WHATWG URL
  Standard domain parser (UTS #46 nontransitional with the URL flags, plus the
  Standard's own rules: all-ASCII input passes lowercased, empty results and
  forbidden domain code points fail). It matches all 2,673 testable cases of
  web-platform-tests `url/resources/IdnaTestV2.json`.
- **Conformant.** `uts46::to_ascii` / `to_unicode` implement UTS #46 18.0.0
  with every flag and pass every line of the official `IdnaTestV2.txt`:
  19,182 checks (toUnicode, nontransitional and transitional toASCII), with the
  exact status codes of the file (`[B1, V6]`, `[P4, X4_2]`, ...), not only
  "some error".
- **Three standards, one crate.** `idna2003` (RFC 3490/3491 on Unicode 3.2,
  `AllowUnassigned`, the separators Python splits on) and `idna2008` (RFC
  5891 lookup with the RFC 5892 derived property for Unicode 18.0.0,
  CONTEXTJ/CONTEXTO, the RFC 5893 Bidi rule; with or without UTS #46 mapping).
- **Detector.** `compare::compare(domain)` runs five standards and returns a
  verdict (`Consistent`, `PartlyRejected`, `Rejected`, `Divergent`) plus the
  code points that explain it (deviation characters, code points newer than
  Unicode 3.2, IDNA2003 mappings that create a dot, symbols IDNA2008 rejects).
- **Checked against the implementations people use.** Every code point and
  1.35 million inputs in total against Python's codec and `idna` package,
  1.18 million against the `idna` crate (servo/rust-url). Every difference is
  explained in [`FINDINGS.md`](FINDINGS.md); three are bugs or version skews in
  the other implementations.
- **Small and safe.** No dependencies, `no_std` + `alloc`,
  `forbid(unsafe_code)`, builds for `wasm32-unknown-unknown`. Tables are
  generated from pinned, hash-checked Unicode/RFC files and regenerate byte for
  byte (`make tables-check`).

## Command line

```text
$ idnaguard check faß.de
faß.de  [DIVERGENT]
  uts46-browser       xn--fa-hia.de        browsers, WHATWG URL, Node new URL()
  uts46-transitional  fass.de              legacy UTS #46 transitional clients
  idna2008-mapped     xn--fa-hia.de        libidn2 (curl, wget), Python idna uts46=True
  idna2008-strict     xn--fa-hia.de        Python idna.encode(), registries
  idna2003            fass.de              Python str.encode('idna'), Java IDN, libidn 1.x
  note: U+00DF deviation: browsers keep it, IDNA2003/transitional map it to "ss"

$ idnaguard scan allowlist.txt          # one domain per line; exit 1 if any is DIVERGENT
allowlist.txt:3: faß.de [DIVERGENT]
...
scan: 412 domains, 2 DIVERGENT (2 where a non-browser standard resolves a different domain than the browser), 9 partly rejected

$ idnaguard to-ascii --profile idna2003 faß.de      # browser (default), browser-strict, uts46,
fass.de                                              # strict, transitional, idna2008,
$ idnaguard to-unicode xn--fa-hia.de                 # idna2008-strict, idna2003
faß.de
$ idnaguard conformance IdnaTestV2.txt              # run any version of the Unicode test file
conformance: 6394 cases (2 skipped: lone surrogates), 19182 checks, 0 failures, exact status codes 19182/19182
```

`batch PROFILE` converts stdin line by line (for differential testing),
`stress N` pushes N random inputs through everything, `bench` measures speed.

## Library

```rust
use idnaguard::{compare, uts46, whatwg};

// What the browser will resolve.
assert_eq!(whatwg::domain_to_ascii("Faß.DE", false).unwrap(), "xn--fa-hia.de");

// Plain UTS #46 with explicit flags and the test file's status codes.
let (s, errors) = uts46::to_unicode("xn--0ca24w", &uts46::Config::STRICT);
assert_eq!((s.as_str(), errors.to_string().as_str()), ("à\u{5D0}", "[B5, B6]"));

// Does any standard resolve this input to a different host than the browser?
let r = compare::compare("βόλος.com");
assert!(r.browser_mismatch()); // IDNA2003 maps final sigma: xn--nxasmq6b.com
```

`whatwg::parse_host` does the URL host parser's percent-decoding, domain
parser and ends-in-a-number check, so it can sit in front of an IPv4 parser.

## Scope

- The detector reports disagreements *between IDNA standards*. A name that every
  standard converts the same way (`аpple.com` with a Cyrillic `а`) is
  `Consistent`: whole-script confusables are UTS #39's job, not this crate's.
- Unicode 18.0.0 tables for UTS #46 and IDNA2008; Unicode 3.2.0 for IDNA2003 (as
  RFC 3491 requires). Upgrading Unicode is `make tables` with new pins.
- Speed, one thread on the test machine: browser `domain_to_ascii` 296 ns per
  IDN and 40 ns per ASCII domain; the `idna` crate (ICU4X normalizer) is 257 ns
  and 45 ns on the same inputs. Time grows with the input, also for one label
  far longer than DNS allows: Punycode (both ways), NFC and the IDNA2008
  CONTEXTO rules take O(n log n) or less where the textbook steps are quadratic
  (RFC 3492's sample decoder and encoder), with the same answers.

## Gates

`make verify` (about 15 s): unsafe audit, `no_std` and wasm32 builds, all tests
(IdnaTestV2, WPT, every code point of `IdnaMappingTable.txt` and
`Idna2008.txt`, `NormalizationTest.txt` NFC columns plus every unlisted code
point, RFC 3492 samples, long labels against the RFC's own Punycode steps,
ToASCII/ToUnicode fixed point, a 4,000-input Python oracle sample, detector,
CLI, linear time on one label of 2^18 code points), a 200k-input stress run, a
speed floor.
`make verify-full` adds the 1.35M-input Python differential, a 5M-input
stress run, and regenerates the tables and test data from the pinned sources
and diffs them. `make oracle` builds the `idna`-crate differential.
