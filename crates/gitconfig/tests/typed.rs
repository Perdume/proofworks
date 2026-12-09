//! `lint`'s `BadValue`, `OutOfRange` and `MergeAbort` against git 2.43 on
//! every probe of research/gitconfig/typed: each typed key an everyday
//! command reads, with 43 values (booleans, numbers with and without units,
//! out of range, octal and hex, words some keys accept, no value), and 31
//! more numbers for the keys read as numbers.

use gitconfig::lint::{Hazard, lint};
use gitconfig::write::quote_value;

const MEASURED: &str = include_str!("data/typed-keys-git-2.43.txt");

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

#[test]
fn typed_values_match_git() {
    let mut probe: Vec<Option<Vec<u8>>> = Vec::new();
    let mut counts = [0usize; 4];
    let mut keys = 0;
    for line in MEASURED.lines().filter(|l| !l.starts_with('#')) {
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
                    assert_eq!(
                        found,
                        expect,
                        "{key} = {:?}",
                        v.as_deref().map(String::from_utf8_lossy)
                    );
                    counts[usize::from(want - b'0')] += 1;
                }
                keys += 1;
            }
        }
    }
    let probes: usize = counts.iter().sum();
    assert_eq!(keys, 149);
    println!(
        "typed values: lint agrees with git 2.43 on {probes} probes of {keys} keys \
         ({} rejected by the parser, {} out of range, {} aborts)",
        counts[1], counts[3], counts[2]
    );
}
