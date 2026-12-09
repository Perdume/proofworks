//! Shift rosters as weighted MaxSAT, without dependencies: `no_std`, `forbid(unsafe_code)`,
//! builds for wasm32.
//!
//! - [`Model`]: shifts, people and rules (needed people per shift and grade, forbidden
//!   sequences such as N→D, longest runs, rest after a night block, day counts per person,
//!   requested days off or shifts, the previous month's last days, fairness), each hard or
//!   soft with a weight. Read from and written to JSON.
//! - [`encode`]: the model as a weighted partial MaxSAT instance ([`Wcnf`], DIMACS WCNF) and a
//!   [`Decoder`]; [`decode`] turns solver bits back into a [`Roster`].
//! - [`check`] / [`explain`]: every rule checked straight from a roster (no encoding
//!   involved), with plain Korean messages such as "5일 D: 1명 부족 (필요 5명, 배정 4명)".
//!   The cost it reports equals the cost of the encoding for the same roster.
//! - [`capacity`]: a counting bound before solving ("필요한 근무 620칸, 할 수 있는 근무 최대
//!   575칸: 최소 45칸 부족") that SAT solvers are slow to discover on their own.
//!
//! ```
//! use rostermodel::{Model, encode, decode, check};
//!
//! let m = Model::from_json(r#"{
//!   "days": 3,
//!   "shifts": ["D", "N", {"id": "O", "work": false}],
//!   "people": ["가", "나"],
//!   "rules": [
//!     {"type": "cover", "shift": "D", "min": 1},
//!     {"type": "forbid", "pattern": ["N", "D"]},
//!     {"type": "request", "who": "가", "day": 2, "shift": "O", "weight": 5}
//!   ]
//! }"#).unwrap();
//! let (wcnf, dec) = encode(&m).unwrap();
//! assert!(wcnf.to_dimacs().contains("\nh "));
//! // Any MaxSAT solver gives bits; here "가" works D every day and "나" is off.
//! let mut bits = vec![false; wcnf.num_vars as usize];
//! for d in 0..3 {
//!     bits[dec.var(0, d, 0) as usize - 1] = true;
//!     bits[dec.var(1, d, 2) as usize - 1] = true;
//! }
//! let roster = decode(&dec, &bits).unwrap();
//! let report = check(&m, &roster).unwrap();
//! assert!(report.feasible());
//! assert_eq!(report.cost, 5); // the request for a day off on day 2 is not met
//! assert_eq!(report.violations[0].message, "가: 2일 O 요청이 지켜지지 않음 (배정 D)");
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod capacity;
pub mod check;
pub mod encode;
pub mod json;
pub mod model;
pub mod roster;
pub mod wcnf;

pub use capacity::{Capacity, DayNeed, capacity};
pub use check::{Report, Violation, ViolationKind, check, explain, score};
pub use encode::{DecodeError, Decoder, decode, encode, roster_bits};
pub use model::{Days, Kind, Mask, Model, ModelError, Person, Rule, Shift};
pub use roster::{Roster, Tally, tally};
pub use wcnf::{Clauses, Wcnf};

#[cfg(feature = "std")]
impl std::error::Error for DecodeError {}
