//! The report in three formats from one analysis: `.hwpx` and `.docx`
//! through the document model the two writers share (R3-05, R3-06), and
//! `.xlsx` through the ooxml writer (a summary sheet, a sheet per question,
//! the cross tables, the answers).
//!
//! Bars are `■` text in a table cell (one per 5%), never chart objects, so
//! they look the same in 한글, Word, Excel and LibreOffice.
use crate::json::push_str;
use crate::surveystat::{self, Kind, Question};
use crate::{Analysis, Format, Item, Problem, QResult, SMALL, Survey, mask_text, problem};
use ooxml::{Look, SheetOptions, Value, WorkbookWriter};
use std::fmt::Write as _;

/// The report title (the user's, or "설문 결과 보고서").
pub fn title(s: &Survey) -> String {
    if s.settings.title.is_empty() { "설문 결과 보고서".into() } else { s.settings.title.clone() }
}

/// `■` per 10% of `pct` (a percentage text, rounded half up), at most 10.
pub fn bar(pct: &str) -> String {
    let p: f64 = pct.parse().unwrap_or(0.0);
    "■".repeat(((p / 10.0) + 0.5).floor().clamp(0.0, 10.0) as usize)
}

/// The header of the bar column.
pub const BAR_HEAD: &str = "막대 (■ = 10%)";

/// A question title without the form's own number ("3. 만족도" → "만족도").
pub fn bare_title(t: &str) -> &str {
    let t = t.trim();
    let rest = t.trim_start_matches(|c: char| c.is_ascii_digit());
    if rest.len() == t.len() {
        return t;
    }
    let rest = rest.strip_prefix(['.', ')']).unwrap_or("");
    let rest = rest.trim_start();
    if rest.is_empty() { t } else { rest }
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

/// A table: header, rows, which columns hold numbers (right-aligned, numbers in Excel).
pub struct Grid {
    /// Header cells.
    pub header: Vec<String>,
    /// Body rows.
    pub rows: Vec<Vec<String>>,
    /// Number columns.
    pub numeric: Vec<bool>,
}

fn answered(s: &Survey, c: usize) -> (usize, usize) {
    let col = s.data.table.column(c);
    let a = col.iter().filter(|v| !v.trim().is_empty()).count();
    (a, col.len() - a)
}

fn scale_note(q: &Question) -> String {
    let scored: Vec<(usize, f64)> = q.scores.iter().enumerate().filter_map(|(i, x)| x.map(|x| (i, x))).collect();
    if q.kind == Kind::Number || scored.is_empty() {
        return String::new();
    }
    if q.choices.iter().all(|c| surveystat::number(c).is_some()) {
        let hi = scored.iter().map(|x| x.1).fold(f64::MIN, f64::max);
        let lo = scored.iter().map(|x| x.1).fold(f64::MAX, f64::min);
        return format!(" ({}~{}점)", surveystat::score_text(lo), surveystat::score_text(hi));
    }
    let top = scored.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0).unwrap_or(0);
    let hi = scored.iter().map(|x| x.1).fold(f64::MIN, f64::max);
    let lo = scored.iter().map(|x| x.1).fold(f64::MAX, f64::min);
    format!(" ({}~{}점, 높을수록 '{}')", surveystat::score_text(lo), surveystat::score_text(hi), q.choices[top])
}

/// "문항 3 · 객관식 · 응답 280명 · 무응답 20명".
pub fn info_line(s: &Survey, n: usize, r: &QResult) -> String {
    let q = &s.questions[r.q];
    let (a, m) = answered(s, r.q);
    let mut t = format!("문항 {n} · {} · 응답 {}명", q.kind.label(), num(a));
    if m > 0 {
        let _ = write!(t, " · 무응답 {}명", num(m));
    }
    t
}

