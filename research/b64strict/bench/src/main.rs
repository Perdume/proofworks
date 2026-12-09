use base64::Engine;
use std::hint::black_box;
use std::time::Instant;

fn best(f: &mut dyn FnMut()) -> f64 {
    let mut b = f64::MAX;
    for _ in 0..50 {
        let t = Instant::now();
        f();
        b = b.min(t.elapsed().as_secs_f64());
    }
    b
}

fn main() {
    let n = 1 << 20;
    let mut x = 0x1234_5678_9abc_def0u64;
    let data: Vec<u8> = (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect();
    let ours = b64strict::STANDARD;
    let theirs = base64::engine::general_purpose::STANDARD;
    let enc = ours.encode(&data);
    assert_eq!(enc, theirs.encode(&data));
    let mut ebuf = vec![0u8; enc.len()];
    let mut dbuf = vec![0u8; n + 3];
    let mb = n as f64 / (1 << 20) as f64;
    let r = |name: &str, t: f64| println!("{name:<28} {:>6.0} MiB/s", mb / t);
    r("b64strict encode", best(&mut || {
        black_box(ours.encode_slice(black_box(&data), &mut ebuf).unwrap());
    }));
    r("base64 0.22 encode", best(&mut || {
        black_box(theirs.encode_slice(black_box(&data), &mut ebuf).unwrap());
    }));
    r("b64strict decode", best(&mut || {
        black_box(ours.decode_slice(black_box(enc.as_bytes()), &mut dbuf).unwrap());
    }));
    r("base64 0.22 decode", best(&mut || {
        black_box(theirs.decode_slice(black_box(enc.as_bytes()), &mut dbuf).unwrap());
    }));
    r("b64strict encode_ct", best(&mut || {
        black_box(ours.encode_ct_slice(black_box(&data), &mut ebuf).unwrap());
    }));
    r("b64strict decode_ct", best(&mut || {
        black_box(ours.decode_ct_slice(black_box(enc.as_bytes()), &mut dbuf).unwrap());
    }));
    // Do both reject the same non-canonical spellings? (base64's STANDARD is canonical too.)
    let probes: [&[u8]; 6] = [b"Zh==", b"Zg", b"Zg===", b"Zg== ", b"Zm9v\n", b"Z-=="];
    for p in probes {
        let a = ours.decode(p).is_ok();
        let b = theirs.decode(p).is_ok();
        println!("{:<10} b64strict {:<6} base64 {}", String::from_utf8_lossy(p).escape_debug().to_string(), a, b);
    }
}
