# buildkit test Dockerfiles

From moby/buildkit v0.35.1 (Apache License 2.0, see `LICENSE` here), unmodified:

- `testfiles/*.Dockerfile`: `frontend/dockerfile/parser/testfiles/*/Dockerfile`
  and `testfiles-negative/*/Dockerfile` (prefixed `negative-`).
- `inline.frames`: the 544 distinct Dockerfile string literals in buildkit's
  `*_test.go` files (integration and unit tests), extracted with Go's AST
  (`research/dockerguard/oracle/extract.go.txt`), stored as u32-LE
  length-prefixed documents.
