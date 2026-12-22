//! Tables: `CREATE TABLE` in, columns with types, keys and checks out; and the same tables as
//! the other database would hold them.

use crate::Dialect;
use crate::ast::{Ex, TypeName};
use crate::lex::{SqlError, Tok, lex};
use crate::parse::P;

/// Types as far as they change what an operator does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    /// An untyped literal, parameter or `NULL`.
    Unknown,
    /// Truth value.
    Bool,
    /// 32-bit integer.
    Int,
    /// 64-bit integer.
    Big,
    /// Exact decimal (`numeric`, `NUMBER`).
    Num,
    /// Floating point.
    Dbl,
    /// Variable-length text.
    Text,
    /// Blank-padded text.
    Char,
    /// `DATE`: a day in PostgreSQL and MySQL, a day with a time in Oracle.
    Date,
    /// `TIMESTAMP`, `DATETIME`.
    Stamp,
    /// `INTERVAL`.
    Ivl,
    /// Something this checker does not model (`bytea`, `json` ..).
    Other,
}

impl Ty {
    /// Whole number, decimal or floating.
    pub fn is_num(self) -> bool {
        matches!(self, Ty::Int | Ty::Big | Ty::Num | Ty::Dbl)
    }
    /// Integer.
    pub fn is_int(self) -> bool {
        matches!(self, Ty::Int | Ty::Big)
    }
    /// Text of either kind.
    pub fn is_text(self) -> bool {
        matches!(self, Ty::Text | Ty::Char)
    }
    /// Date or timestamp.
    pub fn is_time(self) -> bool {
        matches!(self, Ty::Date | Ty::Stamp)
    }
}

/// A column.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// Name in lower case.
    pub name: String,
    /// Type.
    pub ty: Ty,
    /// Characters (`VARCHAR(n)`), or digits of a number; 0 when not given.
    pub len: u32,
    /// Decimals of a number; `None` when the type leaves it open.
    pub scale: Option<u32>,
    /// `NOT NULL` or part of the primary key.
    pub not_null: bool,
    /// Type as declared (`varchar2(20)`), empty when it was guessed.
    pub decl: String,
    /// `DEFAULT` expression.
    pub default: Option<Ex>,
}

/// A table.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Name in lower case.
    pub name: String,
    /// Columns in order.
    pub cols: Vec<Column>,
    /// Primary key first (when there is one), then unique keys: column positions.
    pub keys: Vec<Vec<usize>>,
    /// Whether `keys[0]` is the primary key.
    pub has_pk: bool,
    /// Foreign keys: columns, table, its columns (empty: its primary key).
    pub fks: Vec<(Vec<usize>, String, Vec<String>)>,
    /// `CHECK` conditions.
    pub checks: Vec<Ex>,
    /// Built from the queries, not from a `CREATE TABLE`.
    pub guessed: bool,
}

impl Table {
    /// Position of a column by lower-case name.
    pub fn col(&self, n: &str) -> Option<usize> {
        self.cols.iter().position(|c| c.name == n)
    }
}

/// The tables of one database.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Schema {
    /// Tables in order of appearance.
    pub tables: Vec<Table>,
}

impl Schema {
    /// Position of a table by lower-case name.
    pub fn find(&self, n: &str) -> Option<usize> {
        self.tables.iter().position(|t| t.name == n)
    }
}

fn plain(ty: Ty, len: u32, scale: Option<u32>) -> (Ty, u32, Option<u32>) {
    (ty, len, scale)
}

