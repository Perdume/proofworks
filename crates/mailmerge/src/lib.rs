//! mailmerge (문구 만들기): personalised group texts and e-mails from a list.
//!
//! A teacher texting thirty parents, a club writing to its members, a shop thanking its
//! customers: the message is the same but for a name, a class, an amount, and the text
//! services that fill `{이름}` in do not know Korean particles, so `{이름}이 신청한` comes out
//! `민수이 신청한` for every name without a final consonant. This crate:
//!
//! - reads the list ([`read`]: `.xlsx`, `.xls`, CSV/TSV in any Korean encoding, pasted text),
//!   finds its header row under any title rows and the column of phone numbers or addresses
//!   ([`recipient::guess_column`]);
//! - fills the template ([`template`]: `{열 이름}`, `{이름|고객}` for an empty cell) and
//!   chooses every particle written with both forms (`{이름}이/가`, `을(를)`, `(으)로`, ...)
//!   for the value before it ([`particle`]: Hangul by its last syllable, numbers as they
//!   are read aloud, capital letters by their names, past brackets and quotes), and points
//!   out particles written in one form only;
//! - measures each message as text services count it ([`measure`]: EUC-KR bytes, SMS up to
//!   90, LMS up to 2,000, a 40-byte subject) and flags emoji (the send fails), characters
//!   CP949 cannot hold, and syllables some phones show as `?`;
//! - checks the recipients ([`recipient`]: a second column that could be meant, mobile
//!   numbers, numbers Excel stripped of their leading 0, landlines, e-mail addresses and
//!   slips like `naver.con`, people listed twice);
//! - writes every message with its size and notes to an `.xlsx` (text kept as text) or a
//!   CSV ([`write`]).
//!
//! Engines: `hangulkit` (particles, number reading), `hanenc` (CP949, KS X 1001, encodings),
//! `xlsxread`, `xlslegacy`, `zipkit`, `ooxml`, `emailguard`. The [`wasm`] module exports the
//! same operations to the offline page.
#![deny(unsafe_code)]

pub mod csv;
pub mod hidden;
pub mod json;
pub mod measure;
pub mod particle;
pub mod read;
pub mod recipient;
pub mod template;
pub mod wasm;

use std::collections::BTreeMap;

use hangulkit::Josa;
use json::{Json, Obj};
use ooxml::{SheetOptions, Value, WorkbookWriter};

pub use measure::{Kind, Measure};
pub use read::{Book, List, Problem};
pub use recipient::{Email, Phone};
pub use template::{Seg, Template};

/// Texts or e-mail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channel {
    /// Text messages: sizes are measured and recipients are mobile numbers.
    #[default]
    Sms,
    /// E-mail: recipients are addresses; no size limits.
    Email,
}

impl Channel {
    pub fn code(self) -> &'static str {
        match self {
            Channel::Sms => "sms",
            Channel::Email => "email",
        }
    }

    pub fn from_code(s: &str) -> Option<Channel> {
        match s {
            "sms" | "text" | "문자" => Some(Channel::Sms),
            "email" | "mail" | "메일" => Some(Channel::Email),
            _ => None,
        }
    }
}

/// The file [`write`] makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    /// An Excel workbook; every text kept as text.
    #[default]
    Xlsx,
    /// CSV in UTF-8 with a byte order mark (Excel opens it without breaking Hangul), CRLF.
    Csv,
}

impl Target {
    pub fn code(self) -> &'static str {
        match self {
            Target::Xlsx => "xlsx",
            Target::Csv => "csv",
        }
    }

    pub fn from_code(s: &str) -> Option<Target> {
        match s {
            "xlsx" => Some(Target::Xlsx),
            "csv" => Some(Target::Csv),
            _ => None,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Target::Xlsx => ".xlsx",
            Target::Csv => ".csv",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Target::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            Target::Csv => "text/csv",
        }
    }
}

/// How serious a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Low,
    Medium,
    High,
}

impl Severity {
    pub fn code(self) -> &'static str {
        match self {
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
        }
    }

    /// `낮음`, `보통`, `높음`.
    pub fn label(self) -> &'static str {
        match self {
            Severity::Low => "낮음",
            Severity::Medium => "보통",
            Severity::High => "높음",
        }
    }

    pub fn from_code(s: &str) -> Option<Severity> {
        match s {
            "low" => Some(Severity::Low),
            "medium" => Some(Severity::Medium),
            "high" => Some(Severity::High),
            _ => None,
        }
    }
}

