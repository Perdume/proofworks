//! Scanner for the HCL native syntax, token for token identical to
//! `hclsyntax.LexConfig` of hashicorp/hcl v2.25.0.
//!
//! The reference scanner is a Ragel longest-match machine with three
//! sub-machines (expressions, quoted templates, heredoc templates) and a call
//! stack. This is an independent hand-written implementation of the same
//! token language. Every rule below is checked against the reference at the
//! token level (type and byte range) by `tests/differential.rs`; the corner
//! cases that are not obvious from the grammar are called out inline with
//! the input that pins them.

use crate::unicode::{decode_strict, ident_len, utf8_seq_len};
use alloc::vec::Vec;

/// Token kinds of `hclsyntax.TokenType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum TokenType {
    OBrace,
    CBrace,
    OBrack,
    CBrack,
    OParen,
    CParen,
    OQuote,
    CQuote,
    OHeredoc,
    CHeredoc,
    Star,
    Slash,
    Plus,
    Minus,
    Percent,
    Equal,
    EqualOp,
    NotEqual,
    LessThan,
    LessThanEq,
    GreaterThan,
    GreaterThanEq,
    And,
    Or,
    Bang,
    Dot,
    Comma,
    DoubleColon,
    Ellipsis,
    FatArrow,
    Question,
    Colon,
    TemplateInterp,
    TemplateControl,
    TemplateSeqEnd,
    QuotedLit,
    StringLit,
    NumberLit,
    Ident,
    Comment,
    Newline,
    Eof,
    BitwiseAnd,
    BitwiseOr,
    BitwiseNot,
    BitwiseXor,
    Apostrophe,
    Backtick,
    Semicolon,
    Invalid,
    BadUtf8,
    QuotedNewline,
}

impl TokenType {
    /// The rune value hashicorp/hcl uses for this token type (`TokenType` is a
    /// Go `rune`). Used by the differential tests to compare token streams.
    pub fn code(self) -> u32 {
        use TokenType::*;
        match self {
            OBrace => '{' as u32,
            CBrace => '}' as u32,
            OBrack => '[' as u32,
            CBrack => ']' as u32,
            OParen => '(' as u32,
            CParen => ')' as u32,
            OQuote => 0xAB,
            CQuote => 0xBB,
            OHeredoc => 'H' as u32,
            CHeredoc => 'h' as u32,
            Star => '*' as u32,
            Slash => '/' as u32,
            Plus => '+' as u32,
            Minus => '-' as u32,
            Percent => '%' as u32,
            Equal => '=' as u32,
            EqualOp => 0x2254,
            NotEqual => 0x2260,
            LessThan => '<' as u32,
            LessThanEq => 0x2264,
            GreaterThan => '>' as u32,
            GreaterThanEq => 0x2265,
            And => 0x2227,
            Or => 0x2228,
            Bang => '!' as u32,
            Dot => '.' as u32,
            Comma => ',' as u32,
            DoubleColon => 0x2E2C,
            Ellipsis => 0x2026,
            FatArrow => 0x21D2,
            Question => '?' as u32,
            Colon => ':' as u32,
            TemplateInterp => 0x222B,
            TemplateControl => 0x03BB,
            TemplateSeqEnd => 0x220E,
            QuotedLit => 'Q' as u32,
            StringLit => 'S' as u32,
            NumberLit => 'N' as u32,
            Ident => 'I' as u32,
            Comment => 'C' as u32,
            Newline => '\n' as u32,
            Eof => 0x2404,
            BitwiseAnd => '&' as u32,
            BitwiseOr => '|' as u32,
            BitwiseNot => '~' as u32,
            BitwiseXor => '^' as u32,
            Apostrophe => '\'' as u32,
            Backtick => '`' as u32,
            Semicolon => ';' as u32,
            Invalid => 0xFFFD,
            BadUtf8 => 0x1F4A9,
            QuotedNewline => 0x2424,
        }
    }

    /// Token types that make `LexConfig` report an error wherever they occur
    /// (`checkInvalidTokens`).
    pub fn is_always_invalid(self) -> bool {
        use TokenType::*;
        matches!(
            self,
            BitwiseAnd
                | BitwiseOr
                | BitwiseNot
                | BitwiseXor
                | Apostrophe
                | Backtick
                | Semicolon
                | Invalid
                | BadUtf8
                | QuotedNewline
        )
    }
}

/// One token: its type and its byte range in the source (BOM included in the
/// offsets, as in hashicorp/hcl).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    /// Token type.
    pub ty: TokenType,
    /// First byte.
    pub start: usize,
    /// One past the last byte.
    pub end: usize,
}