/// A declared type's meaning.
pub fn type_of(t: &TypeName, d: Dialect) -> (Ty, u32, Option<u32>) {
    let a = |i: usize| t.args.get(i).copied();
    let len = a(0).unwrap_or(0).max(0) as u32;
    let ora = d == Dialect::Oracle;
    match t.name.as_str() {
        "number" | "numeric" | "decimal" | "dec" | "fixed" => {
            let scale = match (a(0), a(1)) {
                (_, Some(s)) => Some(s.max(0) as u32),
                (Some(_), None) => Some(0),
                (None, None) => if d == Dialect::Mysql { Some(0) } else { None },
            };
            plain(Ty::Num, len, scale)
        }
        "smallint" | "int2" | "tinyint" | "mediumint" | "integer" | "int" | "int4" | "serial" | "smallserial" | "serial4" | "year" => {
            if ora { plain(Ty::Num, 38, Some(0)) } else { plain(Ty::Int, 9, Some(0)) }
        }
        "bigint" | "int8" | "bigserial" | "serial8" | "signed" | "unsigned" | "pls_integer" => plain(Ty::Big, 18, Some(0)),
        "float" if ora => plain(Ty::Num, 0, None),
        "float" | "float4" | "float8" | "real" | "double" | "double precision" | "binary_float" | "binary_double" => plain(Ty::Dbl, 0, None),
        "varchar" | "varchar2" | "nvarchar" | "nvarchar2" | "text" | "clob" | "nclob" | "long" | "longtext" | "mediumtext" | "tinytext" | "enum" | "string" => {
            plain(Ty::Text, len, None)
        }
        "char" | "nchar" | "character" | "bpchar" => plain(Ty::Char, len.max(1), None),
        "date" => plain(Ty::Date, 0, None),
        "timestamp" | "timestamptz" | "datetime" => plain(Ty::Stamp, 0, None),
        "boolean" | "bool" => plain(Ty::Bool, 0, None),
        "interval" => plain(Ty::Ivl, 0, None),
        _ => plain(Ty::Other, 0, None),
    }
}

/// Read every `CREATE TABLE`, `ALTER TABLE .. ADD ..KEY` and `CREATE UNIQUE INDEX` of a script.
/// Other statements are passed over.
pub fn read(sql: &str, d: Dialect) -> Result<Schema, SqlError> {
    let mut p = P { t: lex(sql, d)?, i: 0, d, depth: 0, sql };
    let mut s = Schema::default();
    while !matches!(p.peek(), Tok::End) {
        if p.op(";") || p.op("/") {
            continue;
        }
        if p.is_kw("create") {
            let from = p.i;
            p.i += 1;
            while p.kw("global") || p.kw("temporary") || p.kw("temp") || p.kw("unlogged") || p.kw("or") || p.kw("replace") {}
            if p.kw("table") {
                table(&mut p, &mut s)?;
                skip(&mut p);
                continue;
            }
            if p.kws(&["unique", "index"]) {
                p.kw("concurrently");
                if !p.is_kw("on") {
                    p.table_name()?;
                }
                p.need_kw("on")?;
                let t = p.table_name()?.to_lowercase();
                let cols = key_cols(&mut p);
                if let (Some(ti), Ok(cols)) = (s.find(&t), cols) {
                    let k: Option<Vec<usize>> = cols.iter().map(|c| s.tables[ti].col(c)).collect();
                    if let Some(k) = k {
                        s.tables[ti].keys.push(k);
                    }
                }
                skip(&mut p);
                continue;
            }
            p.i = from + 1;
        } else if p.kws(&["alter", "table"]) {
            p.kw("only");
            let t = p.table_name()?.to_lowercase();
            if let Some(ti) = s.find(&t) {
                while p.kw("add") {
                    let paren = p.op("(");
                    if !constraint(&mut p, &mut s.tables[ti])? {
                        break;
                    }
                    if paren {
                        p.op(")");
                    }
                    p.op(",");
                }
            }
        }
        skip(&mut p);
    }
    Ok(s)
}

/// To the end of the statement.
fn skip(p: &mut P) {
    while !matches!(p.peek(), Tok::End | Tok::Op(";")) {
        p.i += 1;
    }
    p.op(";");
}

fn key_cols(p: &mut P) -> Result<Vec<String>, SqlError> {
    let mut v = Vec::new();
    p.need_op("(")?;
    loop {
        v.push(p.name()?.to_lowercase());
        if !p.kw("asc") {
            p.kw("desc");
        }
        if !p.op(",") {
            break;
        }
    }
    p.need_op(")")?;
    Ok(v)
}

