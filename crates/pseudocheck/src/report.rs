//! The two outputs: the processed workbook (자료 + 처리 내역) and the review
//! report (`.hwpx` / `.docx`) with the method and the risk figures. Neither
//! says the result is adequate: the institution's review decides.
use crate::json::push_str;
use crate::kanon::{self, Suppress};
use crate::{H, Prepared, Problem, RoleSpec, problem};
use ooxml::{Look, SheetOptions, Value, WorkbookWriter};
use std::collections::HashMap;
use std::fmt::Write as _;

/// Risk figures measured on a table as written (not through the engine).
#[derive(Clone, Debug, PartialEq)]
pub struct TableRisk {
    /// Rows.
    pub rows: usize,
    /// Classes.
    pub classes: usize,
    /// People alone in their class.
    pub unique: usize,
    /// People in classes smaller than k.
    pub below_k_rows: usize,
    /// Classes with fewer than l distinct sensitive values.
    pub below_l_classes: usize,
    /// Smallest class.
    pub min_class: usize,
    /// Average class.
    pub avg_class: f64,
}

/// Group `rows` by the columns `qi` and measure.
pub fn table_risk(rows: &[Vec<String>], qi: &[usize], sens: &[usize], k: usize, l: Option<usize>) -> TableRisk {
    let mut size: HashMap<Vec<&str>, usize> = HashMap::new();
    let mut seen: HashMap<(Vec<&str>, usize, &str), ()> = HashMap::new();
    let mut distinct: HashMap<(Vec<&str>, usize), usize> = HashMap::new();
    for r in rows {
        let key: Vec<&str> = qi.iter().map(|&c| r[c].as_str()).collect();
        *size.entry(key.clone()).or_default() += 1;
        for (si, &s) in sens.iter().enumerate() {
            if seen.insert((key.clone(), si, r[s].trim()), ()).is_none() {
                *distinct.entry((key.clone(), si)).or_default() += 1;
            }
        }
    }
    let below_l_classes = match l {
        Some(l) if !sens.is_empty() => {
            size.keys().filter(|key| (0..sens.len()).any(|si| distinct.get(&((*key).clone(), si)).copied().unwrap_or(0) < l)).count()
        }
        _ => 0,
    };
    TableRisk {
        rows: rows.len(),
        classes: size.len(),
        unique: size.values().filter(|&&s| s == 1).count(),
        below_k_rows: size.values().filter(|&&s| s < k).sum(),
        below_l_classes,
        min_class: size.values().copied().min().unwrap_or(0),
        avg_class: if size.is_empty() { 0.0 } else { rows.len() as f64 / size.len() as f64 },
    }
}

/// What happened to each column, in Korean ("열 삭제", "나이 10세", "그대로").
fn treatment(p: &Prepared, node: &[u8], c: usize) -> String {
    match p.roles[c] {
        RoleSpec::Identifier => "열 삭제".into(),
        RoleSpec::Sensitive => "그대로 (민감 정보)".into(),
        RoleSpec::Other => "그대로".into(),
        RoleSpec::Quasi(h) => {
            let q = p.qi.iter().position(|&x| x == c).unwrap_or(0);
            let lv = node[q] as usize;
            let kanon::Role::Quasi(hier) = &p.cols[c].role else { return String::new() };
            let name = hier.level_name(lv);
            let prefix = match h {
                H::Birth => "나이로 바꾼 뒤 ",
                _ => "",
            };
            if lv + 1 == hier.levels() {
                format!("{prefix}모두 *")
            } else if lv == 0 {
                match h {
                    H::Region => "시군구까지 (상세 주소 지움)".into(),
                    H::Birth => "나이(만)".into(),
                    H::Date => "일 단위".into(),
                    _ => "그대로".into(),
                }
            } else {
                match h {
                    H::Age | H::Birth => format!("{prefix}{name} 단위"),
                    H::Date => format!("{name} 단위"),
                    H::Postcode => format!("앞 {}", name),
                    H::Mask(n) => format!("뒤 {n}자 가림"),
                    _ => name,
                }
            }
        }
    }
}

fn ymd(d: (i32, u32, u32)) -> String {
    format!("{:04}-{:02}-{:02}", d.0, d.1, d.2)
}

fn pct(n: usize, d: usize) -> String {
    if d == 0 { "0%".into() } else { format!("{:.1}%", n as f64 * 100.0 / d as f64) }
}

