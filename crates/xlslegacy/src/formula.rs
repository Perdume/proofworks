//! Formula text: the tokens of a binary workbook's formulas (MS-XLS 2.5.198, reverse
//! Polish) turned back into the text Excel shows, and Excel 2003 XML's `R1C1` references
//! turned into `A1` references, so that formulas read like `xlsxread`'s (`SUM(A1:A3)`,
//! no leading `=`).
//!
//! Excel keeps the parentheses a person typed as their own token, so the text needs no
//! precedence rules. Spaces typed between tokens (`tAttrSpace`) are left out. A formula
//! with a token this module does not know, a function whose name it does not know, or a
//! reference into another workbook has no text (`None`); its cached value still reads.

use crate::text::{self, Charset};
use crate::{error_text, number_text};
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// What an `EXTERNSHEET` entry points to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtSheet {
    /// One sheet of this workbook.
    Named(String),
    /// Sheets `first:last` of this workbook.
    Range(String, String),
    /// This workbook, no sheet (names of add-in functions).
    Book,
    /// A sheet that was deleted (`#REF!`).
    Deleted,
    /// Another workbook, or something this reader does not resolve.
    Unknown,
}

/// What formula text needs from the workbook globals.
pub(crate) struct Ctx<'a> {
    /// `EXTERNSHEET` entries: the `SUPBOOK` they belong to and what they point to.
    pub ext: &'a [(usize, ExtSheet)],
    /// Each `SUPBOOK`'s `EXTERNNAME` names (add-in functions such as `_xlfn.IFERROR`).
    pub ext_names: &'a [Vec<String>],
    /// Defined names, in `NAME` record order.
    pub names: &'a [String],
    /// Sheet names, in tab order (BIFF5 3-D references name sheets by position).
    pub sheets: &'a [String],
    /// Tokens laid out as BIFF5 lays them out.
    pub biff5: bool,
    /// Code page of BIFF5 byte strings.
    pub cs: Charset,
}

/// The name of a built-in defined name (`Print_Area` for 6, …).
pub fn builtin_name(code: u16) -> &'static str {
    match code {
        0 => "Consolidate_Area",
        1 => "Auto_Open",
        2 => "Auto_Close",
        3 => "Extract",
        4 => "Database",
        5 => "Criteria",
        6 => "Print_Area",
        7 => "Print_Titles",
        8 => "Recorder",
        9 => "Data_Form",
        10 => "Auto_Activate",
        11 => "Auto_Deactivate",
        12 => "Sheet_Title",
        13 => "_FilterDatabase",
        _ => "",
    }
}

