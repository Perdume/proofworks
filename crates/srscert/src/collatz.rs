//! Collatz semantics of the Yolcu–Aaronson–Heule mixed binary–ternary rewriting systems
//! ("An Automated Approach to the Collatz Conjecture", CADE 2021 / JAR 2023, arXiv:2105.14697).
//!
//! Symbols, read left to right starting from the value 1 of the start marker `B`:
//! `f`: x -> 2x, `t`: x -> 2x+1, `0`: x -> 3x, `1`: x -> 3x+1, `2`: x -> 3x+2,
//! end marker `E`: x -> x, odd end marker `D`: x -> 2x+1.
//!
//! [`check_claim`] rebuilds the rule set a claim names, requires the certificate to list
//! exactly those rules, re-verifies each rule arithmetically (auxiliary rules keep the value,
//! dynamic rules apply one branch of the map to one residue class), and returns the theorem
//! that termination of that system gives.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{Certificate, Rule};

/// The nine auxiliary rules X = A ∪ B (Section 3.3 of the paper).
pub const AUX: [(&str, &str); 9] = [
    ("f0", "0f"),
    ("f1", "0t"),
    ("f2", "1f"),
    ("t0", "1t"),
    ("t1", "2f"),
    ("t2", "2t"),
    ("B0", "Bt"),
    ("B1", "Bff"),
    ("B2", "Bft"),
];

/// Affine map `x -> a x + b` of a string; with a leading `B` the map is the constant `b`.
pub fn affine(s: &[u8]) -> Result<(i128, i128), String> {
    let (mut a, mut b) = (1i128, 0i128);
    for (i, &ch) in s.iter().enumerate() {
        let (m, c) = match ch {
            b'B' => {
                if i != 0 {
                    return Err("B not first".to_string());
                }
                a = 0;
                b = 1;
                continue;
            }
            b'f' => (2, 0),
            b't' => (2, 1),
            b'0' => (3, 0),
            b'1' => (3, 1),
            b'2' => (3, 2),
            b'E' | b'D' => {
                if i + 1 != s.len() {
                    return Err("end marker not last".to_string());
                }
                if ch == b'E' { (1, 0) } else { (2, 1) }
            }
            _ => return Err(format!("unknown symbol {:?}", ch as char)),
        };
        a = a.checked_mul(m).ok_or("overflow")?;
        b = b
            .checked_mul(m)
            .and_then(|x| x.checked_add(c))
            .ok_or("overflow")?;
    }
    Ok((a, b))
}

/// One branch of a map: on n ≡ res (mod modulus), G(n) = (p n + q) / s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Branch {
    pub modulus: i128,
    pub res: i128,
    pub p: i128,
    pub q: i128,
    pub s: i128,
}

/// Collatz C: n/2 or 3n+1.
pub fn c_branch(res: i128, modulus: i128) -> Branch {
    if res % 2 == 0 {
        Branch {
            modulus,
            res,
            p: 1,
            q: 0,
            s: 2,
        }
    } else {
        Branch {
            modulus,
            res,
            p: 3,
            q: 1,
            s: 1,
        }
    }
}

/// Collatz T: n/2 or (3n+1)/2.
pub fn t_branch(res: i128, modulus: i128) -> Branch {
    if res % 2 == 0 {
        Branch {
            modulus,
            res,
            p: 1,
            q: 0,
            s: 2,
        }
    } else {
        Branch {
            modulus,
            res,
            p: 3,
            q: 1,
            s: 2,
        }
    }
}

/// The map S on odd numbers (Section 4.4): (3n+1)/2 on 3 mod 4, (3n+1)/4 on 1 mod 8,
/// (n-1)/4 on 5 mod 8.
pub fn s_branch(res: i128, modulus: i128) -> Branch {
    if res % 4 == 3 {
        Branch {
            modulus,
            res,
            p: 3,
            q: 1,
            s: 2,
        }
    } else if res % 8 == 1 {
        Branch {
            modulus,
            res,
            p: 3,
            q: 1,
            s: 4,
        }
    } else {
        Branch {
            modulus,
            res,
            p: 1,
            q: -1,
            s: 4,
        }
    }
}

/// Is `rule` value-preserving (auxiliary)?
pub fn is_aux_correct(rule: &Rule) -> Result<bool, String> {
    Ok(affine(&rule.lhs)? == affine(&rule.rhs)?)
}