fn num(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Everything the two outputs say, computed once.
pub struct Summary {
    /// Node chosen.
    pub node: Vec<u8>,
    /// The processed table.
    pub table: kanon::Table,
    /// Figures before (bottom node, nothing deleted).
    pub before: TableRisk,
    /// Figures of the table as written.
    pub after: TableRisk,
    /// (column name, role label, treatment) per column.
    pub columns: Vec<(String, String, String)>,
    /// (column name, what, count) per column with unread values.
    pub unknown: Vec<(String, String, usize)>,
    /// Lines of 처리 내역 (item, value).
    pub items: Vec<(String, String)>,
}

/// Apply the plan's node and measure before and after.
pub fn summary(p: &Prepared) -> Result<Summary, Problem> {
    let node = p.node()?;
    let l = p.l();
    let k = p.plan.k;
    let table = kanon::apply(&p.cols, &node, k, l, p.plan.mode);
    // before: the quasi columns as given (birth dates as ages), every row
    let before_rows: Vec<Vec<String>> = (0..p.data.rows).map(|r| p.cols.iter().map(|c| c.values[r].clone()).collect()).collect();
    let sens_in: Vec<usize> = (0..p.cols.len()).filter(|&c| p.roles[c] == RoleSpec::Sensitive).collect();
    let before = table_risk(&before_rows, &p.qi, &sens_in, k, l);
    let kept: Vec<usize> = (0..p.cols.len()).filter(|&c| p.roles[c] != RoleSpec::Identifier).collect();
    let pos = |c: usize| kept.iter().position(|&x| x == c).unwrap_or(0);
    let qi_out: Vec<usize> = p.qi.iter().map(|&c| pos(c)).collect();
    let sens_out: Vec<usize> = sens_in.iter().map(|&c| pos(c)).collect();
    let after = table_risk(&table.rows, &qi_out, &sens_out, k, l);
    let columns = (0..p.cols.len()).map(|c| (p.data.names[c].clone(), p.roles[c].label(), treatment(p, &node, c))).collect();
    let unknown = kanon::unknown(&p.cols)
        .into_iter()
        .map(|u| {
            let what = match p.roles[u.column] {
                RoleSpec::Quasi(h) => h.what(),
                _ => "값",
            };
            (p.data.names[u.column].clone(), format!("알 수 없는 {what}"), u.count)
        })
        .collect();
    let has_birth = p.roles.iter().any(|r| *r == RoleSpec::Quasi(H::Birth));
    let removed = table.removed.len();
    let mut items = vec![
        ("원본 행 수".to_string(), num(p.data.rows)),
        ("기준일 (생년월일→나이)".into(), if has_birth { p.plan.ref_date.map(ymd).unwrap_or_default() } else { "해당 없음".into() }),
        ("k (무리 최소 인원)".into(), k.to_string()),
        ("l (무리 안 민감 정보 종류 수)".into(), l.map_or("쓰지 않음".into(), |l| l.to_string())),
        ("지울 수 있는 행 비율".into(), format!("{} ({}행까지)", pct_limit(p.plan.suppress), num(p.limit_rows()))),
        ("작은 무리 처리".into(), if p.plan.mode == Suppress::Star { "준식별자를 *로 바꿈".into() } else { "행 지움".into() }),
        (if p.plan.mode == Suppress::Star { "*로 바꾼 행 수" } else { "지운 행 수" }.into(), num(removed)),
        ("남은 행 수".into(), num(table.rows.len())),
        ("고른 조합".into(), p.node_text(&node)),
    ];
    if let Some(a) = p.plan.age_top {
        items.push(("나이 마지막 구간".into(), format!("{a}세 이상")));
    }
    Ok(Summary { node, table, before, after, columns, unknown, items })
}

fn pct_limit(s: f64) -> String {
    let v = s * 100.0;
    if (v - v.round()).abs() < 1e-9 { format!("{}%", v.round() as i64) } else { format!("{v:.2}%") }
}

/// Indicator rows: (지표, 처리 전, 처리 후).
pub fn indicators(s: &Summary, k: usize, l: Option<usize>) -> Vec<(String, String, String)> {
    let b = &s.before;
    let a = &s.after;
    let mut v = vec![
        ("행 수".to_string(), num(b.rows), num(a.rows)),
        ("무리 수".into(), num(b.classes), num(a.classes)),
        (
            "혼자인 사람".into(),
            format!("{} ({})", num(b.unique), pct(b.unique, b.rows)),
            format!("{} ({})", num(a.unique), pct(a.unique, a.rows)),
        ),
        (
            format!("{k}명 미만 무리에 든 사람"),
            format!("{} ({})", num(b.below_k_rows), pct(b.below_k_rows, b.rows)),
            format!("{} ({})", num(a.below_k_rows), pct(a.below_k_rows, a.rows)),
        ),
        ("가장 작은 무리".into(), format!("{}명", num(b.min_class)), format!("{}명", num(a.min_class))),
        ("평균 무리 크기".into(), format!("{:.1}명", b.avg_class), format!("{:.1}명", a.avg_class)),
        (
            "최대 재식별 확률 (1/가장 작은 무리)".into(),
            if b.min_class > 0 { format!("{:.3}", 1.0 / b.min_class as f64) } else { "-".into() },
            if a.min_class > 0 { format!("{:.3}", 1.0 / a.min_class as f64) } else { "-".into() },
        ),
    ];
    if let Some(l) = l {
        v.push((format!("민감 정보가 {l}종 미만인 무리"), num(b.below_l_classes), num(a.below_l_classes)));
    }
    v
}

fn cell(s: &str) -> Value<'_> {
    if ooxml::number_shape(s).is_some() { Value::Number(s) } else { Value::Text(s) }
}

