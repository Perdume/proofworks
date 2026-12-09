//! What four databases do with one calendar date: whether they can store it, the
//! integer they keep for it, and the text they print.
//!
//! Dates are proleptic Gregorian with astronomical year numbering (year 0 is 1 BC),
//! given as days since 1970-01-01 like the rest of the crate. The ranges and the
//! integers here are not taken from the manuals: they are what each database's own
//! conversion code does, compiled from its release source and run on every day of
//! its range (`research/fastdate/db`, `RESULTS.md` there). The harness also runs
//! this module against that code on the same inputs, and `product_check.py` compares
//! [`Text`] with what the servers print.
//!
//! | database | type | stored days (inclusive) | integer kept |
//! |---|---|---|---|
//! | PostgreSQL 19.0 | `date` | 4714-11-24 BC ..= 5874897-12-31 | days since 2000-01-01 (`int32`) |
//! | SQLite 3.55.0 | `date('Y-M-D')` | -4713-11-25 ..= 9999-12-31 | `iJD`, Julian day x 86,400,000 at 00:00 (`int64`) |
//! | DuckDB 2.0.1 | `DATE` | 5877642-06-25 (BC) ..= 5881580-07-10 | days since 1970-01-01 (`int32`; +-(2^31-1) are +-infinity) |
//! | MariaDB 13.1.2 | `DATE`, `TO_DAYS` | 0000-01-01 ..= 9999-12-31, but not 0000-02-29 | `TO_DAYS` day number |
//!
//! SQLite's own lower limit is the Julian day 0.0 = -4713-11-24 12:00:00, so the
//! date -4713-11-24 (at midnight) is already out of range. MariaDB counts year 0 as
//! a common year (`isleap(0)` is false): it has no 0000-02-29, and `TO_DAYS` of
//! 0000-01-01 ..= 0000-02-28 is one more than the proleptic count.
use core::fmt;

use crate::civil::{civil_from_days, days_from_civil};

/// A database whose date conversions this module models.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Db {
    Postgres,
    Sqlite,
    DuckDb,
    MariaDb,
}

impl Db {
    pub const ALL: [Db; 4] = [Db::Postgres, Db::Sqlite, Db::DuckDb, Db::MariaDb];

    /// Short lower-case name (`postgres`, `sqlite`, `duckdb`, `mariadb`).
    pub const fn name(self) -> &'static str {
        match self {
            Db::Postgres => "postgres",
            Db::Sqlite => "sqlite",
            Db::DuckDb => "duckdb",
            Db::MariaDb => "mariadb",
        }
    }

    /// Parses a name as accepted by the CLI (`pg`/`postgresql`, `mysql` for MariaDB's lineage too).
    pub fn from_name(s: &str) -> Option<Db> {
        Some(match s {
            "postgres" | "postgresql" | "pg" => Db::Postgres,
            "sqlite" | "sqlite3" => Db::Sqlite,
            "duckdb" | "duck" => Db::DuckDb,
            "mariadb" | "maria" => Db::MariaDb,
            _ => return None,
        })
    }

    /// The inclusive range of days (since 1970-01-01) the database stores.
    /// Inside it, [`Db::store`] fails only for MariaDB's 0000-02-29.
    pub const fn range(self) -> (i64, i64) {
        match self {
            // Julian day 0 ..= DATE_END_JULIAN - 1 (2147483494 - 1)
            Db::Postgres => (-JD_UNIX, 2_147_483_493 - JD_UNIX),
            // Julian day 1 (the first whole day after JD 0.0) ..= 9999-12-31
            Db::Sqlite => (1 - JD_UNIX, 2_932_896),
            Db::DuckDb => (-(i32::MAX as i64) + 1, i32::MAX as i64 - 1),
            Db::MariaDb => (-719_528, 2_932_896),
        }
    }

    /// The integer the database keeps for the date `days`, or `None` if it cannot
    /// store it. PostgreSQL: days since 2000-01-01. SQLite: `iJD` at 00:00 (Julian
    /// day x 86,400,000). DuckDB: days since 1970-01-01. MariaDB: `TO_DAYS`.
    pub const fn store(self, days: i64) -> Option<i64> {
        let (lo, hi) = self.range();
        if days < lo || days > hi {
            return None;
        }
        Some(match self {
            Db::Postgres => days - PG_EPOCH,
            Db::Sqlite => (days + JD_UNIX) * 86_400_000 - 43_200_000,
            Db::DuckDb => days,
            Db::MariaDb => {
                // year 0 has no February 29: Jan 1 ..= Feb 28 count one more
                if days == MARIA_0000_02_29 {
                    return None;
                }
                if days < MARIA_0000_02_29 { days + MARIA_UNIX + 1 } else { days + MARIA_UNIX }
            }
        })
    }

    /// The inverse of [`Db::store`]: days since 1970-01-01 for a stored integer, or
    /// `None` if the database would not produce a date from it (out of range; for
    /// SQLite an `iJD` that is not a midnight; for MariaDB, `FROM_DAYS` returns
    /// `0000-00-00` below 366, so year 0 does not come back).
    pub const fn load(self, value: i64) -> Option<i64> {
        let days = match self {
            Db::Postgres => {
                if value < -(i32::MAX as i64) - 1 || value > i32::MAX as i64 {
                    return None;
                }
                value + PG_EPOCH
            }
            Db::Sqlite => {
                let noon = match value.checked_add(43_200_000) {
                    Some(v) => v,
                    None => return None,
                };
                if noon % 86_400_000 != 0 {
                    return None;
                }
                noon / 86_400_000 - JD_UNIX
            }
            Db::DuckDb => value,
            Db::MariaDb => {
                if value < 366 {
                    return None;
                }
                value - MARIA_UNIX
            }
        };
        match self.store(days) {
            Some(v) if v == value => Some(days),
            _ => None,
        }
    }

    /// How the database prints the date `days` (default settings: PostgreSQL
    /// `DateStyle = ISO`), or `None` if it cannot store it.
    pub const fn text(self, days: i64) -> Option<Text> {
        if self.store(days).is_none() {
            return None;
        }
        let (y, m, d) = civil_from_days(days);
        Some(Text { db: self, year: y, month: m, day: d })
    }
}