macro_rules! checks {
    ($($v:ident $id:literal $sev:ident $about:literal;)*) => {
        /// Everything mailmerge points out. The rule id is `mailmerge/<id>`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Check { $($v,)* }

        impl Check {
            /// Every check, in report order.
            pub const ALL: &'static [Check] = &[$(Check::$v,)*];

            /// The kebab-case id.
            pub fn id(self) -> &'static str {
                match self { $(Check::$v => $id,)* }
            }

            pub fn severity(self) -> Severity {
                match self { $(Check::$v => Severity::$sev,)* }
            }

            /// What it means, in a short Korean sentence.
            pub fn about(self) -> &'static str {
                match self { $(Check::$v => $about,)* }
            }
        }
    };
}

checks! {
    EmptyTemplate "empty-template" High "문구가 비어 있어요";
    MissingColumn "missing-column" High "명단에 없는 열 이름을 썼어요";
    MissingToColumn "missing-to-column" High "받는 사람 열로 고른 열이 명단에 없어요";
    NoRows "no-rows" High "명단에 사람이 없어요";
    UnclosedBrace "unclosed-brace" Medium "닫히지 않은 { 가 글자 그대로 들어가요";
    BareJosa "bare-josa" Medium "받침에 따라 바뀌는 조사를 한 가지로만 썼어요";
    ManyRecipientColumns "many-recipient-columns" High "받는 사람으로 쓸 수 있는 열이 여러 개라 하나를 골라야 해요";
    NoRecipientColumn "no-recipient-column" Medium "받는 사람 번호(주소)가 든 열을 찾지 못해 확인하지 않았어요";
    NoField "no-field" Low "문구에 {열 이름}이 없어 모두 같은 문구를 받아요";
    HiddenRow "hidden-row" High "엑셀에서 숨기거나 필터로 거른 줄인데 명단에 들어 있어요. 빼려면 보이는 줄만 복사해 붙여 넣어 주세요";
    EmptyValue "empty-value" High "칸이 비어 있어 문구에 빈자리가 생겨요";
    Emoji "emoji" High "이모지가 있어 문자가 가지 않아요";
    Unencodable "unencodable" High "문자로 보낼 수 없는 글자가 있어요";
    TooLong "too-long" High "2,000바이트를 넘어 한 번에 보낼 수 없어요";
    NoRecipient "no-recipient" High "받는 사람 칸이 비어 있어요";
    BadPhone "bad-phone" High "휴대폰 번호로 읽을 수 없어요";
    BadEmail "bad-email" High "메일 주소로 읽을 수 없어요";
    NonKsx "non-ksx" Medium "일부 휴대폰·문자 서비스에서 ?로 보일 수 있는 글자가 있어요";
    SubjectTooLong "subject-too-long" Medium "장문 제목이 40바이트를 넘어요";
    NotMobile "not-mobile" Medium "휴대폰 번호가 아니라 문자를 받지 못해요";
    LostZero "lost-zero" Medium "엑셀이 번호 앞의 0을 지운 것 같아요";
    EmailTypo "email-typo" Medium "메일 주소를 잘못 쓴 것 같아요";
    DuplicateRecipient "duplicate-recipient" Medium "같은 사람이 두 번 받아요";
    JosaGuess "josa-guess" Low "조사를 정하지 못해 두 가지를 함께 썼어요";
    Lms "lms" Low "90바이트를 넘어 장문(LMS)으로 가요";
}

/// One thing pointed out, for a row or for the whole run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub check: Check,
    pub message: String,
}

impl Note {
    fn new(check: Check, message: impl Into<String>) -> Note {
        Note { check, message: message.into() }
    }

    pub fn rule(&self) -> String {
        format!("mailmerge/{}", self.check.id())
    }

    pub fn to_json(&self) -> String {
        Obj::new()
            .str("rule", &self.rule())
            .str("severity", self.check.severity().code())
            .str("message", &self.message)
            .end()
    }
}

