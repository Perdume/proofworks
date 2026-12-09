//! Column settings from text, and the whole survey as JSON or text.
use crate::count::{Cross, Freq, GridTable, Stats, crosstab, frequency, grid_tables, stats, texts};
use crate::json::{Json, push_num, push_str};
use crate::kind::{Confidence, Kind};
use crate::num::{pct, round_half_up, score_text};
use crate::question::{ColumnOptions, Question};
use crate::table::Table;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write as _;

/// Find a column: `3` or `q3` is the third column (1-based, as the text
/// report numbers them), otherwise the exact title (spaces at the ends
/// ignored), otherwise the one title that contains the text.
pub fn column_ref(header: &[String], r: &str) -> Result<usize, String> {
    let t = r.trim();
    let num = t.strip_prefix('q').or_else(|| t.strip_prefix('Q')).unwrap_or(t);
    if !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) {
        return match num.parse::<usize>() {
            Ok(n) if n >= 1 && n <= header.len() => Ok(n - 1),
            _ => Err(format!("column {t}: the table has {} columns", header.len())),
        };
    }
    if let Some(i) = header.iter().position(|h| h.trim() == t) {
        return Ok(i);
    }
    let hits: Vec<usize> = (0..header.len()).filter(|&i| !t.is_empty() && header[i].contains(t)).collect();
    match hits.as_slice() {
        [i] => Ok(*i),
        [] => Err(format!("no column '{t}'")),
        _ => Err(format!("'{t}' is in {} column titles: use the column number", hits.len())),
    }
}

/// Split `a|b|c` (the `--options` and `--scale` lists).
pub fn bar_list(s: &str) -> Vec<String> {
    s.split('|').map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect()
}

fn str_list(v: &Json, what: &str) -> Result<Vec<String>, String> {
    match v {
        Json::Arr(a) => a
            .iter()
            .map(|x| x.as_str().map(str::to_string).ok_or_else(|| format!("{what}: a list of strings")))
            .collect(),
        Json::Str(s) => Ok(bar_list(s)),
        _ => Err(format!("{what}: a list of strings")),
    }
}

/// Apply column settings from a JSON object to `opts` (one entry per
/// column): each key is a column ([`column_ref`]), each value a kind id
/// (`"check"`) or an object with any of `kind`, `choices` (list, or
/// `"a|b"`), `scale` (highest first) and `reverse`.
pub fn apply_settings(header: &[String], opts: &mut [ColumnOptions], v: &Json) -> Result<(), String> {
    let Json::Obj(m) = v else { return Err("settings: a JSON object of columns".into()) };
    for (k, val) in m {
        let c = column_ref(header, k)?;
        let o = &mut opts[c];
        let kind = |s: &str| {
            Kind::from_id(s).ok_or_else(|| {
                format!("{k}: unknown kind '{s}' (single, check, likert, scale, grid, number, text, date, timestamp)")
            })
        };
        match val {
            Json::Str(s) => o.kind = Some(kind(s)?),
            Json::Obj(fields) => {
                for (f, x) in fields {
                    match (f.as_str(), x) {
                        ("kind", Json::Str(s)) => o.kind = Some(kind(s)?),
                        ("choices" | "options", x) => o.choices = Some(str_list(x, k)?),
                        ("scale", x) => o.scale = Some(str_list(x, k)?),
                        ("reverse", Json::Bool(b)) => o.reverse = *b,
                        _ => return Err(format!("{k}: unknown setting '{f}' (kind, choices, scale, reverse)")),
                    }
                }
            }
            _ => return Err(format!("{k}: a kind id or an object")),
        }
    }
    Ok(())
}

/// Something the reader should look at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// `surveystat/<name>`.
    pub rule: &'static str,
    /// `low`, `medium` or `high`.
    pub severity: &'static str,
    /// What and where (Korean).
    pub message: String,
    /// Column index.
    pub column: usize,
}

