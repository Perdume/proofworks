//! The document model: one flat arena of nodes linked as a tree.
//!
//! Every node lives in [`Document`]; a [`NodeId`] names it. Nodes are stored in document
//! order (a parent before its children, children in order), so ids also compare in
//! document order. Nothing in this module recurses, so a document nested 100,000 levels
//! deep can be walked, rendered and dropped on a small stack.

use alloc::string::String;
use alloc::vec::Vec;

pub(crate) const NIL: u32 = u32::MAX;

/// A node of a [`Document`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub(crate) u32);

impl NodeId {
    /// The position of the node in document order (0 is the document itself).
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What a node is. Block kinds come first, inline kinds after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// The root.
    Document,
    /// `> quoted` blocks.
    BlockQuote,
    /// A bullet or ordered list; its children are [`NodeKind::Item`]s.
    List(List),
    /// One list item; its children are blocks.
    Item(Item),
    /// Fenced or indented code. `literal` keeps every line, each ending in `\n`.
    CodeBlock(CodeBlock),
    /// Raw HTML block, kept as written (each line ending in `\n`).
    HtmlBlock(String),
    /// A paragraph; its children are inlines.
    Paragraph,
    /// ATX (`# Title`) or setext (underlined) heading; its children are inlines.
    Heading(Heading),
    /// `---`, `***` or `___`.
    ThematicBreak,
    /// GFM table; its children are [`NodeKind::TableRow`]s, the first one the header.
    Table(Table),
    /// A table row; its children are [`NodeKind::TableCell`]s, exactly one per column.
    TableRow(TableRow),
    /// A table cell; its children are inlines.
    TableCell(TableCell),
    /// A footnote (`[^label]: text`). Only footnotes that are referenced are kept, all moved
    /// to the end of the document in the order of their first reference.
    FootnoteDefinition(FootnoteDefinition),
    /// Literal text (entities and backslash escapes already decoded).
    Text(String),
    /// A line break in the source that is not a hard break (renders as a space or newline).
    SoftBreak,
    /// A hard line break (two spaces or `\` before a line ending).
    HardBreak,
    /// `` `code` `` span, content normalized as the spec says.
    Code(String),
    /// Raw inline HTML, kept as written.
    HtmlInline(String),
    /// `*emphasis*` (italic).
    Emph,
    /// `**strong**` (bold).
    Strong,
    /// GFM `~~strikethrough~~`.
    Strikethrough,
    /// A link; its children are the link text.
    Link(Link),
    /// An image; its children are the description (see [`Document::plain_text`] for the
    /// alternative text).
    Image(Link),
    /// `[^label]` that refers to a footnote.
    FootnoteReference(FootnoteReference),
    /// Math (`$..$`, `$$..$$`, `\(..\)`, `\[..\]`) when [`crate::Options::math`] is on. The TeX is
    /// kept verbatim: no emphasis or escapes are interpreted inside it.
    Math(Math),
}

impl NodeKind {
    /// Whether this is a block node (as opposed to inline content).
    pub fn is_block(&self) -> bool {
        matches!(
            self,
            NodeKind::Document
                | NodeKind::BlockQuote
                | NodeKind::List(_)
                | NodeKind::Item(_)
                | NodeKind::CodeBlock(_)
                | NodeKind::HtmlBlock(_)
                | NodeKind::Paragraph
                | NodeKind::Heading(_)
                | NodeKind::ThematicBreak
                | NodeKind::Table(_)
                | NodeKind::TableRow(_)
                | NodeKind::TableCell(_)
                | NodeKind::FootnoteDefinition(_)
        )
    }

    /// A short lowercase name (`"paragraph"`, `"strong"`, ...), as used by the JSON output.
    pub fn name(&self) -> &'static str {
        match self {
            NodeKind::Document => "document",
            NodeKind::BlockQuote => "block_quote",
            NodeKind::List(_) => "list",
            NodeKind::Item(_) => "item",
            NodeKind::CodeBlock(_) => "code_block",
            NodeKind::HtmlBlock(_) => "html_block",
            NodeKind::Paragraph => "paragraph",
            NodeKind::Heading(_) => "heading",
            NodeKind::ThematicBreak => "thematic_break",
            NodeKind::Table(_) => "table",
            NodeKind::TableRow(_) => "table_row",
            NodeKind::TableCell(_) => "table_cell",
            NodeKind::FootnoteDefinition(_) => "footnote_definition",
            NodeKind::Text(_) => "text",
            NodeKind::SoftBreak => "softbreak",
            NodeKind::HardBreak => "linebreak",
            NodeKind::Code(_) => "code",
            NodeKind::HtmlInline(_) => "html_inline",
            NodeKind::Emph => "emph",
            NodeKind::Strong => "strong",
            NodeKind::Strikethrough => "strikethrough",
            NodeKind::Link(_) => "link",
            NodeKind::Image(_) => "image",
            NodeKind::FootnoteReference(_) => "footnote_reference",
            NodeKind::Math(_) => "math",
        }
    }
}

