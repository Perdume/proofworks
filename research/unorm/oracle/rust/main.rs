//! unorm vs. the two normalizers Rust programs use: `unicode-normalization`
//! (unicode-rs) and ICU4X `icu_normalizer`.
//!
//!   unorm-oracle diff FILE    FILE: one input per line as hex code points
//!                             (crates/unorm/tests/data/oracle-cases.txt, or
//!                             every code point when FILE is "all")
//!   unorm-oracle qc           quick check / is_normalized on the chained
//!                             composites of Unicode 16.0+
//!   unorm-oracle bench        throughput on the same text as `unorm bench`
use std::time::Instant;

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use unicode_normalization::{is_nfc_quick, is_nfd_quick, IsNormalized, UnicodeNormalization};
use unorm::Form;

fn hex(s: &str) -> String {
    s.chars().map(|c| format!("{:04X}", c as u32)).collect::<Vec<_>>().join(" ")
}

fn un(form: Form, s: &str) -> String {
    match form {
        Form::Nfc => s.nfc().collect(),
        Form::Nfd => s.nfd().collect(),
        Form::Nfkc => s.nfkc().collect(),
        Form::Nfkd => s.nfkd().collect(),
    }
}

fn icu(form: Form, s: &str) -> String {
    match form {
        Form::Nfc => ComposingNormalizerBorrowed::new_nfc().normalize(s).into_owned(),
        Form::Nfd => DecomposingNormalizerBorrowed::new_nfd().normalize(s).into_owned(),
        Form::Nfkc => ComposingNormalizerBorrowed::new_nfkc().normalize(s).into_owned(),
        Form::Nfkd => DecomposingNormalizerBorrowed::new_nfkd().normalize(s).into_owned(),
    }
}

fn inputs(arg: &str) -> Vec<String> {
    if arg == "all" {
        return (0..0x110000u32).filter_map(char::from_u32).map(|c| c.to_string()).collect();
    }
    std::fs::read_to_string(arg)
        .expect("read FILE")
        .lines()
        .map(|l| l.split_whitespace().map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap()).collect())
        .collect()
}

fn diff(arg: &str) {
    let ins = inputs(arg);
    for (name, f) in [("unicode-normalization 0.1.26", un as fn(Form, &str) -> String), ("icu_normalizer 2.4.0", icu)] {
        let mut differ = 0usize;
        let mut stable_differ = 0usize;
        let mut shown = 0;
        for s in &ins {
            for form in Form::ALL {
                let (a, b) = (unorm::normalize(form, s), f(form, s));
                if a != b {
                    differ += 1;
                    // A difference on input without unassigned code points
                    // that is not explained by a version gap would be a bug
                    // somewhere; print the first few of each.
                    if unorm::is_stable(s) {
                        stable_differ += 1;
                    }
                    if shown < 8 {
                        shown += 1;
                        println!("  {name} {form} [{}]: unorm [{}] other [{}]", hex(s), hex(&a), hex(&b));
                    }
                }
            }
        }
        println!("{name}: {} inputs x 4 forms, {differ} results differ ({stable_differ} on input assigned in Unicode 18.0.0)", ins.len());
    }
}

fn qc() {
    // Precomposed characters that still combine with the character before
    // them (NFC_Quick_Check = Maybe since Unicode 16.0).
    let cases = ["\u{113C2}\u{113C5}", "\u{1611E}\u{16123}", "\u{16D67}\u{16D68}", "\u{1611E}\u{16121}"];
    for s in cases {
        let nfc = unorm::nfc(s);
        println!(
            "[{}] NFC [{}]: unorm is_nfc={} | unicode-normalization is_nfc_quick={:?} is_nfc={} nfc=[{}] | icu is_normalized={} nfc=[{}]",
            hex(s),
            hex(&nfc),
            unorm::is_normalized(Form::Nfc, s),
            is_nfc_quick(s.chars()),
            unicode_normalization::is_nfc(s),
            hex(&un(Form::Nfc, s)),
            ComposingNormalizerBorrowed::new_nfc().is_normalized(s),
            hex(&icu(Form::Nfc, s)),
        );
    }
    let _ = is_nfd_quick("a".chars()) == IsNormalized::Yes;
}

fn bench() {
    let mut ascii = String::new();
    let mut ko = String::new();
    let mut latin = String::new();
    while ascii.len() < 1 << 20 {
        ascii.push_str("The quick brown fox jumps over the lazy dog. 0123456789\n");
        ko.push_str("한글 파일 이름이 맥에서 깨져 보이는 문제를 정규화로 고친다. 가나다라마바사\n");
        latin.push_str("Ça va? Größe, señor, crème brûlée, Ångström, naïve café, Dvořák, Łódź.\n");
    }
    let corpus = [
        ("ascii", ascii.clone()),
        ("korean-nfc", ko.clone()),
        ("korean-nfd", unorm::nfd(&ko)),
        ("latin-nfc", latin.clone()),
        ("latin-nfd", unorm::nfd(&latin)),
    ];
    println!("MB/s of input, 10 runs; columns unorm / unicode-normalization / icu_normalizer");
    for (name, text) in &corpus {
        let mut row = format!("{name:<11}");
        for form in Form::ALL {
            let mut rates = Vec::new();
            for f in [unorm::normalize as fn(Form, &str) -> String, un, icu] {
                let t = Instant::now();
                let mut n = 0;
                for _ in 0..10 {
                    n += f(form, std::hint::black_box(text)).len();
                }
                std::hint::black_box(n);
                rates.push(text.len() as f64 * 10.0 / t.elapsed().as_secs_f64() / 1e6);
            }
            row.push_str(&format!("  {form} {:>6.0}/{:>5.0}/{:>5.0}", rates[0], rates[1], rates[2]));
        }
        println!("{row}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("diff") => diff(args.get(1).map(String::as_str).unwrap_or("all")),
        Some("qc") => qc(),
        Some("bench") => bench(),
        _ => eprintln!("usage: unorm-oracle diff FILE|all | qc | bench"),
    }
}
