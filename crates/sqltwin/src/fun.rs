//! Scalar operations on values, each with the meaning it has in the dialect it is called for.
//!
//! The binder has already made every implicit conversion explicit, so a function here sees the
//! argument types it expects; anything else answers [`Fail::Unknown`].

use core::cmp::Ordering;

use crate::Dialect;
use crate::dec::Dec;
use crate::fmt;
use crate::val::{DAY, Fail, Ivl, Val, add_months, civil, date, days, iso, month_len, parse_iso, parts};

/// Operations. Arguments are given in SQL order; optional ones may be missing.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum F {
    // Numbers.
    Add,
    Sub,
    Mul,
    /// Exact quotient (`NUMBER`, `numeric`).
    Div,
    /// PostgreSQL's quotient of two integers.
    IntDiv,
    Mod,
    Neg,
    Abs,
    Ceil,
    Floor,
    Sign,
    Round,
    /// `round(double precision)`: halves go to the even neighbour.
    RoundEven,
    Trunc,
    Power,
    Sqrt,
    Exp,
    Ln,
    /// `log(b, x)`, `log(x)` to base 10.
    Log,
    BitAnd,
    /// Result must fit `integer` / `bigint`.
    Fit32,
    Fit64,
    /// Round to `numeric(p, s)`; too many digits is an error.
    Scale,
    /// Show at least this many decimals.
    Decimals,
    // Text.
    Concat,
    /// `concat()`: skips `NULL`.
    ConcatAll,
    ConcatWs,
    Upper,
    Lower,
    Initcap,
    Length,
    LengthB,
    Substr,
    Instr,
    Replace,
    Translate,
    Lpad,
    Rpad,
    Ltrim,
    Rtrim,
    Trim,
    Left,
    Right,
    Reverse,
    Repeat,
    SplitPart,
    Chr,
    Ascii,
    Like,
    ILike,
    RegexLike,
    RegexSubstr,
    RegexReplace,
    RegexCount,
    RegexInstr,
    /// Cut to n characters; pad to n characters; without the blanks at the end.
    Cut,
    Pad,
    Unpad,
    // Comparing.
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// `IS NOT DISTINCT FROM`, `DECODE`'s equality.
    Same,
    IsNull,
    IsTrue,
    IsFalse,
    Nullif,
    Greatest,
    Least,
    // Dates.
    AddDays,
    /// Difference in days (a number).
    SubDays,
    /// PostgreSQL's `timestamp - timestamp`.
    SubTime,
    AddIvl,
    SubIvl,
    IvlAdd,
    IvlSub,
    IvlNeg,
    IvlMul,
    IvlDiv,
    /// `(number, unit)` to an interval.
    MakeIvl,
    AddMonths,
    MonthsBetween,
    LastDay,
    NextDay,
    TruncTime,
    RoundTime,
    DateTrunc,
    /// `(field, time or interval)`
    Extract,
    Age,
    MakeDate,
    // Conversions.
    NumText,
    /// Digits of the shortest form (`double precision`).
    DblText,
    DateText,
    TimeText,
    BoolText,
    IvlText,
    TextNum,
    TextInt,
    TextBool,
    TextTime,
    TextDate,
    TextIvl,
    DayOf,
    CharTime,
    CharNum,
    ToTime,
    ToNumFmt,
    /// Implicit conversion between text and dates: depends on the session's format.
    Session,
    /// A result this checker does not model.
    Opaque,
}

const UNKNOWN: Val = Val::Err(Fail::Unknown);

/// Most characters a text result may have.
const LONGEST: i64 = 4000;

fn num(d: Option<Dec>) -> Val {
    d.map_or(UNKNOWN, Val::Num)
}