/// "평균 3.85점 (1~5점, 높을수록 '매우 그렇다'), 표준편차 1.02, 중앙값 4".
pub fn stats_line(q: &Question, st: &surveystat::Stats) -> String {
    let unit = if q.kind == Kind::Number { "" } else { "점" };
    let mut t = format!("평균 {}{unit}{}", surveystat::round_half_up(st.mean, 2), scale_note(q));
    if let Some(sd) = st.sd {
        let _ = write!(t, ", 표준편차 {}", surveystat::round_half_up(sd, 2));
    }
    let _ = write!(t, ", 중앙값 {}", surveystat::score_text(st.median));
    t
}

/// The table of one question (none for free text without answers shown).
pub fn question_grid(s: &Survey, r: &QResult) -> Option<Grid> {
    let q = &s.questions[r.q];
    match (q.kind, &r.freq) {
        (Kind::Check, Some(f)) => {
            let mut rows: Vec<Vec<String>> = q
                .choices
                .iter()
                .zip(&f.counts)
                .map(|(l, &n)| {
                    let p = surveystat::pct(n, f.answered);
                    vec![l.clone(), n.to_string(), p.clone(), surveystat::pct(n, f.mentions), bar(&p)]
                })
                .collect();
            if f.other_respondents > 0 {
                let n = f.other_respondents;
                let pieces: usize = f.other.iter().map(|x| x.1).sum();
                let p = surveystat::pct(n, f.answered);
                rows.push(vec!["기타 응답".into(), n.to_string(), p.clone(), surveystat::pct(pieces, f.mentions), bar(&p)]);
            }
            Some(Grid {
                header: ["보기", "고른 사람", "응답자 대비(%)", "응답 대비(%)", BAR_HEAD].map(String::from).to_vec(),
                rows,
                numeric: vec![false, true, true, true, false],
            })
        }
        (_, Some(f)) => {
            let mut rows: Vec<Vec<String>> = q
                .choices
                .iter()
                .zip(&f.counts)
                .map(|(l, &n)| {
                    let p = surveystat::pct(n, f.answered);
                    vec![l.clone(), n.to_string(), p.clone(), bar(&p)]
                })
                .collect();
            if f.other_respondents > 0 {
                let p = surveystat::pct(f.other_respondents, f.answered);
                rows.push(vec!["기타 응답".into(), f.other_respondents.to_string(), p.clone(), bar(&p)]);
            }
            rows.push(vec![
                "합계".into(),
                f.answered.to_string(),
                if f.answered > 0 { "100.0".into() } else { "0.0".into() },
                String::new(),
            ]);
            let head = if matches!(q.kind, Kind::Date | Kind::Timestamp) { "월" } else { "보기" };
            Some(Grid {
                header: vec![head.into(), "응답 수".into(), "비율(%)".into(), BAR_HEAD.into()],
                rows,
                numeric: vec![false, true, true, false],
            })
        }
        (Kind::Number, None) => {
            let st = r.stats?;
            let rows = vec![
                vec!["응답 수".into(), st.n.to_string()],
                vec!["평균".into(), surveystat::round_half_up(st.mean, 2)],
                vec!["표준편차".into(), st.sd.map_or("-".into(), |x| surveystat::round_half_up(x, 2))],
                vec!["중앙값".into(), surveystat::score_text(st.median)],
                vec!["최소".into(), surveystat::score_text(st.min)],
                vec!["최대".into(), surveystat::score_text(st.max)],
            ];
            Some(Grid { header: vec!["항목".into(), "값".into()], rows, numeric: vec![false, true] })
        }
        (Kind::Text, None) if !r.texts.is_empty() => Some(Grid {
            header: vec!["번호".into(), "응답".into()],
            rows: r.texts.iter().enumerate().map(|(i, t)| vec![(i + 1).to_string(), t.clone()]).collect(),
            numeric: vec![true, false],
        }),
        _ => None,
    }
}

/// The note under a free-text table ("자유 응답 87개 중 30개").
pub fn text_note(r: &QResult) -> String {
    if r.texts_total == 0 {
        "적힌 의견이 없습니다 ('없음' 같은 응답 제외).".into()
    } else if r.texts.len() == r.texts_total {
        format!("의견 {}개 ('없음' 같은 응답 제외).", num(r.texts_total))
    } else if r.texts.is_empty() {
        format!("의견 {}개 ('없음' 같은 응답 제외). 보고서에는 싣지 않았습니다.", num(r.texts_total))
    } else {
        format!("의견 {}개 중 {}개를 실었습니다 ('없음' 같은 응답 제외).", num(r.texts_total), num(r.texts.len()))
    }
}

