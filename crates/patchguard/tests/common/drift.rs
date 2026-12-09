//! Drift benchmark generator (shared by tests and examples).
//!
//! A case is: a base file A with repeated blocks, an edit of one logical
//! copy (giving B, from which the patch is made), and a drifted file A'
//! produced from A by unrelated edits. Every line of A' carries its
//! provenance (the line of A it came from, or none), so the correct result is
//! defined without looking at any applier: the edit applied to the lines of
//! A' that came from the edited lines of A. If those lines did not survive
//! intact, the only correct answer is to refuse.
//!
//! Deterministic: same seed, same cases, on every platform.
#![allow(dead_code)]

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next(&mut self) -> u64 {
        // SplitMix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in lo..=hi.
    pub fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + (self.next() % (hi - lo + 1) as u64) as usize
    }
    pub fn chance(&mut self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.range(0, v.len() - 1)]
    }
}

#[derive(Clone)]
pub struct Line {
    pub text: String,
    /// Index of the base line this line came from, if it is unchanged.
    pub prov: Option<usize>,
}

pub struct Case {
    pub set: &'static str,
    pub id: usize,
    pub family: &'static str,
    pub ops: Vec<&'static str>,
    pub base: String,
    pub new: String,
    pub drifted: String,
    pub expected: Option<String>,
}

struct Family {
    name: &'static str,
    comment: &'static str,
    /// Header line of copy `c`.
    header: fn(usize) -> String,
    body: &'static [&'static str],
    /// Alternative text for a body line (used for near-identical copies and drift edits).
    tweak: fn(&str) -> String,
}

fn hdr_py(c: usize) -> String {
    format!("def f{c}():")
}
fn hdr_rs(c: usize) -> String {
    format!("fn case_{c}() {{")
}
fn hdr_yaml(c: usize) -> String {
    format!("  svc{c}:")
}
fn hdr_c(c: usize) -> String {
    format!("    case K{c}:")
}
fn hdr_go(c: usize) -> String {
    format!("func h{c}(w http.ResponseWriter, r *http.Request) error {{")
}
fn hdr_json(c: usize) -> String {
    format!("    \"id\": {c},")
}
fn tweak_num(s: &str) -> String {
    // Change the first digit, or append a marker.
    let mut out = String::new();
    let mut done = false;
    for ch in s.chars() {
        if !done && ch.is_ascii_digit() {
            out.push(if ch == '9' { '7' } else { (ch as u8 + 1) as char });
            done = true;
        } else {
            out.push(ch);
        }
    }
    if !done {
        out.push_str(" // changed");
    }
    out
}

static FAMILIES: &[Family] = &[
    Family {
        name: "py",
        comment: "#",
        header: hdr_py,
        body: &["    x = load(a)", "    if x is None:", "        return 0", "    y = x + 1", "    return y", ""],
        tweak: tweak_num,
    },
    Family {
        name: "rust-test",
        comment: "//",
        header: hdr_rs,
        body: &["    let v = setup(3);", "    assert_eq!(v.len(), 0);", "    v.check(1);", "}", "", "#[test]"],
        tweak: tweak_num,
    },
    Family {
        name: "yaml",
        comment: "#",
        header: hdr_yaml,
        body: &[
            "    image: app:1.0",
            "    replicas: 2",
            "    resources:",
            "      limits:",
            "        cpu: \"1\"",
            "        memory: 512Mi",
            "    restart: always",
        ],
        tweak: tweak_num,
    },
    Family {
        name: "c-switch",
        comment: "//",
        header: hdr_c,
        body: &["        if (x < 0)", "            return -1;", "        x += 1;", "        y = f(x, 2);", "        break;"],
        tweak: tweak_num,
    },
    Family {
        name: "go",
        comment: "//",
        header: hdr_go,
        body: &["\tv, err := load(r, 1)", "\tif err != nil {", "\t\treturn err", "\t}", "\treturn render(w, v, 0)", "}", ""],
        tweak: tweak_num,
    },
    Family {
        name: "json",
        comment: "//",
        header: hdr_json,
        body: &["    \"enabled\": true,", "    \"retries\": 3,", "    \"timeout\": 30", "  },", "  {"],
        tweak: tweak_num,
    },
];

