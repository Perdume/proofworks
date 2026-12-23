//! What in an answer is data, what the answer says about itself (counts,
//! pages, result codes), and which keys are likely to hold the records:
//! §5.3 and §5.5 of research/treeflat/README.md.
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::node::{Node, Path, Seg};
use crate::records::trim_ws;
use crate::xml::is_ws;

/// Keys that hold records, spelled as [`plain`] spells them.
const RECORDS: &[&str] =
    &["item", "items", "row", "rows", "record", "records", "list", "data", "result", "results", "entry", "entries"];

/// Keys around the records.
const WRAPPERS: &[&str] = &["response", "body", "msgbody", "content", "contents", "payload", "output"];

/// Counts, pages and stamps of an answer.
const COUNTS: &[&str] = &[
    "totalcount",
    "listtotalcount",
    "totcount",
    "totalcnt",
    "totcnt",
    "total",
    "count",
    "currentcount",
    "matchcount",
    "itemcount",
    "pageablecount",
    "page",
    "pageno",
    "pagenum",
    "pageindex",
    "currentpage",
    "pagecount",
    "totalpage",
    "totalpages",
    "startpage",
    "perpage",
    "pagesize",
    "numofrows",
    "countperpage",
    "display",
    "start",
    "isend",
    "datatype",
    "apiversion",
    "querytime",
    "lastbuilddate",
];

/// Result codes and their messages.
const RESULTS: &[&str] =
    &["resultcode", "resultmsg", "resultmessage", "headercd", "headermsg", "errorcode", "errormessage", "err", "errmsg"];

/// A name as the lists here spell it: without a namespace prefix, `@` and
/// `_`, ASCII letters in lower case.
pub(crate) fn plain(k: &str) -> String {
    let k = k.rsplit(':').next().unwrap_or(k);
    k.chars().filter(|c| !matches!(c, '@' | '_')).map(|c| c.to_ascii_lowercase()).collect()
}

/// Is `k` a name records are kept under?
pub(crate) fn record_name(k: &str) -> bool {
    let k = plain(k);
    RECORDS.contains(&k.as_str()) || k.ends_with("list")
}

/// Is `k` a name found around records: theirs, or a wrapper's?
pub(crate) fn around_records(k: &str) -> bool {
    record_name(k) || WRAPPERS.contains(&plain(k).as_str())
}

/// Does a code or status say that all is well?
pub(crate) fn well(code: &str) -> bool {
    let c = trim_ws(code);
    c.bytes().all(|b| b == b'0')
        || matches!(c, "INFO-000" | "200")
        || ["ok", "success", "true"].iter().any(|w| c.eq_ignore_ascii_case(w))
}

/// The text of a value: a scalar that is not null and not only white space.
pub(crate) fn value(n: &Node) -> Option<&str> {
    n.scalar_text().filter(|t| !is_ws(t))
}

/// The `code`, else the `status`, of the object `n`, with the `message` or
/// `msg` beside it: how an API with no header says what went wrong.
pub(crate) fn code_and_message(n: &Node) -> Option<(&str, &str)> {
    let e = n.entries();
    let get = |name: &str| e.iter().find_map(|(k, v)| value(v).filter(|_| plain(k) == name));
    Some((get("code").or_else(|| get("status"))?, get("message").or_else(|| get("msg"))?))
}

/// An object's entries, and what tells those about the answer from data.
struct Entries<'a> {
    list: Vec<(&'a str, &'a Node)>,
    /// A `message` or `msg` value is among them.
    message: bool,
    /// `code` and `status` values among them, and those that say all is well.
    codes: usize,
    well: usize,
}

