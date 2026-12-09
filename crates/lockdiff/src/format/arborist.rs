//! The slice of npm's Arborist tree that decides a package's flags: the
//! dependency edges (`Node#loadDeps`, `Node#resolve`), the dev/optional/peer
//! flag walk npm re-runs when the lockfile's root disagrees with the root
//! manifest (`calcDepFlags`, `#checkRootEdges`), and bundling
//! (`Node#getBundler`, `#assignBundles`).
//!
//! npm reads the flags straight from the lockfile unless the root entry lists
//! one dependency under two types (a name in both `peerDependencies` and
//! `devDependencies`, or a `devDependencies` entry that is also a
//! workspace); then it recomputes every flag from the graph, and so does this
//! module. `inBundle` is always computed from the graph, as npm does.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::DepKind;

/// An edge type, in the order `Node#loadDeps` creates them (a later type
/// replaces an earlier edge of the same name; workspace edges are never
/// replaced).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdgeType {
    Peer,
    PeerOptional,
    Prod,
    Optional,
    Dev,
    Workspace,
}

impl EdgeType {
    fn of(k: DepKind) -> EdgeType {
        match k {
            DepKind::Peer => EdgeType::Peer,
            DepKind::PeerOptional => EdgeType::PeerOptional,
            DepKind::Prod => EdgeType::Prod,
            DepKind::Optional => EdgeType::Optional,
            DepKind::Dev => EdgeType::Dev,
        }
    }
    fn peer(self) -> bool {
        matches!(self, EdgeType::Peer | EdgeType::PeerOptional)
    }
    fn optional(self) -> bool {
        matches!(self, EdgeType::Optional | EdgeType::PeerOptional)
    }
    fn dev(self) -> bool {
        self == EdgeType::Dev
    }
}

/// What the graph needs to know about one lockfile entry.
pub struct Input {
    pub loc: String,
    pub link_target: Option<String>,
    pub dev: bool,
    pub optional: bool,
    pub dev_optional: bool,
    pub peer: bool,
    pub in_bundle: bool,
    /// `bundleDependencies` names (`None`: absent).
    pub bundle: Option<Vec<String>>,
    pub deps: Vec<(String, DepKind)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub dev: bool,
    pub optional: bool,
    pub dev_optional: bool,
    pub peer: bool,
}

struct Node {
    folder: String,
    link: Option<usize>,
    parent: Option<usize>,
    flags: Flags,
    in_bundle_meta: bool,
    bundle: Vec<String>,
    edges_out: Vec<(EdgeType, Option<usize>)>,
    edges_in: Vec<usize>,
}

pub struct Output {
    /// Per input entry, in input order: final flags and `inBundle`.
    pub flags: Vec<(Flags, bool)>,
    /// Entries whose `inBundle` came from the lockfile because the search
    /// ran out of [`BUNDLE_BUDGET`].
    pub bundle_fallbacks: usize,
}

fn folder_name(loc: &str) -> String {
    let mut it = loc.rsplit('/');
    let base = it.next().unwrap_or("");
    match it.next() {
        Some(s) if s.starts_with('@') => alloc::format!("{s}/{base}"),
        _ => base.to_string(),
    }
}

/// The location of the package whose `node_modules` holds `loc`
/// (`""` for the root), or `None` for a folder outside `node_modules`.
fn parent_loc(loc: &str) -> Option<String> {
    let mut last = None;
    let mut i = 0;
    while let Some(j) = loc[i..].find("node_modules/") {
        let p = i + j;
        if p == 0 || loc.as_bytes()[p - 1] == b'/' {
            last = Some(p);
        }
        i = p + 1;
    }
    let p = last?;
    let rest = &loc[p + 13..];
    let segs = if rest.starts_with('@') { 2 } else { 1 };
    if rest.is_empty() || rest.split('/').count() != segs {
        return None;
    }
    Some(if p == 0 {
        String::new()
    } else {
        loc[..p - 1].to_string()
    })
}