/// A base file: lines, and for each copy the range of its lines and the
/// index of its header line.
struct Base {
    lines: Vec<String>,
    units: Vec<(usize, usize)>, // [start, end) including header
}

fn build_base(r: &mut Rng, fam: &Family, k: usize, varied: bool) -> Base {
    let mut lines = Vec::new();
    for j in 0..r.range(0, 5) {
        lines.push(format!("{} line {j}", fam.comment));
    }
    let mut units = Vec::new();
    for c in 0..k {
        let s = lines.len();
        lines.push((fam.header)(c));
        for (bi, b) in fam.body.iter().enumerate() {
            // Near-identical copies: occasionally one body line differs.
            if varied && r.chance(0.08) && !b.is_empty() && bi + 1 < fam.body.len() {
                lines.push((fam.tweak)(b));
            } else {
                lines.push(b.to_string());
            }
        }
        units.push((s, lines.len()));
    }
    for j in 0..r.range(0, 2) {
        lines.push(format!("{} end {j}", fam.comment));
    }
    Base { lines, units }
}

/// An edit of the base: replace lines t0..t1 with `repl`.
#[derive(Clone)]
struct Edit {
    t0: usize,
    t1: usize,
    repl: Vec<String>,
}

fn apply_edits(lines: &[String], edits: &[Edit]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    for e in edits {
        out.extend_from_slice(&lines[i..e.t0]);
        out.extend(e.repl.iter().cloned());
        i = e.t1;
    }
    out.extend_from_slice(&lines[i..]);
    out
}

fn join(lines: &[String]) -> String {
    let mut s = String::new();
    for l in lines {
        s.push_str(l);
        s.push('\n');
    }
    s
}

fn make_edit(r: &mut Rng, fam: &Family, base: &Base, unit: usize) -> Edit {
    let (s, e) = base.units[unit];
    // A body line that is not blank (blank lines make poor edit targets).
    let mut t;
    loop {
        t = r.range(s + 1, e - 1);
        if !base.lines[t].is_empty() {
            break;
        }
    }
    let line = &base.lines[t];
    let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
    match r.range(0, 9) {
        0..=5 => Edit { t0: t, t1: t + 1, repl: vec![format!("{} {} fix {}", (fam.tweak)(line), fam.comment, r.range(0, 9))] },
        6 => Edit { t0: t, t1: t + 1, repl: vec![] },
        7 | 8 => Edit { t0: t + 1, t1: t + 1, repl: vec![format!("{indent}trace({}) {} added", r.range(0, 99), fam.comment)] },
        _ => {
            let t1 = (t + 2).min(e);
            let repl = base.lines[t..t1].iter().map(|l| format!("{l} {} both", fam.comment)).collect();
            Edit { t0: t, t1, repl }
        }
    }
}

/// Positions in `d` of the lines whose provenance is in `lo..hi`.
fn prov_positions(d: &[Line], lo: usize, hi: usize) -> Vec<usize> {
    d.iter().enumerate().filter(|(_, l)| l.prov.is_some_and(|p| p >= lo && p < hi)).map(|(i, _)| i).collect()
}

/// Positions in `d` where a unit could start (before a surviving header, or at the end).
fn boundaries(d: &[Line], base: &Base) -> Vec<usize> {
    let heads: Vec<usize> = base.units.iter().map(|u| u.0).collect();
    let mut v: Vec<usize> = d.iter().enumerate().filter(|(_, l)| l.prov.is_some_and(|p| heads.contains(&p))).map(|(i, _)| i).collect();
    v.push(d.len());
    v
}

