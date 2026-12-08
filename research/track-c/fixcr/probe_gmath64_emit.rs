// Probe C1-c (emitter): g_math 0.7.8 Q32.32 sin/exp/ln/atan on random raw inputs (64-bit domain is
// not exhaustively checkable). Prints "fn raw result_raw" for the mpmath checker; reports throughput.
use g_math::fixed_point::Q32_32;
fn main() {
    let n: u64 = std::env::args().nth(1).unwrap().parse().unwrap();
    let mut s: u64 = 0x2545F4914F6CDD1D;
    let mut rnd = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s };
    let t0 = std::time::Instant::now(); let mut out = String::new();
    for i in 0..n {
        let (name, raw) = match i % 4 {
            0 => ("sin", (rnd() as i64) >> (rnd() % 40)),                       // log-uniform magnitudes
            1 => ("exp", ((rnd() as i64) >> 28) % (21i64 << 32)),               // |x| < 21: result fits Q32.32
            2 => ("ln", ((rnd() >> 1) >> (rnd() % 62)) as i64 | 1),
            _ => ("atan", (rnd() as i64) >> (rnd() % 40)) };
        let x = Q32_32::from_raw(raw);
        let r = match name { "sin" => x.try_sin(), "exp" => x.try_exp(), "ln" => x.try_ln(), _ => x.try_atan() };
        if let Ok(r) = r { out.push_str(&format!("{name} {raw} {}\n", r.raw())); }
    }
    eprintln!("g_math Q32.32: {n} calls in {:.3}s = {:.0} calls/s", t0.elapsed().as_secs_f64(), n as f64 / t0.elapsed().as_secs_f64());
    print!("{out}");
}
