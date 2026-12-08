// Probe C2-b (emitter): random rust_decimal 1.43 mul/div/add/sub, printed for the exact-rational checker.
use rust_decimal::Decimal;
fn main() {
    let n: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    let tie = std::env::args().nth(2).is_some();
    let mut s: u64 = 0x9E3779B97F4A7C15;
    let mut rnd = || { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s };
    let mut mk = |r: &mut dyn FnMut() -> u64| {
        let bits = r() % 97; // mantissa bit-length 0..96, uniformly, to stress every width
        let m = ((r() as u128) << 64 | r() as u128) & ((1u128 << bits) - 1);
        let mut d = Decimal::from_i128_with_scale(m as i128, (r() % 29) as u32);
        if r() & 1 == 1 { d.set_sign_negative(true); }
        d
    };
    let t0 = std::time::Instant::now();
    let mut out = String::new();
    for i in 0..n {
        let (a, mut b) = (mk(&mut rnd), mk(&mut rnd));
        if tie && i % 4 < 2 { // tie-forcing divisor/multiplier: exact result sits on or near a rounding midpoint
            let t = [(5, 1), (15, 1), (25, 1), (125, 3), (5, 2), (2, 0), (4, 0), (8, 0), (16, 0)][(rnd() % 9) as usize];
            b = Decimal::from_i128_with_scale(t.0, t.1);
        }
        let (op, r) = match i % 4 { 0 => ("*", a.checked_mul(b)), 1 => ("/", a.checked_div(b)),
                                    2 => ("+", a.checked_add(b)), _ => ("-", a.checked_sub(b)) };
        if let Some(r) = r { out.push_str(&format!("{op} {a} {b} {r}\n")); }
    }
    eprintln!("rust_decimal ops: {n} in {:.3}s", t0.elapsed().as_secs_f64());
    print!("{out}");
}
