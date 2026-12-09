//! Rust side of research/hclguard/oracle/numo.go.txt (same line protocol).
use hclguard::num::{Accuracy, BigFloat};
use std::io::{BufRead, Write};

fn parse(s: &str, p: u32) -> BigFloat {
    let mut f = BigFloat::parse(s.as_bytes(), 512).expect("valid");
    f.set_prec(p);
    f
}

fn text(z: &BigFloat) -> String {
    String::from_utf8(z.text_f_shortest(1 << 22).expect("in range")).unwrap()
}

fn main() {
    let stdin = std::io::stdin();
    let mut w = std::io::BufWriter::new(std::io::stdout());
    for line in stdin.lock().lines() {
        let line = line.unwrap();
        let f: Vec<&str> = line.split_whitespace().collect();
        match f[0] {
            "P" => match BigFloat::parse(f[1].as_bytes(), 512) {
                None => writeln!(w, "E").unwrap(),
                Some(v) => writeln!(w, "{} {} {}", text(&v), v.prec(), v.min_prec()).unwrap(),
            },
            "B" => {
                let a = parse(f[3], f[2].parse().unwrap());
                let b = parse(f[5], f[4].parse().unwrap());
                let r = match f[1] {
                    "add" => BigFloat::add(&a, &b),
                    "sub" => BigFloat::sub_prec(0, &a, &b),
                    "mul" => BigFloat::mul_prec(0, &a, &b),
                    "quo" => BigFloat::quo_prec(0, &a, &b),
                    "cmp" => {
                        writeln!(w, "{}", a.cmp(&b) as i32).unwrap();
                        continue;
                    }
                    "int" => {
                        let (i, acc) = a.int();
                        let acc = match acc {
                            Accuracy::Below => "Below",
                            Accuracy::Exact => "Exact",
                            Accuracy::Above => "Above",
                        };
                        match i {
                            None => writeln!(w, "nil {}", acc).unwrap(),
                            Some(i) => {
                                let z = BigFloat::set_int(0, &i);
                                writeln!(w, "{} {}", text(&z), acc).unwrap()
                            }
                        }
                        continue;
                    }
                    _ => panic!("op"),
                };
                match r {
                    Err(_) => writeln!(w, "NaN").unwrap(),
                    Ok(z) => writeln!(w, "{} {} {}", text(&z), z.prec(), z.min_prec()).unwrap(),
                }
            }
            _ => panic!("cmd"),
        }
    }
}
