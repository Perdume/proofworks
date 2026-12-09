//! The diagnosis: what Excel does to the file on double-click, per cell and per column, in
//! plain Korean.

use crate::excel::{self, Change};
use crate::json::{self, Obj};
use crate::{Encoding, Loaded, Settings, Target, commas, csv, has_outer_space, id_header, output_value};
use hanenc::cp949;

/// What happens to the file as a whole when Excel opens it by double-click (Korean Windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExcelOpen {
    /// Korean shows correctly.
    Fine,
    /// UTF-8 without a byte order mark (or mixed): Excel reads it as CP949 and Korean breaks.
    Garbled,
    /// Not comma-separated: every line lands in column A.
    OneColumn,
}

impl ExcelOpen {
    pub fn code(self) -> &'static str {
        match self {
            ExcelOpen::Fine => "fine",
            ExcelOpen::Garbled => "garbled",
            ExcelOpen::OneColumn => "one-column",
        }
    }
}

/// Why a column is or is not kept as text in the `.xlsx`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColReason {
    /// The person chose.
    Chosen,
    /// The header names an identifier (`전화번호`, `우편번호`, `ID`).
    Header,
    /// Some values would lose leading zeros, digits or their shape as numbers.
    Values,
    /// Numbers that survive: written as numbers.
    Numbers,
    /// Text: nothing to decide.
    Text,
    /// No values.
    Empty,
}

impl ColReason {
    pub fn code(self) -> &'static str {
        match self {
            ColReason::Chosen => "chosen",
            ColReason::Header => "header",
            ColReason::Values => "values",
            ColReason::Numbers => "numbers",
            ColReason::Text => "text",
            ColReason::Empty => "empty",
        }
    }
}

/// One cell Excel changes, as an example.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Example {
    pub change: Change,
    /// 1-based Excel row.
    pub row: usize,
    pub value: String,
    /// What Excel shows instead, when it can be said.
    pub shown: Option<String>,
}

/// One column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub index: usize,
    /// Column letters (`A`, `B`, …).
    pub letter: String,
    /// The header text (empty without a header row).
    pub name: String,
    /// Non-empty values below the header.
    pub filled: usize,
    /// Cells per [`Change`] (indexed by `Change as usize`).
    pub changes: [usize; 12],
    /// The first cell of each harmful kind.
    pub examples: Vec<Example>,
    /// Kept as text in the `.xlsx`.
    pub text: bool,
    pub reason: ColReason,
}

impl Column {
    /// The column for people: `'전화번호' 열` or `C열`.
    pub fn label(&self) -> String {
        if self.name.trim().is_empty() {
            format!("{}열", self.letter)
        } else {
            let mut n: String = self.name.trim().chars().take(20).collect();
            if self.name.trim().chars().count() > 20 {
                n.push('…');
            }
            format!("'{n}' 열")
        }
    }
}

/// How serious a [`Fact`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Values are lost or shown wrong.
    Bad,
    /// Worth knowing before using the file.
    Warn,
    /// Neutral.
    Info,
}

impl Level {
    pub fn code(self) -> &'static str {
        match self {
            Level::Bad => "bad",
            Level::Warn => "warn",
            Level::Info => "info",
        }
    }
}

/// One finding, worded for people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub level: Level,
    pub code: &'static str,
    pub text: String,
    /// Example: `before → after` (or just a value).
    pub example: Option<String>,
}

/// A character run CP949 cannot hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unmap {
    pub row: usize,
    pub col: usize,
    pub text: String,
    pub replacement: String,
}

/// One preview row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewRow {
    /// 1-based Excel row.
    pub row: usize,
    /// The values (cut to 200 characters).
    pub cells: Vec<String>,
    /// What Excel shows on double-click where it differs (`None` = same).
    pub before: Vec<Option<String>>,
    /// The [`Change`] code (or `garbled`) of each cell that differs.
    pub codes: Vec<Option<&'static str>>,
    /// What the chosen output writes where it differs from the value.
    pub after: Vec<Option<String>>,
}

