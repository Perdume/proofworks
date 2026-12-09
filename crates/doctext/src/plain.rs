//! Plain text of a document.

use alloc::string::String;

use crate::{Block, Doc, NoteKind};

/// The document as plain text, one line per paragraph:
///
/// - a numbered or bulleted paragraph starts with its label and a space (`1. 내용`);
/// - a table row is one line of cells separated by tabs (line breaks inside a cell become spaces);
/// - a note starts with a bracketed tag: `[각주 1]`, `[미주 i]`, `[머리말]`, `[꼬리말]`
///   (`[머리말 첫 쪽]`, `[꼬리말 짝수 쪽]` for first-page and even-page ones).
///
/// Every line ends with `\n`.
pub fn plain(doc: &Doc) -> String {
    let mut out = String::new();
    blocks(&doc.blocks, &mut out);
    out
}

fn blocks(bs: &[Block], out: &mut String) {
    for b in bs {
        match b {
            Block::Para(p) => {
                if !p.list_label.is_empty() {
                    out.push_str(&p.list_label);
                    out.push(' ');
                }
                out.push_str(&p.text);
                out.push('\n');
            }
            Block::Table(t) => {
                for row in &t.rows {
                    for (i, c) in row.iter().enumerate() {
                        if i > 0 {
                            out.push('\t');
                        }
                        out.push_str(&c.replace('\n', " "));
                    }
                    out.push('\n');
                }
            }
            Block::Note(n) => {
                out.push('[');
                out.push_str(match n.kind {
                    NoteKind::Footnote => "각주",
                    NoteKind::Endnote => "미주",
                    NoteKind::Header => "머리말",
                    NoteKind::Footer => "꼬리말",
                });
                match (n.kind, n.label.as_str()) {
                    (NoteKind::Header | NoteKind::Footer, "first") => out.push_str(" 첫 쪽"),
                    (NoteKind::Header | NoteKind::Footer, "even") => out.push_str(" 짝수 쪽"),
                    (NoteKind::Header | NoteKind::Footer, "odd") => out.push_str(" 홀수 쪽"),
                    (NoteKind::Header | NoteKind::Footer, _) => {}
                    (_, "") => {}
                    (_, l) => {
                        out.push(' ');
                        out.push_str(l);
                    }
                }
                out.push_str("] ");
                let mut inner = String::new();
                blocks(&n.blocks, &mut inner);
                if inner.is_empty() {
                    inner.push('\n');
                }
                out.push_str(&inner);
            }
        }
    }
}
