//! Recipes that turn one table into another form.
//!
//! A shop's order sheet has columns like `수령인 · 주소 · 상세주소 · 우편번호 · 휴대폰 ·
//! 상품명 · 옵션 · 수량 · 배송메모`; the courier's upload form wants `받는분 · 전화 ·
//! 주소 · 우편번호 · 품목 · 수량 · 메모` in its own order and spelling. A [`Recipe`] says,
//! for every output column, which steps make its value from a source row, and which row
//! steps run first (drop cancelled orders, one line per product, remove duplicates,
//! sort). The user writes the recipe once (in the 양식 변환기 app) and keeps it, so when
//! a market or courier changes its form the user edits the recipe; nobody has to ship a
//! new table of forms.
//!
//! ```
//! use sheetmap::{run, Recipe, Table};
//! let recipe = Recipe::from_json(r#"{"version":1,
//!   "columns":[{"name":"받는분","steps":[{"op":"col","col":"수령인"}]},
//!              {"name":"전화","steps":[{"op":"col","col":"휴대폰"},{"op":"phone","style":"hyphen"}]},
//!              {"name":"우편번호","steps":[{"op":"col","col":"우편번호"},{"op":"zip5"}]},
//!              {"name":"품목","steps":[{"op":"col","col":"상품명"}]}],
//!   "rows":[{"op":"filter","col":"상태","test":"ne","value":"취소"},
//!           {"op":"explode","col":"상품명","sep":"/"}]}"#).unwrap();
//! let table = Table::new(
//!     &["수령인", "휴대폰", "우편번호", "상품명", "상태"],
//!     &[&["홍길동", "1012345678", "6236", "사과 / 배", "결제완료"],
//!       &["김철수", "010.9876.5432", "48058", "귤", "취소"]],
//! );
//! let (out, warnings) = run(&recipe, &table).unwrap();
//! assert_eq!(out.header, ["받는분", "전화", "우편번호", "품목"]);
//! assert_eq!(out.rows, [["홍길동", "010-1234-5678", "06236", "사과"],
//!                       ["홍길동", "010-1234-5678", "06236", "배"]]);
//! assert!(warnings.is_empty());
//! assert_eq!(recipe.to_json(), Recipe::from_json(&recipe.to_json()).unwrap().to_json());
//! ```
//!
//! A value a step cannot normalize (a phone number with a digit missing, an old
//! six-digit postal code, a date that does not exist) is kept as it was and reported as a
//! [`Warning`] with its output row and column, never silently changed. [`explain`] says
//! what a recipe does in plain Korean, one line per step.
//!
//! The recipe format is JSON with a `version` (now [`VERSION`]); a version this library
//! does not know is refused ([`RecipeError::Version`]), and so is any key it does not
//! know, so a typo cannot silently change the output.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod explain;
pub mod json;
mod norm;
mod recipe;
mod run;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

pub use explain::explain;
pub use norm::{date, number, phone, zip5};
pub use recipe::{MAX_COLUMNS, validate};
pub use run::{run, sources};

/// The recipe format version this library reads and writes.
pub const VERSION: i64 = 1;

/// A source column: by header name or by 0-based position.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ColRef {
    /// The first column with this header. Spaces around it, runs of spaces inside it
    /// and decomposed Hangul (from macOS) do not matter when no header matches exactly.
    Name(String),
    /// Position from 0 (JSON: a number).
    Index(usize),
}

/// How [`phone`] writes a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneStyle {
    /// `010-1234-5678`
    Hyphen,
    /// `01012345678`
    Digits,
}

/// One step on a value. Column steps run left to right; `col`, `const` and `join`
/// produce a value, the others change the value so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The value of a source column. JSON: `{"op":"col","col":"수령인"}` or `"col":3`.
    Col(ColRef),
    /// A fixed value. JSON: `{"op":"const","value":"CJ"}`.
    Const(String),
    /// The non-empty (trimmed) values of several columns joined with `sep`.
    /// JSON: `{"op":"join","cols":["주소","상세주소"],"sep":" "}`.
    Join {
        /// Columns, in order.
        cols: Vec<ColRef>,
        /// Put between values.
        sep: String,
    },
    /// The `n`-th piece (from 0; negative counts from the end) after splitting on `sep`,
    /// trimmed; empty when there is no such piece. JSON: `{"op":"split","sep":"/","n":0}`.
    Split {
        /// Separator (not empty).
        sep: String,
        /// Which piece.
        n: i64,
    },
    /// Characters `start..start+len` (all to the end without `len`).
    /// JSON: `{"op":"substr","start":0,"len":4}`.
    Substr {
        /// First character, from 0.
        start: usize,
        /// How many characters.
        len: Option<usize>,
    },
    /// Every `find` becomes `with` (plain text, not a pattern; empty `find` does nothing).
    /// JSON: `{"op":"replace","find":"개","with":""}`.
    Replace {
        /// Text to find.
        find: String,
        /// Replacement.
        with: String,
    },
    /// Spaces around removed. JSON: `{"op":"trim"}`.
    Trim,
    /// Upper case. JSON: `{"op":"upper"}`.
    Upper,
    /// Lower case. JSON: `{"op":"lower"}`.
    Lower,
    /// A Korean phone number in one spelling ([`phone`]); a value that is not one is
    /// kept and warned. JSON: `{"op":"phone","style":"hyphen"}` (or `"digits"`).
    Phone(PhoneStyle),
    /// A five-digit postal code with a lost leading zero restored ([`zip5`]).
    /// JSON: `{"op":"zip5"}`.
    Zip5,
    /// A date read with the first `from` pattern that matches, written as `to` ([`date`]).
    /// JSON: `{"op":"date","from":["MM/DD/YYYY"],"to":"YYYY-MM-DD"}`; empty `from` reads
    /// the common forms and Excel serial numbers.
    Date {
        /// Input patterns, tried in order.
        from: Vec<String>,
        /// Output pattern.
        to: String,
    },
    /// A plain number: thousands separators, spaces and `원` removed ([`number`]).
    /// JSON: `{"op":"number"}`.
    Number,
    /// This value when the value so far is empty or blank.
    /// JSON: `{"op":"if_empty","value":"-"}`.
    IfEmpty(String),
    /// A small table of replacements (matched on the trimmed value; the first equal key
    /// wins); other values become `default`, or stay as they are without one.
    /// JSON: `{"op":"lookup","map":{"CJ대한통운":"04"},"default":"99"}`.
    Lookup {
        /// Value → replacement, in order.
        map: Vec<(String, String)>,
        /// For values not in the map.
        default: Option<String>,
    },
}

