//! Fuzzing without panics on 300,000 random texts built from trigger
//! fragments, and linear time on adversarial inputs.
mod common;
use common::*;
use secretscan::{Map, MaskOptions, Mode, Options, mask_opts, restore, scan};
use std::time::Instant;

const FRAGS: [&str; 48] = [
    "ghp_",
    "gho_",
    "ghs_",
    "ghs_123_",
    "github_pat_",
    "npm_",
    "pypi-",
    "pypi-AgE",
    "xoxb-",
    "xoxe.xapp-",
    "sk-",
    "sk-ant-",
    "sk-proj-",
    "sk_live_",
    "rk_test_",
    "whsec_",
    "AIza",
    "AKIA",
    "ASIA",
    "AGE-SECRET-KEY-1",
    "GOCSPX-",
    "hf_",
    "SG.",
    "eyJ",
    "eyJhbGciOiJIUzI1NiJ9",
    ".",
    "-----BEGIN ",
    "-----BEGIN RSA PRIVATE KEY-----",
    "-----END RSA PRIVATE KEY-----",
    "-----BEGIN OPENSSH PRIVATE KEY-----",
    "MIIB",
    "b3BlbnNzaC1rZXktdjEA",
    "\\n",
    "\n",
    " ",
    "=",
    ": ",
    "\"",
    "password",
    "api_key",
    "Authorization: Bearer ",
    "://",
    "u:p@",
    "@",
    "[GITHUB_TOKEN_1]",
    "비밀번호: ",
    "한글",
    "https://hooks.slack.com/services/",
];

fn random_text(r: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..r.range(1, 40) {
        match r.below(4) {
            0 => s.push_str(r.pick(&FRAGS)),
            1 => s.push_str(&{
                let n = r.range(1, 50) as usize;
                r.from(ALNUM, n)
            }),
            2 => s.push_str(&{
                let n = r.range(1, 4) as usize;
                r.from(b"+/=_-.:@ \n\\\"'{}[]<>", n)
            }),
            _ => {
                let b = {
                    let n = r.range(1, 12) as usize;
                    r.bytes(n)
                };
                s.push_str(&String::from_utf8_lossy(&b));
            }
        }
    }
    s
}

#[test]
fn fuzz_no_panic() {
    let mut r = Rng::new(99);
    let opts = Options::default();
    let mut found = 0;
    let n = 300_000;
    for i in 0..n {
        let t = random_text(&mut r);
        let f = scan(&t, &opts);
        let mut last = 0;
        for x in &f {
            assert!(
                x.span.start >= last && x.span.start < x.span.end && x.span.end <= t.len(),
                "{t:?}"
            );
            assert!(t.is_char_boundary(x.span.start) && t.is_char_boundary(x.span.end));
            last = x.span.end;
        }
        found += f.len();
        if i % 3 == 0 {
            let m = mask_opts(
                &t,
                &f,
                &MaskOptions {
                    mode: Mode::Token,
                    mask_invalid: true,
                },
                &Map::default(),
            );
            assert_eq!(restore(&m.text, &m.map).text, t);
            let _ = mask_opts(
                &t,
                &f,
                &MaskOptions {
                    mode: Mode::Partial,
                    mask_invalid: true,
                },
                &Map::default(),
            );
        }
    }
    // a PEM block with random bodies never panics either
    for _ in 0..20_000 {
        let label = r.pick(&[
            "RSA PRIVATE KEY",
            "PRIVATE KEY",
            "EC PRIVATE KEY",
            "DSA PRIVATE KEY",
            "OPENSSH PRIVATE KEY",
            "ENCRYPTED PRIVATE KEY",
            "PGP PRIVATE KEY BLOCK",
        ]);
        let len = r.range(0, 600) as usize;
        let body = b64(&r.bytes(len), false, true);
        let t = format!("-----BEGIN {label}-----\n{body}\n-----END {label}-----");
        let _ = scan(&t, &opts);
    }
    println!(
        "robustness: {n} random texts and 20000 random key blocks, no panic, spans sorted on char boundaries, token round trip exact ({found} findings)"
    );
}

