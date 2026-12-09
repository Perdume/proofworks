//! Stand-in for the `kanon` engine (R11-01) until it is merged.
//!
//! The app is built against the contract in the kanon brief: columns with a
//! role, generalization hierarchies, `risk`, `search` (all minimal passing
//! nodes of the generalization lattice), `apply`. This module implements that
//! contract simply and exactly so the page, the CLI and the gates work today:
//!
//! - every node is grouped from the column codes again (no roll-up of the
//!   bottom node's classes; kanon does that to be fast on 100,000 rows);
//! - the region hierarchy knows the 17 시도 and their 권역, and reads 시군구
//!   from the address text after the 시도 name; kanon brings the full
//!   행정표준코드 시군구 table (bare "종로구", codes to names).
//!
//! When kanon is merged, `lib.rs` switches `use crate::kanon_stub as kanon`
//! to the crate and this file goes away.
use std::collections::HashMap;

/// What a column is.
#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    /// A direct identifier (name, phone): dropped from the output.
    Identifier,
    /// A quasi-identifier generalized along a hierarchy.
    Quasi(Hierarchy),
    /// A sensitive attribute (diagnosis): kept, measured for l-diversity.
    Sensitive,
    /// Kept as it is, not part of the risk.
    Other,
}

/// One column of the table: name, role, cell texts (one per row).
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// Header text.
    pub name: String,
    /// Role.
    pub role: Role,
    /// Cell texts, row by row.
    pub values: Vec<String>,
}

/// A generalization hierarchy. Level 0 is the value itself (normalized), the
/// last level is `*` for everyone.
#[derive(Clone, Debug, PartialEq)]
pub enum Hierarchy {
    /// 그대로 → `*` (sex, marital status).
    Keep,
    /// 그대로 → 5세 → 10세 → 20세 → `*`; `top` folds older ages into "N세 이상" from level 1 up.
    Age {
        /// Last band ("90세 이상"), if any.
        top: Option<u32>,
    },
    /// 일 → 월 → 분기 → 연 → `*`.
    Date,
    /// 시군구 → 시도 → 권역 → `*`.
    Region,
    /// 5자리 → 4자리 → 3자리 → `*`.
    Postcode,
    /// 한국표준직업분류 code → 대분류 → `*`.
    Occupation,
    /// User mapping tables, level i → level i+1, then `*`.
    Custom(Vec<Vec<(String, String)>>),
    /// 그대로 → last n characters as `*` → `*`.
    Mask(usize),
}

const AGE: &[&str] = &["그대로", "5세", "10세", "20세", "*"];
const DATE: &[&str] = &["일", "월", "분기", "연", "*"];
const REGION: &[&str] = &["시군구", "시도", "권역", "*"];
const POST: &[&str] = &["5자리", "4자리", "3자리", "*"];
const OCC: &[&str] = &["세분류", "대분류", "*"];
const KEEP: &[&str] = &["그대로", "*"];
const MASK: &[&str] = &["그대로", "뒤 가림", "*"];

impl Hierarchy {
    /// Number of levels, counting level 0 and `*`.
    pub fn levels(&self) -> usize {
        match self {
            Hierarchy::Keep => 2,
            Hierarchy::Age { .. } | Hierarchy::Date => 5,
            Hierarchy::Region | Hierarchy::Postcode => 4,
            Hierarchy::Occupation | Hierarchy::Mask(_) => 3,
            Hierarchy::Custom(m) => m.len() + 2,
        }
    }

    /// Short Korean name of level `i` ("그대로", "5세", "시도", ...).
    pub fn level_name(&self, i: usize) -> String {
        let t: &[&str] = match self {
            Hierarchy::Keep => KEEP,
            Hierarchy::Age { .. } => AGE,
            Hierarchy::Date => DATE,
            Hierarchy::Region => REGION,
            Hierarchy::Postcode => POST,
            Hierarchy::Occupation => OCC,
            Hierarchy::Mask(_) => MASK,
            Hierarchy::Custom(m) => {
                return if i == 0 {
                    "그대로".into()
                } else if i > m.len() {
                    "*".into()
                } else {
                    format!("{i}단계")
                };
            }
        };
        t.get(i).copied().unwrap_or("*").to_string()
    }

