//! Syntax tree to [`crate::plan`]: which column a name means, which types meet, what the
//! dialect converts by itself and what it refuses.
//!
//! An error without `unsupported` is a claim that the server refuses the statement; anything
//! this checker merely does not model is reported as unsupported instead.

use std::collections::BTreeSet;

use crate::Dialect;
use crate::ast::*;
use crate::fun::{F, call};
use crate::lex::SqlError;
use crate::plan::*;
use crate::schema::{Schema, Table, Ty};
use crate::val::Val;

pub(crate) type R<T> = Result<T, SqlError>;

/// An expression's type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Typ {
    /// Type.
    pub ty: Ty,
    /// Characters of a `CHAR(n)`.
    pub len: u32,
    /// Type variable of a parameter or a guessed column.
    pub var: usize,
    /// How it was written.
    pub kind: Kind,
}

/// What a type came from, where that changes conversions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Anything else.
    Plain,
    /// A quoted literal or `NULL`.
    Lit,
    /// A `varchar` column.
    Varchar,
}

impl Typ {
    /// A plain type.
    pub fn of(ty: Ty) -> Typ {
        Typ { ty, len: 0, var: 0, kind: Kind::Plain }
    }
    /// An untyped literal.
    pub fn lit() -> Typ {
        Typ { ty: Ty::Unknown, len: 0, var: 0, kind: Kind::Lit }
    }
    /// Is it an untyped literal?
    pub fn is_lit(self) -> bool {
        self.kind == Kind::Lit
    }
    /// The dialect's name for it, for messages.
    pub fn name(self) -> &'static str {
        match (self.ty, self.kind) {
            (Ty::Unknown, _) => "unknown",
            (Ty::Bool, _) => "boolean",
            (Ty::Int, _) => "integer",
            (Ty::Big, _) => "bigint",
            (Ty::Num, _) => "numeric",
            (Ty::Dbl, _) => "double precision",
            (Ty::Text, Kind::Varchar) => "character varying",
            (Ty::Text, _) => "text",
            (Ty::Char, _) => "character",
            (Ty::Date, _) => "date",
            (Ty::Stamp, _) => "timestamp",
            (Ty::Ivl, _) => "interval",
            (Ty::Other, _) => "기타 형",
        }
    }
}

/// An output column.
#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    /// Name in lower case.
    pub name: String,
    /// Given by an alias or a column, not made up by the server.
    pub named: bool,
    /// Type.
    pub typ: Typ,
}

/// What a type variable stands for.
#[derive(Clone, Debug, PartialEq)]
pub enum VarKind {
    /// The current time.
    Now,
    /// A bind parameter by name.
    Param(String),
    /// A column of a guessed table.
    Col(usize, usize),
}

/// A parameter or a column whose type must be found out from its uses.
#[derive(Clone, Debug)]
pub struct Var {
    /// Which.
    pub what: VarKind,
    /// First type asked of it.
    pub want: Option<Ty>,
    /// Union-find parent.
    pub up: usize,
    /// Type settled by an earlier pass (parameters).
    pub known: Option<Ty>,
}

/// Something worth telling that is not a difference.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// Offset in the SQL.
    pub at: usize,
    /// Text.
    pub text: String,
}

/// What binding learns, shared by the statements that are compared.
#[derive(Clone, Debug)]
pub struct Shared {
    /// Type variables; 0 is the current time.
    pub vars: Vec<Var>,
    /// Columns read: table, column.
    pub used: BTreeSet<(usize, usize)>,
    /// Columns a guessed table turned out to need.
    pub missing: Vec<(usize, String)>,
    /// Tables no `CREATE TABLE` was given for.
    pub tables: Vec<String>,
    /// Notes.
    pub notes: Vec<Note>,
}

impl Default for Shared {
    fn default() -> Self {
        Shared {
            vars: vec![Var { what: VarKind::Now, want: Some(Ty::Stamp), up: 0, known: Some(Ty::Stamp) }],
            used: BTreeSet::new(),
            missing: Vec::new(),
            tables: Vec::new(),
            notes: Vec::new(),
        }
    }
}

impl Shared {
    /// The variable's representative.
    pub fn root(&self, mut v: usize) -> usize {
        while self.vars[v].up != v {
            v = self.vars[v].up;
        }
        v
    }
    /// The variable for `what`, made when it is new.
    pub fn var(&mut self, what: VarKind) -> usize {
        if let Some(i) = self.vars.iter().position(|v| v.what == what) {
            return i;
        }
        let i = self.vars.len();
        self.vars.push(Var { what, want: None, up: i, known: None });
        i
    }
    /// Ask a type of a variable; the first one asked stays.
    pub fn want(&mut self, v: usize, ty: Ty) {
        if v != 0 && ty != Ty::Unknown {
            let r = self.root(v);
            let w = &mut self.vars[r].want;
            // A decimal use is the wider reading of a whole-number one.
            if w.is_none() || *w == Some(Ty::Int) && ty == Ty::Num {
                *w = Some(ty);
            }
        }
    }
    /// The two variables hold the same kind of value.
    pub fn join(&mut self, a: usize, b: usize) {
        if a == 0 || b == 0 {
            return;
        }
        let (a, b) = (self.root(a), self.root(b));
        if a != b {
            let w = self.vars[b].want.take();
            self.vars[b].up = a;
            if let Some(w) = w {
                self.want(a, w);
            }
        }
    }
    /// The type found for a variable.
    pub fn found(&self, v: usize) -> Option<Ty> {
        self.vars[self.root(v)].want
    }
}

