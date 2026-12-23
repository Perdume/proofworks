# corsguard oracle

Chromium as the oracle for [crates/corsguard](../../crates/corsguard).

- `oracle/gen.py` writes cases as JSON lines. `python3 -I gen.py OUT` is the
  committed corpus (`crates/corsguard/tests/data/corpus.jsonl`, seed 20261209);
  `python3 -I gen.py OUT SEED COUNT` writes COUNT fresh random cases.
- `oracle/run.mjs CORPUS OUT` serves every case from five local raw-TCP servers
  (ports 47801-47805, `CORSGUARD_PORT_BASE` moves them) and runs it in
  Chromium: page A, cross-origin targets B and C, page D that
  Chromium is told is in the public address space
  (`--ip-address-space-overrides`), and E, the same under the name
  `public.test` (`--host-resolver-rules`) so it is not a secure context.
  A sandboxed page (`Content-Security-Policy: sandbox allow-scripts`) gives the
  opaque `null` origin. The record (`tests/data/chromium.jsonl`) has, per case,
  the requests the servers saw, the received values of the case's headers, the
  `fetch()` result and Chromium's console message (from CDP `Log.entryAdded`).
  FormData boundaries are recorded with the random part as `x`s, so two runs
  produce the same bytes.
- The browser is Chrome for Testing 158.0.8127.88 (`ORACLE_CHROMIUM` in
  `scripts/oracle-pins.env`, which `make oracle-drift.corsguard` downloads and
  checks), named by `ORACLE_CHROMIUM_PATH` and driven by Playwright 1.63.0
  (`oracle/package.json` + `package-lock.json`). Without that variable
  `run.mjs` starts the Chromium that Playwright downloads for itself, which is
  another version. `CORSGUARD_BROWSER=shell` uses Playwright's headless shell
  instead of the full build; the two records differ only in the browser's own
  `Sec-CH-UA` brand values (15 cases that set a `Sec-` header the browser
  replaces), never in a CORS decision.

`make -C crates/corsguard verify-full` and `make oracle-drift.corsguard` run
these; `make -C crates/corsguard record` rewrites the committed pair.

Rules found with this oracle that are not in the Fetch standard are listed in
the crate README ("What Chromium does that the Fetch standard does not"). The
ones that took a source read to pin down:
`third_party/blink/renderer/platform/loader/fetch/resource_loader.cc`
(`WillFollowRedirect`: Authorization and client hints removed on redirect),
`third_party/blink/common/client_hints/client_hints.cc`
(`FindClientHintsToRemove`) and
`services/network/public/cpp/permissions_policy/permissions_policy_features.json5`
(client-hint features default to `self`, `ch-save-data` to all), at tag
158.0.8127.88.
