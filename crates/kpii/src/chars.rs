//! Byte- and char-level helpers over UTF-8 text (always valid: it comes from `&str`).

/// Decode the char starting at `i`: (code point, byte length).
#[inline(always)]
pub(crate) fn decode(b: &[u8], i: usize) -> (u32, usize) {
    let c0 = b[i] as u32;
    if c0 < 0x80 {
        (c0, 1)
    } else if c0 < 0xE0 {
        (((c0 & 0x1F) << 6) | (b[i + 1] as u32 & 0x3F), 2)
    } else if c0 < 0xF0 {
        (
            ((c0 & 0x0F) << 12) | ((b[i + 1] as u32 & 0x3F) << 6) | (b[i + 2] as u32 & 0x3F),
            3,
        )
    } else {
        (
            ((c0 & 0x07) << 18)
                | ((b[i + 1] as u32 & 0x3F) << 12)
                | ((b[i + 2] as u32 & 0x3F) << 6)
                | (b[i + 3] as u32 & 0x3F),
            4,
        )
    }
}

/// Start of the char that ends at `i` (exclusive); `i > lo`.
#[inline]
pub(crate) fn prev_start(b: &[u8], lo: usize, i: usize) -> usize {
    let mut j = i - 1;
    while j > lo && (b[j] & 0xC0) == 0x80 {
        j -= 1;
    }
    j
}

/// The char ending at `i`, if `i > lo`.
#[inline]
pub(crate) fn char_before(b: &[u8], lo: usize, i: usize) -> Option<(u32, usize)> {
    if i <= lo {
        return None;
    }
    let s = prev_start(b, lo, i);
    Some((decode(b, s).0, s))
}

/// Round `i` up to a char boundary.
#[inline]
pub(crate) fn ceil_boundary(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && (b[i] & 0xC0) == 0x80 {
        i += 1;
    }
    i
}

/// A precomposed Hangul syllable (가..힣).
#[inline]
pub(crate) fn is_hangul(c: u32) -> bool {
    (0xAC00..=0xD7A3).contains(&c)
}

/// Is there a Hangul syllable at `i`?
#[inline]
pub(crate) fn hangul_at(b: &[u8], hi: usize, i: usize) -> bool {
    i + 3 <= hi && (0xEA..=0xED).contains(&b[i]) && is_hangul(decode(b, i).0)
}

/// End of the run of Hangul syllables starting at `i`.
pub(crate) fn hangul_run_end(b: &[u8], hi: usize, mut i: usize) -> usize {
    while hangul_at(b, hi, i) {
        i += 3;
    }
    i
}

/// Start of the run of Hangul syllables ending at `i`.
pub(crate) fn hangul_run_start(b: &[u8], lo: usize, mut i: usize) -> usize {
    while i >= lo + 3 && (0xEA..=0xED).contains(&b[i - 3]) && is_hangul(decode(b, i - 3).0) {
        i -= 3;
    }
    i
}

/// ASCII letter, digit or underscore.
#[inline]
pub(crate) fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

#[inline]
pub(crate) fn is_digit(b: &[u8], hi: usize, i: usize) -> bool {
    i < hi && b[i].is_ascii_digit()
}

/// End of the ASCII digit run at `i`.
#[inline]
pub(crate) fn digit_run(b: &[u8], hi: usize, mut i: usize) -> usize {
    while i < hi && b[i].is_ascii_digit() {
        i += 1;
    }
    i
}

/// What stands between two digit groups.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Gap {
    /// Nothing that joins them.
    None,
    /// `-` or `--`, also with a line break after it.
    Dash,
    /// A dash with spaces around it.
    SpacedDash,
    /// One space.
    Space,
    /// `.`
    Dot,
    /// Several spaces, tabs, or a line break without a dash before it: two columns or lines.
    Wide,
}

