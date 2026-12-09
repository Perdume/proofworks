// zmij (serde_json's float formatter) vs ryu vs std (Grisu/Dragon exact shortest): boundary sets + random + per-exponent worst cases
fn norm(s: &str) -> String { s.replace("e+", "e") }
fn digits(s: &str) -> (String, i32) { // canonical (significant digits, decimal exponent) from any of the three formats
    let s = s.trim_start_matches('-'); let (m, e) = match s.find(['e', 'E']) { Some(i) => (&s[..i], s[i + 1..].parse::<i32>().unwrap()), None => (s, 0) };
    let (ip, fp) = m.split_once('.').unwrap_or((m, "")); let all = format!("{ip}{fp}"); let lead = all.len() - all.trim_start_matches('0').len();
    let d = all.trim_matches('0').to_string(); let exp = e + ip.len() as i32 - lead as i32; (d, exp)
}
fn check(x: f64, zb: &mut zmij::Buffer, rb: &mut ryu::Buffer, bad: &mut u64, shown: &mut u32) {
    if !x.is_finite() { return }
    let z = zb.format(x); let r = rb.format(x);
    if z == r { return }
    let (dz, dr) = (digits(z), digits(r)); let s = String::new();
    if dz != dr || z.parse::<f64>().unwrap() != x {
        *bad += 1; if *shown < 10 { *shown += 1; println!("  MISMATCH bits={:#018x} zmij={z} ryu={r} {s}", x.to_bits()) }
    }
}
fn main() {
    let (mut zb, mut rb) = (zmij::Buffer::new(), ryu::Buffer::new()); let (mut bad, mut shown, mut n) = (0u64, 0u32, 0u64);
    let t = std::time::Instant::now();
    // 1) every binary exponent: lowest/highest 512 mantissas (asymmetric intervals at powers of two) + subnormal edges
    for e in 0u64..2047 { for m in (0u64..512).chain((1u64 << 52) - 512..1u64 << 52) { check(f64::from_bits((e << 52) | m), &mut zb, &mut rb, &mut bad, &mut shown); n += 1 } }
    println!("boundary set: {n} values, mismatches {bad}, {:.1}s", t.elapsed().as_secs_f64());
    // 2) decimal-near values: k * 10^p and neighbours (+-3 ulp)
    let mut n2 = 0; for p in -320i32..=308 { for k in 1u64..=999 { let x = format!("{k}e{p}").parse::<f64>().unwrap(); if x == 0.0 || !x.is_finite() { continue }
        let b = x.to_bits(); for d in 0..7u64 { check(f64::from_bits(b.wrapping_add(d).wrapping_sub(3)), &mut zb, &mut rb, &mut bad, &mut shown); n2 += 1 } } }
    println!("decimal-neighbour set: {n2} values, cumulative mismatches {bad}, {:.1}s", t.elapsed().as_secs_f64());
    // 3) random bit patterns
    let mut s = 0x9E3779B97F4A7C15u64; let r = 1_000_000_000u64;
    for _ in 0..r { s ^= s << 13; s ^= s >> 7; s ^= s << 17; check(f64::from_bits(s), &mut zb, &mut rb, &mut bad, &mut shown) }
    println!("random: {r} values, cumulative mismatches {bad}, total {:.1}s", t.elapsed().as_secs_f64());
}
