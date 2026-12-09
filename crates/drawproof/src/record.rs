//! SPEC.md sections 3, 4, 8 and 9: the announcement, the seed, the record and its
//! verification.

use crate::draw::{Group, Kind, Outcome, Tier, run};
use crate::error::Error;
use crate::nfc::nfc;
use crate::sha256::{Sha256, sha256};
use crate::text::{
    BeaconFormat, MIN_GOOD_SECRET_BYTES, Roster, canonical_beacon, field, is_canonical_beacon, is_clean_line, is_white,
    secret as parse_secret,
};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Most `note:` lines in an announcement.
pub const MAX_NOTES: usize = 20;
/// Most prize tiers.
pub const MAX_TIERS: usize = 1000;

/// Lower-case hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(D[(b >> 4) as usize] as char);
        s.push(D[(b & 15) as usize] as char);
    }
    s
}

/// 64 lower-case hex digits to 32 bytes.
pub fn parse_hex32(s: &str) -> Option<[u8; 32]> {
    let b = s.as_bytes();
    if b.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        let v = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        };
        out[i] = v(b[2 * i])? << 4 | v(b[2 * i + 1])?;
    }
    Some(out)
}

pub(crate) fn itoa(mut n: u64) -> String {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    String::from(core::str::from_utf8(&buf[i..]).expect("digits"))
}

/// A decimal number without sign or leading zeros, at most 10 digits.
fn parse_num(s: &str) -> Option<u64> {
    if s.is_empty() || s.len() > 10 || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0')) {
        return None;
    }
    s.parse().ok()
}

/// SHA-256 of the secret: the commitment published before the draw.
pub fn commitment(secret: &str) -> Result<[u8; 32], Error> {
    Ok(sha256(parse_secret(secret)?.as_bytes()))
}

/// SPEC.md 4.2: SHA-256 of `drawproof-seed-v1 LF <announcement sha256 hex> LF <secret> LF
/// <public value> LF` (an empty public value without one).
pub fn seed(announcement_sha256: &[u8; 32], secret: &str, beacon_value: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"drawproof-seed-v1\n");
    h.update(hex(announcement_sha256).as_bytes());
    h.update(b"\n");
    h.update(secret.as_bytes());
    h.update(b"\n");
    h.update(beacon_value.as_bytes());
    h.update(b"\n");
    h.finish()
}

/// What the organizer decides before the draw, as typed (cleaned by [`Announcement::new`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The draw's name.
    pub title: String,
    /// Free lines for date, place, organizer, rules (at most [`MAX_NOTES`]).
    pub notes: Vec<String>,
    /// What is drawn.
    pub kind: Kind,
    /// Whether and how a future public value takes part.
    pub beacon_format: BeaconFormat,
    /// Which public value, in words (empty for [`BeaconFormat::None`]), such as
    /// `2026-12-19 동행복권 로또 6/45 제1203회 당첨번호 6개와 보너스 번호`.
    pub beacon: String,
}

/// The announcement: everything fixed before the draw. Its SHA-256 is the fingerprint the
/// organizer publishes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    pub title: String,
    pub notes: Vec<String>,
    pub kind: Kind,
    pub roster_count: u32,
    pub roster_sha256: [u8; 32],
    /// Slot count and hash, for [`Kind::Assign`] only.
    pub slots: Option<(u32, [u8; 32])>,
    pub commitment: [u8; 32],
    pub beacon_format: BeaconFormat,
    /// The public value description, unless the format is `none`.
    pub beacon: Option<String>,
}

