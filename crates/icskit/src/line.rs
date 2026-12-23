//! Physical lines, unfolding, content lines and folding (RFC 5545 §3.1).
//!
//! A content line is `NAME *(";" PARAM) ":" VALUE`, at most 75 octets per
//! physical line; a longer line continues on lines that start with one space
//! or tab. The fold must not split a UTF-8 sequence: a reader that decodes
//! each physical line on its own (many do) turns a Hangul syllable cut in
//! two into replacement characters. [`fold`] cuts only at character
//! boundaries; [`scan`] reports files whose folds cut a character.
use alloc::string::String;
use alloc::vec::Vec;

/// Longest physical line in octets, CRLF not counted (RFC 5545 §3.1).
pub const MAX_OCTETS: usize = 75;

/// Appends `line` to `out` folded at [`MAX_OCTETS`] octets, never inside a
/// character, each physical line ended by CRLF. A continuation line starts
/// with one space, so it carries at most 74 octets of the line.
///
/// ```
/// let mut out = String::new();
/// icskit::fold(&mut out, &format!("SUMMARY:{}", "가".repeat(30)));
/// let lines: Vec<&str> = out.split("\r\n").collect();
/// assert_eq!(lines.len(), 3); // two physical lines and the empty rest after the last CRLF
/// assert!(lines.iter().all(|l| l.len() <= 75));
/// assert_eq!(icskit::unfold(&out), format!("SUMMARY:{}\r\n", "가".repeat(30)));
/// ```
pub fn fold(out: &mut String, line: &str) {
    let mut start = 0;
    let mut limit = MAX_OCTETS;
    while line.len() - start > limit {
        let mut cut = start + limit;
        while !line.is_char_boundary(cut) {
            cut -= 1;
        }
        out.push_str(&line[start..cut]);
        out.push_str("\r\n ");
        start = cut;
        limit = MAX_OCTETS - 1;
    }
    out.push_str(&line[start..]);
    out.push_str("\r\n");
}

/// Removes every fold (a line break followed by one space or tab) from
/// `text`: the inverse of [`fold`]. Line breaks are CRLF, LF or CR.
pub fn unfold(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut from = 0;
    while i < b.len() {
        let brk = match b[i] {
            b'\r' if b.get(i + 1) == Some(&b'\n') => 2,
            b'\r' | b'\n' => 1,
            _ => {
                i += 1;
                continue;
            }
        };
        if matches!(b.get(i + brk), Some(b' ' | b'\t')) {
            out.push_str(&text[from..i]);
            i += brk + 1;
            from = i;
        } else {
            i += brk;
        }
    }
    out.push_str(&text[from..]);
    out
}

/// How a physical line ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eol {
    CrLf,
    Lf,
    Cr,
    /// The last line of a file without a final line break.
    End,
}

/// A count of lines with some property and the first such line (1-based).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub n: u32,
    pub first: u32,
}

impl Count {
    pub(crate) fn add(&mut self, line: u32) {
        self.add_n(line, 1);
    }

    pub(crate) fn add_n(&mut self, line: u32, n: u32) {
        if n == 0 {
            return;
        }
        if self.n == 0 || line < self.first {
            self.first = line;
        }
        self.n = self.n.saturating_add(n);
    }
}

/// What the line layer saw in a file, before any content line is read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// The file starts with a UTF-8 byte order mark (dropped before reading).
    pub bom: bool,
    /// Physical lines ended by LF alone.
    pub lf: Count,
    /// Physical lines ended by CR alone.
    pub cr: Count,
    /// Physical lines longer than 75 octets.
    pub long: Count,
    /// Physical pieces cut inside a UTF-8 character by a fold: the logical
    /// line is valid UTF-8, these pieces of it are not.
    pub split: Count,
    /// Logical lines that are not UTF-8 even when unfolded (read with
    /// U+FFFD in place of the bad bytes), or that are only by chance: `홍창호`
    /// in CP949 is `ȫâȣ` in UTF-8. Such a line counts when nothing else in
    /// the file says that it is UTF-8 (a byte order mark, another letter).
    pub not_utf8: Count,
    /// Logical lines with control characters other than tab.
    pub control: Count,
    /// Physical lines in the file.
    pub lines: u32,
}

/// One unfolded (logical) line and the physical line it starts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Logical {
    pub text: String,
    pub line: u32,
}