/// A condition for [`RowStep::Filter`] (on the trimmed cell).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Test {
    /// Equal to the (trimmed) value. JSON: `"eq"`.
    Eq,
    /// Not equal. JSON: `"ne"`.
    Ne,
    /// Contains the value. JSON: `"contains"`.
    Contains,
    /// Does not contain it. JSON: `"not_contains"`.
    NotContains,
    /// Empty or blank. JSON: `"empty"`.
    Empty,
    /// Not empty. JSON: `"not_empty"`.
    NotEmpty,
}

/// A step on rows. Row steps run in order on the source table, before the columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowStep {
    /// Keep the rows whose `col` passes the test.
    /// JSON: `{"op":"filter","col":"상태","test":"ne","value":"취소"}`.
    Filter {
        /// Column.
        col: ColRef,
        /// Condition.
        test: Test,
        /// Compared value (unused by `empty` / `not_empty`).
        value: String,
    },
    /// Keep the first row of each set of rows with equal (trimmed) values in `cols`.
    /// JSON: `{"op":"dedupe","cols":["주문번호","상품명"]}`.
    Dedupe {
        /// Key columns.
        cols: Vec<ColRef>,
    },
    /// One row per non-empty piece of `col` split on `sep` (several products in one cell
    /// become several lines; the other cells are copied).
    /// JSON: `{"op":"explode","col":"상품명","sep":"/"}`.
    Explode {
        /// Column.
        col: ColRef,
        /// Separator (not empty).
        sep: String,
    },
    /// Stable sort on `col`: as numbers when every non-empty value is a number
    /// ([`number`]), otherwise as text. Empty cells sort first (last with `desc`).
    /// JSON: `{"op":"sort","col":"주문일자","desc":false}`.
    Sort {
        /// Column.
        col: ColRef,
        /// Largest first.
        desc: bool,
    },
}

/// One output column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// Header in the output.
    pub name: String,
    /// Steps, left to right (none: the column stays empty).
    pub steps: Vec<Step>,
}

/// A whole recipe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    /// Format version ([`VERSION`]).
    pub version: i64,
    /// Output columns in order.
    pub columns: Vec<Column>,
    /// Row steps in order.
    pub rows: Vec<RowStep>,
}

/// A table of text: a header row and data rows. Data rows may be shorter or longer than
/// the header; a missing cell reads as empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Column names.
    pub header: Vec<String>,
    /// Data rows.
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// A table from borrowed text (handy in tests and examples).
    pub fn new(header: &[&str], rows: &[&[&str]]) -> Table {
        Table {
            header: header.iter().map(|s| String::from(*s)).collect(),
            rows: rows.iter().map(|r| r.iter().map(|s| String::from(*s)).collect()).collect(),
        }
    }
}

/// A value a step could not normalize. The value is left as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// Output data row, from 0.
    pub row: usize,
    /// Output column, from 0.
    pub col: usize,
    /// The step that could not use the value: `phone`, `zip5`, `date` or `number`.
    pub why: &'static str,
}

/// A recipe that cannot be read or run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecipeError {
    /// Not JSON, or not a recipe of this version; the text says where, in Korean.
    Format(String),
    /// A recipe version this library does not read.
    Version(i64),
    /// Source columns the recipe reads that the table lacks (names, or `#3` for the
    /// third column).
    MissingColumns(Vec<String>),
}

impl fmt::Display for RecipeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecipeError::Format(e) => write!(f, "레시피를 읽을 수 없어요: {e}"),
            RecipeError::Version(v) => {
                write!(f, "이 프로그램이 모르는 레시피 버전이에요({v}). 이 프로그램은 버전 {VERSION}을 읽어요.")
            }
            RecipeError::MissingColumns(c) => write!(f, "원본 표에 이 열이 없어요: {}", c.join(", ")),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for RecipeError {}
