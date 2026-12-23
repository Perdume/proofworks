//! Elective blocks for high schools under the credit system (고교학점제 선택과목 블록·분반
//! 편성) as weighted MaxSAT, without dependencies: `no_std`, `forbid(unsafe_code)`, builds
//! for wasm32.
//!
//! After course registration (수강신청) every student has a list of chosen courses. The
//! school puts each course's sections into time blocks so that no student has two courses
//! in one block, every section stays within its size limits, every section has a teacher
//! who is free in that block, and no block needs more rooms than it has.
//!
//! - [`Model`]: blocks (with kinds such as "3학점" and room counts), courses (section size,
//!   number of sections, allowed blocks), teachers (courses, load, the blocks they can
//!   come to), students' choices,
//!   `apart` rules and special rooms some courses share (`rooms` rules). Read from and
//!   written to JSON.
//! - [`encode()`]: the model as a weighted partial MaxSAT instance ([`Wcnf`], DIMACS WCNF)
//!   whose cost is the number of choices left out; [`decode()`] turns solver bits into a
//!   [`Plan`] (sections with teachers and students).
//! - [`check()`]: every rule checked straight from a plan (no encoding involved), with plain
//!   Korean messages such as "물리학 A 블록 1반: 31명, 최대 28명보다 많음". Its cost equals
//!   the encoding's cost for the same plan.
//! - [`bound()`]: reasons choices must be left out, before solving, that a teacher can check
//!   by hand ("과목 4개는 둘씩 모두 함께 고른 학생이 있어 블록이 4개 필요하지만 3개뿐").
//!
//! ```
//! use blockmodel::{Model, encode, decode, check};
//!
//! let m = Model::from_json(r#"{
//!   "blocks": ["A", "B"],
//!   "courses": ["물리학", "화학", "경제"],
//!   "students": [
//!     {"id": "1", "courses": ["물리학", "화학"]},
//!     {"id": "2", "courses": ["화학", "경제"]}
//!   ]
//! }"#).unwrap();
//! let (wcnf, dec) = encode(&m).unwrap();
//! assert_eq!(wcnf.soft.len(), 4); // one soft clause per choice
//! // Any MaxSAT solver gives bits; here 화학 goes to A, 물리학 and 경제 to B.
//! let mut bits = vec![false; dec.num_vars() as usize];
//! let mut set = |v: Option<i32>| bits[v.unwrap() as usize - 1] = true;
//! set(dec.sec_var(1, 0, 0));
//! set(dec.sec_var(0, 1, 0));
//! set(dec.sec_var(2, 1, 0));
//! set(dec.take_var(0, 0, 1)); // student 1: 물리학 in B
//! set(dec.take_var(0, 1, 0)); //            화학 in A
//! set(dec.take_var(1, 0, 0)); // student 2: 화학 in A
//! set(dec.take_var(1, 1, 1)); //            경제 in B
//! assert_eq!(wcnf.cost(&bits), Some(0));
//! let plan = decode(&dec, &bits).unwrap();
//! let report = check(&m, &plan).unwrap();
//! assert!(report.feasible());
//! assert_eq!(report.cost, 0);
//! assert_eq!(plan.sections.len(), 3);
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod bound;
pub mod check;
pub mod encode;
pub mod json;
pub mod model;
pub mod plan;
pub mod wcnf;

pub use bound::{Bound, Reason, bound};
pub use check::{Report, Violation, ViolationKind, check};
pub use encode::{DecodeError, Decoder, EncodeError, decode, encode};
pub use model::{Block, Course, Model, ModelError, Rule, Student, Teacher};
pub use plan::{Plan, Section};
pub use wcnf::{Clauses, Wcnf};
