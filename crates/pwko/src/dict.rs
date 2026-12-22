//! Ranked word lists and the table every substring is looked up in.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::{beolsik, korean};

/// A word list. Lists are searched in this order (zxcvbn's order for its
/// lists), and a word in several lists matches in each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dict {
    /// English words by frequency in English Wikipedia (zxcvbn's count, 30,000).
    EnglishWikipedia,
    /// US given names, female (1990 census, via zxcvbn).
    FemaleNames,
    /// US surnames (1990 census, via zxcvbn, first 10,000).
    Surnames,
    /// US given names, male (1990 census, via zxcvbn).
    MaleNames,
    /// Words people pick as a password, `password`, `iloveyou` (written for pwko).
    PasswordWords,
    /// Korean words in Hangul (written for pwko).
    KoreanWords,
    /// The same words romanized (Revised Romanization, 4 letters or more).
    KoreanRomanized,
}

impl Dict {
    /// The list's name as zxcvbn calls its lists.
    pub fn name(self) -> &'static str {
        match self {
            Dict::EnglishWikipedia => "english_wikipedia",
            Dict::FemaleNames => "female_names",
            Dict::Surnames => "surnames",
            Dict::MaleNames => "male_names",
            Dict::PasswordWords => "password_words",
            Dict::KoreanWords => "korean_words",
            Dict::KoreanRomanized => "korean_romanized",
        }
    }

    /// Lists of people's names.
    pub fn is_names(self) -> bool {
        matches!(self, Dict::FemaleNames | Dict::Surnames | Dict::MaleNames)
    }

    /// Korean lists.
    pub fn is_korean(self) -> bool {
        matches!(self, Dict::KoreanWords | Dict::KoreanRomanized)
    }
}

const ENGLISH: &str = include_str!("../data/english_wikipedia.txt");
const FEMALE: &str = include_str!("../data/female_names.txt");
const SURNAMES: &str = include_str!("../data/surnames.txt");
const MALE: &str = include_str!("../data/male_names.txt");
const PASSWORD_WORDS: &str = include_str!("../data/password_words.txt");
pub(crate) const KOREAN_WORDS: &str = include_str!("../data/korean_words.txt");

/// The Korean word at `rank` (1-based) of korean_words.txt: what a
/// [`Dict::KoreanRomanized`] match of that rank spells.
pub(crate) fn korean_word(rank: u32) -> Option<&'static str> {
    lines(KOREAN_WORDS).nth((rank as usize).checked_sub(1)?)
}

/// A hit: the list and the rank there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    pub dict: Dict,
    pub rank: u32,
}

/// Every word of every list in one open-addressing hash table.
pub(crate) struct Dicts {
    keys: Vec<Cow<'static, str>>,
    /// For each key: where its hits start in `hits` and how many.
    spans: Vec<(u32, u32)>,
    hits: Vec<Hit>,
    slots: Vec<u32>,
    mask: usize,
    /// Longest word, in characters.
    pub max_chars: usize,
    pub sizes: Vec<(Dict, usize)>,
    /// Korean words of two syllables or more by the keys that type them
    /// (`tkfkdgo` 사랑해): keys, word, rank.
    pub typed: Vec<(String, &'static str, u32)>,
}

fn hash(s: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in s {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^ (h >> 29)
}

/// Non-empty lines of a list (comments start with `#`).
pub(crate) fn lines(text: &'static str) -> impl Iterator<Item = &'static str> {
    text.lines().map(str::trim_end).filter(|l| !l.is_empty() && !l.starts_with('#'))
}

impl Dicts {
    pub fn new(korean: bool) -> Dicts {
        let mut entries: Vec<(Cow<'static, str>, Dict, u32)> = Vec::with_capacity(48_000);
        let mut sizes = Vec::new();
        let mut add_static = |text: &'static str, dict: Dict, entries: &mut Vec<_>| {
            let before = entries.len();
            for (r, w) in lines(text).enumerate() {
                entries.push((Cow::Borrowed(w), dict, r as u32 + 1));
            }
            sizes.push((dict, entries.len() - before));
        };
        add_static(ENGLISH, Dict::EnglishWikipedia, &mut entries);
        add_static(FEMALE, Dict::FemaleNames, &mut entries);
        add_static(SURNAMES, Dict::Surnames, &mut entries);
        add_static(MALE, Dict::MaleNames, &mut entries);
        let mut typed = Vec::new();
        if korean {
            add_static(PASSWORD_WORDS, Dict::PasswordWords, &mut entries);
            add_static(KOREAN_WORDS, Dict::KoreanWords, &mut entries);
            let before = entries.len();
            for (r, w) in lines(KOREAN_WORDS).enumerate() {
                if w.chars().count() >= 2 && w.chars().all(beolsik::is_hangul) {
                    typed.push((beolsik::encode(w), w, r as u32 + 1));
                }
                let rom = korean::romanize(w);
                if rom.chars().count() >= 4 {
                    entries.push((Cow::Owned(rom), Dict::KoreanRomanized, r as u32 + 1));
                }
            }
            // a romanization two words share keeps the better rank
            let mut rom: Vec<_> = entries.drain(before..).collect();
            rom.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
            rom.dedup_by(|a, b| a.0 == b.0);
            sizes.push((Dict::KoreanRomanized, rom.len()));
            entries.extend(rom);
        }
        // group by word; hits in list order
        entries.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut keys: Vec<Cow<'static, str>> = Vec::with_capacity(entries.len());
        let mut spans = Vec::with_capacity(entries.len());
        let mut hits = Vec::with_capacity(entries.len());
        let mut max_chars = 0;
        for (w, dict, rank) in entries {
            let same = keys.last().is_some_and(|k: &Cow<'static, str>| *k == w);
            if !same {
                max_chars = max_chars.max(w.chars().count());
                spans.push((hits.len() as u32, 0));
                keys.push(w);
            }
            let last = spans.len() - 1;
            // the same word twice in one list: the later rank, as Python's dict does
            if let Some(prev) = hits.last_mut().filter(|h: &&mut Hit| same && h.dict == dict) {
                prev.rank = rank;
                continue;
            }
            hits.push(Hit { dict, rank });
            spans[last].1 += 1;
        }
        let size = (keys.len() * 2).next_power_of_two().max(16);
        let mask = size - 1;
        let mut slots = vec![0u32; size];
        for (k, w) in keys.iter().enumerate() {
            let mut s = hash(w.as_bytes()) as usize & mask;
            while slots[s] != 0 {
                s = (s + 1) & mask;
            }
            slots[s] = k as u32 + 1;
        }
        Dicts { keys, spans, hits, slots, mask, max_chars, sizes, typed }
    }

    /// The lists `word` is in, in list order.
    pub fn get(&self, word: &str) -> &[Hit] {
        let mut s = hash(word.as_bytes()) as usize & self.mask;
        loop {
            let k = self.slots[s];
            if k == 0 {
                return &[];
            }
            let k = k as usize - 1;
            if self.keys[k] == word {
                let (start, n) = self.spans[k];
                return &self.hits[start as usize..(start + n) as usize];
            }
            s = (s + 1) & self.mask;
        }
    }
}
