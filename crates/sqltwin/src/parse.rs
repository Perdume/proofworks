//! Tokens to [`crate::ast`]: one recursive-descent parser for Oracle, PostgreSQL and MySQL.

use crate::Dialect;
use crate::ast::*;
use crate::lex::{SqlError, Tok, Token, lex};

type R<T> = Result<T, SqlError>;

/// How deep expressions and queries may nest.
const DEPTH: usize = 120;

/// Words that end a table or column alias position.
const STOP: &[&str] = &[
    "where", "group", "order", "having", "connect", "start", "union", "intersect", "except", "minus", "left", "right", "full", "inner", "cross", "outer",
    "join", "natural", "on", "using", "limit", "offset", "fetch", "for", "window", "set", "when", "from", "select", "with", "as", "and", "or", "not", "in",
    "is", "like", "ilike", "between", "then", "else", "end", "case", "asc", "desc", "nulls", "values", "returning", "straight_join", "into", "exists",
    "escape", "rows", "range", "partition", "over", "within", "keep", "filter", "all", "any", "some", "distinct", "null", "qualify", "log", "pivot", "unpivot",
];

/// Read one statement; a trailing `;` is allowed.
pub fn statement(sql: &str, d: Dialect) -> R<Stmt> {
    let mut p = P { t: lex(sql, d)?, i: 0, d, depth: 0, sql };
    if p.t.len() == 1 {
        return Err(SqlError::new(0, "SQL이 비어 있음"));
    }
    let s = p.stmt()?;
    p.op(";");
    if !matches!(p.peek(), Tok::End) {
        return Err(p.unexpected());
    }
    Ok(s)
}

/// Read an expression alone (tests, `CHECK` constraints).
pub fn expression(sql: &str, d: Dialect) -> R<Ex> {
    let mut p = P { t: lex(sql, d)?, i: 0, d, depth: 0, sql };
    let e = p.expr()?;
    if !matches!(p.peek(), Tok::End) {
        return Err(p.unexpected());
    }
    Ok(e)
}

/// The parser, also used by [`crate::ddl`].
pub(crate) struct P<'a> {
    pub t: Vec<Token>,
    pub i: usize,
    pub d: Dialect,
    pub depth: usize,
    pub sql: &'a str,
}

