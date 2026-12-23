//! The plan as an Excel workbook: the block table to print, every section's roll, every
//! student's timetable by block, the choices to talk over with reasons, the counts per
//! course, and the checker's verdict; with an earlier plan (수강 정정 뒤), the choices that
//! moved. Same input, same bytes.

use blockmodel::{Model, Plan, check};
use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter};

use crate::explain::{advice, explain};
use crate::keep::{Earlier, compare};
use crate::project::Project;

/// Sheet names, in order.
pub const SHEETS: [&str; 6] = ["블록 편성", "반별 명단", "학생별", "조정 필요", "과목별 인원", "점검"];

/// The sheet after [`SHEETS`] when the workbook has an earlier plan: each choice that
/// moved, and each section that goes on under another label.
pub const CHANGES_SHEET: &str = "바뀐 학생";

/// Each section's label, in plan order: the course name, with "1반", "2반", ... when the
/// course has more than one section (numbered by block, then plan order).
pub fn labels(m: &Model, plan: &Plan) -> Vec<String> {
    let mut total = vec![0usize; m.courses.len()];
    for s in &plan.sections {
        if let Some(t) = total.get_mut(s.course) {
            *t += 1;
        }
    }
    let mut order: Vec<usize> = (0..plan.sections.len()).collect();
    order.sort_by_key(|&i| (plan.sections[i].block, i));
    let mut next = vec![0usize; m.courses.len()];
    let mut out = vec![String::new(); plan.sections.len()];
    for i in order {
        let c = plan.sections[i].course;
        let Some(course) = m.courses.get(c) else { continue };
        next[c] += 1;
        out[i] = if total[c] > 1 { format!("{} {}반", course.id, next[c]) } else { course.id.clone() };
    }
    out
}

enum C {
    T(String),
    N(String),
    E,
}

fn t(s: &str) -> C {
    C::T(s.to_string())
}

fn n(x: impl ToString) -> C {
    C::N(x.to_string())
}