/// Splits `bytes` into logical lines, unfolding continuation lines, and
/// records what [`Layout`] describes. Blank lines are skipped. Bytes that are
/// not UTF-8 are read as U+FFFD.
pub fn scan(bytes: &[u8]) -> (Vec<Logical>, Layout) {
    let mut lay = Layout::default();
    let mut b = bytes;
    if b.starts_with(b"\xEF\xBB\xBF") {
        lay.bom = true;
        b = &b[3..];
    }
    let mut out: Vec<Logical> = Vec::new();
    // The logical line being built: its bytes, first line, and how many of
    // its physical pieces were not UTF-8 on their own.
    let mut cur: Vec<u8> = Vec::new();
    let mut cur_line = 0u32;
    let mut cur_split = 0u32;
    let mut open = false;
    let mut i = 0;
    let mut no = 0u32;
    let mut chance = Chance { sure: lay.bom, ..Chance::default() };
    while i < b.len() {
        no = no.saturating_add(1);
        let start = i;
        while i < b.len() && b[i] != b'\r' && b[i] != b'\n' {
            i += 1;
        }
        let end = i;
        let eol = if i >= b.len() {
            Eol::End
        } else if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') {
            i += 2;
            Eol::CrLf
        } else if b[i] == b'\r' {
            i += 1;
            Eol::Cr
        } else {
            i += 1;
            Eol::Lf
        };
        match eol {
            Eol::Lf => lay.lf.add(no),
            Eol::Cr => lay.cr.add(no),
            _ => {}
        }
        let phys = &b[start..end];
        if phys.len() > MAX_OCTETS {
            lay.long.add(no);
        }
        let cont = matches!(phys.first(), Some(b' ' | b'\t'));
        if cont && open {
            let piece = &phys[1..];
            if core::str::from_utf8(piece).is_err() {
                cur_split += 1;
            }
            cur.extend_from_slice(piece);
            continue;
        }
        if open {
            push_logical(&mut out, &mut lay, &mut chance, &cur, cur_line, cur_split);
            cur.clear();
            open = false;
        }
        if phys.iter().all(|c| *c == b' ' || *c == b'\t') {
            continue; // blank line, or a continuation with nothing to continue
        }
        cur.extend_from_slice(phys);
        cur_line = no;
        cur_split = u32::from(core::str::from_utf8(phys).is_err());
        open = true;
    }
    if open {
        push_logical(&mut out, &mut lay, &mut chance, &cur, cur_line, cur_split);
    }
    if !chance.sure {
        lay.not_utf8.add_n(chance.lines.first, chance.lines.n);
    }
    // A file that is only a byte order mark still has its first line.
    lay.lines = if lay.bom { no.max(1) } else { no };
    (out, lay)
}

/// Lines that read as CP949 as well as they do as UTF-8.
#[derive(Default)]
struct Chance {
    lines: Count,
    /// Something in the file is UTF-8 and nothing else.
    sure: bool,
}

impl Chance {
    /// Takes a line that is UTF-8. Hangul in CP949 is a byte B0–C8 and one
    /// A1–FE; where they are C2–C8 and A1–BF they are UTF-8 as well, a
    /// character from U+00A1 to U+023F whose low six bits are 21 or more.
    fn see(&mut self, s: &str, line: u32) {
        if self.sure || s.is_ascii() {
            return;
        }
        let hangul = |c: char| ('\u{a1}'..='\u{23f}').contains(&c) && (c as u32 & 0x3f) >= 0x21;
        if s.chars().any(|c| !c.is_ascii() && !hangul(c)) {
            self.sure = true;
            return;
        }
        // Two syllables or more and nothing but them make a Korean word when
        // one has a lead byte C6–C8 (퉤 to 효), a letter from U+01A1 up that
        // other languages have only among ASCII ones, if at all. With C2–C5
        // alone 체크 is `üũ`, and cannot be told from `üç` or `þú`.
        let korean = |w: &str| w.chars().nth(1).is_some() && !w.contains(|c: char| c.is_ascii()) && w.contains(|c| c > '\u{180}');
        if s.split(|c: char| c.is_ascii() && !c.is_ascii_alphabetic()).any(korean) {
            self.lines.add(line);
        }
    }
}

fn push_logical(out: &mut Vec<Logical>, lay: &mut Layout, chance: &mut Chance, bytes: &[u8], line: u32, bad_pieces: u32) {
    let text = match core::str::from_utf8(bytes) {
        Ok(s) => {
            chance.see(s, line);
            lay.split.add_n(line, bad_pieces);
            String::from(s)
        }
        Err(_) => {
            lay.not_utf8.add(line);
            lossy(bytes)
        }
    };
    if text.chars().any(|c| (c < ' ' && c != '\t') || c == '\u{7f}') {
        lay.control.add(line);
    }
    out.push(Logical { text, line });
}

