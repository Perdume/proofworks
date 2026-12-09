//! Golden-corpus oracle test for `imgref`.
//!
//! Each row is `(input, distribution, containerd, go-containerregistry)` captured
//! from the real reference parsers (research/round23/img/golden.tsv, emitted as
//! tests/golden.rs by research/round23/img/gen.py; `make verify-full` re-runs them):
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

mod golden;
use golden::GOLDEN;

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
