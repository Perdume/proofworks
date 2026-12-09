//! Hand-written cases: one per behaviour the documentation promises.
mod common;

use common::{s, table};
use tablediff::{
    AlignOptions, Columns, Dedupe, DiffOptions, Error, KOREAN_SYNONYMS, KeyOptions, MergeOptions, Normalize,
    SkipReason, Table, Why, align_headers, apply, diff_keyed, diff_unkeyed, json, merge, suggest_diff_keys,
    suggest_keys,
};

fn exact() -> DiffOptions {
    DiffOptions::default()
}

#[test]
fn keyed_reordered_columns() {
    let a = table(&["사번", "이름", "부서"], &[&["1", "김", "인사"], &["2", "이", "재무"], &["4", "최", "개발"]]);
    let b = table(
        &["부서", "사번", "이름", "비고"],
        &[&["영업", "1", "김", ""], &["개발", "3", "박", "신규"], &["개발", "4", "최", "x"]],
    );
    let d = diff_keyed(&a, &b, &[0], &exact()).unwrap();
    assert_eq!(d.columns.b_to_a, [Some(2), Some(0), Some(1), None]);
    assert_eq!((d.columns.added.clone(), d.columns.removed.clone()), (vec![3], vec![]));
    assert_eq!(d.added_rows, [1]);
    assert_eq!(d.added_cells, [s(&["개발", "3", "박", "신규"])]);
    assert_eq!(d.removed_rows, [1]);
    assert_eq!(d.matched, [(0, 0), (2, 2)]);
    assert_eq!(d.changed.len(), 1);
    let c = &d.changed[0];
    assert_eq!((c.key.clone(), c.row_a, c.row_b, c.col, c.col_b), (s(&["1"]), 0, 0, 2, 0));
    assert_eq!((c.old.as_str(), c.new.as_str()), ("인사", "영업"));
    assert_eq!(d.new_cells.len(), 1);
    assert_eq!((d.new_cells[0].row_b, d.new_cells[0].col_b, d.new_cells[0].value.as_str()), (2, 3, "x"));
    assert_eq!(apply(&d, &a).unwrap(), b);
    let sm = d.summary();
    assert_eq!((sm.added_rows, sm.removed_rows, sm.changed_rows, sm.changed_cells, sm.added_cols), (1, 1, 1, 1, 1));
}

#[test]
fn duplicate_keys_pair_in_order() {
    let a = table(&["학번", "점수"], &[&["7", "90"], &["7", "80"], &["8", "70"]]);
    let b = table(&["학번", "점수"], &[&["7", "91"], &["8", "70"], &["7", "80"], &["7", "60"]]);
    let d = diff_keyed(&a, &b, &[0], &exact()).unwrap();
    assert_eq!(d.matched, [(0, 0), (2, 1), (1, 2)]);
    assert_eq!(d.added_rows, [3]);
    assert_eq!(d.changed.len(), 1);
    assert_eq!((d.changed[0].old.as_str(), d.changed[0].new.as_str()), ("90", "91"));
    assert_eq!(d.dup_keys_a.len(), 1);
    assert_eq!((d.dup_keys_a[0].key.clone(), d.dup_keys_a[0].rows.clone()), (s(&["7"]), vec![0, 1]));
    assert_eq!(d.dup_keys_b[0].rows, [0, 2, 3]);
    assert_eq!(d.moved, [(1, 2)]);
}

#[test]
fn blank_keys_pair_only_with_equal_rows() {
    let a = table(&["코드", "품명", "수량"], &[&["", "볼펜", "3"], &["A1", "공책", "2"], &[" ", "합계", "5"]]);
    let b = table(&["코드", "품명", "수량"], &[&["A1", "공책", "4"], &["", "볼펜", "3"], &["", "합계", "7"]]);
    let d = diff_keyed(&a, &b, &[0], &exact()).unwrap();
    assert_eq!(d.blank_keys_a, [0, 2]);
    assert_eq!(d.blank_keys_b, [1, 2]);
    // "볼펜" pairs (equal cells); the two "합계" rows differ, so one is removed and one added
    // instead of a made-up change.
    assert!(d.matched.contains(&(0, 1)));
    assert_eq!((d.removed_rows.clone(), d.added_rows.clone()), (vec![2], vec![2]));
    assert_eq!(d.changed.len(), 1);
    assert_eq!(d.changed[0].new, "4");
    assert!(d.dup_keys_a.is_empty());
}

