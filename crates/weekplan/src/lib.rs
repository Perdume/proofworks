//! 고교학점제 주간 시간표: the week's lessons as a model, and an independent checker.
//!
//! - [`grid`]: days and periods, and times as people write them (`월1`, `수5~7`, `1교시`).
//! - [`problem`]: classes, teachers (when they cannot come, their limits), special rooms,
//!   hours already taken (창체) and the lessons, each with the parts taught at the same
//!   time (the sections of an elective block); read from and written to JSON.
//! - [`week`]: a timetable, checked rule by rule straight from the problem, with what is
//!   wrong in plain Korean.
//!
//! There is no solver here yet: nothing in this crate makes a timetable.
#![forbid(unsafe_code)]

pub mod grid;
pub mod problem;
pub mod week;