/// Build the graph and compute flags and bundling.
///
/// `inputs[0]` must be the root (`loc == ""`). `workspaces` are the root's
/// workspace (name, location) pairs. `recompute` forces `calcDepFlags`.
/// `v1` applies `#assignBundles` and `#fixDependencies`' typing.
pub fn compute(inputs: &[Input], workspaces: &[(String, String)], v1: bool) -> Output {
    let n = inputs.len();
    let idx: BTreeMap<&str, usize> = inputs
        .iter()
        .enumerate()
        .map(|(i, x)| (x.loc.as_str(), i))
        .collect();
    let mut nodes: Vec<Node> = inputs
        .iter()
        .map(|x| Node {
            folder: folder_name(&x.loc),
            link: None,
            parent: None,
            flags: Flags {
                dev: x.dev,
                optional: x.optional,
                dev_optional: x.dev_optional,
                peer: x.peer,
            },
            in_bundle_meta: x.in_bundle,
            bundle: x.bundle.clone().unwrap_or_default(),
            edges_out: Vec::new(),
            edges_in: Vec::new(),
        })
        .collect();
    for (i, x) in inputs.iter().enumerate().skip(1) {
        nodes[i].parent = parent_loc(&x.loc).and_then(|p| idx.get(p.as_str()).copied());
        nodes[i].link = x.link_target.as_deref().and_then(|t| idx.get(t).copied());
    }
    // a link starts with its target's flags (Arborist #loadLink)
    for i in 1..n {
        if let Some(t) = nodes[i].link {
            nodes[i].flags = nodes[t].flags;
        }
    }

    // Node#resolve: own node_modules, then up through parent / fsParent.
    let resolve = |from: usize, name: &str| -> Option<usize> {
        let loc = inputs[from].loc.as_str();
        let segs: Vec<&str> = loc.split('/').filter(|s| !s.is_empty()).collect();
        for k in (0..=segs.len()).rev() {
            let prefix = segs[..k].join("/");
            if k != segs.len() && !prefix.is_empty() && !idx.contains_key(prefix.as_str()) {
                continue;
            }
            let check = if prefix.is_empty() {
                alloc::format!("node_modules/{name}")
            } else {
                alloc::format!("{prefix}/node_modules/{name}")
            };
            if let Some(&j) = idx.get(check.as_str()) {
                return Some(j);
            }
        }
        None
    };

    // v1: #fixDependencies types each `requires` by the flags of what it resolves to
    let mut typed: Vec<Vec<(String, EdgeType)>> = Vec::with_capacity(n);
    for (i, x) in inputs.iter().enumerate() {
        let mut v = Vec::new();
        for (name, kind) in &x.deps {
            let mut t = EdgeType::of(*kind);
            if v1 && i != 0 {
                let dep = resolve(i, name);
                t = EdgeType::Prod;
                if let Some(d) = dep {
                    if inputs[d].optional && !x.optional {
                        t = EdgeType::Optional;
                    } else if inputs[d].dev && !x.dev {
                        t = EdgeType::Dev;
                    }
                }
            }
            v.push((name.clone(), t));
        }
        typed.push(v);
    }

    // Node#loadDeps: one edge per name, later types win; dev only for tops.
    let mut edge_names: Vec<BTreeMap<String, EdgeType>> = Vec::with_capacity(n);
    for (i, deps) in typed.iter().enumerate() {
        let mut m: BTreeMap<String, EdgeType> = BTreeMap::new();
        if nodes[i].link.is_some() || (i != 0 && inputs[i].link_target.is_some()) {
            edge_names.push(m);
            continue;
        }
        let top = i == 0 || nodes[i].parent.is_none();
        for order in [
            EdgeType::Peer,
            EdgeType::PeerOptional,
            EdgeType::Prod,
            EdgeType::Optional,
            EdgeType::Dev,
        ] {
            if order == EdgeType::Dev && !top {
                continue;
            }
            for (name, t) in deps {
                if *t == order {
                    m.insert(name.clone(), *t);
                }
            }
        }
        if i == 0 {
            for (name, _) in workspaces {
                m.insert(name.clone(), EdgeType::Workspace);
            }
        }
        edge_names.push(m);
    }
    for (i, m) in edge_names.iter().enumerate() {
        for (name, t) in m {
            let to = resolve(i, name);
            nodes[i].edges_out.push((*t, to));
            if let Some(j) = to {
                nodes[j].edges_in.push(i);
            }
        }
    }

    // #checkRootEdges: a root dependency listed under a type its edge does not
    // have makes npm distrust every flag and recompute them.
    let mut suspect = false;
    if !v1 {
        for (name, kind) in &inputs[0].deps {
            if edge_names[0].get(name) != Some(&EdgeType::of(*kind)) {
                suspect = true;
            }
        }
    }
    if suspect {
        calc_dep_flags(&mut nodes);
    }

    // #assignBundles (lockfileVersion 1 only)
    if v1 {
        for i in 1..n {
            if !nodes[i].in_bundle_meta || nodes[i].link.is_some() {
                continue;
            }
            let Some(p) = nodes[i].parent else { continue };
            if nodes[p].in_bundle_meta {
                continue;
            }
            let name = nodes[i].folder.clone();
            if edge_names[p].contains_key(&name) {
                nodes[p].bundle.push(name);
            }
        }
    }

    let (bundled, bundle_fallbacks) = in_bundle(&nodes);
    Output {
        flags: nodes
            .iter()
            .zip(bundled)
            .map(|(nd, b)| (nd.flags, b))
            .collect(),
        bundle_fallbacks,
    }
}

