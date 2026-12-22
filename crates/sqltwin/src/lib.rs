//! sqltwin: does the rewritten SQL still return the same rows?
#![deny(unsafe_code)]

pub mod alg;
pub mod ast;
pub mod dec;
pub mod fmt;
pub mod fun;
pub mod lex;
pub mod parse;
pub mod plan;
pub mod prove;
pub mod regex;
pub mod schema;
pub mod val;

/// A database whose rules an SQL text is read and run by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dialect {
    /// Oracle Database.
    Oracle,
    /// PostgreSQL.
    Postgres,
    /// MySQL.
    Mysql,
}
