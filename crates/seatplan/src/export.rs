//! Files to take away: the seating chart or the groups as an Excel workbook, and a record
//! file that brings this arrangement (and the class, room and rules) back next time.
#![allow(clippy::needless_range_loop)] // index loops over parallel tables read clearer here

use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter};

use crate::check::{Arrangement, partners};
use crate::json::{self, Json, push_str};
use crate::problem::{Mode, Problem};

/// Where the teacher's desk is drawn: `top` (the room seen by the students) or `bottom`
/// (seen from the teacher's desk: the room turned half a turn).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desk {
    /// 교탁 at the top.
    Top,
    /// 교탁 at the bottom.
    Bottom,
}

fn label(p: &Problem, i: usize) -> String {
    let s = &p.students[i];
    if s.number.is_empty() { s.name.clone() } else { format!("{} {}", s.number, s.name) }
}

fn zip(pkg: &ooxml::Package) -> Vec<u8> {
    let mut z = zipkit::write::Writer::new();
    let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(6), ..Default::default() };
    for part in &pkg.parts {
        z.add_file(part.name.as_bytes(), &part.data, &fo).expect("workbook parts have short names");
    }
    z.finish(b"")
}

/// The seat of each student in words: `2줄 3번째 칸`.
pub fn seat_words(seat: (usize, usize)) -> String {
    format!("{}줄 {}번째 칸", seat.0 + 1, seat.1 + 1)
}

/// The arrangement as an `.xlsx`: a chart sheet (the room, or one column per group) and a
/// list sheet.
pub fn xlsx(p: &Problem, arr: &Arrangement, desk: Desk, title: &str) -> Vec<u8> {
    let bold = Look { bold: true, ..Look::default() };
    let shade = Look { fill: Fill::Changed, bold: true, ..Look::default() };
    let plain = Look { text: true, ..Look::default() };
    let mut w = WorkbookWriter::new();
    let n = p.students.len();
    match p.mode {
        Mode::Seats => {
            w.start_sheet("자리표", SheetOptions::default());
            let pair = p.layout.pair.max(1);
            // grid columns: seats, with an empty column between desks
            let blocks = p.layout.cols.div_ceil(pair);
            let width = p.layout.cols + blocks.saturating_sub(1);
            let gcol = |c: usize| c + c / pair;
            let mut who = vec![vec![None; p.layout.cols]; p.layout.rows];
            for (i, &(r, c)) in arr.seats.iter().enumerate() {
                if r < p.layout.rows && c < p.layout.cols {
                    who[r][c] = Some(i);
                }
            }
            let title_row = [(Value::Text(title), bold)];
            w.push_row_styled(&title_row);
            w.push_row(&[]);
            let desk_row = |w: &mut WorkbookWriter| {
                let mut cells = vec![(Value::Empty, Look::default()); width.max(1)];
                cells[(width.max(1) - 1) / 2] = (Value::Text("교탁"), shade);
                w.push_row_styled(&cells);
                w.push_row(&[]);
            };
            if desk == Desk::Top {
                desk_row(&mut w);
            }
            let rows: Vec<usize> = if desk == Desk::Top { (0..p.layout.rows).collect() } else { (0..p.layout.rows).rev().collect() };
            let names: Vec<String> = (0..n).map(|i| label(p, i)).collect();
            for r in rows {
                let mut cells = vec![(Value::Empty, Look::default()); width];
                for c in 0..p.layout.cols {
                    let g = if desk == Desk::Top { gcol(c) } else { width - 1 - gcol(c) };
                    if let Some(i) = who[r][c] {
                        cells[g] = (Value::Text(&names[i]), plain);
                    } else if !p.layout.is_seat(r, c) {
                        cells[g] = (Value::Empty, Look::default());
                    } else {
                        cells[g] = (Value::Text("(빈자리)"), Look::default());
                    }
                }
                w.push_row_styled(&cells);
            }
            if desk == Desk::Bottom {
                w.push_row(&[]);
                desk_row(&mut w);
            }
        }
        Mode::Groups => {
            w.start_sheet("모둠", SheetOptions::default());
            w.push_row_styled(&[(Value::Text(title), bold)]);
            w.push_row(&[]);
            let g = p.group_sizes.len();
            let heads: Vec<String> = (0..g).map(|k| format!("{}모둠", k + 1)).collect();
            w.push_row_styled(&heads.iter().map(|h| (Value::Text(h), shade)).collect::<Vec<_>>());
            let members: Vec<Vec<String>> = (0..g).map(|k| (0..n).filter(|&i| arr.groups.get(i) == Some(&k)).map(|i| label(p, i)).collect()).collect();
            let tallest = members.iter().map(Vec::len).max().unwrap_or(0);
            for r in 0..tallest {
                let cells: Vec<(Value, Look)> =
                    (0..g).map(|k| members[k].get(r).map_or((Value::Empty, Look::default()), |s| (Value::Text(s), plain))).collect();
                w.push_row_styled(&cells);
            }
        }
    }
    // the list
    w.start_sheet("명단", SheetOptions { header_rows: 1, text_columns: vec![0, 1, 2, 3, 4], autofilter: true });
    let last = if p.mode == Mode::Seats { "자리" } else { "모둠" };
    w.push_row(&[Value::Text("번호"), Value::Text("이름"), Value::Text("성별"), Value::Text("수준"), Value::Text(last)]);
    let places: Vec<String> = (0..n)
        .map(|i| match p.mode {
            Mode::Seats => arr.seats.get(i).map_or(String::new(), |&s| seat_words(s)),
            Mode::Groups => arr.groups.get(i).map_or(String::new(), |g| format!("{}모둠", g + 1)),
        })
        .collect();
    for (i, s) in p.students.iter().enumerate() {
        w.push_row(&[Value::Text(&s.number), Value::Text(&s.name), Value::Text(&s.gender), Value::Text(&s.level), Value::Text(&places[i])]);
    }
    zip(&w.finish())
}