/// What to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The message, with `{열 이름}` fields.
    pub template: String,
    /// The subject (LMS, e-mail); may be empty, may hold fields.
    pub subject: String,
    pub channel: Channel,
    /// The recipients' column by name; `None` guesses it.
    pub to: Option<String>,
    /// Choose particles written in one form right after a field, too.
    pub fix_josa: bool,
    /// Sheet index (0-based); `None` is the first visible sheet.
    pub sheet: Option<usize>,
    /// Header row, 0-based; `None` guesses it.
    pub header_row: Option<usize>,
    pub target: Target,
    /// Messages listed in the report.
    pub preview: usize,
    /// `ok` is false when a finding is at least this serious (`None`: never).
    pub fail_on: Option<Severity>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            template: String::new(),
            subject: String::new(),
            channel: Channel::Sms,
            to: None,
            fix_josa: false,
            sheet: None,
            header_row: None,
            target: Target::Xlsx,
            preview: usize::MAX,
            fail_on: Some(Severity::High),
        }
    }
}

impl Options {
    /// Options from a JSON object (what the page sends, `--opts` on the command line):
    /// `template`, `subject`, `channel` (`sms`, `email`), `to` (a column name; empty
    /// guesses), `fix_josa`, `sheet` (0-based), `header_row` (1-based), `target` (`xlsx`,
    /// `csv`), `preview`, `fail_on` (`low`, `medium`, `high`, `never`). Missing members keep
    /// their defaults.
    pub fn from_json(j: &Json) -> Options {
        let d = Options::default();
        let s = |k: &str| j.get(k).and_then(Json::as_str);
        Options {
            template: s("template").map(String::from).unwrap_or(d.template),
            subject: s("subject").map(String::from).unwrap_or(d.subject),
            channel: s("channel").and_then(Channel::from_code).unwrap_or(d.channel),
            to: s("to").map(str::trim).filter(|t| !t.is_empty()).map(String::from),
            fix_josa: j.get("fix_josa").and_then(Json::as_bool).unwrap_or(false),
            sheet: j.get("sheet").and_then(Json::as_usize),
            header_row: j.get("header_row").and_then(Json::as_usize).filter(|&h| h >= 1).map(|h| h - 1),
            target: s("target").and_then(Target::from_code).unwrap_or(d.target),
            preview: j.get("preview").and_then(Json::as_usize).unwrap_or(d.preview),
            fail_on: match s("fail_on") {
                Some("never") => None,
                Some(x) => Severity::from_code(x).or(d.fail_on),
                None => d.fail_on,
            },
        }
    }
}

/// One person's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// Index among the list's rows.
    pub index: usize,
    /// The row in the sheet (1-based).
    pub line: usize,
    /// The recipient as it will be used (`010-1234-5678`, an address), or the cell as it was
    /// when it is not usable; empty without a recipients' column.
    pub to: String,
    /// Whether `to` can be sent to.
    pub to_ok: bool,
    pub subject: String,
    pub text: String,
    /// EUC-KR bytes of `text` and of `subject`.
    pub bytes: usize,
    pub subject_bytes: usize,
    /// Texts only.
    pub kind: Option<Kind>,
    pub notes: Vec<Note>,
}

impl Message {
    /// The most serious note.
    pub fn worst(&self) -> Option<Severity> {
        self.notes.iter().map(|n| n.check.severity()).max()
    }
}

/// The result of [`merge`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merged {
    pub channel: Channel,
    pub columns: Vec<String>,
    pub template: Template,
    pub subject: Template,
    /// The recipients' column, and whether it was guessed.
    pub to_col: Option<usize>,
    pub to_guessed: bool,
    /// Notes about the template and the list as a whole.
    pub general: Vec<Note>,
    pub messages: Vec<Message>,
    /// The template with one-form particles given both forms and, for texts, emoji and
    /// characters CP949 cannot hold replaced by look-alikes; `None` when nothing changes.
    pub fixed_template: Option<String>,
    /// The replacements in `fixed_template`, as (from, to).
    pub replaced: Vec<(String, String)>,
}

fn last_word(s: &str) -> String {
    let t = s.trim_end();
    let start = t.rfind(char::is_whitespace).map_or(0, |i| i + t[i..].chars().next().map_or(1, char::len_utf8));
    let w = &t[start..];
    let n = w.chars().count();
    if n > 20 { w.chars().skip(n - 20).collect() } else { String::from(w) }
}

fn push_note(notes: &mut Vec<Note>, n: Note) {
    if !notes.contains(&n) {
        notes.push(n);
    }
}