/// Does `rule` apply `br` to every number its left side can denote?
pub fn applies_branch(rule: &Rule, br: &Branch) -> Result<bool, String> {
    let (al, bl) = affine(&rule.lhs)?;
    let (ar, brr) = affine(&rule.rhs)?;
    if al % br.modulus != 0 || (bl - br.res).rem_euclid(br.modulus) != 0 {
        return Ok(false);
    }
    Ok(br.s * ar == br.p * al && br.s * brr == br.p * bl + br.q)
}

fn bits(n: i128, k: u32) -> String {
    (0..k)
        .rev()
        .map(|i| if (n >> i) & 1 == 1 { 't' } else { 'f' })
        .collect()
}

/// Word w with affine(w)(x) = a x + c, for a = 2^j or 3·2^j and 0 <= c < a.
fn tail(c: i128, a: i128) -> Result<String, String> {
    let mut j = 0u32;
    let mut aa = a;
    while aa % 2 == 0 {
        aa /= 2;
        j += 1;
    }
    if !(aa == 1 || aa == 3) || c < 0 || c >= a {
        return Err(format!("no tail for {} x + {}", a, c));
    }
    if aa == 1 {
        return Ok(bits(c, j));
    }
    let p = 1i128 << j;
    let mut s = String::new();
    s.push(char::from(b'0' + (c / p) as u8));
    s.push_str(&bits(c % p, j));
    Ok(s)
}

/// Dynamic rule applying `br` to numbers whose last k binary digits are fixed
/// (`end` = 'E': residue mod 2^k of the value; 'D': the value is 2·val(w)+1, residue mod 2^(k+1)).
pub fn dynamic_rule(br: &Branch, k: u32, end: u8) -> Result<Rule, String> {
    let (lhs, num_a, num_c) = if end == b'E' {
        if br.modulus != 1 << k {
            return Err("modulus must be 2^k".to_string());
        }
        let mut l = bits(br.res, k);
        l.push('E');
        (l, br.p * (1i128 << k), br.p * br.res + br.q)
    } else {
        if br.modulus != 1 << (k + 1) || br.res % 2 == 0 {
            return Err("odd systems need an odd residue mod 2^(k+1)".to_string());
        }
        let mut l = bits(br.res >> 1, k);
        l.push('D');
        (l, br.p * (1i128 << (k + 1)), br.p * br.res + br.q)
    };
    if num_a % br.s != 0 || num_c % br.s != 0 {
        return Err("branch not integral on its class".to_string());
    }
    let (a, c) = (num_a / br.s, num_c / br.s);
    let rhs = if end == b'E' {
        let mut r = if a > 1 || c != 0 {
            tail(c, a)?
        } else {
            String::new()
        };
        r.push('E');
        r
    } else {
        if a % 2 != 0 || c % 2 == 0 {
            return Err("image not odd".to_string());
        }
        let mut r = tail((c - 1) / 2, a / 2)?;
        r.push('D');
        r
    };
    let rule = Rule::new(&lhs, &rhs);
    if !applies_branch(&rule, br)? {
        return Err(format!(
            "generated rule {} does not apply its branch",
            rule.text()
        ));
    }
    Ok(rule)
}

fn aux_rules() -> Vec<Rule> {
    AUX.iter().map(|(l, r)| Rule::new(l, r)).collect()
}

/// System T (11 rules) of the paper.
pub fn system_t() -> Result<Vec<Rule>, String> {
    let mut v = alloc::vec![
        dynamic_rule(&t_branch(0, 2), 1, b'E')?,
        dynamic_rule(&t_branch(1, 2), 1, b'E')?
    ];
    v.extend(aux_rules());
    Ok(v)
}

/// System S (12 rules) of the paper.
pub fn system_s() -> Result<Vec<Rule>, String> {
    let mut v = alloc::vec![
        dynamic_rule(&s_branch(1, 8), 2, b'D')?,
        dynamic_rule(&s_branch(5, 8), 2, b'D')?,
        dynamic_rule(&s_branch(3, 4), 1, b'D')?,
    ];
    v.extend(aux_rules());
    Ok(v)
}

/// Kinds of residue-split systems.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitKind {
    /// C on every class mod 2^k.
    C,
    /// C with even classes split and the single odd rule tE -> 2fE.
    CEven,
    /// T with odd classes split and the single even rule fE -> E.
    TOdd,
}

