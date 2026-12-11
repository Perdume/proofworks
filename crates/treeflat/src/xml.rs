//! An XML reader that turns elements into the same tree as JSON:
//!
//! * an element with neither attributes nor child elements is its text,
//!   exactly as written (`<amt>    82,500</amt>` is `"    82,500"`,
//!   `<a/>` is `""`);
//! * otherwise it is an object: attributes first as `@name`, then child
//!   elements by name in the order each name first appears (a name that
//!   appears more than once is an array, in document order), then `#text`
//!   when the element's own text is not only white space (as written when
//!   the element has no child elements, trimmed otherwise);
//! * names keep their prefixes as written (`ns2:item`); `xmlns`
//!   declarations are not attributes and are listed apart;
//! * line ends are normalized (CR LF and CR become LF), attribute values
//!   as XML says (a literal tab or line feed becomes a space); CDATA is
//!   text; comments and processing instructions are skipped;
//! * the five predefined entities and character references are decoded.
//!   An undefined entity (`&nbsp;`) or a bare `&` is kept as written and
//!   reported; a DOCTYPE is skipped (entities it defines are not used).
use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::findings::{Check, Sink};
use crate::json::{Fail, Lines, MAX_DEPTH, line_col};
use crate::node::Node;

/// What the XML reader found besides the tree.
pub(crate) struct XmlDoc {
    /// `{root name: root element}`.
    pub root: Node,
    pub declared: Option<String>,
    /// `xmlns` declarations in document order: (prefix, URI); the default
    /// namespace has the prefix "".
    pub namespaces: Vec<(String, String)>,
}

struct Open {
    name: String,
    attrs: Vec<(String, String)>,
    groups: Vec<(String, Vec<Node>)>,
    index: BTreeMap<String, usize>,
    text: String,
}

impl Open {
    fn add(&mut self, name: String, node: Node) {
        let at = if self.groups.len() < 8 {
            self.groups.iter().position(|g| g.0 == name)
        } else {
            if self.index.is_empty() {
                for (i, g) in self.groups.iter().enumerate() {
                    self.index.insert(g.0.clone(), i);
                }
            }
            self.index.get(&name).copied()
        };
        match at {
            Some(i) => self.groups[i].1.push(node),
            None => {
                if !self.index.is_empty() || self.groups.len() >= 8 {
                    self.index.insert(name.clone(), self.groups.len());
                }
                self.groups.push((name, alloc::vec![node]));
            }
        }
    }

    fn finish(self) -> Node {
        if self.groups.is_empty() && self.attrs.is_empty() {
            return Node::Str(self.text);
        }
        let mut pairs = Vec::with_capacity(self.attrs.len() + self.groups.len() + 1);
        for (k, v) in self.attrs {
            pairs.push((format!("@{k}"), Node::Str(v)));
        }
        let leaf = self.groups.is_empty();
        for (k, mut v) in self.groups {
            let node = if v.len() == 1 { v.pop().unwrap_or(Node::Null) } else { Node::Arr(v) };
            pairs.push((k, node));
        }
        if !is_ws(&self.text) {
            let t = if leaf { self.text } else { String::from(trim_ws(&self.text)) };
            pairs.push((String::from("#text"), Node::Str(t)));
        }
        Node::Obj(pairs)
    }
}

pub(crate) fn is_ws(s: &str) -> bool {
    s.bytes().all(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r'))
}

fn trim_ws(s: &str) -> &str {
    s.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
}

struct P<'a, 'k> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
    sink: &'k mut Sink,
    lines: Lines,
    namespaces: Vec<(String, String)>,
}

