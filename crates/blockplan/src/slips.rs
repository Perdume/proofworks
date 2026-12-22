//! 개인별 시험 안내: each student's exam week on a slip of their own, to print, cut out and
//! hand out in homeroom. Under 고교학점제 every student sits their own exams, and with the
//! exam rooms out of the homerooms each sits them in rooms of their own too, so the week's
//! timetable on the wall no longer tells a student where to be.
//!
//! A slip has the week's title, the student's class, 학번 and name, then the days down and
//! the periods across, each cell the exam they sit then. With a seating each cell also says
//! where, the room and the seat (and `자습` with its room and seat for a period they study in
//! a room); with one room for the week the room and seat come once, above the table. A cell
//! that is no period of its day is shaded. Slips come class by class, each class in 학번
//! order and on pages of its own (a homeroom teacher's pile; students whose 학번 tells no
//! class come last), as many to an A4 page (portrait) as fit, with dashed lines to cut along.
//! The page is plain HTML with inline CSS and no script (a Content-Security-Policy that
//! allows nothing else), so it opens and prints in any browser offline. The timetable should
//! have no student sitting two exams at once (the op refuses one); a cell shows one exam.

use crate::exam::{ExamModel, Slot, Timetable};
use crate::seating::{Mode, SeatModel, Seating, check, class_name, natural, student_class};
use crate::seatmap::{esc, text_lines};

/// The slips and what is in them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slips {
    /// The HTML document (UTF-8).
    pub html: String,
    /// Students with a slip: those with an exam (or, with a seating, a period in a room).
    pub students: usize,
    /// Students without one (no exam this week).
    pub left: usize,
    /// Classes (by 학번; students whose 학번 tells none make one more), each from a new page.
    pub classes: usize,
    /// Pages.
    pub pages: usize,
    /// Slips on a full page.
    pub per_page: usize,
    /// The checker's words on the seating (empty: no seating, or it keeps every rule).
    pub problems: Vec<String>,
}

