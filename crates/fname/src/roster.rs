//! Roster matching: which person on a class list a file name belongs to.
//!
//! Korean names are two to four syllables, so a short name often sits inside a longer one
//! (`이민` in `이민수`). [`match_roster`] therefore
//!
//! 1. finds every student number, name and alias in the name (ASCII case ignored; `_`, `-`
//!    and `.` count as spaces, so `Kim_Minsu` finds `Kim Minsu`),
//! 2. drops a hit that lies inside a longer hit (longest match first),
//! 3. checks the edges of each hit: a name must not continue into other letters of the
//!    same script (`이민` in `이민수보고서` is not bounded; `홍길동_보고서`, `3반 홍길동` and
//!    `2반홍길동` (a number and 반/번/학년/조/호 before it) are), and a student number must
//!    not continue into other digits (`10203` in `2026102031` is no hit at all),
//! 4. decides: one person → that person; two or more, a student number that disagrees with
//!    the name, or only an unbounded name → "확인 필요" with the reason; nothing → no match.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::ko;
use crate::norm;
use crate::os::split_ext;

/// One person on the roster.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Person {
    /// Student or staff number (may be empty).
    pub id: String,
    /// Name.
    pub name: String,
    /// Other names the person's files may carry (nickname, English name).
    pub aliases: Vec<String>,
    /// Other columns (반, 번호, ...) for templates.
    pub fields: Vec<(String, String)>,
}

impl Person {
    /// A person with a number and a name.
    pub fn new(id: &str, name: &str) -> Person {
        Person { id: id.to_string(), name: name.to_string(), ..Person::default() }
    }

    /// Value of a roster column by its header (`학번`/`id`, `이름`/`name`, `별칭`/`alias`, or a
    /// field).
    pub fn get(&self, column: &str) -> Option<&str> {
        match column {
            "학번" | "id" | "번호표" => Some(&self.id),
            "이름" | "name" | "성명" => Some(&self.name),
            "별칭" | "alias" | "별명" => Some(self.aliases.first().map_or(self.name.as_str(), String::as_str)),
            _ => self.fields.iter().find(|(k, _)| k == column).map(|(_, v)| v.as_str()),
        }
    }
}

/// A class list.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Roster {
    /// People, in roster order.
    pub people: Vec<Person>,
}

/// What part of a person a hit found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// The student number.
    Id,
    /// The name.
    Name,
    /// An alias.
    Alias,
}

impl Field {
    /// `id`, `name` or `alias`.
    pub fn name(self) -> &'static str {
        match self {
            Field::Id => "id",
            Field::Name => "name",
            Field::Alias => "alias",
        }
    }
}

/// One place in the file name where a person's number, name or alias appears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// Index into [`Roster::people`].
    pub person: usize,
    /// What was found.
    pub field: Field,
    /// Byte range in the NFC form of the name.
    pub start: usize,
    /// End of the byte range.
    pub end: usize,
    /// Both edges are word edges (see the module notes).
    pub bounded: bool,
}

/// How sure a match is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Exactly one person.
    One,
    /// Needs a person to confirm.
    Check,
    /// No one.
    None,
}

impl Kind {
    /// `one`, `check` or `none`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::One => "one",
            Kind::Check => "check",
            Kind::None => "none",
        }
    }
}

/// The answer of [`match_roster`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    /// How sure.
    pub kind: Kind,
    /// The person, when [`Kind::One`].
    pub person: Option<usize>,
    /// Everyone it could be (one for [`Kind::One`], none for [`Kind::None`]).
    pub candidates: Vec<usize>,
    /// The hits behind the answer (after longest-match filtering).
    pub hits: Vec<Hit>,
    /// Plain Korean reason.
    pub reason: String,
}

fn is_hangul(c: char) -> bool {
    let cp = c as u32;
    (0xAC00..=0xD7A3).contains(&cp)
        || (0x1100..=0x11FF).contains(&cp)
        || (0x3130..=0x318F).contains(&cp)
        || (0xA960..=0xA97F).contains(&cp)
        || (0xD7B0..=0xD7FF).contains(&cp)
}

/// Matching form: ASCII lower case, `_` `-` `.` as spaces. Byte offsets stay the same.
fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '_' | '-' | '.' => ' ',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

