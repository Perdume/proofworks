# research/k8squantity

Oracle and corpora for `crates/k8squantity` (candidates/CANDIDATES-4.md ②).

| file | what |
|---|---|
| `oracle/main.go` | Go oracle on `k8s.io/apimachinery/pkg/api/resource` v0.37.3 (`go.mod`/`go.sum` pin it). Modes `parse`, `pairs`, `mul`, `json`; one escaped TSV line per record. `oracle/build.sh` builds `oracle/bin/oracle`. |
| `oracle/bench/main.go` | apimachinery twin of `crates/k8squantity/examples/bench.rs` |
| `extract_real.py` | builds `corpus/realistic.txt` from Go module zips (proxy.golang.org): quantity fields of YAML/JSON manifests and `MustParse`/`ParseQuantity` literals in Go code |
| `corpus/realistic.txt` | 781 unique values (27,839 occurrences in 37 modules) |
| `corpus/realistic-sources.tsv` | per value: occurrence count and the first file it was found in |
| `gen_corpus.py` | deterministic generators for every other corpus (round-4 random, exhaustive, boundary, fuzz, pairs, mul, json), plus `--fresh SEED N` for verify-full |
| `label.py` | runs the oracle over the corpora and writes `crates/k8squantity/tests/data/*.tsv` |

Labels are written only by the Go oracle. The Rust crate never labels anything.

## Reproduce

```sh
research/k8squantity/oracle/build.sh                     # needs Go; fetches Go 1.26 + apimachinery
mkdir -p /tmp/kq && cp research/k8squantity/corpus/realistic.txt /tmp/kq/
python3 -I research/k8squantity/gen_corpus.py /tmp/kq
python3 -I research/k8squantity/label.py research/k8squantity/oracle/bin/oracle /tmp/kq crates/k8squantity/tests/data
```

`make -C crates/k8squantity verify-full` does the same into /tmp and requires
the result to equal `tests/data` byte for byte, then checks fresh seeds.

The realistic corpus came from these module versions (proxy.golang.org zips):
k8s.io/kubernetes v1.35.0, k8s.io/apimachinery v0.37.3, k8s.io/client-go
v0.37.3, k8s.io/kubectl v0.37.3, istio.io/istio (2026-12-09 pseudo-version),
cilium v1.20.5, loki v3.7.11, argo-cd v3.6.4, knative serving v0.51.2,
cluster-api v1.15.0, keda v2.21.1, opentelemetry-operator v0.165.0, kueue
v0.21.0, kubeflow trainer v2.4.0, mimir v1.10.0, thanos v0.42.5,
kube-state-metrics v2.20.0, velero v1.19.0, kyverno v1.20.0, gatekeeper
v3.23.1, linkerd2 v18.9.1, traefik v3.8.1, minio operator v0.4.0, cert-manager
v1.21.3, karpenter v1.15.2, volcano v1.16.1, descheduler v0.37.0,
cluster-autoscaler (2026-12-08 pseudo-version), scheduler-plugins v0.35.7,
karpenter-provider-aws v1.15.4, kube-openapi (2026-11-24), spark-operator
v2.6.1, kuberay v1.8.0, gpu-operator v1.11.1, rook v1.21.3, longhorn-manager
v1.13.0, kubevirt v1.10.0, kruise v1.9.3, kube-prometheus v0.16.0.

## Oracle feasibility

apimachinery's inf.Dec path builds 10^k explicitly, so a few extreme
exponents take it minutes and gigabytes. `gen_corpus.py` mirrors
`ParseQuantity`'s fast-path test (`internal_scale`) and leaves records above
a fixed cost bound out of the labeled corpora; `crates/k8squantity/tests/
beyond_oracle.rs` covers them with values derived by hand from the Go source.