impl P<'_> {
    pub fn peek(&self) -> &Tok {
        &self.t[self.i].tok
    }
    pub fn ahead(&self, n: usize) -> &Tok {
        &self.t[(self.i + n).min(self.t.len() - 1)].tok
    }
    pub fn at(&self) -> usize {
        self.t[self.i].at
    }
    pub fn unexpected(&self) -> SqlError {
        let t = &self.t[self.i];
        if t.tok == Tok::End {
            return SqlError::new(t.at, "SQL이 도중에 끝남");
        }
        SqlError::new(t.at, format!("여기서 '{}' 을(를) 읽을 수 없음", &self.sql[t.at..t.end]))
    }
    pub fn is_op(&self, o: &str) -> bool {
        matches!(self.peek(), Tok::Op(p) if *p == o)
    }
    pub fn op(&mut self, o: &str) -> bool {
        let y = self.is_op(o);
        self.i += y as usize;
        y
    }
    pub fn need_op(&mut self, o: &str) -> R<()> {
        if self.op(o) { Ok(()) } else { Err(self.unexpected()) }
    }
    fn word_at(&self, n: usize, w: &str) -> bool {
        matches!(self.ahead(n), Tok::Word(x, false) if x.eq_ignore_ascii_case(w))
    }
    pub fn is_kw(&self, w: &str) -> bool {
        self.word_at(0, w)
    }
    /// The words in a row.
    pub fn is_kws(&self, ws: &[&str]) -> bool {
        ws.iter().enumerate().all(|(i, w)| self.word_at(i, w))
    }
    pub fn kw(&mut self, w: &str) -> bool {
        let y = self.is_kw(w);
        self.i += y as usize;
        y
    }
    pub fn kws(&mut self, ws: &[&str]) -> bool {
        let y = self.is_kws(ws);
        if y {
            self.i += ws.len();
        }
        y
    }
    pub fn need_kw(&mut self, w: &str) -> R<()> {
        if self.kw(w) { Ok(()) } else { Err(self.unexpected()) }
    }
    /// A name; quoted names keep their case, others are folded for comparing later.
    pub fn name(&mut self) -> R<String> {
        Ok(self.name_q()?.0)
    }
    fn name_q(&mut self) -> R<(String, bool)> {
        match self.peek().clone() {
            Tok::Word(w, q) => {
                self.i += 1;
                Ok((w, q))
            }
            _ => Err(self.unexpected()),
        }
    }
    /// `a.b.c`: the last part.
    pub fn table_name(&mut self) -> R<String> {
        let mut n = self.name()?;
        while self.op(".") {
            n = self.name()?;
        }
        // A database link.
        Ok(n)
    }
    pub fn int(&mut self) -> R<i64> {
        let neg = self.op("-");
        if let Tok::Num(n) = self.peek() {
            if let Ok(v) = n.parse::<i64>() {
                self.i += 1;
                return Ok(if neg { -v } else { v });
            }
        }
        Err(self.unexpected())
    }
    fn deeper(&mut self) -> R<()> {
        self.depth += 1;
        if self.depth > DEPTH { Err(SqlError::no(self.at(), "괄호가 너무 깊음")) } else { Ok(()) }
    }

    // ---- statements ----

    fn stmt(&mut self) -> R<Stmt> {
        let at = self.at();
        if self.kws(&["insert", "into"]) {
            return self.insert(at);
        }
        if self.is_kws(&["insert", "all"]) || self.is_kws(&["insert", "first"]) {
            return Err(SqlError::no(at, "여러 테이블에 한 번에 넣는 INSERT ALL은 아직 검사하지 못함"));
        }
        if self.kw("update") {
            self.kw("only");
            let table = self.table_name()?;
            self.kw("as");
            let alias = if self.is_kw("set") { None } else { self.alias()? };
            let mut from = Vec::new();
            if self.d == Dialect::Mysql {
                if self.is_op(",") || self.is_kw("inner") || self.is_kw("join") || self.is_kw("left") {
                    return Err(SqlError::no(self.at(), "여러 테이블을 한 번에 고치는 UPDATE는 아직 검사하지 못함"));
                }
            }
            self.need_kw("set")?;
            let sets = self.sets()?;
            if self.d == Dialect::Postgres && self.kw("from") {
                from = self.from_list()?;
            }
            let filter = if self.kw("where") { Some(self.expr()?) } else { None };
            return Ok(Stmt::Update { at, table, alias, sets, from, filter });
        }
        if self.kw("delete") {
            self.kw("from");
            self.kw("only");
            let table = self.table_name()?;
            self.kw("as");
            let alias = self.alias()?;
            let using = if self.kw("using") { self.from_list()? } else { Vec::new() };
            let filter = if self.kw("where") { Some(self.expr()?) } else { None };
            return Ok(Stmt::Delete { at, table, alias, using, filter });
        }
        if self.kws(&["merge", "into"]) {
            return Ok(Stmt::Merge(Box::new(self.merge(at)?)));
        }
        if self.is_kw("select") || self.is_kw("with") || self.is_op("(") || self.is_kw("values") {
            return Ok(Stmt::Query(self.query()?));
        }
        for w in ["create", "alter", "drop", "truncate", "begin", "declare", "call", "exec", "execute", "grant", "lock", "comment", "commit"] {
            if self.is_kw(w) {
                return Err(SqlError::no(at, format!("{} 문은 검사 대상이 아님 (SELECT, INSERT, UPDATE, DELETE, MERGE만)", w.to_uppercase())));
            }
        }
        Err(self.unexpected())
    }

    fn names(&mut self) -> R<Vec<String>> {
        let mut v = Vec::new();
        self.need_op("(")?;
        loop {
            v.push(self.table_name()?);
            if !self.op(",") {
                break;
            }
        }
        self.need_op(")")?;
        Ok(v)
    }

    fn insert(&mut self, at: usize) -> R<Stmt> {
        let table = self.table_name()?;
        if !self.is_op("(") && !self.is_kw("values") && !self.is_kw("select") && !self.is_kw("with") {
            self.kw("as");
            self.alias()?;
        }
        let cols = if self.is_op("(") && !matches!(self.ahead(1), Tok::Word(w, false) if w.eq_ignore_ascii_case("select") || w.eq_ignore_ascii_case("with")) {
            self.names()?
        } else {
            Vec::new()
        };
        let source = Box::new(self.query()?);
        let mut conflict = None;
        if self.kws(&["on", "conflict"]) {
            let cols = if self.is_op("(") { Some(self.names()?) } else { None };
            self.need_kw("do")?;
            if self.kw("nothing") {
                conflict = Some(Conflict { cols, sets: Vec::new(), filter: None });
            } else {
                self.need_kw("update")?;
                self.need_kw("set")?;
                let sets = self.sets()?;
                let filter = if self.kw("where") { Some(self.expr()?) } else { None };
                conflict = Some(Conflict { cols, sets, filter });
            }
        } else if self.kws(&["on", "duplicate", "key", "update"]) {
            conflict = Some(Conflict { cols: None, sets: self.sets()?, filter: None });
        }
        Ok(Stmt::Insert { at, table, cols, source, conflict })
    }

    fn sets(&mut self) -> R<Vec<(Vec<String>, Ex)>> {
        let mut v = Vec::new();
        loop {
            let cols = if self.is_op("(") { self.names()? } else { vec![self.table_name()?] };
            self.need_op("=")?;
            v.push((cols, self.expr()?));
            if !self.op(",") {
                return Ok(v);
            }
        }
    }

    fn merge(&mut self, at: usize) -> R<Merge> {
        let table = self.table_name()?;
        self.kw("as");
        let alias = self.alias()?;
        self.need_kw("using")?;
        let source = self.from_item()?;
        self.need_kw("on")?;
        let on = self.expr()?;
        let mut whens = Vec::new();
        while self.kw("when") {
            let matched = !self.kw("not");
            self.need_kw("matched")?;
            let mut cond = if self.kw("and") { Some(self.expr()?) } else { None };
            self.need_kw("then")?;
            let act = if self.kw("update") {
                self.need_kw("set")?;
                let sets = self.sets()?;
                if self.kw("where") {
                    cond = Some(self.expr()?);
                }
                let del = if self.kws(&["delete", "where"]) { Some(self.expr()?) } else { None };
                Act::Update(sets, del)
            } else if self.kw("delete") {
                Act::Delete
            } else if self.kws(&["do", "nothing"]) {
                Act::Nothing
            } else {
                self.need_kw("insert")?;
                let cols = if self.is_op("(") { self.names()? } else { Vec::new() };
                self.need_kw("values")?;
                self.need_op("(")?;
                let vals = self.exprs()?;
                self.need_op(")")?;
                if self.kw("where") {
                    cond = Some(self.expr()?);
                }
                Act::Insert(cols, vals)
            };
            whens.push(When { matched, cond, act });
        }
        if whens.is_empty() {
            return Err(self.unexpected());
        }
        Ok(Merge { at, table, alias, source, on, whens })
    }

    // ---- queries ----

    pub fn query(&mut self) -> R<Query> {
        self.deeper()?;
        let (mut with, mut recursive) = (Vec::new(), false);
        if self.kw("with") {
            recursive = self.kw("recursive");
            loop {
                let n = self.name()?;
                let cols = if self.is_op("(") { self.names()? } else { Vec::new() };
                self.need_kw("as")?;
                if self.kw("not") {
                    self.need_kw("materialized")?;
                } else {
                    self.kw("materialized");
                }
                self.need_op("(")?;
                let q = self.query()?;
                self.need_op(")")?;
                if self.is_kw("search") || self.is_kw("cycle") {
                    return Err(SqlError::no(self.at(), "WITH의 SEARCH·CYCLE 절은 아직 검사하지 못함"));
                }
                with.push((n, cols, q));
                if !self.op(",") {
                    break;
                }
            }
        }
        let body = self.set_expr(0)?;
        let mut q = Query { recursive, with, body, order: Vec::new(), siblings: false, offset: None, limit: None, ties: false };
        self.tail(&mut q)?;
        self.depth -= 1;
        Ok(q)
    }

    fn tail(&mut self, q: &mut Query) -> R<()> {
        if self.kw("order") {
            q.siblings = self.kw("siblings");
            self.need_kw("by")?;
            q.order = self.sorts()?;
        }
        loop {
            if self.kw("limit") {
                if self.kw("all") {
                    continue;
                }
                let a = self.expr()?;
                if self.d == Dialect::Mysql && self.op(",") {
                    q.offset = Some(a);
                    q.limit = Some(self.expr()?);
                } else {
                    q.limit = Some(a);
                }
            } else if self.kw("offset") {
                q.offset = Some(self.primary_expr()?);
                if !self.kw("rows") {
                    self.kw("row");
                }
            } else if self.kw("fetch") {
                if !self.kw("first") {
                    self.need_kw("next")?;
                }
                q.limit = Some(if self.is_kw("row") || self.is_kw("rows") { Ex { at: self.at(), k: Expr::Num("1".into()) } } else { self.primary_expr()? });
                if self.kw("percent") {
                    return Err(SqlError::no(self.at(), "FETCH .. PERCENT는 아직 검사하지 못함"));
                }
                if !self.kw("rows") {
                    self.need_kw("row")?;
                }
                if self.kws(&["with", "ties"]) {
                    q.ties = true;
                } else {
                    self.need_kw("only")?;
                }
            } else if self.is_kw("for") && (self.word_at(1, "update") || self.word_at(1, "share") || self.word_at(1, "no") || self.word_at(1, "key")) {
                // Row locks do not change the rows.
                while !matches!(self.peek(), Tok::End | Tok::Op(")") | Tok::Op(";")) {
                    self.i += 1;
                }
            } else {
                return Ok(());
            }
        }
    }

    /// Set operations. `INTERSECT` binds tighter except in Oracle, where all are equal.
    fn set_expr(&mut self, min: u8) -> R<Body> {
        let mut l = self.body()?;
        loop {
            let (op, p) = if self.is_kw("union") {
                (SetOp::Union, 0)
            } else if self.is_kw("except") || self.is_kw("minus") && self.d == Dialect::Oracle {
                (SetOp::Except, 0)
            } else if self.is_kw("intersect") {
                (SetOp::Intersect, if self.d == Dialect::Oracle { 0 } else { 1 })
            } else {
                return Ok(l);
            };
            if p < min {
                return Ok(l);
            }
            self.i += 1;
            let all = self.kw("all");
            if !all {
                self.kw("distinct");
            }
            let r = self.set_expr(p + 1)?;
            l = Body::Set(op, all, Box::new(l), Box::new(r));
        }
    }

    fn body(&mut self) -> R<Body> {
        if self.op("(") {
            let q = self.query()?;
            self.need_op(")")?;
            return Ok(Body::Paren(Box::new(q)));
        }
        if self.kw("values") {
            let mut rows = Vec::new();
            loop {
                self.kw("row");
                self.need_op("(")?;
                rows.push(self.exprs()?);
                self.need_op(")")?;
                if !self.op(",") {
                    return Ok(Body::Values(rows));
                }
            }
        }
        if !self.is_kw("select") {
            return Err(self.unexpected());
        }
        self.select().map(|s| Body::Select(Box::new(s)))
    }

    fn select(&mut self) -> R<Select> {
        let mut s = Select { at: self.at(), ..Select::default() };
        self.i += 1;
        if self.kw("distinct") || self.kw("unique") {
            if self.d == Dialect::Postgres && self.kw("on") {
                self.need_op("(")?;
                s.distinct_on = self.exprs()?;
                self.need_op(")")?;
            } else {
                s.distinct = true;
            }
        } else {
            self.kw("all");
        }
        while self.d == Dialect::Mysql && (self.kw("sql_calc_found_rows") || self.kw("sql_no_cache") || self.kw("straight_join") || self.kw("high_priority")) {}
        loop {
            s.items.push(self.item()?);
            if !self.op(",") {
                break;
            }
        }
        if self.is_kw("into") {
            return Err(SqlError::no(self.at(), "SELECT .. INTO는 검사 대상이 아님"));
        }
        if self.kw("from") {
            s.from = self.from_list()?;
        }
        if self.kw("where") {
            s.filter = Some(self.expr()?);
        }
        loop {
            if s.start.is_none() && self.kws(&["start", "with"]) {
                s.start = Some(self.expr()?);
            } else if s.connect.is_none() && self.kws(&["connect", "by"]) {
                let nocycle = self.kw("nocycle");
                s.connect = Some((nocycle, self.expr()?));
            } else {
                break;
            }
        }
        if s.start.is_some() && s.connect.is_none() {
            return Err(self.unexpected());
        }
        if self.kws(&["group", "by"]) {
            loop {
                s.group.push(self.group_item()?);
                if !self.op(",") {
                    break;
                }
            }
            if self.d == Dialect::Mysql && self.kws(&["with", "rollup"]) {
                let keys = s.group.drain(..).map(|g| if let Group::By(e) = g { vec![e] } else { Vec::new() }).collect();
                s.group = vec![Group::Rollup(keys)];
            }
        }
        if self.kw("having") {
            s.having = Some(self.expr()?);
        }
        if self.kw("window") {
            loop {
                let n = self.name()?;
                self.need_kw("as")?;
                s.windows.push((n, self.window()?));
                if !self.op(",") {
                    break;
                }
            }
        }
        if self.is_kw("qualify") || self.is_kw("model") || self.is_kw("pivot") || self.is_kw("unpivot") {
            return Err(SqlError::no(self.at(), "이 절은 아직 검사하지 못함"));
        }
        Ok(s)
    }

    fn group_item(&mut self) -> R<Group> {
        let lists = |p: &mut Self| -> R<Vec<Vec<Ex>>> {
            p.need_op("(")?;
            let mut v = Vec::new();
            loop {
                if p.op("(") {
                    v.push(if p.is_op(")") { Vec::new() } else { p.exprs()? });
                    p.need_op(")")?;
                } else {
                    v.push(vec![p.expr()?]);
                }
                if !p.op(",") {
                    break;
                }
            }
            p.need_op(")")?;
            Ok(v)
        };
        if self.is_kw("rollup") && matches!(self.ahead(1), Tok::Op("(")) {
            self.i += 1;
            return Ok(Group::Rollup(lists(self)?));
        }
        if self.is_kw("cube") && matches!(self.ahead(1), Tok::Op("(")) {
            self.i += 1;
            return Ok(Group::Cube(lists(self)?));
        }
        if self.kws(&["grouping", "sets"]) {
            return Ok(Group::Sets(lists(self)?));
        }
        if self.is_op("(") && matches!(self.ahead(1), Tok::Op(")")) {
            self.i += 2;
            return Ok(Group::Sets(vec![Vec::new()]));
        }
        Ok(Group::By(self.expr()?))
    }

    fn item(&mut self) -> R<Item> {
        let at = self.at();
        if self.op("*") {
            return Ok(Item::Star(at, None));
        }
        // t.*  or  s.t.*
        let mut n = 0;
        while matches!(self.ahead(n), Tok::Word(..)) && matches!(self.ahead(n + 1), Tok::Op(".")) {
            n += 2;
        }
        if n > 0 && matches!(self.ahead(n), Tok::Op("*")) {
            let Tok::Word(q, _) = self.ahead(n - 2).clone() else { return Err(self.unexpected()) };
            self.i += n + 1;
            return Ok(Item::Star(at, Some(q)));
        }
        let e = self.expr()?;
        let alias = if self.kw("as") {
            Some(match self.peek().clone() {
                Tok::Str(s) if self.d == Dialect::Mysql => {
                    self.i += 1;
                    (s, true)
                }
                _ => self.name_q()?,
            })
        } else {
            match self.peek().clone() {
                Tok::Word(w, true) => {
                    self.i += 1;
                    Some((w, true))
                }
                Tok::Str(s) if self.d == Dialect::Mysql => {
                    self.i += 1;
                    Some((s, true))
                }
                Tok::Word(w, false) if !STOP.contains(&w.to_ascii_lowercase().as_str()) => {
                    self.i += 1;
                    Some((w, false))
                }
                _ => None,
            }
        };
        Ok(Item::Expr(e, alias))
    }

    pub fn alias(&mut self) -> R<Option<String>> {
        if self.kw("as") {
            return self.name().map(Some);
        }
        match self.peek().clone() {
            Tok::Word(w, true) => {
                self.i += 1;
                Ok(Some(w))
            }
            Tok::Word(w, false) if !STOP.contains(&w.to_ascii_lowercase().as_str()) => {
                self.i += 1;
                Ok(Some(w))
            }
            _ => Ok(None),
        }
    }

    fn from_list(&mut self) -> R<Vec<From>> {
        let mut v = Vec::new();
        loop {
            v.push(self.from_item()?);
            if !self.op(",") {
                return Ok(v);
            }
        }
    }

    fn from_item(&mut self) -> R<From> {
        self.deeper()?;
        let mut l = self.from_primary()?;
        loop {
            let natural = self.kw("natural");
            let (kind, apply) = if self.kws(&["cross", "join"]) {
                let r = self.from_primary()?;
                l = From::Join(Join::Inner, Box::new(l), Box::new(r), On::None);
                continue;
            } else if self.kws(&["cross", "apply"]) {
                (Join::Inner, true)
            } else if self.kws(&["outer", "apply"]) {
                (Join::Left, true)
            } else if self.kw("join") || self.kws(&["inner", "join"]) || self.kw("straight_join") {
                (Join::Inner, false)
            } else if self.kws(&["left", "join"]) || self.kws(&["left", "outer", "join"]) {
                (Join::Left, false)
            } else if self.kws(&["right", "join"]) || self.kws(&["right", "outer", "join"]) {
                (Join::Right, false)
            } else if self.kws(&["full", "join"]) || self.kws(&["full", "outer", "join"]) {
                (Join::Full, false)
            } else if natural || self.is_kw("inner") {
                return Err(self.unexpected());
            } else {
                self.depth -= 1;
                return Ok(l);
            };
            let mut r = self.from_primary()?;
            if apply {
                if let From::Sub(.., lateral) = &mut r {
                    *lateral = true;
                }
                l = From::Join(kind, Box::new(l), Box::new(r), On::None);
                continue;
            }
            // A join nested on the right: `a JOIN b JOIN c ON .. ON ..`
            while !natural && !self.is_kw("on") && !self.is_kw("using") && (self.is_kw("join") || self.is_kw("inner") || self.is_kw("left") || self.is_kw("right")) {
                return Err(SqlError::no(self.at(), "ON이 뒤로 밀린 겹친 JOIN은 아직 검사하지 못함"));
            }
            let on = if natural {
                On::Natural
            } else if self.kw("using") {
                On::Using(self.names()?)
            } else if self.kw("on") {
                On::Cond(self.expr()?)
            } else if self.d == Dialect::Mysql && kind == Join::Inner {
                On::None
            } else {
                return Err(self.unexpected());
            };
            l = From::Join(kind, Box::new(l), Box::new(r), on);
        }
    }

    fn from_primary(&mut self) -> R<From> {
        let at = self.at();
        let lateral = self.kw("lateral");
        if self.op("(") {
            // A query, or a join in parentheses.
            let mut n = 0;
            while matches!(self.ahead(n), Tok::Op("(")) {
                n += 1;
            }
            let is_query = matches!(self.ahead(n), Tok::Word(w, false) if ["select", "with", "values"].contains(&w.to_ascii_lowercase().as_str()));
            if is_query {
                let q = self.query()?;
                self.need_op(")")?;
                let alias = self.alias()?;
                let cols = if alias.is_some() && self.is_op("(") { self.names()? } else { Vec::new() };
                return Ok(From::Sub(at, Box::new(q), alias, cols, lateral));
            }
            let f = self.from_item()?;
            self.need_op(")")?;
            return Ok(f);
        }
        if self.is_kw("table") && matches!(self.ahead(1), Tok::Op("(")) {
            return Err(SqlError::no(at, "TABLE(..) 함수는 아직 검사하지 못함"));
        }
        let name = self.table_name()?;
        if self.is_op("(") {
            self.i += 1;
            let args = if self.is_op(")") { Vec::new() } else { self.exprs()? };
            self.need_op(")")?;
            if self.kws(&["with", "ordinality"]) {
                return Err(SqlError::no(at, "WITH ORDINALITY는 아직 검사하지 못함"));
            }
            let alias = self.alias()?;
            let cols = if self.is_op("(") { self.names()? } else { Vec::new() };
            return Ok(From::Call(at, name, args, alias, cols));
        }
        if self.is_kw("partition") || self.is_kw("sample") || self.is_kw("tablesample") || self.is_kws(&["as", "of"]) {
            return Err(SqlError::no(self.at(), "PARTITION·SAMPLE·AS OF 표 지정은 아직 검사하지 못함"));
        }
        let alias = self.alias()?;
        if self.is_kw("pivot") || self.is_kw("unpivot") {
            return Err(SqlError::no(self.at(), "PIVOT·UNPIVOT은 아직 검사하지 못함"));
        }
        if self.d == Dialect::Mysql && (self.is_kw("use") || self.is_kw("force") || self.is_kw("ignore")) {
            // Index hints.
            while !self.op(")") {
                if matches!(self.peek(), Tok::End) {
                    return Err(self.unexpected());
                }
                self.i += 1;
            }
        }
        Ok(From::Table(at, name, alias))
    }

    fn sorts(&mut self) -> R<Vec<Sort>> {
        let mut v = Vec::new();
        loop {
            let e = self.expr()?;
            let desc = self.kw("desc");
            if !desc {
                self.kw("asc");
            }
            let nulls_first = if self.kws(&["nulls", "first"]) {
                Some(true)
            } else if self.kws(&["nulls", "last"]) {
                Some(false)
            } else {
                None
            };
            v.push(Sort { e, desc, nulls_first });
            if !self.op(",") {
                return Ok(v);
            }
        }
    }

    fn window(&mut self) -> R<Window> {
        let mut w = Window::default();
        if !self.is_op("(") {
            w.name = Some(self.name()?);
            return Ok(w);
        }
        self.i += 1;
        if let Tok::Word(n, _) = self.peek().clone() {
            if !["partition", "order", "rows", "range", "groups"].contains(&n.to_ascii_lowercase().as_str()) {
                w.name = Some(n);
                self.i += 1;
            }
        }
        if self.kws(&["partition", "by"]) {
            w.part = self.exprs()?;
        }
        if self.kws(&["order", "by"]) {
            w.order = self.sorts()?;
        }
        if self.is_kw("rows") || self.is_kw("range") {
            let rows = self.is_kw("rows");
            self.i += 1;
            let bound = |p: &mut Self| -> R<Bound> {
                if p.kws(&["unbounded", "preceding"]) {
                    Ok(Bound::First)
                } else if p.kws(&["unbounded", "following"]) {
                    Ok(Bound::Last)
                } else if p.kws(&["current", "row"]) {
                    Ok(Bound::Off(0))
                } else {
                    let n = p.int().map_err(|e| SqlError::no(e.at, "창 범위에는 숫자만 검사할 수 있음"))?;
                    if p.kw("preceding") {
                        Ok(Bound::Off(-n))
                    } else {
                        p.need_kw("following")?;
                        Ok(Bound::Off(n))
                    }
                }
            };
            let (a, b) = if self.kw("between") {
                let a = bound(self)?;
                self.need_kw("and")?;
                (a, bound(self)?)
            } else {
                (bound(self)?, Bound::Off(0))
            };
            w.frame = Some((rows, a, b));
        } else if self.is_kw("groups") {
            return Err(SqlError::no(self.at(), "GROUPS 창 범위는 아직 검사하지 못함"));
        }
        self.need_op(")")?;
        Ok(w)
    }

    // ---- expressions ----

    pub fn exprs(&mut self) -> R<Vec<Ex>> {
        let mut v = vec![self.expr()?];
        while self.op(",") {
            v.push(self.expr()?);
        }
        Ok(v)
    }

    pub fn expr(&mut self) -> R<Ex> {
        self.deeper()?;
        let e = self.or();
        self.depth -= 1;
        e
    }

    fn bin(op: &'static str, a: Ex, b: Ex) -> Ex {
        Ex { at: a.at, k: Expr::Bin(op, Box::new(a), Box::new(b)) }
    }

    fn or(&mut self) -> R<Ex> {
        let mut l = self.and()?;
        loop {
            if self.kw("or") || self.d == Dialect::Mysql && self.op("||") {
                let r = self.and()?;
                l = Self::bin("OR", l, r);
            } else {
                return Ok(l);
            }
        }
    }

    fn and(&mut self) -> R<Ex> {
        let mut l = self.not()?;
        while self.kw("and") || self.d == Dialect::Mysql && self.is_op("&") && matches!(self.ahead(1), Tok::Op("&")) && {
            self.i += 2;
            true
        } {
            let r = self.not()?;
            l = Self::bin("AND", l, r);
        }
        Ok(l)
    }

    fn not(&mut self) -> R<Ex> {
        let at = self.at();
        if self.is_kw("not") && !self.word_at(1, "exists") || self.is_kw("not") {
            self.i += 1;
            self.deeper()?;
            let x = self.not()?;
            self.depth -= 1;
            return Ok(Ex { at, k: Expr::Un("NOT", Box::new(x)) });
        }
        self.predicate()
    }

    fn predicate(&mut self) -> R<Ex> {
        let mut l = self.other()?;
        loop {
            let at = l.at;
            const CMP: [(&str, &str); 9] = [("=", "="), ("<>", "<>"), ("!=", "<>"), ("^=", "<>"), ("<", "<"), ("<=", "<="), (">", ">"), (">=", ">="), ("<=>", "<=>")];
            if let Tok::Op(o) = self.peek() {
                if let Some((_, op)) = CMP.iter().find(|(a, _)| a == o) {
                    let op = *op;
                    self.i += 1;
                    let all = self.is_kw("all");
                    if (all || self.is_kw("any") || self.is_kw("some")) && matches!(self.ahead(1), Tok::Op("(")) {
                        self.i += 2;
                        l = if self.is_kw("select") || self.is_kw("with") {
                            let q = self.query()?;
                            Ex { at, k: Expr::Quant(Box::new(l), op, all, Box::new(q)) }
                        } else {
                            let v = self.exprs()?;
                            Ex { at, k: Expr::QuantList(Box::new(l), op, all, v) }
                        };
                        self.need_op(")")?;
                        continue;
                    }
                    let r = self.other()?;
                    l = if op == "<=>" { Ex { at, k: Expr::Distinct(Box::new(l), Box::new(r), true) } } else { Self::bin(op, l, r) };
                    continue;
                }
            }
            if self.kw("is") {
                let neg = self.kw("not");
                if self.kws(&["distinct", "from"]) {
                    let r = self.other()?;
                    l = Ex { at, k: Expr::Distinct(Box::new(l), Box::new(r), neg) };
                    continue;
                }
                let w = ["null", "true", "false", "unknown"].into_iter().find(|w| self.is_kw(w));
                let Some(w) = w else { return Err(self.unexpected()) };
                self.i += 1;
                l = Ex { at, k: Expr::Is(Box::new(l), w, neg) };
                continue;
            }
            let save = self.i;
            let neg = self.kw("not");
            if self.kw("between") {
                self.kw("symmetric");
                let a = self.other()?;
                self.need_kw("and")?;
                let b = self.other()?;
                l = Ex { at, k: Expr::Between(Box::new(l), Box::new(a), Box::new(b), neg) };
            } else if self.kw("in") {
                if !self.is_op("(") {
                    return Err(SqlError::no(self.at(), "IN 뒤에는 괄호 목록이나 서브쿼리만 검사할 수 있음"));
                }
                self.i += 1;
                let mut n = 0;
                while matches!(self.ahead(n), Tok::Op("(")) {
                    n += 1;
                }
                let sub = matches!(self.ahead(n), Tok::Word(w, false) if w.eq_ignore_ascii_case("select") || w.eq_ignore_ascii_case("with"));
                // `IN ((SELECT ..), 3)` is a list, `IN ((SELECT ..))` a query; take the first form only without parentheses.
                l = if sub && n == 0 {
                    let q = self.query()?;
                    Ex { at, k: Expr::InQuery(Box::new(l), Box::new(q), neg) }
                } else {
                    let v = self.exprs()?;
                    if let ([Ex { k: Expr::Scalar(q), .. }], true) = (&v[..], sub) {
                        Ex { at, k: Expr::InQuery(Box::new(l), q.clone(), neg) }
                    } else {
                        Ex { at, k: Expr::InList(Box::new(l), v, neg) }
                    }
                };
                self.need_op(")")?;
            } else if self.is_kw("like") || self.is_kw("ilike") {
                let ci = self.is_kw("ilike");
                self.i += 1;
                let p = Box::new(self.other()?);
                let esc = if self.kw("escape") { Some(Box::new(self.other()?)) } else { None };
                l = Ex { at, k: Expr::Like { x: Box::new(l), p, esc, neg, ci } };
            } else if self.is_kw("similar") || self.is_kw("regexp") || self.is_kw("rlike") {
                return Err(SqlError::no(self.at(), "정규식 비교는 아직 검사하지 못함"));
            } else {
                self.i = save;
                return Ok(l);
            }
        }
    }

    /// `||` where it binds looser than `+` (PostgreSQL); one level with `+` and `-` in Oracle.
    fn other(&mut self) -> R<Ex> {
        let mut l = self.sum()?;
        loop {
            if self.d == Dialect::Postgres && self.op("||") {
                let r = self.sum()?;
                l = Self::bin("||", l, r);
            } else if let Tok::Op(o @ ("->" | "->>" | "~" | "~*" | "!~" | "&" | "|")) = self.peek() {
                if self.d == Dialect::Mysql && *o == "&" && matches!(self.ahead(1), Tok::Op("&")) {
                    return Ok(l);
                }
                return Err(SqlError::no(self.at(), format!("{o} 연산자는 아직 검사하지 못함")));
            } else {
                return Ok(l);
            }
        }
    }

    fn sum(&mut self) -> R<Ex> {
        let mut l = self.product()?;
        loop {
            let op = match self.peek() {
                Tok::Op("+") => "+",
                Tok::Op("-") => "-",
                Tok::Op("||") if self.d == Dialect::Oracle => "||",
                _ => return Ok(l),
            };
            self.i += 1;
            let r = self.product()?;
            l = Self::bin(op, l, r);
        }
    }

    fn product(&mut self) -> R<Ex> {
        let mut l = self.power()?;
        loop {
            let op = match self.peek() {
                Tok::Op("*") => "*",
                Tok::Op("/") => "/",
                Tok::Op("%") if self.d != Dialect::Oracle => "%",
                Tok::Word(w, false) if self.d == Dialect::Mysql && w.eq_ignore_ascii_case("div") => "DIV",
                Tok::Word(w, false) if self.d == Dialect::Mysql && w.eq_ignore_ascii_case("mod") => "%",
                _ => return Ok(l),
            };
            self.i += 1;
            let r = self.power()?;
            l = Self::bin(op, l, r);
        }
    }

    fn power(&mut self) -> R<Ex> {
        let mut l = self.unary()?;
        while self.d == Dialect::Postgres && self.op("^") {
            let r = self.unary()?;
            l = Self::bin("^", l, r);
        }
        Ok(l)
    }

    fn unary(&mut self) -> R<Ex> {
        let at = self.at();
        for (o, n) in [("-", "-"), ("+", "+")] {
            if self.op(o) {
                self.deeper()?;
                let x = self.unary()?;
                self.depth -= 1;
                return Ok(Ex { at, k: Expr::Un(n, Box::new(x)) });
            }
        }
        if self.d == Dialect::Mysql && self.op("!") {
            let x = self.unary()?;
            return Ok(Ex { at, k: Expr::Un("NOT", Box::new(x)) });
        }
        if self.d == Dialect::Oracle {
            for (w, n) in [("prior", "PRIOR"), ("connect_by_root", "ROOT")] {
                if self.kw(w) {
                    let x = self.unary()?;
                    return Ok(Ex { at, k: Expr::Un(n, Box::new(x)) });
                }
            }
        }
        self.primary_expr()
    }

    fn primary_expr(&mut self) -> R<Ex> {
        let mut e = self.primary()?;
        loop {
            if self.op("::") {
                let ty = self.type_name()?;
                e = Ex { at: e.at, k: Expr::Cast(Box::new(e), ty) };
            } else if self.is_kws(&["at", "time", "zone"]) {
                return Err(SqlError::no(self.at(), "AT TIME ZONE은 아직 검사하지 못함"));
            } else if self.kw("collate") {
                self.name()?;
                return Err(SqlError::no(self.at(), "COLLATE는 아직 검사하지 못함"));
            } else if self.is_op("[") {
                return Err(SqlError::no(self.at(), "배열은 아직 검사하지 못함"));
            } else {
                return Ok(e);
            }
        }
    }

    pub fn type_name(&mut self) -> R<TypeName> {
        let mut name = self.name()?.to_ascii_lowercase();
        if self.op(".") {
            name = self.name()?.to_ascii_lowercase();
        }
        if name == "double" && self.kw("precision") {
            name = "double precision".into();
        }
        if name == "long" && self.kw("raw") {
            name = "blob".into();
        }
        if (name == "character" || name == "char" || name == "nchar" || name == "national") && (self.kw("varying") || self.kw("varchar")) {
            name = "varchar".into();
        }
        if name == "interval" {
            let unit = |p: &mut Self| p.kw("year") || p.kw("month") || p.kw("day") || p.kw("hour") || p.kw("minute") || p.kw("second");
            if unit(self) {
                if self.op("(") {
                    self.int()?;
                    self.need_op(")")?;
                }
                if self.kw("to") {
                    unit(self);
                    if self.op("(") {
                        self.int()?;
                        self.need_op(")")?;
                    }
                }
            }
        }
        let mut args = Vec::new();
        if self.op("(") {
            loop {
                if self.op("*") {
                    args.push(38);
                } else {
                    args.push(self.int()?);
                }
                if !self.kw("byte") {
                    self.kw("char");
                }
                if !self.op(",") {
                    break;
                }
            }
            self.need_op(")")?;
        }
        if name == "timestamp" || name == "time" {
            if self.kws(&["with", "time", "zone"]) {
                name = "timestamptz".into();
            } else if self.kws(&["with", "local", "time", "zone"]) {
                name = "timestamptz".into();
            } else {
                self.kws(&["without", "time", "zone"]);
            }
        }
        if self.kw("unsigned") || self.kw("signed") {
            self.kw("integer");
        }
        if self.is_op("[") {
            return Err(SqlError::no(self.at(), "배열은 아직 검사하지 못함"));
        }
        Ok(TypeName { name, args })
    }

    fn primary(&mut self) -> R<Ex> {
        let at = self.at();
        let ex = |k: Expr| Ex { at, k };
        match self.peek().clone() {
            Tok::Num(n) => {
                self.i += 1;
                Ok(ex(Expr::Num(n)))
            }
            Tok::Str(s) => {
                self.i += 1;
                Ok(self.string(at, s))
            }
            Tok::Param(p) => {
                self.i += 1;
                Ok(ex(Expr::Param(p)))
            }
            Tok::Op("(") => {
                self.i += 1;
                if self.is_kw("select") || self.is_kw("with") {
                    let q = self.query()?;
                    self.need_op(")")?;
                    return Ok(ex(Expr::Scalar(Box::new(q))));
                }
                let mut v = self.exprs()?;
                self.need_op(")")?;
                if v.len() == 1 {
                    // `((SELECT ..))` stays a scalar; parentheses leave no mark otherwise.
                    let mut e = v.remove(0);
                    e.at = at;
                    return Ok(e);
                }
                Ok(ex(Expr::Row(v)))
            }
            Tok::Word(w, quoted) => {
                let lw = w.to_ascii_lowercase();
                if !quoted {
                    if let Some(e) = self.keyword(at, &lw)? {
                        return Ok(e);
                    }
                }
                self.i += 1;
                if self.is_op("(") && !matches!((self.ahead(1), self.ahead(2)), (Tok::Op("+"), Tok::Op(")"))) {
                    return self.call(at, if quoted { w } else { lw });
                }
                // a.b.c: keep the last qualifier.
                let (mut qual, mut name, mut q) = (None, w, quoted);
                while self.op(".") {
                    if self.is_op("*") {
                        return Err(self.unexpected());
                    }
                    qual = Some(name);
                    (name, q) = self.name_q()?;
                    if self.is_op("(") && !matches!((self.ahead(1), self.ahead(2)), (Tok::Op("+"), Tok::Op(")"))) {
                        return self.call(at, name.to_ascii_lowercase());
                    }
                }
                let mut e = ex(Expr::Col(qual, name, q));
                if self.d == Dialect::Oracle && self.is_op("(") && matches!((self.ahead(1), self.ahead(2)), (Tok::Op("+"), Tok::Op(")"))) {
                    self.i += 3;
                    e = Ex { at, k: Expr::Outer(Box::new(e)) };
                }
                Ok(e)
            }
            _ => Err(self.unexpected()),
        }
    }

    /// A string literal; MyBatis's `'%${x}%'` becomes a concatenation.
    fn string(&self, at: usize, s: String) -> Ex {
        let ex = |k: Expr| Ex { at, k };
        if !s.contains("${") {
            return ex(Expr::Str(s));
        }
        let mut parts = Vec::new();
        let mut rest = s.as_str();
        while let Some(i) = rest.find("${") {
            let Some(e) = rest[i..].find('}') else { break };
            if i > 0 {
                parts.push(ex(Expr::Str(rest[..i].to_string())));
            }
            parts.push(ex(Expr::Param(rest[i..i + e + 1].to_string())));
            rest = &rest[i + e + 1..];
        }
        if !rest.is_empty() {
            parts.push(ex(Expr::Str(rest.to_string())));
        }
        if parts.len() == 1 {
            return parts.remove(0);
        }
        ex(Expr::Func(Box::new(func("$text", parts))))
    }

    /// Expressions that start with a word of their own.
    fn keyword(&mut self, at: usize, w: &str) -> R<Option<Ex>> {
        let ex = |k: Expr| Ok(Some(Ex { at, k }));
        let next_str = if let Tok::Str(s) = self.ahead(1) { Some(s.clone()) } else { None };
        let paren = matches!(self.ahead(1), Tok::Op("("));
        match w {
            "null" => {
                self.i += 1;
                ex(Expr::Null)
            }
            "true" | "false" if !paren => {
                self.i += 1;
                ex(Expr::Bool(w == "true"))
            }
            "date" | "timestamp" | "time" if next_str.is_some() => {
                self.i += 2;
                ex(Expr::Typed(w.to_string(), next_str.unwrap_or_default()))
            }
            "interval" if !matches!(self.ahead(1), Tok::Op(_) | Tok::End) || paren => {
                self.i += 1;
                let x = self.primary_expr()?;
                let unit = if let Tok::Word(u, false) = self.peek() { u.to_ascii_lowercase() } else { String::new() };
                let unit = unit.trim_end_matches('s');
                if ["year", "quarter", "month", "week", "day", "hour", "minute", "second", "microsecond"].contains(&unit) {
                    let unit = unit.to_string();
                    self.i += 1;
                    if self.op("(") {
                        self.int()?;
                        if self.op(",") {
                            self.int()?;
                        }
                        self.need_op(")")?;
                    }
                    if self.is_kw("to") {
                        return Err(SqlError::no(at, "INTERVAL .. TO ..는 아직 검사하지 못함"));
                    }
                    return ex(Expr::Interval(Box::new(x), Some(unit)));
                }
                ex(Expr::Interval(Box::new(x), None))
            }
            "case" => {
                self.i += 1;
                let x = if self.is_kw("when") { None } else { Some(Box::new(self.expr()?)) };
                let mut whens = Vec::new();
                while self.kw("when") {
                    let c = self.expr()?;
                    self.need_kw("then")?;
                    whens.push((c, self.expr()?));
                }
                if whens.is_empty() {
                    return Err(self.unexpected());
                }
                let els = if self.kw("else") { Some(Box::new(self.expr()?)) } else { None };
                self.need_kw("end")?;
                ex(Expr::Case(x, whens, els))
            }
            "exists" if paren => {
                self.i += 2;
                let q = self.query()?;
                self.need_op(")")?;
                ex(Expr::Exists(Box::new(q)))
            }
            "cast" if paren => {
                self.i += 2;
                let x = self.expr()?;
                self.need_kw("as")?;
                let ty = self.type_name()?;
                if self.is_op(",") || self.is_kw("default") {
                    return Err(SqlError::no(self.at(), "CAST의 형식·DEFAULT 절은 아직 검사하지 못함"));
                }
                self.need_op(")")?;
                ex(Expr::Cast(Box::new(x), ty))
            }
            "extract" if paren => {
                self.i += 2;
                let f = match self.peek().clone() {
                    Tok::Word(f, _) | Tok::Str(f) => f.to_ascii_lowercase(),
                    _ => return Err(self.unexpected()),
                };
                self.i += 1;
                self.need_kw("from")?;
                let x = self.expr()?;
                self.need_op(")")?;
                ex(Expr::Extract(f, Box::new(x)))
            }
            "trim" if paren => {
                self.i += 2;
                let side = ["leading", "trailing", "both"].into_iter().find(|s| self.kw(s));
                let name = match side {
                    Some("leading") => "ltrim",
                    Some("trailing") => "rtrim",
                    _ => "btrim",
                };
                if self.kw("from") {
                    let x = self.expr()?;
                    self.need_op(")")?;
                    return ex(Expr::Func(Box::new(func(name, vec![x]))));
                }
                let a = self.expr()?;
                let e = if self.kw("from") {
                    let x = self.expr()?;
                    func(name, vec![x, a])
                } else if self.op(",") {
                    let c = self.expr()?;
                    func(name, vec![a, c])
                } else {
                    func(name, vec![a])
                };
                self.need_op(")")?;
                ex(Expr::Func(Box::new(e)))
            }
            "substring" if paren => {
                self.i += 2;
                let mut args = vec![self.expr()?];
                if self.kw("from") {
                    args.push(self.expr()?);
                } else if self.is_kw("for") {
                    args.push(Ex { at, k: Expr::Num("1".into()) });
                }
                if self.kw("for") {
                    args.push(self.expr()?);
                }
                while self.op(",") {
                    args.push(self.expr()?);
                }
                self.need_op(")")?;
                ex(Expr::Func(Box::new(func("substring", args))))
            }
            "position" if paren => {
                self.i += 2;
                let a = self.other()?;
                self.need_kw("in")?;
                let b = self.expr()?;
                self.need_op(")")?;
                ex(Expr::Func(Box::new(func("position", vec![a, b]))))
            }
            "array" | "xmlagg" | "xmlelement" | "json_object" | "json_arrayagg" | "json_objectagg" if paren || matches!(self.ahead(1), Tok::Op("[")) => {
                Err(SqlError::no(at, format!("{} 은(는) 아직 검사하지 못함", w.to_uppercase())))
            }
            _ if STOP.contains(&w) && !paren && !matches!(self.ahead(1), Tok::Op(".")) && !matches!(w, "log" | "start" | "range" | "rows" | "filter" | "keep" | "over" | "within" | "end") => Err(self.unexpected()),
            _ => Ok(None),
        }
    }

    fn call(&mut self, at: usize, name: String) -> R<Ex> {
        self.need_op("(")?;
        let mut f = func(&name, Vec::new());
        if self.op("*") {
            f.star = true;
        } else if !self.is_op(")") {
            f.distinct = self.kw("distinct") || self.kw("unique");
            if !f.distinct {
                self.kw("all");
            }
            if self.is_kw("select") {
                return Err(self.unexpected());
            }
            f.args = self.exprs()?;
            if self.kws(&["order", "by"]) {
                f.order = self.sorts()?;
            }
            if self.d == Dialect::Mysql && self.kw("separator") {
                let e = self.primary()?;
                f.args.push(e);
                f.name = "group_concat$sep".into();
            }
            if self.is_kws(&["ignore", "nulls"]) || self.is_kws(&["respect", "nulls"]) {
                f.ignore_nulls = self.is_kw("ignore");
                self.i += 2;
            }
            if self.is_kws(&["on", "overflow"]) {
                while !self.is_op(")") && !matches!(self.peek(), Tok::End) {
                    self.i += 1;
                }
            }
            if self.is_kw("using") {
                return Err(SqlError::no(self.at(), "함수의 USING 절은 아직 검사하지 못함"));
            }
        }
        self.need_op(")")?;
        if self.is_kws(&["ignore", "nulls"]) || self.is_kws(&["respect", "nulls"]) {
            f.ignore_nulls = self.is_kw("ignore");
            self.i += 2;
        }
        if self.kws(&["within", "group"]) {
            self.need_op("(")?;
            self.need_kw("order")?;
            self.need_kw("by")?;
            f.order = self.sorts()?;
            self.need_op(")")?;
        }
        if self.is_kw("keep") && matches!(self.ahead(1), Tok::Op("(")) {
            self.i += 2;
            self.need_kw("dense_rank")?;
            let last = self.kw("last");
            if !last {
                self.need_kw("first")?;
            }
            self.need_kw("order")?;
            self.need_kw("by")?;
            f.keep = Some((last, self.sorts()?));
            self.need_op(")")?;
        }
        if self.is_kw("filter") && matches!(self.ahead(1), Tok::Op("(")) {
            self.i += 2;
            self.need_kw("where")?;
            f.filter = Some(self.expr()?);
            self.need_op(")")?;
        }
        if self.kw("over") {
            f.over = Some(self.window()?);
        }
        Ok(Ex { at, k: Expr::Func(Box::new(f)) })
    }
}

/// A plain call.
pub fn func(name: &str, args: Vec<Ex>) -> Func {
    Func { name: name.to_string(), args, star: false, distinct: false, order: Vec::new(), filter: None, keep: None, over: None, ignore_nulls: false }
}