/// A function's name and, for those that always take the same number of arguments (and
/// so come as `ptgFunc`), that number (MS-XLS 2.5.198.17 Ftab).
pub fn function(iftab: u16) -> Option<(&'static str, Option<u8>)> {
    let f = |n: &'static str, a: u8| Some((n, Some(a)));
    let v = |n: &'static str| Some((n, None));
    match iftab {
        0 => v("COUNT"),
        1 => v("IF"),
        2 => f("ISNA", 1),
        3 => f("ISERROR", 1),
        4 => v("SUM"),
        5 => v("AVERAGE"),
        6 => v("MIN"),
        7 => v("MAX"),
        8 => v("ROW"),
        9 => v("COLUMN"),
        10 => f("NA", 0),
        11 => v("NPV"),
        12 => v("STDEV"),
        13 => v("DOLLAR"),
        14 => v("FIXED"),
        15 => f("SIN", 1),
        16 => f("COS", 1),
        17 => f("TAN", 1),
        18 => f("ATAN", 1),
        19 => f("PI", 0),
        20 => f("SQRT", 1),
        21 => f("EXP", 1),
        22 => f("LN", 1),
        23 => f("LOG10", 1),
        24 => f("ABS", 1),
        25 => f("INT", 1),
        26 => f("SIGN", 1),
        27 => f("ROUND", 2),
        28 => v("LOOKUP"),
        29 => v("INDEX"),
        30 => f("REPT", 2),
        31 => f("MID", 3),
        32 => f("LEN", 1),
        33 => f("VALUE", 1),
        34 => f("TRUE", 0),
        35 => f("FALSE", 0),
        36 => v("AND"),
        37 => v("OR"),
        38 => f("NOT", 1),
        39 => f("MOD", 2),
        40 => f("DCOUNT", 3),
        41 => f("DSUM", 3),
        42 => f("DAVERAGE", 3),
        43 => f("DMIN", 3),
        44 => f("DMAX", 3),
        45 => f("DSTDEV", 3),
        46 => v("VAR"),
        47 => f("DVAR", 3),
        48 => f("TEXT", 2),
        49 => v("LINEST"),
        50 => v("TREND"),
        51 => v("LOGEST"),
        52 => v("GROWTH"),
        56 => v("PV"),
        57 => v("FV"),
        58 => v("NPER"),
        59 => v("PMT"),
        60 => v("RATE"),
        61 => f("MIRR", 3),
        62 => v("IRR"),
        63 => f("RAND", 0),
        64 => v("MATCH"),
        65 => f("DATE", 3),
        66 => f("TIME", 3),
        67 => f("DAY", 1),
        68 => f("MONTH", 1),
        69 => f("YEAR", 1),
        70 => v("WEEKDAY"),
        71 => f("HOUR", 1),
        72 => f("MINUTE", 1),
        73 => f("SECOND", 1),
        74 => f("NOW", 0),
        75 => f("AREAS", 1),
        76 => f("ROWS", 1),
        77 => f("COLUMNS", 1),
        78 => v("OFFSET"),
        82 => v("SEARCH"),
        83 => f("TRANSPOSE", 1),
        86 => f("TYPE", 1),
        97 => f("ATAN2", 2),
        98 => f("ASIN", 1),
        99 => f("ACOS", 1),
        100 => v("CHOOSE"),
        101 => v("HLOOKUP"),
        102 => v("VLOOKUP"),
        105 => f("ISREF", 1),
        109 => v("LOG"),
        111 => f("CHAR", 1),
        112 => f("LOWER", 1),
        113 => f("UPPER", 1),
        114 => f("PROPER", 1),
        115 => v("LEFT"),
        116 => v("RIGHT"),
        117 => f("EXACT", 2),
        118 => f("TRIM", 1),
        119 => f("REPLACE", 4),
        120 => v("SUBSTITUTE"),
        121 => f("CODE", 1),
        124 => v("FIND"),
        125 => v("CELL"),
        126 => f("ISERR", 1),
        127 => f("ISTEXT", 1),
        128 => f("ISNUMBER", 1),
        129 => f("ISBLANK", 1),
        130 => f("T", 1),
        131 => f("N", 1),
        140 => f("DATEVALUE", 1),
        141 => f("TIMEVALUE", 1),
        142 => f("SLN", 3),
        143 => f("SYD", 4),
        144 => v("DDB"),
        148 => v("INDIRECT"),
        162 => f("CLEAN", 1),
        163 => f("MDETERM", 1),
        164 => f("MINVERSE", 1),
        165 => f("MMULT", 2),
        167 => v("IPMT"),
        168 => v("PPMT"),
        169 => v("COUNTA"),
        183 => v("PRODUCT"),
        184 => f("FACT", 1),
        189 => f("DPRODUCT", 3),
        190 => f("ISNONTEXT", 1),
        193 => v("STDEVP"),
        194 => v("VARP"),
        195 => f("DSTDEVP", 3),
        196 => f("DVARP", 3),
        197 => v("TRUNC"),
        198 => f("ISLOGICAL", 1),
        199 => f("DCOUNTA", 3),
        204 => v("USDOLLAR"),
        205 => v("FINDB"),
        206 => v("SEARCHB"),
        207 => f("REPLACEB", 4),
        208 => v("LEFTB"),
        209 => v("RIGHTB"),
        210 => f("MIDB", 3),
        211 => f("LENB", 1),
        212 => f("ROUNDUP", 2),
        213 => f("ROUNDDOWN", 2),
        214 => f("ASC", 1),
        215 => f("DBCS", 1),
        216 => v("RANK"),
        219 => v("ADDRESS"),
        220 => v("DAYS360"),
        221 => f("TODAY", 0),
        222 => v("VDB"),
        227 => v("MEDIAN"),
        228 => v("SUMPRODUCT"),
        229 => f("SINH", 1),
        230 => f("COSH", 1),
        231 => f("TANH", 1),
        232 => f("ASINH", 1),
        233 => f("ACOSH", 1),
        234 => f("ATANH", 1),
        235 => f("DGET", 3),
        244 => f("INFO", 1),
        247 => v("DB"),
        252 => f("FREQUENCY", 2),
        261 => f("ERROR.TYPE", 1),
        269 => v("AVEDEV"),
        270 => v("BETADIST"),
        271 => f("GAMMALN", 1),
        272 => v("BETAINV"),
        273 => f("BINOMDIST", 4),
        274 => f("CHIDIST", 2),
        275 => f("CHIINV", 2),
        276 => f("COMBIN", 2),
        277 => f("CONFIDENCE", 3),
        278 => f("CRITBINOM", 3),
        279 => f("EVEN", 1),
        280 => f("EXPONDIST", 3),
        281 => f("FDIST", 3),
        282 => f("FINV", 3),
        283 => f("FISHER", 1),
        284 => f("FISHERINV", 1),
        285 => f("FLOOR", 2),
        286 => f("GAMMADIST", 4),
        287 => f("GAMMAINV", 3),
        288 => f("CEILING", 2),
        289 => f("HYPGEOMDIST", 4),
        290 => f("LOGNORMDIST", 3),
        291 => f("LOGINV", 3),
        292 => f("NEGBINOMDIST", 3),
        293 => f("NORMDIST", 4),
        294 => f("NORMSDIST", 1),
        295 => f("NORMINV", 3),
        296 => f("NORMSINV", 1),
        297 => f("STANDARDIZE", 3),
        298 => f("ODD", 1),
        299 => f("PERMUT", 2),
        300 => f("POISSON", 3),
        301 => f("TDIST", 3),
        302 => f("WEIBULL", 4),
        303 => f("SUMXMY2", 2),
        304 => f("SUMX2MY2", 2),
        305 => f("SUMX2PY2", 2),
        306 => f("CHITEST", 2),
        307 => f("CORREL", 2),
        308 => f("COVAR", 2),
        309 => f("FORECAST", 3),
        310 => f("FTEST", 2),
        311 => f("INTERCEPT", 2),
        312 => f("PEARSON", 2),
        313 => f("RSQ", 2),
        314 => f("STEYX", 2),
        315 => f("SLOPE", 2),
        316 => f("TTEST", 4),
        317 => v("PROB"),
        318 => v("DEVSQ"),
        319 => v("GEOMEAN"),
        320 => v("HARMEAN"),
        321 => v("SUMSQ"),
        322 => v("KURT"),
        323 => v("SKEW"),
        324 => v("ZTEST"),
        325 => f("LARGE", 2),
        326 => f("SMALL", 2),
        327 => f("QUARTILE", 2),
        328 => f("PERCENTILE", 2),
        329 => v("PERCENTRANK"),
        330 => v("MODE"),
        331 => f("TRIMMEAN", 2),
        332 => f("TINV", 2),
        336 => v("CONCATENATE"),
        337 => f("POWER", 2),
        342 => f("RADIANS", 1),
        343 => f("DEGREES", 1),
        344 => v("SUBTOTAL"),
        345 => v("SUMIF"),
        346 => f("COUNTIF", 2),
        347 => f("COUNTBLANK", 1),
        350 => f("ISPMT", 4),
        351 => f("DATEDIF", 3),
        352 => f("DATESTRING", 1),
        353 => f("NUMBERSTRING", 2),
        354 => v("ROMAN"),
        358 => v("GETPIVOTDATA"),
        359 => v("HYPERLINK"),
        360 => f("PHONETIC", 1),
        361 => v("AVERAGEA"),
        362 => v("MAXA"),
        363 => v("MINA"),
        364 => v("STDEVPA"),
        365 => v("VARPA"),
        366 => v("STDEVA"),
        367 => v("VARA"),
        368 => f("BAHTTEXT", 1),
        379 => v("RTD"),
        _ => None,
    }
}