impl Announcement {
    /// Cleans the plan's text, checks the kind against the roster (and slots), and fixes the
    /// lists by their hashes.
    pub fn new(plan: &Plan, roster: &Roster, slots: Option<&Roster>, commitment: [u8; 32]) -> Result<Self, Error> {
        let title = field("title", &plan.title)?;
        if plan.notes.len() > MAX_NOTES {
            return Err(Error::TooManyLines { what: "notes", max: MAX_NOTES });
        }
        let notes = plan.notes.iter().map(|n| field("note", n)).collect::<Result<Vec<_>, _>>()?;
        let kind =
            match &plan.kind {
                Kind::Tiers(t) => Kind::Tiers(
                    t.iter()
                        .map(|t| Ok(Tier { size: t.size, label: field("tier label", &t.label)? }))
                        .collect::<Result<Vec<_>, Error>>()?,
                ),
                k => k.clone(),
            };
        let beacon = match plan.beacon_format {
            BeaconFormat::None => {
                if !plan.beacon.trim_matches(is_white).is_empty() {
                    return Err(Error::BeaconDescription { needed: false });
                }
                None
            }
            _ => {
                if plan.beacon.trim_matches(is_white).is_empty() {
                    return Err(Error::BeaconDescription { needed: true });
                }
                Some(field("public value description", &plan.beacon)?)
            }
        };
        let a = Announcement {
            title,
            notes,
            kind,
            roster_count: roster.len() as u32,
            roster_sha256: roster.sha256(),
            slots: slots.map(|s| (s.len() as u32, s.sha256())),
            commitment,
            beacon_format: plan.beacon_format,
            beacon,
        };
        a.check()?;
        Ok(a)
    }

    /// Kind parameters against the counts.
    fn check(&self) -> Result<(), Error> {
        let m = self.roster_count as u64;
        if m == 0 || m > crate::MAX_ENTRIES as u64 {
            return Err(Error::Range { what: "roster-count", value: m, min: 1, max: crate::MAX_ENTRIES as u64 });
        }
        if let Some((n, _)) = self.slots {
            if n == 0 || n as usize > crate::MAX_ENTRIES {
                return Err(Error::Range {
                    what: "slots-count",
                    value: n as u64,
                    min: 1,
                    max: crate::MAX_ENTRIES as u64,
                });
            }
        }
        match &self.kind {
            Kind::Pick(k) => {
                if *k == 0 || *k as u64 > m {
                    return Err(Error::Range { what: "count", value: *k as u64, min: 1, max: m });
                }
            }
            Kind::Groups(g) => {
                if *g < 2 || *g as u64 > m {
                    return Err(Error::Range { what: "groups", value: *g as u64, min: 2, max: m.max(2) });
                }
            }
            Kind::Tiers(t) => {
                if t.is_empty() {
                    return Err(Error::Empty { what: "tiers" });
                }
                if t.len() > MAX_TIERS {
                    return Err(Error::TooManyLines { what: "tiers", max: MAX_TIERS });
                }
                let mut sum = 0u64;
                for tier in t {
                    if tier.size == 0 {
                        return Err(Error::Range { what: "tier size", value: 0, min: 1, max: m });
                    }
                    sum += tier.size as u64;
                }
                if sum > m {
                    return Err(Error::Range { what: "winners in all tiers", value: sum, min: 1, max: m });
                }
            }
            Kind::Order | Kind::Assign => {}
        }
        if matches!(self.kind, Kind::Assign) != self.slots.is_some() {
            return Err(Error::Slots { needed: matches!(self.kind, Kind::Assign) });
        }
        Ok(())
    }

