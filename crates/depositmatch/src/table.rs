//! Finding the header row and the columns of a statement and a roster, and reading
//! deposits and people out of them.

use crate::norm::{self, norm};
use crate::read::{Book, Cell, Kind};
use crate::{Error, Options};

/// Rows looked at when finding the header row.
const HEADER_LOOK: usize = 40;
/// Rows a preview shows.
pub const PREVIEW_ROWS: usize = 8;

/// A column choice in the options: found automatically, none, or this column (0-based).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColOpt {
    /// Find it from the header words.
    #[default]
    Auto,
    /// There is no such column.
    None,
    /// This column.
    Col(usize),
}

/// Where the columns of a statement are (0-based).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatementCols {
    /// Date (or date and time).
    pub date: Option<usize>,
    /// Time, joined to the date.
    pub time: Option<usize>,
    /// Deposit amount.
    pub inc: Option<usize>,
    /// Withdrawal amount.
    pub out: Option<usize>,
    /// Signed amount (when there are no deposit/withdrawal columns).
    pub amount: Option<usize>,
    /// 입금/출금 kind, used with `amount`.
    pub kind: Option<usize>,
    /// Who sent it.
    pub who: Option<usize>,
    /// A second text where names are looked for.
    pub memo: Option<usize>,
}

/// Options for one statement.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatementOpts {
    /// Sheet index.
    pub sheet: Option<usize>,
    /// Header row, 1-based as Excel shows it.
    pub header: Option<usize>,
    /// Column choices: date, time, in, out, amount, kind, who, memo.
    pub cols: [ColOpt; 8],
}

/// Options for one roster.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RosterOpts {
    /// Sheet index.
    pub sheet: Option<usize>,
    /// Header row, 1-based; `Some(0)` = there is no header row.
    pub header: Option<usize>,
    /// Name column.
    pub name: ColOpt,
    /// Amount column.
    pub amount: ColOpt,
    /// Alias columns (`None` = find them).
    pub alias: Option<Vec<usize>>,
}

/// One deposit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deposit {
    /// Statement row, 1-based as Excel shows it.
    pub row: usize,
    /// `YYYY-MM-DD` or `YYYY-MM-DD HH:MM[:SS]`.
    pub date: String,
    /// Who sent it, as written.
    pub who: String,
    /// The memo, as written.
    pub memo: String,
    /// Amount in won.
    pub amount: i64,
}

/// A statement read from a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Statement {
    /// File kind.
    pub kind: Kind,
    /// Text encoding (text and HTML files).
    pub encoding: Option<&'static str>,
    /// Sheet names.
    pub sheets: Vec<String>,
    /// Sheet read.
    pub sheet: usize,
    /// Header row, 0-based.
    pub header: usize,
    /// The header row's texts.
    pub names: Vec<String>,
    /// Column roles.
    pub cols: StatementCols,
    /// Non-empty rows below the header.
    pub rows: usize,
    /// First rows below the header, as shown.
    pub preview: Vec<Vec<String>>,
    /// Deposits in statement order.
    pub deposits: Vec<Deposit>,
    /// Withdrawal rows counted.
    pub withdrawals: usize,
    /// Rows below the header that are neither (totals, blanks, rows without a date).
    pub skipped: usize,
    /// First and last date of the rows with a date.
    pub period: Option<(String, String)>,
    /// Sum of the deposits.
    pub in_total: i64,
}

/// Where the columns of a roster are (0-based).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RosterCols {
    /// Name.
    pub name: Option<usize>,
    /// Amount due.
    pub amount: Option<usize>,
    /// Depositor names.
    pub alias: Vec<usize>,
    /// Every other column with a header or a value.
    pub extra: Vec<usize>,
}

/// A person on the roster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// Roster row, 1-based.
    pub row: usize,
    /// Name as written.
    pub name: String,
    /// Depositor names (parents, the name the bank shows).
    pub aliases: Vec<String>,
    /// The other columns' values, in `RosterCols::extra` order.
    pub extra: Vec<String>,
    /// Amount due, if known.
    pub due: Option<i64>,
    /// What the amount cell says when it is no amount (`3만원`, `면제`): `due` is unknown then.
    pub due_text: Option<String>,
}

/// A roster read from a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Roster {
    /// File kind.
    pub kind: Kind,
    /// Text encoding (text and HTML files).
    pub encoding: Option<&'static str>,
    /// Sheet names.
    pub sheets: Vec<String>,
    /// Sheet read.
    pub sheet: usize,
    /// Header row, 0-based, if any.
    pub header: Option<usize>,
    /// First row that can hold a person, 0-based: below the header, or below the titles.
    pub first: usize,
    /// Column names: the header row's texts, or column letters.
    pub names: Vec<String>,
    /// Column roles.
    pub cols: RosterCols,
    /// Non-empty rows below the header.
    pub rows: usize,
    /// First rows below the header, as shown.
    pub preview: Vec<Vec<String>>,
    /// People in roster order.
    pub people: Vec<Person>,
    /// The amount option, when it gave anyone their due.
    pub amount: Option<i64>,
    /// Names held by more than one person, with their rows.
    pub duplicates: Vec<(String, Vec<usize>)>,
    /// The sheet's rows as shown (for the roster with learned depositor names).
    pub grid: Vec<Vec<Cell>>,
}

