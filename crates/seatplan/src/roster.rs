//! Reading a class list: an Excel file (.xlsx), a CSV/TSV file in any Korean encoding, a
//! range pasted from a spreadsheet (tab-separated), or one name per line.
//!
//! Columns are found by their heading (이름, 성별, 수준, 번호, ...) or, without headings,
//! by what they hold (남/여, small whole numbers, names). Scores become three levels
//! (상/중/하) so they can be spread evenly.

use crate::problem::{Student, normalize_gender};

/// The class list as read, and how.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster {
    /// Students in file order.
    pub students: Vec<Student>,
    /// `xlsx`, `csv`, `tsv` or `lines`.
    pub format: &'static str,
    /// Sheet read (xlsx).
    pub sheet: String,
    /// The first row held headings.
    pub header: bool,
    /// Column found for each role (heading text, or `n열`): name, number, gender, level.
    pub columns: Vec<(&'static str, String)>,
    /// Notes for the teacher.
    pub warnings: Vec<String>,
}

const MAX_INPUT: usize = 8 << 20;
const MAX_ROWS: usize = 2_000;

/// Read a class list from file bytes.
pub fn read(bytes: &[u8]) -> Result<Roster, String> {
    if bytes.len() > MAX_INPUT {
        return Err("파일이 너무 커요 (명단은 8 MB까지)".into());
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err("옛 엑셀 파일(.xls)은 읽지 못해요. 엑셀에서 '다른 이름으로 저장'으로 .xlsx를 만들거나, 명단을 복사해 붙여넣어 주세요".into());
    }
    let (rows, format, sheet) = if bytes.starts_with(b"PK\x03\x04") {
        let (rows, sheet) = read_xlsx(bytes)?;
        (rows, "xlsx", sheet)
    } else {
        let text = decode(bytes);
        let (rows, f) = split_table(&text);
        (rows, f, String::new())
    };
    let mut r = interpret(rows)?;
    r.format = format;
    r.sheet = sheet;
    Ok(r)
}

/// Text in UTF-8 (with or without BOM), UTF-16 or CP949, detected.
pub fn decode(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        if !bytes.contains(&0) {
            return s.strip_prefix('\u{feff}').unwrap_or(s).to_string();
        }
    }
    let d = hanenc::detect(bytes);
    let t = hanenc::decode_as(bytes, d.encoding).text;
    t.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(t)
}

fn read_xlsx(bytes: &[u8]) -> Result<(Vec<Vec<String>>, String), String> {
    let bad = || "엑셀 파일을 열지 못했어요 (손상되었거나 암호가 걸린 파일일 수 있어요)".to_string();
    let lim = zipkit::read::Limits { max_entries: 10_000, max_central_dir: 16 << 20 };
    let ar = zipkit::read::Archive::open_with(bytes, &lim).map_err(|_| bad())?;
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for e in &ar.entries {
        let name = String::from_utf8_lossy(&e.name).into_owned();
        let wanted = name == "xl/workbook.xml"
            || name == "xl/_rels/workbook.xml.rels"
            || name == "xl/sharedStrings.xml"
            || (name.starts_with("xl/worksheets/") && name.ends_with(".xml"));
        if !wanted || e.is_dir() {
            continue;
        }
        let data = ar.extract(bytes, e, 64 << 20).map_err(|_| bad())?;
        total += data.len();
        if total > 128 << 20 {
            return Err("엑셀 파일이 너무 커요".into());
        }
        parts.push((name, data));
    }
    let refs: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    let sheets = ooxml::reader::read(&refs).map_err(|_| bad())?;
    let sheet = sheets
        .into_iter()
        .find(|s| s.rows.iter().any(|r| r.iter().any(|c| !matches!(c, ooxml::reader::Cell::Empty))))
        .ok_or("엑셀 파일에 내용이 있는 시트가 없어요")?;
    let rows = sheet
        .rows
        .iter()
        .take(MAX_ROWS)
        .map(|r| {
            r.iter()
                .map(|c| match c {
                    ooxml::reader::Cell::Empty => String::new(),
                    ooxml::reader::Cell::Text(s) | ooxml::reader::Cell::Number(s) | ooxml::reader::Cell::Error(s) => s.trim().to_string(),
                    ooxml::reader::Cell::Bool(b) => (if *b { "TRUE" } else { "FALSE" }).to_string(),
                })
                .collect()
        })
        .collect();
    Ok((rows, sheet.name))
}

