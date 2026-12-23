# httpcache oracles

Two oracles for [crates/httpcache](../../crates/httpcache).

## http-cache-semantics (`oracle/`)

- `oracle/gen.py` writes scenarios as JSON lines (the crate's scenario format
  plus `id`). `python3 -I gen.py OUT` is the committed corpus
  (`crates/httpcache/tests/data/corpus.jsonl`): the hand-written witnesses of
  `witnesses.json` (one or more per quirk, with the quirk and a note), then
  6,000 random scenarios from seed 1. `python3 -I gen.py OUT SEED COUNT` writes
  COUNT fresh ones. The generator mixes response and request `Cache-Control`
  vocabularies (typos, case, repeats, quoted and empty arguments), date forms
  (IMF-fixdate, RFC 850, asctime, lower case, `UTC`, `+0000`, ISO 8601, junk),
  statuses, clock skews, `Age`, `Vary` with request field variations, methods,
  `Authorization`, `Set-Cookie`, a later request (90 %, some with changed
  headers or method) and, for 35 %, a validation response (304 or full).
- `oracle/run.js CORPUS RECORD` (run with `TZ=UTC`) runs every scenario
  through the library pinned in `package-lock.json`: `storable()`, `maxAge()`,
  `age()`, `stale()`, `timeToLive()`, `evaluateRequest()` and
  `revalidatedPolicy()` with the updated policy's answers. The library's clock
  (`now()`) is the scenario's. The record is
  `crates/httpcache/tests/data/hcs.jsonl`; its first line names the version.

## Chromium (`chromium/`)

- `chromium/cases.py OUT` writes the 59 representative cases
  (`crates/httpcache/tests/data/chromium-cases.jsonl`). Dates are placeholders
  (`{date}`, `{date-1200}`, `{date+600:rfc850}`) filled in when the server
  answers, and by the Rust test with the scenario clock.
- `chromium/run.mjs CASES OUT` serves each case from a raw-TCP server on
  127.0.0.1:47831 (`HTTPCACHE_PORT` moves it) and `fetch()`es it twice in
  Chromium (full build, as for corsguard). Every answer is a full
  response whose body is the request count, so the record (request count,
  second body, `If-None-Match` / `If-Modified-Since` of the second request, and
  for one case a response field as the page saw it) tells reuse,
  stale-while-revalidate, revalidation and forwarding apart. Two runs produce
  the same bytes.
- The browser is Chrome for Testing 158.0.8127.88 (`ORACLE_CHROMIUM` in
  `scripts/oracle-pins.env`, which `make oracle-drift.httpcache` downloads and
  checks), named by `ORACLE_CHROMIUM_PATH` and driven by Playwright 1.63.0
  (`chromium/package.json` + `package-lock.json`). Without that variable
  `run.mjs` starts the Chromium that Playwright downloads for itself, which is
  another version.

`make oracle-drift.httpcache` runs both from a scratch copy and compares the
records byte for byte (part of `make -C crates/httpcache verify-full`);
`make -C crates/httpcache record` rewrites the committed files. What the
oracles showed is in [crates/httpcache/FINDINGS.md](../../crates/httpcache/FINDINGS.md).