fn expected(d: &[Line], edits: &[Edit]) -> Option<String> {
    // Locate each edit region in the drifted file by provenance.
    let mut spans = Vec::new();
    for e in edits {
        if e.t1 > e.t0 {
            let pos = prov_positions(d, e.t0, e.t1);
            if pos.len() != e.t1 - e.t0 || pos.windows(2).any(|w| w[1] != w[0] + 1) {
                return None;
            }
            if pos.iter().zip(e.t0..e.t1).any(|(&p, t)| d[p].prov != Some(t)) {
                return None;
            }
            spans.push((pos[0], pos[0] + pos.len(), e));
        } else {
            let pos = prov_positions(d, e.t0 - 1, e.t0);
            if pos.len() != 1 {
                return None;
            }
            spans.push((pos[0] + 1, pos[0] + 1, e));
        }
    }
    spans.sort_by_key(|s| s.0);
    if spans.windows(2).any(|w| w[1].0 < w[0].1) {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 0;
    for (a, b, e) in spans {
        out.extend(d[i..a].iter().map(|l| l.text.clone()));
        out.extend(e.repl.iter().cloned());
        i = b;
    }
    out.extend(d[i..].iter().map(|l| l.text.clone()));
    Some(join(&out))
}

fn fresh(r: &mut Rng, fam: &Family) -> Vec<Line> {
    let n = r.range(1, 8);
    let tag = r.range(0, 99);
    (0..n).map(|_| Line { text: format!("{} new {tag}", fam.comment), prov: None }).collect()
}

/// Drift operations. `target` is the edited unit, `t` the edited base lines.
fn drift_op(r: &mut Rng, fam: &Family, base: &Base, d: &mut Vec<Line>, target: usize, op: &'static str) -> bool {
    let k = base.units.len();
    let others: Vec<usize> = (0..k).filter(|&c| c != target).collect();
    match op {
        "insert" => {
            let p = r.range(0, d.len());
            let f = fresh(r, fam);
            d.splice(p..p, f);
        }
        "insert-in-target" => {
            let (s, e) = base.units[target];
            let pos = prov_positions(d, s, e);
            if pos.len() < 2 {
                return false;
            }
            let p = pos[r.range(1, pos.len() - 1)];
            let f = fresh(r, fam);
            d.splice(p..p, f);
        }
        "delete-other" => {
            let (s, e) = base.units[*r.pick(&others)];
            d.retain(|l| !l.prov.is_some_and(|p| p >= s && p < e));
        }
        "delete-target" => {
            let (s, e) = base.units[target];
            d.retain(|l| !l.prov.is_some_and(|p| p >= s && p < e));
        }
        "move" => {
            let c = r.range(0, k - 1);
            let (s, e) = base.units[c];
            let moved: Vec<Line> = d.iter().filter(|l| l.prov.is_some_and(|p| p >= s && p < e)).cloned().collect();
            if moved.is_empty() {
                return false;
            }
            d.retain(|l| !l.prov.is_some_and(|p| p >= s && p < e));
            let b = boundaries(d, base);
            let p = *r.pick(&b);
            d.splice(p..p, moved);
        }
        "dup-rename" => {
            let c = r.range(0, k - 1);
            let (s, e) = base.units[c];
            let mut copy: Vec<Line> = d.iter().filter(|l| l.prov.is_some_and(|p| p >= s && p < e)).map(|l| Line { text: l.text.clone(), prov: None }).collect();
            if copy.is_empty() {
                return false;
            }
            copy[0].text = (fam.header)(100 + c);
            let b = boundaries(d, base);
            let p = *r.pick(&b);
            d.splice(p..p, copy);
        }
        "edit-other" => {
            let (s, e) = base.units[*r.pick(&others)];
            let pos: Vec<usize> = prov_positions(d, s + 1, e).into_iter().filter(|&p| !d[p].text.is_empty()).collect();
            if pos.is_empty() {
                return false;
            }
            let p = *r.pick(&pos);
            d[p] = Line { text: (fam.tweak)(&d[p].text), prov: None };
        }
        "reindent-other" => {
            let (s, e) = base.units[*r.pick(&others)];
            for l in d.iter_mut() {
                if l.prov.is_some_and(|p| p >= s && p < e) && !l.text.is_empty() {
                    *l = Line { text: format!("    {}", l.text), prov: None };
                }
            }
        }
        _ => unreachable!("{op}"),
    }
    true
}

/// "Edit a context line next to the target": the target lines survive, but
/// the hunk context around them changes. Needs the edit region.
fn edit_near(r: &mut Rng, fam: &Family, d: &mut [Line], edits: &[Edit]) -> bool {
    let e = &edits[0];
    let lo = e.t0.saturating_sub(3);
    let hi = e.t1 + 3;
    let pos: Vec<usize> = d
        .iter()
        .enumerate()
        .filter(|(_, l)| l.prov.is_some_and(|p| p >= lo && p < hi && !(p >= e.t0 && p < e.t1)) && !l.text.is_empty())
        .map(|(i, _)| i)
        .collect();
    if pos.is_empty() {
        return false;
    }
    let p = *r.pick(&pos);
    d[p] = Line { text: (fam.tweak)(&d[p].text), prov: None };
    true
}

fn to_lines(base: &Base) -> Vec<Line> {
    base.lines.iter().enumerate().map(|(i, t)| Line { text: t.clone(), prov: Some(i) }).collect()
}

/// The probe family from `research/round2/patchguard/gen.py`: identical
/// 6-line Python blocks, one copy edited, 1-3 runs of inserted lines, and
/// half the time (k > 2) another copy deleted.
#[allow(clippy::same_item_push)]
fn probe_case(r: &mut Rng, id: usize) -> Case {
    let fam = &FAMILIES[0];
    let k = r.range(2, 4);
    let mut lines: Vec<String> = (0..r.range(0, 5)).map(|j| format!("# line {j}")).collect();
    let mut units = Vec::new();
    for c in 0..k {
        let s = lines.len();
        lines.push(format!("def f{c}():"));
        for b in fam.body {
            lines.push(b.to_string());
        }
        units.push((s, lines.len()));
    }
    let base = Base { lines, units };
    let i = r.range(0, k - 1);
    let t = base.units[i].0 + 4;
    let edits = vec![Edit { t0: t, t1: t + 1, repl: vec![String::from("    y = x + 2  # fix")] }];
    let mut d = to_lines(&base);
    let mut ops = Vec::new();
    for _ in 0..r.range(1, 3) {
        let p = r.range(0, d.len());
        let f: Vec<Line> = (0..r.range(1, 8)).map(|_| Line { text: format!("# new {}", r.range(0, 99)), prov: None }).collect();
        d.splice(p..p, f);
        ops.push("insert");
    }
    if k > 2 && r.chance(0.5) {
        drift_op(r, fam, &base, &mut d, i, "delete-other");
        ops.push("delete-other");
    }
    finish("probe", id, "py", ops, &base, &edits, &d)
}

fn finish(set: &'static str, id: usize, family: &'static str, ops: Vec<&'static str>, base: &Base, edits: &[Edit], d: &[Line]) -> Case {
    let texts: Vec<String> = d.iter().map(|l| l.text.clone()).collect();
    Case { set, id, family, ops, base: join(&base.lines), new: join(&apply_edits(&base.lines, edits)), drifted: join(&texts), expected: expected(d, edits) }
}

const OPS: &[(&str, u32)] = &[
    ("insert", 30),
    ("insert-in-target", 6),
    ("delete-other", 14),
    ("delete-target", 4),
    ("move", 10),
    ("dup-rename", 10),
    ("edit-other", 14),
    ("reindent-other", 6),
    ("edit-near-target", 6),
];

fn mixed_case(r: &mut Rng, id: usize, hostile: bool) -> Case {
    let fam = &FAMILIES[r.range(0, FAMILIES.len() - 1)];
    let k = r.range(2, 6);
    let varied = r.chance(0.5);
    let base = build_base(r, fam, k, varied);
    let target = r.range(0, k - 1);
    let mut edits = vec![make_edit(r, fam, &base, target)];
    if !hostile && r.chance(0.2) {
        let other = (target + r.range(1, k - 1)) % k;
        edits.push(make_edit(r, fam, &base, other));
        edits.sort_by_key(|e| e.t0);
    }
    let mut d = to_lines(&base);
    let mut ops = Vec::new();
    if hostile {
        // Duplicate the target copy verbatim (header included), then break
        // the original's context. The surviving copy is indistinguishable
        // from the original having been moved.
        let (s, e) = base.units[target];
        let copy: Vec<Line> = d[s..e].iter().map(|l| Line { text: l.text.clone(), prov: None }).collect();
        let b = boundaries(&d, &base);
        let p = *r.pick(&b);
        d.splice(p..p, copy);
        ops.push("dup-verbatim-target");
        if r.chance(0.5) {
            if edit_near(r, fam, &mut d, &edits) {
                ops.push("edit-near-target");
            }
        } else if drift_op(r, fam, &base, &mut d, target, "insert-in-target") {
            ops.push("insert-in-target");
        }
        return finish("hostile", id, fam.name, ops, &base, &edits, &d);
    }
    if !r.chance(0.1) {
        let total: u32 = OPS.iter().map(|o| o.1).sum();
        for _ in 0..r.range(1, 3) {
            let mut x = (r.next() % total as u64) as u32;
            let mut op = OPS[0].0;
            for &(name, w) in OPS {
                if x < w {
                    op = name;
                    break;
                }
                x -= w;
            }
            let ok = if op == "edit-near-target" { edit_near(r, fam, &mut d, &edits) } else { drift_op(r, fam, &base, &mut d, target, op) };
            if ok {
                ops.push(op);
            }
        }
    }
    finish("mixed", id, fam.name, ops, &base, &edits, &d)
}

pub const SEED: u64 = 20261209;
pub const N_PROBE: usize = 500;
pub const N_MIXED: usize = 1500;
pub const N_HOSTILE: usize = 300;

/// The benchmark: 500 probe-family cases, 1,500 mixed cases (the 2,000-case
/// gate set), and 300 hostile cases reported separately.
pub fn cases() -> Vec<Case> {
    let mut r = Rng::new(SEED);
    let mut out = Vec::new();
    for i in 0..N_PROBE {
        out.push(probe_case(&mut r, i));
    }
    for i in 0..N_MIXED {
        out.push(mixed_case(&mut r, i, false));
    }
    for i in 0..N_HOSTILE {
        out.push(mixed_case(&mut r, i, true));
    }
    out
}

/// FNV-1a 64, printed as 12 hex digits (enough to compare outputs).
pub fn fnv(b: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &x in b {
        h ^= x as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:012x}", h >> 16)
}

/// The three patches of a case, made from (base, new): `plain` is an
/// ordinary 3-line-context diff, `unique` the patchguard default (-U3),
/// `unique1` patchguard with -U1.
pub fn patches(c: &Case) -> Vec<(&'static str, Vec<u8>)> {
    use patchguard::{DiffOptions, unified_diff};
    let (a, b) = (c.base.as_bytes(), c.new.as_bytes());
    vec![
        ("plain", unified_diff(a, b, b"a/f", b"b/f", &DiffOptions { context: 3, unique: false })),
        ("unique", unified_diff(a, b, b"a/f", b"b/f", &DiffOptions { context: 3, unique: true })),
        ("unique1", unified_diff(a, b, b"a/f", b"b/f", &DiffOptions { context: 1, unique: true })),
    ]
}

/// Identifies a case's inputs (base, drifted file, the three patches, and
/// the expected result) so a recorded oracle run can be matched to it.
pub fn fingerprint(c: &Case) -> String {
    let mut b = Vec::new();
    let exp = c.expected.as_deref().unwrap_or("<refuse>");
    for part in [c.base.as_bytes(), c.drifted.as_bytes(), exp.as_bytes()] {
        b.extend_from_slice(part);
        b.push(0);
    }
    for (_, p) in patches(c) {
        b.extend_from_slice(&p);
        b.push(0);
    }
    fnv(&b)
}
