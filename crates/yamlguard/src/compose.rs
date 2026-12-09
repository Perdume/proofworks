//! Node trees: events composed into documents, aliases kept as references.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::error::{Error, ErrorKind, Mark, Result};
use crate::event::{EventKind, ScalarStyle};
use crate::{Limits, Parser};

/// Index of a node in [`Document::nodes`].
pub type NodeId = usize;

#[derive(Clone, Debug, PartialEq)]
pub enum NodeKind {
    Scalar {
        value: String,
        style: ScalarStyle,
    },
    Sequence {
        items: Vec<NodeId>,
        flow: bool,
    },
    /// Entries in document order. Duplicate keys are kept: the YAML spec
    /// calls them an error, but readers differ on what they do with them, so
    /// the tree shows what was written.
    Mapping {
        entries: Vec<(NodeId, NodeId)>,
        flow: bool,
    },
    /// A reference to an earlier node with this anchor. It points to an
    /// ancestor when the structure is recursive (`&a [*a]`).
    Alias {
        target: NodeId,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: NodeKind,
    /// Resolved tag as written (`None` when the node has no tag property).
    pub tag: Option<String>,
    pub anchor: Option<String>,
    pub start: Mark,
    pub end: Mark,
}

/// One document of a stream.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    /// Every node, in the order it starts in the text (pre-order), aliases
    /// included as their own nodes. `nodes[root]` is the root.
    pub nodes: Vec<Node>,
    pub root: NodeId,
    pub explicit_start: bool,
    pub explicit_end: bool,
    pub version: Option<(u32, u32)>,
    pub tag_directives: Vec<(String, String)>,
    /// Node count of the alias-expanded tree, saturating; `None` when an
    /// alias refers to one of its own ancestors (a recursive structure).
    expanded: Option<u64>,
}

impl Document {
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }

    /// Follow an alias to the node it names (other nodes are returned as is).
    pub fn resolve(&self, id: NodeId) -> NodeId {
        match self.nodes[id].kind {
            NodeKind::Alias { target } => target,
            _ => id,
        }
    }

    /// How many nodes the tree has once every alias is replaced by a copy of
    /// its target (computed without expanding; `u64::MAX` when it
    /// overflows). `None` for a recursive structure.
    pub fn expanded_size(&self) -> Option<u64> {
        self.expanded
    }

    /// Error if expanding aliases would build more than `limits.max_alias_expansion`
    /// nodes, or never finish (recursive alias). Consumers that copy aliased
    /// subtrees (JSON, most YAML libraries' native objects) should call this
    /// first; it is what [`crate::to_json`] does.
    pub fn check_expansion(&self, limits: &Limits) -> Result<u64> {
        match self.expanded {
            None => Err(Error::new(
                ErrorKind::Limit,
                self.nodes[self.root].start,
                "the document contains a recursive alias (an alias inside the node it refers to)",
            )),
            Some(n) if n > limits.max_alias_expansion => Err(Error::new(
                ErrorKind::Limit,
                self.nodes[self.root].start,
                format!(
                    "aliases expand this document to {} nodes, more than the limit of {} (an alias bomb)",
                    if n == u64::MAX { String::from("more than 2^64") } else { format!("{n}") },
                    limits.max_alias_expansion
                ),
            )),
            Some(n) => Ok(n),
        }
    }

    /// Look up a key in a mapping node by its scalar text (aliases followed).
    /// Returns the value of the first matching entry.
    pub fn get(&self, mapping: NodeId, key: &str) -> Option<NodeId> {
        if let NodeKind::Mapping { entries, .. } = &self.nodes[self.resolve(mapping)].kind {
            for &(k, v) in entries {
                if let NodeKind::Scalar { value, .. } = &self.nodes[self.resolve(k)].kind {
                    if value == key {
                        return Some(v);
                    }
                }
            }
        }
        None
    }

    /// Text of a scalar node (aliases followed).
    pub fn scalar(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[self.resolve(id)].kind {
            NodeKind::Scalar { value, .. } => Some(value),
            _ => None,
        }
    }
}

const RECURSIVE: u64 = u64::MAX - 1; // internal marker, never a real count

/// Parse and compose every document of a stream.
pub fn load(text: &str) -> Result<Vec<Document>> {
    load_with_limits(text, &Limits::default())
}

pub fn load_with_limits(text: &str, limits: &Limits) -> Result<Vec<Document>> {
    let mut parser = Parser::with_limits(text, limits)?;
    let mut docs = Vec::new();
    let mut cur: Option<Builder> = None;
    while let Some(ev) = parser.next_event() {
        let ev = ev?;
        match ev.kind {
            EventKind::StreamStart | EventKind::StreamEnd => {}
            EventKind::DocumentStart { explicit, version, tags } => {
                cur = Some(Builder::new(explicit, version, tags));
            }
            EventKind::DocumentEnd { explicit } => {
                let b = cur.take().expect("document end without start");
                docs.push(b.finish(explicit));
            }
            kind => cur.as_mut().expect("node outside a document").event(kind, ev.start, ev.end)?,
        }
    }
    Ok(docs)
}

