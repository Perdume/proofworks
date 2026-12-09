//! The rule checker: one pass over the bytes, no message values built.
//!
//! [`scan`] walks the records with the schema and reports every rule of
//! [`crate::rules`] the bytes break. It is written independently of
//! [`crate::decode`] and [`crate::encode`]; the test suite requires, for
//! every input it generates, that
//!
//! - `scan` reports nothing exactly when `decode` succeeds, every string
//!   of the value is valid UTF-8 and `encode(decode(bytes)) == bytes` (the
//!   rule list characterises the canonical form), and
//! - `scan` reports a malformed rule (or a missing required field) exactly
//!   when `decode` fails.

use alloc::collections::BTreeSet;
use alloc::vec;
use alloc::vec::Vec;

use crate::decode::{Limits, decode, from_varint};
use crate::encode::encode;
use crate::rules::{Class, Finding, Rule};
use crate::schema::{Field, Presence, Schema, Type};
use crate::value::{MapKey, Msg, Slot, Val, strings_valid};
use crate::wire;

/// At most this many findings are listed; [`Scan::rules`] still records
/// every rule seen.
pub const MAX_FINDINGS: usize = 64;

/// What [`scan`] found.
#[derive(Clone, Debug, Default)]
pub struct Scan {
    /// Rules broken, in input order (at most [`MAX_FINDINGS`]). Does not
    /// include `malformed`.
    pub findings: Vec<Finding>,
    /// Every rule broken anywhere, as a bit set over [`Rule::ALL`] indexes.
    pub rules: u64,
    /// The malformation that stopped the scan, if any.
    pub malformed: Option<Finding>,
}

impl Scan {
    /// No rule broken: the bytes are the canonical encoding of a message.
    pub fn is_canonical(&self) -> bool {
        self.rules == 0 && self.malformed.is_none()
    }

    /// Was this rule broken anywhere (malformation included)?
    pub fn has(&self, r: Rule) -> bool {
        self.rules & bit(r) != 0
    }
}

fn bit(r: Rule) -> u64 {
    1u64 << (Rule::ALL.iter().position(|&x| x == r).unwrap_or(63) as u32)
}

/// The verdict on a byte string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The one canonical encoding of the message it decodes to.
    Canonical,
    /// A message every parser of the differential reads the same way, but
    /// not in canonical form. The finding is the first rule broken.
    NonCanonical(Finding),
    /// Bytes that parsers are known to read differently. The finding is the
    /// first rule of class [`Class::Ambiguous`] broken.
    Ambiguous(Finding),
    /// Not a message of this type.
    Invalid(Finding),
}

impl Verdict {
    /// `canonical`, `non-canonical`, `ambiguous` or `invalid`.
    pub fn name(self) -> &'static str {
        match self {
            Verdict::Canonical => "canonical",
            Verdict::NonCanonical(_) => "non-canonical",
            Verdict::Ambiguous(_) => "ambiguous",
            Verdict::Invalid(_) => "invalid",
        }
    }

    /// The finding behind the verdict.
    pub fn finding(self) -> Option<Finding> {
        match self {
            Verdict::Canonical => None,
            Verdict::NonCanonical(f) | Verdict::Ambiguous(f) | Verdict::Invalid(f) => Some(f),
        }
    }
}

/// [`check`]'s answer: the verdict and everything the scan found.
#[derive(Clone, Debug)]
pub struct Report {
    pub verdict: Verdict,
    pub scan: Scan,
}

/// Checks `buf` against message type `msg_idx`.
pub fn check(schema: &Schema, msg_idx: usize, buf: &[u8], limits: Limits) -> Report {
    let s = scan(schema, msg_idx, buf, limits);
    if s.is_canonical() {
        return Report { verdict: Verdict::Canonical, scan: s };
    }
    let mut all = s.findings.clone();
    all.extend(s.malformed);
    all.sort_by_key(|f| f.offset);
    let verdict = if let Some(&a) = all.iter().find(|f| f.rule.class() == Class::Ambiguous) {
        Verdict::Ambiguous(a)
    } else if let Err(e) = decode(schema, msg_idx, buf, limits) {
        Verdict::Invalid(s.malformed.unwrap_or(e))
    } else {
        Verdict::NonCanonical(all[0])
    };
    Report { verdict, scan: s }
}

