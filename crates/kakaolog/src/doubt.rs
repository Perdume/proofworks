//! Doubt marks: message-shaped lines that may really be text pasted inside
//! the previous message.
//!
//! `.txt` exports have no escaping, so a chat pasted into a message is, byte
//! for byte, the same as real messages. The reader never guesses: it reads
//! every message-shaped line as a message and marks the ones that may be
//! pasted. The marks rest on one fact about pasting: pasted text existed
//! before the message that carries it was sent, so its time stamps are not
//! later than that message, while real messages never go back in time.

use alloc::collections::BTreeSet;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use crate::{Kind, Msg};

/// Why a message may be text pasted inside the previous message. A set of
/// reasons (bit flags).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub struct Reason(u8);

impl Reason {
    /// The time does not fit the order of the messages around it: some
    /// longest time-ordered run of messages leaves this one out (it is earlier
    /// than the message before it, or later than the ones after it).
    pub const ORDER: Reason = Reason(1);
    /// The date in the line differs from the day divider above it
    /// (formats whose lines carry a date).
    pub const DATE: Reason = Reason(2);
    /// A day divider that goes back in time (or repeats a day) appeared above
    /// this line on the same day: the lines after it may be pasted (PC
    /// formats, whose lines carry no date).
    pub const DAY: Reason = Reason(4);
    /// The previous message ends with export furniture: a title line
    /// (`... 님과 카카오톡 대화`), a saved-date line, a day divider or a
    /// message line of another export format.
    pub const TRAIL: Reason = Reason(8);
    /// A sender who has not appeared before (as a sender, in a join or
    /// invitation line, or as the 1:1 room name), at a time not later than
    /// the last unmarked message (a new person's first message that is later
    /// than everything before cannot be pasted, so it is not marked).
    pub const NAME: Reason = Reason(16);

    pub const ALL: [Reason; 5] = [
        Reason::ORDER,
        Reason::DATE,
        Reason::DAY,
        Reason::TRAIL,
        Reason::NAME,
    ];

    pub const fn empty() -> Reason {
        Reason(0)
    }
    pub const fn bits(self) -> u8 {
        self.0
    }
    pub const fn from_bits(bits: u8) -> Reason {
        Reason(bits & 31)
    }
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub const fn contains(self, other: Reason) -> bool {
        self.0 & other.0 == other.0
    }
    pub const fn union(self, other: Reason) -> Reason {
        Reason(self.0 | other.0)
    }
    /// The single reasons in this set.
    pub fn iter(self) -> impl Iterator<Item = Reason> {
        Reason::ALL.into_iter().filter(move |r| self.contains(*r))
    }
    /// Id of a single reason (`order`, `date`, `day`, `trail`, `name`).
    pub fn id(self) -> &'static str {
        match self.0 {
            1 => "order",
            2 => "date",
            4 => "day",
            8 => "trail",
            16 => "name",
            _ => "mixed",
        }
    }
    pub fn from_id(id: &str) -> Option<Reason> {
        Reason::ALL.into_iter().find(|r| r.id() == id)
    }
    /// Plain Korean explanation of a single reason.
    pub fn label_ko(self) -> &'static str {
        match self.0 {
            1 => "시각이 앞뒤 메시지 순서와 맞지 않아요",
            2 => "줄 안의 날짜가 날짜 줄과 달라요",
            4 => "위에 날짜가 거꾸로 가는 날짜 줄이 있어요",
            8 => "앞 메시지가 내보내기 파일의 머리줄·날짜 줄로 끝나요",
            16 => "그때까지 나온 적 없는 이름이에요",
            _ => "여러 이유",
        }
    }
}

impl fmt::Debug for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Reason(")?;
        for (k, r) in self.iter().enumerate() {
            if k > 0 {
                f.write_str("|")?;
            }
            f.write_str(r.id())?;
        }
        f.write_str(")")
    }
}

impl core::ops::BitOr for Reason {
    type Output = Reason;
    fn bitor(self, rhs: Reason) -> Reason {
        self.union(rhs)
    }
}
impl core::ops::BitOrAssign for Reason {
    fn bitor_assign(&mut self, rhs: Reason) {
        *self = self.union(rhs);
    }
}

/// Facts the line pass records for each message.
#[derive(Clone, Copy, Default)]
pub(crate) struct Facts {
    pub date_mismatch: bool,
    /// Non-zero: the message comes after a day divider that did not move
    /// forward (PC formats), before the next one that does. Messages with
    /// the same number form one group.
    pub day_group: u32,
    pub trail: bool,
}

/// Sort key of a message time (minute, then second).
pub(crate) fn key(m: &Msg) -> u64 {
    let (y, mo, d, h, mi) = m.at;
    (((((y as u64 * 13 + mo as u64) * 32 + d as u64) * 24 + h as u64) * 60 + mi as u64) * 61)
        + m.sec.unwrap_or(0) as u64
}

