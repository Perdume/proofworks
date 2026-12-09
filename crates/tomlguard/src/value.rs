//! The data model: what a TOML document means once parsed.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// A TOML value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    String(String),
    /// TOML integers are exactly the signed 64-bit range.
    Integer(i64),
    /// IEEE 754 binary64.
    Float(f64),
    Boolean(bool),
    /// Offset date-time, local date-time, local date or local time.
    Datetime(Datetime),
    Array(Array),
    Table(Table),
}

impl Value {
    /// The TOML type name: `string`, `integer`, `float`, `bool`, `datetime`,
    /// `datetime-local`, `date-local`, `time-local`, `array` or `table`
    /// (the names toml-test uses).
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::String(_) => "string",
            Value::Integer(_) => "integer",
            Value::Float(_) => "float",
            Value::Boolean(_) => "bool",
            Value::Datetime(d) => d.kind().name(),
            Value::Array(_) => "array",
            Value::Table(_) => "table",
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        if let Value::String(s) = self { Some(s) } else { None }
    }
    pub fn as_integer(&self) -> Option<i64> {
        if let Value::Integer(i) = self { Some(*i) } else { None }
    }
    pub fn as_float(&self) -> Option<f64> {
        if let Value::Float(f) = self { Some(*f) } else { None }
    }
    pub fn as_bool(&self) -> Option<bool> {
        if let Value::Boolean(b) = self { Some(*b) } else { None }
    }
    pub fn as_datetime(&self) -> Option<&Datetime> {
        if let Value::Datetime(d) = self { Some(d) } else { None }
    }
    pub fn as_array(&self) -> Option<&Array> {
        if let Value::Array(a) = self { Some(a) } else { None }
    }
    pub fn as_table(&self) -> Option<&Table> {
        if let Value::Table(t) = self { Some(t) } else { None }
    }

    /// Structural identity: like `==`, but floats compare by bit pattern, so
    /// `nan` equals `nan` and `-0.0` differs from `0.0`. Table entry order is
    /// significant. This is the equality the crate's own guarantees are stated
    /// in (for example, that a downgraded document means the same thing).
    pub fn same(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
            (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.same(y)),
            (Value::Table(a), Value::Table(b)) => a.same(b),
            (a, b) => a == b,
        }
    }
}

/// How a table came to exist. Private: it drives the spec's rules about which
/// tables may be defined or extended later, and is not part of the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// The document root.
    Root,
    /// Created as a parent by a `[a.b]` or `[[a.b]]` header; may still be
    /// defined by its own header later.
    Implicit,
    /// Defined by a `[table]` header, or an element of an array of tables.
    Header,
    /// Created by a dotted key in the section (or inline table) with this id.
    Dotted(u32),
    /// An inline table: closed for good.
    Inline,
}

/// A table: string keys to values, in the order they were defined.
#[derive(Clone, Debug)]
pub struct Table {
    entries: Vec<(String, Value)>,
    /// Key -> position, built once a table grows past `INDEX_AT` entries.
    index: Option<BTreeMap<String, usize>>,
    pub(crate) origin: Origin,
}

const INDEX_AT: usize = 12;

impl PartialEq for Table {
    /// Order-insensitive map equality (TOML tables are unordered).
    fn eq(&self, other: &Table) -> bool {
        self.len() == other.len() && self.iter().all(|(k, v)| other.get(k) == Some(v))
    }
}

impl Default for Table {
    fn default() -> Table {
        Table::new()
    }
}

impl Table {
    pub fn new() -> Table {
        Table { entries: Vec::new(), index: None, origin: Origin::Root }
    }
    pub(crate) fn with_origin(origin: Origin) -> Table {
        Table { entries: Vec::new(), index: None, origin }
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Entries in definition order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| k.as_str())
    }
    pub(crate) fn position(&self, key: &str) -> Option<usize> {
        match &self.index {
            Some(ix) => ix.get(key).copied(),
            None => self.entries.iter().position(|(k, _)| k == key),
        }
    }
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.position(key).map(|i| &self.entries[i].1)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.position(key).map(move |i| &mut self.entries[i].1)
    }
    pub fn contains_key(&self, key: &str) -> bool {
        self.position(key).is_some()
    }
    /// Follows a path of keys through nested tables (not into arrays).
    pub fn get_path(&self, path: &[&str]) -> Option<&Value> {
        let (last, parents) = path.split_last()?;
        let mut t = self;
        for k in parents {
            t = t.get(k)?.as_table()?;
        }
        t.get(last)
    }
    pub(crate) fn entry_mut(&mut self, i: usize) -> &mut Value {
        &mut self.entries[i].1
    }
    /// Appends a key that is not present yet; returns its position.
    pub(crate) fn push_new(&mut self, key: String, value: Value) -> usize {
        debug_assert!(self.position(&key).is_none());
        let i = self.entries.len();
        if let Some(ix) = &mut self.index {
            ix.insert(key.clone(), i);
        } else if i + 1 > INDEX_AT {
            let mut ix: BTreeMap<String, usize> = BTreeMap::new();
            for (j, (k, _)) in self.entries.iter().enumerate() {
                ix.insert(k.clone(), j);
            }
            ix.insert(key.clone(), i);
            self.index = Some(ix);
        }
        self.entries.push((key, value));
        i
    }
    /// Inserts or replaces a value (for building tables by hand).
    pub fn insert(&mut self, key: &str, value: Value) -> Option<Value> {
        match self.position(key) {
            Some(i) => Some(core::mem::replace(&mut self.entries[i].1, value)),
            None => {
                self.push_new(String::from(key), value);
                None
            }
        }
    }
    /// See [`Value::same`].
    pub fn same(&self, other: &Table) -> bool {
        self.len() == other.len() && self.entries.iter().zip(other.entries.iter()).all(|((ka, va), (kb, vb))| ka == kb && va.same(vb))
    }
}