fn row(w: &mut WorkbookWriter, cells: &[C], look: Look) {
    let v: Vec<(Value<'_>, Look)> = cells
        .iter()
        .map(|c| match c {
            C::T(s) => (Value::Text(s), look),
            C::N(s) => (Value::Number(s), look),
            C::E => (Value::Empty, look),
        })
        .collect();
    w.push_row_styled(&v);
}

fn plain() -> Look {
    Look::default()
}

fn bold() -> Look {
    Look { bold: true, ..Look::default() }
}

fn red() -> Look {
    Look { fill: Fill::Removed, ..Look::default() }
}

fn head(header_rows: usize, text_columns: Vec<usize>, autofilter: bool) -> SheetOptions {
    SheetOptions { header_rows, autofilter, text_columns }
}

fn name_of(p: &Project, s: usize) -> &str {
    p.names.get(s).map_or("", String::as_str)
}

/// The workbook. `notes` go on the verdict sheet (how the search ended, and so on);
/// `earlier`, the plan before 수강 정정, adds [`CHANGES_SHEET`].
pub fn xlsx(p: &Project, plan: &Plan, notes: &[String], earlier: Option<&Earlier>) -> Vec<u8> {
    let m = &p.model;
    let label = labels(m, plan);
    let teacher = |i: usize| plan.sections[i].teacher.and_then(|x| m.teachers.get(x)).map_or("", |x| x.id.as_str());
    let mut w = WorkbookWriter::new();

    // 1. The block table.
    let per_block: Vec<Vec<usize>> = (0..m.blocks.len())
        .map(|b| (0..plan.sections.len()).filter(|&i| plan.sections[i].block == b).collect())
        .collect();
    let width = per_block.iter().map(Vec::len).max().unwrap_or(0).max(1);
    w.start_sheet(SHEETS[0], head(2, Vec::new(), false));
    let title = if p.title.is_empty() { String::from("선택과목 블록 편성") } else { p.title.clone() };
    row(&mut w, &[t(&title)], bold());
    let mut h = vec![t("블록"), t("교실")];
    h.extend((1..=width).map(|i| t(&format!("수업 {i}"))));
    row(&mut w, &h, bold());
    for (b, list) in per_block.iter().enumerate() {
        let block = &m.blocks[b];
        let mut cells = vec![t(&block.id), block.rooms.map_or(C::E, n)];
        for &i in list {
            let sec = &plan.sections[i];
            let tch = teacher(i);
            let text = if tch.is_empty() {
                format!("{} ({}명)", label[i], sec.students.len())
            } else {
                format!("{} ({}명, {})", label[i], sec.students.len(), tch)
            };
            cells.push(C::T(text));
        }
        row(&mut w, &cells, plain());
    }

    // 2. Every section's roll.
    w.start_sheet(SHEETS[1], head(1, vec![5], true));
    row(&mut w, &[t("블록"), t("반"), t("과목"), t("교사"), t("인원"), t("학번"), t("이름")], bold());
    let mut order: Vec<usize> = (0..plan.sections.len()).collect();
    order.sort_by_key(|&i| (plan.sections[i].block, plan.sections[i].course, i));
    for i in order {
        let sec = &plan.sections[i];
        let (Some(b), Some(c)) = (m.blocks.get(sec.block), m.courses.get(sec.course)) else { continue };
        for &s in &sec.students {
            let Some(st) = m.students.get(s) else { continue };
            row(
                &mut w,
                &[
                    t(&b.id),
                    t(&label[i]),
                    t(&c.id),
                    t(teacher(i)),
                    n(sec.students.len()),
                    C::T(st.id.clone()),
                    t(name_of(p, s)),
                ],
                plain(),
            );
        }
    }

    // 3. Every student by block.
    let mut at: Vec<Vec<Option<usize>>> = vec![vec![None; m.blocks.len()]; m.students.len()];
    for (i, sec) in plan.sections.iter().enumerate() {
        for &s in &sec.students {
            if let Some(row) = at.get_mut(s) {
                if let Some(cell) = row.get_mut(sec.block) {
                    cell.get_or_insert(i);
                }
            }
        }
    }
    let mut dropped_of: Vec<Vec<usize>> = vec![Vec::new(); m.students.len()];
    for &(s, c) in &plan.dropped {
        if let Some(d) = dropped_of.get_mut(s) {
            d.push(c);
        }
    }
    w.start_sheet(SHEETS[2], head(1, vec![0], true));
    let mut h = vec![t("학번"), t("이름")];
    h.extend(m.blocks.iter().map(|b| t(&format!("{} 블록", b.id))));
    h.push(t("조정 필요"));
    row(&mut w, &h, bold());
    for (s, st) in m.students.iter().enumerate() {
        let mut cells = vec![C::T(st.id.clone()), t(name_of(p, s))];
        for cell in &at[s] {
            cells.push(match cell {
                Some(i) => C::T(label[*i].clone()),
                None => C::E,
            });
        }
        let d: Vec<&str> = dropped_of[s].iter().filter_map(|&c| m.courses.get(c)).map(|c| c.id.as_str()).collect();
        cells.push(C::T(d.join(", ")));
        row(&mut w, &cells, if d.is_empty() { plain() } else { red() });
    }

    // 4. Choices to talk over.
    w.start_sheet(SHEETS[3], head(1, vec![0], true));
    row(&mut w, &[t("학번"), t("이름"), t("과목"), t("이유"), t("할 수 있는 일"), t("빈 블록")], bold());
    let whys = explain(m, plan);
    if whys.is_empty() {
        row(&mut w, &[t("조정이 필요한 선택이 없어요")], plain());
    }
    for why in &whys {
        let free: Vec<&str> = why.free_blocks.iter().map(|&b| m.blocks[b].id.as_str()).collect();
        row(
            &mut w,
            &[
                C::T(m.students[why.student].id.clone()),
                t(name_of(p, why.student)),
                t(&m.courses[why.course].id),
                C::T(why.reason.clone()),
                C::T(advice(m, why)),
                C::T(free.join(", ")),
            ],
            plain(),
        );
    }

    // 5. Counts per course.
    w.start_sheet(SHEETS[4], head(1, Vec::new(), true));
    row(
        &mut w,
        &[t("과목"), t("신청"), t("배정"), t("조정"), t("반 수"), t("블록 (반 수)"), t("최소 인원"), t("최대 인원")],
        bold(),
    );
    let chosen = m.chosen_counts();
    for (c, course) in m.courses.iter().enumerate() {
        let secs: Vec<usize> = (0..plan.sections.len()).filter(|&i| plan.sections[i].course == c).collect();
        let placed: usize = secs.iter().map(|&i| plan.sections[i].students.len()).sum();
        let left = plan.dropped.iter().filter(|d| d.1 == c).count();
        let mut where_: Vec<(usize, usize)> = Vec::new();
        for &i in &secs {
            let b = plan.sections[i].block;
            match where_.iter_mut().find(|x| x.0 == b) {
                Some(x) => x.1 += 1,
                None => where_.push((b, 1)),
            }
        }
        where_.sort_unstable();
        let blocks: Vec<String> = where_
            .iter()
            .map(|&(b, k)| if k > 1 { format!("{} ({})", m.blocks[b].id, k) } else { m.blocks[b].id.clone() })
            .collect();
        row(
            &mut w,
            &[
                t(&course.id),
                n(chosen[c]),
                n(placed),
                n(left),
                n(secs.len()),
                C::T(blocks.join(", ")),
                n(course.min),
                course.max.map_or(C::E, n),
            ],
            if left > 0 { red() } else { plain() },
        );
    }

    // 6. The verdict.
    w.start_sheet(SHEETS[5], head(1, Vec::new(), false));
    row(&mut w, &[t("구분"), t("내용")], bold());
    for note in notes {
        row(&mut w, &[t("편성"), C::T(note.clone())], plain());
    }
    row(&mut w, &[t("학생"), C::T(format!("{}명, 선택 {}개", m.students.len(), chosen.iter().sum::<u32>()))], plain());
    row(&mut w, &[t("조정 필요"), C::T(format!("{}개", plan.dropped.len()))], plain());
    for r in &m.rules {
        let blockmodel::Rule::Rooms { name, courses, rooms } = r else { continue };
        let used: Vec<String> = (0..m.blocks.len())
            .map(|b| {
                let k = plan.sections.iter().filter(|s| s.block == b && courses.contains(&s.course)).count();
                format!("{} {k}", m.blocks[b].id)
            })
            .collect();
        let names: Vec<&str> = courses.iter().map(|&c| m.courses[c].id.as_str()).collect();
        let words = format!("{name} {rooms}개: {} (블록마다 쓰는 반: {})", names.join(", "), used.join(", "));
        row(&mut w, &[t("특별실"), C::T(words)], plain());
    }
    // teachers who come on some blocks' days only, and what they teach then
    for (k, tc) in m.teachers.iter().enumerate().filter(|(_, tc)| tc.blocks.len() < m.blocks.len()) {
        let names: Vec<&str> = tc.blocks.iter().filter_map(|&b| m.blocks.get(b)).map(|b| b.id.as_str()).collect();
        let mut taught: Vec<(usize, &str)> = plan
            .sections
            .iter()
            .filter(|s| s.teacher == Some(k) && s.block < m.blocks.len() && s.course < m.courses.len())
            .map(|s| (s.block, m.courses[s.course].id.as_str()))
            .collect();
        taught.sort_unstable();
        let list: Vec<String> = taught.iter().map(|&(b, c)| format!("{} {c}", m.blocks[b].id)).collect();
        let what = if list.is_empty() {
            String::from("맡은 반 없음")
        } else {
            format!("맡은 반: {}", list.join(", "))
        };
        row(
            &mut w,
            &[t("오는 날이 정해진 교사"), C::T(format!("{}: {} 블록에만 ({what})", tc.id, names.join(", ")))],
            plain(),
        );
    }
    match check(m, plan) {
        Ok(rep) => {
            let hard: Vec<&blockmodel::Violation> = rep.violations.iter().filter(|v| v.hard).collect();
            if hard.is_empty() {
                row(&mut w, &[t("점검"), t("꼭 지킬 조건을 모두 지켰어요")], plain());
            }
            for v in hard {
                row(&mut w, &[t("지키지 못한 조건"), C::T(v.message.clone())], red());
            }
        }
        Err(e) => row(&mut w, &[t("점검"), C::T(format!("설정 오류: {e}"))], red()),
    }
    if let Ok(b) = blockmodel::bound(m) {
        for msg in b.messages(m) {
            row(&mut w, &[t("미리 알 수 있는 조정"), C::T(msg)], plain());
        }
    }

    // 7. What moved since the earlier plan.
    if let Some(e) = earlier {
        let c = compare(m, e, plan);
        w.start_sheet(CHANGES_SHEET, head(2, vec![0], true));
        let [same, section, block, left] = c.counts;
        let line = format!(
            "앞 편성의 선택 {}개: 그대로 {same}개, 같은 블록 다른 반 {section}개, 블록이 바뀜 {block}개, 빠짐 {left}개. 새로 넣은 선택 {}개.",
            e.placed(),
            c.placed
        );
        row(&mut w, &[C::T(line)], bold());
        let h = ["학번", "이름", "과목", "바뀐 것", "앞 반", "앞 블록", "새 반", "새 블록"];
        row(&mut w, &h.map(t), bold());
        let was = |k: Option<usize>| {
            k.map_or((C::E, C::E), |k| (t(&e.sections[k].label), t(&m.blocks[e.sections[k].block].id)))
        };
        let now =
            |j: Option<usize>| j.map_or((C::E, C::E), |j| (t(&label[j]), t(&m.blocks[plan.sections[j].block].id)));
        for x in &c.changes {
            let ((a, ab), (b, bb)) = (was(x.from), now(x.to));
            let cells = [
                t(&m.students[x.student].id),
                t(name_of(p, x.student)),
                t(&m.courses[x.course].id),
                t(x.fate.words()),
                a,
                ab,
                b,
                bb,
            ];
            row(&mut w, &cells, plain());
        }
        for &(k, j) in &c.renamed {
            let ((a, ab), (b, bb)) = (was(Some(k)), now(Some(j)));
            let cells = [C::E, C::E, t(&m.courses[plan.sections[j].course].id), t("반 이름만 바뀜"), a, ab, b, bb];
            row(&mut w, &cells, plain());
        }
    }
    zip(&w.finish())
}

fn zip(pkg: &ooxml::Package) -> Vec<u8> {
    let mut z = zipkit::write::Writer::new();
    let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(6), ..Default::default() };
    for part in &pkg.parts {
        z.add_file(part.name.as_bytes(), &part.data, &fo).expect("workbook parts have short names");
    }
    z.finish(b"")
}

