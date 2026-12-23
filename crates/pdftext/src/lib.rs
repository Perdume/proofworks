//! # pdftext
//!
//! Text out of PDF pages: every glyph with its Unicode, position, size and
//! direction, the ruling lines, lines and words, and tables rebuilt as cells.
//! It reads content streams; it never draws. Zero dependencies, `no_std` +
//! `alloc`, `#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`.
//!
//! PDF object plumbing (cross-reference tables, object streams, filters,
//! encryption) is not here: a caller (a bundle reading the file with
//! `pdfpages`, or `research/pdftext/dump.py` with pypdf) hands each page over
//! as plain data, a [`PageInput`]: the decoded content stream and the
//! resources it names (fonts, form XObjects, image sizes, ExtGStates).
//!
//! ```
//! use pdftext::{page, plain, FontInput, FontKind, Encoding, Options, PageInput, Resources};
//! let mut res = Resources::default();
//! res.fonts.push((b"F1".to_vec(), FontInput {
//!     subtype: FontKind::Type1, base_font: b"Helvetica".to_vec(),
//!     encoding: Encoding::Named(b"WinAnsiEncoding".to_vec()), ..FontInput::default() }));
//! let p = PageInput { media_box: [0.0, 0.0, 595.0, 842.0], rotate: 0,
//!     content: b"BT /F1 12 Tf 72 700 Td (Hello) Tj ET".to_vec(), resources: res };
//! let t = page(&p, &Options::default());
//! assert_eq!(plain(&[t]), "Hello\n\x0c");
//! ```
//!
//! Main entry points: [`page`] (glyphs, segments, counts, optional paint
//! log), [`lines`], [`columns`], [`plain`], [`tables`], and [`dump`] for the
//! plain-text page format the CLI and the tests read.
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

pub mod cmap;
mod columns;
pub mod dump;
mod font;
mod interp;
mod layout;
pub mod lex;
mod math;
pub mod obj;
mod table;
#[allow(missing_docs, clippy::all)]
#[rustfmt::skip]
mod tables;

use alloc::string::String;
use alloc::vec::Vec;

pub use columns::columns;
pub use layout::{lines, plain};
pub use table::tables;

/// A font's `/Subtype`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FontKind {
    /// Composite font (CID-keyed): codes through a CMap.
    Type0,
    /// TrueType simple font.
    TrueType,
    /// Type 1 simple font (also the standard 14).
    #[default]
    Type1,
    /// Type 3 (glyphs drawn by content procedures; `/FontMatrix` matters).
    Type3,
    /// Multiple master Type 1.
    MMType1,
    /// Anything else (read as a simple font).
    Other,
}

/// A font's `/Encoding`.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Encoding {
    /// None given: the font's built-in encoding.
    #[default]
    None,
    /// A named base encoding of a simple font (`WinAnsiEncoding`, ...).
    Named(Vec<u8>),
    /// An encoding dictionary of a simple font.
    Differences {
        /// `/BaseEncoding`, if any.
        base: Option<Vec<u8>>,
        /// `/Differences` as (code, glyph name) pairs.
        diffs: Vec<(u32, Vec<u8>)>,
    },
    /// A predefined CMap of a Type0 font (`Identity-H`, `UniKS-UCS2-H`, ...).
    CMapName(Vec<u8>),
    /// An embedded CMap stream of a Type0 font, decoded.
    EmbeddedCMap(Vec<u8>),
}

/// One item of a CID font's `/W` array, as written.
#[derive(Clone, Debug, PartialEq)]
pub enum WItem {
    /// A number (a first CID, a last CID, or a width).
    Num(f64),
    /// An array of widths for consecutive CIDs.
    List(Vec<f64>),
}

/// A font, as the page names it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct FontInput {
    /// `/Subtype`.
    pub subtype: FontKind,
    /// `/BaseFont` (subset tag included).
    pub base_font: Vec<u8>,
    /// `/Encoding`.
    pub encoding: Encoding,
    /// `/ToUnicode` stream, decoded.
    pub to_unicode: Option<Vec<u8>>,
    /// `/FirstChar` (simple fonts).
    pub first_char: u32,
    /// `/Widths` (simple fonts).
    pub widths: Vec<f64>,
    /// `/MissingWidth` of the font descriptor (simple fonts).
    pub missing_width: Option<f64>,
    /// `/W` of the descendant font (Type0), as written.
    pub cid_widths: Vec<WItem>,
    /// `/DW` of the descendant font (Type0; 1000 when absent).
    pub dw: Option<f64>,
    /// `/FontMatrix` (Type3).
    pub font_matrix: Option<[f64; 6]>,
    /// `/CIDSystemInfo` (registry, ordering, supplement) of the descendant font.
    pub cid_system_info: Option<(Vec<u8>, Vec<u8>, i32)>,
    /// Font descriptor flag 3 (symbolic).
    pub symbolic: bool,
}