/// What to check before trusting the tables: kinds guessed with low
/// confidence, learned options joined only because one piece always
/// followed another, answers outside the option list.
pub fn findings(table: &Table, qs: &[Question]) -> Vec<Finding> {
    let mut out = Vec::new();
    for q in qs {
        if !q.forced && q.guess.confidence == Confidence::Low {
            out.push(Finding {
                rule: "surveystat/unsure-kind",
                severity: "low",
                message: format!(
                    "{}. {}: {}(으)로 봤지만 확실하지 않아요 ({})",
                    q.column + 1,
                    q.title,
                    q.kind.label(),
                    q.guess.reason
                ),
                column: q.column,
            });
        }
        if q.kind == Kind::Check && !q.given {
            for u in &q.unsure {
                out.push(Finding {
                    rule: "surveystat/unsure-choice",
                    severity: "low",
                    message: format!("{}. {}: '{u}'를 보기 하나로 봤어요. 늘 함께 골린 두 보기일 수도 있어요 (설문지 보기 목록을 넣으면 확실해져요)", q.column + 1, q.title),
                    column: q.column,
                });
            }
        }
        if q.kind.counted() {
            let f = frequency(table, q, None);
            if f.other_respondents > 0 {
                out.push(Finding {
                    rule: "surveystat/other-answers",
                    severity: "low",
                    message: format!(
                        "{}. {}: 보기에 없는 응답 {}명 (기타 응답으로 따로 셈)",
                        q.column + 1,
                        q.title,
                        f.other_respondents
                    ),
                    column: q.column,
                });
            }
        }
    }
    out
}

fn push_stats(out: &mut String, s: &Option<Stats>) {
    let Some(s) = s else {
        out.push_str("null");
        return;
    };
    let _ = write!(out, "{{\"n\":{},\"mean\":", s.n);
    push_num(out, s.mean);
    out.push_str(",\"mean_text\":");
    push_str(out, &round_half_up(s.mean, 2));
    out.push_str(",\"sd\":");
    match s.sd {
        Some(sd) => push_num(out, sd),
        None => out.push_str("null"),
    }
    out.push_str(",\"sd_text\":");
    match s.sd {
        Some(sd) => push_str(out, &round_half_up(sd, 2)),
        None => out.push_str("null"),
    }
    for (k, v) in [("median", s.median), ("min", s.min), ("max", s.max)] {
        let _ = write!(out, ",\"{k}\":");
        push_num(out, v);
    }
    out.push('}');
}

fn push_strs(out: &mut String, v: &[String]) {
    out.push('[');
    for (i, s) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_str(out, s);
    }
    out.push(']');
}

fn push_usizes(out: &mut String, v: &[usize]) {
    out.push('[');
    for (i, n) in v.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{n}");
    }
    out.push(']');
}

fn push_freq(out: &mut String, q: &Question, f: &Freq) {
    let _ = write!(out, "\"answered\":{},\"missing\":{},\"choices\":[", f.answered, f.missing);
    for (i, label) in q.choices.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let n = f.counts[i];
        out.push_str("{\"label\":");
        push_str(out, label);
        let _ = write!(out, ",\"count\":{n},\"pct\":");
        push_str(out, &pct(n, f.answered));
        if q.kind == Kind::Check {
            out.push_str(",\"pct_mentions\":");
            push_str(out, &pct(n, f.mentions));
        }
        out.push_str(",\"score\":");
        match q.scores.get(i).copied().flatten() {
            Some(s) => push_num(out, s),
            None => out.push_str("null"),
        }
        out.push('}');
    }
    out.push_str("],\"other\":[");
    for (i, (t, n)) in f.other.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"text\":");
        push_str(out, t);
        let _ = write!(out, ",\"count\":{n}}}");
    }
    let _ = write!(out, "],\"other_respondents\":{},\"other_pct\":", f.other_respondents);
    push_str(out, &pct(f.other_respondents, f.answered));
    let _ = write!(out, ",\"mentions\":{}", f.mentions);
}