struct Builder {
    nodes: Vec<Node>,
    /// expanded size per node; RECURSIVE while a collection is open
    sizes: Vec<u64>,
    anchors: BTreeMap<String, NodeId>,
    /// open collections and, for mappings, a pending key
    stack: Vec<(NodeId, Option<NodeId>)>,
    root: Option<NodeId>,
    recursive: bool,
    explicit_start: bool,
    version: Option<(u32, u32)>,
    tags: Vec<(String, String)>,
}

impl Builder {
    fn new(explicit_start: bool, version: Option<(u32, u32)>, tags: Vec<(String, String)>) -> Builder {
        Builder {
            nodes: Vec::new(),
            sizes: Vec::new(),
            anchors: BTreeMap::new(),
            stack: Vec::new(),
            root: None,
            recursive: false,
            explicit_start,
            version,
            tags,
        }
    }

    fn add(&mut self, node: Node, size: u64) -> NodeId {
        let id = self.nodes.len();
        if let Some(a) = &node.anchor {
            self.anchors.insert(a.clone(), id);
        }
        self.nodes.push(node);
        self.sizes.push(size);
        id
    }

    /// Attach a finished (or just opened) node to its parent.
    fn attach(&mut self, id: NodeId) {
        match self.stack.last_mut() {
            None => self.root = Some(id),
            Some((parent, pending)) => {
                let parent = *parent;
                match &mut self.nodes[parent].kind {
                    NodeKind::Sequence { items, .. } => items.push(id),
                    NodeKind::Mapping { entries, .. } => match pending.take() {
                        None => *pending = Some(id),
                        Some(k) => entries.push((k, id)),
                    },
                    _ => unreachable!("parent is a collection"),
                }
            }
        }
    }

    fn event(&mut self, kind: EventKind, start: Mark, end: Mark) -> Result<()> {
        match kind {
            EventKind::Alias { anchor } => {
                let Some(&target) = self.anchors.get(&anchor) else {
                    return Err(Error::new(
                        ErrorKind::UnknownAnchor,
                        start,
                        format!("alias *{anchor} names an anchor that is not defined before it in this document"),
                    ));
                };
                let size = self.sizes[target];
                if size == RECURSIVE {
                    self.recursive = true;
                }
                let id = self.add(Node { kind: NodeKind::Alias { target }, tag: None, anchor: None, start, end }, size);
                self.attach(id);
            }
            EventKind::Scalar { anchor, tag, value, style } => {
                let id = self.add(Node { kind: NodeKind::Scalar { value, style }, tag, anchor, start, end }, 1);
                self.attach(id);
            }
            EventKind::SequenceStart { anchor, tag, flow } => {
                let id = self.add(Node { kind: NodeKind::Sequence { items: Vec::new(), flow }, tag, anchor, start, end }, RECURSIVE);
                self.attach(id);
                self.stack.push((id, None));
            }
            EventKind::MappingStart { anchor, tag, flow } => {
                let id = self.add(Node { kind: NodeKind::Mapping { entries: Vec::new(), flow }, tag, anchor, start, end }, RECURSIVE);
                self.attach(id);
                self.stack.push((id, None));
            }
            EventKind::SequenceEnd | EventKind::MappingEnd => {
                let (id, _) = self.stack.pop().expect("collection end without start");
                self.nodes[id].end = end;
                let children: Vec<NodeId> = match &self.nodes[id].kind {
                    NodeKind::Sequence { items, .. } => items.clone(),
                    NodeKind::Mapping { entries, .. } => entries.iter().flat_map(|&(k, v)| [k, v]).collect(),
                    _ => Vec::new(),
                };
                let mut total: u64 = 1;
                for c in children {
                    let s = self.sizes[c];
                    total = if s == RECURSIVE { RECURSIVE } else { total.saturating_add(s).min(u64::MAX - 2) };
                    if total == RECURSIVE {
                        break;
                    }
                }
                self.sizes[id] = total;
            }
            _ => unreachable!("stream/document events are handled by load"),
        }
        Ok(())
    }

    fn finish(self, explicit_end: bool) -> Document {
        let root = self.root.expect("a document has a root node");
        let s = self.sizes[root];
        let expanded = if self.recursive || s == RECURSIVE {
            None
        } else if s >= u64::MAX - 2 {
            Some(u64::MAX)
        } else {
            Some(s)
        };
        Document { nodes: self.nodes, root, explicit_start: self.explicit_start, explicit_end, version: self.version, tag_directives: self.tags, expanded }
    }
}
