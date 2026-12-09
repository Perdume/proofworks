# intconv: the real integer <-> float conversions

Differential harness for the proof in `crates/floatproof` (PROOF.md section
11, `proofs/conv/`). No effect on the crate's zero-dependency status: this
directory is its own cargo project.

## Pinned source

| what | pin |
|---|---|
| compiler_builtins 0.1.160 (crates.io, 2025-05-30, newest release on 2026-12-09) | tarball sha256 `6376049cfa92c0aa8b9ac95fae22184b981c658208d4ed8a1dc553cd83612895` (Cargo.lock) |
| `src/float/conv.rs` in that tarball | sha256 `4772400a789a28c1210902a014b44137710f4ef5f583a52f21dca166cb3daca3` (checked by `run.sh`) |
| rustc 1.97.0 `library/compiler-builtins/compiler-builtins/src/float/conv.rs` (rust-src) | sha256 `9364d342315b2e555fe74470be2a2722cfd13def24d204b8026ebd7adafe02c0`; differs only in the `use` lines (`run.sh` checks this when rust-src is installed) |

On x86-64 the toolchain builds these functions from this Rust source (the
`c` feature replaces only ARM VFP variants), so the sysroot symbols that
`as` links are the same algorithm.

## What runs

`sh run.sh [N]` (or `make -C crates/floatproof harness-intconv`) builds with
`RUSTC_BOOTSTRAP=1` (compiler_builtins and `f128` are feature-gated) and,
for each of the 36 functions, compares with floatproof's specification
(`conv::reference`) and transcription (`conv::run`):

* **pinned**: the 0.1.160 crate compiled here (`mangled-names`, without the
  `compiler-builtins` feature, so it is an ordinary library);
* **sysroot**: the running toolchain's unmangled symbol, declared
  `extern "C"` (what `as` calls when there is no instruction);
* **native**: the `as` cast itself. On x86-64 that is a hardware instruction
  sequence for 64-bit and narrower integers with f32/f64 (cvtsi2ss/sd,
  cvttss2si/sd2si and LLVM's unsigned and saturation sequences) and a
  libcall plus LLVM's saturation code for 128-bit integers and f128.

Arguments: every boundary argument of every certificate class
(`conv_cert::boundary_values`: least and greatest member, and every
combination of significand low bit, round bit and sticky at both ends of
the significand range) and N seeded random arguments per function (a third
uniform, a third with a uniformly random number of leading zeros, a third
at half an ulp +-1 or with an exponent near the integer range).

Result (2026-12-09, rustc 1.97.0, x86-64, N = 100,000,000, 51 s on 4 vCPU):
0 mismatches for all 36 functions in all four columns.

## .NET (`dotnet/`)

The blog post the algorithm comes from says .NET's `Int128`/`UInt128` use
"these" conversions. The C# in dotnet/runtime main
(`src/libraries/System.Private.CoreLib/src/System/UInt128.cs` and
`Int128.cs` at commit `361e9e92f69e2755fba3409c0a0d665f4229a5d5`, fetched
2026-12-09, sha256 `9475ad80...` and `5504624...`) is a port of
`m-ou-se/floatconv`, not of compiler-builtins: `(double)UInt128` splits the
integer into two doubles whose sum rounds once (`u128_to_f64_round`), and
`(UInt128)double` / `(Int128)double` shift the significand
(`f64_to_u128`, `f64_to_i128`). So the compiler-builtins proof does not
carry over.

`dotnet/dotnet_conv.py` transcribes those four `double` conversions into
SMT-LIB (double operations as `fp.add`/`fp.sub` RNE) and z3 answers
`unsat` to each query (2 min 45 s in all): UInt128 -> double, Int128 ->
double, double -> UInt128 and double -> Int128 are correct for every
argument (the `(double)ulong` branch is assumed correctly rounded).
Narrowing the 24-bit sticky mask to 16 bits makes the first query `sat`.
The `float` and `Half` conversions of `UInt128`/`Int128` are not part of
this result; notes on them are kept outside this repository.

    python3 -I dotnet/dotnet_conv.py dotnet run