    /// SPEC.md 3.1: the canonical text, one `key: value` per line, each ending with LF.
    pub fn text(&self) -> String {
        let mut s = String::new();
        let mut line = |k: &str, v: &str| {
            s.push_str(k);
            s.push_str(": ");
            s.push_str(v);
            s.push('\n');
        };
        line("drawproof", "1");
        line("title", &self.title);
        for n in &self.notes {
            line("note", n);
        }
        line("kind", self.kind.name());
        match &self.kind {
            Kind::Pick(k) => line("count", &itoa(*k as u64)),
            Kind::Groups(g) => line("groups", &itoa(*g as u64)),
            Kind::Tiers(t) => {
                for tier in t {
                    line("tier", &format!("{} {}", tier.size, tier.label));
                }
            }
            Kind::Order | Kind::Assign => {}
        }
        line("roster-count", &itoa(self.roster_count as u64));
        line("roster-sha256", &hex(&self.roster_sha256));
        if let Some((n, h)) = &self.slots {
            line("slots-count", &itoa(*n as u64));
            line("slots-sha256", &hex(h));
        }
        line("commitment", &hex(&self.commitment));
        line("beacon-format", self.beacon_format.name());
        if let Some(b) = &self.beacon {
            line("beacon", b);
        }
        s
    }

    /// SHA-256 of [`Announcement::text`]: the fingerprint to publish.
    pub fn sha256(&self) -> [u8; 32] {
        sha256(self.text().as_bytes())
    }

    /// Reads an announcement in canonical form (after [`repair`] when it came through a
    /// messenger or a web form). Anything else is refused, so equal announcements have equal
    /// text and equal hashes.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let lines: Vec<&str> = match text.strip_suffix('\n') {
            Some(t) => t.split('\n').collect(),
            None => return Err(syntax(0, "the text does not end with a line break")),
        };
        Self::parse_lines(&lines, 1)
    }

    fn parse_lines(lines: &[&str], first_line: usize) -> Result<Self, Error> {
        let mut c = KeyCursor { lines, at: 0, first_line };
        if c.expect("drawproof")? != "1" {
            return Err(syntax(first_line, "only drawproof version 1 is known"));
        }
        let title = c.text("title")?;
        let mut notes = Vec::new();
        while c.peek_key() == Some("note") {
            if notes.len() == MAX_NOTES {
                return Err(c.err("more than 20 notes"));
            }
            notes.push(c.text("note")?);
        }
        let kind = match c.expect("kind")? {
            "order" => Kind::Order,
            "pick" => Kind::Pick(c.num("count")?),
            "groups" => Kind::Groups(c.num("groups")?),
            "tiers" => {
                let mut t = Vec::new();
                while c.peek_key() == Some("tier") {
                    if t.len() == MAX_TIERS {
                        return Err(c.err("more than 1000 tiers"));
                    }
                    let v = c.expect("tier")?;
                    let (n, label) = v.split_once(' ').ok_or_else(|| c.err_prev("tier: needs a size and a label"))?;
                    let size = parse_num(n)
                        .filter(|&n| n <= u32::MAX as u64)
                        .ok_or_else(|| c.err_prev("tier: the size is not a number"))?;
                    if !is_clean_line(label) {
                        return Err(c.err_prev("tier: the label is not in clean form"));
                    }
                    t.push(Tier { size: size as u32, label: label.to_string() });
                }
                Kind::Tiers(t)
            }
            "assign" => Kind::Assign,
            _ => return Err(c.err_prev("kind: not one of order, pick, tiers, groups, assign")),
        };
        let roster_count = c.num("roster-count")?;
        let roster_sha256 = c.hash("roster-sha256")?;
        let slots =
            if matches!(kind, Kind::Assign) { Some((c.num("slots-count")?, c.hash("slots-sha256")?)) } else { None };
        let commitment = c.hash("commitment")?;
        let beacon_format = BeaconFormat::from_name(c.expect("beacon-format")?)
            .ok_or_else(|| c.err_prev("beacon-format: not one of none, numbers, text"))?;
        let beacon = if beacon_format == BeaconFormat::None { None } else { Some(c.text("beacon")?) };
        if c.at != lines.len() {
            return Err(c.err("unexpected line"));
        }
        let a =
            Announcement { title, notes, kind, roster_count, roster_sha256, slots, commitment, beacon_format, beacon };
        a.check().map_err(|e| syntax(first_line, &e.to_string()))?;
        // Numbers and hex digits were read strictly, so the text is canonical; keep the
        // round trip as a guard.
        let mut joined = lines.join("\n");
        joined.push('\n');
        if a.text() != joined {
            return Err(syntax(first_line, "the announcement is not in canonical form"));
        }
        Ok(a)
    }
}

