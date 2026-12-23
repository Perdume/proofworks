//! Made-up course registrations in the shapes schools keep them, written as the files they
//! come in (CSV in CP949, .xlsx, the three kinds of .xls, a Google Forms export, a range
//! pasted from a spreadsheet).
#![allow(dead_code)]

use ooxml::{SheetOptions, Value, WorkbookWriter};

pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
}

/// (name, popularity in percent, track: 0 any, 1 science, 2 social)
pub const COURSES: &[(&str, u64, u8)] = &[
    ("물리학", 30, 1),
    ("화학", 40, 1),
    ("생명과학", 50, 1),
    ("지구과학", 35, 1),
    ("기하", 25, 1),
    ("인공지능 수학", 10, 1),
    ("경제", 25, 2),
    ("정치", 20, 2),
    ("법과 사회", 15, 2),
    ("사회와 문화", 50, 2),
    ("세계사", 20, 2),
    ("한국지리 탐구", 15, 2),
    ("윤리와 사상", 15, 2),
    ("경제 수학", 10, 0),
    ("문학과 영상", 15, 0),
    ("영미 문학 읽기", 15, 0),
    ("일본어", 25, 0),
    ("중국어", 25, 0),
    ("프로그래밍", 15, 0),
    ("미술 창작", 10, 0),
];

const SURNAMES: &[&str] = &[
    "김", "이", "박", "최", "정", "강", "조", "윤", "장", "임", "한", "오", "서", "신", "권", "황", "안", "송", "류",
    "홍",
];
const SYLLABLES: &[&str] = &[
    "민", "서", "지", "현", "준", "우", "예", "하", "도", "윤", "수", "연", "주", "은", "진", "영", "호", "성", "재",
    "혜",
];

/// One student's registration.
#[derive(Clone, Debug)]
pub struct Kid {
    pub grade: u32,
    pub class: u32,
    pub number: u32,
    pub name: String,
    pub courses: Vec<&'static str>,
}

impl Kid {
    /// 학번 as schools write it: 학년, 반 (2 digits), 번호 (2 digits).
    pub fn id(&self) -> String {
        format!("{}{:02}{:02}", self.grade, self.class, self.number)
    }
}

/// `n` second-year students in classes of 30, half leaning to science and half to social
/// studies, each choosing `choices` of the 20 electives by popularity.
pub fn kids(seed: u64, n: usize, choices: usize) -> Vec<Kid> {
    let mut rng = Rng::new(seed);
    (0..n)
        .map(|s| {
            let track = if s % 8 < 4 { 1 } else { 2 };
            let mut picked: Vec<usize> = Vec::new();
            while picked.len() < choices {
                let w: Vec<u64> = COURSES
                    .iter()
                    .enumerate()
                    .map(|(c, &(_, p, t))| {
                        if picked.contains(&c) {
                            0
                        } else if t == 0 || t == track {
                            p * 2
                        } else {
                            p / 2
                        }
                    })
                    .collect();
                let mut r = rng.below(w.iter().sum());
                let mut c = 0;
                while r >= w[c] {
                    r -= w[c];
                    c += 1;
                }
                picked.push(c);
            }
            let name = format!(
                "{}{}{}",
                SURNAMES[rng.below(SURNAMES.len() as u64) as usize],
                SYLLABLES[rng.below(SYLLABLES.len() as u64) as usize],
                SYLLABLES[rng.below(SYLLABLES.len() as u64) as usize]
            );
            Kid {
                grade: 2,
                class: (s / 30 + 1) as u32,
                number: (s % 30 + 1) as u32,
                name,
                courses: picked.iter().map(|&c| COURSES[c].0).collect(),
            }
        })
        .collect()
}

/// Courses in the order of `COURSES`, those somebody chose.
pub fn chosen(kids: &[Kid]) -> Vec<&'static str> {
    COURSES.iter().map(|c| c.0).filter(|c| kids.iter().any(|k| k.courses.contains(c))).collect()
}

fn s(x: impl ToString) -> String {
    x.to_string()
}

/// A column per course (학년, 반, 번호, 이름, then courses), `mark` where chosen, above a
/// title row and a blank row as school forms have.
pub fn marks_rows(kids: &[Kid], mark: &str) -> Vec<Vec<String>> {
    let cs = chosen(kids);
    let mut rows = vec![vec![s("2027학년도 2학년 선택과목 수강신청 결과")], vec![]];
    let mut head = vec![s("학년"), s("반"), s("번호"), s("이름")];
    head.extend(cs.iter().map(s));
    rows.push(head);
    for k in kids {
        let mut r = vec![s(k.grade), s(k.class), s(k.number), k.name.clone()];
        r.extend(cs.iter().map(|c| if k.courses.contains(c) { s(mark) } else { String::new() }));
        rows.push(r);
    }
    rows
}