/// Reads one XML document.
pub(crate) fn parse(text: &str, sink: &mut Sink) -> Result<XmlDoc, Fail> {
    let norm: Cow<'_, str> = if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    };
    let s: &str = &norm;
    let mut p = P { s, b: s.as_bytes(), i: 0, sink, lines: Lines::new(), namespaces: Vec::new() };
    let mut declared = None;
    if p.starts("<?xml") && matches!(p.b.get(5), Some(b' ' | b'\t' | b'\n' | b'?')) {
        let end = p.find("?>").ok_or_else(|| p.fail("XML 선언(<?xml ...)이 ?>로 닫히지 않았어요"))?;
        declared = crate::decode::declared(&p.b[..end + 2]).map(String::from);
        p.i = end + 2;
    }
    // Before the root element.
    loop {
        p.ws();
        if p.i >= p.b.len() {
            return Err(p.fail("요소가 하나도 없어요"));
        }
        if p.starts("<!--") {
            p.comment()?;
        } else if p.starts("<?") {
            p.pi()?;
        } else if p.b[p.i..].len() >= 9 && p.b[p.i..p.i + 9].eq_ignore_ascii_case(b"<!DOCTYPE") {
            p.doctype()?;
        } else if p.starts("<") {
            break;
        } else {
            return Err(p.fail("첫 요소 앞에 글자가 있어요"));
        }
    }
    let root = p.elements()?;
    // After it: only white space, comments and processing instructions.
    loop {
        p.ws();
        if p.i >= p.b.len() {
            break;
        }
        if p.starts("<!--") {
            p.comment()?;
        } else if p.starts("<?") {
            p.pi()?;
        } else {
            return Err(p.fail("루트 요소가 끝난 뒤에 다른 내용이 있어요(XML 문서는 루트 요소 하나여야 해요)"));
        }
    }
    Ok(XmlDoc { root, declared, namespaces: p.namespaces })
}

fn name_char(c: u8) -> bool {
    !matches!(
        c,
        b' ' | b'\t'
            | b'\n'
            | b'\r'
            | b'/'
            | b'>'
            | b'='
            | b'<'
            | b'"'
            | b'\''
            | b'&'
            | b'!'
            | b'?'
            | b';'
            | b'['
            | b']'
    )
}