    /// The value at level `level`, or `None` when the value cannot be read
    /// for this hierarchy (it is then kept as it is and reported). Blank stays
    /// blank below `*`.
    pub fn generalize(&self, v: &str, level: usize) -> Option<String> {
        let top = self.levels() - 1;
        if level >= top {
            return Some("*".into());
        }
        let v = v.trim();
        if v.is_empty() {
            return Some(String::new());
        }
        match self {
            Hierarchy::Keep => Some(v.to_string()),
            Hierarchy::Age { top: cap } => {
                let a = parse_age(v)?;
                if level == 0 {
                    return Some(a.to_string());
                }
                if let Some(c) = cap {
                    if a >= *c {
                        return Some(format!("{c}세 이상"));
                    }
                }
                let w = [1, 5, 10, 20][level];
                let lo = a / w * w;
                Some(format!("{lo}-{}", lo + w - 1))
            }
            Hierarchy::Date => {
                let (y, m, d) = parse_date(v)?;
                Some(match level {
                    0 => format!("{y:04}-{m:02}-{d:02}"),
                    1 => format!("{y:04}-{m:02}"),
                    2 => format!("{y:04} {}분기", (m - 1) / 3 + 1),
                    _ => format!("{y:04}"),
                })
            }
            Hierarchy::Region => {
                let r = parse_region(v)?;
                match level {
                    0 => r.sigungu.map(|g| if g == SIDO[r.sido].0 { g } else { format!("{} {g}", SIDO[r.sido].0) }),
                    1 => Some(SIDO[r.sido].0.to_string()),
                    _ => Some(SIDO[r.sido].2.to_string()),
                }
            }
            Hierarchy::Postcode => {
                let p = parse_postcode(v)?;
                Some(format!("{}{}", &p[..5 - level], "*".repeat(level)))
            }
            Hierarchy::Occupation => {
                // a code first: "2311", "2311 간호사", "A01" (군인)
                let code: String = v.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
                let first = code.chars().next()?.to_ascii_uppercase();
                if code.len() > 5 || !code[1..].bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let major = MAJOR.iter().find(|(c, _)| *c == first)?;
                Some(if level == 0 { code } else { format!("{} {}", major.0, major.1) })
            }
            Hierarchy::Custom(maps) => {
                let mut cur = v.to_string();
                for m in maps.iter().take(level) {
                    cur = m.iter().find(|(a, _)| a.trim() == cur).map(|(_, b)| b.trim().to_string())?;
                }
                Some(cur)
            }
            Hierarchy::Mask(n) => {
                let cs: Vec<char> = v.chars().collect();
                let keep = cs.len().saturating_sub(*n);
                Some(cs[..keep].iter().collect::<String>() + &"*".repeat(cs.len() - keep))
            }
        }
    }
}

const MAJOR: &[(char, &str)] = &[
    ('1', "관리자"),
    ('2', "전문가 및 관련 종사자"),
    ('3', "사무 종사자"),
    ('4', "서비스 종사자"),
    ('5', "판매 종사자"),
    ('6', "농림어업 숙련 종사자"),
    ('7', "기능원 및 관련 기능 종사자"),
    ('8', "장치·기계 조작 및 조립 종사자"),
    ('9', "단순노무 종사자"),
    ('A', "군인"),
];

fn parse_age(v: &str) -> Option<u32> {
    let t = v.trim_start_matches("만").trim().trim_end_matches('세').trim_end_matches('살').trim();
    let t = t.strip_suffix(".0").unwrap_or(t);
    let a: u32 = t.parse().ok()?;
    (a <= 130).then_some(a)
}

fn days_in(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        _ => 28,
    }
}

