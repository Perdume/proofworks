//! What a Dockerfile means once buildkit has parsed it: build stages and the
//! settings each stage leaves in its image config. Only the parts the linter
//! needs: the effective `USER` (checked against buildkit's own
//! `dockerfile2llb` in `make verify-full`) and where each instruction came from.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::parser::{Arg, Dockerfile, Node, resolve_command};
use crate::shlex::Lex;

/// One `FROM` ... up to the next `FROM`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stage {
    /// Index into `Dockerfile::children` of the `FROM`.
    pub from_index: usize,
    /// Base image or earlier stage name, as written.
    pub base: Vec<u8>,
    /// `AS name`, lowercased as buildkit stores it.
    pub name: Option<Vec<u8>>,
    /// Index of the earlier stage this one builds on, if `base` names one.
    pub parent: Option<usize>,
    /// Indices of this stage's own instructions (after the `FROM`).
    pub instructions: Vec<usize>,
}

/// The effective user of a stage's image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum User {
    /// No `USER` in this stage or any stage it builds on: whatever the base
    /// image says, which for most images (and for `scratch`) is root.
    Unset,
    /// The last `USER`: `value` is what dockerfile2llb stores in the image
    /// config (quotes removed, escapes applied), `raw` the argument as
    /// written, `index` the instruction (an `ONBUILD` of the parent stage when
    /// the user comes from a trigger).
    Set {
        value: Vec<u8>,
        raw: Vec<u8>,
        index: usize,
    },
}

/// How the container runtime (runc / moby `user.GetExecUser`) reads the user
/// part of `USER user[:group]`: a name, or a number when `strconv.Atoi`
/// accepts it; an empty name keeps the default user, root.
pub fn is_root_user_spec(value: &[u8]) -> bool {
    let name = value.split(|&b| b == b':').next().unwrap_or(&[]);
    if name.is_empty() || name == b"root" {
        return true;
    }
    let digits = match name {
        [b'+' | b'-', rest @ ..] => rest,
        _ => name,
    };
    !digits.is_empty() && digits.iter().all(|&b| b == b'0')
}

impl User {
    /// Root for certain: no `USER`, or a user spec the runtime maps to uid 0.
    pub fn is_root(&self) -> bool {
        match self {
            User::Unset => true,
            User::Set { value, .. } => is_root_user_spec(value),
        }
    }
    /// The value depends on build arguments or environment variables.
    pub fn is_dynamic(&self) -> bool {
        matches!(self, User::Set { raw, .. } if raw.contains(&b'$'))
    }
}

/// The `USER` argument after dockerfile2llb's word expansion (no variables).
fn expand_user(raw: &[u8], escape: u8) -> Vec<u8> {
    let lex = Lex {
        escape: escape as u32,
        raw_quotes: false,
        raw_escapes: false,
    };
    match lex.process_word(raw) {
        Ok(s) => s.into_bytes(),
        Err(_) => raw.to_vec(),
    }
}

fn word(n: &Node, i: usize) -> Option<&[u8]> {
    match n.args.get(i)? {
        Arg::Word(w) => Some(w),
        Arg::Sub(_) => None,
    }
}

/// Splits the instructions into stages, buildkit-style. Instructions before
/// the first `FROM` (only `ARG` is legal there) belong to no stage.
pub fn stages(df: &Dockerfile) -> Vec<Stage> {
    let mut out: Vec<Stage> = Vec::new();
    for (i, n) in df.children.iter().enumerate() {
        if resolve_command(&n.value) == Some("from") {
            let base = word(n, 0).unwrap_or(&[]).to_vec();
            let name = match (word(n, 1), word(n, 2)) {
                (Some(a), Some(nm)) if a.eq_ignore_ascii_case(b"as") => {
                    Some(nm.to_ascii_lowercase())
                }
                _ => None,
            };
            out.push(Stage {
                from_index: i,
                base,
                name,
                parent: None,
                instructions: Vec::new(),
            });
        } else if let Some(s) = out.last_mut() {
            s.instructions.push(i);
        }
    }
    // dockerfile2llb looks the base up as written among the (lowercased)
    // names of the stages before it and takes the last one of that name. The
    // last stage of each name so far is kept in a map: searching all earlier
    // stages again for every FROM took the square of the number of stages
    // (80,000 `FROM scratch` lines, 1 MB, took 11 s).
    let parents: Vec<Option<usize>> = {
        let mut last: BTreeMap<&[u8], usize> = BTreeMap::new();
        out.iter()
            .enumerate()
            .map(|(k, s)| {
                let parent = last.get(&s.base[..]).copied();
                if let Some(nm) = &s.name {
                    last.insert(&nm[..], k);
                }
                parent
            })
            .collect()
    };
    for (s, parent) in out.iter_mut().zip(parents) {
        s.parent = parent;
    }
    out
}

fn user_of(df: &Dockerfile, n: &Node, index: usize) -> User {
    let raw = word(n, 0).unwrap_or(&[]).to_vec();
    User::Set {
        value: expand_user(&raw, df.escape_token),
        raw,
        index,
    }
}

/// The effective `USER` of stage `k`: the parent stage's user (for
/// `FROM <earlier stage>`), then the parent's `ONBUILD USER` triggers (buildkit
/// runs a stage's ONBUILD instructions when a later stage builds on it), then
/// the stage's own `USER` instructions.
pub fn stage_user(df: &Dockerfile, st: &[Stage], k: usize) -> User {
    // Walk the parent chain without recursion (chains can be long).
    let mut chain = alloc::vec![k];
    let mut cur = k;
    while let Some(p) = st[cur].parent.filter(|&p| p < cur) {
        chain.push(p);
        cur = p;
    }
    let mut u = User::Unset;
    let mut prev: Option<usize> = None;
    for &s in chain.iter().rev() {
        if let Some(p) = prev {
            for &j in &st[p].instructions {
                let n = &df.children[j];
                if resolve_command(&n.value) == Some("onbuild") {
                    if let Some(Arg::Sub(c)) = n.args.first() {
                        if resolve_command(&c.value) == Some("user") {
                            u = user_of(df, c, j);
                        }
                    }
                }
            }
        }
        for &j in &st[s].instructions {
            let n = &df.children[j];
            if resolve_command(&n.value) == Some("user") {
                u = user_of(df, n, j);
            }
        }
        prev = Some(s);
    }
    u
}

/// The effective user of the image `docker build` produces by default (the
/// last stage), or `None` when the file has no `FROM`.
pub fn final_user(df: &Dockerfile) -> Option<User> {
    let st = stages(df);
    if st.is_empty() {
        return None;
    }
    Some(stage_user(df, &st, st.len() - 1))
}

/// First physical line of each heredoc body of `n`, in order.
pub fn heredoc_body_lines(n: &Node) -> Vec<usize> {
    let used: usize = n
        .heredocs
        .iter()
        .map(|h| h.content.iter().filter(|&&b| b == b'\n').count() + 1)
        .sum();
    let mut line = n.end_line.saturating_sub(used) + 1;
    let mut out = Vec::new();
    for h in &n.heredocs {
        out.push(line);
        line += h.content.iter().filter(|&&b| b == b'\n').count() + 1;
    }
    out
}
