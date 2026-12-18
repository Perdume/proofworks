//! No input makes mailmerge panic, and a few properties hold on any input:
//! - every fixture list cut at 40 lengths and bit-flipped 40 times;
//! - 300 random templates (fields, particles, braces, emoji, invisible characters) over
//!   every fixture list, by text and by e-mail, with and without --fix-josa: a message's
//!   byte count is its text's, and the offered fixed template has no one-form particle
//!   after a field and, for texts, nothing a phone cannot show;
//! - 200 random pasted tables;
//! - a list of 10,000 people merges and both files are written quickly.

use std::fs;
use std::path::Path;
use std::time::Instant;

use mailmerge::{Channel, Options, Target, findings, measure, merge, read, report_rest, template, write};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn fixture_inputs() -> Vec<(String, Vec<u8>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("data");
    let mut out = Vec::new();
    let mut dirs: Vec<_> = fs::read_dir(root).unwrap().map(|e| e.unwrap().path()).collect();
    dirs.sort();
    for d in dirs {
        for f in fs::read_dir(d.join("in")).unwrap() {
            let p = f.unwrap().path();
            out.push((p.file_name().unwrap().to_string_lossy().into_owned(), fs::read(&p).unwrap()));
        }
    }
    assert_eq!(out.len(), 7);
    out
}

fn run(book: &read::Book, opts: &Options) {
    let list = read::list(book, opts.sheet, opts.header_row);
    let m = merge(&list, opts);
    assert_eq!(m.messages.len(), list.rows.len());
    for msg in &m.messages {
        assert_eq!(msg.bytes, measure::bytes_of(&msg.text), "{:?}", msg.text);
    }
    if let Some(fixed) = &m.fixed_template {
        if !opts.fix_josa {
            assert!(template::parse(fixed).bare().is_empty(), "{:?} -> {fixed:?}", opts.template);
        }
        if opts.channel == Channel::Sms {
            let ms = measure::measure(fixed);
            assert!(ms.emoji.is_empty() && ms.unencodable.is_empty(), "{:?} -> {fixed:?}", opts.template);
        }
    }
    let _ = findings(&m);
    let _ = report_rest(book, &list, &m, 3);
    for t in [Target::Xlsx, Target::Csv] {
        assert!(!write(book, &list, &m, t).bytes.is_empty());
    }
}

#[test]
fn cut_and_flipped_lists_do_not_panic() {
    let opts = Options {
        template: String::from("{이름}이/가 {값}(으)로 {학생|손님}은/는 {없음}"),
        ..Options::default()
    };
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for (name, bytes) in fixture_inputs() {
        for k in 0..40 {
            if let Ok(book) = read::read(&name, &bytes[..bytes.len() * k / 40]) {
                run(&book, &opts);
            }
        }
        for _ in 0..40 {
            let mut b = bytes.clone();
            let i = rng.below(b.len());
            b[i] ^= 1 << rng.below(8);
            if let Ok(book) = read::read(&name, &b) {
                run(&book, &opts);
            }
        }
    }
}

const PIECES: &[&str] = &[
    "{",
    "}",
    "{{",
    "}}",
    "|",
    "{이름",
    "{이름}",
    "{학생}",
    "{값}",
    "{포인트}",
    "{없는 열}",
    "{이름|손님}",
    "{ 값 |}",
    "이/가",
    "을/를",
    "(으)로",
    "와/과",
    "(이)나",
    "은",
    "는",
    "이",
    "로",
    "으로",
    " ",
    "\n",
    "\r\n",
    "가",
    "똠",
    "🎉",
    "❤\u{FE0F}",
    "👨\u{200D}👩\u{200D}👧",
    "🇰🇷",
    "\u{a0}",
    "–",
    "\u{200B}",
    "a",
    "Z",
    "3",
    ",",
    ".",
    "(",
    ")",
    "‘",
    "’",
    "\u{0}",
    "\u{FEFF}",
    "님",
    "께서",
];

#[test]
fn random_templates_keep_their_properties() {
    let books: Vec<read::Book> = fixture_inputs().iter().map(|(n, b)| read::read(n, b).unwrap()).collect();
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for i in 0..300 {
        let mut t = String::new();
        for _ in 0..rng.below(30) {
            t.push_str(PIECES[rng.below(PIECES.len())]);
        }
        let opts = Options {
            template: t.clone(),
            subject: if i % 3 == 0 { t.chars().rev().collect() } else { String::new() },
            channel: if i % 4 == 0 { Channel::Email } else { Channel::Sms },
            fix_josa: i % 2 == 1,
            ..Options::default()
        };
        run(&books[i % books.len()], &opts);
    }
}

#[test]
fn random_pasted_tables_do_not_panic() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let cells = ["이름", "휴대폰", "김민수", "010-1234-5678", "\t", "\n", "\r\n", ",", "\"", ";", "", "3", "🎉", "a"];
    let opts = Options { template: String::from("{이름}님 {휴대폰}이/가"), ..Options::default() };
    for _ in 0..200 {
        let mut s = String::new();
        for _ in 0..rng.below(60) {
            s.push_str(cells[rng.below(cells.len())]);
        }
        run(&read::read_pasted(&s), &opts);
    }
}

#[test]
fn ten_thousand_people_are_quick() {
    let family = ["김", "이", "박", "최", "정", "강", "조", "윤", "장", "임"];
    let given = ["민수", "서연", "하늘", "지우", "한별", "도윤", "Smith", "은", "솔", "준"];
    let mut csv = String::from("이름,휴대폰,금액,메모\n");
    for i in 0..10_000 {
        csv.push_str(&format!(
            "{}{},010-{:04}-{:04},\"{}\",메모 {}\n",
            family[i % 10],
            given[(i / 10) % 10],
            i / 100,
            i,
            (i * 1_000)
                .to_string()
                .as_bytes()
                .rchunks(3)
                .rev()
                .map(|c| std::str::from_utf8(c).unwrap())
                .collect::<Vec<_>>()
                .join(","),
            i
        ));
    }
    let start = Instant::now();
    let book = read::read("큰 명단.csv", csv.as_bytes()).unwrap();
    let opts = Options {
        template: String::from(
            "{이름}님, {금액}원이 들어왔어요. {이름}이/가 보낸 메모: {메모}. 남은 돈은 {금액}(으)로 써요.",
        ),
        ..Options::default()
    };
    let list = read::list(&book, None, None);
    let m = merge(&list, &opts);
    assert_eq!(m.messages.len(), 10_000);
    let xlsx = write(&book, &list, &m, Target::Xlsx);
    let csv_out = write(&book, &list, &m, Target::Csv);
    let took = start.elapsed();
    assert!(xlsx.bytes.len() > 100_000 && csv_out.bytes.len() > 100_000);
    assert!(took.as_secs_f64() < 10.0, "10,000 people took {took:?}");
    eprintln!("mailmerge: 10,000 people merged and written in {:.2} s", took.as_secs_f64());
}
