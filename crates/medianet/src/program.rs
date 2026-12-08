//! Min/max straight-line programs and the `.mm` kernel text format.
//!
//! A program works on numbered registers. Registers `0..n` hold the inputs; every
//! instruction reads two registers and writes the minimum and/or the maximum of the two
//! values, all reads happening before the writes. A compare-exchange `cx a b` writes the
//! minimum to `a` and the maximum to `b`. Free-form programs use `min d a b` / `max d a b`
//! and may fan a value out to any number of later instructions.
//!
//! The cost model is the number of *live* min/max operations: a half of an instruction
//! whose result never reaches an output is dead and is not executed by the generated
//! SIMD code. This is the "cost" column of Dobbelaere's median-network list and the
//! "146 min/max once unused halves are dropped" figure in OpenCV's 5x5 median kernel.
//!
//! This file is also compiled into `build.rs` (via `#[path]`), so it only uses `core`
//! and `alloc`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// One instruction: read `a` and `b`, then write `min(a, b)` to `min_dst` and
/// `max(a, b)` to `max_dst` (either may be absent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instr {
    pub a: u32,
    pub b: u32,
    pub min_dst: Option<u32>,
    pub max_dst: Option<u32>,
}

/// What the outputs of a program must be, for every input satisfying the precondition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spec {
    /// One output equal to the median (rank `(n-1)/2`, `n` odd).
    Median,
    /// `n` outputs, output `i` equal to the `i`-th smallest input (a sorting network).
    Sort,
    /// One output per listed rank (0 = smallest).
    Ranks(Vec<u32>),
}

/// What the program may assume about its inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pre {
    /// Nothing: every input vector is allowed.
    None,
    /// Inputs form `cols` columns of `height` values in column-major order
    /// (input `c * height + j` is row `j` of column `c`), and every column is sorted
    /// ascending. This is what a median filter has after sorting each image column once.
    Cols { cols: u32, height: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub name: String,
    pub n: u32,
    pub pre: Pre,
    pub spec: Spec,
    pub instrs: Vec<Instr>,
    pub outputs: Vec<u32>,
    /// Live-op count claimed by the file header (`live N`), checked by the verifier.
    pub claimed_live: Option<u32>,
    /// `#` comment lines of the source file, kept verbatim when re-serialising.
    pub comments: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub msg: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.msg)
    }
}

fn perr(line: usize, msg: impl Into<String>) -> ParseError {
    ParseError { line, msg: msg.into() }
}

fn num(tok: Option<&str>, line: usize, what: &str) -> Result<u32, ParseError> {
    let t = tok.ok_or_else(|| perr(line, format!("missing {what}")))?;
    t.parse::<u32>().map_err(|_| perr(line, format!("bad {what} `{t}`")))
}

