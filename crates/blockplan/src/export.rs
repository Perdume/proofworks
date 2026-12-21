//! The plan as an Excel workbook: the block table to print, every section's roll, every
//! student's timetable by block, the choices to talk over with reasons, the counts per
//! course, and the checker's verdict. Same input, same bytes.

use blockmodel::{Model, Plan, check};
use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter};

use crate::explain::{advice, explain};
use crate::project::Project;

/// Sheet names, in order.
pub const SHEETS: [&str; 6] = ["블록 편성", "반별 명단", "학생별", "조정 필요", "과목별 인원", "점검"];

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

/// The workbook. `notes` go on the last sheet (how the search ended, and so on).
pub fn xlsx(p: &Project, plan: &Plan, notes: &[String]) -> Vec<u8> {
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
pub const EXAM_SHEETS: [&str; 6] = ["고사 시간표", "과목별", "학생별", "고사실 명단", "하루 많은 날", "점검"];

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
/// exams sat in the students' own rooms), the days heavier than wanted, the check. `notes`
/// go on the last sheet.
pub fn exam_xlsx(m: &crate::exam::ExamModel, t: &crate::exam::Timetable, notes: &[String]) -> Vec<u8> {
    use crate::exam::{Slot, bound, check};
    let slots = m.slots();
    let takers = m.takers();
    let at = |e: usize| t.at.get(e).copied().flatten();
    let in_slot = |s: Slot| -> Vec<usize> { (0..m.exams.len()).filter(|&e| at(e) == Some(s)).collect() };
    let most = m.days.iter().map(|d| d.periods).max().unwrap_or(1);
    let mut w = WorkbookWriter::new();

    // 1. The timetable.
    w.start_sheet(EXAM_SHEETS[0], head(2, Vec::new(), false));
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

    // 2. Each exam, its takers by homeroom.
    w.start_sheet(EXAM_SHEETS[1], head(1, Vec::new(), true));
    row(&mut w, &[t_("과목"), t_("날짜"), t_("교시"), t_("응시 인원"), t_("반별 인원")], bold());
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
        row(&mut w, &[C::T(m.exams[e].id.clone()), day, period, n(takers[e].len()), C::T(rooms)], plain());
    }

    // 3. Every student's timetable.
    w.start_sheet(EXAM_SHEETS[2], head(1, vec![0], true));
    let mut h = vec![t_("학번"), t_("이름")];
    h.extend(slots.iter().map(|&s| C::T(m.slot_name(s))));
    h.push(t_("하루 최다"));
    row(&mut w, &h, bold());
    let mut by_student: Vec<usize> = (0..m.students.len()).collect();
    by_student.sort_by(|&a, &b| natural(&m.students[a].id).cmp(&natural(&m.students[b].id)));
    for &s in &by_student {
        let st = &m.students[s];
        let mut cells = vec![C::T(st.id.clone()), C::T(st.name.clone())];
        let mut per_day = vec![0usize; m.days.len()];
        for &slot in &slots {
            match st.exams.iter().find(|&&e| at(e) == Some(slot)) {
                Some(&e) => {
                    per_day[slot.day] += 1;
                    cells.push(C::T(m.exams[e].id.clone()));
                }
                None => cells.push(C::E),
            }
        }
        cells.push(n(per_day.iter().max().copied().unwrap_or(0)));
        row(&mut w, &cells, plain());
    }

    // 4. The roll of each period by homeroom.
    w.start_sheet(EXAM_SHEETS[3], head(1, vec![3], true));
    row(&mut w, &[t_("날짜"), t_("교시"), t_("반"), t_("학번"), t_("이름"), t_("과목")], bold());
    for &slot in &slots {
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
                    C::T(m.days[slot.day].name.clone()),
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

    // 5. Days heavier than wanted.
    let r = check(m, t);
    w.start_sheet(EXAM_SHEETS[4], head(1, vec![0], true));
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

    // 6. The check.
    w.start_sheet(EXAM_SHEETS[5], head(1, Vec::new(), false));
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
    zip(&w.finish())
}

fn t_(s: &str) -> C {
    t(s)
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
