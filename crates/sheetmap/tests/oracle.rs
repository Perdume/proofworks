//! The normalizers agree with the second implementation in research/sheetmap/oracle.py:
//! every sampled case in tests/data/oracle-cases.jsonl, and FNV-1a digests over whole
//! enumerated input spaces (about four million inputs) in tests/data/oracle-digests.jsonl.
//! The enumerations here mirror the ones in oracle.py.

use sheetmap::json::{self, Value};
use sheetmap::{PhoneStyle, date, number, phone, zip5};

const CASES: &str = include_str!("data/oracle-cases.jsonl");
const DIGESTS: &str = include_str!("data/oracle-digests.jsonl");

struct Fnv(u64, usize);

impl Fnv {
    fn new() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325, 0)
    }
    fn add(&mut self, input: &str, out: Option<String>) {
        let out = out.unwrap_or_else(|| "!".into());
        for b in input.bytes().chain(*b"\t").chain(out.bytes()).chain(*b"\n") {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x100_0000_01b3);
        }
        self.1 += 1;
    }
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

#[test]
fn sampled_cases() {
    let mut n = 0;
    let mut by_kind = std::collections::BTreeMap::<String, (usize, usize)>::new();
    for line in CASES.lines() {
        let v = json::parse(line).unwrap();
        let a = v.as_arr().unwrap();
        let (kind, arg, input) = (s(&a[0]), s(&a[1]), s(&a[2]));
        let want = a[3].as_str().map(String::from);
        let got = match kind {
            "phone" => phone(input, if arg == "digits" { PhoneStyle::Digits } else { PhoneStyle::Hyphen }),
            "zip5" => zip5(input),
            "number" => number(input),
            "date" => {
                let spec = json::parse(arg).unwrap();
                let from: Vec<String> =
                    spec.as_arr().unwrap()[0].as_arr().unwrap().iter().map(|x| s(x).into()).collect();
                date(input, &from, s(&spec.as_arr().unwrap()[1]))
            }
            _ => panic!("kind {kind}"),
        };
        assert_eq!(got, want, "{kind} {arg} {input:?}");
        let e = by_kind.entry(kind.to_string()).or_default();
        e.0 += 1;
        e.1 += usize::from(want.is_some());
        n += 1;
    }
    assert!(n > 30_000);
    let parts: Vec<String> = by_kind.iter().map(|(k, (c, ok))| format!("{k} {c} ({ok} normalized)")).collect();
    println!("oracle: {n} sampled cases agree with research/sheetmap/oracle.py: {}", parts.join(", "));
}

const FILLER: &str = "2345678901234";

fn phone_space(spell: fn(&str) -> String, f: &mut Fnv) {
    for n in 7..14 {
        for p in 0..100_000 {
            let d = format!("{p:05}{}", &FILLER[..n - 5]);
            let s = spell(&d);
            f.add(&s, phone(&s, PhoneStyle::Hyphen));
        }
    }
}

const NUM_ALPHABET: [&str; 10] = ["0", "1", "9", "-", "+", ".", ",", " ", "원", "a"];

fn number_space(prefix: &str, left: usize, f: &mut Fnv) {
    f.add(prefix, number(prefix));
    if left > 0 {
        for c in NUM_ALPHABET {
            number_space(&format!("{prefix}{c}"), left - 1, f);
        }
    }
}

fn date_space(spell: fn(i32, i32, i32) -> String, f: &mut Fnv) {
    for y in 1900..2101 {
        for m in 0..14 {
            for d in 0..33 {
                let s = spell(y, m, d);
                f.add(&s, date(&s, &[], "YYYY-MM-DD"));
            }
        }
    }
}

#[test]
fn enumerated_digests() {
    let t = std::time::Instant::now();
    let mut got: Vec<(String, Fnv)> = Vec::new();
    let mut run = |name: &str, fill: &mut dyn FnMut(&mut Fnv)| {
        let mut f = Fnv::new();
        fill(&mut f);
        got.push((name.into(), f));
    };
    run("phone-plain", &mut |f| phone_space(|d| d.to_string(), f));
    run("phone-hyphen", &mut |f| {
        phone_space(|d| format!("{}-{}-{}", &d[..3], &d[3..d.len() - 4], &d[d.len() - 4..]), f)
    });
    run("phone-plus", &mut |f| phone_space(|d| format!("+82 {d}"), f));
    run("zip5", &mut |f| {
        for n in 1..7usize {
            for k in 0..10u32.pow(n as u32) {
                let s = format!("{k:0n$}");
                f.add(&s, zip5(&s));
            }
        }
        for k in 0..100_000 {
            let s = format!("{k}.0");
            f.add(&s, zip5(&s));
        }
    });
    run("number", &mut |f| number_space("", 5, f));
    run("date-dash", &mut |f| date_space(|y, m, d| format!("{y:04}-{m:02}-{d:02}"), f));
    run("date-dot", &mut |f| date_space(|y, m, d| format!("{y}.{m}.{d}"), f));
    run("date-compact", &mut |f| date_space(|y, m, d| format!("{y:04}{m:02}{d:02}"), f));
    run("date-short", &mut |f| date_space(|y, m, d| format!("{:02}.{m:02}.{d:02}", y % 100), f));
    run("date-korean", &mut |f| date_space(|y, m, d| format!("{y}년 {m}월 {d}일"), f));
    run("date-serial", &mut |f| {
        for k in 9990..100_010 {
            let s = k.to_string();
            f.add(&s, date(&s, &[], "YYYY-MM-DD hh:mm:ss"));
        }
        for k in (9990..100_010).step_by(7) {
            let s = format!("{k}.{}", k % 1000);
            f.add(&s, date(&s, &[], "YYYY-MM-DD hh:mm:ss"));
        }
    });
    run("date-clock", &mut |f| {
        for h in 0..25 {
            for mi in 0..61 {
                for mark in ["", "오전 ", "오후 ", "AM ", "PM "] {
                    let s = format!("2026-12-09 {mark}{h}:{mi:02}");
                    f.add(&s, date(&s, &[], "YYYY-MM-DD hh:mm"));
                }
            }
        }
    });
    let mut total = 0;
    let want: Vec<Value> = DIGESTS.lines().map(|l| json::parse(l).unwrap()).collect();
    assert_eq!(want.len(), got.len());
    for (w, (name, f)) in want.iter().zip(&got) {
        let a = w.as_arr().unwrap();
        assert_eq!(s(&a[1]), name);
        assert_eq!(a[2].as_i64().unwrap() as usize, f.1, "{name}: count");
        assert_eq!(s(&a[3]), format!("{:016x}", f.0), "{name}: digest differs from oracle.py");
        total += f.1;
    }
    println!(
        "oracle: {total} enumerated inputs (phone 3x700,000, zip5, number, dates 1900-2100 in 5 spellings, Excel serials, clock times) agree by digest ({:.1} s)",
        t.elapsed().as_secs_f64()
    );
}
