# protocanon results

Measured 2026-12-09 on 4 vCPU Intel Xeon 2.3 GHz, rustc 1.97, from the
repository root. Every line can be re-run with the command next to it.

## Quick gate: `make verify.protocanon` (20 s from a clean crate build)

```
bijection: 1000000 random values, decode(encode(v)) == v and encode(v) canonical (68435973 bytes, 7.0 s)
mutation: 1000000 mutated encodings, rule checker == decode/encode fixed point on all (270813 canonical, 477278 invalid, 7.7 s)
exhaustive: all 34278155 byte strings up to 2 bytes (every type) and 3 bytes (pc3.Tiny, pc3.Small): rule checker == decode/encode fixed point (68241 canonical, 9.8 s)
oracle record: 10895 recorded inputs consistent with the 11 parsers (5152 canonical, 2427 non-canonical, 2075 invalid, 1241 ambiguous; 0.0 s)
rules: all 38 rules have a minimal example with the expected verdict
robustness: 1000000 random byte strings, no panic, canonicalize idempotent (17250 canonical, 0.4 s)
descriptor: descriptor.proto and torture sets parse and are canonical FileDescriptorSets; 200000 broken sets, no panic (5733 still parse, 1.1 s)
```

`PROTOCANON_VALUES`, `PROTOCANON_MUTATIONS` and `PROTOCANON_EXHAUSTIVE_LEN`
scale the first three (`PROTOCANON_EXHAUSTIVE_LEN=4` is 8.6 billion inputs).

## Differential: 112,701 inputs, 0 soundness violations

`python3 research/protocanon/diff.py ARGS` after
`research/protocanon/oracles/build.sh` (`--cache` reuses parser outputs for
identical input lists).

| ARGS | inputs | all accept, same value | all reject | split | protocanon canonical / non-canonical / ambiguous / invalid | soundness |
|---|---:|---:|---:|---:|---|---:|
| `--targeted` | 3,701 | 2,111 | 450 | 1,140 | 690 / 1,390 / 1,364 / 257 | 0 |
| `--gen 1 3000 0 --gen 2 6000 2` (recorded) | 9,000 | 5,524 | 2,810 | 666 | 4,462 / 1,037 / 1,683 / 1,818 | 0 |
| `--gen 7 4000 1 --gen 8 8000 3 --gen 9 4000 0` | 16,000 | 9,050 | 5,744 | 1,206 | 7,015 / 1,983 / 3,339 / 3,663 | 0 |
| `--gen 11 20000 0 --gen 12 20000 1 --gen 13 20000 2 --gen 14 20000 4` | 80,000 | 46,563 | 27,347 | 6,090 | 36,039 / 10,288 / 16,330 / 17,343 | 0 |
| `--gen 900 4000 2` (`make fresh` default) | 4,000 | 1,778 | 1,760 | 462 | 983 / 779 / 1,081 / 1,157 | 0 |
| **total** | **112,701** | **65,026** | **38,111** | **9,564** | **49,189 / 15,477 / 23,797 / 24,238** | **0** |

`--gen SEED COUNT ROUNDS`: COUNT random values of every torture type
(`examples/gen.rs`), each canonically encoded and then mutated ROUNDS
times. Rounds 0 are `encode`'s own output: 27,000 inputs, all canonical,
all read as protocanon's value by every parser.

Soundness: `canonical`/`non-canonical` only where every parser accepts and
reads protocanon's declared fields; `invalid` only where every parser
rejects. Splits all get `ambiguous`. Per-rule split counts: FINDINGS.md.

Precision: 14,233 inputs (12.6%) got `ambiguous` although the parsers
agreed on them (FINDINGS.md, "Over-caution").

## Oracle drift: `make -C crates/protocanon record`

Re-runs all eleven parsers over the recorded 12,701 inputs (targeted plus
`--gen 1 3000 0 --gen 2 6000 2`) and compares the public record
(`tests/data/oracle-record.tsv`: the 10,895 the parsers do not split on)
byte for byte: identical on 2026-12-09.

## Throughput: `cargo run --release --example bench`

Median of 5 interleaved rounds, one core.

| input | `check` | `decode` (reference decoder, builds the value) |
|---|---:|---:|
| 100,000 canonical torture messages (6.9 MB, 69 bytes average) | 82.9 MB/s | 48.8 MB/s |
| `descriptor.proto` FileDescriptorSet (14 KB), 200 times | 160.1 MB/s | 137.1 MB/s |

## History of the rule set

The rule classes come from the differential. Each change below was forced
by a soundness violation on a fresh seed, then re-checked on every corpus:

1. Varints longer than 10 bytes were `invalid`; two parsers accept some of
   them, so `varint-too-long` is ambiguous.
2. A 10-byte varint with bits above 63 inside a skipped unknown field was
   not flagged; it is now `varint-overflow` wherever it appears.
3. Field number 0 or wire type 6/7 inside a map entry or a skipped group is
   accepted by some parsers: `nested-bad-tag` (ambiguous), apart from
   `field-zero` / `bad-wire-type` (invalid) everywhere else.
4. Earlier rounds added `overrun` (values running past their enclosing
   payload), `merged-map` and set-based `map-duplicate-key` detection (map
   keys repeated across separated entries and merged messages), and the
   depth limit 99.
