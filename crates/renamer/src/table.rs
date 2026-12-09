//! Tables people bring: an `.xlsx` (through xlsxread) or CSV/TSV text in
//! UTF-8, UTF-16 or CP949 (through hanenc, for a CSV that Korean Excel saved),
//! read into rows of cell text, and turned into
//!
//! - a roster ([`roster`]): the header row may sit under a title row
//!   (`2학년 3반 명렬표`), so the first of the first ten rows that names a
//!   `학번`/`이름` column is taken as the header;
//! - old → new pairs for fname's `map` rule ([`pairs`]): the first two filled
//!   columns, a header row left out, and an old name written without its
//!   extension (`보고서 최종(1)` in a list typed by hand) widened to the one
//!   file in the folder with that stem.

use fname::roster::{Roster, parse_table};

/// Most rows read from one table.
pub const MAX_ROWS: usize = 20_000;
/// Largest table file accepted.
pub const MAX_INPUT: usize = 16 << 20;

/// A table read from a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// Rows of trimmed cell text, blank rows left out.
    pub rows: Vec<Vec<String>>,
    /// `xlsx`, `csv` or `tsv`.
    pub format: &'static str,
    /// The sheet read (xlsx) or empty.
    pub sheet: String,
    /// The text encoding (csv/tsv) or empty.
    pub encoding: String,
    /// Plain-language notes (first sheet only, rows cut).
    pub warnings: Vec<String>,
}

/// Text in UTF-8 (with or without BOM), UTF-16 or CP949, detected.
pub fn decode(bytes: &[u8]) -> (String, String) {
    if let Ok(s) = std::str::from_utf8(bytes) {
        if !bytes.contains(&0) {
            return (s.strip_prefix('\u{feff}').unwrap_or(s).to_string(), "utf-8".into());
        }
    }
    let d = hanenc::detect(bytes);
    let t = hanenc::decode_as(bytes, d.encoding).text;
    (t.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(t), d.encoding.name().into())
}

fn open_xlsx(bytes: &[u8]) -> Result<xlsxread::Workbook, String> {
    let bad = || "엑셀 파일을 열지 못했어요 (손상되었거나 암호가 걸린 파일일 수 있어요)".to_string();
    let ar = zipkit::read::Archive::open(bytes).map_err(|_| bad())?;
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for e in &ar.entries {
        if e.is_dir() {
            continue;
        }
        let name = String::from_utf8_lossy(&e.name).trim_start_matches('/').to_string();
        if !(name.ends_with(".xml") || name.ends_with(".rels")) || name.starts_with("xl/media/") {
            continue;
        }
        let data = ar.extract(bytes, e, (128usize << 20).saturating_sub(total)).map_err(|_| bad())?;
        total += data.len();
        parts.push((name, data));
    }
    let get = |n: &str| parts.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_slice());
    if get("xl/workbook.xml").is_none() {
        return Err("엑셀 통합 문서(.xlsx)가 아닌 압축 파일이에요".into());
    }
    xlsxread::Workbook::open(&get).map_err(|_| bad())
}

/// Read a table file: `.xlsx` (first visible sheet with content) or CSV/TSV text.
pub fn read(bytes: &[u8]) -> Result<Table, String> {
    if bytes.len() > MAX_INPUT {
        return Err("표 파일이 너무 커요 (16 MB까지)".into());
    }
    if bytes.starts_with(b"\xD0\xCF\x11\xE0") {
        return Err("예전 엑셀 파일(.xls)은 읽지 못해요. 엑셀에서 '다른 이름으로 저장' → 'Excel 통합 문서(.xlsx)'나 CSV로 저장해 넣어 주세요".into());
    }
    let mut warnings = Vec::new();
    let (mut rows, format, sheet, encoding) = if bytes.starts_with(b"PK\x03\x04") {
        let wb = open_xlsx(bytes)?;
        let mut found: Option<(String, Vec<Vec<String>>)> = None;
        for info in wb.sheets() {
            if info.state != xlsxread::SheetState::Visible {
                continue;
            }
            let t = wb.read(info.index).map_err(|_| format!("'{}' 시트를 읽지 못했어요", info.name))?;
            let rows: Vec<Vec<String>> = t
                .rows
                .into_iter()
                .map(|r| r.into_iter().map(|c| c.display.trim().to_string()).collect::<Vec<_>>())
                .filter(|r: &Vec<String>| r.iter().any(|c| !c.is_empty()))
                .collect();
            if rows.is_empty() {
                continue;
            }
            if found.is_none() {
                found = Some((info.name.clone(), rows));
            } else {
                warnings.push(format!("시트가 여럿이라 첫 시트만 읽었어요 ('{}'는 읽지 않음)", info.name));
            }
        }
        let (sheet, rows) = found.ok_or("엑셀 파일에 내용이 있는 시트가 없어요")?;
        (rows, "xlsx", sheet, String::new())
    } else {
        let (text, enc) = decode(bytes);
        let tsv = text.lines().next().is_some_and(|l| l.contains('\t'));
        let rows: Vec<Vec<String>> = parse_table(&text)
            .into_iter()
            .map(|r| r.into_iter().map(|c| c.trim().to_string()).collect::<Vec<_>>())
            .filter(|r: &Vec<String>| r.iter().any(|c| !c.is_empty()))
            .collect();
        if rows.is_empty() {
            return Err("표에 내용이 없어요".into());
        }
        (rows, if tsv { "tsv" } else { "csv" }, String::new(), enc)
    };
    if rows.len() > MAX_ROWS {
        rows.truncate(MAX_ROWS);
        warnings.push(format!("앞의 {MAX_ROWS}줄만 읽었어요"));
    }
    Ok(Table { rows, format, sheet, encoding, warnings })
}

