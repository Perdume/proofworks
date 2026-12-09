//! "이 배정이 최선인지 확인": the result workbook handed back. Everything the check needs is in
//! it: the choices of every student and the result (학생별 결과), the capacities (동아리별
//! 인원), the settings and the potentials (증명서). The club sheets must agree with the student
//! sheet. Sorting or filtering the student sheet is fine (rows are matched by 순번); moving a
//! student, or any other change to who goes where, is refused, and the students who differ
//! from the best assignment are listed.

use choicealloc::cert::Certificate;
use choicealloc::prefs;

use crate::export::{CERT, CLUBS, STUDENTS};
use crate::json::push_str;
use crate::names::{norm, rank_of};
use crate::table::heading;

/// A student whose place differs from the best assignment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    /// 순번.
    pub seq: usize,
    /// Student number and name.
    pub label: String,
    /// Club in the file ("" for none).
    pub now: String,
    /// Club in the best assignment ("" for none).
    pub best: String,
}

/// The verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// The assignment in the file is the best for its stated problem.
    pub best: bool,
    /// What to tell the user.
    pub message: String,
    /// Students who differ from the best assignment (when it is not the best).
    pub changed: Vec<Changed>,
    /// Students and clubs in the file.
    pub size: (usize, usize),
    /// The checker's own reason (for the technical details), empty when best.
    pub detail: String,
}

fn col(h: &[String], names: &[&str]) -> Option<usize> {
    h.iter().position(|c| names.iter().any(|n| heading(c) == *n))
}

fn changed(why: &str) -> Verdict {
    Verdict { best: false, message: format!("최선이 아니거나 바뀐 결과예요: {why}"), changed: Vec::new(), size: (0, 0), detail: String::new() }
}

/// The checker's reason (choicealloc, in English) in plain words.
fn plain(why: &str) -> &'static str {
    if why.contains("not one of the choices") || why.contains("is not allowed") {
        "지망하지 않은 동아리에 들어간 학생이 있어요"
    } else if why.contains("forbidden") {
        "작년과 같은 동아리에 들어간 학생이 있어요"
    } else if why.contains("fixed place") {
        "고정 배정이 빠졌거나 바뀌었어요"
    } else if why.contains("twice") || why.contains("needs") || why.contains("demand") {
        "한 학생이 여러 동아리에 들어가 있어요"
    } else if why.contains("capacity") {
        "정원을 넘은 동아리가 있어요"
    } else if why.contains("cost") {
        "같은 조건에서 더 나은 배정이 있어요"
    } else {
        "증명서와 맞지 않아요"
    }
}