/// Compute `f` in dialect `d`.
pub fn call(f: F, d: Dialect, a: &[Val]) -> Val {
    let ora = d == Dialect::Oracle;
    // Errors come first, then NULLs, except where a function has its own rule for NULL.
    if let Some(e) = a.iter().find(|v| matches!(v, Val::Err(_))) {
        return e.clone();
    }
    let v = match f {
        F::IsNull => return Val::Bool(a[0].is_null()),
        F::IsTrue => return Val::Bool(a[0] == Val::Bool(true)),
        F::IsFalse => return Val::Bool(a[0] == Val::Bool(false)),
        F::Same => return Val::Bool(a[0].same(&a[1])),
        F::Opaque => return UNKNOWN,
        F::Concat if ora => {
            let mut s = String::new();
            for x in a {
                match x {
                    Val::Str(t) => s.push_str(t),
                    Val::Null => {}
                    _ => return UNKNOWN,
                }
            }
            Val::str(&s)
        }
        F::ConcatAll => {
            let mut s = String::new();
            for x in a {
                match x {
                    Val::Str(t) => s.push_str(t),
                    Val::Null => {}
                    _ => return UNKNOWN,
                }
            }
            Val::str(&s)
        }
        F::ConcatWs => {
            let Val::Str(sep) = &a[0] else { return Val::Null };
            let v: Vec<&str> = a[1..].iter().filter_map(|x| x.as_str()).collect();
            Val::str(&v.join(sep))
        }
        F::Greatest | F::Least => {
            let mut best: Option<&Val> = None;
            for x in a {
                if x.is_null() {
                    if d == Dialect::Postgres {
                        continue;
                    }
                    return Val::Null;
                }
                let better = best.is_none_or(|b| x.order(b) == if f == F::Greatest { Ordering::Greater } else { Ordering::Less });
                if better {
                    best = Some(x);
                }
            }
            return best.cloned().unwrap_or(Val::Null);
        }
        F::Nullif => {
            if !a[0].is_null() && !a[1].is_null() && a[0].order(&a[1]) == Ordering::Equal {
                return Val::Null;
            }
            return a[0].clone();
        }
        F::Replace if ora => {
            let Val::Str(s) = &a[0] else { return Val::Null };
            match &a[1] {
                Val::Str(from) => Val::str(&s.replace(&**from, a.get(2).and_then(|t| t.as_str()).unwrap_or(""))),
                _ => return a[0].clone(),
            }
        }
        F::RegexReplace if ora => {
            let (Val::Str(s), Some(Val::Str(p))) = (&a[0], a.get(1)) else { return a[0].clone() };
            let to = a.get(2).and_then(|t| t.as_str()).unwrap_or("");
            crate::regex::replace(s, p, to, a.get(3), a.get(4), a.get(5), true)
        }
        _ => {
            if a.iter().any(|x| x.is_null()) {
                return Val::Null;
            }
            strict(f, d, a)
        }
    };
    settle(f, d, v)
}

/// Oracle has no empty text and prints no trailing zeros: one value, one form.
fn settle(f: F, d: Dialect, v: Val) -> Val {
    if d != Dialect::Oracle {
        return v;
    }
    match v {
        Val::Str(s) if s.is_empty() && f != F::Unpad => Val::Null,
        Val::Num(n) => Val::Num(n.norm()),
        v => v,
    }
}

