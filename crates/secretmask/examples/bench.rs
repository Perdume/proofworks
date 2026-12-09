//! `cargo run --release -p secretmask --example bench`: scan and mask speed on
//! an 8 MB log (a block of secrets every 20 lines of ordinary log), native.
use std::time::Instant;

fn main() {
    let log = secretmask::samples::expand(concat!(
        "GITHUB_TOKEN={{github:1}}\nOLD={{github-bad:2}}\nAWS_ACCESS_KEY_ID={{aws-id:3}}\n",
        "AWS_SECRET_ACCESS_KEY={{aws-secret:3}}\nAuthorization: Bearer {{jwt:4}}\n",
        "DATABASE_URL=postgres://app:{{password:5}}@db:5432/app\nslack: {{slack:6}}\n",
        "aws_access_key_id = AKIAIOSFODNN7EXAMPLE\n{{pem:7}}\n",
    ));
    let line = "2026-12-09 11:02:11 INFO  request id=4f9c2a7e-1b3d-4c5e-9f00-112233445566 path=/api/orders status=200 took=12ms\n";
    let mut doc = String::new();
    let mut i = 0;
    while doc.len() < 8 << 20 {
        doc.push_str(if i % 20 == 0 { &log } else { line });
        i += 1;
    }
    let mb = doc.len() as f64 / 1048576.0;
    for _ in 0..2 {
        let t = Instant::now();
        let f = secretmask::engine::scan(&doc);
        let scan = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let o = secretmask::run("scan", doc.as_bytes(), b"{}");
        let op = t.elapsed().as_secs_f64();
        let t = Instant::now();
        let m = secretmask::engine::mask(&doc, &f, secretmask::engine::Mode::Token);
        let mask = t.elapsed().as_secs_f64();
        println!(
            "{mb:.1} MB, {} findings: engine scan {:.0} MB/s, scan op (with JSON) {:.0} MB/s, mask {:.0} MB/s ({} tokens, {} bytes out, meta {} bytes)",
            f.len(),
            mb / scan,
            mb / op,
            mb / mask,
            m.map.entries.len(),
            m.text.len(),
            o.meta.len()
        );
    }
}
