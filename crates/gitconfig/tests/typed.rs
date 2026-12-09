//! `lint`'s `BadValue`, `OutOfRange` and `MergeAbort` against git 2.43 and
//! a git 2.52.0 build on every probe of research/gitconfig/typed: each typed key an everyday
//! command reads, with 43 values (booleans, numbers with and without units,
//! out of range, octal and hex, words some keys accept, no value), and 31
//! more numbers for the keys read as numbers.

use gitconfig::lint::{Hazard, lint};
use gitconfig::write::quote_value;

const GIT_2_43: &str = include_str!("data/typed-keys-git-2.43.txt");
const GIT_2_52: &str = include_str!("data/typed-keys-git-2.52.txt");

/// Where git 2.52 accepts what 2.43 refused, `lint` keeps the finding: a
/// shared config that stops an older git is worth one.
fn older_git_only(key: &str, found: &[Hazard]) -> bool {
    match key {
        // 2.43 refuses more than 40 (the SHA-1 hex length); 2.52 has no
        // upper bound.
        "core.abbrev" => found == [Hazard::OutOfRange],
        // 2.43's cherry-pick aborts after the failed tree walk; 2.52 fails
        // cleanly (and every tree walk still fails).
        "core.maxtreedepth" => found == [Hazard::MergeAbort],
        _ => false,
    }
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn doc(key: &str, value: Option<&[u8]>) -> Vec<u8> {
    let (section, name) = key.rsplit_once('.').unwrap();
    let mut d = match section.split_once('.') {
        Some((s, sub)) => format!("[{s} \"{sub}\"]\n\t{name}").into_bytes(),
        None => format!("[{section}]\n\t{name}").into_bytes(),
    };
    if let Some(v) = value {
        d.extend_from_slice(b" = ");
        d.extend_from_slice(&quote_value(v));
    }
    d.push(b'\n');
    d
}

fn values(line: &str) -> Vec<Option<Vec<u8>>> {
    line.split(' ')
        .skip(1)
        .map(|v| match v {
            "-" => None,
            "\"\"" => Some(Vec::new()),
            h => Some(unhex(h)),
        })
        .collect()
}

/// Checks `lint` against one git version's record; returns the verdict
/// counts (fine, rejected, aborted, out of range), the number of keys and
/// how many probes were older-git-only findings.
fn check(measured: &str, version: &str) -> ([usize; 4], usize, usize) {
    let mut probe: Vec<Option<Vec<u8>>> = Vec::new();
    let mut counts = [0usize; 4];
    let (mut keys, mut older) = (0, 0);
    for line in measured.lines().filter(|l| !l.starts_with('#')) {
        let mut f = line.split(' ');
        let first = f.next().unwrap();
        match first {
            "values" => probe = values(line),
            "numbers" => probe.extend(values(line)),
            key => {
                let verdicts = f.nth(1).unwrap();
                assert!(
                    verdicts.len() == 43 || verdicts.len() == probe.len(),
                    "{key}"
                );
                for (v, want) in probe.iter().zip(verdicts.bytes()) {
                    let found: Vec<Hazard> = lint(&doc(key, v.as_deref()))
                        .unwrap()
                        .into_iter()
                        .map(|f| f.hazard)
                        .filter(|h| {
                            matches!(
                                h,
                                Hazard::BadValue | Hazard::OutOfRange | Hazard::MergeAbort
                            )
                        })
                        .collect();
                    let expect: &[Hazard] = match want {
                        b'0' => &[],
                        b'1' => &[Hazard::BadValue],
                        b'2' => &[Hazard::MergeAbort],
                        b'3' => &[Hazard::OutOfRange],
                        _ => panic!("verdict {want}"),
                    };
                    if found != expect && version != "2.43" && expect.is_empty() {
                        assert!(
                            older_git_only(key, &found),
                            "{key} = {:?}: git {version} accepts, lint says {found:?}",
                            v.as_deref().map(String::from_utf8_lossy)
                        );
                        older += 1;
                    } else {
                        assert_eq!(
                            found,
                            expect,
                            "git {version}: {key} = {:?}",
                            v.as_deref().map(String::from_utf8_lossy)
                        );
                    }
                    counts[usize::from(want - b'0')] += 1;
                }
                keys += 1;
            }
        }
    }
    (counts, keys, older)
}

#[test]
fn typed_values_match_git() {
    let (c43, k43, o43) = check(GIT_2_43, "2.43");
    let (c52, k52, o52) = check(GIT_2_52, "2.52");
    assert_eq!((k43, k52, o43), (149, 156, 0));
    let total = |c: [usize; 4]| c.iter().sum::<usize>();
    println!(
        "typed values: lint agrees with git 2.43 on {} probes of {k43} keys ({} rejected by the \
         parser, {} out of range, {} aborts) and with git 2.52.0 on {} probes of {k52} keys but \
         {o52} that only older git refuses",
        total(c43),
        c43[1],
        c43[3],
        c43[2],
        total(c52)
    );
}