impl Token {
    /// The token's bytes.
    pub fn bytes<'a>(&self, src: &'a [u8]) -> &'a [u8] {
        &src[self.start..self.end]
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Main,
    Str,
    Heredoc,
}

struct HeredocState {
    marker: (usize, usize),
    start_of_line: bool,
}

fn is_digit(b: u8) -> bool {
    b.is_ascii_digit()
}

/// `NumberLit = digit ("" | (NumberLitContinue - '.') | (NumberLitContinue* (NumberLitContinue - '.')))`
/// with `NumberLitContinue = digit | '.' | [eE] [+-]? digit`.
fn number_len(d: &[u8], p: usize) -> usize {
    if p >= d.len() || !is_digit(d[p]) {
        return 0;
    }
    let mut q = p + 1;
    let mut best = q;
    loop {
        if q < d.len() && is_digit(d[q]) {
            q += 1;
            best = q;
        } else if q < d.len() && d[q] == b'.' {
            q += 1;
        } else if q < d.len() && (d[q] == b'e' || d[q] == b'E') {
            let mut r = q + 1;
            if r < d.len() && (d[r] == b'+' || d[r] == b'-') {
                r += 1;
            }
            if r < d.len() && is_digit(d[r]) {
                q = r + 1;
                best = q;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    best - p
}

/// Length of the `Comment` rule at `p`, or 0.
///
/// `no_close_from` is where a search for `*/` already reached the end of
/// the input without finding one: no `*/` starts at or after it, so a later
/// `/*` (the scanner only moves forward) is not a comment either, without
/// walking to the end again. Without it, `/*` and a line break repeated
/// took the square of the input's length.
fn comment_len(d: &[u8], p: usize, no_close_from: &mut usize) -> usize {
    let rest = &d[p..];
    if rest.first() == Some(&b'#') || rest.starts_with(b"//") {
        // up to and including the first '\n', or to the end of input
        match rest.iter().position(|&b| b == b'\n') {
            Some(i) => i + 1,
            None => rest.len(),
        }
    } else if rest.starts_with(b"/*") {
        // the '*' of the opener is not reused: "/*/" is not a comment
        let from = p + 2;
        if from >= *no_close_from {
            return 0;
        }
        match d[from..].windows(2).position(|w| w == b"*/") {
            Some(i) => 2 + i + 2,
            None => {
                *no_close_from = from;
                0
            }
        }
    } else {
        0
    }
}

fn newline_len(d: &[u8], p: usize) -> usize {
    if d.get(p) == Some(&b'\n') {
        1
    } else if d.get(p) == Some(&b'\r') && d.get(p + 1) == Some(&b'\n') {
        2
    } else {
        0
    }
}

/// `"${" "~"?` or `"%{" "~"?` at `p` (lead is `$` or `%`).
fn template_open_len(d: &[u8], p: usize, lead: u8) -> usize {
    if d.get(p) == Some(&lead) && d.get(p + 1) == Some(&b'{') {
        if d.get(p + 2) == Some(&b'~') { 3 } else { 2 }
    } else {
        0
    }
}

/// `TemplateNotInterp` / `TemplateNotControl` when the escaped form is used:
/// `$${`, `$${~`, `%%{`, `%%{~`.
fn template_escape_len(d: &[u8], p: usize, lead: u8) -> usize {
    if d.get(p) == Some(&lead) {
        let n = template_open_len(d, p + 1, lead);
        if n > 0 {
            return 1 + n;
        }
    }
    0
}

fn self_token(b: u8) -> Option<TokenType> {
    use TokenType::*;
    Some(match b {
        b'[' => OBrack,
        b']' => CBrack,
        b'(' => OParen,
        b')' => CParen,
        b'.' => Dot,
        b',' => Comma,
        b'*' => Star,
        b'/' => Slash,
        b'%' => Percent,
        b'+' => Plus,
        b'-' => Minus,
        b'=' => Equal,
        b'<' => LessThan,
        b'>' => GreaterThan,
        b'!' => Bang,
        b'?' => Question,
        b':' => Colon,
        b'\n' => Newline,
        b'&' => BitwiseAnd,
        b'|' => BitwiseOr,
        b'~' => BitwiseNot,
        b'^' => BitwiseXor,
        b';' => Semicolon,
        b'`' => Backtick,
        b'\'' => Apostrophe,
        _ => return None,
    })
}

enum MainAction {
    Skip,
    Tok(TokenType),
    OpenBrace,
    CloseBrace,
    CloseTilde,
    BeginStr,
    BeginHeredoc,
}

/// Longest match over the expression-mode rules, earliest rule winning ties.
/// `no_close_from` is [`comment_len`]'s memory, kept across calls.
fn scan_main(d: &[u8], p: usize, no_close_from: &mut usize) -> (MainAction, usize) {
    use MainAction::*;
    use TokenType as T;
    let mut best: (MainAction, usize) = (Tok(T::Invalid), 0);
    let offer = |a: MainAction, n: usize, best: &mut (MainAction, usize)| {
        if n > best.1 {
            *best = (a, n);
        }
    };
    let b = d[p];
    // Spaces
    let sp = d[p..]
        .iter()
        .take_while(|&&c| c == b' ' || c == b'\t')
        .count();
    offer(Skip, sp, &mut best);
    offer(Tok(T::NumberLit), number_len(d, p), &mut best);
    offer(Tok(T::Ident), ident_len(d, p), &mut best);
    offer(Tok(T::Comment), comment_len(d, p, no_close_from), &mut best);
    offer(Tok(T::Newline), newline_len(d, p), &mut best);
    let two = d.get(p + 1).copied();
    let two_tok = match (b, two) {
        (b'=', Some(b'=')) => Some(T::EqualOp),
        (b'!', Some(b'=')) => Some(T::NotEqual),
        (b'>', Some(b'=')) => Some(T::GreaterThanEq),
        (b'<', Some(b'=')) => Some(T::LessThanEq),
        (b'&', Some(b'&')) => Some(T::And),
        (b'|', Some(b'|')) => Some(T::Or),
        (b':', Some(b':')) => Some(T::DoubleColon),
        (b'=', Some(b'>')) => Some(T::FatArrow),
        _ => None,
    };
    if let Some(t) = two_tok {
        offer(Tok(t), 2, &mut best);
    }
    if d[p..].starts_with(b"...") {
        offer(Tok(T::Ellipsis), 3, &mut best);
    }
    if let Some(t) = self_token(b) {
        offer(Tok(t), 1, &mut best);
    }
    if b == b'{' {
        offer(OpenBrace, 1, &mut best);
    }
    if b == b'}' {
        offer(CloseBrace, 1, &mut best);
    }
    if b == b'~' && two == Some(b'}') {
        offer(CloseTilde, 2, &mut best);
    }
    if b == b'"' {
        offer(BeginStr, 1, &mut best);
    }
    // BeginHeredocTmpl = '<<' '-'? Ident Newline
    if d[p..].starts_with(b"<<") {
        let mut q = p + 2;
        if d.get(q) == Some(&b'-') {
            q += 1;
        }
        let il = ident_len(d, q);
        if il > 0 {
            let nl = newline_len(d, q + il);
            if nl > 0 {
                offer(BeginHeredoc, q + il + nl - p, &mut best);
            }
        }
    }
    if b >= 0x80 {
        offer(Tok(T::BadUtf8), 1, &mut best);
    }
    offer(Tok(T::Invalid), utf8_seq_len(d, p), &mut best);
    best
}

/// Length of `(QuotedStringLiteralWithEsc)+` at `p`, or 0.
fn quoted_lit_run(d: &[u8], p: usize) -> usize {
    let mut q = p;
    loop {
        match d.get(q) {
            Some(b'\\') => {
                let n = utf8_seq_len(d, q + 1);
                if n == 0 || d[q + 1] == b'\r' || d[q + 1] == b'\n' {
                    break;
                }
                q += 1 + n;
            }
            Some(b'$' | b'%' | b'"' | b'\r' | b'\n') | None => break,
            Some(_) => {
                let n = utf8_seq_len(d, q);
                if n == 0 {
                    break;
                }
                q += n;
            }
        }
    }
    q - p
}

/// Length of `(StringLiteralChars - ('$'|'%'))*` at `p`.
fn heredoc_lit_run(d: &[u8], p: usize) -> usize {
    let mut q = p;
    while let Some(&b) = d.get(q) {
        if b == b'$' || b == b'%' || b == b'\r' || b == b'\n' {
            break;
        }
        let n = utf8_seq_len(d, q);
        if n == 0 {
            break;
        }
        q += n;
    }
    q - p
}

/// Scan `src` exactly as `hclsyntax.LexConfig` does.
pub fn lex(src: &[u8]) -> Vec<Token> {
    let bom = if src.starts_with(&[0xEF, 0xBB, 0xBF]) {
        3
    } else {
        0
    };
    let d = &src[bom..];
    let mut toks: Vec<Token> = Vec::with_capacity(d.len() / 3 + 4);
    let emit = |ty: TokenType, s: usize, e: usize, toks: &mut Vec<Token>| {
        toks.push(Token {
            ty,
            start: s + bom,
            end: e + bom,
        });
    };

    let mut mode = Mode::Main;
    let mut stack: Vec<Mode> = Vec::new();
    let mut braces: i64 = 0;
    let mut ret_braces: Vec<i64> = Vec::new();
    let mut heredocs: Vec<HeredocState> = Vec::new();
    let mut p = 0usize;
    // no "*/" starts at or after this offset (see `comment_len`)
    let mut no_close_from = usize::MAX;

    macro_rules! fret {
        () => {
            mode = stack.pop().unwrap_or(Mode::Main)
        };
    }

    'scan: while p < d.len() {
        match mode {
            Mode::Main => {
                let (act, n) = scan_main(d, p, &mut no_close_from);
                let (s, e) = (p, p + n);
                p = e;
                match act {
                    MainAction::Skip => {}
                    MainAction::Tok(t) => emit(t, s, e, &mut toks),
                    MainAction::OpenBrace => {
                        emit(TokenType::OBrace, s, e, &mut toks);
                        braces += 1;
                    }
                    MainAction::CloseBrace => {
                        if ret_braces.last() == Some(&braces) {
                            emit(TokenType::TemplateSeqEnd, s, e, &mut toks);
                            braces -= 1;
                            ret_braces.pop();
                            fret!();
                        } else {
                            emit(TokenType::CBrace, s, e, &mut toks);
                            braces -= 1;
                        }
                    }
                    MainAction::CloseTilde => {
                        // "~}" always ends a template sequence, even at the
                        // wrong nesting level (the parser reports that).
                        let matched = ret_braces.last() == Some(&braces);
                        emit(TokenType::TemplateSeqEnd, s, e, &mut toks);
                        braces -= 1;
                        if matched {
                            ret_braces.pop();
                            fret!();
                        }
                    }
                    MainAction::BeginStr => {
                        emit(TokenType::OQuote, s, e, &mut toks);
                        stack.push(mode);
                        mode = Mode::Str;
                    }
                    MainAction::BeginHeredoc => {
                        emit(TokenType::OHeredoc, s, e, &mut toks);
                        // marker = data[ts+2 : te-1], minus a leading '-' and
                        // a trailing '\r'
                        let mut ms = s + 2;
                        let mut me = e - 1;
                        if d[ms] == b'-' {
                            ms += 1;
                        }
                        if d[me - 1] == b'\r' {
                            me -= 1;
                        }
                        heredocs.push(HeredocState {
                            marker: (ms, me),
                            start_of_line: true,
                        });
                        stack.push(mode);
                        mode = Mode::Heredoc;
                    }
                }
            }
            Mode::Str => {
                let n_interp = template_open_len(d, p, b'$');
                let n_ctrl = template_open_len(d, p, b'%');
                if n_interp > 0 || n_ctrl > 0 {
                    let (ty, n) = if n_interp > 0 {
                        (TokenType::TemplateInterp, n_interp)
                    } else {
                        (TokenType::TemplateControl, n_ctrl)
                    };
                    emit(ty, p, p + n, &mut toks);
                    p += n;
                    braces += 1;
                    ret_braces.push(braces);
                    if let Some(h) = heredocs.last_mut() {
                        h.start_of_line = false;
                    }
                    stack.push(mode);
                    mode = Mode::Main;
                    continue 'scan;
                }
                let b = d[p];
                if b == b'"' {
                    emit(TokenType::CQuote, p, p + 1, &mut toks);
                    p += 1;
                    fret!();
                    continue 'scan;
                }
                if b == b'$' || b == b'%' {
                    // "$${" / "$${~" escapes; otherwise "$" followed by any
                    // byte is a one-byte literal (the Ragel rule holds the
                    // second byte back). A lone "$" at the end is Invalid.
                    let esc = template_escape_len(d, p, b);
                    let n = if esc > 0 {
                        esc
                    } else if p + 1 < d.len() {
                        1
                    } else {
                        0
                    };
                    if n > 0 {
                        emit(TokenType::QuotedLit, p, p + n, &mut toks);
                    } else {
                        emit(TokenType::Invalid, p, p + 1, &mut toks);
                        p += 1;
                        continue 'scan;
                    }
                    p += n;
                    continue 'scan;
                }
                let run = quoted_lit_run(d, p);
                if run > 0 {
                    emit(TokenType::QuotedLit, p, p + run, &mut toks);
                    p += run;
                    continue 'scan;
                }
                if b == b'\r' || b == b'\n' {
                    let n = d[p..]
                        .iter()
                        .take_while(|&&c| c == b'\r' || c == b'\n')
                        .count();
                    emit(TokenType::QuotedNewline, p, p + n, &mut toks);
                    p += n;
                    continue 'scan;
                }
                let n = utf8_seq_len(d, p);
                if n > 0 {
                    emit(TokenType::Invalid, p, p + n, &mut toks);
                    p += n;
                } else {
                    emit(TokenType::BadUtf8, p, p + 1, &mut toks);
                    p += 1;
                }
            }
            Mode::Heredoc => {
                let n_interp = template_open_len(d, p, b'$');
                let n_ctrl = template_open_len(d, p, b'%');
                if n_interp > 0 || n_ctrl > 0 {
                    let (ty, n) = if n_interp > 0 {
                        (TokenType::TemplateInterp, n_interp)
                    } else {
                        (TokenType::TemplateControl, n_ctrl)
                    };
                    emit(ty, p, p + n, &mut toks);
                    p += n;
                    braces += 1;
                    ret_braces.push(braces);
                    if let Some(h) = heredocs.last_mut() {
                        h.start_of_line = false;
                    }
                    stack.push(mode);
                    mode = Mode::Main;
                    continue 'scan;
                }
                let b = d[p];
                // literal part of the HeredocStringLiteral alternatives
                let (lit, held) = if b == b'$' || b == b'%' {
                    let esc = template_escape_len(d, p, b);
                    if esc > 0 {
                        (esc, false)
                    } else if p + 1 < d.len() {
                        // "$X": two bytes when an end of line can follow X,
                        // otherwise X is held back and the token is "$".
                        // Pinned by "$x\n" -> ["$x","\n"], "$EOT\n" ->
                        // ["$","EOT\n"], "$\r\r\n" -> ["$\r","\r\n"].
                        match d.get(p + 2) {
                            Some(b'\r' | b'\n') => (2, true),
                            _ => (1, true),
                        }
                    } else {
                        // a lone "$" at the end of input matches no rule
                        emit(TokenType::Invalid, p, d.len(), &mut toks);
                        break 'scan;
                    }
                } else {
                    (heredoc_lit_run(d, p), false)
                };
                let eol = if held { 0 } else { newline_len(d, p + lit) };
                if eol > 0 {
                    let (ts, te) = (p, p + lit + eol);
                    p = te;
                    let top = heredocs.last_mut().expect("heredoc mode without heredoc");
                    if top.start_of_line {
                        let line = trim_space(&d[ts..te]);
                        if line == &d[top.marker.0..top.marker.1] {
                            emit(TokenType::CHeredoc, ts, ts + lit, &mut toks);
                            emit(TokenType::Newline, ts + lit, te, &mut toks);
                            heredocs.pop();
                            fret!();
                            continue 'scan;
                        }
                    }
                    top.start_of_line = true;
                    emit(TokenType::StringLit, ts, te, &mut toks);
                    continue 'scan;
                }
                if lit > 0 {
                    if let Some(h) = heredocs.last_mut() {
                        h.start_of_line = false;
                    }
                    emit(TokenType::StringLit, p, p + lit, &mut toks);
                    p += lit;
                    continue 'scan;
                }
                if b >= 0x80 {
                    emit(TokenType::BadUtf8, p, p + 1, &mut toks);
                    p += 1;
                    continue 'scan;
                }
                // a lone '\r' matches no heredoc rule: the reference scanner
                // stops and reports the rest of the input as one Invalid token
                emit(TokenType::Invalid, p, d.len(), &mut toks);
                break 'scan;
            }
        }
    }
    emit(TokenType::Eof, d.len(), d.len(), &mut toks);
    toks
}

/// `bytes.TrimSpace` (Go): trims `unicode.IsSpace` runes from both ends.
pub(crate) fn trim_space(s: &[u8]) -> &[u8] {
    let mut a = 0;
    while a < s.len() {
        match decode_strict(s, a) {
            Some((cp, n)) if crate::unicode::is_go_space(cp) => a += n,
            _ => break,
        }
    }
    let mut b = s.len();
    while b > a {
        match crate::unicode::decode_last(&s[a..b]) {
            Some((cp, n)) if crate::unicode::is_go_space(cp) => b -= n,
            _ => break,
        }
    }
    &s[a..b]
}