/// The processed workbook: sheet 자료 (the table as processed) and sheet
/// 처리 내역. Returns the bytes and the data rows written.
pub fn processed_xlsx(p: &Prepared) -> Result<(Vec<u8>, usize), Problem> {
    let s = summary(p)?;
    let mut w = WorkbookWriter::new();
    w.start_sheet("자료", SheetOptions { header_rows: 1, text_columns: Vec::new(), autofilter: true });
    let head: Vec<Value<'_>> = s.table.header.iter().map(|h| Value::Text(h)).collect();
    w.push_row(&head);
    for r in &s.table.rows {
        let row: Vec<Value<'_>> = r.iter().map(|v| cell(v)).collect();
        w.push_row(&row);
    }
    w.start_sheet("처리 내역", SheetOptions { header_rows: 0, text_columns: Vec::new(), autofilter: false });
    let bold = Look { bold: true, ..Look::default() };
    fn t(s: &str) -> (Value<'_>, Look) {
        (Value::Text(s), Look::default())
    }
    let b = |s: &'static str| (Value::Text(s), bold);
    w.push_row_styled(&[b("항목"), b("값")]);
    for (k, v) in &s.items {
        w.push_row_styled(&[t(k), t(v)]);
    }
    w.push_row(&[]);
    w.push_row_styled(&[b("열"), b("역할"), b("처리")]);
    for (n, r, tr) in &s.columns {
        w.push_row_styled(&[t(n), t(r), t(tr)]);
    }
    w.push_row(&[]);
    w.push_row_styled(&[b("지표"), b("처리 전"), b("처리 후")]);
    for (a, bf, af) in indicators(&s, p.plan.k, p.l()) {
        w.push_row_styled(&[t(&a), t(&bf), t(&af)]);
    }
    w.push_row(&[]);
    w.push_row_styled(&[b("읽지 못한 값"), b("종류"), b("개수")]);
    if s.unknown.is_empty() {
        w.push_row_styled(&[t("없음")]);
    }
    for (n, what, c) in &s.unknown {
        let cs = c.to_string();
        w.push_row_styled(&[t(n), t(what), (Value::Number(&cs), Look::default())]);
    }
    w.push_row(&[]);
    w.push_row_styled(&[t(
        "이 표는 처리 내역과 지표입니다. 적정 여부의 판단은 기관의 검토 절차에서 합니다. 다른 자료와 결합했을 때의 위험은 재지 않았습니다.",
    )]);
    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    let opt = zipkit::write::FileOptions::default();
    for part in &pkg.parts {
        z.add_file(part.name.as_bytes(), &part.data, &opt).map_err(|_| problem("input", "엑셀 파일을 만들지 못했어요."))?;
    }
    Ok((z.finish(b""), s.table.rows.len()))
}

fn json_table(out: &mut String, header: &[&str], rows: &[Vec<String>]) {
    out.push_str(",{\"type\":\"table\",\"header\":[");
    for (i, h) in header.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_str(out, h);
    }
    out.push_str("],\"rows\":[");
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('[');
        for (j, c) in r.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            push_str(out, c);
        }
        out.push(']');
    }
    out.push_str("]}");
}

fn json_block(out: &mut String, kind: &str, text: &str) {
    match kind {
        "h" => out.push_str(",{\"type\":\"heading\",\"level\":1,\"content\":"),
        _ => out.push_str(",{\"type\":\"paragraph\",\"content\":"),
    }
    push_str(out, text);
    out.push('}');
}