/// Split text into rows of cells: tab-separated (a pasted range), comma-separated with
/// quotes (CSV), or one entry per line.
pub fn split_table(text: &str) -> (Vec<Vec<String>>, &'static str) {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(MAX_ROWS).collect();
    if lines.iter().any(|l| l.contains('\t')) {
        return (lines.iter().map(|l| l.split('\t').map(|c| unquote(c.trim())).collect()).collect(), "tsv");
    }
    if lines.iter().filter(|l| l.contains(',')).count() * 2 >= lines.len().max(1) && lines.iter().any(|l| l.contains(',')) {
        return (csv_rows(text), "csv");
    }
    // A pasted list of "번호 이름" or "이름 성별" lines: split on runs of spaces when every
    // line has the same number of words (2 or 3); else one name per line.
    let words: Vec<Vec<&str>> = lines.iter().map(|l| l.split_whitespace().collect()).collect();
    let k = words.first().map_or(0, Vec::len);
    if (2..=4).contains(&k) && words.iter().all(|w| w.len() == k) && words.iter().any(|w| w.iter().any(|x| looks_split_word(x))) {
        return (words.iter().map(|w| w.iter().map(|s| s.to_string()).collect()).collect(), "lines");
    }
    (lines.iter().map(|l| vec![l.trim().to_string()]).collect(), "lines")
}

fn looks_split_word(w: &str) -> bool {
    is_gender(w) || w.parse::<u32>().is_ok() || matches!(w, "상" | "중" | "하")
}

fn unquote(s: &str) -> String {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') { s[1..s.len() - 1].replace("\"\"", "\"") } else { s.to_string() }
}

fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
            continue;
        }
        match c {
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            ',' => row.push(std::mem::take(&mut cell).trim().to_string()),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell).trim().to_string());
                if row.iter().any(|c| !c.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
                if rows.len() >= MAX_ROWS {
                    return rows;
                }
            }
            c => cell.push(c),
        }
    }
    row.push(cell.trim().to_string());
    if row.iter().any(|c| !c.is_empty()) {
        rows.push(row);
    }
    rows
}

fn is_gender(s: &str) -> bool {
    matches!(normalize_gender(s).as_str(), "남" | "여") && s.chars().count() <= 6
}

fn heading_role(h: &str) -> Option<&'static str> {
    let h: String = h.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
    let any = |ws: &[&str]| ws.iter().any(|w| h == *w || h.contains(w));
    if any(&["이름", "성명", "학생명", "name"]) {
        Some("name")
    } else if any(&["성별", "남녀", "gender", "sex"]) {
        Some("gender")
    } else if any(&["수준", "성적", "레벨", "level", "등급", "점수", "score", "실력"]) {
        Some("level")
    } else if any(&["번호", "출석", "학번", "number", "no.", "no"]) {
        Some("number")
    } else {
        None
    }
}

fn looks_name(s: &str) -> bool {
    let n = s.chars().count();
    (1..=20).contains(&n) && s.chars().any(char::is_alphabetic) && !is_gender(s) && !matches!(s, "상" | "중" | "하")
}