/// Visits of [`get_bundler`] allowed per lockfile. npm's search is quadratic
/// in the worst case; real lockfiles need far less (research/lockdiff/README.md).
pub const BUNDLE_BUDGET: u64 = 20_000_000;

/// `node.inBundle` for every node: `Node#getBundler() !== null`.
///
/// A bundler is always a package with `bundleDependencies` and an ancestor of
/// the node asking, so only nodes below such a package are searched (this is
/// exact). Past [`BUNDLE_BUDGET`] visits the remaining nodes take the
/// `inBundle` / `bundled` flag the lockfile records.
fn in_bundle(nodes: &[Node]) -> (Vec<bool>, usize) {
    let n = nodes.len();
    let mut out = alloc::vec![false; n];
    if nodes.iter().all(|nd| nd.bundle.is_empty()) {
        return (out, 0);
    }
    // below[i]: some strict ancestor of i lists bundleDependencies
    let mut below: Vec<Option<bool>> = alloc::vec![None; n];
    for i in 0..n {
        let mut chain = Vec::new();
        let mut cur = i;
        let known = loop {
            if let Some(v) = below[cur] {
                break v;
            }
            chain.push(cur);
            match nodes[cur].parent {
                None => break false,
                Some(p) if !nodes[p].bundle.is_empty() => break true,
                Some(p) => cur = p,
            }
        };
        // every node on the chain has the same answer: its ancestors past
        // `cur` are the same, and none of the chain's own members bundles
        for c in chain {
            below[c] = Some(known);
        }
    }
    let mut seen = alloc::vec![0u32; n];
    let mut budget = BUNDLE_BUDGET;
    let mut fallbacks = 0;
    for i in 0..n {
        if below[i] != Some(true) {
            continue;
        }
        out[i] = match get_bundler(nodes, i, &mut seen, i as u32 + 1, &mut budget) {
            Some(b) => b.is_some(),
            None => {
                fallbacks += 1;
                nodes[i].in_bundle_meta
            }
        };
    }
    (out, fallbacks)
}

/// `Node#getBundler(path)` with npm's cycle guard (`seen[x] == stamp` is
/// "x is on `path`"), as an explicit stack so a deep graph cannot overflow
/// the call stack. `None` when the budget runs out.
fn get_bundler(
    nodes: &[Node],
    start: usize,
    seen: &mut [u32],
    stamp: u32,
    budget: &mut u64,
) -> Option<Option<usize>> {
    // frames: (node, next edgesIn index, or usize::MAX while its parent is asked)
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut call = Some(start);
    let mut ret: Option<usize> = None;
    loop {
        if let Some(i) = call.take() {
            if seen[i] == stamp {
                ret = None; // made a cycle: not bundled
            } else {
                seen[i] = stamp;
                if *budget == 0 {
                    return None;
                }
                *budget -= 1;
                match nodes[i].parent {
                    None => ret = None,
                    Some(p) => {
                        stack.push((i, usize::MAX));
                        call = Some(p);
                        continue;
                    }
                }
            }
        }
        // the innermost call returned `ret`: resume its caller
        let Some(&(i, k)) = stack.last() else {
            return Some(ret);
        };
        let parent = nodes[i].parent.unwrap_or(0);
        let next = if k == usize::MAX {
            if ret.is_some() {
                stack.pop();
                continue; // the parent's bundler is ours
            }
            if nodes[parent].bundle.iter().any(|b| *b == nodes[i].folder) {
                stack.pop();
                ret = Some(parent);
                continue;
            }
            0
        } else {
            if ret == Some(parent) {
                stack.pop();
                continue;
            }
            k + 1
        };
        match nodes[i].edges_in.get(next) {
            Some(&from) => {
                stack.last_mut().unwrap().1 = next;
                call = Some(from);
            }
            None => {
                stack.pop();
                ret = None;
            }
        }
    }
}