fn syntax(line: usize, why: &str) -> Error {
    Error::Syntax { line, why: why.to_string() }
}

struct KeyCursor<'a, 'b> {
    lines: &'b [&'a str],
    at: usize,
    first_line: usize,
}

impl<'a> KeyCursor<'a, '_> {
    fn err(&self, why: &str) -> Error {
        syntax(self.first_line + self.at, why)
    }
    fn err_prev(&self, why: &str) -> Error {
        syntax(self.first_line + self.at.saturating_sub(1), why)
    }
    fn peek_key(&self) -> Option<&'a str> {
        self.lines.get(self.at).and_then(|l| l.split_once(": ")).map(|(k, _)| k)
    }
    fn expect(&mut self, key: &str) -> Result<&'a str, Error> {
        let Some(l) = self.lines.get(self.at) else {
            return Err(self.err(&format!("expected `{key}: ...`, found the end")));
        };
        match l.split_once(": ") {
            Some((k, v)) if k == key => {
                self.at += 1;
                Ok(v)
            }
            _ => Err(self.err(&format!("expected `{key}: ...`"))),
        }
    }
    fn text(&mut self, key: &str) -> Result<String, Error> {
        let v = self.expect(key)?;
        if !is_clean_line(v) {
            return Err(self.err_prev(&format!("{key}: not in clean form")));
        }
        Ok(v.to_string())
    }
    fn num(&mut self, key: &str) -> Result<u32, Error> {
        let v = self.expect(key)?;
        parse_num(v)
            .filter(|&n| n <= u32::MAX as u64)
            .map(|n| n as u32)
            .ok_or_else(|| self.err_prev(&format!("{key}: not a number")))
    }
    fn hash(&mut self, key: &str) -> Result<[u8; 32], Error> {
        let v = self.expect(key)?;
        parse_hex32(v).ok_or_else(|| self.err_prev(&format!("{key}: not 64 lower-case hex digits")))
    }
}

/// A finished draw: the announcement, the lists, the revealed secret and public value, the
/// seed and the outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draw {
    pub announcement: Announcement,
    pub roster: Roster,
    pub slots: Option<Roster>,
    pub secret: String,
    /// Canonical public value, unless the format is `none`.
    pub beacon_value: Option<String>,
    pub seed: [u8; 32],
    pub outcome: Outcome,
}

impl Draw {
    /// Runs the draw: checks that `roster` and `slots` are the announced lists, that the
    /// secret matches the commitment, writes the public value canonically, derives the seed
    /// and the outcome.
    pub fn new(
        announcement: &Announcement,
        roster: &Roster,
        slots: Option<&Roster>,
        secret: &str,
        beacon_value: Option<&str>,
    ) -> Result<Draw, Error> {
        let a = announcement;
        let mismatch = |what, (en, eh): (u32, [u8; 32]), r: &Roster| {
            if r.len() as u32 != en || r.sha256() != eh {
                Err(Error::ListMismatch {
                    what,
                    expected: eh,
                    found: r.sha256(),
                    expected_len: en,
                    found_len: r.len() as u32,
                })
            } else {
                Ok(())
            }
        };
        mismatch("roster", (a.roster_count, a.roster_sha256), roster)?;
        match (a.slots, slots) {
            (Some(e), Some(s)) => mismatch("slots", e, s)?,
            (None, None) => {}
            (Some(_), None) => return Err(Error::Slots { needed: true }),
            (None, Some(_)) => return Err(Error::Slots { needed: false }),
        }
        let secret = parse_secret(secret)?;
        if sha256(secret.as_bytes()) != a.commitment {
            return Err(Error::CommitmentMismatch);
        }
        let given = beacon_value.filter(|v| !v.trim_matches(is_white).is_empty());
        let beacon_value = match (a.beacon_format, given) {
            (BeaconFormat::None, None) => None,
            (BeaconFormat::None, Some(_)) => return Err(Error::UnexpectedBeaconValue),
            (_, None) => return Err(Error::MissingBeaconValue),
            (f, Some(v)) => Some(canonical_beacon(f, v)?),
        };
        let ah = a.sha256();
        let seed = seed(&ah, &secret, beacon_value.as_deref().unwrap_or(""));
        let outcome = run(&a.kind, roster.len(), slots.map_or(0, |s| s.len()), seed);
        Ok(Draw {
            announcement: a.clone(),
            roster: roster.clone(),
            slots: slots.cloned(),
            secret,
            beacon_value,
            seed,
            outcome,
        })
    }

