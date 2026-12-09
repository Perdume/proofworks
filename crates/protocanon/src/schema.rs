//! The resolved schema: messages, fields with their wire-relevant features
//! already resolved (presence, packing, delimited encoding, UTF-8 checking),
//! and enums with their open/closed semantics.

use alloc::string::String;
use alloc::vec::Vec;

use crate::wire;

/// A field's declared type (`FieldDescriptorProto.Type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Double,
    Float,
    Int64,
    Uint64,
    Int32,
    Fixed64,
    Fixed32,
    Bool,
    String,
    Group,
    Message,
    Bytes,
    Uint32,
    Enum,
    Sfixed32,
    Sfixed64,
    Sint32,
    Sint64,
}

impl Type {
    /// From the `FieldDescriptorProto.Type` number.
    pub fn from_number(n: u64) -> Option<Type> {
        Some(match n {
            1 => Type::Double,
            2 => Type::Float,
            3 => Type::Int64,
            4 => Type::Uint64,
            5 => Type::Int32,
            6 => Type::Fixed64,
            7 => Type::Fixed32,
            8 => Type::Bool,
            9 => Type::String,
            10 => Type::Group,
            11 => Type::Message,
            12 => Type::Bytes,
            13 => Type::Uint32,
            14 => Type::Enum,
            15 => Type::Sfixed32,
            16 => Type::Sfixed64,
            17 => Type::Sint32,
            18 => Type::Sint64,
            _ => return None,
        })
    }

    /// The `.proto` spelling.
    pub fn name(self) -> &'static str {
        match self {
            Type::Double => "double",
            Type::Float => "float",
            Type::Int64 => "int64",
            Type::Uint64 => "uint64",
            Type::Int32 => "int32",
            Type::Fixed64 => "fixed64",
            Type::Fixed32 => "fixed32",
            Type::Bool => "bool",
            Type::String => "string",
            Type::Group => "group",
            Type::Message => "message",
            Type::Bytes => "bytes",
            Type::Uint32 => "uint32",
            Type::Enum => "enum",
            Type::Sfixed32 => "sfixed32",
            Type::Sfixed64 => "sfixed64",
            Type::Sint32 => "sint32",
            Type::Sint64 => "sint64",
        }
    }

    /// Wire type of one unpacked value of this type (group: start-group).
    pub fn wire_type(self) -> u8 {
        match self {
            Type::Int32
            | Type::Int64
            | Type::Uint32
            | Type::Uint64
            | Type::Sint32
            | Type::Sint64
            | Type::Bool
            | Type::Enum => wire::VARINT,
            Type::Fixed64 | Type::Sfixed64 | Type::Double => wire::I64,
            Type::Fixed32 | Type::Sfixed32 | Type::Float => wire::I32,
            Type::String | Type::Bytes | Type::Message => wire::LEN,
            Type::Group => wire::SGROUP,
        }
    }

    /// Scalar numeric types, the only ones a repeated field can pack.
    pub fn packable(self) -> bool {
        !matches!(self, Type::String | Type::Bytes | Type::Message | Type::Group)
    }

    /// Message or group.
    pub fn is_message(self) -> bool {
        matches!(self, Type::Message | Type::Group)
    }
}

/// Field presence after feature resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// proto3 singular scalar without `optional`: the default value is
    /// indistinguishable from "not set" and is never written.
    Implicit,
    /// `optional`, oneof members, message fields: set or not set.
    Explicit,
    /// proto2 `required` (edition `LEGACY_REQUIRED`).
    Required,
}

/// One field, with everything that decides its encoding resolved.
#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    pub number: u32,
    pub ty: Type,
    /// `repeated` (maps included).
    pub repeated: bool,
    /// Presence of a singular field (repeated fields: `Explicit`, unused).
    pub presence: Presence,
    /// A repeated scalar whose canonical encoding is packed.
    pub packed: bool,
    /// A message field written as a group (proto2 `group`, edition
    /// `message_encoding = DELIMITED`). Always true for `Type::Group`.
    pub delimited: bool,
    /// String field whose parsers must reject invalid UTF-8
    /// (`utf8_validation = VERIFY`, the proto3 default).
    pub utf8_verify: bool,
    /// Index of the containing oneof in [`Message::oneofs`].
    pub oneof: Option<u32>,
    /// Message index (message, group, map) or enum index (enum).
    pub target: u32,
    /// A map field: repeated, of a map-entry message type.
    pub map: bool,
}

impl Field {
    /// The wire type of a canonical record of this field.
    pub fn canonical_wire_type(&self) -> u8 {
        if self.packed || self.map {
            wire::LEN
        } else if self.ty.is_message() {
            if self.delimited { wire::SGROUP } else { wire::LEN }
        } else {
            self.ty.wire_type()
        }
    }
}

/// One message type.
#[derive(Clone, Debug)]
pub struct Message {
    /// Fully qualified name without the leading dot (`pkg.Outer.Inner`).
    pub name: String,
    /// Fields in ascending field-number order.
    pub fields: Vec<Field>,
    /// Oneof names (synthetic proto3-optional oneofs are not listed: their
    /// single member has explicit presence and needs no oneof semantics).
    pub oneofs: Vec<String>,
    /// `option map_entry = true`.
    pub map_entry: bool,
    /// The message, or a message type reachable from it through singular
    /// or repeated message fields, has a map field.
    pub has_map: bool,
}

impl Message {
    /// Index into [`Message::fields`] of the field with this number.
    pub fn field_index(&self, number: u32) -> Option<usize> {
        self.fields.binary_search_by_key(&number, |f| f.number).ok()
    }

    /// The field with this number.
    pub fn field(&self, number: u32) -> Option<&Field> {
        self.field_index(number).map(|i| &self.fields[i])
    }
}

/// One enum type.
#[derive(Clone, Debug)]
pub struct Enum {
    pub name: String,
    /// Closed (proto2, edition `enum_type = CLOSED`): values outside
    /// [`Enum::values`] are unknown fields, not field values.
    pub closed: bool,
    /// Declared values, sorted, without duplicates.
    pub values: Vec<i32>,
}

impl Enum {
    /// Is `v` a declared value?
    pub fn contains(&self, v: i32) -> bool {
        self.values.binary_search(&v).is_ok()
    }
}

/// Every message and enum of a descriptor set.
#[derive(Clone, Debug, Default)]
pub struct Schema {
    pub messages: Vec<Message>,
    pub enums: Vec<Enum>,
}

impl Schema {
    /// Index of the message with this fully qualified name (a leading dot is
    /// accepted).
    pub fn message_index(&self, name: &str) -> Option<usize> {
        let name = name.strip_prefix('.').unwrap_or(name);
        self.messages.iter().position(|m| m.name == name)
    }

    /// The key and value fields of a map field's entry message.
    pub fn map_kv(&self, f: &Field) -> (&Field, &Field) {
        let entry = &self.messages[f.target as usize];
        (&entry.fields[0], &entry.fields[1])
    }

    /// The enum of an enum-typed field.
    pub fn enum_of(&self, f: &Field) -> &Enum {
        &self.enums[f.target as usize]
    }
}