/// Julian day number of 1970-01-01.
const JD_UNIX: i64 = 2_440_588;
/// 2000-01-01 in days since 1970-01-01 (PostgreSQL's epoch).
const PG_EPOCH: i64 = 10_957;
/// `TO_DAYS('1970-01-01')`.
const MARIA_UNIX: i64 = 719_528;
/// 0000-02-29 in days since 1970-01-01.
const MARIA_0000_02_29: i64 = -719_469;

/// A date as one database prints it; implements [`fmt::Display`].
///
/// * PostgreSQL: `YYYY-MM-DD`, and for years before 1 AD the year counted back
///   from 1 BC with ` BC` appended (`0044-03-15 BC`).
/// * DuckDB: the same with ` (BC)` (`0044-03-15 (BC)`).
/// * SQLite: astronomical years, four digits after an optional `-` (`-0043-03-15`).
/// * MariaDB: `YYYY-MM-DD` (years 0 ..= 9999).
///
/// Years above 9999 print with all their digits in PostgreSQL and DuckDB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Text {
    db: Db,
    year: i64,
    month: u8,
    day: u8,
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (m, d) = (self.month, self.day);
        match self.db {
            Db::Postgres | Db::DuckDb => {
                let bc = self.year <= 0;
                let y = if bc { 1 - self.year } else { self.year };
                write!(f, "{y:04}-{m:02}-{d:02}")?;
                match (bc, self.db) {
                    (true, Db::Postgres) => f.write_str(" BC"),
                    (true, _) => f.write_str(" (BC)"),
                    _ => Ok(()),
                }
            }
            Db::Sqlite => {
                let sign = if self.year < 0 { "-" } else { "" };
                write!(f, "{sign}{:04}-{m:02}-{d:02}", self.year.unsigned_abs() % 10_000)
            }
            Db::MariaDb => write!(f, "{:04}-{m:02}-{d:02}", self.year),
        }
    }
}