// ---------- values ----------

fn fold_digits(s: &str) -> String {
    s.chars()
        .map(|c| match c as u32 {
            0xFF10..=0xFF19 => char::from_u32(c as u32 - 0xFF10 + 0x30).unwrap_or(c),
            0x2212 | 0xFF0D => '-',
            _ => c,
        })
        .collect()
}

/// An amount in won from a cell: a number cell, or text with `,` `원` `₩` `+` and spaces;
/// `(1,000)`, `-1,000` and `△1,000` are negative.
pub fn amount(cell: &Cell) -> Option<i64> {
    if cell.date.is_none()
        && let Some(n) = cell.num
    {
        return if n.is_finite() && n.abs() < 1e15 { Some(n.round() as i64) } else { None };
    }
    amount_text(&cell.text)
}

/// [`amount`] of a text.
pub fn amount_text(s: &str) -> Option<i64> {
    let t: String = fold_digits(s)
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, ',' | '원' | '₩' | '￦' | '\\' | '＼' | '"' | '\''))
        .collect();
    let mut t = t.as_str();
    let mut neg = false;
    if let Some(x) = t.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        neg = true;
        t = x;
    }
    if let Some(x) = t.strip_prefix('-').or_else(|| t.strip_prefix('△')).or_else(|| t.strip_prefix('▲')) {
        neg = !neg;
        t = x;
    } else if let Some(x) = t.strip_prefix('+') {
        t = x;
    }
    if t.is_empty() || t.len() > 18 || !t.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    if t.bytes().filter(|&b| b == b'.').count() > 1 || t.starts_with('.') || t.ends_with('.') {
        return None;
    }
    let v: f64 = t.parse().ok()?;
    let v = v.round() as i64;
    Some(if neg { -v } else { v })
}

