//! Pasted chats (5회차 P15): how many pasted message lines the doubt marks
//! cover (recall), and how many real messages they mark (false marks).
//!
//! Recall and false-mark ceilings are recorded in tests/data/paste-limits.tsv;
//! the test fails when recall drops below or false marks rise above them.
//! KAKAOLOG_PASTE_WRITE=1 prints the measured table in that file's format.

use kakaolog::synth::{Options, Paste, synth};
use kakaolog::{Format, Reason, parse};
use std::collections::{BTreeMap, HashSet};

const MESSAGES: usize = 20_000;
const RATE: u32 = 10; // 1% of messages, as P15

struct Row {
    fakes: usize,
    caught: usize,
    real: usize,
    false_marks: usize,
    by_reason: BTreeMap<&'static str, usize>,
    false_by_reason: BTreeMap<&'static str, usize>,
}

fn measure(f: Format, paste: Paste, seed: u64) -> Row {
    let o = Options {
        format: f,
        messages: MESSAGES,
        seed,
        paste,
        rate_permille: if paste == Paste::None { 0 } else { RATE },
    };
    let s = synth(&o);
    let (text, first) = s.render();
    let fake: HashSet<u32> = s.fake_lines(&first).into_iter().collect();
    let chat = parse(text.as_bytes());
    assert_eq!(chat.format, f);
    let mut row = Row {
        fakes: fake.len(),
        caught: 0,
        real: 0,
        false_marks: 0,
        by_reason: BTreeMap::new(),
        false_by_reason: BTreeMap::new(),
    };
    let mut parsed_fakes = 0;
    for m in &chat.messages {
        if fake.contains(&m.line_no) {
            parsed_fakes += 1;
            if let Some(d) = m.doubt {
                row.caught += 1;
                for r in d.iter() {
                    *row.by_reason.entry(r.id()).or_default() += 1;
                }
            }
        } else {
            row.real += 1;
            if let Some(d) = m.doubt {
                row.false_marks += 1;
                for r in d.iter() {
                    *row.false_by_reason.entry(r.id()).or_default() += 1;
                }
            }
        }
    }
    // Every pasted line is read as a message: that is the ambiguity.
    assert_eq!(
        parsed_fakes,
        fake.len(),
        "{f:?} {paste:?}: pasted lines not read as messages"
    );
    row
}

fn limits() -> BTreeMap<(String, String), (f64, f64)> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/paste-limits.tsv"
    ))
    .unwrap_or_default();
    let mut out = BTreeMap::new();
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
    {
        let c: Vec<&str> = line.split('\t').collect();
        out.insert(
            (c[0].to_string(), c[1].to_string()),
            (c[2].parse().unwrap(), c[3].parse().unwrap()),
        );
    }
    out
}

#[test]
fn paste_recall_and_false_marks() {
    let lim = limits();
    let write = std::env::var("KAKAOLOG_PASTE_WRITE").is_ok();
    let mut failures = Vec::new();
    let mut table = Vec::new();
    let mut totals: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let (mut fm_mobile, mut fm_pc, mut fm_pc_no_divider) = (0f64, 0f64, 0f64);
    for f in Format::TXT {
        for paste in [Paste::None, Paste::Quote, Paste::Block, Paste::SameMinute] {
            let r = measure(f, paste, 11);
            let recall = if r.fakes == 0 {
                100.0
            } else {
                100.0 * r.caught as f64 / r.fakes as f64
            };
            let fm = 100.0 * r.false_marks as f64 / r.real as f64;
            let reasons: Vec<String> = r
                .by_reason
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            let freasons: Vec<String> = r
                .false_by_reason
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            println!(
                "paste: {:<14} {:<11} pasted {:>4} marked {:>4} recall {:>6.2}%  real {:>5} false marks {:>3} ({:.3}%)  [{}] false [{}]",
                f.id(),
                paste.id(),
                r.fakes,
                r.caught,
                recall,
                r.real,
                r.false_marks,
                fm,
                reasons.join(" "),
                freasons.join(" ")
            );
            if f.dated_lines() {
                fm_mobile = fm_mobile.max(fm);
            } else {
                fm_pc = fm_pc.max(fm);
                if paste != Paste::Block {
                    fm_pc_no_divider = fm_pc_no_divider.max(fm);
                }
            }
            let t = totals.entry(paste.id()).or_default();
            t.0 += r.fakes;
            t.1 += r.caught;
            table.push(format!(
                "{}\t{}\t{:.2}\t{:.3}",
                f.id(),
                paste.id(),
                (recall - 0.005).max(0.0),
                fm + 0.0005
            ));
            if let Some(&(min_recall, max_fm)) =
                lim.get(&(f.id().to_string(), paste.id().to_string()))
            {
                if recall + 1e-9 < min_recall || fm > max_fm + 1e-9 {
                    failures.push(format!("{} {}: recall {recall:.2}% (floor {min_recall}), false marks {fm:.3}% (ceiling {max_fm})", f.id(), paste.id()));
                }
            } else if !write {
                failures.push(format!("{} {}: no limit recorded", f.id(), paste.id()));
            }
        }
    }
    for (p, (n, c)) in &totals {
        if *n > 0 {
            println!(
                "paste: all txt formats {p:<11} recall {:.2}% ({c} of {n} pasted lines marked)",
                100.0 * *c as f64 / *n as f64
            );
        }
    }
    println!(
        "paste: all txt formats false marks: mobile formats at most {fm_mobile:.3}%, PC at most {fm_pc_no_divider:.3}% ({fm_pc:.3}% with pasted day dividers)"
    );
    if write {
        println!("# format\tpaste\tmin recall %\tmax false marks %");
        for l in &table {
            println!("{l}");
        }
    }
    assert!(
        failures.is_empty(),
        "paste limits:\n{}",
        failures.join("\n")
    );
}

#[test]
fn csv_pastes_stay_inside_quotes() {
    // The CSV export quotes fields, so a pasted chat cannot become a row.
    let s = synth(&Options::new(Format::Csv, 2000, 5));
    let mut msgs = s.msgs.clone();
    let line = kakaolog::render_line(Format::PcKo, &msgs[3]);
    msgs[10].text = format!("아래 봐\n{line}\n\"따옴표\", 쉼표");
    let text = kakaolog::render(Format::Csv, None, None, &msgs);
    let chat = parse(text.as_bytes());
    assert_eq!(chat.messages.len(), msgs.len());
    assert_eq!(chat.messages[10].text, msgs[10].text);
    assert!(chat.messages.iter().all(|m| m.doubt.is_none()));
    let _ = Reason::ALL;
    println!("paste: csv keeps a pasted chat inside its quoted field (no extra rows, no marks)");
}
