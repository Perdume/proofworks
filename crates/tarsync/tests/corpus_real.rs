//! False-positive gate over real archives (crates.io, npm, PyPI sdists,
//! Debian and GNU source tarballs, Docker Hub layers, local writers).
//!
//! The corpus stores header-only skeletons (research/tarsync/corpus): the
//! blocks tarsync reads, without member data, which tarsync never looks at.
//! Each skeleton replays to the verdict and member count in the manifest.
//! Archives the ambiguity rules reject are listed in REJECTED.md with the
//! reader split that justifies the rejection.
mod common;

use std::path::Path;
use tarsync::{gz, Policy};

#[test]
fn real_archives_are_accepted() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus/real");
    // the archives REJECTED.md justifies, as (name, rule code)
    let listed: std::collections::BTreeSet<(String, String)> = std::fs::read_to_string(dir.join("REJECTED.md"))
        .unwrap()
        .lines()
        .filter(|l| l.starts_with("| ") && !l.starts_with("| archive"))
        .map(|l| {
            let c: Vec<&str> = l.split(" | ").collect();
            (c[0][2..].trim().to_string(), c[2][..3].to_string())
        })
        .collect();
    let mut rejected = std::collections::BTreeSet::new();
    let (mut total, mut ok, mut strict_ok, mut members) = (0usize, 0usize, 0usize, 0usize);
    let mut sources: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok()?.strip_suffix(".tsv").map(String::from))
        .collect();
    sources.sort();
    for src in &sources {
        let manifest = std::fs::read_to_string(dir.join(format!("{src}.tsv"))).unwrap();
        let pack = gz::gunzip(&std::fs::read(dir.join(format!("{src}.skel.gz"))).unwrap(), 1 << 30).unwrap();
        let skels: std::collections::HashMap<String, Vec<u8>> = common::unpack_skeletons(&pack).into_iter().collect();
        for line in manifest.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let f: Vec<&str> = line.split('\t').collect();
            let (name, strict, amb) = (f[0], f[4], f[5]);
            total += 1;
            if amb != "OK" {
                rejected.insert((name.to_string(), amb[..3].to_string()));
                continue;
            }
            let sk = skels.get(name).unwrap_or_else(|| panic!("{src}/{name}: no skeleton"));
            let (r, m) = common::replay(sk, Policy::AMBIGUITY_ONLY);
            assert!(r.is_ok(), "{src}/{name}: {r:?}");
            assert_eq!(m.len().to_string(), f[6], "{src}/{name}: member count");
            ok += 1;
            members += m.len();
            let (rs, _) = common::replay(sk, Policy::STRICT);
            match rs {
                Ok(()) => {
                    assert_eq!(strict, "OK", "{src}/{name}");
                    strict_ok += 1;
                }
                Err(e) => {
                    assert!(e.rule.is_policy(), "{src}/{name}: strict rejection {e} is not a policy rule");
                    assert_eq!(&strict[..3], e.rule.code(), "{src}/{name}");
                }
            }
        }
    }
    eprintln!(
        "real corpus: {total} archives from {} sources, {ok} accepted by the ambiguity rules ({members} members), \
         {strict_ok} also by the strict policy",
        sources.len()
    );
    assert_eq!(rejected, listed, "ambiguity rejections differ from the ones justified in REJECTED.md");
    assert!(total >= 1400);
    assert!(ok * 1000 >= total * 995, "ambiguity-rule acceptance below 99.5%");
}
