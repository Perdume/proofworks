//! The Excel list (.xlsx, written by ooxml, packed by zipkit): one sheet of pairs, one of the
//! shared passages, one of the passages many files share when there are any, one of the files
//! read and not read, one of how they were compared.
//! The same check gives the same bytes (no date, no random name).

use crate::{Check, excerpt, input};
use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter};
use simdoc::json::Offsets;

fn t(s: &str) -> (Value<'_>, Look) {
    (Value::Text(s), Look::default())
}

fn n(s: &str) -> (Value<'_>, Look) {
    (Value::Number(s), Look::default())
}

/// One decimal place, as a percentage.
fn pct(x: f64) -> String {
    let v = (x * 1000.0).round() / 10.0;
    if v.fract() == 0.0 { format!("{}", v as u64) } else { format!("{v:.1}") }
}

/// The workbook's bytes.
pub fn workbook(c: &Check) -> Vec<u8> {
    let mut w = WorkbookWriter::new();
    let header = |w: &mut WorkbookWriter, cols: &[&str]| {
        let bold = Look { bold: true, ..Look::default() };
        let row: Vec<(Value<'_>, Look)> = cols.iter().map(|c| (Value::Text(c), bold)).collect();
        w.push_row_styled(&row);
    };
    let name = |i: usize| c.docs[i].name.as_str();

    // 짝: one row per pair, most shared text first
    w.start_sheet("같은 구간이 있는 짝", SheetOptions { header_rows: 1, text_columns: vec![1, 2], autofilter: true });
    header(
        &mut w,
        &[
            "순위",
            "과제 1",
            "과제 2",
            "같은 글자 수",
            "과제 1에서 비율(%)",
            "과제 2에서 비율(%)",
            "같은 구간 수",
            "가장 긴 구간(글자)",
            "같은 지문 수",
            "알림",
            "가장 긴 같은 구간",
        ],
    );
    for (k, p) in c.pairs.iter().enumerate() {
        let note = if c.same_file(p) {
            String::from("파일이 통째로 똑같음")
        } else if c.identical(p) {
            String::from(if c.whole(p) {
                "글 전체가 같음"
            } else {
                "읽은 글자는 모두 같음(그림은 비교하지 않음)"
            })
        } else if let Some(v) = p.via {
            format!("다른 글({})을 거친 베끼기일 수 있음", name(v))
        } else {
            String::new()
        };
        let longest = p.spans.iter().max_by_key(|s| s.len()).map(|s| excerpt(&c.corpus.text(p.a)[s.a.clone()], 200));
        let (rank, chars, sa, sb, spans, long, fps) = (
            (k + 1).to_string(),
            p.shared_chars.to_string(),
            pct(p.score_a()),
            pct(p.score_b()),
            p.spans.len().to_string(),
            c.longest(p).to_string(),
            p.shared_fingerprints.to_string(),
        );
        let fill = if note.is_empty() { Fill::None } else { Fill::Changed };
        w.push_row_styled(&[
            n(&rank),
            t(name(p.a)),
            t(name(p.b)),
            n(&chars),
            n(&sa),
            n(&sb),
            n(&spans),
            n(&long),
            n(&fps),
            (Value::Text(&note), Look { fill, ..Look::default() }),
            t(longest.as_deref().unwrap_or("")),
        ]);
    }

    // 같은 구간: every passage, in the pairs' order
    w.start_sheet("같은 구간", SheetOptions { header_rows: 1, text_columns: vec![1, 3], autofilter: true });
    header(&mut w, &["짝 순위", "과제 1", "과제 1 줄", "과제 2", "과제 2 줄", "글자 수", "과제 1의 글", "과제 2의 글"]);
    let offs: Vec<Offsets> = (0..c.corpus.len()).map(|i| Offsets::new(c.corpus.text(i))).collect();
    for (k, p) in c.pairs.iter().enumerate() {
        for s in &p.spans {
            let (rank, la, lb, len) = (
                (k + 1).to_string(),
                offs[p.a].at(s.a.start).1.to_string(),
                offs[p.b].at(s.b.start).1.to_string(),
                s.len().to_string(),
            );
            w.push_row_styled(&[
                n(&rank),
                t(name(p.a)),
                n(&la),
                t(name(p.b)),
                n(&lb),
                n(&len),
                t(&c.corpus.text(p.a)[s.a.clone()]),
                t(&c.corpus.text(p.b)[s.b.clone()]),
            ]);
        }
    }

    // 여러 파일에 함께 있는 글: said once, not in the pairs
    if !c.common.is_empty() {
        w.start_sheet(
            "여러 파일에 함께 있는 글",
            SheetOptions { header_rows: 1, text_columns: vec![0, 3], autofilter: true },
        );
        header(&mut w, &["글", "글자 수", "파일 수", "파일"]);
        for p in &c.common {
            let files: Vec<&str> = p.files.iter().map(|&i| name(i)).collect();
            let (chars, count, files) = (p.chars.to_string(), p.files.len().to_string(), files.join(", "));
            w.push_row_styled(&[t(c.common_text(p)), n(&chars), n(&count), t(&files)]);
        }
    }

    // 과제: every file, read or not
    w.start_sheet("과제 파일", SheetOptions { header_rows: 1, text_columns: vec![0], autofilter: true });
    header(&mut w, &["파일", "형식", "상태", "비교한 글자 수", "같은 구간이 있는 짝", "가장 높은 비율(%)", "알림"]);
    let twins = |name: &str| -> Option<String> {
        let g = c.same_files.iter().find(|g| g.iter().any(|n| n == name))?;
        let others: Vec<&str> = g.iter().map(String::as_str).filter(|n| *n != name).collect();
        Some(format!("통째로 똑같은 파일: {}.", others.join(", ")))
    };
    for (i, d) in c.docs.iter().enumerate() {
        let mine: Vec<f64> = c
            .pairs
            .iter()
            .filter_map(|p| {
                if p.a == i {
                    Some(p.score_a())
                } else if p.b == i {
                    Some(p.score_b())
                } else {
                    None
                }
            })
            .collect();
        let top = mine.iter().cloned().fold(0.0f64, f64::max);
        let (chars, count, top) = (c.corpus.own_len(i).to_string(), mine.len().to_string(), pct(top));
        let mut warn: Vec<String> = twins(&d.name).iter().chain(&d.unread).chain(&d.warnings).cloned().collect();
        if d.pictures > 0 && d.unread.is_none() {
            warn.push(format!("{}. 그림 속 글자는 비교하지 않았어요.", input::pictures_ko(d.format, d.pictures)));
        }
        let state = if d.unread.is_some() {
            (Value::Text("일부만 비교함"), Look { fill: Fill::Changed, ..Look::default() })
        } else {
            t("비교함")
        };
        let warn = warn.join(" ");
        w.push_row_styled(&[t(&d.name), t(d.format.label_ko()), state, n(&chars), n(&count), n(&top), t(&warn)]);
    }
    for s in &c.skipped {
        let msg = twins(&s.name).into_iter().chain([s.error.message_ko()]).collect::<Vec<_>>().join(" ");
        let red = Look { fill: Fill::Removed, ..Look::default() };
        w.push_row_styled(&[t(&s.name), t(""), (Value::Text("읽지 못함"), red), t(""), t(""), t(""), t(&msg)]);
    }

    // 설정
    w.start_sheet("비교 기준", SheetOptions::default());
    let o = c.corpus.options();
    let bold = Look { bold: true, ..Look::default() };
    w.push_row_styled(&[(Value::Text("과제 서로 베낀 곳 찾기 (copycheck)"), bold)]);
    w.push_row(&[]);
    let left: Vec<String> = c
        .handouts_skipped
        .iter()
        .map(|s| format!("{}: {}", s.name, s.error.message_ko()))
        .chain(c.handouts.iter().filter_map(|h| h.unread.as_ref().map(|u| format!("{}: {u}", h.name))))
        .collect();
    let lines: Vec<(String, String)> = vec![
        (String::from("비교한 과제"), format!("{}개", c.docs.len())),
        (String::from("읽지 못한 파일"), format!("{}개", c.skipped.len())),
        (String::from("일부만 읽은 파일"), format!("{}개", c.docs.iter().filter(|d| d.unread.is_some()).count())),
        (String::from("통째로 똑같은 파일"), format!("{}묶음", c.same_files.len())),
        (String::from("여러 파일에 함께 있는 글"), format!("{}곳(짝으로 세지 않음)", c.common.len())),
        (String::from("같은 구간이 있는 짝"), format!("{}쌍", c.pairs.len())),
        (
            String::from("찾는 기준"),
            format!(
                "띄어쓰기·문장부호와 상관없이 {}자 이상 같은 구간은 모두 찾아요(글자 {}개 단위, 창 {}).",
                o.guarantee(),
                o.k,
                o.w
            ),
        ),
        (
            String::from("보여 주는 짝"),
            if c.options.min_shared <= 1 {
                String::from("같은 지문이 하나라도 있는 짝")
            } else {
                format!(
                    "같은 지문이 {}개 이상이거나 {}자 이상 같은 구간이 있는 짝",
                    c.options.min_shared,
                    o.guarantee()
                )
            },
        ),
        (
            String::from("빼고 비교한 글"),
            if c.handouts.is_empty() {
                String::from("없음")
            } else {
                c.handouts.iter().map(|h| h.name.as_str()).collect::<Vec<_>>().join(", ")
            },
        ),
        (String::from("읽지 못해 빼지 못한 글"), if left.is_empty() { String::from("없음") } else { left.join(" ") }),
        (
            String::from("알아 둘 점"),
            String::from(
                "같은 구간이 있다는 사실과 위치만 보여 줘요. 인용·모둠 활동처럼 허용된 경우인지는 선생님이 판단해 주세요.",
            ),
        ),
    ];
    for (k, v) in &lines {
        w.push_row_styled(&[(Value::Text(k), bold), t(v)]);
    }

    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    let opt = zipkit::write::FileOptions::default();
    for part in &pkg.parts {
        // the parts are ASCII names and well under any limit: adding cannot fail
        let _ = z.add_file(part.name.as_bytes(), &part.data, &opt);
    }
    z.finish(b"")
}
