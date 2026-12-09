//! ooxmlscan: find what an Office file carries where nobody looks.
//!
//! An `.xlsx` that shows one harmless sheet can carry a hidden sheet of student
//! records, a pivot cache holding the whole source table, comments with their
//! authors' names, a photo with the GPS position it was taken at, and the
//! author's name in its properties. This crate reads the parts of an Office Open
//! XML package and reports every such place ([`Place`]) with what is in it, as
//! text items a personal-data detector can run over; [`clean`] writes a copy
//! without them, and [`clean::mask`] rewrites chosen text items in place.
//!
//! * [`xml`]: a strict, bounded, span-preserving XML 1.0 + Namespaces tokenizer.
//! * [`package`]: part map, content types and relationships (the zip container is
//!   read elsewhere and handed over as parts).
//! * [`scan`]: run every check and return a [`Report`].
//!
//! No dependencies, `no_std` + `alloc`, `forbid(unsafe_code)`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod clean;
mod common;
pub mod json;
pub mod media;
pub mod package;
pub mod report;
mod sink;
pub mod style;
pub mod xlsx;
pub mod xml;

pub use package::{Package, Rel};
pub use report::{Action, DocKind, Finding, Group, Handle, Place, Report, SheetInfo, TextItem, Where};
pub use sink::ScanLimits;

/// What kind of document a package holds, from its main part.
pub fn doc_kind(pkg: &Package) -> (DocKind, Option<alloc::string::String>) {
    let main = pkg.main_part();
    let ct = main.as_deref().and_then(|m| pkg.content_type(m)).unwrap_or_default();
    let name = main.as_deref().unwrap_or("").to_ascii_lowercase();
    let kind = if ct.contains("spreadsheetml") || ct.contains("ms-excel") || name.ends_with("workbook.xml") {
        DocKind::Spreadsheet
    } else if ct.contains("wordprocessingml") || ct.contains("ms-word") || name.ends_with("document.xml") {
        DocKind::Word
    } else if ct.contains("presentationml") || ct.contains("ms-powerpoint") || name.ends_with("presentation.xml") {
        DocKind::Presentation
    } else if main.is_none() && pkg.contains("xl/workbook.xml") {
        return (DocKind::Spreadsheet, Some("xl/workbook.xml".into()));
    } else {
        DocKind::Unknown
    };
    (kind, main)
}

/// Scan a package with default limits.
pub fn scan(pkg: &Package) -> Report {
    scan_with(pkg, ScanLimits::default())
}

/// Scan a package.
pub fn scan_with(pkg: &Package, limits: ScanLimits) -> Report {
    let (kind, main) = doc_kind(pkg);
    let mut sink = sink::Sink::new(kind, limits);
    if let Some(main) = main.as_deref() {
        if kind == DocKind::Spreadsheet {
            xlsx::scan(pkg, &mut sink, main);
        }
    }
    if kind == DocKind::Unknown {
        sink.note("엑셀·워드·파워포인트 문서가 아니거나 본문을 찾지 못했습니다.".into());
    }
    common::scan_common(pkg, &mut sink);
    sink.finish()
}
