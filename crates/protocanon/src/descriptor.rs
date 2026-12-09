//! Reads a `FileDescriptorSet` (the output of `protoc --descriptor_set_out`,
//! `buf build -o`) into a [`Schema`].
//!
//! `descriptor.proto` is bootstrapped by hand: only the fields that decide the
//! wire format are read (names, numbers, labels, types, type names, oneofs,
//! `packed`, `map_entry`, `syntax`, `edition` and the edition features
//! `field_presence`, `enum_type`, `repeated_field_encoding`,
//! `utf8_validation`, `message_encoding`). Everything else is skipped.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::schema::{Enum, Field, Message, Presence, Schema, Type};
use crate::wire::{self, read_varint};

/// Why a descriptor set could not be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DescriptorError(pub String);

impl core::fmt::Display for DescriptorError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

fn err<T>(msg: impl Into<String>) -> Result<T, DescriptorError> {
    Err(DescriptorError(msg.into()))
}

enum Val<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

/// Iterates the records of a well-formed message (descriptor bytes are
/// trusted to be protoc output, but are still bounds-checked).
fn records(buf: &[u8], mut each: impl FnMut(u32, Val<'_>) -> Result<(), DescriptorError>) -> Result<(), DescriptorError> {
    let mut pos = 0;
    while pos < buf.len() {
        let tag = read_varint(buf, pos).map_err(|_| DescriptorError("descriptor: bad tag".into()))?;
        pos += tag.len;
        let num = (tag.value >> 3) as u32;
        match (tag.value & 7) as u8 {
            wire::VARINT => {
                let v = read_varint(buf, pos).map_err(|_| DescriptorError("descriptor: bad varint".into()))?;
                pos += v.len;
                each(num, Val::Int(v.value))?;
            }
            wire::I64 => {
                if pos + 8 > buf.len() {
                    return err("descriptor: truncated");
                }
                pos += 8;
            }
            wire::I32 => {
                if pos + 4 > buf.len() {
                    return err("descriptor: truncated");
                }
                pos += 4;
            }
            wire::LEN => {
                let n = read_varint(buf, pos).map_err(|_| DescriptorError("descriptor: bad length".into()))?;
                pos += n.len;
                let end = pos.checked_add(n.value as usize).filter(|&e| e <= buf.len());
                let Some(end) = end else { return err("descriptor: truncated") };
                each(num, Val::Bytes(&buf[pos..end]))?;
                pos = end;
            }
            _ => return err("descriptor: unsupported wire type (groups are not used by descriptor.proto)"),
        }
    }
    Ok(())
}

fn text(b: &[u8]) -> Result<String, DescriptorError> {
    core::str::from_utf8(b).map(|s| s.to_string()).map_err(|_| DescriptorError("descriptor: name is not UTF-8".into()))
}

/// Edition features that change the wire format. 0 = not set here.
#[derive(Clone, Copy, Default, Debug)]
struct Features {
    presence: u8,
    enum_type: u8,
    repeated: u8,
    utf8: u8,
    message_encoding: u8,
}

impl Features {
    fn parse(b: &[u8]) -> Result<Features, DescriptorError> {
        let mut f = Features::default();
        records(b, |n, v| {
            if let Val::Int(x) = v {
                let x = x.min(255) as u8;
                match n {
                    1 => f.presence = x,
                    2 => f.enum_type = x,
                    3 => f.repeated = x,
                    4 => f.utf8 = x,
                    5 => f.message_encoding = x,
                    _ => {}
                }
            }
            Ok(())
        })?;
        Ok(f)
    }

    fn over(self, child: Features) -> Features {
        let pick = |a: u8, b: u8| if b != 0 { b } else { a };
        Features {
            presence: pick(self.presence, child.presence),
            enum_type: pick(self.enum_type, child.enum_type),
            repeated: pick(self.repeated, child.repeated),
            utf8: pick(self.utf8, child.utf8),
            message_encoding: pick(self.message_encoding, child.message_encoding),
        }
    }
}

// FeatureSet enum values.
const EXPLICIT: u8 = 1;
const IMPLICIT: u8 = 2;
const LEGACY_REQUIRED: u8 = 3;
const CLOSED: u8 = 2;
const PACKED: u8 = 1;
const VERIFY: u8 = 2;
const DELIMITED: u8 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Syntax {
    Proto2,
    Proto3,
    Editions,
}

fn options_features(b: &[u8], features_field: u32) -> Result<(Features, Option<bool>, bool), DescriptorError> {
    // (features, FieldOptions.packed, MessageOptions.map_entry)
    let mut feats = Features::default();
    let mut packed = None;
    let mut map_entry = false;
    records(b, |n, v| {
        match (n, v) {
            (n, Val::Bytes(x)) if n == features_field => feats = Features::parse(x)?,
            (2, Val::Int(x)) if features_field == 21 => packed = Some(x != 0),
            (7, Val::Int(x)) if features_field == 12 => map_entry = x != 0,
            _ => {}
        }
        Ok(())
    })?;
    Ok((feats, packed, map_entry))
}

#[derive(Default)]
struct RawField {
    name: String,
    number: u64,
    label: u64,
    ty: u64,
    type_name: String,
    oneof_index: Option<u64>,
    proto3_optional: bool,
    packed: Option<bool>,
    features: Features,
}

struct RawEnum {
    name: String,
    values: Vec<i32>,
    features: Features,
}

#[derive(Default)]
struct RawMsg {
    name: String,
    fields: Vec<RawField>,
    nested: Vec<RawMsg>,
    enums: Vec<RawEnum>,
    oneofs: Vec<(String, Features)>,
    map_entry: bool,
    features: Features,
}

fn parse_field(b: &[u8]) -> Result<RawField, DescriptorError> {
    let mut f = RawField::default();
    records(b, |n, v| {
        match (n, v) {
            (1, Val::Bytes(x)) => f.name = text(x)?,
            (3, Val::Int(x)) => f.number = x,
            (4, Val::Int(x)) => f.label = x,
            (5, Val::Int(x)) => f.ty = x,
            (6, Val::Bytes(x)) => f.type_name = text(x)?,
            (9, Val::Int(x)) => f.oneof_index = Some(x),
            (17, Val::Int(x)) => f.proto3_optional = x != 0,
            (8, Val::Bytes(x)) => {
                let (feats, packed, _) = options_features(x, 21)?;
                f.features = feats;
                f.packed = packed;
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(f)
}

fn parse_enum(b: &[u8]) -> Result<RawEnum, DescriptorError> {
    let mut e = RawEnum { name: String::new(), values: Vec::new(), features: Features::default() };
    records(b, |n, v| {
        match (n, v) {
            (1, Val::Bytes(x)) => e.name = text(x)?,
            (2, Val::Bytes(x)) => {
                let mut num = 0i32;
                records(x, |n, v| {
                    if let (2, Val::Int(x)) = (n, v) {
                        num = x as i32;
                    }
                    Ok(())
                })?;
                e.values.push(num);
            }
            (3, Val::Bytes(x)) => e.features = options_features(x, 7)?.0,
            _ => {}
        }
        Ok(())
    })?;
    Ok(e)
}

fn parse_message(b: &[u8], depth: u32) -> Result<RawMsg, DescriptorError> {
    if depth > 64 {
        return err("descriptor: messages nested too deeply");
    }
    let mut m = RawMsg::default();
    records(b, |n, v| {
        match (n, v) {
            (1, Val::Bytes(x)) => m.name = text(x)?,
            (2, Val::Bytes(x)) => m.fields.push(parse_field(x)?),
            (3, Val::Bytes(x)) => m.nested.push(parse_message(x, depth + 1)?),
            (4, Val::Bytes(x)) => m.enums.push(parse_enum(x)?),
            (7, Val::Bytes(x)) => {
                let (feats, _, map_entry) = options_features(x, 12)?;
                m.features = feats;
                m.map_entry = map_entry;
            }
            (8, Val::Bytes(x)) => {
                let mut name = String::new();
                let mut feats = Features::default();
                records(x, |n, v| {
                    match (n, v) {
                        (1, Val::Bytes(x)) => name = text(x)?,
                        (2, Val::Bytes(x)) => feats = options_features(x, 1)?.0,
                        _ => {}
                    }
                    Ok(())
                })?;
                m.oneofs.push((name, feats));
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(m)
}

struct RawFile {
    package: String,
    syntax: Syntax,
    features: Features,
    messages: Vec<RawMsg>,
    enums: Vec<RawEnum>,
}

fn parse_file(b: &[u8]) -> Result<RawFile, DescriptorError> {
    let mut package = String::new();
    let mut syntax_s = String::new();
    let mut edition = 0u64;
    let mut features = Features::default();
    let mut messages = Vec::new();
    let mut enums = Vec::new();
    records(b, |n, v| {
        match (n, v) {
            (2, Val::Bytes(x)) => package = text(x)?,
            (4, Val::Bytes(x)) => messages.push(parse_message(x, 0)?),
            (5, Val::Bytes(x)) => enums.push(parse_enum(x)?),
            (8, Val::Bytes(x)) => features = options_features(x, 50)?.0,
            (12, Val::Bytes(x)) => syntax_s = text(x)?,
            (14, Val::Int(x)) => edition = x,
            _ => {}
        }
        Ok(())
    })?;
    let syntax = match syntax_s.as_str() {
        "" | "proto2" => Syntax::Proto2,
        "proto3" => Syntax::Proto3,
        "editions" => {
            if !(1000..=1001).contains(&edition) {
                return err(format!("descriptor: edition {edition} is not supported (2023 and 2024 are)"));
            }
            Syntax::Editions
        }
        s => return err(format!("descriptor: unknown syntax '{s}'")),
    };
    let defaults = match syntax {
        // field_presence, enum_type, repeated_field_encoding, utf8_validation, message_encoding
        Syntax::Proto2 => Features { presence: EXPLICIT, enum_type: CLOSED, repeated: 2, utf8: 3, message_encoding: 1 },
        Syntax::Proto3 => Features { presence: IMPLICIT, enum_type: 1, repeated: PACKED, utf8: VERIFY, message_encoding: 1 },
        Syntax::Editions => Features { presence: EXPLICIT, enum_type: 1, repeated: PACKED, utf8: VERIFY, message_encoding: 1 },
    };
    Ok(RawFile { package, syntax, features: defaults.over(features), messages, enums })
}

/// A message waiting for its fields to be resolved.
struct Pending {
    syntax: Syntax,
    features: Features,
    raw: Box<RawMsgFlat>,
}

struct RawMsgFlat {
    name: String,
    fields: Vec<RawField>,
    oneofs: Vec<(String, Features)>,
    map_entry: bool,
}

fn join(scope: &str, name: &str) -> String {
    if scope.is_empty() { name.to_string() } else { format!("{scope}.{name}") }
}

fn flatten(
    m: RawMsg,
    scope: &str,
    syntax: Syntax,
    parent: Features,
    out_msgs: &mut Vec<Pending>,
    out_enums: &mut Vec<Enum>,
) {
    let name = join(scope, &m.name);
    let feats = parent.over(m.features);
    for e in m.enums {
        push_enum(e, &name, feats, out_enums);
    }
    let nested = m.nested;
    out_msgs.push(Pending {
        syntax,
        features: feats,
        raw: Box::new(RawMsgFlat { name: name.clone(), fields: m.fields, oneofs: m.oneofs, map_entry: m.map_entry }),
    });
    for n in nested {
        flatten(n, &name, syntax, feats, out_msgs, out_enums);
    }
}

fn push_enum(e: RawEnum, scope: &str, parent: Features, out: &mut Vec<Enum>) {
    let feats = parent.over(e.features);
    let mut values = e.values;
    values.sort_unstable();
    values.dedup();
    out.push(Enum { name: join(scope, &e.name), closed: feats.enum_type == CLOSED, values });
}

/// Reads a serialized `FileDescriptorSet`. Include imports
/// (`protoc --include_imports`) so every referenced type is present.
pub fn parse_descriptor_set(bytes: &[u8]) -> Result<Schema, DescriptorError> {
    let mut files = Vec::new();
    records(bytes, |n, v| {
        if let (1, Val::Bytes(x)) = (n, v) {
            files.push(parse_file(x)?);
        }
        Ok(())
    })?;
    if files.is_empty() {
        return err("descriptor: no files in the descriptor set");
    }
    let mut pending = Vec::new();
    let mut enums = Vec::new();
    for f in files {
        for e in f.enums {
            push_enum(e, &f.package, f.features, &mut enums);
        }
        for m in f.messages {
            flatten(m, &f.package, f.syntax, f.features, &mut pending, &mut enums);
        }
    }
    let msg_index = |name: &str| pending.iter().position(|p| p.raw.name == name);
    let enum_index = |name: &str| enums.iter().position(|e| e.name == name);
    let mut messages = Vec::with_capacity(pending.len());
    for p in &pending {
        let mut fields = Vec::with_capacity(p.raw.fields.len());
        // Real oneofs (not proto3-optional synthetic ones) get new indexes.
        let mut synthetic = alloc::vec![false; p.raw.oneofs.len()];
        for f in &p.raw.fields {
            if f.proto3_optional {
                if let Some(i) = f.oneof_index {
                    if let Some(s) = synthetic.get_mut(i as usize) {
                        *s = true;
                    }
                }
            }
        }
        let mut remap = alloc::vec![None; p.raw.oneofs.len()];
        let mut oneofs = Vec::new();
        for (i, (name, _)) in p.raw.oneofs.iter().enumerate() {
            if !synthetic[i] {
                remap[i] = Some(oneofs.len() as u32);
                oneofs.push(name.clone());
            }
        }
        for f in &p.raw.fields {
            let Some(ty) = Type::from_number(f.ty) else {
                return err(format!("descriptor: field {}.{} has unknown type {}", p.raw.name, f.name, f.ty));
            };
            if f.number == 0 || f.number > wire::MAX_FIELD as u64 {
                return err(format!("descriptor: field {}.{} has number {}", p.raw.name, f.name, f.number));
            }
            let oneof_feats = f
                .oneof_index
                .and_then(|i| p.raw.oneofs.get(i as usize))
                .map(|o| o.1)
                .unwrap_or_default();
            let feats = p.features.over(oneof_feats).over(f.features);
            let repeated = f.label == 3;
            let tn = f.type_name.strip_prefix('.').unwrap_or(&f.type_name);
            let target = match ty {
                Type::Message | Type::Group => match msg_index(tn) {
                    Some(i) => i as u32,
                    None => return err(format!("descriptor: type '{}' of {}.{} is not in the set (use --include_imports)", f.type_name, p.raw.name, f.name)),
                },
                Type::Enum => match enum_index(tn) {
                    Some(i) => i as u32,
                    None => return err(format!("descriptor: enum '{}' of {}.{} is not in the set (use --include_imports)", f.type_name, p.raw.name, f.name)),
                },
                _ => u32::MAX,
            };
            let map = repeated && ty == Type::Message && pending[target as usize].raw.map_entry;
            let oneof = f.oneof_index.and_then(|i| remap.get(i as usize).copied().flatten());
            let presence = if f.label == 2 || (p.syntax == Syntax::Editions && feats.presence == LEGACY_REQUIRED) {
                Presence::Required
            } else if repeated || ty.is_message() || oneof.is_some() || f.proto3_optional {
                Presence::Explicit
            } else {
                match p.syntax {
                    Syntax::Proto2 => Presence::Explicit,
                    Syntax::Proto3 => Presence::Implicit,
                    Syntax::Editions => {
                        if feats.presence == IMPLICIT { Presence::Implicit } else { Presence::Explicit }
                    }
                }
            };
            let packed = repeated
                && ty.packable()
                && match p.syntax {
                    Syntax::Proto2 => f.packed == Some(true),
                    Syntax::Proto3 => f.packed != Some(false),
                    Syntax::Editions => feats.repeated == PACKED,
                };
            let delimited = ty == Type::Group
                || (ty == Type::Message
                    && !map
                    && !p.raw.map_entry
                    && p.syntax == Syntax::Editions
                    && feats.message_encoding == DELIMITED);
            let utf8_verify = ty == Type::String && feats.utf8 == VERIFY;
            fields.push(Field {
                name: f.name.clone(),
                number: f.number as u32,
                ty,
                repeated,
                presence,
                packed,
                delimited,
                utf8_verify,
                oneof,
                target,
                map,
            });
        }
        fields.sort_by_key(|f| f.number);
        for w in fields.windows(2) {
            if w[0].number == w[1].number {
                return err(format!("descriptor: {} has two fields numbered {}", p.raw.name, w[0].number));
            }
        }
        if p.raw.map_entry
            && !(fields.len() == 2 && fields[0].number == 1 && fields[1].number == 2 && !fields[0].repeated && !fields[1].repeated)
        {
            return err(format!("descriptor: map entry {} must have exactly fields 1 and 2", p.raw.name));
        }
        messages.push(Message { name: p.raw.name.clone(), fields, oneofs, map_entry: p.raw.map_entry, has_map: false });
    }
    // has_map: a fixpoint over message-typed fields.
    loop {
        let mut changed = false;
        for i in 0..messages.len() {
            if messages[i].has_map {
                continue;
            }
            let has = messages[i].fields.iter().any(|f| f.map || (f.ty.is_message() && messages[f.target as usize].has_map));
            if has {
                messages[i].has_map = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Ok(Schema { messages, enums })
}