/// Whether a name hit at `text[start..end]` ends at word edges.
fn name_bounded(text: &str, start: usize, end: usize) -> bool {
    let first = text[start..end].chars().next();
    let last = text[start..end].chars().last();
    let before = text[..start].chars().last();
    let after = text[end..].chars().next();
    let joins = |inner: Option<char>, outer: Option<char>| -> bool {
        match (inner, outer) {
            (Some(i), Some(o)) => o.is_alphanumeric() && !o.is_numeric() && is_hangul(i) == is_hangul(o),
            _ => false,
        }
    };
    let mut left_ok = !joins(first, before);
    if !left_ok {
        // `2반홍길동`, `3번김민수`, `1학년이민`: a class marker right after a number.
        let head = text[..start].trim_end();
        for marker in ["반", "번", "학년", "조", "호"] {
            if let Some(h) = head.strip_suffix(marker) {
                if h.chars().last().is_some_and(|c| c.is_ascii_digit()) {
                    left_ok = true;
                }
            }
        }
    }
    left_ok && !joins(last, after)
}

/// Whether an id hit at `text[start..end]` does not run into more of the same kind.
fn id_bounded(text: &str, start: usize, end: usize) -> bool {
    let id = &text[start..end];
    let all_digits = id.bytes().all(|b| b.is_ascii_digit());
    let before = text[..start].chars().last();
    let after = text[end..].chars().next();
    let joins = |c: Option<char>| match c {
        Some(c) if all_digits => c.is_ascii_digit(),
        Some(c) => c.is_ascii_alphanumeric(),
        None => false,
    };
    !joins(before) && !joins(after)
}

fn find_all(hay: &str, needle: &str) -> Vec<usize> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let mut from = 0;
    while let Some(i) = hay[from..].find(needle) {
        out.push(from + i);
        from += i + needle.chars().next().map_or(1, char::len_utf8);
    }
    out
}

fn list(roster: &Roster, people: &[usize]) -> String {
    let mut s = String::new();
    for (k, &p) in people.iter().enumerate() {
        if k > 0 {
            s.push_str(", ");
        }
        let person = &roster.people[p];
        if person.id.is_empty() {
            s.push_str(&person.name);
        } else {
            s.push_str(&format!("{}({})", person.name, person.id));
        }
    }
    s
}

fn push_unique(v: &mut Vec<usize>, x: usize) {
    if !v.contains(&x) {
        v.push(x);
    }
}