/// Turn rows of cells into students.
pub fn interpret(rows: Vec<Vec<String>>) -> Result<Roster, String> {
    let rows: Vec<Vec<String>> = rows.into_iter().filter(|r| r.iter().any(|c| !c.is_empty())).collect();
    if rows.is_empty() {
        return Err("명단에 이름이 없어요".into());
    }
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    fn cell(r: &[String], c: usize) -> &str {
        r.get(c).map_or("", |s| s.as_str())
    }
    // headings
    let heads: Vec<Option<&'static str>> = (0..width).map(|c| heading_role(cell(&rows[0], c))).collect();
    let header = heads.contains(&Some("name")) || heads.iter().flatten().count() >= 2;
    let mut role: Vec<(&'static str, usize)> = Vec::new();
    let mut columns = Vec::new();
    if header {
        for (c, h) in heads.iter().enumerate() {
            if let Some(h) = h {
                if !role.iter().any(|(r, _)| r == h) {
                    role.push((h, c));
                    columns.push((*h, cell(&rows[0], c).to_string()));
                }
            }
        }
    }
    let data: &[Vec<String>] = if header { &rows[1..] } else { &rows[..] };
    let col_values = |c: usize| data.iter().map(move |r| cell(r, c)).filter(|s| !s.is_empty());
    if !header || !role.iter().any(|(r, _)| *r == "name") {
        // by content
        for c in 0..width {
            if role.iter().any(|(_, k)| *k == c) {
                continue;
            }
            let vals: Vec<&str> = col_values(c).collect();
            if vals.is_empty() {
                continue;
            }
            let share = |f: &dyn Fn(&str) -> bool| vals.iter().filter(|v| f(v)).count() * 10 >= vals.len() * 8;
            let r = if !role.iter().any(|(r, _)| *r == "gender") && share(&is_gender) {
                Some("gender")
            } else if !role.iter().any(|(r, _)| *r == "number") && share(&|v: &str| v.parse::<u32>().is_ok_and(|n| n < 1000)) {
                Some("number")
            } else if !role.iter().any(|(r, _)| *r == "level") && share(&|v: &str| matches!(v, "상" | "중" | "하" | "중상" | "중하")) {
                Some("level")
            } else if !role.iter().any(|(r, _)| *r == "name") && share(&looks_name) {
                Some("name")
            } else {
                None
            };
            if let Some(r) = r {
                role.push((r, c));
                columns.push((r, format!("{}열", c + 1)));
            }
        }
    }
    let col = |r: &str| role.iter().find(|(x, _)| *x == r).map(|(_, c)| *c);
    let Some(name_c) = col("name") else { return Err("이름이 든 열을 찾지 못했어요. 첫 줄에 '이름'이라고 적어 주세요".into()) };
    let mut students = Vec::new();
    let mut warnings = Vec::new();
    for r in data {
        let name = cell(r, name_c).trim();
        if name.is_empty() {
            continue;
        }
        students.push(Student {
            name: name.to_string(),
            number: col("number").map_or(String::new(), |c| cell(r, c).trim().to_string()),
            gender: col("gender").map_or(String::new(), |c| normalize_gender(cell(r, c))),
            level: col("level").map_or(String::new(), |c| cell(r, c).trim().to_string()),
        });
    }
    if students.is_empty() {
        return Err("명단에 이름이 없어요".into());
    }
    if students.len() > crate::problem::MAX_STUDENTS {
        return Err(format!("학생은 {}명까지 다룰 수 있어요", crate::problem::MAX_STUDENTS));
    }
    // scores -> three levels
    let scores: Vec<Option<f64>> = students.iter().map(|s| s.level.replace(',', "").parse::<f64>().ok().filter(|x| x.is_finite())).collect();
    let known: Vec<f64> = scores.iter().flatten().copied().collect();
    let mut distinct = known.clone();
    distinct.sort_by(f64::total_cmp);
    distinct.dedup();
    if known.len() == students.iter().filter(|s| !s.level.is_empty()).count() && distinct.len() > 3 {
        let mut sorted = known.clone();
        sorted.sort_by(|a, b| b.total_cmp(a));
        let k = sorted.len();
        let cut_hi = sorted[(k / 3).min(k - 1)];
        let cut_lo = sorted[((2 * k) / 3).min(k - 1)];
        for (s, sc) in students.iter_mut().zip(&scores) {
            if let Some(v) = sc {
                s.level = (if *v > cut_hi { "상" } else if *v > cut_lo { "중" } else { "하" }).to_string();
            }
        }
        warnings.push("점수를 상·중·하 세 단계로 나눠 썼어요 (원래 점수는 쓰지 않아요)".into());
    }
    let mut seen: Vec<&str> = Vec::new();
    let mut dup: Vec<&str> = Vec::new();
    for s in &students {
        if seen.contains(&s.name.as_str()) {
            if !dup.contains(&s.name.as_str()) {
                dup.push(&s.name);
            }
        } else {
            seen.push(&s.name);
        }
    }
    if !dup.is_empty() {
        warnings.push(format!("이름이 같은 학생이 있어요: {} (번호로 구별해요)", dup.join(", ")));
    }
    let odd: Vec<&str> = students.iter().filter(|s| !s.gender.is_empty() && s.gender != "남" && s.gender != "여").map(|s| s.name.as_str()).collect();
    if !odd.is_empty() && col("gender").is_some() {
        warnings.push(format!("성별을 알아보지 못한 학생: {}", odd.join(", ")));
    }
    Ok(Roster { students, format: "", sheet: String::new(), header, columns, warnings })
}