/// One table for the rows of a grid question.
pub fn grid_grid(s: &Survey, a: &Analysis, members: &[usize]) -> Grid {
    let first = &s.questions[a.results[members[0]].q];
    let scored = first.scored();
    let mut header = vec!["항목".to_string()];
    header.extend(first.choices.iter().cloned());
    header.push("응답 수".into());
    if scored {
        header.push("평균".into());
    }
    let mut rows = Vec::new();
    for &m in members {
        let r = &a.results[m];
        let q = &s.questions[r.q];
        let row_name = q.grid.as_ref().map(|g| g.1.clone()).unwrap_or_else(|| q.title.clone());
        let mut row = vec![row_name];
        if let Some(f) = &r.freq {
            for &n in &f.counts {
                row.push(format!("{} ({}%)", n, surveystat::pct(n, f.answered)));
            }
            row.push(f.answered.to_string());
        }
        if scored {
            row.push(r.stats.map_or("-".into(), |st| surveystat::round_half_up(st.mean, 2)));
        }
        rows.push(row);
    }
    let n = header.len();
    let numeric = (0..n).map(|i| i > 0).collect();
    Grid { header, rows, numeric }
}

/// The cross table of one target: counts with row shares, base, mean.
pub fn cross_grid(s: &Survey, g: usize, ct: &crate::CrossResult, with_pct: bool) -> Grid {
    let gq = &s.questions[g];
    let q = &s.questions[ct.q];
    let scored = q.scored();
    let counted = q.kind != Kind::Number;
    let mut header = vec![bare_title(&gq.title).to_string()];
    if counted {
        header.extend(q.choices.iter().cloned());
    }
    header.push("응답 수".into());
    if scored {
        header.push("평균".into());
    }
    let hide = s.settings.hide_small;
    let mut rows = Vec::new();
    for (k, label) in ct.cross.groups.iter().enumerate() {
        let base = ct.cross.base[k];
        let small = base < SMALL;
        let mut row = vec![label.clone()];
        if counted {
            for &n in &ct.cross.counts[k] {
                row.push(if small && hide {
                    "-".into()
                } else if with_pct {
                    format!("{} ({}%)", n, surveystat::pct(n, base))
                } else {
                    n.to_string()
                });
            }
        }
        row.push(if small { format!("{base} (응답 적음)") } else { base.to_string() });
        if scored {
            row.push(if small && hide {
                "-".into()
            } else {
                ct.cross.means[k].map_or("-".into(), |st| surveystat::round_half_up(st.mean, 2))
            });
        }
        rows.push(row);
    }
    let n = header.len();
    Grid { header, rows, numeric: (0..n).map(|i| i > 0).collect() }
}

// ------------------------------------------------------------------ document model