impl Program {
    /// Parse the `.mm` text format.
    ///
    /// ```text
    /// # comment
    /// medianet 1
    /// name median9-devillard
    /// n 9
    /// pre none            # or: pre cols <C> <H>
    /// spec median         # or: spec sort | spec ranks r1 r2 ...
    /// live 30             # optional claim, checked by the verifier
    /// cx 1 2
    /// min 9 0 1
    /// max 10 0 1
    /// out 4
    /// ```
    pub fn parse(text: &str) -> Result<Program, ParseError> {
        let mut p = Program {
            name: String::new(),
            n: 0,
            pre: Pre::None,
            spec: Spec::Median,
            instrs: Vec::new(),
            outputs: Vec::new(),
            claimed_live: None,
            comments: Vec::new(),
        };
        let mut seen_magic = false;
        let mut seen_out = false;
        for (i, raw) in text.lines().enumerate() {
            let ln = i + 1;
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(c) = line.strip_prefix('#') {
                p.comments.push(c.trim_start().to_string());
                continue;
            }
            let line = match line.find('#') {
                Some(k) => line[..k].trim(),
                None => line,
            };
            let mut t = line.split_ascii_whitespace();
            let kw = t.next().unwrap_or("");
            if !seen_magic {
                if kw != "medianet" || t.next() != Some("1") {
                    return Err(perr(ln, "first statement must be `medianet 1`"));
                }
                seen_magic = true;
                continue;
            }
            if seen_out {
                return Err(perr(ln, "nothing may follow `out`"));
            }
            match kw {
                "name" => p.name = t.next().ok_or_else(|| perr(ln, "missing name"))?.to_string(),
                "n" => p.n = num(t.next(), ln, "input count")?,
                "pre" => {
                    p.pre = match t.next() {
                        Some("none") => Pre::None,
                        Some("cols") => Pre::Cols {
                            cols: num(t.next(), ln, "column count")?,
                            height: num(t.next(), ln, "column height")?,
                        },
                        other => return Err(perr(ln, format!("unknown precondition {other:?}"))),
                    }
                }
                "spec" => {
                    p.spec = match t.next() {
                        Some("median") => Spec::Median,
                        Some("sort") => Spec::Sort,
                        Some("ranks") => {
                            let mut r = Vec::new();
                            for tok in t.by_ref() {
                                r.push(num(Some(tok), ln, "rank")?);
                            }
                            Spec::Ranks(r)
                        }
                        other => return Err(perr(ln, format!("unknown spec {other:?}"))),
                    }
                }
                "live" => p.claimed_live = Some(num(t.next(), ln, "live count")?),
                "cx" => {
                    let a = num(t.next(), ln, "register")?;
                    let b = num(t.next(), ln, "register")?;
                    if a == b {
                        return Err(perr(ln, "cx needs two different registers"));
                    }
                    p.instrs.push(Instr { a, b, min_dst: Some(a), max_dst: Some(b) });
                }
                "min" | "max" => {
                    let d = num(t.next(), ln, "destination")?;
                    let a = num(t.next(), ln, "register")?;
                    let b = num(t.next(), ln, "register")?;
                    let (min_dst, max_dst) = if kw == "min" { (Some(d), None) } else { (None, Some(d)) };
                    p.instrs.push(Instr { a, b, min_dst, max_dst });
                }
                "out" => {
                    for tok in t.by_ref() {
                        p.outputs.push(num(Some(tok), ln, "output register")?);
                    }
                    seen_out = true;
                }
                other => return Err(perr(ln, format!("unknown statement `{other}`"))),
            }
            if t.next().is_some() && kw != "out" && kw != "spec" {
                return Err(perr(ln, "trailing tokens"));
            }
        }
        if !seen_magic {
            return Err(perr(0, "empty file"));
        }
        if !seen_out || p.outputs.is_empty() {
            return Err(perr(0, "missing `out`"));
        }
        p.check().map_err(|m| perr(0, m))?;
        Ok(p)
    }

    /// Structural checks: inputs and registers are consistent, nothing reads a register
    /// before it is written, the precondition matches `n`, the spec matches the outputs.
    pub fn check(&self) -> Result<(), String> {
        if self.n == 0 || self.n > 64 {
            return Err(format!("input count {} out of range 1..=64", self.n));
        }
        if let Pre::Cols { cols, height } = self.pre
            && cols.checked_mul(height) != Some(self.n)
        {
            return Err(format!("pre cols {cols} {height} does not match n = {}", self.n));
        }
        match &self.spec {
            Spec::Median => {
                if self.n.is_multiple_of(2) {
                    return Err("spec median needs an odd input count".into());
                }
                if self.outputs.len() != 1 {
                    return Err("spec median needs exactly one output".into());
                }
            }
            Spec::Sort => {
                if self.outputs.len() != self.n as usize {
                    return Err("spec sort needs n outputs".into());
                }
            }
            Spec::Ranks(r) => {
                if r.len() != self.outputs.len() {
                    return Err("spec ranks: one rank per output".into());
                }
                if r.iter().any(|&x| x >= self.n) {
                    return Err("spec ranks: rank out of range".into());
                }
            }
        }
        let regs = self.registers() as usize;
        if regs > 1 << 20 {
            return Err("too many registers".into());
        }
        let mut written = vec![false; regs];
        for w in written.iter_mut().take(self.n as usize) {
            *w = true;
        }
        for (k, ins) in self.instrs.iter().enumerate() {
            if !written[ins.a as usize] || !written[ins.b as usize] {
                return Err(format!("instruction {} reads an unwritten register", k + 1));
            }
            if ins.min_dst.is_none() && ins.max_dst.is_none() {
                return Err(format!("instruction {} writes nothing", k + 1));
            }
            if ins.min_dst.is_some() && ins.min_dst == ins.max_dst {
                return Err(format!("instruction {} writes one register twice", k + 1));
            }
            for d in [ins.min_dst, ins.max_dst].into_iter().flatten() {
                written[d as usize] = true;
            }
        }
        for &o in &self.outputs {
            if !written[o as usize] {
                return Err(format!("output register {o} is never written"));
            }
        }
        Ok(())
    }

    /// Number of registers used (inputs plus every written or read register).
    pub fn registers(&self) -> u32 {
        let mut m = self.n;
        for ins in &self.instrs {
            for r in [Some(ins.a), Some(ins.b), ins.min_dst, ins.max_dst].into_iter().flatten() {
                m = m.max(r + 1);
            }
        }
        for &o in &self.outputs {
            m = m.max(o + 1);
        }
        m
    }