/// Course names in the cells: 학번, 이름, 선택1..선택N, 비고.
pub fn names_rows(kids: &[Kid]) -> Vec<Vec<String>> {
    let most = kids.iter().map(|k| k.courses.len()).max().unwrap_or(0);
    let mut head = vec![s("학번"), s("이름")];
    head.extend((1..=most).map(|i| format!("선택{i}")));
    head.push(s("비고"));
    let mut rows = vec![head];
    for k in kids {
        let mut r = vec![k.id(), k.name.clone()];
        r.extend(k.courses.iter().map(s));
        r.resize(2 + most, String::new());
        r.push(String::new());
        rows.push(r);
    }
    rows
}

/// A row per choice: 학번, 이름, 과목명.
pub fn long_rows(kids: &[Kid]) -> Vec<Vec<String>> {
    let mut rows = vec![vec![s("학번"), s("성명"), s("과목명")]];
    for k in kids {
        for c in &k.courses {
            rows.push(vec![k.id(), k.name.clone(), s(c)]);
        }
    }
    rows
}

/// A Google Forms export: 타임스탬프, 이메일 주소, 학번, 이름, and the checkbox answer.
pub fn forms_rows(kids: &[Kid]) -> Vec<Vec<String>> {
    let mut rows = vec![vec![s("타임스탬프"), s("이메일 주소"), s("학번"), s("이름"), s("선택 과목을 모두 고르세요")]];
    for (i, k) in kids.iter().enumerate() {
        rows.push(vec![
            format!("2026. 12. {}. 오후 3:{:02}:00", 1 + i % 20, i % 60),
            format!("s{}@school.example", k.id()),
            k.id(),
            k.name.clone(),
            k.courses.join(", "),
        ]);
    }
    rows
}

fn quote(cell: &str, sep: char) -> String {
    if cell.contains(sep) || cell.contains('"') || cell.contains('\n') {
        format!("\"{}\"", cell.replace('"', "\"\""))
    } else {
        cell.to_string()
    }
}

pub fn csv(rows: &[Vec<String>]) -> String {
    rows.iter().map(|r| r.iter().map(|c| quote(c, ',')).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("\r\n")
        + "\r\n"
}

pub fn tsv(rows: &[Vec<String>]) -> String {
    rows.iter().map(|r| r.iter().map(|c| quote(c, '\t')).collect::<Vec<_>>().join("\t")).collect::<Vec<_>>().join("\n")
}

pub fn cp949(text: &str) -> Vec<u8> {
    hanenc::cp949::encode(text, hanenc::cp949::Fallback::Question).bytes
}

/// An `.xlsx` with one sheet (numbers as numbers).
pub fn xlsx(rows: &[Vec<String>]) -> Vec<u8> {
    let mut w = WorkbookWriter::new();
    w.start_sheet("수강신청", SheetOptions::default());
    for r in rows {
        let cells: Vec<Value<'_>> = r
            .iter()
            .map(|c| {
                if !c.is_empty() && c.len() < 9 && c.bytes().all(|b| b.is_ascii_digit()) {
                    Value::Number(c)
                } else if c.is_empty() {
                    Value::Empty
                } else {
                    Value::Text(c)
                }
            })
            .collect();
        w.push_row(&cells);
    }
    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(6), ..Default::default() };
    for part in &pkg.parts {
        z.add_file(part.name.as_bytes(), &part.data, &fo).unwrap();
    }
    z.finish(b"")
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// An HTML table saved as `.xls`, as NEIS-style systems hand them out.
pub fn html_xls(rows: &[Vec<String>]) -> Vec<u8> {
    let mut h = String::from(
        "<html xmlns:x=\"urn:schemas-microsoft-com:office:excel\"><head><meta charset=\"utf-8\"></head><body><table border=1>\n",
    );
    for r in rows {
        h.push_str("<tr>");
        for c in r {
            h.push_str(&format!("<td>{}</td>", esc(c)));
        }
        h.push_str("</tr>\n");
    }
    h.push_str("</table></body></html>\n");
    h.into_bytes()
}

/// Excel 2003 XML saved as `.xls`.
pub fn xml2003_xls(rows: &[Vec<String>]) -> Vec<u8> {
    let mut h = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<?mso-application progid=\"Excel.Sheet\"?>\n<Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\"><Worksheet ss:Name=\"Sheet1\"><Table>\n",
    );
    for r in rows {
        h.push_str("<Row>");
        for c in r {
            h.push_str(&format!("<Cell><Data ss:Type=\"String\">{}</Data></Cell>", esc(c)));
        }
        h.push_str("</Row>\n");
    }
    h.push_str("</Table></Worksheet></Workbook>\n");
    h.into_bytes()
}

