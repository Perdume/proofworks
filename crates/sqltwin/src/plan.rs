//! A bound statement: names are positions, conversions are explicit, dialects are gone except
//! as a mark on each operation.

use crate::Dialect;
use crate::ast::{Bound, Join, SetOp};
use crate::fun::F;
use crate::val::Val;

/// A scalar expression.
#[derive(Clone, Debug, PartialEq)]
pub enum X {
    /// A constant.
    Const(Val),
    /// Column `.1` of the row `.0` queries further out.
    Col(usize, usize),
    /// A parameter; 0 is the current time.
    Param(usize),
    /// An operation.
    Call(F, Dialect, Vec<X>),
    /// Three-valued `AND`: false wins over an error, as no server promises an order.
    And(Vec<X>),
    /// Three-valued `OR`.
    Or(Vec<X>),
    /// `NOT`
    Not(Box<X>),
    /// Conditions and results in order, then the rest.
    Case(Vec<(X, X)>, Box<X>),
    /// First that is not `NULL`.
    Coalesce(Vec<X>),
    /// A subquery.
    Sub(Box<Sub>),
    /// Window function `.0` of this query; gone once the query is bound.
    Win(usize),
}

/// A subquery in an expression.
#[derive(Clone, Debug)]
pub struct Sub {
    /// Unique in the statement.
    pub id: usize,
    /// How its rows become a value.
    pub kind: SubKind,
    /// Sees no outer row: one evaluation serves every row.
    pub closed: bool,
    /// The query.
    pub plan: Plan,
}

impl PartialEq for Sub {
    fn eq(&self, o: &Sub) -> bool {
        // Two texts of the same subquery are the same expression.
        self.kind == o.kind && self.closed == o.closed && self.plan == o.plan
    }
}

/// What a subquery stands for.
#[derive(Clone, Debug, PartialEq)]
pub enum SubKind {
    /// Its single value.
    Value,
    /// `EXISTS`
    Exists,
    /// `(xs) op ANY|ALL (query)`: the flag is `ALL`.
    Quant(Vec<X>, F, Dialect, bool),
}

/// A sort key.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    /// Expression.
    pub x: X,
    /// `DESC`
    pub desc: bool,
    /// `NULLS FIRST`
    pub nulls_first: bool,
}

/// Aggregates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum A {
    CountAll,
    Count,
    Sum,
    Avg,
    Min,
    Max,
    /// Texts joined by the second argument.
    Join,
    BoolAnd,
    BoolOr,
    /// Sample and population variance and deviation; Oracle's one-row result is 0.
    VarSamp,
    VarPop,
    StdSamp,
    StdPop,
    Var0,
    Std0,
    Median,
    /// Any value (columns that depend on the keys).
    Any,
    /// Bits of the keys left out, in the order of `Agg::bits`.
    Grouping,
}

/// An aggregate call.
#[derive(Clone, Debug, PartialEq)]
pub struct Agg {
    /// Function.
    pub f: A,
    /// Dialect.
    pub d: Dialect,
    /// Arguments.
    pub args: Vec<X>,
    /// `DISTINCT`
    pub distinct: bool,
    /// `ORDER BY` / `WITHIN GROUP`
    pub order: Vec<Key>,
    /// `FILTER (WHERE ..)`
    pub filter: Option<X>,
    /// `KEEP (DENSE_RANK LAST ..)`: `true` is `LAST`.
    pub keep: Option<(bool, Vec<Key>)>,
    /// Keys of `GROUPING`.
    pub bits: Vec<usize>,
}

/// Window functions.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)]
pub enum W {
    RowNumber,
    Rank,
    DenseRank,
    PercentRank,
    CumeDist,
    Ntile,
    /// Offset (negative: `LAG`), `IGNORE NULLS`.
    Shift(bool, bool),
    First,
    Last,
    Nth,
    Ratio,
    Agg(Agg),
}

/// A window call.
#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    /// Function.
    pub f: W,
    /// Dialect.
    pub d: Dialect,
    /// Arguments.
    pub args: Vec<X>,
    /// `PARTITION BY`
    pub part: Vec<X>,
    /// `ORDER BY`
    pub order: Vec<Key>,
    /// `ROWS` (`true`) or `RANGE`, from, to.
    pub frame: (bool, Bound, Bound),
    /// `IGNORE NULLS`
    pub ignore_nulls: bool,
}

