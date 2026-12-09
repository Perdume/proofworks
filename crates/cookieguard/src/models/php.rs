//! PHP 8.3 `$_COOKIE`: `php_default_treat_data` (main/php_variables.c, the
//! PARSE_COOKIE branch) and `php_register_variable_ex`.
//!
//! The header is split on `;` (empty pieces skipped), leading C whitespace
//! is skipped, the value is `%XX`-decoded (`+` stays), and the name goes
//! through PHP's variable-name rules: `' '` and `.` become `_`, `[` starts
//! array syntax (`a[b][]`), and a mangled name that starts with `__Host-` or
//! `__Secure-` when the original did not is dropped (the CVE-2022-31629 fix).
//! At the top level the first cookie of a name wins. At most 1000 pieces
//! (`max_input_vars`) and 64 levels (`max_input_nesting_level`) count.
//!
//! The model includes the HTTP layer of the built-in server it is checked
//! through: leading and trailing SP and HTAB of the field value are removed.

use super::{Pair, hexval};
use alloc::vec::Vec;

const MAX_INPUT_VARS: usize = 1000;
const MAX_NESTING: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    Int(i64),
    Str(Vec<u8>),
}

#[derive(Clone, Debug)]
enum Node {
    Leaf(Vec<u8>),
    Arr(Arr),
}

#[derive(Clone, Debug, Default)]
struct Arr {
    items: Vec<(Key, Node)>,
    /// nNextFreeElement; `None` is ZEND_LONG_MIN (no integer key yet).
    next_free: Option<i64>,
}

impl Arr {
    fn find(&mut self, k: &Key) -> Option<usize> {
        self.items.iter().position(|(x, _)| x == k)
    }
    fn note_int(&mut self, k: &Key) {
        if let Key::Int(h) = *k {
            if self.next_free.is_none_or(|n| h >= n) {
                self.next_free = Some(if h < i64::MAX { h + 1 } else { i64::MAX });
            }
        }
    }
    /// zend_hash_next_index_insert
    fn append(&mut self, n: Node) -> Option<usize> {
        let h = self.next_free.unwrap_or(0);
        if self.find(&Key::Int(h)).is_some() {
            return None;
        }
        let k = Key::Int(h);
        self.note_int(&k);
        self.items.push((k, n));
        Some(self.items.len() - 1)
    }
    /// zend_symtable_update and friends: replace in place or add at the end.
    fn update(&mut self, k: Key, n: Node) -> usize {
        self.note_int(&k);
        match self.find(&k) {
            Some(i) => {
                self.items[i].1 = n;
                i
            }
            None => {
                self.items.push((k, n));
                self.items.len() - 1
            }
        }
    }
}

/// C isspace in the "C" locale.
fn c_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// ZEND_HANDLE_NUMERIC_STR: `0` or `-?[1-9][0-9]*` that fits in a zend_long.
fn numeric(s: &[u8]) -> Option<i64> {
    let (neg, d) = match s.first()? {
        b'-' => (true, &s[1..]),
        _ => (false, s),
    };
    if d.is_empty() || !d.iter().all(u8::is_ascii_digit) || (d[0] == b'0' && (d.len() > 1 || neg)) || d.len() > 19 {
        return None;
    }
    let mut v: i128 = 0;
    for &c in d {
        v = v * 10 + i128::from(c - b'0');
    }
    let v = if neg { -v } else { v };
    i64::try_from(v).ok()
}

fn key(s: &[u8]) -> Key {
    numeric(s).map_or_else(|| Key::Str(s.to_vec()), Key::Int)
}

/// php_is_forbidden_variable_name
fn forbidden(mangled: &[u8], original: &[u8]) -> bool {
    (mangled.starts_with(b"__Host-") && !original.starts_with(b"__Host-"))
        || (mangled.starts_with(b"__Secure-") && !original.starts_with(b"__Secure-"))
}

/// php_raw_url_decode
fn raw_url_decode(v: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        if v[i] == b'%' && i + 2 < v.len() {
            if let (Some(h), Some(l)) = (hexval(v[i + 1]), hexval(v[i + 2])) {
                out.push(h << 4 | l);
                i += 3;
                continue;
            }
        }
        out.push(v[i]);
        i += 1;
    }
    out
}

/// strlen from `at` (the buffer may hold NULs that end C strings).
fn cstr(buf: &[u8], at: usize) -> &[u8] {
    let rest = &buf[at.min(buf.len())..];
    &rest[..rest.iter().position(|&b| b == 0).unwrap_or(rest.len())]
}

/// Walk `path` (indexes of items) down from `top`.
fn at<'a>(top: &'a mut Arr, path: &[usize]) -> &'a mut Arr {
    let mut a = top;
    for &i in path {
        a = match &mut a.items[i].1 {
            Node::Arr(x) => x,
            Node::Leaf(_) => unreachable!("path goes through arrays"),
        };
    }
    a
}