/// A table constraint, if one starts here.
fn constraint(p: &mut P, t: &mut Table) -> Result<bool, SqlError> {
    if p.kw("constraint") && !p.is_kw("primary") && !p.is_kw("unique") && !p.is_kw("foreign") && !p.is_kw("check") {
        p.name()?;
    }
    let find = |t: &Table, cols: &[String], at: usize| -> Result<Vec<usize>, SqlError> {
        cols.iter().map(|c| t.col(c).ok_or_else(|| SqlError::new(at, format!("표 {}에 {c} 열이 없음", t.name)))).collect()
    };
    let at = p.at();
    if p.kws(&["primary", "key"]) {
        let k = find(t, &key_cols(p)?, at)?;
        k.iter().for_each(|&i| t.cols[i].not_null = true);
        t.keys.insert(0, k);
        t.has_pk = true;
    } else if p.kw("unique") {
        if !p.kw("key") {
            p.kw("index");
        }
        if !p.is_op("(") {
            p.name()?;
        }
        let k = find(t, &key_cols(p)?, at)?;
        t.keys.push(k);
    } else if p.kws(&["foreign", "key"]) {
        let k = find(t, &key_cols(p)?, at)?;
        p.need_kw("references")?;
        let to = p.table_name()?.to_lowercase();
        let tc = if p.is_op("(") { key_cols(p)? } else { Vec::new() };
        t.fks.push((k, to, tc));
    } else if p.kw("check") {
        p.need_op("(")?;
        let e = p.expr()?;
        p.need_op(")")?;
        t.checks.push(e);
    } else if p.is_kw("key") || p.is_kw("index") || p.is_kw("fulltext") {
        // MySQL's plain indexes.
        while !matches!(p.peek(), Tok::End | Tok::Op("(")) {
            p.i += 1;
        }
        key_cols(p)?;
        return Ok(true);
    } else {
        return Ok(false);
    }
    // ON DELETE CASCADE, ENABLE, DEFERRABLE, USING INDEX ..
    while !matches!(p.peek(), Tok::End | Tok::Op("," | ")" | ";")) {
        if p.op("(") {
            let mut depth = 1;
            while depth > 0 && !matches!(p.peek(), Tok::End) {
                depth += p.is_op("(") as i32 - p.is_op(")") as i32;
                p.i += 1;
            }
        } else {
            p.i += 1;
        }
    }
    Ok(true)
}

fn table(p: &mut P, s: &mut Schema) -> Result<(), SqlError> {
    p.kws(&["if", "not", "exists"]);
    let name = p.table_name()?.to_lowercase();
    let mut t = Table { name, cols: Vec::new(), keys: Vec::new(), has_pk: false, fks: Vec::new(), checks: Vec::new(), guessed: false };
    if p.kw("as") {
        return Err(SqlError::no(p.at(), "CREATE TABLE .. AS SELECT에서는 열 타입을 알 수 없음"));
    }
    p.need_op("(")?;
    loop {
        let starts = ["constraint", "primary", "unique", "foreign", "check", "key", "index", "fulltext"];
        let is_con = starts.iter().any(|w| p.is_kw(w)) && !(p.is_kw("key") || p.is_kw("index")) || p.d == Dialect::Mysql && (p.is_kw("key") || p.is_kw("index"));
        if is_con {
            constraint(p, &mut t)?;
        } else {
            column(p, &mut t)?;
        }
        if !p.op(",") {
            break;
        }
    }
    p.need_op(")")?;
    if let Some(i) = s.find(&t.name) {
        s.tables[i] = t;
    } else {
        s.tables.push(t);
    }
    Ok(())
}

fn column(p: &mut P, t: &mut Table) -> Result<(), SqlError> {
    let name = p.name()?.to_lowercase();
    let from = p.at();
    let tn = p.type_name()?;
    let decl = p.sql[from..p.t[p.i - 1].end].split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let (ty, len, scale) = type_of(&tn, p.d);
    let i = t.cols.len();
    t.cols.push(Column { name, ty, len, scale, not_null: false, decl, default: None });
    loop {
        if p.kws(&["not", "null"]) {
            t.cols[i].not_null = true;
        } else if p.kw("null") || p.kw("enable") {
        } else if p.kw("default") {
            p.kws(&["on", "null"]);
            t.cols[i].default = Some(p.expr()?);
        } else if p.kws(&["primary", "key"]) {
            t.cols[i].not_null = true;
            t.keys.insert(0, vec![i]);
            t.has_pk = true;
        } else if p.kw("unique") {
            t.keys.push(vec![i]);
        } else if p.kw("check") {
            p.need_op("(")?;
            let e = p.expr()?;
            p.need_op(")")?;
            t.checks.push(e);
        } else if p.kw("references") {
            let to = p.table_name()?.to_lowercase();
            let tc = if p.is_op("(") { key_cols(p)? } else { Vec::new() };
            t.fks.push((vec![i], to, tc));
        } else if p.kw("constraint") {
            p.name()?;
        } else if matches!(p.peek(), Tok::End | Tok::Op("," | ")")) {
            return Ok(());
        } else if p.op("(") {
            let mut depth = 1;
            while depth > 0 && !matches!(p.peek(), Tok::End) {
                depth += p.is_op("(") as i32 - p.is_op(")") as i32;
                p.i += 1;
            }
        } else {
            p.i += 1;
        }
    }
}

