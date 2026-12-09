# Go uscale oracle

Tools for [crates/floatproof/GOUSCALE.md](../../../crates/floatproof/GOUSCALE.md).

- `extract_pow10tab.py GOROOT OUT`: Go's `pow10Tab` from
  `src/internal/strconv/pow10tab.go` into `crates/floatproof/data/go_pow10tab.txt`.
- `go/`: the real-Go oracle (`check` reads expected printing/parsing results
  on stdin; `f32all` digests `FormatFloat` over every positive finite f32 and
  reads each output back).
- `run_go.sh FLOATPROOF_BIN PROOFS_DIR [quick|full]`: pins the go1.27.5 source
  files by SHA-256, re-extracts the table, and runs the oracle against the
  model (`make verify-full` in crates/floatproof). UNVERIFIED (exit 2) without
  `go` or the toolchain.
