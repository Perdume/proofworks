//! Finding the header row and the columns of a statement and a roster, and reading
//! deposits and people out of them.

use crate::norm::{self, norm};
use crate::read::{Book, Cell, Kind};
use crate::{Error, Options};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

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
    /// Why it may not be someone paying, for a person to look at: taken back later in the
    /// statement, or its text speaks of 취소 or 환불.
    pub doubt: Option<String>,
}

/// A row with money that is in no count: what stands there cannot be read as a deposit or as
/// anything else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    /// Statement row, 1-based as Excel shows it.
    pub row: usize,
    /// Who sent it, as written.
    pub who: String,
    /// The amount, as written.
    pub money: String,
    /// What could not be read.
    pub why: String,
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
    /// The header row's texts (from the row below it, where headings stand in two rows).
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
    /// Rows below the header without money of their own (totals, a balance carried over).
    pub skipped: usize,
    /// Rows whose money is not counted, for a person to look at.
    pub unread: Vec<Unread>,
    /// Rows that say the same as an earlier one, down to the time and the balance, and that row:
    /// two downloads that overlap. They count once.
    pub repeated: Vec<(usize, usize)>,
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

/// [`amount`] of a text. `30,000 30,000` is two amounts and `30.000` may be 30,000: neither is
/// read.
pub fn amount_text(s: &str) -> Option<i64> {
    let folded = fold_digits(s).replace('원', "원 ");
    let numbers: Vec<&str> = folded.split_whitespace().filter(|x| has_digit(x)).collect();
    if numbers.windows(2).any(|w| !w[0].ends_with(',') && !w[1].starts_with(',')) {
        return None;
    }
    let t: String = folded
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
    if let Some((won, part)) = t.split_once('.')
        && (won.is_empty() || part.is_empty() || part.contains('.') || part.len() == 3)
    {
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

/// The time in the digits after a date (`142210`, `14:22`, `2시 22분 10초`), with the 오전, 오후, AM
/// or PM that `text` says.
fn time_of(groups: &[String], text: &str) -> Option<String> {
    let num = |s: &str| s.parse::<u32>().ok();
    let (h, m, s) = match groups {
        [x] if x.len() == 6 => (num(&x[..2])?, num(&x[2..4])?, Some(num(&x[4..])?)),
        [x] if x.len() == 4 => (num(&x[..2])?, num(&x[2..])?, None),
        [h, m] => (num(h)?, num(m)?, None),
        [h, m, s, ..] => (num(h)?, num(m)?, Some(num(s)?)),
        _ => return None,
    };
    let text = text.to_ascii_lowercase();
    let says = |words: [&str; 3]| words.iter().any(|w| text.contains(w));
    let h = match h {
        12 if says(["오전", "am", "a.m"]) => 0,
        1..=11 if says(["오후", "pm", "p.m"]) => h + 12,
        _ => h,
    };
    if h > 23 || m > 59 || s.is_some_and(|s| s > 59) {
        return None;
    }
    Some(format!("{h:02}:{m:02}") + &s.map_or(String::new(), |s| format!(":{s:02}")))
}

/// A date (and time) from a cell: a date cell, `2026.03.05 14:22:10`, `2026-03-05 오후 2:22`,
/// `2026/03/05`, `20260305`, `2026년 3월 5일`, `26.03.05`, `03/05/2026`, `03-05-26`, or an Excel
/// day number (`date1904`: from 1904).
pub fn date(cell: &Cell, date1904: bool) -> Option<String> {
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
        let t = if first.len() == 14 { time_of(&[first[8..].into()], "") } else { time_of(&g[1..], &cell.text) };
        return Some(match t {
            Some(t) => format!("{y:04}-{m:02}-{d:02} {t}"),
            None => format!("{y:04}-{m:02}-{d:02}"),
        });
    }
    if g.len() >= 3 && g[1].len() <= 2 {
        // 03/05/2026 and 3-5-26: the year is last where it cannot be first
        let joined = |s: &&str| fold_digits(&cell.text).trim().starts_with(&g[..3].join(s));
        let last = ["/", "-", "."].iter().any(joined)
            && num(&g[0])? <= 12
            && (g[2].len() == 4 || g[2].len() == 2 && num(&g[2])? > 12);
        let [y, m, d] = if last { [2, 0, 1] } else { [0, 1, 2] }.map(|i| &g[i]);
        if !matches!(y.len(), 2 | 4) || m.len() > 2 || d.len() > 2 {
            return None;
        }
        let (y, m, d) = (num(y)? + if y.len() == 2 { 2000 } else { 0 }, num(m)?, num(d)?);
        if !ymd_ok(y, m, d) {
            return None;
        }
        return Some(match time_of(&g[3..], &cell.text) {
            Some(t) => format!("{y:04}-{m:02}-{d:02} {t}"),
            None => format!("{y:04}-{m:02}-{d:02}"),
        });
    }
    // a bare day number in a date column
    if let Some(n) = cell.num.map(|n| if date1904 { n + 1462.0 } else { n })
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
    time_of(&digit_groups(&cell.text), &cell.text)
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

const WHO_WORDS: [&str; 22] = [
    "보낸분",
    "보내는분",
    "보낸사람",
    "받는분",
    "의뢰인",
    "수취인",
    "송금인",
    "입금자",
    "입금인",
    "입금처",
    "상대방",
    "예금주",
    "거래처",
    "이름",
    "성명",
    "성함",
    "기재내용",
    "내용",
    "거래내용",
    "거래기록사항",
    "표시내용",
    "적요",
];
/// Ends of headings that are no money, name or date, whatever they say before it: `입금은행`,
/// `보낸분계좌번호`, `거래일련번호`, `취급지점`.
const OTHER_ENDINGS: [&str; 8] = ["은행", "계좌", "번호", "지점", "거래점", "취급점", "기관", "코드"];
/// Money that is left, and money that did not move: `거래후금액`, `수수료금액`, `출금가능액`.
const LEFT_WORDS: [&str; 5] = ["잔액", "잔고", "후금액", "현재금액", "누적"];
const UNMOVED_WORDS: [&str; 4] = ["수수료", "예정", "가능", "한도"];
const DATE_WORDS: [&str; 11] =
    ["거래일시", "거래일자", "거래일", "거래날짜", "일시", "일자", "날짜", "입금일", "송금일", "이체일", "처리일"];
const TEXT_WORDS: [&str; 4] = ["내용", "적요", "기재", "표시"];

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// A heading for both ways (`입출금`, `출금/입금`): the amount, or which way it went.
fn both_ways(h: &str) -> bool {
    h.contains("입출") || h.contains("출입금") || (h.contains("입금") && h.contains("출금"))
}

fn s_role(heading: &str) -> Option<(SRole, usize)> {
    let h = norm(heading);
    if h.is_empty() || h.chars().count() > 16 {
        return None;
    }
    let has = |w: &str| h.contains(w);
    let any = |words: &[&str]| words.iter().any(|w| h.contains(w));
    if OTHER_ENDINGS.iter().any(|w| h.strip_suffix('명').unwrap_or(&h).ends_with(w)) {
        return None;
    }
    let who = || WHO_WORDS.iter().position(|w| has(w)).map(|i| (SRole::Who, i));
    if has("입금자") || has("입금인") || has("입금처") {
        return who();
    }
    if any(&LEFT_WORDS) {
        return Some((SRole::Balance, 0));
    }
    if any(&UNMOVED_WORDS) {
        return None;
    }
    if has("구분") {
        return Some((SRole::Kind, 0));
    }
    if any(&DATE_WORDS) {
        return Some((SRole::Date, 0));
    }
    if ["거래시간", "시간", "시각"].iter().any(|w| has(w)) {
        return Some((SRole::Time, 0));
    }
    if has("메모") || has("비고") {
        return Some((SRole::Memo, usize::from(!has("메모"))));
    }
    if any(&TEXT_WORDS) {
        return who().or(Some((SRole::Who, WHO_WORDS.len())));
    }
    if both_ways(&h) {
        return Some((if has("액") { SRole::Amount } else { SRole::Kind }, 0));
    }
    if has("유형") || has("종류") {
        return Some((SRole::Kind, 1));
    }
    if has("입금") || has("맡기신") || has("받은금액") || has("받으신금액") {
        return Some((SRole::In, 0));
    }
    if has("출금") || has("찾으신") || has("지급") || has("보낸금액") || has("보내신금액") || has("인출")
    {
        return Some((SRole::Out, 0));
    }
    if has("금액") {
        return Some((SRole::Amount, usize::from(!has("거래금액"))));
    }
    who()
}

/// What a column is by its heading, and for `입출금` by what stands below.
fn s_col(rows: &[Vec<Cell>], from: usize, c: usize, heading: &str) -> Option<(SRole, usize)> {
    match s_role(heading) {
        Some((SRole::Kind, n)) if both_ways(&norm(heading)) && holds_money(rows, from, c) => Some((SRole::Amount, n)),
        x => x,
    }
}

/// Whether a column holds amounts (`-` and blanks aside).
fn holds_money(rows: &[Vec<Cell>], from: usize, c: usize) -> bool {
    let v: Vec<&Cell> = values(rows, from, c).into_iter().filter(|x| !blank(x)).collect();
    share(&v, 5, |x| amount(x).is_some())
}

/// Nothing, or a stroke that stands for nothing.
fn blank(c: &Cell) -> bool {
    norm(&c.text).is_empty()
}

/// Which way a kind says the money went: in (`true`: 입금, 받음, 이자) or out (출금, 보냄, 결제).
fn direction(kind: &str) -> Option<bool> {
    let k = squash(kind);
    let any = |words: &[&str]| words.iter().any(|w| k.contains(w));
    if any(&["입금", "받음", "받은", "받기", "수입", "예입", "캐시백"]) || k == "입" || k == "+" {
        return Some(true);
    }
    if any(&["출금", "지급", "보냄", "보낸", "보내기", "송금", "인출", "결제", "지출", "납부", "대출이자"])
        || k == "출"
        || k == "-"
    {
        return Some(false);
    }
    k.contains("이자").then_some(true)
}

const ALIAS_WORDS: [&str; 10] =
    ["입금자", "입금인", "보호자", "학부모", "부모", "예금주", "보내는분", "별칭", "통장표시", "통장이름"];
const NAME_WORDS: [&str; 11] =
    ["이름", "성함", "회원명", "학생명", "고객명", "거래처명", "업체명", "회사명", "아동명", "원아명", "선수명"];
/// Name headings that people's names hold too (박상호, 성명희): only as a word of their own.
const NAME_WORDS_ALONE: [&str; 2] = ["성명", "상호"];
/// Headings of names that stand in other cells as well (`구분` = 원생): only as a word of their
/// own, over a column of different values.
const WEAK_NAME_WORDS: [&str; 17] = [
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
    "세대주",
    "입주자",
    "세입자",
    "임차인",
    "계약자",
];
/// Homes: they stand for who pays only where no column of people does.
const HOME_WORDS: [&str; 3] = ["호수", "동호수", "세대"];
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
    Home,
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
        if HOME_WORDS.iter().any(|w| own_word(heading, w)) {
            return Some(RRole::Home);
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

/// What a column holds in row `r` and in the rows below that go on with it. A cell merged down over
/// them counts once.
fn lines(rows: &[Vec<Cell>], r: usize, goes_on: impl Fn(usize) -> bool, c: Option<usize>) -> Vec<&Cell> {
    let all = (r..rows.len()).take_while(|&l| l == r || goes_on(l));
    all.filter_map(|l| cell(rows, l, c).filter(|x| (l == r || !x.above) && !x.text.is_empty())).collect()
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
        let role = |(c, x): (usize, &Cell)| s_col(rows, i + 1, c, &x.text).map(|x| x.0);
        let roles: Vec<SRole> = r.iter().enumerate().filter_map(role).collect();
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

/// The headings of a statement and the first row below them. Where 거래금액 stands over 출금 and
/// 입금, the words of the lower row count.
fn headings(rows: &[Vec<Cell>], header: usize) -> (Vec<String>, usize) {
    let mut names = texts(&rows[header]);
    let below = rows.get(header + 1).map_or(&[][..], Vec::as_slice);
    let way = |x: &Cell| matches!(s_role(&x.text), Some((SRole::In | SRole::Out, _)));
    if !below.iter().any(way) || below.iter().any(|x| has_digit(&x.text)) {
        return (names, header + 1);
    }
    names.resize(names.len().max(below.len()), String::new());
    for (name, x) in names.iter_mut().zip(below).filter(|(_, x)| !x.text.is_empty()) {
        name.clone_from(&x.text);
    }
    (names, header + 2)
}

/// Whether a roster's name cell is a line under the list: `합계 (2명)`, `총 인원 2`, `2명`, `평균`.
fn under_the_list(s: &str) -> bool {
    let t = squash(s);
    let count = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    total_word(s)
        || ["합계", "총계", "총액", "총금액", "총인원", "이하여백"].iter().any(|w| t.contains(w))
        || t == "평균"
        || t.starts_with("인원") && has_digit(s)
        || t.strip_suffix('명').is_some_and(count)
}

fn has_digit(s: &str) -> bool {
    s.contains(|c: char| c.is_numeric())
}

const TOTAL_WORDS: [&str; 14] = [
    "합계",
    "총계",
    "총합계",
    "소계",
    "누계",
    "일계",
    "월계",
    "계",
    "합",
    "총",
    "total",
    "sum",
    "subtotal",
    "grandtotal",
];

/// Whether a text is what a total row says: `합계`, `소 계`, `총 3건`, `Total (2)`; but not 계원 or
/// 계명, which are names.
fn total_word(s: &str) -> bool {
    let (t, counted) = (norm(s), has_digit(s));
    let t: String = t.chars().filter(|c| !c.is_ascii_digit()).collect();
    let word = t.strip_suffix(['건', '명', '원']).filter(|_| counted).unwrap_or(&t);
    TOTAL_WORDS.contains(&word)
}

/// Which way each row's kind says the money went. A lone `-` says so only beside a `+`.
fn directions(rows: &[Vec<Cell>], data: &[usize], c: Option<usize>) -> Vec<Option<bool>> {
    let kinds = || data.iter().map(|&r| cell(rows, r, c).map_or_else(String::new, |x| squash(&x.text)));
    let signs = kinds().any(|k| k == "+");
    kinds().map(|k| direction(&k).filter(|_| signs || k != "-")).collect()
}

/// What one row of a statement did.
enum Move {
    In(i64),
    Out(i64),
    /// A deposit taken back (`입금취소`, or one below zero).
    Back(i64),
    Unread(String),
    Nothing,
}

/// The name in a row that takes a deposit back: `입금취소 김민수`, `환불김민수`.
fn taken_from(text: &str) -> String {
    let mut t = String::from(text);
    for w in norm::UNDONE.iter().chain(&["입금", "출금", "송금", "이체"]) {
        t = t.replace(w, " ");
    }
    let name = |x: &&str| !norm::undone(x) && !norm::generic(x);
    t.split(|c: char| !c.is_alphanumeric()).filter(name).map(norm).collect()
}

/// Read a statement.
pub fn statement(book: &Book, o: &StatementOpts) -> Result<Statement, Error> {
    let (sheet, found) = pick_sheet(book, o.sheet, |rows| statement_header(rows))?;
    let rows = &book.sheets[sheet].rows;
    let date = |x: &Cell| date(x, book.date1904);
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
    let (names, first) = headings(rows, header);
    let data: Vec<usize> = (first..rows.len()).filter(|&r| !empty_row(&rows[r])).collect();
    let mut roles: Vec<(usize, usize, SRole)> = Vec::new();
    for (c, h) in names.iter().enumerate() {
        if let Some((role, pri)) = s_col(rows, first, c, h) {
            roles.push((pri, c, role));
        }
    }
    roles.sort_unstable_by_key(|&(pri, c, _)| (pri, c));
    let of = |r: SRole| -> Vec<usize> { roles.iter().filter(|x| x.2 == r).map(|x| x.1).collect() };
    let f = |r: SRole| of(r).first().copied();
    // of several headings for one thing, the one over dates or money
    let dated = |&c: &usize| share(&values(rows, first, c), 5, |x| date(x).is_some());
    let money = |r: SRole| of(r).into_iter().find(|&c| holds_money(rows, first, c));
    let date_col = of(SRole::Date).into_iter().find(dated).or(f(SRole::Date));
    let amount_col = money(SRole::Amount);
    let in_col = money(SRole::In).or_else(|| f(SRole::In).filter(|_| amount_col.is_none()));
    // the kind is where the direction stands, whatever its heading
    let tells = |c: usize| directions(rows, &data, Some(c)).iter().flatten().count();
    let ways = ["입금", "출금", "입", "출", "받음", "보냄", "지급", "수입", "지출"];
    let only_ways = |&c: &usize| share(&values(rows, first, c), 8, |x| ways.contains(&squash(&x.text).as_str()));
    let kind_col = of(SRole::Kind).into_iter().rev().filter(|&c| tells(c) > 0).max_by_key(|&c| tells(c));
    let kind_col = kind_col.or_else(|| (0..width).find(only_ways)).or(f(SRole::Kind));
    let mut cols = StatementCols {
        date: opt_col(o.cols[0], date_col, width),
        time: opt_col(o.cols[1], f(SRole::Time), width),
        inc: opt_col(o.cols[2], in_col, width),
        out: opt_col(o.cols[3], money(SRole::Out).or(f(SRole::Out)), width),
        amount: opt_col(o.cols[4], amount_col.or(f(SRole::Amount)), width),
        kind: opt_col(o.cols[5], kind_col, width),
        who: opt_col(o.cols[6], None, width),
        memo: opt_col(o.cols[7], f(SRole::Memo), width),
    };
    if cols.inc.is_some() && o.cols[4] == ColOpt::Auto {
        cols.amount = None;
    }
    if cols.date.is_none() || (cols.inc.is_none() && cols.amount.is_none()) {
        return Err(no_columns(book, sheet, "거래내역에서 날짜·입금액 열을 찾지 못했어요. 열을 직접 골라 주세요."));
    }
    let who_cands: Vec<usize> = of(SRole::Who).into_iter().filter(|&c| Some(c) != cols.kind).collect();
    // rows
    let at = |r: usize, c: Option<usize>| cell(rows, r, c).map(|x| x.text.as_str()).unwrap_or_default();
    let sum = |r: usize, c: Option<usize>| cell(rows, r, c).filter(|x| !blank(x)).map_or(Some(0), amount);
    let paid = cols.inc.or(cols.amount);
    // an amount merged down over several rows is one amount, and the rows are the lines of its text,
    // unless each has a date of its own; a row without money under a merged date is such a line too
    let goes_on = |r: usize| {
        let filled = |c: Option<usize>| cell(rows, r, c).filter(|x| !blank(x));
        let money = [paid, cols.out].map(|c| filled(c).map(|x| (x.above, sum(r, c) != Some(0))));
        let has = |above: bool, moves: bool| money.contains(&Some((above, moves)));
        let (own_day, day_above) =
            filled(cols.date).map_or((false, false), |x| (!x.above && date(x).is_some(), x.above));
        !own_day && !has(false, true) && (has(true, true) || day_above && !has(false, false))
    };
    let goes_on: Vec<bool> = (0..rows.len()).map(goes_on).collect();
    let lines = |r: usize, c: Option<usize>| -> Vec<&str> {
        lines(rows, r, |l| goes_on[l], c).into_iter().map(|x| x.text.as_str()).collect()
    };
    let went = directions(rows, &data, cols.kind);
    let kinds = || data.iter().copied().zip(went.iter().copied());
    let told = kinds().any(|(r, way)| way.is_some() && cell(rows, r, cols.date).and_then(date).is_some());
    let signed = kinds().any(|(r, way)| way != Some(true) && sum(r, cols.amount).is_some_and(|a| a < 0));
    // the cells that may speak of 취소 or 환불
    let mut said: Vec<usize> = cols.kind.into_iter().chain(cols.who).chain(cols.memo).collect();
    said.extend(&who_cands);
    let undone = |r: usize| said.iter().flat_map(|&c| lines(r, Some(c))).find(|t| norm::undone(t));
    // what two rows of one deposit have in common, in two downloads that overlap
    let balance = f(SRole::Balance);
    let same: Vec<usize> =
        [cols.inc, cols.out, cols.amount, balance].into_iter().flatten().chain(said.iter().copied()).collect();
    let mut seen: HashMap<(String, Vec<&str>), usize> = HashMap::new();
    let mut repeated: Vec<(usize, usize)> = Vec::new();
    let mut deposits: Vec<Deposit> = Vec::new();
    let mut unread: Vec<(usize, String)> = Vec::new();
    let mut backs: Vec<(usize, String, i64, bool)> = Vec::new();
    let (mut withdrawals, mut skipped, mut in_total) = (0, 0, 0i64);
    let mut period: Option<(String, String)> = None;
    for (r, way) in kinds().filter(|&(r, _)| !goes_on[r]) {
        let row = &rows[r];
        let mut day = cell(rows, r, cols.date).and_then(date);
        if let Some(d) = &mut day
            && !d.contains(' ')
            && let Some(t) = cell(rows, r, cols.time).and_then(time_cell)
        {
            *d = format!("{d} {t}");
        }
        // the balance moves with every deposit: with the same one at the same time it is the same deposit
        if let Some(d) = day.as_ref().filter(|d| d.contains(' '))
            && sum(r, balance).is_some_and(|b| b != 0)
        {
            match seen.entry((d.clone(), same.iter().map(|&c| at(r, Some(c))).collect())) {
                Entry::Occupied(first) => {
                    repeated.push((r + 1, *first.get()));
                    continue;
                }
                Entry::Vacant(e) => e.insert(r + 1),
            };
        }
        let (kind, written) = (at(r, cols.kind), at(r, paid));
        let out = if cols.inc.is_some() { sum(r, cols.out).unwrap_or(0) } else { 0 };
        // a column of deposits is the direction itself
        let comes = if cols.inc.is_some() { Some(true) } else { way };
        let mut did = match sum(r, paid) {
            Some(0) if out != 0 => Move::Out(out.abs()),
            Some(0) => Move::Nothing,
            Some(a) if norm::undone(kind) && way != Some(false) => Move::Back(a.abs()),
            Some(a) if comes == Some(true) && a < 0 => Move::Back(-a),
            Some(a) if comes == Some(false) || a < 0 => Move::Out(a.abs()),
            Some(a) if comes.is_some() || signed || !told => Move::In(a),
            Some(_) => Move::Unread(format!("들어온 돈인지 나간 돈인지 알 수 없어요('{kind}')")),
            None if out != 0 && !has_digit(written) => Move::Out(out.abs()),
            None if day.is_none() && !has_digit(written) => Move::Nothing,
            None => Move::Unread(format!("입금액('{written}')을 읽지 못했어요")),
        };
        // totals, by a word for it in a row with no sender, no time of day and no direction (계 may be
        // a memo), or by the sum alone, and what the last month left
        let sums = ["합계", "총계", "총액", "총금액", "총입금", "총출금", "총거래", "이월"];
        let undated = day.is_none();
        let says_sum = |x: &Cell| total_word(&x.text) || undated && sums.iter().any(|w| squash(&x.text).contains(w));
        let nobody = |c: &usize| row.get(*c).is_none_or(|x| blank(x) || says_sum(x));
        let moved = day.as_ref().is_some_and(|d| way.is_some() || d.contains(' '));
        let sum_alone = || sum(r, paid) == Some(in_total) && row.iter().all(|x| blank(x) || amount(x).is_some());
        if !moved && row.iter().any(says_sum) && who_cands.iter().chain(&cols.who).all(nobody) || undated && sum_alone()
        {
            did = Move::Nothing;
        }
        if day.is_none() {
            did = match (did, at(r, cols.date)) {
                (Move::Out(_) | Move::Nothing, _) => Move::Nothing,
                (Move::Unread(why), _) => Move::Unread(why),
                (_, "") => Move::Unread(String::from("날짜가 없어요")),
                (_, t) => Move::Unread(format!("날짜('{t}')를 읽지 못했어요")),
            };
        }
        let day = day.unwrap_or_default();
        match did {
            Move::In(a) => {
                in_total += a;
                let (who, memo) = (String::new(), String::new());
                deposits.push(Deposit { row: r + 1, date: day.clone(), who, memo, amount: a, doubt: None });
            }
            Move::Out(a) => {
                withdrawals += 1;
                if undone(r).is_some_and(|t| direction(t) != Some(false)) {
                    backs.push((r, day.clone(), a, false));
                }
            }
            Move::Back(a) => backs.push((r, day.clone(), a, true)),
            Move::Unread(why) => unread.push((r, why)),
            Move::Nothing => {
                skipped += 1;
                continue;
            }
        }
        if let Some(day) = day.get(..10).map(String::from) {
            period = Some(match period {
                None => (day.clone(), day),
                Some((a, b)) => (a.min(day.clone()), b.max(day)),
            });
        }
    }
    // the depositor column: by header priority, but one that says how the money came (적요 =
    // 타행이체, ATM이체 ...) names nobody, and one of a few names loses to one of many
    if o.cols[6] == ColOpt::Auto {
        let names = |c: usize| {
            let mut v: Vec<&str> = deposits.iter().map(|d| at(d.row - 1, Some(c))).collect();
            v.sort_unstable();
            v.dedup();
            v.into_iter().filter(|t| !norm::generic(t)).count()
        };
        let found: Vec<(usize, usize)> = who_cands.iter().map(|&c| (c, names(c))).collect();
        let most = found.iter().map(|x| x.1).max().unwrap_or(0);
        let few = (deposits.len() / 5).max(3);
        let col = found.iter().find(|x| x.1 > few).or(found.iter().find(|x| x.1 * 2 >= most));
        cols.who = col.map(|x| x.0).filter(|&c| Some(c) != cols.memo);
    }
    for d in &mut deposits {
        let mut who = lines(d.row - 1, cols.who).into_iter();
        d.who = String::from(who.next().unwrap_or_default());
        d.memo = lines(d.row - 1, cols.memo).into_iter().chain(who).collect::<Vec<_>>().join(" ");
        if undone(d.row - 1).is_some() {
            d.doubt = Some(String::from("취소나 환불 같은 말이 있어 낸 돈인지 확인이 필요해요"));
        }
    }
    // a deposit taken back: the last one before it with the same amount and name
    let newest_first = deposits.first().zip(deposits.last()).is_some_and(|(a, b)| a.date > b.date);
    let when = |date: &str, row: usize| (String::from(date), if newest_first { usize::MAX - row } else { row });
    for (r, day, a, surely) in backs {
        let texts: Vec<&str> =
            said.iter().filter(|&&c| Some(c) != cols.kind).flat_map(|&c| lines(r, Some(c))).collect();
        let (name, word) = (taken_from(&texts.join(" ")), undone(r));
        let nameless = name.is_empty() && (surely || word.and_then(direction) == Some(true));
        let same = |d: &Deposit| {
            let of = taken_from(&d.who);
            !of.is_empty() && !name.is_empty() && (of.contains(&name) || name.contains(&of))
        };
        let mut fits: Vec<&mut Deposit> = deposits
            .iter_mut()
            .filter(|d| d.amount == a && d.doubt.is_none() && when(&d.date, d.row) < when(&day, r + 1))
            .filter(|d| nameless || same(d))
            .collect();
        if nameless && fits.len() > 1 {
            fits.clear();
        }
        match fits.into_iter().max_by_key(|d| when(&d.date, d.row)) {
            Some(d) => {
                let what = word.map_or_else(|| norm::won(-a), String::from);
                d.doubt = Some(format!("{}행에서 되돌린 입금이에요({what})", r + 1));
                withdrawals += usize::from(surely);
            }
            None if surely => unread.push((r, String::from("되돌린 입금인데 어느 입금인지 찾지 못했어요"))),
            None => {}
        }
    }
    unread.sort_unstable();
    let unread = unread.into_iter().map(|(r, why)| {
        let who = lines(r, cols.who).first().copied().unwrap_or_default();
        Unread { row: r + 1, who: String::from(who), money: String::from(at(r, paid)), why }
    });
    let unread = unread.collect();
    let preview = rows.iter().skip(header + 1).filter(|r| !empty_row(r)).take(PREVIEW_ROWS).map(|r| texts(r)).collect();
    Ok(Statement {
        kind: book.kind,
        encoding: book.encoding,
        sheets: book.sheets.iter().map(|s| s.name.clone()).collect(),
        sheet,
        header,
        names,
        cols,
        rows: data.len(),
        preview,
        deposits,
        withdrawals,
        skipped,
        unread,
        repeated,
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
                Some(RRole::WeakName | RRole::Home) => name |= heads(c),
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
        .or_else(|| names_in(&of(RRole::Home)))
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
    // a name merged down over several rows is one person, with the depositor names and dues of them all
    let goes_on = |r: usize| cell(rows, r, cols.name).is_some_and(|x| x.above);
    for &r in data.iter().filter(|&&r| !goes_on(r)) {
        let lines = |c: usize| lines(rows, r, goes_on, Some(c));
        let name = rows[r].get(name_col).map(|c| c.text.trim().to_string()).unwrap_or_default();
        let key = norm(&name);
        if key.is_empty() || under_the_list(&name) {
            continue;
        }
        // the header row again, as on every printed page
        if head.get(name_col).is_some_and(|h| *h == name) {
            continue;
        }
        let aliases = cols.alias.iter().flat_map(|&c| lines(c)).flat_map(|c| split_aliases(&c.text)).collect();
        let several = |c: usize| {
            let mut v: Vec<&str> = lines(c).into_iter().map(|x| x.text.as_str()).collect();
            v.dedup();
            v.join(", ")
        };
        let extra = cols.extra.iter().map(|&c| several(c)).collect();
        let owed = cols.amount.map_or_else(Vec::new, lines);
        let (due, due_text) = match owed.iter().find(|c| amount(c).is_none_or(|a| a < 0)) {
            Some(c) => (None, Some(c.text.clone())),
            None if owed.is_empty() => {
                if amount_opt.is_some() {
                    used_amount = true;
                }
                (amount_opt, None)
            }
            None => (Some(owed.into_iter().filter_map(amount).fold(0, i64::saturating_add)), None),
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
    keys.sort_unstable();
    let mut duplicates: Vec<(String, Vec<usize>)> = Vec::new();
    let mut i = 0;
    while i < keys.len() {
        let j = (i..keys.len()).find(|&j| keys[j].0 != keys[i].0).unwrap_or(keys.len());
        if j - i >= 2 {
            let mut rs: Vec<usize> = keys[i..j].iter().map(|k| k.2).collect();
            rs.sort_unstable();
            duplicates.push((crate::matching::name_key(&people[keys[i].1].name), rs));
        }
        i = j;
    }
    duplicates.sort_unstable_by_key(|d| d.1[0]);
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