/// Why [`canonicalize`] refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanonicalizeError {
    /// The bytes are not a message of this type.
    Invalid(Finding),
    /// Parsers read the bytes differently, so there is no one message to
    /// write canonically.
    Ambiguous(Finding),
    /// The message has unknown fields (or closed-enum values the enum does
    /// not declare); the canonical form drops them. Pass `drop_unknown`.
    Unknown,
    /// A string field without UTF-8 validation holds invalid UTF-8, which
    /// has no canonical form.
    NotUtf8,
}

/// The canonical encoding of the message `buf` decodes to.
///
/// Refuses ambiguous bytes, and bytes with unknown fields unless
/// `drop_unknown` is set (the canonical form has no unknown fields).
pub fn canonicalize(
    schema: &Schema,
    msg_idx: usize,
    buf: &[u8],
    limits: Limits,
    drop_unknown: bool,
) -> Result<Vec<u8>, CanonicalizeError> {
    let r = check(schema, msg_idx, buf, limits);
    match r.verdict {
        Verdict::Canonical => return Ok(buf.to_vec()),
        Verdict::Invalid(f) => return Err(CanonicalizeError::Invalid(f)),
        Verdict::Ambiguous(f) => return Err(CanonicalizeError::Ambiguous(f)),
        Verdict::NonCanonical(_) => {}
    }
    let m = decode(schema, msg_idx, buf, limits).map_err(CanonicalizeError::Invalid)?;
    if !drop_unknown && has_unknown(&m) {
        return Err(CanonicalizeError::Unknown);
    }
    if !strings_valid(schema, msg_idx, &m) {
        return Err(CanonicalizeError::NotUtf8);
    }
    Ok(encode(schema, msg_idx, &m))
}

/// Does the message, or any message inside it, have unknown fields?
pub fn has_unknown(m: &Msg) -> bool {
    if !m.unknown.is_empty() {
        return true;
    }
    let sub = |v: &Val| matches!(v, Val::Msg(s) if has_unknown(s));
    m.fields.values().any(|slot| match slot {
        Slot::One(v) => sub(v),
        Slot::Many(vs) => vs.iter().any(sub),
        Slot::Map(map) => map.values().any(sub),
    })
}

/// Scans `buf` as a message of type `msg_idx`.
pub fn scan(schema: &Schema, msg_idx: usize, buf: &[u8], limits: Limits) -> Scan {
    let mut s = Scanner { schema, buf, max_depth: limits.max_depth, out: Scan::default() };
    if let Err(f) = s.message(msg_idx, 0, buf.len(), 0, None) {
        s.out.rules |= bit(f.rule);
        s.out.malformed = Some(f);
    }
    s.out
}

struct Scanner<'a> {
    schema: &'a Schema,
    buf: &'a [u8],
    max_depth: u32,
    out: Scan,
}

type R<T> = Result<T, Finding>;

fn bad<T>(rule: Rule, offset: usize) -> R<T> {
    Err(Finding { rule, offset })
}