#[test]
fn normalization() {
    let a = table(&["id", "금액", "이름"], &[&["e1", "1,000", "Kim  Minsu"], &["e2", "２５", "lee"]]);
    let b = table(&["id", "금액", "이름"], &[&["E1 ", "1000.00", " kim minsu"], &["e2", "25", "LEE"]]);
    let d = diff_keyed(&a, &b, &[0], &exact()).unwrap();
    assert_eq!((d.added_rows.len(), d.removed_rows.len()), (1, 1));
    let loose = DiffOptions { normalize: Normalize::ALL, ..exact() };
    let d = diff_keyed(&a, &b, &[0], &loose).unwrap();
    assert!(d.is_empty(), "{:?}", d.changed);
    let only_spaces =
        DiffOptions { normalize: Normalize { spaces: true, ignore_case: true, ..Normalize::EXACT }, ..exact() };
    let d = diff_keyed(&a, &b, &[0], &only_spaces).unwrap();
    let changed: Vec<(&str, &str)> = d.changed.iter().map(|c| (c.old.as_str(), c.new.as_str())).collect();
    assert_eq!(changed, [("1,000", "1000.00"), ("２５", "25")]);
    // Leading zeros are a code, not a quantity.
    let n = Normalize::ALL;
    assert_ne!(n.apply("007"), n.apply("7"));
}

#[test]
fn keyed_moved_rows() {
    let a = table(&["k", "v"], &[&["1", "a"], &["2", "b"], &["3", "c"], &["4", "d"]]);
    let b = table(&["k", "v"], &[&["1", "a"], &["4", "d"], &["2", "b"], &["3", "c"]]);
    let d = diff_keyed(&a, &b, &[0], &exact()).unwrap();
    assert_eq!(d.moved, [(3, 1)]);
    assert!(diff_keyed(&a, &b, &[0], &DiffOptions { ignore_order: true, ..exact() }).unwrap().is_empty());
}

#[test]
fn unkeyed_insert_change_move() {
    let a = table(
        &["날짜", "내용", "금액"],
        &[
            &["1/1", "식비", "8000"],
            &["1/2", "교통", "1250"],
            &["1/3", "식비", "9000"],
            &["1/4", "도서", "15000"],
            &["1/5", "교통", "1250"],
        ],
    );
    let b = table(
        &["날짜", "내용", "금액"],
        &[
            &["1/1", "식비", "8000"],
            &["1/4", "도서", "15000"],
            &["1/2", "교통", "1250"],
            &["1/2", "간식", "3000"],
            &["1/3", "식비", "9500"],
            &["1/5", "교통", "1250"],
        ],
    );
    let d = diff_unkeyed(&a, &b, &exact());
    assert_eq!(d.moved, [(3, 1)]);
    assert_eq!(d.added_rows, [3]);
    assert!(d.removed_rows.is_empty());
    assert_eq!(d.changed.len(), 1);
    let c = &d.changed[0];
    assert_eq!((c.row_a, c.row_b, c.col, c.old.as_str(), c.new.as_str()), (2, 4, 2, "9000", "9500"));
    assert!(c.key.is_empty());
    assert_eq!(apply(&d, &a).unwrap(), b);
}

#[test]
fn unkeyed_pairs_by_similarity() {
    // Two rows replaced by two edited rows in the other order of similarity: each new row
    // pairs with the old row it shares most cells with, keeping order.
    let a = table(
        &["a", "b", "c", "d"],
        &[&["x", "1", "2", "3"], &["p", "q", "r", "s"], &["y", "4", "5", "6"], &["z", "z", "z", "z"]],
    );
    let b = table(
        &["a", "b", "c", "d"],
        &[&["x", "1", "2", "3"], &["y", "4", "5", "7"], &["new", "row", "with", "nothing"], &["z", "z", "z", "z"]],
    );
    let d = diff_unkeyed(&a, &b, &exact());
    assert!(d.matched.contains(&(2, 1)));
    assert_eq!((d.removed_rows.clone(), d.added_rows.clone()), (vec![1], vec![2]));
    assert_eq!(d.changed.len(), 1);
    // Without order, nothing is "changed": rows are equal or not.
    let d = diff_unkeyed(&a, &b, &DiffOptions { ignore_order: true, ..exact() });
    assert!(d.changed.is_empty());
    assert_eq!((d.removed_rows.len(), d.added_rows.len()), (2, 2));
}

#[test]
fn by_position() {
    let a = table(&["A", "B"], &[&["1", "2"]]);
    let b = table(&["X", "Y", "Z"], &[&["1", "3", "9"]]);
    let d = diff_unkeyed(&a, &b, &DiffOptions { columns: Columns::ByPosition, ..exact() });
    assert_eq!(d.columns.b_to_a, [Some(0), Some(1), None]);
    assert_eq!(d.changed.len(), 1);
    assert_eq!(apply(&d, &a).unwrap(), b);
}

