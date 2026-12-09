//! buildkit's `frontend/dockerfile/shell.Lex`, restricted to what the
//! Dockerfile parser uses it for: `ProcessWords` with an empty environment and
//! `SkipUnsetEnv`, to find heredoc words on an instruction line and to work out
//! a heredoc's terminator.
//!
//! Quirks kept on purpose, because they decide where buildkit sees a heredoc:
//! - input is read through Go's `text/scanner`: invalid UTF-8 becomes `U+FFFD`,
//!   a leading `U+FEFF` is dropped;
//! - `<<` followed by spaces/tabs/CRs is one raw token (`<< EOF` is a heredoc);
//! - every nested `${...}` modifier word resets the *shared* word buffer, so
//!   text before it in the same word is lost from the word list;
//! - `${name}` uses Go's `unicode.IsLetter`/`IsDigit` for the name.

use alloc::string::String;
use alloc::vec::Vec;

use crate::gostr;

const EOF: u32 = u32::MAX;

/// Deepest `${...}` nesting dockerguard follows. buildkit (Go, growable
/// stacks) has no limit; past this depth dockerguard reports an error instead
/// of risking a stack overflow. No real or generated Dockerfile comes close.
pub(crate) const MAX_NESTING: usize = 256;

/// Error message for the nesting limit (also used for ONBUILD chains).
pub(crate) const NESTING_ERROR: &str = "dockerguard: nesting deeper than 256 levels (ONBUILD chain or ${...}); buildkit has no limit, dockerguard stops here";

/// Lexer error, with buildkit's message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LexError(pub String);

fn err<T>(m: &str) -> Result<T, LexError> {
    Err(LexError(m.into()))
}

fn rune_str(r: u32) -> String {
    // Go: string(rune(-1)) == "�"
    let mut s = String::new();
    s.push(char::from_u32(r).unwrap_or('\u{FFFD}'));
    s
}

pub(crate) struct Lex {
    pub escape: u32,
    pub raw_quotes: bool,
    pub raw_escapes: bool,
}

struct Word<'a> {
    src: Vec<u32>,
    pos: usize,
    escape: u32,
    raw_quotes: bool,
    raw_escapes: bool,
    /// `shellWord.wordsBuffer`, shared by every nested `processStopOn`.
    words_buffer: &'a mut String,
    depth: usize,
    too_deep: bool,
}

struct Words {
    words: Vec<String>,
    in_word: bool,
}

impl Words {
    fn add_char(&mut self, buf: &mut String, ch: u32) {
        if gostr::is_space(ch) && self.in_word {
            if !buf.is_empty() {
                self.words.push(core::mem::take(buf));
                self.in_word = false;
            }
        } else if !gostr::is_space(ch) {
            self.add_raw_char(buf, ch);
        }
    }
    fn add_raw_char(&mut self, buf: &mut String, ch: u32) {
        buf.push(char::from_u32(ch).unwrap_or('\u{FFFD}'));
        self.in_word = true;
    }
    fn add_string(&mut self, buf: &mut String, s: &str) {
        for c in s.chars() {
            self.add_char(buf, c as u32);
        }
    }
    fn add_raw_string(&mut self, buf: &mut String, s: &str) {
        buf.push_str(s);
        self.in_word = true;
    }
    fn get_words(mut self, buf: &mut String) -> Vec<String> {
        if !buf.is_empty() {
            self.words.push(core::mem::take(buf));
            self.in_word = false;
        }
        self.words
    }
}

impl Lex {
    /// `ProcessWords(word, emptyEnvs)` with `SkipUnsetEnv`; errors carry the
    /// `failed to process %q: ...` wrapping that `process` adds.
    pub(crate) fn process_words(&self, word: &[u8]) -> Result<Vec<String>, LexError> {
        let mut src = gostr::runes(word);
        if src.first() == Some(&0xFEFF) {
            src.remove(0);
        }
        let mut buffer = String::new();
        let mut w = Word {
            src,
            pos: 0,
            escape: self.escape,
            raw_quotes: self.raw_quotes,
            raw_escapes: self.raw_escapes,
            words_buffer: &mut buffer,
            depth: 0,
            too_deep: false,
        };
        let raw = self.raw_escapes;
        match w.process_stop_on(EOF, raw, false) {
            Ok((_, words)) => Ok(words),
            Err(_) if w.too_deep => Err(LexError(NESTING_ERROR.into())),
            Err(LexError(m)) => {
                let mut q = String::from_utf8(gostr::quote(word)).unwrap_or_default();
                q.insert_str(0, "failed to process ");
                q.push_str(": ");
                q.push_str(&m);
                Err(LexError(q))
            }
        }
    }
}