/// An image XObject: only its size matters here.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ImageInput {
    /// `/Width` in pixels.
    pub width: u32,
    /// `/Height` in pixels.
    pub height: u32,
}

/// The parts of an ExtGState the paint log reads.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct GState {
    /// `/ca` (fill opacity).
    pub ca: Option<f64>,
    /// `/BM` (first name when an array).
    pub blend: Option<Vec<u8>>,
    /// `/SMask` present and not `/None`.
    pub smask: bool,
}

/// What a content stream can name.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Resources {
    /// `/Font`.
    pub fonts: Vec<(Vec<u8>, FontInput)>,
    /// `/XObject` entries that are forms.
    pub forms: Vec<(Vec<u8>, FormInput)>,
    /// `/XObject` entries that are images.
    pub images: Vec<(Vec<u8>, ImageInput)>,
    /// `/ExtGState`.
    pub gstates: Vec<(Vec<u8>, GState)>,
}

/// A form XObject.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct FormInput {
    /// `/Matrix` (identity when absent).
    pub matrix: [f64; 6],
    /// `/BBox` (clips what the form paints).
    pub bbox: Option<[f64; 4]>,
    /// The form's stream, decoded.
    pub content: Vec<u8>,
    /// `/Resources`; `None` means the resources of whoever draws the form.
    pub resources: Option<Resources>,
}

/// One page, as the engine reads it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PageInput {
    /// `/MediaBox` (inherited value filled in).
    pub media_box: [f64; 4],
    /// `/Rotate` (degrees clockwise; inherited value filled in).
    pub rotate: i32,
    /// The page's content streams, decoded and joined.
    pub content: Vec<u8>,
    /// `/Resources` (inherited value filled in).
    pub resources: Resources,
}

/// What [`page`] does.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Also record the paint log ([`PageText::paint`]). Off by default; when
    /// off, the other outputs and the speed are exactly those without it.
    pub paint_log: bool,
    /// Drop glyphs printed again on themselves (Hancom bold and shadow).
    pub dedupe: bool,
    /// Most operators run per page (forms included) before stopping.
    pub max_ops: u64,
    /// Deepest form XObject nesting followed.
    pub max_depth: u32,
    /// Most glyphs kept per page.
    pub max_glyphs: usize,
    /// Most ruling segments kept per page.
    pub max_segments: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            paint_log: false,
            dedupe: true,
            max_ops: 50_000_000,
            max_depth: 8,
            max_glyphs: 4_000_000,
            max_segments: 1_000_000,
        }
    }
}

/// One glyph: a character where the page draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    /// The character (a code mapped to several characters gives several
    /// glyphs that share its advance).
    pub ch: char,
    /// Origin on the baseline, page space (points, y up).
    pub x: f32,
    /// Origin on the baseline, page space.
    pub y: f32,
    /// Font size on the page (points).
    pub size: f32,
    /// Writing direction on the page: 0, 90, 180 or 270 degrees
    /// counter-clockwise from +x.
    pub dir: u16,
    /// Advance along `dir`, points.
    pub adv: f32,
}

/// A straight piece of a painted path (ruling lines and cell borders).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    /// Start x.
    pub x0: f32,
    /// Start y.
    pub y0: f32,
    /// End x.
    pub x1: f32,
    /// End y.
    pub y1: f32,
    /// Stroked (`S`, `s`, `B`, `b`, ...) rather than only filled.
    pub stroke: bool,
}

/// A box on the page, points, y up.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct BBox {
    /// Left.
    pub x0: f32,
    /// Bottom.
    pub y0: f32,
    /// Right.
    pub x1: f32,
    /// Top.
    pub y1: f32,
}

/// Whether a glyph is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphMode {
    /// Text render modes 0-2 and 4-6.
    Visible,
    /// Text render mode 3: never drawn (an OCR text layer).
    Invisible,
}