/// Dynamic rules (class, rule) of a split system; class `None` is the single unsplit rule.
pub fn split_rules(kind: SplitKind, k: u32) -> Result<Vec<(Option<i128>, Rule, Branch)>, String> {
    let m = 1i128 << k;
    let mut out = Vec::new();
    match kind {
        SplitKind::C => {
            for r in 0..m {
                let b = c_branch(r, m);
                out.push((Some(r), dynamic_rule(&b, k, b'E')?, b));
            }
        }
        SplitKind::CEven => {
            for r in (0..m).step_by(2) {
                let b = c_branch(r, m);
                out.push((Some(r), dynamic_rule(&b, k, b'E')?, b));
            }
            let b = c_branch(1, 2);
            out.push((None, dynamic_rule(&b, 1, b'E')?, b));
        }
        SplitKind::TOdd => {
            for r in (1..m).step_by(2) {
                let b = t_branch(r, m);
                out.push((Some(r), dynamic_rule(&b, k, b'E')?, b));
            }
            let b = t_branch(0, 2);
            out.push((None, dynamic_rule(&b, 1, b'E')?, b));
        }
    }
    Ok(out)
}

fn same_rule_set(cert: &Certificate, expected: &[Rule]) -> Result<(), String> {
    let mut a = cert.rules.clone();
    let mut b = expected.to_vec();
    a.sort();
    b.sort();
    let n = a.len();
    a.dedup();
    if a.len() != n {
        return Err("duplicate rule in certificate".to_string());
    }
    if a != b {
        let extra: Vec<String> = a
            .iter()
            .filter(|r| !b.contains(r))
            .map(Rule::text)
            .collect();
        let missing: Vec<String> = b
            .iter()
            .filter(|r| !a.contains(r))
            .map(Rule::text)
            .collect();
        return Err(format!(
            "certificate rules differ from the claimed system (extra: [{}], missing: [{}])",
            extra.join(" "),
            missing.join(" ")
        ));
    }
    Ok(())
}

fn markers(cert: &Certificate, end: &str) -> Result<(), String> {
    if cert.starts != b"B" || cert.ends != end.as_bytes() {
        return Err(format!("claim needs startsym B and endsym {}", end));
    }
    Ok(())
}

/// Every n < 2^k reaches 1 under C (so a nonconvergent trajectory stays >= 2^k).
fn small_values_converge(k: u32) -> bool {
    for n0 in 1..(1u64 << k) {
        let mut n = n0;
        let mut steps = 0u32;
        while n != 1 {
            n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 };
            steps += 1;
            if steps > 10_000 {
                return false;
            }
        }
    }
    true
}