/// Fills `t` for one row. `cols` has one entry per field of `t`, in order.
fn render(t: &Template, cols: &[Option<usize>], row: &[String], fix_josa: bool, notes: &mut Vec<Note>) -> String {
    let mut out = String::new();
    let mut f = 0;
    for seg in &t.segs {
        match seg {
            Seg::Text(s) => out.push_str(s),
            Seg::Field { name, default } => {
                let col = cols.get(f).copied().flatten();
                f += 1;
                match col {
                    Some(c) => {
                        let v = row.get(c).map(|s| s.trim()).unwrap_or("");
                        if !v.is_empty() {
                            out.push_str(v);
                        } else if let Some(d) = default {
                            out.push_str(d);
                        } else {
                            push_note(notes, Note::new(Check::EmptyValue, format!("‘{name}’ 칸이 비어 있어요")));
                        }
                    }
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
            }
            Seg::Josa { pair, written, bare } => {
                if *bare && !fix_josa {
                    out.push_str(written);
                    continue;
                }
                let (form, sure) = particle::choose(&out, *pair);
                if !sure {
                    let w = last_word(&out);
                    let msg = if w.is_empty() {
                        format!("조사를 정하지 못해 두 가지를 함께 썼어요: {form}")
                    } else {
                        format!("‘{w}’ 뒤 조사를 정하지 못해 두 가지를 함께 썼어요: {form}")
                    };
                    push_note(notes, Note::new(Check::JosaGuess, msg));
                }
                out.push_str(&form);
            }
        }
    }
    if out.contains('\r') {
        out = out.replace("\r\n", "\n").replace('\r', "\n");
    }
    out
}

fn columns_of(t: &Template, columns: &[String]) -> Vec<Option<usize>> {
    t.segs
        .iter()
        .filter_map(|s| match s {
            Seg::Field { name, .. } => Some(template::find_column(columns, name)),
            _ => None,
        })
        .collect()
}

fn list_chars(v: &[String]) -> String {
    v.iter().take(8).cloned().collect::<Vec<_>>().join(" ")
}

/// Fills the template for every row of `list` and checks each message.
pub fn merge(list: &List, opts: &Options) -> Merged {
    let tpl = template::parse(&opts.template);
    let subj = template::parse(&opts.subject);
    let columns = &list.columns;
    let mut general = Vec::new();
    if opts.template.trim().is_empty() {
        general.push(Note::new(Check::EmptyTemplate, "보낼 문구를 써 주세요"));
    }
    let mut missing: Vec<&str> = Vec::new();
    for name in tpl.fields().into_iter().chain(subj.fields()) {
        if template::find_column(columns, name).is_none() && !missing.contains(&name) {
            missing.push(name);
            let hint = match template::closest_column(columns, name) {
                Some(c) => format!(" ‘{c}’ 열을 말한 건가요?"),
                None => format!(" 명단의 열: {}", columns.iter().take(12).cloned().collect::<Vec<_>>().join(", ")),
            };
            general.push(Note::new(Check::MissingColumn, format!("‘{{{name}}}’: 명단에 ‘{name}’ 열이 없어요.{hint}")));
        }
    }
    if tpl.unclosed + subj.unclosed > 0 {
        general.push(Note::new(
            Check::UnclosedBrace,
            "‘{’를 닫는 ‘}’가 없어 글자 그대로 들어가요. 열 이름은 {이름}처럼 써 주세요",
        ));
    }
    if !opts.fix_josa {
        for t in [&tpl, &subj] {
            let mut prev: Option<&str> = None;
            for s in &t.segs {
                if let (Seg::Josa { pair, written, bare: true }, Some(field)) = (s, prev) {
                    let (c, w) = particle::forms(*pair);
                    let ro = particle::choose(w, Josa::EuroRo).0;
                    general.push(Note::new(
                        Check::BareJosa,
                        format!("‘{{{field}}}{written}’ → ‘{{{field}}}{c}/{w}’{ro} 쓰면 이름마다 받침에 맞춰 줘요"),
                    ));
                }
                prev = match s {
                    Seg::Field { name, .. } => Some(name),
                    _ => None,
                };
            }
        }
    }
    if !opts.template.trim().is_empty() && tpl.fields().is_empty() && subj.fields().is_empty() {
        general.push(Note::new(Check::NoField, "문구에 {이름}처럼 명단의 열 이름을 넣으면 사람마다 다르게 채워져요"));
    }
    if list.rows.is_empty() {
        general.push(Note::new(Check::NoRows, "머리글 아래에 사람이 한 명도 없어요. 머리글 줄과 시트를 확인해 주세요"));
    }
    let email = opts.channel == Channel::Email;
    let cells: Vec<Vec<String>> = list.rows.iter().map(|r| r.1.clone()).collect();
    let (to_col, to_guessed) = match &opts.to {
        Some(name) => match template::find_column(columns, name) {
            Some(c) => (Some(c), false),
            None => {
                let i_ga = particle::choose(name, Josa::IGa).0;
                general.push(Note::new(Check::MissingToColumn, format!("받는 사람 열 ‘{name}’{i_ga} 명단에 없어요")));
                (None, false)
            }
        },
        None => (recipient::guess_column(columns, &cells, email), true),
    };
    let what = if email { "메일 주소" } else { "휴대폰 번호" };
    if let (Some(c), true) = (to_col, to_guessed) {
        let others = recipient::other_columns(columns, &cells, email, c);
        if !others.is_empty() {
            let unused: Vec<String> = others.iter().map(|&o| format!("‘{}’", columns[o])).collect();
            general.push(Note::new(
                Check::ManyRecipientColumns,
                format!(
                    "{what}가 든 열이 {}개예요. ‘{}’ 열로 보내고 {} 열로는 보내지 않아요. 받는 사람 열을 골라 주세요",
                    others.len() + 1,
                    columns[c],
                    unused.join(", ")
                ),
            ));
        }
    }
    if to_col.is_none() && opts.to.is_none() && !list.rows.is_empty() {
        general.push(Note::new(
            Check::NoRecipientColumn,
            format!("{what}가 든 열을 찾지 못해 받는 사람은 확인하지 않았어요"),
        ));
    }
    let tcols = columns_of(&tpl, columns);
    let scols = columns_of(&subj, columns);
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut messages = Vec::with_capacity(list.rows.len());
    for (index, (line, row)) in list.rows.iter().enumerate() {
        let mut notes = Vec::new();
        if list.hidden.binary_search(line).is_ok() {
            notes.push(Note::new(Check::HiddenRow, "엑셀에 안 보이는 줄이에요"));
        }
        let text = render(&tpl, &tcols, row, opts.fix_josa, &mut notes);
        let subject = render(&subj, &scols, row, opts.fix_josa, &mut notes);
        let (mut to, mut to_ok, mut key) = (String::new(), false, None);
        if let Some(c) = to_col {
            let cell = row.get(c).map(|s| s.trim()).unwrap_or("");
            to = String::from(cell);
            if email {
                match recipient::check_email(cell) {
                    Email::Ok(a) => (to, to_ok) = (a, true),
                    Email::Typo(a, likely) => {
                        notes.push(Note::new(Check::EmailTypo, format!("{a} → {likely}?")));
                        (to, to_ok) = (a, true);
                    }
                    Email::Bad => notes.push(Note::new(Check::BadEmail, format!("메일 주소로 읽을 수 없어요: {cell}"))),
                    Email::Empty => notes.push(Note::new(Check::NoRecipient, "받는 사람 주소가 비어 있어요")),
                }
                if to_ok {
                    key = Some(to.to_lowercase());
                }
            } else {
                match recipient::check_phone(cell) {
                    Phone::Mobile(n) => (to, to_ok) = (n, true),
                    Phone::LostZero(n) => {
                        notes.push(Note::new(Check::LostZero, format!("{cell} → {n}")));
                        (to, to_ok) = (n, true);
                    }
                    Phone::NotMobile(n) => {
                        notes.push(Note::new(Check::NotMobile, format!("휴대폰 번호가 아니에요: {n}")))
                    }
                    Phone::Bad => {
                        notes.push(Note::new(Check::BadPhone, format!("휴대폰 번호로 읽을 수 없어요: {cell}")))
                    }
                    Phone::Empty => notes.push(Note::new(Check::NoRecipient, "받는 사람 번호가 비어 있어요")),
                }
                if to_ok {
                    key = Some(to.replace('-', ""));
                }
            }
            if let Some(k) = key {
                match seen.get(&k) {
                    Some(first) => {
                        notes.push(Note::new(Check::DuplicateRecipient, format!("{first}행과 같은 사람이에요 ({to})")))
                    }
                    None => {
                        seen.insert(k, *line);
                    }
                }
            }
        }
        let bytes = measure::bytes_of(&text);
        let subject_bytes = measure::bytes_of(&subject);
        let mut kind = None;
        if !email {
            let k = Kind::of(bytes);
            kind = Some(k);
            let mut m = measure::measure(&text);
            let ms = measure::measure(&subject);
            for (into, from) in
                [(&mut m.emoji, ms.emoji), (&mut m.unencodable, ms.unencodable), (&mut m.non_ksx, ms.non_ksx)]
            {
                for x in from {
                    if !into.contains(&x) {
                        into.push(x);
                    }
                }
            }
            if !m.emoji.is_empty() {
                let fixes: Vec<String> = m
                    .emoji
                    .iter()
                    .take(8)
                    .map(|e| match measure::similar(e).filter(|s| !s.is_empty()) {
                        Some(s) => format!("{e}→{s}"),
                        None => format!("{e} 지움"),
                    })
                    .collect();
                notes.push(Note::new(
                    Check::Emoji,
                    format!("이모지: {} (고치기: {})", list_chars(&m.emoji), fixes.join(", ")),
                ));
            }
            if !m.unencodable.is_empty() {
                let shown: Vec<String> = m
                    .unencodable
                    .iter()
                    .take(8)
                    .map(|c| format!("U+{:04X}", c.chars().next().map_or(0, |c| c as u32)))
                    .collect();
                notes.push(Note::new(
                    Check::Unencodable,
                    format!("문자로 보낼 수 없는 글자: {} ({})", list_chars(&m.unencodable), shown.join(", ")),
                ));
            }
            if !m.non_ksx.is_empty() {
                notes.push(Note::new(
                    Check::NonKsx,
                    format!("일부 휴대폰에서 ?로 보일 수 있는 글자: {}", list_chars(&m.non_ksx)),
                ));
            }
            match k {
                Kind::Lms => notes.push(Note::new(Check::Lms, format!("{bytes}바이트: 장문(LMS)으로 가요"))),
                Kind::TooLong => notes
                    .push(Note::new(Check::TooLong, format!("{bytes}바이트: 2,000바이트까지 한 번에 보낼 수 있어요"))),
                Kind::Sms => {}
            }
            if subject_bytes > measure::SUBJECT_MAX {
                notes
                    .push(Note::new(Check::SubjectTooLong, format!("제목이 {subject_bytes}바이트예요 (40바이트까지)")));
            }
        }
        notes.sort_by_key(|n| (std::cmp::Reverse(n.check.severity()), n.check));
        messages.push(Message { index, line: *line, to, to_ok, subject, text, bytes, subject_bytes, kind, notes });
    }
    // pictures first: removing one can put a particle right after a field
    let (base, replaced) =
        if email { (opts.template.clone(), Vec::new()) } else { measure::replace_unsendable(&opts.template) };
    let again = template::parse(&base);
    let fixed = if !opts.fix_josa && !again.bare().is_empty() { again.with_both_forms() } else { base };
    let fixed_template = (fixed != opts.template).then_some(fixed);
    Merged {
        channel: opts.channel,
        columns: columns.clone(),
        template: tpl,
        subject: subj,
        to_col,
        to_guessed,
        general,
        messages,
        fixed_template,
        replaced,
    }
}

/// A finding of the report: a general note, or one check summed over the rows that have it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub check: Check,
    pub message: String,
    /// Rows (1-based sheet rows) with this check, at most [`FINDING_LINES`].
    pub lines: Vec<usize>,
    /// Rows with this check (0 for a general note).
    pub count: usize,
}