/// Check a result workbook. `Err` when it is not a result workbook at all.
pub fn verify_xlsx(bytes: &[u8]) -> Result<Verdict, String> {
    let sheets = crate::table::read_sheets(bytes)?;
    let get = |name: &str| sheets.iter().find(|(n, _)| n == name).map(|(_, r)| r);
    let (Some(students), Some(clubs), Some(cert_rows)) = (get(STUDENTS), get(CLUBS), get(CERT)) else {
        return Err(format!("동아리 배정 결과 파일이 아니에요 ('{STUDENTS}', '{CLUBS}', '{CERT}' 시트가 있어야 해요)"));
    };
    // the certificate
    let mut chunks: Vec<(usize, &str)> = cert_rows
        .iter()
        .filter_map(|r| {
            let k = r.first()?.strip_prefix("조각")?.trim().parse::<usize>().ok()?;
            Some((k, r.get(1).map_or("", String::as_str)))
        })
        .collect();
    chunks.sort_by_key(|c| c.0);
    let json: String = chunks.iter().map(|c| c.1).collect();
    if json.is_empty() {
        return Err("증명서 시트에 증명서가 없어요".into());
    }
    let cert = Certificate::from_json(&json).map_err(|e| format!("증명서를 읽지 못했어요 ({e})"))?;
    // clubs
    let ch = clubs.first().ok_or("동아리별 인원 시트가 비어 있어요")?;
    let (Some(cn), Some(cc)) = (col(ch, &["동아리"]), col(ch, &["정원"])) else {
        return Err("동아리별 인원 시트에 '동아리'와 '정원' 열이 없어요".into());
    };
    let cs = col(ch, &["시트"]);
    let mut names: Vec<String> = Vec::new();
    let mut caps: Vec<u32> = Vec::new();
    let mut club_sheet: Vec<String> = Vec::new();
    for r in &clubs[1..] {
        let name = norm(r.get(cn).map_or("", String::as_str));
        if name.is_empty() {
            continue;
        }
        let Some(cap) = r.get(cc).and_then(|c| crate::table::count(c)) else {
            return Ok(changed(&format!("'{name}'의 정원을 읽지 못했어요")));
        };
        names.push(name);
        caps.push(cap);
        club_sheet.push(cs.and_then(|c| r.get(c)).cloned().unwrap_or_default());
    }
    // students
    let sh = students.first().ok_or("학생별 결과 시트가 비어 있어요")?;
    let Some(sq) = col(sh, &["순번"]) else {
        return Err("학생별 결과 시트에 '순번' 열이 없어요".into());
    };
    let Some(ac) = col(sh, &["배정"]) else {
        return Err("학생별 결과 시트에 '배정' 열이 없어요".into());
    };
    let idc = col(sh, &["학번"]);
    let nc = col(sh, &["이름"]);
    let mut choice_cols: Vec<(u32, usize)> = sh
        .iter()
        .enumerate()
        .filter(|(_, h)| heading(h).ends_with("지망") && heading(h) != "지망")
        .filter_map(|(k, h)| rank_of(h).map(|r| (r, k)))
        .collect();
    choice_cols.sort();
    let n = cert.people;
    let mut seen = vec![false; n];
    let mut prefs_of: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut assign: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut labels: Vec<String> = vec![String::new(); n];
    let index = |name: &str| names.iter().position(|x| *x == norm(name)).map(|j| j as u32);
    let mut rows = 0;
    for r in &students[1..] {
        let s = r.get(sq).map_or("", |c| c.trim());
        if s.is_empty() {
            continue;
        }
        rows += 1;
        let Some(i) = s.parse::<usize>().ok().filter(|&i| i >= 1 && i <= n).map(|i| i - 1) else {
            return Ok(changed(&format!("순번 '{s}'이(가) 증명서의 학생 수({n}명)와 맞지 않아요")));
        };
        if seen[i] {
            return Ok(changed(&format!("순번 {s}이(가) 두 번 나와요")));
        }
        seen[i] = true;
        let cellv = |c: Option<usize>| c.and_then(|c| r.get(c)).map_or("", |x| x.as_str()).to_string();
        labels[i] = [cellv(idc), cellv(nc)].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" ");
        for &(_, c) in &choice_cols {
            let v = cellv(Some(c));
            if v.trim().is_empty() {
                continue;
            }
            match index(&v) {
                Some(j) => prefs_of[i].push(j),
                None => return Ok(changed(&format!("순번 {s}의 지망 '{v}'은(는) 동아리별 인원 시트에 없는 이름이에요"))),
            }
        }
        let a = cellv(Some(ac));
        if !a.trim().is_empty() {
            match index(&a) {
                Some(j) => assign[i].push(j),
                None => return Ok(changed(&format!("순번 {s}의 배정 '{a}'은(는) 동아리별 인원 시트에 없는 이름이에요"))),
            }
        }
    }
    if rows != n || seen.iter().any(|x| !x) {
        return Ok(changed(&format!("학생 줄이 빠졌거나 늘었어요 (증명서 {n}명, 파일 {rows}줄)")));
    }
    if names.len() != cert.places {
        return Ok(changed(&format!("동아리 수가 달라요 (증명서 {}곳, 파일 {}곳)", cert.places, names.len())));
    }
    // the club sheets agree with the student sheet
    for (j, sheet) in club_sheet.iter().enumerate() {
        if sheet.is_empty() {
            continue;
        }
        let Some(rows) = get(sheet) else {
            return Ok(changed(&format!("'{}' 시트가 없어요", names[j])));
        };
        let mut listed: Vec<usize> = rows
            .iter()
            .skip(1)
            .filter_map(|r| r.get(col(&rows[0], &["순번"]).unwrap_or(0)))
            .filter_map(|c| c.trim().parse::<usize>().ok())
            .collect();
        listed.sort();
        let want: Vec<usize> = (0..n).filter(|&i| assign[i].first() == Some(&(j as u32))).map(|i| i + 1).collect();
        if listed != want {
            return Ok(changed(&format!("'{}' 시트의 명단이 학생별 결과와 달라요", names[j])));
        }
    }
    let inst = match cert.choice_instance(caps, prefs_of) {
        Ok(i) => i,
        Err(e) => return Ok(changed(&e)),
    };
    let size = (n, names.len());
    match prefs::verify(&inst, &assign, &cert.potentials, Some(cert.cost)) {
        Ok(()) => Ok(Verdict {
            best: true,
            message: format!("최선이에요: 이 배정은 같은 조건에서 정책({})에 맞는 가장 좋은 배정이에요. 학생 {n}명, 동아리 {}곳을 증명서로 확인했어요", cert_policy(&cert), names.len()),
            changed: Vec::new(),
            size,
            detail: String::new(),
        }),
        Err(why) => {
            // the best assignment for the stated problem, to show who differs
            let mut list = Vec::new();
            if let Ok(best) = prefs::solve(&inst) {
                for i in 0..n {
                    if best.assign[i] != assign[i] {
                        let name = |a: &Vec<u32>| a.first().map_or(String::new(), |&j| names[j as usize].clone());
                        list.push(Changed { seq: i + 1, label: labels[i].clone(), now: name(&assign[i]), best: name(&best.assign[i]) });
                    }
                }
            }
            let who = if list.is_empty() { String::new() } else { format!(" 증명서가 가리키는 최선의 배정과 {}명이 달라요.", list.len()) };
            Ok(Verdict { best: false, message: format!("최선이 아니거나 바뀐 결과예요: {}.{who}", plain(&why.0)), changed: list, size, detail: why.0 })
        }
    }
}

fn cert_policy(c: &Certificate) -> &'static str {
    match &c.settings {
        choicealloc::cert::Settings::Choices { policy, .. } => crate::assign::policy_words(*policy).0,
        _ => "",
    }
}

/// The verdict as JSON.
pub fn verdict_json(v: &Verdict) -> String {
    let mut o = format!("{{\"ok\":{},\"verdict\":\"{}\",\"message\":", v.best, if v.best { "best" } else { "changed" });
    push_str(&mut o, &v.message);
    o.push_str(",\"detail\":");
    push_str(&mut o, &v.detail);
    o.push_str(&format!(",\"students\":{},\"clubs\":{},\"changed\":[", v.size.0, v.size.1));
    for (k, c) in v.changed.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push_str(&format!("{{\"seq\":{},\"label\":", c.seq));
        push_str(&mut o, &c.label);
        o.push_str(",\"now\":");
        push_str(&mut o, &c.now);
        o.push_str(",\"best\":");
        push_str(&mut o, &c.best);
        o.push('}');
    }
    o.push_str("]}");
    o
}