fn strict(f: F, d: Dialect, a: &[Val]) -> Val {
    let ora = d == Dialect::Oracle;
    let n = |i: usize| a.get(i).and_then(|v| v.as_num());
    let s = |i: usize| a.get(i).and_then(|v| v.as_str());
    let t = |i: usize| if let Some(Val::Time(t)) = a.get(i) { Some(*t) } else { None };
    let iv = |i: usize| if let Some(Val::Ivl(v)) = a.get(i) { Some(*v) } else { None };
    // A whole number, cut towards zero as Oracle does with a fractional position.
    let int = |i: usize| n(i).and_then(|v| v.trunc(0).to_i64());
    let out = || -> Option<Val> {
        Some(match f {
            F::Add => num(n(0)?.add(n(1)?)),
            F::Sub => num(n(0)?.sub(n(1)?)),
            F::Mul => num(n(0)?.mul(n(1)?)),
            F::Div => {
                let (x, y) = (n(0)?, n(1)?);
                if y.c == 0 {
                    return Some(if d == Dialect::Mysql { Val::Null } else { Val::Err(Fail::DivZero) });
                }
                num(if ora { x.div_ora(y) } else { x.div_pg(y) })
            }
            F::IntDiv => {
                let (x, y) = (n(0)?, n(1)?);
                if y.c == 0 {
                    return Some(if d == Dialect::Mysql { Val::Null } else { Val::Err(Fail::DivZero) });
                }
                num(x.idiv(y))
            }
            F::Mod => {
                let (x, y) = (n(0)?, n(1)?);
                if y.c == 0 {
                    return Some(match d {
                        Dialect::Oracle => a[0].clone(),
                        Dialect::Postgres => Val::Err(Fail::DivZero),
                        Dialect::Mysql => Val::Null,
                    });
                }
                num(x.rem(y))
            }
            F::Neg => Val::Num(n(0)?.neg()),
            F::Abs => Val::Num(n(0)?.abs()),
            F::Ceil => Val::Num(n(0)?.ceil()),
            F::Floor => Val::Num(n(0)?.floor()),
            F::Sign => Val::int(n(0)?.c.signum() as i64),
            F::Round => num(n(0)?.round(if a.len() > 1 { int(1)?.clamp(-60, 60) as i32 } else { 0 })),
            F::RoundEven => {
                let x = n(0)?;
                let r = x.round(0)?;
                let half = x.sub(x.floor())? == Dec { c: 5, s: 1 } || x.sub(x.floor())?.norm() == Dec { c: 5, s: 1 };
                Val::Num(if half && r.c % 2 != 0 { if x.c < 0 { r.add(Dec::ONE)? } else { r.sub(Dec::ONE)? } } else { r })
            }
            F::Trunc => Val::Num(n(0)?.trunc(if a.len() > 1 { int(1)?.clamp(-60, 60) as i32 } else { 0 })),
            F::Power => power(n(0)?, n(1)?),
            F::Sqrt => {
                let x = n(0)?;
                if x.c < 0 { Val::Err(Fail::Bad) } else { num(Dec::from_f64(x.to_f64().sqrt())) }
            }
            F::Exp => num(Dec::from_f64(n(0)?.to_f64().exp())),
            F::Ln => {
                let x = n(0)?;
                if x.c <= 0 { Val::Err(Fail::Bad) } else { num(Dec::from_f64(x.to_f64().ln())) }
            }
            F::Log => {
                let (b, x) = if a.len() > 1 { (n(0)?, n(1)?) } else { (Dec::int(10), n(0)?) };
                if b.c <= 0 || x.c <= 0 || b == Dec::ONE {
                    return Some(Val::Err(Fail::Bad));
                }
                num(Dec::from_f64(x.to_f64().ln() / b.to_f64().ln()))
            }
            F::BitAnd => Val::int(n(0)?.to_i64()? & n(1)?.to_i64()?),
            F::Fit32 | F::Fit64 => {
                let x = n(0)?;
                let max = if f == F::Fit32 { i32::MAX as i128 } else { i64::MAX as i128 };
                let c = x.round(0)?.c;
                if c > max || c < -max - 1 { Val::Err(Fail::Range) } else { Val::Num(x) }
            }
            F::Scale => {
                let (x, p, sc) = (n(0)?, int(1)?, int(2)?);
                let r = x.round(sc as i32)?;
                if p > 0 && p - sc < 38 && r.c.abs() >= crate::dec::pow10((p.max(0) as u32 + r.s).saturating_sub(sc as u32).min(38)) {
                    Val::Err(Fail::Range)
                } else {
                    Val::Num(r)
                }
            }
            F::Decimals => {
                let x = n(0)?;
                let k = int(1)? as u32;
                if x.s >= k { Val::Num(x) } else { num(x.round(k as i32)) }
            }

            F::Concat => {
                let mut o = String::new();
                for i in 0..a.len() {
                    o.push_str(s(i)?);
                }
                Val::str(&o)
            }
            F::Upper => Val::str(&s(0)?.to_uppercase()),
            F::Lower => Val::str(&s(0)?.to_lowercase()),
            F::Initcap => {
                let mut o = String::new();
                let mut inside = false;
                for c in s(0)?.chars() {
                    // Oracle starts a new word after a letter that has no case.
                    let word = if ora { c.is_ascii_alphanumeric() } else { c.is_alphanumeric() };
                    if word && !inside {
                        o.extend(c.to_uppercase());
                    } else {
                        o.extend(c.to_lowercase());
                    }
                    inside = word;
                }
                Val::str(&o)
            }
            F::Length => Val::int(s(0)?.chars().count() as i64),
            F::LengthB => Val::int(s(0)?.len() as i64),
            F::Substr => {
                let c: Vec<char> = s(0)?.chars().collect();
                let len = c.len() as i64;
                let p = int(1)?;
                let (from, to) = if d == Dialect::Postgres {
                    let to = match a.get(2) {
                        Some(_) => {
                            let k = int(2)?;
                            if k < 0 {
                                return Some(Val::Err(Fail::Bad));
                            }
                            p.saturating_add(k)
                        }
                        None => i64::MAX,
                    };
                    (p.max(1) - 1, to.min(len + 1) - 1)
                } else {
                    let p = if p == 0 && ora { 1 } else { p };
                    let from = if p < 0 { len + p } else { p - 1 };
                    if from < 0 {
                        return Some(Val::str(""));
                    }
                    (from, if a.len() > 2 { from.saturating_add(int(2)?).min(len) } else { len })
                };
                if from >= to { Val::str("") } else { Val::str(&c[from as usize..to as usize].iter().collect::<String>()) }
            }
            F::Instr => {
                let (h, nd): (Vec<char>, Vec<char>) = (s(0)?.chars().collect(), s(1)?.chars().collect());
                let pos = if a.len() > 2 { int(2)? } else { 1 };
                let mut occ = if a.len() > 3 { int(3)? } else { 1 };
                if occ < 1 {
                    return Some(Val::Err(Fail::Bad));
                }
                if nd.is_empty() {
                    return Some(Val::int(1));
                }
                let last = h.len() as i64 - nd.len() as i64;
                let at = |i: i64| i >= 0 && i <= last && h[i as usize..i as usize + nd.len()] == nd[..];
                let mut hit = 0;
                if pos > 0 {
                    for i in pos - 1..=last {
                        if at(i) {
                            occ -= 1;
                            if occ == 0 {
                                hit = i + 1;
                                break;
                            }
                        }
                    }
                } else if pos < 0 {
                    let mut i = h.len() as i64 + pos;
                    while i >= 0 {
                        if at(i) {
                            occ -= 1;
                            if occ == 0 {
                                hit = i + 1;
                                break;
                            }
                        }
                        i -= 1;
                    }
                }
                Val::int(hit)
            }
            F::Replace => {
                let from = s(1)?;
                if from.is_empty() { a[0].clone() } else { Val::str(&s(0)?.replace(from, s(2)?)) }
            }
            F::Translate => {
                let (from, to): (Vec<char>, Vec<char>) = (s(1)?.chars().collect(), s(2)?.chars().collect());
                let o: String = s(0)?
                    .chars()
                    .filter_map(|c| match from.iter().position(|x| *x == c) {
                        Some(i) => to.get(i).copied(),
                        None => Some(c),
                    })
                    .collect();
                Val::str(&o)
            }
            F::Lpad | F::Rpad => pad(s(0)?, int(1)?, if a.len() > 2 { s(2)? } else { " " }, f == F::Lpad, d),
            F::Ltrim | F::Rtrim | F::Trim => {
                let set: Vec<char> = if a.len() > 1 { s(1)?.chars().collect() } else { vec![' '] };
                if ora && f == F::Trim && set.len() > 1 {
                    return Some(Val::Err(Fail::Bad));
                }
                let x = s(0)?;
                Val::str(match f {
                    F::Ltrim => x.trim_start_matches(&set[..]),
                    F::Rtrim => x.trim_end_matches(&set[..]),
                    _ => x.trim_matches(&set[..]),
                })
            }
            F::Left | F::Right => {
                let c: Vec<char> = s(0)?.chars().collect();
                let (len, k) = (c.len() as i64, int(1)?);
                let k = if k < 0 { (len + k).max(0) } else { k.min(len) } as usize;
                Val::str(&if f == F::Left { &c[..k] } else { &c[c.len() - k..] }.iter().collect::<String>())
            }
            F::Reverse => Val::str(&s(0)?.chars().rev().collect::<String>()),
            F::Repeat => {
                let k = int(1)?.max(0);
                if k * s(0)?.len() as i64 > LONGEST { return None } else { Val::str(&s(0)?.repeat(k as usize)) }
            }
            F::SplitPart => {
                let (x, sep, k) = (s(0)?, s(1)?, int(2)?);
                if k == 0 {
                    return Some(Val::Err(Fail::Bad));
                }
                let v: Vec<&str> = if sep.is_empty() { vec![x] } else { x.split(sep).collect() };
                let i = if k > 0 { k - 1 } else { v.len() as i64 + k };
                Val::str(if i >= 0 { v.get(i as usize).copied().unwrap_or("") } else { "" })
            }
            F::Chr => {
                let c = int(0)?;
                if (1..128).contains(&c) { Val::str(&(c as u8 as char).to_string()) } else { return None }
            }
            F::Ascii => match s(0)?.chars().next() {
                Some(c) if c.is_ascii() => Val::int(c as i64),
                None => Val::int(0),
                _ => return None,
            },
            F::Like | F::ILike => {
                // PostgreSQL and MySQL take a backslash as the escape when none is given.
                let esc = if a.len() > 2 { s(2)? } else if ora { "" } else { "\\" };
                let (x, p) = (s(0)?, s(1)?);
                if esc.chars().count() > 1 {
                    return Some(Val::Err(Fail::Bad));
                }
                if f == F::ILike || d == Dialect::Mysql { like(&x.to_lowercase(), &p.to_lowercase(), esc.chars().next(), ora) } else { like(x, p, esc.chars().next(), ora) }
            }
            F::RegexLike => crate::regex::like(s(0)?, s(1)?, a.get(2)),
            F::RegexSubstr => crate::regex::substr(s(0)?, s(1)?, a.get(2), a.get(3), a.get(4), a.get(5), ora),
            F::RegexReplace => crate::regex::replace(s(0)?, s(1)?, s(2)?, None, None, a.get(3), false),
            F::RegexCount => crate::regex::count(s(0)?, s(1)?, a.get(2), a.get(3)),
            F::RegexInstr => crate::regex::instr(s(0)?, s(1)?, a.get(2), a.get(3)),
            F::Cut => {
                let k = int(1)? as usize;
                let x = s(0)?;
                if x.chars().count() <= k { a[0].clone() } else { Val::str(&x.chars().take(k).collect::<String>()) }
            }
            F::Pad => {
                let k = int(1)? as usize;
                let x: String = s(0)?.chars().take(k).collect();
                let l = x.chars().count();
                Val::str(&(x + &" ".repeat(k - l)))
            }
            F::Unpad => Val::str(s(0)?.trim_end_matches(' ')),

            F::Eq | F::Ne | F::Lt | F::Le | F::Gt | F::Ge => {
                if core::mem::discriminant(&a[0]) != core::mem::discriminant(&a[1]) {
                    return None;
                }
                let o = a[0].order(&a[1]);
                Val::Bool(match f {
                    F::Eq => o.is_eq(),
                    F::Ne => o.is_ne(),
                    F::Lt => o.is_lt(),
                    F::Le => o.is_le(),
                    F::Gt => o.is_gt(),
                    _ => o.is_ge(),
                })
            }

            F::AddDays => {
                let us = n(1)?.mul(Dec::int(86_400))?.round(0)?.to_i64()?.checked_mul(1_000_000)?;
                time(t(0)?.checked_add(us)?)
            }
            F::SubDays => {
                let us = t(0)?.checked_sub(t(1)?)?;
                num(if ora { Dec::int(us).div_ora(Dec::int(DAY)) } else { Some(Dec::int(us / DAY)) })
            }
            F::SubTime => {
                let us = t(0)?.checked_sub(t(1)?)?;
                Val::Ivl(Ivl { months: 0, days: us / DAY, micros: us % DAY })
            }
            F::AddIvl | F::SubIvl => {
                let v = iv(1)?;
                let v = if f == F::AddIvl { v } else { Ivl { months: -v.months, days: -v.days, micros: -v.micros } };
                let x = t(0)?;
                if ora && v.months != 0 {
                    // Oracle does not move to the month's last day.
                    let (y, m, day, ..) = parts(x);
                    let k = y * 12 + m - 1 + v.months;
                    if day > month_len(k.div_euclid(12), k.rem_euclid(12) + 1) {
                        return Some(Val::Err(Fail::BadDate));
                    }
                }
                time(add_months(x, v.months) + v.days * DAY + v.micros)
            }
            F::IvlAdd | F::IvlSub => {
                let (x, y) = (iv(0)?, iv(1)?);
                let g = if f == F::IvlAdd { 1 } else { -1 };
                Val::Ivl(Ivl { months: x.months + g * y.months, days: x.days + g * y.days, micros: x.micros + g * y.micros })
            }
            F::IvlNeg => {
                let x = iv(0)?;
                Val::Ivl(Ivl { months: -x.months, days: -x.days, micros: -x.micros })
            }
            F::IvlMul => ivl_mul(iv(0)?, n(1)?.to_f64())?,
            F::IvlDiv => {
                if n(1)?.c == 0 {
                    return Some(Val::Err(Fail::DivZero));
                }
                ivl_mul(iv(0)?, 1.0 / n(1)?.to_f64())?
            }
            F::MakeIvl => {
                let (x, u) = (n(0)?, s(1)?);
                let whole = || x.to_i64();
                Val::Ivl(match u {
                    "year" => Ivl { months: whole()?.checked_mul(12)?, ..Ivl::default() },
                    "quarter" => Ivl { months: whole()?.checked_mul(3)?, ..Ivl::default() },
                    "month" => Ivl { months: whole()?, ..Ivl::default() },
                    "week" => Ivl { days: whole()?.checked_mul(7)?, ..Ivl::default() },
                    // Oracle's day interval keeps days and time together.
                    "day" if x.is_int() => Ivl { days: whole()?, ..Ivl::default() },
                    _ => {
                        let unit = match u {
                            "day" => DAY,
                            "hour" => 3_600_000_000,
                            "minute" => 60_000_000,
                            "second" => 1_000_000,
                            _ => return None,
                        };
                        let us = x.mul(Dec::int(unit))?.round(0)?.to_i64()?;
                        if ora || u == "day" { Ivl { months: 0, days: us / DAY, micros: us % DAY } } else { Ivl { micros: us, ..Ivl::default() } }
                    }
                })
            }
            F::AddMonths => {
                let (x, k) = (t(0)?, int(1)?);
                let r = add_months(x, k);
                let (y, m, day, ..) = parts(x);
                time(if day == month_len(y, m) { fmt::last_day(r) } else { r })
            }
            F::MonthsBetween => {
                let ((y1, m1, d1, ..), (y2, m2, d2, ..)) = (parts(t(0)?), parts(t(1)?));
                let m = Dec::int((y1 - y2) * 12 + m1 - m2);
                if d1 == d2 || d1 == month_len(y1, m1) && d2 == month_len(y2, m2) {
                    return Some(Val::Num(m));
                }
                let sec = (d1 - d2) * 86_400 + (t(0)?.rem_euclid(DAY) - t(1)?.rem_euclid(DAY)) / 1_000_000;
                num(m.add(Dec::int(sec).div(Dec::int(31 * 86_400), 34)?))
            }
            F::LastDay => time(fmt::last_day(t(0)?)),
            F::NextDay => {
                // Day names follow the session's language; numbers do not.
                let k = int(1)?;
                if !(1..=7).contains(&k) {
                    return Some(Val::Err(Fail::Bad));
                }
                let x = t(0)?;
                let w = fmt::dow(x.div_euclid(DAY)) + 1;
                time(x + ((k - w + 6).rem_euclid(7) + 1) * DAY)
            }
            F::TruncTime => fmt::trunc_time(t(0)?, if a.len() > 1 { s(1)? } else { "DD" }, true).map_or(UNKNOWN, time),
            F::RoundTime => round_time(t(0)?, if a.len() > 1 { s(1)? } else { "DD" })?,
            F::DateTrunc => fmt::trunc_time(t(1)?, s(0)?, false).map_or(UNKNOWN, time),
            F::Extract => return Some(extract(s(0)?, &a[1], d)),
            F::Age => age(t(0)?, t(1)?),
            F::MakeDate => date(int(0)?, int(1)?, int(2)?).map_or(Val::Err(Fail::BadDate), Val::Time),

            F::NumText => {
                let x = n(0)?;
                if ora && x.norm().s >= 36 {
                    return None;
                }
                Val::str(&if ora { x.text_ora() } else { x.text_pg() })
            }
            F::DblText => Val::str(&n(0)?.norm().text_pg()),
            F::DateText => Val::str(&iso(t(0)?, true)),
            F::TimeText => Val::str(&iso(t(0)?, false)),
            F::BoolText => Val::str(if a[0] == Val::Bool(true) { "true" } else { "false" }),
            F::IvlText => Val::str(&ivl_text(iv(0)?)),
            F::TextNum => fmt::text_to_num(s(0)?).map_or(Val::Err(Fail::BadNumber), Val::Num),
            F::TextInt => match fmt::text_to_num(s(0)?) {
                Some(x) if !s(0)?.contains(['.', 'e', 'E']) => Val::Num(x),
                _ => Val::Err(Fail::BadNumber),
            },
            F::TextBool => match s(0)?.trim().to_lowercase().as_str() {
                "t" | "true" | "y" | "yes" | "on" | "1" => Val::Bool(true),
                "f" | "false" | "n" | "no" | "off" | "0" => Val::Bool(false),
                _ => Val::Err(Fail::Bad),
            },
            F::TextTime | F::TextDate => match parse_iso(s(0)?) {
                Some(x) => Val::Time(if f == F::TextDate { x.div_euclid(DAY) * DAY } else { x }),
                // Formats this module does not read may still be dates to the server.
                None if s(0)?.chars().any(|c| c.is_alphabetic()) => return None,
                None => Val::Err(Fail::BadDate),
            },
            F::TextIvl => parse_ivl(s(0)?)?,
            F::DayOf => Val::Time(t(0)?.div_euclid(DAY) * DAY),
            F::CharTime => fmt::time_to_char(t(0)?, s(1)?, ora),
            F::CharNum => fmt::num_to_char(n(0)?, s(1)?, ora),
            F::ToTime => fmt::text_to_time(s(0)?, s(1)?, ora, t(2).unwrap_or(0)),
            F::ToNumFmt => fmt::text_to_num_fmt(s(0)?, s(1)?, ora),
            F::Session => return None,
            _ => return None,
        })
    };
    out().unwrap_or(UNKNOWN)
}

