//! False alarms on ordinary logs, configs and code with no secret in them:
//! hex hashes, git SHAs, UUIDs, base64 images and blobs, digests, URLs,
//! Kubernetes manifests, type annotations, JSON with token counts, Korean
//! company names. Counts per kind must stay at or below the ceilings in
//! tests/data/fp-limits.tsv (masked = what would be hidden, all = also Invalid).
mod common;
use common::*;
use secretscan::{Options, Verdict, scan};
use std::collections::BTreeMap;

fn line(r: &mut Rng) -> String {
    let hex = |r: &mut Rng, n| r.from(HEX, n);
    match r.below(32) {
        26 => format!("etag: \"{}\" checksum={} nonce={} salt={}", hex(r, 32), hex(r, 40), b64(&r.bytes(24), true, false), b64(&r.bytes(16), false, true)),
        27 => format!("{} {}", r.from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/", 40), r.pick(&["uploaded", "cached", "ok"])),
        28 => format!("ASIATIC AKIAN ABIAS: {} {}", r.from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ", 12), r.range(1, 99)),
        29 => format!("let hash = \"{}\"; let commit = \"{}\";", hex(r, 64), hex(r, 40)),
        30 => format!("https://cdn.example.com/assets/{}/{}.js?v={}", hex(r, 20), b64(&r.bytes(12), true, false), r.range(1, 999)),
        31 => format!("eyJ{} (base64 JSON without dots)", b64(&r.bytes(60), true, false)),
        0 => format!("commit {}\nAuthor: dev <dev@example.com>", hex(r, 40)),
        1 => format!("sha256:{}", hex(r, 64)),
        2 => format!("{}  dist/app-{}.tar.gz", hex(r, 64), r.range(1, 9)),
        3 => format!("md5 {} size {}", hex(r, 32), r.range(1, 1 << 30)),
        4 => format!("request_id={} trace={}", uuid_like(r), hex(r, 16)),
        5 => {
            let n = r.range(50, 600) as usize;
            format!("<img src=\"data:image/png;base64,{}\">", b64(&r.bytes(n), false, true))
        }
        6 => {
            let n = r.range(16, 64) as usize;
            format!("\"integrity\": \"sha512-{}\"", b64(&r.bytes(n), false, true))
        }
        7 => format!("GET https://api.example.com/v2/items/{}?page={}&per_page=50&sort=desc 200 {}ms", r.range(1, 99999), r.range(1, 20), r.range(1, 900)),
        8 => format!("image: registry.example.com/team/app@sha256:{}", hex(r, 64)),
        9 => "      env:\n        - name: DB_PASSWORD\n          valueFrom:\n            secretKeyRef:\n              name: app-secrets\n              key: db-password".into(),
        10 => "  secretName: my-app-tls\n  tokenSecretRef: issuer-token\n  passwordSecretRef:\n    name: smtp".into(),
        11 => "def check_password(password: str) -> bool:\n    if token is None:\n        return False\n    password = request.form[\"password\"]".into(),
        12 => "interface Login { username: string; password: string; token?: string }".into(),
        13 => format!("{{\"token_type\":\"Bearer\",\"expires_in\":{},\"max_tokens\":{},\"usage\":{{\"prompt_tokens\":{}}}}}", r.range(60, 86400), r.range(256, 8192), r.range(1, 9999)),
        14 => "password_min_length: 12\npassword_policy: strong\ntoken_url: https://auth.example.com/oauth/token\nsecret_name: prod-db".into(),
        15 => format!("SK하이닉스 sk-hynix-semiconductor-report-2026-q{} task-runner-{} risk-score-{}", r.range(1, 4), hex(r, 8), r.range(1, 99)),
        16 => format!("2026-12-09T{:02}:{:02}:{:02}.{}Z INFO worker-{} processed {} jobs in {} ms", r.range(0, 23), r.range(0, 59), r.range(0, 59), r.range(100, 999), r.range(1, 9), r.range(1, 999), r.range(1, 9999)),
        17 => format!("[{}] 배포 완료: 버전 v{}.{}.{} ({}), 서버 {}대", uuid_like(r), r.range(0, 9), r.range(0, 30), r.range(0, 99), hex(r, 7), r.range(1, 20)),
        18 => format!("ssh-ed25519 {} user@laptop", b64(&r.bytes(51), false, false)),
        19 => format!("Content-MD5: {}", b64(&r.bytes(16), false, true)),
        20 => format!("Set-Cookie: _ga=GA1.2.{}.{}; Path=/; Max-Age=63072000", r.range(1e8 as u64, 9e9 as u64), r.range(1e8 as u64, 9e9 as u64)),
        21 => format!("const apiKeyHeader = \"X-API-Key\"; const tokenCount = {};", r.range(1, 999)),
        22 => format!("-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----", b64(&r.bytes(300), false, true)),
        23 => format!("-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----", b64(&r.bytes(294), false, true)),
        24 => format!("{} {} {}", r.pick(&["배포", "로그", "설정을", "확인했습니다"]), r.pick(&["password reset email sent", "token refreshed", "secret rotated", "비밀번호 변경 안내 메일 발송"]), r.range(1, 99)),
        _ => format!("pip install pkg=={}.{}.{} --hash=sha256:{}", r.range(0, 9), r.range(0, 30), r.range(0, 30), hex(r, 64)),
    }
}

fn uuid_like(r: &mut Rng) -> String {
    let h = r.from(HEX, 32);
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

#[test]
fn false_alarms() {
    let mut r = Rng::new(5);
    let mut all: BTreeMap<String, usize> = BTreeMap::new();
    let mut masked: BTreeMap<String, usize> = BTreeMap::new();
    let n = 50_000;
    let mut examples: Vec<String> = Vec::new();
    for _ in 0..n {
        let l = line(&mut r);
        for f in scan(&l, &Options::default()) {
            *all.entry(f.kind.id().into()).or_default() += 1;
            if f.verdict != Verdict::Invalid {
                *masked.entry(f.kind.id().into()).or_default() += 1;
                if examples.len() < 8 {
                    examples.push(format!(
                        "{}: {:?} in {:?}",
                        f.kind.id(),
                        &l[f.span.clone()],
                        l
                    ));
                }
            }
        }
    }
    let limits: BTreeMap<String, (usize, usize)> = include_str!("data/fp-limits.tsv")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            (
                c[0].to_string(),
                (c[1].parse().unwrap(), c[2].parse().unwrap()),
            )
        })
        .collect();
    // baseline: detect-secrets style entropy rules (base64 >= 20 chars with
    // entropy > 4.5 bits, hex >= 20 chars with entropy > 3.0) on the same lines
    let mut r = Rng::new(5);
    let mut baseline = 0;
    for _ in 0..n {
        let l = line(&mut r);
        let flagged = l
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '='))
            .any(|w| {
                w.len() >= 20 && {
                    let h = secretscan::check::entropy(w.as_bytes());
                    if w.bytes().all(|c| c.is_ascii_hexdigit()) {
                        h > 3.0
                    } else {
                        h > 4.5
                    }
                }
            });
        baseline += flagged as usize;
    }
    let total_masked: usize = masked.values().sum();
    let total_all: usize = all.values().sum();
    for (k, &v) in &all {
        let (lm, la) = limits.get(k).copied().unwrap_or((0, 0));
        let m = masked.get(k).copied().unwrap_or(0);
        assert!(
            m <= lm && v <= la,
            "{k}: {m} masked / {v} reported, ceiling {lm} / {la}\n{}",
            examples.join("\n")
        );
    }
    println!(
        "false alarms by kind: {total_masked} would be masked, {total_all} reported in {n} ordinary lines (hashes, SHAs, UUIDs, base64 images, digests, k8s, code, certificates): {:?}",
        masked
    );
    println!(
        "baseline: entropy rules (detect-secrets defaults) flag {baseline} of the same {n} lines"
    );
}
