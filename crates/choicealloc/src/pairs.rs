//! A score per (person, place) pair and several places per person: reviewers for every
//! applicant (b-matching), interview or conference times from "every time that suits me".
//!
//! Each person needs `per` places (a panel of r reviewers); each place takes at most its
//! capacity. A pair has a score from 0 to `max_score` (how well a reviewer's field fits the
//! applicant), or no score when the pair is excluded (same organization, declared
//! relationship). The objective, most important first:
//!
//! 1. fewest places left unfilled;
//! 2. fewest pairs with score 0 (no fit at all);
//! 3. the largest total score (stored as Σ (max_score − score));
//! 4. with `even`, loads as even as they can be (Σ over places of load·(load−1)/2).
//!
//! The same flow engine solves it ([`flow`]); the certificate and the checker are the
//! network's. [`greedy`] is the usual manual method, for comparison.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::flow::{self, Cost};

/// A scored b-matching problem.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scores {
    /// `score[i][j]`: fit of person i with place j, `None` when the pair is excluded.
    pub score: Vec<Vec<Option<u32>>>,
    /// Capacity of each place.
    pub cap: Vec<u32>,
    /// Places each person needs (r).
    pub per: u32,
    /// Highest score (3 for "first field matches").
    pub max_score: u32,
    /// Even out the loads as the last layer.
    pub even: bool,
}

/// Counts that matter for a panel assignment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Places left unfilled, summed over people.
    pub unfilled: u32,
    /// Pairs with score 0.
    pub zero: u32,
    /// Total score of the pairs.
    pub total: u64,
    /// Pairs with the highest score.
    pub top: u32,
    /// Load of each place.
    pub load: Vec<u32>,
}

/// The problem as a weighted network (same people, same places).
pub fn network(s: &Scores) -> Result<flow::Instance, String> {
    let n = s.score.len();
    let m = s.cap.len();
    if let Some(i) = s.score.iter().position(|row| row.len() != m) {
        return Err(format!("person {i}: {} scores for {m} places", s.score[i].len()));
    }
    if let Some((i, j)) =
        (0..n).flat_map(|i| (0..m).map(move |j| (i, j))).find(|&(i, j)| s.score[i][j].is_some_and(|x| x > s.max_score))
    {
        return Err(format!("person {i}, place {j}: score above {}", s.max_score));
    }
    let units = n as Cost * s.per as Cost;
    let mut maxes = vec![units, units, units * s.max_score as Cost];
    if s.even {
        maxes.push(units * (units - 1).max(0) / 2);
    }
    let w = flow::layer_weights(&maxes)?;
    let arcs = s
        .score
        .iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .filter_map(|(j, x)| {
                    x.map(|x| (j as u32, if x == 0 { w[1] } else { 0 } + w[2] * (s.max_score - x) as Cost))
                })
                .collect()
        })
        .collect();
    let net = flow::Instance {
        demand: vec![s.per; n],
        cap: s.cap.clone(),
        arcs,
        missing_cost: vec![w[0]; n],
        load_step: if s.even { w[3] } else { 0 },
    };
    flow::check_shape(&net)?;
    Ok(net)
}

/// Solve: the network, its optimal flow (with the certificate) and the counts.
pub fn solve(s: &Scores) -> Result<(flow::Instance, flow::Solution, Report), String> {
    let net = network(s)?;
    let sol = flow::solve(&net)?;
    let rep = report(s, &sol.assign);
    Ok((net, sol, rep))
}

/// Counts of any assignment (places per person).
pub fn report(s: &Scores, assign: &[Vec<u32>]) -> Report {
    let mut r = Report { load: vec![0; s.cap.len()], ..Report::default() };
    for (i, a) in assign.iter().enumerate() {
        r.unfilled += s.per.saturating_sub(a.len() as u32);
        for &j in a {
            let x = s.score[i][j as usize].unwrap_or(0);
            r.zero += u32::from(x == 0);
            r.top += u32::from(x == s.max_score);
            r.total += x as u64;
            r.load[j as usize] += 1;
        }
    }
    r
}

/// The usual manual method: people in input order (or in `order`), each takes the `per`
/// best-scoring places that still have room, fewer-loaded first among equal scores.
pub fn greedy(s: &Scores, order: Option<&[usize]>) -> Vec<Vec<u32>> {
    let (n, m) = (s.score.len(), s.cap.len());
    let mut left = s.cap.clone();
    let mut out = vec![Vec::new(); n];
    let seq: Vec<usize> = order.map_or_else(|| (0..n).collect(), <[usize]>::to_vec);
    for i in seq {
        let mut c: Vec<usize> = (0..m).filter(|&j| s.score[i][j].is_some() && left[j] > 0).collect();
        c.sort_by_key(|&j| (core::cmp::Reverse(s.score[i][j]), s.cap[j] - left[j], j));
        for &j in c.iter().take(s.per as usize) {
            left[j] -= 1;
            out[i].push(j as u32);
        }
    }
    out
}