/// Everything [`analyze`] found.
#[derive(Clone, Debug)]
pub struct Analysis {
    pub excel_open: ExcelOpen,
    pub rows: usize,
    /// Most common number of fields.
    pub width: usize,
    pub max_width: usize,
    /// Rows (1-based) whose field count differs from `width`, first 20, and how many.
    pub ragged: Vec<(usize, usize)>,
    pub ragged_count: usize,
    pub blank_rows: usize,
    pub columns: Vec<Column>,
    /// Cells per [`Change`] (below the header).
    pub totals: [usize; 12],
    pub spaces: usize,
    pub multiline: usize,
    /// Values with decomposed (Mac-style) Hangul or other non-NFC text.
    pub decomposed: usize,
    /// Runs CP949 cannot hold (first 200) and how many in all, in how many cells.
    pub unmappable: Vec<Unmap>,
    pub unmappable_count: usize,
    pub unmappable_cells: usize,
    /// Cells with characters that CP949 holds but strict EUC-KR (KS X 1001) does not.
    pub beyond_ksx1001: usize,
    pub facts: Vec<Fact>,
    pub headline: String,
    pub preview: Vec<PreviewRow>,
}

impl Analysis {
    /// Cells whose shown or kept value changes in Excel.
    pub fn harmful(&self) -> usize {
        Change::ALL.iter().filter(|c| c.is_harmful()).map(|&c| self.totals[c as usize]).sum()
    }
}

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return String::from(s);
    }
    let mut out: String = s.chars().take(n).collect();
    out.push('…');
    out
}

/// What Excel shows for a UTF-8 value it reads as CP949.
fn garble(s: &str) -> String {
    cp949::decode(s.as_bytes()).text
}

/// Diagnoses `l` for output settings `st` (the legacy-CSV facts appear for that target).
pub fn analyze(l: &Loaded, st: &Settings) -> Analysis {
    let rows = &l.table.rows;
    let hr = l.header_rows();
    let max_width = rows.iter().map(Vec::len).max().unwrap_or(0);
    // most common field count among non-blank rows
    let mut counts: Vec<(usize, usize)> = Vec::new();
    let mut blank_rows = 0;
    for r in rows {
        if r.len() == 1 && r[0].is_empty() {
            blank_rows += 1;
            continue;
        }
        match counts.iter_mut().find(|(n, _)| *n == r.len()) {
            Some(c) => c.1 += 1,
            None => counts.push((r.len(), 1)),
        }
    }
    let width = counts.iter().max_by_key(|&&(n, h)| (h, n)).map_or(0, |c| c.0);
    let mut ragged = Vec::new();
    let mut ragged_count = 0;
    for (i, r) in rows.iter().enumerate() {
        if r.len() != width && !(r.len() == 1 && r[0].is_empty()) {
            ragged_count += 1;
            if ragged.len() < 20 {
                ragged.push((i + 1, r.len()));
            }
        }
    }
    let garbled = l.non_ascii
        && match l.encoding {
            Encoding::Utf8 | Encoding::Ascii => !l.bom,
            Encoding::Mixed => true,
            Encoding::Utf16Le | Encoding::Utf16Be => !l.bom,
            Encoding::Cp949 => false,
        };
    let utf16_tab = matches!(l.encoding, Encoding::Utf16Le | Encoding::Utf16Be) && l.bom && l.delimiter == b'\t';
    let excel_open = if garbled {
        ExcelOpen::Garbled
    } else if l.delimiter != b',' && !utf16_tab && max_width > 1 {
        ExcelOpen::OneColumn
    } else {
        ExcelOpen::Fine
    };

    let mut columns: Vec<Column> = (0..max_width)
        .map(|i| Column {
            index: i,
            letter: ooxml::col_name(i),
            name: if hr > 0 { rows[0].get(i).cloned().unwrap_or_default() } else { String::new() },
            filled: 0,
            changes: [0; 12],
            examples: Vec::new(),
            text: false,
            reason: ColReason::Empty,
        })
        .collect();
    let mut totals = [0usize; 12];
    let (mut spaces, mut multiline, mut decomposed) = (0, 0, 0);
    let mut unmappable = Vec::new();
    let (mut unmappable_count, mut unmappable_cells, mut beyond_ksx1001) = (0, 0, 0);
    let mut first_space: Option<String> = None;
    let mut first_decomposed: Option<String> = None;
    for (r, row) in rows.iter().enumerate() {
        for (c, s) in row.iter().enumerate() {
            if s.is_empty() {
                continue;
            }
            if has_outer_space(s) {
                spaces += 1;
                first_space.get_or_insert_with(|| format!("{}{}: \"{}\"", ooxml::col_name(c), r + 1, cut(s, 30)));
            }
            if s.contains(['\n', '\r']) {
                multiline += 1;
            }
            if !s.is_ascii() {
                if !hanenc::is_nfc(s) {
                    decomposed += 1;
                    first_decomposed.get_or_insert_with(|| cut(s, 30));
                }
                // what the output holds (Mac Hangul composed, spaces trimmed)
                let o = output_value(s, st);
                let runs = cp949::unmappable(&o);
                if !runs.is_empty() {
                    unmappable_cells += 1;
                    unmappable_count += runs.len();
                    if unmappable.len() < 200 {
                        let enc = cp949::encode(&o, st.fallback);
                        for u in enc.unmappable.into_iter().take(200 - unmappable.len()) {
                            unmappable.push(Unmap { row: r + 1, col: c, text: u.text, replacement: u.replacement });
                        }
                    }
                }
                if s.chars().any(|ch| !ch.is_ascii() && cp949::can_encode(ch) && !cp949::is_ksx1001(ch)) {
                    beyond_ksx1001 += 1;
                }
            }
            if r < hr {
                continue;
            }
            let col = &mut columns[c];
            col.filled += 1;
            let (change, shown) = excel::reading(s);
            totals[change as usize] += 1;
            col.changes[change as usize] += 1;
            if change.is_harmful() && !col.examples.iter().any(|e| e.change == change) {
                col.examples.push(Example { change, row: r + 1, value: cut(s, 60), shown });
            }
        }
    }
    for col in &mut columns {
        let lost = col.changes[Change::LeadingZero as usize]
            + col.changes[Change::DigitsLost as usize]
            + col.changes[Change::Exponent as usize];
        let numeric: usize = Change::ALL
            .iter()
            .filter(|&&k| k != Change::None && k != Change::Formula && k != Change::TooLong)
            .map(|&k| col.changes[k as usize])
            .sum();
        (col.text, col.reason) = if col.filled == 0 {
            (false, ColReason::Empty)
        } else if !col.name.is_empty() && id_header(&col.name) && numeric > 0 {
            (true, ColReason::Header)
        } else if lost > 0 {
            (true, ColReason::Values)
        } else if numeric > 0 {
            (false, ColReason::Numbers)
        } else {
            (false, ColReason::Text)
        };
    }

    let mut a = Analysis {
        excel_open,
        rows: rows.len(),
        width,
        max_width,
        ragged,
        ragged_count,
        blank_rows,
        columns,
        totals,
        spaces,
        multiline,
        decomposed,
        unmappable,
        unmappable_count,
        unmappable_cells,
        beyond_ksx1001,
        facts: Vec::new(),
        headline: String::new(),
        preview: Vec::new(),
    };
    a.facts = facts(l, &a, st, first_space, first_decomposed);
    a.headline = headline(&a);
    a.preview = preview(l, &a, st, garbled);
    a
}