/// A time inside the range both databases take.
fn time(t: i64) -> Val {
    let (y, ..) = parts(t);
    if (1..=9999).contains(&y) { Val::Time(t) } else { Val::Err(Fail::Range) }
}

fn power(x: Dec, y: Dec) -> Val {
    if let Some(k) = y.to_i64() {
        if x.c == 0 && k < 0 {
            return Val::Err(Fail::Bad);
        }
        if let Some(r) = x.powi(k.abs()) {
            return if k >= 0 { Val::Num(r) } else { num(Dec::ONE.div(r, 34).map(Dec::norm)) };
        }
        return UNKNOWN;
    }
    if x.c < 0 {
        return Val::Err(Fail::Bad);
    }
    num(Dec::from_f64(x.to_f64().powf(y.to_f64())))
}

/// Columns a character takes on a terminal: Oracle pads by these.
fn width(c: char) -> i64 {
    let c = c as u32;
    let wide = matches!(c, 0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x20000..=0x3FFFD);
    1 + wide as i64
}

fn pad(s: &str, n: i64, p: &str, left: bool, d: Dialect) -> Val {
    if n <= 0 {
        return if d == Dialect::Mysql && n < 0 { Val::Null } else { Val::str("") };
    }
    if n > LONGEST {
        return UNKNOWN;
    }
    let w = |c: char| if d == Dialect::Oracle { width(c) } else { 1 };
    let total: i64 = s.chars().map(w).sum();
    let mut o = String::new();
    if total >= n {
        let mut used = 0;
        for c in s.chars() {
            if used + w(c) > n {
                break;
            }
            used += w(c);
            o.push(c);
        }
        // Half of a wide character is a blank.
        let fill = " ".repeat((n - used) as usize);
        return Val::str(&if left { fill + &o } else { o + &fill });
    }
    if p.is_empty() {
        return if d == Dialect::Mysql { Val::str("") } else { Val::str(s) };
    }
    let (mut used, mut fill) = (0, String::new());
    for c in p.chars().cycle() {
        if used + w(c) > n - total {
            break;
        }
        used += w(c);
        fill.push(c);
    }
    let blank = " ".repeat((n - total - used) as usize);
    Val::str(&if left { blank + &fill + s } else { s.to_string() + &fill + &blank })
}