/// Rows listed in one finding.
pub const FINDING_LINES: usize = 20;

impl Finding {
    pub fn to_json(&self) -> String {
        let lines = json::array(self.lines.iter().map(|l| l.to_string()));
        Obj::new()
            .str("rule", &format!("mailmerge/{}", self.check.id()))
            .str("severity", self.check.severity().code())
            .str("message", &self.message)
            .num("count", self.count)
            .raw("lines", &lines)
            .end()
    }
}

/// The findings of a merge: general notes first, then one per check found in rows, most
/// serious first.
pub fn findings(m: &Merged) -> Vec<Finding> {
    let mut out: Vec<Finding> = m
        .general
        .iter()
        .map(|n| Finding { check: n.check, message: n.message.clone(), lines: Vec::new(), count: 0 })
        .collect();
    for &c in Check::ALL {
        let rows: Vec<usize> =
            m.messages.iter().filter(|msg| msg.notes.iter().any(|n| n.check == c)).map(|msg| msg.line).collect();
        if rows.is_empty() {
            continue;
        }
        let shown: Vec<String> = rows.iter().take(10).map(|l| l.to_string()).collect();
        let more = if rows.len() > 10 { format!(" 외 {}명", rows.len() - 10) } else { String::new() };
        out.push(Finding {
            check: c,
            message: format!("{}명: {} ({}행{more})", rows.len(), c.about(), shown.join(", ")),
            lines: rows.iter().take(FINDING_LINES).copied().collect(),
            count: rows.len(),
        });
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.check.severity()));
    out
}

