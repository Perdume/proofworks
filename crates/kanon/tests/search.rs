//! Search gate in Rust: the minimal passing nodes, with their figures, equal
//! a brute force that regroups the rows' generalized texts at every node of
//! the lattice; risk, classes, apply and unknown agree with the same
//! regrouping. (research/kanon/oracle.py does the same from the generator's
//! truth with numpy.)
mod common;
use common::*;
use kanon::{Column, Data, Hierarchy, Role, SearchOptions, Suppress};
use std::collections::{HashMap, HashSet};

struct Brute {
    /// per node: (suppressed rows, classes left, below-l classes)
    eval: HashMap<Vec<u8>, (usize, usize, usize)>,
}

fn groups(cols: &[Column], node: &[u8]) -> HashMap<Vec<String>, (usize, Vec<HashSet<String>>)> {
    let qi: Vec<(&Column, &Hierarchy)> = cols
        .iter()
        .filter_map(|c| match &c.role {
            Role::Quasi(h) => Some((c, h)),
            _ => None,
        })
        .collect();
    let se: Vec<&Column> = cols.iter().filter(|c| c.role == Role::Sensitive).collect();
    let n = cols.iter().map(|c| c.values.len()).max().unwrap_or(0);
    let mut g: HashMap<Vec<String>, (usize, Vec<HashSet<String>>)> = HashMap::new();
    for r in 0..n {
        let k: Vec<String> = qi
            .iter()
            .zip(node)
            .map(|((c, h), &lv)| key(h, c.values.get(r).map_or("", |s| s), lv as usize))
            .collect();
        let e = g
            .entry(k)
            .or_insert_with(|| (0, vec![HashSet::new(); se.len()]));
        e.0 += 1;
        for (j, c) in se.iter().enumerate() {
            e.1[j].insert(c.values.get(r).map_or("", |s| s.trim()).to_string());
        }
    }
    g
}

fn brute(cols: &[Column], tops: &[u8], k: usize, l: Option<usize>) -> Brute {
    let mut eval = HashMap::new();
    let mut node = vec![0u8; tops.len()];
    loop {
        let g = groups(cols, &node);
        let mut sup = 0;
        let mut left = 0;
        let mut below_l = 0;
        for (n, sets) in g.values() {
            let few = l.is_some_and(|l| sets.iter().any(|s| s.len() < l));
            if *n >= k && few {
                below_l += 1;
            }
            if *n < k || few {
                sup += n;
            } else {
                left += 1;
            }
        }
        eval.insert(node.clone(), (sup, left, below_l));
        // next node
        let mut i = tops.len();
        loop {
            if i == 0 {
                return Brute { eval };
            }
            i -= 1;
            if node[i] < tops[i] {
                node[i] += 1;
                break;
            }
            node[i] = 0;
        }
    }
}

fn minimal(b: &Brute, limit: usize) -> Vec<(Vec<u8>, usize, usize, usize)> {
    let pass: Vec<&Vec<u8>> = b
        .eval
        .iter()
        .filter(|(_, v)| v.0 <= limit)
        .map(|(n, _)| n)
        .collect();
    let mut out: Vec<_> = pass
        .iter()
        .filter(|n| {
            !pass
                .iter()
                .any(|m| m != *n && m.iter().zip(n.iter()).all(|(a, b)| a <= b))
        })
        .map(|n| {
            let v = b.eval[*n];
            ((*n).clone(), v.0, v.1, v.2)
        })
        .collect();
    out.sort();
    out
}

/// Small tables with the awkward parts: blank cells, unread values, a
/// partial custom table, two sensitive columns.
fn awkward(n: usize, seed: u64) -> Vec<Column> {
    let mut r = Rng::new(seed);
    let mut cols = people(n, false, seed);
    for (i, v) in cols[0].values.iter_mut().enumerate() {
        if i % 37 == 0 {
            *v = "".into();
        } else if i % 53 == 0 {
            *v = "모름".into();
        }
    }
    for (i, v) in cols[2].values.iter_mut().enumerate() {
        if i % 41 == 0 {
            *v = ["서울", "중구", "미상"][i % 3].into();
        }
    }
    let dept = ["내과", "외과", "소아과", "치과", "한방"];
    let map1: Vec<(String, String)> = vec![
        ("내과".into(), "의과".into()),
        ("외과".into(), "의과".into()),
        ("소아과".into(), "의과".into()),
        ("치과".into(), "치의과".into()),
    ];
    let map2: Vec<(String, String)> = vec![
        ("의과".into(), "의료".into()),
        ("치의과".into(), "의료".into()),
    ];
    cols.insert(
        2,
        Column {
            name: "과".into(),
            role: Role::Quasi(Hierarchy::Custom(vec![map1, map2])),
            values: (0..n)
                .map(|_| dept[r.below(5) as usize].to_string())
                .collect(),
        },
    );
    cols.push(Column {
        name: "약".into(),
        role: Role::Sensitive,
        values: (0..n).map(|_| format!("M{}", r.below(4))).collect(),
    });
    cols.push(Column {
        name: "이름".into(),
        role: Role::Identifier,
        values: (0..n).map(|i| format!("사람{i}")).collect(),
    });
    cols
}

