//! Phase 1: block structure (CommonMark 0.31.2 §4-5 and the GFM table, task list and
//! footnote extensions). A line-by-line port of the algorithm of cmark's `blocks.c`
//! (open containers are matched, new blocks opened, the rest of the line added to the
//! tip), with cmark-gfm's table and footnote rules.

use alloc::vec::Vec;

use crate::Options;
use crate::inline::{self, RefMap};
use crate::node::*;
use crate::scan::*;

const CODE_INDENT: usize = 4;
const TAB_STOP: usize = 4;
const MAX_AUTOCOMPLETED_CELLS: usize = 0x80000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Ty {
    Document,
    BlockQuote,
    List,
    Item,
    CodeBlock,
    HtmlBlock,
    Paragraph,
    Heading,
    ThematicBreak,
    Table,
    TableRow,
    TableCell,
    FootnoteDefinition,
    Inline,
}

pub(crate) fn ty(k: &NodeKind) -> Ty {
    match k {
        NodeKind::Document => Ty::Document,
        NodeKind::BlockQuote => Ty::BlockQuote,
        NodeKind::List(_) => Ty::List,
        NodeKind::Item(_) => Ty::Item,
        NodeKind::CodeBlock(_) => Ty::CodeBlock,
        NodeKind::HtmlBlock(_) => Ty::HtmlBlock,
        NodeKind::Paragraph => Ty::Paragraph,
        NodeKind::Heading(_) => Ty::Heading,
        NodeKind::ThematicBreak => Ty::ThematicBreak,
        NodeKind::Table(_) => Ty::Table,
        NodeKind::TableRow(_) => Ty::TableRow,
        NodeKind::TableCell(_) => Ty::TableCell,
        NodeKind::FootnoteDefinition(_) => Ty::FootnoteDefinition,
        _ => Ty::Inline,
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct ListData {
    pub ordered: bool,
    pub bullet: u8,
    pub delimiter: u8,
    pub start: u32,
    pub marker_offset: usize,
    pub padding: usize,
}

#[derive(Default)]
pub(crate) struct BState {
    pub open: bool,
    pub last_line_blank: bool,
    pub last_line_checked: bool,
    pub item_had_content: bool,
    pub list_last_line_blank: bool,
    pub table_visited: bool,
    pub start_line: usize,
    pub list: ListData,
    pub fence_char: u8,
    pub fence_len: usize,
    pub fence_offset: usize,
    pub html_type: u8,
    pub n_rows: usize,
    pub n_nonempty_cells: usize,
    /// Raw text to parse as inlines (paragraph, heading, cell).
    pub content: Vec<u8>,
}

pub(crate) struct Parser<'o> {
    pub arena: Arena,
    pub st: Vec<BState>,
    pub opts: &'o Options,
    pub refmap: RefMap,
    current: u32,
    line_number: usize,
    offset: usize,
    column: usize,
    first_nonspace: usize,
    first_nonspace_column: usize,
    indent: usize,
    blank: bool,
    partially_consumed_tab: bool,
    thematic_break_kill_pos: usize,
    content: Vec<u8>,
    /// Footnote definitions in creation order.
    pub footnote_defs: Vec<u32>,
}

#[inline]
fn is_space_or_tab(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

/// cmark `is_blank`: only spaces and tabs up to the first line end (or the end).
fn is_blank(s: &[u8]) -> bool {
    for &c in s {
        match c {
            b'\r' | b'\n' => return true,
            b' ' | b'\t' => {}
            _ => return false,
        }
    }
    true
}

fn can_contain(parent: Ty, child: Ty) -> bool {
    match parent {
        Ty::Document | Ty::BlockQuote | Ty::Item | Ty::FootnoteDefinition => {
            !matches!(child, Ty::TableRow | Ty::TableCell | Ty::Inline)
        }
        Ty::List => child == Ty::Item,
        Ty::Table => child == Ty::TableRow,
        Ty::TableRow => child == Ty::TableCell,
        _ => false,
    }
}

fn accepts_lines(t: Ty) -> bool {
    matches!(t, Ty::Paragraph | Ty::Heading | Ty::CodeBlock)
}

fn trim(s: &[u8]) -> &[u8] {
    let start = s.iter().position(|&c| !is_ws(c)).unwrap_or(s.len());
    let end = s.iter().rposition(|&c| !is_ws(c)).map_or(start, |e| e + 1);
    &s[start..end.max(start)]
}

/// cmark-gfm `unescape_pipes`: `\|` becomes `|`.
pub(crate) fn unescape_pipes(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'\\' && i + 1 < s.len() && s[i + 1] == b'|' {
            i += 1;
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

impl<'o> Parser<'o> {
    pub fn new(opts: &'o Options, input_len: usize) -> Parser<'o> {
        let arena = Arena::new();
        let st = alloc::vec![BState { open: true, start_line: 1, ..Default::default() }];
        Parser {
            arena,
            st,
            opts,
            refmap: RefMap::new(input_len),
            current: 0,
            line_number: 0,
            offset: 0,
            column: 0,
            first_nonspace: 0,
            first_nonspace_column: 0,
            indent: 0,
            blank: false,
            partially_consumed_tab: false,
            thematic_break_kill_pos: 0,
            content: Vec::new(),
            footnote_defs: Vec::new(),
        }
    }

    #[inline]
    fn ty(&self, id: u32) -> Ty {
        ty(self.arena.kind(id))
    }

    fn new_block(&mut self, kind: NodeKind) -> u32 {
        let id = self.arena.add(kind);
        self.st.push(BState { open: true, start_line: self.line_number, ..Default::default() });
        id
    }

    /// Feed the whole input. Lines end at `\n`, `\r\n` or `\r`; NUL is replaced by U+FFFD.
    pub fn feed(&mut self, input: &str) {
        let mut bytes = input.as_bytes();
        if bytes.starts_with(b"\xEF\xBB\xBF") {
            bytes = &bytes[3..];
        }
        let mut line: Vec<u8> = Vec::with_capacity(256);
        let mut i = 0;
        let n = bytes.len();
        while i < n {
            let st = i;
            while i < n && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
            line.clear();
            for &b in &bytes[st..i] {
                if b == 0 {
                    line.extend_from_slice("\u{FFFD}".as_bytes());
                } else {
                    line.push(b);
                }
            }
            line.push(b'\n');
            if i < n && bytes[i] == b'\r' {
                i += 1;
            }
            if i < n && bytes[i] == b'\n' {
                i += 1;
            }
            self.process_line(&line);
        }
    }

    /// Close every open block.
    pub fn finish(&mut self) {
        while self.current != 0 {
            self.current = self.finalize(self.current);
        }
        self.finalize(0);
    }

    fn add_line(&mut self, line: &[u8], end: usize) {
        if self.partially_consumed_tab {
            self.offset += 1;
            let chars_to_tab = TAB_STOP - (self.column % TAB_STOP);
            for _ in 0..chars_to_tab {
                self.content.push(b' ');
            }
        }
        if end > self.offset {
            self.content.extend_from_slice(&line[self.offset..end]);
        }
    }

    fn add_child(&mut self, mut parent: u32, kind: NodeKind) -> u32 {
        let child_ty = ty(&kind);
        while !can_contain(self.ty(parent), child_ty) {
            parent = self.finalize(parent);
        }
        let child = self.new_block(kind);
        self.arena.append(parent, child);
        child
    }

    fn ends_with_blank_line(&mut self, mut node: u32) -> bool {
        while !self.st[node as usize].last_line_checked {
            self.st[node as usize].last_line_checked = true;
            let t = self.ty(node);
            if t != Ty::List && t != Ty::Item {
                break;
            }
            let last = self.arena.last(node);
            if last == NIL {
                break;
            }
            node = last;
        }
        self.st[node as usize].last_line_blank
    }

    /// Strip link reference definitions from the start of the open paragraph's content.
    /// Returns whether anything else remains.
    fn resolve_reference_link_definitions(&mut self) -> bool {
        let mut pos = 0;
        while pos < self.content.len() && self.content[pos] == b'[' {
            let n = inline::parse_reference(&self.content[pos..], &mut self.refmap);
            if n == 0 {
                break;
            }
            pos += n;
        }
        if pos > 0 {
            self.content.drain(..pos);
        }
        !is_blank(&self.content)
    }

    fn finalize(&mut self, b: u32) -> u32 {
        let parent = self.arena.parent(b);
        self.st[b as usize].open = false;
        match self.ty(b) {
            Ty::Paragraph => {
                let has_content = self.resolve_reference_link_definitions();
                if !has_content {
                    if parent != NIL && self.ty(parent) == Ty::Item {
                        self.st[parent as usize].item_had_content = true;
                    }
                    self.arena.unlink(b);
                    self.content.clear();
                } else {
                    self.st[b as usize].content = core::mem::take(&mut self.content);
                }
            }
            Ty::CodeBlock => {
                let mut content = core::mem::take(&mut self.content);
                let fenced = matches!(self.arena.kind(b), NodeKind::CodeBlock(c) if c.fenced);
                let mut info = Vec::new();
                if !fenced {
                    remove_trailing_blank_lines(&mut content);
                    content.push(b'\n');
                } else {
                    let pos = content.iter().position(|&c| is_line_end(c)).unwrap_or(content.len());
                    if pos > 0 {
                        info = crate::entity::unescape(&content[..pos], true);
                        let t = trim(&info).to_vec();
                        info = t;
                    }
                    let mut p = pos;
                    if at(&content, p) == b'\r' {
                        p += 1;
                    }
                    if at(&content, p) == b'\n' {
                        p += 1;
                    }
                    content.drain(..p.min(content.len()));
                }
                if let NodeKind::CodeBlock(c) = self.arena.kind_mut(b) {
                    c.info = bytes_to_string(info);
                    c.literal = bytes_to_string(content);
                }
            }
            Ty::Heading => {
                self.st[b as usize].content = core::mem::take(&mut self.content);
            }
            Ty::HtmlBlock => {
                let content = core::mem::take(&mut self.content);
                *self.arena.kind_mut(b) = NodeKind::HtmlBlock(bytes_to_string(content));
            }
            Ty::List => {
                let mut tight = true;
                let mut item = self.arena.first(b);
                'items: while item != NIL {
                    if self.st[item as usize].last_line_blank && self.arena.next(item) != NIL {
                        tight = false;
                        break;
                    }
                    let mut sub = self.arena.first(item);
                    while sub != NIL {
                        if (self.arena.next(item) != NIL || self.arena.next(sub) != NIL)
                            && self.ends_with_blank_line(sub)
                        {
                            tight = false;
                            break 'items;
                        }
                        sub = self.arena.next(sub);
                    }
                    item = self.arena.next(item);
                }
                if let NodeKind::List(l) = self.arena.kind_mut(b) {
                    l.tight = tight;
                }
            }
            _ => {}
        }
        parent
    }

    fn find_first_nonspace(&mut self, line: &[u8]) {
        let mut chars_to_tab = TAB_STOP - (self.column % TAB_STOP);
        if self.first_nonspace <= self.offset {
            self.first_nonspace = self.offset;
            self.first_nonspace_column = self.column;
            loop {
                match at(line, self.first_nonspace) {
                    b' ' => {
                        self.first_nonspace += 1;
                        self.first_nonspace_column += 1;
                        chars_to_tab -= 1;
                        if chars_to_tab == 0 {
                            chars_to_tab = TAB_STOP;
                        }
                    }
                    b'\t' => {
                        self.first_nonspace += 1;
                        self.first_nonspace_column += chars_to_tab;
                        chars_to_tab = TAB_STOP;
                    }
                    _ => break,
                }
            }
        }
        self.indent = self.first_nonspace_column - self.column;
        self.blank = is_line_end(at(line, self.first_nonspace));
    }

    fn advance_offset(&mut self, line: &[u8], mut count: usize, columns: bool) {
        while count > 0 {
            let c = at(line, self.offset);
            if c == 0 {
                break;
            }
            if c == b'\t' {
                let chars_to_tab = TAB_STOP - (self.column % TAB_STOP);
                if columns {
                    self.partially_consumed_tab = chars_to_tab > count;
                    let adv = count.min(chars_to_tab);
                    self.column += adv;
                    if !self.partially_consumed_tab {
                        self.offset += 1;
                    }
                    count -= adv;
                } else {
                    self.partially_consumed_tab = false;
                    self.column += chars_to_tab;
                    self.offset += 1;
                    count -= 1;
                }
            } else {
                self.partially_consumed_tab = false;
                self.offset += 1;
                self.column += 1;
                count -= 1;
            }
        }
    }

    fn process_line(&mut self, line: &[u8]) {
        self.offset = 0;
        self.column = 0;
        self.first_nonspace = 0;
        self.first_nonspace_column = 0;
        self.thematic_break_kill_pos = 0;
        self.indent = 0;
        self.blank = false;
        self.partially_consumed_tab = false;
        self.line_number += 1;

        let Some((last_matched, all_matched)) = self.check_open_blocks(line) else { return };
        let mut container = last_matched;
        self.open_new_blocks(&mut container, line, all_matched);
        self.add_text_to_container(container, last_matched, line);
    }

    fn check_open_blocks(&mut self, line: &[u8]) -> Option<(u32, bool)> {
        let mut should_continue = true;
        let mut all_matched = false;
        let mut container = 0u32;
        loop {
            let last = self.arena.last(container);
            if last == NIL || !self.st[last as usize].open {
                all_matched = true;
                break;
            }
            container = last;
            self.find_first_nonspace(line);
            let ok = match self.ty(container) {
                Ty::BlockQuote => self.parse_block_quote_prefix(line),
                Ty::List => {
                    if self.blank {
                        if self.st[container as usize].list_last_line_blank && self.indent == 0 {
                            let ct = self.ty(self.current);
                            if ct == Ty::CodeBlock || ct == Ty::HtmlBlock {
                                self.add_line(line, line.len());
                            }
                            return None;
                        }
                        self.st[container as usize].list_last_line_blank = true;
                    } else {
                        self.st[container as usize].list_last_line_blank = false;
                    }
                    true
                }
                Ty::Item => self.parse_item_prefix(line, container),
                Ty::CodeBlock => self.parse_code_block_prefix(line, container, &mut should_continue),
                Ty::Heading | Ty::ThematicBreak | Ty::TableRow | Ty::TableCell => false,
                Ty::HtmlBlock => match self.st[container as usize].html_type {
                    1..=5 => true,
                    _ => !self.blank,
                },
                Ty::Paragraph => !self.blank,
                Ty::Table => table_row(&line[self.first_nonspace.min(line.len())..]).is_some(),
                Ty::FootnoteDefinition => {
                    if self.indent >= 4 {
                        self.advance_offset(line, 4, true);
                        true
                    } else {
                        line.first() == Some(&b'\n')
                    }
                }
                _ => true,
            };
            if !ok {
                container = self.arena.parent(container);
                break;
            }
        }
        if !should_continue {
            return None;
        }
        Some((container, all_matched))
    }

    fn parse_block_quote_prefix(&mut self, line: &[u8]) -> bool {
        if self.indent <= 3 && at(line, self.first_nonspace) == b'>' {
            self.advance_offset(line, self.indent + 1, true);
            if is_space_or_tab(at(line, self.offset)) {
                self.advance_offset(line, 1, true);
            }
            true
        } else {
            false
        }
    }

    fn parse_item_prefix(&mut self, line: &[u8], container: u32) -> bool {
        let d = self.st[container as usize].list;
        if self.indent >= d.marker_offset + d.padding {
            self.advance_offset(line, d.marker_offset + d.padding, true);
            true
        } else if self.blank && (self.arena.first(container) != NIL || self.st[container as usize].item_had_content) {
            let n = self.first_nonspace - self.offset;
            self.advance_offset(line, n, false);
            true
        } else {
            false
        }
    }

    fn parse_code_block_prefix(&mut self, line: &[u8], container: u32, should_continue: &mut bool) -> bool {
        let fenced = matches!(self.arena.kind(container), NodeKind::CodeBlock(c) if c.fenced);
        if !fenced {
            if self.indent >= CODE_INDENT {
                self.advance_offset(line, CODE_INDENT, true);
                true
            } else if self.blank {
                let n = self.first_nonspace - self.offset;
                self.advance_offset(line, n, false);
                true
            } else {
                false
            }
        } else {
            let s = &self.st[container as usize];
            let (fence_char, fence_len, fence_offset) = (s.fence_char, s.fence_len, s.fence_offset);
            let mut matched = 0;
            if self.indent <= 3 && at(line, self.first_nonspace) == fence_char {
                matched = close_code_fence(line, self.first_nonspace);
            }
            if matched >= fence_len && matched > 0 {
                *should_continue = false;
                self.advance_offset(line, matched, false);
                self.current = self.finalize(container);
                false
            } else {
                let mut i = fence_offset;
                while i > 0 && is_space_or_tab(at(line, self.offset)) {
                    self.advance_offset(line, 1, true);
                    i -= 1;
                }
                true
            }
        }
    }

    fn scan_thematic_break(&mut self, line: &[u8], offset: usize) -> bool {
        let c = at(line, offset);
        if !(c == b'*' || c == b'_' || c == b'-') {
            self.thematic_break_kill_pos = offset;
            return false;
        }
        let mut count = 1;
        let mut i = offset;
        let mut nextc;
        loop {
            i += 1;
            nextc = at(line, i);
            if nextc == 0 {
                break;
            }
            if nextc == c {
                count += 1;
            } else if nextc != b' ' && nextc != b'\t' {
                break;
            }
        }
        if count >= 3 && (nextc == b'\r' || nextc == b'\n') {
            true
        } else {
            self.thematic_break_kill_pos = i;
            false
        }
    }

    fn parse_list_marker(&self, line: &[u8], mut pos: usize, interrupts_paragraph: bool) -> Option<(usize, ListData)> {
        let startpos = pos;
        let c = at(line, pos);
        let mut data = ListData::default();
        if c == b'*' || c == b'-' || c == b'+' {
            pos += 1;
            if !is_ws(at(line, pos)) {
                return None;
            }
            if interrupts_paragraph {
                let mut i = pos;
                while is_space_or_tab(at(line, i)) {
                    i += 1;
                }
                if at(line, i) == b'\n' {
                    return None;
                }
            }
            data.bullet = c;
        } else if c.is_ascii_digit() {
            let mut start: u32 = 0;
            let mut digits = 0;
            loop {
                start = start * 10 + (at(line, pos) - b'0') as u32;
                pos += 1;
                digits += 1;
                if !(digits < 9 && at(line, pos).is_ascii_digit()) {
                    break;
                }
            }
            if interrupts_paragraph && start != 1 {
                return None;
            }
            let c = at(line, pos);
            if c == b'.' || c == b')' {
                pos += 1;
                if !is_ws(at(line, pos)) {
                    return None;
                }
                if interrupts_paragraph {
                    let mut i = pos;
                    while is_space_or_tab(at(line, i)) {
                        i += 1;
                    }
                    if is_line_end(at(line, i)) {
                        return None;
                    }
                }
                data.ordered = true;
                data.start = start;
                data.delimiter = c;
            } else {
                return None;
            }
        } else {
            return None;
        }
        Some((pos - startpos, data))
    }

    fn open_new_blocks(&mut self, container: &mut u32, line: &[u8], all_matched: bool) {
        let mut maybe_lazy = self.ty(self.current) == Ty::Paragraph;
        let mut cont_type = self.ty(*container);
        let len = line.len();
        while cont_type != Ty::CodeBlock && cont_type != Ty::HtmlBlock {
            self.find_first_nonspace(line);
            let indented = self.indent >= CODE_INDENT;
            let fns = self.first_nonspace;
            let fc = at(line, fns);
            let mut matched;
            if !indented && fc == b'>' {
                self.advance_offset(line, fns + 1 - self.offset, false);
                if is_space_or_tab(at(line, self.offset)) {
                    self.advance_offset(line, 1, true);
                }
                *container = self.add_child(*container, NodeKind::BlockQuote);
            } else if !indented && {
                matched = atx_heading_start(line, fns);
                matched > 0
            } {
                self.advance_offset(line, fns + matched - self.offset, false);
                let mut level = 0u8;
                let mut p = fns;
                while at(line, p) == b'#' {
                    level += 1;
                    p += 1;
                }
                *container = self.add_child(*container, NodeKind::Heading(Heading { level, setext: false }));
            } else if !indented && {
                matched = open_code_fence(line, fns);
                matched > 0
            } {
                let fence_offset = fns - self.offset;
                *container = self.add_child(
                    *container,
                    NodeKind::CodeBlock(CodeBlock {
                        fenced: true,
                        info: Default::default(),
                        literal: Default::default(),
                    }),
                );
                let s = &mut self.st[*container as usize];
                s.fence_char = fc;
                s.fence_len = matched;
                s.fence_offset = fence_offset;
                self.advance_offset(line, fns + matched - self.offset, false);
            } else if !indented && {
                let mut t = html_block_start(line, fns);
                if t == 0 && cont_type != Ty::Paragraph && !maybe_lazy && html_block_start_7(line, fns) {
                    t = 7;
                }
                matched = t as usize;
                t > 0
            } {
                *container = self.add_child(*container, NodeKind::HtmlBlock(Default::default()));
                self.st[*container as usize].html_type = matched as u8;
            } else if !indented
                && cont_type == Ty::Paragraph
                && {
                    matched = setext_heading_line(line, fns) as usize;
                    matched > 0
                }
                && self.resolve_reference_link_definitions()
            {
                *self.arena.kind_mut(*container) = NodeKind::Heading(Heading { level: matched as u8, setext: true });
                self.advance_offset(line, len - 1 - self.offset, false);
            } else if !indented
                && !(cont_type == Ty::Paragraph && !all_matched)
                && self.thematic_break_kill_pos <= fns
                && self.scan_thematic_break(line, fns)
            {
                *container = self.add_child(*container, NodeKind::ThematicBreak);
                self.advance_offset(line, len - 1 - self.offset, false);
            } else if !indented && self.opts.footnotes && {
                matched = footnote_definition(line, fns);
                matched > 0
            } {
                let mut end = fns + matched;
                while end > fns && line[end - 1] != b']' {
                    end -= 1;
                }
                let label = bytes_to_string(line[fns + 2..end - 1].to_vec());
                self.advance_offset(line, fns + matched - self.offset, false);
                *container = self.add_child(
                    *container,
                    NodeKind::FootnoteDefinition(FootnoteDefinition { label, number: 0, references: 0 }),
                );
                self.footnote_defs.push(*container);
            } else if (!indented || cont_type == Ty::List) && self.indent < 4 && {
                let r = self.parse_list_marker(line, fns, self.ty(*container) == Ty::Paragraph);
                match r {
                    Some((m, d)) => {
                        self.list_marker_found(container, line, m, d, cont_type);
                        true
                    }
                    None => false,
                }
            } {
                // list item opened by list_marker_found
            } else if indented && !maybe_lazy && !self.blank {
                self.advance_offset(line, CODE_INDENT, true);
                *container = self.add_child(
                    *container,
                    NodeKind::CodeBlock(CodeBlock {
                        fenced: false,
                        info: Default::default(),
                        literal: Default::default(),
                    }),
                );
            } else if self.opts.tasklists
                && !indented
                && cont_type == Ty::Item
                && self.try_task_marker(*container, line)
            {
                break;
            } else if self.opts.tables
                && !indented
                && cont_type == Ty::Paragraph
                && self.try_table_header(*container, line)
            {
                // The paragraph became a table; the delimiter row is consumed.
            } else if self.opts.tables && !indented && cont_type == Ty::Table && !self.blank {
                match self.try_table_row(*container, line) {
                    Some(row) => *container = row,
                    None => break,
                }
            } else {
                break;
            }

            if accepts_lines(self.ty(*container)) {
                break;
            }
            cont_type = self.ty(*container);
            maybe_lazy = false;
        }
    }

    fn list_marker_found(
        &mut self,
        container: &mut u32,
        line: &[u8],
        matched: usize,
        mut data: ListData,
        cont_type: Ty,
    ) {
        let fns = self.first_nonspace;
        self.advance_offset(line, fns + matched - self.offset, false);
        let save_pct = self.partially_consumed_tab;
        let save_offset = self.offset;
        let save_column = self.column;
        while self.column - save_column <= 5 && is_space_or_tab(at(line, self.offset)) {
            self.advance_offset(line, 1, true);
        }
        let i = self.column - save_column;
        if !(1..5).contains(&i) || is_line_end(at(line, self.offset)) {
            data.padding = matched + 1;
            self.offset = save_offset;
            self.column = save_column;
            self.partially_consumed_tab = save_pct;
            if i > 0 {
                self.advance_offset(line, 1, true);
            }
        } else {
            data.padding = matched + i;
        }
        data.marker_offset = self.indent;
        let matches_list = cont_type == Ty::List && {
            let l = self.st[*container as usize].list;
            l.ordered == data.ordered && l.delimiter == data.delimiter && l.bullet == data.bullet
        };
        if !matches_list {
            let kind = if data.ordered {
                ListKind::Ordered { start: data.start, delimiter: data.delimiter }
            } else {
                ListKind::Bullet(data.bullet)
            };
            *container = self.add_child(*container, NodeKind::List(List { kind, tight: false }));
            self.st[*container as usize].list = data;
        }
        *container = self.add_child(*container, NodeKind::Item(Item { task: None }));
        self.st[*container as usize].list = data;
    }

    /// GFM task list marker `[ ]`, `[x]` or `[X]` followed by a space or tab, at the start
    /// of a list item's first line.
    fn try_task_marker(&mut self, item: u32, line: &[u8]) -> bool {
        if self.arena.first(item) != NIL || self.st[item as usize].start_line != self.line_number {
            return false;
        }
        if let NodeKind::Item(it) = self.arena.kind(item) {
            if it.task.is_some() {
                return false;
            }
        }
        let p = self.first_nonspace;
        if at(line, p) != b'[' || at(line, p + 2) != b']' {
            return false;
        }
        let checked = match at(line, p + 1) {
            b' ' => false,
            b'x' | b'X' => true,
            _ => return false,
        };
        if !matches!(at(line, p + 3), b' ' | b'\t' | 0x0B | 0x0C) {
            return false;
        }
        self.advance_offset(line, p + 3 - self.offset, false);
        if let NodeKind::Item(it) = self.arena.kind_mut(item) {
            it.task = Some(checked);
        }
        true
    }

    fn try_table_header(&mut self, para: u32, line: &[u8]) -> bool {
        if self.st[para as usize].table_visited {
            return false;
        }
        let fns = self.first_nonspace;
        if !table_start(line, fns) {
            return false;
        }
        let delim_src = &line[fns..];
        let Some(delim) = table_row(delim_src) else { return false };
        let header = table_row(&self.content);
        let Some(header) = header.filter(|h| h.cells.len() == delim.cells.len()) else {
            self.st[para as usize].table_visited = true;
            return false;
        };
        let alignments: Vec<Align> = delim
            .cells
            .iter()
            .map(|&(a, b)| {
                let t = trim(&delim_src[a..b]);
                let left = t.first() == Some(&b':');
                let right = t.last() == Some(&b':');
                match (left, right) {
                    (true, true) => Align::Center,
                    (true, false) => Align::Left,
                    (false, true) => Align::Right,
                    _ => Align::None,
                }
            })
            .collect();
        let content = core::mem::take(&mut self.content);
        if header.paragraph_offset > 0 {
            let text = unescape_pipes(&content[..header.paragraph_offset]);
            let p = self.new_block(NodeKind::Paragraph);
            self.st[p as usize].open = false;
            self.st[p as usize].content = trim(&text).to_vec();
            self.arena.insert_before(para, p);
        }
        *self.arena.kind_mut(para) = NodeKind::Table(Table { alignments: alignments.clone() });
        let row = self.new_block(NodeKind::TableRow(TableRow { header: true }));
        self.st[row as usize].open = false;
        self.arena.append(para, row);
        for (i, &(a, b)) in header.cells.iter().enumerate() {
            let cell = self.new_block(NodeKind::TableCell(TableCell { column: i as u32, align: alignments[i] }));
            self.st[cell as usize].open = false;
            self.st[cell as usize].content = trim(&unescape_pipes(&content[a..b])).to_vec();
            self.arena.append(row, cell);
        }
        let s = &mut self.st[para as usize];
        s.n_rows = 1;
        s.n_nonempty_cells = header.cells.len();
        let n = line.len() - 1 - self.offset;
        self.advance_offset(line, n, false);
        true
    }

    fn try_table_row(&mut self, table: u32, line: &[u8]) -> Option<u32> {
        let alignments = match self.arena.kind(table) {
            NodeKind::Table(t) => t.alignments.clone(),
            _ => return None,
        };
        let ncols = alignments.len();
        {
            let s = &self.st[table as usize];
            if ncols * s.n_rows - s.n_nonempty_cells.min(ncols * s.n_rows) > MAX_AUTOCOMPLETED_CELLS {
                return None;
            }
        }
        let fns = self.first_nonspace;
        let src = &line[fns..];
        let row = table_row(src)?;
        let r = self.add_child(table, NodeKind::TableRow(TableRow { header: false }));
        let mut i = 0;
        while i < row.cells.len() && i < ncols {
            let (a, b) = row.cells[i];
            let cell = self.new_block(NodeKind::TableCell(TableCell { column: i as u32, align: alignments[i] }));
            self.st[cell as usize].open = false;
            self.st[cell as usize].content = trim(&unescape_pipes(&src[a..b])).to_vec();
            self.arena.append(r, cell);
            i += 1;
        }
        let s = &mut self.st[table as usize];
        s.n_rows += 1;
        s.n_nonempty_cells += i;
        while i < ncols {
            let cell = self.new_block(NodeKind::TableCell(TableCell { column: i as u32, align: alignments[i] }));
            self.st[cell as usize].open = false;
            self.arena.append(r, cell);
            i += 1;
        }
        let n = line.len() - 1 - self.offset;
        self.advance_offset(line, n, false);
        Some(r)
    }

    fn add_text_to_container(&mut self, mut container: u32, last_matched: u32, line: &[u8]) {
        self.find_first_nonspace(line);
        if self.blank {
            let last = self.arena.last(container);
            if last != NIL {
                self.st[last as usize].last_line_blank = true;
            }
        }
        let ctype = self.ty(container);
        let fenced = matches!(self.arena.kind(container), NodeKind::CodeBlock(c) if c.fenced);
        let llb = self.blank
            && ctype != Ty::BlockQuote
            && ctype != Ty::Heading
            && ctype != Ty::ThematicBreak
            && !(ctype == Ty::CodeBlock && fenced)
            && !(ctype == Ty::Item
                && self.arena.first(container) == NIL
                && self.st[container as usize].start_line == self.line_number);
        self.st[container as usize].last_line_blank = llb;
        let mut tmp = container;
        loop {
            let p = self.arena.parent(tmp);
            if p == NIL {
                break;
            }
            self.st[p as usize].last_line_blank = false;
            tmp = p;
        }

        if self.current != last_matched
            && container == last_matched
            && !self.blank
            && self.ty(self.current) == Ty::Paragraph
        {
            let n = self.first_nonspace - self.offset;
            self.advance_offset(line, n, false);
            self.add_line(line, line.len());
        } else {
            while self.current != last_matched {
                self.current = self.finalize(self.current);
            }
            match self.ty(container) {
                Ty::CodeBlock => self.add_line(line, line.len()),
                Ty::HtmlBlock => {
                    self.add_line(line, line.len());
                    let t = self.st[container as usize].html_type;
                    if (1..=5).contains(&t) && html_block_end(t, line, self.first_nonspace) {
                        container = self.finalize(container);
                    }
                }
                _ if self.blank => {}
                Ty::Paragraph | Ty::Heading => {
                    let mut end = line.len();
                    if self.ty(container) == Ty::Heading
                        && matches!(self.arena.kind(container), NodeKind::Heading(h) if !h.setext)
                    {
                        end = chop_trailing_hashtags(line);
                    }
                    let n = self.first_nonspace - self.offset;
                    self.advance_offset(line, n, false);
                    self.add_line(line, end);
                }
                _ => {
                    container = self.add_child(container, NodeKind::Paragraph);
                    let n = self.first_nonspace - self.offset;
                    self.advance_offset(line, n, false);
                    self.add_line(line, line.len());
                }
            }
            self.current = container;
        }
    }
}

fn remove_trailing_blank_lines(ln: &mut Vec<u8>) {
    let mut i = ln.len();
    while i > 0 {
        let c = ln[i - 1];
        if c != b' ' && c != b'\t' && !is_line_end(c) {
            break;
        }
        i -= 1;
    }
    if i == 0 {
        ln.clear();
        return;
    }
    // i is one past the last non-blank character; cut at the next line end.
    let mut j = i;
    while j < ln.len() {
        if is_line_end(ln[j]) {
            ln.truncate(j);
            return;
        }
        j += 1;
    }
}

/// Returns the end of the heading text: trailing whitespace removed, and a closing
/// sequence of `#` preceded by a space or tab removed (cmark `chop_trailing_hashtags`).
fn chop_trailing_hashtags(line: &[u8]) -> usize {
    let mut len = line.len();
    while len > 0 && is_ws(line[len - 1]) {
        len -= 1;
    }
    if len == 0 {
        return 0;
    }
    let orig = len - 1;
    let mut n = orig as isize;
    while n >= 0 && line[n as usize] == b'#' {
        n -= 1;
    }
    if n == orig as isize || n < 0 || !is_space_or_tab(line[n as usize]) {
        return len;
    }
    let mut i = n;
    while i >= 0 && line[i as usize] != b'#' {
        i -= 1;
    }
    if i < 0 {
        return len;
    }
    let mut l = n as usize;
    while l > 0 && is_ws(line[l - 1]) {
        l -= 1;
    }
    l
}

pub(crate) fn bytes_to_string(v: Vec<u8>) -> alloc::string::String {
    match alloc::string::String::from_utf8(v) {
        Ok(s) => s,
        Err(e) => alloc::string::String::from_utf8_lossy(e.as_bytes()).into_owned(),
    }
}