/// php_register_variable_ex(var_name, val, $_COOKIE)
fn register(top: &mut Arr, var_name: &[u8], val: Vec<u8>) {
    let start = var_name.iter().take_while(|&&b| b == b' ').count();
    let var_name = &var_name[start..];
    let mut buf = var_name.to_vec();
    let mut is_array = false;
    let mut ip = 0;
    let mut p = 0;
    while p < buf.len() && buf[p] != 0 {
        match buf[p] {
            b' ' | b'.' => buf[p] = b'_',
            b'[' => {
                is_array = true;
                ip = p;
                buf[p] = 0;
                break;
            }
            _ => {}
        }
        p += 1;
    }
    let var_len = p;
    if var_len == 0 {
        return;
    }
    // `index` is the start of the current key in buf, or None after `[]`.
    let mut index: Option<usize> = Some(0);
    let mut index_len = var_len;
    let mut path: Vec<usize> = Vec::new();
    if is_array {
        let mut nest = 0;
        loop {
            nest += 1;
            if nest > MAX_NESTING {
                let k = key(&buf[..var_len]);
                if let Some(i) = top.find(&k) {
                    top.items.remove(i);
                }
                return;
            }
            ip += 1;
            let mut index_s = Some(ip);
            if buf.get(ip).is_some_and(|&b| c_space(b)) {
                ip += 1;
            }
            let new_idx_len;
            if buf.get(ip) == Some(&b']') {
                index_s = None;
                new_idx_len = 0;
            } else {
                match buf[ip.min(buf.len())..].iter().position(|&b| b == b']' || b == 0) {
                    Some(off) if buf[ip + off] == b']' => {
                        ip += off;
                        buf[ip] = 0;
                        new_idx_len = ip - index_s.unwrap();
                    }
                    _ => {
                        // Not an index: un-terminate the name and mangle the rest.
                        let s = index_s.unwrap();
                        buf[s - 1] = b'_';
                        let mut q = s;
                        while q < buf.len() && buf[q] != 0 {
                            if matches!(buf[q], b' ' | b'.' | b'[') {
                                buf[q] = b'_';
                            }
                            q += 1;
                        }
                        index_len = index.map_or(0, |i| cstr(&buf, i).len());
                        break;
                    }
                }
            }
            let table = at(top, &path);
            let child = match index {
                None => match table.append(Node::Arr(Arr::default())) {
                    Some(i) => i,
                    None => return,
                },
                Some(i) => {
                    let k = &buf[i..i + index_len];
                    if forbidden(k, var_name) {
                        return;
                    }
                    let k = key(k);
                    match table.find(&k) {
                        Some(j) if matches!(table.items[j].1, Node::Arr(_)) => j,
                        Some(j) => {
                            table.items[j].1 = Node::Arr(Arr::default());
                            j
                        }
                        None => table.update(k, Node::Arr(Arr::default())),
                    }
                }
            };
            path.push(child);
            index = index_s;
            index_len = new_idx_len;
            ip += 1;
            if buf.get(ip) == Some(&b'[') {
                buf[ip] = 0;
            } else {
                break;
            }
        }
    }
    // plain_var
    let table = at(top, &path);
    match index {
        None => {
            let _ = table.append(Node::Leaf(val));
        }
        Some(i) => {
            let k = &buf[i..i + index_len];
            if forbidden(k, var_name) {
                return;
            }
            let k = key(k);
            if path.is_empty() && table.find(&k).is_some() {
                return;
            }
            table.update(k, Node::Leaf(val));
        }
    }
}

fn flatten(prefix: Vec<u8>, n: &Node, out: &mut Vec<Pair>) {
    match n {
        Node::Leaf(v) => out.push((prefix, Some(v.clone()))),
        Node::Arr(a) => {
            for (k, v) in &a.items {
                let mut p = prefix.clone();
                p.push(b'[');
                push_key(&mut p, k);
                p.push(b']');
                flatten(p, v, out);
            }
        }
    }
}

fn push_key(p: &mut Vec<u8>, k: &Key) {
    match k {
        Key::Str(s) => p.extend_from_slice(s),
        Key::Int(n) => {
            let mut buf = [0u8; 21];
            let mut i = buf.len();
            let mut m = n.unsigned_abs();
            loop {
                i -= 1;
                buf[i] = b'0' + (m % 10) as u8;
                m /= 10;
                if m == 0 {
                    break;
                }
            }
            if *n < 0 {
                i -= 1;
                buf[i] = b'-';
            }
            p.extend_from_slice(&buf[i..]);
        }
    }
}

pub(super) fn parse(header: &[u8]) -> Vec<Pair> {
    // A C string ends at NUL.
    let h = &header[..header.iter().position(|&b| b == 0).unwrap_or(header.len())];
    let mut top = Arr::default();
    let mut count = 0;
    for var in h.split(|&b| b == b';').filter(|t| !t.is_empty()) {
        let val = var.iter().position(|&b| b == b'=');
        let s = var.iter().take_while(|&&b| c_space(b)).count();
        if Some(s) == val || s == var.len() {
            continue;
        }
        count += 1;
        if count > MAX_INPUT_VARS {
            break;
        }
        let (name, value) = match val {
            Some(k) => (&var[s..k], raw_url_decode(&var[k + 1..])),
            None => (&var[s..], Vec::new()),
        };
        register(&mut top, name, value);
    }
    let mut out = Vec::new();
    for (k, v) in &top.items {
        let mut p = Vec::new();
        push_key(&mut p, k);
        flatten(p, v, &mut out);
    }
    out
}