fn push_question(out: &mut String, table: &Table, q: &Question, longest_first: bool) {
    let _ = write!(out, "{{\"column\":{},\"title\":", q.column);
    push_str(out, &q.title);
    out.push_str(",\"kind\":");
    push_str(out, q.kind.id());
    out.push_str(",\"kind_label\":");
    push_str(out, q.kind.label());
    out.push_str(",\"guess\":{\"kind\":");
    push_str(out, q.guess.kind.id());
    out.push_str(",\"confidence\":");
    push_str(out, q.guess.confidence.id());
    out.push_str(",\"reason\":");
    push_str(out, &q.guess.reason);
    let _ = write!(out, "}},\"forced\":{},\"given\":{},\"grid\":", q.forced, q.given);
    match &q.grid {
        Some((stem, row)) => {
            out.push_str("{\"stem\":");
            push_str(out, stem);
            out.push_str(",\"row\":");
            push_str(out, row);
            out.push('}');
        }
        None => out.push_str("null"),
    }
    out.push_str(",\"unsure\":");
    push_strs(out, &q.unsure);
    out.push(',');
    let f = frequency(table, q, None);
    push_freq(out, q, &f);
    out.push_str(",\"stats\":");
    push_stats(out, &stats(table, q, None));
    out.push_str(",\"texts\":");
    if q.kind == Kind::Text {
        out.push('[');
        for (i, (r, t)) in texts(table, q, longest_first).iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "{{\"row\":{r},\"text\":");
            push_str(out, t);
            out.push('}');
        }
        out.push(']');
    } else {
        out.push_str("null");
    }
    out.push('}');
}

fn push_grid(out: &mut String, qs: &[Question], g: &GridTable) {
    out.push_str("{\"stem\":");
    push_str(out, &g.stem);
    out.push_str(",\"columns\":");
    let cols: Vec<usize> = g.members.iter().map(|&i| qs[i].column).collect();
    push_usizes(out, &cols);
    out.push_str(",\"rows\":");
    push_strs(out, &g.rows);
    out.push_str(",\"choices\":");
    push_strs(out, &g.choices);
    out.push_str(",\"answered\":");
    push_usizes(out, &g.freq.iter().map(|f| f.answered).collect::<Vec<_>>());
    out.push_str(",\"counts\":[");
    for (i, f) in g.freq.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_usizes(out, &f.counts);
    }
    out.push_str("],\"pct\":[");
    for (i, f) in g.freq.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let p: Vec<String> = f.counts.iter().map(|&n| pct(n, f.answered)).collect();
        push_strs(out, &p);
    }
    out.push_str("],\"stats\":[");
    for (i, s) in g.stats.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_stats(out, s);
    }
    out.push_str("]}");
}

/// The targets crossed by a group question: every other question that has
/// a table or a mean (not times, dates or free text).
pub fn cross_targets(qs: &[Question], group: usize) -> Vec<usize> {
    (0..qs.len()).filter(|&i| i != group && (qs[i].kind.counted() || qs[i].kind == Kind::Number)).collect()
}

fn push_cross(out: &mut String, qs: &[Question], q: &Question, c: &Cross) {
    let _ = write!(out, "{{\"column\":{},\"title\":", q.column);
    push_str(out, &q.title);
    out.push_str(",\"kind\":");
    push_str(out, q.kind.id());
    out.push_str(",\"choices\":");
    push_strs(out, &q.choices);
    out.push_str(",\"base\":");
    push_usizes(out, &c.base);
    out.push_str(",\"counts\":[");
    for (i, row) in c.counts.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_usizes(out, row);
    }
    out.push_str("],\"row_pct\":[");
    for (i, row) in c.counts.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let p: Vec<String> = row.iter().map(|&n| pct(n, c.base[i])).collect();
        push_strs(out, &p);
    }
    out.push_str("],\"means\":[");
    for (i, s) in c.means.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_stats(out, s);
    }
    out.push_str("]}");
    let _ = qs;
}

