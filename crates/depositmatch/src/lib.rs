//! # depositmatch
//!
//! 입금 대조: a bank statement (통장 거래내역) and a roster (명단: who should pay, how much) go
//! in; every deposit is paired with the person or people it pays for, **with reasons**, or
//! left as 확인 필요 (a person has to choose: the candidates and maybe a suggestion) or 모르는
//! 입금. A wrong pair marked 확실 is the most harmful output, so the engine says 확실 only when
//! one person is clearly named (or the user decided).
//!
//! - [`read::open`]: the statement or roster file: `.xlsx`, old `.xls` from banks (Excel
//!   97-2003, HTML tables in `euc-kr`, Excel 2003 XML), CSV/TSV in UTF-8, CP949 or UTF-16.
//! - [`table::statement`], [`table::roster`]: the header row and the columns found from
//!   their words (title rows above and total rows below are normal), deposits and people.
//! - [`matching::run`]: the pairing (see `README.md` for the rules).
//! - [`report`]: the result as JSON (CLI `--json`, the web page) and as `.xlsx` workbooks.
//!
//! Engines: `xlsxread`, `xlslegacy`, `zipkit`, `hanenc`, `csvguard`, `ooxml`.
#![deny(unsafe_code)]

pub mod json;
pub mod matching;
pub mod norm;
pub mod read;
pub mod report;
pub mod table;
#[cfg(target_arch = "wasm32")]
pub mod wasm;

use std::fmt;

/// Why a file or an option could not be used: a code (`empty`, `too_big`, `encrypted`,
/// `zip`, `not_table`, `sheet`, `no_rows`, `no_columns`, `input`) and Korean words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Error {
    /// Short code.
    pub code: &'static str,
    /// What happened, for the person using it.
    pub message: String,
    /// For `no_columns` and `no_rows`: the sheets, the sheet read and its first rows, so the
    /// header row and columns can be chosen by hand.
    pub at: Option<Box<(Vec<String>, usize, Vec<Vec<String>>)>>,
}

impl Error {
    /// An error without a sheet.
    pub fn new(code: &'static str, message: &str) -> Error {
        Error { code, message: String::from(message), at: None }
    }

    /// The same error with the sheet it happened on.
    pub fn with_sheet(mut self, book: &read::Book, sheet: usize, rows: Vec<Vec<String>>) -> Error {
        self.at = Some(Box::new((book.sheets.iter().map(|s| s.name.clone()).collect(), sheet, rows)));
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

/// A choice made by the user about one deposit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    /// The deposit's statement row (1-based).
    pub row: usize,
    /// Roster rows (1-based) it pays for; empty = unrelated.
    pub to: Vec<usize>,
}

/// Everything that can be chosen (the page's `opts`, the CLI's `--opts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Statement sheet, header row and columns.
    pub statement: table::StatementOpts,
    /// Roster sheet, header row and columns.
    pub roster: table::RosterOpts,
    /// The due of everyone whose amount cell is empty.
    pub amount: Option<i64>,
    /// Decisions.
    pub decide: Vec<Decision>,
    /// Look for weak candidates (given name only, cut names, similar names).
    pub fuzzy: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            statement: table::StatementOpts::default(),
            roster: table::RosterOpts::default(),
            amount: None,
            decide: Vec::new(),
            fuzzy: true,
        }
    }
}

impl Options {
    /// Read an options object (unknown keys are ignored, missing keys mean "find it").
    pub fn from_json(s: &str) -> Result<Options, Error> {
        if s.trim().is_empty() {
            return Ok(Options::default());
        }
        let v = json::parse(s).map_err(|e| Error::new("input", &format!("선택 JSON을 읽을 수 없어요 ({e}).")))?;
        Ok(table::options(&v))
    }
}

/// Read a statement file.
pub fn statement(bytes: &[u8], o: &Options) -> Result<table::Statement, Error> {
    let book = read::open(bytes)?;
    table::statement(&book, &o.statement)
}

/// Read a roster file (or pasted text as TSV).
pub fn roster(bytes: &[u8], o: &Options) -> Result<table::Roster, Error> {
    let book = read::open(bytes)?;
    table::roster(&book, &o.roster, o.amount)
}

/// Read both files and pair the deposits.
pub fn run(statement_bytes: &[u8], roster_bytes: &[u8], o: &Options) -> Result<Run, Error> {
    let st = statement(statement_bytes, o)?;
    let ro = roster(roster_bytes, o)?;
    if st.deposits.is_empty() {
        let mut msg = String::from("거래내역에 입금이 없어요. 입금액 열을 확인해 주세요.");
        if !st.unread.is_empty() {
            let rows: Vec<String> = st.unread.iter().take(5).map(|u| format!("{}행", u.row)).collect();
            let more = if st.unread.len() > 5 { " 들" } else { "" };
            msg = format!(
                "거래내역의 입금 {}줄에서 금액이나 날짜를 읽지 못했어요({}{more}). 입금액 열과 날짜 열을 확인해 주세요.",
                st.unread.len(),
                rows.join(", ")
            );
        }
        return Err(Error::new("no_rows", &msg));
    }
    let m = matching::run(&st, &ro, &o.decide, o.fuzzy)?;
    Ok(Run { statement: st, roster: ro, matched: m })
}

/// A finished run: both tables and the pairing.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// The statement.
    pub statement: table::Statement,
    /// The roster.
    pub roster: table::Roster,
    /// The pairing.
    pub matched: matching::Matched,
}

impl Run {
    /// Whether everybody paid exactly, no deposit waits for a choice, and every deposit and
    /// every due was read.
    pub fn all_clear(&self) -> bool {
        let s = &self.matched.summary;
        s.short == 0
            && s.over == 0
            && s.unpaid == 0
            && s.check == 0
            && self.statement.unread.is_empty()
            && self.roster.people.iter().all(|p| p.due_text.is_none())
    }
}

/// Split the page's input buffer: `[u32 LE: statement length][statement][roster]`.
pub fn unpack(b: &[u8]) -> Result<(&[u8], &[u8]), Error> {
    if b.len() < 4 {
        return Ok((&[], &[]));
    }
    let n = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
    if 4 + n > b.len() {
        return Err(Error::new("input", "입력 묶음의 길이가 맞지 않아요."));
    }
    Ok((&b[4..4 + n], &b[4 + n..]))
}

/// The page's input buffer from the two files.
pub fn pack(statement: &[u8], roster: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(4 + statement.len() + roster.len());
    v.extend_from_slice(&(statement.len() as u32).to_le_bytes());
    v.extend_from_slice(statement);
    v.extend_from_slice(roster);
    v
}
