//! Stand-in for an engine that is not merged yet, with the API contract of
//! its brief, so the page works today and the swap is local:
//!
//! - [`paintlog`]: pdftext (R9-01) `Options { paint_log: true }` →
//!   `PageText.paint`, as P33's `run()` records it.
//! - [`std14`]: widths of the standard 14 fonts the paint log needs.
pub mod paintlog;
pub mod std14;
