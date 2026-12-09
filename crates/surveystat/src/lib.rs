//! # surveystat
//!
//! Survey answers into tables, with **zero dependencies**, `#![no_std]` +
//! `alloc`, `#![forbid(unsafe_code)]`, and a WebAssembly build. It is the
//! engine of the Anollim survey report page (`surveyreport`).
//!
//! A [`Table`] of strings goes in (the header row and one row per
//! respondent, as Google Forms and Naver Form export them; reading `.csv`
//! in other encodings or `.xlsx` is the bundle's job). Plain tables come
//! out:
//!
//! - [`infer`]: the kind of each column ([`Kind`]: answer time, one choice,
//!   checkboxes, word scale, number scale, grid row, number, free text,
//!   date) with a [`Confidence`] and a reason in Korean, so a page can show
//!   "이 문항은 체크박스로 봤어요 (이유)" and let the user change it;
//! - [`learn_choices`] and [`split_check`]: checkbox answers split by
//!   options learned from the answers. Google joins the chosen options with
//!   `", "`, so an option with a comma (`기타(학원, 과외 등)`, `상담, 진로
//!   지도`) breaks a plain split: in the P30 probe 46.0 % of 6,603 checkbox
//!   answers came out wrong that way, and none with learned options. A list
//!   pasted from the form editor wins; pieces outside it are Google's typed
//!   `기타` answers, counted apart;
//! - [`questions`]: columns as questions with options in order and scores
//!   ([`ColumnOptions`] forces a kind, an option list, a scale, a direction);
//! - [`frequency`], [`stats`], [`crosstab`], [`grid_tables`], [`texts`]:
//!   counts and shares (over the respondents who answered; empty answers
//!   counted apart; checkboxes by respondents and by mentions), mean,
//!   standard deviation (n - 1), median, cross tables by a group question,
//!   grid questions as one table, free answers without the "없음" kind;
//! - [`round_half_up`], [`pct`]: the report's fixed rounding (0.5 goes up,
//!   never to the even side). Means are exact: the answers are summed as
//!   decimals, so the rounded figure is that of the true mean.
//!
//! [`report_json_fields`] and [`report_text`] write the whole survey, as the
//! `surveystat` command line tool prints it.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod choices;
mod count;
pub mod json;
mod kind;
mod math;
mod num;
mod question;
mod report;
mod table;

pub use choices::{learn_choices, natural_cmp, split_check};
pub use count::{Cross, Freq, GridTable, Stats, crosstab, describe, frequency, grid_tables, group_rows, stats, texts};
pub use kind::{
    Confidence, Guess, Kind, NOTHING, SCALES, When, grid_parts, infer, is_nothing, number, parse_when, scale_of,
};
pub use num::{pct, round_half_up, score_text};
pub use question::{ColumnOptions, Question, questions};
pub use report::{
    Finding, apply_settings, bar_list, column_ref, cross_targets, findings, report_json_fields, report_text,
};
pub use table::{CsvError, Table, parse_csv};