#[test]
fn search_equals_brute_force() {
    let mut settings = 0;
    let mut nodes_total = 0;
    for (seed, n) in [(1u64, 400usize), (2, 900)] {
        let cols = awkward(n, seed);
        let levels: Vec<u8> = cols
            .iter()
            .filter_map(|c| match &c.role {
                Role::Quasi(h) => Some(h.levels() as u8 - 1),
                _ => None,
            })
            .collect();
        for (k, l) in [
            (2, None),
            (3, Some(2)),
            (5, None),
            (5, Some(3)),
            (10, Some(2)),
        ] {
            let full = brute(&cols, &levels, k, l);
            for sup in [0.0, 0.01, 0.05, 0.2] {
                for lim in [vec![], vec![Some(2), None, Some(1), Some(2), Some(3)]] {
                    let tops: Vec<u8> = levels
                        .iter()
                        .enumerate()
                        .map(|(i, &t)| lim.get(i).copied().flatten().map_or(t, |m| m.min(t)))
                        .collect();
                    let limit = (sup * n as f64 + 1e-9) as usize;
                    let within = Brute {
                        eval: full
                            .eval
                            .iter()
                            .filter(|(nd, _)| nd.iter().zip(&tops).all(|(a, b)| a <= b))
                            .map(|(a, b)| (a.clone(), *b))
                            .collect(),
                    };
                    let want = minimal(&within, limit);
                    let o = SearchOptions {
                        k,
                        l,
                        suppress_limit: sup,
                        max_levels: lim.clone(),
                        weights: vec![],
                    };
                    let (cands, stats) = kanon::try_search(&cols, &o).unwrap();
                    let mut got: Vec<_> = cands
                        .iter()
                        .map(|c| (c.node.clone(), c.suppressed, c.classes, c.below_l_classes))
                        .collect();
                    got.sort();
                    assert_eq!(got, want, "n={n} k={k} l={l:?} sup={sup} lim={lim:?}");
                    assert_eq!(stats.nodes, within.eval.len());
                    assert!(stats.evaluated <= stats.nodes);
                    for c in &cands {
                        let kept = n - c.suppressed;
                        assert!(
                            (c.avg_class
                                - if c.classes == 0 {
                                    0.0
                                } else {
                                    kept as f64 / c.classes as f64
                                })
                            .abs()
                                < 1e-9
                        );
                    }
                    settings += 1;
                    nodes_total += within.eval.len();
                }
            }
        }
    }
    println!(
        "search: {settings} settings (k, l with two sensitive columns, suppression, column limits) on tables with blanks, unread values and a partial custom table: minimal nodes and their figures = brute force over {nodes_total} nodes"
    );
}

#[test]
fn ordering_weights_and_loss() {
    let cols = people(2000, false, 7);
    let o = SearchOptions {
        k: 5,
        l: None,
        suppress_limit: 0.01,
        max_levels: vec![],
        weights: vec![3.0, 1.0, 1.0, 0.0],
    };
    let c = kanon::search(&cols, &o);
    assert!(!c.is_empty());
    let levels = [4.0, 1.0, 3.0, 4.0];
    for x in &c {
        let frac: Vec<f64> = x
            .node
            .iter()
            .zip(levels)
            .map(|(&v, t)| v as f64 / t)
            .collect();
        assert!((x.loss - frac.iter().sum::<f64>() / 4.0).abs() < 1e-12);
        assert!((x.weighted_loss - (3.0 * frac[0] + frac[1] + frac[2]) / 5.0).abs() < 1e-12);
    }
    assert!(c.windows(2).all(|w| (w[0].weighted_loss, w[0].suppressed) <= (w[1].weighted_loss, w[1].suppressed)));
}

