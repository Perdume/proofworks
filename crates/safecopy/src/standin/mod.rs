//! Stand-ins for two engines that are not merged yet, each with the API
//! contract of its brief, so the page works today and the swap is local:
//!
//! - [`crypto`] and [`pdfsec`]: lockkit (R6-02) `pdf::new_encryption`,
//!   `pdf::open_key`, `pdf::object_decryptor` (AES-256, revision 6 only).
//! - [`paintlog`]: pdftext (R9-01) `Options { paint_log: true }` →
//!   `PageText.paint`, as P33's `run()` records it.
//! - [`std14`]: widths of the standard 14 fonts the paint log needs.
pub mod crypto;
pub mod paintlog;
pub mod pdfsec;
pub mod std14;