fn time_scan(t: &str) -> f64 {
    let opts = Options::default();
    let s = Instant::now();
    let f = scan(t, &opts);
    let _ = mask_opts(
        t,
        &f,
        &MaskOptions {
            mode: Mode::Token,
            mask_invalid: true,
        },
        &Map::default(),
    );
    s.elapsed().as_secs_f64()
}

#[test]
fn linear_time() {
    let pats = [
        "ghp_",
        "ghp_a",
        "pypi-Ag",
        "pypi-",
        "eyJ",
        "eyJhbGciOiJIUzI1NiJ9.",
        "-----BEGIN RSA PRIVATE KEY-----\n",
        "-----BEGIN ",
        "-----END RSA PRIVATE KEY-----",
        "password=",
        "password",
        "a:b@",
        "://",
        "x://u:p@",
        "sk-",
        "xoxb-1-",
        "AKIA",
        "AKIAABCDEFGHIJKLMNOP/",
        "SG.",
        "[GITHUB_TOKEN_",
        "GITHUB_TOKEN_1",
        "\\[",
        "비밀번호:",
        "Authorization: Bearer ",
        "a",
        "A",
        "=",
        "aB3",
        "ghs_1_eyJ",
        "AGE-SECRET-KEY-1",
        // BEGIN lines without an END line: each is read up to the next one
        // (the first four took 2.4 to 14.3 s per MiB when a block without
        // its end was read as far as it could go)
        "-----BEGIN RSA PRIVATE KEY-----",
        "-----BEGIN RSA PRIVATE KEY-----:\n",
        "a: -----BEGIN RSA PRIVATE KEY-----\n",
        "12:00:01 -----BEGIN RSA PRIVATE KEY-----\n12:00:02 MIIB\n",
        "> -----BEGIN RSA PRIVATE KEY-----\n> MIIB\n",
        "web | x: -----BEGIN RSA PRIVATE KEY-----\nweb | MIIB\nweb | -----END RSA PRIVATE KEY-----\n",
        "-----BEGIN RSA PRIVATE KEY-----\na: -----END EC PRIVATE KEY-----\n",
        // Invalid findings that are read on inside
        "pypi-Ag-",
        "pypi-a=",
        "pypi-AgEIcHlwaS5vcmc=pypi-",
        "eyJhbGciOiJIUzI1NiJ9.AAAA.",
        "xoxb-xxxxxxxxxx-",
    ];
    let mut worst: (f64, &str) = (0.0, "");
    let mut slowest = 0.0f64;
    for p in pats {
        let small: String = p.repeat(262_144 / p.len());
        let big: String = p.repeat(1_048_576 / p.len());
        // Other test binaries share the CPU, so one slow sample can inflate a
        // ratio. A quadratic scan gives ~16x every time; take the best of up
        // to three measurements before judging.
        let (mut ratio, mut ts, mut tb) = (f64::MAX, 0.0, 0.0);
        for _ in 0..3 {
            let s = (0..3)
                .map(|_| time_scan(&small))
                .fold(f64::MAX, f64::min)
                .max(1e-4);
            let b = (0..2).map(|_| time_scan(&big)).fold(f64::MAX, f64::min);
            if b / s < ratio {
                (ratio, ts, tb) = (b / s, s, b);
            }
            if ratio < 6.0 {
                break;
            }
        }
        if ratio > worst.0 {
            worst = (ratio, p);
        }
        slowest = slowest.max(tb);
        assert!(
            ratio < 8.0,
            "{p:?}: 4x input took {ratio:.1}x time ({ts:.4}s -> {tb:.4}s)"
        );
        assert!(tb < 2.0, "{p:?}: 1 MB took {tb:.2}s");
    }
    println!(
        "linear time: {} adversarial patterns, 4x input <= {:.1}x time (worst {:?}), slowest 1 MB scan+mask {:.0} ms",
        pats.len(),
        worst.0,
        worst.1,
        slowest * 1e3
    );
}
