# OP-10, Java part: `java.time.LocalDate` epoch-day conversions

The proof is in [`crates/fastdate/PROOF.md`](../../../crates/fastdate/PROOF.md), part IV
(sections 17-21); the certificate is
[`crates/fastdate/proofs/javatime.cert`](../../../crates/fastdate/proofs/javatime.cert).

**Result.** In JDK 21.0.13, 25.0.5 and 27.0.1 (the newest 21 and 25 LTS updates and
the newest feature release on 2026-12-09), `LocalDate.ofEpochDay(e)` gives the
proleptic Gregorian date of `e` for every epoch day it accepts
(`-365243219162 ..= 365241780471`, which is exactly `LocalDate.MIN ..= LocalDate.MAX`)
and throws for every other `long`; `LocalDate.of(y, m, d).toEpochDay()` gives the
calendar's epoch day for every valid date in that range and `LocalDate.of` throws for
every invalid one. `IsoChronology.isLeapYear` is the Gregorian rule for every `long`,
in its JDK 21 form and in the bit-mask form of JDK 25 and later. No wrong value exists
anywhere: unlike Go's code (part III), the range check comes before the arithmetic.

## Files

| file | what |
|---|---|
| `extract.py` | cuts the members the conversions use out of the pinned `LocalDate.java`, `ChronoField.java`, `IsoChronology.java` and `Year.java` of each release (SHA-256 checked), reads the 19 constants with one regular expression each and records each release's leap test; `--check` compares with `upstream/` |
| `upstream/` | the excerpts (GPL-2.0 with the Classpath Exception, OpenJDK's `LICENSE`), `constants.txt`, `SHA256SUMS` |
| `check_javatime.py` | the independent checker: its own transcription (Java's truncating division, constants from `constants.txt`) and calendar; re-derives every field of the certificate |
| `Harness.java` | runs the installed JDK's `java.time` on boundary or generated cases |
| `run_java.sh` | compiles the harness and compares it with `fastdate javatime-model` |
| `tamper.sh` | both checkers must reject edited certificates |

## Commands and results (2026-12-09, 4 vCPU Xeon 2.3 GHz)

```text
$ fastdate check-javatime proofs/javatime.cert
check-javatime: 2485261 evaluations (ofEpochDay on 146097 residues, toEpochDay on 146097 dates x 2 signs x 2 leap tests): 0 mismatches, certificate matches, 0.06 s: PROVED

$ python3 research/fastdate/javatime/check_javatime.py crates/fastdate/proofs/javatime.cert
check_javatime: 40 fields re-derived from upstream/constants.txt and a walked calendar, digest c6d541e71df5e0cf...: PROVED   (4.9 s)

$ research/fastdate/javatime/run_java.sh
javatime-java: model (--jdk21), 10000000 random cases: cases 10000000 seed 1 sha256 8d8bd71e2995fbd5488447c33212917c9fca1c34dd45f87f4b341ce4a729c210
javatime-java: JDK 21.0.13.1+2-1-24.04.1-Ubuntu: 95 boundary cases identical to the model, 10000000 random cases same sha256 (both leap tests)

$ fastdate javatime-exhaustive -365243219162 -360948251867
javatime-exhaustive: epochDay -365243219162..=-360948251867: 4294967296 days of ofEpochDay and toEpochDay (both leap tests) against a stepped calendar, 0 mismatches, 24.4 s on 4 threads
$ fastdate javatime-exhaustive -2147483648 2147483647
javatime-exhaustive: epochDay -2147483648..=2147483647: 4294967296 days of ofEpochDay and toEpochDay (both leap tests) against a stepped calendar, 0 mismatches, 24.6 s on 4 threads
$ fastdate javatime-exhaustive 360946813176 365241780471
javatime-exhaustive: epochDay 360946813176..=365241780471: 4294967296 days of ofEpochDay and toEpochDay (both leap tests) against a stepped calendar, 0 mismatches, 19.1 s on 4 threads

$ fastdate javatime-mutants 2>&1 | tail -1      (table: crates/fastdate/proofs/javatime-mutants.txt)
javatime-mutants: 28 of 34 mutants give a counterexample, 0.5 s
```

Of the 10,000,000 generated cases, 3,333,117 call `ofEpochDay` (2,219,726 accepted,
1,113,391 out of range), 3,332,801 call `LocalDate.of(...).toEpochDay()` (2,884,441
valid dates, 448,360 rejected) and 3,334,082 call `isLeapYear` on uniform `long`s.

`make -C crates/fastdate javatime` (part of `make verify`) takes about 9 s;
`javatime-full` (part of `verify-full`) about 95 s.

## What is not covered

* JDK 25 and 27 were not run here: the container has only JDK 21. Their epoch-day
  code is byte-identical to JDK 21's in the pinned excerpts; their leap test differs,
  and the transcription runs both tests on every case (the model's outputs under the
  two tests have the same SHA-256 on the 10,000,000 cases, and the certificate proves
  the tests equal on every `long`).
* The JIT: the harness exercises the compiled code on 10,000,095 cases; the JVM's
  integer division is specified exactly by the Java Language Specification.
* Methods built on these two (`plusDays`, `LocalDateTime.ofEpochSecond`,
  `LocalDate.ofInstant`, ...) add their own arithmetic, which is not part of the proof.