    /// SPEC.md 8.2: the result section, one line per entry.
    pub fn result_text(&self) -> String {
        let e = self.roster.entries();
        let mut s = String::new();
        let person = |s: &mut String, i: u32| {
            s.push('#');
            s.push_str(&itoa(i as u64 + 1));
            s.push(' ');
            s.push_str(&e[i as usize]);
        };
        match &self.outcome {
            Outcome::Ranked(p) => {
                for (r, &i) in p.iter().enumerate() {
                    s.push_str(&itoa(r as u64 + 1));
                    s.push_str(". ");
                    person(&mut s, i);
                    s.push('\n');
                }
            }
            Outcome::Grouped(groups) => {
                let tiers = matches!(self.announcement.kind, Kind::Tiers(_));
                for (g, Group { label, members }) in groups.iter().enumerate() {
                    if tiers {
                        s.push_str(&format!("tier {}: {}\n", g + 1, label));
                    } else {
                        s.push_str(&format!("group {}\n", g + 1));
                    }
                    for (r, &i) in members.iter().enumerate() {
                        s.push_str(&itoa(r as u64 + 1));
                        s.push_str(". ");
                        person(&mut s, i);
                        s.push('\n');
                    }
                }
            }
            Outcome::Assigned { pairs, waitlist, by_draw } => {
                let slots = self.slots.as_ref().expect("assign has slots").entries();
                for (r, &(i, j)) in pairs.iter().enumerate() {
                    if *by_draw {
                        s.push_str(&itoa(r as u64 + 1));
                        s.push_str(". ");
                    }
                    person(&mut s, i);
                    s.push_str(&format!(" -> @{} {}\n", j + 1, slots[j as usize]));
                }
                for (w, &i) in waitlist.iter().enumerate() {
                    s.push_str(&itoa((pairs.len() + w) as u64 + 1));
                    s.push_str(". ");
                    person(&mut s, i);
                    s.push_str(&format!(" -> waitlist {}\n", w + 1));
                }
            }
        }
        s
    }

    /// SPEC.md 8.1: the whole record, to publish after the draw.
    pub fn record(&self) -> String {
        let mut s = String::from("drawproof record 1\n== announcement ==\n");
        s.push_str(&self.announcement.text());
        s.push_str("== roster ==\n");
        s.push_str(&self.roster.canonical());
        if let Some(sl) = &self.slots {
            s.push_str("== slots ==\n");
            s.push_str(&sl.canonical());
        }
        s.push_str("== reveal ==\n");
        s.push_str(&format!("announcement-sha256: {}\n", hex(&self.announcement.sha256())));
        s.push_str(&format!("secret: {}\n", self.secret));
        if let Some(b) = &self.beacon_value {
            s.push_str(&format!("beacon-value: {b}\n"));
        }
        s.push_str(&format!("seed: {}\n", hex(&self.seed)));
        s.push_str("== result ==\n");
        s.push_str(&self.result_text());
        s
    }
}

