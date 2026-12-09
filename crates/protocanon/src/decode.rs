//! The reference decoder: bytes to a [`Msg`] with the parsing semantics of
//! the protobuf encoding specification (protobuf.dev "Encoding"):
//!
//! - a singular scalar seen more than once: the last value wins;
//! - a singular message seen more than once: the occurrences are merged;
//! - repeated fields: elements are appended; a packable field accepts both
//!   packed and expanded records;
//! - oneof: setting a member clears the others; a message member seen again
//!   while it is the set member is merged;
//! - map entries: a missing key or value is its default; an entry whose key
//!   is already present replaces it; fields of an entry other than its key
//!   and value are dropped;
//! - a declared field with a wire type that does not fit is kept as an
//!   unknown field, so is a closed-enum value the enum does not declare;
//! - implicit-presence fields holding their default are "not set".
//!
//! Where parsers disagree (see `FINDINGS.md`) this decoder follows the
//! C++ implementation; [`crate::check`] reports such inputs as ambiguous.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::rules::{Finding, Rule};
use crate::schema::{Field, Presence, Schema, Type};
use crate::value::{MapKey, Msg, Slot, Val, is_default, missing_required};
use crate::wire::{self, VarintError, read_varint, unzigzag32, unzigzag64};

/// Default nesting limit: the top-level message is depth 0, and a message,
/// group or map entry at depth 100 is rejected. protobuf-es rejects 100
/// nested messages (C++, Java and Python reject 101, Go 10001), so 99 is the
/// deepest nesting every parser of the differential reads.
pub const DEFAULT_MAX_DEPTH: u32 = 99;

/// Decoding limits.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Deepest nesting of messages and groups (map entries count as a level).
    pub max_depth: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_depth: DEFAULT_MAX_DEPTH }
    }
}

type R<T> = Result<T, Finding>;

fn fail<T>(rule: Rule, offset: usize) -> R<T> {
    Err(Finding { rule, offset })
}

/// Decodes `buf` as a message of type `msg_idx`.
pub fn decode(schema: &Schema, msg_idx: usize, buf: &[u8], limits: Limits) -> R<Msg> {
    let d = Dec { schema, buf, max_depth: limits.max_depth };
    let mut m = Msg::default();
    d.message(msg_idx, 0, buf.len(), 0, None, &mut m)?;
    if missing_required(schema, msg_idx, &m) {
        return fail(Rule::MissingRequired, 0);
    }
    Ok(m)
}

struct Dec<'a> {
    schema: &'a Schema,
    buf: &'a [u8],
    max_depth: u32,
}

pub(crate) fn varint_at(buf: &[u8], pos: usize, end: usize) -> R<wire::Varint> {
    match read_varint(&buf[..end], pos) {
        Ok(v) => Ok(v),
        Err(VarintError::Truncated) => fail(short(buf, end), pos),
        Err(VarintError::TooLong) => fail(Rule::VarintTooLong, pos),
    }
}

/// The rule for a value that does not fit before `end`: the input ends
/// there (truncated), or more bytes follow the enclosing payload (overrun).
pub(crate) fn short(buf: &[u8], end: usize) -> Rule {
    if end < buf.len() { Rule::Overrun } else { Rule::Truncated }
}

/// Converts a raw varint to the stored value of a varint-encoded type.
pub(crate) fn from_varint(ty: Type, v: u64) -> u64 {
    match ty {
        Type::Int32 | Type::Enum => v as u32 as i32 as i64 as u64,
        Type::Uint32 => v as u32 as u64,
        Type::Sint32 => unzigzag32(v as u32) as i64 as u64,
        Type::Sint64 => unzigzag64(v) as u64,
        Type::Bool => (v != 0) as u64,
        _ => v,
    }
}

/// Converts fixed-width little-endian bytes to the stored value.
pub(crate) fn from_fixed(ty: Type, b: &[u8]) -> u64 {
    if b.len() == 4 {
        let x = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if ty == Type::Sfixed32 { x as i32 as i64 as u64 } else { x as u64 }
    } else {
        u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
    }
}