/// An array. Arrays defined with `[ ... ]` are values and closed; arrays of
/// tables (`[[name]]`) are the ones later headers may extend.
#[derive(Clone, Debug)]
pub struct Array {
    items: Vec<Value>,
    pub(crate) of_tables: bool,
}

impl PartialEq for Array {
    fn eq(&self, other: &Array) -> bool {
        self.items == other.items
    }
}

impl Default for Array {
    fn default() -> Array {
        Array::new()
    }
}

impl Array {
    pub fn new() -> Array {
        Array { items: Vec::new(), of_tables: false }
    }
    pub(crate) fn tables() -> Array {
        Array { items: Vec::new(), of_tables: true }
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn iter(&self) -> core::slice::Iter<'_, Value> {
        self.items.iter()
    }
    pub fn get(&self, i: usize) -> Option<&Value> {
        self.items.get(i)
    }
    pub fn push(&mut self, v: Value) {
        self.items.push(v)
    }
    /// True for an array of tables built by `[[name]]` headers.
    pub fn is_array_of_tables(&self) -> bool {
        self.of_tables
    }
    pub(crate) fn last_mut(&mut self) -> Option<&mut Value> {
        self.items.last_mut()
    }
    pub fn as_slice(&self) -> &[Value] {
        &self.items
    }
}

/// A calendar date (proleptic Gregorian, years 0000-9999).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

/// A wall-clock time. `second` may be 60 (RFC 3339 leap second).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Time {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// Fractional second, truncated (never rounded) to nanoseconds.
    pub nanosecond: u32,
}

/// The offset of an offset date-time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Offset {
    /// Written `Z` (or `z`).
    Z,
    /// Written `+hh:mm` / `-hh:mm`; minutes east of UTC. `-00:00` is kept as
    /// `Minutes(0)` with `negative_zero` set by [`Datetime::offset_written_negative_zero`].
    Minutes(i16),
}

/// The four TOML date/time types share one struct; which fields are present
/// says which type it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Datetime {
    pub date: Option<Date>,
    pub time: Option<Time>,
    pub offset: Option<Offset>,
    /// The literal had `-00:00` ("offset unknown" in RFC 3339). Same instant
    /// as `Z`; kept so tools can tell them apart.
    pub(crate) neg_zero: bool,
}

/// Which of the four TOML date/time types a [`Datetime`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DatetimeKind {
    OffsetDatetime,
    LocalDatetime,
    LocalDate,
    LocalTime,
}

impl DatetimeKind {
    pub fn name(self) -> &'static str {
        match self {
            DatetimeKind::OffsetDatetime => "datetime",
            DatetimeKind::LocalDatetime => "datetime-local",
            DatetimeKind::LocalDate => "date-local",
            DatetimeKind::LocalTime => "time-local",
        }
    }
}

impl Datetime {
    pub fn kind(&self) -> DatetimeKind {
        match (self.date.is_some(), self.time.is_some(), self.offset.is_some()) {
            (true, true, true) => DatetimeKind::OffsetDatetime,
            (true, true, false) => DatetimeKind::LocalDatetime,
            (true, false, _) => DatetimeKind::LocalDate,
            _ => DatetimeKind::LocalTime,
        }
    }
    /// True if the offset was written `-00:00`.
    pub fn offset_written_negative_zero(&self) -> bool {
        self.neg_zero
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}:{:02}", self.hour, self.minute, self.second)?;
        if self.nanosecond != 0 {
            let mut ns = self.nanosecond;
            let mut digits = 9;
            while ns % 10 == 0 {
                ns /= 10;
                digits -= 1;
            }
            write!(f, ".{:0width$}", ns, width = digits)?;
        }
        Ok(())
    }
}

impl fmt::Display for Datetime {
    /// RFC 3339 / TOML form: `T` separator, seconds always written, fraction
    /// without trailing zeros, `Z` for UTC.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(d) = &self.date {
            write!(f, "{d}")?;
            if self.time.is_some() {
                f.write_str("T")?;
            }
        }
        if let Some(t) = &self.time {
            write!(f, "{t}")?;
        }
        match self.offset {
            None => Ok(()),
            Some(Offset::Z) => f.write_str("Z"),
            Some(Offset::Minutes(m)) => {
                let sign = if m < 0 || (m == 0 && self.neg_zero) { '-' } else { '+' };
                let a = m.unsigned_abs();
                write!(f, "{sign}{:02}:{:02}", a / 60, a % 60)
            }
        }
    }
}
