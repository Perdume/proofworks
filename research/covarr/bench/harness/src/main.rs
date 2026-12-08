//! `harness <instances.tsv> [lattice_long]` -> TSV: id tool rows valid seconds
use covarr::array::{Array, Sym};
use covarr::constraint::Formula;
use covarr::engine::Problem;
use covarr::verify::verify_space;
use std::time::Instant;

pub struct Inst {
    pub id: String,
    pub t: usize,
    pub levels: Vec<u16>,
    pub forbids: Vec<Vec<(usize, usize)>>,
}

pub fn parse_levels(s: &str) -> Vec<u16> {
    let mut out = Vec::new();
    for part in s.split_whitespace() {
        let (v, e) = part.split_once('^').unwrap();
        for _ in 0..e.parse::<usize>().unwrap() {
            out.push(v.parse().unwrap());
        }
    }
    out
}

pub fn read_instances(path: &str) -> Vec<Inst> {
    let mut v = Vec::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        let forbids = if f[3] == "-" {
            Vec::new()
        } else {
            f[3].split(';')
                .map(|c| {
                    c.split('&')
                        .map(|a| {
                            let (p, x) = a.split_once('=').unwrap();
                            (p.parse().unwrap(), x.parse().unwrap())
                        })
                        .collect()
                })
                .collect()
        };
        v.push(Inst { id: f[0].into(), t: f[1].parse().unwrap(), levels: parse_levels(f[2]), forbids });
    }
    v
}

fn problem(i: &Inst) -> Problem {
    let constraints = i
        .forbids
        .iter()
        .map(|c| {
            Formula::not(Formula::And(
                c.iter()
                    .map(|&(p, x)| Formula::Unary { col: p, allowed: (0..i.levels[p] as usize).map(|y| y == x).collect() })
                    .collect(),
            ))
        })
        .collect();
    Problem { levels: i.levels.clone(), strength: i.t, constraints, ..Default::default() }
}

/// Coverage + constraint check of any tool's rows.
fn check(i: &Inst, rows: &[Vec<usize>]) -> bool {
    let p = problem(i);
    let prep = p.prepare().unwrap();
    let mut a = Array::new(i.levels.clone());
    for r in rows {
        if r.len() != i.levels.len() || r.iter().zip(&i.levels).any(|(&x, &v)| x >= v as usize) {
            return false;
        }
        let row: Vec<Sym> = r.iter().map(|&x| x as Sym).collect();
        if !prep.cons.is_empty() && !prep.cons.valid(&row) {
            return false;
        }
        a.push_row(&row);
    }
    verify_space(&a, &prep.space, |g| prep.excluded.is_empty() || !prep.excluded[g as usize]).ok()
}

/// PICT through the crate's `pictapi.h`-compatible C API (the only public API).
#[allow(unsafe_code)]
fn run_pict(i: &Inst) -> Vec<Vec<usize>> {
    use pict::*;
    use std::ffi::c_void;
    unsafe {
        let task = PictCreateTask();
        let model = PictCreateModel(PICT_DEFAULT_RANDOM_SEED);
        let params: Vec<*mut c_void> = i.levels.iter().map(|&v| PictAddParameter(model, v as usize, i.t as u32, std::ptr::null())).collect();
        PictSetRootModel(task, model);
        for f in &i.forbids {
            let items: Vec<PictExclusionItem> = f.iter().map(|&(p, x)| PictExclusionItem { parameter: params[p], value_index: x }).collect();
            PictAddExclusion(task, items.as_ptr(), items.len());
        }
        assert_eq!(PictGenerate(task), PICT_SUCCESS, "pict generation failed");
        let buf = PictAllocateResultBuffer(task);
        PictResetResultFetching(task);
        let k = i.levels.len();
        let mut rows = Vec::new();
        while PictGetNextResultRow(task, buf) != 0 {
            rows.push(std::slice::from_raw_parts(buf, k).to_vec());
        }
        PictFreeResultBuffer(buf);
        PictDeleteTask(task); // the task owns the root model in this port
        rows
    }
}

fn run_lattice(i: &Inst, long: bool) -> Vec<Vec<usize>> {
    let sizes: Vec<usize> = i.levels.iter().map(|&v| v as usize).collect();
    let weights = sizes.iter().map(|&s| vec![1.0 / s as f64; s]).collect();
    let mut invalid_pairs = Vec::new();
    let mut higher_order = Vec::new();
    for f in &i.forbids {
        if f.len() == 2 {
            invalid_pairs.push((f[0], f[1]));
        } else {
            higher_order.push((f[..f.len() - 1].to_vec(), f[f.len() - 1]));
        }
    }
    let m = lattice_engine::Model { sizes, weights, strength: i.t, invalid_pairs, requires: vec![], higher_order, forced: vec![] };
    let mut o = lattice_engine::Options::default();
    if long {
        o.shrink_steps = 100_000_000;
        o.patience = 1_000_000;
    }
    lattice_engine::generate(&m, &o).expect("lattice generation failed").rows
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let insts = read_instances(&args[1]);
    let only: Option<&str> = args.get(2).map(|s| s.as_str());
    println!("id\ttool\trows\tvalid\tseconds");
    for i in &insts {
        let tools: &[&str] = match only {
            Some(x) => &[x][..],
            None => &["pict-engine", "lattice-engine"][..],
        };
        for &tool in tools {
            let t0 = Instant::now();
            let got = std::panic::catch_unwind(|| match tool {
                "pict-engine" => run_pict(i),
                "lattice-engine" => run_lattice(i, false),
                "lattice-long" => run_lattice(i, true),
                _ => panic!("unknown tool"),
            });
            let secs = t0.elapsed().as_secs_f64();
            let rows = match got {
                Ok(r) => r,
                Err(_) => {
                    println!("{}\t{}\t-\tpanic\t{:.2}", i.id, tool, secs);
                    continue;
                }
            };
            let ok = check(i, &rows);
            println!("{}\t{}\t{}\t{}\t{:.2}", i.id, tool, rows.len(), ok, secs);
        }
    }
}