/// Which roster person the file `name` belongs to.
pub fn match_roster(name: &str, roster: &Roster) -> Match {
    let nfc = norm::nfc(name);
    let stem = split_ext(&nfc).0;
    let text = fold(stem);
    let mut hits: Vec<Hit> = Vec::new();
    for (p, person) in roster.people.iter().enumerate() {
        let id = fold(&norm::nfc(person.id.trim()));
        for start in find_all(&text, &id) {
            let end = start + id.len();
            // A number inside a longer number is not this person at all.
            if id_bounded(&text, start, end) {
                hits.push(Hit { person: p, field: Field::Id, start, end, bounded: true });
            }
        }
        let mut names: Vec<(Field, String)> = Vec::new();
        names.push((Field::Name, fold(&norm::nfc(person.name.trim()))));
        for a in &person.aliases {
            names.push((Field::Alias, fold(&norm::nfc(a.trim()))));
        }
        for (field, n) in names {
            if n.trim().is_empty() {
                continue;
            }
            for start in find_all(&text, &n) {
                let end = start + n.len();
                if hits.iter().any(|h| h.person == p && h.start == start && h.end == end) {
                    continue; // the same text as the name and an alias
                }
                hits.push(Hit { person: p, field, start, end, bounded: name_bounded(&text, start, end) });
            }
        }
    }
    // Longest match first: drop a hit that lies inside a strictly longer one.
    let all = hits.clone();
    hits.retain(|h| !all.iter().any(|g| g.start <= h.start && h.end <= g.end && g.end - g.start > h.end - h.start));
    hits.sort_by_key(|h| (h.start, h.end, h.person));

    let mut ids: Vec<usize> = Vec::new();
    let mut named: Vec<usize> = Vec::new();
    let mut weak: Vec<usize> = Vec::new();
    for h in &hits {
        match (h.field, h.bounded) {
            (Field::Id, _) => push_unique(&mut ids, h.person),
            (_, true) => push_unique(&mut named, h.person),
            (_, false) => push_unique(&mut weak, h.person),
        }
    }
    let one = |p: usize, reason: String, hits: Vec<Hit>| Match {
        kind: Kind::One,
        person: Some(p),
        candidates: alloc::vec![p],
        hits,
        reason,
    };
    let check = |c: Vec<usize>, reason: String, hits: Vec<Hit>| Match {
        kind: Kind::Check,
        person: None,
        candidates: c,
        hits,
        reason,
    };
    let quote = |h: &Hit| -> String { stem[h.start..h.end].to_string() };

    if ids.len() >= 2 {
        return check(ids.clone(), format!("학번이 둘 이상 들어 있어요: {}", list(roster, &ids)), hits);
    }
    if let [p] = ids[..] {
        let others: Vec<usize> = named.iter().copied().filter(|&q| q != p).collect();
        if named.is_empty() || named.contains(&p) {
            let mut reason = if named.contains(&p) {
                String::from("학번과 이름이 모두 맞아요")
            } else {
                format!("학번 {}{} 맞아요", roster.people[p].id.trim(), ko::i(roster.people[p].id.trim()))
            };
            if !others.is_empty() {
                reason.push_str(&format!(" (다른 이름도 있음: {})", list(roster, &others)));
            }
            return one(p, reason, hits);
        }
        let mut c = alloc::vec![p];
        c.extend(others.iter().copied());
        return check(
            c,
            format!(
                "학번과 이름이 서로 다른 사람을 가리켜요: 학번 {}, 이름 {}",
                list(roster, &[p]),
                list(roster, &others)
            ),
            hits,
        );
    }
    if !named.is_empty() {
        let strays: Vec<usize> = weak.iter().copied().filter(|q| !named.contains(q)).collect();
        if let [p] = named[..] {
            if strays.is_empty() {
                let h = hits.iter().find(|h| h.person == p && h.bounded).map(quote).unwrap_or_default();
                return one(p, format!("이름 '{h}'{} 맞아요", ko::i(&h)), hits);
            }
            let mut c = named.clone();
            c.extend(strays.iter().copied());
            return check(
                c,
                format!("이름이 둘 이상 보여요: {}", list(roster, &[p])) + ", " + &list(roster, &strays),
                hits,
            );
        }
        let same_name = named.iter().all(|&q| roster.people[q].name.trim() == roster.people[named[0]].name.trim());
        let reason = if same_name {
            format!("동명이인이에요: {} (파일 이름에 학번이 없어 구분할 수 없어요)", list(roster, &named))
        } else {
            format!("이름이 둘 이상 들어 있어요: {}", list(roster, &named))
        };
        return check(named, reason, hits);
    }
    if !weak.is_empty() {
        let h = hits.iter().find(|h| !h.bounded).map(quote).unwrap_or_default();
        let reason = format!(
            "'{h}'{} 다른 글자에 붙어 있어 같은 사람인지 확인이 필요해요 (후보: {})",
            ko::i(&h),
            list(roster, &weak)
        );
        return check(weak, reason, hits);
    }
    Match {
        kind: Kind::None,
        person: None,
        candidates: Vec::new(),
        hits,
        reason: String::from("명단의 학번·이름이 파일 이름에 없어요"),
    }
}

/// [`match_roster`] for a whole folder, plus who has no file and who has more than one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// One match per file, in input order.
    pub matches: Vec<Match>,
    /// People with no file matched to them for sure.
    pub missing: Vec<usize>,
    /// People matched for sure by two or more files: (person, files).
    pub duplicates: Vec<(usize, Vec<usize>)>,
}

/// Matches every name and lists the people without a file.
pub fn report<'a>(names: impl IntoIterator<Item = &'a str>, roster: &Roster) -> Report {
    let matches: Vec<Match> = names.into_iter().map(|n| match_roster(n, roster)).collect();
    let mut by_person: Vec<Vec<usize>> = alloc::vec![Vec::new(); roster.people.len()];
    for (f, m) in matches.iter().enumerate() {
        if let Some(p) = m.person {
            by_person[p].push(f);
        }
    }
    let missing = (0..roster.people.len()).filter(|&p| by_person[p].is_empty()).collect();
    let duplicates = by_person.into_iter().enumerate().filter(|(_, f)| f.len() > 1).collect();
    Report { matches, missing, duplicates }
}

/// Splits CSV or TSV text into rows of cells (RFC 4180 quotes; the delimiter is a tab when
/// the first line has one, otherwise a comma).
pub fn parse_table(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let delim = if text.lines().next().is_some_and(|l| l.contains('\t')) { '\t' } else { ',' };
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        any = true;
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cell.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' && cell.is_empty() {
            quoted = true;
        } else if c == delim {
            row.push(core::mem::take(&mut cell));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(core::mem::take(&mut cell));
            rows.push(core::mem::take(&mut row));
            any = false;
        } else {
            cell.push(c);
        }
    }
    if any {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    rows
}

