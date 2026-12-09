//! Robustness: random and mutated inputs never panic and keep the output
//! invariants; reading time is linear in the input, adversarial lines
//! included; a 100 MB export is read at full speed.

mod common;

use kakaolog::synth::{Options, Paste, Rng, synth};
use kakaolog::{Chat, Format, parse, parse_as};
use std::time::Instant;

fn cases() -> usize {
    std::env::var("KAKAOLOG_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(60_000)
}

/// Output invariants every read must keep.
fn check(chat: &Chat, ctx: &str) {
    let mut prev = 0u32;
    for m in &chat.messages {
        assert!(
            m.line_no >= 1 && m.line_no > prev,
            "{ctx}: line numbers not increasing at {}",
            m.line_no
        );
        assert!(
            m.last_line >= m.line_no && m.last_line <= chat.lines.max(1),
            "{ctx}: last line {} of {}",
            m.last_line,
            chat.lines
        );
        prev = m.last_line;
        if m.kind == kakaolog::Kind::System {
            assert!(m.sender.is_empty() || chat.format == Format::Csv, "{ctx}");
        }
        assert!(
            !m.text.ends_with('\n') || chat.format == Format::Csv,
            "{ctx}: trailing newline kept"
        );
    }
    for &u in &chat.unparsed {
        assert!(
            u >= 1 && u <= chat.lines,
            "{ctx}: unparsed line {u} of {}",
            chat.lines
        );
    }
    assert!(common::json_ok(&chat.to_json()), "{ctx}: invalid JSON");
    let _ = chat.to_tsv();
}

const PIECES: &[&str] = &[
    "[",
    "]",
    " ",
    ":",
    " : ",
    ", ",
    "오전",
    "오후",
    "AM",
    "PM",
    "\u{202F}",
    "\u{A0}",
    "년 ",
    "월 ",
    "일 ",
    ". ",
    "-",
    "---------------",
    "\n",
    "\r\n",
    "\r",
    "\"",
    ",",
    "2024",
    "1",
    "12",
    "59",
    "0",
    "월요일",
    "Monday",
    "January",
    "Jan",
    " at ",
    "님이 들어왔습니다.",
    "님과 카카오톡 대화",
    "저장한 날짜 : ",
    "Date Saved : ",
    "Date,User,Message",
    "김민수",
    "😀",
    "🏳️‍🌈",
    "\u{FEFF}",
    "\t",
    "\\",
    "사진",
    "파일: ",
    "삭제된 메시지입니다.",
    "\u{FFFD}",
];

#[test]
fn fuzz_never_panics() {
    let mut r = Rng::new(0xF022);
    let n = cases();
    // 1. random token soup, read with detection and in every format
    for c in 0..n / 2 {
        let mut s = String::new();
        for _ in 0..r.below(80) {
            s.push_str(r.pick(PIECES));
        }
        let mut bytes = s.into_bytes();
        if r.chance(100) && !bytes.is_empty() {
            let i = r.below(bytes.len() as u64) as usize;
            bytes[i] = r.below(256) as u8; // break UTF-8 sometimes
        }
        let chat = parse(&bytes);
        check(&chat, &format!("soup {c}"));
        if c % 8 == 0 {
            let text = String::from_utf8_lossy(&bytes);
            for f in Format::ALL {
                check(&parse_as(&text, f), &format!("soup {c} as {f:?}"));
            }
        }
    }
    // 2. mutated real-shaped exports
    let bases: Vec<Vec<u8>> = Format::ALL
        .iter()
        .enumerate()
        .map(|(k, &f)| {
            let mut o = Options::new(f, 60, k as u64);
            o.paste = Paste::Block;
            o.rate_permille = 100;
            synth(&o).render().0.into_bytes()
        })
        .collect();
    for c in 0..n / 2 {
        let mut b = bases[c % bases.len()].clone();
        for _ in 0..1 + r.below(6) {
            if b.is_empty() {
                break;
            }
            let i = r.below(b.len() as u64) as usize;
            match r.below(6) {
                0 => b[i] = r.below(256) as u8,
                1 => {
                    b.remove(i);
                }
                2 => {
                    let p = r.pick(PIECES).as_bytes().to_vec();
                    b.splice(i..i, p);
                }
                3 => b.truncate(i),
                4 => {
                    let j = r.below(b.len() as u64) as usize;
                    let (lo, hi) = (i.min(j), i.max(j));
                    let chunk = b[lo..hi.min(lo + 200)].to_vec();
                    b.splice(i..i, chunk);
                }
                _ => b[i] = b'\n',
            }
        }
        check(&parse(&b), &format!("mutant {c}"));
    }
    println!(
        "robustness: {n} random and mutated inputs read without a panic; line numbers, ranges and JSON valid"
    );
}

fn time_mb(bytes: &[u8]) -> (f64, Chat) {
    let t = Instant::now();
    let chat = parse(bytes);
    let s = t.elapsed().as_secs_f64();
    (s / (bytes.len() as f64 / 1e6), chat)
}

/// Repeat `line` (with a newline) to about `mb` megabytes.
fn repeat(line: &str, mb: usize) -> Vec<u8> {
    let n = mb * 1_000_000 / (line.len() + 1) + 1;
    let mut s = String::with_capacity(n * (line.len() + 1));
    for _ in 0..n {
        s.push_str(line);
        s.push('\n');
    }
    s.into_bytes()
}

#[test]
fn linear_time_on_adversarial_lines() {
    let long_name = format!("[{}", "] [".repeat(1500));
    let pc_head = "--------------- 2024년 1월 1일 월요일 ---------------\n[a] [오전 1:00] x\n";
    let cases: Vec<(&str, String)> = vec![
        ("pc brackets", format!("{pc_head}{long_name}")),
        (
            "pc near-miss times",
            format!(
                "{pc_head}[a] [오후 13:00] [b] [오후 99:99] {}",
                "] [오후 1".repeat(300)
            ),
        ),
        (
            "mobile colons",
            format!(
                "2024년 1월 1일 월요일\n2024년 1월 1일 오전 1:00, {}",
                "a :b ".repeat(800)
            ),
        ),
        (
            "day dividers going back",
            format!(
                "{pc_head}--------------- 2023년 1월 1일 일요일 ---------------\n[a] [오전 1:00] x"
            ),
        ),
        ("new names", String::new()),
    ];
    let mut report = Vec::new();
    for (name, unit) in cases {
        let make = |mb: usize| -> Vec<u8> {
            if name == "new names" {
                let n = mb * 1_000_000 / 40;
                let mut s = String::from("2024년 1월 1일 월요일\n");
                for i in 0..n {
                    s.push_str(&format!("2024년 1월 1일 오전 1:00, 이름{i} : x\n"));
                }
                s.into_bytes()
            } else {
                repeat(&unit, mb)
            }
        };
        let small = make(2);
        let big = make(20);
        let (a, _) = time_mb(&small);
        let (b, chat) = time_mb(&big);
        check(&chat, name);
        let ratio = b / a.max(1e-9);
        report.push(format!("{name} {:.0} MB/s (x{ratio:.2})", 1.0 / b));
        assert!(
            ratio < 3.0,
            "{name}: 20 MB is {ratio:.1}x slower per MB than 2 MB (not linear)"
        );
        assert!(1.0 / b > 10.0, "{name}: only {:.1} MB/s", 1.0 / b);
    }
    println!(
        "linear time: per-MB time at 20 MB vs 2 MB: {}",
        report.join("; ")
    );
}

#[test]
fn throughput_100mb() {
    let mb: usize = std::env::var("KAKAOLOG_BIG_MB")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100);
    let mut report = Vec::new();
    for f in [Format::PcKo, Format::AndroidKo] {
        // about 40 bytes per message
        let s = synth(&Options::new(f, 2_000, 1));
        let (unit, _) = s.render();
        let body = unit.split_once("\n\n").map_or(unit.as_str(), |x| x.1);
        let mut text = String::with_capacity(mb * 1_000_000 + unit.len());
        text.push_str(&unit);
        // Repeat the body with days moving forward so every copy is a valid export.
        let mut k = 0u64;
        while text.len() < mb * 1_000_000 {
            k += 1;
            let shifted = synth(&Options::new(f, 2_000, 1 + k));
            let (u, _) = shifted.render();
            let b = u.split_once("\n\n").map_or(u.as_str(), |x| x.1);
            text.push_str(b);
            if k > 100_000 {
                break;
            }
        }
        let _ = body;
        let small = text.as_bytes()[..text.len() / 10].to_vec();
        let (a, _) = time_mb(&small);
        let (b, chat) = time_mb(text.as_bytes());
        assert_eq!(chat.format, f);
        assert!(chat.unparsed.is_empty());
        let ratio = b / a;
        report.push(format!(
            "{} {} MB, {} messages, {:.0} MB/s (per-MB time x{ratio:.2} of a 10% slice)",
            f.id(),
            text.len() / 1_000_000,
            chat.messages.len(),
            1.0 / b
        ));
        assert!(
            ratio < 2.0,
            "{}: {ratio:.2}x slower per MB on the whole file",
            f.id()
        );
    }
    println!("throughput: {}", report.join("; "));
}
