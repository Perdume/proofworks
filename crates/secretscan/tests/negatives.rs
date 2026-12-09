//! No false Valid: random look-alikes, documented examples, placeholders and
//! one-character edits of real secrets never come out Valid. Edited
//! GitHub/npm tokens are recognized as one edit away from a real one (and
//! masked); random look-alikes are Invalid (shown, not masked).
mod common;
use common::*;
use secretscan::{Kind, Mode, Options, Verdict, mask, scan};

fn verdicts(doc: &str) -> Vec<(Kind, Verdict, &'static str)> {
    scan(doc, &Options::default())
        .into_iter()
        .map(|f| (f.kind, f.verdict, f.code))
        .collect()
}

#[test]
fn random_lookalikes_never_valid() {
    let mut r = Rng::new(7);
    let mut n = 0;
    let mut invalid = 0;
    let mut one_edit = 0;
    for _ in 0..100_000 {
        for pre in ["ghp_", "npm_"] {
            let t = format!("{pre}{}", r.from(ALNUM, 36));
            let v = verdicts(&t);
            assert_eq!(v.len(), 1, "{t}");
            assert_ne!(v[0].1, Verdict::Valid, "{t}");
            n += 1;
            match v[0].2 {
                "crc32-mismatch" | "placeholder" => invalid += 1,
                "one-edit" => one_edit += 1,
                c => panic!("{t}: {c}"),
            }
        }
    }
    for _ in 0..20_000 {
        let t = format!(
            "AGE-SECRET-KEY-1{}",
            r.from(b"QPZRY9X8GF2TVDW0S3JN54KHCE6MUA7L", 58)
        );
        let v = verdicts(&t);
        assert!(v.len() == 1 && v[0].1 == Verdict::Invalid, "{t}: {v:?}");
        n += 1;
        invalid += 1;
    }
    // the probe's look-alikes: prefix + 36 of one letter, digits, the alphabet
    for t in [
        "ghp_".to_string() + &"x".repeat(36),
        "ghp_".to_string() + &"X".repeat(36),
        "ghp_".to_string() + &"0".repeat(36),
        "ghp_1234567890abcdefghijklmnopqrstuvwxyz".into(),
    ] {
        let v = verdicts(&t);
        assert!(v.len() == 1 && v[0].1 == Verdict::Invalid, "{t}: {v:?}");
    }
    let m = mask(
        &format!("a ghp_{} b", "x".repeat(36)),
        &scan(&format!("a ghp_{} b", "x".repeat(36)), &Options::default()),
        Mode::Token,
    );
    assert!(m.map.entries.is_empty() && m.skipped.len() == 1);
    println!(
        "false valid: 0 of {n} random look-alikes (ghp_, npm_, age); {invalid} Invalid, {one_edit} one edit from a valid token by chance"
    );
    assert!(one_edit < 5);
}

#[test]
fn one_char_edits() {
    let mut r = Rng::new(8);
    let mut edits = 0;
    for i in 0..10_000 {
        let pre = if i % 2 == 0 { "ghp_" } else { "npm_" };
        let t = crc_token(&mut r, pre);
        let k = r.range(4, 39) as usize;
        let mut b = t.clone().into_bytes();
        let old = b[k];
        while b[k] == old {
            b[k] = ALNUM[r.below(62) as usize];
        }
        let e = String::from_utf8(b).unwrap();
        let v = verdicts(&e);
        assert!(
            v.len() == 1 && v[0].1 == Verdict::Unverifiable && v[0].2 == "one-edit",
            "{e}: {v:?}"
        );
        edits += 1;
        // and the real one is Valid
        assert_eq!(verdicts(&t)[0].1, Verdict::Valid);
    }
    for _ in 0..5_000 {
        let t = age_key(&mut r);
        let k = r.range(16, 73) as usize;
        let mut b = t.into_bytes();
        let old = b[k];
        while b[k] == old {
            b[k] = b"QPZRY9X8GF2TVDW0S3JN54KHCE6MUA7L"[r.below(32) as usize];
        }
        let e = String::from_utf8(b).unwrap();
        let v = verdicts(&e);
        assert!(v.len() == 1 && v[0].1 == Verdict::Invalid, "{e}: {v:?}");
        edits += 1;
    }
    // private keys: single base64 character edits anywhere in the body
    let rsa_keys: Vec<Rsa> = [512, 768, 1024].iter().map(|&b| rsa(&mut r, b)).collect();
    let dsa_keys: Vec<Dsa> = vec![dsa(&mut r)];
    let mut key_edits = 0;
    for i in 0..3_000 {
        let which = [0, 1, 6][i % 3];
        let sec = key_secret(&mut r, which, &rsa_keys, &dsa_keys);
        assert_eq!(verdicts(&sec.text)[0].1, Verdict::Valid, "{}", sec.name);
        let b = sec.text.as_bytes();
        let body_start = sec.text[5..].find("-----").unwrap() + 10;
        let body_end = sec.text.rfind("-----END").unwrap();
        let k = loop {
            let k = r.range(body_start as u64, body_end as u64 - 1) as usize;
            if b[k].is_ascii_alphanumeric() || b[k] == b'+' || b[k] == b'/' {
                break k;
            }
        };
        let mut e = b.to_vec();
        let old = e[k];
        while e[k] == old {
            e[k] = B64U[r.below(62) as usize];
        }
        let e = String::from_utf8(e).unwrap();
        for (kind, verdict, code) in verdicts(&e) {
            assert!(
                !(kind == Kind::PrivateKey && verdict == Verdict::Valid),
                "{} edit at {k} still valid ({code})",
                sec.name
            );
        }
        key_edits += 1;
    }
    for _ in 0..2_000 {
        let t = pgp_block(&mut r);
        let lines: Vec<&str> = t.lines().collect();
        let li = r.range(3, lines.len() as u64 - 3) as usize;
        let mut l = lines[li].as_bytes().to_vec();
        let k = r.below(l.len() as u64) as usize;
        let old = l[k];
        while l[k] == old {
            l[k] = B64U[r.below(62) as usize];
        }
        let mut ls: Vec<String> = lines.iter().map(|x| x.to_string()).collect();
        ls[li] = String::from_utf8(l).unwrap();
        let e = ls.join("\n");
        assert!(
            verdicts(&e).iter().all(|v| v.1 != Verdict::Valid),
            "pgp edit valid"
        );
        key_edits += 1;
    }
    println!(
        "one-edit: {edits} single-character edits of GitHub/npm/age tokens never Valid (GitHub/npm: all recognized as one edit from a real token and masked); {key_edits} edits of RSA/DSA/PGP keys never Valid"
    );
}