/// A bound query.
#[derive(Clone, Debug)]
pub struct Bound {
    /// Rows.
    pub plan: Plan,
    /// Columns.
    pub cols: Vec<Out>,
    /// The outermost query has an `ORDER BY`.
    pub ordered: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Src {
    pub name: String,
    pub cols: Vec<(String, Typ)>,
    pub off: usize,
    pub table: Option<usize>,
}

/// After `GROUP BY`: what expressions may still name.
#[derive(Clone, Debug, Default)]
pub(crate) struct Post {
    pub keys: Vec<(X, Typ)>,
    pub aggs: Vec<Agg>,
    pub types: Vec<Typ>,
}

/// One query's names.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    pub srcs: Vec<Src>,
    /// `USING` columns: name, value, type.
    pub merged: Vec<(String, X, Typ)>,
    pub post: Option<Post>,
    /// Window functions are allowed here and collected.
    pub wins: Option<Vec<Win>>,
    pub win_types: Vec<Typ>,
    pub windows: Vec<(String, Window)>,
    /// `rownum`, `level` ..: name, position.
    pub pseudo: Vec<(String, usize)>,
    /// Inside `CONNECT BY`'s condition: parent columns follow this many child columns.
    pub parent: Option<usize>,
    /// Collecting `CONNECT_BY_ROOT`, `SYS_CONNECT_BY_PATH`, `PRIOR` of the select list.
    pub tree: Option<TreeCols>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TreeCols {
    pub base: usize,
    pub items: Vec<(TreeCol, X, Typ)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TreeCol {
    Root,
    Path(X),
    Prior,
}

#[derive(Clone, Debug)]
struct Cte {
    name: String,
    id: usize,
    cols: Vec<Out>,
    /// Being defined: a reference is the recursion.
    open: bool,
}

/// The binder for one statement in one dialect.
pub struct Binder<'a> {
    pub(crate) d: Dialect,
    pub(crate) s: &'a Schema,
    pub(crate) sh: &'a mut Shared,
    pub(crate) scopes: Vec<Scope>,
    ctes: Vec<Cte>,
    ids: usize,
    /// Outermost scope a name inside the current subquery reached.
    pub(crate) reach: usize,
}

fn low(s: &str) -> String {
    s.to_lowercase()
}

/// Names of tables read anywhere in a query.
pub fn tables_of(q: &Query, f: &mut dyn FnMut(&str)) {
    fn body(b: &Body, f: &mut dyn FnMut(&str)) {
        match b {
            Body::Select(s) => {
                s.from.iter().for_each(|x| from(x, f));
                let mut ex = |e: &Ex| sub(e, f);
                for i in &s.items {
                    if let Item::Expr(e, _) = i {
                        ex(e);
                    }
                }
                s.filter.iter().chain(&s.having).chain(&s.start).for_each(&mut ex);
                if let Some((_, c)) = &s.connect {
                    ex(c);
                }
            }
            Body::Set(_, _, a, b) => {
                body(a, f);
                body(b, f);
            }
            Body::Values(r) => r.iter().flatten().for_each(|e| sub(e, f)),
            Body::Paren(q) => tables_of(q, f),
        }
    }
    fn from(x: &From, f: &mut dyn FnMut(&str)) {
        match x {
            From::Table(_, n, _) => f(n),
            From::Sub(_, q, ..) => tables_of(q, f),
            From::Call(_, _, a, ..) => a.iter().for_each(|e| sub(e, f)),
            From::Join(_, l, r, on) => {
                from(l, f);
                from(r, f);
                if let On::Cond(e) = on {
                    sub(e, f);
                }
            }
        }
    }
    fn sub(e: &Ex, f: &mut dyn FnMut(&str)) {
        walk(e, &mut |x| {
            if let Expr::InQuery(_, q, _) | Expr::Exists(q) | Expr::Quant(_, _, _, q) | Expr::Scalar(q) = &x.k {
                tables_of(q, f);
            }
        });
    }
    q.with.iter().for_each(|(_, _, q)| tables_of(q, f));
    body(&q.body, f);
}

/// `a AND b AND c`
pub(crate) fn conj<'e>(e: &'e Ex, v: &mut Vec<&'e Ex>) {
    if let Expr::Bin("AND", a, b) = &e.k {
        conj(a, v);
        conj(b, v);
    } else {
        v.push(e);
    }
}

fn mentions(e: &Ex, f: &dyn Fn(&Ex) -> bool) -> bool {
    let mut y = false;
    walk(e, &mut |x| y |= f(x));
    y
}

fn is_word(e: &Ex, w: &str) -> bool {
    matches!(&e.k, Expr::Col(None, n, false) if n.eq_ignore_ascii_case(w))
}

impl<'a> Binder<'a> {
    /// A binder for `d` over the tables of `s`.
    pub fn new(d: Dialect, s: &'a Schema, sh: &'a mut Shared) -> Self {
        Binder { d, s, sh, scopes: Vec::new(), ctes: Vec::new(), ids: 0, reach: usize::MAX }
    }

    /// Bind a query on its own.
    pub fn run(&mut self, q: &Query) -> R<Bound> {
        let (plan, cols) = self.query(q)?;
        let mut b = q;
        let ordered = loop {
            if !b.order.is_empty() {
                break true;
            }
            match &b.body {
                Body::Paren(p) => b = p,
                _ => break false,
            }
        };
        Ok(Bound { plan, cols, ordered })
    }

    pub(crate) fn note(&mut self, at: usize, text: impl Into<String>) {
        let n = Note { at, text: text.into() };
        if !self.sh.notes.contains(&n) {
            self.sh.notes.push(n);
        }
    }

    pub(crate) fn id(&mut self) -> usize {
        self.ids += 1;
        self.ids
    }

    /// An operation, computed right away when its arguments are constants.
    pub(crate) fn mk(&self, f: F, args: Vec<X>) -> X {
        if f != F::Opaque && f != F::Session {
            if let Some(v) = args.iter().map(|a| a.constant().cloned()).collect::<Option<Vec<_>>>() {
                let r = call(f, self.d, &v);
                if !matches!(r, Val::Err(_)) {
                    return X::Const(r);
                }
            }
        }
        X::Call(f, self.d, args)
    }

    pub(crate) fn top(&mut self) -> &mut Scope {
        self.scopes.last_mut().expect("a scope")
    }

    /// Position of a table; a table without definition is added to the guesses.
    pub(crate) fn table(&mut self, at: usize, n: &str) -> R<usize> {
        if let Some(i) = self.s.find(n) {
            return Ok(i);
        }
        if self.d == Dialect::Postgres && n == "dual" {
            return Err(SqlError::new(at, "PostgreSQL에는 DUAL 표가 없음 (FROM 없이 SELECT)"));
        }
        if !self.sh.tables.iter().any(|t| t == n) {
            self.sh.tables.push(n.to_string());
        }
        Err(SqlError::no(at, format!("표 {n}의 정의가 없음")))
    }

