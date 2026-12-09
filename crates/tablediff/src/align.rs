//! Header alignment across tables: which columns of several tables are the same column.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::Error;
use crate::norm::header_key;

/// Why a column joined a union column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Why {
    /// The same header text.
    Exact,
    /// The same [`header_key`](crate::header_key): spacing, case, width, punctuation or a
    /// bracketed unit differ (`금액(원)` and `금액 `).
    Normalized,
    /// Both names are in one group of [`AlignOptions::synonyms`] (`연락처` and `전화번호`).
    Synonym,
    /// Joined by [`Alignment::join`].
    Manual,
}

/// A column that joined a union column other than by exact text. Shown to the user as
/// "matched automatically, please check".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    /// The table and its column.
    pub table: usize,
    pub col: usize,
    /// The union column it joined.
    pub union: usize,
    /// The union column's name (from the first table that has it).
    pub a: String,
    /// This table's header text.
    pub b: String,
    pub why: Why,
    /// Other union columns this one could have joined by the same rule: the match is
    /// ambiguous when this is not empty (`단가` against `단가(원)` and `단가(USD)`).
    pub alternatives: Vec<usize>,
}

/// Options for [`align_headers`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlignOptions {
    /// Match by [`header_key`](crate::header_key) after exact text. Default on.
    pub normalize: bool,
    /// Groups of names that mean the same column, matched by their
    /// [`header_key`](crate::header_key). Default empty; [`KOREAN_SYNONYMS`] is a ready list.
    pub synonyms: Vec<Vec<String>>,
}

impl Default for AlignOptions {
    fn default() -> Self {
        AlignOptions { normalize: true, synonyms: Vec::new() }
    }
}

impl AlignOptions {
    /// Default options plus `groups` as synonyms.
    pub fn with_synonyms(groups: &[&[&str]]) -> AlignOptions {
        AlignOptions {
            normalize: true,
            synonyms: groups.iter().map(|g| g.iter().map(|s| String::from(*s)).collect()).collect(),
        }
    }
}

/// Column names that Korean office files use for the same thing. Not applied unless passed
/// in [`AlignOptions::synonyms`] or to [`Alignment::suggest_joins`].
pub const KOREAN_SYNONYMS: &[&[&str]] = &[
    &[
        "연락처",
        "전화번호",
        "전화",
        "휴대폰",
        "휴대폰번호",
        "핸드폰",
        "핸드폰번호",
        "휴대전화",
        "휴대전화번호",
        "phone",
        "tel",
        "mobile",
    ],
    &["이름", "성명", "성함", "name"],
    &["주소", "address", "addr"],
    &["이메일", "email", "메일", "전자우편", "mail"],
    &["생년월일", "생일", "birth", "birthday", "dob"],
    &["사번", "사원번호", "직원번호", "employeeid", "empno"],
    &["학번", "학생번호", "studentid"],
    &["부서", "부서명", "소속", "department", "dept"],
    &["직급", "직위", "position", "title"],
    &["주문번호", "주문id", "orderid", "orderno", "ordernumber"],
    &["상품명", "품명", "제품명", "품목", "item", "product"],
    &["수량", "개수", "qty", "quantity"],
    &["단가", "가격", "price", "unitprice"],
    &["금액", "합계금액", "총액", "amount", "total"],
    &["비고", "메모", "참고", "note", "memo", "remarks"],
    &["날짜", "일자", "date"],
    &["우편번호", "zip", "zipcode", "postcode"],
    &["거래처", "업체", "업체명", "거래처명", "vendor", "customer"],
    &["반", "학급", "class"],
    &["번호", "no", "순번"],
];

/// A proposal to join two union columns: no table has both, and their names match by
/// [`header_key`](crate::header_key) or are in one synonym group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinSuggestion {
    pub keep: usize,
    pub other: usize,
    pub why: Why,
}

/// The result of [`align_headers`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alignment {
    /// The output columns: every column of the first table in order, then each new column of
    /// later tables in the order met. The name is the first table's spelling.
    pub union: Vec<String>,
    /// `map[t][u]`: the column of table `t` that feeds union column `u`, or `None`.
    pub map: Vec<Vec<Option<usize>>>,
    /// Every column that joined other than by exact text, in table and column order.
    pub fuzzy: Vec<Match>,
}

