//! P34-shaped synthetic records in Rust (research/kanon/gen.py is the
//! Python one the oracle uses): ages ~ N(45, 20), sex, a 시군구 by
//! population (Zipf), a day of 2025, a diagnosis out of 30 (Zipf), and with
//! `extra` 직업 code, 학력 (custom), 혼인, 우편번호.
#![allow(dead_code)]
use kanon::{Column, Hierarchy, Role};

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn normal(&mut self, mu: f64, sd: f64) -> f64 {
        // Irwin-Hall: sum of 12 uniforms
        let s: f64 = (0..12).map(|_| self.unit()).sum();
        mu + sd * (s - 6.0)
    }
    /// An index in 0..n, Zipf with exponent s.
    pub fn zipf(&mut self, cdf: &[f64]) -> usize {
        let u = self.unit() * cdf[cdf.len() - 1];
        cdf.partition_point(|&c| c < u).min(cdf.len() - 1)
    }
}

pub fn zipf_cdf(n: usize, s: f64) -> Vec<f64> {
    let mut acc = 0.0;
    (1..=n)
        .map(|i| {
            acc += 1.0 / (i as f64).powf(s);
            acc
        })
        .collect()
}

pub const EDU: [&str; 6] = ["무학", "초졸", "중졸", "고졸", "대졸", "대학원"];
pub const MAR: [&str; 4] = ["미혼", "기혼", "이혼", "사별"];

/// `n` people; columns 나이, 성별, 주소, 진료일 (+ 직업, 학력, 혼인, 우편번호), 진단.
pub fn people(n: usize, extra: bool, seed: u64) -> Vec<Column> {
    let mut r = Rng::new(seed);
    let units: Vec<(u32, &str, &str)> = kanon::sigungu().collect();
    let ucdf = zipf_cdf(units.len(), 0.9);
    let dcdf = zipf_cdf(30, 1.1);
    let jcdf = zipf_cdf(40, 0.8);
    let mut cols: Vec<Vec<String>> = vec![Vec::with_capacity(n); if extra { 9 } else { 5 }];
    for i in 0..n {
        let a = r.normal(45.0, 20.0).round().clamp(0.0, 99.0) as u32;
        cols[0].push(if i % 3 == 0 {
            format!("{a}세")
        } else {
            a.to_string()
        });
        cols[1].push(["남", "여"][r.below(2) as usize].to_string());
        let u = r.zipf(&ucdf);
        let (code, sido, name) = units[u];
        cols[2].push(match i % 4 {
            0 => format!("{sido} {name}"),
            1 => code.to_string(),
            2 => format!("{sido} {name} 중앙로 {}", r.below(300)),
            _ => format!("{name}({sido})"),
        });
        let day = r.below(365) as u32;
        let (m, d) = month_day(day);
        cols[3].push(if i % 2 == 0 {
            format!("2025-{m:02}-{d:02}")
        } else {
            format!("2025.{m}.{d}")
        });
        if extra {
            let j = r.zipf(&jcdf);
            cols[4].push(format!("{}{:02}1", j / 5 + 1, j % 5 + 1));
            let e = [0.05, 0.15, 0.5, 0.6, 0.9, 1.0]
                .partition_point(|&c| c < r.unit())
                .min(5);
            cols[5].push(EDU[e].to_string());
            cols[6].push(
                MAR[[0.35, 0.85, 0.93, 1.0]
                    .partition_point(|&c| c < r.unit())
                    .min(3)]
                .to_string(),
            );
            let p = 1000 + (u as u64 * 211 + r.below(200)) % 62000;
            cols[7].push(format!("{p:05}"));
        }
        let dx = r.zipf(&dcdf);
        cols.last_mut().unwrap().push(format!("D{:02}", dx + 1));
    }
    let mut it = cols.into_iter();
    let mut out = vec![
        Column {
            name: "나이".into(),
            role: Role::Quasi(Hierarchy::Age { top: None }),
            values: it.next().unwrap(),
        },
        Column {
            name: "성별".into(),
            role: Role::Quasi(Hierarchy::Keep),
            values: it.next().unwrap(),
        },
        Column {
            name: "주소".into(),
            role: Role::Quasi(Hierarchy::Region),
            values: it.next().unwrap(),
        },
        Column {
            name: "진료일".into(),
            role: Role::Quasi(Hierarchy::Date),
            values: it.next().unwrap(),
        },
    ];
    if extra {
        let edu = (0..6)
            .map(|i| {
                (
                    EDU[i].to_string(),
                    if i < 2 {
                        "중졸 미만"
                    } else {
                        "중졸 이상"
                    }
                    .to_string(),
                )
            })
            .collect();
        out.push(Column {
            name: "직업".into(),
            role: Role::Quasi(Hierarchy::Occupation),
            values: it.next().unwrap(),
        });
        out.push(Column {
            name: "학력".into(),
            role: Role::Quasi(Hierarchy::Custom(vec![edu])),
            values: it.next().unwrap(),
        });
        out.push(Column {
            name: "혼인".into(),
            role: Role::Quasi(Hierarchy::Keep),
            values: it.next().unwrap(),
        });
        out.push(Column {
            name: "우편번호".into(),
            role: Role::Quasi(Hierarchy::Postcode),
            values: it.next().unwrap(),
        });
    }
    out.push(Column {
        name: "진단".into(),
        role: Role::Sensitive,
        values: it.next().unwrap(),
    });
    out
}

fn month_day(day: u32) -> (u32, u32) {
    const LEN: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut d = day;
    for (m, &l) in LEN.iter().enumerate() {
        if d < l {
            return (m as u32 + 1, d + 1);
        }
        d -= l;
    }
    (12, 31)
}

/// The value of a quasi cell at `level` as kanon groups it: the generalized
/// text, or for an unread value the text at the highest lower level that
/// reads, else the trimmed text (README: unread values).
pub fn key(h: &Hierarchy, v: &str, level: usize) -> String {
    if let Some(g) = h.generalize(v, level) {
        return g;
    }
    for lv in (0..level).rev() {
        if let Some(g) = h.generalize(v, lv) {
            return g;
        }
    }
    v.trim().to_string()
}