/// The survey as JSON object fields (no braces, so a caller can put its own
/// fields first): `respondents`, `questions`, `grids` and `cross` (`null`
/// without a group question).
pub fn report_json_fields(table: &Table, qs: &[Question], by: Option<usize>, longest_first: bool) -> String {
    let mut out = String::new();
    let _ = write!(out, "\"respondents\":{},\"questions\":[", table.rows.len());
    for (i, q) in qs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_question(&mut out, table, q, longest_first);
    }
    out.push_str("],\"grids\":[");
    for (i, g) in grid_tables(table, qs).iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_grid(&mut out, qs, g);
    }
    out.push_str("],\"cross\":");
    match by.and_then(|b| qs.iter().position(|q| q.column == b)) {
        Some(gi) => {
            let gq = &qs[gi];
            let members = crate::count::group_rows(table, gq);
            let _ = write!(out, "{{\"group\":{},\"title\":", gq.column);
            push_str(&mut out, &gq.title);
            out.push_str(",\"groups\":");
            push_strs(&mut out, &gq.choices);
            out.push_str(",\"members\":");
            push_usizes(&mut out, &members.iter().map(Vec::len).collect::<Vec<_>>());
            out.push_str(",\"targets\":[");
            for (k, t) in cross_targets(qs, gi).into_iter().enumerate() {
                if k > 0 {
                    out.push(',');
                }
                let c = crosstab(table, gq, &qs[t]);
                push_cross(&mut out, qs, &qs[t], &c);
            }
            out.push_str("]}");
        }
        None => out.push_str("null"),
    }
    out
}

// ------------------------------------------------------------------ text

fn width(s: &str) -> usize {
    s.chars().map(|c| if (c as u32) >= 0x1100 && !matches!(c as u32, 0x2010..=0x2027) { 2 } else { 1 }).sum()
}

fn pad(s: &str, w: usize) -> String {
    let mut o = String::from(s);
    for _ in width(s)..w {
        o.push(' ');
    }
    o
}

fn lpad(s: &str, w: usize) -> String {
    let mut o = String::new();
    for _ in width(s)..w {
        o.push(' ');
    }
    o.push_str(s);
    o
}

fn stats_line(s: &Stats) -> String {
    let sd = s.sd.map_or_else(|| "-".to_string(), |v| round_half_up(v, 2));
    format!(
        "평균 {} (표준편차 {sd}, 중앙값 {}, 최소 {}, 최대 {}, {}명)",
        round_half_up(s.mean, 2),
        score_text(s.median),
        score_text(s.min),
        score_text(s.max),
        s.n
    )
}

