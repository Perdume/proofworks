# research/ipresolve

Oracles and evidence for `crates/ipresolve`.

| file | what |
|---|---|
| `oracle.rs` | Labeler that calls the real C library through FFI. Built per target: `x86_64-unknown-linux-gnu` (host glibc), `x86_64-unknown-linux-musl` and `i686-unknown-linux-musl` (the musl `libc.a` shipped with Rust's targets, so no system packages are needed). Reads hex lines, prints 10 columns; `if NAME` prints `if_nametoindex`; `dword STRIDE THREADS` checks `inet_aton` on every 32-bit value in three radixes. |
| `curated.txt` | 331 curated inputs (SSRF payloads, boundaries, IPv6 structure, scopes, whitespace, long names). |
| `corpus.py` | Builds or checks `crates/ipresolve/tests/corpus/{glibc,musl}.tsv` from `curated.txt` with the oracles. |
| `languages/` | Python, Go, Node and Rust validators over the corpus (`run.sh`), joined with the glibc labels into `LANGUAGES.txt`. Not a gate. |
| `LOG.md` | What was measured, in order. |

Sources read for the models (glibc 2.39 tag on sourceware): `resolv/inet_addr.c`,
`resolv/inet_pton.c`, `nss/getaddrinfo.c` (`text_to_binary_address`,
`try_simple_gethostbyname`), `nss/digits_dots.c`, `inet/inet6_scopeid_pton.c`.
musl sources could not be fetched from this sandbox; the musl model was written
from the musl 1.2 code as remembered and then validated black-box against the
real `libc.a` (0 mismatches on the first run, so no fix-ups were needed).
