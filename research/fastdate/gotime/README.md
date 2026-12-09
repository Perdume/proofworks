# OP-10: Go's `time` date conversions

The proof is in [`crates/fastdate/PROOF.md`](../../../crates/fastdate/PROOF.md), part III
(sections 12-16); the certificate is
[`crates/fastdate/proofs/gotime.cert`](../../../crates/fastdate/proofs/gotime.cert).

**Result.** From go1.24.0 (where CL 586257 introduced the code) through go1.27.5 (the
newest release on 2026-12-09), `time.Unix(s, ns).In(loc)` followed by `Date`, `Year`,
`Month`, `Day`, `YearDay`, `Weekday`, `ISOWeek` and `Clock`, and `time.Date(...).Unix()`,
are right on every instant from `-292277022400-03-01T00:00:00Z` to
`292277026596-12-04T15:30:07Z` (in UTC: every `int64` Unix second from
`-9223372028741760000` up), and wrong on every instant before. The kernel
`absDays.date` alone is right up to `absDays = 2^62 - 1`.

## Files

| file | what |
|---|---|
| `extract.py` | cuts the date code out of the pinned `src/time/time.go` (go1.24.7, go1.27.5) and reads its 18 constants; `--check` compares with `upstream/`, `--goroot DIR` checks an installed Go |
| `upstream/` | the excerpts (BSD-3-Clause, Go's `LICENSE`), `constants.txt`, `SHA256SUMS` |
| `check_gotime.py` | the independent checker: its own transcription (constants from `constants.txt`) and calendar; re-derives every field of the certificate |
| `harness/` | Go program: runs the real `time` package on boundary or generated cases |
| `run_go.sh` | builds the harness with each toolchain and compares it with `fastdate gotime-model` |
| `tamper.sh` | both checkers must reject edited certificates |

## Commands and results (2026-12-09, 4 vCPU Xeon 2.3 GHz)

```text
$ fastdate check-gotime proofs/gotime.cert
check-gotime: 1899288 evaluations over 146097 residues (K1 absDays->date, K2 dateToAbsDays, T1 Unix->Date, T2 Date->Unix): 0 mismatches, certificate matches, 0.13 s: PROVED

$ python3 research/fastdate/gotime/check_gotime.py crates/fastdate/proofs/gotime.cert
check_gotime: 52 fields re-derived from upstream/constants.txt and a walked calendar, digest a0cf329ce27449f7...: PROVED   (5.3 s)

$ research/fastdate/gotime/run_go.sh local go1.27.5
gotime-model lines: 462 cases, 462 with a calendar answer: inside the proved range 321 right / 0 wrong, outside 0 right / 141 wrong
gotime-model random: 10000000 cases, 9297376 with a calendar answer: inside the proved range 5963503 right / 0 wrong, outside 0 right / 3333873 wrong
gotime-go: model, 10000000 random cases: cases 10000000 seed 1 sha256 bb860ecf3d64f4b6300203b6059ad9922d370a24d1017c02845d1caec8148bca
gotime-go: go1.24.7: 462 boundary cases identical to the model, 10000000 random cases same sha256
gotime-go: go1.27.5: 462 boundary cases identical to the model, 10000000 random cases same sha256

$ fastdate gotime-exhaustive 0 4294967295
gotime-exhaustive: absDays 0..=4294967295: 4294967296 days of date/yearYday/weekday against a stepped calendar, 0 mismatches, 19.8 s on 4 threads
$ fastdate gotime-exhaustive 213499687367306 213503982334601
gotime-exhaustive: absDays 213499687367306..=213503982334601: 4294967296 days of date/yearYday/weekday against a stepped calendar, 0 mismatches, 20.5 s on 4 threads

$ fastdate gotime-mutants | tail -1      (table: crates/fastdate/proofs/gotime-mutants.txt)
gotime-mutants: 29 of 36 mutants give a counterexample, 1.9 s
```

`make -C crates/fastdate gotime` (part of `make verify`) takes about 11 s;
`gotime-full` with `GOTIME_TOOLCHAINS="local go1.27.5"` about 85 s.

## What is not covered

* The Go compiler's code for `d / 146097` (a multiply-high): exercised on 10,000,462
  cases by the harness, not proved.
* Zones with transitions (`time.LoadLocation`): they only change which offset is
  added; the T1 condition is stated for the local second `s + offset`. The harness
  uses fixed zones.
* `AddDate`, `Format` and `Parse` call these functions but add their own arithmetic.
* What Go does outside the range is described only as "wrong" here; the detailed
  behaviour is in a private note, not in this repository, and nothing has been
  reported upstream.
