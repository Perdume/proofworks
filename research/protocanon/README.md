# protocanon differential harness

Runs eleven pinned protobuf parsers and `protocanon` over the same inputs
and compares what each one reads. The results are in
`crates/protocanon/RESULTS.md` and `FINDINGS.md`.

```sh
research/protocanon/oracles/build.sh          # once: builds the parsers into oracles/bin (network)
cargo build --release -p protocanon --bins --examples
python3 research/protocanon/diff.py --targeted                     # grammar-based edge cases
python3 research/protocanon/diff.py --gen 900 4000 2               # generated inputs
python3 research/protocanon/diff.py --targeted --show-splits       # every input the parsers split on
python3 research/protocanon/one.py pc3.Small 4a0408011001          # one input, every parser side by side
```

| file | what |
|---|---|
| `schema/pc3.proto`, `pc2.proto`, `pce.proto` | torture schemas: proto3, proto2 (groups, closed enums, defaults, required, extensions), editions 2023 (delimited, expanded, closed, legacy required, unverified strings) |
| `oracles/build.sh` | builds every parser at a pinned version (sha256 for downloads, lockfiles for Go, npm, pip, Cargo); fails if `crates/protocanon/tests/data/torture.pb` is not what protoc 36.2 makes of the schemas |
| `oracles/{go,cpp,java,python,node,prost}/` | one small program per language: read `TYPE HEX` lines, parse, print the neutral dump of `crates/protocanon/src/dump.rs` or `ERR reason` |
| `targeted.py` | 3,701 grammar-based edge cases covering every rule on every field shape |
| `diff.py` | the harness: run, normalize, classify (agree / reject / split), soundness check, records |
| `one.py` | one input through every parser, raw output |

Records: `diff.py ... --record FILE` writes the public record (inputs the
parsers do not split on) that `crates/protocanon/tests/oracle_record.rs`
replays and `make -C crates/protocanon record` re-derives; `--record-all`
writes every input including splits, which is kept out of this repository.

Soundness (exit 1 if violated): protocanon says canonical or non-canonical
only if every parser that supports the type accepts and reads the declared
fields exactly as protocanon does; invalid only if every parser rejects.