fn json_table(out: &mut String, g: &Grid) {
    out.push_str(",{\"type\":\"table\",\"align\":[");
    for (i, &n) in g.numeric.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(if n { "\"right\"" } else { "\"left\"" });
    }
    out.push_str("],\"header\":[");
    for (i, h) in g.header.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_str(out, h);
    }
    out.push_str("],\"rows\":[");
    for (i, r) in g.rows.iter().enumerate() {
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

fn heading(out: &mut String, level: u8, text: &str) {
    let _ = write!(out, ",{{\"type\":\"heading\",\"level\":{level},\"content\":");
    push_str(out, text);
    out.push('}');
}

fn para(out: &mut String, text: &str) {
    out.push_str(",{\"type\":\"paragraph\",\"content\":");
    push_str(out, text);
    out.push('}');
}

/// The overview rows: (항목, 내용).
pub fn overview(s: &Survey, a: &Analysis) -> Vec<(String, String)> {
    let mut v = vec![("조사 제목".to_string(), title(s))];
    if !s.settings.org.is_empty() {
        v.push(("기관".into(), s.settings.org.clone()));
    }
    let p = s.period();
    if !p.is_empty() {
        v.push(("조사 기간".into(), p));
    }
    v.push(("응답자 수".into(), format!("{}명", num(s.respondents()))));
    v.push(("문항 수".into(), format!("{}개", a.results.len())));
    if let Some((g, _)) = &a.cross {
        v.push(("교차 기준".into(), s.questions[*g].title.clone()));
    }
    if let Some(d) = &s.settings.date {
        v.push(("작성일".into(), d.clone()));
    }
    v
}

/// Notes at the end of the report.
pub fn notes(s: &Survey, a: &Analysis) -> Vec<String> {
    let mut v = vec![
        "비율은 그 문항에 답한 사람 수를 분모로 하여 소수 첫째 자리까지 반올림했습니다(0.5는 올림). 무응답은 따로 셉니다.".to_string(),
        "체크박스 문항의 '응답자 대비'는 고른 사람 수 ÷ 답한 사람 수, '응답 대비'는 고른 보기 수 ÷ 고른 보기 전체 수입니다.".into(),
        "막대의 ■ 하나는 10%입니다(반올림).".into(),
    ];
    if a.cross.is_some() {
        v.push(format!(
            "교차 분석에서 응답자가 {SMALL}명 미만인 집단은 '응답 적음'으로 표시했습니다{}. 작은 집단의 응답은 누구 것인지 드러날 수 있습니다.",
            if s.settings.hide_small { "(숫자는 숨김)" } else { "" }
        ));
    }
    if !a.excluded.is_empty() {
        let list: Vec<String> = a.excluded.iter().map(|(n, w)| format!("{n}({w})")).collect();
        v.push(format!("개인을 알아볼 수 있는 열은 보고서에서 뺐습니다: {}.", list.join(", ")));
    }
    if a.masked > 0 {
        v.push(format!("응답에 적힌 개인정보 {}건을 보고서에서 가렸습니다(예: 010-****-5678).", num(a.masked)));
    }
    let _ = s;
    v
}

/// The report as the document model's JSON (shared by hwpxwrite and docxwrite).
pub fn doc_json(s: &Survey, a: &Analysis) -> String {
    let t = title(s);
    let mut o = String::from("{\"title\":");
    push_str(&mut o, &t);
    o.push_str(",\"blocks\":[");
    o.push_str("{\"type\":\"paragraph\",\"content\":[{\"text\":");
    push_str(&mut o, &t);
    o.push_str(",\"bold\":true}]}");
    let mut line: Vec<String> = Vec::new();
    if !s.settings.org.is_empty() {
        line.push(s.settings.org.clone());
    }
    let p = s.period();
    if !p.is_empty() {
        line.push(format!("조사 기간 {p}"));
    }
    line.push(format!("응답자 {}명", num(s.respondents())));
    para(&mut o, &line.join(" · "));
    heading(&mut o, 1, "조사 개요");
    let ov = overview(s, a);
    json_table(
        &mut o,
        &Grid {
            header: vec!["항목".into(), "내용".into()],
            rows: ov.into_iter().map(|(k, v)| vec![k, v]).collect(),
            numeric: vec![false, false],
        },
    );
    heading(&mut o, 1, "문항별 결과");
    let mut n = 0;
    for it in &a.items {
        match it {
            Item::Question(i) => {
                n += 1;
                let r = &a.results[*i];
                let q = &s.questions[r.q];
                heading(&mut o, 2, bare_title(&q.title));
                para(&mut o, &info_line(s, n, r));
                if let Some(g) = question_grid(s, r) {
                    json_table(&mut o, &g);
                }
                if q.kind == Kind::Text {
                    para(&mut o, &text_note(r));
                }
                if let Some(st) = &r.stats {
                    if q.kind != Kind::Number {
                        para(&mut o, &stats_line(q, st));
                    }
                }
                if !r.other.is_empty() {
                    let list: Vec<String> =
                        r.other.iter().take(20).map(|(l, c)| if *c > 1 { format!("{l}({c})") } else { l.clone() }).collect();
                    let more = if r.other.len() > 20 { format!(" 외 {}개", r.other.len() - 20) } else { String::new() };
                    para(&mut o, &format!("기타 응답: {}{more}", list.join(", ")));
                }
                if q.kind == Kind::Check {
                    if let Some(f) = &r.freq {
                        if f.answered > 0 {
                            para(
                                &mut o,
                                &format!(
                                    "고른 보기 {}개, 한 사람이 평균 {}개를 골랐습니다.",
                                    num(f.mentions),
                                    surveystat::round_half_up(f.mentions as f64 / f.answered as f64, 2)
                                ),
                            );
                        }
                    }
                }
            }
            Item::Grid(stem, members) => {
                n += 1;
                heading(&mut o, 2, bare_title(stem));
                let (ans, _) = answered(s, a.results[members[0]].q);
                para(&mut o, &format!("문항 {n} · 그리드 · 항목 {}개 · 응답 {}명", members.len(), num(ans)));
                json_table(&mut o, &grid_grid(s, a, members));
                let q = &s.questions[a.results[members[0]].q];
                if q.scored() {
                    para(&mut o, &format!("평균은 항목마다 계산했습니다{}.", scale_note(q)));
                }
            }
        }
    }
    if let Some((g, tables)) = &a.cross {
        heading(&mut o, 1, &format!("교차 분석: {}별", bare_title(&s.questions[*g].title)));
        para(
            &mut o,
            &format!(
                "칸의 숫자는 응답 수이고 괄호 안은 그 집단 안의 비율입니다. 응답자가 {SMALL}명 미만인 집단은 '응답 적음'으로 표시했습니다."
            ),
        );
        for ct in tables {
            heading(&mut o, 2, bare_title(&s.questions[ct.q].title));
            json_table(&mut o, &cross_grid(s, *g, ct, true));
        }
    }
    heading(&mut o, 1, "참고");
    for nt in notes(s, a) {
        para(&mut o, &nt);
    }
    o.push_str("]}");
    o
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

// ------------------------------------------------------------------ workbook

/// A number cell when `numeric` and the text is a plain decimal. Trailing zeros
/// after the point are dropped (`53.0` → 53, `3.60` → 3.6) so the cell is a
/// number Excel can sum, not text that keeps the zero.
fn cell(s: &str, numeric: bool) -> Value<'_> {
    let t = match s.contains('.') {
        true => {
            let t = s.trim_end_matches('0');
            t.strip_suffix('.').unwrap_or(t)
        }
        false => s,
    };
    if numeric && ooxml::number_shape(t).is_some() { Value::Number(t) } else { Value::Text(s) }
}

fn push_grid(w: &mut WorkbookWriter, g: &Grid) {
    let bold = Look { bold: true, ..Look::default() };
    let head: Vec<(Value<'_>, Look)> = g.header.iter().map(|h| (Value::Text(h), bold)).collect();
    w.push_row_styled(&head);
    for r in &g.rows {
        let row: Vec<Value<'_>> = r.iter().enumerate().map(|(i, c)| cell(c, g.numeric.get(i).copied().unwrap_or(false))).collect();
        w.push_row(&row);
    }
}

fn sheet_title(n: usize, title: &str) -> String {
    let t: String = bare_title(title).chars().filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\')).collect();
    format!("{n}. {}", t.trim())
}

/// The report workbook: 요약, one sheet per question (or grid), 교차표, 원자료.
pub fn workbook(s: &Survey, a: &Analysis) -> Result<Vec<u8>, Problem> {
    let mut w = WorkbookWriter::new();
    let bold = Look { bold: true, ..Look::default() };
    let t = title(s);
    w.start_sheet("요약", SheetOptions { header_rows: 0, text_columns: Vec::new(), autofilter: false });
    w.push_row_styled(&[(Value::Text(&t), bold)]);
    for (k, v) in overview(s, a) {
        w.push_row(&[Value::Text(&k), Value::Text(&v)]);
    }
    w.push_row(&[]);
    w.push_row_styled(&["번호", "문항", "유형", "응답", "무응답", "평균"].map(|h| (Value::Text(h), bold)));
    let mut n = 0;
    let mut rows: Vec<[String; 6]> = Vec::new();
    for it in &a.items {
        n += 1;
        let ids: Vec<usize> = match it {
            Item::Question(i) => vec![*i],
            Item::Grid(_, m) => m.clone(),
        };
        for i in ids {
            let r = &a.results[i];
            let q = &s.questions[r.q];
            let (ans, miss) = answered(s, r.q);
            let mean = r.stats.map(|st| surveystat::round_half_up(st.mean, 2)).unwrap_or_default();
            rows.push([n.to_string(), q.title.clone(), q.kind.label().to_string(), ans.to_string(), miss.to_string(), mean]);
        }
    }
    for r in &rows {
        w.push_row(&[cell(&r[0], true), Value::Text(&r[1]), Value::Text(&r[2]), cell(&r[3], true), cell(&r[4], true), cell(&r[5], true)]);
    }
    w.push_row(&[]);
    for nt in notes(s, a) {
        w.push_row(&[Value::Text(&nt)]);
    }
    // a sheet per item
    let mut n = 0;
    for it in &a.items {
        n += 1;
        match it {
            Item::Question(i) => {
                let r = &a.results[*i];
                let q = &s.questions[r.q];
                w.start_sheet(&sheet_title(n, &q.title), SheetOptions { header_rows: 0, text_columns: Vec::new(), autofilter: false });
                w.push_row_styled(&[(Value::Text(&q.title), bold)]);
                let info = info_line(s, n, r);
                w.push_row(&[Value::Text(&info)]);
                w.push_row(&[]);
                if let Some(g) = question_grid(s, r) {
                    push_grid(&mut w, &g);
                }
                w.push_row(&[]);
                if let Some(st) = &r.stats {
                    if q.kind != Kind::Number {
                        let m = surveystat::round_half_up(st.mean, 2);
                        let sd = st.sd.map(|x| surveystat::round_half_up(x, 2)).unwrap_or_default();
                        let med = surveystat::score_text(st.median);
                        w.push_row_styled(&[(Value::Text("평균"), bold), (cell(&m, true), Look::default())]);
                        w.push_row_styled(&[(Value::Text("표준편차"), bold), (cell(&sd, true), Look::default())]);
                        w.push_row_styled(&[(Value::Text("중앙값"), bold), (cell(&med, true), Look::default())]);
                    }
                }
                if q.kind == Kind::Text {
                    let nt = text_note(r);
                    w.push_row(&[Value::Text(&nt)]);
                }
                if !r.other.is_empty() {
                    w.push_row(&[]);
                    w.push_row_styled(&[(Value::Text("기타 응답"), bold), (Value::Text("수"), bold)]);
                    for (l, c) in &r.other {
                        let cs = c.to_string();
                        w.push_row(&[Value::Text(l), Value::Number(&cs)]);
                    }
                }
            }
            Item::Grid(stem, members) => {
                w.start_sheet(&sheet_title(n, stem), SheetOptions { header_rows: 0, text_columns: Vec::new(), autofilter: false });
                w.push_row_styled(&[(Value::Text(stem), bold)]);
                let (ans, _) = answered(s, a.results[members[0]].q);
                let info = format!("문항 {n} · 그리드 · 항목 {}개 · 응답 {}명", members.len(), num(ans));
                w.push_row(&[Value::Text(&info)]);
                w.push_row(&[]);
                // counts as numbers here (the document shows "n (p%)")
                let first = &s.questions[a.results[members[0]].q];
                let mut header = vec!["항목".to_string()];
                header.extend(first.choices.iter().cloned());
                header.push("응답 수".into());
                header.push("평균".into());
                let mut g = Grid { header, rows: Vec::new(), numeric: Vec::new() };
                for &m in members {
                    let r = &a.results[m];
                    let q = &s.questions[r.q];
                    let mut row = vec![q.grid.as_ref().map(|x| x.1.clone()).unwrap_or_else(|| q.title.clone())];
                    if let Some(f) = &r.freq {
                        row.extend(f.counts.iter().map(|c| c.to_string()));
                        row.push(f.answered.to_string());
                    }
                    row.push(r.stats.map(|st| surveystat::round_half_up(st.mean, 2)).unwrap_or_default());
                    g.rows.push(row);
                }
                g.numeric = (0..g.header.len()).map(|i| i > 0).collect();
                push_grid(&mut w, &g);
            }
        }
    }
    if let Some((gcol, tables)) = &a.cross {
        w.start_sheet("교차표", SheetOptions { header_rows: 0, text_columns: Vec::new(), autofilter: false });
        let gt = format!("교차 기준: {}", s.questions[*gcol].title);
        w.push_row_styled(&[(Value::Text(&gt), bold)]);
        let note = format!("응답 수 표 아래에 같은 모양의 비율(%) 표가 있습니다. 응답자 {SMALL}명 미만 집단은 '응답 적음'.");
        w.push_row(&[Value::Text(&note)]);
        for ct in tables {
            w.push_row(&[]);
            let tt = s.questions[ct.q].title.clone();
            w.push_row_styled(&[(Value::Text(&tt), bold), (Value::Text("응답 수"), bold)]);
            push_grid(&mut w, &cross_grid(s, *gcol, ct, false));
            if s.questions[ct.q].kind != Kind::Number {
                w.push_row_styled(&[(Value::Text(&tt), bold), (Value::Text("비율(%)"), bold)]);
                let mut g = cross_grid(s, *gcol, ct, false);
                for (k, row) in g.rows.iter_mut().enumerate() {
                    let base = ct.cross.base[k];
                    let small = base < SMALL;
                    for (j, v) in row.iter_mut().enumerate().skip(1).take(ct.cross.counts[k].len()) {
                        if !(small && s.settings.hide_small) {
                            *v = surveystat::pct(ct.cross.counts[k][j - 1], base);
                        }
                    }
                }
                push_grid(&mut w, &g);
            }
        }
    }
    // the answers, without the columns left out, personal data masked
    w.start_sheet("원자료", SheetOptions { header_rows: 1, text_columns: Vec::new(), autofilter: true });
    let tbl = &s.data.table;
    let cols: Vec<usize> = s.order.clone();
    let head: Vec<Value<'_>> = cols.iter().map(|&c| Value::Text(tbl.header[c].as_str())).collect();
    w.push_row(&head);
    for r in 0..tbl.rows.len() {
        let cells: Vec<String> = cols.iter().map(|&c| mask_text(tbl.cell(r, c)).0).collect();
        let row: Vec<Value<'_>> = cells
            .iter()
            .zip(&cols)
            .map(|(v, &c)| if matches!(s.questions[c].kind, Kind::Number | Kind::Scale) { cell(v, true) } else { Value::Text(v) })
            .collect();
        w.push_row(&row);
    }
    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    let opt = zipkit::write::FileOptions::default();
    for part in &pkg.parts {
        z.add_file(part.name.as_bytes(), &part.data, &opt).map_err(|_| problem("input", "엑셀 파일을 만들지 못했어요."))?;
    }
    Ok(z.finish(b""))
}

/// The report in `format`.
pub fn write(s: &Survey, a: &Analysis, format: Format) -> Result<Vec<u8>, Problem> {
    match format {
        Format::Xlsx => workbook(s, a),
        Format::Docx => {
            let j = doc_json(s, a);
            let doc = docxwrite::json::doc_from_json(j.as_bytes()).map_err(|e| problem("input", format!("report model: {e}")))?;
            let parts = docxwrite::write(&doc, &docxwrite::Options::report());
            pack(parts.iter().map(|x| (x.name.as_str(), x.data.as_slice(), x.compress)))
        }
        Format::Hwpx => {
            let j = doc_json(s, a);
            let doc = hwpxwrite::json::doc_from_json(j.as_bytes()).map_err(|e| problem("input", format!("report model: {e}")))?;
            let parts = hwpxwrite::write(&doc, &hwpxwrite::Options::report());
            pack(parts.iter().map(|x| (x.name.as_str(), x.data.as_slice(), x.compress)))
        }
    }
}