/// `LIKE` over characters.
fn like(x: &str, p: &str, esc: Option<char>, ora: bool) -> Val {
    #[derive(PartialEq, Clone, Copy)]
    enum K {
        Any,
        One,
        Is(char),
    }
    let mut k = Vec::new();
    let mut it = p.chars();
    while let Some(c) = it.next() {
        if Some(c) == esc {
            match it.next() {
                Some(n) if !ora || n == '%' || n == '_' || Some(n) == esc => k.push(K::Is(n)),
                _ => return Val::Err(Fail::Bad),
            }
        } else {
            k.push(match c {
                '%' => K::Any,
                '_' => K::One,
                c => K::Is(c),
            });
        }
    }
    let x: Vec<char> = x.chars().collect();
    // Which prefixes of the pattern match the text so far.
    let mut on = vec![false; k.len() + 1];
    on[0] = true;
    for i in 0..k.len() {
        on[i + 1] = on[i] && k[i] == K::Any;
    }
    for c in x {
        let mut nx = vec![false; k.len() + 1];
        for i in 0..k.len() {
            nx[i + 1] = match k[i] {
                K::Any => nx[i] || on[i + 1],
                K::One => on[i],
                K::Is(q) => on[i] && q == c,
            };
        }
        on = nx;
    }
    Val::Bool(on[k.len()])
}