/// The review report as the document model's JSON (shared by hwpxwrite and docxwrite).
pub fn review_json(p: &Prepared) -> Result<String, Problem> {
    let s = summary(p)?;
    let mut o = String::from("{\"title\":\"가명처리 검토 자료\",\"blocks\":[");
    o.push_str("{\"type\":\"paragraph\",\"content\":[{\"text\":\"가명처리 검토 자료\",\"bold\":true}]}");
    json_block(
        &mut o,
        "p",
        "이 문서는 처리한 방법과 재식별 위험 지표를 적은 것입니다. 처리 결과가 충분한지에 대한 판단은 기관의 검토 절차에서 합니다.",
    );
    json_block(&mut o, "h", "처리 목적");
    json_table(
        &mut o,
        &["항목", "내용"],
        &[vec!["처리 목적".into(), String::new()], vec!["제공 대상".into(), String::new()], vec!["작성자".into(), String::new()]],
    );
    json_block(&mut o, "h", "처리 기준과 결과");
    let items: Vec<Vec<String>> = s.items.iter().map(|(a, b)| vec![a.clone(), b.clone()]).collect();
    json_table(&mut o, &["항목", "값"], &items);
    json_block(&mut o, "h", "열별 처리");
    let cols: Vec<Vec<String>> = s.columns.iter().map(|(a, b, c)| vec![a.clone(), b.clone(), c.clone()]).collect();
    json_table(&mut o, &["열", "역할", "처리"], &cols);
    json_block(&mut o, "h", "위험 지표");
    json_block(
        &mut o,
        "p",
        "무리는 준식별자 값이 모두 같은 사람들의 모임입니다. 처리 후 지표는 만든 엑셀 파일의 자료 시트를 그대로 묶어 잰 값입니다.",
    );
    let ind: Vec<Vec<String>> = indicators(&s, p.plan.k, p.l()).into_iter().map(|(a, b, c)| vec![a, b, c]).collect();
    json_table(&mut o, &["지표", "처리 전", "처리 후"], &ind);
    json_block(&mut o, "h", "읽지 못한 값");
    if s.unknown.is_empty() {
        json_block(&mut o, "p", "준식별자 열에서 읽지 못한 값은 없습니다.");
    } else {
        json_block(
            &mut o,
            "p",
            "아래 값은 일반화 단계를 적용하지 못해 원래 값 그대로 남았습니다. 이런 값은 혼자인 사람으로 남기 쉽습니다.",
        );
        let un: Vec<Vec<String>> = s.unknown.iter().map(|(a, b, c)| vec![a.clone(), b.clone(), num(*c)]).collect();
        json_table(&mut o, &["열", "종류", "개수"], &un);
    }
    json_block(&mut o, "h", "재지 않은 것");
    json_block(
        &mut o,
        "p",
        "다른 자료와 결합했을 때의 위험(결합 공격)은 재지 않았습니다. 이 문서는 처리 결과가 충분한지 판정하지 않습니다.",
    );
    o.push_str("]}");
    Ok(o)
}

fn pack<'a>(parts: impl IntoIterator<Item = (&'a str, &'a [u8], bool)>) -> Result<Vec<u8>, Problem> {
    use zipkit::write::{FileOptions, Method, Writer};
    let mut w = Writer::new();
    for (name, data, compress) in parts {
        let opt = FileOptions {
            method: if compress { Method::Deflate(6) } else { Method::Stored },
            utf8: !name.is_ascii(),
            ..FileOptions::default()
        };
        w.add_file(name.as_bytes(), data, &opt).map_err(|_| problem("input", "보고서 파일을 만들지 못했어요."))?;
    }
    Ok(w.finish(b""))
}

/// The review report: `.docx` when `docx`, else `.hwpx`.
pub fn review(p: &Prepared, docx: bool) -> Result<Vec<u8>, Problem> {
    let j = review_json(p)?;
    if docx {
        let doc = docxwrite::json::doc_from_json(j.as_bytes()).map_err(|e| problem("input", format!("report model: {e}")))?;
        let parts = docxwrite::write(&doc, &docxwrite::Options::report());
        pack(parts.iter().map(|x| (x.name.as_str(), x.data.as_slice(), x.compress)))
    } else {
        let doc = hwpxwrite::json::doc_from_json(j.as_bytes()).map_err(|e| problem("input", format!("report model: {e}")))?;
        let parts = hwpxwrite::write(&doc, &hwpxwrite::Options::report());
        pack(parts.iter().map(|x| (x.name.as_str(), x.data.as_slice(), x.compress)))
    }
}

/// Count the processed workbook's 처리 내역 lines in plain text (for tests).
pub fn items_text(s: &Summary) -> String {
    let mut t = String::new();
    for (a, b) in &s.items {
        let _ = writeln!(t, "{a}\t{b}");
    }
    t
}