#[test]
fn key_suggestions() {
    let t = table(
        &["순번", "이름", "사번", "부서"],
        &[
            &["1", "김", "E01", "인사"],
            &["2", "이", "E02", "인사"],
            &["3", "박", "E03", "재무"],
            &["4", "김", "E04", "재무"],
        ],
    );
    let k = suggest_keys(&t, &KeyOptions::default());
    let order: Vec<&str> = k.iter().map(|k| k.names[0].as_str()).collect();
    assert_eq!(&order[..2], ["사번", "이름"]);
    assert!(k[0].is_perfect() && k[0].name_hint);
    let row_no = k.iter().find(|k| k.names == ["순번"]).unwrap();
    assert!(row_no.row_number && row_no.is_perfect());
    assert_eq!(k.last().unwrap().names, ["순번"], "row numbers rank last");
    // No single key: (반, 번호) together.
    let t =
        table(&["반", "번호", "이름"], &[&["1", "1", "가"], &["1", "2", "나"], &["2", "1", "가"], &["2", "2", "라"]]);
    let k = suggest_keys(&t, &KeyOptions::default());
    assert_eq!(k[0].cols, [0, 1]);
    assert!(k[0].is_perfect());
    // Blank cells lower the score.
    let t = table(&["코드", "메모"], &[&["A", "x"], &["", "y"], &["C", "z"]]);
    let k = suggest_keys(&t, &KeyOptions::default());
    assert_eq!(k[0].names, ["메모"]);
    assert!((k[1].blank_ratio - 1.0 / 3.0).abs() < 1e-9);
    // Between versions: a column unique by chance has little overlap.
    let a = table(&["금액", "사번"], &[&["100", "E1"], &["200", "E2"], &["300", "E3"]]);
    let b = table(&["사번", "금액"], &[&["E1", "110"], &["E2", "210"], &["E3", "300"]]);
    let k = suggest_diff_keys(&a, &b, &KeyOptions::default());
    assert_eq!(k[0].names, ["사번"]);
    assert_eq!(k[0].overlap, Some(1.0));
    assert!((k[1].overlap.unwrap() - 1.0 / 5.0).abs() < 1e-9);
}

#[test]
fn header_alignment() {
    let heads = vec![
        s(&["이름", "연락처", "금액(원)", "비고", "비고", ""]),
        s(&["금액", " 이름", "전화번호", "비고", ""]),
        s(&["E-mail", "이름", "단가"]),
    ];
    let al = align_headers(&heads, &AlignOptions::default());
    assert_eq!(al.union, s(&["이름", "연락처", "금액(원)", "비고", "비고", "", "전화번호", "E-mail", "단가"]));
    assert_eq!(al.map[1], [Some(1), None, Some(0), Some(3), None, Some(4), Some(2), None, None]);
    assert!(al.is_lossless(&[6, 5, 3]));
    let why: Vec<(usize, usize, Why)> = al.fuzzy.iter().map(|f| (f.table, f.col, f.why)).collect();
    assert_eq!(why, [(1, 0, Why::Normalized), (1, 1, Why::Normalized)]);
    // Synonyms join 연락처 and 전화번호.
    let al2 = align_headers(&heads, &AlignOptions::with_synonyms(KOREAN_SYNONYMS));
    assert_eq!(al2.map[1][1], Some(2));
    assert!(al2.fuzzy.iter().any(|f| f.why == Why::Synonym && f.a == "연락처" && f.b == "전화번호"));
    // Without synonyms, they are suggested for the user to confirm, then joined by hand.
    let sug = al.suggest_joins(KOREAN_SYNONYMS);
    assert!(sug.iter().any(|j| (j.keep, j.other, j.why) == (1, 6, Why::Synonym)));
    let mut al3 = al.clone();
    al3.join(1, 6).unwrap();
    assert_eq!(al3.union.len(), 8);
    assert_eq!(al3.map[1][1], Some(2));
    assert!(al3.is_lossless(&[6, 5, 3]));
    assert!(al3.fuzzy.iter().any(|f| f.why == Why::Manual && f.b == "전화번호"));
    assert_eq!(al3.join(0, 1), Err(Error::JoinConflict { table: 0, keep: 0, other: 1 }));
    al3.drop_column(7).unwrap();
    assert!(!al3.is_lossless(&[6, 5, 3]));
    assert_eq!(al3.drop_column(99), Err(Error::UnionColumnOutOfRange { col: 99, len: 7 }));
    // Ambiguity is reported.
    let al = align_headers(&[s(&["단가(원)", "단가(USD)"]), s(&["단가"])], &AlignOptions::default());
    assert_eq!(al.fuzzy[0].alternatives, [1]);
}