fn ivl_mul(v: Ivl, k: f64) -> Option<Val> {
    // interval_mul: whole parts stay, fractions cascade to days, then to time.
    if !k.is_finite() {
        return None;
    }
    let m = v.months as f64 * k;
    let dd = v.days as f64 * k;
    let (mi, di) = (m.trunc(), dd.trunc());
    let mut rest_days = (m - mi) * 30.0;
    rest_days = (rest_days * 1e6).round() / 1e6;
    let mut sec = (dd - di + rest_days - rest_days.trunc()) * 86_400.0;
    sec = (sec * 1e6).round() / 1e6;
    let mut days = di + rest_days.trunc();
    if sec.abs() >= 86_400.0 {
        days += (sec / 86_400.0).trunc();
        sec -= (sec / 86_400.0).trunc() * 86_400.0;
    }
    let us = (v.micros as f64 * k + sec * 1e6).round();
    Some(Val::Ivl(Ivl { months: mi as i64, days: days as i64, micros: us as i64 }))
}

fn round_time(t: i64, unit: &str) -> Option<Val> {
    let (y, m, d, h, mi, s, _) = parts(t);
    let day = t.div_euclid(DAY);
    Some(match unit.to_ascii_uppercase().as_str() {
        "DD" | "DDD" | "J" => time((day + (h >= 12) as i64) * DAY),
        "MONTH" | "MON" | "MM" | "RM" => {
            let k = y * 12 + m - 1 + (d >= 16) as i64;
            time(days(k.div_euclid(12), k.rem_euclid(12) + 1, 1) * DAY)
        }
        "YYYY" | "YEAR" | "YY" | "Y" | "SYYYY" => time(days(y + (m >= 7) as i64, 1, 1) * DAY),
        "HH" | "HH24" | "HH12" => time(day * DAY + (h + (mi >= 30) as i64) * 3_600_000_000),
        "MI" => time(day * DAY + (h * 60 + mi + (s >= 30) as i64) * 60_000_000),
        _ => return None,
    })
}

