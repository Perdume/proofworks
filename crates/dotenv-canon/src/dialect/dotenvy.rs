//! dotenvy 0.15.7: `dotenvy::dotenv()` / `dotenvy::from_path(path)`, loading into a clean
//! environment (`src/iter.rs`, `src/parse.rs`).
//!
//! The file is split into logical lines by a small state machine that keeps quotes open across
//! physical lines; each logical line is then parsed with shell-like rules: `\` escapes,
//! `'...'` and `"..."` can be concatenated with unquoted text, an unquoted space ends the
//! value (anything but a comment after it is an error), and `$NAME` / `${NAME}` expand
//! everywhere except inside single quotes. Loading stops at the first error, keeping what was
//! already set. Variables already in the environment are not overwritten, so the first
//! definition of a duplicated key wins, and references read the environment first.

use alloc::collections::BTreeMap;
use alloc::string::String;

use super::{Budget, Loaded, MAX_EXPANSION, TOO_LARGE};

#[derive(Clone, Copy, PartialEq)]
enum State {
    Complete,
    Escape,
    StrongOpen,
    StrongOpenEscape,
    WeakOpen,
    WeakOpenEscape,
    Comment,
    WhiteSpace,
}

fn eval_end_state(prev: State, buf: &str) -> (usize, State) {
    let mut cur = prev;
    let mut cur_pos = 0;
    for (pos, c) in buf.char_indices() {
        cur_pos = pos;
        cur = match cur {
            State::WhiteSpace => match c {
                '#' => return (cur_pos, State::Comment),
                '\\' => State::Escape,
                '"' => State::WeakOpen,
                '\'' => State::StrongOpen,
                _ => State::Complete,
            },
            State::Escape => State::Complete,
            State::Complete => match c {
                c if c.is_whitespace() && c != '\n' && c != '\r' => State::WhiteSpace,
                '\\' => State::Escape,
                '"' => State::WeakOpen,
                '\'' => State::StrongOpen,
                _ => State::Complete,
            },
            State::WeakOpen => match c {
                '\\' => State::WeakOpenEscape,
                '"' => State::Complete,
                _ => State::WeakOpen,
            },
            State::WeakOpenEscape => State::WeakOpen,
            State::StrongOpen => match c {
                '\\' => State::StrongOpenEscape,
                '\'' => State::Complete,
                _ => State::StrongOpen,
            },
            State::StrongOpenEscape => State::StrongOpen,
            State::Comment => unreachable!("returned early"),
        };
    }
    (cur_pos, cur)
}

struct Lines<'a> {
    rest: &'a str,
}

enum Next {
    Line(String),
    Err,
    End,
}

impl Lines<'_> {
    /// `BufRead::read_line`: append through the next `\n` (inclusive); 0 at end of input.
    fn read_line(&mut self, buf: &mut String) -> usize {
        let n = match self.rest.find('\n') {
            Some(i) => i + 1,
            None => self.rest.len(),
        };
        buf.push_str(&self.rest[..n]);
        self.rest = &self.rest[n..];
        n
    }

    fn next(&mut self) -> Next {
        let mut buf = String::new();
        let mut state = State::Complete;
        loop {
            let buf_pos = buf.len();
            if self.read_line(&mut buf) == 0 {
                return if state == State::Complete { Next::End } else { Next::Err };
            }
            if buf.trim_start().starts_with('#') {
                return Next::Line(String::new());
            }
            let (cur_pos, st) = eval_end_state(state, &buf[buf_pos..]);
            state = st;
            match state {
                State::Complete => {
                    if buf.ends_with('\n') {
                        buf.pop();
                        if buf.ends_with('\r') {
                            buf.pop();
                        }
                    }
                    return Next::Line(buf);
                }
                State::Comment => {
                    buf.truncate(buf_pos + cur_pos);
                    return Next::Line(buf);
                }
                _ => {}
            }
        }
    }
}

struct Env {
    /// what has been set in the process environment (first definition wins)
    set: BTreeMap<String, String>,
    /// `substitution_data`: every parsed line, last definition wins, None for empty values
    data: BTreeMap<String, Option<String>>,
    /// What the `$NAME` references of the file may still fetch.
    budget: Budget,
    /// Set when the budget stopped the model.
    too_large: bool,
}

impl Env {
    fn apply_substitution(&mut self, name: &str, out: &mut String) -> Result<(), Bad> {
        let value = match (self.set.get(name), self.data.get(name)) {
            (Some(v), _) => v,
            (None, Some(Some(v))) => v,
            _ => return Ok(()),
        };
        if !self.budget.take(value.len()) {
            self.too_large = true;
            return Err(Bad);
        }
        out.push_str(value);
        Ok(())
    }
}

struct Bad;

#[derive(PartialEq)]
enum Sub {
    None,
    Block,
    EscapedBlock,
}

