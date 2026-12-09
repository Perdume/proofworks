//! The lint: issues, readings, malleability.

use b64strict::lint::{Issue, issues, lint, malleability};
use b64strict::model::Model;
use b64strict::{ALL, STANDARD, URL_SAFE_NO_PAD};

#[test]
fn issue_detection() {
    let cases: [(&[u8], &[Issue]); 10] = [
        (b"aGVsbG8=", &[]),
        (b"aGVsbG9=", &[Issue::NonZeroUnusedBits { offset: 6 }]),
        (b"aGVs bG8=", &[Issue::Whitespace { offset: 4, byte: b' ' }]),
        (b"aGVsbG8", &[Issue::Unpadded]),
        (b"aGVsbG8==", &[Issue::ExcessPadding { offset: 8 }]),
        (b"Zg==Zm8=", &[Issue::PaddingInMiddle { offset: 2 }, Issue::ImpossibleLength { symbols: 5 }]),
        (b"+/-_", &[Issue::MixedAlphabet { standard: 0, url_safe: 2 }]),
        (b"=Zg==", &[Issue::LeadingPadding]),
        (b"Zm9v!", &[Issue::StrayByte { offset: 4, byte: b'!' }]),
        (b"Zm9vZ", &[Issue::ImpossibleLength { symbols: 5 }]),
    ];
    for (s, want) in cases {
        assert_eq!(issues(s), want, "{:?}", String::from_utf8_lossy(s));
    }
}

#[test]
fn canonical_strings_have_no_issues_but_unpadded() {
    let mut x = 7u64;
    for len in 0..200usize {
        let bytes: Vec<u8> = (0..len)
            .map(|_| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (x >> 33) as u8
            })
            .collect();
        for c in ALL {
            let e = c.encode(&bytes);
            let is = issues(e.as_bytes());
            assert!(is.iter().all(|i| *i == Issue::Unpadded), "{}: {e}: {is:?}", c.name());
            let rep = lint(e.as_bytes());
            assert!(rep.canonical());
        }
    }
}

#[test]
fn report_groups_and_differential() {
    let r = lint(b"ab==cd");
    assert!(!r.canonical());
    assert!(r.differential());
    let g = r.groups();
    assert_eq!(g.len(), 3);
    let by = |b: Option<&[u8]>| g.iter().find(|(x, _)| x.as_deref() == b).unwrap().1.clone();
    assert!(by(None).contains(&Model::GoStd));
    assert_eq!(by(Some(b"i")), vec![Model::Node, Model::NodeUrl, Model::Ruby, Model::Perl, Model::PerlUrl]);
    assert_eq!(by(Some(b"i\xb7\x1d")), vec![Model::Python, Model::PythonUrlsafe, Model::Php]);
    let r = lint(b"aGVsbG8=");
    assert!(r.canonical() && !r.differential());
}

#[test]
fn strict_codecs_have_no_one_byte_variants() {
    // Follows from the bijection; checked directly on random canonical strings.
    let mut x = 99u64;
    for len in 0..40usize {
        let bytes: Vec<u8> = (0..len)
            .map(|_| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (x >> 33) as u8
            })
            .collect();
        for c in ALL {
            let e = c.encode(&bytes);
            let m = malleability(e.as_bytes(), |v| c.decode(v).ok()).unwrap();
            assert_eq!(m.total(), 0, "{} {e}", c.name());
        }
    }
    assert_eq!(malleability(b"Zh==", |v| STANDARD.decode(v).ok()), None);
}

#[test]
fn jwt_signature_malleability() {
    // HS256 signature of the token in FINDINGS.md (43 symbols, 2 unused bits).
    let sig = b"prtY2duuRbcACD0KECjz3Q68XdtFbEQsFMtlJKhwjyo";
    assert!(URL_SAFE_NO_PAD.is_canonical(sig));
    let want = [
        (Model::NodeUrl, 8320),
        (Model::GoRawUrl, 91),
        (Model::GoRawUrlStrict, 88),
        (Model::JavaUrl, 4),
        (Model::RubyUrlsafe, 1),
        (Model::PerlUrl, 8320),
    ];
    for (m, n) in want {
        let got = malleability(sig, |v| m.decode(v)).unwrap();
        assert_eq!(got.total(), n, "{}: {got:?}", m.name());
    }
    // PyJWT pads before calling urlsafe_b64decode: model that call too.
    let pyjwt = |v: &[u8]| {
        let mut p = v.to_vec();
        while p.len() % 4 != 0 {
            p.push(b'=');
        }
        Model::PythonUrlsafe.decode(&p)
    };
    let got = malleability(sig, pyjwt).unwrap();
    println!(
        "lint: jwt signature: one-byte edits read as the same signature: node 8320, perl-url 8320, pyjwt-style {} (3 unused-bit substitutions + appended =), go-rawurl 91, java-url 4, ruby-urlsafe 1, b64strict 0",
        got.total()
    );
    assert_eq!((got.substitutions, got.insertions, got.deletions), (3, 1, 0));
}

#[test]
fn no_panics_on_arbitrary_bytes() {
    let mut x = 0xdead_beefu64;
    for _ in 0..20_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let len = (x % 24) as usize;
        let s: Vec<u8> = (0..len)
            .map(|i| {
                let v = x.rotate_left(i as u32 * 5) as u8;
                if v % 3 == 0 { b"=+/-_ \n\rA"[(v as usize / 3) % 9] } else { v }
            })
            .collect();
        let r = lint(&s);
        let _ = r.groups();
        for c in ALL {
            let _ = c.decode(&s);
            let _ = c.decode_ct(&s);
        }
    }
}
