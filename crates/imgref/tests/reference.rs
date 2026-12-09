//! Golden-corpus oracle test for `imgref`.
//!
//! Each row is `(input, distribution, containerd, go-containerregistry)` captured
//! from the real reference parsers (research/round23/img/golden.tsv):
//!   - github.com/distribution/reference v0.6.0   (ParseNormalizedNamed + TagNameOnly)
//!   - github.com/containerd/containerd/reference/docker v1.7.36  (ParseDockerRef)
//!   - github.com/google/go-containerregistry/pkg/name v0.22.1    (ParseReference .Name())
//! "ERR" means that parser rejected the input.
//!
//! The test pins two guarantees:
//!   1. `imgref::normalize` reproduces distribution's canonical form exactly
//!      (and rejects exactly what distribution rejects).
//!   2. divergence invariant: for every input distribution accepts,
//!      `imgref::is_divergent` is true iff containerd's or go-containerregistry's
//!      canonical form differs from distribution's.

use imgref::{is_divergent, normalize, Hazard};

const GOLDEN: &[(&str, &str, &str, &str)] = &[
    ("nginx", "docker.io/library/nginx:latest", "docker.io/library/nginx:latest", "index.docker.io/library/nginx:latest"),
    ("nginx:1.25", "docker.io/library/nginx:1.25", "docker.io/library/nginx:1.25", "index.docker.io/library/nginx:1.25"),
    ("library/nginx", "docker.io/library/nginx:latest", "docker.io/library/nginx:latest", "index.docker.io/library/nginx:latest"),
    ("myreg/nginx", "docker.io/myreg/nginx:latest", "docker.io/myreg/nginx:latest", "index.docker.io/myreg/nginx:latest"),
    ("myreg.io/nginx", "myreg.io/nginx:latest", "myreg.io/nginx:latest", "myreg.io/nginx:latest"),
    ("localhost/nginx", "localhost/nginx:latest", "localhost/nginx:latest", "localhost/nginx:latest"),
    ("localhost:5000/nginx", "localhost:5000/nginx:latest", "localhost:5000/nginx:latest", "localhost:5000/nginx:latest"),
    ("host:5000/nginx", "host:5000/nginx:latest", "host:5000/nginx:latest", "host:5000/nginx:latest"),
    ("docker.io/library/nginx", "docker.io/library/nginx:latest", "docker.io/library/nginx:latest", "index.docker.io/library/nginx:latest"),
    ("index.docker.io/library/nginx", "docker.io/library/nginx:latest", "docker.io/library/nginx:latest", "index.docker.io/library/nginx:latest"),
    ("registry-1.docker.io/library/nginx", "registry-1.docker.io/library/nginx:latest", "registry-1.docker.io/library/nginx:latest", "registry-1.docker.io/library/nginx:latest"),
    ("nginx@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "docker.io/library/nginx@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "docker.io/library/nginx@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "index.docker.io/library/nginx@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    ("nginx:1.25@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "docker.io/library/nginx:1.25@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "docker.io/library/nginx@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "index.docker.io/library/nginx@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    ("UPPER/nginx", "UPPER/nginx:latest", "UPPER/nginx:latest", "ERR"),
    ("Nginx", "ERR", "ERR", "ERR"),
    ("nginx:", "ERR", "ERR", "ERR"),
    ("a/b/c/nginx", "docker.io/a/b/c/nginx:latest", "docker.io/a/b/c/nginx:latest", "index.docker.io/a/b/c/nginx:latest"),
    ("sub.reg.io:5000/a/b/nginx:tag", "sub.reg.io:5000/a/b/nginx:tag", "sub.reg.io:5000/a/b/nginx:tag", "sub.reg.io:5000/a/b/nginx:tag"),
    ("192.168.0.1:5000/nginx", "192.168.0.1:5000/nginx:latest", "192.168.0.1:5000/nginx:latest", "192.168.0.1:5000/nginx:latest"),
    ("gcr.io/project/img", "gcr.io/project/img:latest", "gcr.io/project/img:latest", "gcr.io/project/img:latest"),
    ("nginx@sha256:short", "ERR", "ERR", "ERR"),
    ("foo:5000", "docker.io/library/foo:5000", "docker.io/library/foo:5000", "index.docker.io/library/foo:5000"),
    ("busybox:latest", "docker.io/library/busybox:latest", "docker.io/library/busybox:latest", "index.docker.io/library/busybox:latest"),
    ("", "ERR", "ERR", "ERR"),
    ("nginx:LATEST", "docker.io/library/nginx:LATEST", "docker.io/library/nginx:LATEST", "index.docker.io/library/nginx:LATEST"),
    ("a..b/nginx", "ERR", "ERR", "a..b/nginx:latest"),
    ("MyReg/nginx", "MyReg/nginx:latest", "MyReg/nginx:latest", "ERR"),
    ("example.com/UPPER/path", "ERR", "ERR", "ERR"),
    ("example.com:8080/a_b/c.d/img:v1.0", "example.com:8080/a_b/c.d/img:v1.0", "example.com:8080/a_b/c.d/img:v1.0", "example.com:8080/a_b/c.d/img:v1.0"),
    ("ubuntu", "docker.io/library/ubuntu:latest", "docker.io/library/ubuntu:latest", "index.docker.io/library/ubuntu:latest"),
    ("ubuntu:20.04", "docker.io/library/ubuntu:20.04", "docker.io/library/ubuntu:20.04", "index.docker.io/library/ubuntu:20.04"),
    ("quay.io/prometheus/node-exporter", "quay.io/prometheus/node-exporter:latest", "quay.io/prometheus/node-exporter:latest", "quay.io/prometheus/node-exporter:latest"),
    ("ghcr.io/owner/repo:main", "ghcr.io/owner/repo:main", "ghcr.io/owner/repo:main", "ghcr.io/owner/repo:main"),
    ("registry.k8s.io/pause:3.9", "registry.k8s.io/pause:3.9", "registry.k8s.io/pause:3.9", "registry.k8s.io/pause:3.9"),
    ("docker.io/nginx", "docker.io/library/nginx:latest", "docker.io/library/nginx:latest", "index.docker.io/library/nginx:latest"),
    ("nginx:tag@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "docker.io/library/nginx:tag@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "docker.io/library/nginx@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "index.docker.io/library/nginx@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"),
    ("a/b", "docker.io/a/b:latest", "docker.io/a/b:latest", "index.docker.io/a/b:latest"),
    ("a", "docker.io/library/a:latest", "docker.io/library/a:latest", "index.docker.io/library/a:latest"),
    ("1.2.3.4/x", "1.2.3.4/x:latest", "1.2.3.4/x:latest", "1.2.3.4/x:latest"),
    ("reg.io/", "ERR", "ERR", "ERR"),
    ("/nginx", "ERR", "ERR", "index.docker.io//nginx:latest"),
    ("nginx/", "ERR", "ERR", "index.docker.io/nginx/:latest"),
    ("reg.io/a//b", "ERR", "ERR", "reg.io/a//b:latest"),
    ("x:y:z", "ERR", "ERR", "ERR"),
    ("reg.io:5000:6000/x", "ERR", "ERR", "reg.io:5000:6000/x:latest"),
    ("foo.bar/baz:tag:tag", "ERR", "ERR", "ERR"),
    ("CAPS.EXAMPLE.COM/img", "CAPS.EXAMPLE.COM/img:latest", "CAPS.EXAMPLE.COM/img:latest", "CAPS.EXAMPLE.COM/img:latest"),
    ("xn--d1acufc.xn--p1ai/img", "xn--d1acufc.xn--p1ai/img:latest", "xn--d1acufc.xn--p1ai/img:latest", "xn--d1acufc.xn--p1ai/img:latest"),
    ("localhost:5000/MyApp", "ERR", "ERR", "ERR"),
    ("no_underscore_ok/img", "docker.io/no_underscore_ok/img:latest", "docker.io/no_underscore_ok/img:latest", "index.docker.io/no_underscore_ok/img:latest"),
    ("a-/img", "ERR", "ERR", "index.docker.io/a-/img:latest"),
    ("-a/img", "ERR", "ERR", "index.docker.io/-a/img:latest"),
];

#[test]
fn matches_distribution_and_flags_divergence() {
    let mut diverge_rows = 0usize;
    let mut err_rows = 0usize;
    for &(input, dist, cd, gcr) in GOLDEN {
        if dist == "ERR" {
            err_rows += 1;
            assert!(
                normalize(input).is_err(),
                "{input:?}: distribution rejects but imgref accepted"
            );
            continue;
        }
        let r = normalize(input).unwrap_or_else(|e| {
            panic!("{input:?}: distribution accepts ({dist}) but imgref errored: {e:?}")
        });
        assert_eq!(
            r.canonical(),
            dist,
            "{input:?}: imgref canonical != distribution"
        );
        let tools_disagree = cd != dist || gcr != dist;
        assert_eq!(
            is_divergent(input),
            tools_disagree,
            "{input:?}: is_divergent={} but containerd={cd} gcr={gcr} dist={dist}",
            is_divergent(input)
        );
        if tools_disagree {
            diverge_rows += 1;
        }
    }
    assert!(diverge_rows >= 20, "expected many divergent rows, got {diverge_rows}");
    assert!(err_rows >= 10, "expected many rejected rows, got {err_rows}");
    println!(
        "oracle: {} rows; normalize == distribution on all; is_divergent matches containerd/go-containerregistry ({diverge_rows} divergent, {err_rows} rejected)",
        GOLDEN.len()
    );
}

#[test]
fn hazard_classes_are_specific() {
    // docker.io vs index.docker.io
    assert!(hazards_has(&imgref::hazards("nginx"), Hazard::DockerHubRegistry));
    assert!(hazards_has(&imgref::hazards("nginx"), Hazard::ImpliedRegistry));
    // explicit docker.io is still a DockerHubRegistry hazard, but not implied
    assert!(hazards_has(&imgref::hazards("docker.io/library/nginx"), Hazard::DockerHubRegistry));
    assert!(!hazards_has(&imgref::hazards("docker.io/library/nginx"), Hazard::ImpliedRegistry));
    // dot-less uppercase host: go-containerregistry rejects
    assert!(hazards_has(&imgref::hazards("MyReg/nginx"), Hazard::UppercaseRegistry));
    // tag + digest: containerd/gcr drop the tag
    let td = "nginx:1.25@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    assert!(hazards_has(&imgref::hazards(td), Hazard::TagAndDigest));
    // fully-qualified, single tag, dotted registry: no divergence
    assert!(imgref::hazards("ghcr.io/owner/repo:main").is_empty());
    assert!(!is_divergent("ghcr.io/owner/repo:main"));
    println!("detector: DockerHubRegistry / ImpliedRegistry / UppercaseRegistry / TagAndDigest classes verified");
}

fn hazards_has(hs: &[Hazard], h: Hazard) -> bool {
    hs.iter().any(|&x| x == h)
}
