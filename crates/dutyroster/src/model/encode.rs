//! The model as weighted partial MaxSAT, by `rostermodel`: the page's settings become
//! engine rules ([`super::engine::to_engine`]), the engine writes the WCNF, and the clauses
//! are handed to `satkit` as they are. Variable `x(p, d, c)` (person, day, code) is the
//! engine's cell variable, so a solver model reads straight back into a roster.

use satkit::{Lit, Var, Wcnf};

use super::engine::{from_engine_roster, to_engine};
use super::{Model, Roster};

/// How to encode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EncodeOptions {
    /// Encode hard rules (except fixed cells and shifts people cannot work) as soft
    /// clauses of this weight per unit, so a model whose hard rules contradict each other
    /// still gets the roster that breaks them least.
    pub relax: Option<u64>,
}

/// Turns a solver model back into a roster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoder {
    inner: rostermodel::Decoder,
    people: usize,
    days: usize,
    codes: usize,
}

impl Decoder {
    /// Variable of person `p`, day `d`, code `c`.
    pub fn var(&self, p: usize, d: usize, c: usize) -> Var {
        Var::new(self.inner.var(p, d as u32, c) as u32 - 1)
    }
}

fn lit(l: i32) -> Lit {
    Lit::from_dimacs(l).expect("rostermodel writes nonzero literals")
}

/// The engine's instance as a `satkit` instance (same variables and clauses).
fn to_satkit(w: &rostermodel::Wcnf) -> Wcnf {
    let mut out = Wcnf::new();
    out.hard.reserve_vars(w.num_vars);
    let mut buf: Vec<Lit> = Vec::new();
    for c in w.hard.iter() {
        buf.clear();
        buf.extend(c.iter().map(|&l| lit(l)));
        out.add_hard(&buf);
    }
    for (weight, c) in w.soft_iter() {
        buf.clear();
        buf.extend(c.iter().map(|&l| lit(l)));
        out.add_soft(&buf, weight);
    }
    out
}

/// Encodes the model with hard rules hard.
pub fn encode(m: &Model) -> Result<(Wcnf, Decoder), String> {
    encode_with(m, &EncodeOptions::default())
}

/// Encodes the model. Fails only when the model is too large for the engine (or did not
/// come through [`super::model_from_json`], which checks the rest).
pub fn encode_with(m: &Model, opts: &EncodeOptions) -> Result<(Wcnf, Decoder), String> {
    let e = to_engine(m, opts.relax);
    let (w, dec) = rostermodel::encode(&e.model).map_err(|x| x.to_string())?;
    Ok((to_satkit(&w), Decoder { inner: dec, people: m.people.len(), days: m.days, codes: m.codes() }))
}

/// Reads the roster out of a solver model. A cell without exactly one code set (which a
/// model of the hard clauses never has) reads as its first code set, or off.
pub fn decode(dec: &Decoder, bits: &[bool]) -> Roster {
    if let Ok(r) = rostermodel::decode(&dec.inner, bits) {
        return from_engine_roster(&r);
    }
    let on = |v: Var| bits.get(v.index()).copied().unwrap_or(false);
    let cells = (0..dec.people)
        .map(|p| {
            (0..dec.days).map(|d| (0..dec.codes).find(|&c| on(dec.var(p, d, c))).unwrap_or(dec.codes - 1)).collect()
        })
        .collect();
    Roster { cells }
}