/// Days since 1970-01-01 of a valid proleptic Gregorian date (astronomical year),
/// or `None` if the date is not valid. Convenience for callers of this module.
pub const fn days_of(year: i64, month: u8, day: u8) -> Option<i64> {
    if month < 1 || month > 12 || day < 1 || day > crate::civil::days_in_month(year, month) {
        return None;
    }
    if year < crate::civil::MIN_DATE.year() + 1 || year > crate::civil::MAX_DATE.year() - 1 {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::format;

    fn t(db: Db, y: i64, m: u8, d: u8) -> Option<std::string::String> {
        db.text(days_of(y, m, d).unwrap()).map(|t| format!("{t}"))
    }

    #[test]
    fn range_ends() {
        assert_eq!(t(Db::Postgres, -4713, 11, 24).as_deref(), Some("4714-11-24 BC"));
        assert_eq!(t(Db::Postgres, -4713, 11, 23), None);
        assert_eq!(t(Db::Postgres, 5_874_897, 12, 31).as_deref(), Some("5874897-12-31"));
        assert_eq!(t(Db::Postgres, 5_874_898, 1, 1), None);
        assert_eq!(t(Db::Sqlite, -4713, 11, 24), None);
        assert_eq!(t(Db::Sqlite, -4713, 11, 25).as_deref(), Some("-4713-11-25"));
        assert_eq!(t(Db::Sqlite, 9999, 12, 31).as_deref(), Some("9999-12-31"));
        assert_eq!(t(Db::Sqlite, 10_000, 1, 1), None);
        assert_eq!(t(Db::DuckDb, -5_877_641, 6, 25).as_deref(), Some("5877642-06-25 (BC)"));
        assert_eq!(t(Db::DuckDb, -5_877_641, 6, 24), None);
        assert_eq!(t(Db::DuckDb, 5_881_580, 7, 10).as_deref(), Some("5881580-07-10"));
        assert_eq!(t(Db::DuckDb, 5_881_580, 7, 11), None);
        assert_eq!(t(Db::MariaDb, 0, 1, 1).as_deref(), Some("0000-01-01"));
        assert_eq!(t(Db::MariaDb, 0, 2, 29), None);
        assert_eq!(t(Db::MariaDb, 9999, 12, 31).as_deref(), Some("9999-12-31"));
        assert_eq!(t(Db::MariaDb, 10_000, 1, 1), None);
    }

    #[test]
    fn stored_integers() {
        let d = |y, m, dd| days_of(y, m, dd).unwrap();
        assert_eq!(Db::Postgres.store(d(2000, 1, 1)), Some(0));
        assert_eq!(Db::Postgres.store(d(-4713, 11, 24)), Some(-2_451_545));
        assert_eq!(Db::Sqlite.store(d(2000, 1, 1)), Some(2_451_544 * 86_400_000 + 43_200_000));
        assert_eq!(Db::DuckDb.store(d(5_881_580, 7, 10)), Some(2_147_483_646));
        assert_eq!(Db::MariaDb.store(d(0, 1, 1)), Some(1));
        assert_eq!(Db::MariaDb.store(d(0, 2, 28)), Some(59));
        assert_eq!(Db::MariaDb.store(d(0, 3, 1)), Some(60));
        assert_eq!(Db::MariaDb.store(d(1, 1, 1)), Some(366));
        assert_eq!(Db::MariaDb.store(d(1970, 1, 1)), Some(719_528));
        assert_eq!(Db::MariaDb.load(365), None);
        assert_eq!(Db::MariaDb.load(366), Some(d(1, 1, 1)));
        for db in Db::ALL {
            let (lo, hi) = db.range();
            for days in [lo, lo + 1, 0, hi - 1, hi] {
                if let Some(v) = db.store(days) {
                    let back = db.load(v);
                    assert!(back == Some(days) || (db == Db::MariaDb && v < 366), "{db:?} {days}");
                }
            }
            for v in [i64::MIN, i64::MIN + 1, -1, i64::MAX - 1, i64::MAX] {
                if let Some(days) = db.load(v) {
                    assert_eq!(db.store(days), Some(v), "{db:?} {v}");
                }
            }
        }
    }

    #[test]
    fn bc_years() {
        // 44 BC = astronomical -43
        assert_eq!(t(Db::Postgres, -43, 3, 15).as_deref(), Some("0044-03-15 BC"));
        assert_eq!(t(Db::DuckDb, -43, 3, 15).as_deref(), Some("0044-03-15 (BC)"));
        assert_eq!(t(Db::Sqlite, -43, 3, 15).as_deref(), Some("-0043-03-15"));
        assert_eq!(t(Db::MariaDb, -43, 3, 15), None);
        assert_eq!(t(Db::Postgres, 0, 2, 29).as_deref(), Some("0001-02-29 BC"));
        assert_eq!(t(Db::Sqlite, 0, 2, 29).as_deref(), Some("0000-02-29"));
    }
}