impl P<'_, '_> {
    fn fail(&self, what: &str) -> Fail {
        let (line, col) = line_col(self.s, self.i);
        Fail {
            check: Check::ParseError, line, message: format!("XML 문법 오류({line}번째 줄 {col}번째 글자): {what}")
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

    fn starts(&self, p: &str) -> bool {
        self.b[self.i..].starts_with(p.as_bytes())
    }

    /// Byte offset of the next `pat` at or after the cursor.
    fn find(&self, pat: &str) -> Option<usize> {
        self.s[self.i..].find(pat).map(|k| self.i + k)
    }

    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn comment(&mut self) -> Result<(), Fail> {
        self.i += 4;
        let end = self.find("-->").ok_or_else(|| self.fail("주석(<!--)이 -->로 닫히지 않았어요"))?;
        self.i = end + 3;
        Ok(())
    }

    fn pi(&mut self) -> Result<(), Fail> {
        let end = self.find("?>").ok_or_else(|| self.fail("처리 명령(<?)이 ?>로 닫히지 않았어요"))?;
        self.i = end + 2;
        Ok(())
    }

    fn doctype(&mut self) -> Result<(), Fail> {
        let at = self.i;
        self.i += 9;
        self.ws();
        let n = self.i;
        while self.i < self.b.len() && name_char(self.b[self.i]) {
            self.i += 1;
        }
        if self.s[n..self.i].eq_ignore_ascii_case("html") {
            return Err(self.html(at));
        }
        let (mut quote, mut subset, mut inner) = (0u8, false, false);
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            match c {
                q if quote != 0 => {
                    if q == quote {
                        quote = 0;
                    }
                }
                b'"' | b'\'' => quote = c,
                b'[' => subset = true,
                b']' => subset = false,
                b'>' if !subset => {
                    if inner {
                        self.note(Check::Dtd, at, || {
                            String::from("DOCTYPE 안의 정의(엔티티 등)는 쓰지 않고 건너뛰었어요")
                        });
                    }
                    return Ok(());
                }
                c if subset && !matches!(c, b' ' | b'\t' | b'\n') => inner = true,
                _ => {}
            }
        }
        self.i = at;
        Err(self.fail("DOCTYPE이 >로 닫히지 않았어요"))
    }

    fn html(&self, at: usize) -> Fail {
        let line = line_col(self.s, at).0;
        Fail {
            check: Check::HtmlPage,
            line,
            message: String::from(
                "데이터(JSON·XML) 대신 웹 페이지(HTML)가 왔어요: 요청 주소, 인증키, 서비스 신청 상태를 확인해 주세요",
            ),
        }
    }

    fn name(&mut self) -> Result<String, Fail> {
        let start = self.i;
        while self.i < self.b.len() && name_char(self.b[self.i]) {
            self.i += 1;
        }
        if self.i == start {
            return Err(self.fail("요소나 속성의 이름이 와야 해요"));
        }
        Ok(String::from(&self.s[start..self.i]))
    }

    /// Reads a start tag at `<`; returns the element and whether it closed
    /// itself (`<a/>`).
    fn start_tag(&mut self, root: bool) -> Result<(Open, bool), Fail> {
        let at = self.i;
        self.i += 1;
        let name = self.name()?;
        if root && name.eq_ignore_ascii_case("html") {
            return Err(self.html(at));
        }
        let mut el = Open { name, attrs: Vec::new(), groups: Vec::new(), index: BTreeMap::new(), text: String::new() };
        loop {
            let before = self.i;
            self.ws();
            match self.b.get(self.i) {
                None => return Err(self.fail("태그가 >로 닫히지 않았어요")),
                Some(b'>') => {
                    self.i += 1;
                    return Ok((el, false));
                }
                Some(b'/') if self.b.get(self.i + 1) == Some(&b'>') => {
                    self.i += 2;
                    return Ok((el, true));
                }
                _ => {}
            }
            if before == self.i {
                return Err(self.fail("속성 앞에는 빈칸이 있어야 해요"));
            }
            let k = self.name()?;
            self.ws();
            if self.b.get(self.i) != Some(&b'=') {
                return Err(self.fail("속성 이름 뒤에 =가 와야 해요"));
            }
            self.i += 1;
            self.ws();
            let q = match self.b.get(self.i) {
                Some(&q @ (b'"' | b'\'')) => q,
                _ => return Err(self.fail("속성 값은 따옴표로 감싸야 해요")),
            };
            self.i += 1;
            let vs = self.i;
            while self.i < self.b.len() && self.b[self.i] != q {
                if self.b[self.i] == b'<' {
                    return Err(self.fail("속성 값 안에 <를 쓸 수 없어요"));
                }
                self.i += 1;
            }
            if self.i >= self.b.len() {
                return Err(self.fail("속성 값의 따옴표가 닫히지 않았어요"));
            }
            let raw_at = vs;
            let raw_end = self.i;
            self.i += 1;
            let mut v = String::new();
            self.text(raw_at, raw_end, true, &mut v);
            if k == "xmlns" || k.starts_with("xmlns:") {
                let prefix = String::from(k.strip_prefix("xmlns:").unwrap_or(""));
                if !self.namespaces.iter().any(|(p, u)| *p == prefix && *u == v) {
                    self.namespaces.push((prefix, v));
                }
                continue;
            }
            if el.attrs.iter().any(|(a, _)| *a == k) {
                self.i = raw_at;
                return Err(self.fail("같은 속성이 한 요소에 두 번 있어요"));
            }
            el.attrs.push((k, v));
        }
    }

    /// Decodes character data `s[from..to]` (entities, references) onto `out`;
    /// in an attribute value a literal tab or line feed becomes a space.
    fn text(&mut self, from: usize, to: usize, attr: bool, out: &mut String) {
        let b = self.b;
        let mut i = from;
        while i < to {
            let start = i;
            while i < to && b[i] != b'&' && (b[i] >= 0x20 || (b[i] == b'\t' || b[i] == b'\n') && !attr) {
                i += 1;
            }
            out.push_str(&self.s[start..i]);
            if i >= to {
                break;
            }
            let c = b[i];
            if c != b'&' {
                if attr && (c == b'\t' || c == b'\n') {
                    out.push(' ');
                } else {
                    self.note(Check::ControlChar, i, || {
                        format!("XML 글 안에 쓸 수 없는 제어 문자(U+{:04X})가 있어요: 그대로 두었어요", c)
                    });
                    out.push(c as char);
                }
                i += 1;
                continue;
            }
            // An entity or character reference: `&name;`, `&#123;`, `&#x1F;`.
            let semi = b[i + 1..to.min(i + 34)].iter().position(|&c| c == b';').map(|k| i + 1 + k);
            let body = semi.map(|e| &self.s[i + 1..e]);
            let decoded = match body {
                Some("lt") => Some('<'),
                Some("gt") => Some('>'),
                Some("amp") => Some('&'),
                Some("quot") => Some('"'),
                Some("apos") => Some('\''),
                Some(r) if r.starts_with('#') => {
                    let n = match r.strip_prefix("#x") {
                        Some(h) => u32::from_str_radix(h, 16)
                            .ok()
                            .filter(|_| !h.is_empty() && h.bytes().all(|c| c.is_ascii_hexdigit())),
                        None => r[1..].parse::<u32>().ok().filter(|_| r[1..].bytes().all(|c| c.is_ascii_digit())),
                    };
                    n.and_then(char::from_u32).filter(|&c| c != '\0')
                }
                _ => None,
            };
            match (decoded, semi, body) {
                (Some(c), Some(e), _) => {
                    out.push(c);
                    i = e + 1;
                }
                (None, Some(e), Some(r)) if !r.is_empty() && (r.starts_with('#') || r.bytes().all(name_char)) => {
                    let shown = String::from(&self.s[i..=e]);
                    self.note(Check::UnknownEntity, i, || format!("정의되지 않은 엔티티 {shown}: 쓴 그대로 두었어요"));
                    out.push_str(&self.s[i..=e]);
                    i = e + 1;
                }
                _ => {
                    self.note(Check::BareAmpersand, i, || {
                        String::from("이스케이프하지 않은 &(&amp;로 써야 해요): 그대로 두었어요")
                    });
                    out.push('&');
                    i += 1;
                }
            }
        }
    }

    /// The root element and everything in it, without recursion.
    fn elements(&mut self) -> Result<Node, Fail> {
        let (el, closed) = self.start_tag(true)?;
        if closed {
            let name = el.name.clone();
            return Ok(Node::Obj(alloc::vec![(name, el.finish())]));
        }
        let mut stack: Vec<Open> = alloc::vec![el];
        loop {
            let start = self.i;
            while self.i < self.b.len() && self.b[self.i] != b'<' {
                self.i += 1;
            }
            if self.i > start {
                // Decode straight onto the element's text.
                let mut t = stack.last_mut().map(|e| core::mem::take(&mut e.text)).unwrap_or_default();
                self.text(start, self.i, false, &mut t);
                if let Some(top) = stack.last_mut() {
                    top.text = t;
                }
            }
            if self.i >= self.b.len() {
                let name = stack.last().map(|e| e.name.clone()).unwrap_or_default();
                return Err(self.fail(&format!("<{name}> 요소가 닫히지 않은 채 파일이 끝났어요")));
            }
            if self.starts("</") {
                self.i += 2;
                let name = self.name()?;
                self.ws();
                if self.b.get(self.i) != Some(&b'>') {
                    return Err(self.fail("닫는 태그가 >로 끝나지 않았어요"));
                }
                let open = stack.last().map(|e| e.name.as_str()).unwrap_or("");
                if name != open {
                    let msg = format!("닫는 태그의 이름이 달라요(여는 태그 <{open}>, 닫는 태그 </{name}>)");
                    return Err(self.fail(&msg));
                }
                self.i += 1;
                let Some(done) = stack.pop() else {
                    return Err(self.fail("여는 태그 없이 닫는 태그가 왔어요"));
                };
                let name = done.name.clone();
                let node = done.finish();
                match stack.last_mut() {
                    Some(parent) => parent.add(name, node),
                    None => return Ok(Node::Obj(alloc::vec![(name, node)])),
                }
            } else if self.starts("<!--") {
                self.comment()?;
            } else if self.starts("<![CDATA[") {
                self.i += 9;
                let end = self.find("]]>").ok_or_else(|| self.fail("CDATA가 ]]>로 닫히지 않았어요"))?;
                let chunk = &self.s[self.i..end];
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(chunk);
                }
                self.i = end + 3;
            } else if self.starts("<?") {
                self.pi()?;
            } else if self.starts("<!") {
                return Err(self.fail("요소 안에 <!로 시작하는 알 수 없는 선언이 있어요"));
            } else {
                if stack.len() >= MAX_DEPTH {
                    let line = line_col(self.s, self.i).0;
                    return Err(Fail {
                        check: Check::TooDeep,
                        line,
                        message: format!("{line}번째 줄: 요소가 {MAX_DEPTH}단계 넘게 겹쳐 있어 읽지 않았어요"),
                    });
                }
                let (el, closed) = self.start_tag(false)?;
                if closed {
                    let name = el.name.clone();
                    let node = el.finish();
                    if let Some(parent) = stack.last_mut() {
                        parent.add(name, node);
                    }
                } else {
                    stack.push(el);
                }
            }
        }
    }
}
