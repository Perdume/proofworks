//! Draws anyone can re-run: commit before, reveal after, same result everywhere.
//! `no_std` + `alloc`, `forbid(unsafe_code)`, no dependencies, builds for wasm32.
//!
//! The format and the algorithm are in `SPEC.md` next to this crate, with example vectors,
//! so the draw can be checked in any language (`research/drawproof/drawproof_ref.py` is an
//! independent Python implementation).
//!
//! 1. Before the draw the organizer publishes an [`Announcement`]: title, kind of draw, the
//!    roster's SHA-256, the SHA-256 of a secret (the *commitment*), and which future public
//!    value (a lottery result, a closing index) will be mixed in.
//! 2. At the draw the secret and the public value are revealed. The seed is
//!    SHA-256 of the announcement's hash, the secret and the public value ([`seed`]); the
//!    [`Stream`] of the seed gives unbiased numbers (rejection sampling, [`reduce`]) for a
//!    Fisher-Yates shuffle ([`shuffle_prefix`]).
//! 3. The [`Draw::record`] holds everything; [`verify`] recomputes every hash and the
//!    result from it.
//!
//! ```
//! use drawproof::*;
//! let roster = Roster::parse("김민수\n이서연\n박지훈\n최유진\n정하은\n")?;
//! let secret = "5f0c2a7e9b4d1386e2a0c7f4b9d3e518";
//! let plan = Plan {
//!     title: "3층 회의실 경품 추첨".into(),
//!     notes: vec![],
//!     kind: Kind::Pick(2),
//!     beacon_format: BeaconFormat::Numbers,
//!     beacon: "2026-12-19 로또 6/45 제1203회 당첨번호 6개와 보너스 번호".into(),
//! };
//! let ann = Announcement::new(&plan, &roster, None, commitment(secret)?)?;
//! // publish ann.text() (and hex(&ann.sha256())) and the roster; on the day:
//! let draw = Draw::new(&ann, &roster, None, secret, Some("3, 11, 19, 27, 35, 42 + 7"))?;
//! let v = verify(&draw.record());
//! assert!(v.ok);
//! # Ok::<(), drawproof::Error>(())
//! ```
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod draw;
mod error;
pub mod json;
pub mod nfc;
mod nfc_tables;
pub mod record;
mod sha256;
pub mod text;

pub use draw::{Group, Kind, Outcome, Stream, Tier, reduce, run, shuffle_prefix};
pub use error::Error;
pub use nfc::{is_nfc, nfc};
pub use record::{
    Announcement, Check, Draw, MAX_NOTES, MAX_TIERS, Plan, Verdict, Warning, commitment, hex, parse_hex32, repair,
    seed, verify, verify_published,
};
pub use sha256::{Sha256, sha256};
pub use text::{
    BeaconFormat, MAX_ENTRIES, MAX_LINE_BYTES, MAX_SECRET_BYTES, Roster, canonical_beacon, clean, is_canonical_beacon,
    is_clean_line,
};