/// Excel 2007 functions that `.xls` files keep as add-in names with an `_xlfn.` prefix
/// and `.xlsx` files write plainly.
const XLFN_2007: [&str; 5] = ["IFERROR", "SUMIFS", "COUNTIFS", "AVERAGEIF", "AVERAGEIFS"];

fn strip_xlfn(name: &str) -> &str {
    match name.strip_prefix("_xlfn.") {
        Some(rest) if XLFN_2007.iter().any(|n| rest.eq_ignore_ascii_case(n)) => rest,
        _ => name,
    }
}

/// Column letters of a 0-based column (`A`, `Z`, `AA`, `IV`, `XFD`).
pub fn col_name(col: usize) -> String {
    let mut c = col + 1;
    let mut out = Vec::new();
    while c > 0 {
        let r = (c - 1) % 26;
        out.push(b'A' + r as u8);
        c = (c - 1) / 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// A sheet name as a formula writes it: quoted (`'2024 매출'`) when it holds a character
/// other than a letter, digit, `_` or `.`, starts with a digit, or reads like a cell
/// reference; quotes inside doubled.
pub fn sheet_name(name: &str) -> String {
    let plain = name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        && !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && !looks_like_ref(name);
    if plain { String::from(name) } else { format!("'{}'", name.replace('\'', "''")) }
}

fn looks_like_ref(s: &str) -> bool {
    let b = s.as_bytes();
    let letters = b.iter().take_while(|c| c.is_ascii_alphabetic()).count();
    let rest = &b[letters..];
    let a1 = (1..=3).contains(&letters) && !rest.is_empty() && rest.iter().all(u8::is_ascii_digit);
    let r1c1 = matches!(b.first(), Some(b'R' | b'r' | b'C' | b'c'))
        && b[1..].iter().all(|c| c.is_ascii_digit() || matches!(c, b'C' | b'c' | b'R' | b'r'));
    a1 || r1c1 || s.eq_ignore_ascii_case("TRUE") || s.eq_ignore_ascii_case("FALSE")
}

fn u16le(b: &[u8], o: usize) -> Option<u16> {
    let s = b.get(o..o + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

/// A cell reference: row and column indexes, and whether each is relative (no `$`).
fn cell_text(row: usize, col: usize, row_rel: bool, col_rel: bool) -> String {
    format!("{}{}{}{}", if col_rel { "" } else { "$" }, col_name(col), if row_rel { "" } else { "$" }, row + 1)
}

/// A reference's row and column from the stored fields: for `N` tokens (shared
/// formulas) a relative part is an offset from the formula's cell, wrapping around the
/// grid as Excel does.
#[allow(clippy::too_many_arguments)]
fn resolve(
    rw: u16,
    col_field: u16,
    biff5: bool,
    relative_n: bool,
    base_row: usize,
    base_col: usize,
) -> (usize, usize, bool, bool) {
    let (row_rel, col_rel, row_raw, col_raw) = if biff5 {
        (rw & 0x8000 != 0, rw & 0x4000 != 0, (rw & 0x3FFF) as usize, (col_field & 0xFF) as usize)
    } else {
        (col_field & 0x8000 != 0, col_field & 0x4000 != 0, rw as usize, (col_field & 0x3FFF) as usize)
    };
    let (rows, cols) = if biff5 { (0x4000usize, 0x100usize) } else { (0x10000usize, 0x100usize) };
    let row = if relative_n && row_rel {
        let off = if biff5 { ((row_raw as i32) << 18 >> 18) as i64 } else { (row_raw as u16 as i16) as i64 };
        (base_row as i64 + off).rem_euclid(rows as i64) as usize
    } else {
        row_raw
    };
    let col = if relative_n && col_rel {
        let off = (col_raw as u8 as i8) as i64;
        (base_col as i64 + off).rem_euclid(cols as i64) as usize
    } else {
        col_raw
    };
    (row, col, row_rel, col_rel)
}

/// An area's text: `A1:B2`, whole columns `A:B`, whole rows `1:2`.
#[allow(clippy::too_many_arguments)]
fn area_text(
    r0: usize,
    r1: usize,
    c0: usize,
    c1: usize,
    rr0: bool,
    rr1: bool,
    cr0: bool,
    cr1: bool,
    last_row: usize,
) -> String {
    let d = |rel: bool| if rel { "" } else { "$" };
    if r0 == 0 && r1 == last_row {
        return format!("{}{}:{}{}", d(cr0), col_name(c0), d(cr1), col_name(c1));
    }
    if c0 == 0 && c1 == 0xFF {
        return format!("{}{}:{}{}", d(rr0), r0 + 1, d(rr1), r1 + 1);
    }
    format!("{}:{}", cell_text(r0, c0, rr0, cr0), cell_text(r1, c1, rr1, cr1))
}

fn quote_str(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// Reads a constant array (`ptgArray`'s data, after the tokens) at `extra[*at..]`.
fn array_text(extra: &[u8], at: &mut usize, ctx: &Ctx<'_>) -> Option<String> {
    let mut i = *at;
    let cols = *extra.get(i)? as usize + if ctx.biff5 { 0 } else { 1 };
    let rows = u16le(extra, i + 1)? as usize + if ctx.biff5 { 0 } else { 1 };
    let cols = if cols == 0 { 256 } else { cols };
    i += 3;
    let mut out = String::from("{");
    for r in 0..rows {
        if r > 0 {
            out.push(';');
        }
        for c in 0..cols {
            if c > 0 {
                out.push(',');
            }
            let t = *extra.get(i)?;
            i += 1;
            match t {
                0x00 => i += 8,
                0x01 => {
                    let b = extra.get(i..i + 8)?;
                    let n = f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
                    out.push_str(&number_text(n));
                    i += 8;
                }
                0x02 => {
                    let s = if ctx.biff5 {
                        let n = *extra.get(i)? as usize;
                        let s = text::decode(extra.get(i + 1..i + 1 + n)?, ctx.cs);
                        i += 1 + n;
                        s
                    } else {
                        let n = u16le(extra, i)? as usize;
                        let high = *extra.get(i + 2)? & 1 != 0;
                        let w = if high { 2 } else { 1 };
                        let b = extra.get(i + 3..i + 3 + n * w)?;
                        i += 3 + n * w;
                        if high {
                            let units: Vec<u16> = b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                            text::from_units(&units)
                        } else {
                            b.iter().map(|&x| x as char).collect()
                        }
                    };
                    out.push_str(&quote_str(&s));
                }
                0x04 => {
                    out.push_str(if *extra.get(i)? != 0 { "TRUE" } else { "FALSE" });
                    i += 8;
                }
                0x10 => {
                    out.push_str(error_text(*extra.get(i)?));
                    i += 8;
                }
                _ => return None,
            }
            if out.len() > 1 << 20 {
                return None;
            }
        }
    }
    out.push('}');
    *at = i;
    Some(out)
}

/// Formula text being put together. Joining two texts moves the shorter one into the
/// longer (a deque takes bytes at either end), so a formula of n tokens costs
/// O(n log n) bytes moved however its operators nest; joining `String`s would copy the
/// left side at each step, quadratic for a chain of 10,000 additions or parentheses.
#[derive(Default)]
struct Txt(VecDeque<u8>);

impl From<String> for Txt {
    fn from(s: String) -> Txt {
        Txt(VecDeque::from(s.into_bytes()))
    }
}

impl Txt {
    fn wrap(mut self, pre: &str, post: &str) -> Txt {
        for &b in pre.as_bytes().iter().rev() {
            self.0.push_front(b);
        }
        self.0.extend(post.bytes());
        self
    }

    fn join(mut a: Txt, op: &str, mut b: Txt) -> Txt {
        if a.0.len() >= b.0.len() {
            a.0.extend(op.bytes());
            a.0.extend(b.0);
            a
        } else {
            for &x in op.as_bytes().iter().rev() {
                b.0.push_front(x);
            }
            for x in a.0.into_iter().rev() {
                b.0.push_front(x);
            }
            b
        }
    }

    fn into_string(self) -> Option<String> {
        String::from_utf8(Vec::from(self.0)).ok()
    }
}

/// `NAME(a,b,...)`.
fn call(name: &str, args: Vec<Txt>) -> Txt {
    let mut it = args.into_iter();
    let mut acc = it.next().unwrap_or_default();
    for a in it {
        acc = Txt::join(acc, ",", a);
    }
    acc.wrap("(", ")").wrap(name, "")
}

/// The text of a formula's tokens `rgce` in the cell at `row`, `col`. `shared` is true for
/// the tokens of a shared formula (`ptgRefN` and `ptgAreaN` offsets are from this cell);
/// `extra` is the data after the tokens (constant arrays, `ptgMemArea` lists).
pub(crate) fn decompile(
    rgce: &[u8],
    row: usize,
    col: usize,
    shared: bool,
    ctx: &Ctx<'_>,
    extra: &[u8],
) -> Option<String> {
    let b5 = ctx.biff5;
    let last_row = if b5 { 0x3FFF } else { 0xFFFF };
    let mut st: Vec<Txt> = Vec::new();
    let mut i = 0usize;
    let mut ex = 0usize;
    let pop = |st: &mut Vec<Txt>| st.pop();
    let sheet_prefix = |ixti: usize| -> Option<String> {
        match &ctx.ext.get(ixti)?.1 {
            ExtSheet::Named(s) => Some(format!("{}!", sheet_name(s))),
            ExtSheet::Range(a, b) => {
                let both = format!("{a}:{b}");
                if sheet_name(a).starts_with('\'') || sheet_name(b).starts_with('\'') {
                    Some(format!("'{}'!", both.replace('\'', "''")))
                } else {
                    Some(format!("{both}!"))
                }
            }
            ExtSheet::Deleted => Some(String::from("#REF!")),
            ExtSheet::Book | ExtSheet::Unknown => None,
        }
    };
    let biff5_prefix = |first: i16, last: i16| -> Option<String> {
        let a = ctx.sheets.get(usize::try_from(first).ok()?)?;
        let b = ctx.sheets.get(usize::try_from(last).ok()?)?;
        if first == last {
            Some(format!("{}!", sheet_name(a)))
        } else {
            let both = format!("{a}:{b}");
            if sheet_name(a).starts_with('\'') || sheet_name(b).starts_with('\'') {
                Some(format!("'{}'!", both.replace('\'', "''")))
            } else {
                Some(format!("{both}!"))
            }
        }
    };
    while i < rgce.len() {
        let t = rgce[i];
        i += 1;
        if t < 0x20 {
            match t {
                0x03..=0x11 => {
                    let b = pop(&mut st)?;
                    let a = pop(&mut st)?;
                    let op = match t {
                        0x03 => "+",
                        0x04 => "-",
                        0x05 => "*",
                        0x06 => "/",
                        0x07 => "^",
                        0x08 => "&",
                        0x09 => "<",
                        0x0A => "<=",
                        0x0B => "=",
                        0x0C => ">=",
                        0x0D => ">",
                        0x0E => "<>",
                        0x0F => " ",
                        0x10 => ",",
                        _ => ":",
                    };
                    st.push(Txt::join(a, op, b));
                }
                0x12 => {
                    let a = pop(&mut st)?;
                    st.push(a.wrap("+", ""));
                }
                0x13 => {
                    let a = pop(&mut st)?;
                    st.push(a.wrap("-", ""));
                }
                0x14 => {
                    let a = pop(&mut st)?;
                    st.push(a.wrap("", "%"));
                }
                0x15 => {
                    let a = pop(&mut st)?;
                    st.push(a.wrap("(", ")"));
                }
                0x16 => st.push(Txt::default()),
                0x17 => {
                    let n = *rgce.get(i)? as usize;
                    let s = if b5 {
                        let s = text::decode(rgce.get(i + 1..i + 1 + n)?, ctx.cs);
                        i += 1 + n;
                        s
                    } else {
                        let high = *rgce.get(i + 1)? & 1 != 0;
                        let w = if high { 2 } else { 1 };
                        let b = rgce.get(i + 2..i + 2 + n * w)?;
                        i += 2 + n * w;
                        if high {
                            let units: Vec<u16> = b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                            text::from_units(&units)
                        } else {
                            b.iter().map(|&x| x as char).collect()
                        }
                    };
                    st.push(Txt::from(quote_str(&s)));
                }
                0x19 => {
                    let a = *rgce.get(i)?;
                    let data = u16le(rgce, i + 1)?;
                    i += 3;
                    if a & 0x04 != 0 {
                        // tAttrChoose: a jump table of data+1 offsets follows
                        i += 2 * (data as usize + 1);
                    } else if a & 0x10 != 0 {
                        let x = pop(&mut st)?;
                        st.push(x.wrap("SUM(", ")"));
                    }
                }
                0x1C => {
                    st.push(Txt::from(String::from(error_text(*rgce.get(i)?))));
                    i += 1;
                }
                0x1D => {
                    st.push(Txt::from(String::from(if *rgce.get(i)? != 0 { "TRUE" } else { "FALSE" })));
                    i += 1;
                }
                0x1E => {
                    st.push(Txt::from(format!("{}", u16le(rgce, i)?)));
                    i += 2;
                }
                0x1F => {
                    let b = rgce.get(i..i + 8)?;
                    st.push(Txt::from(number_text(f64::from_le_bytes([
                        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
                    ]))));
                    i += 8;
                }
                _ => return None,
            }
        } else {
            match t & 0x1F | 0x20 {
                0x20 => {
                    i += 7;
                    st.push(Txt::from(array_text(extra, &mut ex, ctx)?));
                }
                0x21 => {
                    let iftab = u16le(rgce, i)?;
                    i += 2;
                    let (name, n) = function(iftab)?;
                    let n = n? as usize;
                    if st.len() < n {
                        return None;
                    }
                    let args = st.split_off(st.len() - n);
                    st.push(call(name, args));
                }
                0x22 => {
                    let n = (*rgce.get(i)? & 0x7F) as usize;
                    let iftab = u16le(rgce, i + 1)? & 0x7FFF;
                    i += 3;
                    if st.len() < n {
                        return None;
                    }
                    let mut args = st.split_off(st.len() - n);
                    if iftab == 255 {
                        // an add-in or user function: its name is the first argument
                        if args.is_empty() {
                            return None;
                        }
                        let name = args.remove(0);
                        st.push(call(strip_xlfn(&name.into_string()?), args));
                    } else {
                        let (name, _) = function(iftab)?;
                        st.push(call(name, args));
                    }
                }
                0x23 => {
                    let idx = u16le(rgce, i)? as usize;
                    i += if b5 { 14 } else { 4 };
                    let name = ctx.names.get(idx.checked_sub(1)?)?;
                    if name.is_empty() {
                        return None;
                    }
                    st.push(Txt::from(name.clone()));
                }
                0x24 | 0x2C => {
                    let (rw, cf) = if b5 {
                        (u16le(rgce, i)?, *rgce.get(i + 2)? as u16)
                    } else {
                        (u16le(rgce, i)?, u16le(rgce, i + 2)?)
                    };
                    i += if b5 { 3 } else { 4 };
                    let (r, c, rr, cr) = resolve(rw, cf, b5, t & 0x1F == 0x0C, row, col);
                    st.push(Txt::from(cell_text(r, c, rr, cr)));
                }
                0x25 | 0x2D => {
                    let (r0, r1, c0, c1) = if b5 {
                        (u16le(rgce, i)?, u16le(rgce, i + 2)?, *rgce.get(i + 4)? as u16, *rgce.get(i + 5)? as u16)
                    } else {
                        (u16le(rgce, i)?, u16le(rgce, i + 2)?, u16le(rgce, i + 4)?, u16le(rgce, i + 6)?)
                    };
                    i += if b5 { 6 } else { 8 };
                    let n = t & 0x1F == 0x0D;
                    let (ra, ca, rra, cra) = resolve(r0, c0, b5, n, row, col);
                    // BIFF5 keeps the relative flags on each row field, BIFF8 on each column field
                    let (rb, cb, rrb, crb) = resolve(r1, c1, b5, n, row, col);
                    st.push(Txt::from(area_text(ra, rb, ca, cb, rra, rrb, cra, crb, last_row)));
                }
                0x26 => {
                    // ptgMemArea: the area tokens follow; its list of areas is in `extra`
                    i += 6;
                    let n = u16le(extra, ex)? as usize;
                    ex += 2 + n * if b5 { 6 } else { 8 };
                }
                0x27 | 0x28 => i += 6,
                0x29 | 0x2E | 0x2F => i += 2,
                0x2A => {
                    i += if b5 { 3 } else { 4 };
                    st.push(Txt::from(String::from("#REF!")));
                }
                0x2B => {
                    i += if b5 { 6 } else { 8 };
                    st.push(Txt::from(String::from("#REF!")));
                }
                0x39 => {
                    if b5 {
                        return None;
                    }
                    let ixti = u16le(rgce, i)? as usize;
                    let idx = u16le(rgce, i + 2)? as usize;
                    i += 6;
                    let (book, _) = ctx.ext.get(ixti)?;
                    let name = ctx.ext_names.get(*book)?.get(idx.checked_sub(1)?)?;
                    st.push(Txt::from(name.clone()));
                }
                0x3A | 0x3C => {
                    let (prefix, rw, cf) = if b5 {
                        let first = u16le(rgce, i + 10)? as i16;
                        let last = u16le(rgce, i + 12)? as i16;
                        let p = biff5_prefix(first, last)?;
                        let v = (p, u16le(rgce, i + 14)?, *rgce.get(i + 16)? as u16);
                        i += 17;
                        v
                    } else {
                        let p = sheet_prefix(u16le(rgce, i)? as usize)?;
                        let v = (p, u16le(rgce, i + 2)?, u16le(rgce, i + 4)?);
                        i += 6;
                        v
                    };
                    if t & 0x1F == 0x1C || prefix == "#REF!" {
                        st.push(Txt::from(format!("{}#REF!", if prefix == "#REF!" { "" } else { &prefix })));
                    } else {
                        let (r, c, rr, cr) = resolve(rw, cf, b5, shared, row, col);
                        st.push(Txt::from(format!("{prefix}{}", cell_text(r, c, rr, cr))));
                    }
                }
                0x3B | 0x3D => {
                    let (prefix, r0, r1, c0, c1) = if b5 {
                        let first = u16le(rgce, i + 10)? as i16;
                        let last = u16le(rgce, i + 12)? as i16;
                        let p = biff5_prefix(first, last)?;
                        let v = (
                            p,
                            u16le(rgce, i + 14)?,
                            u16le(rgce, i + 16)?,
                            *rgce.get(i + 18)? as u16,
                            *rgce.get(i + 19)? as u16,
                        );
                        i += 20;
                        v
                    } else {
                        let p = sheet_prefix(u16le(rgce, i)? as usize)?;
                        let v = (p, u16le(rgce, i + 2)?, u16le(rgce, i + 4)?, u16le(rgce, i + 6)?, u16le(rgce, i + 8)?);
                        i += 10;
                        v
                    };
                    if t & 0x1F == 0x1D || prefix == "#REF!" {
                        st.push(Txt::from(format!("{}#REF!", if prefix == "#REF!" { "" } else { &prefix })));
                    } else {
                        let (ra, ca, rra, cra) = resolve(r0, c0, b5, shared, row, col);
                        let (rb, cb, rrb, crb) = resolve(r1, c1, b5, shared, row, col);
                        st.push(Txt::from(format!(
                            "{prefix}{}",
                            area_text(ra, rb, ca, cb, rra, rrb, cra, crb, last_row)
                        )));
                    }
                }
                _ => return None,
            }
        }
        if st.last().is_some_and(|s| s.0.len() > 1 << 20) {
            return None;
        }
    }
    if st.len() != 1 {
        return None;
    }
    st.pop()?.into_string()
}

fn is_name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'.' || c >= 0x80
}

/// Reads `R`/`C` with an optional number (`R3`, absolute) or bracketed offset (`R[-1]`,
/// relative); a bare `R` is this row. Returns (value, relative, bytes read).
fn rc_part(b: &[u8], at: usize, letter: u8) -> Option<(i64, bool, usize)> {
    if b.get(at).map(u8::to_ascii_uppercase) != Some(letter) {
        return None;
    }
    let mut i = at + 1;
    if b.get(i) == Some(&b'[') {
        let start = i + 1;
        let mut j = start;
        if b.get(j) == Some(&b'-') || b.get(j) == Some(&b'+') {
            j += 1;
        }
        let digits = b[j..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 || digits > 7 || b.get(j + digits) != Some(&b']') {
            return None;
        }
        let n: i64 = core::str::from_utf8(&b[start..j + digits]).ok()?.trim_start_matches('+').parse().ok()?;
        i = j + digits + 1;
        return Some((n, true, i - at));
    }
    let digits = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return Some((0, true, 1));
    }
    if digits > 7 {
        return None;
    }
    let n: i64 = core::str::from_utf8(&b[i..i + digits]).ok()?.parse().ok()?;
    i += digits;
    Some((n, false, i - at))
}

/// Turns the `R1C1` references of an Excel 2003 XML formula (`=SUM(R[-3]C:R[-1]C)`) in
/// the cell at 0-based `row`, `col` into `A1` references (`SUM(B1:B3)`), without the
/// leading `=`. Text in quotes and quoted sheet names are left alone; a relative
/// reference outside the grid becomes `#REF!`.
pub fn r1c1_to_a1(f: &str, row: usize, col: usize) -> String {
    let f = f.strip_prefix('=').unwrap_or(f);
    let b = f.as_bytes();
    let mut out = String::with_capacity(f.len() + 8);
    let mut i = 0;
    let mut copied = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'"' || c == b'\'' {
            // quoted text or sheet name: skip to the closing quote (doubled quotes inside)
            let mut j = i + 1;
            while j < b.len() {
                if b[j] == c {
                    if b.get(j + 1) == Some(&c) {
                        j += 2;
                        continue;
                    }
                    break;
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        let starts_token = i == 0 || !is_name_char(b[i - 1]);
        if starts_token && matches!(c, b'R' | b'r' | b'C' | b'c') {
            let r = rc_part(b, i, b'R');
            let (rpart, after_r) = match r {
                Some((v, rel, n)) => (Some((v, rel)), i + n),
                None => (None, i),
            };
            let cpart = rc_part(b, after_r, b'C');
            let (cpart, end) = match cpart {
                Some((v, rel, n)) => (Some((v, rel)), after_r + n),
                None => (None, after_r),
            };
            let ends = end >= b.len() || (!is_name_char(b[end]) && b[end] != b'(' && b[end] != b'[');
            if end > i && ends && (rpart.is_some() || cpart.is_some()) {
                let row_of = |(v, rel): (i64, bool)| -> Option<usize> {
                    let r = if rel { row as i64 + v } else { v - 1 };
                    (0..crate::MAX_ROWS as i64).contains(&r).then_some(r as usize)
                };
                let col_of = |(v, rel): (i64, bool)| -> Option<usize> {
                    let c = if rel { col as i64 + v } else { v - 1 };
                    (0..crate::MAX_COLS as i64).contains(&c).then_some(c as usize)
                };
                let text = match (rpart, cpart) {
                    (Some(rp), Some(cp)) => match (row_of(rp), col_of(cp)) {
                        (Some(r), Some(c)) => Some(cell_text(r, c, rp.1, cp.1)),
                        _ => Some(String::from("#REF!")),
                    },
                    (Some(rp), None) => row_of(rp)
                        .map(|r| format!("{}{}", if rp.1 { "" } else { "$" }, r + 1))
                        .or(Some(String::from("#REF!"))),
                    (None, Some(cp)) => col_of(cp)
                        .map(|c| format!("{}{}", if cp.1 { "" } else { "$" }, col_name(c)))
                        .or(Some(String::from("#REF!"))),
                    (None, None) => None,
                };
                if let Some(text) = text {
                    // a whole row or column alone (`R2`) reads as `2:2`
                    let lone = rpart.is_none() || cpart.is_none();
                    let prev_colon = out.ends_with(':') || (copied < i && f[copied..i].ends_with(':'));
                    let next_colon = b.get(end) == Some(&b':');
                    out.push_str(&f[copied..i]);
                    if lone && !prev_colon && !next_colon && text != "#REF!" {
                        out.push_str(&text);
                        out.push(':');
                        out.push_str(&text);
                    } else {
                        out.push_str(&text);
                    }
                    i = end;
                    copied = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&f[copied..]);
    out
}