/// `bytes` as UTF-8 with U+FFFD for each maximal invalid sequence.
pub(crate) fn lossy(mut bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len());
    loop {
        match core::str::from_utf8(bytes) {
            Ok(rest) => {
                s.push_str(rest);
                return s;
            }
            Err(e) => {
                let good = e.valid_up_to();
                // The prefix was just checked to be UTF-8.
                s.push_str(core::str::from_utf8(&bytes[..good]).unwrap_or(""));
                s.push('\u{FFFD}');
                let skip = e.error_len().unwrap_or(bytes.len() - good);
                bytes = &bytes[good + skip..];
            }
        }
    }
}

/// One parameter of a content line: `NAME=V1,V2`. A parameter without `=`
/// (seen in vCard 2.1 style lines) has no values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Param {
    /// Upper case.
    pub name: String,
    /// Each value with its quotes removed and RFC 6868 `^n`, `^^`, `^'`
    /// decoded.
    pub values: Vec<String>,
}

/// One content line: `NAME;PARAMS:VALUE`, the value still escaped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prop {
    /// Upper case.
    pub name: String,
    pub params: Vec<Param>,
    /// The raw value: TEXT escapes (`\,` `\;` `\n` `\\`) are not decoded.
    pub value: String,
    /// The physical line the content line starts on (1-based).
    pub line: u32,
}

impl Prop {
    /// The first value of parameter `name` (upper case), if present.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|p| p.name == name).and_then(|p| p.values.first()).map(String::as_str)
    }
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-'
}

/// Reads one logical line into a [`Prop`]; `Err` gives the reason in Korean.
pub fn parse_line(text: &str, line: u32) -> Result<Prop, &'static str> {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() && is_name_char(b[i] as char) {
        i += 1;
    }
    if i == 0 {
        return Err("속성 이름이 없어요");
    }
    let name = text[..i].to_ascii_uppercase();
    let mut params = Vec::new();
    loop {
        match b.get(i) {
            Some(b':') => break,
            Some(b';') => {
                i += 1;
                let s = i;
                while i < b.len() && is_name_char(b[i] as char) {
                    i += 1;
                }
                if s == i {
                    return Err("매개변수 이름이 없어요");
                }
                let pname = text[s..i].to_ascii_uppercase();
                let mut values = Vec::new();
                if b.get(i) == Some(&b'=') {
                    i += 1;
                    loop {
                        if b.get(i) == Some(&b'"') {
                            let s = i + 1;
                            let Some(q) = b[s..].iter().position(|c| *c == b'"') else {
                                return Err("따옴표가 닫히지 않았어요");
                            };
                            values.push(caret(&text[s..s + q]));
                            i = s + q + 1;
                        } else {
                            let s = i;
                            while i < b.len() && !matches!(b[i], b',' | b';' | b':' | b'"') {
                                i += 1;
                            }
                            if b.get(i) == Some(&b'"') {
                                return Err("매개변수 값 가운데에 따옴표가 있어요");
                            }
                            values.push(caret(&text[s..i]));
                        }
                        if b.get(i) == Some(&b',') {
                            i += 1;
                        } else {
                            break;
                        }
                    }
                }
                params.push(Param { name: pname, values });
            }
            None => return Err("콜론(:)이 없어요"),
            Some(_) if !text.contains(':') => return Err("콜론(:)이 없어요"),
            Some(_) => return Err("속성 이름에 쓸 수 없는 글자가 있어요"),
        }
    }
    Ok(Prop { name, params, value: String::from(&text[i + 1..]), line })
}

/// RFC 6868: `^n` is a line break, `^^` a caret, `^'` a double quote; any
/// other caret stays.
fn caret(s: &str) -> String {
    if !s.contains('^') {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '^' {
            match it.peek() {
                Some('n') => {
                    out.push('\n');
                    it.next();
                }
                Some('^') => {
                    out.push('^');
                    it.next();
                }
                Some('\'') => {
                    out.push('"');
                    it.next();
                }
                _ => out.push('^'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A parameter value as it must be written: quoted when it holds `:`, `;`
/// or `,`, with RFC 6868 escapes for `^`, `"` and line breaks. Other control
/// characters than a tab have no place in one (RFC 5545 §3.1) and are dropped.
pub fn param_value(v: &str) -> String {
    let mut s = String::with_capacity(v.len() + 2);
    let quote = v.contains([':', ';', ',']);
    if quote {
        s.push('"');
    }
    let mut it = v.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '^' => s.push_str("^^"),
            '"' => s.push_str("^'"),
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                s.push_str("^n");
            }
            '\n' => s.push_str("^n"),
            c if c.is_control() && c != '\t' => {}
            c => s.push(c),
        }
    }
    if quote {
        s.push('"');
    }
    s
}
