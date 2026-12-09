//! `Contents/section0.xml`: the body.

use crate::header::{CharKey, Defs, FontSet, HAlign, Head, ParaKey, bf, st};
use crate::image::{Format, printed_size};
use crate::model::{Align, Block, Image, Inline, List, ParaAlign, Style, Table};
use crate::options::Options;
use crate::xml::{keep_char, push_text};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

/// Indent per list depth and per quote depth, HWPUNIT (20 pt).
pub(crate) const LIST_STEP: i32 = 2000;
pub(crate) const QUOTE_STEP: i32 = 2000;
/// Where an item's later blocks start, past the number (HWPUNIT).
pub(crate) const ITEM_TEXT: i32 = 2000;
/// Tab stops in code blocks.
pub(crate) const CODE_TAB: usize = 4;

pub(crate) const BLACK: u32 = 0x000000;
pub(crate) const LINK_BLUE: u32 = 0x0563C1;
pub(crate) const CODE_SHADE: u32 = 0xEDEDED;
/// Hangul's id for hyperlink fields (control `%hlk`).
const HYPERLINK_FIELD_ID: &str = "627600491";
/// Tables nested deeper than this inside cells are written as paragraphs
/// (one per row, cells separated by tabs).
pub const MAX_TABLE_DEPTH: u32 = 16;
/// Left and right cell margins (HWPUNIT).
pub const CELL_MARGIN: u32 = 510;
/// Height of a table row before Hangul lays it out (HWPUNIT).
pub const ROW_H: u32 = 282;
/// Placeholder text of a picture that is not in a format Hangul shows.
pub const NO_PICTURE: &str = "[그림]";

/// One picture of the package: `BinData/image<n>.<ext>`, manifest item
/// `image<n>` (n from 1, in order of first use; identical pictures share one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Media {
    pub format: Format,
    pub data: Vec<u8>,
}

/// The paragraph shape alignment of a model alignment.
pub(crate) fn h_align(a: ParaAlign) -> HAlign {
    match a {
        ParaAlign::Left => HAlign::Left,
        ParaAlign::Center => HAlign::Center,
        ParaAlign::Right => HAlign::Right,
        ParaAlign::Justify => HAlign::Justify,
        ParaAlign::Distribute => HAlign::Distribute,
    }
}

/// A run size as a character shape height: 1..=4096 pt.
pub fn char_height(size: u32) -> u32 {
    size.clamp(100, 409_600)
}

/// Bullets by list depth.
pub(crate) const BULLETS: [char; 6] = ['●', '○', '■', '□', '◆', '◇'];
pub(crate) const TASK_OPEN: char = '☐';
pub(crate) const TASK_DONE: char = '☑';

#[derive(Clone, Copy, Default)]
struct Ctx {
    /// Left indent from enclosing lists and quotes.
    left: i32,
    /// Quote depth.
    quote: u8,
    /// List depth for the next list.
    depth: u8,
    /// Inside a table cell of this inner width (HWPUNIT); 0 in the body.
    cell: u32,
}

impl Ctx {
    /// A body paragraph (takes a pending page break and the page settings),
    /// not one in a cell.
    fn body(self) -> bool {
        self.cell == 0
    }
}

pub(crate) struct Body<'a> {
    opts: &'a Options,
    pub defs: Defs,
    out: String,
    next_para_id: u32,
    next_obj_id: u32,
    sec_pr_pending: bool,
    page_break: bool,
    /// Model levels of the open headings, for numbered headings.
    open_headings: Vec<u8>,
    /// Plain text for the preview part.
    pub preview: String,
    /// Pictures, by `image<n>` number.
    pub media: Vec<Media>,
    /// Tables open around the current block.
    table_depth: u32,
}

/// Close the open headings at `level` or deeper, open this one, and return its
/// depth: `###`, `###`, `####`, `##` → 1, 1, 2, 1.
fn nest_heading(open: &mut Vec<u8>, level: u8) -> u8 {
    while open.last().is_some_and(|&l| l >= level) {
        open.pop();
    }
    open.push(level);
    open.len() as u8
}

/// Display width of text in table sizing (wide characters count 2).
pub(crate) fn display_width(s: &str) -> usize {
    s.chars()
        .map(|c| {
            let u = c as u32;
            if (0x1100..=0x115F).contains(&u)
                || (0x2E80..=0xA4CF).contains(&u)
                || (0xAC00..=0xD7A3).contains(&u)
                || (0xF900..=0xFAFF).contains(&u)
                || (0xFE30..=0xFE4F).contains(&u)
                || (0xFF00..=0xFF60).contains(&u)
                || (0xFFE0..=0xFFE6).contains(&u)
                || u >= 0x1F300
            {
                2
            } else {
                1
            }
        })
        .sum()
}

/// Plain text of inlines (tabs and breaks as characters).
pub(crate) fn plain(inl: &[Inline]) -> String {
    let mut s = String::new();
    for i in inl {
        match i {
            Inline::Text { text, .. } => s.push_str(text),
            Inline::Break => s.push('\n'),
        }
    }
    s
}

/// Expand tabs to spaces at multiples of [`CODE_TAB`] columns.
pub(crate) fn expand_tabs(line: &str) -> String {
    let mut s = String::new();
    let mut col = 0;
    for c in line.chars() {
        if c == '\t' {
            let n = CODE_TAB - col % CODE_TAB;
            for _ in 0..n {
                s.push(' ');
            }
            col += n;
        } else {
            s.push(c);
            col += 1;
        }
    }
    s
}

/// Lines of a code block: split at `\n`, characters XML cannot carry (and `\r`)
/// dropped, tabs expanded, one final empty line dropped.
pub(crate) fn code_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> =
        text.split('\n').map(|l| expand_tabs(&l.chars().filter(|&c| keep_char(c)).collect::<String>())).collect();
    if lines.len() > 1 && lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
}