fn extract(field: &str, v: &Val, d: Dialect) -> Val {
    let ora = d == Dialect::Oracle;
    match v {
        Val::Time(t) => {
            let t = *t;
            let (y, m, dd, h, mi, s, us) = parts(t);
            let day = t.div_euclid(DAY);
            Val::int(match field {
                "year" => y,
                "month" => m,
                "day" => dd,
                "hour" => h,
                "minute" => mi,
                "second" => return Val::Num(Dec { c: (s * 1_000_000 + us) as i128, s: 6 }),
                _ if ora => return UNKNOWN,
                "quarter" => (m + 2) / 3,
                "week" => fmt::iso_week(day).1,
                "isoyear" => fmt::iso_week(day).0,
                "dow" => fmt::dow(day),
                "isodow" => (fmt::dow(day) + 6) % 7 + 1,
                "doy" => day - days(y, 1, 1) + 1,
                "epoch" => return Val::Num(Dec { c: t as i128, s: 6 }),
                "century" => (y + 99) / 100,
                "decade" => y.div_euclid(10),
                _ => return UNKNOWN,
            })
        }
        Val::Ivl(v) => {
            let hms = v.micros;
            Val::int(match field {
                "year" => v.months / 12,
                "month" => v.months % 12,
                "day" => v.days,
                "hour" => hms / 3_600_000_000,
                "minute" => hms / 60_000_000 % 60,
                "second" => return Val::Num(Dec { c: (hms % 60_000_000) as i128, s: 6 }),
                "quarter" if !ora => v.months % 12 / 3 + 1,
                "epoch" if !ora => {
                    // A year counts 365.25 days, a month 30.
                    let days = (v.months / 12) as i128 * 1461 * 6 + ((v.months % 12) as i128 * 30 + v.days as i128) * 24;
                    return Val::Num(Dec { c: days * 3_600_000_000 + hms as i128, s: 6 });
                }
                _ => return UNKNOWN,
            })
        }
        _ => UNKNOWN,
    }
}