    fn table_cols(&mut self, t: usize) -> Vec<(String, Typ)> {
        let tab: &Table = &self.s.tables[t];
        tab.cols
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let var = if c.ty == Ty::Unknown { self.sh.var(VarKind::Col(t, i)) } else { 0 };
                let kind = if c.ty == Ty::Text && !matches!(c.decl.as_str(), "text" | "clob") { Kind::Varchar } else { Kind::Plain };
                (c.name.clone(), Typ { ty: c.ty, len: c.len, var, kind })
            })
            .collect()
    }

    // ---- queries ----

    /// A query and its columns.
    pub(crate) fn query(&mut self, q: &Query) -> R<(Plan, Vec<Out>)> {
        let depth = self.ctes.len();
        let r = self.with(q);
        self.ctes.truncate(depth);
        r
    }

    fn with(&mut self, q: &Query) -> R<(Plan, Vec<Out>)> {
        let mut defs = Vec::new();
        for (name, names, sub) in &q.with {
            let name = low(name);
            let mut recursive = false;
            tables_of(sub, &mut |t| recursive |= low(t) == name);
            recursive &= q.recursive || self.d == Dialect::Oracle;
            let id = self.id();
            // A WITH query sees outer queries, not the FROM it is used in.
            let rename = |cols: &mut Vec<Out>, at: usize| -> R<()> {
                if !names.is_empty() && names.len() != cols.len() {
                    return Err(SqlError::new(at, format!("WITH {name}의 열 이름은 {}개인데 열은 {}개", names.len(), cols.len())));
                }
                cols.iter_mut().zip(names).for_each(|(c, n)| {
                    c.name = low(n);
                    c.named = true;
                });
                Ok(())
            };
            if !recursive {
                let (first, mut cols) = self.query(sub)?;
                rename(&mut cols, 0)?;
                defs.push(Def { id, first, step: None });
                self.ctes.push(Cte { name, id, cols, open: false });
                continue;
            }
            let Body::Set(SetOp::Union, all, a, b) = &sub.body else {
                return Err(SqlError::no(0, format!("재귀 WITH {name}은 '시작 UNION ALL 반복' 모양만 검사할 수 있음")));
            };
            if !sub.order.is_empty() || sub.limit.is_some() || !sub.with.is_empty() {
                return Err(SqlError::no(0, "재귀 WITH 안의 ORDER BY·LIMIT은 아직 검사하지 못함"));
            }
            if self.d == Dialect::Oracle && names.is_empty() {
                return Err(SqlError::new(0, format!("오라클의 재귀 WITH {name}에는 열 이름 목록이 있어야 함")));
            }
            let (first, mut cols) = self.body(a)?;
            rename(&mut cols, 0)?;
            for c in &mut cols {
                if c.typ.ty == Ty::Unknown && c.typ.var == 0 {
                    c.typ = Typ::of(Ty::Text);
                }
            }
            self.ctes.push(Cte { name: name.clone(), id, cols: cols.clone(), open: true });
            let (step, scols) = self.body(b)?;
            if scols.len() != cols.len() {
                return Err(SqlError::new(0, "UNION 양쪽의 열 수가 다름"));
            }
            let mut fix = Vec::new();
            for (i, (c, s)) in cols.iter().zip(&scols).enumerate() {
                if self.d == Dialect::Postgres && c.typ.ty != s.typ.ty && c.typ.ty != Ty::Unknown && s.typ.ty != Ty::Unknown {
                    let fits = matches!((s.typ.ty, c.typ.ty), (Ty::Int, Ty::Big) | (Ty::Int | Ty::Big, Ty::Num) | (Ty::Char, Ty::Text) | (Ty::Date, Ty::Stamp));
                    if !fits {
                        return Err(SqlError::new(0, format!("재귀 WITH {name}의 {}번째 열: 시작 부분은 {}인데 전체로는 {} (CAST로 맞춰야 함)", i + 1, c.typ.name(), s.typ.name())));
                    }
                }
                fix.push(self.implicit(X::Col(0, i), s.typ, c.typ.ty, 0)?);
            }
            defs.push(Def { id, first, step: Some((Plan::Map(Box::new(step), fix), *all)) });
            if let Some(c) = self.ctes.last_mut() {
                c.open = false;
            }
        }
        let (p, cols) = match &q.body {
            Body::Select(s) => self.select(s, q)?,
            b => {
                let (p, cols) = self.body(b)?;
                self.tail(p, cols, q)?
            }
        };
        Ok((if defs.is_empty() { p } else { Plan::With(defs, Box::new(p)) }, cols))
    }

    fn body(&mut self, b: &Body) -> R<(Plan, Vec<Out>)> {
        match b {
            Body::Select(s) => {
                let q = Query { recursive: false, with: Vec::new(), body: Body::Values(Vec::new()), order: Vec::new(), siblings: false, offset: None, limit: None, ties: false };
                self.select(s, &q)
            }
            Body::Paren(q) => self.query(q),
            Body::Values(rows) => {
                self.scopes.push(Scope::default());
                let r = self.values(rows);
                self.scopes.pop();
                r
            }
            Body::Set(op, all, a, b) => {
                let (mut pa, mut ca) = self.body(a)?;
                let (mut pb, cb) = self.body(b)?;
                if ca.len() != cb.len() {
                    return Err(SqlError::new(0, format!("{} 양쪽의 열 수가 다름 ({}개와 {}개)", set_name(*op), ca.len(), cb.len())));
                }
                let (mut fa, mut fb, mut same) = (Vec::new(), Vec::new(), true);
                for (i, (x, y)) in ca.iter_mut().zip(&cb).enumerate() {
                    let what = format!("{}의 {}번째 열", set_name(*op), i + 1);
                    let t = self.common(&[x.typ, y.typ], &what, 0, false)?;
                    fa.push(self.implicit(X::Col(0, i), x.typ, t.ty, 0)?);
                    fb.push(self.implicit(X::Col(0, i), y.typ, t.ty, 0)?);
                    same &= fa[i] == X::Col(0, i) && fb[i] == X::Col(0, i);
                    x.typ = t;
                }
                if !same {
                    pa = Plan::Map(Box::new(pa), fa);
                    pb = Plan::Map(Box::new(pb), fb);
                }
                Ok((Plan::Set(*op, *all, Box::new(pa), Box::new(pb)), ca))
            }
        }
    }

    fn values(&mut self, rows: &[Vec<Ex>]) -> R<(Plan, Vec<Out>)> {
        let n = rows[0].len();
        let mut v: Vec<Vec<(X, Typ)>> = Vec::new();
        for r in rows {
            if r.len() != n {
                return Err(SqlError::new(r[0].at, "VALUES 줄마다 값의 수가 다름"));
            }
            v.push(r.iter().map(|e| self.ex(e)).collect::<R<_>>()?);
        }
        let mut cols = Vec::new();
        for c in 0..n {
            let ts: Vec<Typ> = v.iter().map(|r| r[c].1).collect();
            let t = self.common(&ts, "VALUES", rows[0][c].at, false)?;
            for r in &mut v {
                let (x, from) = r[c].clone();
                r[c] = (self.implicit(x, from, t.ty, 0)?, t);
            }
            cols.push(Out { name: format!("column{}", c + 1), named: false, typ: t });
        }
        Ok((Plan::Values(v.into_iter().map(|r| r.into_iter().map(|(x, _)| x).collect()).collect()), cols))
    }

    /// `ORDER BY` and limits over a query's own columns.
    fn tail(&mut self, mut p: Plan, cols: Vec<Out>, q: &Query) -> R<(Plan, Vec<Out>)> {
        if !q.order.is_empty() {
            let src = Src { name: String::new(), cols: cols.iter().map(|c| (c.name.clone(), c.typ)).collect(), off: 0, table: None };
            self.scopes.push(Scope { srcs: vec![src], ..Scope::default() });
            let mut keys = Vec::new();
            for s in &q.order {
                let x = match self.ordinal(&s.e, cols.len())? {
                    Some(i) => X::Col(0, i),
                    None => self.ex(&s.e)?.0,
                };
                keys.push(self.key(x, s));
            }
            self.scopes.pop();
            p = Plan::Sort(Box::new(p), keys);
        }
        let n = cols.len();
        p = self.limit(p, q, n)?;
        Ok((p, cols))
    }

    /// `ORDER BY 2`
    fn ordinal(&self, e: &Ex, n: usize) -> R<Option<usize>> {
        if let Expr::Num(t) = &e.k {
            return match t.parse::<usize>() {
                Ok(i) if i >= 1 && i <= n => Ok(Some(i - 1)),
                _ => Err(SqlError::new(e.at, format!("ORDER BY {t}: 그런 번호의 열이 없음"))),
            };
        }
        Ok(None)
    }

    fn key(&self, x: X, s: &Sort) -> Key {
        // Oracle and PostgreSQL put NULL above every value, MySQL below.
        let nulls_first = s.nulls_first.unwrap_or(if self.d == Dialect::Mysql { !s.desc } else { s.desc });
        Key { x, desc: s.desc, nulls_first }
    }

    pub(crate) fn keys(&mut self, v: &[Sort]) -> R<Vec<Key>> {
        let mut o = Vec::new();
        for s in v {
            let (x, t) = self.ex(&s.e)?;
            let x = if t.ty == Ty::Char { self.mk(F::Unpad, vec![x]) } else { x };
            o.push(self.key(x, s));
        }
        Ok(o)
    }

    fn limit(&mut self, p: Plan, q: &Query, visible: usize) -> R<Plan> {
        if q.offset.is_none() && q.limit.is_none() {
            return Ok(p);
        }
        self.scopes.push(Scope::default());
        let mut n = |e: &Option<Ex>| -> R<Option<X>> {
            let Some(e) = e else { return Ok(None) };
            let (x, t) = self.ex(e)?;
            if self.d == Dialect::Postgres && t.ty.is_text() {
                return Err(SqlError::new(e.at, "LIMIT·OFFSET에는 숫자가 와야 함"));
            }
            self.implicit(x, t, Ty::Num, e.at).map(Some)
        };
        let r = n(&q.offset).and_then(|o| Ok((o, n(&q.limit)?)));
        self.scopes.pop();
        let (o, l) = r?;
        Ok(Plan::Limit(Box::new(p), o, l, q.ties, visible))
    }

    // ---- FROM ----

    fn from(&mut self, f: &From) -> R<(Plan, Vec<Src>, usize)> {
        match f {
            From::Table(at, name, alias) => {
                let n = low(name);
                let alias = alias.as_deref().map_or(n.clone(), low);
                if let Some(c) = self.ctes.iter().rev().find(|c| c.name == n).cloned() {
                    if c.open {
                        self.reach = 0;
                    }
                    let w = c.cols.len();
                    let cols = c.cols.into_iter().map(|c| (c.name, c.typ)).collect();
                    return Ok((Plan::Cte(c.id), vec![Src { name: alias, cols, off: 0, table: None }], w));
                }
                if n == "dual" && self.d != Dialect::Postgres && self.s.find("dual").is_none() {
                    let cols = vec![("dummy".to_string(), Typ::of(Ty::Text))];
                    return Ok((Plan::Values(vec![vec![X::Const(Val::str("X"))]]), vec![Src { name: alias, cols, off: 0, table: None }], 1));
                }
                let t = self.table(*at, &n)?;
                let cols = self.table_cols(t);
                let w = cols.len();
                Ok((Plan::Scan(t), vec![Src { name: alias, cols, off: 0, table: Some(t) }], w))
            }
            From::Sub(at, q, alias, names, lateral) => {
                let own = if *lateral { None } else { self.scopes.pop() };
                let r = self.query(q);
                self.scopes.extend(own);
                let (p, mut cols) = r?;
                if names.len() > cols.len() || self.d == Dialect::Oracle && !names.is_empty() && names.len() != cols.len() {
                    return Err(SqlError::new(*at, "서브쿼리의 열보다 이름이 많음"));
                }
                if alias.is_none() && self.d == Dialect::Postgres {
                    self.note(*at, "FROM 안 서브쿼리에 별칭이 없음: PostgreSQL 15까지는 오류");
                }
                cols.iter_mut().zip(names).for_each(|(c, n)| c.name = low(n));
                let w = cols.len();
                let cols = cols.into_iter().map(|c| (c.name, c.typ)).collect();
                Ok((p, vec![Src { name: alias.as_deref().map(low).unwrap_or_default(), cols, off: 0, table: None }], w))
            }
            From::Call(at, name, args, alias, names) => self.table_fn(*at, name, args, alias, names),
            From::Join(kind, l, r, on) => {
                let (pl, mut srcs, wl) = self.from(l)?;
                let lateral = matches!(&**r, From::Sub(.., true) | From::Call(..));
                self.top().srcs = srcs.clone();
                let (pr, mut rs, wr) = self.from(r)?;
                rs.iter_mut().for_each(|s| s.off += wl);
                for s in &rs {
                    if !s.name.is_empty() && srcs.iter().any(|t| t.name == s.name) {
                        return Err(SqlError::new(0, format!("별칭 {}이(가) 두 번 쓰임", s.name)));
                    }
                }
                let split = srcs.len();
                srcs.append(&mut rs);
                self.top().srcs = srcs.clone();
                let on = match on {
                    On::None => X::Const(Val::Bool(true)),
                    On::Cond(e) => self.cond(e)?,
                    On::Using(_) | On::Natural => {
                        let names: Vec<String> = match on {
                            On::Using(v) => v.iter().map(|n| low(n)).collect(),
                            _ => {
                                let right: Vec<&String> = srcs[split..].iter().flat_map(|s| s.cols.iter().map(|c| &c.0)).collect();
                                srcs[..split].iter().flat_map(|s| s.cols.iter().map(|c| &c.0)).filter(|c| right.contains(c)).cloned().collect()
                            }
                        };
                        let mut all = Vec::new();
                        for n in names {
                            let find = |v: &[Src]| v.iter().find_map(|s| s.cols.iter().position(|c| c.0 == n).map(|i| (s.off + i, s.cols[i].1, s.table, i)));
                            let (Some(a), Some(b)) = (find(&srcs[..split]), find(&srcs[split..])) else {
                                return Err(SqlError::new(0, format!("USING ({n}): 양쪽에 모두 있는 열이 아님")));
                            };
                            for (_, _, t, i) in [&a, &b] {
                                if let Some(t) = t {
                                    self.sh.used.insert((*t, *i));
                                }
                            }
                            let (xa, xb) = (X::Col(0, a.0), X::Col(0, b.0));
                            let m = match kind {
                                Join::Inner | Join::Left => xa.clone(),
                                Join::Right => xb.clone(),
                                Join::Full => X::Coalesce(vec![xa.clone(), xb.clone()]),
                            };
                            self.top().merged.push((n, m, a.1));
                            all.push(self.compare(F::Eq, (xa, a.1), (xb, b.1), 0)?);
                        }
                        X::And(all)
                    }
                };
                Ok((Plan::Join { kind: *kind, l: Box::new(pl), r: Box::new(pr), on, lateral, wl, wr }, srcs, wl + wr))
            }
        }
    }

    fn table_fn(&mut self, at: usize, name: &str, args: &[Ex], alias: &Option<String>, names: &[String]) -> R<(Plan, Vec<Src>, usize)> {
        let n = low(name);
        if self.d == Dialect::Postgres && n == "generate_series" && (2..=3).contains(&args.len()) {
            let mut v: Vec<(X, Typ)> = args.iter().map(|e| self.ex(e)).collect::<R<_>>()?;
            let time = v[0].1.ty.is_time() || v[1].1.ty.is_time();
            let ty = if time { Ty::Stamp } else if v.iter().any(|a| a.1.ty == Ty::Num) { Ty::Num } else { Ty::Int };
            if time && v.len() < 3 {
                return Err(SqlError::new(at, "generate_series(timestamp, timestamp)에는 간격(interval)이 필요함"));
            }
            for (i, a) in v.iter_mut().enumerate() {
                let want = if time && i == 2 { Ty::Ivl } else { ty };
                *a = (self.implicit(a.0.clone(), a.1, want, at)?, Typ::of(want));
            }
            let step = if v.len() > 2 { v[2].0.clone() } else { X::Const(Val::int(1)) };
            let nm = alias.as_deref().map_or(n.clone(), low);
            let col = names.first().map_or(nm.clone(), |c| low(c));
            let src = Src { name: nm, cols: vec![(col, Typ::of(ty))], off: 0, table: None };
            return Ok((Plan::Series(v[0].0.clone(), v[1].0.clone(), step), vec![src], 1));
        }
        if self.d == Dialect::Postgres {
            // unnest(string_to_array(x, ',')) and string_to_table(x, ',')
            let split = match (n.as_str(), args) {
                ("string_to_table", [x, s]) => Some((x, s)),
                ("unnest", [e]) => match &e.k {
                    Expr::Func(f) if f.name == "string_to_array" && f.args.len() == 2 => Some((&f.args[0], &f.args[1])),
                    _ => None,
                },
                _ => None,
            };
            if let Some((x, s)) = split {
                let (x, tx) = self.ex(x)?;
                let (s, ts) = self.ex(s)?;
                let (x, s) = (self.implicit(x, tx, Ty::Text, at)?, self.implicit(s, ts, Ty::Text, at)?);
                let nm = alias.as_deref().map_or(n.clone(), low);
                let col = names.first().map_or(nm.clone(), |c| low(c));
                let src = Src { name: nm, cols: vec![(col, Typ::of(Ty::Text))], off: 0, table: None };
                return Ok((Plan::Split(x, s), vec![src], 1));
            }
        }
        Err(SqlError::no(at, format!("FROM에 온 함수 {name}은(는) 아직 검사하지 못함")))
    }

    /// Items of the comma list that an expression names, and those marked `(+)`.
    fn sides(&self, e: &Ex, srcs: &[Vec<Src>]) -> (BTreeSet<usize>, BTreeSet<usize>) {
        let (mut all, mut outer) = (BTreeSet::new(), BTreeSet::new());
        let find = |e: &Ex| -> Option<usize> {
            let Expr::Col(q, n, _) = &e.k else { return None };
            let n = low(n);
            srcs.iter().position(|v| {
                v.iter().any(|s| match q {
                    Some(q) => s.name == low(q),
                    None => s.cols.iter().any(|c| c.0 == n),
                })
            })
        };
        walk(e, &mut |x| {
            if let Expr::Outer(c) = &x.k {
                outer.extend(find(c));
            }
            all.extend(find(x));
        });
        (all, outer)
    }

    // ---- SELECT ----

    fn select(&mut self, s: &Select, q: &Query) -> R<(Plan, Vec<Out>)> {
        let n = self.scopes.len();
        self.scopes.push(Scope { windows: s.windows.clone(), ..Scope::default() });
        let r = self.select_in(s, q);
        self.scopes.truncate(n);
        r
    }

    fn select_in(&mut self, s: &Select, q: &Query) -> R<(Plan, Vec<Out>)> {
        // FROM
        let mut items: Vec<(Plan, Vec<Src>, usize, bool)> = Vec::new();
        let mut wide = 0;
        for f in &s.from {
            let lateral = matches!(f, From::Sub(.., true) | From::Call(..));
            if lateral {
                let seen: Vec<Src> = items.iter().flat_map(|i| i.1.clone()).collect();
                self.top().srcs = seen;
            }
            let (p, mut srcs, w) = self.from(f)?;
            srcs.iter_mut().for_each(|s| s.off += wide);
            wide += w;
            items.push((p, srcs, w, lateral));
        }
        for i in 0..items.len() {
            for s in &items[i].1 {
                if !s.name.is_empty() && items[..i].iter().any(|t| t.1.iter().any(|t| t.name == s.name)) {
                    return Err(SqlError::new(0, format!("별칭 {}이(가) 두 번 쓰임", s.name)));
                }
            }
        }
        let mut wheres = Vec::new();
        if let Some(e) = &s.filter {
            conj(e, &mut wheres);
        }
        let mut plan;
        let marked = wheres.iter().any(|e| mentions(e, &|x| matches!(x.k, Expr::Outer(_))));
        if marked {
            plan = self.outer_joins(&mut items, &mut wheres)?;
        } else {
            plan = None;
            let mut wl = 0;
            for (p, _, w, lateral) in items.iter_mut() {
                let r = core::mem::replace(p, Plan::One);
                plan = Some(match plan {
                    None => r,
                    Some(l) => Plan::Join { kind: Join::Inner, l: Box::new(l), r: Box::new(r), on: X::Const(Val::Bool(true)), lateral: *lateral, wl, wr: *w },
                });
                wl += *w;
            }
        }
        self.top().srcs = items.iter().flat_map(|i| i.1.clone()).collect();
        let mut plan = plan.unwrap_or(Plan::One);
        let mut width = wide;

        // WHERE, ROWNUM limits, CONNECT BY
        let mut limit: Option<X> = None;
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for e in wheres {
            if self.d == Dialect::Oracle && mentions(e, &|x| is_word(x, "rownum")) {
                let Some(l) = self.rownum_limit(e)? else {
                    return Err(SqlError::no(e.at, "ROWNUM은 'ROWNUM <= n' 모양의 조건만 검사할 수 있음"));
                };
                limit = Some(match limit {
                    None => l,
                    Some(m) => self.mk(F::Least, vec![l, m]),
                });
                continue;
            }
            // With CONNECT BY, joins come before the tree and other conditions after it.
            let tree = s.connect.is_some() && {
                let sides: Vec<Vec<Src>> = items.iter().map(|i| i.1.clone()).collect();
                items.len() < 2 || self.sides(e, &sides).0.len() < 2
            };
            if tree { after.push(e) } else { before.push(e) }
        }
        plan = self.filter(plan, &before)?;
        if let Some((nocycle, cond)) = &s.connect {
            (plan, width) = self.tree(plan, width, s, q, *nocycle, cond)?;
        }
        plan = self.filter(plan, &after)?;
        if let Some(l) = limit {
            plan = Plan::Limit(Box::new(plan), None, Some(l), false, width);
        }
        let uses = |w: &str| -> bool {
            let f = |x: &Ex| is_word(x, w);
            s.items.iter().any(|i| matches!(i, Item::Expr(e, _) if mentions(e, &f)))
                || s.having.iter().any(|e| mentions(e, &f))
                || s.group.iter().any(|g| matches!(g, Group::By(e) if mentions(e, &f)))
                || q.order.iter().any(|o| mentions(&o.e, &f))
        };
        if self.d == Dialect::Oracle && uses("rownum") {
            plan = Plan::Number(Box::new(plan));
            self.top().pseudo.push(("rownum".into(), width));
            width += 1;
        }

        // GROUP BY
        let is_agg = |e: &Ex| mentions(e, &|x| matches!(&x.k, Expr::Func(f) if f.over.is_none() && crate::expr::aggregate(&f.name, self.d).is_some()));
        let grouped = !s.group.is_empty()
            || s.having.is_some()
            || s.items.iter().any(|i| matches!(i, Item::Expr(e, _) if is_agg(e)))
            || q.order.iter().any(|o| is_agg(&o.e));
        let mut sets: Vec<Vec<bool>> = Vec::new();
        if grouped {
            let (keys, st) = self.group_keys(s)?;
            sets = st;
            self.top().post = Some(Post { keys, ..Post::default() });
        }

        // Select list, HAVING, ORDER BY
        self.top().wins = Some(Vec::new());
        if self.top().tree.is_some() {
            self.top().tree = Some(TreeCols { base: width, items: Vec::new() });
        }
        let mut cols: Vec<(X, Out)> = Vec::new();
        for i in &s.items {
            match i {
                Item::Star(at, qual) => self.star(*at, qual.as_deref(), &mut cols)?,
                Item::Expr(e, alias) => {
                    let (x, t) = self.ex(e)?;
                    let (name, named) = match (alias, &e.k) {
                        (Some((a, _)), _) => (low(a), true),
                        (None, Expr::Col(_, n, _)) => (low(n), true),
                        (None, Expr::Func(f)) => (f.name.clone(), false),
                        _ => ("?column?".to_string(), false),
                    };
                    cols.push((x, Out { name, named, typ: t }));
                }
            }
        }
        let having = match &s.having {
            Some(e) => Some(self.cond(e)?),
            None => None,
        };
        let on: Vec<X> = s.distinct_on.iter().map(|e| self.ex(e).map(|x| x.0)).collect::<R<_>>()?;
        let vis = cols.len();
        let mut hidden: Vec<X> = Vec::new();
        let mut keys: Vec<Key> = Vec::new();
        if !q.siblings {
            for o in &q.order {
                let at = o.e.at;
                let x = if let Some(i) = self.ordinal(&o.e, vis)? {
                    i
                } else {
                    // An output name wins over a column when it stands alone.
                    let by_name = match &o.e.k {
                        Expr::Col(None, n, _) => cols.iter().position(|c| c.1.named && c.1.name == low(n)),
                        _ => None,
                    };
                    match by_name {
                        Some(i) => i,
                        None => {
                            let x = self.order_ex(&o.e, s, &cols)?;
                            match cols.iter().position(|c| c.0 == x) {
                                Some(i) => i,
                                None if s.distinct => {
                                    return Err(SqlError::new(at, "SELECT DISTINCT에서는 ORDER BY 식이 SELECT 목록에 있어야 함"));
                                }
                                None => {
                                    hidden.push(x);
                                    vis + hidden.len() - 1
                                }
                            }
                        }
                    }
                };
                let t = cols.get(x).map(|c| c.1.typ.ty);
                let kx = X::Col(0, x);
                let kx = if t == Some(Ty::Char) { self.mk(F::Unpad, vec![kx]) } else { kx };
                keys.push(self.key(kx, o));
            }
        }
        let on_at: Vec<usize> = on
            .into_iter()
            .map(|x| match cols.iter().position(|c| c.0 == x) {
                Some(i) => i,
                None => match hidden.iter().position(|h| *h == x) {
                    Some(i) => vis + i,
                    None => {
                        hidden.push(x);
                        vis + hidden.len() - 1
                    }
                },
            })
            .collect();

        // Put it together.
        let sc = self.top().clone();
        if let Some(t) = sc.tree.filter(|t| !t.items.is_empty()) {
            if let Some(tree) = find_tree(&mut plan) {
                for (k, x, _) in t.items {
                    match k {
                        TreeCol::Root => tree.roots.push(x),
                        TreeCol::Path(sep) => tree.paths.push((x, sep)),
                        TreeCol::Prior => tree.priors.push(x),
                    }
                }
            }
        }
        if let Some(p) = sc.post {
            width = p.keys.len() + p.aggs.len();
            let ks = p.keys.into_iter().map(|k| k.0).collect();
            plan = Plan::Group { input: Box::new(plan), keys: ks, sets, aggs: p.aggs, whole: s.group.is_empty(), d: self.d };
        }
        if let Some(h) = having {
            plan = Plan::Filter(Box::new(plan), h);
        }
        let mut list: Vec<X> = cols.iter().map(|c| c.0.clone()).chain(hidden).collect();
        let wins = sc.wins.unwrap_or_default();
        if !wins.is_empty() {
            plan = Plan::Window(Box::new(plan), wins);
            for x in &mut list {
                x.rewrite(&mut |x| {
                    if let X::Win(i) = x {
                        *x = X::Col(0, width + *i);
                    }
                });
            }
        }
        let extra = list.len() - vis;
        plan = Plan::Map(Box::new(plan), list);
        if s.distinct {
            plan = Plan::Distinct(Box::new(plan), vis);
        }
        if !keys.is_empty() {
            plan = Plan::Sort(Box::new(plan), keys);
        }
        if !on_at.is_empty() {
            plan = Plan::DistinctOn(Box::new(plan), on_at);
        }
        plan = self.limit(plan, q, vis)?;
        if extra > 0 {
            plan = Plan::Cut(Box::new(plan), vis);
        }
        Ok((plan, cols.into_iter().map(|c| c.1).collect()))
    }

    /// An `ORDER BY` expression; Oracle lets output names stand inside it.
    fn order_ex(&mut self, e: &Ex, s: &Select, cols: &[(X, Out)]) -> R<X> {
        match self.ex(e) {
            Ok((x, t)) => Ok(if t.ty == Ty::Char { self.mk(F::Unpad, vec![x]) } else { x }),
            Err(err) if self.d == Dialect::Oracle && !err.unsupported => {
                let mut e2 = e.clone();
                let mut hit = false;
                replace(&mut e2, &mut |x| {
                    if let Expr::Col(None, n, _) = &x.k {
                        let n = low(n);
                        let i = s.items.iter().find_map(|i| match i {
                            Item::Expr(e, Some((a, _))) if low(a) == n => Some(e.clone()),
                            _ => None,
                        });
                        if let Some(i) = i {
                            hit = true;
                            *x = i;
                        }
                    }
                });
                let _ = cols;
                if hit { self.ex(&e2).map(|x| x.0) } else { Err(err) }
            }
            Err(err) => Err(err),
        }
    }

    fn filter(&mut self, p: Plan, v: &[&Ex]) -> R<Plan> {
        if v.is_empty() {
            return Ok(p);
        }
        let mut c = v.iter().map(|e| self.cond(e)).collect::<R<Vec<X>>>()?;
        let c = if c.len() == 1 { c.remove(0) } else { X::And(c) };
        Ok(Plan::Filter(Box::new(p), c))
    }

    /// `ROWNUM <= e` and its kin as a row count.
    fn rownum_limit(&mut self, e: &Ex) -> R<Option<X>> {
        let (op, r) = match &e.k {
            Expr::Bin(op, a, b) if is_word(a, "rownum") => (*op, &**b),
            Expr::Bin(op, a, b) if is_word(b, "rownum") => {
                let flip = match *op {
                    "<" => ">",
                    "<=" => ">=",
                    ">" => "<",
                    ">=" => "<=",
                    o => o,
                };
                (flip, &**a)
            }
            Expr::Between(x, a, b, false) if is_word(x, "rownum") => {
                // From 1 on it is a limit; from later on nothing ever qualifies.
                let (a, ta) = self.ex(a)?;
                let a = self.implicit(a, ta, Ty::Num, e.at)?;
                let (b, tb) = self.ex(b)?;
                let b = self.implicit(b, tb, Ty::Num, e.at)?;
                let ok = self.mk(F::Le, vec![a, X::Const(Val::int(1))]);
                let n = self.mk(F::Floor, vec![b]);
                return Ok(Some(X::Case(vec![(ok, n)], Box::new(X::Const(Val::int(0))))));
            }
            _ => return Ok(None),
        };
        if mentions(r, &|x| matches!(x.k, Expr::Col(..))) {
            return Ok(None);
        }
        let (x, t) = self.ex(r)?;
        let x = self.implicit(x, t, Ty::Num, r.at)?;
        let one = X::Const(Val::int(1));
        Ok(Some(match op {
            "<=" => self.mk(F::Floor, vec![x]),
            "<" => {
                let c = self.mk(F::Ceil, vec![x]);
                self.mk(F::Sub, vec![c, one])
            }
            "=" => {
                let c = self.mk(F::Eq, vec![x, one.clone()]);
                X::Case(vec![(c, one)], Box::new(X::Const(Val::int(0))))
            }
            // The first row has number 1, so nothing is ever greater.
            ">" | ">=" => {
                let c = self.mk(if op == ">" { F::Lt } else { F::Le }, vec![x, one]);
                X::Case(vec![(c, X::Const(Val::int(1_000_000)))], Box::new(X::Const(Val::int(0))))
            }
            _ => return Ok(None),
        }))
    }

    /// Oracle's `(+)`: the marked table is joined last, on the marked conditions.
    fn outer_joins(&mut self, items: &mut [(Plan, Vec<Src>, usize, bool)], wheres: &mut Vec<&Ex>) -> R<Option<Plan>> {
        let srcs: Vec<Vec<Src>> = items.iter().map(|i| i.1.clone()).collect();
        let mut on: Vec<Vec<&Ex>> = vec![Vec::new(); items.len()];
        let mut need: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); items.len()];
        let mut rest = Vec::new();
        for e in wheres.drain(..) {
            let (all, outer) = self.sides(e, &srcs);
            match outer.len() {
                0 => rest.push(e),
                1 => {
                    let t = *outer.iter().next().expect("one");
                    need[t].extend(all.iter().filter(|x| **x != t));
                    on[t].push(e);
                }
                _ => return Err(SqlError::new(e.at, "한 조건의 양쪽에 (+)가 있음 (ORA-01468)")),
            }
        }
        *wheres = rest;
        let mut order: Vec<usize> = (0..items.len()).filter(|i| on[*i].is_empty()).collect();
        while order.len() < items.len() {
            let next = (0..items.len()).find(|i| !order.contains(i) && need[*i].iter().all(|n| order.contains(n)));
            match next {
                Some(i) => order.push(i),
                None => return Err(SqlError::new(0, "(+)로 이은 표가 서로를 가리킴 (ORA-01416)")),
            }
        }
        // Columns follow the order of joining.
        let mut off = 0;
        for &i in &order {
            let was = items[i].1.first().map_or(0, |s| s.off);
            items[i].1.iter_mut().for_each(|s| s.off = s.off - was + off);
            off += items[i].2;
        }
        let mut plan: Option<Plan> = None;
        let mut wl = 0;
        let mut seen: Vec<Src> = Vec::new();
        for i in order {
            let r = core::mem::replace(&mut items[i].0, Plan::One);
            seen.extend(items[i].1.clone());
            self.top().srcs = seen.clone();
            let cond = if on[i].is_empty() {
                X::Const(Val::Bool(true))
            } else {
                X::And(on[i].iter().map(|e| self.cond(e)).collect::<R<_>>()?)
            };
            let kind = if on[i].is_empty() { Join::Inner } else { Join::Left };
            plan = Some(match plan {
                None => r,
                Some(l) => Plan::Join { kind, l: Box::new(l), r: Box::new(r), on: cond, lateral: items[i].3, wl, wr: items[i].2 },
            });
            wl += items[i].2;
        }
        Ok(plan)
    }

    fn tree(&mut self, p: Plan, width: usize, s: &Select, q: &Query, nocycle: bool, cond: &Ex) -> R<(Plan, usize)> {
        if self.d != Dialect::Oracle {
            return Err(SqlError::new(cond.at, "CONNECT BY는 오라클에만 있음"));
        }
        let start = match &s.start {
            Some(e) => Some(self.cond(e)?),
            None => None,
        };
        let prior = mentions(cond, &|x| matches!(x.k, Expr::Un("PRIOR", _)));
        self.top().parent = Some(width);
        self.top().pseudo.push(("level".into(), 2 * width));
        let c = self.cond(cond);
        self.top().parent = None;
        self.top().pseudo.clear();
        let siblings = if q.siblings { self.keys(&q.order)? } else { Vec::new() };
        for (i, n) in ["level", "connect_by_isleaf", "connect_by_iscycle"].into_iter().enumerate() {
            self.top().pseudo.push((n.into(), width + i));
        }
        self.top().tree = Some(TreeCols::default());
        let t = Tree { start, cond: c?, nocycle, prior, siblings, roots: Vec::new(), paths: Vec::new(), priors: Vec::new(), width };
        Ok((Plan::Tree(Box::new(p), Box::new(t)), width + 3))
    }

    /// Keys and grouping sets.
    #[allow(clippy::type_complexity)]
    fn group_keys(&mut self, s: &Select) -> R<(Vec<(X, Typ)>, Vec<Vec<bool>>)> {
        let mut keys: Vec<(X, Typ)> = Vec::new();
        let mut sets: Vec<BTreeSet<usize>> = vec![BTreeSet::new()];
        for g in &s.group {
            let mut one = |b: &mut Self, e: &Ex| -> R<usize> {
                let e = b.group_target(e, s)?;
                let (x, t) = b.ex(&e)?;
                let x = if t.ty == Ty::Char { b.mk(F::Unpad, vec![x]) } else { x };
                Ok(match keys.iter().position(|k| k.0 == x) {
                    Some(i) => i,
                    None => {
                        keys.push((x, t));
                        keys.len() - 1
                    }
                })
            };
            let lists = |v: &Vec<Vec<Ex>>, b: &mut Self, one: &mut dyn FnMut(&mut Self, &Ex) -> R<usize>| -> R<Vec<BTreeSet<usize>>> {
                v.iter().map(|l| l.iter().map(|e| one(b, e)).collect::<R<BTreeSet<usize>>>()).collect()
            };
            let mine: Vec<BTreeSet<usize>> = match g {
                Group::By(Ex { k: Expr::Row(v), .. }) => vec![v.iter().map(|e| one(self, e)).collect::<R<_>>()?],
                Group::By(e) => vec![[one(self, e)?].into()],
                Group::Rollup(v) => {
                    let v = lists(v, self, &mut one)?;
                    (0..=v.len()).rev().map(|n| v[..n].iter().flatten().copied().collect()).collect()
                }
                Group::Cube(v) => {
                    let v = lists(v, self, &mut one)?;
                    if v.len() > 6 {
                        return Err(SqlError::no(s.at, "CUBE의 묶음이 너무 많음"));
                    }
                    (0..1usize << v.len()).map(|m| v.iter().enumerate().filter(|(i, _)| m >> i & 1 == 0).flat_map(|(_, s)| s).copied().collect()).collect()
                }
                Group::Sets(v) => lists(v, self, &mut one)?,
            };
            sets = sets.iter().flat_map(|a| mine.iter().map(move |b| a.union(b).copied().collect())).collect();
        }
        let n = keys.len();
        Ok((keys, sets.into_iter().map(|s| (0..n).map(|i| s.contains(&i)).collect()).collect()))
    }

    /// `GROUP BY 1` and `GROUP BY alias` outside Oracle.
    fn group_target(&mut self, e: &Ex, s: &Select) -> R<Ex> {
        if self.d == Dialect::Oracle {
            return Ok(e.clone());
        }
        match &e.k {
            Expr::Num(n) => match n.parse::<usize>().ok().and_then(|n| s.items.get(n.wrapping_sub(1))) {
                Some(Item::Expr(e, _)) => Ok(e.clone()),
                Some(Item::Star(at, _)) => Err(SqlError::no(*at, "GROUP BY 번호가 * 안을 가리킴")),
                None => Err(SqlError::new(e.at, format!("GROUP BY {n}: 그런 번호의 열이 없음"))),
            },
            Expr::Col(None, n, _) => {
                let n = low(n);
                let known = self.top().srcs.iter().any(|s| s.cols.iter().any(|c| c.0 == n));
                let by = s.items.iter().find_map(|i| match i {
                    Item::Expr(e, Some((a, _))) if low(a) == n => Some(e.clone()),
                    _ => None,
                });
                Ok(match by {
                    Some(x) if !known => x,
                    _ => e.clone(),
                })
            }
            _ => Ok(e.clone()),
        }
    }

    fn star(&mut self, at: usize, qual: Option<&str>, cols: &mut Vec<(X, Out)>) -> R<()> {
        let sc = self.top().clone();
        let q = qual.map(low);
        if let Some(q) = &q {
            if !sc.srcs.iter().any(|s| s.name == *q) {
                return Err(SqlError::new(at, format!("{q}.*: 그런 표나 별칭이 없음")));
            }
        }
        if sc.srcs.is_empty() {
            return Err(SqlError::new(at, "FROM 없이 *를 쓸 수 없음"));
        }
        let mut names: Vec<(Option<String>, String)> = Vec::new();
        if q.is_none() {
            names.extend(sc.merged.iter().map(|m| (None, m.0.clone())));
        }
        for s in sc.srcs.iter().filter(|s| q.as_ref().is_none_or(|q| s.name == *q)) {
            if let Some(t) = s.table {
                if self.s.tables[t].guessed {
                    self.note(at, format!("표 {}의 정의가 없어 *에 든 열을 다 알 수 없음", self.s.tables[t].name));
                }
            }
            for (i, c) in s.cols.iter().enumerate() {
                if q.is_none() && sc.merged.iter().any(|m| m.0 == c.0) {
                    continue;
                }
                if let Some(t) = s.table {
                    self.sh.used.insert((t, i));
                }
                let x = X::Col(0, s.off + i);
                let x = self.settle(at, x, c.1, 0, &c.0)?;
                cols.push((x.0, Out { name: c.0.clone(), named: true, typ: x.1 }));
            }
        }
        let mut front = Vec::new();
        for (_, n) in names {
            let e = Ex { at, k: Expr::Col(None, n.clone(), true) };
            let (x, t) = self.ex(&e)?;
            front.push((x, Out { name: n, named: true, typ: t }));
        }
        if !front.is_empty() {
            let rest = core::mem::take(cols);
            front.extend(rest);
            *cols = front;
        }
        Ok(())
    }

    /// A subquery: its plan, its columns, and whether it names nothing outside.
    pub(crate) fn sub(&mut self, q: &Query) -> R<(Plan, Vec<Out>, bool)> {
        let was = core::mem::replace(&mut self.reach, usize::MAX);
        let n = self.scopes.len();
        let r = self.query(q);
        let closed = self.reach >= n;
        self.reach = self.reach.min(was);
        r.map(|(p, c)| (p, c, closed))
    }
}