/// SPEC.md 9.1: undoes what messengers, mail and web forms do to text without changing any
/// canonical record: a leading byte order mark, CR LF or CR line ends, white space at line
/// ends, blank lines before and after. Returns the text and whether anything changed.
pub fn repair(text: &str) -> (String, bool) {
    let t = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut lines: Vec<&str> = crate::text::split_lines(t).map(|l| l.trim_end_matches(is_white)).collect();
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let start = lines.iter().position(|l| !l.is_empty()).unwrap_or(lines.len());
    let mut out = lines[start..].join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    let changed = out != text;
    (out, changed)
}

/// One check of [`verify`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    /// `format`, `announcement-hash`, `roster-hash`, `slots-hash`, `commitment`,
    /// `beacon-value`, `seed`, `result`.
    pub id: &'static str,
    pub ok: bool,
    /// What was compared, or what is wrong.
    pub detail: String,
}

/// Something a reader should know although every check passed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// `no-beacon`, `short-secret`, `duplicates`, `not-nfc`, `repaired`.
    pub code: &'static str,
    pub detail: String,
}

/// The answer of [`verify`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// Every check passed.
    pub ok: bool,
    pub checks: Vec<Check>,
    pub warnings: Vec<Warning>,
    /// The draw recomputed from the record's announcement, lists, secret and public value,
    /// when the record could be read.
    pub draw: Option<Draw>,
}

/// SPEC.md 9: reads a record, recomputes every hash, the seed and the result, and compares
/// them with what the record says.
pub fn verify(record: &str) -> Verdict {
    let (text, repaired) = repair(record);
    let first = verify_canonical(&text);
    let mut v = if !first.ok && nfc(&text) != text {
        // A messenger may have decomposed Korean (or other) letters; NFC cannot change a
        // record made by a conforming tool, so try again with it.
        let second = verify_canonical(&nfc(&text));
        if second.ok {
            let mut s = second;
            s.warnings.push(Warning {
                code: "repaired",
                detail: String::from("letters were decomposed (as macOS and some messengers do); read in NFC"),
            });
            s
        } else {
            first
        }
    } else {
        first
    };
    if repaired {
        v.warnings.push(Warning {
            code: "repaired",
            detail: String::from(
                "line ends, a byte order mark, spaces at line ends or blank lines around the record were tidied",
            ),
        });
    }
    v
}

/// [`verify`], plus a check (`published`) that the record's announcement is the one whose
/// fingerprint was published before the draw. `published` is its SHA-256 in hex, or the first
/// 16 or more hex digits of it (spaces, dashes and letter case ignored).
///
/// A record is consistent by itself only: someone could make up a whole new announcement,
/// roster and secret. What ties it to the real draw is the fingerprint everyone saw before.
pub fn verify_published(record: &str, published: &str) -> Verdict {
    let mut v = verify(record);
    let want: String =
        published.chars().filter(|c| !is_white(*c) && *c != '-' && *c != ':').map(|c| c.to_ascii_lowercase()).collect();
    let check = if want.len() < 16 || want.len() > 64 || !want.bytes().all(|b| b.is_ascii_hexdigit()) {
        Check {
            id: "published",
            ok: false,
            detail: String::from("give at least the first 16 hex digits of the published announcement SHA-256"),
        }
    } else {
        match &v.draw {
            Some(d) => {
                let h = hex(&d.announcement.sha256());
                Check {
                    id: "published",
                    ok: h.starts_with(&want),
                    detail: format!("announcement {h}, published {want}"),
                }
            }
            None => Check { id: "published", ok: false, detail: String::from("the record could not be read") },
        }
    };
    v.ok &= check.ok;
    v.checks.push(check);
    v
}

