//! The result workbook: one row per file (and per member of an archive), with
//! the values masked, so the result can be kept or handed on without
//! becoming a personal-data file itself.

use crate::json::{self, Json};
use ooxml::{SheetOptions, Value, WorkbookWriter};

/// Column headers.
pub const HEADER: [&str; 9] =
    ["경로", "형식", "결과", "확실", "확인 필요", "찾은 개인정보", "예 (가린 값)", "찾은 곳", "메모"];

fn s<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).and_then(Json::as_str).unwrap_or("")
}

fn n(j: &Json, k: &str) -> usize {
    j.get(k).and_then(Json::as_usize).unwrap_or(0)
}

fn arr<'a>(j: &'a Json, k: &str) -> &'a [Json] {
    j.get(k).and_then(Json::as_arr).unwrap_or(&[])
}

fn result_word(j: &Json) -> &'static str {
    match s(j, "status") {
        "unread" => "읽지 못함",
        "skipped" => "건너뜀",
        _ if n(j, "sure") + n(j, "check") > 0 => "개인정보 있음",
        _ if j.get("incomplete").and_then(Json::as_bool) == Some(true) => "일부 읽지 못함",
        _ => "찾지 못함",
    }
}

fn row(path: &str, j: &Json, out: &mut Vec<Vec<String>>) {
    let kinds: Vec<String> =
        arr(j, "kinds").iter().map(|k| format!("{} {}", s(k, "label"), n(k, "sure") + n(k, "check"))).collect();
    let hits = arr(j, "hits");
    let examples: Vec<&str> = hits.iter().take(3).map(|h| s(h, "masked")).collect();
    let places: Vec<&str> = hits.iter().take(3).map(|h| s(h, "where")).collect();
    let mut memo: Vec<String> = Vec::new();
    if !s(j, "message").is_empty() {
        memo.push(s(j, "message").to_string());
    }
    memo.extend(arr(j, "notes").iter().filter_map(Json::as_str).map(str::to_string));
    let entries = arr(j, "entries");
    if !entries.is_empty() {
        memo.push(format!("압축 파일 안의 파일 {}개", entries.len()));
    }
    let more = hits.len() + n(j, "more");
    let ex = if more > examples.len() { format!("{} 외", examples.join(", ")) } else { examples.join(", ") };
    out.push(vec![
        path.to_string(),
        s(j, "format").to_string(),
        result_word(j).to_string(),
        n(j, "sure").to_string(),
        n(j, "check").to_string(),
        kinds.join(" · "),
        ex,
        places.join(", "),
        memo.join(" / "),
    ]);
    for e in entries {
        row(&format!("{path} › {}", s(e, "name")), e, out);
    }
}

/// The rows of the result table, header first, from records (JSON lines of
/// `{"path":…,…}` as [`crate::out::record`] writes them).
pub fn rows(records: &str) -> Result<Vec<Vec<String>>, String> {
    let mut out = vec![HEADER.iter().map(|h| h.to_string()).collect()];
    for (i, l) in records.lines().enumerate() {
        if l.trim().is_empty() {
            continue;
        }
        let j = json::parse(l).map_err(|e| format!("record {}: {e}", i + 1))?;
        row(s(&j, "path"), &j, &mut out);
    }
    Ok(out)
}

/// The result workbook (`.xlsx` bytes).
pub fn workbook(records: &str) -> Result<Vec<u8>, String> {
    let rows = rows(records)?;
    let mut w = WorkbookWriter::new();
    let text_columns: Vec<usize> = (0..HEADER.len()).filter(|&c| c != 3 && c != 4).collect();
    w.start_sheet("검사 결과", SheetOptions { header_rows: 1, text_columns, autofilter: true });
    for (ri, r) in rows.iter().enumerate() {
        let cells: Vec<Value> = r
            .iter()
            .enumerate()
            .map(|(c, v)| {
                if v.is_empty() {
                    Value::Empty
                } else if ri > 0 && (c == 3 || c == 4) {
                    Value::Number(v)
                } else {
                    Value::Text(v)
                }
            })
            .collect();
        w.push_row(&cells);
    }
    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    for p in &pkg.parts {
        let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(6), ..Default::default() };
        z.add_file(p.name.as_bytes(), &p.data, &fo).map_err(|e| e.to_string())?;
    }
    Ok(z.finish(b""))
}