/// List type and marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    /// `-`, `+` or `*` (the byte is the marker).
    Bullet(u8),
    /// `1.` or `1)`: the start number and the delimiter byte (`b'.'` or `b')'`).
    Ordered { start: u32, delimiter: u8 },
}

/// A list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct List {
    /// Bullet or ordered.
    pub kind: ListKind,
    /// Tight lists render their paragraphs without `<p>` (no blank lines between items).
    pub tight: bool,
}

impl List {
    /// Whether this is an ordered (numbered) list.
    pub fn ordered(&self) -> bool {
        matches!(self.kind, ListKind::Ordered { .. })
    }
    /// The number of the first item (1 for bullet lists).
    pub fn start(&self) -> u32 {
        match self.kind {
            ListKind::Ordered { start, .. } => start,
            ListKind::Bullet(_) => 1,
        }
    }
}

/// A list item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Item {
    /// GFM task list item: `Some(true)` for `[x]`, `Some(false)` for `[ ]`.
    pub task: Option<bool>,
}

/// A code block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeBlock {
    /// Fenced (```` ``` ```` or `~~~`) rather than indented.
    pub fenced: bool,
    /// The info string after the opening fence (entities and escapes decoded, trimmed).
    pub info: String,
    /// The code, every line ending in `\n`.
    pub literal: String,
}

impl CodeBlock {
    /// The first word of the info string (the language), or `""`.
    pub fn language(&self) -> &str {
        self.info.split([' ', '\t', '\n']).next().unwrap_or("")
    }
}

/// A heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heading {
    /// 1 to 6.
    pub level: u8,
    /// Underlined with `===` or `---` rather than `#`.
    pub setext: bool,
}

/// Column alignment of a GFM table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    /// `---`
    #[default]
    None,
    /// `:--`
    Left,
    /// `:-:`
    Center,
    /// `--:`
    Right,
}

/// A GFM table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// One entry per column.
    pub alignments: Vec<Align>,
}

/// A table row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableRow {
    /// The first row of the table (`<thead>`).
    pub header: bool,
}

/// A table cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableCell {
    /// Column number, from 0.
    pub column: u32,
    /// The alignment of the column.
    pub align: Align,
}

/// A footnote definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FootnoteDefinition {
    /// The label as written between `[^` and `]`.
    pub label: String,
    /// Its number: 1 for the footnote referenced first, and so on.
    pub number: u32,
    /// How many references point to it.
    pub references: u32,
}

/// A footnote reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FootnoteReference {
    /// The label of the definition it points to (as written in the definition).
    pub label: String,
    /// The footnote's number.
    pub number: u32,
    /// 1 for the first reference to this footnote, 2 for the second, ...
    pub index: u32,
}

/// Where a link or image points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The destination, entities and escapes decoded (not percent-encoded; the HTML renderer
    /// does that).
    pub url: String,
    /// The title, or `""`.
    pub title: String,
    /// An autolink: `<https://...>`, or a GFM bare `www.`/`https://`/email link.
    pub autolink: bool,
}

/// How a math span was delimited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathDelimiter {
    /// `$...$`
    Dollar,
    /// `$$...$$`
    DoubleDollar,
    /// `\(...\)`
    Paren,
    /// `\[...\]`
    Bracket,
}

/// A math span.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Math {
    /// Display math (`$$`, `\[`) rather than inline (`$`, `\(`).
    pub display: bool,
    /// The delimiters used.
    pub delimiter: MathDelimiter,
    /// The TeX between the delimiters, verbatim.
    pub tex: String,
}

impl Math {
    /// The math as it was written, delimiters included.
    pub fn source(&self) -> String {
        let (open, close) = match self.delimiter {
            MathDelimiter::Dollar => ("$", "$"),
            MathDelimiter::DoubleDollar => ("$$", "$$"),
            MathDelimiter::Paren => ("\\(", "\\)"),
            MathDelimiter::Bracket => ("\\[", "\\]"),
        };
        let mut s = String::with_capacity(self.tex.len() + 4);
        s.push_str(open);
        s.push_str(&self.tex);
        s.push_str(close);
        s
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub kind: NodeKind,
    pub parent: u32,
    pub first: u32,
    pub last: u32,
    pub prev: u32,
    pub next: u32,
}

impl Node {
    pub(crate) fn new(kind: NodeKind) -> Node {
        Node { kind, parent: NIL, first: NIL, last: NIL, prev: NIL, next: NIL }
    }
}

/// A walk event: entering or leaving a node. Every node yields both, children in between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Before the node's children.
    Enter(NodeId),
    /// After the node's children.
    Exit(NodeId),
}