/// The same tables in another database, typed the way migration tools map them (Ora2Pg's
/// defaults for Oracle to PostgreSQL).
pub fn translate(s: &Schema, from: Dialect, to: Dialect) -> Schema {
    if from == to {
        return s.clone();
    }
    let mut s = s.clone();
    for t in &mut s.tables {
        for c in &mut t.cols {
            match (c.ty, to) {
                (Ty::Num, Dialect::Postgres | Dialect::Mysql) if from == Dialect::Oracle => {
                    if c.scale == Some(0) && c.len > 0 && c.len <= 18 {
                        c.ty = if c.len <= 9 { Ty::Int } else { Ty::Big };
                    }
                }
                (Ty::Date, Dialect::Postgres | Dialect::Mysql) if from == Dialect::Oracle => c.ty = Ty::Stamp,
                (Ty::Int | Ty::Big | Ty::Dbl, Dialect::Oracle) => c.ty = Ty::Num,
                (Ty::Bool, Dialect::Oracle) => (c.ty, c.len, c.scale) = (Ty::Num, 1, Some(0)),
                _ => {}
            }
            c.decl = declare(c, to);
        }
        // Checks and defaults are written in the other dialect; the first schema's are enough.
        t.checks.clear();
    }
    s
}

/// A type name for a column in dialect `d`.
pub fn declare(c: &Column, d: Dialect) -> String {
    use Dialect::*;
    let n = |w: &str, len: u32| if len > 0 { format!("{w}({len})") } else { w.to_string() };
    match (c.ty, d) {
        (Ty::Int, Oracle) | (Ty::Big, Oracle) => n("number", c.len),
        (Ty::Int, _) => "integer".into(),
        (Ty::Big, _) => "bigint".into(),
        (Ty::Num | Ty::Dbl, Oracle) => match (c.len, c.scale) {
            (0, _) => "number".into(),
            (l, Some(0) | None) => format!("number({l})"),
            (l, Some(s)) => format!("number({l},{s})"),
        },
        (Ty::Num, Postgres) => match (c.len, c.scale) {
            (0, _) => "numeric".into(),
            (l, s) => format!("numeric({l},{})", s.unwrap_or(0)),
        },
        (Ty::Num, Mysql) => match (c.len, c.scale) {
            (0, _) => "decimal(38,10)".into(),
            (l, s) => format!("decimal({l},{})", s.unwrap_or(0)),
        },
        (Ty::Dbl, Postgres) => "double precision".into(),
        (Ty::Dbl, Mysql) => "double".into(),
        (Ty::Text, Oracle) => n("varchar2", if c.len == 0 { 4000 } else { c.len }),
        (Ty::Text, Postgres) => if c.len == 0 { "text".into() } else { n("varchar", c.len) },
        (Ty::Text, Mysql) => n("varchar", if c.len == 0 { 255 } else { c.len }),
        (Ty::Char, _) => n("char", c.len.max(1)),
        (Ty::Date, _) => "date".into(),
        (Ty::Stamp, Mysql) => "datetime(6)".into(),
        (Ty::Stamp, _) => "timestamp".into(),
        (Ty::Bool, _) => "boolean".into(),
        (Ty::Ivl, _) => "interval day to second".into(),
        (Ty::Unknown, _) | (Ty::Other, _) => if c.decl.is_empty() { "text".into() } else { c.decl.clone() },
    }
}
