//! blockplan: 고교학점제 선택과목 블록·분반 편성, made on this computer.
//!
//! After course registration (수강신청) a school must put each elective's sections into
//! time blocks so that no student has two courses at once, sections stay within their
//! sizes, and as few choices as possible are left out (선택 조정). This bundle does that
//! from the registration spreadsheet to the printable plan:
//!
//! - [`table`] reads the file schools have (.xlsx, an old .xls of any kind, CSV in any
//!   Korean encoding, a pasted range); [`import`] finds the students and their choices in
//!   it (a column per course with marks, course names in the cells, or a row per choice);
//! - [`project`] drafts the settings (blocks, rooms, section sizes) as a `blockmodel` model
//!   with names and a title;
//! - [`solve`] runs the engine's weighted MaxSAT with `satkit` from a [`first`] plan made
//!   in a moment, then re-solves parts of the best plan (large-neighbourhood search), and
//!   proves what it can about the minimum;
//! - [`explain`] says why each left-out choice is left out and what could change, for the
//!   talk with the student;
//! - [`whatif`] tries one change of the settings at a time (one more section, one more
//!   student per section, one more classroom, a teacher's section or one more teacher) and
//!   says how many fewer choices each leaves out, with the plan, for the decision to open a
//!   section, take a bigger class or find a teacher;
//! - [`keep`] solves again after 수강 정정 keeping the most of the earlier plan: the fewest
//!   choices left out first, then the fewest students moved to another block or section,
//!   and a plan that moves far fewer by leaving out a few more when there is one;
//! - [`export`] writes the workbook (block table, rolls, timetables by student, choices to
//!   talk over, counts, the checker's verdict, and after 수강 정정 who moved);
//! - [`exam`] is the exam timetable (고사 시간표) of the same students: the period of each
//!   course's written exam, as weighted MaxSAT with its own checker and reasons, solved by
//!   linear search, simulated annealing and core-guided search, and its workbook;
//! - [`seating`] is the room and seat of each student in each exam (고사실 배정), out of
//!   their own classroom, one room for the week or a room for each period, with as few
//!   proctors as the rooms allow, its checker, a bound and its reasons, and [`seatmap`]
//!   draws its seat charts (좌석 배치도) to print and post on each room's door;
//! - [`slips`] puts each student's exam week on a slip of their own (개인별 시험 안내), with
//!   the room and seat of each period when there is a seating, to print and hand out;
//! - [`ops`] is the JSON interface the page and the CLI share, and [`wasm`] exports it to
//!   the offline web page.
#![deny(unsafe_code)]

pub mod exam;
pub mod explain;
pub mod export;
pub mod first;
pub mod import;
pub mod keep;
pub mod ops;
pub mod project;
pub mod seating;
pub mod seatmap;
pub mod slips;
pub mod solve;
pub mod table;
pub mod wasm;
pub mod whatif;

/// The particle that follows `word`: `a` after a final consonant (을, 은, 이, 과), `b` after
/// a vowel (를, 는, 가, 와), "a(b)" when the text does not tell. A closing parenthesis is
/// skipped with what it holds; digits and Roman numerals are read the Korean way.
pub fn josa(word: &str, a: &str, b: &str) -> String {
    let mut w = word.trim_end();
    while let Some(rest) = w.strip_suffix(')') {
        match rest.rfind('(') {
            Some(i) => w = rest[..i].trim_end(),
            None => break,
        }
    }
    let final_consonant = match w.chars().last() {
        Some(ch @ '\u{AC00}'..='\u{D7A3}') => Some((ch as u32 - 0xAC00) % 28 != 0),
        Some(d @ '0'..='9') => Some(matches!(d, '0' | '1' | '3' | '6' | '7' | '8')),
        Some(r @ ('\u{2160}'..='\u{216B}' | '\u{2170}'..='\u{217B}')) => {
            Some(matches!((r as u32 - 0x2160) % 16, 0 | 2 | 5 | 6 | 7 | 9 | 10))
        }
        _ => None,
    };
    match final_consonant {
        Some(true) => String::from(a),
        Some(false) => String::from(b),
        None => format!("{a}({b})"),
    }
}
