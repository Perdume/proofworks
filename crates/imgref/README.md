# imgref

Zero-dependency (`no_std` + `alloc`, `forbid(unsafe_code)`) **container image
reference** parser. It produces the `distribution/reference`-canonical form and
flags references that the three dominant implementations resolve differently.

```rust
use imgref::{normalize, hazards, is_divergent, Hazard};

let r = normalize("nginx:1.25").unwrap();
assert_eq!(r.canonical(), "docker.io/library/nginx:1.25");
assert_eq!(r.domain, "docker.io");
assert!(r.implied_registry);                 // no registry was written
assert!(is_divergent("nginx:1.25"));         // docker.io vs index.docker.io
```

## Why

Every CI pipeline, Kubernetes admission controller, SBOM/scanner and registry
client parses image references. The three canonical implementations disagree,
and the splits cause real *"which image did we actually pull / scan / sign?"*
mismatches. Measured against the real parsers (research/round23):

| input | distribution / containerd | go-containerregistry |
|---|---|---|
| `nginx` | `docker.io/library/nginx:latest` | `index.docker.io/library/nginx:latest` |
| `nginx:1.2@sha256:…` | keeps `:1.2` *(distribution)* / drops it *(containerd)* | drops the tag |
| `MyReg/nginx` | `MyReg/nginx:latest` (treated as a **host**) | **rejected** |
| `a..b/nginx`, `-a/img`, `reg.io/a//b` | **rejected** | accepted |

`imgref` chooses **distribution/reference** as the one canonical answer (the
docker CLI / OCI registry behaviour) and reports divergence as hazards.

## API

- `normalize(&str) -> Result<Reference, ImgError>` — distribution-canonical
  parse (`docker.io`, implied `library/`, default `:latest`).
- `Reference { domain, path, tag, digest, implied_registry }`, `.canonical()`.
- `hazards(&str) -> Vec<Hazard>` and `is_divergent(&str) -> bool`.

### Hazard classes

| hazard | meaning |
|---|---|
| `ImpliedRegistry` | no registry written; silently Docker Hub (`company/app` → `docker.io/company/app`) |
| `DockerHubRegistry` | resolves to Docker Hub → `docker.io` (distribution/containerd) vs `index.docker.io` (go-containerregistry) |
| `UppercaseRegistry` | dot-less uppercase first component accepted as a host by distribution/containerd, rejected by go-containerregistry |
| `TagAndDigest` | tag + digest both present → containerd and go-containerregistry drop the tag |

**Invariant** (checked against the real parsers): for every reference
`distribution` accepts, `is_divergent` is true **iff** containerd's or
go-containerregistry's canonical form differs from distribution's.

## Verify

```
make verify.imgref        # from the repo root: hygiene + wasm + oracle + robustness
```

`features = ["std"]` (default) adds an `imgref` CLI (`norm` / `detect`); the
library itself is `no_std` and builds for `wasm32-unknown-unknown`.