fn fixed_width(ty: Type) -> usize {
    match ty.wire_type() {
        wire::I32 => 4,
        _ => 8,
    }
}

impl Dec<'_> {
    /// Reads a tag at `pos`: (field number, wire type, position after it).
    fn tag(&self, pos: usize, end: usize) -> R<(u32, u8, usize)> {
        self.tag_in(pos, end, false)
    }

    /// A tag inside a map entry or a skipped group (`nested`), where field
    /// number 0 and wire types 6/7 get their own rule.
    fn tag_in(&self, pos: usize, end: usize, nested: bool) -> R<(u32, u8, usize)> {
        let t = varint_at(self.buf, pos, end)?;
        if t.value > u32::MAX as u64 {
            return fail(Rule::TagOverflow, pos);
        }
        let num = (t.value >> 3) as u32;
        let wt = (t.value & 7) as u8;
        if num == 0 {
            return fail(if nested { Rule::NestedBadTag } else { Rule::FieldZero }, pos);
        }
        if wt > 5 {
            return fail(if nested { Rule::NestedBadTag } else { Rule::BadWireType }, pos);
        }
        Ok((num, wt, pos + t.len))
    }

    /// Reads a length prefix at `pos`: (payload start, payload end).
    fn length(&self, pos: usize, end: usize) -> R<(usize, usize)> {
        let n = varint_at(self.buf, pos, end)?;
        if n.value > i32::MAX as u64 {
            return fail(Rule::LengthOverflow, pos);
        }
        let start = pos + n.len;
        match start.checked_add(n.value as usize) {
            Some(stop) if stop <= end => Ok((start, stop)),
            _ => fail(short(self.buf, end), pos),
        }
    }

    /// Skips the value of a field with wire type `wt` starting at `pos`.
    /// Returns the position after it.
    fn skip(&self, num: u32, wt: u8, pos: usize, end: usize, depth: u32) -> R<usize> {
        match wt {
            wire::VARINT => Ok(pos + varint_at(self.buf, pos, end)?.len),
            wire::I64 | wire::I32 => {
                let w = if wt == wire::I64 { 8 } else { 4 };
                if pos + w > end { fail(short(self.buf, end), pos) } else { Ok(pos + w) }
            }
            wire::LEN => Ok(self.length(pos, end)?.1),
            wire::SGROUP => {
                if depth + 1 > self.max_depth {
                    return fail(Rule::TooDeep, pos);
                }
                let mut p = pos;
                loop {
                    if p >= end {
                        return fail(Rule::UnterminatedGroup, pos);
                    }
                    let (n, w, after) = self.tag_in(p, end, true)?;
                    if w == wire::EGROUP {
                        if n != num {
                            return fail(Rule::GroupMismatch, p);
                        }
                        return Ok(after);
                    }
                    p = self.skip(n, w, after, end, depth + 1)?;
                }
            }
            _ => fail(Rule::UnexpectedEndGroup, pos),
        }
    }

    /// Reads the records of one message from `pos` to `end` into `m`. For a
    /// group, `group` is its field number and reading stops after the
    /// matching end-group tag. Returns the position after the message.
    fn message(&self, mi: usize, mut pos: usize, end: usize, depth: u32, group: Option<u32>, m: &mut Msg) -> R<usize> {
        let desc = &self.schema.messages[mi];
        while pos < end {
            let rec = pos;
            let (num, wt, after) = self.tag(pos, end)?;
            if wt == wire::EGROUP {
                return match group {
                    Some(g) if g == num => Ok(after),
                    Some(_) => fail(Rule::GroupMismatch, rec),
                    None => fail(Rule::UnexpectedEndGroup, rec),
                };
            }
            pos = after;
            let Some(f) = desc.field(num) else {
                pos = self.skip(num, wt, pos, end, depth)?;
                m.unknown.extend_from_slice(&self.buf[rec..pos]);
                continue;
            };
            if f.repeated && f.ty.packable() && wt == wire::LEN {
                let (s, e) = self.length(pos, end)?;
                self.packed(f, s, e, m)?;
                pos = e;
                continue;
            }
            let expected = if f.ty.is_message() {
                if f.delimited { wire::SGROUP } else { wire::LEN }
            } else {
                f.ty.wire_type()
            };
            if wt != expected {
                pos = self.skip(num, wt, pos, end, depth)?;
                m.unknown.extend_from_slice(&self.buf[rec..pos]);
                continue;
            }
            if f.map {
                let (s, e) = self.length(pos, end)?;
                self.map_entry(f, rec, s, e, depth, m)?;
                pos = e;
                continue;
            }
            if f.ty.is_message() {
                if depth + 1 > self.max_depth {
                    return fail(Rule::TooDeep, rec);
                }
                let target = f.target as usize;
                let (s, e, grp) = if f.delimited { (pos, end, Some(num)) } else {
                    let (s, e) = self.length(pos, end)?;
                    (s, e, None)
                };
                if f.repeated {
                    let mut sub = Msg::default();
                    pos = self.message(target, s, e, depth + 1, grp, &mut sub)?;
                    push(m, num, Val::Msg(Box::new(sub)));
                } else {
                    clear_oneof(self.schema, mi, f, m);
                    let slot = m.fields.entry(num).or_insert_with(|| Slot::One(Val::Msg(Box::default())));
                    let Slot::One(Val::Msg(sub)) = slot else { unreachable!() };
                    pos = self.message(target, s, e, depth + 1, grp, sub)?;
                }
                if grp.is_none() {
                    pos = e;
                }
                continue;
            }
            let (v, next) = self.scalar(f, pos, end)?;
            pos = next;
            self.store(mi, f, v, m);
        }
        if group.is_some() {
            return fail(Rule::UnterminatedGroup, pos);
        }
        Ok(pos)
    }

    /// Reads one non-message value of field `f` at `pos` (wire type already
    /// checked). Returns the stored value and the position after it.
    fn scalar(&self, f: &Field, pos: usize, end: usize) -> R<(Val, usize)> {
        match f.ty {
            Type::String | Type::Bytes => {
                let (s, e) = self.length(pos, end)?;
                let b = &self.buf[s..e];
                if f.ty == Type::String && f.utf8_verify && core::str::from_utf8(b).is_err() {
                    return fail(Rule::InvalidUtf8, s);
                }
                Ok((Val::Bytes(b.to_vec()), e))
            }
            _ => match f.ty.wire_type() {
                wire::VARINT => {
                    let v = varint_at(self.buf, pos, end)?;
                    Ok((Val::Int(from_varint(f.ty, v.value)), pos + v.len))
                }
                _ => {
                    let w = fixed_width(f.ty);
                    if pos + w > end {
                        return fail(short(self.buf, end), pos);
                    }
                    Ok((Val::Int(from_fixed(f.ty, &self.buf[pos..pos + w])), pos + w))
                }
            },
        }
    }

    /// Stores a scalar value read from a record starting at `rec`.
    fn store(&self, mi: usize, f: &Field, v: Val, m: &mut Msg) {
        if f.ty == Type::Enum && !self.enum_ok(f, &v) {
            unknown_enum(f.number, &v, m);
            return;
        }
        if f.repeated {
            push(m, f.number, v);
            return;
        }
        clear_oneof(self.schema, mi, f, m);
        if f.presence == Presence::Implicit && is_default(f, &v) {
            m.fields.remove(&f.number);
        } else {
            m.fields.insert(f.number, Slot::One(v));
        }
    }

    fn enum_ok(&self, f: &Field, v: &Val) -> bool {
        let e = self.schema.enum_of(f);
        match v {
            Val::Int(x) => !e.closed || e.contains(*x as i32),
            _ => true,
        }
    }

    fn packed(&self, f: &Field, s: usize, e: usize, m: &mut Msg) -> R<()> {
        let mut p = s;
        if f.ty.wire_type() == wire::VARINT {
            while p < e {
                let v = varint_at(self.buf, p, e)?;
                let val = Val::Int(from_varint(f.ty, v.value));
                p += v.len;
                if f.ty == Type::Enum && !self.enum_ok(f, &val) {
                    unknown_enum(f.number, &val, m);
                } else {
                    push(m, f.number, val);
                }
            }
        } else {
            let w = fixed_width(f.ty);
            if (e - s) % w != 0 {
                return fail(Rule::PackedPartial, s);
            }
            while p < e {
                push(m, f.number, Val::Int(from_fixed(f.ty, &self.buf[p..p + w])));
                p += w;
            }
        }
        Ok(())
    }

    fn map_entry(&self, f: &Field, rec: usize, s: usize, e: usize, depth: u32, m: &mut Msg) -> R<()> {
        if depth + 1 > self.max_depth {
            return fail(Rule::TooDeep, rec);
        }
        let (kf, vf) = self.schema.map_kv(f);
        let mut key: Option<Val> = None;
        let mut val: Option<Val> = None;
        let mut p = s;
        while p < e {
            let (num, wt, after) = self.tag_in(p, e, true)?;
            if wt == wire::EGROUP {
                return fail(Rule::UnexpectedEndGroup, p);
            }
            p = after;
            let which = match num {
                1 => Some(kf),
                2 => Some(vf),
                _ => None,
            };
            let Some(which) = which else {
                p = self.skip(num, wt, p, e, depth + 1)?;
                continue;
            };
            let expected = if which.ty.is_message() { wire::LEN } else { which.ty.wire_type() };
            if wt != expected {
                p = self.skip(num, wt, p, e, depth + 1)?;
                continue;
            }
            if which.ty.is_message() {
                if depth + 2 > self.max_depth {
                    return fail(Rule::TooDeep, p);
                }
                let (ss, se) = self.length(p, e)?;
                let slot = val.get_or_insert_with(|| Val::Msg(Box::default()));
                let Val::Msg(sub) = slot else { unreachable!() };
                self.message(which.target as usize, ss, se, depth + 2, None, sub)?;
                p = se;
            } else {
                let (v, next) = self.scalar(which, p, e)?;
                p = next;
                if num == 1 { key = Some(v) } else { val = Some(v) }
            }
        }
        let key = key.unwrap_or(Val::Int(0));
        let key = match (&key, kf.ty) {
            (Val::Int(0), Type::String) => Val::Bytes(Vec::new()),
            _ => key,
        };
        let val = val.unwrap_or_else(|| match vf.ty {
            Type::Message | Type::Group => Val::Msg(Box::default()),
            Type::String | Type::Bytes => Val::Bytes(Vec::new()),
            _ => Val::Int(0),
        });
        if vf.ty == Type::Enum && !self.enum_ok(vf, &val) {
            m.unknown.extend_from_slice(&self.buf[rec..e]);
            return Ok(());
        }
        let k = MapKey::new(kf, &key);
        let slot = m.fields.entry(f.number).or_insert_with(|| Slot::Map(BTreeMap::new()));
        let Slot::Map(map) = slot else { unreachable!() };
        map.insert(k, val);
        Ok(())
    }
}

fn push(m: &mut Msg, num: u32, v: Val) {
    match m.fields.entry(num).or_insert_with(|| Slot::Many(Vec::new())) {
        Slot::Many(vs) => vs.push(v),
        _ => unreachable!(),
    }
}

fn unknown_enum(num: u32, v: &Val, m: &mut Msg) {
    if let Val::Int(x) = v {
        wire::put_tag(&mut m.unknown, num, wire::VARINT);
        wire::put_varint(&mut m.unknown, *x);
    }
}

fn clear_oneof(schema: &Schema, mi: usize, f: &Field, m: &mut Msg) {
    let Some(o) = f.oneof else { return };
    for other in &schema.messages[mi].fields {
        if other.oneof == Some(o) && other.number != f.number {
            m.fields.remove(&other.number);
        }
    }
}