/// Read pasted text (cells copied from Excel are tab-separated) as a table.
pub fn from_text(text: &str) -> Result<Table, String> {
    read(text.as_bytes())
}

fn is_header_word(c: &str) -> bool {
    matches!(c.trim().to_lowercase().as_str(), "학번" | "id" | "번호표" | "사번" | "이름" | "성명" | "name")
}

/// Template placeholders fname fills itself (`{번호}` is the file's place in name order, not
/// a roster column; crates/fname/src/plan.rs `BUILTIN`).
pub const BUILTIN: &[&str] = &[
    "원래이름",
    "original",
    "현재이름",
    "current",
    "번호",
    "n",
    "날짜",
    "date",
    "찍은날짜",
    "taken",
    "수정날짜",
    "modified",
    "확장자",
    "ext",
];

/// A roster read from a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterTable {
    /// The people.
    pub roster: Roster,
    /// The header row, if one was found.
    pub header: Option<usize>,
    /// Columns renamed because fname fills a placeholder of that name itself: `(column, field)`.
    /// A class list's `번호` (attendance number) becomes `출석번호`, so `{출석번호}` is the
    /// student's number while `{번호}` stays the file's place in name order.
    pub renamed: Vec<(String, String)>,
}

/// A roster from table rows: rows above the header (a title such as `2학년 3반 명렬표`) are
/// dropped when one of the first ten rows names a `학번`/`이름` column.
pub fn roster(rows: &[Vec<String>]) -> RosterTable {
    let header = rows.iter().take(10).position(|r| r.iter().any(|c| is_header_word(c)));
    let mut r = Roster::from_rows(&rows[header.unwrap_or(0)..]);
    let mut renamed: Vec<(String, String)> = Vec::new();
    for p in &mut r.people {
        for (k, _) in &mut p.fields {
            if BUILTIN.contains(&k.as_str()) {
                let to = if k == "번호" { String::from("출석번호") } else { format!("{k}열") };
                if !renamed.iter().any(|(a, _)| a == k) {
                    renamed.push((k.clone(), to.clone()));
                }
                *k = to;
            }
        }
    }
    RosterTable { roster: r, header, renamed }
}

fn is_pair_header(a: &str, b: &str) -> bool {
    const OLD: &[&str] = &[
        "옛 이름",
        "옛이름",
        "지금 이름",
        "현재 이름",
        "원래 이름",
        "원본",
        "원본 이름",
        "기존",
        "기존 이름",
        "기존 파일명",
        "파일명",
        "파일 이름",
        "이전",
        "이전 이름",
        "old",
        "from",
        "old name",
        "source",
    ];
    const NEW: &[&str] = &[
        "새 이름",
        "새이름",
        "바꿀 이름",
        "변경 이름",
        "변경",
        "변경 후",
        "새 파일명",
        "바꿀 파일명",
        "new",
        "to",
        "new name",
        "target",
    ];
    let a = a.trim().to_lowercase();
    let b = b.trim().to_lowercase();
    OLD.contains(&a.as_str()) || NEW.contains(&b.as_str())
}