impl Lex {
    /// `ProcessWord(word, emptyEnvs)` with `SkipUnsetEnv`: the whole word with
    /// quotes removed and escapes applied (how dockerfile2llb expands `USER`).
    pub(crate) fn process_word(&self, word: &[u8]) -> Result<String, LexError> {
        let mut src = gostr::runes(word);
        if src.first() == Some(&0xFEFF) {
            src.remove(0);
        }
        let mut buffer = String::new();
        let mut w = Word {
            src,
            pos: 0,
            escape: self.escape,
            raw_quotes: self.raw_quotes,
            raw_escapes: self.raw_escapes,
            words_buffer: &mut buffer,
            depth: 0,
            too_deep: false,
        };
        let r = w
            .process_stop_on(EOF, self.raw_escapes, false)
            .map(|(r, _)| r);
        if w.too_deep {
            return Err(LexError(NESTING_ERROR.into()));
        }
        r
    }
}

impl Word<'_> {
    fn peek(&self) -> u32 {
        self.src.get(self.pos).copied().unwrap_or(EOF)
    }
    fn next(&mut self) -> u32 {
        let c = self.peek();
        if c != EOF {
            self.pos += 1;
        }
        c
    }

    fn process_stop_on(
        &mut self,
        stop: u32,
        raw_escapes: bool,
        preserve_pattern_escapes: bool,
    ) -> Result<(String, Vec<String>), LexError> {
        if self.depth >= MAX_NESTING || self.too_deep {
            self.too_deep = true;
            return err(NESTING_ERROR);
        }
        self.depth += 1;
        let saved = self.raw_escapes;
        self.raw_escapes = raw_escapes;
        let r = self.stop_on_inner(stop, preserve_pattern_escapes);
        self.raw_escapes = saved;
        self.depth -= 1;
        r
    }

    fn stop_on_inner(&mut self, stop: u32, ppe: bool) -> Result<(String, Vec<String>), LexError> {
        let mut result = String::new();
        self.words_buffer.clear();
        let mut words = Words {
            words: Vec::new(),
            in_word: false,
        };
        while self.peek() != EOF {
            let ch = self.peek();
            if stop != EOF && ch == stop {
                self.next();
                let w = words.get_words(self.words_buffer);
                return Ok((result, w));
            }
            let special = match ch {
                0x24 => Some(self.process_dollar()),
                0x3C => Some(Ok(self.process_possible_heredoc())),
                0x27 => Some(self.process_single_quote(ppe)),
                0x22 => Some(self.process_double_quote(ppe)),
                _ => None,
            };
            if let Some(tmp) = special {
                let tmp = tmp?;
                result.push_str(&tmp);
                if ch == 0x24 {
                    words.add_string(self.words_buffer, &tmp);
                } else {
                    words.add_raw_string(self.words_buffer, &tmp);
                }
                continue;
            }
            let mut ch = self.next();
            if ch == self.escape {
                if self.raw_escapes {
                    words.add_raw_char(self.words_buffer, ch);
                    result.push(char::from_u32(ch).unwrap_or('\u{FFFD}'));
                }
                ch = self.next();
                if ch == EOF {
                    break;
                }
                words.add_raw_char(self.words_buffer, ch);
            } else {
                words.add_char(self.words_buffer, ch);
            }
            result.push(char::from_u32(ch).unwrap_or('\u{FFFD}'));
        }
        if stop != EOF {
            let mut m = String::from("unexpected end of statement while looking for matching ");
            m.push_str(&rune_str(stop));
            return Err(LexError(m));
        }
        let w = words.get_words(self.words_buffer);
        Ok((result, w))
    }

    fn process_single_quote(&mut self, ppe: bool) -> Result<String, LexError> {
        let mut result = String::new();
        let ch = self.next();
        if self.raw_quotes {
            result.push(char::from_u32(ch).unwrap_or('\u{FFFD}'));
        }
        loop {
            let ch = self.next();
            if ch == EOF {
                return err("unexpected end of statement while looking for matching single-quote");
            }
            if ch == 0x27 {
                if self.raw_quotes {
                    result.push('\'');
                }
                return Ok(result);
            }
            if ppe && ch == self.escape {
                result.push(char::from_u32(ch).unwrap_or('\u{FFFD}'));
            }
            result.push(char::from_u32(ch).unwrap_or('\u{FFFD}'));
        }
    }

    fn process_double_quote(&mut self, ppe: bool) -> Result<String, LexError> {
        let mut result = String::new();
        let ch = self.next();
        if self.raw_quotes {
            result.push(char::from_u32(ch).unwrap_or('\u{FFFD}'));
        }
        loop {
            match self.peek() {
                EOF => {
                    return err(
                        "unexpected end of statement while looking for matching double-quote",
                    );
                }
                0x22 => {
                    self.next();
                    if self.raw_quotes {
                        result.push('"');
                    }
                    return Ok(result);
                }
                0x24 => {
                    let v = self.process_dollar()?;
                    result.push_str(&v);
                }
                _ => {
                    let mut ch = self.next();
                    if ch == self.escape {
                        let p = self.peek();
                        if p == EOF {
                            continue;
                        } else if p == 0x22 || p == 0x24 || p == self.escape {
                            if self.raw_escapes {
                                result.push(char::from_u32(ch).unwrap_or('\u{FFFD}'));
                            }
                            ch = self.next();
                        } else if self.raw_escapes && (!self.raw_quotes || ppe) {
                            result.push(char::from_u32(ch).unwrap_or('\u{FFFD}'));
                        }
                    }
                    result.push(char::from_u32(ch).unwrap_or('\u{FFFD}'));
                }
            }
        }
    }

    fn process_dollar(&mut self) -> Result<String, LexError> {
        self.next();
        if self.peek() != 0x7B {
            let name = self.process_name();
            let mut s = String::from("$");
            s.push_str(&name);
            return Ok(s);
        }
        self.next();
        match self.peek() {
            EOF => return err("syntax error: missing '}'"),
            0x7B | 0x7D | 0x3A => return err("syntax error: bad substitution"),
            _ => {}
        }
        let name = self.process_name();
        let mut ch = self.next();
        let mut chs = rune_str(ch);
        let mut null_is_unset = false;
        match ch {
            0x7D => {
                let mut s = String::from("${");
                s.push_str(&name);
                s.push('}');
                Ok(s)
            }
            0x3A | 0x2B | 0x2D | 0x3F | 0x23 | 0x25 => {
                if ch == 0x3A {
                    null_is_unset = true;
                    ch = self.next();
                    chs.push_str(&rune_str(ch));
                }
                let raw = ch == 0x23 || ch == 0x25;
                if null_is_unset && raw {
                    let mut m = String::from("unsupported modifier (");
                    m.push_str(&chs);
                    m.push_str(") in substitution");
                    return Err(LexError(m));
                }
                let word = match self.process_stop_on(0x7D, raw, raw) {
                    Ok((w, _)) => w,
                    Err(e) => {
                        if self.peek() == EOF {
                            return err("syntax error: missing '}'");
                        }
                        return Err(e);
                    }
                };
                let mut s = String::from("${");
                s.push_str(&name);
                s.push_str(&chs);
                s.push_str(&word);
                s.push('}');
                Ok(s)
            }
            0x2F => {
                if self.peek() == 0x2F {
                    self.next();
                }
                let pattern = match self.process_stop_on(0x2F, true, true) {
                    Ok((w, _)) => w,
                    Err(e) => {
                        if self.peek() == EOF {
                            return err("syntax error: missing '/' in ${}");
                        }
                        return Err(e);
                    }
                };
                let replacement = match self.process_stop_on(0x7D, true, false) {
                    Ok((w, _)) => w,
                    Err(e) => {
                        if self.peek() == EOF {
                            return err("syntax error: missing '}'");
                        }
                        return Err(e);
                    }
                };
                let mut s = String::from("${");
                s.push_str(&name);
                s.push('/');
                s.push_str(&pattern);
                s.push('/');
                s.push_str(&replacement);
                s.push('}');
                Ok(s)
            }
            _ => {
                let mut m = String::from("unsupported modifier (");
                m.push_str(&chs);
                m.push_str(") in substitution");
                Err(LexError(m))
            }
        }
    }

    fn process_name(&mut self) -> String {
        let mut name = String::new();
        while self.peek() != EOF {
            let ch = self.peek();
            if name.is_empty() && gostr::is_digit(ch) {
                while self.peek() != EOF && gostr::is_digit(self.peek()) {
                    let c = self.next();
                    name.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
                }
                return name;
            }
            if name.is_empty()
                && matches!(ch, 0x40 | 0x2A | 0x23 | 0x3F | 0x2D | 0x24 | 0x21 | 0x30)
            {
                let c = self.next();
                return rune_str(c);
            }
            if !gostr::is_letter(ch) && !gostr::is_digit(ch) && ch != 0x5F {
                break;
            }
            let c = self.next();
            name.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
        }
        name
    }

    fn process_possible_heredoc(&mut self) -> String {
        self.next();
        if self.peek() != 0x3C {
            return String::from("<");
        }
        self.next();
        let mut s = String::from("<<");
        while matches!(self.peek(), 0x09 | 0x0D | 0x20) {
            let c = self.next();
            s.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn raw() -> Lex {
        Lex {
            escape: b'\\' as u32,
            raw_quotes: true,
            raw_escapes: true,
        }
    }

    #[test]
    fn heredoc_words() {
        let w = raw()
            .process_words(b"RUN << EOF cat <<'E O' 2<<-X")
            .unwrap();
        assert_eq!(w, vec!["RUN", "<< EOF", "cat", "<<'E O'", "2<<-X"]);
    }

    #[test]
    fn nested_modifier_resets_shared_buffer() {
        let w = raw().process_words(b"x${a:-b}y z").unwrap();
        assert_eq!(w, vec!["${a:-b}y", "z"]);
    }

    #[test]
    fn errors_are_wrapped() {
        let e = raw().process_words(b"a 'b").unwrap_err();
        assert_eq!(
            e.0,
            "failed to process \"a 'b\": unexpected end of statement while looking for matching single-quote"
        );
    }
}
