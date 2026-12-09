//! Database text columns: what an `INSERT` does with a text in a column of
//! declared length `n`.
//!
//! Each database counts `n` in its own unit, rejects some characters outright,
//! and some quietly drop excess trailing spaces instead of failing. The rules
//! below were derived from and are checked against real servers (MySQL 8.4,
//! PostgreSQL 17, SQL Server 2022, Oracle Database 23ai Free, in their default
//! configurations; `research/textmeasure/platforms/db`):
//!
//! | Column | `n` counts | Excess that is dropped | Rejected |
//! |---|---|---|---|
//! | MySQL `VARCHAR(n)` utf8mb4 | code points | trailing space, tab, LF, VT, FF, CR (Note 1265) | longer: 1406 |
//! | MySQL `VARCHAR(n)` utf8mb3 | code points | same | a character outside the BMP within the first `n`: 1366; longer: 1406 |
//! | PostgreSQL `varchar(n)` | code points | trailing U+0020 | U+0000: 22021; longer: 22001 |
//! | SQL Server `nvarchar(n)` | UTF-16 code units | trailing U+0020 | longer: 2628 |
//! | SQL Server `varchar(n)` `_UTF8` collation | UTF-8 bytes | trailing U+0020 | longer: 2628 |
//! | Oracle `VARCHAR2(n BYTE)` (AL32UTF8) | UTF-8 bytes | nothing | longer: ORA-12899 |
//! | Oracle `VARCHAR2(n CHAR)` (AL32UTF8) | code points, and at most 4,000 bytes | nothing | longer: ORA-12899 |
//! | Oracle `NVARCHAR2(n)` (AL16UTF16) | UTF-16 code units | nothing | longer: ORA-12899 |
//!
//! "Dropped" means: when the first `n` units hold whole characters and
//! everything after them is in that set, the column keeps the first `n` units
//! and the statement succeeds. Oracle stores the empty string as `NULL`.
//! MySQL in a non-strict `sql_mode` and an explicit `CAST(... AS varchar(n))`
//! in PostgreSQL truncate instead of failing; those are not modelled.

use alloc::string::String;

/// A database text column type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Column {
    /// MySQL `VARCHAR(n) CHARACTER SET utf8mb4` (strict `sql_mode`, the default).
    MysqlUtf8mb4,
    /// MySQL `VARCHAR(n) CHARACTER SET utf8mb3` (`utf8` before MySQL 8.0.29).
    MysqlUtf8mb3,
    /// PostgreSQL `varchar(n)` in a UTF8 database.
    Postgres,
    /// SQL Server `nvarchar(n)`.
    SqlServerNvarchar,
    /// SQL Server `varchar(n)` with a `_UTF8` collation (2019 and later).
    SqlServerVarcharUtf8,
    /// Oracle `VARCHAR2(n BYTE)` in an AL32UTF8 database.
    OracleByte,
    /// Oracle `VARCHAR2(n CHAR)` in an AL32UTF8 database (`MAX_STRING_SIZE = STANDARD`).
    OracleChar,
    /// Oracle `NVARCHAR2(n)` (AL16UTF16 national character set).
    OracleNvarchar2,
}

/// What a column's `n` counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColumnUnit {
    /// Unicode code points.
    CodePoints,
    /// UTF-16 code units.
    Utf16,
    /// UTF-8 bytes.
    Utf8,
}

impl Column {
    /// Every column type, in the order of the table above.
    pub const ALL: [Column; 8] = [
        Column::MysqlUtf8mb4,
        Column::MysqlUtf8mb3,
        Column::Postgres,
        Column::SqlServerNvarchar,
        Column::SqlServerVarcharUtf8,
        Column::OracleByte,
        Column::OracleChar,
        Column::OracleNvarchar2,
    ];