/// Old → new pairs from table rows, for fname's `map` rule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pairs {
    /// `(old, new)` in table order.
    pub pairs: Vec<(String, String)>,
    /// The first row was a header and was left out.
    pub header: bool,
    /// Rows whose old name was written without its extension and was widened to the one
    /// file with that stem: `(row, written, file name)`.
    pub widened: Vec<(usize, String, String)>,
    /// Rows left out: `(row, reason)`.
    pub skipped: Vec<(usize, String)>,
}

/// The first two columns with content as old → new pairs. `names` are the files in the
/// folder: an old name that is not one of them but is the stem of exactly one is widened.
pub fn pairs(rows: &[Vec<String>], names: &[String]) -> Pairs {
    let mut out = Pairs::default();
    // the first two columns that hold anything
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let cols: Vec<usize> =
        (0..width).filter(|&c| rows.iter().any(|r| r.get(c).is_some_and(|x| !x.is_empty()))).take(2).collect();
    if cols.len() < 2 {
        if !rows.is_empty() {
            out.skipped.push((0, "옛 이름과 새 이름, 두 열이 필요해요".into()));
        }
        return out;
    }
    let cell = |r: &Vec<String>, c: usize| r.get(c).map_or(String::new(), |s| s.trim().to_string());
    let nfc_names: Vec<String> = names.iter().map(|n| fname::nfc(n)).collect();
    for (i, r) in rows.iter().enumerate() {
        let (a, b) = (cell(r, cols[0]), cell(r, cols[1]));
        if i == 0 && is_pair_header(&a, &b) {
            out.header = true;
            continue;
        }
        if a.is_empty() && b.is_empty() {
            continue;
        }
        if a.is_empty() || b.is_empty() {
            out.skipped.push((
                i,
                if a.is_empty() {
                    "옛 이름이 비어 있어요".into()
                } else {
                    "새 이름이 비어 있어요".into()
                },
            ));
            continue;
        }
        let na = fname::nfc(&a);
        let mut old = a.clone();
        if !names.is_empty() && !nfc_names.contains(&na) {
            let with_stem: Vec<usize> = (0..names.len())
                .filter(|&k| fname::split_ext(&nfc_names[k]).0 == na && !fname::split_ext(&nfc_names[k]).1.is_empty())
                .collect();
            if with_stem.len() == 1 {
                old = names[with_stem[0]].clone();
                out.widened.push((i, a.clone(), old.clone()));
            }
        }
        out.pairs.push((old, b));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(t: &str) -> Vec<Vec<String>> {
        read(t.as_bytes()).unwrap().rows
    }

    #[test]
    fn roster_under_a_title() {
        let r = rows("2학년 3반 명렬표\n번호,학번,성명\n1,20301,김하나\n2,20302,이두리\n");
        let t = roster(&r);
        assert_eq!(t.header, Some(1));
        let ro = t.roster;
        assert_eq!(ro.people.len(), 2);
        assert_eq!(ro.people[1].name, "이두리");
        assert_eq!(ro.people[1].id, "20302");
        // `{번호}` is fname's file number: the column is read as 출석번호
        assert_eq!(ro.people[1].get("출석번호"), Some("2"));
        assert_eq!(t.renamed, [("번호".to_string(), "출석번호".to_string())]);
    }

    #[test]
    fn pairs_header_and_stems() {
        let names: Vec<String> = ["보고서 최종(1).hwp", "사진.jpg", "사진.png"].iter().map(|s| s.to_string()).collect();
        let r = rows("옛 이름\t새 이름\n보고서 최종(1)\t10201_홍길동\n사진\t풍경\n\t빈칸\n");
        let p = pairs(&r, &names);
        assert!(p.header);
        assert_eq!(
            p.pairs,
            [("보고서 최종(1).hwp".to_string(), "10201_홍길동".to_string()), ("사진".into(), "풍경".into())]
        );
        assert_eq!(p.widened.len(), 1); // 사진 has two files with that stem: not widened
        assert_eq!(p.skipped.len(), 1);
    }

    #[test]
    fn cp949_csv() {
        // "옛,새\r\na.txt,가.txt" in CP949
        let mut b = Vec::new();
        b.extend_from_slice(&[0xBF, 0xBE, b',', 0xBB, 0xF5, b'\r', b'\n']);
        b.extend_from_slice(b"a.txt,");
        b.extend_from_slice(&[0xB0, 0xA1]);
        b.extend_from_slice(b".txt\r\n");
        let t = read(&b).unwrap();
        assert_eq!(t.encoding, "cp949");
        assert_eq!(t.rows[1], ["a.txt", "가.txt"]);
    }

    #[test]
    fn xls_refused() {
        assert!(read(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1").unwrap_err().contains(".xls"));
    }
}