fn headline(a: &Analysis) -> String {
    let harmful = a.harmful();
    match a.excel_open {
        ExcelOpen::Garbled if harmful > 0 => {
            format!("엑셀에서 바로 열면 한글이 깨지고, {}칸의 값이 바뀌어요", commas(harmful))
        }
        ExcelOpen::Garbled => String::from("엑셀에서 바로 열면 한글이 깨져요"),
        ExcelOpen::OneColumn if harmful > 0 => {
            format!("엑셀에서 바로 열면 칸이 나뉘지 않고, {}칸의 값이 바뀌어요", commas(harmful))
        }
        ExcelOpen::OneColumn => String::from("엑셀에서 바로 열면 칸이 나뉘지 않아요"),
        ExcelOpen::Fine if harmful > 0 => format!("엑셀에서 바로 열면 {}칸의 값이 바뀌어요", commas(harmful)),
        ExcelOpen::Fine => String::from("엑셀에서 그대로 열어도 값이 바뀌지 않아요"),
    }
}

fn labels(cols: &[&Column]) -> String {
    let mut s: Vec<String> = cols.iter().take(3).map(|c| c.label()).collect();
    if cols.len() > 3 {
        s.push(format!("외 {}개 열", cols.len() - 3));
    }
    s.join(", ")
}

