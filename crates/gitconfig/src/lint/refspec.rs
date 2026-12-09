//! git's refspec parser (`parse_refspec` in refspec.c) and
//! `check_refname_format` (refs.c), for `remote.<name>.fetch` and
//! `remote.<name>.push`: git parses every refspec of every remote when it
//! reads the remote configuration and dies on one it cannot parse
//! (`fatal: invalid refspec`), in `git status`, `branch`, `fetch` and
//! `push` alike. Checked against git 2.43 and 2.52.0 on 6,446 refspecs of
//! each kind (research/gitconfig/refspecs).

use alloc::vec::Vec;

/// Whether git parses `spec` as a fetch refspec (`fetch`) or a push one.
/// Object names are taken to be SHA-1 (40 hex digits).
pub(super) fn refspec_ok(spec: &[u8], fetch: bool) -> bool {
    let mut lhs = spec;
    let mut negative = false;
    if let Some(rest) = lhs.strip_prefix(b"+") {
        lhs = rest;
    } else if let Some(rest) = lhs.strip_prefix(b"^") {
        negative = true;
        lhs = rest;
    }
    let colon = lhs.iter().rposition(|&c| c == b':');
    if negative && colon.is_some() {
        return false;
    }
    // ":" (or "+:") pushes matching refs.
    if !fetch && lhs == b":" {
        return true;
    }
    let (src, dst) = match colon {
        Some(i) => (&lhs[..i], Some(&lhs[i + 1..])),
        None => (lhs, None),
    };
    let mut glob = dst.is_some_and(|d| d.contains(&b'*'));
    if src.contains(&b'*') {
        if (dst.is_some() && !glob) || (dst.is_none() && !negative && fetch) {
            return false;
        }
        glob = true;
    } else if dst.is_some() && glob {
        return false;
    }
    let src: &[u8] = if src == b"@" { b"HEAD" } else { src };
    let is_oid = |s: &[u8]| s.len() == 40 && s.iter().all(u8::is_ascii_hexdigit);
    if negative {
        return !src.is_empty() && !is_oid(src) && refname_ok(src, glob);
    }
    if fetch {
        (src.is_empty() || is_oid(src) || refname_ok(src, glob))
            && dst.is_none_or(|d| d.is_empty() || refname_ok(d, glob))
    } else {
        (src.is_empty() || !glob || refname_ok(src, glob))
            && match dst {
                None => refname_ok(src, glob),
                Some(d) => !d.is_empty() && refname_ok(d, glob),
            }
    }
}

/// `check_refname_format(name, REFNAME_ALLOW_ONELEVEL)`, with
/// `REFNAME_REFSPEC_PATTERN` (one `*` allowed) when `pattern`.
pub(super) fn refname_ok(name: &[u8], mut pattern: bool) -> bool {
    if name == b"@" {
        return false;
    }
    for comp in name.split(|&c| c == b'/') {
        if comp.is_empty() || comp[0] == b'.' || comp.ends_with(b".lock") {
            return false;
        }
        let mut last = 0u8;
        for &c in comp {
            match c {
                0x01..=0x20 | 0x7f | b':' | b'?' | b'[' | b'\\' | b'^' | b'~' => return false,
                b'.' if last == b'.' => return false,
                b'{' if last == b'@' => return false,
                b'*' if !pattern => return false,
                b'*' => pattern = false,
                _ => {}
            }
            last = c;
        }
    }
    name.last() != Some(&b'.')
}

/// A refspec close to `spec` that git parses: blanks removed, and a `/*`
/// (or `*`) added to the side of a pattern that lacks it
/// (`+refs/heads/*:refs/remotes/origin` → `+refs/heads/*:refs/remotes/origin/*`).
pub(super) fn repair(spec: &[u8], fetch: bool) -> Option<Vec<u8>> {
    let squeezed: Vec<u8> = spec
        .iter()
        .copied()
        .filter(|c| !matches!(c, b' ' | b'\t'))
        .collect();
    let mut tries = alloc::vec![squeezed.clone()];
    for base in [spec.to_vec(), squeezed] {
        let Some(i) = base.iter().rposition(|&c| c == b':') else {
            continue;
        };
        let (src, dst) = (&base[..i + 1], &base[i + 1..]);
        let star = |side: &[u8]| {
            let mut s = side.to_vec();
            if !s.ends_with(b"/") {
                s.push(b'/');
            }
            s.push(b'*');
            s
        };
        if src.contains(&b'*') && !dst.contains(&b'*') && !dst.is_empty() {
            tries.push([src, &star(dst)].concat());
        }
        if dst.contains(&b'*') && !src.contains(&b'*') && src.len() > 1 {
            let mut t = star(&src[..i]);
            t.push(b':');
            t.extend_from_slice(dst);
            tries.push(t);
        }
    }
    tries
        .into_iter()
        .find(|t| t.as_slice() != spec && refspec_ok(t, fetch))
}
