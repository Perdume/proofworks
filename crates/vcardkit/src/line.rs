//! Physical lines, unfolding, content lines and folding.
//!
//! A content line is `[GROUP "."] NAME *(";" PARAM) ":" VALUE`. vCard 3.0
//! and 4.0 fold a line longer than 75 octets onto continuation lines that
//! start with one space or tab (RFC 6350 §3.2). vCard 2.1 files from phones
//! also continue a QUOTED-PRINTABLE value on the next line after a soft
//! line break (`=` at the end of a line, the next line taken as it is) and
//! a BASE64 photo on lines that start with no space at all. A fold must not
//! split a UTF-8 sequence: a reader that decodes each physical line on its
//! own turns a Hangul syllable cut in two into replacement characters.
//! [`fold`] cuts only at character boundaries; [`scan`] reports files whose
//! folds cut a character.
use alloc::string::String;
use alloc::vec::Vec;

/// Longest physical line in octets, CRLF not counted.
pub const MAX_OCTETS: usize = 75;

/// Appends `line` to `out` folded at [`MAX_OCTETS`] octets, never inside a
/// character, each physical line ended by CRLF. A continuation line starts
/// with one space, so it carries at most 74 octets of the line.
///
/// ```
/// let mut out = String::new();
/// vcardkit::fold(&mut out, &format!("NOTE:{}", "가".repeat(30)));
/// let lines: Vec<&str> = out.split("\r\n").collect();
/// assert_eq!(lines.len(), 3); // two physical lines and the empty rest after the last CRLF
/// assert!(lines.iter().all(|l| l.len() <= 75));
/// assert_eq!(vcardkit::unfold(&out), format!("NOTE:{}\r\n", "가".repeat(30)));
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
        if self.n == 0 {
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
    /// Physical lines in the file.
    pub lines: u32,
}

/// One logical line: its bytes with folds removed, and the physical line it
/// starts on. A QUOTED-PRINTABLE soft line break stays in the bytes as `=`
/// followed by LF, so the decoder still sees where it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Logical {
    pub raw: Vec<u8>,
    pub line: u32,
    /// A QUOTED-PRINTABLE value ended with a soft line break and nothing
    /// to continue it (the file ended, or the next line ends the contact).
    pub dangling: bool,
}

struct Open {
    raw: Vec<u8>,
    line: u32,
    /// Where the colon after the name and parameters is, once seen.
    colon: Option<usize>,
    in_quote: bool,
    qp: bool,
    b64: bool,
    split: u32,
    dangling: bool,
}

impl Open {
    fn new(phys: &[u8], line: u32) -> Open {
        let mut o = Open {
            raw: Vec::with_capacity(phys.len()),
            line,
            colon: None,
            in_quote: false,
            qp: false,
            b64: false,
            split: u32::from(core::str::from_utf8(phys).is_err()),
            dangling: false,
        };
        o.append(phys);
        o
    }

    /// Appends a folded piece, looking for the colon in it while the
    /// header (name and parameters) is still open.
    fn append(&mut self, piece: &[u8]) {
        let at = self.raw.len();
        self.raw.extend_from_slice(piece);
        if self.colon.is_some() {
            return;
        }
        for (k, c) in piece.iter().enumerate() {
            match c {
                b'"' => self.in_quote = !self.in_quote,
                b':' if !self.in_quote => {
                    self.colon = Some(at + k);
                    let (qp, b64) = encodings(&self.raw[..at + k]);
                    self.qp = qp;
                    self.b64 = b64;
                    return;
                }
                _ => {}
            }
        }
    }

    /// The value so far ends with a QUOTED-PRINTABLE soft line break (`=`,
    /// perhaps followed by transport padding).
    fn soft_break(&self) -> bool {
        let Some(colon) = self.colon else { return false };
        if !self.qp {
            return false;
        }
        // Transport padding is a few spaces; looking further back would make
        // a line of a million folded spaces quadratic.
        let v = &self.raw[colon + 1..];
        let tail = &v[v.len().saturating_sub(64)..];
        let end = tail.iter().rposition(|c| *c != b' ' && *c != b'\t');
        end.is_some_and(|e| tail[e] == b'=')
    }
}