/// Whether nothing reaches `fail_on`.
pub fn is_ok(found: &[Finding], fail_on: Option<Severity>) -> bool {
    match fail_on {
        None => true,
        Some(s) => found.iter().all(|f| f.check.severity() < s),
    }
}

/// The list part of a report.
pub fn list_json(book: &Book, list: &List) -> String {
    let sheets = json::array(
        book.sheets
            .iter()
            .map(|s| Obj::new().str("name", &s.name).bool("hidden", s.hidden).num("rows", s.grid.len()).end()),
    );
    Obj::new()
        .str("name", &book.name)
        .str("kind", book.kind)
        .opt_str("encoding", book.encoding)
        .raw("sheets", &sheets)
        .num("sheet", list.sheet)
        .num("header_row", list.header_row + 1)
        .bool("header_sure", list.header_sure)
        .raw("columns", &json::array(list.columns.iter().map(|c| json::string(c))))
        .num("rows", list.rows.len())
        .end()
}

/// One message in a report.
pub fn message_json(msg: &Message) -> String {
    Obj::new()
        .num("index", msg.index)
        .num("line", msg.line)
        .str("to", &msg.to)
        .bool("to_ok", msg.to_ok)
        .str("subject", &msg.subject)
        .str("text", &msg.text)
        .num("bytes", msg.bytes)
        .num("subject_bytes", msg.subject_bytes)
        .opt_str("kind", msg.kind.map(Kind::code))
        .raw("notes", &json::array(msg.notes.iter().map(Note::to_json)))
        .end()
}

