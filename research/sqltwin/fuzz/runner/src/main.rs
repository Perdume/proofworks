//! The engine behind a line protocol: one request a line, one answer a line.
//!
//! ```text
//! X <dialect> <term>...    a nested call  -> <value>
//! ```
//!
//! A term is a value or `<function>/<number of arguments>` followed by its arguments. Fields are separated by tabs. A value is `~` (NULL), `n1.50`, `stext`, `t<microseconds>`,
//! `b0`/`b1`, `i<months>,<days>,<microseconds>` or `e<reason>`; in text, `\\ \t \n \r` are
//! escaped.

use std::io::{BufRead, BufWriter, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};

use sqltwin::Dialect;
use sqltwin::dec::Dec;
use sqltwin::fun::{F, call};
use sqltwin::val::{Fail, Ivl, Val};

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r")
}

fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('t') => o.push('\t'),
                Some('n') => o.push('\n'),
                Some('r') => o.push('\r'),
                Some(c) => o.push(c),
                None => o.push('\\'),
            },
            c => o.push(c),
        }
    }
    o
}

fn show(v: &Val) -> String {
    match v {
        Val::Null => "~".into(),
        Val::Bool(b) => format!("b{}", *b as u8),
        Val::Num(d) => format!("n{}", d.text_pg()),
        Val::Str(s) => format!("s{}", escape(s)),
        Val::Time(t) => format!("t{t}"),
        Val::Ivl(v) => format!("i{},{},{}", v.months, v.days, v.micros),
        Val::Err(f) => format!("e{f:?}"),
    }
}

fn read(t: &str) -> Result<Val, String> {
    let bad = || format!("not a value: {t}");
    let (k, r) = t.split_at_checked(1).ok_or_else(bad)?;
    Ok(match k {
        "~" => Val::Null,
        "b" => Val::Bool(r == "1"),
        "n" => Val::Num(Dec::parse(r).ok_or_else(bad)?),
        "s" => Val::str(&unescape(r)),
        "t" => Val::Time(r.parse().map_err(|_| bad())?),
        "i" => {
            let v: Vec<i64> = r.split(',').map(|x| x.parse()).collect::<Result<_, _>>().map_err(|_| bad())?;
            let [months, days, micros] = v[..] else { return Err(bad()) };
            Val::Ivl(Ivl { months, days, micros })
        }
        "e" => Val::Err(Fail::Unknown),
        _ => return Err(bad()),
    })
}

fn dialect(t: &str) -> Result<Dialect, String> {
    match t {
        "oracle" => Ok(Dialect::Oracle),
        "postgres" => Ok(Dialect::Postgres),
        "mysql" => Ok(Dialect::Mysql),
        _ => Err(format!("not a dialect: {t}")),
    }
}

macro_rules! functions {
    ($($f:ident)*) => { const FUNCTIONS: &[(&str, F)] = &[$((stringify!($f), F::$f)),*]; };
}

functions! {
    Add Sub Mul Div IntDiv Mod Neg Abs Ceil Floor Sign Round RoundEven Trunc Power Sqrt Exp Ln Log
    BitAnd Fit32 Fit64 Scale Decimals Concat ConcatAll ConcatWs Upper Lower Initcap Length LengthB
    Substr Instr Replace Translate Lpad Rpad Ltrim Rtrim Trim Left Right Reverse Repeat SplitPart
    Chr Ascii Like ILike RegexLike RegexSubstr RegexReplace RegexCount RegexInstr Cut Pad Unpad
    Eq Ne Lt Le Gt Ge Same IsNull IsTrue IsFalse Nullif Greatest Least AddDays SubDays SubTime
    AddIvl SubIvl IvlAdd IvlSub IvlNeg IvlMul IvlDiv MakeIvl AddMonths MonthsBetween LastDay
    NextDay TruncTime RoundTime DateTrunc Extract Age MakeDate NumText DblText DateText TimeText
    BoolText IvlText TextNum TextInt TextBool TextTime TextDate TextIvl DayOf CharTime CharNum
    ToTime ToNumFmt
}

/// The next term, computed.
fn term<'a>(d: Dialect, it: &mut impl Iterator<Item = &'a str>) -> Result<Val, String> {
    let t = it.next().ok_or("a term is missing")?;
    if !t.starts_with(|c: char| c.is_ascii_uppercase()) {
        return read(t);
    }
    let (name, n) = t.split_once('/').ok_or("no argument count")?;
    let f = FUNCTIONS.iter().find(|x| x.0 == name).ok_or_else(|| format!("no function {name}"))?.1;
    let n: usize = n.parse().map_err(|_| "not an argument count")?;
    let args = (0..n).map(|_| term(d, it)).collect::<Result<Vec<_>, _>>()?;
    Ok(call(f, d, &args))
}

fn answer(line: &str) -> Result<String, String> {
    let mut it = line.split('\t');
    match it.next() {
        Some("X") => {
            let d = dialect(it.next().unwrap_or_default())?;
            let v = term(d, &mut it)?;
            if it.next().is_some() { Err("terms left over".into()) } else { Ok(show(&v)) }
        }
        _ => Err("not a request".into()),
    }
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let mut out = BufWriter::new(std::io::stdout().lock());
    for line in std::io::stdin().lock().lines() {
        let line = line.expect("UTF-8 on standard input");
        // An empty line asks for what is buffered.
        if line.is_empty() {
            out.flush().expect("standard output");
            continue;
        }
        let a = match catch_unwind(AssertUnwindSafe(|| answer(&line))) {
            Ok(Ok(a)) => a,
            Ok(Err(e)) => format!("!{}", escape(&e)),
            Err(p) => {
                let why = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()));
                format!("!panic: {}", escape(&why.unwrap_or_default()))
            }
        };
        writeln!(out, "{a}").expect("standard output");
    }
    out.flush().expect("standard output");
}