/// Whether a header (`NAME;PARAMS`) asks for QUOTED-PRINTABLE or BASE64.
fn encodings(header: &[u8]) -> (bool, bool) {
    let (mut qp, mut b64) = (false, false);
    for p in header.split(|c| *c == b';').skip(1) {
        let p = trim_ascii(p);
        let v = match p.iter().position(|c| *c == b'=') {
            Some(eq) if p[..eq].eq_ignore_ascii_case(b"ENCODING") => &p[eq + 1..],
            Some(_) => continue,
            None => p,
        };
        for v in v.split(|c| *c == b',') {
            let v = trim_ascii(v);
            if v.eq_ignore_ascii_case(b"QUOTED-PRINTABLE") {
                qp = true;
            } else if v.eq_ignore_ascii_case(b"BASE64") || v.eq_ignore_ascii_case(b"B") {
                b64 = true;
            }
        }
    }
    (qp, b64)
}

fn trim_ascii(mut s: &[u8]) -> &[u8] {
    while let [b' ' | b'\t', rest @ ..] = s {
        s = rest;
    }
    while let [rest @ .., b' ' | b'\t'] = s {
        s = rest;
    }
    s
}

fn is_b64(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=')
}

/// `BEGIN:VCARD` or `END:VCARD` (any case): a QUOTED-PRINTABLE soft line
/// break never continues onto one of these.
fn is_card_edge(phys: &[u8]) -> bool {
    let t = trim_ascii(phys);
    t.eq_ignore_ascii_case(b"BEGIN:VCARD") || t.eq_ignore_ascii_case(b"END:VCARD")
}

/// Splits `bytes` into logical lines, unfolding continuation lines (folds,
/// QUOTED-PRINTABLE soft line breaks, BASE64 lines without a leading space),
/// and records what [`Layout`] describes. Blank lines are skipped.
pub fn scan(bytes: &[u8]) -> (Vec<Logical>, Layout) {
    let mut lay = Layout::default();
    let mut b = bytes;
    if b.starts_with(b"\xEF\xBB\xBF") {
        lay.bom = true;
        b = &b[3..];
    }
    let mut out: Vec<Logical> = Vec::new();
    let mut open: Option<Open> = None;
    let mut i = 0;
    let mut no = 0u32;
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
        if let Some(o) = open.as_mut() {
            if o.soft_break() {
                if is_card_edge(phys) {
                    o.dangling = true;
                } else {
                    // Drop the transport padding after `=`; keep `=` and mark
                    // the break with LF for the decoder.
                    while matches!(o.raw.last(), Some(b' ' | b'\t')) {
                        o.raw.pop();
                    }
                    o.raw.push(b'\n');
                    o.raw.extend_from_slice(phys);
                    continue;
                }
            } else if matches!(phys.first(), Some(b' ' | b'\t')) {
                let piece = &phys[1..];
                if core::str::from_utf8(piece).is_err() {
                    o.split += 1;
                }
                o.append(piece);
                continue;
            } else if o.b64 && o.colon.is_some() && !phys.is_empty() && phys.iter().all(|c| is_b64(*c)) {
                o.raw.extend_from_slice(phys);
                continue;
            }
        }
        if let Some(o) = open.take() {
            push_logical(&mut out, &mut lay, o);
        }
        if phys.iter().all(|c| *c == b' ' || *c == b'\t') {
            continue; // blank line, or a continuation with nothing to continue
        }
        open = Some(Open::new(phys, no));
    }
    if let Some(mut o) = open.take() {
        if o.soft_break() {
            o.dangling = true;
        }
        push_logical(&mut out, &mut lay, o);
    }
    // A file that is only a byte order mark still has its first line.
    lay.lines = if lay.bom { no.max(1) } else { no };
    (out, lay)
}

fn push_logical(out: &mut Vec<Logical>, lay: &mut Layout, o: Open) {
    if o.split > 0 && core::str::from_utf8(&o.raw).is_ok() {
        lay.split.add_n(o.line, o.split);
    }
    out.push(Logical { raw: o.raw, line: o.line, dangling: o.dangling });
}