/// `WITH` query.
#[derive(Clone, Debug, PartialEq)]
pub struct Def {
    /// Name in [`Plan::Cte`].
    pub id: usize,
    /// Its rows, or the first part of a recursive one.
    pub first: Plan,
    /// The recursive part, and whether duplicates stay (`UNION ALL`).
    pub step: Option<(Plan, bool)>,
}

/// `CONNECT BY`
#[derive(Clone, Debug, PartialEq)]
pub struct Tree {
    /// `START WITH`
    pub start: Option<X>,
    /// Condition over child columns, parent columns and the child's level.
    pub cond: X,
    /// `NOCYCLE`
    pub nocycle: bool,
    /// `PRIOR` occurs in the condition: a row that comes back is a loop.
    pub prior: bool,
    /// `ORDER SIBLINGS BY`
    pub siblings: Vec<Key>,
    /// `CONNECT_BY_ROOT x`
    pub roots: Vec<X>,
    /// `SYS_CONNECT_BY_PATH(x, sep)`
    pub paths: Vec<(X, X)>,
    /// `PRIOR x` in the select list.
    pub priors: Vec<X>,
    /// Columns of the input.
    pub width: usize,
}

/// Rows.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// One row without columns.
    One,
    /// A table of the schema, every column in order.
    Scan(usize),
    /// Rows of expressions.
    Values(Vec<Vec<X>>),
    /// A `WITH` query by id.
    Cte(usize),
    /// `WITH`
    With(Vec<Def>, Box<Plan>),
    /// Rows for which the condition is true.
    Filter(Box<Plan>, X),
    /// New columns.
    Map(Box<Plan>, Vec<X>),
    /// A join: right columns follow the left ones. `lateral`: the right side sees the left row
    /// one level out.
    Join { kind: Join, l: Box<Plan>, r: Box<Plan>, on: X, lateral: bool, wl: usize, wr: usize },
    /// Keys, then aggregates. `sets`: which keys each grouping set uses. `whole`: no `GROUP BY`,
    /// so there is a row even without input.
    Group { input: Box<Plan>, keys: Vec<X>, sets: Vec<Vec<bool>>, aggs: Vec<Agg>, whole: bool, d: Dialect },
    /// Window results after the columns.
    Window(Box<Plan>, Vec<Win>),
    /// The row's number after the columns (`ROWNUM`).
    Number(Box<Plan>),
    /// Without duplicates among the first `.1` columns.
    Distinct(Box<Plan>, usize),
    /// First row in order for each value of the columns.
    DistinctOn(Box<Plan>, Vec<usize>),
    /// In order.
    Sort(Box<Plan>, Vec<Key>),
    /// `OFFSET`, `LIMIT`, `WITH TIES`; the last: columns that matter when rows tie.
    Limit(Box<Plan>, Option<X>, Option<X>, bool, usize),
    /// The first columns only.
    Cut(Box<Plan>, usize),
    /// `UNION`, `INTERSECT`, `EXCEPT`; `ALL`.
    Set(SetOp, bool, Box<Plan>, Box<Plan>),
    /// `CONNECT BY`: input columns, level, leaf, cycle, roots, paths, priors.
    Tree(Box<Plan>, Box<Tree>),
    /// `generate_series(from, to, step)` over whole numbers or times.
    Series(X, X, X),
    /// The parts of a text between separators: `unnest(string_to_array(x, sep))`.
    Split(X, X),
}