/// `calcDepFlags(tree)` after `resetDepFlags` on every node but the root.
fn calc_dep_flags(nodes: &mut [Node]) {
    let all = Flags {
        dev: true,
        optional: true,
        dev_optional: true,
        peer: true,
    };
    for (i, nd) in nodes.iter_mut().enumerate() {
        nd.flags = if i == 0 { Flags::default() } else { all };
    }
    let mut seen = alloc::vec![false; nodes.len()];
    let mut queue = alloc::vec![0usize];
    while let Some(i) = queue.pop() {
        seen[i] = true;
        if let Some(t) = nodes[i].link {
            let f = nodes[i].flags;
            let tf = &mut nodes[t].flags;
            let mut changed = false;
            if tf.dev && !f.dev {
                tf.dev = false;
                changed = true;
            }
            if tf.optional && !f.optional {
                tf.optional = false;
                changed = true;
            }
            if tf.dev_optional && !f.dev_optional {
                tf.dev_optional = false;
                changed = true;
            }
            if tf.peer && !f.peer {
                tf.peer = false;
                changed = true;
            }
            if changed || !seen[t] {
                queue.push(t);
            }
            continue;
        }
        let f = nodes[i].flags;
        let edges = nodes[i].edges_out.clone();
        for (t, to) in edges {
            let Some(j) = to else { continue };
            let tf = &mut nodes[j].flags;
            let mut changed = false;
            if tf.dev && !f.dev && !t.dev() {
                tf.dev = false;
                changed = true;
            }
            if tf.optional && !f.optional && !t.optional() {
                tf.optional = false;
                changed = true;
            }
            if tf.dev_optional
                && !f.dev_optional
                && !f.dev
                && !f.optional
                && !t.dev()
                && !t.optional()
            {
                tf.dev_optional = false;
                changed = true;
            }
            if tf.peer && !f.peer && !t.peer() {
                tf.peer = false;
                changed = true;
            }
            if changed {
                queue.push(j);
            }
        }
    }
    for (i, nd) in nodes.iter_mut().enumerate() {
        if i != 0 && seen[i] && nd.flags.dev_optional && (nd.flags.dev || nd.flags.optional) {
            nd.flags.dev_optional = false;
        }
    }
}

/// Workspace folders: lockfile locations outside `node_modules` that match
/// the root's `workspaces` globs (`*` one path segment, `**` any number).
pub fn match_workspaces(patterns: &[String], locations: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for loc in locations {
        if loc.is_empty() || loc.contains("node_modules") {
            continue;
        }
        let mut hit = false;
        for p in patterns {
            let (neg, pat) = match p.strip_prefix('!') {
                Some(r) => (true, r),
                None => (false, p.as_str()),
            };
            let pat = pat.trim_start_matches("./").trim_end_matches('/');
            if glob(pat, loc) {
                hit = !neg;
            }
        }
        if hit {
            out.push(loc.to_string());
        }
    }
    out
}

fn glob(pat: &str, path: &str) -> bool {
    let p: Vec<&str> = pat.split('/').filter(|s| !s.is_empty()).collect();
    let s: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    glob_segs(&p, &s)
}

fn glob_segs(p: &[&str], s: &[&str]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(&"**") => (0..=s.len()).any(|k| glob_segs(&p[1..], &s[k..])),
        Some(seg) => {
            !s.is_empty()
                && seg_match(seg.as_bytes(), s[0].as_bytes())
                && glob_segs(&p[1..], &s[1..])
        }
    }
}

fn seg_match(p: &[u8], s: &[u8]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(b'*') => (0..=s.len()).any(|k| seg_match(&p[1..], &s[k..])),
        Some(b'?') => !s.is_empty() && seg_match(&p[1..], &s[1..]),
        Some(c) => !s.is_empty() && *c == s[0] && seg_match(&p[1..], &s[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parents() {
        assert_eq!(parent_loc("node_modules/a").as_deref(), Some(""));
        assert_eq!(parent_loc("node_modules/@s/a").as_deref(), Some(""));
        assert_eq!(
            parent_loc("node_modules/a/node_modules/@s/b").as_deref(),
            Some("node_modules/a")
        );
        assert_eq!(
            parent_loc("packages/x/node_modules/b").as_deref(),
            Some("packages/x")
        );
        assert_eq!(parent_loc("packages/x"), None);
    }

    #[test]
    fn globs() {
        let pats = ["packages/*".to_string(), "tools/eslint".to_string()];
        let locs = [
            "packages/a",
            "packages/a/b",
            "tools/eslint",
            "eslint",
            "node_modules/x",
        ];
        assert_eq!(
            match_workspaces(&pats, &locs),
            ["packages/a", "tools/eslint"]
        );
    }
}
