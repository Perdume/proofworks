//! Scratch: print what the six models make of each argument (escapes: \n \r \t \\).
use dotenv_canon::Dialect;
fn unesc(s: &str) -> String {
    let mut o = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => o.push('\n'),
                Some('r') => o.push('\r'),
                Some('t') => o.push('\t'),
                Some('u') => { let h: String = it.by_ref().take(4).collect(); o.push(char::from_u32(u32::from_str_radix(&h, 16).unwrap()).unwrap()) }
                Some(c) => o.push(c),
                None => o.push('\\'),
            }
        } else {
            o.push(c)
        }
    }
    o
}
fn main() {
    for a in std::env::args().skip(1) {
        let t = unesc(&a);
        println!("{t:?}");
        let mut seen: Vec<(String, Vec<&str>)> = Vec::new();
        for d in Dialect::ALL {
            let l = d.load(&t);
            let s = format!("{}{:?}", if l.error.is_some() { "ERR " } else { "" }, l.vars);
            match seen.iter_mut().find(|(x, _)| *x == s) { Some((_, v)) => v.push(d.id()), None => seen.push((s, vec![d.id()])) }
        }
        for (s, ds) in seen { println!("   {:40} {}", ds.join(","), s); }
    }
}
