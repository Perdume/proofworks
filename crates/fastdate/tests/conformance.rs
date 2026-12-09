//! RFC 3339 and HTTP-date conformance corpora (tests/data/*.tsv), labelled by the
//! independent Python validators in research/fastdate/make_corpus.py.
use fastdate::{httpdate, rfc3339};

fn rows(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').collect())
}

#[test]
fn rfc3339_corpus() {
    let text = include_str!("data/rfc3339_corpus.tsv");
    let (mut n, mut bad) = (0, vec![]);
    for r in rows(text) {
        let (verdict, class, input) = (r[0], r[1], r[2]);
        n += 1;
        match (verdict, rfc3339::parse(input.as_bytes())) {
            ("valid", Ok(dt)) => {
                let ts = dt.to_timestamp().unwrap();
                let want: (i64, u32) = (r[3].parse().unwrap(), r[4].parse().unwrap());
                if (ts.secs(), ts.nanos()) != want {
                    bad.push(format!("{class} {input:?}: got {ts:?}, want {want:?}"));
                }
                // parse_timestamp agrees with parse + to_timestamp
                assert_eq!(rfc3339::parse_timestamp(input.as_bytes()).unwrap(), ts);
            }
            ("invalid", Err(_)) => {}
            (v, got) => bad.push(format!("{class} {input:?}: corpus says {v}, parser says {got:?}")),
        }
    }
    assert!(bad.is_empty(), "{} of {n} cases disagree:\n{}", bad.len(), bad.join("\n"));
    assert!(n > 5000);
}

#[test]
fn httpdate_corpus() {
    let text = include_str!("data/httpdate_corpus.tsv");
    let (mut n, mut bad) = (0, vec![]);
    for r in rows(text) {
        let (verdict, class, input) = (r[0], r[1], r[2]);
        n += 1;
        match (verdict, httpdate::parse_imf_fixdate(input.as_bytes())) {
            ("valid", Ok(dt)) => {
                let want: i64 = r[3].parse().unwrap();
                if dt.to_timestamp().unwrap().secs() != want {
                    bad.push(format!("{class} {input:?}: got {dt:?}, want {want}"));
                }
                // formatting the instant gives the input back (except a leap second)
                if dt.second != 60 {
                    let mut b = [0u8; 29];
                    httpdate::format(want, &mut b).unwrap();
                    assert_eq!(&b[..], input.as_bytes());
                }
            }
            ("invalid", Err(_)) => {}
            (v, got) => bad.push(format!("{class} {input:?}: corpus says {v}, parser says {got:?}")),
        }
    }
    assert!(bad.is_empty(), "{} of {n} cases disagree:\n{}", bad.len(), bad.join("\n"));
    assert!(n > 3500);
}