/// A date from `YYYY-MM-DD`, `YYYY.M.D`, `YYYY. M. D.`, `YYYY/M/D`,
/// `YYYYMMDD`, `YYYY년 M월 D일` (a time after it is ignored), or an Excel
/// serial day number (1900 system, 1 = 1900-01-01).
pub fn parse_date(v: &str) -> Option<(i32, u32, u32)> {
    let t = v.trim();
    let t = t.split(['T']).next().unwrap_or(t);
    let t = match t.find(' ') {
        // "2024-03-05 10:00" → drop the time; "2024. 3. 5." keeps its spaces
        Some(i) if t[i..].contains(':') => &t[..i],
        _ => t,
    };
    if t.bytes().all(|b| b.is_ascii_digit()) {
        if t.len() == 8 {
            let (y, m, d) = (t[..4].parse().ok()?, t[4..6].parse().ok()?, t[6..].parse().ok()?);
            return valid(y, m, d);
        }
        // Excel serial: 1900 system, 60 is the phantom 1900-02-29
        let n: i64 = t.parse().ok()?;
        if !(1..=2_958_465).contains(&n) || t.len() > 7 {
            return None;
        }
        return Some(civil(if n < 60 { n - 1 } else { n - 2 } - 25_567));
    }
    let nums: Vec<&str> = t.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).collect();
    let rest: String = t.chars().filter(|c| !c.is_ascii_digit()).collect();
    if nums.len() != 3 || nums[0].len() != 4 || nums[1].len() > 2 || nums[2].len() > 2 {
        return None;
    }
    if !rest.chars().all(|c| matches!(c, '-' | '.' | '/' | ' ' | '년' | '월' | '일')) {
        return None;
    }
    valid(nums[0].parse().ok()?, nums[1].parse().ok()?, nums[2].parse().ok()?)
}

