//! How many spellings each decoder accepts for one value: every string of at most four
//! characters over the 64 standard symbols, `-`, `_` and `=` (20,456,441 strings) is decoded,
//! and the ones read as `f`, `fo` and `foo` are counted. A canonical decoder has exactly one
//! spelling of each. Whitespace and other skipped bytes would add unboundedly many more; they
//! are left out so that the counts are finite.
use b64strict::model::Model;

fn main() {
    let mut alpha: Vec<u8> = b64strict::STANDARD.alphabet().symbols().to_vec();
    alpha.extend_from_slice(b"-_=");
    let targets: [&[u8]; 3] = [b"f", b"fo", b"foo"];
    let mut strings: Vec<Vec<u8>> = vec![vec![]];
    let mut layer: Vec<Vec<u8>> = vec![vec![]];
    for _ in 0..4 {
        let mut next = Vec::with_capacity(layer.len() * alpha.len());
        for s in &layer {
            for &c in &alpha {
                let mut t = s.clone();
                t.push(c);
                next.push(t);
            }
        }
        strings.extend(next.iter().cloned());
        layer = next;
    }
    println!("{} strings of length 0..=4 over A-Za-z0-9+/-_=", strings.len());
    println!("{:<18} {:>4} {:>4} {:>4}  spellings of f", "decoder", "f", "fo", "foo");
    let row = |name: &str, dec: &dyn Fn(&[u8]) -> Option<Vec<u8>>| {
        let mut counts = [0usize; 3];
        let mut examples: Vec<String> = vec![];
        for s in &strings {
            if let Some(b) = dec(s) {
                for (k, t) in targets.iter().enumerate() {
                    if b == *t {
                        counts[k] += 1;
                        if k == 0 && examples.len() < 6 {
                            examples.push(String::from_utf8_lossy(s).into_owned());
                        }
                    }
                }
            }
        }
        println!(
            "{:<18} {:>4} {:>4} {:>4}  {}{}",
            name,
            counts[0],
            counts[1],
            counts[2],
            examples.join(" "),
            if counts[0] > 6 { " …" } else { "" }
        );
    };
    for c in b64strict::ALL {
        row(&format!("b64strict {}", c.name()), &|s| c.decode(s).ok());
    }
    for m in Model::ALL {
        row(m.name(), &|s| m.decode(s));
    }
}