/// Sheet names of the exam workbook, in order.
pub const EXAM_SHEETS: [&str; 7] =
    ["고사 시간표", "과목별", "학생별", "고사실 명단", "시험지 봉투", "하루 많은 날", "점검"];

/// Sheet names of the exam workbook with a seating (고사실 배정), in order: the rolls and
/// the envelopes go by exam room, and `고사실 사용` has each room's periods and proctors.
pub const SEATED_SHEETS: [&str; 8] =
    ["고사 시간표", "과목별", "학생별", "고사실 명단", "시험지 봉투", "고사실 사용", "하루 많은 날", "점검"];

/// A seating of the exam week (고사실 배정) for the workbook.
pub type Seated<'a> = (&'a crate::seating::SeatModel, &'a crate::seating::Seating);

/// "2-3" for 학번 20305 (학년, 반 in two digits, 번호 in two), else empty.
pub fn homeroom(id: &str) -> String {
    let b = id.as_bytes();
    if b.len() == 5 && b.iter().all(u8::is_ascii_digit) {
        let class: u32 = id[1..3].parse().unwrap_or(0);
        if class > 0 {
            return format!("{}-{class}", &id[..1]);
        }
    }
    String::new()
}

/// The exam timetable as a workbook: the timetable by day and period, each exam with its
/// takers by homeroom, every student's timetable, the roll of each period by homeroom (for
/// exams sat in the students' own rooms), the envelopes of papers to pack (each exam's count
/// for each room), the days heavier than wanted, the check. `notes` go on the last sheet.
///
/// With a seating ([`SEATED_SHEETS`]) the students sit where it puts them: each exam's
/// takers by exam room too, every student's room and seat, the roll of each period by
/// room and seat (자습 for those studying), the envelopes by exam room, each room's
/// periods with what is sat in it and its proctors, and the seating's check.
pub fn exam_xlsx(
    m: &crate::exam::ExamModel,
    t: &crate::exam::Timetable,
    seated: Option<Seated<'_>>,
    notes: &[String],
) -> Vec<u8> {
    use crate::exam::{Slot, bound, check};
    use crate::seating::Mode;
    let slots = m.slots();
    let takers = m.takers();
    let at = |e: usize| t.at.get(e).copied().flatten();
    let in_slot = |s: Slot| -> Vec<usize> { (0..m.exams.len()).filter(|&e| at(e) == Some(s)).collect() };
    let most = m.days.iter().map(|d| d.periods).max().unwrap_or(1);
    let sheets: &[&str] = if seated.is_some() { &SEATED_SHEETS } else { &EXAM_SHEETS };
    // the seating's check: which exams each room holds in which period
    let seat_report = seated.map(|(sm, x)| crate::seating::check(m, sm, x));
    let fixed = seated.is_some_and(|(sm, _)| sm.setup.rules.mode == Mode::Fixed);
    let room_name = |r: usize| seated.map_or(String::new(), |(sm, _)| sm.setup.rooms[r].name.clone());
    // (period index, exam, room, sitters), in that order
    let mut sat_in: Vec<(usize, usize, usize, usize)> = Vec::new();
    if let Some(rep) = &seat_report {
        for (r, uses) in rep.uses.iter().enumerate() {
            for u in uses {
                sat_in.extend(u.exams.iter().map(|&(e, k)| (u.slot, e, r, k)));
            }
        }
    }
    sat_in.sort_unstable();
    let mut w = WorkbookWriter::new();

    // 1. The timetable.
    w.start_sheet(sheets[0], head(2, Vec::new(), false));
    let title = if m.title.is_empty() { String::from("고사 시간표") } else { m.title.clone() };
    row(&mut w, &[t_(&title)], bold());
    let mut h = vec![t_("날짜")];
    h.extend((1..=most).map(|p| t_(&format!("{p}교시"))));
    row(&mut w, &h, bold());
    for (d, day) in m.days.iter().enumerate() {
        let mut cells = vec![t_(&day.name)];
        for p in 1..=day.periods {
            let list = in_slot(Slot { day: d, period: p });
            cells.push(if list.is_empty() {
                C::E
            } else {
                C::T(
                    list.iter()
                        .map(|&e| format!("{} {}명", m.exams[e].id, takers[e].len()))
                        .collect::<Vec<_>>()
                        .join(" / "),
                )
            });
        }
        row(&mut w, &cells, plain());
    }

    // 2. Each exam, its takers by homeroom (and by exam room).
    w.start_sheet(sheets[1], head(1, Vec::new(), true));
    let mut h = vec![t_("과목"), t_("날짜"), t_("교시"), t_("응시 인원"), t_("반별 인원")];
    if seated.is_some() {
        h.push(t_("고사실별 인원"));
    }
    row(&mut w, &h, bold());
    let mut order: Vec<usize> = (0..m.exams.len()).collect();
    order.sort_by_key(|&e| (at(e).map_or((usize::MAX, 0), |s| (s.day, s.period)), e));
    for e in order {
        let mut by: Vec<(String, usize)> = Vec::new();
        for &s in &takers[e] {
            let r = homeroom(&m.students[s].id);
            if r.is_empty() {
                continue;
            }
            match by.iter_mut().find(|(x, _)| *x == r) {
                Some((_, k)) => *k += 1,
                None => by.push((r, 1)),
            }
        }
        by.sort_by_key(|a| natural(&a.0));
        let rooms = by.iter().map(|(r, k)| format!("{r} {k}명")).collect::<Vec<_>>().join(", ");
        let (day, period) = match at(e) {
            Some(s) => (C::T(m.days[s.day].name.clone()), n(s.period)),
            None => (t_("(시간 없음)"), C::E),
        };
        let mut cells = vec![C::T(m.exams[e].id.clone()), day, period, n(takers[e].len()), C::T(rooms)];
        if seated.is_some() {
            let by_room = sat_in
                .iter()
                .filter(|x| x.1 == e)
                .map(|&(_, _, r, k)| format!("{} {k}명", room_name(r)))
                .collect::<Vec<_>>()
                .join(", ");
            cells.push(C::T(by_room));
        }
        row(&mut w, &cells, plain());
    }

    // 3. Every student's timetable (with a seating, where they sit: one room and seat for
    // the week in its own columns, or the room and seat of each period in its cell; 자습
    // when they study in a room).
    w.start_sheet(sheets[2], head(1, vec![0], true));
    let mut h = vec![t_("학번"), t_("이름")];
    if fixed {
        h.extend([t_("고사실"), t_("좌석")]);
    }
    h.extend(slots.iter().map(|&s| C::T(m.slot_name(s))));
    h.push(t_("하루 최다"));
    row(&mut w, &h, bold());
    let mut by_student: Vec<usize> = (0..m.students.len()).collect();
    by_student.sort_by(|&a, &b| natural(&m.students[a].id).cmp(&natural(&m.students[b].id)));
    for &s in &by_student {
        let st = &m.students[s];
        let mut cells = vec![C::T(st.id.clone()), C::T(st.name.clone())];
        if let (true, Some((_, x))) = (fixed, seated) {
            match x.place.get(s).and_then(|p| p.first()) {
                Some(&(r, seat)) => cells.extend([C::T(room_name(r)), n(seat)]),
                None => cells.extend([C::E, C::E]),
            }
        }
        let mut per_day = vec![0usize; m.days.len()];
        for (i, &slot) in slots.iter().enumerate() {
            let exam = st.exams.iter().find(|&&e| at(e) == Some(slot)).copied();
            if exam.is_some() {
                per_day[slot.day] += 1;
            }
            let place = seated.and_then(|(sm, x)| x.at(sm, s, i));
            let what = exam.map_or("자습", |e| m.exams[e].id.as_str());
            cells.push(match (exam, place) {
                (_, Some((r, seat))) if !fixed => C::T(format!("{what} ({} {seat}번)", room_name(r))),
                (None, None) => C::E,
                _ => C::T(what.to_string()),
            });
        }
        cells.push(n(per_day.iter().max().copied().unwrap_or(0)));
        row(&mut w, &cells, plain());
    }

    // 4. The roll of each period by homeroom (with a seating, by room and seat).
    match seated {
        None => {
            w.start_sheet(sheets[3], head(1, vec![3], true));
            row(&mut w, &[t_("날짜"), t_("교시"), t_("반"), t_("학번"), t_("이름"), t_("과목")], bold());
        }
        Some(_) => {
            w.start_sheet(sheets[3], head(1, vec![4], true));
            let h = [t_("날짜"), t_("교시"), t_("고사실"), t_("좌석"), t_("학번"), t_("이름"), t_("과목")];
            row(&mut w, &h, bold());
        }
    }
    for (i, &slot) in slots.iter().enumerate() {
        let day = || C::T(m.days[slot.day].name.clone());
        if let Some((sm, x)) = seated {
            let mut here: Vec<(usize, u32, usize)> =
                (0..m.students.len()).filter_map(|s| x.at(sm, s, i).map(|(r, seat)| (r, seat, s))).collect();
            here.sort_by(|a, b| {
                (a.0, a.1)
                    .cmp(&(b.0, b.1))
                    .then_with(|| natural(&m.students[a.2].id).cmp(&natural(&m.students[b.2].id)))
            });
            for (r, seat, s) in here {
                let st = &m.students[s];
                let what = sm.exam_at(s, i).map_or("자습", |e| m.exams[e].id.as_str());
                let cells = [
                    day(),
                    n(slot.period),
                    C::T(room_name(r)),
                    n(seat),
                    C::T(st.id.clone()),
                    C::T(st.name.clone()),
                    t_(what),
                ];
                row(&mut w, &cells, plain());
            }
            continue;
        }
        let mut sitting: Vec<(usize, usize)> = Vec::new();
        for &e in &in_slot(slot) {
            sitting.extend(takers[e].iter().map(|&s| (s, e)));
        }
        sitting.sort_by(|a, b| natural(&m.students[a.0].id).cmp(&natural(&m.students[b.0].id)));
        for (s, e) in sitting {
            let st = &m.students[s];
            row(
                &mut w,
                &[
                    day(),
                    n(slot.period),
                    C::T(homeroom(&st.id)),
                    C::T(st.id.clone()),
                    C::T(st.name.clone()),
                    C::T(m.exams[e].id.clone()),
                ],
                plain(),
            );
        }
    }

    // 5. The envelopes to pack: the papers of each exam for each room, the students sitting
    // it in their homerooms (with a seating, in the rooms it puts them).
    w.start_sheet(sheets[4], head(1, Vec::new(), true));
    row(&mut w, &[t_("날짜"), t_("교시"), t_("과목"), t_("고사실"), t_("부수")], bold());
    if seated.is_some() {
        for &(i, e, r, k) in &sat_in {
            let slot = slots[i];
            let cells = [
                C::T(m.days[slot.day].name.clone()),
                n(slot.period),
                C::T(m.exams[e].id.clone()),
                C::T(room_name(r)),
                n(k),
            ];
            row(&mut w, &cells, plain());
        }
    }
    for &slot in slots.iter().filter(|_| seated.is_none()) {
        for e in in_slot(slot) {
            let mut by: Vec<(String, usize)> = Vec::new();
            for &s in &takers[e] {
                let r = homeroom(&m.students[s].id);
                let r = if r.is_empty() { String::from("(반 모름)") } else { r };
                match by.iter_mut().find(|(x, _)| *x == r) {
                    Some((_, k)) => *k += 1,
                    None => by.push((r, 1)),
                }
            }
            by.sort_by_key(|a| natural(&a.0));
            for (room, k) in by {
                row(
                    &mut w,
                    &[
                        C::T(m.days[slot.day].name.clone()),
                        n(slot.period),
                        C::T(m.exams[e].id.clone()),
                        C::T(room),
                        n(k),
                    ],
                    plain(),
                );
            }
        }
    }

    // 6. With a seating, each room's periods: what is sat in it, who studies, its proctors.
    if let (Some((sm, _)), Some(rep)) = (seated, &seat_report) {
        w.start_sheet(sheets[5], head(1, vec![2], true));
        let h = [
            t_("날짜"),
            t_("교시"),
            t_("고사실"),
            t_("좌석"),
            t_("시험 인원"),
            t_("과목"),
            t_("자습 인원"),
            t_("감독"),
        ];
        row(&mut w, &h, bold());
        let mut used: Vec<(usize, usize, &crate::seating::RoomUse)> =
            rep.uses.iter().enumerate().flat_map(|(r, us)| us.iter().map(move |u| (u.slot, r, u))).collect();
        used.sort_by_key(|x| (x.0, x.1));
        for (i, r, u) in used {
            let slot = slots[i];
            let what = u.exams.iter().map(|&(e, k)| format!("{} {k}명", m.exams[e].id)).collect::<Vec<_>>().join(", ");
            let cells = [
                C::T(m.days[slot.day].name.clone()),
                n(slot.period),
                C::T(room_name(r)),
                n(sm.setup.rooms[r].seats),
                n(u.exams.iter().map(|x| x.1).sum::<usize>()),
                if what.is_empty() { C::E } else { C::T(what) },
                n(u.study),
                n(u.staff),
            ];
            row(&mut w, &cells, plain());
        }
    }

    // 7. Days heavier than wanted.
    let r = check(m, t);
    w.start_sheet(sheets[sheets.len() - 2], head(1, vec![0], true));
    row(&mut w, &[t_("학번"), t_("이름"), t_("날짜"), t_("시험 수"), t_("과목")], bold());
    for l in &r.heavy {
        let st = &m.students[l.student];
        let look = if l.exams.len() as u32 > m.max_per_day { red() } else { plain() };
        row(
            &mut w,
            &[
                C::T(st.id.clone()),
                C::T(st.name.clone()),
                C::T(m.days[l.day].name.clone()),
                n(l.exams.len()),
                C::T(crate::exam::names(m, &l.exams)),
            ],
            look,
        );
    }

    // 8. The check.
    w.start_sheet(sheets[sheets.len() - 1], head(1, Vec::new(), false));
    row(&mut w, &[t_("항목"), t_("내용")], bold());
    row(&mut w, &[t_("제목"), C::T(title.clone())], plain());
    row(&mut w, &[t_("시험 날"), C::T(format!("{}일, 시험 시간 {}개", m.days.len(), slots.len()))], plain());
    row(&mut w, &[t_("학생"), n(m.students.len())], plain());
    row(&mut w, &[t_("과목"), n(m.exams.len())], plain());
    row(&mut w, &[t_("하루 최대"), C::T(format!("{}과목", m.max_per_day))], plain());
    row(&mut w, &[t_("하루 편한 수"), C::T(format!("{}과목 (넘는 시험 하나에 1)", m.easy_per_day))], plain());
    row(&mut w, &[t_("넘는 시험"), n(r.cost)], plain());
    let verdict = if r.feasible() {
        String::from("모든 조건을 지켰어요")
    } else {
        format!("지키지 못한 조건 {}개", r.hard())
    };
    row(&mut w, &[t_("점검"), C::T(verdict)], plain());
    for msg in r.messages(m) {
        row(&mut w, &[t_("지키지 못한 조건"), C::T(msg)], red());
    }
    for note in notes {
        row(&mut w, &[t_("찾기"), C::T(note.clone())], plain());
    }
    for msg in bound(m).messages(m) {
        row(&mut w, &[t_("미리 알 수 있는 것"), C::T(msg)], plain());
    }
    if let (Some((sm, _)), Some(rep)) = (seated, &seat_report) {
        seat_check_rows(&mut w, m, sm, rep);
    }
    zip(&w.finish())
}

