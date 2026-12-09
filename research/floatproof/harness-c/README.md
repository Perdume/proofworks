# harness-c: the real yyjson / yy_double.c code against floatproof's yy models

`make harness-yy` in `crates/floatproof` runs `run.sh`, which

1. `fetch.sh`: fetches the pinned sources into `vendor/` (not committed) and
   checks their SHA-256:
   * yyjson 0.13.0, commit `6447536015f3d600f3d65323b10976103b337ca7`
     (`src/yyjson.c`, `src/yyjson.h`; master `be9bd74` has the same
     conversion code),
   * ibireme/c_numconv_benchmark `bdacf3330e202d7ec3ae552419ea5772bae95dac`
     (`vendor/yy_double/yy_double.c`, `.h`);
2. compiles `c/wrap_yyjson.c` and `c/wrap_yy.c`, which `#include` those files
   unmodified and export their `f64_bin_to_dec` / `f32_bin_to_dec`, the JSON
   writers and the power-of-ten tables (`build.rs` calls `$CC`, default `cc`);
3. runs `floatproof-harness-c`:

| command | checks |
|---|---|
| `table` | both C `pow10_sig_table`s equal `floatproof::yy::Table` (668 rows) |
| `cert DIR` | every value the three yy certificates name (S lines, first member of each K class, I lines): C `(sig_dec, exp_dec)` == model, C == certified digits, the writer's text has those digits and parses back to the input |
| `random N` | N seeded random f64 through both C versions: C == model, writer parses back, sign handling |
| `f32` | all 2,139,095,039 positive finite f32 through yyjson's `f32_bin_to_dec` == model (writer on every 251st) |

Without git access to github.com or a C compiler it prints `UNVERIFIED` and
exits 0. Last run (4 vCPU): 0 mismatches in every mode; `f32` takes about 7 s.