fn valid(y: i32, m: u32, d: u32) -> Option<(i32, u32, u32)> {
    ((1000..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= days_in(y, m)).then_some((y, m, d))
}

/// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

/// (short name, other names, 권역, 법정동코드 prefixes)
const SIDO: &[(&str, &[&str], &str, &[&str])] = &[
    ("서울", &["서울특별시", "서울시"], "수도권", &["11"]),
    ("부산", &["부산광역시", "부산시"], "영남권", &["26"]),
    ("대구", &["대구광역시", "대구시"], "영남권", &["27"]),
    ("인천", &["인천광역시", "인천시"], "수도권", &["28"]),
    ("광주", &["광주광역시", "광주시"], "호남권", &["29"]),
    ("대전", &["대전광역시", "대전시"], "충청권", &["30"]),
    ("울산", &["울산광역시", "울산시"], "영남권", &["31"]),
    ("세종", &["세종특별자치시", "세종시"], "충청권", &["36"]),
    ("경기", &["경기도"], "수도권", &["41"]),
    ("강원", &["강원특별자치도", "강원도"], "강원권", &["42", "51"]),
    ("충북", &["충청북도"], "충청권", &["43"]),
    ("충남", &["충청남도"], "충청권", &["44"]),
    ("전북", &["전북특별자치도", "전라북도"], "호남권", &["45", "52"]),
    ("전남", &["전라남도"], "호남권", &["46"]),
    ("경북", &["경상북도"], "영남권", &["47"]),
    ("경남", &["경상남도"], "영남권", &["48"]),
    ("제주", &["제주특별자치도", "제주도"], "제주권", &["50"]),
];

struct Region {
    sido: usize,
    sigungu: Option<String>,
}

fn sido_of(word: &str) -> Option<usize> {
    let w = word.trim();
    SIDO.iter().position(|(s, alts, _, _)| *s == w || alts.contains(&w))
}

fn is_sigungu(w: &str) -> bool {
    w.chars().count() >= 2 && (w.ends_with('시') || w.ends_with('군') || w.ends_with('구'))
}

fn parse_region(v: &str) -> Option<Region> {
    let t = v.trim();
    // 법정동코드 (10 digits) or 시군구 code (5 digits): 시도 from the first two
    let lead: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    if lead.len() == 5 || lead.len() == 10 {
        let sido = SIDO.iter().position(|(_, _, _, codes)| codes.contains(&&lead[..2]))?;
        return Some(Region { sido, sigungu: Some(lead[..5].to_string()) });
    }
    // "종로구(서울)", "종로구 (서울특별시)"
    if let (Some(a), Some(b)) = (t.find('('), t.rfind(')')) {
        if a < b {
            if let Some(sido) = sido_of(&t[a + 1..b]) {
                let g = t[..a].trim();
                return Some(Region { sido, sigungu: is_sigungu(g).then(|| g.to_string()) });
            }
        }
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    let sido = sido_of(words.first()?)?;
    if SIDO[sido].0 == "세종" {
        return Some(Region { sido, sigungu: Some("세종".into()) });
    }
    let mut g = words.get(1).filter(|w| is_sigungu(w)).map(|w| w.to_string());
    // "수원시 장안구": a 구 of a 시 is its own 시군구
    if let (Some(city), Some(gu)) = (&g, words.get(2)) {
        if city.ends_with('시') && gu.ends_with('구') && gu.chars().count() >= 2 {
            g = Some(format!("{city} {gu}"));
        }
    }
    Some(Region { sido, sigungu: g })
}

fn parse_postcode(v: &str) -> Option<String> {
    let t = v.trim();
    if !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match t.len() {
        5 => Some(t.to_string()),
        // a spreadsheet dropped the leading 0 (01000-09999)
        4 => Some(format!("0{t}")),
        _ => None,
    }
}

// ------------------------------------------------------------------ risk

/// Risk figures of one node.
#[derive(Clone, Debug, PartialEq)]
pub struct Risk {
    /// Number of equivalence classes.
    pub classes: usize,
    /// People alone in their class.
    pub unique: usize,
    /// People in classes smaller than k.
    pub below_k_rows: usize,
    /// Classes of at least k people with fewer than l distinct sensitive values (0 without l).
    pub below_l_classes: usize,
    /// Average class size.
    pub avg_class: f64,
    /// 1 / smallest class size.
    pub max_risk: f64,
}

/// A node: the level of each quasi-identifier, in column order.
pub type Node = Vec<u8>;

struct Prepared {
    /// Quasi columns: index into cols, hierarchy, per level the value ids.
    qi: Vec<(usize, Vec<Vec<u32>>)>,
    /// Labels per quasi column per level: id → text.
    labels: Vec<Vec<Vec<String>>>,
    /// Sensitive columns: value ids.
    sens: Vec<Vec<u32>>,
    rows: usize,
}

fn prepare(cols: &[Column]) -> Prepared {
    let rows = cols.iter().map(|c| c.values.len()).max().unwrap_or(0);
    fn cell(c: &Column, r: usize) -> &str {
        c.values.get(r).map(String::as_str).unwrap_or("")
    }
    let mut qi = Vec::new();
    let mut labels = Vec::new();
    let mut sens = Vec::new();
    for (ci, c) in cols.iter().enumerate() {
        match &c.role {
            Role::Quasi(h) => {
                let mut levels = Vec::new();
                let mut labs = Vec::new();
                for lv in 0..h.levels() {
                    let mut ids: HashMap<String, u32> = HashMap::new();
                    let mut lab = Vec::new();
                    let v: Vec<u32> = (0..rows)
                        .map(|r| {
                            let raw = cell(c, r);
                            // a value that cannot be read stays as it is, apart from read ones
                            let key = match h.generalize(raw, lv) {
                                Some(g) => g,
                                None => format!("\u{0}{}", raw.trim()),
                            };
                            let n = ids.len() as u32;
                            *ids.entry(key.clone()).or_insert_with(|| {
                                lab.push(key.trim_start_matches('\u{0}').to_string());
                                n
                            })
                        })
                        .collect();
                    levels.push(v);
                    labs.push(lab);
                }
                qi.push((ci, levels));
                labels.push(labs);
            }
            Role::Sensitive => {
                let mut ids: HashMap<&str, u32> = HashMap::new();
                sens.push(
                    (0..rows)
                        .map(|r| {
                            let n = ids.len() as u32;
                            *ids.entry(cell(c, r).trim()).or_insert(n)
                        })
                        .collect(),
                );
            }
            _ => {}
        }
    }
    Prepared { qi, labels, sens, rows }
}

struct Grouping {
    /// Class of each row.
    class: Vec<u32>,
    /// Size of each class.
    size: Vec<usize>,
    /// Distinct sensitive values per class, per sensitive column (min over columns).
    distinct: Vec<usize>,
}

fn group(p: &Prepared, node: &[u8]) -> Grouping {
    let mut map: HashMap<Vec<u32>, u32> = HashMap::new();
    let mut class = Vec::with_capacity(p.rows);
    let mut size: Vec<usize> = Vec::new();
    let mut key = Vec::with_capacity(p.qi.len());
    for r in 0..p.rows {
        key.clear();
        for (q, (_, lv)) in p.qi.iter().enumerate() {
            key.push(lv[node[q] as usize][r]);
        }
        let n = map.len() as u32;
        let c = *map.entry(key.clone()).or_insert(n);
        if c as usize == size.len() {
            size.push(0);
        }
        size[c as usize] += 1;
        class.push(c);
    }
    let mut distinct = vec![usize::MAX; size.len()];
    for s in &p.sens {
        let mut seen: HashMap<(u32, u32), ()> = HashMap::new();
        let mut cnt = vec![0usize; size.len()];
        for r in 0..p.rows {
            if seen.insert((class[r], s[r]), ()).is_none() {
                cnt[class[r] as usize] += 1;
            }
        }
        for (d, c) in distinct.iter_mut().zip(cnt) {
            *d = (*d).min(c);
        }
    }
    Grouping { class, size, distinct }
}

impl Grouping {
    fn bad(&self, c: usize, k: usize, l: Option<usize>) -> bool {
        self.size[c] < k || l.is_some_and(|l| self.distinct[c] < l)
    }
    fn suppressed(&self, k: usize, l: Option<usize>) -> usize {
        (0..self.size.len()).filter(|&c| self.bad(c, k, l)).map(|c| self.size[c]).sum()
    }
    fn risk(&self, k: usize, l: Option<usize>, rows: usize) -> Risk {
        let classes = self.size.len();
        Risk {
            classes,
            unique: self.size.iter().filter(|&&s| s == 1).count(),
            below_k_rows: self.size.iter().filter(|&&s| s < k).sum(),
            below_l_classes: match l {
                Some(l) => (0..classes).filter(|&c| self.size[c] >= k && self.distinct[c] < l).count(),
                None => 0,
            },
            avg_class: if classes == 0 { 0.0 } else { rows as f64 / classes as f64 },
            max_risk: self.size.iter().min().map_or(0.0, |&m| 1.0 / m as f64),
        }
    }
}

/// Risk of the table generalized to `node`.
pub fn risk(cols: &[Column], node: &[u8], k: usize, l: Option<usize>) -> Risk {
    let p = prepare(cols);
    let g = group(&p, node);
    g.risk(k, l, p.rows)
}

/// One equivalence class: generalized values (quasi columns in order), size,
/// fewest distinct sensitive values over the sensitive columns.
#[derive(Clone, Debug, PartialEq)]
pub struct Class {
    /// Values of the quasi columns at the node.
    pub key: Vec<String>,
    /// People in the class.
    pub size: usize,
    /// Distinct sensitive values (fewest over sensitive columns; usize::MAX without any).
    pub distinct: usize,
}

/// The classes of the node, in order of first row.
pub fn classes(cols: &[Column], node: &[u8]) -> Vec<Class> {
    let p = prepare(cols);
    let g = group(&p, node);
    let mut first = vec![usize::MAX; g.size.len()];
    for (r, &c) in g.class.iter().enumerate() {
        if first[c as usize] == usize::MAX {
            first[c as usize] = r;
        }
    }
    (0..g.size.len())
        .map(|c| Class {
            key: p
                .qi
                .iter()
                .enumerate()
                .map(|(q, (_, lv))| p.labels[q][node[q] as usize][lv[node[q] as usize][first[c]] as usize].clone())
                .collect(),
            size: g.size[c],
            distinct: g.distinct[c],
        })
        .collect()
}

/// Values a hierarchy could not read, per quasi column.
#[derive(Clone, Debug, PartialEq)]
pub struct Unknown {
    /// Column index in `cols`.
    pub column: usize,
    /// Non-blank cells not read at level 0.
    pub count: usize,
    /// Up to 5 distinct examples.
    pub examples: Vec<String>,
}

/// Unread values of each quasi column (columns with none are left out).
pub fn unknown(cols: &[Column]) -> Vec<Unknown> {
    let mut out = Vec::new();
    for (ci, c) in cols.iter().enumerate() {
        let Role::Quasi(h) = &c.role else { continue };
        let mut u = Unknown { column: ci, count: 0, examples: Vec::new() };
        for v in &c.values {
            if !v.trim().is_empty() && h.generalize(v, 0).is_none() {
                u.count += 1;
                if u.examples.len() < 5 && !u.examples.iter().any(|e| e == v.trim()) {
                    u.examples.push(v.trim().to_string());
                }
            }
        }
        if u.count > 0 {
            out.push(u);
        }
    }
    out
}

// ------------------------------------------------------------------ search

/// What `search` looks for.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchOptions {
    /// Smallest class size.
    pub k: usize,
    /// Fewest distinct sensitive values per class, if asked.
    pub l: Option<usize>,
    /// Share of rows that may be suppressed (0.01 = 1%).
    pub suppress_limit: f64,
    /// Highest level allowed per quasi column (None: up to `*`).
    pub max_levels: Vec<Option<u8>>,
    /// Weight per quasi column for the weighted loss (empty: all 1).
    pub weights: Vec<f64>,
}

/// A minimal passing node and its figures.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// Level per quasi column.
    pub node: Node,
    /// Rows suppressed (in classes below k or l).
    pub suppressed: usize,
    /// Classes left after suppression.
    pub classes: usize,
    /// Average size of the classes left.
    pub avg_class: f64,
    /// Classes of at least k with fewer than l distinct values (suppressed when l is asked).
    pub below_l_classes: usize,
    /// Mean of level / (levels - 1) over quasi columns.
    pub loss: f64,
    /// The same, weighted.
    pub weighted_loss: f64,
}