/// The seating's rows of the check sheet: the rules, the proctors against the bound, the
/// rules broken, each period's proctors.
fn seat_check_rows(
    w: &mut WorkbookWriter,
    m: &crate::exam::ExamModel,
    sm: &crate::seating::SeatModel,
    rep: &crate::seating::SeatReport,
) {
    let rules = sm.setup.rules;
    let b = crate::seating::bound(m, sm);
    let seats: u64 = sm.setup.rooms.iter().map(|r| u64::from(r.seats)).sum();
    let own = if rules.own_room {
        "자기 반 교실에서 시험 봐도 돼요"
    } else {
        "자기 반 교실에서는 시험 보지 않아요"
    };
    let study = if rules.study {
        "시험이 없는 교시에도 자기 학년 시험이 있으면 고사실에서 자습해요"
    } else {
        "시험이 없는 교시에는 고사실에 오지 않아요"
    };
    let lines = [
        ("고사실 배정", String::from(rules.mode.word())),
        ("고사실", format!("{}곳, 좌석 {seats}개", sm.setup.rooms.len())),
        ("자기 반 교실", String::from(own)),
        ("자습", String::from(study)),
        ("고사실 감독", format!("시험 보는 고사실 {}명, 자습만 하는 고사실 {}명", rules.exam_staff, rules.study_staff)),
        ("감독 합계", format!("{}회 (하한 {}회)", rep.cost, b.cost)),
        (
            "고사실 점검",
            if rep.ok() {
                String::from("모든 조건을 지켰어요")
            } else {
                format!("지키지 못한 조건 {}개", rep.problems.len())
            },
        ),
    ];
    for (k, v) in lines {
        row(w, &[t_(k), C::T(v)], plain());
    }
    for p in &rep.problems {
        row(w, &[t_("지키지 못한 조건"), C::T(p.clone())], red());
    }
    for msg in &b.short {
        row(w, &[t_("미리 알 수 있는 것"), C::T(msg.clone())], plain());
    }
    for (i, &slot) in sm.slots.iter().enumerate() {
        let rooms = rep.uses.iter().filter(|us| us.iter().any(|u| u.slot == i)).count();
        if rep.staff[i] == 0 && b.periods[i].staff == 0 {
            continue;
        }
        let v = format!("{}: {}회 (하한 {}회), 고사실 {rooms}곳", m.slot_name(slot), rep.staff[i], b.periods[i].staff);
        row(w, &[t_("교시별 감독"), C::T(v)], plain());
    }
}