/// The survey as text tables (Korean), for the terminal.
pub fn report_text(table: &Table, qs: &[Question], by: Option<usize>, longest_first: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "응답 {}명, 문항 {}개", table.rows.len(), qs.len());
    for q in qs {
        let _ = writeln!(out);
        let how = if q.forced { "지정함".to_string() } else { q.guess.reason.clone() };
        let _ = writeln!(out, "{}. {}  [{}] {}", q.column + 1, q.title, q.kind.label(), how);
        let f = frequency(table, q, None);
        let _ = writeln!(out, "   응답 {}명, 무응답 {}명", f.answered, f.missing);
        if q.kind == Kind::Text {
            let t = texts(table, q, longest_first);
            let _ = writeln!(out, "   자유 응답 {}개 ('없음'류 {}개 뺌)", t.len(), f.answered - t.len());
            for (_, s) in &t {
                let _ = writeln!(out, "   - {}", s.replace('\n', " "));
            }
            continue;
        }
        if !q.choices.is_empty() {
            let w = q.choices.iter().map(|c| width(c)).max().unwrap_or(4).clamp(8, 40);
            let check = q.kind == Kind::Check;
            let head = if check { "   명  응답자%  응답%" } else { "   명      %" };
            let _ = writeln!(out, "   {}{head}", pad("보기", w));
            for (i, c) in q.choices.iter().enumerate() {
                let n = f.counts[i];
                let mut line = format!("   {}{}{}", pad(c, w), lpad(&n.to_string(), 5), lpad(&pct(n, f.answered), 8));
                if check {
                    line.push_str(&lpad(&pct(n, f.mentions), 7));
                }
                let _ = writeln!(out, "{line}");
            }
            if f.other_respondents > 0 {
                let _ = writeln!(
                    out,
                    "   {}{}{}",
                    pad("기타 응답", w),
                    lpad(&f.other_respondents.to_string(), 5),
                    lpad(&pct(f.other_respondents, f.answered), 8)
                );
                for (t, n) in f.other.iter().take(10) {
                    let _ = writeln!(out, "     · {} ({n})", t.replace('\n', " "));
                }
                if f.other.len() > 10 {
                    let _ = writeln!(out, "     · … {}개 더", f.other.len() - 10);
                }
            }
        }
        if let Some(s) = stats(table, q, None) {
            let _ = writeln!(out, "   {}", stats_line(&s));
        }
        for u in &q.unsure {
            let _ = writeln!(out, "   확인: '{u}'를 보기 하나로 봤어요 (늘 함께 골린 두 보기일 수도 있어요)");
        }
    }
    for g in grid_tables(table, qs) {
        let _ = writeln!(out);
        let _ = writeln!(out, "그리드: {}", g.stem);
        let w = g.rows.iter().map(|r| width(r)).max().unwrap_or(4).clamp(6, 30);
        let mut head = format!("   {}", pad("", w));
        for c in &g.choices {
            head.push_str(&lpad(c, width(c).max(6) + 2));
        }
        head.push_str("    평균");
        let _ = writeln!(out, "{head}");
        for (i, r) in g.rows.iter().enumerate() {
            let f = &g.freq[i];
            let mut line = format!("   {}", pad(r, w));
            for (k, c) in g.choices.iter().enumerate() {
                line.push_str(&lpad(&pct(f.counts[k], f.answered), width(c).max(6) + 2));
            }
            line.push_str(&lpad(&g.stats[i].map_or_else(|| "-".to_string(), |s| round_half_up(s.mean, 2)), 8));
            let _ = writeln!(out, "{line}");
        }
        let _ = writeln!(out, "   (칸은 행마다 응답자 기준 %)");
    }
    if let Some(gi) = by.and_then(|b| qs.iter().position(|q| q.column == b)) {
        let gq = &qs[gi];
        let w = gq.choices.iter().map(|c| width(c)).max().unwrap_or(4).clamp(6, 30);
        for t in cross_targets(qs, gi) {
            let tq = &qs[t];
            let c = crosstab(table, gq, tq);
            let _ = writeln!(out);
            let _ = writeln!(out, "교차표: {} × {}. {}", gq.title, tq.column + 1, tq.title);
            let mut head = format!("   {}{}", pad("", w), lpad("명", 6));
            for ch in &tq.choices {
                head.push_str(&lpad(ch, width(ch).max(6) + 2));
            }
            if tq.scored() {
                head.push_str("    평균");
            }
            let _ = writeln!(out, "{head}");
            for (i, g) in c.groups.iter().enumerate() {
                let mut line = format!("   {}{}", pad(g, w), lpad(&c.base[i].to_string(), 6));
                for (k, ch) in tq.choices.iter().enumerate() {
                    line.push_str(&lpad(&pct(c.counts[i][k], c.base[i]), width(ch).max(6) + 2));
                }
                if tq.scored() {
                    line.push_str(&lpad(&c.means[i].map_or_else(|| "-".to_string(), |s| round_half_up(s.mean, 2)), 8));
                }
                let _ = writeln!(out, "{line}");
            }
            let _ = writeln!(
                out,
                "   (칸은 그룹마다 이 문항에 답한 사람 기준 %{})",
                if tq.kind == Kind::Check { ", 보기마다 고른 비율" } else { "" }
            );
        }
    }
    out
}
