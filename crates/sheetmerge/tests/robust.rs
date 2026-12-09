//! Broken and hostile input: every fixture file cut short at many lengths, with bytes
//! flipped, and random bytes, read, planned, merged and written without a panic; and a
//! size probe (twenty files of 10,000 rows).

use sheetmerge::{Edits, MergeSettings, PlanOptions, SheetMode, Target, merge, plan, read_all, write};

fn files() -> Vec<(String, Vec<u8>)> {
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut v = Vec::new();
    for s in std::fs::read_dir(data).unwrap() {
        let d = s.unwrap().path().join("in");
        if !d.is_dir() {
            continue;
        }
        for f in std::fs::read_dir(d).unwrap() {
            let p = f.unwrap().path();
            v.push((p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()));
        }
    }
    v.sort();
    v
}

fn everything(name: &str, bytes: &[u8]) {
    let books = read_all(&[(name, bytes)]);
    for mode in [SheetMode::First, SheetMode::All, SheetMode::Same] {
        let p = plan(&books, &PlanOptions { sheets: mode, include_hidden: true, ..PlanOptions::default() });
        if p.picks.is_empty() {
            continue;
        }
        let e = Edits { joins: p.suggestions.iter().map(|s| (s.keep, s.other)).collect(), ..Edits::default() };
        let m = merge(p, &e, &MergeSettings { dedupe: true, ..MergeSettings::default() }).unwrap();
        for t in Target::ALL {
            let _ = write(&m, t);
        }
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn cut_and_flipped_files_do_not_panic() {
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let mut runs = 0;
    for (name, bytes) in files() {
        let n = bytes.len();
        let mut cuts: Vec<usize> = (0..n).step_by((n / 40).max(1)).collect();
        cuts.extend([n.saturating_sub(1), n.saturating_sub(22), n / 2]);
        for c in cuts {
            everything(&name, &bytes[..c]);
            runs += 1;
        }
        for _ in 0..40 {
            let mut b = bytes.clone();
            for _ in 0..1 + rng.next() % 4 {
                let i = (rng.next() as usize) % n;
                b[i] ^= 1 << (rng.next() % 8);
            }
            everything(&name, &b);
            runs += 1;
        }
    }
    for k in 0..300 {
        let len = (rng.next() % 600) as usize;
        let b: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        let name = ["x.csv", "x.xlsx", "x.zip", "x.txt"][k % 4];
        everything(name, &b);
        runs += 1;
    }
    assert!(runs > 1000, "{runs}");
}

#[test]
fn twenty_files_of_ten_thousand_rows() {
    let mut inputs = Vec::new();
    for f in 0..20 {
        let mut s = String::from(if f % 2 == 0 {
            "주문번호,주문일,고객명,연락처,수량,금액\r\n"
        } else {
            "고객명,주문번호,금액,주문일,전화번호,수량\r\n"
        });
        for r in 0..10_000 {
            let (id, day, who, tel, q, amt) = (
                format!("{f:02}{r:06}"),
                format!("2024-05-{:02}", r % 28 + 1),
                format!("고객{r}"),
                format!("010-{f:04}-{r:04}"),
                r % 9 + 1,
                r * 100,
            );
            if f % 2 == 0 {
                s.push_str(&format!("{id},{day},{who},{tel},{q},{amt}\r\n"));
            } else {
                s.push_str(&format!("{who},{id},{amt},{day},{tel},{q}\r\n"));
            }
        }
        let bytes = if f % 4 == 1 {
            hanenc::cp949::encode(&s, hanenc::cp949::Fallback::Question).bytes
        } else {
            s.into_bytes()
        };
        inputs.push((format!("지점{f:02}.csv"), bytes));
    }
    let list: Vec<(&str, &[u8])> = inputs.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    let t0 = std::time::Instant::now();
    let books = read_all(&list);
    let p = plan(&books, &PlanOptions::default());
    let e = Edits { joins: p.suggestions.iter().map(|s| (s.keep, s.other)).collect(), ..Edits::default() };
    let m = merge(p, &e, &MergeSettings::default()).unwrap();
    let t1 = t0.elapsed();
    let o = write(&m, Target::Xlsx);
    let t2 = t0.elapsed();
    assert_eq!(m.result.table.rows.len(), 200_000);
    assert_eq!(m.result.table.header.len(), 7, "{:?}", m.result.table.header);
    eprintln!(
        "sheetmerge: 20 files x 10,000 rows: read+plan+merge {:.0} ms, xlsx {:.0} ms ({} bytes)",
        t1.as_secs_f64() * 1e3,
        (t2 - t1).as_secs_f64() * 1e3,
        o.bytes.len()
    );
    assert!(t2.as_secs() < 20, "too slow: {t2:?}");
}
