// Does `half` print the shortest decimal that round-trips *as f16 / bf16*? Exhaustive over all 2^16 bit patterns.
fn main() {
    for (name, n_total) in [("f16", 0u32), ("bf16", 0)] {
        let (mut longer, mut nonrt, mut finite, mut ex) = (0u32, 0u32, 0u32, Vec::new());
        for b in 0u16..=u16::MAX {
            let (s, back_ok, shortest_len): (String, bool, usize) = if name == "f16" {
                let x = half::f16::from_bits(b); if !x.is_finite() { continue }
                let s = format!("{x}"); let ok = s.parse::<f32>().map(|y| half::f16::from_f32(y).to_bits() == b || (x == half::f16::ZERO && y == 0.0)).unwrap_or(false);
                // shortest: try precisions 0.. in {:e} of the f32 value until it round-trips through f16
                let v = x.to_f32(); let mut k = 0; let sl = loop { let t = format!("{:.*e}", k, v); if half::f16::from_f32(t.parse::<f32>().unwrap()).to_bits() == b || v == 0.0 { break t.split('e').next().unwrap().replace(['.', '-'], "").trim_start_matches('0').len().max(1) } k += 1; };
                (s, ok, sl)
            } else {
                let x = half::bf16::from_bits(b); if !x.is_finite() { continue }
                let s = format!("{x}"); let ok = s.parse::<f32>().map(|y| half::bf16::from_f32(y).to_bits() == b || (x == half::bf16::ZERO && y == 0.0)).unwrap_or(false);
                let v = x.to_f32(); let mut k = 0; let sl = loop { let t = format!("{:.*e}", k, v); if half::bf16::from_f32(t.parse::<f32>().unwrap()).to_bits() == b || v == 0.0 { break t.split('e').next().unwrap().replace(['.', '-'], "").trim_start_matches('0').len().max(1) } k += 1; };
                (s, ok, sl)
            };
            finite += 1; if !back_ok { nonrt += 1 }
            let sig = { let m = s.trim_start_matches('-'); let m = m.split('e').next().unwrap(); m.replace('.', "").trim_start_matches('0').trim_end_matches('0').len().max(1) };
            if sig > shortest_len { longer += 1; if ex.len() < 4 { ex.push(format!("{:#06x}: half prints {s} ({sig} sig digits), shortest needs {shortest_len}", b)) } }
        }
        let _ = n_total;
        println!("{name}: {finite} finite values; Display not round-tripping: {nonrt}; Display longer than shortest: {longer} ({:.1}%)", 100.0 * longer as f64 / finite as f64);
        for e in ex { println!("    {e}") }
    }
}
