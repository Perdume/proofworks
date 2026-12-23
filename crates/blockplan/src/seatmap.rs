//! 좌석 배치도: the seat charts of a seating, to print and post on each exam room's door.
//!
//! One A4 landscape page a chart: the week's title, the room and when (the whole week with
//! one room for the week, else the period), who is in it and how many proctors it needs,
//! then its seats as desks seen from the back of the room, the front (교탁) at the top. The
//! seats run down each column (분단) from the front and then on to the next column on the
//! right, so seat 1 is at the front on the left; each desk shows its number, the student's
//! 학번 and name and, when the room holds more than one exam (or 자습) in the period, what
//! the student sits. With one room for the week the chart also lists the room's periods:
//! the exams sat in each, with their seat numbers when there is more than one, so the
//! proctor hands out the right paper, and its proctors. Room by period the charts come in
//! period order, rooms in order within a period, as the exam papers are handed out.
//!
//! A room with more seats than [`MAX_ROWS`] rows of desks takes more pages (seats past the
//! last one used are left out first). The page is plain HTML with inline CSS and no script
//! (a Content-Security-Policy that allows nothing else), so it opens and prints in any
//! browser offline.

use std::collections::BTreeMap;

use crate::exam::ExamModel;
use crate::seating::{Mode, SeatModel, Seating, check};

/// Columns (분단) of desks when none is asked for.
pub const DEFAULT_COLUMNS: u32 = 6;
/// Most columns a chart takes.
pub const MAX_COLUMNS: u32 = 12;
/// Most rows of desks on a page.
pub const MAX_ROWS: u32 = 10;

/// A chart document and what is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatMap {
    /// The HTML document (UTF-8).
    pub html: String,
    /// Seat charts in it: one a room with one room for the week, else one a room and period.
    pub charts: usize,
    /// Rooms with a chart.
    pub rooms: usize,
    /// Students on the charts.
    pub students: usize,
    /// The checker's words on the seating (empty: it keeps every rule).
    pub problems: Vec<String>,
}

pub(crate) fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