#[test]
fn merging() {
    let t1 = table(&["주문번호", "상품", "수량"], &[&["1", "펜", "2"], &["2", "공책", "1"], &["합계", "", "3"]]);
    let t2 = table(
        &["상품", "주문번호", "수량", "메모"],
        &[&["펜", "1", "2", ""], &["", "", "", ""], &["지우개", "3", "1", "급함"], &["펜 ", "1", "2", ""]],
    );
    let tables = [t1, t2];
    let al = align_headers(&[tables[0].header.clone(), tables[1].header.clone()], &AlignOptions::default());
    let opts = MergeOptions {
        source_col: Some("출처".into()),
        source_labels: s(&["서울.xlsx", "부산.xlsx"]),
        dedupe: Dedupe::Exact,
        skip_blank_rows: true,
        skip_total_rows: true,
        ..MergeOptions::default()
    };
    let m = merge(&tables, &al, &opts).unwrap();
    assert_eq!(m.table.header, s(&["출처", "주문번호", "상품", "수량", "메모"]));
    assert_eq!(
        m.table.rows,
        vec![
            s(&["서울.xlsx", "1", "펜", "2", ""]),
            s(&["서울.xlsx", "2", "공책", "1", ""]),
            s(&["부산.xlsx", "3", "지우개", "1", "급함"]),
            s(&["부산.xlsx", "1", "펜 ", "2", ""]),
        ]
    );
    assert_eq!(m.duplicates.len(), 1);
    assert_eq!(
        (m.duplicates[0].table, m.duplicates[0].row, m.duplicates[0].first_table, m.duplicates[0].first_row),
        (1, 0, 0, 0)
    );
    let reasons: Vec<SkipReason> = m.skipped.iter().map(|x| x.reason).collect();
    assert_eq!(reasons, [SkipReason::Total, SkipReason::Blank]);
    // Normalized de-duplication also drops "펜 ".
    let m =
        merge(&tables, &al, &MergeOptions { dedupe: Dedupe::Normalized, normalize: Normalize::ALL, ..opts }).unwrap();
    assert_eq!(m.table.rows.len(), 3);
    assert!(merge(&tables[..1], &al, &MergeOptions::default()).is_err());
}

#[test]
fn errors_and_grids() {
    let a = table(&["k", "v"], &[&["1", "a"]]);
    let b = table(&["v"], &[&["a"]]);
    assert_eq!(diff_keyed(&a, &b, &[], &exact()).unwrap_err(), Error::NoKeyColumns);
    assert_eq!(diff_keyed(&a, &b, &[5], &exact()).unwrap_err(), Error::KeyColumnOutOfRange { col: 5, width: 2 });
    assert_eq!(diff_keyed(&a, &b, &[0], &exact()).unwrap_err(), Error::KeyColumnNotInB { col: 0, name: "k".into() });
    let d = diff_unkeyed(&a, &b, &exact());
    let other = table(&["k", "v"], &[&["1", "a"], &["2", "b"]]);
    assert_eq!(apply(&d, &other), Err(Error::BadDiff("row count of a")));
    // A sheet with a title row, a ragged row and a row longer than the header.
    let grid = vec![s(&["직원 명단 2025"]), s(&["사번", "이름"]), s(&["1"]), s(&["2", "이", "메모"])];
    let t = Table::from_grid(grid, 1);
    assert_eq!(t.header, s(&["사번", "이름", ""]));
    assert_eq!(t.rows, vec![s(&["1", "", ""]), s(&["2", "이", "메모"])]);
    assert_eq!(Table::from_grid(vec![], 3), Table::default());
    assert_eq!(t.column("이름"), Some(1));
}

#[test]
fn json_shapes() {
    let a = table(&["k", "v"], &[&["1", "a\"b"], &["2", "x"]]);
    let b = table(&["k", "v"], &[&["1", "a\nb"], &["3", "y"]]);
    let d = diff_keyed(&a, &b, &[0], &exact()).unwrap();
    let j = json::diff(&d, true);
    assert!(
        j.starts_with("{\"summary\":{\"rows_a\":2,\"rows_b\":2,\"added_rows\":1,\"removed_rows\":1,\"changed_rows\":1"),
        "{j}"
    );
    assert!(j.contains("\"old\":\"a\\\"b\",\"new\":\"a\\nb\""), "{j}");
    assert!(j.contains("\"matched\":[[0,0]]"), "{j}");
    let k = json::keys(&suggest_keys(&a, &KeyOptions::default()));
    assert!(k.starts_with("[{\"cols\":[0],\"names\":[\"k\"],\"unique_ratio\":1.000000"), "{k}");
}