fn facts(
    l: &Loaded,
    a: &Analysis,
    st: &Settings,
    first_space: Option<String>,
    first_decomposed: Option<String>,
) -> Vec<Fact> {
    let mut f = Vec::new();
    let mut push = |level, code, text: String, example: Option<String>| f.push(Fact { level, code, text, example });
    match a.excel_open {
        ExcelOpen::Garbled => {
            let sample = l.table.rows.iter().flatten().find(|s| !s.is_ascii()).map(|s| {
                let s = cut(s, 16);
                format!("{s} → {}", garble(&s))
            });
            let why = if l.encoding == Encoding::Mixed {
                "한 파일 안에 두 가지 글자 저장 방식이 섞여 있어서"
            } else {
                "요즘 방식(UTF-8)으로 저장됐지만 엑셀이 알아보는 표시가 없어서"
            };
            push(Level::Bad, "garbled", format!("{why}, 엑셀에서 바로 열면 한글이 깨져 보여요"), sample);
        }
        ExcelOpen::OneColumn => push(
            Level::Bad,
            "one-column",
            format!(
                "칸이 {}로 나뉜 파일이라, 엑셀에서 바로 열면 한 줄이 A열 한 칸에 몰려 보여요",
                csv::delimiter_name(l.delimiter)
            ),
            None,
        ),
        ExcelOpen::Fine => {}
    }
    if l.encoding == Encoding::Cp949 && l.non_ascii {
        push(
            Level::Info,
            "legacy-encoding",
            String::from(
                "옛 윈도우 방식(CP949)으로 저장된 파일이에요. 윈도우 엑셀에서는 한글이 보이지만, 맥이나 웹 서비스에 올리면 깨질 수 있어요",
            ),
            None,
        );
    }
    if l.errors > 0 {
        let at = l.first_error_line.map(|n| format!(" (처음 나오는 곳: {}번째 줄)", commas(n))).unwrap_or_default();
        push(
            Level::Warn,
            "damaged",
            format!(
                "읽을 수 없는 글자가 {}군데 있어서 �로 표시했어요{at}. 원래 파일이 손상됐거나 저장 방식이 섞였을 수 있어요",
                commas(l.errors)
            ),
            None,
        );
    }
    for change in Change::ALL {
        if !change.is_harmful() {
            continue;
        }
        let n = a.totals[change as usize];
        if n == 0 {
            continue;
        }
        let mut cols: Vec<&Column> = a.columns.iter().filter(|c| c.changes[change as usize] > 0).collect();
        cols.sort_by_key(|c| core::cmp::Reverse(c.changes[change as usize]));
        let ex = cols.first().and_then(|c| c.examples.iter().find(|e| e.change == change)).map(|e| match &e.shown {
            Some(s) => format!("{} → {s}", e.value),
            None => e.value.clone(),
        });
        let level = match change {
            Change::Rounded | Change::Bool | Change::Time => Level::Warn,
            _ => Level::Bad,
        };
        let mut text = format!("{}칸: {} ({})", commas(n), change.describe_ko(), labels(&cols));
        if change == Change::Formula && st.target.is_csv() {
            text.push_str(if st.formula_guard {
                ". 받을 CSV에는 앞에 '를 붙여 글자로 보이게 해요"
            } else {
                ". 받을 CSV에서도 그대로예요. '수식 실행 막기'를 켜면 앞에 '를 붙여요"
            });
        }
        push(level, change.code(), text, ex);
    }
    if a.ragged_count > 0 {
        let ex = a.ragged.first().map(|&(r, n)| format!("{}행은 {}칸, 대부분은 {}칸", commas(r), n, a.width));
        push(
            Level::Warn,
            "ragged",
            format!("칸 수가 다른 줄이 {}개 있어요. 칸이 밀려 보일 수 있어요", commas(a.ragged_count)),
            ex,
        );
    }
    let irr = l.table.irregular;
    let quotes = irr.quote_in_unquoted + irr.text_after_quote + irr.unterminated_quote;
    if quotes > 0 {
        push(
            Level::Warn,
            "quotes",
            format!(
                "따옴표(\")가 짝이 맞지 않는 곳이 {}군데 있어요. 읽을 수 있는 만큼 읽었으니 미리보기를 확인해 주세요",
                commas(quotes)
            ),
            None,
        );
    }
    if a.rows > ooxml::MAX_ROWS {
        push(
            Level::Bad,
            "too-many-rows",
            format!(
                "행이 {}개라 엑셀 한 시트(최대 {}행)에 다 들어가지 않아요. 엑셀 파일로 받으면 시트를 나눠 모두 담아요",
                commas(a.rows),
                commas(ooxml::MAX_ROWS)
            ),
            None,
        );
    }
    if a.max_width > ooxml::MAX_COLS {
        push(
            Level::Bad,
            "too-many-cols",
            format!(
                "열이 {}개라 엑셀 한도({}열)를 넘어요. 넘는 칸은 엑셀에 들어가지 않아요",
                commas(a.max_width),
                commas(ooxml::MAX_COLS)
            ),
            None,
        );
    }
    if a.decomposed > 0 {
        let text = if st.nfc {
            format!(
                "맥에서 만든 한글처럼 자음·모음이 따로 저장된 칸이 {}개 있어요. 받을 파일에서는 합쳐서 저장해요(검색·정렬이 제대로 돼요)",
                commas(a.decomposed)
            )
        } else {
            format!(
                "맥에서 만든 한글처럼 자음·모음이 따로 저장된 칸이 {}개 있어요. 엑셀에서 검색·정렬이 어긋날 수 있어요",
                commas(a.decomposed)
            )
        };
        push(Level::Info, "decomposed", text, first_decomposed);
    }
    if a.spaces > 0 {
        let text = if st.trim {
            format!("앞뒤에 빈칸이 붙은 칸이 {}개 있어요. 받을 파일에서는 빈칸을 지워요", commas(a.spaces))
        } else {
            format!("앞뒤에 빈칸이 붙은 칸이 {}개 있어요. 같은 값끼리 찾기·비교가 어긋날 수 있어요", commas(a.spaces))
        };
        push(Level::Info, "spaces", text, first_space);
    }
    if st.target == Target::LegacyCsv && a.unmappable_count > 0 {
        let mut seen: Vec<&str> = Vec::new();
        for u in &a.unmappable {
            if !seen.contains(&u.text.as_str()) && seen.len() < 8 {
                seen.push(&u.text);
            }
        }
        let how = match st.fallback {
            hanenc::cp949::Fallback::Similar => "비슷한 글자(없으면 ?)로 바꿔요",
            hanenc::cp949::Fallback::Question => "?로 바꿔요",
            hanenc::cp949::Fallback::Drop => "빼고 저장해요",
            hanenc::cp949::Fallback::NumericRef => "&#번호; 꼴로 적어요",
        };
        push(
            Level::Warn,
            "unmappable",
            format!(
                "옛 방식에 없는 글자가 {}칸에 {}개 있어요({}). 옛 프로그램용 CSV에서는 {how}",
                commas(a.unmappable_cells),
                commas(a.unmappable_count),
                seen.join(" ")
            ),
            a.unmappable.first().map(|u| format!("{} → {}", u.text, u.replacement)),
        );
    }
    if st.target == Target::LegacyCsv && a.beyond_ksx1001 > 0 {
        push(
            Level::Info,
            "beyond-ksx1001",
            format!(
                "아주 오래된 프로그램(EUC-KR만 아는 곳)에서는 '똠', '햏' 같은 드문 글자가 있는 {}칸이 깨질 수 있어요",
                commas(a.beyond_ksx1001)
            ),
            None,
        );
    }
    f.sort_by_key(|x| x.level);
    f
}