fn verify_canonical(text: &str) -> Verdict {
    let mut checks = Vec::new();
    let mut warnings = Vec::new();
    let parsed = match parse_record(text) {
        Ok(p) => p,
        Err(e) => {
            checks.push(Check { id: "format", ok: false, detail: e.to_string() });
            return Verdict { ok: false, checks, warnings, draw: None };
        }
    };
    checks.push(Check { id: "format", ok: true, detail: String::from("drawproof record 1") });
    let a = &parsed.announcement;
    let ah = a.sha256();
    checks.push(Check {
        id: "announcement-hash",
        ok: ah == parsed.announcement_sha256,
        detail: format!("computed {}, record says {}", hex(&ah), hex(&parsed.announcement_sha256)),
    });
    let rh = parsed.roster.sha256();
    checks.push(Check {
        id: "roster-hash",
        ok: rh == a.roster_sha256,
        detail: format!("{} entries, computed {}, announced {}", parsed.roster.len(), hex(&rh), hex(&a.roster_sha256)),
    });
    if let (Some(sl), Some((_, h))) = (&parsed.slots, a.slots) {
        let sh = sl.sha256();
        checks.push(Check {
            id: "slots-hash",
            ok: sh == h,
            detail: format!("{} slots, computed {}, announced {}", sl.len(), hex(&sh), hex(&h)),
        });
    }
    let ch = sha256(parsed.secret.as_bytes());
    checks.push(Check {
        id: "commitment",
        ok: ch == a.commitment,
        detail: format!("SHA-256 of the secret {}, announced {}", hex(&ch), hex(&a.commitment)),
    });
    let beacon_ok = match (&a.beacon_format, &parsed.beacon_value) {
        (BeaconFormat::None, None) => true,
        (f, Some(v)) => is_canonical_beacon(*f, v),
        _ => false,
    };
    checks.push(Check {
        id: "beacon-value",
        ok: beacon_ok,
        detail: match &parsed.beacon_value {
            None => String::from("no public value"),
            Some(v) if beacon_ok => format!("{v} ({})", a.beacon.as_deref().unwrap_or("")),
            Some(v) => format!("`{v}` is not written in the canonical {} form", a.beacon_format.name()),
        },
    });
    let seed = seed(&ah, &parsed.secret, parsed.beacon_value.as_deref().unwrap_or(""));
    checks.push(Check {
        id: "seed",
        ok: seed == parsed.seed,
        detail: format!("computed {}, record says {}", hex(&seed), hex(&parsed.seed)),
    });
    let outcome = run(&a.kind, parsed.roster.len(), parsed.slots.as_ref().map_or(0, |s| s.len()), seed);
    let draw = Draw {
        announcement: a.clone(),
        roster: parsed.roster.clone(),
        slots: parsed.slots.clone(),
        secret: parsed.secret.clone(),
        beacon_value: parsed.beacon_value.clone(),
        seed,
        outcome,
    };
    let expect = draw.result_text();
    let result_ok = expect == parsed.result;
    let detail = if result_ok {
        format!("{} lines, same as recomputed", expect.lines().count())
    } else {
        let mut el = expect.split('\n');
        let mut fl = parsed.result.split('\n');
        let mut n = 1;
        loop {
            match (el.next(), fl.next()) {
                (Some(x), Some(y)) if x == y => n += 1,
                (x, y) => {
                    break format!(
                        "result line {n}: recomputed `{}`, record says `{}`",
                        x.unwrap_or("(end)"),
                        y.unwrap_or("(end)")
                    );
                }
            }
        }
    };
    checks.push(Check { id: "result", ok: result_ok, detail });
    if a.beacon_format == BeaconFormat::None {
        warnings.push(Warning {
            code: "no-beacon",
            detail: String::from(
                "no public value: the organizer could have tried secrets until the result suited them",
            ),
        });
    }
    if parsed.secret.len() < MIN_GOOD_SECRET_BYTES {
        warnings.push(Warning {
            code: "short-secret",
            detail: format!(
                "the secret has {} characters; a short secret can be guessed from the commitment before the draw",
                parsed.secret.len()
            ),
        });
    }
    let dup = parsed.roster.duplicates();
    if !dup.is_empty() {
        let list: Vec<String> =
            dup.iter().take(5).map(|g| g.iter().map(|n| format!("#{n}")).collect::<Vec<_>>().join(" = ")).collect();
        warnings.push(Warning {
            code: "duplicates",
            detail: format!("{} names appear more than once: {}", dup.len(), list.join(", ")),
        });
    }
    let not_nfc =
        parsed.roster.entries().iter().chain(parsed.slots.iter().flat_map(|s| s.entries())).any(|e| nfc(e) != *e);
    if not_nfc {
        warnings.push(Warning {
            code: "not-nfc",
            detail: String::from(
                "some lines are not in Unicode NFC; the tool that made the record does not follow SPEC.md 2.2",
            ),
        });
    }
    let ok = checks.iter().all(|c| c.ok);
    Verdict { ok, checks, warnings, draw: Some(draw) }
}

