# research/inkmask

Scripts and checks around `crates/inkmask` (R3-10, ink extraction for seals
and signatures). The synthetic scenes themselves live in
`crates/inkmask/tests/common/mod.rs`, so the quick gate needs nothing but
cargo.

| file | what | run by |
|---|---|---|
| `wasmcheck/` | a cdylib that runs `inkmask::extract` built for wasm32-unknown-unknown and hashes the result; `run.mjs` feeds it the 192 determinism cases in Node and compares with the native hashes | `make verify.inkmask` (skipped without node) |
| `pillow_check.py` | the gate's scenes before noise and JPEG, given noise by numpy and a real JPEG round trip by Pillow (libjpeg, quality 50..95, 4:2:0), cut by the CLI, scored against the true masks with the gate's bars | `make -C crates/inkmask verify-full` |
| `stand_in.rs` | the stand-in engine `crates/stampcut` used before inkmask existed (copied from branch `claude/stampcut-app`, commit 4e3fe22), scored on the same scenes by the ignored test `stand_in_comparison` | `make -C crates/inkmask verify-full` (report only) |
| `sample/` | a synthetic photo of a seal over printed text (`seal-photo.jpg`, from the ignored test `sample` with seed 3, saved by Pillow at quality 85) and the before/after picture in the README | by hand |

`wasmcheck` is its own Cargo workspace (an empty `[workspace]` table) so the
root workspace does not pick it up; it builds into `target/inkmask-wasmcheck`.
