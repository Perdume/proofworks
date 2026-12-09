//! Roll-up gate: the class table of 1,000 random nodes, each rolled up from
//! the smallest table already made below it (as the search does), equals the
//! rows regrouped from their generalized texts, with and without the
//! sensitive column; 8 quasi-identifiers.
mod common;
use common::*;
use kanon::{Column, Data, Hierarchy, Role};
use std::collections::HashMap;

fn regroup(cols: &[Column], node: &[u8], with_sens: bool) -> HashMap<Vec<String>, u32> {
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
    let se: Vec<&Column> = cols.iter().filter(|c| c.role == Role::Sensitive).collect();
    let mut g = HashMap::new();
    for r in 0..cols[0].values.len() {
        let mut k: Vec<String> = qi
            .iter()
            .zip(node)
            .map(|((c, h), &lv)| key(h, &c.values[r], lv as usize))
            .collect();
        if with_sens {
            k.extend(se.iter().map(|c| c.values[r].trim().to_string()));
        }
        *g.entry(k).or_insert(0) += 1;
    }
    g
}

#[test]
fn rollup_equals_regrouping() {
    let cols = people(3000, true, 11);
    let mut d = Data::new(&cols);
    let levels = d.levels();
    let mut r = Rng::new(5);
    let mut checked = 0;
    let mut entries = 0;
    for with_sens in [false, true] {
        let nodes: Vec<Vec<u8>> = (0..500)
            .map(|_| levels.iter().map(|&l| r.below(l as u64) as u8).collect())
            .collect();
        let tabs = d.rollup_tables(&nodes, with_sens);
        for (node, t) in nodes.iter().zip(&tabs) {
            let got: HashMap<Vec<String>, u32> = t.iter().cloned().collect();
            assert_eq!(got.len(), t.len(), "entries not unique at {node:?}");
            assert_eq!(
                got,
                regroup(&cols, node, with_sens),
                "node {node:?} with_sens {with_sens}"
            );
            checked += 1;
            entries += t.len();
        }
    }
    println!(
        "rollup: {checked} random nodes of the 8 quasi-identifier lattice (3,000 people), each rolled up from the smallest table below it: {entries} class-table entries = the rows regrouped from their generalized texts"
    );
}