struct Grouping {
    keys: Vec<(String, usize)>,
}

impl Grouping {
    fn new(groups: &[Vec<String>]) -> Grouping {
        let mut keys = Vec::new();
        for (g, names) in groups.iter().enumerate() {
            for n in names {
                let k = header_key(n);
                if !k.is_empty() {
                    keys.push((k, g));
                }
            }
        }
        Grouping { keys }
    }

    fn groups_of(&self, key: &str) -> impl Iterator<Item = usize> + '_ {
        let key = String::from(key);
        self.keys.iter().filter(move |(k, _)| *k == key).map(|&(_, g)| g)
    }

    fn same(&self, x: &str, y: &str) -> bool {
        !x.is_empty() && !y.is_empty() && self.groups_of(x).any(|g| self.groups_of(y).any(|h| h == g))
    }
}

/// Aligns the headers of several tables.
///
/// For each table in turn, its columns join union columns in three passes, each pass taking
/// only union columns not yet taken by this table, the first fitting one in union order:
/// exact text (so the k-th `비고` of a table joins the k-th `비고` column, and blank names
/// join blank names), then the same [`header_key`](crate::header_key) (if
/// `opts.normalize`, and the key is not empty), then one synonym group. A column that
/// joins nothing becomes a new union column. Every column of every table ends in exactly one
/// union column, so nothing is lost ([`Alignment::is_lossless`]).
pub fn align_headers(headers: &[Vec<String>], opts: &AlignOptions) -> Alignment {
    let grouping = Grouping::new(&opts.synonyms);
    let mut union: Vec<String> = Vec::new();
    let mut ukeys: Vec<String> = Vec::new();
    let mut assigned_all: Vec<Vec<Option<usize>>> = Vec::with_capacity(headers.len());
    let mut fuzzy = Vec::new();
    for (t, header) in headers.iter().enumerate() {
        let keys: Vec<String> = header.iter().map(|h| header_key(h)).collect();
        let mut used = vec![false; union.len()];
        let mut assigned: Vec<Option<usize>> = vec![None; header.len()];
        let mut whys: Vec<(Why, Vec<usize>)> = vec![(Why::Exact, Vec::new()); header.len()];
        for (c, h) in header.iter().enumerate() {
            if let Some(u) = (0..union.len()).find(|&u| !used[u] && union[u] == *h) {
                used[u] = true;
                assigned[c] = Some(u);
            }
        }
        let passes: [(Why, bool); 2] = [(Why::Normalized, opts.normalize), (Why::Synonym, !grouping.keys.is_empty())];
        for (why, on) in passes {
            if !on {
                continue;
            }
            for c in 0..header.len() {
                if assigned[c].is_some() || keys[c].is_empty() {
                    continue;
                }
                let fits = |u: usize| match why {
                    Why::Normalized => ukeys[u] == keys[c],
                    _ => grouping.same(&ukeys[u], &keys[c]),
                };
                let cands: Vec<usize> = (0..union.len()).filter(|&u| !used[u] && fits(u)).collect();
                if let Some((&u, rest)) = cands.split_first() {
                    used[u] = true;
                    assigned[c] = Some(u);
                    whys[c] = (why, rest.to_vec());
                }
            }
        }
        for c in 0..header.len() {
            match assigned[c] {
                Some(u) => {
                    let (why, alternatives) = core::mem::replace(&mut whys[c], (Why::Exact, Vec::new()));
                    if why != Why::Exact {
                        fuzzy.push(Match {
                            table: t,
                            col: c,
                            union: u,
                            a: union[u].clone(),
                            b: header[c].clone(),
                            why,
                            alternatives,
                        });
                    }
                }
                None => {
                    assigned[c] = Some(union.len());
                    union.push(header[c].clone());
                    ukeys.push(keys[c].clone());
                }
            }
        }
        assigned_all.push(assigned);
    }
    let mut map = vec![vec![None; union.len()]; headers.len()];
    for (t, assigned) in assigned_all.iter().enumerate() {
        for (c, u) in assigned.iter().enumerate() {
            if let Some(u) = *u {
                map[t][u] = Some(c);
            }
        }
    }
    Alignment { union, map, fuzzy }
}

