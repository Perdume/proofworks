//! The syntax tree shared by the dialects.

/// An expression and the byte offset it starts at.
#[derive(Clone, Debug, PartialEq)]
pub struct Ex {
    /// Offset in the SQL text.
    pub at: usize,
    /// The expression.
    pub k: Expr,
}

/// Expressions.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    /// `NULL`
    Null,
    /// A number as written.
    Num(String),
    /// A string literal.
    Str(String),
    /// `TRUE` / `FALSE`
    Bool(bool),
    /// `DATE '..'`, `TIMESTAMP '..'`: the type word and the text.
    Typed(String, String),
    /// `INTERVAL` amount and unit (`None`: PostgreSQL's all-in-one text).
    Interval(Box<Ex>, Option<String>),
    /// A bind parameter.
    Param(String),
    /// A column: qualifier and name as written, and whether the name was quoted.
    Col(Option<String>, String, bool),
    /// Oracle's `col(+)`.
    Outer(Box<Ex>),
    /// `-x`, `+x`, `NOT x`, `PRIOR x`, `CONNECT_BY_ROOT x`
    Un(&'static str, Box<Ex>),
    /// `a op b`
    Bin(&'static str, Box<Ex>, Box<Ex>),
    /// `x IS [NOT] NULL|TRUE|FALSE|UNKNOWN`
    Is(Box<Ex>, &'static str, bool),
    /// `a IS [NOT] DISTINCT FROM b`: the flag is `NOT`.
    Distinct(Box<Ex>, Box<Ex>, bool),
    /// `x [NOT] BETWEEN a AND b`
    Between(Box<Ex>, Box<Ex>, Box<Ex>, bool),
    /// `x [NOT] IN (list)`
    InList(Box<Ex>, Vec<Ex>, bool),
    /// `x [NOT] IN (query)`
    InQuery(Box<Ex>, Box<Query>, bool),
    /// `EXISTS (query)`
    Exists(Box<Query>),
    /// `x op ANY|ALL (query)`: the flag is `ALL`.
    Quant(Box<Ex>, &'static str, bool, Box<Query>),
    /// `x op ANY|ALL (list)`
    QuantList(Box<Ex>, &'static str, bool, Vec<Ex>),
    /// `x [NOT] [I]LIKE p [ESCAPE e]`
    Like { x: Box<Ex>, p: Box<Ex>, esc: Option<Box<Ex>>, neg: bool, ci: bool },
    /// `CASE [x] WHEN .. THEN .. ELSE .. END`
    Case(Option<Box<Ex>>, Vec<(Ex, Ex)>, Option<Box<Ex>>),
    /// `CAST(x AS type)` and `x::type`
    Cast(Box<Ex>, TypeName),
    /// `EXTRACT(field FROM x)`
    Extract(String, Box<Ex>),
    /// A function, an aggregate or a window function.
    Func(Box<Func>),
    /// `(query)` as a value.
    Scalar(Box<Query>),
    /// `(a, b, ..)`
    Row(Vec<Ex>),
}

/// A type as written: name, arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct TypeName {
    /// Lower-case name (`varchar`, `double precision`).
    pub name: String,
    /// `(10,2)`
    pub args: Vec<i64>,
}

/// A call.
#[derive(Clone, Debug, PartialEq)]
pub struct Func {
    /// Lower-case name.
    pub name: String,
    /// Arguments.
    pub args: Vec<Ex>,
    /// `f(*)`
    pub star: bool,
    /// `f(DISTINCT x)`
    pub distinct: bool,
    /// `ORDER BY` inside the call, or `WITHIN GROUP (ORDER BY ..)`.
    pub order: Vec<Sort>,
    /// `FILTER (WHERE ..)`
    pub filter: Option<Ex>,
    /// Oracle's `KEEP (DENSE_RANK FIRST|LAST ORDER BY ..)`: `true` is `LAST`.
    pub keep: Option<(bool, Vec<Sort>)>,
    /// `OVER (..)`
    pub over: Option<Window>,
    /// `IGNORE NULLS`
    pub ignore_nulls: bool,
}

/// `OVER (PARTITION BY .. ORDER BY .. frame)`
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Window {
    /// A window named in the `WINDOW` clause.
    pub name: Option<String>,
    /// `PARTITION BY`
    pub part: Vec<Ex>,
    /// `ORDER BY`
    pub order: Vec<Sort>,
    /// `ROWS` (`true`) or `RANGE`, from, to.
    pub frame: Option<(bool, Bound, Bound)>,
}

/// A window frame's end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bound {
    /// `UNBOUNDED PRECEDING`
    First,
    /// `n PRECEDING` (negative), `CURRENT ROW` (0), `n FOLLOWING`
    Off(i64),
    /// `UNBOUNDED FOLLOWING`
    Last,
}

/// One `ORDER BY` item.
#[derive(Clone, Debug, PartialEq)]
pub struct Sort {
    /// The key.
    pub e: Ex,
    /// `DESC`
    pub desc: bool,
    /// `NULLS FIRST` (`true`) / `NULLS LAST`
    pub nulls_first: Option<bool>,
}

/// A query with its `WITH`, `ORDER BY` and row limit.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    /// `WITH RECURSIVE` (Oracle recurses without the word).
    pub recursive: bool,
    /// `WITH` queries: name, columns, query.
    pub with: Vec<(String, Vec<String>, Query)>,
    /// The rows.
    pub body: Body,
    /// `ORDER BY`
    pub order: Vec<Sort>,
    /// `ORDER SIBLINGS BY`
    pub siblings: bool,
    /// `OFFSET`
    pub offset: Option<Ex>,
    /// `LIMIT` / `FETCH FIRST n`
    pub limit: Option<Ex>,
    /// `WITH TIES`
    pub ties: bool,
}

/// Where a query's rows come from.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// `SELECT ..`
    Select(Box<Select>),
    /// `a UNION|INTERSECT|EXCEPT [ALL] b`
    Set(SetOp, bool, Box<Body>, Box<Body>),
    /// `VALUES (..), (..)`
    Values(Vec<Vec<Ex>>),
    /// `(query)`
    Paren(Box<Query>),
}