fn parse_value(input: &str, env: &mut Env) -> Result<String, Bad> {
    let mut strong = false;
    let mut weak = false;
    let mut escaped = false;
    let mut expecting_end = false;
    let mut out = String::new();
    let mut mode = Sub::None;
    let mut name = String::new();
    for c in input.chars() {
        if expecting_end {
            if c == ' ' || c == '\t' {
                continue;
            } else if c == '#' {
                break;
            } else {
                return Err(Bad);
            }
        } else if escaped {
            match c {
                '\\' | '\'' | '"' | '$' | ' ' => out.push(c),
                'n' => out.push('\n'),
                _ => return Err(Bad),
            }
            escaped = false;
        } else if strong {
            if c == '\'' {
                strong = false;
            } else {
                out.push(c);
            }
        } else if mode != Sub::None {
            if c.is_alphanumeric() {
                name.push(c);
            } else {
                match mode {
                    Sub::None => unreachable!(),
                    Sub::Block => {
                        if c == '{' && name.is_empty() {
                            mode = Sub::EscapedBlock;
                        } else {
                            env.apply_substitution(&core::mem::take(&mut name), &mut out)?;
                            if c == '$' {
                                mode = Sub::Block;
                            } else {
                                mode = Sub::None;
                                out.push(c);
                            }
                        }
                    }
                    Sub::EscapedBlock => {
                        if c == '}' {
                            mode = Sub::None;
                            env.apply_substitution(&core::mem::take(&mut name), &mut out)?;
                        } else {
                            name.push(c);
                        }
                    }
                }
            }
        } else if c == '$' {
            mode = Sub::Block;
        } else if weak {
            if c == '"' {
                weak = false;
            } else if c == '\\' {
                escaped = true;
            } else {
                out.push(c);
            }
        } else if c == '\'' {
            strong = true;
        } else if c == '"' {
            weak = true;
        } else if c == '\\' {
            escaped = true;
        } else if c == ' ' || c == '\t' {
            expecting_end = true;
        } else {
            out.push(c);
        }
    }
    if mode == Sub::EscapedBlock || strong || weak {
        return Err(Bad);
    }
    env.apply_substitution(&name, &mut out)?;
    Ok(out)
}

/// `LineParser::parse_line`: Ok(None) for blank and comment lines.
fn parse_line(line: &str, env: &mut Env) -> Result<Option<(String, String)>, Bad> {
    let mut l = line.trim_end();
    let skip_ws = |l: &mut &str| *l = l.trim_start_matches(char::is_whitespace);
    skip_ws(&mut l);
    if l.is_empty() || l.starts_with('#') {
        return Ok(None);
    }
    let parse_key = |l: &mut &str| -> Result<String, Bad> {
        if !l.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            return Err(Bad);
        }
        let idx = l.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.')).unwrap_or(l.len());
        let k = String::from(&l[..idx]);
        *l = &l[idx..];
        Ok(k)
    };
    let expect_equal = |l: &mut &str| -> Result<(), Bad> {
        match l.strip_prefix('=') {
            Some(r) => {
                *l = r;
                Ok(())
            }
            None => Err(Bad),
        }
    };
    let mut key = parse_key(&mut l)?;
    skip_ws(&mut l);
    if key == "export" {
        if expect_equal(&mut l).is_err() {
            key = parse_key(&mut l)?;
            skip_ws(&mut l);
            expect_equal(&mut l)?;
        }
    } else {
        expect_equal(&mut l)?;
    }
    skip_ws(&mut l);
    if l.is_empty() || l.starts_with('#') {
        env.data.insert(key.clone(), None);
        return Ok(Some((key, String::new())));
    }
    let v = parse_value(l, env)?;
    env.data.insert(key.clone(), Some(v.clone()));
    Ok(Some((key, v)))
}

pub(super) fn load(text: &str) -> Loaded {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = Lines { rest: text };
    let mut env =
        Env { set: BTreeMap::new(), data: BTreeMap::new(), budget: Budget::new(MAX_EXPANSION), too_large: false };
    let error = loop {
        let line = match lines.next() {
            Next::End => break None,
            Next::Err => break Some("parse error"),
            Next::Line(l) => l,
        };
        match parse_line(&line, &mut env) {
            Ok(None) => {}
            Ok(Some((k, v))) => {
                if !env.set.contains_key(&k) {
                    if v.contains('\0') {
                        // std::env::set_var panics on a NUL byte in the value
                        break Some("panic");
                    }
                    env.set.insert(k, v);
                }
            }
            Err(Bad) if env.too_large => return Loaded { vars: BTreeMap::new(), error: Some(TOO_LARGE) },
            Err(Bad) => break Some("parse error"),
        }
    };
    Loaded { vars: env.set, error }
}
