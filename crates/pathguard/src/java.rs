//! Java 21 `java.nio.file.Path` on the default Unix file system
//! (`sun.nio.fs.UnixPath`).
//!
//! `Path.of(s)` collapses repeated `/` and drops a trailing `/`; `resolve`
//! returns its argument when that is absolute; `normalize` folds `.` and
//! `..`; `startsWith(Path)` compares whole name elements, so `/srv/app2`
//! does not start with `/srv/app` but un-normalized `/srv/app/../x` does.

use alloc::vec::Vec;

/// `InvalidPathException`: the string contains NUL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidPath;

/// A `UnixPath`: normalized bytes plus the offsets of its name elements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnixPath {
    path: Vec<u8>,
    offsets: Vec<usize>,
}

impl UnixPath {
    /// `Path.of(s)`.
    pub fn of(s: &str) -> Result<UnixPath, InvalidPath> {
        if s.contains('\0') {
            return Err(InvalidPath);
        }
        let b = s.as_bytes();
        let mut n = b.len();
        while n > 0 && b[n - 1] == b'/' {
            n -= 1;
        }
        let path = if n == 0 && !b.is_empty() {
            alloc::vec![b'/']
        } else {
            let mut out = Vec::with_capacity(n);
            for &c in &b[..n] {
                if c == b'/' && out.last() == Some(&b'/') {
                    continue;
                }
                out.push(c);
            }
            out
        };
        Ok(UnixPath::from_normalized(path))
    }

    fn from_normalized(path: Vec<u8>) -> UnixPath {
        let mut offsets = Vec::new();
        if path.is_empty() {
            offsets.push(0); // the empty path has one (empty) name
        } else {
            let mut i = 0;
            while i < path.len() {
                if path[i] == b'/' {
                    i += 1;
                    continue;
                }
                offsets.push(i);
                while i < path.len() && path[i] != b'/' {
                    i += 1;
                }
            }
        }
        UnixPath { path, offsets }
    }

    /// `isAbsolute()`.
    pub fn is_absolute(&self) -> bool {
        self.path.first() == Some(&b'/')
    }

    fn name_count(&self) -> usize {
        self.offsets.len()
    }

    /// `resolve(other)`.
    pub fn resolve(&self, other: &str) -> Result<UnixPath, InvalidPath> {
        let other = UnixPath::of(other)?;
        if other.is_absolute() {
            return Ok(other);
        }
        if other.path.is_empty() {
            return Ok(self.clone());
        }
        if self.path.is_empty() {
            return Ok(other);
        }
        let mut r = self.path.clone();
        if !(self.path.len() == 1 && self.path[0] == b'/') {
            r.push(b'/');
        }
        r.extend_from_slice(&other.path);
        Ok(UnixPath::from_normalized(r))
    }

    /// `normalize()`: the multi-pass `name/..` elimination of `UnixPath`.
    pub fn normalize(&self) -> UnixPath {
        let count = self.name_count();
        if count == 0 || self.path.is_empty() {
            return self.clone();
        }
        let abs = self.is_absolute();
        let mut ignore = alloc::vec![false; count];
        let mut size = alloc::vec![0usize; count];
        let mut remaining = count;
        let mut has_dotdot = false;
        for i in 0..count {
            let begin = self.offsets[i];
            let len = if i == count - 1 { self.path.len() - begin } else { self.offsets[i + 1] - begin - 1 };
            size[i] = len;
            if self.path[begin] == b'.' {
                if len == 1 {
                    ignore[i] = true;
                    remaining -= 1;
                } else if self.path[begin + 1] == b'.' {
                    has_dotdot = true;
                }
            }
        }
        if has_dotdot {
            loop {
                let prev_remaining = remaining;
                let mut prev_name: isize = -1;
                for i in 0..count {
                    if ignore[i] {
                        continue;
                    }
                    let begin = self.offsets[i];
                    if size[i] != 2 || self.path[begin] != b'.' || self.path[begin + 1] != b'.' {
                        prev_name = i as isize;
                        continue;
                    }
                    if prev_name >= 0 {
                        ignore[prev_name as usize] = true;
                        ignore[i] = true;
                        remaining -= 2;
                        prev_name = -1;
                    } else if abs && !(0..i).any(|j| !ignore[j]) {
                        ignore[i] = true;
                        remaining -= 1;
                    }
                }
                if prev_remaining <= remaining {
                    break;
                }
            }
        }
        if remaining == count {
            return self.clone();
        }
        if remaining == 0 {
            return UnixPath::from_normalized(if abs { alloc::vec![b'/'] } else { Vec::new() });
        }
        let mut out = Vec::new();
        if abs {
            out.push(b'/');
        }
        let mut left = remaining;
        for i in 0..count {
            if !ignore[i] {
                out.extend_from_slice(&self.path[self.offsets[i]..self.offsets[i] + size[i]]);
                left -= 1;
                if left > 0 {
                    out.push(b'/');
                }
            }
        }
        UnixPath::from_normalized(out)
    }

    /// `startsWith(Path other)`: element-wise prefix.
    pub fn starts_with(&self, that: &UnixPath) -> bool {
        if that.path.len() > self.path.len() {
            return false;
        }
        let this_count = self.name_count();
        let that_count = that.name_count();
        if that_count == 0 && self.is_absolute() {
            return !that.path.is_empty();
        }
        if that_count > this_count {
            return false;
        }
        if that_count == this_count && self.path.len() != that.path.len() {
            return false;
        }
        if self.offsets[..that_count] != that.offsets[..that_count] {
            return false;
        }
        if self.path[..that.path.len()] != that.path[..] {
            return false;
        }
        !(that.path.len() < self.path.len() && self.path[that.path.len()] != b'/')
    }
}

impl core::fmt::Display for UnixPath {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(core::str::from_utf8(&self.path).expect("built from UTF-8"))
    }
}