/// The report after `ok` and `findings`: `list`, `channel`, `to`, `template`, `counts`,
/// `messages` (the first `preview`). An object.
pub fn report_rest(book: &Book, list: &List, m: &Merged, preview: usize) -> String {
    let to = Obj::new()
        .opt_str("column", m.to_col.and_then(|c| m.columns.get(c)).map(String::as_str))
        .bool("guessed", m.to_guessed)
        .end();
    let missing: Vec<String> = m
        .template
        .fields()
        .into_iter()
        .chain(m.subject.fields())
        .filter(|f| template::find_column(&m.columns, f).is_none())
        .map(json::string)
        .collect();
    let bare =
        json::array(m.template.bare().iter().map(|(w, both)| Obj::new().str("written", w).str("both", both).end()));
    let replaced = json::array(m.replaced.iter().map(|(f, t)| Obj::new().str("from", f).str("to", t).end()));
    let tpl = Obj::new()
        .raw("fields", &json::array(m.template.fields().into_iter().chain(m.subject.fields()).map(json::string)))
        .raw("missing", &json::array(missing))
        .num("particles", m.template.particles() + m.subject.particles())
        .raw("bare", &bare)
        .opt_str("fixed", m.fixed_template.as_deref())
        .raw("replaced", &replaced)
        .end();
    let count = |k: Kind| m.messages.iter().filter(|x| x.kind == Some(k)).count();
    let counts = Obj::new()
        .num("messages", m.messages.len())
        .num("sms", count(Kind::Sms))
        .num("lms", count(Kind::Lms))
        .num("too_long", count(Kind::TooLong))
        .num("max_bytes", m.messages.iter().map(|x| x.bytes).max().unwrap_or(0))
        .num("high", m.messages.iter().filter(|x| x.worst() == Some(Severity::High)).count())
        .num("noted", m.messages.iter().filter(|x| !x.notes.is_empty()).count())
        .end();
    Obj::new()
        .raw("list", &list_json(book, list))
        .str("channel", m.channel.code())
        .raw("to", &to)
        .raw("template", &tpl)
        .raw("counts", &counts)
        .raw("messages", &json::array(m.messages.iter().take(preview).map(message_json)))
        .end()
}

/// `{"ok", "findings", ...rest}`: the report the page gets; the command line's `--json` line
/// is the same with `input` first.
pub fn report_object(ok: bool, found: &[Finding], rest: &str) -> String {
    let head = format!("{{\"ok\":{ok},\"findings\":{}", json::array(found.iter().map(Finding::to_json)));
    let body = rest.trim();
    let inner = body.strip_prefix('{').map(str::trim_start).unwrap_or("}");
    if inner.starts_with('}') { format!("{head}}}") } else { format!("{head},{inner}") }
}

