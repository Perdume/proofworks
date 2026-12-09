//! Lists every f64 of a corpus file (bits, shortest, point, side, closeness)
//! where lexical-core 1.0.6 prints more significant digits than the shortest.
//! Usage: lexical_corpus f64_hard.tsv
fn main() {
    let text = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();
    for l in text.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = l.split('\t').collect();
        let bits = u64::from_str_radix(f[0], 16).unwrap();
        let x = f64::from_bits(bits);
        let mut b = [0u8; 64];
        let s = String::from_utf8(lexical_core::write(x, &mut b).to_vec()).unwrap();
        let (d, _) = f[1].split_once('e').unwrap();
        let sig = |t: &str| { let m = t.split(['e','E']).next().unwrap().replace('.', ""); m.trim_start_matches('0').trim_end_matches('0').len() };
        if sig(&s) > d.len() { println!("{bits:#018x} lexical {s:24} shortest {} point={} side={} closeness={}", f[1], f[3], f[4], f[5]); }
    }
}
