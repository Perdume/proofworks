//! Checkbox options: learned from the answers, and one answer split by them.
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

/// Compare strings with the numbers inside them as numbers (`2학년` < `10학년`).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    fn chunks(s: &str) -> Vec<(bool, &str)> {
        let mut v = Vec::new();
        let mut start = 0;
        let mut digit = None;
        for (i, c) in s.char_indices() {
            let d = c.is_ascii_digit();
            if digit.is_some_and(|x| x != d) {
                v.push((digit.unwrap_or(false), &s[start..i]));
                start = i;
            }
            digit = Some(d);
        }
        if start < s.len() {
            v.push((digit.unwrap_or(false), &s[start..]));
        }
        v
    }
    let (x, y) = (chunks(a), chunks(b));
    for (p, q) in x.iter().zip(&y) {
        let o = match (p.0, q.0) {
            (true, true) => {
                let (pt, qt) = (p.1.trim_start_matches('0'), q.1.trim_start_matches('0'));
                pt.len().cmp(&qt.len()).then(pt.cmp(qt))
            }
            _ => p.1.cmp(q.1),
        };
        if o.is_ne() {
            return o;
        }
    }
    x.len().cmp(&y.len()).then(a.cmp(b))
}

fn open_bracket(t: &str) -> bool {
    t.matches(['(', '[', '{', '（', '「', '『', '<', '〈']).count()
        > t.matches([')', ']', '}', '）', '」', '』', '>', '〉']).count()
}

/// Options of a checkbox question learned from its answers (P30
/// `learn_opts`), in the form's order, and the learned options that joined
/// pieces only because one always followed the other (no bracket): those
/// may be two options always chosen together, so they are to be checked.
///
/// Google joins the chosen options with `", "` in the form's order, so an
/// option with a comma inside (`기타(학원, 과외 등)`, `상담, 진로 지도`)
/// splits wrongly at every comma. A piece is joined to the next one when its
/// brackets are left open, or when it never ends an answer and the same
/// piece always follows it. With 20 answers or more, an option only one
/// respondent wrote is Google's typed `기타` answer and is left out.
pub fn learn_choices(values: &[&str]) -> (Vec<String>, Vec<String>) {
    let answers: Vec<Vec<&str>> = values
        .iter()
        .map(|x| x.trim())
        .filter(|x| !x.is_empty())
        .map(|x| x.split(", ").map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>())
        .filter(|p| !p.is_empty())
        .collect();
    let mut follow: BTreeMap<&str, BTreeMap<&str, usize>> = BTreeMap::new();
    let mut last: BTreeMap<&str, usize> = BTreeMap::new();
    for ts in &answers {
        *last.entry(ts[ts.len() - 1]).or_default() += 1;
        for w in ts.windows(2) {
            *follow.entry(w[0]).or_default().entry(w[1]).or_default() += 1;
        }
    }
    let glued = |t: &str| last.get(t).copied().unwrap_or(0) == 0 && follow.get(t).is_some_and(|f| f.len() == 1);
    let mut opts: BTreeMap<String, bool> = BTreeMap::new(); // option -> joined by the follow rule only
    let mut seqs: Vec<Vec<String>> = Vec::new();
    for ts in &answers {
        let mut seq = Vec::new();
        let mut i = 0;
        while i < ts.len() {
            let mut o = ts[i].to_string();
            let mut by_follow = false;
            let mut tail = ts[i];
            while i + 1 < ts.len() {
                if open_bracket(&o) {
                } else if glued(tail) {
                    by_follow = true;
                } else {
                    break;
                }
                i += 1;
                o.push_str(", ");
                o.push_str(ts[i]);
                tail = ts[i];
            }
            let e = opts.entry(o.clone()).or_insert(by_follow);
            *e = *e && by_follow;
            seq.push(o);
            i += 1;
        }
        seqs.push(seq);
    }
    let mut uses: BTreeMap<&str, usize> = BTreeMap::new();
    for s in &seqs {
        let mut seen: Vec<&str> = s.iter().map(String::as_str).collect();
        seen.sort_unstable();
        seen.dedup();
        for o in seen {
            *uses.entry(o).or_default() += 1;
        }
    }
    let keep = |o: &str| answers.len() < 20 || uses.get(o).copied().unwrap_or(0) >= 2;
    let list: Vec<String> = opts.keys().filter(|o| keep(o)).cloned().collect();
    let order = form_order(&list, &seqs);
    let unsure = order.iter().filter(|o| opts.get(*o).copied().unwrap_or(false)).cloned().collect();
    (order, unsure)
}