impl Alignment {
    /// The column of table `t` that feeds union column `u`.
    pub fn column_of(&self, t: usize, u: usize) -> Option<usize> {
        self.map.get(t).and_then(|m| m.get(u)).copied().flatten()
    }

    /// The union column that column `c` of table `t` feeds.
    pub fn union_of(&self, t: usize, c: usize) -> Option<usize> {
        self.map.get(t)?.iter().position(|&x| x == Some(c))
    }

    /// Whether every column `0..widths[t]` of every table feeds exactly one union column and
    /// nothing else is mapped: the alignment keeps every cell.
    pub fn is_lossless(&self, widths: &[usize]) -> bool {
        if self.map.len() != widths.len() {
            return false;
        }
        for (m, &w) in self.map.iter().zip(widths) {
            if m.len() != self.union.len() {
                return false;
            }
            let mut seen = vec![false; w];
            for c in m.iter().flatten() {
                if *c >= w || seen[*c] {
                    return false;
                }
                seen[*c] = true;
            }
            if seen.iter().any(|s| !s) {
                return false;
            }
        }
        true
    }

    /// Joins union column `other` into `keep` (the user dragged one onto the other) and
    /// removes `other`. Fails if a table has both.
    pub fn join(&mut self, keep: usize, other: usize) -> Result<(), Error> {
        let len = self.union.len();
        for col in [keep, other] {
            if col >= len {
                return Err(Error::UnionColumnOutOfRange { col, len });
            }
        }
        if keep == other {
            return Ok(());
        }
        for (t, m) in self.map.iter().enumerate() {
            if m[keep].is_some() && m[other].is_some() {
                return Err(Error::JoinConflict { table: t, keep, other });
            }
        }
        for t in 0..self.map.len() {
            if let Some(c) = self.map[t][other] {
                self.map[t][keep] = Some(c);
                // This table's own spelling: from its earlier fuzzy entry, else the union name.
                let b = match self.fuzzy.iter().position(|f| f.table == t && f.col == c) {
                    Some(i) => self.fuzzy.remove(i).b,
                    None => self.union[other].clone(),
                };
                self.fuzzy.push(Match {
                    table: t,
                    col: c,
                    union: keep,
                    a: self.union[keep].clone(),
                    b,
                    why: Why::Manual,
                    alternatives: Vec::new(),
                });
            }
        }
        self.remove(other);
        Ok(())
    }

    /// Drops union column `u` (the user discarded it): its cells are left out of a merge.
    pub fn drop_column(&mut self, u: usize) -> Result<(), Error> {
        if u >= self.union.len() {
            return Err(Error::UnionColumnOutOfRange { col: u, len: self.union.len() });
        }
        self.fuzzy.retain(|f| f.union != u);
        self.remove(u);
        Ok(())
    }

    fn remove(&mut self, u: usize) {
        self.union.remove(u);
        for m in &mut self.map {
            m.remove(u);
        }
        for f in &mut self.fuzzy {
            if f.union > u {
                f.union -= 1;
            }
            f.alternatives.retain(|&x| x != u);
            for x in &mut f.alternatives {
                if *x > u {
                    *x -= 1;
                }
            }
        }
        self.fuzzy.sort_by_key(|f| (f.table, f.col));
    }

    /// Pairs of union columns that no table has together and whose names match by
    /// [`header_key`](crate::header_key) (possible when `normalize` was off) or are in one
    /// group of `groups`: candidates for [`Alignment::join`], for the user to confirm.
    pub fn suggest_joins(&self, groups: &[&[&str]]) -> Vec<JoinSuggestion> {
        let owned: Vec<Vec<String>> = groups.iter().map(|g| g.iter().map(|s| String::from(*s)).collect()).collect();
        let grouping = Grouping::new(&owned);
        let keys: Vec<String> = self.union.iter().map(|h| header_key(h)).collect();
        let mut out = Vec::new();
        for keep in 0..self.union.len() {
            for other in keep + 1..self.union.len() {
                if self.map.iter().any(|m| m[keep].is_some() && m[other].is_some()) {
                    continue;
                }
                let why = if !keys[keep].is_empty() && keys[keep] == keys[other] {
                    Why::Normalized
                } else if grouping.same(&keys[keep], &keys[other]) {
                    Why::Synonym
                } else {
                    continue;
                };
                out.push(JoinSuggestion { keep, other, why });
            }
        }
        out
    }
}