fn preview(l: &Loaded, a: &Analysis, st: &Settings, garbled: bool) -> Vec<PreviewRow> {
    let hr = l.header_rows();
    let mut out = Vec::new();
    for (r, row) in l.table.rows.iter().enumerate().take(st.preview_rows) {
        let mut p =
            PreviewRow { row: r + 1, cells: Vec::new(), before: Vec::new(), codes: Vec::new(), after: Vec::new() };
        for s in row {
            p.cells.push(cut(s, 200));
            let (mut before, mut code) = (None, None);
            if !s.is_empty() {
                if garbled && !s.is_ascii() {
                    before = Some(cut(&garble(s), 200));
                    code = Some("garbled");
                } else if r >= hr {
                    let (change, shown) = excel::reading(s);
                    if change.is_harmful() {
                        code = Some(change.code());
                        before = shown;
                    }
                }
            }
            p.before.push(before);
            p.codes.push(code);
            let mut after = output_value(s, st).into_owned();
            if st.target == Target::LegacyCsv && !after.is_ascii() {
                after = crate::legacy_value(&after, st.fallback, |_, _| {});
            }
            p.after.push((after != *s).then(|| cut(&after, 200)));
        }
        out.push(p);
    }
    let _ = a;
    out
}

fn change_counts(c: &[usize; 12]) -> String {
    let mut o = Obj::new();
    for k in Change::ALL {
        if c[k as usize] > 0 {
            o = o.num(k.code(), c[k as usize]);
        }
    }
    o.end()
}

