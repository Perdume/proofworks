//! `lint`'s `BadValue` and `MergeVerbosityAbort` against git 2.43 on every
//! probe of research/gitconfig/typed: each typed key an everyday command
//! reads, with 43 values (booleans, numbers with and without units, out of
//! range, octal and hex, words some keys accept, no value).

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

#[test]
fn typed_values_match_git() {
    let mut values: Vec<Option<Vec<u8>>> = Vec::new();
    let (mut keys, mut probes, mut rejected, mut aborted) = (0, 0, 0, 0);
    for line in MEASURED.lines().filter(|l| !l.starts_with('#')) {
        let mut f = line.split(' ');
        let first = f.next().unwrap();
        if first == "values" {
            values = f
                .map(|v| match v {
                    "-" => None,
                    "\"\"" => Some(Vec::new()),
                    h => Some(unhex(h)),
                })
                .collect();
            continue;
        }
        let (_commands, verdicts) = (f.next().unwrap(), f.next().unwrap());
        assert_eq!(verdicts.len(), values.len(), "{first}");
        for (v, want) in values.iter().zip(verdicts.bytes()) {
            let found: Vec<Hazard> = lint(&doc(first, v.as_deref()))
                .unwrap()
                .into_iter()
                .map(|f| f.hazard)
                .filter(|h| matches!(h, Hazard::BadValue | Hazard::MergeVerbosityAbort))
                .collect();
            let expect: &[Hazard] = match want {
                b'0' => &[],
                b'1' => &[Hazard::BadValue],
                b'2' => &[Hazard::MergeVerbosityAbort],
                _ => panic!("verdict {want}"),
            };
            assert_eq!(
                found,
                expect,
                "{first} = {:?}",
                v.as_deref().map(String::from_utf8_lossy)
            );
            probes += 1;
            rejected += usize::from(want == b'1');
            aborted += usize::from(want == b'2');
        }
        keys += 1;
    }
    assert_eq!((keys, probes), (149, 149 * 43));
    println!(
        "typed values: lint agrees with git 2.43 on {probes} probes of {keys} keys \
         ({rejected} rejected, {aborted} aborts)"
    );
}