/// What [`write`] made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub filename: String,
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    /// Cells of a CSV given a `'` in front ([`runs`]).
    pub guarded: usize,
}

/// Whether a spreadsheet that opens a CSV would run this cell instead of showing it: it
/// starts with `=`, `@`, a tab or a carriage return, or with `+` or `-` and is no number.
/// (`csvfix --formula-guard` guards the same cells.)
pub fn runs(cell: &str) -> bool {
    let number = |s: &str| s.contains(|c: char| c.is_ascii_digit()) && s.chars().all(|c| "0123456789,.%₩$".contains(c));
    match cell.strip_prefix(['+', '-', '@']) {
        Some(rest) => !rest.is_empty() && (cell.starts_with('@') || !number(rest)),
        None => cell.starts_with(['=', '\t', '\r']),
    }
}

/// The output's header: the recipient (if a column was found), the subject (if any), the
/// message, its size and kind (texts), the notes, then the list's own columns.
pub fn output_header(m: &Merged) -> Vec<String> {
    let mut h: Vec<String> = Vec::new();
    if m.to_col.is_some() {
        h.push(String::from("받는 사람"));
    }
    if !m.subject.segs.is_empty() {
        h.push(String::from("제목"));
    }
    h.push(String::from("문구"));
    if m.channel == Channel::Sms {
        h.push(String::from("바이트"));
        h.push(String::from("종류"));
    }
    h.push(String::from("확인할 점"));
    h.extend(m.columns.iter().cloned());
    h
}

/// One output row, as text.
pub fn output_row(m: &Merged, msg: &Message, row: &[String]) -> Vec<String> {
    let mut r: Vec<String> = Vec::new();
    if m.to_col.is_some() {
        r.push(msg.to.clone());
    }
    if !m.subject.segs.is_empty() {
        r.push(msg.subject.clone());
    }
    r.push(msg.text.clone());
    if m.channel == Channel::Sms {
        r.push(msg.bytes.to_string());
        r.push(String::from(msg.kind.map_or("", Kind::label)));
    }
    r.push(msg.notes.iter().map(|n| format!("{}: {}", n.check.about(), n.message)).collect::<Vec<_>>().join(" / "));
    r.extend(row.iter().cloned());
    r
}

/// Writes every message (with the list's columns) as `target`.
pub fn write(book: &Book, list: &List, m: &Merged, target: Target) -> Output {
    let header = output_header(m);
    let rows: Vec<Vec<String>> = m
        .messages
        .iter()
        .map(|msg| output_row(m, msg, list.rows.get(msg.index).map(|r| r.1.as_slice()).unwrap_or(&[])))
        .collect();
    let filename = format!("{} 문구{}", read::stem(&book.name), target.suffix());
    let mut guarded = 0;
    let bytes = match target {
        Target::Xlsx => {
            let bytes_col = header.iter().position(|h| h == "바이트" && m.channel == Channel::Sms);
            let text_cols: Vec<usize> = (0..header.len()).filter(|c| Some(*c) != bytes_col).collect();
            let mut w = WorkbookWriter::new();
            w.start_sheet("문구", SheetOptions { header_rows: 1, text_columns: text_cols, autofilter: true });
            w.push_row(&header.iter().map(|h| Value::Text(h)).collect::<Vec<_>>());
            for r in &rows {
                let cells: Vec<Value> = r
                    .iter()
                    .enumerate()
                    .map(|(c, v)| {
                        if v.is_empty() {
                            Value::Empty
                        } else if Some(c) == bytes_col {
                            Value::Number(v)
                        } else {
                            Value::Text(v)
                        }
                    })
                    .collect();
                w.push_row(&cells);
            }
            let pkg = w.finish();
            let mut z = zipkit::write::Writer::new();
            for p in &pkg.parts {
                let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(6), ..Default::default() };
                z.add_file(p.name.as_bytes(), &p.data, &fo).expect("workbook parts have short names");
            }
            z.finish(b"")
        }
        Target::Csv => {
            let mut text = String::new();
            for mut r in std::iter::once(header).chain(rows) {
                for cell in r.iter_mut().filter(|c| runs(c)) {
                    cell.insert(0, '\'');
                    guarded += 1;
                }
                let refs: Vec<&str> = r.iter().map(String::as_str).collect();
                csv::write_row(&mut text, &refs, b',', "\r\n");
            }
            hanenc::utf8::encode_with_bom(&text)
        }
    };
    Output { filename, mime: target.mime(), bytes, guarded }
}
