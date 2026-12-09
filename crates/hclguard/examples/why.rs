//! Tally parse-error summaries over a hex corpus (generator tuning aid).
use std::collections::BTreeMap;
use std::io::BufRead;

fn main() {
    let mut ex: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let src: Vec<u8> = (0..line.len() / 2)
            .map(|i| u8::from_str_radix(&line[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        if let Err(e) = hclguard::parser::parse(&src) {
            let s = e.span.0.saturating_sub(40);
            ex.entry(e.summary).or_default().push(format!(
                "{}<<<{}>>>",
                String::from_utf8_lossy(&src[s..e.span.0]),
                String::from_utf8_lossy(&src[e.span.0..e.span.1])
            ));
        }
    }
    for (k, v) in ex {
        println!("{:6} {k}", v.len());
        for e in v.iter().take(4) {
            println!("        {e:?}");
        }
    }
}