    /// The name on the command line and in JSON.
    pub fn name(self) -> &'static str {
        match self {
            Column::MysqlUtf8mb4 => "mysql_utf8mb4",
            Column::MysqlUtf8mb3 => "mysql_utf8mb3",
            Column::Postgres => "postgres",
            Column::SqlServerNvarchar => "sqlserver_nvarchar",
            Column::SqlServerVarcharUtf8 => "sqlserver_varchar_utf8",
            Column::OracleByte => "oracle_byte",
            Column::OracleChar => "oracle_char",
            Column::OracleNvarchar2 => "oracle_nvarchar2",
        }
    }

    /// Parses [`Column::name`] (and `mysql`, `mysql_utf8`, `postgresql`,
    /// `nvarchar`, `oracle`).
    pub fn from_name(s: &str) -> Option<Column> {
        Some(match s {
            "mysql_utf8mb4" | "mysql" => Column::MysqlUtf8mb4,
            "mysql_utf8mb3" | "mysql_utf8" => Column::MysqlUtf8mb3,
            "postgres" | "postgresql" | "pg" => Column::Postgres,
            "sqlserver_nvarchar" | "nvarchar" | "mssql_nvarchar" => Column::SqlServerNvarchar,
            "sqlserver_varchar_utf8" | "mssql_varchar_utf8" => Column::SqlServerVarcharUtf8,
            "oracle_byte" | "oracle" => Column::OracleByte,
            "oracle_char" => Column::OracleChar,
            "oracle_nvarchar2" | "nvarchar2" => Column::OracleNvarchar2,
            _ => return None,
        })
    }

    /// The column declaration, e.g. `VARCHAR(20) CHARACTER SET utf8mb4`.
    pub fn declaration(self, n: usize) -> String {
        match self {
            Column::MysqlUtf8mb4 => alloc::format!("MySQL VARCHAR({n}) CHARACTER SET utf8mb4"),
            Column::MysqlUtf8mb3 => alloc::format!("MySQL VARCHAR({n}) CHARACTER SET utf8mb3"),
            Column::Postgres => alloc::format!("PostgreSQL varchar({n})"),
            Column::SqlServerNvarchar => alloc::format!("SQL Server nvarchar({n})"),
            Column::SqlServerVarcharUtf8 => alloc::format!("SQL Server varchar({n}) _UTF8 collation"),
            Column::OracleByte => alloc::format!("Oracle VARCHAR2({n} BYTE)"),
            Column::OracleChar => alloc::format!("Oracle VARCHAR2({n} CHAR)"),
            Column::OracleNvarchar2 => alloc::format!("Oracle NVARCHAR2({n})"),
        }
    }

    /// What `n` counts.
    pub fn unit(self) -> ColumnUnit {
        match self {
            Column::MysqlUtf8mb4 | Column::MysqlUtf8mb3 | Column::Postgres | Column::OracleChar => {
                ColumnUnit::CodePoints
            }
            Column::SqlServerNvarchar | Column::OracleNvarchar2 => ColumnUnit::Utf16,
            Column::SqlServerVarcharUtf8 | Column::OracleByte => ColumnUnit::Utf8,
        }
    }

    /// Characters that are dropped when they are all that is past the limit.
    fn droppable(self, c: char) -> bool {
        match self {
            Column::MysqlUtf8mb4 | Column::MysqlUtf8mb3 => matches!(c, ' ' | '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r'),
            Column::Postgres | Column::SqlServerNvarchar | Column::SqlServerVarcharUtf8 => c == ' ',
            Column::OracleByte | Column::OracleChar | Column::OracleNvarchar2 => false,
        }
    }

    /// A character the column cannot store at all.
    fn unstorable(self, c: char) -> bool {
        match self {
            Column::MysqlUtf8mb3 => (c as u32) > 0xFFFF,
            Column::Postgres => c == '\0',
            _ => false,
        }
    }

    /// The error the database raises for a text that is too long.
    pub fn too_long_error(self) -> &'static str {
        match self {
            Column::MysqlUtf8mb4 | Column::MysqlUtf8mb3 => "ERROR 1406 (22001): Data too long for column",
            Column::Postgres => "ERROR 22001: value too long for type character varying",
            Column::SqlServerNvarchar | Column::SqlServerVarcharUtf8 => {
                "Msg 2628: String or binary data would be truncated"
            }
            Column::OracleByte | Column::OracleChar | Column::OracleNvarchar2 => {
                "ORA-12899: value too large for column"
            }
        }
    }

    fn unstorable_error(self) -> &'static str {
        match self {
            Column::MysqlUtf8mb3 => "ERROR 1366 (HY000): Incorrect string value",
            Column::Postgres => "ERROR 22021: invalid byte sequence for encoding \"UTF8\": 0x00",
            _ => "",
        }
    }
}

/// Length of `c` in a column unit.
pub fn unit_len(c: char, unit: ColumnUnit) -> usize {
    match unit {
        ColumnUnit::CodePoints => 1,
        ColumnUnit::Utf16 => c.len_utf16(),
        ColumnUnit::Utf8 => c.len_utf8(),
    }
}

