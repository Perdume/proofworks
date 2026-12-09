//! # kanon
//!
//! Re-identification risk of a table of people, and the least
//! generalizations that bring it to **k-anonymity** (and **l-diversity**).
//! Zero dependencies, `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`,
//! builds for `wasm32-unknown-unknown`.
//!
//! The input is plain data: one [`Column`] per column with a [`Role`].
//! Quasi-identifiers (age, sex, region, dates) carry a [`Hierarchy`] that
//! says how a value is generalized level by level, from the value itself
//! (level 0) to `*`. A **node** gives a level to every quasi-identifier, in
//! column order; the nodes form a lattice.
//!
//! - [`risk`]: at a node, the classes (people with the same generalized
//!   quasi-identifiers), the people alone in theirs, the people in classes
//!   smaller than k, the classes with fewer than l distinct sensitive values.
//! - [`search`]: every **minimal passing node**: the rows of classes below k
//!   (or l) fit the suppression limit, and no less generalized node passes.
//!   Passing is monotone (more generalized nodes pass, less generalized ones
//!   fail, suppression limit or not), so most nodes are never evaluated: the
//!   heights are visited from the middle out by halves and each answer marks
//!   everything above (pass) or below (fail). A node's class table is rolled
//!   up from the smallest table already made below it, never regrouped from
//!   the rows: O(entries) per node.
//! - [`apply`]: the table generalized to a node, identifier columns left
//!   out, rows of small classes deleted or starred.
//!
//! What it does not do: say whether a table is "adequate" (적정). The
//! figures are what a review needs; the judgment is the institution's. Nor
//! does it measure linkage with other data.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod csv;
mod hier;
mod lattice;
mod map;
mod region;
mod region_table;

pub use hier::{Hierarchy, parse_age, parse_date};
pub use lattice::Data;
pub use region_table::SOURCE as REGION_SOURCE;

/// The README's Rust example runs as a doc test.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

use alloc::string::String;
use alloc::vec::Vec;

/// What a column is.
#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    /// A direct identifier (name, phone): left out of the output.
    Identifier,
    /// A quasi-identifier generalized along a hierarchy.
    Quasi(Hierarchy),
    /// A sensitive attribute (diagnosis): kept, measured for l-diversity.
    Sensitive,
    /// Kept as it is, not part of the risk.
    Other,
}

/// One column of the table: name, role, cell texts (one per row).
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// Header text.
    pub name: String,
    /// Role.
    pub role: Role,
    /// Cell texts, row by row (a shorter column reads as blank cells).
    pub values: Vec<String>,
}

/// A node: the level of each quasi-identifier, in column order.
pub type Node = Vec<u8>;

/// Risk figures of one node.
#[derive(Clone, Debug, PartialEq)]
pub struct Risk {
    /// Number of equivalence classes.
    pub classes: usize,
    /// People alone in their class.
    pub unique: usize,
    /// People in classes smaller than k.
    pub below_k_rows: usize,
    /// Classes of at least k people with fewer than l distinct sensitive
    /// values (in some sensitive column); 0 without l.
    pub below_l_classes: usize,
    /// Average class size.
    pub avg_class: f64,
    /// 1 / smallest class size (0 for an empty table).
    pub max_risk: f64,
}

/// One equivalence class.
#[derive(Clone, Debug, PartialEq)]
pub struct Class {
    /// Values of the quasi columns at the node.
    pub key: Vec<String>,
    /// People in the class.
    pub size: usize,
    /// Distinct sensitive values (fewest over the sensitive columns;
    /// `usize::MAX` without any).
    pub distinct: usize,
}

/// Values a hierarchy could not read, per quasi column.
#[derive(Clone, Debug, PartialEq)]
pub struct Unknown {
    /// Column index in `cols`.
    pub column: usize,
    /// Non-blank cells not read at level 0.
    pub count: usize,
    /// Up to 5 distinct examples.
    pub examples: Vec<String>,
}

/// What [`search`] looks for.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchOptions {
    /// Smallest class size.
    pub k: usize,
    /// Fewest distinct sensitive values per class (in every sensitive
    /// column), if asked.
    pub l: Option<usize>,
    /// Share of rows that may be suppressed (0.01 = 1%): floor(share × rows).
    pub suppress_limit: f64,
    /// Highest level allowed per quasi column (None: up to `*`).
    pub max_levels: Vec<Option<u8>>,
    /// Weight per quasi column for the weighted loss (missing: 1).
    pub weights: Vec<f64>,
}

/// A minimal passing node and its figures.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// Level per quasi column.
    pub node: Node,
    /// Rows suppressed (in classes below k, or below l when l is asked).
    pub suppressed: usize,
    /// Classes left after suppression.
    pub classes: usize,
    /// Average size of the classes left.
    pub avg_class: f64,
    /// Classes of at least k with fewer than l distinct values (suppressed
    /// when l is asked).
    pub below_l_classes: usize,
    /// Mean of level / (levels - 1) over the quasi columns.
    pub loss: f64,
    /// The same, weighted.
    pub weighted_loss: f64,
}

