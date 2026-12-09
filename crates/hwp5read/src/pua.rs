//! Optional old-Hangul table supplied by the caller.
//!
//! 한글 stores old Hangul syllables (옛한글) as Private Use Area characters
//! (U+F53A for ᄒᆞᆫ). No mapping table with a clear licence could be found, so none
//! is bundled: by default PUA characters are kept and counted. A caller who has a
//! table may pass it; the format is one mapping per line,
//!
//! ```text
//! # comment
//! U+F53A  U+1112 U+119E U+11AB
//! F53A    1112 119E 11AB
//! ```
//!
//! a PUA code point, then one or more code points it stands for (hex, `U+` optional,
//! separated by spaces, tabs, commas or `;`). Lines that do not parse are reported.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

/// PUA character → replacement text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PuaTable {
    map: BTreeMap<char, String>,
}

fn hex(tok: &str) -> Option<char> {
    let t = tok.strip_prefix("U+").or_else(|| tok.strip_prefix("u+")).or_else(|| tok.strip_prefix("0x")).unwrap_or(tok);
    if t.is_empty() || t.len() > 6 {
        return None;
    }
    char::from_u32(u32::from_str_radix(t, 16).ok()?)
}

impl PuaTable {
    /// Parse a table. On error returns the 1-based numbers of the lines that did not parse.
    pub fn parse(text: &str) -> Result<PuaTable, Vec<usize>> {
        let mut map = BTreeMap::new();
        let mut bad = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let mut toks = line.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|t| !t.is_empty());
            let from = toks.next().and_then(hex);
            let to: Option<String> = toks.map(hex).collect();
            match (from, to) {
                (Some(f), Some(t))
                    if ('\u{E000}'..='\u{F8FF}').contains(&f) && !t.is_empty() && t.chars().count() <= 16 =>
                {
                    map.insert(f, t);
                }
                _ => bad.push(n + 1),
            }
        }
        if bad.is_empty() { Ok(PuaTable { map }) } else { Err(bad) }
    }

    /// Replacement for a PUA character, if the table has one.
    pub fn get(&self, c: char) -> Option<&str> {
        self.map.get(&c).map(|s| s.as_str())
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}