/// The `CONNECT BY` node of this query (below filters and limits only).
fn find_tree(p: &mut Plan) -> Option<&mut Tree> {
    match p {
        Plan::Tree(_, t) => Some(t),
        Plan::Filter(p, _) | Plan::Limit(p, ..) | Plan::Number(p) => find_tree(p),
        _ => None,
    }
}

fn set_name(op: SetOp) -> &'static str {
    match op {
        SetOp::Union => "UNION",
        SetOp::Intersect => "INTERSECT",
        SetOp::Except => "EXCEPT(MINUS)",
    }
}

/// Rewrite an expression top-down; replaced parts are not entered.
fn replace(e: &mut Ex, f: &mut dyn FnMut(&mut Ex)) {
    let before = e.clone();
    f(e);
    if *e != before {
        return;
    }
    match &mut e.k {
        Expr::Un(_, x) | Expr::Is(x, ..) | Expr::Cast(x, _) | Expr::Extract(_, x) => replace(x, f),
        Expr::Bin(_, a, b) | Expr::Distinct(a, b, _) => {
            replace(a, f);
            replace(b, f);
        }
        Expr::Func(c) => c.args.iter_mut().for_each(|x| replace(x, f)),
        Expr::Case(x, w, z) => {
            if let Some(x) = x {
                replace(x, f);
            }
            for (a, b) in w {
                replace(a, f);
                replace(b, f);
            }
            if let Some(z) = z {
                replace(z, f);
            }
        }
        _ => {}
    }
}
