//! The engines this product uses, behind one module so that swapping a
//! stand-in for the merged crate changes only this file.
//!
//! - NEIS bytes and 기재 금지 사항: [`crate::fake::neiscount`] (brief R2-07)
//!   until `neiscount` is merged;
//! - `.xlsx` cells: [`crate::fake::xlsxread`] (brief R2-01) until `xlsxread`
//!   is merged.

pub use crate::fake::neiscount::{
    Area, BYTE_RULE_SOURCE, ByteRules, Category, Count, Finding, Level, RuleSet, Trim, check, count, ruleset, rulesets, trim_to,
};
pub use crate::fake::xlsxread::{SheetState, Workbook};

/// Which engine build this is: `stand-in` until `neiscount` is merged.
pub const NEISCOUNT: &str = "stand-in";

/// Findings that apply in an area (some categories are allowed in one area,
/// such as 교내대회 in 수상경력).
pub fn check_area(text: &str, rs: &RuleSet, area: &str) -> Vec<Finding> {
    check(text, rs).into_iter().filter(|f| !rs.allowed(f.category, area)).collect()
}
