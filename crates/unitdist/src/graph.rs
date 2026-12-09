//! Unit-distance graphs with exact cyclotomic coordinates.
//!
//! File format (the one used by Heule and Przybocki for G449, generalised to any `n`):
//!
//! ```text
//! <label> <n> <d> <D> <V>
//! c_0 c_1 ... c_{d-1} [color]      (V lines)
//! ```
//!
//! Each row is the point `(c_0 + c_1 xi + ... + c_{d-1} xi^{d-1}) / D` with
//! `xi = exp(2 pi i / n)` and `d = phi(n)`. The optional last integer is a color. Lines
//! starting with `#` and blank lines are ignored. Vertices are numbered from 0 in file
//! order.

use crate::cyclo::{Field, Overflow};
use std::collections::HashMap;
use std::fmt;

/// A parse or consistency error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<Overflow> for Error {
    fn from(o: Overflow) -> Error {
        Error(o.to_string())
    }
}

fn err<T>(msg: impl Into<String>) -> Result<T, Error> {
    Err(Error(msg.into()))
}

/// A finite point set in `Q(xi)` with an optional coloring.
#[derive(Clone, Debug)]
pub struct PointSet {
    /// Free-form label from the header.
    pub label: String,
    /// The cyclotomic ring of the coordinates.
    pub field: Field,
    /// Common denominator.
    pub den: i128,
    /// Numerators, one vector of length `field.d` per vertex.
    pub points: Vec<Vec<i128>>,
    /// Colors, when every row carries one.
    pub colors: Option<Vec<u32>>,
}

impl PointSet {
    /// Parse the text format described in the module documentation.
    pub fn parse(text: &str) -> Result<PointSet, Error> {
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(i, l)| (i + 1, l.trim()))
            .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'));
        let (_, header) = lines.next().ok_or_else(|| Error("empty file".into()))?;
        let h: Vec<&str> = header.split_whitespace().collect();
        if h.len() != 5 {
            return err(format!("header must be `<label> <n> <d> <D> <V>`, got `{header}`"));
        }
        let num = |s: &str, what: &str| -> Result<i128, Error> {
            s.parse::<i128>().map_err(|_| Error(format!("header: bad {what} `{s}`")))
        };
        let n = num(h[1], "n")?;
        let d = num(h[2], "d")?;
        let den = num(h[3], "D")?;
        let v = num(h[4], "V")?;
        if !(1..=10_000).contains(&n) {
            return err("header: n out of range 1..=10000");
        }
        if den <= 0 {
            return err("header: D must be positive");
        }
        let field = Field::new(n as usize);
        if d as usize != field.d {
            return err(format!("header: d = {d} but phi({n}) = {}", field.d));
        }
        let d = field.d;
        let mut points = Vec::new();
        let mut colors = Vec::new();
        let mut with_color = None;
        for (lineno, l) in lines {
            let mut vals = Vec::with_capacity(d + 1);
            for t in l.split_whitespace() {
                vals.push(t.parse::<i128>().map_err(|_| Error(format!("line {lineno}: bad integer `{t}`")))?);
            }
            let has_color = match vals.len() {
                x if x == d => false,
                x if x == d + 1 => true,
                x => return err(format!("line {lineno}: expected {d} or {} integers, got {x}", d + 1)),
            };
            if *with_color.get_or_insert(has_color) != has_color {
                return err(format!("line {lineno}: either every row has a color or none does"));
            }
            if has_color {
                let c = vals.pop().unwrap();
                if !(0..=1_000_000).contains(&c) {
                    return err(format!("line {lineno}: color out of range"));
                }
                colors.push(c as u32);
            }
            points.push(vals);
        }
        if points.len() as i128 != v {
            return err(format!("header says {v} vertices, file has {}", points.len()));
        }
        let colors = if with_color == Some(true) { Some(colors) } else { None };
        let ps = PointSet { label: h[0].to_string(), field, den, points, colors };
        if let Some((i, j)) = ps.duplicate() {
            return err(format!("vertices {i} and {j} are the same point"));
        }
        Ok(ps)
    }

    /// Serialize in the same format.
    pub fn to_text(&self) -> String {
        let mut s = format!("{} {} {} {} {}\n", self.label, self.field.n, self.field.d, self.den, self.points.len());
        for (i, p) in self.points.iter().enumerate() {
            let mut row: Vec<String> = p.iter().map(|x| x.to_string()).collect();
            if let Some(c) = &self.colors {
                row.push(c[i].to_string());
            }
            s.push_str(&row.join(" "));
            s.push('\n');
        }
        s
    }

    /// Number of vertices.
    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// True when there are no vertices.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// First pair of equal points, if any. Points are compared exactly: the power basis
    /// of `Z[xi]` is a basis, so equal points have equal reduced numerators.
    pub fn duplicate(&self) -> Option<(usize, usize)> {
        let mut seen: HashMap<&[i128], usize> = HashMap::new();
        for (i, p) in self.points.iter().enumerate() {
            if let Some(&j) = seen.get(p.as_slice()) {
                return Some((j, i));
            }
            seen.insert(p, i);
        }
        None
    }

    /// Exact test: is `|p_i - p_j| = 1`?
    pub fn is_unit(&self, i: usize, j: usize) -> Result<bool, Overflow> {
        let e = self.field.sub(&self.points[i], &self.points[j])?;
        let n2 = self.field.norm2(&e)?;
        let d2 = self.den.checked_mul(self.den).ok_or(Overflow)?;
        Ok(self.field.is_integer(&n2, d2))
    }

    /// All unit-distance pairs `(i, j)`, `i < j`, sorted.
    ///
    /// A grid of unit cells over the float coordinates proposes the pairs whose float
    /// distance is within `1e-6` of 1, and each one is then decided exactly. With
    /// `exact_all_pairs` every pair is decided exactly instead (quadratic; it shows that
    /// the float pre-filter missed nothing).
    pub fn unit_edges(&self, exact_all_pairs: bool) -> Result<Vec<(usize, usize)>, Overflow> {
        let n = self.len();
        let mut edges = Vec::new();
        if exact_all_pairs {
            for i in 0..n {
                for j in i + 1..n {
                    if self.is_unit(i, j)? {
                        edges.push((i, j));
                    }
                }
            }
            return Ok(edges);
        }
        let xy: Vec<(f64, f64)> = self.points.iter().map(|p| self.field.to_f64(p, self.den)).collect();
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, &(x, y)) in xy.iter().enumerate() {
            grid.entry((x.floor() as i64, y.floor() as i64)).or_default().push(i);
        }
        for (i, &(x, y)) in xy.iter().enumerate() {
            let (gx, gy) = (x.floor() as i64, y.floor() as i64);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(cell) = grid.get(&(gx + dx, gy + dy)) {
                        for &j in cell {
                            if j <= i {
                                continue;
                            }
                            let (ex, ey) = (xy[j].0 - x, xy[j].1 - y);
                            if ((ex * ex + ey * ey) - 1.0).abs() < 1e-6 && self.is_unit(i, j)? {
                                edges.push((i, j));
                            }
                        }
                    }
                }
            }
        }
        edges.sort_unstable();
        Ok(edges)
    }

    /// The image of every vertex under rotation by `xi^k` about the origin, or `None`
    /// when some image is not a vertex. When it is `Some`, the map is a bijection of the
    /// vertex set that preserves distances, hence an automorphism of the unit-distance
    /// graph.
    pub fn rotation_map(&self, k: i64) -> Result<Option<Vec<usize>>, Overflow> {
        let index: HashMap<&[i128], usize> = self.points.iter().enumerate().map(|(i, p)| (p.as_slice(), i)).collect();
        let mut map = Vec::with_capacity(self.len());
        for p in &self.points {
            let q = self.field.rotate(p, k)?;
            match index.get(q.as_slice()) {
                Some(&j) => map.push(j),
                None => return Ok(None),
            }
        }
        // injective because rotation is injective and points are distinct
        Ok(Some(map))
    }

    /// Index of the origin, if it is a vertex.
    pub fn origin(&self) -> Option<usize> {
        self.points.iter().position(|p| p.iter().all(|&c| c == 0))
    }
}