fn digit_groups(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in fold_digits(s).chars() {
        if c.is_ascii_digit() {
            cur.push(c);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn ymd_ok(y: u32, m: u32, d: u32) -> bool {
    (1990..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d)
}

fn civil(serial: i64) -> (i64, u32, u32) {
    // Excel 1900 system: serial 25569 = 1970-01-01 (dates after 1900-03-01)
    let z = serial - 25569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn time_of(groups: &[String]) -> Option<String> {
    let num = |s: &String| s.parse::<u32>().ok();
    match groups {
        [hms] if hms.len() == 6 => {
            let (h, m, s) = (num(&hms[..2].into())?, num(&hms[2..4].into())?, num(&hms[4..].into())?);
            (h < 24 && m < 60 && s < 60).then(|| format!("{h:02}:{m:02}:{s:02}"))
        }
        [hm] if hm.len() == 4 => {
            let (h, m) = (num(&hm[..2].into())?, num(&hm[2..].into())?);
            (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
        }
        [h, m] => {
            let (h, m) = (num(h)?, num(m)?);
            (h < 24 && m < 60 && m < 100).then(|| format!("{h:02}:{m:02}"))
        }
        [h, m, s, ..] => {
            let (h, m, s) = (num(h)?, num(m)?, num(s)?);
            (h < 24 && m < 60 && s < 60).then(|| format!("{h:02}:{m:02}:{s:02}"))
        }
        _ => None,
    }
}

/// A date (and time) from a cell: a date cell, `2026.03.05 14:22:10`, `2026-03-05`,
/// `2026/03/05`, `20260305`, `2026년 3월 5일`, `26.03.05`, or an Excel serial number.
pub fn date(cell: &Cell) -> Option<String> {
    if let Some(iso) = &cell.date {
        let (d, t) = match iso.split_once('T') {
            Some((d, t)) => (d, Some(t)),
            None => (iso.as_str(), None),
        };
        if d.len() == 10 && ymd_ok(d[..4].parse().ok()?, d[5..7].parse().ok()?, d[8..].parse().ok()?) {
            return Some(match t {
                Some(t) => format!("{d} {t}"),
                None => String::from(d),
            });
        }
        return None;
    }
    let g = digit_groups(&cell.text);
    let num = |s: &String| s.parse::<u32>().ok();
    // yyyymmdd[hhmmss]
    if let Some(first) = g.first()
        && (first.len() == 8 || first.len() == 14)
    {
        let (y, m, d) = (num(&first[..4].into())?, num(&first[4..6].into())?, num(&first[6..8].into())?);
        if !ymd_ok(y, m, d) {
            return None;
        }
        let t = if first.len() == 14 { time_of(&[first[8..].into()]) } else { time_of(&g[1..]) };
        return Some(match t {
            Some(t) => format!("{y:04}-{m:02}-{d:02} {t}"),
            None => format!("{y:04}-{m:02}-{d:02}"),
        });
    }
    if g.len() >= 3 && (g[0].len() == 4 || g[0].len() == 2) && g[1].len() <= 2 && g[2].len() <= 2 {
        let y = num(&g[0])? + if g[0].len() == 2 { 2000 } else { 0 };
        let (m, d) = (num(&g[1])?, num(&g[2])?);
        if !ymd_ok(y, m, d) {
            return None;
        }
        return Some(match time_of(&g[3..]) {
            Some(t) => format!("{y:04}-{m:02}-{d:02} {t}"),
            None => format!("{y:04}-{m:02}-{d:02}"),
        });
    }
    // a bare serial number in a date column
    if let Some(n) = cell.num
        && g.len() <= 2
        && (30000.0..80000.0).contains(&n)
    {
        let (y, m, d) = civil(n.floor() as i64);
        let secs = ((n - n.floor()) * 86400.0).round() as u32;
        let base = format!("{y:04}-{m:02}-{d:02}");
        return Some(if secs > 0 && secs < 86400 {
            format!("{base} {:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
        } else {
            base
        });
    }
    None
}

fn time_cell(cell: &Cell) -> Option<String> {
    if let Some(iso) = &cell.date {
        return iso.split_once('T').map(|(_, t)| String::from(t));
    }
    if let Some(n) = cell.num
        && (0.0..1.0).contains(&n)
        && cell.text.contains(':')
    {
        let secs = (n * 86400.0).round() as u32;
        return Some(format!("{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60));
    }
    time_of(&digit_groups(&cell.text))
}

// ---------- header words ----------

/// Statement column roles, in `StatementOpts::cols` order.
pub const STATEMENT_ROLES: [&str; 8] = ["date", "time", "in", "out", "amount", "kind", "who", "memo"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SRole {
    Date,
    Time,
    In,
    Out,
    Amount,
    Kind,
    Who,
    Memo,
    Balance,
}

const WHO_WORDS: [&str; 15] = [
    "보낸분",
    "받는분",
    "의뢰인",
    "수취인",
    "입금자",
    "입금인",
    "상대방",
    "예금주",
    "거래처",
    "기재내용",
    "내용",
    "거래내용",
    "거래기록사항",
    "표시내용",
    "적요",
];

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn s_role(h: &str) -> Option<(SRole, usize)> {
    let h = squash(h);
    if h.is_empty() || h.chars().count() > 16 {
        return None;
    }
    let has = |w: &str| h.contains(w);
    if has("입금자") || has("입금인") || has("입금처") {
        return Some((SRole::Who, if has("입금자") { 4 } else { 5 }));
    }
    if has("잔액") || has("잔고") {
        return Some((SRole::Balance, 0));
    }
    if has("구분") {
        return Some((SRole::Kind, 0));
    }
    if ["거래일시", "거래일자", "거래일", "거래날짜", "일시", "일자", "날짜"].iter().any(|w| has(w))
    {
        return Some((SRole::Date, 0));
    }
    if ["거래시간", "시간", "시각"].iter().any(|w| has(w)) {
        return Some((SRole::Time, 0));
    }
    if has("메모") || has("비고") {
        return Some((SRole::Memo, usize::from(!has("메모"))));
    }
    if has("입금") || has("맡기신") || has("받은금액") {
        return Some((SRole::In, 0));
    }
    if has("출금") || has("찾으신") || has("지급") || has("보낸금액") {
        return Some((SRole::Out, 0));
    }
    if has("금액") {
        return Some((SRole::Amount, usize::from(!has("거래금액"))));
    }
    WHO_WORDS.iter().position(|w| has(w)).map(|i| (SRole::Who, i))
}

const ALIAS_WORDS: [&str; 10] =
    ["입금자", "입금인", "보호자", "학부모", "부모", "예금주", "보내는분", "별칭", "통장표시", "통장이름"];
const NAME_WORDS: [&str; 11] =
    ["이름", "성함", "회원명", "학생명", "고객명", "거래처명", "업체명", "회사명", "아동명", "원아명", "선수명"];
/// Name headings that people's names hold too (박상호, 성명희): only as a word of their own.
const NAME_WORDS_ALONE: [&str; 2] = ["성명", "상호"];
/// Headings of names that stand in other cells as well (`구분` = 원생): only as a word of their
/// own, over a column of different values.
const WEAK_NAME_WORDS: [&str; 15] = [
    "원생",
    "주문자",
    "구매자",
    "참가자",
    "신청자",
    "학생",
    "회원",
    "선수",
    "닉네임",
    "팀명",
    "거래처",
    "업체",
    "호수",
    "동호수",
    "세대",
];
const AMOUNT_WORDS: [&str; 27] = [
    "금액",
    "회비",
    "수강료",
    "교육비",
    "원비",
    "학원비",
    "참가비",
    "결제금액",
    "주문금액",
    "입금액",
    "납부액",
    "청구액",
    "낼돈",
    "받을돈",
    "총액",
    "합계",
    "등록비",
    "관리비",
    "레슨비",
    "수업료",
    "이용료",
    "사용료",
    "임대료",
    "월세",
    "납부금",
    "납입금",
    "분담금",
];

/// Endings of other headings of dues (`관리비`, `이용료`, `월세`, `3월분`), taken only over amounts.
const DUE_ENDINGS: [&str; 12] = ["비", "료", "금", "액", "돈", "세", "대", "값", "가격", "단가", "월", "분"];
/// What a sheet is called (`회원 명단`, `회비 납부 현황`, `이름순`), not a column.
const TITLE_WORDS: [&str; 8] = ["명단", "명부", "목록", "현황", "출석부", "이름순", "성명순", "가나다순"];
/// Columns about a person or a due that hold neither: `보호자 연락처`, `회원 구분`, `회비납부여부`.
const OTHER_WORDS: [&str; 17] = [
    "관계",
    "연락",
    "전화",
    "번호",
    "휴대",
    "핸드폰",
    "주소",
    "메일",
    "생년",
    "생일",
    "계좌",
    "은행",
    "여부",
    "상태",
    "확인",
    "구분",
    "등급",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RRole {
    Name,
    WeakName,
    Alias,
    Amount,
    /// An amount word somewhere in the heading (`회비 납부`, `회비 면제`).
    WeakAmount,
}

/// Whether a heading holds `w` as a word of its own: `상호`, `거래처 상호`, `상호(법인명)`, `성 명`,
/// `학생성명`, `주문자명`, but not `박상호`, `김 상호`, `성명희` or `구매자ID`.
fn own_word(h: &str, w: &str) -> bool {
    let mut words: Vec<&str> = h.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    let spaced = squash(h);
    if words.iter().all(|x| x.chars().count() == 1) {
        words = vec![&spaced];
    }
    words.iter().enumerate().any(|(i, x)| {
        x.match_indices(w).any(|(at, _)| {
            let before = if at > 0 { &x[..at] } else { i.checked_sub(1).map_or("", |i| words[i]) };
            let surname = before.chars().count() == 1 || norm::DOUBLE_SURNAMES.contains(&before);
            !surname && ["", "명", "이름", "성명"].contains(&&x[at + w.len()..])
        })
    })
}

fn r_role(heading: &str) -> Option<RRole> {
    let h = squash(heading);
    let has = |words: &[&str]| words.iter().any(|w| h.contains(w));
    if h.is_empty() || h.chars().count() > 16 || has(&OTHER_WORDS) {
        return None;
    }
    // at the end (`학부모회비`, `3월 회비`) or before a unit or a month (`회비(원)`, `회비 3월`)
    let due = |w: &&str| h.match_indices(*w).any(|(i, _)| !h[i + w.len()..].starts_with(norm::is_syllable));
    if AMOUNT_WORDS.iter().any(due) {
        return Some(RRole::Amount);
    }
    if has(&ALIAS_WORDS) {
        return Some(RRole::Alias);
    }
    if !has(&TITLE_WORDS) {
        if has(&NAME_WORDS) || NAME_WORDS_ALONE.iter().any(|w| own_word(heading, w)) {
            return Some(RRole::Name);
        }
        if WEAK_NAME_WORDS.iter().any(|w| own_word(heading, w)) {
            return Some(RRole::WeakName);
        }
    }
    has(&AMOUNT_WORDS).then_some(RRole::WeakAmount)
}

fn texts(row: &[Cell]) -> Vec<String> {
    row.iter().map(|c| c.text.clone()).collect()
}

fn cell<'a>(rows: &'a [Vec<Cell>], r: usize, c: Option<usize>) -> Option<&'a Cell> {
    rows.get(r)?.get(c?)
}

fn empty_row(r: &[Cell]) -> bool {
    r.iter().all(|c| c.text.is_empty())
}

fn opt_col(o: ColOpt, found: Option<usize>, width: usize) -> Option<usize> {
    match o {
        ColOpt::Auto => found,
        ColOpt::None => None,
        ColOpt::Col(c) => (c < width.max(c + 1)).then_some(c),
    }
}

fn pick_sheet<T>(
    book: &Book,
    want: Option<usize>,
    try_one: impl Fn(&[Vec<Cell>]) -> Option<T>,
) -> Result<(usize, Option<T>), Error> {
    if book.sheets.is_empty() {
        return Err(Error::new("not_table", "파일에 시트가 없어요."));
    }
    if let Some(i) = want {
        if i >= book.sheets.len() {
            let msg = format!("{}번째 시트가 없어요. 이 파일의 시트는 {}개예요.", i + 1, book.sheets.len());
            return Err(Error::new("sheet", &msg));
        }
        return Ok((i, try_one(&book.sheets[i].rows)));
    }
    let order: Vec<usize> = (0..book.sheets.len())
        .filter(|&i| !book.sheets[i].hidden)
        .chain((0..book.sheets.len()).filter(|&i| book.sheets[i].hidden))
        .collect();
    for &i in &order {
        if let Some(t) = try_one(&book.sheets[i].rows) {
            return Ok((i, Some(t)));
        }
    }
    Ok((order[0], None))
}

fn no_columns(book: &Book, sheet: usize, message: &str) -> Error {
    let rows = &book.sheets[sheet].rows;
    Error::new("no_columns", message).with_sheet(book, sheet, rows.iter().take(12).map(|r| texts(r)).collect())
}

// ---------- statement ----------

fn statement_header(rows: &[Vec<Cell>]) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    for (i, r) in rows.iter().take(HEADER_LOOK).enumerate() {
        let roles: Vec<SRole> = r.iter().filter_map(|c| s_role(&c.text).map(|x| x.0)).collect();
        let has = |x: SRole| roles.contains(&x);
        if !has(SRole::Date) || !(has(SRole::In) || has(SRole::Amount)) {
            continue;
        }
        let mut distinct = roles.clone();
        distinct.sort_by_key(|r| *r as u8);
        distinct.dedup();
        if best.is_none_or(|(_, n)| distinct.len() > n) {
            best = Some((i, distinct.len()));
        }
    }
    best.map(|(i, _)| i)
}

/// Read a statement.
pub fn statement(book: &Book, o: &StatementOpts) -> Result<Statement, Error> {
    let (sheet, found) = pick_sheet(book, o.sheet, |rows| statement_header(rows))?;
    let rows = &book.sheets[sheet].rows;
    let header = match o.header {
        Some(h) if h >= 1 && h <= rows.len() => h - 1,
        Some(_) => return Err(no_columns(book, sheet, "고른 머리글 줄이 표에 없어요.")),
        None => match found {
            Some(h) => h,
            None => {
                return Err(no_columns(
                    book,
                    sheet,
                    "거래내역에서 날짜·입금액 열을 찾지 못했어요. 머리글 줄과 열을 직접 골라 주세요.",
                ));
            }
        },
    };
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let head = &rows[header];
    let mut best: [Option<(usize, usize)>; 9] = [None; 9];
    let mut who_cands: Vec<(usize, usize)> = Vec::new();
    for (c, cl) in head.iter().enumerate() {
        if let Some((role, pri)) = s_role(&cl.text) {
            if role == SRole::Who {
                who_cands.push((pri, c));
            }
            let slot = &mut best[role as usize];
            if slot.is_none_or(|(p, _)| pri < p) {
                *slot = Some((pri, c));
            }
        }
    }
    let f = |r: SRole| best[r as usize].map(|x| x.1);
    let mut cols = StatementCols {
        date: opt_col(o.cols[0], f(SRole::Date), width),
        time: opt_col(o.cols[1], f(SRole::Time), width),
        inc: opt_col(o.cols[2], f(SRole::In), width),
        out: opt_col(o.cols[3], f(SRole::Out), width),
        amount: opt_col(o.cols[4], f(SRole::Amount), width),
        kind: opt_col(o.cols[5], f(SRole::Kind), width),
        who: None,
        memo: opt_col(o.cols[7], f(SRole::Memo), width),
    };
    if cols.inc.is_some() && o.cols[4] == ColOpt::Auto {
        cols.amount = None;
    }
    if cols.date.is_none() || (cols.inc.is_none() && cols.amount.is_none()) {
        return Err(no_columns(book, sheet, "거래내역에서 날짜·입금액 열을 찾지 못했어요. 열을 직접 골라 주세요."));
    }
    // rows
    let mut deposits = Vec::new();
    let (mut withdrawals, mut skipped, mut in_total, mut nonempty) = (0, 0, 0i64, 0);
    let mut period: Option<(String, String)> = None;
    let mut dep_rows: Vec<usize> = Vec::new();
    for (r, row) in rows.iter().enumerate().skip(header + 1) {
        if empty_row(row) {
            continue;
        }
        nonempty += 1;
        let Some(mut d) = cell(rows, r, cols.date).and_then(date) else {
            skipped += 1;
            continue;
        };
        if !d.contains(' ')
            && let Some(t) = cell(rows, r, cols.time).and_then(time_cell)
        {
            d = format!("{d} {t}");
        }
        let money = |c: Option<usize>| cell(rows, r, c).and_then(amount).unwrap_or(0);
        let (dep, wd) = if cols.inc.is_some() {
            let (i, w) = (money(cols.inc), money(cols.out));
            if i > 0 { (Some(i), false) } else { (None, w != 0) }
        } else {
            let a = money(cols.amount);
            let k = cell(rows, r, cols.kind).map(|c| squash(&c.text)).unwrap_or_default();
            if k.contains("입금") && a != 0 {
                (Some(a.abs()), false)
            } else if k.contains("출금") || k.contains("지급") {
                (None, a != 0)
            } else if a > 0 {
                (Some(a), false)
            } else {
                (None, a < 0)
            }
        };
        let day = String::from(&d[..10]);
        match dep {
            Some(a) => {
                in_total += a;
                dep_rows.push(r);
                deposits.push(Deposit { row: r + 1, date: d, who: String::new(), memo: String::new(), amount: a });
            }
            None if wd => withdrawals += 1,
            None => {
                skipped += 1;
                continue;
            }
        }
        period = Some(match period {
            None => (day.clone(), day),
            Some((a, b)) => (a.min(day.clone()), b.max(day)),
        });
    }
    // the depositor column: by header priority, but a column of few distinct values among
    // the deposits (적요 = 타행이체/인터넷) loses to one of many
    cols.who = match o.cols[6] {
        ColOpt::Auto => {
            who_cands.sort();
            let distinct = |c: usize| {
                let mut v: Vec<&str> =
                    dep_rows.iter().filter_map(|&r| cell(rows, r, Some(c))).map(|x| x.text.as_str()).collect();
                v.sort_unstable();
                v.dedup();
                v.len()
            };
            let few = (deposits.len() / 5).max(3);
            who_cands
                .iter()
                .find(|&&(_, c)| distinct(c) > few)
                .or(who_cands.first())
                .map(|&(_, c)| c)
                .filter(|&c| Some(c) != cols.memo)
        }
        other => opt_col(other, None, width),
    };
    for (d, &r) in deposits.iter_mut().zip(&dep_rows) {
        d.who = cell(rows, r, cols.who).map(|c| c.text.clone()).unwrap_or_default();
        d.memo = cell(rows, r, cols.memo).map(|c| c.text.clone()).unwrap_or_default();
    }
    let preview = rows.iter().skip(header + 1).filter(|r| !empty_row(r)).take(PREVIEW_ROWS).map(|r| texts(r)).collect();
    Ok(Statement {
        kind: book.kind,
        encoding: book.encoding,
        sheets: book.sheets.iter().map(|s| s.name.clone()).collect(),
        sheet,
        header,
        names: texts(head),
        cols,
        rows: nonempty,
        preview,
        deposits,
        withdrawals,
        skipped,
        period,
        in_total,
    })
}

// ---------- roster ----------

fn name_like(s: &str) -> bool {
    let n = norm(s);
    let len = n.chars().count();
    (1..=20).contains(&len) && !n.chars().all(|c| c.is_ascii_digit()) && amount_text(s).is_none()
}

/// An amount someone may owe: not a running number, a telephone number or a year of birth.
fn due_like(c: &Cell) -> bool {
    let owed = |a| (100..=100_000_000).contains(&a) && (a == 2000 || !(1900..=2100).contains(&a));
    !c.text.starts_with('0') && amount(c).is_some_and(owed)
}

/// The first 60 values of a column from a row on.
fn values(rows: &[Vec<Cell>], from: usize, c: usize) -> Vec<&Cell> {
    rows.iter().skip(from).filter_map(|r| r.get(c)).filter(|x| !x.text.is_empty()).take(60).collect()
}

/// Whether at least `tenths` in ten of the values pass.
fn share(v: &[&Cell], tenths: usize, f: impl Fn(&Cell) -> bool) -> bool {
    !v.is_empty() && v.iter().filter(|x| f(x)).count() * 10 >= v.len() * tenths
}

fn names_below(rows: &[Vec<Cell>], from: usize, c: usize) -> bool {
    share(&values(rows, from, c), 8, |x| name_like(&x.text))
}

/// Whether a column's values tell the rows apart, as names do and classes (`3반`) do not.
fn told_apart(rows: &[Vec<Cell>], from: usize, c: usize) -> bool {
    let v = values(rows, from, c);
    let mut texts: Vec<&str> = v.iter().map(|x| x.text.as_str()).collect();
    texts.sort_unstable();
    texts.dedup();
    texts.len() * 10 >= v.len() * 8
}

/// The header row among the first 20: the one with the most kinds of headings (name, depositor
/// name, due), for `회원 명단` and `담당자 이름 | 홍길동` above it hold a name word too. A due
/// heading counts over numbers only; a row with an amount in it is a person's.
fn roster_header(rows: &[Vec<Cell>]) -> Option<usize> {
    let mut best: Option<(usize, (usize, bool))> = None;
    for (i, r) in rows.iter().take(20).enumerate() {
        if r.iter().any(due_like) {
            continue;
        }
        // 원생 under someone's name is a value: names stand below a heading, in the first such
        // column or telling the rows apart
        let first = (0..r.len()).find(|&c| names_below(rows, i + 1, c));
        let heads = |c: usize| {
            names_below(rows, i + 1, c)
                && (first == Some(c) || told_apart(rows, i + 1, c))
                && !values(rows, i + 1, c).iter().any(|y| y.text == r[c].text)
        };
        let (mut name, mut plain, mut alias, mut due) = (false, false, false, false);
        for (c, x) in r.iter().enumerate() {
            match r_role(&x.text) {
                Some(RRole::Name) => (name, plain) = (true, true),
                Some(RRole::WeakName) => name |= heads(c),
                Some(RRole::Alias) => (alias, name) = (true, name || heads(c)),
                Some(RRole::Amount) => {
                    let digits = |y: &Cell| y.text.contains(|c: char| c.is_ascii_digit());
                    let above = rows[..i].iter().any(|r| r.get(c).is_some_and(due_like));
                    due |= !above && share(&values(rows, i + 1, c), 5, digits);
                }
                _ => {}
            }
        }
        let score = (usize::from(name) + usize::from(alias) + usize::from(due), plain);
        if (name || due) && best.is_none_or(|(_, b)| score > b) {
            best = Some((i, score));
        }
    }
    best.map(|(i, _)| i)
}

/// Rows above a list without a header that hold only its title: `회원 명단`, `3월 회비`.
fn titles(rows: &[Vec<Cell>]) -> usize {
    let title = |s: &str| {
        let after_digit = |w: &str| s.match_indices(w).any(|(i, _)| s[..i].ends_with(|c: char| c.is_ascii_digit()));
        TITLE_WORDS.iter().any(|w| squash(s).contains(w))
            || AMOUNT_WORDS.iter().any(|w| own_word(s, w))
            || after_digit("년")
            || after_digit("월")
    };
    let alone = |r: &Vec<Cell>| {
        let mut cells = r.iter().filter(|c| !c.text.is_empty());
        cells.next().is_none_or(|c| title(&c.text)) && cells.next().is_none()
    };
    rows.iter().take_while(|r| alone(r)).count()
}

/// Split a cell of depositor names: `,` `/` `·` `;` `|` or line breaks.
pub fn split_aliases(s: &str) -> Vec<String> {
    s.split([',', '/', '·', ';', '|', '\n', '\r', '，', '、'])
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(String::from)
        .collect()
}

/// Read a roster.
pub fn roster(book: &Book, o: &RosterOpts, amount_opt: Option<i64>) -> Result<Roster, Error> {
    let (sheet, found) = pick_sheet(book, o.sheet, |rows| roster_header(rows))?;
    let rows = &book.sheets[sheet].rows;
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let header = match o.header {
        Some(0) => None,
        Some(h) if h <= rows.len() => Some(h - 1),
        Some(_) => return Err(no_columns(book, sheet, "고른 머리글 줄이 명단에 없어요.")),
        None => found,
    };
    let first = header.map_or_else(|| titles(rows), |h| h + 1);
    let data: Vec<usize> = (first..rows.len()).filter(|&r| !empty_row(&rows[r])).collect();
    let mut names: Vec<String> = match header {
        Some(h) => texts(&rows[h]),
        None => Vec::new(),
    };
    names.resize(width, String::new());
    for (c, n) in names.iter_mut().enumerate() {
        if n.is_empty() {
            *n = format!("{}열", ooxml::col_name(c));
        }
    }
    let head: Vec<&str> = header.map_or_else(Vec::new, |h| rows[h].iter().map(|c| c.text.as_str()).collect());
    let roles: Vec<Option<RRole>> = head.iter().map(|h| r_role(h)).collect();
    let of = |r: RRole| (0..roles.len()).filter(|&c| roles[c] == Some(r)).collect::<Vec<usize>>();
    let most = |c: usize, tenths: usize, f: &dyn Fn(&Cell) -> bool| share(&values(rows, first, c), tenths, f);
    let mut cols = RosterCols { alias: of(RRole::Alias), ..RosterCols::default() };
    let rest: Vec<usize> = (0..width).filter(|c| !cols.alias.contains(c)).collect();
    // `반 | 학생 | 회비`: the names are where the values differ from row to row
    let names_in = |v: &[usize]| {
        let names: Vec<usize> = v.iter().copied().filter(|&c| names_below(rows, first, c)).collect();
        names.iter().copied().find(|&c| told_apart(rows, first, c)).or(names.first().copied())
    };
    let plain = of(RRole::Name);
    cols.name = names_in(&plain)
        .or(plain.first().copied())
        .or_else(|| names_in(&of(RRole::WeakName)))
        .or_else(|| names_in(&rest))
        .or_else(|| names_in(&cols.alias));
    cols.alias.retain(|&c| Some(c) != cols.name);
    // `회비납부여부 | 회비`: the dues are where the amounts are, and with none anywhere, where
    // the first plain heading says
    let due = of(RRole::Amount);
    let amounts = due.iter().copied().chain(of(RRole::WeakAmount)).find(|&c| most(c, 8, &|x| amount(x).is_some()));
    let other = || {
        let ends = |c: usize| head.get(c).is_some_and(|h| DUE_ENDINGS.iter().any(|w| squash(h).ends_with(w)));
        let v: Vec<usize> = rest.iter().copied().filter(|&c| Some(c) != cols.name && most(c, 5, &due_like)).collect();
        match header {
            None => v.first().copied(),
            // one such heading only: `1월 | 2월 | 3월` does not say which is owed
            Some(_) => v.iter().copied().find(|&c| ends(c)).filter(|_| v.iter().filter(|&&c| ends(c)).count() == 1),
        }
    };
    cols.amount = amounts.or(due.first().copied()).or_else(other);
    cols.name = opt_col(o.name, cols.name, width);
    cols.amount = opt_col(o.amount, cols.amount, width);
    if let Some(a) = &o.alias {
        cols.alias = a.iter().copied().filter(|&c| Some(c) != cols.name).collect();
    }
    let Some(name_col) = cols.name else {
        return Err(no_columns(book, sheet, "명단에서 이름 열을 찾지 못했어요. 이름 열을 직접 골라 주세요."));
    };
    cols.extra = (0..width)
        .filter(|&c| c != name_col && Some(c) != cols.amount && !cols.alias.contains(&c))
        .filter(|&c| {
            header.is_some_and(|h| rows[h].get(c).is_some_and(|x| !x.text.is_empty()))
                || data.iter().any(|&r| rows[r].get(c).is_some_and(|x| !x.text.is_empty()))
        })
        .collect();
    let mut people = Vec::new();
    let mut used_amount = false;
    for &r in &data {
        let name = rows[r].get(name_col).map(|c| c.text.trim().to_string()).unwrap_or_default();
        let key = norm(&name);
        if key.is_empty() || ["합계", "총계", "소계", "계", "합", "total", "sum"].contains(&key.as_str()) {
            continue;
        }
        // the header row again, as on every printed page
        if head.get(name_col).is_some_and(|h| *h == name) {
            continue;
        }
        let aliases = cols.alias.iter().filter_map(|&c| rows[r].get(c)).flat_map(|c| split_aliases(&c.text)).collect();
        let extra = cols.extra.iter().map(|&c| rows[r].get(c).map(|x| x.text.clone()).unwrap_or_default()).collect();
        let (due, due_text) = match cols.amount.and_then(|c| rows[r].get(c)).filter(|c| !c.text.is_empty()) {
            Some(c) => match amount(c).filter(|a| *a >= 0) {
                Some(a) => (Some(a), None),
                None => (None, Some(c.text.clone())),
            },
            None => {
                if amount_opt.is_some() {
                    used_amount = true;
                }
                (amount_opt, None)
            }
        };
        people.push(Person { row: r + 1, name, aliases, extra, due, due_text });
    }
    if people.is_empty() {
        return Err(Error::new("no_rows", "명단에 사람이 없어요.").with_sheet(
            book,
            sheet,
            rows.iter().take(12).map(|r| texts(r)).collect(),
        ));
    }
    let mut keys: Vec<(String, usize, usize)> =
        people.iter().enumerate().map(|(i, p)| (norm(&crate::matching::name_key(&p.name)), i, p.row)).collect();
    keys.sort();
    let mut duplicates: Vec<(String, Vec<usize>)> = Vec::new();
    let mut i = 0;
    while i < keys.len() {
        let j = (i..keys.len()).find(|&j| keys[j].0 != keys[i].0).unwrap_or(keys.len());
        if j - i >= 2 {
            let mut rs: Vec<usize> = keys[i..j].iter().map(|k| k.2).collect();
            rs.sort_unstable();
            duplicates.push((people[keys[i].1].name.clone(), rs));
        }
        i = j;
    }
    duplicates.sort_by_key(|d| d.1[0]);
    let preview = data.iter().take(PREVIEW_ROWS).map(|&r| texts(&rows[r])).collect();
    Ok(Roster {
        kind: book.kind,
        encoding: book.encoding,
        sheets: book.sheets.iter().map(|s| s.name.clone()).collect(),
        sheet,
        header,
        first,
        names,
        cols,
        rows: data.len(),
        preview,
        people,
        amount: if used_amount { amount_opt } else { None },
        duplicates,
        grid: rows.clone(),
    })
}

/// Parse a statement options object (`{"sheet","header","columns":{...}}`).
pub fn statement_opts(v: Option<&crate::json::Json>) -> StatementOpts {
    let mut o = StatementOpts::default();
    let Some(v) = v else { return o };
    o.sheet = v.get("sheet").and_then(crate::json::Json::as_i64).filter(|n| *n >= 0).map(|n| n as usize);
    o.header = v.get("header").and_then(crate::json::Json::as_i64).filter(|n| *n >= 1).map(|n| n as usize);
    if let Some(c) = v.get("columns") {
        for (i, role) in STATEMENT_ROLES.iter().enumerate() {
            o.cols[i] = col_opt(c.get(role));
        }
    }
    o
}

fn col_opt(v: Option<&crate::json::Json>) -> ColOpt {
    match v {
        None => ColOpt::Auto,
        Some(crate::json::Json::Null) => ColOpt::None,
        Some(x) => match x.as_i64() {
            Some(n) if n >= 0 => ColOpt::Col(n as usize),
            Some(_) => ColOpt::None,
            None => ColOpt::Auto,
        },
    }
}

/// Parse a roster options object (`{"sheet","header","columns":{"name","amount","alias":[...]}}`).
pub fn roster_opts(v: Option<&crate::json::Json>) -> RosterOpts {
    let mut o = RosterOpts::default();
    let Some(v) = v else { return o };
    o.sheet = v.get("sheet").and_then(crate::json::Json::as_i64).filter(|n| *n >= 0).map(|n| n as usize);
    o.header = v.get("header").and_then(crate::json::Json::as_i64).filter(|n| *n >= 0).map(|n| n as usize);
    if let Some(c) = v.get("columns") {
        o.name = col_opt(c.get("name"));
        o.amount = col_opt(c.get("amount"));
        o.alias = c.get("alias").map(|a| match a.as_arr() {
            Some(list) => {
                list.iter().filter_map(crate::json::Json::as_i64).filter(|n| *n >= 0).map(|n| n as usize).collect()
            }
            None => Vec::new(),
        });
    }
    o
}

/// The surname-free part of `norm::split_name`, re-exported for the matcher.
pub fn given(name_key: &str) -> Option<String> {
    norm::split_name(name_key).map(|(_, g)| g).filter(|g| g.chars().count() >= 2)
}

/// Options as one value, used by `Options::from_json`.
pub fn options(v: &crate::json::Json) -> Options {
    let mut o = Options {
        statement: statement_opts(v.get("statement")),
        roster: roster_opts(v.get("roster")),
        amount: v.get("amount").and_then(crate::json::Json::as_i64).filter(|n| *n > 0),
        decide: Vec::new(),
        fuzzy: v.get("fuzzy").and_then(crate::json::Json::as_bool).unwrap_or(true),
    };
    if let Some(list) = v.get("decide").and_then(crate::json::Json::as_arr) {
        for d in list {
            let Some(row) = d.get("row").and_then(crate::json::Json::as_i64).filter(|n| *n >= 1) else { continue };
            let to = d
                .get("to")
                .and_then(crate::json::Json::as_arr)
                .map(|a| {
                    a.iter().filter_map(crate::json::Json::as_i64).filter(|n| *n >= 1).map(|n| n as usize).collect()
                })
                .unwrap_or_default();
            o.decide.push(crate::Decision { row: row as usize, to });
        }
    }
    o
}
