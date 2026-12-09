//! The canonical encoder: one byte string per message value.
//!
//! - fields in ascending field-number order, each written once (a repeated
//!   expanded field: one record per element, consecutively);
//! - implicit-presence fields holding their default are not written;
//!   explicit-presence fields are written whenever set;
//! - packed repeated scalars as one packed record; empty repeated fields and
//!   maps are not written;
//! - every varint as short as possible; int32, sint32-decoded and enum values
//!   are sign-extended to 64 bits first (a negative int32 takes 10 bytes);
//!   bool is 0 or 1;
//! - map entries in ascending key order (signed and unsigned integers by
//!   value, false before true, strings by their UTF-8 bytes), each entry
//!   exactly its key record then its value record, both always written;
//! - messages length-prefixed, delimited fields as start-group, body,
//!   end-group;
//! - unknown fields are not written.

use alloc::vec::Vec;

use crate::schema::{Field, Presence, Schema, Type};
use crate::value::{Msg, Slot, Val, is_default};
use crate::wire::{self, put_tag, put_varint, zigzag32, zigzag64};

/// The canonical encoding of `m` as a message of type `msg_idx`.
pub fn encode(schema: &Schema, msg_idx: usize, m: &Msg) -> Vec<u8> {
    let mut out = Vec::new();
    message(schema, msg_idx, m, &mut out);
    out
}

fn message(schema: &Schema, mi: usize, m: &Msg, out: &mut Vec<u8>) {
    let desc = &schema.messages[mi];
    for (&num, slot) in &m.fields {
        let Some(f) = desc.field(num) else { continue };
        match slot {
            Slot::One(v) => {
                if f.presence == Presence::Implicit && is_default(f, v) {
                    continue;
                }
                value(schema, f, v, out);
            }
            Slot::Many(vs) => {
                if vs.is_empty() {
                    continue;
                }
                if f.packed {
                    let mut body = Vec::new();
                    for v in vs {
                        if let Val::Int(x) = v {
                            raw_scalar(f.ty, *x, &mut body);
                        }
                    }
                    put_tag(out, num, wire::LEN);
                    put_varint(out, body.len() as u64);
                    out.extend_from_slice(&body);
                } else {
                    for v in vs {
                        value(schema, f, v, out);
                    }
                }
            }
            Slot::Map(map) => {
                let (kf, vf) = schema.map_kv(f);
                for (k, v) in map {
                    let mut entry = Vec::new();
                    value(schema, kf, &k.to_val(), &mut entry);
                    value(schema, vf, v, &mut entry);
                    put_tag(out, num, wire::LEN);
                    put_varint(out, entry.len() as u64);
                    out.extend_from_slice(&entry);
                }
            }
        }
    }
}

/// The varint or fixed-width bytes of a numeric value, without a tag.
fn raw_scalar(ty: Type, x: u64, out: &mut Vec<u8>) {
    match ty.wire_type() {
        wire::VARINT => put_varint(out, to_varint(ty, x)),
        wire::I32 => out.extend_from_slice(&(x as u32).to_le_bytes()),
        _ => out.extend_from_slice(&x.to_le_bytes()),
    }
}

/// The varint that encodes a stored value of a varint-encoded type.
pub(crate) fn to_varint(ty: Type, x: u64) -> u64 {
    match ty {
        Type::Int32 | Type::Enum => x as u32 as i32 as i64 as u64,
        Type::Uint32 => x as u32 as u64,
        Type::Sint32 => zigzag32(x as u32 as i32) as u64,
        Type::Sint64 => zigzag64(x as i64),
        Type::Bool => (x != 0) as u64,
        _ => x,
    }
}

/// One record (tag and value) of field `f`.
fn value(schema: &Schema, f: &Field, v: &Val, out: &mut Vec<u8>) {
    match v {
        Val::Int(x) => {
            put_tag(out, f.number, f.ty.wire_type());
            raw_scalar(f.ty, *x, out);
        }
        Val::Bytes(b) => {
            put_tag(out, f.number, wire::LEN);
            put_varint(out, b.len() as u64);
            out.extend_from_slice(b);
        }
        Val::Msg(sub) => {
            if f.delimited {
                put_tag(out, f.number, wire::SGROUP);
                message(schema, f.target as usize, sub, out);
                put_tag(out, f.number, wire::EGROUP);
            } else {
                let mut body = Vec::new();
                message(schema, f.target as usize, sub, &mut body);
                put_tag(out, f.number, wire::LEN);
                put_varint(out, body.len() as u64);
                out.extend_from_slice(&body);
            }
        }
    }
}