/// One painting operation of the paint log, in paint order.
#[derive(Clone, Debug, PartialEq)]
pub enum PaintOp {
    /// A glyph with ink (white space is left out; render mode 7, clip only,
    /// is left out).
    Glyph {
        /// Advance width × the font's -0.2..0.8 em, page space.
        bbox: BBox,
        /// Its number in [`PageText::glyphs`] (a removed duplicate points at
        /// the glyph kept in its place); `None` for a glyph with no Unicode.
        glyph_index: Option<u32>,
        /// Drawn or not.
        mode: GlyphMode,
    },
    /// One subpath of a filled path (`f`, `F`, `f*`, `B`, `B*`, `b`, `b*`).
    Fill {
        /// Its box cut to the clip box in force.
        bbox: BBox,
        /// Fill opacity (`/ca`; a soft mask makes it at most 0.5).
        alpha: f32,
        /// Blend mode Normal or Compatible.
        normal_blend: bool,
        /// Black, white or grey (RGB channels within 0.08 of each other).
        neutral: bool,
        /// An axis-parallel rectangle (edges horizontal or vertical, shoelace
        /// area at least 98 % of its box, no curves).
        rect: bool,
    },
    /// An image (`Do` of an image XObject, or an inline image with an empty name).
    Image {
        /// The image's unit square on the page.
        bbox: BBox,
        /// Width in pixels (0 when an inline image does not say).
        w: u32,
        /// Height in pixels.
        h: u32,
        /// The XObject's name in the resources that drew it.
        name: Vec<u8>,
        /// Names of the form XObjects it was drawn from, outermost first.
        form_path: Vec<Vec<u8>>,
    },
}

/// What [`page`] reads from a page.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PageText {
    /// Glyphs in paint order, duplicates removed.
    pub glyphs: Vec<Glyph>,
    /// Straight segments of painted paths.
    pub segments: Vec<Seg>,
    /// Glyphs dropped as printed again on themselves.
    pub removed_duplicates: u32,
    /// Codes shown with no Unicode (a CID font without ToUnicode); nothing is
    /// made up for them.
    pub unmapped: u32,
    /// No glyphs and at least one image: a scan.
    pub scanned: bool,
    /// Images drawn (XObjects and inline).
    pub images: u32,
    /// The share of the page its images cover, 0..=1: their boxes cut to the clip boxes, layers
    /// and strips counted once, to about 1/32 of a side. A scan with a line of text stamped on
    /// it is not [`PageText::scanned`]; it is a page with a cover near 1 and few glyphs.
    pub image_cover: f32,
    /// The paint log ([`Options::paint_log`]).
    pub paint: Vec<PaintOp>,
    /// The page's `/Rotate`, for reading order.
    pub rotate: i32,
    /// The page's `/MediaBox`.
    pub media_box: [f32; 4],
    /// A limit of [`Options`] stopped the page early.
    pub truncated: bool,
}

/// Reads one page.
pub fn page(p: &PageInput, o: &Options) -> PageText {
    let mut t = interp::run_page(p, o);
    if o.dedupe {
        layout::dedupe(&mut t);
    }
    t
}

/// One line of text.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The text, with a space where the gap between glyphs is over 0.2 × the
    /// font size.
    pub text: String,
    /// Writing direction on the page (degrees, as [`Glyph::dir`]).
    pub dir: u16,
    /// Box around the glyphs, page space.
    pub bbox: BBox,
    /// Largest font size in the line.
    pub size: f32,
    /// For each character of `text`, its glyph number in
    /// [`PageText::glyphs`] (`u32::MAX` for an inserted space).
    pub chars: Vec<u32>,
}

/// Lines read to the end before those of the next part ([`columns`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The lines, top to bottom.
    pub lines: Vec<Line>,
    /// A column with another one beside it, not the full width of the page.
    pub column: bool,
}

/// How [`tables`] finds tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Ruling lines where there are any, else alignment.
    Auto,
    /// Only tables drawn with ruling lines.
    Lattice,
    /// Only alignment (columns from repeated left and right text edges).
    Stream,
}

/// One cell of a [`Table`].
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Cell {
    /// The text (several lines joined with a space).
    pub text: String,
    /// Rows the cell spans; 0 for a position covered by a merged cell above
    /// or to the left.
    pub row_span: u32,
    /// Columns the cell spans; 0 for a covered position.
    pub col_span: u32,
}

/// A table: a full grid of cells, top row first.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Rows, each with one cell per column (covered positions included).
    pub rows: Vec<Vec<Cell>>,
    /// Where it is on the page.
    pub bbox: BBox,
    /// How it was found ([`Mode::Lattice`] or [`Mode::Stream`]).
    pub mode: Mode,
}
