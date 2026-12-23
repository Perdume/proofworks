//! The result as JSON (the web page and `--json`) and as `.xlsx` workbooks.

use crate::json::{self, Json};
use crate::matching::{Status, Verdict};
use crate::table::{Roster, Statement};
use crate::{Error, Run};

fn n(v: usize) -> Json {
    json::n(v)
}

fn money(v: i64) -> Json {
    Json::Num(v as f64)
}

fn col(c: Option<usize>) -> Json {
    c.map_or(Json::Null, n)
}

fn grid(rows: &[Vec<String>]) -> Json {
    Json::Arr(rows.iter().map(|r| json::strs(r)).collect())
}

fn opt_s(s: Option<&str>) -> Json {
    s.map_or(Json::Null, json::s)
}

/// An error as `{"error": code, "message": ...}` (with the sheet for `no_columns`).
pub fn error(e: &Error) -> Json {
    let mut v = vec![("error", json::s(e.code)), ("message", json::s(&e.message))];
    if let Some(at) = &e.at {
        v.push(("sheets", json::strs(&at.0)));
        v.push(("sheet", n(at.1)));
        v.push(("preview", grid(&at.2)));
    }
    json::obj(v)
}

/// A statement's file report.
pub fn statement(s: &Statement) -> Json {
    let c = &s.cols;
    json::obj(vec![
        ("kind", json::s(s.kind.id())),
        ("encoding", opt_s(s.encoding)),
        ("sheets", json::strs(&s.sheets)),
        ("sheet", n(s.sheet)),
        ("header", n(s.header + 1)),
        ("names", json::strs(&s.names)),
        (
            "columns",
            json::obj(vec![
                ("date", col(c.date)),
                ("time", col(c.time)),
                ("in", col(c.inc)),
                ("out", col(c.out)),
                ("amount", col(c.amount)),
                ("kind", col(c.kind)),
                ("who", col(c.who)),
                ("memo", col(c.memo)),
            ]),
        ),
        ("rows", n(s.rows)),
        ("preview", grid(&s.preview)),
        ("deposits", n(s.deposits.len())),
        ("withdrawals", n(s.withdrawals)),
        ("skipped", n(s.skipped)),
        (
            "unread",
            Json::Arr(
                s.unread
                    .iter()
                    .map(|u| {
                        json::obj(vec![
                            ("row", n(u.row)),
                            ("who", json::s(&u.who)),
                            ("amount", json::s(&u.money)),
                            ("why", json::s(&u.why)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "repeated",
            Json::Arr(
                s.repeated.iter().map(|&(row, same)| json::obj(vec![("row", n(row)), ("same", n(same))])).collect(),
            ),
        ),
        ("period", s.period.as_ref().map_or(Json::Null, |(a, b)| json::strs(&[a, b]))),
        ("in_total", money(s.in_total)),
    ])
}

/// A roster's file report.
pub fn roster(r: &Roster) -> Json {
    let c = &r.cols;
    json::obj(vec![
        ("kind", json::s(r.kind.id())),
        ("encoding", opt_s(r.encoding)),
        ("sheets", json::strs(&r.sheets)),
        ("sheet", n(r.sheet)),
        ("header", r.header.map_or(n(0), |h| n(h + 1))),
        ("names", json::strs(&r.names)),
        (
            "columns",
            json::obj(vec![
                ("name", col(c.name)),
                ("amount", col(c.amount)),
                ("alias", Json::Arr(c.alias.iter().map(|&x| n(x)).collect())),
                ("extra", Json::Arr(c.extra.iter().map(|&x| n(x)).collect())),
            ]),
        ),
        ("rows", n(r.rows)),
        ("preview", grid(&r.preview)),
        ("people", n(r.people.len())),
        ("amount", r.amount.map_or(Json::Null, money)),
        (
            "unread",
            Json::Arr(
                r.people
                    .iter()
                    .filter_map(|p| p.due_text.as_ref().map(|t| (p, t)))
                    .map(|(p, t)| json::obj(vec![("row", n(p.row)), ("name", json::s(&p.name)), ("due", json::s(t))]))
                    .collect(),
            ),
        ),
        (
            "duplicates",
            Json::Arr(
                r.duplicates
                    .iter()
                    .map(|(name, rows)| Json::Arr(vec![json::s(name), Json::Arr(rows.iter().map(|&x| n(x)).collect())]))
                    .collect(),
            ),
        ),
    ])
}

/// The `inspect` result: each file's report or error (`null` when not given).
pub fn inspect(st: Option<Result<Statement, Error>>, ro: Option<Result<Roster, Error>>) -> Json {
    json::obj(vec![
        (
            "statement",
            match st {
                None => Json::Null,
                Some(Ok(s)) => statement(&s),
                Some(Err(e)) => error(&e),
            },
        ),
        (
            "roster",
            match ro {
                None => Json::Null,
                Some(Ok(r)) => roster(&r),
                Some(Err(e)) => error(&e),
            },
        ),
    ])
}

/// The `match` result.
pub fn matched(run: &Run) -> Json {
    let st = &run.statement;
    let people = &run.roster.people;
    let m = &run.matched;
    let s = &m.summary;
    let prow = |p: usize| n(people[p].row);
    let summary = json::obj(vec![
        ("people", n(s.people)),
        ("paid", n(s.paid)),
        ("short", n(s.short)),
        ("over", n(s.over)),
        ("unpaid", n(s.unpaid)),
        ("unknown", n(s.unknown)),
        ("deposits", n(s.deposits)),
        ("sure", n(s.sure)),
        ("check", n(s.check)),
        ("none", n(s.none)),
        ("skip", n(s.skip)),
        ("due_total", money(s.due_total)),
        ("paid_total", money(s.paid_total)),
        ("in_total", money(s.in_total)),
    ]);
    let ppl = people
        .iter()
        .zip(&m.people)
        .map(|(p, r)| {
            json::obj(vec![
                ("row", n(p.row)),
                ("name", json::s(&p.name)),
                ("alias", json::strs(&p.aliases)),
                ("extra", json::strs(&p.extra)),
                ("due", p.due.map_or(Json::Null, money)),
                ("paid", money(r.paid)),
                ("status", json::s(r.status.id())),
                (
                    "deposits",
                    Json::Arr(
                        r.deposits
                            .iter()
                            .map(|&(k, a)| json::obj(vec![("row", n(st.deposits[k].row)), ("amount", money(a))]))
                            .collect(),
                    ),
                ),
                ("pending", Json::Arr(r.pending.iter().map(|&k| n(st.deposits[k].row)).collect())),
                ("note", json::s(&r.note)),
            ])
        })
        .collect();
    let deps = st
        .deposits
        .iter()
        .zip(&m.outcomes)
        .map(|(d, o)| {
            json::obj(vec![
                ("row", n(d.row)),
                ("date", json::s(&d.date)),
                ("who", json::s(&d.who)),
                ("memo", json::s(&d.memo)),
                ("amount", money(d.amount)),
                ("verdict", json::s(o.verdict.id())),
                (
                    "to",
                    Json::Arr(
                        o.to.iter().map(|&(p, a)| json::obj(vec![("row", prow(p)), ("amount", money(a))])).collect(),
                    ),
                ),
                ("why", json::strs(&o.why)),
                (
                    "candidates",
                    Json::Arr(
                        o.candidates
                            .iter()
                            .map(|(p, w)| json::obj(vec![("row", prow(*p)), ("why", json::strs(w))]))
                            .collect(),
                    ),
                ),
                ("suggest", Json::Arr(o.suggest.iter().map(|&p| prow(p)).collect())),
            ])
        })
        .collect();
    json::obj(vec![
        ("statement", statement(st)),
        ("roster", roster(&run.roster)),
        ("summary", summary),
        ("people", Json::Arr(ppl)),
        ("deposits", Json::Arr(deps)),
    ])
}

/// Findings for the command line: deposits and dues that cannot be read, who did not pay, paid
/// too little or too much, deposits to check and deposits nobody on the roster made. `(rule,
/// severity, message)`.
pub fn findings(run: &Run) -> Vec<(&'static str, &'static str, String)> {
    let st = &run.statement;
    let people = &run.roster.people;
    let m = &run.matched;
    let mut out = Vec::new();
    for u in &st.unread {
        let what: Vec<&str> = [&*u.who, &*u.money].into_iter().filter(|x| !x.is_empty()).collect();
        let what = what.join(" ");
        out.push(("depositmatch/unread", "medium", format!("거래내역 {}행 {what}: {}. 세지 않았어요", u.row, u.why)));
    }
    if let [(row, same), more @ ..] = &st.repeated[..] {
        let what = match more.len() {
            0 => format!("{row}행: {same}행과 똑같은 줄이라 한 번만 셌어요"),
            k => format!("{row}행 외 {k}줄: 앞에 있는 줄과 똑같아서 한 번만 셌어요"),
        };
        out.push(("depositmatch/repeated", "low", format!("거래내역 {what}")));
    }
    for p in people {
        if let Some(t) = &p.due_text {
            let what = "숫자로 적어 주세요(낼 돈이 없으면 0)";
            out.push((
                "depositmatch/due",
                "medium",
                format!("명단 {}행 {}: 낼 돈('{t}')을 읽지 못했어요. {what}", p.row, p.name),
            ));
        }
    }
    if people.iter().all(|p| p.due.is_none() && p.due_text.is_none()) {
        let how = "모두가 낼 돈은 --amount로 정할 수 있어요";
        out.push(("depositmatch/no-dues", "low", format!("명단에 낼 돈이 없어 냈는지만 봤어요. {how}")));
    }
    for (p, r) in people.iter().zip(&m.people) {
        let due = p.due.map(crate::norm::won).unwrap_or_else(|| String::from("모름"));
        match r.status {
            Status::Unpaid => {
                out.push(("depositmatch/unpaid", "medium", format!("{}행 {}: 안 냄 (낼 돈 {due})", p.row, p.name)))
            }
            Status::Short => out.push((
                "depositmatch/short",
                "medium",
                format!("{}행 {}: 덜 냄 ({} / {due})", p.row, p.name, crate::norm::won(r.paid)),
            )),
            Status::Over => out.push((
                "depositmatch/over",
                "medium",
                format!("{}행 {}: 더 냄 ({} / {due})", p.row, p.name, crate::norm::won(r.paid)),
            )),
            Status::Paid | Status::Unknown => {}
        }
    }
    for (d, o) in st.deposits.iter().zip(&m.outcomes) {
        let what = format!("{}행 {} {} {}", d.row, d.date, d.who, crate::norm::won(d.amount));
        match o.verdict {
            Verdict::Check => {
                let who = |p: usize| format!("{}({}행)", people[p].name, people[p].row);
                let names: Vec<String> = o.candidates.iter().map(|(p, _)| who(*p)).collect();
                let pick = if o.suggest.is_empty() {
                    String::new()
                } else {
                    format!("; 추천 {}", o.suggest.iter().map(|&p| who(p)).collect::<Vec<_>>().join(" + "))
                };
                out.push((
                    "depositmatch/check",
                    "medium",
                    format!("{what}: 확인 필요 (후보 {}{pick}; {})", names.join(", "), o.why.join("; ")),
                ));
            }
            Verdict::None => out.push(("depositmatch/unknown", "low", format!("{what}: 모르는 입금"))),
            _ => {}
        }
    }
    out
}

// ---------- workbooks ----------

fn zip(pkg: ooxml::Package) -> Result<Vec<u8>, Error> {
    let mut z = zipkit::write::Writer::new();
    let opt = zipkit::write::FileOptions { method: zipkit::write::Method::Deflate(6), ..Default::default() };
    for p in &pkg.parts {
        z.add_file(p.name.as_bytes(), &p.data, &opt)
            .map_err(|e| Error::new("input", &format!("엑셀 파일을 만들 수 없어요 ({e}).")))?;
    }
    Ok(z.finish(b""))
}

fn fill(s: Status) -> ooxml::Fill {
    match s {
        Status::Paid => ooxml::Fill::Added,
        Status::Unpaid => ooxml::Fill::Removed,
        Status::Short | Status::Over | Status::Unknown => ooxml::Fill::Changed,
    }
}

/// The result workbook: 요약, 명단별, 입금별.
pub fn xlsx(run: &Run) -> Result<Vec<u8>, Error> {
    use ooxml::{Look, SheetOptions, Value};
    let st = &run.statement;
    let ro = &run.roster;
    let people = &ro.people;
    let m = &run.matched;
    let s = &m.summary;
    let mut w = ooxml::WorkbookWriter::new();
    let num = |v: i64| v.to_string();
    // 요약
    w.start_sheet("요약", SheetOptions { header_rows: 1, text_columns: vec![0], autofilter: false });
    w.push_row(&[Value::Text("항목"), Value::Text("값")]);
    let mut lines: Vec<(&str, String, bool)> = vec![
        ("명단 인원", num(s.people as i64), true),
        ("냄", num(s.paid as i64), true),
        ("덜 냄", num(s.short as i64), true),
        ("더 냄", num(s.over as i64), true),
        ("안 냄", num(s.unpaid as i64), true),
        ("모름(낼 돈을 읽지 못함)", num(s.unknown as i64), true),
        ("입금 건수", num(s.deposits as i64), true),
        ("확실", num(s.sure as i64), true),
        ("확인 필요", num(s.check as i64), true),
        ("모르는 입금", num(s.none as i64), true),
        ("관계없음", num(s.skip as i64), true),
        ("낼 돈 합계", num(s.due_total), true),
        ("명단 사람이 낸 돈 합계", num(s.paid_total), true),
        ("입금 합계", num(s.in_total), true),
    ];
    if s.unknown == 0 {
        lines.retain(|l| !l.0.starts_with("모름"));
    }
    if let Some((a, b)) = &st.period {
        lines.push(("거래 기간", format!("{a} ~ {b}"), false));
    }
    if !st.unread.is_empty() {
        let rows: Vec<String> = st.unread.iter().map(|u| u.row.to_string()).collect();
        lines.push(("읽지 못한 거래 행", rows.join(", "), false));
    }
    if !st.repeated.is_empty() {
        let rows: Vec<String> = st.repeated.iter().map(|r| r.0.to_string()).collect();
        lines.push(("두 번 나온 거래 행(한 번만 셈)", rows.join(", "), false));
    }
    for (k, v, is_num) in &lines {
        w.push_row(&[Value::Text(k), if *is_num { Value::Number(v) } else { Value::Text(v) }]);
    }
    // 명단별
    let extra_names: Vec<&str> = ro.cols.extra.iter().map(|&c| ro.names[c].as_str()).collect();
    let mut head: Vec<String> = vec!["명단 행".into(), "이름".into(), "입금자명".into()];
    head.extend(extra_names.iter().map(|x| String::from(*x)));
    head.extend(["낼 돈", "낸 돈", "차이", "상태", "입금 행", "확인할 입금 행", "메모"].map(String::from));
    let text_cols: Vec<usize> = (1..3 + extra_names.len()).chain([3 + extra_names.len() + 3]).collect();
    w.start_sheet("명단별", SheetOptions { header_rows: 1, text_columns: text_cols, autofilter: true });
    let hv: Vec<Value> = head.iter().map(|h| Value::Text(h)).collect();
    w.push_row(&hv);
    for (p, r) in people.iter().zip(&m.people) {
        let row = num(p.row as i64);
        let alias = p.aliases.join(", ");
        let due = p.due.map(num).unwrap_or_default();
        let paid = num(r.paid);
        let diff = p.due.map(|d| num(r.paid - d)).unwrap_or_default();
        let deps = r.deposits.iter().map(|&(k, _)| st.deposits[k].row.to_string()).collect::<Vec<_>>().join(", ");
        let pend = r.pending.iter().map(|&k| st.deposits[k].row.to_string()).collect::<Vec<_>>().join(", ");
        let plain = Look::default();
        let mut cells: Vec<(Value, Look)> =
            vec![(Value::Number(&row), plain), (Value::Text(&p.name), plain), (Value::Text(&alias), plain)];
        for x in &p.extra {
            cells.push((Value::Text(x), plain));
        }
        fn opt_num(v: &str) -> Value<'_> {
            if v.is_empty() { Value::Empty } else { Value::Number(v) }
        }
        cells.push((opt_num(&due), plain));
        cells.push((Value::Number(&paid), plain));
        cells.push((opt_num(&diff), plain));
        cells.push((Value::Text(r.status.ko()), Look { fill: fill(r.status), ..Look::default() }));
        cells.push((Value::Text(&deps), plain));
        cells.push((Value::Text(&pend), plain));
        cells.push((Value::Text(&r.note), plain));
        w.push_row_styled(&cells);
    }
    // 입금별
    w.start_sheet(
        "입금별",
        SheetOptions { header_rows: 1, text_columns: vec![1, 2, 3, 5, 6, 7, 8, 9], autofilter: true },
    );
    let head = ["거래 행", "날짜", "입금자명", "메모", "금액", "판정", "누구 몫", "이유", "후보", "추천"];
    w.push_row(&head.map(Value::Text));
    for (d, o) in st.deposits.iter().zip(&m.outcomes) {
        let row = num(d.row as i64);
        let amount = num(d.amount);
        let to =
            o.to.iter()
                .map(|&(p, a)| {
                    if o.to.len() > 1 {
                        format!("{}({}행) {}", people[p].name, people[p].row, crate::norm::won(a))
                    } else {
                        format!("{}({}행)", people[p].name, people[p].row)
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
        let why = o.why.join(" / ");
        let cands = o
            .candidates
            .iter()
            .map(|(p, _)| format!("{}({}행)", people[*p].name, people[*p].row))
            .collect::<Vec<_>>()
            .join(", ");
        let sug = o
            .suggest
            .iter()
            .map(|&p| format!("{}({}행)", people[p].name, people[p].row))
            .collect::<Vec<_>>()
            .join(", ");
        let f = match o.verdict {
            Verdict::Sure => ooxml::Fill::Added,
            Verdict::Check => ooxml::Fill::Changed,
            Verdict::None => ooxml::Fill::Removed,
            Verdict::Skip => ooxml::Fill::None,
        };
        let plain = Look::default();
        w.push_row_styled(&[
            (Value::Number(&row), plain),
            (Value::Text(&d.date), plain),
            (Value::Text(&d.who), plain),
            (Value::Text(&d.memo), plain),
            (Value::Number(&amount), plain),
            (Value::Text(o.verdict.ko()), Look { fill: f, ..Look::default() }),
            (Value::Text(&to), plain),
            (Value::Text(&why), plain),
            (Value::Text(&cands), plain),
            (Value::Text(&sug), plain),
        ]);
    }
    zip(w.finish())
}

/// A number cell's value in canonical digits, when it has one (dates and texts stay text).
fn number(c: &crate::read::Cell) -> Option<String> {
    let v = c.num?;
    if c.date.is_some() || !v.is_finite() {
        return None;
    }
    let s = if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") };
    ooxml::number_shape(&s).map(|_| s)
}

/// Whether a cell shows its number plainly (`30,000`, `12.5`): a copy without the cell's format
/// says the same. `010-1234-5678`, `00007` and `10%` do not.
fn plainly(text: &str) -> bool {
    let digits = text.trim_start_matches(|c: char| !c.is_ascii_digit()).as_bytes();
    let leading_zero = digits.len() > 1 && digits[0] == b'0' && digits[1].is_ascii_digit();
    !leading_zero && (crate::table::amount_text(text).is_some() || text.parse::<f64>().is_ok())
}

/// A CSV cell Excel would open as a number: digits without a leading zero (so `010...` and
/// `06236` stay text).
fn plain_int(t: &str) -> Option<String> {
    let body = t.strip_prefix('-').unwrap_or(t);
    let ok = !body.is_empty()
        && body.len() <= 15
        && body.bytes().all(|b| b.is_ascii_digit())
        && (body == "0" || !body.starts_with('0'));
    ok.then(|| String::from(t))
}

/// The roster as a workbook with the depositor names learned from decisions in an
/// `입금자명` column, every row where it was and every cell as it showed; and how many names were
/// added.
pub fn roster_xlsx(run: &Run) -> Result<(Vec<u8>, usize), Error> {
    use ooxml::{SheetOptions, Value};
    let ro = &run.roster;
    let people = &ro.people;
    let learned = &run.matched.learned;
    let at = ro.header.unwrap_or(ro.first);
    let width = ro.names.len();
    // an existing 입금자명 column takes the names; otherwise a new one at the end
    let target =
        ro.cols.alias.iter().copied().find(|&c| crate::norm::norm(&ro.names[c]).starts_with("입금자")).unwrap_or(width);
    let mut added = 0usize;
    // cells: (text, number) where a number cell keeps its value
    let mut rows: Vec<Vec<(String, Option<String>)>> = Vec::new();
    let mut header: Vec<(String, Option<String>)> = match ro.header {
        Some(h) => ro.grid[h].iter().map(|c| (c.text.clone(), None)).collect(),
        // no header row: give the name and amount columns their words, so the file is read
        // the same way next time
        None => (0..width)
            .map(|c| {
                let t = if Some(c) == ro.cols.name {
                    "이름"
                } else if Some(c) == ro.cols.amount {
                    "금액"
                } else {
                    ""
                };
                (String::from(t), None)
            })
            .collect(),
    };
    header.resize(width.max(target + 1), (String::new(), None));
    if target == width {
        header[target] = (String::from("입금자명"), None);
    }
    let text_like = ro.kind == crate::read::Kind::Csv || ro.kind == crate::read::Kind::Tsv;
    for (r, cells) in ro.grid.iter().enumerate() {
        if r == at {
            rows.push(std::mem::take(&mut header));
        }
        if ro.header == Some(r) {
            continue;
        }
        let mut row: Vec<(String, Option<String>)> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| {
                if c.above && r > ro.first && i != target {
                    return (String::new(), None);
                }
                let mut v = if text_like { plain_int(&c.text) } else { number(c).filter(|_| plainly(&c.text)) };
                if v.is_none() && Some(i) == ro.cols.amount && !c.text.is_empty() {
                    v = crate::table::amount_text(&c.text).map(|a| a.to_string());
                }
                (c.text.clone(), v)
            })
            .collect();
        row.resize(width.max(target + 1), (String::new(), None));
        if let Some(p) = people.iter().position(|p| p.row == r + 1) {
            let have: Vec<String> = crate::table::split_aliases(&row[target].0);
            let mut names = have.clone();
            for (q, a) in learned {
                let key = crate::norm::norm(a);
                if *q == p
                    && !names.iter().any(|x| crate::norm::norm(x) == key)
                    && !people[p].aliases.iter().any(|x| crate::norm::norm(x) == key)
                {
                    names.push(a.clone());
                    added += 1;
                }
            }
            if names.len() != have.len() {
                row[target] = (names.join(", "), None);
            }
        }
        rows.push(row);
    }
    while rows.len() > at + 1 && rows.last().is_some_and(|r| r.iter().all(|c| c.0.is_empty())) {
        rows.pop();
    }
    let mut w = ooxml::WorkbookWriter::new();
    let name = ro.sheets.get(ro.sheet).cloned().unwrap_or_else(|| String::from("명단"));
    let name = if text_like { String::from("명단") } else { name };
    // the titles above the header stay in view with it, unless they would fill the screen
    let header_rows = if at < 6 { at + 1 } else { 0 };
    w.start_sheet(&name, SheetOptions { header_rows, text_columns: Vec::new(), autofilter: false });
    for r in &rows {
        let cells: Vec<Value> = r
            .iter()
            .map(|(t, num)| match num {
                Some(n) => Value::Number(n),
                None if t.is_empty() => Value::Empty,
                None => Value::Text(t),
            })
            .collect();
        w.push_row(&cells);
    }
    let mut pkg = w.finish();
    let merged = merged_down(ro, target);
    if !merged.is_empty() {
        let all = format!("</sheetData><mergeCells count=\"{}\">{}</mergeCells>", merged.len(), merged.concat());
        for p in pkg.parts.iter_mut().filter(|p| p.name.starts_with("xl/worksheets/")) {
            p.data = String::from_utf8_lossy(&p.data).replacen("</sheetData>", &all, 1).into_bytes();
        }
    }
    Ok((zip(pkg)?, added))
}

/// The cells of the list that are merged down over several rows, for the saved roster: a name over
/// two rows is one person next month too. Not in the column that takes the learned names, where
/// each person has a cell.
fn merged_down(ro: &crate::table::Roster, target: usize) -> Vec<String> {
    let shift = 1 + usize::from(ro.header.is_none());
    let mut out = Vec::new();
    for c in (0..ro.names.len()).filter(|&c| c != target) {
        let above = |r: &usize| ro.grid[*r].get(c).is_some_and(|x| x.above);
        let mut r = ro.first;
        while r < ro.grid.len() {
            let last = (r + 1..ro.grid.len()).take_while(above).last().unwrap_or(r);
            if last > r {
                let col = ooxml::col_name(c);
                out.push(format!("<mergeCell ref=\"{col}{}:{col}{}\"/>", r + shift, last + shift));
            }
            r = last + 1;
        }
    }
    out
}
