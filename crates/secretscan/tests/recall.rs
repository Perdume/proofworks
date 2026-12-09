//! Recall: every generated real-format secret is found with its exact span,
//! kind and verdict (checksum formats Valid, the rest Unverifiable).
mod common;
use common::*;
use secretscan::{Kind, Options, Verdict, scan};
use std::collections::BTreeMap;
use std::time::Instant;

fn check_doc(
    doc: &str,
    expect: &[(std::ops::Range<usize>, Kind, Verdict, &str)],
    tally: &mut BTreeMap<String, (usize, usize)>,
) {
    let f = scan(doc, &Options::default());
    for (span, kind, verdict, name) in expect {
        let hit = f.iter().find(|x| x.span == *span);
        let t = tally.entry(name.to_string()).or_default();
        t.1 += 1;
        match hit {
            Some(x) if x.kind == *kind && (x.verdict == *verdict) => t.0 += 1,
            other => panic!(
                "recall miss for {name}: expected {kind:?}/{verdict:?} at {span:?} = {:?}\n got {:?}\n all: {:?}\n doc: {doc}",
                &doc[span.clone()],
                other.map(|x| (x.kind, x.verdict, x.code, &x.why)),
                f.iter()
                    .map(|x| (x.span.clone(), x.kind, x.verdict, x.code))
                    .collect::<Vec<_>>()
            ),
        }
    }
}

#[test]
fn recall() {
    let mut r = Rng::new(20_261_209);
    let mut tally: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    // format secrets: 400 documents per format, 1 to 3 secrets each
    for name in FORMATS {
        for _ in 0..400 {
            let mut doc = String::new();
            let mut expect = Vec::new();
            for _ in 0..r.range(1, 3) {
                doc.push_str(&filler(&mut r));
                let sec = format_secret(&mut r, name);
                let (piece, span) = embed(&mut r, &sec.text, sec.kind == Kind::PrivateKey);
                let off = doc.len();
                doc.push_str(&piece);
                expect.push((
                    off + span.start..off + span.end,
                    sec.kind,
                    sec.verdict,
                    sec.name,
                ));
                if name == "aws-pair" {
                    // the secret access key follows its ID
                    let secret = r.from(
                        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/",
                        39,
                    ) + "Q";
                    let secret: String = if secret.bytes().any(|c| c.is_ascii_lowercase()) {
                        secret
                    } else {
                        format!("a{}", &secret[1..])
                    };
                    let off = doc.len() + 1;
                    doc.push(',');
                    doc.push_str(&secret);
                    expect.push((
                        off..off + 40,
                        Kind::AwsSecret,
                        Verdict::Unverifiable,
                        "aws-secret",
                    ));
                }
                doc.push('\n');
            }
            check_doc(&doc, &expect, &mut tally);
        }
    }
    // keys
    let t = Instant::now();
    let rsa_keys: Vec<Rsa> = [512, 640, 768, 1024, 1024, 1536, 2048]
        .iter()
        .map(|&b| rsa(&mut r, b))
        .collect();
    let dsa_keys: Vec<Dsa> = (0..2).map(|_| dsa(&mut r)).collect();
    let keygen = t.elapsed().as_secs_f64();
    for i in 0..400 {
        let sec = key_secret(&mut r, i, &rsa_keys, &dsa_keys);
        let mut doc = filler(&mut r);
        let (piece, span) = embed(&mut r, &sec.text, true);
        let off = doc.len();
        doc.push_str(&piece);
        check_doc(
            &doc,
            &[(
                off + span.start..off + span.end,
                sec.kind,
                sec.verdict,
                sec.name,
            )],
            &mut tally,
        );
    }
    // context secrets
    for _ in 0..6000 {
        let (piece, span, kind) = context_secret(&mut r);
        let mut doc = filler(&mut r);
        let off = doc.len();
        doc.push_str(&piece);
        doc.push('\n');
        check_doc(
            &doc,
            &[(
                off + span.start..off + span.end,
                kind,
                Verdict::Unverifiable,
                kind.id(),
            )],
            &mut tally,
        );
    }
    let total: usize = tally.values().map(|x| x.1).sum();
    let found: usize = tally.values().map(|x| x.0).sum();
    assert_eq!(found, total);
    let kinds: std::collections::BTreeSet<&str> = tally.keys().map(|k| k.as_str()).collect();
    println!(
        "recall: {found}/{total} (100%) over {} generated formats (checksum ones Valid; RSA {} keys 512-2048 bits and 2 DSA keys made in {keygen:.1}s)",
        kinds.len(),
        rsa_keys.len()
    );
}