impl Scanner<'_> {
    fn find(&mut self, rule: Rule, offset: usize) {
        self.out.rules |= bit(rule);
        if self.out.findings.len() < MAX_FINDINGS {
            self.out.findings.push(Finding { rule, offset });
        }
    }

    /// Truncated at the end of the input, overrun inside it.
    fn short(&self, end: usize) -> Rule {
        if end < self.buf.len() { Rule::Overrun } else { Rule::Truncated }
    }

    fn varint(&self, pos: usize, end: usize) -> R<wire::Varint> {
        match wire::read_varint(&self.buf[..end], pos) {
            Ok(v) => Ok(v),
            Err(wire::VarintError::Truncated) => bad(self.short(end), pos),
            Err(wire::VarintError::TooLong) => bad(Rule::VarintTooLong, pos),
        }
    }

    fn tag(&mut self, pos: usize, end: usize) -> R<(u32, u8, usize)> {
        self.tag_in(pos, end, false)
    }

    /// A tag; `nested` inside a map entry or a skipped group, where some
    /// parsers skip field number 0 or wire type 6/7 instead of rejecting it.
    fn tag_in(&mut self, pos: usize, end: usize, nested: bool) -> R<(u32, u8, usize)> {
        let t = self.varint(pos, end)?;
        if t.value > u32::MAX as u64 {
            return bad(Rule::TagOverflow, pos);
        }
        let (num, wt) = ((t.value >> 3) as u32, (t.value & 7) as u8);
        if num == 0 {
            return bad(if nested { Rule::NestedBadTag } else { Rule::FieldZero }, pos);
        }
        if wt > 5 {
            return bad(if nested { Rule::NestedBadTag } else { Rule::BadWireType }, pos);
        }
        if t.len > 5 {
            self.find(Rule::TagTooLong, pos);
        } else if !t.minimal {
            self.find(Rule::OverlongTag, pos);
        }
        Ok((num, wt, pos + t.len))
    }

    fn length(&mut self, pos: usize, end: usize) -> R<(usize, usize)> {
        let n = self.varint(pos, end)?;
        if n.value > i32::MAX as u64 {
            return bad(Rule::LengthOverflow, pos);
        }
        let start = pos + n.len;
        if start.checked_add(n.value as usize).is_none_or(|stop| stop > end) {
            return bad(self.short(end), pos);
        }
        if n.len > 5 {
            self.find(Rule::LengthTooLong, pos);
        } else if !n.minimal {
            self.find(Rule::OverlongLength, pos);
        }
        Ok((start, start + n.value as usize))
    }

    fn skip(&mut self, num: u32, wt: u8, pos: usize, end: usize, depth: u32) -> R<usize> {
        match wt {
            wire::VARINT => {
                let v = self.varint(pos, end)?;
                if v.overflow {
                    self.find(Rule::VarintOverflow, pos);
                }
                Ok(pos + v.len)
            }
            wire::I64 => if pos + 8 > end { bad(self.short(end), pos) } else { Ok(pos + 8) },
            wire::I32 => if pos + 4 > end { bad(self.short(end), pos) } else { Ok(pos + 4) },
            wire::LEN => Ok(self.length(pos, end)?.1),
            wire::SGROUP => {
                if depth + 1 > self.max_depth {
                    return bad(Rule::TooDeep, pos);
                }
                let mut p = pos;
                loop {
                    if p >= end {
                        return bad(Rule::UnterminatedGroup, pos);
                    }
                    let (n, w, after) = self.tag_in(p, end, true)?;
                    if w == wire::EGROUP {
                        return if n == num { Ok(after) } else { bad(Rule::GroupMismatch, p) };
                    }
                    p = self.skip(n, w, after, end, depth + 1)?;
                }
            }
            _ => bad(Rule::UnexpectedEndGroup, pos),
        }
    }

    fn message(&mut self, mi: usize, mut pos: usize, end: usize, depth: u32, group: Option<u32>) -> R<usize> {
        let schema = self.schema;
        let desc = &schema.messages[mi];
        let start = pos;
        let mut last = 0u32;
        let mut last_repeatable = false;
        let mut oneof_set: Vec<u32> = vec![0; desc.oneofs.len()];
        let mut oneof_msgs: Vec<Vec<u32>> = vec![Vec::new(); desc.oneofs.len()];
        let has_required = desc.fields.iter().any(|f| f.presence == Presence::Required);
        let mut required_seen: Vec<bool> = if has_required { vec![false; desc.fields.len()] } else { Vec::new() };
        let mut map_prev: Option<(u32, MapKey)> = None;
        let mut map_seen: BTreeSet<(u32, MapKey)> = BTreeSet::new();
        let mut merged: Vec<u32> = Vec::new();
        loop {
            if pos >= end {
                if group.is_some() {
                    return bad(Rule::UnterminatedGroup, pos);
                }
                break;
            }
            let rec = pos;
            let (num, wt, after) = self.tag(pos, end)?;
            if wt == wire::EGROUP {
                match group {
                    Some(g) if g == num => {
                        pos = after;
                        break;
                    }
                    Some(_) => return bad(Rule::GroupMismatch, rec),
                    None => return bad(Rule::UnexpectedEndGroup, rec),
                }
            }
            pos = after;
            let fi = desc.field_index(num);
            let field = fi.map(|i| &desc.fields[i]);
            let repeatable = field.is_some_and(|f| f.repeated && !f.packed);
            if num < last {
                self.find(Rule::FieldOrder, rec);
            } else if num == last && !(repeatable && last_repeatable) {
                self.find(Rule::DuplicateField, rec);
            }
            last = num;
            last_repeatable = repeatable;
            if map_prev.as_ref().is_some_and(|(n, _)| *n != num) {
                map_prev = None;
            }
            let (Some(fi), Some(f)) = (fi, field) else {
                self.find(Rule::UnknownField, rec);
                pos = self.skip(num, wt, pos, end, depth)?;
                continue;
            };
            if let Some(o) = f.oneof {
                let o = o as usize;
                if oneof_set[o] != 0 && oneof_set[o] != num {
                    self.find(Rule::OneofMultiple, rec);
                    if f.ty.is_message() && oneof_msgs[o].contains(&num) {
                        self.find(Rule::OneofReentry, rec);
                    }
                }
                if f.ty.is_message() && !oneof_msgs[o].contains(&num) {
                    oneof_msgs[o].push(num);
                }
                oneof_set[o] = num;
            }
            if f.repeated && f.ty.packable() && wt == wire::LEN {
                if !f.packed {
                    self.find(Rule::Packing, rec);
                }
                let (s, e) = self.length(pos, end)?;
                if s == e {
                    self.find(Rule::EmptyPacked, rec);
                }
                self.packed(f, s, e)?;
                pos = e;
                continue;
            }
            let expected = if f.ty.is_message() {
                if f.delimited { wire::SGROUP } else { wire::LEN }
            } else {
                f.ty.wire_type()
            };
            if wt != expected {
                self.find(Rule::WireType, rec);
                pos = self.skip(num, wt, pos, end, depth)?;
                continue;
            }
            if has_required {
                required_seen[fi] = true;
            }
            if f.packed {
                self.find(Rule::Packing, rec);
            }
            if f.map {
                let (s, e) = self.length(pos, end)?;
                self.map_entry(f, rec, s, e, depth, &mut map_prev, &mut map_seen)?;
                pos = e;
                continue;
            }
            if f.ty.is_message() {
                if !f.repeated && schema.messages[f.target as usize].has_map {
                    if merged.contains(&num) {
                        self.find(Rule::MergedMap, rec);
                    } else {
                        merged.push(num);
                    }
                }
                if depth + 1 > self.max_depth {
                    return bad(Rule::TooDeep, rec);
                }
                if f.delimited {
                    pos = self.message(f.target as usize, pos, end, depth + 1, Some(num))?;
                } else {
                    let (s, e) = self.length(pos, end)?;
                    self.message(f.target as usize, s, e, depth + 1, None)?;
                    pos = e;
                }
                continue;
            }
            let check_default = !f.repeated && f.presence == Presence::Implicit;
            pos = self.scalar(f, rec, pos, end, check_default)?.1;
        }
        if has_required {
            for (i, f) in desc.fields.iter().enumerate() {
                if f.presence == Presence::Required && !required_seen[i] {
                    self.find(Rule::MissingRequired, start);
                }
            }
        }
        Ok(pos)
    }

    /// Checks one non-message value; returns its stored form and the
    /// position after it.
    fn scalar(&mut self, f: &Field, rec: usize, pos: usize, end: usize, check_default: bool) -> R<(Val, usize)> {
        match f.ty {
            Type::String | Type::Bytes => {
                let (s, e) = self.length(pos, end)?;
                let b = &self.buf[s..e];
                if f.ty == Type::String && core::str::from_utf8(b).is_err() {
                    if f.utf8_verify {
                        return bad(Rule::InvalidUtf8, s);
                    }
                    self.find(Rule::UnverifiedUtf8, s);
                }
                if check_default && s == e {
                    self.find(Rule::DefaultValue, rec);
                }
                Ok((Val::Bytes(b.to_vec()), e))
            }
            _ if f.ty.wire_type() == wire::VARINT => {
                let v = self.varint(pos, end)?;
                self.varint_rules(f, pos, v);
                let stored = from_varint(f.ty, v.value);
                if check_default && stored == 0 {
                    self.find(Rule::DefaultValue, rec);
                }
                Ok((Val::Int(stored), pos + v.len))
            }
            _ => {
                let w = if f.ty.wire_type() == wire::I32 { 4 } else { 8 };
                if pos + w > end {
                    return bad(self.short(end), pos);
                }
                let b = &self.buf[pos..pos + w];
                if check_default && b.iter().all(|&x| x == 0) {
                    self.find(Rule::DefaultValue, rec);
                }
                let mut x = 0u64;
                for (i, &byte) in b.iter().enumerate() {
                    x |= (byte as u64) << (8 * i);
                }
                if f.ty == Type::Sfixed32 {
                    x = x as u32 as i32 as i64 as u64;
                }
                Ok((Val::Int(x), pos + w))
            }
        }
    }

    fn varint_rules(&mut self, f: &Field, pos: usize, v: wire::Varint) {
        if v.overflow {
            self.find(Rule::VarintOverflow, pos);
        } else if !v.minimal {
            self.find(Rule::OverlongVarint, pos);
        }
        let x = v.value;
        let in_range = match f.ty {
            Type::Int32 | Type::Enum => x == x as u32 as i32 as i64 as u64,
            Type::Uint32 | Type::Sint32 => x <= u32::MAX as u64,
            Type::Bool => x <= 1,
            _ => true,
        };
        if !in_range {
            self.find(Rule::VarintRange, pos);
        }
        if f.ty == Type::Enum {
            let e = self.schema.enum_of(f);
            if e.closed && !e.contains(x as u32 as i32) {
                self.find(Rule::ClosedEnumUnknown, pos);
            }
        }
    }

    fn packed(&mut self, f: &Field, s: usize, e: usize) -> R<()> {
        if f.ty.wire_type() == wire::VARINT {
            let mut p = s;
            while p < e {
                let v = self.varint(p, e)?;
                self.varint_rules(f, p, v);
                p += v.len;
            }
            Ok(())
        } else {
            let w = if f.ty.wire_type() == wire::I32 { 4 } else { 8 };
            if (e - s) % w != 0 { bad(Rule::PackedPartial, s) } else { Ok(()) }
        }
    }

    fn map_entry(
        &mut self,
        f: &Field,
        rec: usize,
        s: usize,
        e: usize,
        depth: u32,
        prev: &mut Option<(u32, MapKey)>,
        seen: &mut BTreeSet<(u32, MapKey)>,
    ) -> R<()> {
        if depth + 1 > self.max_depth {
            return bad(Rule::TooDeep, rec);
        }
        let schema = self.schema;
        let (kf, vf) = schema.map_kv(f);
        let mut key: Option<Val> = None;
        let (mut saw_key, mut saw_val, mut form, mut extra) = (false, false, true, false);
        let mut p = s;
        while p < e {
            let (num, wt, after) = self.tag_in(p, e, true)?;
            if wt == wire::EGROUP {
                return bad(Rule::UnexpectedEndGroup, p);
            }
            p = after;
            let which = match num {
                1 => Some(kf),
                2 => Some(vf),
                _ => None,
            };
            let expected = which.map(|w| if w.ty.is_message() { wire::LEN } else { w.ty.wire_type() });
            let Some(which) = which.filter(|_| expected == Some(wt)) else {
                extra = true;
                p = self.skip(num, wt, p, e, depth + 1)?;
                continue;
            };
            if num == 1 {
                form &= !saw_key && !saw_val;
                saw_key = true;
            } else {
                form &= saw_key && !saw_val;
                saw_val = true;
            }
            if which.ty.is_message() {
                if depth + 2 > self.max_depth {
                    return bad(Rule::TooDeep, p);
                }
                let (ss, se) = self.length(p, e)?;
                self.message(which.target as usize, ss, se, depth + 2, None)?;
                p = se;
            } else {
                let (v, next) = self.scalar(which, p, p, e, false)?;
                p = next;
                if num == 1 {
                    key = Some(v);
                }
            }
        }
        if !(saw_key && saw_val) {
            form = false;
        }
        if !form {
            self.find(Rule::MapEntry, rec);
        }
        if extra {
            self.find(Rule::MapEntryExtra, rec);
        }
        let key = match key {
            Some(k) => k,
            None if kf.ty == Type::String => Val::Bytes(Vec::new()),
            None => Val::Int(0),
        };
        let k = MapKey::new(kf, &key);
        if !seen.insert((f.number, k.clone())) {
            self.find(Rule::MapDuplicateKey, rec);
        } else if prev.as_ref().is_some_and(|(_, pk)| k < *pk) {
            self.find(Rule::MapKeyOrder, rec);
        }
        *prev = Some((f.number, k));
        Ok(())
    }
}