/// Set operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetOp {
    /// `UNION`
    Union,
    /// `INTERSECT`
    Intersect,
    /// `EXCEPT` / `MINUS`
    Except,
}

/// `SELECT`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Select {
    /// Offset of the `SELECT` word.
    pub at: usize,
    /// `DISTINCT`
    pub distinct: bool,
    /// PostgreSQL's `DISTINCT ON (..)`
    pub distinct_on: Vec<Ex>,
    /// The select list.
    pub items: Vec<Item>,
    /// `FROM`, comma by comma.
    pub from: Vec<From>,
    /// `WHERE`
    pub filter: Option<Ex>,
    /// `START WITH`
    pub start: Option<Ex>,
    /// `CONNECT BY`: `NOCYCLE` and the condition.
    pub connect: Option<(bool, Ex)>,
    /// `GROUP BY`: grouping sets are expanded by the binder.
    pub group: Vec<Group>,
    /// `HAVING`
    pub having: Option<Ex>,
    /// `WINDOW name AS (..)`
    pub windows: Vec<(String, Window)>,
}

/// A `GROUP BY` item.
#[derive(Clone, Debug, PartialEq)]
pub enum Group {
    /// An expression.
    By(Ex),
    /// `ROLLUP (..)`: each entry may be a list.
    Rollup(Vec<Vec<Ex>>),
    /// `CUBE (..)`
    Cube(Vec<Vec<Ex>>),
    /// `GROUPING SETS (..)`
    Sets(Vec<Vec<Ex>>),
}

/// A select list item.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// `*` or `t.*`
    Star(usize, Option<String>),
    /// An expression and its name (as written, quoted or not).
    Expr(Ex, Option<(String, bool)>),
}

/// A `FROM` item.
#[derive(Clone, Debug, PartialEq)]
pub enum From {
    /// A table (its last name) and its alias.
    Table(usize, String, Option<String>),
    /// `(query) alias (cols)`; the flag is `LATERAL`.
    Sub(usize, Box<Query>, Option<String>, Vec<String>, bool),
    /// `f(..) alias (cols)`
    Call(usize, String, Vec<Ex>, Option<String>, Vec<String>),
    /// A join.
    Join(Join, Box<From>, Box<From>, On),
}

/// Join kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// `INNER`, `CROSS`
    Inner,
    /// `LEFT`
    Left,
    /// `RIGHT`
    Right,
    /// `FULL`
    Full,
}

/// A join's condition.
#[derive(Clone, Debug, PartialEq)]
pub enum On {
    /// `CROSS JOIN`
    None,
    /// `ON ..`
    Cond(Ex),
    /// `USING (..)`
    Using(Vec<String>),
    /// `NATURAL`
    Natural,
}