const STYLE: &str = "@page{size:A4 landscape;margin:10mm}
*{box-sizing:border-box}
html,body{margin:0;padding:0}
body{color:#000;background:#fff;font:10.5pt/1.3 \"Pretendard\",\"Apple SD Gothic Neo\",\"Malgun Gothic\",\"Noto Sans KR\",\"Noto Sans CJK KR\",sans-serif;word-break:keep-all}
.note{margin:12px auto;max-width:277mm;padding:8px 12px;border:1px solid #999;border-radius:6px;background:#fff}
.page{break-after:page;page-break-after:always}
.page:last-child{break-after:auto;page-break-after:auto}
.top{margin:0;font-size:9pt;line-height:1.3;color:#333}
h1{margin:0;font-size:20pt;line-height:1.2}
h1 small{font-size:12pt;font-weight:600;margin-left:3mm}
.sub{margin:0.5mm 0 0;font-size:10.5pt;line-height:1.3}
.row{display:flex;gap:4mm;align-items:flex-start}
.room{flex:1;min-width:0}
.side{width:100mm;flex:none;margin-top:2mm}
.front{width:40%;margin:2mm auto 1mm;padding:0.6mm;border:2px solid #000;text-align:center;font-weight:700;font-size:10pt;letter-spacing:3px}
table.desks{width:100%;table-layout:fixed;border-collapse:separate;border-spacing:2mm}
table.desks td{border:1.5px solid #000;border-radius:1.5mm;padding:0;vertical-align:top}
table.desks td.empty{border-style:dashed;border-color:#999;color:#888}
table.desks td.none{border:0}
.d{height:var(--h);padding:0.6mm 1.2mm;overflow:hidden}
.no{display:block;font-size:9pt;font-weight:700;line-height:1.2}
.id{display:block;font-size:9.5pt;line-height:1.2}
.nm{display:block;font-size:13pt;font-weight:700;line-height:1.2}
.ex{display:block;font-size:8.5pt;line-height:1.2}
.c .no,.c .id{display:inline;font-size:8.5pt;margin-right:1.5mm}
.c .nm{font-size:11pt}
.c .ex{font-size:8pt}
table.cols{width:100%;table-layout:fixed;border-collapse:separate;border-spacing:2mm 0;font-size:8.5pt;color:#333}
table.cols td{text-align:center;padding:0}
table.uses{width:100%;border-collapse:collapse;font-size:8.5pt;line-height:1.25}
table.uses th,table.uses td{border:1px solid #666;padding:0.6mm 1.2mm;text-align:left;vertical-align:top}
table.uses th{background:#eee}
table.uses .w{width:21mm}
table.uses .n{width:9mm;white-space:nowrap}
@media print{.note{display:none}}
@media screen{body{background:#e8e8e8}.page{background:#fff;margin:12px auto;width:297mm;min-height:210mm;padding:10mm;box-shadow:0 1px 4px #0003}}
";

/// Height of the page under the title lines, less the front and the column numbers (mm).
const DESK_AREA: f64 = 148.0;
/// Height the list of periods beside the desks may take (mm), and the most columns of
/// desks that leave room for it.
const SIDE_AREA: f64 = 160.0;
const SIDE_COLUMNS: u32 = 8;
/// The list's head row, a line of it and a row's padding and border (mm).
const SIDE_HEAD: f64 = 5.5;
const SIDE_LINE: f64 = 3.75;
const SIDE_PAD: f64 = 1.5;

/// A desk with its student: seat, student, what they sit when the chart says.
struct Desk {
    seat: u32,
    s: usize,
    what: Option<String>,
}

/// One chart to draw.
struct Chart<'a> {
    room: &'a str,
    when: String,
    sub: String,
    desks: Vec<Desk>,
    seats: u32,
    /// With one room for the week: the rows of the list of periods, and its height (mm).
    side: Option<(String, f64)>,
}

/// The seat charts of seating `x` (its rooms, with `columns` desks across, 1 to
/// [`MAX_COLUMNS`]) as one HTML document for the week titled `title`.
pub fn seatmap_html(m: &ExamModel, sm: &SeatModel, x: &Seating, columns: u32, title: &str) -> SeatMap {
    let rep = check(m, sm, x);
    let columns = columns.clamp(1, MAX_COLUMNS);
    let rooms = &sm.setup.rooms;
    let nr = rooms.len();
    // who sits where in each period: (room, seat, student)
    let mut at: Vec<Vec<(usize, u32, usize)>> = vec![Vec::new(); sm.slots.len()];
    for (s, present) in sm.present.iter().enumerate() {
        for (k, &(slot, _)) in present.iter().enumerate() {
            if let (Some(&(r, seat)), Some(list)) = (x.place.get(s).and_then(|p| p.get(k)), at.get_mut(slot)) {
                if r < nr {
                    list.push((r, seat, s));
                }
            }
        }
    }
    let slot_name = |i: usize| {
        let sl = sm.slots[i];
        format!("{} {}교시", m.days[sl.day].name, sl.period)
    };
    let staff = |r: usize, i: usize| rep.uses[r].iter().find(|u| u.slot == i).map_or(0, |u| u.staff);
    // the exams of room r in period i: (exam or 자습, seats), exams in order, 자습 last
    let groups = |r: usize, i: usize| -> Vec<(Option<usize>, Vec<u32>)> {
        let mut by: BTreeMap<(bool, usize), Vec<u32>> = BTreeMap::new();
        for &(rr, seat, s) in &at[i] {
            if rr == r {
                let key = match sm.exam_at(s, i) {
                    Some(e) => (false, e),
                    None => (true, 0),
                };
                by.entry(key).or_default().push(seat);
            }
        }
        by.into_iter()
            .map(|((study, e), mut seats)| {
                seats.sort_unstable();
                (if study { None } else { Some(e) }, seats)
            })
            .collect()
    };
    let what = |g: Option<usize>| g.map_or_else(|| String::from("자습"), |e| m.exams[e].id.clone());
    let top = title.trim();
    let mut out = String::new();
    let mut charts = 0usize;
    let mut used = vec![false; nr];
    let mut seen = vec![false; m.students.len()];
    let mut draw = |c: Chart, out: &mut String| {
        for d in &c.desks {
            seen[d.s] = true;
        }
        charts += 1;
        out.push_str(&chart(m, top, &c, columns));
    };
    match sm.setup.rules.mode {
        Mode::Fixed => {
            for (r, room) in rooms.iter().enumerate() {
                let desks: Vec<Desk> = x
                    .place
                    .iter()
                    .take(m.students.len())
                    .enumerate()
                    .filter_map(|(s, p)| match p.first() {
                        Some(&(rr, seat)) if rr == r => Some(Desk { seat, s, what: None }),
                        _ => None,
                    })
                    .collect();
                if desks.is_empty() {
                    continue;
                }
                used[r] = true;
                let mut classes: BTreeMap<Option<(u32, u32)>, usize> = BTreeMap::new();
                for d in &desks {
                    *classes.entry(sm.class.get(d.s).copied().flatten()).or_insert(0) += 1;
                }
                let who: Vec<String> = classes
                    .iter()
                    .map(|(c, n)| match c {
                        Some((g, k)) => format!("{g}-{k} {n}명"),
                        None => format!("반 모름 {n}명"),
                    })
                    .collect();
                let sub = format!("한 주 내내 같은 자리 · 학생 {}명 ({})", desks.len(), who.join(", "));
                let (mut rows, mut height) = (String::new(), SIDE_HEAD);
                for u in &rep.uses[r] {
                    let gs = groups(r, u.slot);
                    let many = gs.len() > 1;
                    // the seats of each exam when there is more than one thing sat (자습: the rest)
                    let cell: Vec<String> = gs
                        .iter()
                        .map(|(g, seats)| {
                            let mut t = format!("{} {}명", what(*g), seats.len());
                            if many && g.is_some() {
                                t.push_str(&format!(" ({})", seat_list(seats)));
                            }
                            t
                        })
                        .collect();
                    let when = slot_name(u.slot);
                    let lines = cell.iter().map(|t| text_lines(t, 20.0)).sum::<usize>().max(text_lines(&when, 7.0));
                    height += lines as f64 * SIDE_LINE + SIDE_PAD;
                    rows.push_str(&format!(
                        "<tr><td>{}</td><td>{}</td><td>{}명</td></tr>\n",
                        esc(&when),
                        cell.iter().map(|t| esc(t)).collect::<Vec<_>>().join("<br>"),
                        u.staff
                    ));
                }
                let side = (!rows.is_empty()).then_some((rows, height));
                draw(Chart { room: &room.name, when: String::new(), sub, desks, seats: room.seats, side }, &mut out);
            }
        }
        Mode::Move => {
            for (i, sitting) in at.iter().enumerate() {
                for (r, room) in rooms.iter().enumerate() {
                    let gs = groups(r, i);
                    if gs.is_empty() {
                        continue;
                    }
                    used[r] = true;
                    let many = gs.len() > 1;
                    let mut desks: Vec<Desk> = sitting
                        .iter()
                        .filter(|&&(rr, _, _)| rr == r)
                        .map(|&(_, seat, s)| Desk { seat, s, what: many.then(|| what(sm.exam_at(s, i))) })
                        .collect();
                    desks.sort_unstable_by_key(|d| d.seat);
                    let list: Vec<String> =
                        gs.iter().map(|(g, seats)| format!("{} {}명", what(*g), seats.len())).collect();
                    let sub = format!("{} · 감독 {}명", list.join(", "), staff(r, i));
                    draw(
                        Chart { room: &room.name, when: slot_name(i), sub, desks, seats: room.seats, side: None },
                        &mut out,
                    );
                }
            }
        }
    }
    let rooms_used = used.iter().filter(|&&u| u).count();
    let students = seen.iter().filter(|&&x| x).count();
    let head = if top.is_empty() { String::from("좌석 배치도") } else { format!("{top} 좌석 배치도") };
    let order = match sm.setup.rules.mode {
        Mode::Fixed => {
            "고사실마다 한 장이고, 교시마다 그 고사실에서 보는 시험과 자리 번호는 오른쪽 표(자리가 모자라면 다음 장)에 있어요."
        }
        Mode::Move => "교시마다 쓰는 고사실마다 한 장이고, 교시 순서대로, 같은 교시는 고사실 순서대로 실었어요.",
    };
    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n<html lang=\"ko\"><head><meta charset=\"utf-8\">\n");
    html.push_str(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n",
    );
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    html.push_str(&format!("<title>{}</title>\n<style>\n{STYLE}</style></head><body>\n", esc(&head)));
    html.push_str(&format!(
        "<p class=\"note\">{}: 고사실 {rooms_used}곳, 배치도 {charts}장. {order} 인쇄(Ctrl+P)하면 A4 가로로 한 장에 하나씩 나와요. 앞(교탁)이 위쪽이고, 자리 번호는 1분단 맨 앞에서 뒤로 가다가 다음 분단으로 이어져요. 이 안내는 인쇄되지 않아요.</p>\n",
        esc(&head)
    ));
    if !rep.problems.is_empty() {
        html.push_str(&format!(
            "<p class=\"note\">이 고사실 배정은 지키지 못한 조건이 있어요: {}</p>\n",
            esc(&rep.problems.join(" / "))
        ));
    }
    html.push_str(&out);
    html.push_str("</body></html>\n");
    SeatMap { html, charts, rooms: rooms_used, students, problems: rep.problems }
}

/// `1~3·7·9~10번`.
fn seat_list(seats: &[u32]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < seats.len() {
        let mut j = i;
        while j + 1 < seats.len() && seats[j + 1] == seats[j] + 1 {
            j += 1;
        }
        parts.push(if j > i { format!("{}~{}", seats[i], seats[j]) } else { seats[i].to_string() });
        i = j + 1;
    }
    format!("{}번", parts.join("·"))
}

/// Lines `t` takes in a cell `per_line` Hangul wide (digits, signs and `·` about half as
/// wide).
pub(crate) fn text_lines(t: &str, per_line: f64) -> usize {
    let w: f64 = t.chars().map(|c| if c.is_ascii() || c == '·' { 0.55 } else { 1.0 }).sum();
    ((w / per_line).ceil() as usize).max(1)
}

/// The room's name for a title: `2-3 고사실`, `제1고사실`.
fn room_title(room: &str) -> String {
    if room.trim_end().ends_with("고사실") { room.to_string() } else { format!("{room} 고사실") }
}

/// One chart: as many pages as its desks take, then its list of periods on a page of its
/// own when the list does not fit beside the desks.
fn chart(m: &ExamModel, top: &str, c: &Chart, columns: u32) -> String {
    let last = c.desks.iter().map(|d| d.seat).max().unwrap_or(0);
    let cols = columns.min(c.seats.max(last)).max(1);
    let per_page = cols * MAX_ROWS;
    // every seat when they fit on a page, else up to the last one used
    let most = if c.seats.max(last) <= per_page { c.seats.max(last) } else { last }.max(1);
    let pages = most.div_ceil(per_page);
    let rows = most.min(per_page).div_ceil(cols);
    let h = (DESK_AREA / f64::from(rows) - 2.6).clamp(8.0, 26.0);
    let compact = h < 15.5;
    let side_fits = cols <= SIDE_COLUMNS && c.side.as_ref().is_some_and(|&(_, height)| height <= SIDE_AREA);
    let mut by_seat: BTreeMap<u32, &Desk> = BTreeMap::new();
    for d in &c.desks {
        by_seat.entry(d.seat).or_insert(d);
    }
    let name = room_title(c.room);
    let mut out = String::new();
    for p in 0..pages {
        let from = p * per_page + 1;
        let to = ((p + 1) * per_page).min(most);
        let part = if pages > 1 { format!(" ({}/{pages})", p + 1) } else { String::new() };
        out.push_str("<section class=\"page\">\n");
        if !top.is_empty() {
            out.push_str(&format!("<p class=\"top\">{}</p>\n", esc(top)));
        }
        out.push_str(&format!(
            "<h1>{}{}</h1>\n<p class=\"sub\">{}</p>\n",
            esc(&format!("{name}{part}")),
            if c.when.is_empty() { String::new() } else { format!("<small>{}</small>", esc(&c.when)) },
            esc(&c.sub)
        ));
        let beside = p == 0 && side_fits;
        out.push_str(if beside { "<div class=\"row\"><div class=\"room\">\n" } else { "<div>\n" });
        out.push_str("<div class=\"front\">교탁 (앞)</div>\n");
        out.push_str(&format!("<table class=\"desks{}\" style=\"--h:{h:.1}mm\">\n", if compact { " c" } else { "" }));
        for row in 0..rows {
            out.push_str("<tr>");
            for col in 0..cols {
                let seat = from + col * rows + row;
                if seat > to {
                    out.push_str("<td class=\"none\"></td>");
                    continue;
                }
                match by_seat.get(&seat) {
                    Some(d) => {
                        let st = &m.students[d.s];
                        let (id, nm) = if st.name.trim().is_empty() {
                            ("", st.id.as_str())
                        } else {
                            (st.id.as_str(), st.name.as_str())
                        };
                        out.push_str(&format!("<td><div class=\"d\"><span class=\"no\">{seat}</span>"));
                        if !id.is_empty() {
                            out.push_str(&format!("<span class=\"id\">{}</span>", esc(id)));
                        }
                        out.push_str(&format!("<span class=\"nm\">{}</span>", esc(nm)));
                        if let Some(w) = &d.what {
                            out.push_str(&format!("<span class=\"ex\">{}</span>", esc(w)));
                        }
                        out.push_str("</div></td>");
                    }
                    None => out.push_str(&format!(
                        "<td class=\"empty\"><div class=\"d\"><span class=\"no\">{seat}</span></div></td>"
                    )),
                }
            }
            out.push_str("</tr>\n");
        }
        out.push_str("</table>\n<table class=\"cols\"><tr>");
        for col in 0..cols {
            out.push_str(&format!("<td>{}분단</td>", col + 1));
        }
        out.push_str("</tr></table>\n</div>\n");
        if beside {
            if let Some((rows, _)) = &c.side {
                out.push_str("<div class=\"side\">");
                out.push_str(&uses_table(rows));
                out.push_str("</div></div>\n");
            }
        }
        out.push_str("</section>\n");
    }
    if let (Some((rows, _)), false) = (&c.side, side_fits) {
        out.push_str("<section class=\"page\">\n");
        if !top.is_empty() {
            out.push_str(&format!("<p class=\"top\">{}</p>\n", esc(top)));
        }
        out.push_str(&format!(
            "<h1>{}<small>교시마다 보는 시험과 자리</small></h1>\n<p class=\"sub\">{}</p>\n",
            esc(&name),
            esc(&c.sub)
        ));
        out.push_str(&uses_table(rows));
        out.push_str("</section>\n");
    }
    out
}

fn uses_table(rows: &str) -> String {
    format!(
        "<table class=\"uses\"><tr><th class=\"w\">교시</th><th>시험 (자리 번호)</th><th class=\"n\">감독</th></tr>\n{rows}</table>\n"
    )
}