/// Where a link points, made safe for Hangul's command string: `\` and `|` are
/// percent-encoded (Hangul uses them for escapes and tool tips).
pub(crate) fn link_target(url: &str) -> String {
    let mut s = String::new();
    for c in url.chars().filter(|&c| keep_char(c) && c != '\n' && c != '\t') {
        match c {
            '\\' => s.push_str("%5C"),
            '|' => s.push_str("%7C"),
            c => s.push(c),
        }
    }
    s
}

/// The address after a case-insensitive `mailto:`.
pub(crate) fn strip_mailto(url: &str) -> Option<&str> {
    match url.get(..7) {
        Some(p) if p.eq_ignore_ascii_case("mailto:") => Some(&url[7..]),
        _ => None,
    }
}

/// The ` (address)` shown after a link, if any: none for bookmarks, or when the
/// text already is the address (`mailto:` ignored).
pub(crate) fn link_suffix(text: &str, url: &str) -> Option<String> {
    if url.is_empty() || url.starts_with('#') {
        return None;
    }
    let bare = strip_mailto(url).unwrap_or(url);
    let t = text.trim();
    if t == url || t == bare {
        return None;
    }
    let mut s = String::from(" (");
    s.push_str(bare);
    s.push(')');
    Some(s)
}

impl<'a> Body<'a> {
    pub fn new(opts: &'a Options) -> Body<'a> {
        Body {
            opts,
            defs: Defs::new(opts),
            out: String::with_capacity(65536),
            next_para_id: 0,
            next_obj_id: 1,
            sec_pr_pending: true,
            page_break: false,
            open_headings: Vec::new(),
            preview: String::new(),
            media: Vec::new(),
            table_depth: 0,
        }
    }

    pub fn finish(mut self, blocks: &[Block]) -> (String, Defs, String, crate::header::StyleRefs, Vec<Media>) {
        let ctx = Ctx::default();
        self.blocks(blocks, ctx);
        if self.sec_pr_pending || self.page_break {
            // An empty document still needs the paragraph that holds the page settings.
            let (p, c) = self.body_shapes(ctx, false);
            self.paragraph(st::BODY, p, c, &[], TextMode::Normal, true);
        }
        let refs = self.style_refs();
        let mut xml = String::with_capacity(self.out.len() + 4096);
        xml.push_str(crate::header::XML_DECL);
        xml.push_str("<hs:sec");
        xml.push_str(crate::header::NAMESPACES);
        xml.push('>');
        xml.push_str(&self.out);
        xml.push_str("</hs:sec>");
        (xml, self.defs, self.preview, refs, self.media)
    }

    fn base_char(&self, font: FontSet, size: u32) -> CharKey {
        CharKey {
            font,
            size,
            color: BLACK,
            shade: None,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            sup: false,
            sub: false,
        }
    }

    /// Indents stop growing at half the text width.
    fn max_left(&self) -> i32 {
        (self.opts.page.text_width() / 2) as i32
    }

    fn base_para(&self, ctx: Ctx) -> ParaKey {
        ParaKey {
            align: HAlign::Justify,
            head: Head::None,
            left: ctx.left.min(self.max_left()),
            indent: 0,
            prev: 0,
            next: (self.opts.body_size * 6 / 10) as i32,
            line: self.opts.line_spacing,
            border: bf::NONE,
            offsets: [0; 4],
            connect: false,
            keep_next: false,
            break_latin: false,
        }
    }

    fn body_shapes(&mut self, ctx: Ctx, quote: bool) -> (u32, CharKey) {
        let mut p = self.base_para(ctx);
        if quote {
            p.border = bf::QUOTE;
            p.offsets = [800, 0, 0, 0];
            p.connect = true;
        }
        let c = self.base_char(FontSet::Body, self.opts.body_size);
        (self.defs.para_id(p), c)
    }

    fn blocks(&mut self, blocks: &[Block], ctx: Ctx) {
        for b in blocks {
            self.block(b, ctx);
        }
    }

    fn block(&mut self, b: &Block, ctx: Ctx) {
        match b {
            Block::Heading { level, content } => {
                let mut level = (*level).clamp(1, 6);
                if self.opts.heading_numbers {
                    // No numbered heading under an invisible parent: the level is
                    // the heading's depth among the open headings.
                    level = nest_heading(&mut self.open_headings, level);
                }
                let size = self.opts.heading_size(level);
                let mut p = self.base_para(ctx);
                p.align = HAlign::Left;
                p.head = Head::Outline(level - 1);
                p.prev = (size * 8 / 10) as i32;
                p.next = (size * 4 / 10) as i32;
                p.keep_next = true;
                let pid = self.defs.para_id(p);
                let mut c = self.base_char(FontSet::Heading, size);
                c.bold = true;
                self.paragraph(st::OUTLINE1 + level as u16 - 1, pid, c, content, TextMode::Normal, ctx.body());
            }
            Block::Paragraph(content) => {
                let quote = ctx.quote > 0;
                let (pid, c) = self.body_shapes(ctx, quote);
                let style = if quote { st::QUOTE } else { st::BODY };
                self.paragraph(style, pid, c, content, TextMode::Normal, ctx.body());
            }
            Block::Aligned { align, content } => {
                let quote = ctx.quote > 0;
                let mut p = self.base_para(ctx);
                if quote {
                    p.border = bf::QUOTE;
                    p.offsets = [800, 0, 0, 0];
                    p.connect = true;
                }
                p.align = h_align(*align);
                let pid = self.defs.para_id(p);
                let c = self.base_char(FontSet::Body, self.opts.body_size);
                let style = if quote { st::QUOTE } else { st::BODY };
                self.paragraph(style, pid, c, content, TextMode::Normal, ctx.body());
            }
            Block::Image(im) => self.image(im, ctx),
            Block::List(l) => self.list(l, ctx),
            Block::Table(t) => self.table(t, ctx),
            Block::Quote(inner) => {
                let c = Ctx { left: ctx.left + QUOTE_STEP, quote: ctx.quote.saturating_add(1), ..ctx };
                self.blocks(inner, c);
            }
            Block::Code { text, .. } => {
                let pid = self.code_para(ctx);
                let c = self.base_char(FontSet::Code, self.opts.body_size * 9 / 10);
                for line in code_lines(text) {
                    let inl = [Inline::Text { text: line, style: Style::default() }];
                    self.paragraph(st::CODE, pid, c.clone(), &inl, TextMode::Code, ctx.body());
                }
            }
            Block::Rule => {
                let mut p = self.base_para(ctx);
                p.border = bf::RULE;
                p.offsets = [0, 0, 0, 300];
                let pid = self.defs.para_id(p);
                let c = self.base_char(FontSet::Body, self.opts.body_size);
                self.paragraph(st::BODY, pid, c, &[], TextMode::Normal, ctx.body());
            }
            // a page break inside a cell has no place to go
            Block::PageBreak => self.page_break |= ctx.body(),
        }
    }

    /// A picture treated as a character, in a paragraph of its own; a
    /// paragraph with its description when the data is not a picture.
    fn image(&mut self, im: &Image, ctx: Ctx) {
        let quote = ctx.quote > 0;
        let (pid, c) = self.body_shapes(ctx, quote);
        let style = if quote { st::QUOTE } else { st::BODY };
        let Some(format) = Format::sniff(&im.data) else {
            let text = if im.alt.trim().is_empty() { NO_PICTURE } else { im.alt.as_str() };
            self.paragraph(style, pid, c, &[Inline::text(text)], TextMode::Normal, ctx.body());
            return;
        };
        let room = if ctx.cell > 0 { ctx.cell } else { self.opts.page.text_width() };
        let room = room.saturating_sub(ctx.left.clamp(0, self.max_left()) as u32).max(2835);
        let (w, h) = printed_size(&im.data, im.width, im.height, room);
        let n = match self.media.iter().position(|m| m.format == format && m.data == im.data) {
            Some(k) => k + 1,
            None => {
                self.media.push(Media { format, data: im.data.clone() });
                self.media.len()
            }
        };
        let body = ctx.body();
        self.open_para(style, pid, body);
        let cid = self.defs.char_id(c);
        if body && self.sec_pr_pending {
            let _ = write!(self.out, r#"<hp:run charPrIDRef="{cid}">"#);
            self.sec_pr_if_first();
            self.out.push_str("</hp:run>");
        }
        let id = self.obj_id();
        let _ = write!(
            self.out,
            concat!(
                r#"<hp:run charPrIDRef="{cid}"><hp:pic id="{id}" zOrder="{id}" numberingType="PICTURE" textWrap="TOP_AND_BOTTOM""#,
                r#" textFlow="BOTH_SIDES" lock="0" dropcapstyle="None" href="" groupLevel="0" instid="{id}" reverse="0">"#,
                r#"<hp:offset x="0" y="0"/><hp:orgSz width="{w}" height="{h}"/><hp:curSz width="{w}" height="{h}"/>"#,
                r#"<hp:flip horizontal="0" vertical="0"/><hp:rotationInfo angle="0" centerX="{cx}" centerY="{cy}" rotateimage="1"/>"#,
                r#"<hp:renderingInfo><hc:transMatrix e1="1" e2="0" e3="0" e4="0" e5="1" e6="0"/>"#,
                r#"<hc:scaMatrix e1="1" e2="0" e3="0" e4="0" e5="1" e6="0"/><hc:rotMatrix e1="1" e2="0" e3="0" e4="0" e5="1" e6="0"/></hp:renderingInfo>"#,
                r#"<hp:imgRect><hc:pt0 x="0" y="0"/><hc:pt1 x="{w}" y="0"/><hc:pt2 x="{w}" y="{h}"/><hc:pt3 x="0" y="{h}"/></hp:imgRect>"#,
                r#"<hp:imgClip left="0" right="{w}" top="0" bottom="{h}"/><hp:inMargin left="0" right="0" top="0" bottom="0"/>"#,
                r#"<hp:imgDim dimwidth="{w}" dimheight="{h}"/><hc:img binaryItemIDRef="image{n}" bright="0" contrast="0" effect="REAL_PIC" alpha="0"/>"#,
                r#"<hp:effects/><hp:sz width="{w}" widthRelTo="ABSOLUTE" height="{h}" heightRelTo="ABSOLUTE" protect="0"/>"#,
                r#"<hp:pos treatAsChar="1" affectLSpacing="0" flowWithText="1" allowOverlap="0" holdAnchorAndSO="0" vertRelTo="PARA""#,
                r#" horzRelTo="PARA" vertAlign="TOP" horzAlign="LEFT" vertOffset="0" horzOffset="0"/>"#,
                r#"<hp:outMargin left="0" right="0" top="0" bottom="0"/>"#
            ),
            cid = cid,
            id = id,
            w = w,
            h = h,
            cx = w / 2,
            cy = h / 2,
            n = n
        );
        let alt: String = im.alt.chars().filter(|&c| keep_char(c)).collect();
        if alt.is_empty() {
            self.out.push_str("<hp:shapeComment/>");
        } else {
            self.out.push_str("<hp:shapeComment>");
            push_text(&mut self.out, &alt);
            self.out.push_str("</hp:shapeComment>");
        }
        self.out.push_str("</hp:pic><hp:t/></hp:run></hp:p>");
        if body {
            self.preview_sep("\r\n");
        }
    }

    fn list(&mut self, l: &List, ctx: Ctx) {
        if l.items.is_empty() {
            return;
        }
        let depth = ctx.depth.min(9);
        let num =
            if l.ordered { Some(self.defs.list_numbering(depth + 1, l.start, self.opts.list_numbers)) } else { None };
        for item in &l.items {
            let head = match num {
                Some(n) => Head::Number(n, depth),
                None => {
                    let ch = match item.checked {
                        Some(true) => TASK_DONE,
                        Some(false) => TASK_OPEN,
                        None => BULLETS[depth as usize % BULLETS.len()],
                    };
                    Head::Bullet(self.defs.bullet(ch), depth)
                }
            };
            let mut p = self.base_para(ctx);
            p.head = head;
            p.next = 300;
            let pid = self.defs.para_id(p);
            let c = self.base_char(FontSet::Body, self.opts.body_size);
            let (first, rest): (&[Inline], &[Block]) = match item.blocks.first() {
                Some(Block::Paragraph(inl)) => (inl, &item.blocks[1..]),
                _ => (&[], &item.blocks[..]),
            };
            self.paragraph(st::BODY, pid, c, first, TextMode::Normal, ctx.body());
            let inner = Ctx { left: ctx.left + ITEM_TEXT, depth: depth + 1, ..ctx };
            for b in rest {
                match b {
                    Block::List(sub) => {
                        let c2 = Ctx { left: ctx.left + LIST_STEP, depth: depth + 1, ..ctx };
                        self.list(sub, c2);
                    }
                    other => self.block(other, inner),
                }
            }
        }
    }

    fn table(&mut self, t: &Table, ctx: Ctx) {
        let cols = table_cols(t);
        let nrows = t.rows.len() + usize::from(t.header.is_some());
        if cols == 0 || nrows == 0 {
            return;
        }
        if self.table_depth >= MAX_TABLE_DEPTH {
            self.flat_table(t, ctx);
            return;
        }
        let body = ctx.body();
        let left = ctx.left.min(self.max_left());
        let room = if ctx.cell > 0 { ctx.cell } else { self.opts.page.text_width() };
        let avail = (room as i32 - left).max(cols as i32 * 600) as u32;
        let widths = column_widths(t, cols, avail);
        let total: u32 = widths.iter().sum();
        // holder paragraph
        let mut hp = self.base_para(ctx);
        hp.align = HAlign::Left;
        let hpid = self.defs.para_id(hp);
        let hc = self.base_char(FontSet::Body, self.opts.body_size);
        let hcid = self.defs.char_id(hc);
        self.open_para(st::NORMAL, hpid, body);
        let _ = write!(self.out, r#"<hp:run charPrIDRef="{hcid}">"#);
        if body {
            self.sec_pr_if_first();
        }
        let tid = self.obj_id();
        let _ = write!(
            self.out,
            concat!(
                r#"<hp:tbl id="{}" zOrder="0" numberingType="TABLE" textWrap="TOP_AND_BOTTOM" textFlow="BOTH_SIDES" lock="0""#,
                r#" dropcapstyle="None" pageBreak="CELL" repeatHeader="{}" rowCnt="{}" colCnt="{}" cellSpacing="0" borderFillIDRef="{}" noAdjust="0">"#,
                r#"<hp:sz width="{}" widthRelTo="ABSOLUTE" height="{}" heightRelTo="ABSOLUTE" protect="0"/>"#,
                r#"<hp:pos treatAsChar="0" affectLSpacing="0" flowWithText="1" allowOverlap="0" holdAnchorAndSO="0" vertRelTo="PARA""#,
                r#" horzRelTo="COLUMN" vertAlign="TOP" horzAlign="LEFT" vertOffset="0" horzOffset="{}"/>"#,
                r#"<hp:outMargin left="0" right="0" top="0" bottom="0"/><hp:inMargin left="510" right="510" top="141" bottom="141"/>"#
            ),
            tid,
            u8::from(t.header.is_some()),
            nrows,
            cols,
            bf::CELL,
            total,
            ROW_H * nrows as u32,
            left.max(0),
        );
        let g = grid(t, nrows, cols);
        let empty: Vec<Inline> = Vec::new();
        let rows = t.header.iter().map(|h| (true, h)).chain(t.rows.iter().map(|row| (false, row)));
        self.table_depth += 1;
        for (r, (is_head, row)) in rows.enumerate() {
            self.out.push_str("<hp:tr>");
            for (ci, slot) in g[r].iter().enumerate() {
                // a merged cell is written once, at its top-left place
                let Slot::Cell { rows: span_rows, cols: span_cols } = *slot else { continue };
                let w: u32 = widths[ci..ci + span_cols as usize].iter().sum();
                let _ = write!(
                    self.out,
                    r#"<hp:tc name="" header="{}" hasMargin="0" protect="0" editable="0" dirty="0" borderFillIDRef="{}">"#,
                    u8::from(is_head),
                    if is_head { bf::HEAD_CELL } else { bf::CELL }
                );
                self.out.push_str(concat!(
                    r#"<hp:subList id="" textDirection="HORIZONTAL" lineWrap="BREAK" vertAlign="CENTER" linkListIDRef="0""#,
                    r#" linkListNextIDRef="0" textWidth="0" textHeight="0" hasTextRef="0" hasNumRef="0">"#
                ));
                match block_cell(t, r, ci) {
                    Some(blocks) => {
                        let inner = Ctx { left: 0, quote: 0, depth: 0, cell: w.saturating_sub(2 * CELL_MARGIN).max(1000) };
                        let at = self.out.len();
                        self.blocks(blocks, inner);
                        if self.out.len() == at {
                            // a cell holds at least one paragraph
                            let (pid, c) = self.body_shapes(inner, false);
                            self.paragraph(st::BODY, pid, c, &[], TextMode::Normal, false);
                        }
                    }
                    None => {
                        let mut p = self.base_para(Ctx::default());
                        p.align = match t.align.get(ci).copied().unwrap_or_default() {
                            Align::Center => HAlign::Center,
                            Align::Right => HAlign::Right,
                            Align::Left | Align::None => HAlign::Left,
                        };
                        p.next = 0;
                        p.line = self.opts.line_spacing.min(130);
                        let pid = self.defs.para_id(p);
                        let mut c = self.base_char(FontSet::Body, self.opts.body_size);
                        c.bold = is_head;
                        self.paragraph(st::NORMAL, pid, c, row.get(ci).unwrap_or(&empty), TextMode::Normal, false);
                    }
                }
                let _ = write!(
                    self.out,
                    concat!(
                        r#"</hp:subList><hp:cellAddr colAddr="{}" rowAddr="{}"/><hp:cellSpan colSpan="{}" rowSpan="{}"/>"#,
                        r#"<hp:cellSz width="{}" height="{}"/><hp:cellMargin left="510" right="510" top="141" bottom="141"/></hp:tc>"#
                    ),
                    ci,
                    r,
                    span_cols,
                    span_rows,
                    w,
                    ROW_H * span_rows
                );
                self.preview_sep(if ci + span_cols as usize == cols { "\r\n" } else { "\t" });
            }
            self.out.push_str("</hp:tr>");
        }
        self.table_depth -= 1;
        self.out.push_str("</hp:tbl></hp:run></hp:p>");
    }

    /// A table too deeply nested: one paragraph per row, cells separated by
    /// tabs (block cells by their text).
    fn flat_table(&mut self, t: &Table, ctx: Ctx) {
        let cols = table_cols(t);
        let empty: Vec<Inline> = Vec::new();
        for (ri, row) in t.header.iter().chain(t.rows.iter()).enumerate() {
            let mut content: Vec<Inline> = Vec::new();
            for ci in 0..cols {
                if ci > 0 {
                    content.push(Inline::text("\t"));
                }
                match block_cell(t, ri, ci) {
                    Some(b) => content.push(Inline::text(&blocks_plain(b))),
                    None => content.extend(row.get(ci).unwrap_or(&empty).iter().cloned()),
                }
            }
            self.block(&Block::Paragraph(content), ctx);
        }
    }

    /// Shapes of every style, interned after the body.
    pub fn style_refs(&mut self) -> crate::header::StyleRefs {
        let ctx = Ctx::default();
        let (normal, body) = self.body_shapes(ctx, false);
        let body_c = self.defs.char_id(body.clone());
        let mut small = body.clone();
        small.size = self.opts.body_size * 9 / 10;
        let small_c = self.defs.char_id(small);
        let mut builtin = [(normal, body_c); 23];
        for l in 1..=10u8 {
            let size = self.opts.heading_size(l);
            let mut p = self.base_para(ctx);
            p.align = HAlign::Left;
            p.head = Head::Outline(l - 1);
            p.prev = (size * 8 / 10) as i32;
            p.next = (size * 4 / 10) as i32;
            p.keep_next = true;
            let mut c = self.base_char(FontSet::Heading, size);
            c.bold = true;
            builtin[1 + l as usize] = (self.defs.para_id(p), self.defs.char_id(c));
        }
        for b in &mut builtin[14..=17] {
            *b = (normal, small_c);
        }
        builtin[18] = (normal, builtin[2].1);
        let qctx = Ctx { left: QUOTE_STEP, quote: 1, depth: 0, cell: 0 };
        let (qp, qc) = self.body_shapes(qctx, true);
        let quote = (qp, self.defs.char_id(qc));
        let code = (self.code_para(ctx), {
            let c = self.base_char(FontSet::Code, self.opts.body_size * 9 / 10);
            self.defs.char_id(c)
        });
        crate::header::StyleRefs { builtin, quote, code }
    }

    fn code_para(&mut self, ctx: Ctx) -> u32 {
        let mut p = self.base_para(ctx);
        p.align = HAlign::Left;
        p.left = ctx.left.min(self.max_left()) + 600;
        p.next = 0;
        p.line = 130;
        p.border = bf::CODE;
        p.offsets = [400, 400, 300, 300];
        p.connect = true;
        p.break_latin = true;
        self.defs.para_id(p)
    }

    fn obj_id(&mut self) -> u32 {
        let id = self.next_obj_id;
        self.next_obj_id += 1;
        id
    }

    fn open_para(&mut self, style: u16, para: u32, body: bool) {
        let id = self.next_para_id;
        self.next_para_id += 1;
        let pb = body && core::mem::take(&mut self.page_break);
        let _ = write!(
            self.out,
            r#"<hp:p id="{id}" paraPrIDRef="{para}" styleIDRef="{style}" pageBreak="{}" columnBreak="0" merged="0">"#,
            u8::from(pb)
        );
    }

    /// The page settings go in the first run of the first paragraph.
    fn sec_pr_if_first(&mut self) {
        if !core::mem::take(&mut self.sec_pr_pending) {
            return;
        }
        let pg = self.opts.page;
        let _ = write!(
            self.out,
            concat!(
                r#"<hp:secPr id="" textDirection="HORIZONTAL" spaceColumns="1134" tabStop="8000" tabStopVal="4000" tabStopUnit="HWPUNIT""#,
                r#" outlineShapeIDRef="1" memoShapeIDRef="0" textVerticalWidthHead="0" masterPageCnt="0">"#,
                r#"<hp:grid lineGrid="0" charGrid="0" wonggojiFormat="0"/><hp:startNum pageStartsOn="BOTH" page="0" pic="0" tbl="0" equation="0"/>"#,
                r#"<hp:visibility hideFirstHeader="0" hideFirstFooter="0" hideFirstMasterPage="0" border="SHOW_ALL" fill="SHOW_ALL""#,
                r#" hideFirstPageNum="0" hideFirstEmptyLine="0" showLineNumber="0"/>"#,
                r#"<hp:lineNumberShape restartType="0" countBy="0" distance="0" startNumber="0"/>"#,
                r#"<hp:pagePr landscape="{}" width="{}" height="{}" gutterType="LEFT_ONLY">"#,
                r#"<hp:margin header="{}" footer="{}" gutter="0" left="{}" right="{}" top="{}" bottom="{}"/></hp:pagePr>"#,
                r##"<hp:footNotePr><hp:autoNumFormat type="DIGIT" userChar="" prefixChar="" suffixChar=")" supscript="0"/>"##,
                r##"<hp:noteLine length="-1" type="SOLID" width="0.12 mm" color="#000000"/>"##,
                r#"<hp:noteSpacing betweenNotes="283" belowLine="567" aboveLine="850"/><hp:numbering type="CONTINUOUS" newNum="1"/>"#,
                r#"<hp:placement place="EACH_COLUMN" beneathText="0"/></hp:footNotePr>"#,
                r##"<hp:endNotePr><hp:autoNumFormat type="DIGIT" userChar="" prefixChar="" suffixChar=")" supscript="0"/>"##,
                r##"<hp:noteLine length="14692344" type="SOLID" width="0.12 mm" color="#000000"/>"##,
                r#"<hp:noteSpacing betweenNotes="0" belowLine="567" aboveLine="850"/><hp:numbering type="CONTINUOUS" newNum="1"/>"#,
                r#"<hp:placement place="END_OF_DOCUMENT" beneathText="0"/></hp:endNotePr>"#,
                r#"{}</hp:secPr>"#,
                r#"<hp:ctrl><hp:colPr id="" type="NEWSPAPER" layout="LEFT" colCount="1" sameSz="1" sameGap="0"/></hp:ctrl>"#
            ),
            if pg.landscape { "NARROWLY" } else { "WIDELY" },
            pg.width,
            pg.height,
            pg.header,
            pg.footer,
            pg.left,
            pg.right,
            pg.top,
            pg.bottom,
            PAGE_BORDERS,
        );
    }

    fn preview_sep(&mut self, s: &str) {
        if self.preview.len() < PREVIEW_MAX {
            self.preview.push_str(s);
        }
    }

    fn preview_text(&mut self, s: &str) {
        for c in s.chars() {
            if self.preview.len() >= PREVIEW_MAX {
                return;
            }
            match c {
                '\n' => self.preview.push_str("\r\n"),
                c if keep_char(c) => self.preview.push(c),
                _ => {}
            }
        }
    }

    /// One paragraph. `body`: a body paragraph (takes a pending page break and
    /// the page settings); `false` inside table cells.
    fn paragraph(&mut self, style: u16, para: u32, base: CharKey, content: &[Inline], mode: TextMode, body: bool) {
        self.open_para(style, para, body);
        let base_id = self.defs.char_id(base.clone());
        if body && self.sec_pr_pending {
            let _ = write!(self.out, r#"<hp:run charPrIDRef="{base_id}">"#);
            self.sec_pr_if_first();
            self.out.push_str("</hp:run>");
        }
        let mut runs = RunWriter { open: None };
        let mut wrote = false;
        let mut i = 0;
        while i < content.len() {
            let link = match &content[i] {
                Inline::Text { style, .. } => style.link.clone(),
                Inline::Break => None,
            };
            let mut j = i + 1;
            while j < content.len() {
                let l = match &content[j] {
                    Inline::Text { style, .. } => style.link.clone(),
                    Inline::Break => link.clone(), // a break stays inside the link it is in
                };
                if l != link {
                    break;
                }
                j += 1;
            }
            let group = &content[i..j];
            match &link {
                Some(url) => {
                    let target = link_target(url);
                    runs.close(&mut self.out);
                    let fid = self.obj_id();
                    let link_char = {
                        let mut k = base.clone();
                        k.color = LINK_BLUE;
                        k.underline = true;
                        self.defs.char_id(k)
                    };
                    let _ = write!(
                        self.out,
                        r#"<hp:run charPrIDRef="{base_id}"><hp:ctrl><hp:fieldBegin id="{fid}" type="HYPERLINK" name="""#
                    );
                    let _ = write!(self.out, r#" editable="0" dirty="0" zorder="-1" fieldid="{HYPERLINK_FIELD_ID}">"#);
                    hyperlink_parameters(&mut self.out, &target);
                    self.out.push_str("</hp:fieldBegin></hp:ctrl></hp:run>");
                    for inl in group {
                        wrote |= self.inline(&mut runs, &base, inl, mode, Some(LINK_BLUE));
                    }
                    runs.close(&mut self.out);
                    let _ = write!(
                        self.out,
                        r#"<hp:run charPrIDRef="{link_char}"><hp:ctrl><hp:fieldEnd beginIDRef="{fid}" fieldid="{HYPERLINK_FIELD_ID}"/></hp:ctrl></hp:run>"#
                    );
                    if self.opts.link_urls
                        && let Some(sfx) = link_suffix(&plain(group), &target)
                    {
                        let inl = Inline::Text { text: sfx, style: Style::default() };
                        wrote |= self.inline(&mut runs, &base, &inl, mode, None);
                    }
                }
                None => {
                    for inl in group {
                        wrote |= self.inline(&mut runs, &base, inl, mode, None);
                    }
                }
            }
            i = j;
        }
        runs.close(&mut self.out);
        if !wrote {
            let _ = write!(self.out, r#"<hp:run charPrIDRef="{base_id}"><hp:t/></hp:run>"#);
        }
        self.out.push_str("</hp:p>");
        if body {
            self.preview_sep("\r\n");
        }
    }

    /// Write one inline into the open run (or a new one). Returns whether
    /// anything visible was written.
    fn inline(
        &mut self,
        runs: &mut RunWriter,
        base: &CharKey,
        inl: &Inline,
        mode: TextMode,
        link: Option<u32>,
    ) -> bool {
        let (text, style): (&str, Option<&Style>) = match inl {
            Inline::Text { text, style } => (text.as_str(), Some(style)),
            Inline::Break => ("\n", None),
        };
        let mut k = base.clone();
        if let Some(s) = style {
            k.bold |= s.bold;
            k.italic |= s.italic;
            k.underline |= s.underline;
            k.strike |= s.strike;
            k.sup = s.superscript;
            k.sub = s.subscript && !s.superscript;
            if s.code && mode == TextMode::Normal {
                k.font = FontSet::Code;
                k.shade = Some(CODE_SHADE);
            }
            if !crate::header::face(&s.font).is_empty() {
                k.font = self.defs.named_font(&s.font);
            }
            if s.size > 0 {
                k.size = char_height(s.size);
            }
        }
        if let Some(color) = link {
            k.color = color;
            k.underline = true;
        }
        let mut any = false;
        let cid = if style.is_none() {
            // a break keeps the current run's shape
            runs.open.unwrap_or_else(|| self.defs.char_id(k))
        } else {
            self.defs.char_id(k)
        };
        for c in text.chars() {
            if !keep_char(c) {
                continue;
            }
            runs.ensure(&mut self.out, cid);
            match c {
                '&' => self.out.push_str("&amp;"),
                '<' => self.out.push_str("&lt;"),
                '>' => self.out.push_str("&gt;"),
                '\n' => self.out.push_str("<hp:lineBreak/>"),
                '\t' => self.out.push_str(r#"<hp:tab width="4000" leader="0" type="1"/>"#),
                c => self.out.push(c),
            }
            any = true;
        }
        if any {
            self.preview_text(text);
        }
        any
    }
}

const PREVIEW_MAX: usize = 1024;

const PAGE_BORDERS: &str = concat!(
    r#"<hp:pageBorderFill type="BOTH" borderFillIDRef="1" textBorder="PAPER" headerInside="0" footerInside="0" fillArea="PAPER">"#,
    r#"<hp:offset left="1417" right="1417" top="1417" bottom="1417"/></hp:pageBorderFill>"#,
    r#"<hp:pageBorderFill type="EVEN" borderFillIDRef="1" textBorder="PAPER" headerInside="0" footerInside="0" fillArea="PAPER">"#,
    r#"<hp:offset left="1417" right="1417" top="1417" bottom="1417"/></hp:pageBorderFill>"#,
    r#"<hp:pageBorderFill type="ODD" borderFillIDRef="1" textBorder="PAPER" headerInside="0" footerInside="0" fillArea="PAPER">"#,
    r#"<hp:offset left="1417" right="1417" top="1417" bottom="1417"/></hp:pageBorderFill>"#
);

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextMode {
    Normal,
    Code,
}

/// Keeps one `<hp:run><hp:t>` open while the character shape stays the same.
struct RunWriter {
    open: Option<u32>,
}

impl RunWriter {
    fn ensure(&mut self, out: &mut String, cid: u32) {
        if self.open == Some(cid) {
            return;
        }
        self.close(out);
        let _ = write!(out, r#"<hp:run charPrIDRef="{cid}"><hp:t>"#);
        self.open = Some(cid);
    }
    fn close(&mut self, out: &mut String) {
        if self.open.take().is_some() {
            out.push_str("</hp:t></hp:run>");
        }
    }
}

/// `hp:parameters` of a hyperlink field, in Hangul's order (python-hwpx 7.3.1
/// `hyperlink_form`): `Command` holds the target with `: ? ; #` escaped and a
/// kind tail, `Path` the plain address.
fn hyperlink_parameters(out: &mut String, url: &str) {
    let esc = |s: &str| {
        let mut e = String::new();
        for c in s.chars() {
            if matches!(c, ':' | '?' | ';' | '#') {
                e.push('\\');
            }
            e.push(c);
        }
        e
    };
    let (command, path, category) = if let Some(mark) = url.strip_prefix('#') {
        (alloc::format!("?{};0;0;0;", esc(mark)), None, "HWPHYPERLINK_TYPE_HWP")
    } else if strip_mailto(url).is_some() {
        (alloc::format!("{url};2;0;0"), Some(url), "HWPHYPERLINK_TYPE_EMAIL")
    } else {
        (alloc::format!("{};1;0;0;", esc(url)), Some(url), "HWPHYPERLINK_TYPE_URL")
    };
    let cnt = if path.is_some() { 6 } else { 5 };
    let _ = write!(out, r#"<hp:parameters cnt="{cnt}" name="">"#);
    out.push_str(r#"<hp:integerParam name="Prop">0</hp:integerParam><hp:stringParam name="Command">"#);
    push_text(out, &command);
    out.push_str("</hp:stringParam>");
    if let Some(p) = path {
        out.push_str(r#"<hp:stringParam name="Path">"#);
        push_text(out, p);
        out.push_str("</hp:stringParam>");
    }
    out.push_str(r#"<hp:stringParam name="Category">"#);
    out.push_str(category);
    out.push_str(concat!(
        r#"</hp:stringParam><hp:stringParam name="TargetType">HWPHYPERLINK_TARGET_BOOKMARK</hp:stringParam>"#,
        r#"<hp:stringParam name="DocOpenType">HWPHYPERLINK_JUMP_CURRENTTAB</hp:stringParam></hp:parameters>"#
    ));
}
/// Column count of a table.
pub(crate) fn table_cols(t: &Table) -> usize {
    let mut n = t.align.len();
    if let Some(h) = &t.header {
        n = n.max(h.len());
    }
    for r in &t.rows {
        n = n.max(r.len());
    }
    let nrows = t.rows.len() + usize::from(t.header.is_some());
    for c in &t.cells {
        if (c.row as usize) < nrows {
            n = n.max(c.col as usize + 1);
        }
    }
    n
}

/// What sits at one place of a table's grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    /// A cell's top-left place; the cell covers `rows` × `cols` places.
    Cell { rows: u32, cols: u32 },
    /// A place covered by the merged cell whose top-left place is (`row`, `col`).
    Covered { row: u32, col: u32 },
}

const SINGLE: Slot = Slot::Cell { rows: 1, cols: 1 };

/// The grid of a table with `nrows` rows and `cols` columns, its spans
/// applied: a span is cut at the table's edge; one that overlaps an earlier
/// span, or covers a single place, is ignored.
pub(crate) fn grid(t: &Table, nrows: usize, cols: usize) -> Vec<Vec<Slot>> {
    let mut g = alloc::vec![alloc::vec![SINGLE; cols]; nrows];
    for s in &t.spans {
        let (r, c) = (s.row as usize, s.col as usize);
        if r >= nrows || c >= cols || s.rows == 0 || s.cols == 0 {
            continue;
        }
        let rows = (s.rows as usize).min(nrows - r);
        let cs = (s.cols as usize).min(cols - c);
        if rows == 1 && cs == 1 {
            continue;
        }
        if !(r..r + rows).all(|i| g[i][c..c + cs].iter().all(|&x| x == SINGLE)) {
            continue;
        }
        for row in &mut g[r..r + rows] {
            for x in &mut row[c..c + cs] {
                *x = Slot::Covered { row: r as u32, col: c as u32 };
            }
        }
        g[r][c] = Slot::Cell { rows: rows as u32, cols: cs as u32 };
    }
    g
}

/// The blocks of the block cell at (`row`, `col`), if it is one (the last
/// entry for the cell wins).
pub(crate) fn block_cell(t: &Table, row: usize, col: usize) -> Option<&[Block]> {
    t.cells.iter().rev().find(|c| c.row as usize == row && c.col as usize == col).map(|c| &c.blocks[..])
}

/// Widest line of some blocks, for column sizing (nested tables and pictures
/// count as wide).
fn blocks_width(blocks: &[Block]) -> u32 {
    let mut w = 0;
    for b in blocks {
        let x = match b {
            Block::Heading { content, .. } | Block::Paragraph(content) | Block::Aligned { content, .. } => {
                plain(content).split('\n').map(display_width).max().unwrap_or(0) as u32
            }
            Block::Code { text, .. } => text.split('\n').map(display_width).max().unwrap_or(0) as u32,
            Block::List(l) => l.items.iter().map(|i| blocks_width(&i.blocks) + 4).max().unwrap_or(0),
            Block::Quote(inner) => blocks_width(inner) + 4,
            Block::Table(_) | Block::Image(_) => 40,
            Block::Rule | Block::PageBreak => 0,
        };
        w = w.max(x);
        if w >= 40 {
            break;
        }
    }
    w
}

/// Column widths summing to `avail`: proportional to the widest cell text
/// (display width, clamped to 4..=40), at least 1/3 of an even share.
pub(crate) fn column_widths(t: &Table, cols: usize, avail: u32) -> Vec<u32> {
    let mut want = alloc::vec![4u32; cols];
    let nrows = t.rows.len() + usize::from(t.header.is_some());
    let g = if t.spans.is_empty() { Vec::new() } else { grid(t, nrows, cols) };
    // a merged cell does not widen one column
    let single = |r: usize, c: usize| g.is_empty() || g[r][c] == SINGLE;
    for (r, row) in t.header.iter().chain(t.rows.iter()).enumerate() {
        for (i, cell) in row.iter().enumerate().take(cols) {
            if single(r, i) && block_cell(t, r, i).is_none() {
                let w = plain(cell).split('\n').map(display_width).max().unwrap_or(0) as u32;
                want[i] = want[i].max(w.min(40));
            }
        }
    }
    for c in &t.cells {
        let (r, i) = (c.row as usize, c.col as usize);
        if r < nrows && i < cols && single(r, i) {
            want[i] = want[i].max(blocks_width(&c.blocks).min(40));
        }
    }
    let floor = avail / cols as u32 / 3;
    let sum: u64 = want.iter().map(|&w| w as u64).sum();
    let spare = avail - floor * cols as u32;
    let mut widths: Vec<u32> = want.iter().map(|&w| floor + (spare as u64 * w as u64 / sum) as u32).collect();
    let used: u32 = widths.iter().sum();
    if let Some(last) = widths.last_mut() {
        *last += avail - used;
    }
    widths
}

/// Plain text of some blocks on one line (paragraphs and table cells joined
/// with spaces), for a table nested too deeply to be written as a table.
pub(crate) fn blocks_plain(blocks: &[Block]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for b in blocks {
        match b {
            Block::Heading { content, .. } | Block::Paragraph(content) | Block::Aligned { content, .. } => {
                parts.push(plain(content))
            }
            Block::Code { text, .. } => parts.push(text.clone()),
            Block::List(l) => parts.extend(l.items.iter().map(|i| blocks_plain(&i.blocks))),
            Block::Quote(inner) => parts.push(blocks_plain(inner)),
            Block::Table(t) => {
                for (ri, row) in t.header.iter().chain(t.rows.iter()).enumerate() {
                    for (ci, c) in row.iter().enumerate() {
                        match block_cell(t, ri, ci) {
                            Some(b) => parts.push(blocks_plain(b)),
                            None => parts.push(plain(c)),
                        }
                    }
                }
                for c in &t.cells {
                    if t.header.iter().chain(t.rows.iter()).nth(c.row as usize).is_none_or(|r| r.len() <= c.col as usize) {
                        parts.push(blocks_plain(&c.blocks));
                    }
                }
            }
            Block::Image(im) => parts.push(im.alt.clone()),
            Block::Rule | Block::PageBreak => {}
        }
    }
    parts.retain(|p| !p.trim().is_empty());
    let mut s = parts.join(" ");
    s = s.replace(['\n', '\t'], " ");
    s
}
