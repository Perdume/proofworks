//! Hand-written matchers for the readers' regular expressions: a byte
//! cursor with the few operations the patterns need.

/// A tiny cursor for the hand-written regular expressions.
pub(super) struct Cur<'a> {
    pub b: &'a [u8],
    pub i: usize,
}

impl<'a> Cur<'a> {
    pub(super) fn new(s: &'a str) -> Cur<'a> {
        Cur { b: s.as_bytes(), i: 0 }
    }
    pub(super) fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    pub(super) fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    pub(super) fn eat_if(&mut self, f: impl Fn(u8) -> bool) -> bool {
        match self.peek() {
            Some(c) if f(c) => {
                self.i += 1;
                true
            }
            _ => false,
        }
    }
    pub(super) fn eat_while(&mut self, f: impl Fn(u8) -> bool) -> usize {
        let s = self.i;
        while self.eat_if(&f) {}
        self.i - s
    }
    pub(super) fn sign(&mut self) {
        let _ = self.eat(b'-') || self.eat(b'+');
    }
    pub(super) fn end(&self) -> bool {
        self.i == self.b.len()
    }
    /// `(?::[0-5]?[0-9])+`
    pub(super) fn sexa_groups(&mut self) -> bool {
        let mut n = 0;
        while self.peek() == Some(b':') {
            let save = self.i;
            self.i += 1;
            let two = self.b.get(self.i).is_some_and(|c| (b'0'..=b'5').contains(c)) && self.b.get(self.i + 1).is_some_and(u8::is_ascii_digit);
            if two {
                self.i += 2;
            } else if self.eat_if(|c| c.is_ascii_digit()) {
            } else {
                self.i = save;
                break;
            }
            n += 1;
        }
        n > 0
    }
}

pub(super) fn dig(c: u8) -> bool {
    c.is_ascii_digit()
}
pub(super) fn dig_(c: u8) -> bool {
    c.is_ascii_digit() || c == b'_'
}

/// Whether `f` consumes all of `s`.
pub(super) fn whole(s: &str, f: impl Fn(&mut Cur) -> bool) -> bool {
    let mut c = Cur::new(s);
    f(&mut c) && c.end()
}

pub(super) fn hex(c: u8) -> bool {
    c.is_ascii_hexdigit()
}

pub(super) fn oct(c: u8) -> bool {
    (b'0'..=b'7').contains(&c)
}

pub(super) fn bin(c: u8) -> bool {
    c == b'0' || c == b'1'
}