/// Heights from the middle out by halves (P34 `bisect_order`).
fn bisect_order(lo: usize, hi: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut q = std::collections::VecDeque::from([(lo as isize, hi as isize)]);
    while let Some((a, b)) = q.pop_front() {
        if a > b {
            continue;
        }
        let m = (a + b) / 2;
        out.push(m as usize);
        q.push_back((a, m - 1));
        q.push_back((m + 1, b));
    }
    out
}

fn le(a: &[u8], b: &[u8]) -> bool {
    a.iter().zip(b).all(|(x, y)| x <= y)
}

/// Every minimal node (no less generalized node passes) whose suppressed rows
/// fit the limit, sorted by weighted loss, then suppressed rows.
pub fn search(cols: &[Column], o: &SearchOptions) -> Vec<Candidate> {
    let p = prepare(cols);
    let tops: Vec<u8> =
        p.qi.iter()
            .enumerate()
            .map(|(q, (_, lv))| {
                let full = (lv.len() - 1) as u8;
                o.max_levels.get(q).copied().flatten().map_or(full, |m| m.min(full))
            })
            .collect();
    let limit = (o.suppress_limit.max(0.0) * p.rows as f64 + 1e-9).floor() as usize;
    // all nodes by height
    let mut nodes: Vec<Node> = vec![Vec::new()];
    for &t in &tops {
        nodes = nodes.into_iter().flat_map(|n| (0..=t).map(move |v| [n.clone(), vec![v]].concat())).collect();
    }
    let hmax: usize = tops.iter().map(|&t| t as usize).sum();
    let mut by_h: Vec<Vec<usize>> = vec![Vec::new(); hmax + 1];
    for (i, n) in nodes.iter().enumerate() {
        by_h[n.iter().map(|&v| v as usize).sum::<usize>()].push(i);
    }
    let mut pass = vec![None::<bool>; nodes.len()];
    let mut ok: Vec<usize> = Vec::new();
    let mut bad: Vec<usize> = Vec::new();
    for h in bisect_order(0, hmax) {
        for &i in &by_h[h] {
            let n = &nodes[i];
            if ok.iter().any(|&o| le(&nodes[o], n)) {
                pass[i] = Some(true);
                continue;
            }
            if bad.iter().any(|&b| le(n, &nodes[b])) {
                pass[i] = Some(false);
                continue;
            }
            let g = group(&p, n);
            let s = g.suppressed(o.k, o.l);
            pass[i] = Some(s <= limit);
            if s <= limit { ok.push(i) } else { bad.push(i) }
        }
    }
    let index: HashMap<&Node, usize> = nodes.iter().enumerate().map(|(i, n)| (n, i)).collect();
    let mut out = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        if pass[i] != Some(true) {
            continue;
        }
        let minimal = (0..n.len()).all(|q| {
            if n[q] == 0 {
                return true;
            }
            let mut m = n.clone();
            m[q] -= 1;
            pass[index[&m]] == Some(false)
        });
        if !minimal {
            continue;
        }
        let g = group(&p, n);
        let kept: Vec<usize> = (0..g.size.len()).filter(|&c| !g.bad(c, o.k, o.l)).collect();
        let suppressed = g.suppressed(o.k, o.l);
        let ws: Vec<f64> = (0..n.len()).map(|q| o.weights.get(q).copied().unwrap_or(1.0).max(0.0)).collect();
        let frac: Vec<f64> = n.iter().enumerate().map(|(q, &v)| v as f64 / (p.qi[q].1.len() - 1) as f64).collect();
        let wsum: f64 = ws.iter().sum();
        out.push(Candidate {
            node: n.clone(),
            suppressed,
            classes: kept.len(),
            avg_class: if kept.is_empty() { 0.0 } else { (p.rows - suppressed) as f64 / kept.len() as f64 },
            below_l_classes: o.l.map_or(0, |l| (0..g.size.len()).filter(|&c| g.size[c] >= o.k && g.distinct[c] < l).count()),
            loss: if n.is_empty() { 0.0 } else { frac.iter().sum::<f64>() / n.len() as f64 },
            weighted_loss: if wsum > 0.0 { frac.iter().zip(&ws).map(|(f, w)| f * w).sum::<f64>() / wsum } else { 0.0 },
        });
    }
    out.sort_by(|a, b| {
        a.weighted_loss
            .partial_cmp(&b.weighted_loss)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.suppressed.cmp(&b.suppressed))
            .then(a.node.cmp(&b.node))
    });
    out
}