impl<'a> Entries<'a> {
    fn of(n: &'a Node) -> Entries<'a> {
        let mut e = Entries { list: n.entries(), message: false, codes: 0, well: 0 };
        for (k, v) in &e.list {
            let Some(t) = value(v) else { continue };
            match plain(k).as_str() {
                "message" | "msg" => e.message = true,
                "code" | "status" => {
                    e.codes += 1;
                    e.well += usize::from(well(t));
                }
                _ => {}
            }
        }
        e
    }

    /// Is entry `i` a value that is data? With `strict`, a code with a
    /// message is about the answer only when it says all is well.
    fn data(&self, i: usize, strict: bool) -> bool {
        let (k, v) = self.list[i];
        let Some(t) = value(v) else { return false };
        let k = plain(k);
        let about = match k.as_str() {
            "message" | "msg" => self.codes > 0 && (!strict || self.well == self.codes),
            "code" | "status" => well(t) || (self.message && !strict),
            "success" => well(t),
            k => COUNTS.contains(&k) || RESULTS.contains(&k),
        };
        !about
    }

    /// Does entry `i` hold data, at any depth?
    fn holds(&self, i: usize) -> bool {
        self.data(i, false) || holds_data(self.list[i].1)
    }
}

/// Finds the first data below `n`: `way` becomes the place among the entries
/// of each object on the way to it. In an array every value is data.
fn first_data(n: &Node, way: &mut Vec<usize>) -> bool {
    match n {
        Node::Obj(_) => {
            let e = Entries::of(n);
            for (i, (_, v)) in e.list.iter().enumerate() {
                way.push(i);
                if e.data(i, false) || first_data(v, way) {
                    return true;
                }
                way.pop();
            }
            false
        }
        Node::Arr(items) => items.iter().any(|v| value(v).is_some() || first_data(v, way)),
        _ => false,
    }
}

/// Does `n` hold data, at any depth?
pub(crate) fn holds_data(n: &Node) -> bool {
    first_data(n, &mut Vec::new())
}

/// Is any value of the object `n` itself data?
pub(crate) fn data_values(n: &Node) -> bool {
    let e = Entries::of(n);
    (0..e.list.len()).any(|i| e.data(i, false))
}

/// Does the object `n` hold data under another key than `key`?
pub(crate) fn data_beside(n: &Node, key: &str) -> bool {
    let e = Entries::of(n);
    (0..e.list.len()).any(|i| e.list[i].0 != key && e.holds(i))
}

/// The record in `n` (at `path`) when it has no list: the first record-like
/// object, or `n` itself, and from there down as long as a single key holds
/// data. An array met on the way is a list after all. `None` when `n` holds
/// no data.
pub(crate) fn one_record(n: &Node, mut path: Path) -> Option<(Path, &Node)> {
    let mut at = n;
    // An XML document is {root element: ...}: look inside the root element.
    if let [(k, v @ Node::Obj(_))] = n.entries()[..] {
        at = v;
        path = path.key(k);
    }
    let e = Entries::of(at);
    let inside = (0..e.list.len()).find(|&i| {
        let (k, v) = e.list[i];
        matches!(v, Node::Obj(_)) && record_name(k) && e.holds(i)
    });
    if let Some(i) = inside {
        at = e.list[i].1;
        path = path.key(e.list[i].0);
    }
    let mut way = Vec::new();
    if !first_data(at, &mut way) {
        return None;
    }
    for i in way {
        let e = Entries::of(at);
        let (k, v) = e.list[i];
        if v.is_scalar() || (i + 1..e.list.len()).any(|j| e.holds(j)) {
            break;
        }
        path = path.key(k);
        at = v;
        if matches!(v, Node::Arr(_)) {
            break;
        }
    }
    Some((path, at))
}

/// Data the records leave out.
#[derive(Default)]
pub(crate) struct Outside {
    /// The paths of the first few; an array that holds data once, with its length.
    pub names: Vec<String>,
    pub count: usize,
}

impl Outside {
    pub const SHOWN: usize = 5;

    /// What of `root` is outside `records` (everything when there are none).
    /// A code that says something else than "all is well" is part of it.
    pub fn of(root: &Node, records: Option<&Path>) -> Outside {
        let mut out = Outside::default();
        if holds_data(root) {
            out.walk(root, &mut Path::root(), records);
        }
        out
    }

    fn add(&mut self, name: impl FnOnce() -> String) {
        self.count += 1;
        if self.names.len() < Outside::SHOWN {
            self.names.push(name());
        }
    }

    fn walk(&mut self, n: &Node, at: &mut Path, records: Option<&Path>) {
        if records == Some(&*at) {
            return;
        }
        match n {
            Node::Obj(_) => {
                let e = Entries::of(n);
                for (i, (k, v)) in e.list.iter().enumerate() {
                    at.0.push(Seg::Key(k.to_string()));
                    if !v.is_scalar() || e.data(i, true) {
                        self.walk(v, at, records);
                    }
                    at.0.pop();
                }
            }
            Node::Arr(items) if records.is_some_and(|r| r.0.starts_with(&at.0)) => {
                for (i, v) in items.iter().enumerate() {
                    at.0.push(Seg::Index(i));
                    self.walk(v, at, records);
                    at.0.pop();
                }
            }
            Node::Arr(items) => {
                if holds_data(n) {
                    self.add(|| alloc::format!("{at}({}개)", items.len()));
                }
            }
            _ => {
                if value(n).is_some() {
                    self.add(|| at.to_string());
                }
            }
        }
    }
}