/// Pairs that are together in `arr`: desk partners (side neighbours with single desks), or
/// group mates.
pub fn together_pairs(p: &Problem, arr: &Arrangement) -> Vec<(usize, usize)> {
    let n = p.students.len();
    let mut v = Vec::new();
    for a in 0..n {
        for b in a + 1..n {
            let t = match p.mode {
                Mode::Seats => arr.seats.len() == n && partners(p.layout.pair, arr.seats[a], arr.seats[b]),
                Mode::Groups => arr.groups.len() == n && arr.groups[a] == arr.groups[b],
            };
            if t {
                v.push((a, b));
            }
        }
    }
    v
}

fn person(out: &mut String, p: &Problem, i: usize) {
    out.push_str("{\"name\":");
    push_str(out, &p.students[i].name);
    if !p.students[i].number.is_empty() {
        out.push_str(",\"number\":");
        push_str(out, &p.students[i].number);
    }
    out.push('}');
}

/// The record file: the problem as given (without its own previous records), this
/// arrangement, and the pairs that were together, for "not the same partners next time".
pub fn record(problem_json: &Json, p: &Problem, arr: &Arrangement, title: &str, saved: &str) -> Vec<u8> {
    let mut o = String::from("{\n\"seatplan_record\": 1,\n\"title\": ");
    push_str(&mut o, title);
    o.push_str(",\n\"saved\": ");
    push_str(&mut o, saved);
    o.push_str(",\n\"mode\": ");
    push_str(&mut o, p.mode.name());
    o.push_str(",\n\"problem\": ");
    let mut stripped = problem_json.clone();
    if let Json::Obj(v) = &mut stripped {
        v.retain(|(k, _)| k != "previous" && k != "effort");
    }
    json::write(&mut o, &stripped);
    o.push_str(",\n\"result\": ");
    match p.mode {
        Mode::Seats => {
            o.push_str("{\"seats\":[");
            for (i, s) in arr.seats.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                o.push_str(&format!("[{},{}]", s.0, s.1));
            }
            o.push_str("]}");
        }
        Mode::Groups => {
            o.push_str("{\"groups\":[");
            for (i, g) in arr.groups.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                o.push_str(&g.to_string());
            }
            o.push_str("]}");
        }
    }
    o.push_str(",\n\"pairs\": [");
    for (k, (a, b)) in together_pairs(p, arr).into_iter().enumerate() {
        o.push_str(if k > 0 { ",\n  [" } else { "\n  [" });
        person(&mut o, p, a);
        o.push(',');
        person(&mut o, p, b);
        o.push(']');
    }
    o.push_str("\n]\n}\n");
    o.into_bytes()
}

/// A record file read back.
pub struct Loaded {
    /// Its title.
    pub title: String,
    /// When it was saved.
    pub saved: String,
    /// `seats` or `groups`.
    pub mode: String,
    /// The problem as it was given.
    pub problem: Json,
    /// The arrangement (`{"seats": ...}` or `{"groups": ...}`).
    pub result: Json,
    /// The pairs that were together (each `[{name, number}, {name, number}]`).
    pub pairs: Json,
}

/// Read a record file.
pub fn load(bytes: &[u8]) -> Result<Loaded, String> {
    let text = crate::roster::decode(bytes);
    let j = json::parse(&text).map_err(|_| "자리 배치 기록 파일이 아니에요".to_string())?;
    if j.get("seatplan_record").and_then(Json::as_f64) != Some(1.0) {
        return Err("자리 배치 기록 파일이 아니에요".into());
    }
    let problem = j.get("problem").cloned().unwrap_or(Json::Null);
    let result = j.get("result").cloned().unwrap_or(Json::Null);
    let mode = j.get("mode").and_then(Json::as_str).unwrap_or("").to_string();
    let pairs = match j.get("pairs") {
        Some(Json::Arr(v)) => Json::Arr(v.clone()),
        _ => Json::Arr(Vec::new()),
    };
    Ok(Loaded {
        title: j.get("title").and_then(Json::as_str).unwrap_or("").into(),
        saved: j.get("saved").and_then(Json::as_str).unwrap_or("").into(),
        mode,
        problem,
        result,
        pairs,
    })
}