fn t_(s: &str) -> C {
    t(s)
}

/// Sheet names of the proctoring workbook, in order: those of the template of the proctor
/// app (apps/proctor, 시험 감독 배정), which finds each sheet by its headings.
pub const PROCTOR_SHEETS: [&str; 5] = ["시험 시간표", "교사 명단", "고사실", "학부모 감독", "쓰는 법"];

/// Sheet names of the proctoring workbook with a seating (고사실 배정), in order: `고사실
/// 사용` (each room in each period it is used, with its proctors) takes the place of
/// `고사실`.
pub const SEATED_PROCTOR_SHEETS: [&str; 5] = ["시험 시간표", "교사 명단", "고사실 사용", "학부모 감독", "쓰는 법"];

/// The proctoring workbook and what is in it, for the words around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProctorBook {
    /// The .xlsx.
    pub bytes: Vec<u8>,
    /// Grades with a column on the timetable.
    pub grades: Vec<u32>,
    /// Exam rooms: the students' homerooms, or with a seating its rooms in use.
    pub rooms: Vec<String>,
    /// Rows of the timetable (periods with an exam).
    pub periods: usize,
    /// Rows of `고사실 사용` (a room in a period), 0 without a seating.
    pub uses: usize,
    /// What was left out and why.
    pub notes: Vec<String>,
}