/// Length of `s` in the column's unit (characters it cannot store included).
pub fn column_length(s: &str, col: Column) -> usize {
    let u = col.unit();
    s.chars().map(|c| unit_len(c, u)).sum()
}

/// Oracle's limit for a `VARCHAR2` value with `MAX_STRING_SIZE = STANDARD`.
pub const ORACLE_MAX_BYTES: usize = 4000;

/// What happens to the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Stored unchanged.
    Stored,
    /// Stored without its excess trailing blanks: the column keeps `s[..kept]`
    /// (MySQL reports a Note, the others nothing).
    Trimmed {
        /// Byte length of the stored prefix.
        kept: usize,
    },
    /// Stored as `NULL` (Oracle and the empty string).
    Null,
    /// The statement fails: longer than `n` in the column's unit.
    TooLong,
    /// The statement fails: the column cannot hold this character.
    Unstorable {
        /// The character.
        ch: char,
        /// Its byte offset in the text.
        byte: usize,
    },
}

/// The result of [`insert`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Insert {
    /// What the database does.
    pub outcome: Outcome,
    /// Length of the text in the column's unit.
    pub length: usize,
    /// The declared length.
    pub n: usize,
}

impl Insert {
    /// The statement succeeds (stored, trimmed or `NULL`).
    pub fn accepted(&self) -> bool {
        matches!(self.outcome, Outcome::Stored | Outcome::Trimmed { .. } | Outcome::Null)
    }

    /// The error message the database gives, if the statement fails.
    pub fn error(&self, col: Column) -> Option<&'static str> {
        match self.outcome {
            Outcome::TooLong => Some(col.too_long_error()),
            Outcome::Unstorable { .. } => Some(col.unstorable_error()),
            _ => None,
        }
    }
}

/// What `INSERT INTO t (c) VALUES (s)` does when `c` is `col` with declared
/// length `n`.
///
/// ```
/// use textmeasure::column::{insert, Column, Outcome};
/// // 3 emoji are 3 characters in MySQL and PostgreSQL, 6 units in SQL Server.
/// let s = "😀😀😀";
/// assert_eq!(insert(s, Column::MysqlUtf8mb4, 3).outcome, Outcome::Stored);
/// assert_eq!(insert(s, Column::SqlServerNvarchar, 3).outcome, Outcome::TooLong);
/// assert_eq!(insert(s, Column::OracleByte, 12).outcome, Outcome::Stored);
/// // Excess trailing spaces are dropped by MySQL, PostgreSQL, SQL Server; not by Oracle.
/// assert_eq!(insert("abc  ", Column::Postgres, 3).outcome, Outcome::Trimmed { kept: 3 });
/// assert_eq!(insert("abc  ", Column::OracleChar, 3).outcome, Outcome::TooLong);
/// ```
pub fn insert(s: &str, col: Column, n: usize) -> Insert {
    let unit = col.unit();
    let length = column_length(s, col);
    let done = |outcome| Insert { outcome, length, n };
    // Characters the column cannot hold. MySQL checks them while copying the
    // first n characters; PostgreSQL rejects NUL anywhere.
    let scan = match col {
        Column::MysqlUtf8mb3 => s.char_indices().take(n).find(|&(_, c)| col.unstorable(c)),
        _ => s.char_indices().find(|&(_, c)| col.unstorable(c)),
    };
    if let Some((byte, ch)) = scan {
        return done(Outcome::Unstorable { ch, byte });
    }
    if s.is_empty() && matches!(col, Column::OracleByte | Column::OracleChar | Column::OracleNvarchar2) {
        return done(Outcome::Null);
    }
    if col == Column::OracleChar && s.len() > ORACLE_MAX_BYTES {
        return done(Outcome::TooLong);
    }
    if length <= n {
        return done(Outcome::Stored);
    }
    // The longest run of whole characters within n units.
    let mut used = 0;
    let mut kept = 0;
    for (i, c) in s.char_indices() {
        let k = unit_len(c, unit);
        if used + k > n {
            break;
        }
        used += k;
        kept = i + c.len_utf8();
    }
    if s[kept..].chars().all(|c| col.droppable(c)) { done(Outcome::Trimmed { kept }) } else { done(Outcome::TooLong) }
}