/// Fill `doubt` of every message of a `.txt` export.
pub(crate) fn mark(msgs: &mut [Msg], facts: &[Facts], room: Option<&str>, dated: bool) {
    let n = msgs.len();
    let mut reasons = vec![Reason::empty(); n];
    let keys: Vec<u64> = msgs.iter().map(key).collect();

    if dated {
        // Lines carry full dates, and pasted text is never later than the
        // message carrying it while real messages never go back: a line is
        // pasted exactly when it is earlier than some line above it.
        let mut max: Option<u64> = None;
        for i in 0..n {
            if !msgs[i].timed {
                continue;
            }
            if max.is_some_and(|m| keys[i] < m) {
                reasons[i] |= Reason::ORDER;
            }
            max = Some(max.map_or(keys[i], |m| m.max(keys[i])));
        }
    } else {
        // PC lines carry only a clock time, read on the date of the divider
        // above, so a line pasted from another day can look later than its
        // neighbours too. Mark lines that some longest time-ordered run of
        // messages leaves out.
        let timed: Vec<usize> = (0..n).filter(|&i| msgs[i].timed).collect();
        let seq: Vec<u64> = timed.iter().map(|&i| keys[i]).collect();
        for (pos, sure) in in_every_lnds(&seq).into_iter().enumerate() {
            if !sure {
                reasons[timed[pos]] |= Reason::ORDER;
            }
        }
        day_groups(&mut reasons, facts, &keys);
    }
    for i in 0..n {
        if facts[i].date_mismatch {
            reasons[i] |= Reason::DATE;
        }
        if facts[i].trail {
            reasons[i] |= Reason::TRAIL;
        }
    }

    // NAME, in file order.
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    if let Some(r) = room {
        seen.insert(r);
    }
    let mut last_ok: Option<u64> = None;
    for i in 0..n {
        let m = &msgs[i];
        let not_later = last_ok.is_some_and(|k| keys[i] <= k);
        let mut r = reasons[i];
        if m.kind == Kind::System {
            for name in crate::kind::system_names(&m.text) {
                seen.insert(name);
            }
        } else if !m.sender.is_empty() && i > 0 && not_later && !seen.contains(m.sender.as_str()) {
            r |= Reason::NAME;
        }
        reasons[i] = r;
        // Only unmarked messages make a name known and move the clock.
        if r.is_empty() {
            if !m.sender.is_empty() {
                seen.insert(m.sender.as_str());
            }
            if m.timed {
                last_ok = Some(last_ok.map_or(keys[i], |k| k.max(keys[i])));
            }
        }
    }
    for (m, r) in msgs.iter_mut().zip(reasons) {
        m.doubt = if r.is_empty() { None } else { Some(r) };
    }
}

/// DAY marks. A group starts after a day divider that does not move forward
/// (a pasted divider) and runs to the next one that does. Somewhere in it
/// the pasted lines end and real messages go on; the pasted lines come
/// first and are in time order, the real ones are in time order and not
/// earlier than the message before the group. Every cut point consistent
/// with that is possible, so the lines up to the last possible cut are
/// marked.
fn day_groups(reasons: &mut [Reason], facts: &[Facts], keys: &[u64]) {
    let n = keys.len();
    let mut i = 0;
    while i < n {
        let g = facts[i].day_group;
        if g == 0 {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && facts[i].day_group == g {
            i += 1;
        }
        let k = &keys[start..i];
        let c = if start > 0 { keys[start - 1] } else { 0 };
        // b1: longest time-ordered prefix (the pasted part can be no longer).
        let b1 = (1..k.len()).find(|&j| k[j] < k[j - 1]).unwrap_or(k.len());
        // b2: the real part must be time-ordered and not earlier than c.
        let last_drop = (1..k.len()).rev().find(|&j| k[j] < k[j - 1]).unwrap_or(0);
        let last_early = k.iter().rposition(|&x| x < c).map_or(0, |p| p + 1);
        let cut = b1.max(last_drop.max(last_early));
        for r in &mut reasons[start..start + cut] {
            *r |= Reason::DAY;
        }
    }
}

/// For each element: is it in every longest non-decreasing subsequence?
/// O(n log n).
pub(crate) fn in_every_lnds(seq: &[u64]) -> Vec<bool> {
    let n = seq.len();
    let f = lnds_lengths(seq.iter().copied());
    let mut g = lnds_lengths(seq.iter().rev().map(|&x| u64::MAX - x));
    g.reverse();
    let best = f.iter().copied().max().unwrap_or(0);
    let mut count = vec![0u32; best as usize + 1];
    let in_some: Vec<bool> = (0..n).map(|i| f[i] + g[i] - 1 == best).collect();
    for i in 0..n {
        if in_some[i] {
            count[f[i] as usize] += 1;
        }
    }
    (0..n)
        .map(|i| in_some[i] && count[f[i] as usize] == 1)
        .collect()
}

/// Length of the longest non-decreasing subsequence ending at each element.
fn lnds_lengths(it: impl Iterator<Item = u64>) -> Vec<u32> {
    let mut tails: Vec<u64> = Vec::new();
    let mut out = Vec::new();
    for x in it {
        // first tail strictly greater than x
        let p = tails.partition_point(|&t| t <= x);
        if p == tails.len() {
            tails.push(x);
        } else {
            tails[p] = x;
        }
        out.push(p as u32 + 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_lnds() {
        assert_eq!(in_every_lnds(&[1, 5, 2, 3]), [true, false, true, true]);
        assert_eq!(in_every_lnds(&[1, 3, 2]), [true, false, false]);
        assert_eq!(in_every_lnds(&[2, 2, 2]), [true, true, true]);
        assert_eq!(
            in_every_lnds(&[5, 1, 2, 3, 6]),
            [false, true, true, true, true]
        );
        assert_eq!(in_every_lnds(&[]), Vec::<bool>::new());
    }

    #[test]
    fn reason_set() {
        let r = Reason::ORDER | Reason::NAME;
        assert_eq!(
            r.iter().map(Reason::id).collect::<Vec<_>>(),
            ["order", "name"]
        );
        assert_eq!(alloc::format!("{r:?}"), "Reason(order|name)");
        assert_eq!(Reason::from_id("trail"), Some(Reason::TRAIL));
    }
}