/// Check a claim against the certificate's rules and return the theorem it establishes.
///
/// Claims: `T-minus L>R`, `S-minus L>R`, `avoid K KIND R1,R2,...` (KIND = C | Ceven | Todd).
pub fn check_claim(claim: &str, cert: &Certificate) -> Result<String, String> {
    let mut it = claim.split_whitespace();
    let what = it.next().unwrap_or("");
    match what {
        "T-minus" | "S-minus" => {
            let tok = it.next().ok_or("claim needs a rule")?;
            let (l, r) = tok.split_once('>').ok_or("bad rule in claim")?;
            let left_out = Rule::new(l, r);
            let (full, end) = if what == "T-minus" {
                (system_t()?, "E")
            } else {
                (system_s()?, "D")
            };
            if !full.contains(&left_out) {
                return Err(format!("{} is not a rule of the system", left_out.text()));
            }
            markers(cert, end)?;
            let expected: Vec<Rule> = full.into_iter().filter(|x| *x != left_out).collect();
            same_rule_set(cert, &expected)?;
            // independent arithmetic check of every rule
            let branches: Vec<Branch> = if what == "T-minus" {
                alloc::vec![t_branch(0, 2), t_branch(1, 2)]
            } else {
                alloc::vec![s_branch(1, 8), s_branch(5, 8), s_branch(3, 4)]
            };
            for rule in &cert.rules {
                let ok = is_aux_correct(rule)?
                    || branches
                        .iter()
                        .any(|b| applies_branch(rule, b).unwrap_or(false));
                if !ok {
                    return Err(format!("rule {} is arithmetically wrong", rule.text()));
                }
            }
            let sys = if what == "T-minus" { "T" } else { "S" };
            let mut s = format!(
                "SN({sys} \\ {{{}}}): the Yolcu-Aaronson-Heule system {sys} without the rule {} terminates on all canonical strings.",
                left_out.text(),
                left_out.text()
            );
            if what == "S-minus" {
                let note = match tok {
                    "ffD>0D" => {
                        " Equivalently: every nonconvergent S-trajectory contains some n = 1 (mod 8) (Prop. 4.5.1; open in the paper)."
                    }
                    "tfD>D" => {
                        " Equivalently: every nonconvergent S-trajectory contains some n = 5 (mod 8) (Prop. 4.5.2; open in the paper)."
                    }
                    "tD>2D" => {
                        " Equivalently: every nonconvergent S-trajectory contains some n = 3 (mod 4) (Prop. 4.6)."
                    }
                    _ => "",
                };
                s.push_str(note);
            }
            Ok(s)
        }
        "avoid" => {
            let k: u32 = it
                .next()
                .and_then(|t| t.parse().ok())
                .ok_or("avoid needs K")?;
            if !(1..=12).contains(&k) {
                return Err("K must be 1..=12".to_string());
            }
            let kind = match it.next() {
                Some("C") => SplitKind::C,
                Some("Ceven") => SplitKind::CEven,
                Some("Todd") => SplitKind::TOdd,
                _ => return Err("kind must be C, Ceven or Todd".to_string()),
            };
            let classes: Vec<i128> = it
                .next()
                .ok_or("avoid needs classes")?
                .split(',')
                .map(|t| t.parse::<i128>().map_err(|_| "bad class".to_string()))
                .collect::<Result<_, _>>()?;
            let m = 1i128 << k;
            for c in &classes {
                if *c < 0 || *c >= m {
                    return Err("class out of range".to_string());
                }
                let parity_ok = match kind {
                    SplitKind::C => true,
                    SplitKind::CEven => c % 2 == 0,
                    SplitKind::TOdd => c % 2 == 1,
                };
                if !parity_ok {
                    return Err("class parity does not match the system kind".to_string());
                }
            }
            if it.next().is_some() {
                return Err("trailing text in claim".to_string());
            }
            markers(cert, "E")?;
            let split = split_rules(kind, k)?;
            let mut expected: Vec<Rule> = split
                .iter()
                .filter(|(c, _, _)| c.map(|c| !classes.contains(&c)).unwrap_or(true))
                .map(|(_, r, _)| r.clone())
                .collect();
            expected.extend(aux_rules());
            same_rule_set(cert, &expected)?;
            // independent arithmetic checks: aux rules keep the value; for every class not
            // avoided there is a rule whose left side is exactly that class's k bits + E and
            // which applies the map's branch.
            for rule in &cert.rules {
                let dynamic_ok = split
                    .iter()
                    .any(|(_, _, b)| applies_branch(rule, b).unwrap_or(false));
                if !(is_aux_correct(rule)? || dynamic_ok) {
                    return Err(format!("rule {} is arithmetically wrong", rule.text()));
                }
            }
            for (c, _, b) in &split {
                if let Some(c) = c {
                    if classes.contains(c) {
                        continue;
                    }
                }
                let want_lhs = |r: &Rule| applies_branch(r, b).unwrap_or(false);
                if !cert.rules.iter().any(want_lhs) {
                    return Err(format!("no rule applies the branch for class {:?}", c));
                }
            }
            if !small_values_converge(k) {
                return Err("small values do not converge".to_string());
            }
            let list: Vec<String> = classes.iter().map(|c| c.to_string()).collect();
            let (map, elem) = match kind {
                SplitKind::TOdd => ("T (n/2, (3n+1)/2)", "odd element"),
                _ => ("C (n/2, 3n+1)", "element"),
            };
            Ok(format!(
                "Every nonconvergent Collatz trajectory contains an {elem} n with n mod {m} in {{{}}}. \
                 (Termination of the residue-split system for {map} mod 2^{k} without the dynamic rules of these classes, \
                 plus: the auxiliary rules normalise any canonical string to binary, and every n < 2^{k} reaches 1.)",
                list.join(", ")
            ))
        }
        _ => Err(format!("unknown claim {:?}", what)),
    }
}