fn rec(out: &mut Vec<u8>, typ: u16, data: &[u8]) {
    out.extend(typ.to_le_bytes());
    out.extend((data.len() as u16).to_le_bytes());
    out.extend(data);
}

fn bof(out: &mut Vec<u8>, dt: u16) {
    let mut d = vec![0x00, 0x06];
    d.extend(dt.to_le_bytes());
    d.extend([0u8; 12]);
    rec(out, 0x0809, &d);
}

fn xl_str(s: &str, cch8: bool) -> Vec<u8> {
    let wide = !s.is_ascii();
    let units: Vec<u16> = s.encode_utf16().collect();
    let mut d = if cch8 { vec![units.len() as u8] } else { (units.len() as u16).to_le_bytes().to_vec() };
    d.push(u8::from(wide));
    if wide {
        for u in units {
            d.extend(u.to_le_bytes());
        }
    } else {
        d.extend(s.bytes());
    }
    d
}

/// A binary Excel 97-2003 workbook (BIFF8 in a compound file), every cell a string.
pub fn biff_xls(rows: &[Vec<String>]) -> Vec<u8> {
    let mut strings: Vec<String> = Vec::new();
    let mut index = std::collections::HashMap::new();
    for r in rows {
        for c in r {
            if !c.is_empty() && !index.contains_key(c) {
                index.insert(c.clone(), strings.len() as u32);
                strings.push(c.clone());
            }
        }
    }
    let mut g = Vec::new();
    bof(&mut g, 0x0005);
    rec(&mut g, 0x0042, &1200u16.to_le_bytes());
    for _ in 0..16 {
        rec(&mut g, 0x00E0, &[0u8; 20]);
    }
    let bs_at = g.len();
    let mut bs = vec![0u8; 6];
    bs.extend(xl_str("수강신청", true));
    rec(&mut g, 0x0085, &bs);
    let mut sst = Vec::new();
    sst.extend((strings.len() as u32).to_le_bytes());
    sst.extend((strings.len() as u32).to_le_bytes());
    let mut first = true;
    for st in &strings {
        let b = xl_str(st, false);
        if sst.len() + b.len() > 8224 {
            rec(&mut g, if first { 0x00FC } else { 0x003C }, &sst);
            first = false;
            sst.clear();
        }
        sst.extend(b);
    }
    rec(&mut g, if first { 0x00FC } else { 0x003C }, &sst);
    rec(&mut g, 0x000A, &[]);
    let pos = g.len() as u32;
    g[bs_at + 4..bs_at + 8].copy_from_slice(&pos.to_le_bytes());
    bof(&mut g, 0x0010);
    for (ri, r) in rows.iter().enumerate() {
        for (ci, c) in r.iter().enumerate() {
            if c.is_empty() {
                continue;
            }
            let mut d = (ri as u16).to_le_bytes().to_vec();
            d.extend((ci as u16).to_le_bytes());
            d.extend(15u16.to_le_bytes());
            d.extend(index[c].to_le_bytes());
            rec(&mut g, 0x00FD, &d);
        }
    }
    rec(&mut g, 0x000A, &[]);
    cfbkit::write(&[("Workbook", g)]).unwrap()
}

/// A project for the made-up school: `blocks` blocks of `rooms` rooms, sections of 5 to 28.
pub fn project_for(kids: &[Kid], blocks: usize, rooms: u32) -> blockplan::project::Project {
    let t = blockplan::table::read(csv(&names_rows(kids)).as_bytes()).unwrap();
    let reg = blockplan::import::import(&t.rows).unwrap();
    let o = blockplan::project::DraftOptions {
        blocks: Some(blocks),
        rooms: Some(rooms),
        max: Some(28),
        min: 5,
        title: String::from("2027학년도 2학년 선택과목"),
    };
    blockplan::project::draft(&reg, &o).unwrap()
}