    /// Ranks (0 = smallest) the outputs must hold.
    pub fn output_ranks(&self) -> Vec<u32> {
        match &self.spec {
            Spec::Median => vec![(self.n - 1) / 2],
            Spec::Sort => (0..self.n).collect(),
            Spec::Ranks(r) => r.clone(),
        }
    }

    /// Per-instruction liveness: `(min half live, max half live)`.
    pub fn liveness(&self) -> Vec<(bool, bool)> {
        let mut live = vec![false; self.registers() as usize];
        for &o in &self.outputs {
            live[o as usize] = true;
        }
        let mut res = vec![(false, false); self.instrs.len()];
        for (k, ins) in self.instrs.iter().enumerate().rev() {
            let lmin = ins.min_dst.is_some_and(|d| live[d as usize]);
            let lmax = ins.max_dst.is_some_and(|d| live[d as usize]);
            res[k] = (lmin, lmax);
            for d in [ins.min_dst, ins.max_dst].into_iter().flatten() {
                live[d as usize] = false;
            }
            if lmin || lmax {
                live[ins.a as usize] = true;
                live[ins.b as usize] = true;
            }
        }
        res
    }

    /// Number of min/max operations that are executed once dead halves are dropped.
    pub fn live_ops(&self) -> u32 {
        self.liveness().iter().map(|&(a, b)| a as u32 + b as u32).sum()
    }

    /// Number of instructions (compare-exchanges count once).
    pub fn instr_count(&self) -> u32 {
        self.instrs.len() as u32
    }

    /// The same program with every dead half removed.
    pub fn without_dead_ops(&self) -> Program {
        let live = self.liveness();
        let mut p = self.clone();
        p.instrs = self
            .instrs
            .iter()
            .zip(live)
            .filter(|(_, (a, b))| *a || *b)
            .map(|(ins, (a, b))| Instr {
                a: ins.a,
                b: ins.b,
                min_dst: if a { ins.min_dst } else { None },
                max_dst: if b { ins.max_dst } else { None },
            })
            .collect();
        p
    }

    /// Run the program on one input vector with the given min and max functions.
    pub fn eval<T: Copy>(&self, inputs: &[T], min: impl Fn(T, T) -> T, max: impl Fn(T, T) -> T) -> Vec<T> {
        assert_eq!(inputs.len(), self.n as usize, "wrong input count");
        let mut r: Vec<T> = Vec::with_capacity(self.registers() as usize);
        r.extend_from_slice(inputs);
        r.resize(self.registers() as usize, inputs[0]);
        for ins in &self.instrs {
            let (x, y) = (r[ins.a as usize], r[ins.b as usize]);
            if let Some(d) = ins.min_dst {
                r[d as usize] = min(x, y);
            }
            if let Some(d) = ins.max_dst {
                r[d as usize] = max(x, y);
            }
        }
        self.outputs.iter().map(|&o| r[o as usize]).collect()
    }

    /// Serialise to the `.mm` text format (round-trips through [`Program::parse`]).
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for c in &self.comments {
            s.push_str("# ");
            s.push_str(c);
            s.push('\n');
        }
        s.push_str("medianet 1\n");
        s.push_str(&format!("name {}\nn {}\n", self.name, self.n));
        match self.pre {
            Pre::None => s.push_str("pre none\n"),
            Pre::Cols { cols, height } => s.push_str(&format!("pre cols {cols} {height}\n")),
        }
        match &self.spec {
            Spec::Median => s.push_str("spec median\n"),
            Spec::Sort => s.push_str("spec sort\n"),
            Spec::Ranks(r) => {
                s.push_str("spec ranks");
                for x in r {
                    s.push_str(&format!(" {x}"));
                }
                s.push('\n');
            }
        }
        s.push_str(&format!("live {}\n", self.live_ops()));
        for ins in &self.instrs {
            match (ins.min_dst, ins.max_dst) {
                (Some(d), Some(e)) if d == ins.a && e == ins.b => s.push_str(&format!("cx {} {}\n", ins.a, ins.b)),
                (mn, mx) => {
                    if let Some(d) = mn {
                        s.push_str(&format!("min {} {} {}\n", d, ins.a, ins.b));
                    }
                    if let Some(e) = mx {
                        // a `max` line reads the registers after the `min` line wrote, so it
                        // must not read the register the `min` half just overwrote
                        assert!(
                            mn.is_none() || (mn != Some(ins.a) && mn != Some(ins.b)),
                            "instruction not expressible as separate min/max lines"
                        );
                        s.push_str(&format!("max {} {} {}\n", e, ins.a, ins.b));
                    }
                }
            }
        }
        s.push_str("out");
        for o in &self.outputs {
            s.push_str(&format!(" {o}"));
        }
        s.push('\n');
        s
    }
}