impl Roster {
    /// A roster from table rows. A header row is recognised when one of its cells is
    /// `학번`/`id`/`번호표` or `이름`/`성명`/`name`; `별칭`/`별명`/`alias` cells are aliases
    /// and any other column is a field. Without a header the columns are number, name, then
    /// aliases.
    pub fn from_rows(rows: &[Vec<String>]) -> Roster {
        let is_id = |h: &str| matches!(h.trim().to_lowercase().as_str(), "학번" | "id" | "번호표" | "사번");
        let is_name = |h: &str| matches!(h.trim().to_lowercase().as_str(), "이름" | "성명" | "name");
        let is_alias = |h: &str| matches!(h.trim().to_lowercase().as_str(), "별칭" | "별명" | "alias");
        let header = rows.first().filter(|r| r.iter().any(|c| is_id(c) || is_name(c)));
        let mut people = Vec::new();
        match header {
            Some(h) => {
                for r in &rows[1..] {
                    let mut p = Person::default();
                    for (k, cell) in r.iter().enumerate() {
                        let col = h.get(k).map_or("", |s| s.trim());
                        let v = cell.trim();
                        if is_id(col) {
                            p.id = v.to_string();
                        } else if is_name(col) {
                            p.name = v.to_string();
                        } else if is_alias(col) {
                            if !v.is_empty() {
                                p.aliases.push(v.to_string());
                            }
                        } else if !col.is_empty() {
                            p.fields.push((col.to_string(), v.to_string()));
                        }
                    }
                    if !p.id.is_empty() || !p.name.is_empty() {
                        people.push(p);
                    }
                }
            }
            None => {
                for r in rows {
                    let p = Person {
                        id: r.first().map_or("", |s| s.trim()).to_string(),
                        name: r.get(1).map_or("", |s| s.trim()).to_string(),
                        aliases: r.iter().skip(2).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
                        fields: Vec::new(),
                    };
                    if !p.id.is_empty() || !p.name.is_empty() {
                        people.push(p);
                    }
                }
            }
        }
        Roster { people }
    }

    /// [`Roster::from_rows`] of [`parse_table`].
    pub fn from_csv(text: &str) -> Roster {
        Roster::from_rows(&parse_table(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn roster() -> Roster {
        Roster {
            people: vec![
                Person::new("10201", "이민"),
                Person::new("10202", "이민수"),
                Person::new("10203", "김철수"),
                Person::new("10204", "김철수"),
                Person { aliases: vec![String::from("Minji")], ..Person::new("10205", "박민지") },
            ],
        }
    }

    #[test]
    fn cases() {
        let r = roster();
        let m = match_roster("이민수_독후감.hwp", &r);
        assert_eq!((m.kind, m.person), (Kind::One, Some(1)));
        let m = match_roster("이민_독후감.hwp", &r);
        assert_eq!((m.kind, m.person), (Kind::One, Some(0)));
        let m = match_roster("김철수 독후감.hwp", &r);
        assert_eq!(m.kind, Kind::Check);
        assert!(m.reason.contains("동명이인"), "{}", m.reason);
        let m = match_roster("10204 김철수.hwp", &r);
        assert_eq!((m.kind, m.person), (Kind::One, Some(3)));
        let m = match_roster("10203.hwp", &r);
        assert_eq!((m.kind, m.person), (Kind::One, Some(2)));
        let m = match_roster("2026102031.hwp", &r);
        assert_eq!(m.kind, Kind::None);
        let m = match_roster("minji-report.docx", &r);
        assert_eq!((m.kind, m.person), (Kind::One, Some(4)));
        let m = match_roster("이민수보고서.hwp", &r);
        assert_eq!(m.kind, Kind::Check);
        let m = match_roster("2반이민수.hwp", &r);
        assert_eq!((m.kind, m.person), (Kind::One, Some(1)));
        let m = match_roster("10201_이민수.hwp", &r);
        assert_eq!(m.kind, Kind::Check);
        let m = match_roster(&norm::nfd("이민수_독후감.hwp"), &r);
        assert_eq!((m.kind, m.person), (Kind::One, Some(1)));
    }

    #[test]
    fn table() {
        let r = Roster::from_csv("\u{FEFF}학번,이름,반\r\n10201,홍길동,2\r\n\"10202\",\"김 \"\"철수\"\"\",2\n");
        assert_eq!(r.people.len(), 2);
        assert_eq!(r.people[1].name, "김 \"철수\"");
        assert_eq!(r.people[0].get("반"), Some("2"));
    }
}