/// A parsed Markdown document.
#[derive(Clone, Debug)]
pub struct Document {
    pub(crate) nodes: Vec<Node>,
}

fn opt(i: u32) -> Option<NodeId> {
    if i == NIL { None } else { Some(NodeId(i)) }
}

impl Document {
    /// The document node.
    pub fn root(&self) -> NodeId {
        NodeId(0)
    }
    /// Number of nodes, the document included.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }
    /// Always false: a document has at least its root.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    /// What the node is.
    pub fn kind(&self, id: NodeId) -> &NodeKind {
        &self.nodes[id.index()].kind
    }
    /// The parent node (`None` for the document).
    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        opt(self.nodes[id.index()].parent)
    }
    /// The first child.
    pub fn first_child(&self, id: NodeId) -> Option<NodeId> {
        opt(self.nodes[id.index()].first)
    }
    /// The last child.
    pub fn last_child(&self, id: NodeId) -> Option<NodeId> {
        opt(self.nodes[id.index()].last)
    }
    /// The next sibling.
    pub fn next_sibling(&self, id: NodeId) -> Option<NodeId> {
        opt(self.nodes[id.index()].next)
    }
    /// The previous sibling.
    pub fn prev_sibling(&self, id: NodeId) -> Option<NodeId> {
        opt(self.nodes[id.index()].prev)
    }
    /// The children of a node, in order.
    pub fn children(&self, id: NodeId) -> Children<'_> {
        Children { doc: self, next: self.nodes[id.index()].first }
    }
    /// Every node in document order as enter and exit events.
    pub fn walk(&self) -> Walk<'_> {
        self.walk_from(self.root())
    }
    /// The node and its descendants as enter and exit events.
    pub fn walk_from(&self, id: NodeId) -> Walk<'_> {
        Walk { doc: self, root: id.0, next: Some(Event::Enter(id)) }
    }
    /// How deeply blocks and inlines nest (the document alone is depth 0).
    pub fn depth(&self) -> usize {
        let (mut d, mut max) = (0usize, 0usize);
        for ev in self.walk() {
            match ev {
                Event::Enter(_) => {
                    max = max.max(d);
                    d += 1;
                }
                Event::Exit(_) => d -= 1,
            }
        }
        max
    }
    /// The plain text of a node: text, code, math source and raw inline HTML, with line
    /// breaks as spaces. This is the alternative text of an image (`![a *b*](x)` gives
    /// `a b`), and a heading's or a cell's text without formatting.
    pub fn plain_text(&self, id: NodeId) -> String {
        let mut s = String::new();
        for ev in self.walk_from(id) {
            if let Event::Enter(n) = ev {
                match self.kind(n) {
                    NodeKind::Text(t) | NodeKind::Code(t) | NodeKind::HtmlInline(t) => s.push_str(t),
                    NodeKind::SoftBreak | NodeKind::HardBreak => s.push(' '),
                    NodeKind::Math(m) => s.push_str(&m.source()),
                    NodeKind::CodeBlock(c) => s.push_str(&c.literal),
                    _ => {}
                }
            }
        }
        s
    }
}

/// Iterator over a node's children.
pub struct Children<'a> {
    doc: &'a Document,
    next: u32,
}

impl Iterator for Children<'_> {
    type Item = NodeId;
    fn next(&mut self) -> Option<NodeId> {
        if self.next == NIL {
            return None;
        }
        let id = self.next;
        self.next = self.doc.nodes[id as usize].next;
        Some(NodeId(id))
    }
}

/// Depth-first walk producing [`Event`]s, without recursion.
pub struct Walk<'a> {
    doc: &'a Document,
    root: u32,
    next: Option<Event>,
}

impl Iterator for Walk<'_> {
    type Item = Event;
    fn next(&mut self) -> Option<Event> {
        let cur = self.next?;
        let nodes = &self.doc.nodes;
        self.next = match cur {
            Event::Enter(id) => {
                let n = &nodes[id.index()];
                if n.first != NIL { Some(Event::Enter(NodeId(n.first))) } else { Some(Event::Exit(id)) }
            }
            Event::Exit(id) => {
                if id.0 == self.root {
                    None
                } else {
                    let n = &nodes[id.index()];
                    if n.next != NIL {
                        Some(Event::Enter(NodeId(n.next)))
                    } else if n.parent != NIL {
                        Some(Event::Exit(NodeId(n.parent)))
                    } else {
                        None
                    }
                }
            }
        };
        Some(cur)
    }
}

/// The arena used while parsing: same links as the final document, plus garbage
/// (unlinked nodes) that [`Arena::finish`] drops.
pub(crate) struct Arena {
    pub nodes: Vec<Node>,
}

