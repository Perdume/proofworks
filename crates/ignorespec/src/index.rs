//! The path list of git's index file (versions 2, 3 and 4, SHA-1 or
//! SHA-256), used to tell tracked paths apart: ignore rules never apply to
//! a tracked path. Only the names are read; stat data and object ids are
//! skipped. A split index (`link` extension) is read from its own file
//! only.

use alloc::vec::Vec;

/// Sorted tracked paths. Sparse-index directory entries end with `/`.
#[derive(Clone, Debug, Default)]
pub struct Index {
    paths: Vec<Vec<u8>>,
    /// The same, ASCII-lowercased and sorted, for `core.ignoreCase` lookups.
    folded: Vec<Vec<u8>>,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn varint(b: &[u8], pos: &mut usize) -> Option<usize> {
    let mut c = *b.get(*pos)?;
    *pos += 1;
    let mut val: usize = (c & 127) as usize;
    while c & 128 != 0 {
        val = val.checked_add(1)?;
        c = *b.get(*pos)?;
        *pos += 1;
        val = val.checked_mul(128)?.checked_add((c & 127) as usize)?;
    }
    Some(val)
}

impl Index {
    /// Parse an index file. `sha256` selects 32-byte object ids.
    pub fn parse(b: &[u8], sha256: bool) -> Result<Index, &'static str> {
        const BAD: &str = "malformed index file";
        if b.get(..4) != Some(b"DIRC") {
            return Err("not an index file");
        }
        let version = be32(b, 4).ok_or(BAD)?;
        if !(2..=4).contains(&version) {
            return Err("unsupported index version");
        }
        let n = be32(b, 8).ok_or(BAD)? as usize;
        let hashsz = if sha256 { 32 } else { 20 };
        let mut pos = 12;
        let mut paths: Vec<Vec<u8>> = Vec::with_capacity(n.min(1 << 20));
        let mut prev: Vec<u8> = Vec::new();
        for _ in 0..n {
            let start = pos;
            let flags_at = start + 40 + hashsz;
            let flags = u16::from_be_bytes(
                b.get(flags_at..flags_at + 2)
                    .ok_or(BAD)?
                    .try_into()
                    .map_err(|_| BAD)?,
            );
            let mut name_at = flags_at + 2;
            if flags & 0x4000 != 0 {
                if version < 3 {
                    return Err(BAD);
                }
                name_at += 2;
            }
            let name: Vec<u8> = if version == 4 {
                let mut p = name_at;
                let strip = varint(b, &mut p).ok_or(BAD)?;
                if strip > prev.len() {
                    return Err(BAD);
                }
                let end = p + b
                    .get(p..)
                    .ok_or(BAD)?
                    .iter()
                    .position(|&c| c == 0)
                    .ok_or(BAD)?;
                let mut name = prev[..prev.len() - strip].to_vec();
                name.extend_from_slice(&b[p..end]);
                pos = end + 1;
                name
            } else {
                let end = name_at
                    + b.get(name_at..)
                        .ok_or(BAD)?
                        .iter()
                        .position(|&c| c == 0)
                        .ok_or(BAD)?;
                let len = end - name_at;
                let entry = name_at - start + len;
                pos = start + ((entry + 8) & !7);
                b[name_at..end].to_vec()
            };
            if pos > b.len() {
                return Err(BAD);
            }
            prev = name.clone();
            paths.push(name);
        }
        paths.sort();
        paths.dedup();
        let mut folded: Vec<Vec<u8>> = paths.iter().map(|p| p.to_ascii_lowercase()).collect();
        folded.sort();
        folded.dedup();
        Ok(Index { paths, folded })
    }

    /// Read `path` if it exists (no index yet is not an error).
    #[cfg(feature = "std")]
    pub fn load(path: &std::path::Path, sha256: bool) -> std::io::Result<Option<Index>> {
        match std::fs::read(path) {
            Ok(b) => Index::parse(&b, sha256)
                .map(Some)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn len(&self) -> usize {
        self.paths.len()
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// Is `path` tracked: an entry, a directory holding entries, or inside
    /// a sparse directory entry? With `ignore_case`, ASCII case is ignored,
    /// as git does under `core.ignoreCase`.
    pub fn contains(&self, path: &[u8], ignore_case: bool) -> bool {
        if ignore_case {
            let lower = path.to_ascii_lowercase();
            return Self::contains_in(&self.folded, &lower);
        }
        Self::contains_in(&self.paths, path)
    }

    /// Is there an index entry named exactly `path` (a tracked file)?
    pub fn has_entry(&self, path: &[u8], ignore_case: bool) -> bool {
        if ignore_case {
            self.folded
                .binary_search(&path.to_ascii_lowercase())
                .is_ok()
        } else {
            self.paths
                .binary_search_by(|p| p.as_slice().cmp(path))
                .is_ok()
        }
    }

    /// Tracked as a file (`is_dir` false: an exact entry) or as a
    /// directory (`is_dir` true: holding entries).
    pub fn tracked(&self, path: &[u8], is_dir: bool, ignore_case: bool) -> bool {
        if is_dir {
            self.contains(path, ignore_case)
        } else {
            self.has_entry(path, ignore_case)
        }
    }

    fn contains_in(paths: &[Vec<u8>], path: &[u8]) -> bool {
        if path.is_empty() {
            return !paths.is_empty();
        }
        if paths.binary_search_by(|p| p.as_slice().cmp(path)).is_ok() {
            return true;
        }
        // a directory holding entries: some entry starts with "path/"
        let mut dir = path.to_vec();
        dir.push(b'/');
        let i = paths.partition_point(|p| p.as_slice() < dir.as_slice());
        if paths.get(i).is_some_and(|p| p.starts_with(&dir)) {
            return true;
        }
        // sparse directory entries ("dir/") that are a prefix of path
        let mut k = path.len();
        while let Some(j) = path[..k].iter().rposition(|&c| c == b'/') {
            let dir = &path[..=j];
            if paths.binary_search_by(|p| p.as_slice().cmp(dir)).is_ok() {
                return true;
            }
            k = j;
        }
        false
    }

    /// Does `git check-ignore` treat the argument `spec` as tracked? It
    /// parses its arguments as pathspecs, so besides an exact or leading
    /// directory match, an argument with wildcards counts as tracked when
    /// it matches any index entry as a glob (`*` crossing `/`).
    pub fn pathspec_seen(&self, spec: &[u8]) -> bool {
        if self.contains(spec, false) {
            return true;
        }
        let nwl = crate::pattern::simple_length(spec);
        if nwl == spec.len() {
            return false;
        }
        let lo = self.paths.partition_point(|p| p.as_slice() < &spec[..nwl]);
        self.paths[lo..]
            .iter()
            .take_while(|p| p.starts_with(&spec[..nwl]))
            .any(|p| crate::wildmatch::wildmatch(&spec[nwl..], &p[nwl..], 0))
    }
}
