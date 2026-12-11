//! Content lines into a tree of components (`BEGIN:X` … `END:X`).
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::line::{Count, Layout, Prop, parse_line, scan};

/// Components nested deeper than this are not opened: their lines go to the
/// component above (a calendar has three levels: VCALENDAR, VEVENT, VALARM).
pub const MAX_DEPTH: usize = 16;

/// One component and everything inside it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Component {
    /// Upper case: `VCALENDAR`, `VEVENT`, `VALARM`, `VTIMEZONE`, ...
    pub name: String,
    pub props: Vec<Prop>,
    pub children: Vec<Component>,
    /// The line of `BEGIN`.
    pub line: u32,
}

impl Component {
    /// The first property called `name` (upper case).
    pub fn prop(&self, name: &str) -> Option<&Prop> {
        self.props.iter().find(|p| p.name == name)
    }

    /// Every property called `name` (upper case).
    pub fn props_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Prop> + 'a {
        self.props.iter().filter(move |p| p.name == name)
    }
}

/// A file read into components, with what went wrong on the way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    pub layout: Layout,
    /// Top-level components: normally one `VCALENDAR` (a file may hold
    /// several).
    pub roots: Vec<Component>,
    /// Lines that are not content lines, with the reason in Korean.
    pub bad_lines: Vec<(u32, &'static str)>,
    /// Content lines outside any component.
    pub stray: Count,
    /// `BEGIN`/`END` that do not pair up, described in Korean.
    pub unbalanced: Vec<(u32, String)>,
    /// `BEGIN` lines past [`MAX_DEPTH`].
    pub too_deep: Count,
}

/// Reads `bytes` (UTF-8, BOM allowed, any line ending) into a [`Tree`].
/// Never fails: problems are recorded in the tree.
pub fn tree(bytes: &[u8]) -> Tree {
    let (lines, layout) = scan(bytes);
    let mut t = Tree { layout, ..Tree::default() };
    let mut stack: Vec<Component> = Vec::new();
    // BEGIN lines past MAX_DEPTH that are still open, so their END is not
    // taken for the END of a real component.
    let mut deep_open = 0usize;
    for l in lines {
        let p = match parse_line(&l.text, l.line) {
            Ok(p) => p,
            Err(why) => {
                t.bad_lines.push((l.line, why));
                continue;
            }
        };
        match p.name.as_str() {
            "BEGIN" => {
                let name = p.value.trim().to_ascii_uppercase();
                if stack.len() >= MAX_DEPTH {
                    t.too_deep.add(l.line);
                    deep_open += 1;
                    continue;
                }
                stack.push(Component { name, line: l.line, ..Component::default() });
            }
            "END" => {
                let name = p.value.trim().to_ascii_uppercase();
                if deep_open > 0 {
                    deep_open -= 1;
                    continue;
                }
                match stack.iter().rposition(|c| c.name == name) {
                    Some(at) => {
                        while stack.len() > at + 1 {
                            let open = stack.pop().unwrap_or_default();
                            t.unbalanced.push((
                                open.line,
                                format!("BEGIN:{}이(가) END:{} 없이 END:{name}에서 끝났어요", open.name, open.name),
                            ));
                            attach(&mut stack, &mut t.roots, open);
                        }
                        let done = stack.pop().unwrap_or_default();
                        attach(&mut stack, &mut t.roots, done);
                    }
                    None => t.unbalanced.push((l.line, format!("END:{name}에 맞는 BEGIN:{name}이(가) 없어요"))),
                }
            }
            _ => match stack.last_mut() {
                Some(c) => c.props.push(p),
                None => t.stray.add(l.line),
            },
        }
    }
    while let Some(open) = stack.pop() {
        t.unbalanced.push((open.line, format!("BEGIN:{}이(가) END:{} 없이 파일이 끝났어요", open.name, open.name)));
        attach(&mut stack, &mut t.roots, open);
    }
    t
}

fn attach(stack: &mut [Component], roots: &mut Vec<Component>, c: Component) {
    match stack.last_mut() {
        Some(parent) => parent.children.push(c),
        None => roots.push(c),
    }
}