#[test]
fn risk_classes_apply_unknown() {
    let n = 1500;
    let cols = awkward(n, 3);
    let mut d = Data::new(&cols);
    for node in [
        vec![0u8, 0, 0, 0, 0],
        vec![2, 1, 1, 1, 1],
        vec![4, 1, 2, 3, 4],
        vec![1, 0, 2, 0, 2],
    ] {
        let g = groups(&cols, &node);
        for (k, l) in [(1, None), (5, Some(2)), (3, Some(3))] {
            let r = d.risk(&node, k, l).unwrap();
            assert_eq!(r.classes, g.len());
            assert_eq!(r.unique, g.values().filter(|v| v.0 == 1).count());
            assert_eq!(
                r.below_k_rows,
                g.values().filter(|v| v.0 < k).map(|v| v.0).sum::<usize>()
            );
            let bl = g
                .values()
                .filter(|v| v.0 >= k && l.is_some_and(|l| v.1.iter().any(|s| s.len() < l)))
                .count();
            assert_eq!(r.below_l_classes, bl);
            assert_eq!(r, kanon::risk(&cols, &node, k, l));
            // apply: delete leaves only classes >= k (and l); star keeps every row
            let t = d.apply(&cols, &node, k, l, Suppress::Delete).unwrap();
            assert_eq!(
                t.header,
                ["나이", "성별", "과", "주소", "진료일", "진단", "약"]
            );
            assert_eq!(t.rows.len() + t.removed.len(), n);
            let mut out: HashMap<Vec<String>, (usize, HashSet<String>, HashSet<String>)> =
                HashMap::new();
            for row in &t.rows {
                let e = out.entry(row[..5].to_vec()).or_default();
                e.0 += 1;
                e.1.insert(row[5].clone());
                e.2.insert(row[6].clone());
            }
            assert!(
                out.values()
                    .all(|e| e.0 >= k && l.is_none_or(|l| e.1.len() >= l && e.2.len() >= l))
            );
            assert_eq!(
                out.len(),
                g.len()
                    - g.values()
                        .filter(|v| v.0 < k || l.is_some_and(|l| v.1.iter().any(|s| s.len() < l)))
                        .count()
            );
            let s = d.apply(&cols, &node, k, l, Suppress::Star).unwrap();
            assert_eq!(s.rows.len(), n);
            for &i in &s.removed {
                assert!(s.rows[i][..5].iter().all(|v| v == "*"));
            }
            assert_eq!(s.removed, t.removed);
        }
        // classes: in order of first row, sizes sum to n, keys = the regrouping's
        let cl = d.classes(&node).unwrap();
        assert_eq!(cl.iter().map(|c| c.size).sum::<usize>(), n);
        assert_eq!(cl.len(), g.len());
        for c in &cl {
            let e = &g[&c.key];
            assert_eq!(c.size, e.0);
            assert_eq!(c.distinct, e.1.iter().map(|s| s.len()).min().unwrap());
        }
        let first = cl[0].key.clone();
        let qi: Vec<(&Column, &Hierarchy)> = cols
            .iter()
            .filter_map(|c| {
                if let Role::Quasi(h) = &c.role {
                    Some((c, h))
                } else {
                    None
                }
            })
            .collect();
        let row0: Vec<String> = qi
            .iter()
            .zip(&node)
            .map(|((c, h), &lv)| key(h, &c.values[0], lv as usize))
            .collect();
        assert_eq!(first, row0);
    }
    let u = kanon::unknown(&cols);
    let age = u.iter().find(|x| cols[x.column].name == "나이").unwrap();
    assert_eq!(
        age.count,
        (0..n).filter(|i| i % 37 != 0 && i % 53 == 0).count()
    );
    assert_eq!(age.examples, ["모름"]);
    let reg = u.iter().find(|x| cols[x.column].name == "주소").unwrap();
    assert_eq!(reg.count, (0..n).filter(|i| i % 41 == 0).count());
    // a custom column reads every value at level 0 (그대로): nothing to report
    assert!(u.iter().all(|x| cols[x.column].name != "과"));
}

#[test]
fn errors_and_edges() {
    let cols = people(50, false, 9);
    let mut d = Data::new(&cols);
    assert!(matches!(
        d.risk(&[0, 0], 5, None),
        Err(kanon::Error::NodeLength { want: 4, got: 2 })
    ));
    assert!(matches!(
        d.risk(&[0, 2, 0, 0], 5, None),
        Err(kanon::Error::Level {
            index: 1,
            level: 2,
            levels: 2,
            ..
        })
    ));
    // the free functions bring levels into range instead
    assert_eq!(kanon::risk(&cols, &[9, 9, 9, 9], 5, None).classes, 1);
    // 12 columns of 5 levels: 244 million nodes, refused
    let wide: Vec<Column> = (0..12)
        .map(|i| Column {
            name: format!("c{i}"),
            role: Role::Quasi(Hierarchy::Date),
            values: vec!["2025-01-01".into()],
        })
        .collect();
    let o = SearchOptions {
        k: 2,
        l: None,
        suppress_limit: 0.0,
        max_levels: vec![],
        weights: vec![],
    };
    assert!(matches!(
        kanon::try_search(&wide, &o),
        Err(kanon::Error::TooLarge { .. })
    ));
    assert!(kanon::search(&wide, &o).is_empty());
    // no rows, no quasi columns
    let empty: Vec<Column> = vec![Column {
        name: "a".into(),
        role: Role::Quasi(Hierarchy::Keep),
        values: vec![],
    }];
    let (c, s) = kanon::try_search(&empty, &o).unwrap();
    assert_eq!((c.len(), s.nodes), (1, 2));
    assert_eq!(c[0].node, [0]);
    let none: Vec<Column> = vec![Column {
        name: "x".into(),
        role: Role::Sensitive,
        values: vec!["a".into(), "b".into()],
    }];
    let (c, s) = kanon::try_search(
        &none,
        &SearchOptions {
            l: Some(2),
            ..o.clone()
        },
    )
    .unwrap();
    assert_eq!((c.len(), s.nodes, c[0].suppressed), (1, 1, 0));
    assert_eq!(kanon::risk(&none, &[], 1, Some(3)).below_l_classes, 1);
    // nobody passes: k larger than the table
    let few = people(10, false, 4);
    assert!(kanon::search(&few, &SearchOptions { k: 11, ..o }).is_empty());
}