// ------------------------------------------------------------------ apply

/// How rows of classes below k (or l) are handled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suppress {
    /// The rows are left out.
    Delete,
    /// The rows stay with every quasi value `*`.
    Star,
}

/// The processed table.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// Column names (identifiers left out).
    pub header: Vec<String>,
    /// Rows.
    pub rows: Vec<Vec<String>>,
    /// Input rows that were suppressed (deleted or starred), ascending.
    pub removed: Vec<usize>,
}

/// Generalize every quasi column to `node`, drop identifier columns, and
/// suppress the rows of classes below k (or l).
pub fn apply(cols: &[Column], node: &[u8], k: usize, l: Option<usize>, mode: Suppress) -> Table {
    let p = prepare(cols);
    let g = group(&p, node);
    let kept_cols: Vec<usize> = (0..cols.len()).filter(|&c| cols[c].role != Role::Identifier).collect();
    let qpos: HashMap<usize, usize> = p.qi.iter().enumerate().map(|(q, (ci, _))| (*ci, q)).collect();
    let mut rows = Vec::new();
    let mut removed = Vec::new();
    for r in 0..p.rows {
        let bad = g.bad(g.class[r] as usize, k, l);
        if bad {
            removed.push(r);
            if mode == Suppress::Delete {
                continue;
            }
        }
        rows.push(
            kept_cols
                .iter()
                .map(|&ci| match qpos.get(&ci) {
                    Some(_) if bad => "*".to_string(),
                    Some(&q) => {
                        let lv = node[q] as usize;
                        p.labels[q][lv][p.qi[q].1[lv][r] as usize].clone()
                    }
                    None => cols[ci].values.get(r).cloned().unwrap_or_default(),
                })
                .collect(),
        );
    }
    Table { header: kept_cols.iter().map(|&c| cols[c].name.clone()).collect(), rows, removed }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hierarchies() {
        let a = Hierarchy::Age { top: Some(90) };
        assert_eq!(a.generalize("34", 0).as_deref(), Some("34"));
        assert_eq!(a.generalize("34세", 1).as_deref(), Some("30-34"));
        assert_eq!(a.generalize("34", 2).as_deref(), Some("30-39"));
        assert_eq!(a.generalize("34", 3).as_deref(), Some("20-39"));
        assert_eq!(a.generalize("95", 2).as_deref(), Some("90세 이상"));
        assert_eq!(a.generalize("abc", 1), None);
        assert_eq!(a.generalize("abc", 4).as_deref(), Some("*"));
        let d = Hierarchy::Date;
        for v in ["2024-03-05", "2024.3.5", "2024. 3. 5.", "2024/03/05", "20240305", "2024년 3월 5일", "45356", "2024-03-05 10:30"] {
            assert_eq!(d.generalize(v, 0).as_deref(), Some("2024-03-05"), "{v}");
        }
        assert_eq!(d.generalize("2024-03-05", 2).as_deref(), Some("2024 1분기"));
        assert_eq!(d.generalize("2024-02-30", 0), None);
        let r = Hierarchy::Region;
        for v in ["서울 종로구", "서울특별시 종로구", "종로구(서울)", "종로구 (서울특별시)", "서울특별시 종로구 세종대로 209"]
        {
            assert_eq!(r.generalize(v, 0).as_deref(), Some("서울 종로구"), "{v}");
        }
        assert_eq!(r.generalize("경기도 수원시 장안구 정자로 1", 0).as_deref(), Some("경기 수원시 장안구"));
        assert_eq!(r.generalize("세종특별자치시 한누리대로", 0).as_deref(), Some("세종"));
        assert_eq!(r.generalize("강원특별자치도 춘천시", 2).as_deref(), Some("강원권"));
        assert_eq!(r.generalize("서울", 0), None);
        assert_eq!(r.generalize("서울", 1).as_deref(), Some("서울"));
        assert_eq!(r.generalize("종로구", 1), None);
        assert_eq!(r.generalize("1111010100", 1).as_deref(), Some("서울"));
        let p = Hierarchy::Postcode;
        assert_eq!(p.generalize("3121", 1).as_deref(), Some("0312*"));
        assert_eq!(Hierarchy::Occupation.generalize("2311", 1).as_deref(), Some("2 전문가 및 관련 종사자"));
        assert_eq!(Hierarchy::Mask(3).generalize("2024123", 1).as_deref(), Some("2024***"));
    }

    fn cols(n: usize) -> Vec<Column> {
        let mut s = 7u64;
        let mut rnd = |m: u64| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 33) % m
        };
        let mut age = Vec::new();
        let mut sex = Vec::new();
        let mut reg = Vec::new();
        let mut dx = Vec::new();
        for _ in 0..n {
            age.push((rnd(90)).to_string());
            sex.push(["남", "여"][rnd(2) as usize].to_string());
            let si = rnd(4) as usize;
            reg.push(format!("{} {}구", ["서울", "부산", "대구", "광주"][si], ["가", "나", "다"][rnd(3) as usize]));
            dx.push(format!("D{}", rnd(6)));
        }
        vec![
            Column { name: "나이".into(), role: Role::Quasi(Hierarchy::Age { top: None }), values: age },
            Column { name: "성별".into(), role: Role::Quasi(Hierarchy::Keep), values: sex },
            Column { name: "지역".into(), role: Role::Quasi(Hierarchy::Region), values: reg },
            Column { name: "진단".into(), role: Role::Sensitive, values: dx },
        ]
    }

    #[test]
    fn search_matches_brute_force() {
        let c = cols(600);
        for (k, l, sup) in [(2, None, 0.0), (5, None, 0.01), (5, Some(2), 0.01), (10, Some(3), 0.05)] {
            let o = SearchOptions { k, l, suppress_limit: sup, max_levels: vec![], weights: vec![] };
            let got: Vec<Node> = {
                let mut v: Vec<Node> = search(&c, &o).into_iter().map(|x| x.node).collect();
                v.sort();
                v
            };
            // brute force: every node, minimal among passing
            let limit = (sup * 600.0 + 1e-9).floor() as usize;
            let mut passing = Vec::new();
            for a in 0..5u8 {
                for b in 0..2u8 {
                    for r in 0..4u8 {
                        let n = vec![a, b, r];
                        let rk = risk(&c, &n, k, l);
                        let p = prepare(&c);
                        let s = group(&p, &n).suppressed(k, l);
                        let _ = rk;
                        if s <= limit {
                            passing.push(n);
                        }
                    }
                }
            }
            let mut want: Vec<Node> = passing.iter().filter(|n| !passing.iter().any(|m| m != *n && le(m, n))).cloned().collect();
            want.sort();
            assert_eq!(got, want, "k={k} l={l:?} sup={sup}");
        }
    }

    #[test]
    fn apply_suppresses() {
        let c = cols(300);
        let n = vec![2, 0, 1];
        let t = apply(&c, &n, 5, None, Suppress::Delete);
        assert_eq!(t.header, ["나이", "성별", "지역", "진단"]);
        assert_eq!(t.rows.len() + t.removed.len(), 300);
        let mut m: HashMap<Vec<String>, usize> = HashMap::new();
        for r in &t.rows {
            *m.entry(r[..3].to_vec()).or_default() += 1;
        }
        assert!(m.values().all(|&v| v >= 5));
        let s = apply(&c, &n, 5, None, Suppress::Star);
        assert_eq!(s.rows.len(), 300);
    }
}
