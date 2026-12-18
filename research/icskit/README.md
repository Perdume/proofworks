# icskit: fixtures and the icalendar oracle

`crates/icskit` (Rust, no dependencies) is held to Python's
[icalendar](https://pypi.org/project/icalendar/) as an independent reader.
Every file here and in `crates/icskit/tests/data` is synthetic: the exporter
files copy the shape each calendar app writes, with made-up events; no real
calendar was used.

| file | what it does |
|---|---|
| `make_fixtures.py` | writes `crates/icskit/tests/data/export/*.ics` (Google, Apple, Outlook and a school site's export) and `lint/*.ics` (8 broken files: CP949 text, a fold that cuts Hangul, bad dates and rules, broken nesting, not a calendar, events outside a calendar, no events, vCalendar 1.0) byte for byte, standard library only (`make -C crates/icskit fixtures`). The reviewed findings are the `.expected` files next to them. |
| `oracle.py read FILE...` | icalendar's reading of each file, one tab-separated line per event: file name, UID, SUMMARY, LOCATION, DESCRIPTION, DTSTART and its TZID, DTEND and its TZID, DURATION in seconds, the RRULE parts sorted, then each category (text escapes `\\`, tab, CR, LF; dates `2026-03-02`, times `2026-03-02T09:00:00`, `Z` for UTC). `crates/icskit/tests/oracle.rs` prints the same lines from `icskit::read`. |
| `oracle.py write DIR N SEED` | N calendars written by icalendar with random Korean text (3-octet Hangul, NFD jamo, 4-octet emoji, escapes, line breaks, quotes), all-day and timed events in Seoul, UTC and floating time, DTEND or DURATION, categories and RRULEs. |
| `compare.sh [N] [SEED]` | the oracle part of `make verify-full`: (1) icalendar re-reads the committed corpus and must print `tests/data/oracle/python.tsv` byte for byte (the quick gate compares icskit with that file); (2) icalendar and icskit each write N fresh calendars (N = 300 in the gate, a new seed each run) and both readers must read all 2N files the same way. |
| `requirements.txt` | the pin: `icalendar==7.3.3` (the latest release on 2026-12-18), Python 3.13. `compare.sh` refuses to run against another version. |

## Rerunning

```sh
make -C crates/icskit verify-full          # quick gate + compare.sh 300 + deep fuzz
research/icskit/compare.sh 300 4242        # the oracle alone, fixed seed
make -C crates/icskit fixtures             # rewrite the fixture files (then review the .expected diff)
```

`compare.sh` makes a venv in `target/icskit-oracle-venv` on the first run
(network needed once). With no network it says the oracle was skipped and
exits 0, so the quick gate never depends on it.

The committed corpus (`crates/icskit/tests/data/oracle/`) is the 4 exports,
24 calendars icalendar wrote (`py-20261211-*.ics`, `oracle.py write` with
seed 20261211) and 24 icskit wrote (`ik-20261211-*.ics`, the `env_write_dir`
hook of `tests/oracle.rs`): 130 events in 52 files. `python.tsv` is
`oracle.py read` on those files in name order. To regenerate after a pin
change: write the corpus again with both writers, run `oracle.py read` into
`python.tsv`, and check that `cargo test -p icskit --test oracle` passes.

## Where the two readers differ, and how the comparison treats it

* `\:` is not an escape RFC 5545 allows; icalendar reads it as `:`. icskit
  reads it the same way and reports `bad-escape` (low).
* icalendar normalizes RRULE integers (`COUNT=05` is `5`, `BYMONTHDAY=+3` is
  `3`) and keeps `BYDAY` as written; icskit's `rrule_canonical` does the
  same, and both sort the parts.
* Findings are icskit's own: icalendar does not report them, so the oracle
  compares only what is read (events and their values), and the reviewed
  `.expected` files hold the findings.
* The lint fixtures (not a calendar, CP949 bytes, cut Hangul, broken
  nesting, ...) are not in the oracle corpus: they test findings, which
  icalendar does not give.

## Results

* 2026-12-11: the committed corpus read identically (130 events); 600 fresh
  calendars (300 from each writer, `compare.sh 300 4242`) gave 1,659 events
  read identically.
* 2026-12-18 (`make -C crates/icskit verify-full`, then its oracle and deep
  parts once more): the corpus
  identical again; fresh runs with seeds 2318124522 and 2824611100 read
  1,679 and 1,682 events identically; the deep part read 1,000,000 fuzz
  inputs without a panic and 30,000 round-trip calendars (89,727 events)
  back exactly.
