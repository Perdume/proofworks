# robotsguard

robots.txt answered the way real crawlers answer it: Google's parser and matcher
([google/robotstxt](https://github.com/google/robotstxt), the RFC 9309 reference) ported byte
for byte, CPython's `urllib.robotparser` in the five behaviours it has shipped since 3.12, and
a lint for the lines these readers treat differently.

RFC 9309 says how a robots.txt file should be read, but the readers that matter do not agree.
Googlebot uses the longest matching rule, lets Allow win ties, and accepts typos (`Dissallow`),
missing colons and keys that only start with `disallow`. Python's `urllib.robotparser`, which
many crawlers and SEO tools build on, used the first matching rule with no `*` or `$` until
3.13.14, and since then ranks wildcard rules by how much of the URL they matched rather than by
pattern length. The same file can therefore block a URL for Googlebot and allow it for a Python
crawler, or the other way round. A UTF-8 byte order mark, a blank line inside a group, a
`User-agent: bot` line or a `Crawl-delay: ²` changes the answer for one reader and not another.
[FINDINGS.md](FINDINGS.md) has the reproducers, all run against the real parsers.

- **check** a URL against a robots.txt file under every reader at once: allowed or disallowed,
  the line that decided, and whether the readers disagree.
- **lint** a file for the lines the readers read differently, or that do not do what they look
  like they do (27 checks, each with an example that the models confirm).
- **library**: `google::parse` / `google::check_lines` are Google's algorithm with the decided
  line, priority and pattern exposed; `python::parse` / `python::check_parsed` give the answer a
  given CPython release gives, including when its `read()` would raise.

The library is `no_std` + `alloc`, has zero dependencies, `#![forbid(unsafe_code)]`, and builds
for `wasm32-unknown-unknown`.

## Use

```
robotsguard check robots.txt /private/a.html          # every reader, exit 1 if any disallows
robotsguard check -a Bingbot -d google,python robots.txt https://example.com/x /y
robotsguard check --json robots.txt - < urls.txt       # one JSON object per URL
robotsguard lint robots.txt                            # exit 1 on warnings
robotsguard dialects
```

```
$ printf 'User-agent: *\nDisallow: /private/\nAllow: /*.html\n' > robots.txt
$ robotsguard check robots.txt /private/a.html
/private/a.html  (user-agent: Googlebot)
  google         disallowed  line 2  Disallow: /private/
  python3.12     disallowed  line 2  Disallow: /private/
  python3.13.8   disallowed  line 2  Disallow: /private/
  python3.14.1   disallowed  line 2  Disallow: /private/
  python3.13.15  allowed     line 3  Allow: /*.html
  python3.14.5   allowed     line 3  Allow: /*.html
  readers disagree

$ robotsguard lint robots.txt
robots.txt:3: note [wildcard-old-python] Python before 3.13.14 has no wildcards: it compares `*` and `$` in `/*.html` literally, so the rule only matches URLs that contain them.
robots.txt:3: note [wildcard-ranking] Google ranks rules by pattern length; Python 3.13.14+ ranks `/*.html` by how much of the URL it matched. Next to a Disallow rule they can decide differently: check the URLs you care about with `robotsguard check`.
robots.txt: 0 warning(s), 2 note(s)
```

Exit status: `check` 0 when every URL is allowed under every chosen dialect, 1 when one is
disallowed or a reader fails; `lint` 0 without warnings, 1 with; 2 for usage errors.

Library:

```rust
use robotsguard::{check_all, google, python, Options};

// every reader at once
for a in check_all(robots, "Googlebot", "https://example.com/private/a.html", &Options::default()) {
    println!("{} {:?} {:?}", a.dialect.name(), a.allowed, a.rule.map(|r| r.line));
}

// parse once, ask many times
let lines = google::parse(robots);
let v = google::check_lines(&lines, &[b"Googlebot"], b"/private/a.html");
let p = python::parse(robots, python::Version::Py31315);
let w = python::check_parsed(&p, "Googlebot", "/private/a.html");
let findings = robotsguard::lint::lint(robots);
```

## Dialects

| dialect | covers | rule choice |
|---|---|---|
| `google` | google/robotstxt@22b355f (what Googlebot runs), plus Googlebot's 500 KiB read limit (`--no-size-limit` turns it off; the library itself has none) | longest pattern, Allow wins ties, `*` and `$` |
| `python3.12` | CPython 3.12.x, 3.13.0–3.13.7, 3.14.0 | first matching rule, no wildcards, strict UTF-8 |
| `python3.13.8` | CPython 3.13.8–3.13.13 | first matching rule, no wildcards, path normalization |
| `python3.14.1` | CPython 3.14.1–3.14.4 | as 3.13.8, keeping an empty `?` or `#` |
| `python3.13.15` | CPython 3.13.14 and later 3.13 | RFC 9309 groups, wildcard rules ranked by matched URL length, Allow wins ties |
| `python3.14.5` | CPython 3.14.5 and later | as 3.13.15, but `Crawl-delay: ²` still makes `read()` raise |

## What is guaranteed, and how it is checked

| claim | how | size |
|---|---|---|
| `google` is google/robotstxt | the C++ library at the pinned commit, built with cmake, is run on every file and query; the Rust port must reproduce every parse event (line number, key, typo and missing-colon flags, escaped value) and every verdict (allowed, matching line, whether a specific agent was seen) | 4,101 files, 27,576 queries in `make verify`; about 220,000 more queries on two other seeds in `make verify-full` |
| each `python*` dialect is its CPython release | `urllib.robotparser` of CPython 3.12.13, 3.13.13, 3.13.18, 3.14.4 and 3.14.6 is run on the same corpus; the models must reproduce whether `read()` raises (and which exception), the sitemaps, every `can_fetch`, `crawl_delay` and `request_rate` | same corpus; 6,343 of the queries are ones where the readers disagree |
| the corpus is what the oracles say today | `make verify-full` rebuilds the oracles at their pins, regenerates the corpus and requires `tests/data/oracle.txt` byte for byte; `scripts/oracle-drift.sh robotsguard` does the same from a clean checkout | |
| each lint message says what the readers do | every lint id has at least one example; the test runs the models on it and checks the disagreement the message describes, and for several ids that the suggested fix makes the readers agree | 27 ids |

The corpus is the RFC 9309 §5 examples, Google's documented URL-matching examples, hand-written
edge cases (BOMs, CR-only line ends, NUL bytes, Unicode line breaks and case folding, 16,663-byte
lines, `%`-escapes, IPv6 and malformed URLs, huge `Crawl-delay` values) and generated files, a
third of them deliberately noisy.

## Limits

- The Python dialects use Unicode tables taken from CPython 3.13 (Unicode 15.1). Code points
  whose properties differ in 3.12 (Unicode 15.0) or 3.14 (Unicode 16.0) are not claimed for
  those releases; the corpus does not exercise them.
- `python3.12` is checked on 3.12.13 and stands for 3.13.0–3.13.7 and 3.14.0, whose
  `robotparser` is the same code. `python3.13.15` is checked on 3.13.18; 3.13.14 differs from
  it only in that `Crawl-delay` with non-ASCII digits still raises there.
- `google` is the open-source library. Googlebot adds behaviour outside it (fetching,
  redirects, HTTP status handling, caching) that robotsguard does not model; the 500 KiB limit
  is the one documented rule it applies, as an option. Pass URLs percent-encoded, as Googlebot
  does: the library compares the URL's bytes without escaping them.
- Rust already has ports of Google's matcher (`robotstxt`) and independent parsers
  (`texting_robots`, `robotxt`). What robotsguard adds is checking against the current Google
  commit on every gate run, the CPython models, and the comparison between readers.

## Gate

`make verify` (about 20 s): hygiene, wasm32 build, and the tests above.
`make verify-full`: build google/robotstxt and the pinned CPythons, regenerate and compare the
committed record, then run two deep corpora through the real parsers and the models. Oracle
sources and scripts are in [research/robotsguard/](../../research/robotsguard/).