/// A statement.
#[derive(Clone, Debug, PartialEq)]
pub enum Stmt {
    /// A query.
    Query(Query),
    /// `INSERT INTO table (cols) source`
    Insert { at: usize, table: String, cols: Vec<String>, source: Box<Query>, conflict: Option<Conflict> },
    /// `UPDATE table alias SET .. FROM .. WHERE ..`
    Update { at: usize, table: String, alias: Option<String>, sets: Vec<(Vec<String>, Ex)>, from: Vec<From>, filter: Option<Ex> },
    /// `DELETE FROM table alias USING .. WHERE ..`
    Delete { at: usize, table: String, alias: Option<String>, using: Vec<From>, filter: Option<Ex> },
    /// `MERGE INTO`
    Merge(Box<Merge>),
}

/// `ON CONFLICT` / `ON DUPLICATE KEY UPDATE`
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    /// The key columns (`None`: any unique key).
    pub cols: Option<Vec<String>>,
    /// `DO UPDATE SET` (empty: `DO NOTHING`)
    pub sets: Vec<(Vec<String>, Ex)>,
    /// `DO UPDATE .. WHERE`
    pub filter: Option<Ex>,
}

/// `MERGE INTO table USING source ON cond ..`
#[derive(Clone, Debug, PartialEq)]
pub struct Merge {
    /// Offset of the statement.
    pub at: usize,
    /// The table changed.
    pub table: String,
    /// Its alias.
    pub alias: Option<String>,
    /// `USING`
    pub source: From,
    /// `ON`
    pub on: Ex,
    /// The branches in order.
    pub whens: Vec<When>,
}

/// A `WHEN [NOT] MATCHED [AND cond] THEN ..` branch.
#[derive(Clone, Debug, PartialEq)]
pub struct When {
    /// `MATCHED`
    pub matched: bool,
    /// `AND cond`, or Oracle's trailing `WHERE`.
    pub cond: Option<Ex>,
    /// What to do.
    pub act: Act,
}

/// What a `MERGE` branch does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// `UPDATE SET ..`, and Oracle's `DELETE WHERE ..` on the updated row.
    Update(Vec<(Vec<String>, Ex)>, Option<Ex>),
    /// `DELETE`
    Delete,
    /// `INSERT (cols) VALUES (..)`
    Insert(Vec<String>, Vec<Ex>),
    /// `DO NOTHING`
    Nothing,
}

/// Visit an expression and its parts, subqueries excluded.
pub fn walk(e: &Ex, f: &mut dyn FnMut(&Ex)) {
    f(e);
    let mut all = |v: &[&Ex]| v.iter().for_each(|x| walk(x, f));
    match &e.k {
        Expr::Null | Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Typed(..) | Expr::Param(_) | Expr::Col(..) | Expr::Exists(_) | Expr::Scalar(_) => {}
        Expr::Interval(x, _) | Expr::Outer(x) | Expr::Un(_, x) | Expr::Is(x, ..) | Expr::InQuery(x, ..) | Expr::Quant(x, ..) | Expr::Cast(x, _) | Expr::Extract(_, x) => all(&[x]),
        Expr::Bin(_, a, b) | Expr::Distinct(a, b, _) => all(&[a, b]),
        Expr::Between(a, b, c, _) => all(&[a, b, c]),
        Expr::InList(x, v, _) | Expr::QuantList(x, _, _, v) => {
            all(&[x]);
            v.iter().for_each(|x| walk(x, f));
        }
        Expr::Like { x, p, esc, .. } => {
            all(&[x, p]);
            if let Some(e) = esc {
                walk(e, f);
            }
        }
        Expr::Case(x, w, z) => {
            if let Some(x) = x {
                walk(x, f);
            }
            for (a, b) in w {
                walk(a, f);
                walk(b, f);
            }
            if let Some(z) = z {
                walk(z, f);
            }
        }
        Expr::Func(c) => {
            c.args.iter().for_each(|x| walk(x, f));
            c.order.iter().for_each(|s| walk(&s.e, f));
            if let Some(x) = &c.filter {
                walk(x, f);
            }
            if let Some((_, k)) = &c.keep {
                k.iter().for_each(|s| walk(&s.e, f));
            }
            if let Some(w) = &c.over {
                w.part.iter().for_each(|x| walk(x, f));
                w.order.iter().for_each(|s| walk(&s.e, f));
            }
        }
        Expr::Row(v) => v.iter().for_each(|x| walk(x, f)),
    }
}