/// How a search went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchStats {
    /// Nodes in the lattice (within the column limits).
    pub nodes: usize,
    /// Nodes whose classes were counted; the rest followed by monotonicity.
    pub evaluated: usize,
    /// Minimal passing nodes.
    pub minimal: usize,
    /// Rows the suppression limit allows.
    pub suppress_rows: usize,
    /// Table entries read by the roll-ups (the work done).
    pub rolled: u64,
}

/// How rows of classes below k (or l) are handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suppress {
    /// The rows are left out.
    Delete,
    /// The rows stay with every quasi value `*`.
    Star,
}

/// The processed table.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Column names (identifiers left out).
    pub header: Vec<String>,
    /// Rows.
    pub rows: Vec<Vec<String>>,
    /// Input rows that were suppressed (deleted or starred), ascending.
    pub removed: Vec<usize>,
}

/// Lattices larger than this are refused (limit some columns first).
pub const MAX_NODES: usize = 1 << 22;

/// Why a call was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The lattice has more than [`MAX_NODES`] nodes.
    TooLarge {
        /// Nodes in the lattice.
        nodes: u64,
    },
    /// The node does not give one level per quasi column.
    NodeLength {
        /// Quasi columns.
        want: usize,
        /// Levels given.
        got: usize,
    },
    /// A level beyond the column's hierarchy.
    Level {
        /// Column index in `cols`.
        column: usize,
        /// Position in the node.
        index: usize,
        /// Level given.
        level: u8,
        /// Levels of the hierarchy.
        levels: usize,
    },
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::TooLarge { nodes } => write!(
                f,
                "조합이 {nodes}개로 너무 많아요 ({MAX_NODES}개까지): 열마다 최대 단계를 정해 주세요"
            ),
            Error::NodeLength { want, got } => {
                write!(f, "단계가 {got}개인데 준식별자는 {want}개예요")
            }
            Error::Level {
                index,
                level,
                levels,
                ..
            } => write!(
                f,
                "{}번째 준식별자의 단계 {level}은 없어요 (0..{})",
                index + 1,
                levels - 1
            ),
        }
    }
}

/// The current 시군구 units of the region table: (code, 시도 official name,
/// unit name). An 일반구 is not a unit: it is read as its 시.
pub fn sigungu() -> impl Iterator<Item = (u32, &'static str, &'static str)> {
    region_table::UNITS.iter().map(|&(code, name)| {
        let sido = region_table::SIDO
            .iter()
            .find(|s| s.0 as u32 == code / 1000)
            .map_or("", |s| s.1);
        (code, sido, name)
    })
}

/// The node with every level brought into range (missing levels are 0).
fn fit(d: &Data, node: &[u8]) -> Node {
    d.levels()
        .iter()
        .enumerate()
        .map(|(i, &l)| node.get(i).copied().unwrap_or(0).min((l - 1) as u8))
        .collect()
}

/// Risk of the table generalized to `node` (levels out of range are
/// brought into range).
pub fn risk(cols: &[Column], node: &[u8], k: usize, l: Option<usize>) -> Risk {
    let mut d = Data::new(cols);
    let n = fit(&d, node);
    d.risk(&n, k, l).expect("node fitted")
}

/// The classes of the node, in order of first row.
pub fn classes(cols: &[Column], node: &[u8]) -> Vec<Class> {
    let mut d = Data::new(cols);
    let n = fit(&d, node);
    d.classes(&n).expect("node fitted")
}

/// Unread values of each quasi column (columns with none are left out).
pub fn unknown(cols: &[Column]) -> Vec<Unknown> {
    Data::new(cols).unknown(cols)
}

/// Every minimal node (no less generalized node passes) whose suppressed
/// rows fit the limit, sorted by weighted loss, then suppressed rows, then
/// node. Empty when none passes, or when the lattice is too large (see
/// [`try_search`]).
pub fn search(cols: &[Column], o: &SearchOptions) -> Vec<Candidate> {
    try_search(cols, o).map(|r| r.0).unwrap_or_default()
}

/// [`search`] with its figures, or why it was refused.
pub fn try_search(
    cols: &[Column],
    o: &SearchOptions,
) -> Result<(Vec<Candidate>, SearchStats), Error> {
    Data::new(cols).search(o)
}

/// Generalizes every quasi column to `node`, leaves identifier columns out,
/// and suppresses the rows of classes below k (or l).
pub fn apply(cols: &[Column], node: &[u8], k: usize, l: Option<usize>, mode: Suppress) -> Table {
    let mut d = Data::new(cols);
    let n = fit(&d, node);
    d.apply(cols, &n, k, l, mode).expect("node fitted")
}