impl Arena {
    pub fn new() -> Arena {
        let mut nodes = Vec::with_capacity(64);
        nodes.push(Node::new(NodeKind::Document));
        Arena { nodes }
    }
    #[inline]
    pub fn add(&mut self, kind: NodeKind) -> u32 {
        self.nodes.push(Node::new(kind));
        (self.nodes.len() - 1) as u32
    }
    #[inline]
    pub fn kind(&self, id: u32) -> &NodeKind {
        &self.nodes[id as usize].kind
    }
    #[inline]
    pub fn kind_mut(&mut self, id: u32) -> &mut NodeKind {
        &mut self.nodes[id as usize].kind
    }
    #[inline]
    pub fn parent(&self, id: u32) -> u32 {
        self.nodes[id as usize].parent
    }
    #[inline]
    pub fn first(&self, id: u32) -> u32 {
        self.nodes[id as usize].first
    }
    #[inline]
    pub fn last(&self, id: u32) -> u32 {
        self.nodes[id as usize].last
    }
    #[inline]
    pub fn next(&self, id: u32) -> u32 {
        self.nodes[id as usize].next
    }
    #[inline]
    pub fn prev(&self, id: u32) -> u32 {
        self.nodes[id as usize].prev
    }
    /// Append `child` (unlinked) as the last child of `parent`.
    pub fn append(&mut self, parent: u32, child: u32) {
        let last = self.nodes[parent as usize].last;
        {
            let c = &mut self.nodes[child as usize];
            c.parent = parent;
            c.prev = last;
            c.next = NIL;
        }
        if last == NIL {
            self.nodes[parent as usize].first = child;
        } else {
            self.nodes[last as usize].next = child;
        }
        self.nodes[parent as usize].last = child;
    }
    /// Insert `node` (unlinked) right before `sibling`.
    pub fn insert_before(&mut self, sibling: u32, node: u32) {
        let parent = self.nodes[sibling as usize].parent;
        let prev = self.nodes[sibling as usize].prev;
        {
            let n = &mut self.nodes[node as usize];
            n.parent = parent;
            n.prev = prev;
            n.next = sibling;
        }
        self.nodes[sibling as usize].prev = node;
        if prev == NIL {
            if parent != NIL {
                self.nodes[parent as usize].first = node;
            }
        } else {
            self.nodes[prev as usize].next = node;
        }
    }
    /// Insert `node` (unlinked) right after `sibling`.
    pub fn insert_after(&mut self, sibling: u32, node: u32) {
        let next = self.nodes[sibling as usize].next;
        if next == NIL {
            let parent = self.nodes[sibling as usize].parent;
            self.append(parent, node);
        } else {
            self.insert_before(next, node);
        }
    }
    /// Detach a node (and its subtree) from its parent and siblings.
    pub fn unlink(&mut self, id: u32) {
        let (parent, prev, next) = {
            let n = &self.nodes[id as usize];
            (n.parent, n.prev, n.next)
        };
        if prev != NIL {
            self.nodes[prev as usize].next = next;
        } else if parent != NIL {
            self.nodes[parent as usize].first = next;
        }
        if next != NIL {
            self.nodes[next as usize].prev = prev;
        } else if parent != NIL {
            self.nodes[parent as usize].last = prev;
        }
        let n = &mut self.nodes[id as usize];
        n.parent = NIL;
        n.prev = NIL;
        n.next = NIL;
    }

    /// Copy the nodes reachable from the root, in document order, into a [`Document`].
    pub fn finish(self) -> Document {
        let old = self.nodes;
        let mut map: Vec<u32> = alloc::vec![NIL; old.len()];
        let mut order: Vec<u32> = Vec::with_capacity(old.len());
        // Pre-order without recursion.
        let mut cur = 0u32;
        loop {
            map[cur as usize] = order.len() as u32;
            order.push(cur);
            let n = &old[cur as usize];
            if n.first != NIL {
                cur = n.first;
                continue;
            }
            let mut c = cur;
            loop {
                if c == 0 {
                    break;
                }
                let cn = &old[c as usize];
                if cn.next != NIL {
                    c = cn.next;
                    break;
                }
                c = cn.parent;
            }
            if c == 0 {
                break;
            }
            cur = c;
        }
        let m = |i: u32| if i == NIL { NIL } else { map[i as usize] };
        let mut slots: Vec<Option<Node>> = old.into_iter().map(Some).collect();
        let mut nodes = Vec::with_capacity(order.len());
        for &o in &order {
            if let Some(n) = slots[o as usize].take() {
                nodes.push(Node {
                    kind: n.kind,
                    parent: m(n.parent),
                    first: m(n.first),
                    last: m(n.last),
                    prev: m(n.prev),
                    next: m(n.next),
                });
            }
        }
        Document { nodes }
    }
}