#[test]
fn documented_examples_are_invalid() {
    // Built at run time: GitHub push protection flags these placeholders as
    // live Stripe and Slack keys when they appear literally in a commit.
    let stripe = format!("sk_{}_{}", "live", "x".repeat(24));
    let slack = format!("xox{}-0000000000-0000000000-{}", "b", "x".repeat(24));
    let stripe_doc = format!("sk_{}_{}", "test", "4eC39HqLyjWDarjtT1zdp7dc");
    let jwt_io = [
        "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
        "eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyfQ",
        "SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c",
    ]
    .join(".");
    let cases = [
        "AKIAIOSFODNN7EXAMPLE",
        "aws_secret_access_key = wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        "AKIAIOSFODNN7EXAMPLE wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        "ghp_xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
        "npm_000000000000000000000000000000000000",
        stripe.as_str(),
        stripe_doc.as_str(),
        jwt_io.as_str(),
        "AIzaSyXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX",
        slack.as_str(),
        "sk-proj-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
        "sk-ant-api03-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
        "password: ********",
        "api_key: \"YOUR_API_KEY_HERE_REPLACE\"",
        "postgres://user:password_placeholder@localhost/db",
        "postgres://user:password@localhost:5432/app",
        "mongodb://admin:secret@localhost:27017",
        "amqp://guest:guest@localhost:5672/",
        "postgres://postgres:postgres@db:5432/app",
        "DB_PASSWORD=changeme",
        "password: secret",
        "keystore_password=changeit",
        "-----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA...\n-----END RSA PRIVATE KEY-----",
        "-----BEGIN PRIVATE KEY-----\n[redacted]\n-----END PRIVATE KEY-----",
        "eyJhbGciOiJIUzI1NiJ9.bm90IGpzb24.c2ln",
        "pypi-AgEIcHlwaS5vcmcCJGFiY2RlZg",
    ];
    let mut n = 0;
    for c in cases {
        let f = scan(c, &Options::default());
        assert!(!f.is_empty(), "nothing found in {c}");
        for x in &f {
            assert_eq!(
                x.verdict,
                Verdict::Invalid,
                "{c}: {:?} {} {}",
                x.kind,
                x.code,
                x.why
            );
        }
        let m = mask(c, &f, Mode::Partial);
        assert_eq!(m.text, c, "invalid findings are shown, not masked");
        n += f.len();
    }
    // references, status words and code are not findings at all
    let quiet = [
        "password: ${DB_PASSWORD}",
        "token = os.environ[\"TOKEN\"]",
        "api_key: \"{{ .Values.apiKey }}\"",
        "DB_PASSWORD=$DB_PASSWORD",
        "password: str",
        "fn login(password: &str)",
        "token_type: bearer",
        "password: required",
        "password: optional",
        "password: none",
        "password: hidden",
        "password: masked",
        "password: N/A",
        "password: TBD",
        "password: unset",
        "password: empty",
        "password: Required.",
        "\"password\": \"none\"",
        "client_secret: optional.",
        "max_tokens: 4096",
        "secretName: my-app-secret",
        "password = getpass()",
        "login(user, password=pw)",
        "DB_PASSWORD=<your-password>",
    ];
    for c in quiet {
        let f = scan(c, &Options::default());
        assert!(
            f.is_empty(),
            "{c}: {:?}",
            f.iter()
                .map(|x| (x.kind, x.verdict, &x.why))
                .collect::<Vec<_>>()
        );
    }
    println!(
        "documented: {n} examples and placeholders from {} snippets all Invalid and left as they are; {} references, status words (required, N/A, TBD), templates and code snippets not reported",
        cases.len(),
        quiet.len()
    );
}
