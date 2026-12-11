//! A JSON reader that keeps numbers as written. Strict where RFC 8259 is,
//! except for what API servers really send: a leading zero (`00123`),
//! `NaN`/`Infinity`, raw control characters and unknown escapes in strings
//! are kept as written and reported.
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::findings::{Check, Sink};
use crate::node::Node;

/// At most this many arrays, objects or XML elements may be open at once.
/// Deeper documents are refused ([`Check::TooDeep`]), so no reader or walk
/// here can run out of stack.
pub const MAX_DEPTH: usize = 256;

/// Why a document could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fail {
    pub check: Check,
    pub line: u32,
    pub message: String,
}

/// Turns byte offsets into line numbers, moving forward only (findings
/// come in document order, so the whole file is counted once).
pub(crate) struct Lines {
    pos: usize,
    line: u32,
}

impl Lines {
    pub fn new() -> Lines {
        Lines { pos: 0, line: 1 }
    }

    pub fn at(&mut self, b: &[u8], pos: usize) -> u32 {
        let pos = pos.min(b.len());
        if pos < self.pos {
            self.pos = 0;
            self.line = 1;
        }
        self.line += b[self.pos..pos].iter().filter(|&&c| c == b'\n').count() as u32;
        self.pos = pos;
        self.line
    }
}

/// Line and column (in characters, both from 1) of byte `pos`.
pub(crate) fn line_col(s: &str, pos: usize) -> (u32, u32) {
    let mut pos = pos.min(s.len());
    while !s.is_char_boundary(pos) {
        pos -= 1;
    }
    let before = &s[..pos];
    let line = 1 + before.bytes().filter(|&c| c == b'\n').count() as u32;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, 1 + before[start..].chars().count() as u32)
}

struct P<'a, 'k> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
    sink: &'k mut Sink,
    lines: Lines,
}

/// Reads one JSON document.
pub(crate) fn parse(s: &str, sink: &mut Sink) -> Result<Node, Fail> {
    let mut p = P { s, b: s.as_bytes(), i: 0, sink, lines: Lines::new() };
    p.ws();
    let v = p.value(0)?;
    p.ws();
    if p.i < p.b.len() {
        return Err(p.fail("값이 끝난 뒤에 글자가 더 있어요(JSON 문서는 값 하나여야 해요)"));
    }
    Ok(v)
}

impl P<'_, '_> {
    fn fail(&self, what: &str) -> Fail {
        let (line, col) = line_col(self.s, self.i);
        let near = match self.s[self.i.min(self.s.len())..].chars().next() {
            Some(c) if !c.is_control() => format!(" '{c}' 근처"),
            Some(_) => String::from(" 제어 문자 근처"),
            None => String::from(" 파일 끝"),
        };
        Fail {
            check: Check::ParseError,
            line,
            message: format!("JSON 문법 오류({line}번째 줄 {col}번째 글자,{near}): {what}"),
        }
    }

    fn note(&mut self, check: Check, at: usize, message: impl FnOnce() -> String) {
        if self.sink.full(check) {
            self.sink.add_lazy(check, 0, message);
        } else {
            let line = self.lines.at(self.b, at);
            self.sink.add_lazy(check, line, message);
        }
    }

    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn value(&mut self, depth: usize) -> Result<Node, Fail> {
        let Some(&c) = self.b.get(self.i) else {
            return Err(self.fail("값이 와야 하는데 파일이 끝났어요"));
        };
        match c {
            b'{' | b'[' if depth >= MAX_DEPTH => {
                let line = line_col(self.s, self.i).0;
                Err(Fail {
                    check: Check::TooDeep,
                    line,
                    message: format!("{line}번째 줄: 객체·배열이 {MAX_DEPTH}단계 넘게 겹쳐 있어 읽지 않았어요"),
                })
            }
            b'{' => self.object(depth),
            b'[' => self.array(depth),
            b'"' => Ok(Node::Str(self.string()?)),
            b't' => self.literal("true", Node::Bool(true)),
            b'f' => self.literal("false", Node::Bool(false)),
            b'n' => self.literal("null", Node::Null),
            b'-' | b'0'..=b'9' | b'N' | b'I' => self.number(),
            _ => Err(self.fail("값(객체, 배열, 문자열, 숫자, true, false, null)이 와야 해요")),
        }
    }