/// `age(a, b)`: field by field, borrowing days from the month of the earlier date.
fn age(a: i64, b: i64) -> Val {
    let neg = a < b;
    let (hi, lo) = if neg { (b, a) } else { (a, b) };
    let (y1, m1, d1, ..) = parts(hi);
    let (y2, m2, d2, ..) = parts(lo);
    let mut us = hi.rem_euclid(DAY) - lo.rem_euclid(DAY);
    let (mut d, mut m) = (d1 - d2, (y1 - y2) * 12 + m1 - m2);
    if us < 0 {
        us += DAY;
        d -= 1;
    }
    while d < 0 {
        d += if neg { month_len(y1, m1) } else { month_len(y2, m2) };
        m -= 1;
    }
    let g = if neg { -1 } else { 1 };
    Val::Ivl(Ivl { months: g * m, days: g * d, micros: g * us })
}

fn ivl_text(v: Ivl) -> String {
    let mut o: Vec<String> = Vec::new();
    let mut before = false; // the last part written was negative
    let mut unit = |n: i64, w: &str| {
        if n != 0 {
            let sign = if before && n > 0 { "+" } else { "" };
            before = n < 0;
            o.push(format!("{sign}{n} {w}{}", if n == 1 { "" } else { "s" }));
        }
    };
    unit(v.months / 12, "year");
    unit(v.months % 12, "mon");
    unit(v.days, "day");
    if v.micros != 0 || o.is_empty() {
        let a = v.micros.unsigned_abs();
        let sign = if v.micros < 0 { "-" } else if before { "+" } else { "" };
        let mut t = format!("{sign}{:02}:{:02}:{:02}", a / 3_600_000_000, a / 60_000_000 % 60, a / 1_000_000 % 60);
        if a % 1_000_000 != 0 {
            t.push_str(format!(".{:06}", a % 1_000_000).trim_end_matches('0'));
        }
        o.push(t);
    }
    o.join(" ")
}

/// `'3 days'`, `'1 month -2 days'`, `'02:30:00'`.
fn parse_ivl(s: &str) -> Option<Val> {
    let mut v = Ivl::default();
    let mut it = s.split_whitespace().peekable();
    if it.peek().is_none() {
        return Some(Val::Err(Fail::BadDate));
    }
    while let Some(w) = it.next() {
        if w.contains(':') {
            let (g, r) = w.strip_prefix('-').map_or((1, w), |r| (-1, r));
            let p: Vec<i64> = r.split(':').map(|x| x.parse().ok()).collect::<Option<_>>()?;
            let us = match p[..] {
                [h, m] => (h * 60 + m) * 60,
                [h, m, s] => (h * 60 + m) * 60 + s,
                _ => return None,
            };
            v.micros += g * us * 1_000_000;
            continue;
        }
        // `3days` as well as `3 days`.
        let cut = w.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(w.len());
        let n = match Dec::parse(&w[..cut]) {
            Some(n) => n,
            None => return Some(Val::Err(Fail::BadDate)),
        };
        let u = if cut < w.len() { &w[cut..] } else { it.next().unwrap_or("second") };
        let u = u.to_ascii_lowercase();
        let u = u.trim_end_matches('s');
        let k = n.to_i64();
        match u {
            "year" | "yr" | "y" => v.months += k? * 12,
            "month" | "mon" => v.months += k?,
            "week" | "w" => v.days += k? * 7,
            "day" | "d" => {
                let r = ivl_mul(Ivl { days: 1, ..Ivl::default() }, n.to_f64())?;
                if let Val::Ivl(r) = r {
                    v.days += r.days;
                    v.micros += r.micros;
                }
            }
            "hour" | "hr" | "h" => v.micros += n.mul(Dec::int(3_600_000_000))?.to_i64()?,
            "minute" | "min" | "m" => v.micros += n.mul(Dec::int(60_000_000))?.to_i64()?,
            "second" | "sec" | "" => v.micros += n.mul(Dec::int(1_000_000))?.to_i64()?,
            _ => return None,
        }
    }
    let _ = civil;
    Some(Val::Ivl(v))
}