/// `bytes` as UTF-8 with U+FFFD for each maximal invalid sequence.
pub fn lossy(mut bytes: &[u8]) -> String {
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

/// One parameter of a content line: `NAME=V1,V2`. A vCard 2.1 parameter
/// without `=` (`TEL;CELL;PREF`) has its name and no values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Param {
    /// Upper case.
    pub name: String,
    /// Each value with its quotes removed and RFC 6868 `^n`, `^^`, `^'`
    /// decoded.
    pub values: Vec<String>,
}

/// One content line: `GROUP.NAME;PARAMS:VALUE`, the value still encoded
/// (QUOTED-PRINTABLE, BASE64, escapes) and in its own character set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prop {
    /// The group before the name (`item1` in `item1.TEL`), as written.
    pub group: Option<String>,
    /// Upper case.
    pub name: String,
    pub params: Vec<Param>,
    /// The raw value bytes. A QUOTED-PRINTABLE soft line break is `=` LF.
    pub value: Vec<u8>,
    /// The physical line the content line starts on (1-based).
    pub line: u32,
}

impl Prop {
    /// The first value of parameter `name` (upper case), if present.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params.iter().find(|p| p.name == name).and_then(|p| p.values.first()).map(String::as_str)
    }

    /// Parameters written without `=` (vCard 2.1 `TEL;CELL`).
    pub fn bare(&self) -> impl Iterator<Item = &str> {
        self.params.iter().filter(|p| p.values.is_empty()).map(|p| p.name.as_str())
    }
}

fn is_name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_'
}

/// Reads one logical line into a [`Prop`]; `Err` gives the reason in Korean.
pub fn parse_line(raw: &[u8], line: u32) -> Result<Prop, &'static str> {
    let b = raw;
    let mut i = 0;
    while i < b.len() && is_name_char(b[i]) {
        i += 1;
    }
    if i == 0 {
        return Err(if b.contains(&b':') { "속성 이름이 없어요" } else { "콜론(:)이 없어요" });
    }
    let mut group = None;
    let mut name_start = 0;
    if b.get(i) == Some(&b'.') {
        group = Some(lossy(&b[..i]));
        i += 1;
        name_start = i;
        while i < b.len() && is_name_char(b[i]) {
            i += 1;
        }
        if i == name_start {
            return Err("속성 이름이 없어요");
        }
    }
    let name = lossy(&b[name_start..i]).to_ascii_uppercase();
    let mut params = Vec::new();
    loop {
        match b.get(i) {
            Some(b':') => break,
            Some(b';') => {
                i += 1;
                while matches!(b.get(i), Some(b' ' | b'\t')) {
                    i += 1;
                }
                let s = i;
                while i < b.len() && is_name_char(b[i]) {
                    i += 1;
                }
                if s == i {
                    if matches!(b.get(i), Some(b':' | b';')) {
                        continue; // an empty parameter (`TEL;;CELL`), as phones write it
                    }
                    return Err("매개변수 이름이 없어요");
                }
                let pname = lossy(&b[s..i]).to_ascii_uppercase();
                let mut values = Vec::new();
                if b.get(i) == Some(&b'=') {
                    i += 1;
                    loop {
                        if b.get(i) == Some(&b'"') {
                            let s = i + 1;
                            let Some(q) = b[s..].iter().position(|c| *c == b'"') else {
                                return Err("따옴표가 닫히지 않았어요");
                            };
                            values.push(caret(&lossy(&b[s..s + q])));
                            i = s + q + 1;
                        } else {
                            let s = i;
                            while i < b.len() && !matches!(b[i], b',' | b';' | b':' | b'"') {
                                i += 1;
                            }
                            if b.get(i) == Some(&b'"') {
                                return Err("매개변수 값 가운데에 따옴표가 있어요");
                            }
                            values.push(caret(&lossy(&b[s..i])));
                        }
                        if b.get(i) == Some(&b',') {
                            i += 1;
                        } else {
                            break;
                        }
                    }
                } else {
                    while matches!(b.get(i), Some(b' ' | b'\t')) {
                        i += 1;
                    }
                }
                params.push(Param { name: pname, values });
            }
            None => return Err("콜론(:)이 없어요"),
            Some(_) if !b.contains(&b':') => return Err("콜론(:)이 없어요"),
            Some(_) => return Err("속성 이름에 쓸 수 없는 글자가 있어요"),
        }
    }
    Ok(Prop { group, name, params, value: b[i + 1..].to_vec(), line })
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