const STYLE: &str = "@page{size:A4 portrait;margin:8mm}
*{box-sizing:border-box}
html,body{margin:0;padding:0}
body{color:#000;background:#fff;font:9pt/1.3 \"Pretendard\",\"Apple SD Gothic Neo\",\"Malgun Gothic\",\"Noto Sans KR\",\"Noto Sans CJK KR\",sans-serif;word-break:keep-all}
.note{margin:12px auto;max-width:194mm;padding:8px 12px;border:1px solid #999;border-radius:6px;background:#fff}
.page{display:grid;grid-template-columns:repeat(var(--across),var(--w));grid-auto-rows:var(--h);align-content:start;break-after:page;page-break-after:always}
.page:last-child{break-after:auto;page-break-after:auto}
.slip{border:1px dashed #777;padding:2.5mm;overflow:hidden}
.t{margin:0;font-size:8pt;line-height:1.25;color:#333;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.who{margin:0.4mm 0 0;font-size:10pt;line-height:1.3;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.cl{font-weight:700;margin-right:2mm}
.nm{font-size:13pt;font-weight:700;margin-left:1.5mm}
.rm{margin:0.4mm 0 0;font-size:10pt;line-height:1.3;white-space:nowrap;overflow:hidden}
table.tt{width:100%;table-layout:fixed;border-collapse:collapse;margin-top:1.2mm}
table.tt th,table.tt td{border:1px solid #444;padding:0.4mm 0.8mm;vertical-align:top;overflow:hidden}
table.tt th{background:#eee;font-size:8.5pt;line-height:1.25;font-weight:700;text-align:center}
table.tt th.d{text-align:left}
table.tt td{height:var(--row);line-height:1.25}
table.tt td.x{background:#ddd}
.ex{display:block;font-weight:700}
.st{display:block;color:#444}
.at{display:block;font-size:8.5pt}
.un{margin:0.8mm 0 0;font-size:8.5pt;line-height:1.25}
@media print{.note{display:none}}
@media screen{body{background:#e8e8e8}.page{background:#fff;margin:12px auto;width:210mm;min-height:297mm;padding:8mm;box-shadow:0 1px 4px #0003}}
";

/// The printed page less its margins (mm).
const PAGE_W: f64 = 194.0;
const PAGE_H: f64 = 281.0;
/// The day column, and the narrowest period column that leaves two slips across (mm).
const DAY_W: f64 = 17.0;
const CELL_MIN: f64 = 18.0;
/// A slip's padding, its title and name lines, the line of its room for the week, the
/// periods row, a line in a cell with its padding, the line of exams without a period (mm).
const PAD: f64 = 2.5;
const HEAD: f64 = 10.5;
const ROOM: f64 = 5.0;
const TH: f64 = 5.0;
const LINE: f64 = 4.0;
const CELL_PAD: f64 = 1.6;
const UNPLACED: f64 = 5.0;
/// Width of a Hangul letter at 9 pt (mm), for how many fit on a line of a cell.
const LETTER: f64 = 3.3;

/// What a student does in a period: the exam (none: 자습 in a room) and where.
#[derive(Clone, Copy)]
struct Cell {
    exam: Option<usize>,
    place: Option<(usize, u32)>,
}

/// One slip to draw.
struct Slip {
    s: usize,
    cells: Vec<Option<Cell>>,
    unplaced: Vec<usize>,
}

/// Every student's slip of week `m` with timetable `t` (and seating `seated`, if any), as one
/// HTML document for the week titled `title`.
pub fn slips_html(m: &ExamModel, t: &Timetable, seated: Option<(&SeatModel, &Seating)>, title: &str) -> Slips {
    let slots = m.slots();
    let at = |e: usize| t.at.get(e).copied().flatten();
    let index = |s: Slot| slots.iter().position(|&x| x == s);
    let rep = seated.map(|(sm, x)| check(m, sm, x));
    let mode = seated.map(|(sm, _)| sm.setup.rules.mode);
    let rooms: Vec<&str> =
        seated.map(|(sm, _)| sm.setup.rooms.iter().map(|r| r.name.as_str()).collect()).unwrap_or_default();

    // each student's periods, class by class (students whose 학번 tells none last), each in
    // 학번 order
    let mut order: Vec<usize> = (0..m.students.len()).collect();
    order.sort_by_cached_key(|&s| {
        let id = &m.students[s].id;
        let class = student_class(id);
        (class.is_none(), class, natural(id))
    });
    let mut slips: Vec<Slip> = Vec::new();
    for &s in &order {
        let mut cells: Vec<Option<Cell>> = vec![None; slots.len()];
        let mut unplaced = Vec::new();
        for &e in &m.students[s].exams {
            match at(e).and_then(index) {
                Some(i) => cells[i] = Some(Cell { exam: Some(e), place: None }),
                None => unplaced.push(e),
            }
        }
        if let Some((sm, x)) = seated {
            for (i, cell) in cells.iter_mut().enumerate() {
                if let Some(place) = x.at(sm, s, i) {
                    let exam = cell.and_then(|c| c.exam).or_else(|| sm.exam_at(s, i));
                    *cell = Some(Cell { exam, place: Some(place) });
                }
            }
        }
        if cells.iter().any(Option::is_some) || !unplaced.is_empty() {
            unplaced.sort_unstable_by(|&a, &b| m.exams[a].id.cmp(&m.exams[b].id));
            slips.push(Slip { s, cells, unplaced });
        }
    }

    // the size of a slip: every slip alike, the longest exam (and room) name in a cell
    let most = m.days.iter().map(|d| d.periods).max().unwrap_or(1).max(1) as f64;
    let across: usize = if DAY_W + most * CELL_MIN + 2.0 * PAD <= PAGE_W / 2.0 { 2 } else { 1 };
    let w = PAGE_W / across as f64;
    let per_line = ((w - 2.0 * PAD - DAY_W) / most / LETTER).max(1.0);
    let name_lines = m.exams.iter().map(|e| text_lines(&e.id, per_line)).chain([1]).max().unwrap_or(1);
    let place_lines = match seated {
        Some((sm, _)) if mode == Some(Mode::Move) => {
            sm.setup.rooms.iter().map(|r| text_lines(&format!("{} {}번", r.name, r.seats), per_line)).max().unwrap_or(1)
        }
        _ => 0,
    };
    let row = CELL_PAD + (name_lines + place_lines) as f64 * LINE;
    let mut h = 2.0 * PAD + HEAD + TH + m.days.len() as f64 * row + 1.5;
    if mode == Some(Mode::Fixed) {
        h += ROOM;
    }
    if slips.iter().any(|x| !x.unplaced.is_empty()) {
        h += UNPLACED;
    }
    let h = h.min(PAGE_H);
    let rows = ((PAGE_H / h).floor() as usize).max(1);
    let per_page = rows * across;

    // pages: each class from a new one
    let top = title.trim();
    let mut body = String::new();
    let (mut pages, mut classes) = (0usize, 0usize);
    let mut i = 0;
    while i < slips.len() {
        let class = student_class(&m.students[slips[i].s].id);
        let n = slips[i..].iter().take_while(|x| student_class(&m.students[x.s].id) == class).count();
        classes += 1;
        for chunk in slips[i..i + n].chunks(per_page) {
            pages += 1;
            body.push_str(&format!(
                "<div class=\"page\" style=\"--across:{across};--w:{w:.1}mm;--h:{h:.1}mm;--row:{row:.1}mm\">\n"
            ));
            for slip in chunk {
                body.push_str(&draw(m, &slots, top, slip, mode, &rooms));
            }
            body.push_str("</div>\n");
        }
        i += n;
    }

    let head =
        if top.is_empty() { String::from("개인별 시험 안내") } else { format!("{top} 개인별 시험 안내") };
    let where_ = match mode {
        None => "고사실 배정 없이 시험만 적었어요.",
        Some(Mode::Fixed) => "고사실과 자리는 이름 아래에 있어요(한 주 내내 같은 자리).",
        Some(Mode::Move) => "칸마다 그 교시의 고사실과 자리가 있어요.",
    };
    let left = m.students.len() - slips.len();
    let skipped = if left > 0 {
        format!(" 이번 주에 시험이 없는 학생 {left}명은 뺐어요.")
    } else {
        String::new()
    };
    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n<html lang=\"ko\"><head><meta charset=\"utf-8\">\n");
    html.push_str(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n",
    );
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    html.push_str(&format!("<title>{}</title>\n<style>\n{STYLE}</style></head><body>\n", esc(&head)));
    html.push_str(&format!(
        "<p class=\"note\">{}: 학생 {}명, {classes}개 반, {pages}장. 인쇄(Ctrl+P)하면 A4 세로 한 장에 {per_page}명씩 나오고, 반마다 새 장에서 시작해요. 점선을 따라 잘라 나눠 주세요. {where_}{skipped} 이 안내는 인쇄되지 않아요.</p>\n",
        esc(&head),
        slips.len()
    ));
    let problems = rep.map(|r| r.problems).unwrap_or_default();
    if !problems.is_empty() {
        html.push_str(&format!(
            "<p class=\"note\">이 고사실 배정은 지키지 못한 조건이 있어요: {}</p>\n",
            esc(&problems.join(" / "))
        ));
    }
    html.push_str(&body);
    html.push_str("</body></html>\n");
    Slips { html, students: slips.len(), left, classes, pages, per_page, problems }
}

/// One slip.
fn draw(m: &ExamModel, slots: &[Slot], top: &str, slip: &Slip, mode: Option<Mode>, rooms: &[&str]) -> String {
    let st = &m.students[slip.s];
    let mut out = String::from("<div class=\"slip\">");
    out.push_str(&format!("<p class=\"t\">{}</p>", esc(if top.is_empty() { "시험 안내" } else { top })));
    out.push_str("<p class=\"who\">");
    if let Some(c) = student_class(&st.id) {
        out.push_str(&format!("<span class=\"cl\">{}</span>", class_name(c)));
    }
    out.push_str(&esc(&st.id));
    if !st.name.is_empty() {
        out.push_str(&format!("<span class=\"nm\">{}</span>", esc(&st.name)));
    }
    out.push_str("</p>");
    if mode == Some(Mode::Fixed) {
        if let Some((r, seat)) = slip.cells.iter().flatten().find_map(|c| c.place) {
            out.push_str(&format!(
                "<p class=\"rm\">고사실 <b>{}</b> · <b>{seat}번</b> 자리 (한 주 내내)</p>",
                esc(rooms[r])
            ));
        }
    }
    let most = m.days.iter().map(|d| d.periods).max().unwrap_or(1).max(1);
    out.push_str("<table class=\"tt\"><colgroup><col style=\"width:17mm\">");
    for _ in 0..most {
        out.push_str("<col>");
    }
    out.push_str("</colgroup><tr><th class=\"d\"></th>");
    for p in 1..=most {
        out.push_str(&format!("<th>{p}교시</th>"));
    }
    out.push_str("</tr>");
    for (d, day) in m.days.iter().enumerate() {
        out.push_str(&format!("<tr><th class=\"d\">{}</th>", esc(&day.name)));
        for p in 1..=most {
            if p > day.periods {
                out.push_str("<td class=\"x\"></td>");
                continue;
            }
            let i = slots.iter().position(|&x| x == Slot { day: d, period: p });
            match i.and_then(|i| slip.cells[i]) {
                None => out.push_str("<td></td>"),
                Some(c) => {
                    out.push_str("<td>");
                    match c.exam {
                        Some(e) => out.push_str(&format!("<span class=\"ex\">{}</span>", esc(&m.exams[e].id))),
                        None => out.push_str("<span class=\"st\">자습</span>"),
                    }
                    if let (Some(Mode::Move), Some((r, seat))) = (mode, c.place) {
                        out.push_str(&format!("<span class=\"at\">{} {seat}번</span>", esc(rooms[r])));
                    }
                    out.push_str("</td>");
                }
            }
        }
        out.push_str("</tr>");
    }
    out.push_str("</table>");
    if !slip.unplaced.is_empty() {
        let list: Vec<String> = slip.unplaced.iter().map(|&e| esc(&m.exams[e].id)).collect();
        out.push_str(&format!("<p class=\"un\">시간이 정해지지 않은 시험: {}</p>", list.join(", ")));
    }
    out.push_str("</div>\n");
    out
}