impl X {
    /// `NULL`
    pub fn null() -> X {
        X::Const(Val::Null)
    }
    /// Is it this constant?
    pub fn constant(&self) -> Option<&Val> {
        if let X::Const(v) = self { Some(v) } else { None }
    }
    /// Visit this expression and its parts; subqueries' plans are not entered.
    pub fn walk(&self, f: &mut dyn FnMut(&X)) {
        f(self);
        match self {
            X::Const(_) | X::Col(..) | X::Param(_) | X::Win(_) => {}
            X::Call(_, _, v) | X::And(v) | X::Or(v) | X::Coalesce(v) => v.iter().for_each(|x| x.walk(f)),
            X::Not(x) => x.walk(f),
            X::Case(w, z) => {
                for (a, b) in w {
                    a.walk(f);
                    b.walk(f);
                }
                z.walk(f);
            }
            X::Sub(s) => {
                if let SubKind::Quant(v, ..) = &s.kind {
                    v.iter().for_each(|x| x.walk(f));
                }
            }
        }
    }
    /// Rewrite bottom-up; subqueries' plans are not entered.
    pub fn rewrite(&mut self, f: &mut dyn FnMut(&mut X)) {
        match self {
            X::Const(_) | X::Col(..) | X::Param(_) | X::Win(_) => {}
            X::Call(_, _, v) | X::And(v) | X::Or(v) | X::Coalesce(v) => v.iter_mut().for_each(|x| x.rewrite(f)),
            X::Not(x) => x.rewrite(f),
            X::Case(w, z) => {
                for (a, b) in w {
                    a.rewrite(f);
                    b.rewrite(f);
                }
                z.rewrite(f);
            }
            X::Sub(s) => {
                if let SubKind::Quant(v, ..) = &mut s.kind {
                    v.iter_mut().for_each(|x| x.rewrite(f));
                }
            }
        }
        f(self);
    }
}

impl Plan {
    /// Visit every expression of the plan, subqueries' included, with the depth of nesting.
    pub fn exprs(&self, f: &mut dyn FnMut(&X)) {
        let keys = |v: &Vec<Key>, f: &mut dyn FnMut(&X)| v.iter().for_each(|k| deep(&k.x, f));
        fn deep(x: &X, f: &mut dyn FnMut(&X)) {
            x.walk(&mut |y| {
                f(y);
                if let X::Sub(s) = y {
                    s.plan.exprs(f);
                }
            });
        }
        fn agg(a: &Agg, f: &mut dyn FnMut(&X)) {
            a.args.iter().chain(&a.filter).for_each(|x| deep(x, f));
            a.order.iter().for_each(|k| deep(&k.x, f));
            if let Some((_, k)) = &a.keep {
                k.iter().for_each(|k| deep(&k.x, f));
            }
        }
        match self {
            Plan::One | Plan::Scan(_) | Plan::Cte(_) => {}
            Plan::Values(r) => r.iter().flatten().for_each(|x| deep(x, f)),
            Plan::With(d, p) => {
                for d in d {
                    d.first.exprs(f);
                    if let Some((s, _)) = &d.step {
                        s.exprs(f);
                    }
                }
                p.exprs(f);
            }
            Plan::Filter(p, x) => {
                p.exprs(f);
                deep(x, f);
            }
            Plan::Map(p, v) => {
                p.exprs(f);
                v.iter().for_each(|x| deep(x, f));
            }
            Plan::Join { l, r, on, .. } => {
                l.exprs(f);
                r.exprs(f);
                deep(on, f);
            }
            Plan::Group { input, keys, aggs, .. } => {
                input.exprs(f);
                keys.iter().for_each(|x| deep(x, f));
                aggs.iter().for_each(|a| agg(a, f));
            }
            Plan::Window(p, w) => {
                p.exprs(f);
                for w in w {
                    w.args.iter().chain(&w.part).for_each(|x| deep(x, f));
                    keys(&w.order, f);
                    if let W::Agg(a) = &w.f {
                        agg(a, f);
                    }
                }
            }
            Plan::Number(p) | Plan::Distinct(p, _) | Plan::DistinctOn(p, _) | Plan::Cut(p, _) => p.exprs(f),
            Plan::Sort(p, k) => {
                p.exprs(f);
                keys(k, f);
            }
            Plan::Limit(p, a, b, ..) => {
                p.exprs(f);
                a.iter().chain(b).for_each(|x| deep(x, f));
            }
            Plan::Set(_, _, a, b) => {
                a.exprs(f);
                b.exprs(f);
            }
            Plan::Tree(p, t) => {
                p.exprs(f);
                t.start.iter().chain([&t.cond]).chain(&t.roots).chain(&t.priors).for_each(|x| deep(x, f));
                keys(&t.siblings, f);
                t.paths.iter().for_each(|(a, b)| {
                    deep(a, f);
                    deep(b, f);
                });
            }
            Plan::Series(a, b, c) => [a, b, c].into_iter().for_each(|x| deep(x, f)),
            Plan::Split(a, b) => [a, b].into_iter().for_each(|x| deep(x, f)),
        }
    }
}
