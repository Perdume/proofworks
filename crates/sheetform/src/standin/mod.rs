//! Stand-ins for engines that have not merged yet, each with the API of its contract:
//!
//! - [`xlsxread`]: brief R2-01 (thread "엑셀 셀 판독 엔진 만들기")
//!
//! When an engine merges, its module here goes away and `lib.rs` imports the crate instead.
pub mod xlsxread;
