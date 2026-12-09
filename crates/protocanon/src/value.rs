//! Message values: what a parser holds after reading bytes.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::schema::{Field, Schema, Type};

/// One field value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Val {
    /// Every numeric, bool and enum value as 64 bits:
    /// int32, sint32, sfixed32 and enum sign-extended; uint32 and fixed32
    /// zero-extended; sint32/sint64 already ZigZag-decoded; float and double
    /// as their IEEE bit patterns (float in the low 32 bits); bool 0 or 1.
    Int(u64),
    /// string (UTF-8 bytes as read) or bytes.
    Bytes(Vec<u8>),
    /// A sub-message.
    Msg(Box<Msg>),
}

/// A map key, ordered the way canonical encoding orders map entries:
/// signed integers numerically, unsigned integers numerically, false before
/// true, strings by their UTF-8 bytes.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MapKey {
    Signed(i64),
    Unsigned(u64),
    Bytes(Vec<u8>),
}

impl MapKey {
    /// The key of a value of the map's key field.
    pub fn new(key_field: &Field, v: &Val) -> MapKey {
        match v {
            Val::Bytes(b) => MapKey::Bytes(b.clone()),
            Val::Int(x) => match key_field.ty {
                Type::Int32 | Type::Int64 | Type::Sint32 | Type::Sint64 | Type::Sfixed32 | Type::Sfixed64 => {
                    MapKey::Signed(*x as i64)
                }
                _ => MapKey::Unsigned(*x),
            },
            Val::Msg(_) => MapKey::Unsigned(0),
        }
    }

    /// Back to a value of the key field.
    pub fn to_val(&self) -> Val {
        match self {
            MapKey::Signed(x) => Val::Int(*x as u64),
            MapKey::Unsigned(x) => Val::Int(*x),
            MapKey::Bytes(b) => Val::Bytes(b.clone()),
        }
    }
}

/// The contents of one field of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot {
    /// A singular field that is set.
    One(Val),
    /// A repeated field with at least one element.
    Many(Vec<Val>),
    /// A map with at least one entry.
    Map(BTreeMap<MapKey, Val>),
}

/// A message value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Msg {
    /// Set fields by field number.
    pub fields: BTreeMap<u32, Slot>,
    /// Unknown-field records, raw, in the order they were read. Closed-enum
    /// values outside the enum land here too, as varint records.
    pub unknown: Vec<u8>,
}

impl Msg {
    /// Is the message empty (no field set, no unknown fields)?
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.unknown.is_empty()
    }
}

/// The default value of a singular non-message field, as stored in [`Val`].
pub fn is_default(f: &Field, v: &Val) -> bool {
    // Implicit presence only exists for proto3-style fields, whose defaults
    // are always zero / empty (enum: the first value, which must be 0).
    let zero = match v {
        Val::Int(x) => *x == 0,
        Val::Bytes(b) => b.is_empty(),
        Val::Msg(_) => false,
    };
    zero && !f.ty.is_message()
}

/// Recursively checks that every required field is set.
pub fn missing_required(schema: &Schema, msg_idx: usize, m: &Msg) -> bool {
    let desc = &schema.messages[msg_idx];
    for f in &desc.fields {
        let slot = m.fields.get(&f.number);
        if f.presence == crate::schema::Presence::Required && slot.is_none() {
            return true;
        }
        if !f.ty.is_message() {
            continue;
        }
        match slot {
            Some(Slot::One(Val::Msg(sub))) => {
                if missing_required(schema, f.target as usize, sub) {
                    return true;
                }
            }
            Some(Slot::Many(v)) => {
                for x in v {
                    if let Val::Msg(sub) = x {
                        if missing_required(schema, f.target as usize, sub) {
                            return true;
                        }
                    }
                }
            }
            Some(Slot::Map(map)) => {
                let (_, vf) = schema.map_kv(f);
                if vf.ty.is_message() {
                    for x in map.values() {
                        if let Val::Msg(sub) = x {
                            if missing_required(schema, vf.target as usize, sub) {
                                return true;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    false
}

/// Does every string field (recursively) hold valid UTF-8? Parsers accept
/// invalid UTF-8 in strings without validation (proto2, `utf8_validation =
/// NONE`), but such values are outside the canonical value space: languages
/// hold strings as text and disagree on what invalid bytes become.
pub fn strings_valid(schema: &Schema, mi: usize, m: &Msg) -> bool {
    let desc = &schema.messages[mi];
    let ok = |f: &Field, v: &Val| match v {
        Val::Bytes(b) => f.ty != Type::String || core::str::from_utf8(b).is_ok(),
        Val::Msg(sub) => strings_valid(schema, f.target as usize, sub),
        Val::Int(_) => true,
    };
    m.fields.iter().all(|(&num, slot)| {
        let Some(f) = desc.field(num) else { return true };
        match slot {
            Slot::One(v) => ok(f, v),
            Slot::Many(vs) => vs.iter().all(|v| ok(f, v)),
            Slot::Map(map) => {
                let (kf, vf) = schema.map_kv(f);
                map.iter().all(|(k, v)| ok(kf, &k.to_val()) && ok(vf, v))
            }
        }
    })
}