/// Grade and class of a five-digit 학번 (20305: 2학년 3반).
fn grade_class(id: &str) -> Option<(u32, u32)> {
    let h = homeroom(id);
    let (g, c) = h.split_once('-')?;
    Some((g.parse().ok()?, c.parse().ok()?))
}

/// The exam timetable as the workbook the proctor app reads (its template's sheets):
/// `시험 시간표` (날짜, 교시, 시작, 끝 and a column per grade with the exams sat then; the
/// electives of one period share a cell, `물리학Ⅰ, 화학Ⅰ`), `교사 명단` (the headings, for
/// the school to fill), `고사실` (every homeroom with one 정감독: the exams are sat in the
/// students' own rooms, so a grade's rooms are watched whenever any of it sits an exam),
/// `학부모 감독` (the headings: parents who help when proctors run short, 부감독 only, never in
/// a room where their child's class sits) and `쓰는 법`. Grade and homeroom come from
/// five-digit 학번s. `dates` (one per day,
/// `2027-07-06`) fill the date column, else the days' names do.
///
/// With a seating ([`SEATED_PROCTOR_SHEETS`]) the students sit where it puts them, so
/// `고사실 사용` takes the place of `고사실`: each room in each period it is used, its
/// proctors (정 1, the rest 부), the exams sat in it (자습 when only studied in), the
/// classes sitting one there (for the homeroom rule) and the head counts.
pub fn proctor_xlsx(
    m: &crate::exam::ExamModel,
    t: &crate::exam::Timetable,
    dates: Option<&[String]>,
    seated: Option<Seated<'_>>,
) -> Result<ProctorBook, String> {
    let takers = m.takers();
    let gc: Vec<Option<(u32, u32)>> = m.students.iter().map(|s| grade_class(&s.id)).collect();
    if gc.iter().all(Option::is_none) {
        return Err("학번에서 학년과 반을 알 수 없어요(20305처럼 학년 1자리, 반 2자리, 번호 2자리). \
                    감독 배정 양식은 학년마다 시험 시간표를 쓰니 이런 학번이 있어야 해요"
            .into());
    }
    if let Some(d) = dates {
        if d.len() != m.days.len() {
            return Err(format!("날짜가 {}개인데 시험 날은 {}일이에요", d.len(), m.days.len()));
        }
    }
    let mut notes = Vec::new();
    let unknown = gc.iter().filter(|x| x.is_none()).count();
    if unknown > 0 {
        notes.push(format!("학번에서 반을 알 수 없는 학생 {unknown}명은 고사실에 넣지 못했어요"));
    }
    let mut grades: Vec<u32> = gc.iter().flatten().map(|x| x.0).collect();
    grades.sort_unstable();
    grades.dedup();
    let mut rooms: Vec<(u32, u32)> = gc.iter().flatten().copied().collect();
    rooms.sort_unstable();
    rooms.dedup();
    // the grades sitting each exam
    let exam_grades: Vec<Vec<u32>> = takers
        .iter()
        .map(|ts| {
            let mut g: Vec<u32> = ts.iter().filter_map(|&s| gc[s].map(|x| x.0)).collect();
            g.sort_unstable();
            g.dedup();
            g
        })
        .collect();
    let no_grade: Vec<&str> = (0..m.exams.len())
        .filter(|&e| exam_grades[e].is_empty() && !takers[e].is_empty())
        .map(|e| m.exams[e].id.as_str())
        .collect();
    if !no_grade.is_empty() {
        notes.push(format!("학년을 알 수 없는 학생만 보는 시험은 빠졌어요: {}", no_grade.join(", ")));
    }
    let unplaced: Vec<&str> = (0..m.exams.len())
        .filter(|&e| t.at.get(e).copied().flatten().is_none())
        .map(|e| m.exams[e].id.as_str())
        .collect();
    if !unplaced.is_empty() {
        notes.push(format!("시간이 정해지지 않은 시험은 빠졌어요: {}", unplaced.join(", ")));
    }

    let rep = seated.map(|(sm, x)| crate::seating::check(m, sm, x));
    if let Some(p) = rep.as_ref().and_then(|r| r.problems.first()) {
        notes.push(format!("고사실 배정 점검에서 지키지 못한 조건이 있어요: {p}"));
    }
    let sheets = if seated.is_some() { SEATED_PROCTOR_SHEETS } else { PROCTOR_SHEETS };
    let day_of = |slot: crate::exam::Slot| dates.map_or(m.days[slot.day].name.clone(), |d| d[slot.day].clone());
    let mut w = WorkbookWriter::new();
    let head_look = Look { fill: Fill::Changed, bold: true, text: true };
    let hdr = |w: &mut WorkbookWriter, cells: &[String]| {
        w.push_row_styled(&cells.iter().map(|c| (Value::Text(c), head_look)).collect::<Vec<_>>());
    };
    // 1. The timetable, one row per period with an exam.
    let width = 4 + grades.len();
    w.start_sheet(sheets[0], head(1, (0..width).collect(), false));
    let mut h: Vec<String> = ["날짜", "교시", "시작", "끝"].iter().map(|x| x.to_string()).collect();
    h.extend(grades.iter().map(|g| format!("{g}학년")));
    hdr(&mut w, &h);
    let mut periods = 0;
    for slot in m.slots() {
        let cells: Vec<String> = grades
            .iter()
            .map(|g| {
                // in its grade's column an exam named after the grade (수학(1학년), from
                // merging the grades' weeks) is just 수학
                let suffix = format!("({g}학년)");
                (0..m.exams.len())
                    .filter(|&e| t.at.get(e).copied().flatten() == Some(slot) && exam_grades[e].contains(g))
                    .map(|e| {
                        let id = m.exams[e].id.as_str();
                        id.strip_suffix(suffix.as_str()).filter(|x| !x.is_empty()).unwrap_or(id)
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .collect();
        if cells.iter().all(String::is_empty) {
            continue;
        }
        periods += 1;
        let mut r = vec![C::T(day_of(slot)), C::T(slot.period.to_string()), C::E, C::E];
        r.extend(cells.into_iter().map(|c| if c.is_empty() { C::E } else { C::T(c) }));
        row(&mut w, &r, plain());
    }
    // 2. The teacher list, to fill.
    w.start_sheet(sheets[1], head(1, (0..6).collect(), false));
    hdr(&mut w, &["이름", "과목", "담임", "감면(%)", "제외", "비고"].map(String::from));
    // 3. The rooms: with a seating, each room in each period it is used; else every
    // homeroom, one 정감독.
    let (names, uses) = match (seated, &rep) {
        (Some((sm, x)), Some(rep)) => {
            w.start_sheet(sheets[2], head(1, vec![0, 2, 5, 6], false));
            let h = ["날짜", "교시", "고사실", "정감독", "부감독", "과목", "반", "시험 인원", "자습 인원"];
            hdr(&mut w, &h.map(String::from));
            // the classes sitting an exam in each room in each period
            let mut classes: Vec<Vec<Vec<(u32, u32)>>> = vec![vec![Vec::new(); sm.slots.len()]; sm.setup.rooms.len()];
            for s in 0..m.students.len() {
                let Some(c) = sm.class[s] else { continue };
                for &(i, sitting) in &sm.present[s] {
                    if let (true, Some((r, _))) = (sitting, x.at(sm, s, i)) {
                        classes[r][i].push(c);
                    }
                }
            }
            let mut used: Vec<(usize, usize, &crate::seating::RoomUse)> =
                rep.uses.iter().enumerate().flat_map(|(r, us)| us.iter().map(move |u| (u.slot, r, u))).collect();
            used.sort_by_key(|x| (x.0, x.1));
            for &(i, r, u) in &used {
                let slot = sm.slots[i];
                let exams = u.exams.iter().map(|&(e, _)| m.exams[e].id.as_str()).collect::<Vec<_>>().join(", ");
                let mut cs = core::mem::take(&mut classes[r][i]);
                cs.sort_unstable();
                cs.dedup();
                let cs = cs.into_iter().map(crate::seating::class_name).collect::<Vec<_>>().join(", ");
                let chief = u.staff.min(1);
                let cells = [
                    C::T(day_of(slot)),
                    C::T(slot.period.to_string()),
                    C::T(sm.setup.rooms[r].name.clone()),
                    n(chief),
                    n(u.staff - chief),
                    if exams.is_empty() { t_("자습") } else { C::T(exams) },
                    if cs.is_empty() { C::E } else { C::T(cs) },
                    n(u.exams.iter().map(|x| x.1).sum::<usize>()),
                    n(u.study),
                ];
                row(&mut w, &cells, plain());
            }
            let names = (0..sm.setup.rooms.len())
                .filter(|&r| !rep.uses[r].is_empty())
                .map(|r| sm.setup.rooms[r].name.clone())
                .collect();
            (names, used.len())
        }
        _ => {
            w.start_sheet(sheets[2], head(1, vec![0], false));
            hdr(&mut w, &["고사실", "학년", "정감독", "부감독"].map(String::from));
            let names: Vec<String> = rooms.iter().map(|(g, c)| format!("{g}-{c}")).collect();
            for ((g, _), name) in rooms.iter().zip(&names) {
                row(&mut w, &[C::T(name.clone()), n(g), n(1), n(0)], plain());
            }
            (names, 0)
        }
    };
    // 4. Parents who help (학부모 감독), to fill when the proctors run short.
    w.start_sheet(sheets[3], head(1, (0..5).collect(), false));
    hdr(&mut w, &["이름", "자녀 반", "올 수 있는 날짜·교시", "횟수", "비고"].map(String::from));
    // 5. How to use it.
    w.start_sheet(sheets[4], SheetOptions::default());
    let title = if m.title.is_empty() {
        String::from("감독 배정 양식")
    } else {
        format!("{} 감독 배정 양식", m.title)
    };
    let mut help = vec![
        title,
        String::new(),
        String::from(
            "이 파일을 '시험 감독 배정' 화면(proctor.html)에 놓으면 시험 시간표와 고사실을 한꺼번에 읽어요. 파일은 컴퓨터 밖으로 나가지 않아요.",
        ),
        String::from(
            "1. '교사 명단'에 선생님을 적어 주세요(이름, 과목, 담임 반, 감면 %, 빠지는 날). 쓰던 명단 파일이 있으면 이 파일과 함께 화면에 놓아도 돼요.",
        ),
        String::from(
            "2. '시험 시간표'는 고사 시간표에서 옮겼어요. 한 칸에 과목이 여럿이면(예: 물리학Ⅰ, 화학Ⅰ) 그 교시에 함께 보는 선택과목이에요. 그 과목 선생님은 모두 그 시간 감독에서 빠져요.",
        ),
        String::from("   시작·끝 시간을 적으면 교사별 일정 파일(.ics)에 들어가요. 비워 두면 화면의 기본 시간을 써요."),
    ];
    if seated.is_some() {
        help.extend([
            String::from(
                "3. '고사실 사용'은 고사실 배정에서 옮겼어요. 교시마다 학생이 있는 고사실, 정감독·부감독 수, 그 고사실에서 보는 과목(시험 없이 자습만 하면 '자습'), 시험 보는 학생의 반이 한 줄씩 있어요. 감독 수는 고쳐도 돼요.",
            ),
            String::from(
                "   담임 선생님은 자기 반 학생이 시험 보는 고사실을 감독하지 않아요. 화면에서 자기 과목 시험 규칙을 '그 과목 시험 보는 고사실만 피하기'로 고르면 과목 선생님은 그 과목을 보는 고사실만 피해요.",
            ),
            String::from("   복도 감독은 화면의 '복도 감독 추가'로 더할 수 있어요(맡는 학년과 인원)."),
            String::from(
                "4. 감독할 사람이 모자라면 '학부모 감독'에 학부모를 적어 주세요(이름, 자녀 반, 올 수 있는 날짜·교시, 횟수). 학부모는 부감독만 맡고, 자녀 반 학생이 시험 보는 고사실은 맡지 않아요.",
            ),
        ]);
    } else {
        help.extend([
            String::from(
                "3. '고사실'은 학생들의 반이에요. 시험이 있는 교시에는 그 학년 모든 반에 감독을 둬요(그 시간 시험이 없는 학생은 자기 반에서 자습해요).",
            ),
            String::from(
                "   정감독·부감독 수를 고치거나, 이름에 '복도'가 들어간 줄을 더해 복도 감독을 둘 수 있어요(학년 칸: 맡는 학년, 정감독 칸: 인원).",
            ),
            String::from(
                "4. 감독할 사람이 모자라면 '학부모 감독'에 학부모를 적어 주세요(이름, 자녀 반, 올 수 있는 날짜·교시, 횟수). 학부모는 부감독만 맡고, 자녀 반 고사실은 맡지 않아요. '고사실'의 부감독 칸도 채워 주세요.",
            ),
        ]);
    }
    if dates.is_none() {
        help.push(String::from("5. 날짜 칸에는 고사 시간표의 날 이름이 들어 있어요. 실제 날짜(예: 2027-07-06)로 고치면 빠지는 날과 일정 파일이 날짜에 맞춰져요."));
    }
    help.extend(notes.iter().map(|x| format!("참고: {x}")));
    for x in &help {
        row(&mut w, &[C::T(x.clone())], plain());
    }
    Ok(ProctorBook { bytes: zip(&w.finish()), grades, rooms: names, periods, uses, notes })
}

/// Sort key that puts "2-10" after "2-9" and 20110 after 20109.
fn natural(s: &str) -> Vec<(u8, u64, String)> {
    let mut out = Vec::new();
    let mut num = String::new();
    let mut txt = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            if !txt.is_empty() {
                out.push((1, 0, core::mem::take(&mut txt)));
            }
            num.push(ch);
        } else {
            if !num.is_empty() {
                out.push((0, num.parse().unwrap_or(u64::MAX), core::mem::take(&mut num)));
            }
            txt.push(ch);
        }
    }
    if !num.is_empty() {
        out.push((0, num.parse().unwrap_or(u64::MAX), num));
    }
    if !txt.is_empty() {
        out.push((1, 0, txt));
    }
    out
}