impl Analysis {
    /// The analysis as JSON (with the file facts of `l`).
    pub fn to_json(&self, l: &Loaded) -> String {
        let d = &l.detection;
        let file = Obj::new()
            .str("name", &l.name)
            .num("size", l.size)
            .str("encoding", l.encoding.name())
            .str("detected", d.encoding.name())
            .str(
                "confidence",
                match d.confidence {
                    hanenc::Confidence::Low => "low",
                    hanenc::Confidence::Medium => "medium",
                    hanenc::Confidence::High => "high",
                    hanenc::Confidence::Certain => "certain",
                },
            )
            .opt_str("alternative", d.alternative.map(Encoding::name))
            .str("reason", &format!("{:?}", d.reason))
            .bool("encoding_forced", l.encoding_forced)
            .bool("bom", l.bom)
            .num("errors", l.errors)
            .opt_num("first_error_line", l.first_error_line)
            .str("delimiter", &String::from(l.delimiter as char))
            .str("delimiter_name", csv::delimiter_name(l.delimiter))
            .bool("delimiter_forced", l.delimiter_forced)
            .bool("header", l.header)
            .bool("header_forced", l.header_forced)
            .raw(
                "line_ends",
                &Obj::new().num("crlf", l.line_ends.crlf).num("lf", l.line_ends.lf).num("cr", l.line_ends.cr).end(),
            )
            .raw(
                "irregular",
                &Obj::new()
                    .num("quote_in_unquoted", l.table.irregular.quote_in_unquoted)
                    .num("text_after_quote", l.table.irregular.text_after_quote)
                    .num("unterminated_quote", l.table.irregular.unterminated_quote)
                    .num("bare_cr", l.table.irregular.bare_cr)
                    .end(),
            )
            .end();
        let columns = json::array(self.columns.iter().map(|c| {
            Obj::new()
                .num("index", c.index)
                .str("letter", &c.letter)
                .str("name", &c.name)
                .str("label", &c.label())
                .num("filled", c.filled)
                .raw("changes", &change_counts(&c.changes))
                .bool("text", c.text)
                .str("reason", c.reason.code())
                .raw(
                    "examples",
                    &json::array(c.examples.iter().map(|e| {
                        Obj::new()
                            .str("change", e.change.code())
                            .num("row", e.row)
                            .str("value", &e.value)
                            .opt_str("shown", e.shown.as_deref())
                            .end()
                    })),
                )
                .end()
        }));
        let facts = json::array(self.facts.iter().map(|f| {
            Obj::new()
                .str("level", f.level.code())
                .str("code", f.code)
                .str("text", &f.text)
                .opt_str("example", f.example.as_deref())
                .end()
        }));
        let preview = json::array(self.preview.iter().map(|p| {
            let opt = |v: &Vec<Option<String>>| {
                json::array(v.iter().map(|x| x.as_deref().map_or_else(|| String::from("null"), json::string)))
            };
            Obj::new()
                .num("row", p.row)
                .raw("cells", &json::array(p.cells.iter().map(|s| json::string(s))))
                .raw("before", &opt(&p.before))
                .raw(
                    "codes",
                    &json::array(p.codes.iter().map(|c| c.map_or_else(|| String::from("null"), json::string))),
                )
                .raw("after", &opt(&p.after))
                .end()
        }));
        let unmap = json::array(self.unmappable.iter().map(|u| {
            Obj::new().num("row", u.row).num("col", u.col).str("text", &u.text).str("replacement", &u.replacement).end()
        }));
        Obj::new()
            .raw("file", &file)
            .str("headline", &self.headline)
            .str("excel_open", self.excel_open.code())
            .num("rows", self.rows)
            .num("header_rows", l.header_rows())
            .num("width", self.width)
            .num("max_width", self.max_width)
            .num("harmful", self.harmful())
            .raw("totals", &change_counts(&self.totals))
            .raw("ragged", &json::array(self.ragged.iter().map(|&(r, n)| format!("[{r},{n}]"))))
            .num("ragged_count", self.ragged_count)
            .num("blank_rows", self.blank_rows)
            .num("spaces", self.spaces)
            .num("multiline", self.multiline)
            .num("decomposed", self.decomposed)
            .num("unmappable_count", self.unmappable_count)
            .num("unmappable_cells", self.unmappable_cells)
            .num("beyond_ksx1001", self.beyond_ksx1001)
            .raw("unmappable", &unmap)
            .raw("facts", &facts)
            .raw("columns", &columns)
            .raw("preview", &preview)
            .end()
    }
}
