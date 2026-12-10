//! A language-neutral dump of a message value, the format every oracle of
//! the differential (research/protocanon/oracles) prints, so values read by
//! different parsers can be compared as text.
//!
//! ```text
//! message  = {"f":[[number,value],...],"u":"<unknown-field bytes, hex>"}
//!            (fields in ascending number order; "u" only if non-empty)
//! value    = scalar | message | {"r":[elem,...]} | {"m":[[key,val],...]}
//! scalar   = "i:<decimal>"  int32 int64 sint32 sint64 sfixed32 sfixed64
//!                           (signed) uint32 uint64 fixed32 fixed64 (unsigned)
//!          | "b:0" | "b:1"  bool
//!          | "e:<decimal>"  enum number
//!          | "f:<8 hex>"    float bits      "d:<16 hex>"  double bits
//!          | "s:<hex>"      string, its bytes as held (UTF-8)
//!          | "y:<hex>"      bytes
//! ```
//!
//! Map entries are listed in canonical key order.
//!
//! [`dump_declared`] is the form the differential compares: no "u", and
//! every NaN written "f:NaN" / "d:NaN".

use alloc::string::String;
use core::fmt::Write;

use crate::schema::{Field, Schema, Type};
use crate::value::{Msg, Slot, Val};

/// Dumps `m`, a message of type `msg_idx`.
pub fn dump(schema: &Schema, msg_idx: usize, m: &Msg) -> String {
    let mut out = String::new();
    message(schema, msg_idx, m, &mut out, false);
    out
}

/// Dumps the declared fields of `m` only (no unknown fields, at any depth),
/// with NaN payloads collapsed: the normalized form the differential
/// compares across parsers.
pub fn dump_declared(schema: &Schema, msg_idx: usize, m: &Msg) -> String {
    let mut out = String::new();
    message(schema, msg_idx, m, &mut out, true);
    out
}

fn hex(out: &mut String, b: &[u8]) {
    for x in b {
        let _ = write!(out, "{x:02x}");
    }
}

fn message(schema: &Schema, mi: usize, m: &Msg, out: &mut String, norm: bool) {
    let desc = &schema.messages[mi];
    out.push_str("{\"f\":[");
    let mut first = true;
    for (&num, slot) in &m.fields {
        let Some(f) = desc.field(num) else { continue };
        if !first {
            out.push(',');
        }
        first = false;
        let _ = write!(out, "[{num},");
        match slot {
            Slot::One(v) => value(schema, f, v, out, norm),
            Slot::Many(vs) => {
                out.push_str("{\"r\":[");
                for (i, v) in vs.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    value(schema, f, v, out, norm);
                }
                out.push_str("]}");
            }
            Slot::Map(map) => {
                let (kf, vf) = schema.map_kv(f);
                out.push_str("{\"m\":[");
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push('[');
                    value(schema, kf, &k.to_val(), out, norm);
                    out.push(',');
                    value(schema, vf, v, out, norm);
                    out.push(']');
                }
                out.push_str("]}");
            }
        }
        out.push(']');
    }
    out.push(']');
    if !norm && !m.unknown.is_empty() {
        out.push_str(",\"u\":\"");
        hex(out, &m.unknown);
        out.push('"');
    }
    out.push('}');
}

fn value(schema: &Schema, f: &Field, v: &Val, out: &mut String, norm: bool) {
    match v {
        Val::Msg(sub) => message(schema, f.target as usize, sub, out, norm),
        Val::Bytes(b) => {
            out.push_str(if f.ty == Type::String { "\"s:" } else { "\"y:" });
            hex(out, b);
            out.push('"');
        }
        Val::Int(x) => {
            let x = *x;
            let _ = match f.ty {
                Type::Int32 | Type::Int64 | Type::Sint32 | Type::Sint64 | Type::Sfixed32 | Type::Sfixed64 => {
                    write!(out, "\"i:{}\"", x as i64)
                }
                Type::Uint32 | Type::Fixed32 | Type::Uint64 | Type::Fixed64 => write!(out, "\"i:{x}\""),
                Type::Bool => write!(out, "\"b:{}\"", (x != 0) as u8),
                Type::Enum => write!(out, "\"e:{}\"", x as i64),
                Type::Float if norm && f32::from_bits(x as u32).is_nan() => write!(out, "\"f:NaN\""),
                Type::Double if norm && f64::from_bits(x).is_nan() => write!(out, "\"d:NaN\""),
                Type::Float => write!(out, "\"f:{:08x}\"", x as u32),
                Type::Double => write!(out, "\"d:{x:016x}\""),
                _ => write!(out, "\"?\""),
            };
        }
    }
}