/// Order options as the form lists them: Google joins the chosen options in
/// option order, so "a before b" in one answer means a comes first. Kahn's
/// algorithm on the majority precedence; ties and cycles by natural order,
/// an option starting with `기타` after the others.
#[allow(clippy::needless_range_loop)] // a square matrix by index reads plainest
fn form_order(list: &[String], seqs: &[Vec<String>]) -> Vec<String> {
    let idx: BTreeMap<&str, usize> = list.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
    let n = list.len();
    let mut before = vec![vec![0usize; n]; n];
    for s in seqs {
        let ids: Vec<usize> = s.iter().filter_map(|o| idx.get(o.as_str()).copied()).collect();
        for a in 0..ids.len() {
            for b in a + 1..ids.len() {
                before[ids[a]][ids[b]] += 1;
            }
        }
    }
    let mut indeg = vec![0usize; n];
    for a in 0..n {
        for b in 0..n {
            if before[a][b] > before[b][a] {
                indeg[b] += 1;
            }
        }
    }
    let mut done = vec![false; n];
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let free: Vec<usize> = (0..n).filter(|&i| !done[i] && indeg[i] == 0).collect();
        let pool: Vec<usize> = if free.is_empty() { (0..n).filter(|&i| !done[i]).collect() } else { free };
        // ties: "기타…" last (forms list it last), then natural order
        let last = |i: usize| list[i].starts_with("기타");
        let pick = pool
            .into_iter()
            .min_by(|&a, &b| last(a).cmp(&last(b)).then_with(|| natural_cmp(&list[a], &list[b])))
            .unwrap_or(0);
        done[pick] = true;
        for b in 0..n {
            if before[pick][b] > before[b][pick] && indeg[b] > 0 {
                indeg[b] -= 1;
            }
        }
        out.push(list[pick].clone());
    }
    out
}

/// The longest option that starts at byte `i` of `x` and ends at `", "` or
/// the end of `x`.
fn match_at(x: &str, i: usize, choices: &[String]) -> Option<(usize, usize)> {
    let rest = &x[i..];
    choices
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            !o.is_empty()
                && rest.starts_with(o.as_str())
                && (rest.len() == o.len() || rest[o.len()..].starts_with(", "))
        })
        .max_by_key(|(_, o)| o.len())
        .map(|(k, o)| (k, o.len()))
}

/// Split one checkbox answer with an option list: at each place the
/// longest option that ends at `", "` or the end. Pieces no option matches,
/// up to the next option, are one typed `기타` answer (Google puts it last,
/// and it may hold commas). Returns the indices of the chosen options (each
/// once, in answer order) and the typed answers.
pub fn split_check(value: &str, choices: &[String]) -> (Vec<usize>, Vec<String>) {
    let x = value.trim();
    let mut chosen = Vec::new();
    let mut other = Vec::new();
    let mut i = 0;
    while i < x.len() {
        match match_at(x, i, choices) {
            Some((k, len)) => {
                if !chosen.contains(&k) {
                    chosen.push(k);
                }
                i += len;
            }
            None => {
                // unmatched pieces up to the next place an option matches
                let start = i;
                let mut end = x[i..].find(", ").map_or(x.len(), |e| i + e);
                while end < x.len() && match_at(x, end + 2, choices).is_none() {
                    end = x[end + 2..].find(", ").map_or(x.len(), |e| end + 2 + e);
                }
                let piece = x[start..end].trim();
                if !piece.is_empty() {
                    other.push(piece.to_string());
                }
                i = end;
            }
        }
        if x[i..].starts_with(", ") {
            i += 2;
        }
    }
    (chosen, other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn checkbox_learning() {
        let vals = [
            "독서, 기타(학원, 과외 등)",
            "운동, 코딩",
            "독서, 운동, 코딩",
            "기타(학원, 과외 등)",
            "독서",
            "상담, 진로 지도, 동아리",
            "급식, 상담, 진로 지도",
            "상담, 진로 지도",
            "급식",
            "운동",
        ];
        let (opts, unsure) = learn_choices(&vals);
        assert!(opts.contains(&"기타(학원, 과외 등)".to_string()), "{opts:?}");
        assert!(opts.contains(&"상담, 진로 지도".to_string()), "{opts:?}");
        assert_eq!(unsure, s(&["상담, 진로 지도"]));
        assert!(opts.iter().position(|o| o == "독서") < opts.iter().position(|o| o == "운동"));
        let (k, rest) = split_check("독서, 기타(학원, 과외 등)", &opts);
        assert_eq!(k.len(), 2);
        assert!(rest.is_empty());
        let (k, rest) = split_check("독서, 피아노, 운동", &s(&["독서", "운동"]));
        assert_eq!((k, rest), (vec![0, 1], s(&["피아노"])));
        let (k, rest) = split_check("독서, 피아노, 바이올린", &s(&["독서", "운동"]));
        assert_eq!((k, rest), (vec![0], s(&["피아노, 바이올린"])));
        let (k, rest) = split_check("피아노, 바이올린, 운동", &s(&["독서", "운동"]));
        assert_eq!((k, rest), (vec![1], s(&["피아노, 바이올린"])));
        assert_eq!(split_check("", &s(&["a"])), (vec![], vec![]));
        assert_eq!(split_check("a, a", &s(&["a"])), (vec![0], vec![]));
        assert_eq!(natural_cmp("2학년", "10학년"), Ordering::Less);
    }
}
