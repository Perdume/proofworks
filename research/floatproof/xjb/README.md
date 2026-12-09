# xjb harness

Links the real xjb C++ into one binary, in 14 builds, and compares every build
with floatproof's certified model (`crates/floatproof/src/xjb.rs`, certificate
in `crates/floatproof/proofs/xjb_*.cert`, method in PROOF.md section 7) and
with outside oracles (Python `repr`, ECMAScript via `crates/jcs` and Node).
No crates.io dependencies: `build.rs` calls `g++` (or `$CXX`) and `ar`.

## Pinned sources (`vendor/`)

| directory | source | files |
|---|---|---|
| `xjb-455270a/` | github.com/xjb714/xjb commit `455270ae07ebef7e260ea20bc3b626e207bc95c2` (2026-11-19), Apache-2.0 | `src/ftoa.cpp`, `ftoa.h`, `ftoa_json.cpp`, `ftoa_modify.cpp`, `LICENSE` |
| `ssrjson-37f1da7/` | github.com/Antares0982/ssrJSON commit `37f1da71906a449b8b3d392585b0aa9bd8a5c14b` (2026-12-08, version 0.0.26), MIT; the file keeps xjb's Apache-2.0 header | `src/xjb/xjb.cpp`, `LICENSE` |

sha256 (`sha256sum vendor/*/*.cpp vendor/*/*.h`):

```text
87b6fe09bc452333c6aad6287876b68b0a697e96623dd16541201599b2e9b021  xjb-455270a/ftoa.cpp
58d14193c9ca55e033dfcbe49b4a9340289b647a157bf55d6da65f7e304fc69d  xjb-455270a/ftoa.h
46aae16da3ab9a46dc8ef6954241f8edc88f54d9b75f8fbee090885ef66536a5  xjb-455270a/ftoa_json.cpp
3b6d95efbafc19a14979163872500b6697aec6a509dec4ee7e3ee1198335ae84  xjb-455270a/ftoa_modify.cpp
16f26cf1e4ecc6b3052d0d3153401a80f5e7071a6b75b46d3f94801423da5922  ssrjson-37f1da7/xjb.cpp
```

ssrJSON's copy differs from `ftoa.cpp` only in the NaN/infinity strings
(`NaN`, `Infinity`, as Python's `json` writes them), a `static_assert`, and
its exported names; the decision code is the same text.

Who uses xjb (checked 2026-12-09): ssrJSON (Python JSON library) ships the
file above and builds it with `XJB_USE_SIMD=0` plus a SIMD build.
jsoniter-scala (`JsonWriter.scala` at commit `dda4a67`, 2026-12-07) credits
xjb but carries its own Scala port with different constants (offset 6,
`e10 = (e2 * 315653 - 131237) >> 20` for powers of two, a floating-point fast
path for short decimals); that port is not covered here and was not run (no
Scala toolchain in this container).

## Where SIMD is used

The decimal is chosen by scalar code: in `xjb64` (`ftoa.cpp` lines 1268-1313)
the table lookup, the 128x64 product, `up`, `down`, `one` and the
power-of-two branch; in `xjb32` (lines 1446-1476) the same for floats. SIMD
(SSE2, SSSE3, SSE4.1, AVX-512 IFMA/VBMI, NEON) appears only after that
(`to_ascii16` at line 1344, `to_ascii8` at line 1480, helpers at lines
704-996): they turn
`m_up` into ASCII digits and count its trailing zeros, which sets how many
digits are printed when `up` or `down` holds. So SIMD affects the string, not
which decimal is printed, and the certificate covers the decision for every
build; the harness covers the strings.

| macro (from the compiler flags) | builds |
|---|---|
| `XJB_USE_SSE2=1`, memmove path | `ftoa_sse2`, `modify_sse2`, `json_sse2` |
| `XJB_USE_SSSE3=1`, `XJB_NO_MEMMOVE=1` | `ftoa_ssse3`, `ftoa_pic` (`-fPIC`: Zen4 load mitigation), `modify_ssse3`, `ssr_ssse3` |
| `XJB_USE_SSE4_1=1` | `ftoa_sse41` |
| `XJB_USE_AVX512IFMA_VBMI=1` | `ftoa_avx512` (skipped on CPUs without IFMA/VBMI) |
| `XJB_USE_SIMD=0` | `ftoa_scalar`, `ssr_scalar` |
| `XJB_IS_AARCH64=1`, no NEON | `ftoa_arm`, `json_arm` |
| assertions on (`xjb_check_buf` bounds checks) | `ftoa_debug` |

`ftoa_arm` and `json_arm` compile xjb's aarch64 branches on x86-64: the shim
defines `__aarch64__` after the system headers, so xjb takes its aarch64
`k` formula (high half of a 128-bit product) and its aarch64 f32 digit
formula; NEON stays off because `__ARM_NEON` is not defined. The NEON digit
writer itself is not run (no aarch64 machine here).

## Commands

```text
cargo build --release --locked
target/release/floatproof-xjb-harness builds              # list builds
target/release/floatproof-xjb-harness cert ../../../crates/floatproof/proofs
target/release/floatproof-xjb-harness random 1000000
target/release/floatproof-xjb-harness corpus ../../../crates/floatproof/corpus
target/release/floatproof-xjb-harness pyrepr 1000000      # ftoa/ssrJSON builds vs Python repr()
target/release/floatproof-xjb-harness ecma 1000000        # ftoa_json builds vs ECMAScript
target/release/floatproof-xjb-harness f32 [BUILD...]      # all 2^32 f32 patterns
```

`make -C crates/floatproof verify-full` runs all of them (the f32 sweep on
five builds: `ftoa_sse2 ftoa_avx512 ftoa_arm json_sse2 ssr_ssse3`), and
prints `UNVERIFIED` instead if no C++ compiler is found.

Each call writes into a 64-byte buffer filled with a sentinel. For builds
that come with `ftoa.h` (ftoa.cpp, ftoa_modify.cpp, ssrJSON) the harness also
fails if anything past the size `ftoa.h` asks for (34 bytes for f64, 21 for
f32) was written.

## Results (2026-12-09, 4 vCPU Xeon, g++ 13.3, Python 3.13, Node 22)

See research/floatproof/REPORT.md, section "xjb".