    fn literal(&mut self, word: &str, node: Node) -> Result<Node, Fail> {
        if self.b[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(node)
        } else {
            Err(self.fail("true, false, null 중 하나를 잘못 썼어요"))
        }
    }

    fn object(&mut self, depth: usize) -> Result<Node, Fail> {
        let open = self.i;
        self.i += 1;
        let mut pairs: Vec<(String, Node)> = Vec::new();
        self.ws();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(Node::Obj(pairs));
        }
        loop {
            self.ws();
            if self.b.get(self.i) != Some(&b'"') {
                return Err(self.fail("객체의 키는 큰따옴표로 감싼 문자열이어야 해요"));
            }
            let k = self.string()?;
            self.ws();
            if self.b.get(self.i) != Some(&b':') {
                return Err(self.fail("키 뒤에 쌍점(:)이 와야 해요"));
            }
            self.i += 1;
            self.ws();
            let v = self.value(depth + 1)?;
            pairs.push((k, v));
            self.ws();
            match self.b.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    break;
                }
                _ => return Err(self.fail("쉼표(,)나 닫는 중괄호(})가 와야 해요")),
            }
        }
        if let Some(k) = first_duplicate(&pairs) {
            let k = String::from(k);
            self.note(Check::DuplicateKey, open, || {
                format!("한 객체에 같은 키가 두 번 이상 있어요(\"{k}\"): 마지막 값을 썼어요")
            });
        }
        Ok(Node::Obj(pairs))
    }

    fn array(&mut self, depth: usize) -> Result<Node, Fail> {
        self.i += 1;
        let mut items = Vec::new();
        self.ws();
        if self.b.get(self.i) == Some(&b']') {
            self.i += 1;
            return Ok(Node::Arr(items));
        }
        loop {
            self.ws();
            items.push(self.value(depth + 1)?);
            self.ws();
            match self.b.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return Ok(Node::Arr(items));
                }
                _ => return Err(self.fail("쉼표(,)나 닫는 대괄호(])가 와야 해요")),
            }
        }
    }

    fn number(&mut self) -> Result<Node, Fail> {
        let start = self.i;
        let b = self.b;
        if b[self.i] == b'-' {
            self.i += 1;
        }
        for word in ["NaN", "Infinity"] {
            if b[self.i..].starts_with(word.as_bytes()) && (word == "Infinity" || self.i == start) {
                self.i += word.len();
                let raw = String::from(&self.s[start..self.i]);
                let shown = raw.clone();
                self.note(Check::NonStandardNumber, start, || {
                    format!("JSON에 없는 숫자 {shown}: 글자 그대로 두었어요")
                });
                return Ok(Node::Num(raw));
            }
        }
        let digits = |p: &mut Self| {
            let s = p.i;
            while p.i < b.len() && b[p.i].is_ascii_digit() {
                p.i += 1;
            }
            p.i - s
        };
        let int_at = self.i;
        let n = digits(self);
        if n == 0 {
            return Err(self.fail("숫자가 와야 해요"));
        }
        if n > 1 && b[int_at] == b'0' {
            let raw = String::from(&self.s[start..self.i]);
            self.note(Check::LeadingZeroNumber, start, || {
                format!("0으로 시작하는 숫자예요({raw}): 쓴 그대로 두었어요")
            });
        }
        if b.get(self.i) == Some(&b'.') {
            self.i += 1;
            if digits(self) == 0 {
                return Err(self.fail("소수점 뒤에 숫자가 와야 해요"));
            }
        }
        if matches!(b.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(b.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if digits(self) == 0 {
                return Err(self.fail("지수(e) 뒤에 숫자가 와야 해요"));
            }
        }
        Ok(Node::Num(String::from(&self.s[start..self.i])))
    }

    fn hex4(&self, at: usize) -> Option<u32> {
        let h = self.b.get(at..at + 4)?;
        let mut v = 0u32;
        for &c in h {
            v = v * 16 + (c as char).to_digit(16)?;
        }
        Some(v)
    }

    fn string(&mut self) -> Result<String, Fail> {
        let open = self.i;
        self.i += 1;
        let b = self.b;
        let mut out = String::new();
        loop {
            let start = self.i;
            while self.i < b.len() && b[self.i] != b'"' && b[self.i] != b'\\' && b[self.i] >= 0x20 {
                self.i += 1;
            }
            out.push_str(&self.s[start..self.i]);
            let Some(&c) = b.get(self.i) else {
                self.i = open;
                return Err(self.fail("문자열이 닫히지 않았어요(\" 없음)"));
            };
            match c {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\\' => self.escape(&mut out)?,
                _ => {
                    let at = self.i;
                    self.note(Check::ControlChar, at, || {
                        format!("문자열 안에 제어 문자(U+{:04X})가 그대로 있어요: JSON에서는 \\u로 써야 해요", c)
                    });
                    out.push(c as char);
                    self.i += 1;
                }
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Result<(), Fail> {
        let at = self.i;
        let Some(&e) = self.b.get(at + 1) else {
            return Err(self.fail("문자열이 닫히지 않았어요(\\ 뒤에 파일 끝)"));
        };
        let simple = match e {
            b'"' => Some('"'),
            b'\\' => Some('\\'),
            b'/' => Some('/'),
            b'b' => Some('\u{8}'),
            b'f' => Some('\u{c}'),
            b'n' => Some('\n'),
            b'r' => Some('\r'),
            b't' => Some('\t'),
            _ => None,
        };
        if let Some(c) = simple {
            out.push(c);
            self.i += 2;
            return Ok(());
        }
        if e == b'u' {
            if let Some(u) = self.hex4(at + 2) {
                self.i += 6;
                if (0xD800..0xDC00).contains(&u) {
                    if self.b.get(self.i..self.i + 2) == Some(b"\\u") {
                        if let Some(lo) = self.hex4(self.i + 2).filter(|lo| (0xDC00..0xE000).contains(lo)) {
                            self.i += 6;
                            let c = 0x10000 + ((u - 0xD800) << 10) + (lo - 0xDC00);
                            out.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
                            return Ok(());
                        }
                    }
                } else if let Some(c) = char::from_u32(u).filter(|_| !(0xDC00..0xE000).contains(&u)) {
                    out.push(c);
                    return Ok(());
                }
                self.note(Check::LoneSurrogate, at, || format!("짝 없는 서로게이트 \\u{u:04X}: �(U+FFFD)로 바꿨어요"));
                out.push('\u{FFFD}');
                return Ok(());
            }
        }
        // Not an escape JSON has: keep the backslash and the character.
        let c = self.s[at + 1..].chars().next().unwrap_or('\\');
        self.note(Check::BadEscape, at, || format!("JSON에 없는 이스케이프 \\{c}: 글자 그대로 두었어요"));
        out.push('\\');
        out.push(c);
        self.i = at + 1 + c.len_utf8();
        Ok(())
    }
}

/// The first key that appears twice among `pairs`.
fn first_duplicate(pairs: &[(String, Node)]) -> Option<&str> {
    if pairs.len() <= 8 {
        for (i, (k, _)) in pairs.iter().enumerate() {
            if pairs[..i].iter().any(|(j, _)| j == k) {
                return Some(k);
            }
        }
        return None;
    }
    let mut keys: Vec<(&str, usize)> = pairs.iter().enumerate().map(|(i, (k, _))| (k.as_str(), i)).collect();
    keys.sort_unstable();
    keys.windows(2).filter(|w| w[0].0 == w[1].0).map(|w| w[1]).min_by_key(|&(_, i)| i).map(|(k, _)| k)
}