/// Simple undirected graph summary helpers.
pub struct Graph {
    /// Number of vertices.
    pub n: usize,
    /// Sorted edge list, `i < j`.
    pub edges: Vec<(usize, usize)>,
    /// Adjacency lists.
    pub adj: Vec<Vec<usize>>,
}

impl Graph {
    /// Build from an edge list.
    pub fn new(n: usize, edges: Vec<(usize, usize)>) -> Graph {
        let mut adj = vec![Vec::new(); n];
        for &(i, j) in &edges {
            adj[i].push(j);
            adj[j].push(i);
        }
        for a in &mut adj {
            a.sort_unstable();
        }
        Graph { n, edges, adj }
    }

    /// Number of triangles.
    pub fn triangles(&self) -> usize {
        let mut t = 0;
        for &(i, j) in &self.edges {
            // count k > j adjacent to both
            let (a, b) = (&self.adj[i], &self.adj[j]);
            let (mut x, mut y) = (0, 0);
            while x < a.len() && y < b.len() {
                if a[x] == b[y] {
                    if a[x] > j {
                        t += 1;
                    }
                    x += 1;
                    y += 1;
                } else if a[x] < b[y] {
                    x += 1;
                } else {
                    y += 1;
                }
            }
        }
        t
    }

    /// Maximum degree.
    pub fn max_degree(&self) -> usize {
        self.adj.iter().map(|a| a.len()).max().unwrap_or(0)
    }

    /// First edge whose ends share a color, or `None` if the coloring is proper.
    pub fn improper_edge(&self, colors: &[u32]) -> Option<(usize, usize)> {
        self.edges.iter().copied().find(|&(i, j)| colors[i] == colors[j])
    }

    /// Is `map` an automorphism (bijective and edge-preserving)?
    pub fn is_automorphism(&self, map: &[usize]) -> bool {
        if map.len() != self.n {
            return false;
        }
        let mut seen = vec![false; self.n];
        for &m in map {
            if m >= self.n || seen[m] {
                return false;
            }
            seen[m] = true;
        }
        self.edges.iter().all(|&(i, j)| self.adj[map[i]].binary_search(&map[j]).is_ok())
    }
}