/// The gap at `i` and the digit after it: what it is and its length (0 without a digit there).
pub(crate) fn gap(b: &[u8], hi: usize, i: usize) -> (Gap, usize) {
    let run = |mut p: usize, max: usize| {
        let m = hi.min(p + max);
        while p < m && b[p] == b' ' {
            p += 1;
        }
        p
    };
    let line_break = |p: usize| {
        let p = if p < hi && b[p] == b'\r' { p + 1 } else { p };
        (p < hi && b[p] == b'\n').then_some(p + 1)
    };
    if i >= hi || !matches!(b[i], b' ' | b'-' | b'.' | b'\t' | b'\r' | b'\n') {
        return (Gap::None, 0);
    }
    if b[i] == b'.' {
        return if is_digit(b, hi, i + 1) { (Gap::Dot, 1) } else { (Gap::None, 0) };
    }
    let p = run(i, 3);
    if p < hi && b[p] == b'-' {
        let d = if p + 1 < hi && b[p + 1] == b'-' { p + 2 } else { p + 1 };
        let q = run(d, 3);
        let (q, tight) = match line_break(q) {
            Some(n) => (run(n, 16), true),
            None => (q, q == d),
        };
        if is_digit(b, hi, q) {
            return (if tight && p == i { Gap::Dash } else { Gap::SpacedDash }, q - i);
        }
    }
    if b[i] == b' ' && is_digit(b, hi, i + 1) {
        return (Gap::Space, 1);
    }
    let mut p = i;
    let mut dash = false;
    while p < hi && p - i < 32 {
        match b[p] {
            b' ' | b'\t' | b'\r' | b'\n' => p += 1,
            b'-' if !dash => {
                dash = true;
                p += 1;
            }
            _ => break,
        }
    }
    if is_digit(b, hi, p) { (Gap::Wide, p - i) } else { (Gap::None, 0) }
}

/// Left edge of a number token: `i` does not continue a word or a longer
/// number (`12-900101...`, `1.5`). A comma or a slash ends a number (`1,2`).
pub(crate) fn left_ok(b: &[u8], lo: usize, i: usize) -> bool {
    if i <= lo {
        return true;
    }
    let p = b[i - 1];
    if is_word(p) || p == b'+' || p == b'@' {
        return false;
    }
    !((p == b'.' || p == b'-') && i >= lo + 2 && b[i - 2].is_ascii_digit())
}

/// Right edge of a number token ending at `e`.
pub(crate) fn right_ok(b: &[u8], hi: usize, e: usize) -> bool {
    if e >= hi {
        return true;
    }
    let c = b[e];
    if is_word(c) || c == b'@' {
        return false;
    }
    !((c == b'.' || c == b'-') && is_digit(b, hi, e + 1))
}

/// Is `s` (UTF-8 bytes) equal to `t`?
#[inline]
pub(crate) fn eq(s: &[u8], t: &str) -> bool {
    s == t.as_bytes()
}

/// A set of Hangul syllables (가..힣) as a bitmap, built at compile time.
pub(crate) struct SylSet([u64; 175]);

impl SylSet {
    /// Every syllable of `s` (non-syllables are ignored).
    pub(crate) const fn of(s: &str) -> SylSet {
        let b = s.as_bytes();
        let mut f = [0u64; 175];
        let mut i = 0;
        while i + 3 <= b.len() {
            if b[i] >= 0xE0 && b[i] < 0xF0 {
                let c = ((b[i] as u32 & 0x0F) << 12) | ((b[i + 1] as u32 & 0x3F) << 6) | (b[i + 2] as u32 & 0x3F);
                if c >= 0xAC00 && c <= 0xD7A3 {
                    let k = (c - 0xAC00) as usize;
                    f[k / 64] |= 1 << (k % 64);
                }
                i += 3;
            } else {
                i += 1;
            }
        }
        SylSet(f)
    }
    #[inline]
    pub(crate) fn has(&self, c: u32) -> bool {
        if !(0xAC00..=0xD7A3).contains(&c) {
            return false;
        }
        let k = (c - 0xAC00) as usize;
        self.0[k / 64] & (1 << (k % 64)) != 0
    }
    /// Is the syllable at the start of `t` in the set?
    #[inline]
    pub(crate) fn first(&self, t: &[u8]) -> bool {
        t.len() >= 3 && self.has(decode(t, 0).0)
    }
}