struct ParsedRecord {
    announcement: Announcement,
    roster: Roster,
    slots: Option<Roster>,
    announcement_sha256: [u8; 32],
    secret: String,
    beacon_value: Option<String>,
    seed: [u8; 32],
    result: String,
}

fn parse_record(text: &str) -> Result<ParsedRecord, Error> {
    let body = text.strip_suffix('\n').ok_or_else(|| syntax(0, "empty record"))?;
    let lines: Vec<&str> = body.split('\n').collect();
    let mut at = 0usize;
    let want = |at: &mut usize, l: &str| -> Result<(), Error> {
        if lines.get(*at) == Some(&l) {
            *at += 1;
            Ok(())
        } else {
            Err(syntax(*at + 1, &format!("expected `{l}`")))
        }
    };
    want(&mut at, "drawproof record 1")?;
    want(&mut at, "== announcement ==")?;
    let ann_start = at;
    while at < lines.len() && lines[at] != "== roster ==" {
        at += 1;
    }
    let announcement = Announcement::parse_lines(&lines[ann_start..at], ann_start + 1)?;
    want(&mut at, "== roster ==")?;
    let take = |at: &mut usize, n: u32, what: &'static str| -> Result<Roster, Error> {
        let n = n as usize;
        if lines.len() < *at + n {
            return Err(syntax(lines.len(), &format!("{what}: the record ends before {n} lines")));
        }
        let first = *at + 1;
        let r =
            Roster::from_clean(what, lines[*at..*at + n].iter().map(|s| s.to_string()).collect()).map_err(
                |e| match e {
                    Error::NotClean { line, .. } => {
                        syntax(first + line - 1, &format!("{what}: entry not in clean form"))
                    }
                    e => e,
                },
            )?;
        *at += n;
        Ok(r)
    };
    let roster = take(&mut at, announcement.roster_count, "roster")?;
    let slots = match announcement.slots {
        Some((n, _)) => {
            want(&mut at, "== slots ==")?;
            Some(take(&mut at, n, "slots")?)
        }
        None => None,
    };
    want(&mut at, "== reveal ==")?;
    let mut c = KeyCursor { lines: &lines[..], at, first_line: 1 };
    let announcement_sha256 = c.hash("announcement-sha256")?;
    let secret_text = c.expect("secret")?;
    let secret = parse_secret(secret_text).map_err(|e| c.err_prev(&e.to_string()))?;
    if secret != secret_text {
        return Err(c.err_prev("secret: white space around it"));
    }
    let beacon_value = if announcement.beacon_format == BeaconFormat::None {
        None
    } else {
        let v = c.expect("beacon-value")?;
        Some(v.to_string())
    };
    let seed = c.hash("seed")?;
    at = c.at;
    want(&mut at, "== result ==")?;
    let mut result = lines[at..].join("\n");
    if at < lines.len() {
        result.push('\n');
    }
    Ok(ParsedRecord { announcement, roster, slots, announcement_sha256, secret, beacon_value, seed, result })
}
