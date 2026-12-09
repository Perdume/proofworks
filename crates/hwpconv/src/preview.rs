//! The page's preview: the document as safe HTML (every text escaped, no
//! scripts, no links; pictures as `data:` URLs within a budget).

use crate::{Opened, PictureFormat};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use hwp5read as h;

/// Blocks shown before the preview stops (the files hold everything).
pub const MAX_BLOCKS: usize = 1500;
/// Pictures larger than this, or past this total, are shown as a label.
pub const MAX_PICTURE: usize = 2 << 20;
pub const MAX_PICTURES: usize = 12 << 20;

struct Pv<'a> {
    o: &'a Opened,
    out: String,
    blocks: usize,
    picture_bytes: usize,
    cut: bool,
}

/// The preview HTML and whether it stops before the end.
pub fn preview(o: &Opened) -> (String, bool) {
    let mut p = Pv {
        o,
        out: String::with_capacity(16384),
        blocks: 0,
        picture_bytes: 0,
        cut: false,
    };
    p.blocks(&o.doc.blocks);
    if p.out.is_empty() {
        p.out.push_str("<p class=\"empty\">본문에 글이 없어요.</p>");
    }
    (p.out, p.cut)
}

fn esc(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\n' => out.push_str("<br>"),
            '\t' => out.push_str("&emsp;"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
}

fn align_class(a: h::Align) -> &'static str {
    match a {
        h::Align::Justify => "a-j",
        h::Align::Left => "a-l",
        h::Align::Right => "a-r",
        h::Align::Center => "a-c",
        h::Align::Distribute | h::Align::Divide => "a-d",
    }
}

impl Pv<'_> {
    fn blocks(&mut self, bs: &[h::Block]) {
        for b in bs {
            if self.blocks >= MAX_BLOCKS {
                if !self.cut {
                    self.cut = true;
                }
                return;
            }
            self.blocks += 1;
            match b {
                h::Block::Para(p) => self.para(p, ""),
                h::Block::Table(t) => self.table(t),
                h::Block::Image(im) => {
                    self.out.push_str("<p class=\"a-c\">");
                    self.image(im);
                    self.out.push_str("</p>");
                }
                h::Block::Note(n) => {
                    self.out.push_str("<p class=\"note\">");
                    esc(&n.label, &mut self.out);
                    self.out.push(' ');
                    esc(&n.text, &mut self.out);
                    self.out.push_str("</p>");
                }
                h::Block::HeaderFooter(hf) => {
                    let tag = match hf.kind {
                        h::MarginKind::Header => "머리말",
                        h::MarginKind::Footer => "꼬리말",
                    };
                    self.out.push_str("<div class=\"hf\"><span class=\"tag\">");
                    self.out.push_str(tag);
                    self.out.push_str("</span>");
                    self.blocks(&hf.blocks);
                    self.out.push_str("</div>");
                }
            }
        }
    }

    fn para(&mut self, p: &h::Para, extra: &str) {
        let blank = p.text.trim().is_empty() && p.list_label.is_empty();
        self.out.push_str("<p class=\"");
        self.out.push_str(align_class(p.align));
        if blank {
            self.out.push_str(" blank");
        }
        if !extra.is_empty() {
            self.out.push(' ');
            self.out.push_str(extra);
        }
        self.out.push_str("\">");
        if !p.list_label.is_empty() {
            self.out.push_str("<span class=\"label\">");
            esc(&p.list_label, &mut self.out);
            self.out.push_str("</span> ");
        }
        if p.runs.is_empty() {
            esc(&p.text, &mut self.out);
        }
        for r in &p.runs {
            if r.text.is_empty() {
                continue;
            }
            let mut close: Vec<&str> = Vec::new();
            if r.size > 0 && r.size != 1000 {
                let pct = (r.size / 10).clamp(50, 300);
                self.out
                    .push_str(&format!("<span style=\"font-size:{pct}%\">"));
                close.push("</span>");
            }
            for (on, open, shut) in [
                (r.bold, "<b>", "</b>"),
                (r.italic, "<i>", "</i>"),
                (r.underline, "<u>", "</u>"),
                (r.strike, "<s>", "</s>"),
                (r.superscript, "<sup>", "</sup>"),
                (r.subscript && !r.superscript, "<sub>", "</sub>"),
            ] {
                if on {
                    self.out.push_str(open);
                    close.push(shut);
                }
            }
            esc(&r.text, &mut self.out);
            for c in close.iter().rev() {
                self.out.push_str(c);
            }
        }
        self.out.push_str("</p>");
    }

    fn image(&mut self, im: &h::Image) {
        let pic = if im.linked {
            None
        } else {
            self.o.pictures.get(im.bin_id)
        };
        let shown = pic.and_then(|p| {
            let mime = match p.format? {
                PictureFormat::Png => "image/png",
                PictureFormat::Jpeg => "image/jpeg",
                PictureFormat::Gif => "image/gif",
                PictureFormat::Bmp => "image/bmp",
                _ => return None,
            };
            (p.data.len() <= MAX_PICTURE && self.picture_bytes + p.data.len() <= MAX_PICTURES)
                .then_some((p, mime))
        });
        match shown {
            Some((p, mime)) => {
                self.picture_bytes += p.data.len();
                self.out.push_str("<img alt=\"");
                let alt: String = im.alt.split_whitespace().collect::<Vec<_>>().join(" ");
                esc(&alt, &mut self.out);
                self.out.push('"');
                if im.width > 0 {
                    // HWPUNIT (1/7200 in) to CSS pixels (1/96 in)
                    self.out
                        .push_str(&format!(" style=\"width:{}px\"", (im.width / 75).max(8)));
                }
                self.out.push_str(" src=\"data:");
                self.out.push_str(mime);
                self.out.push_str(";base64,");
                docxwrite::json::base64_encode(&mut self.out, &p.data);
                self.out.push_str("\">");
            }
            None => {
                self.out.push_str("<span class=\"pic\">그림");
                let name = pic.map(|p| p.name.as_str()).unwrap_or(im.name.as_str());
                if !name.is_empty() {
                    self.out.push_str(" · ");
                    esc(name, &mut self.out);
                }
                self.out.push_str("</span>");
            }
        }
    }

    fn table(&mut self, t: &h::Table) {
        let before = matches!(t.caption_side, h::Side::Top | h::Side::Left);
        if before {
            self.caption(&t.caption);
        }
        let nrows = t.rows.len();
        let ncols = t.rows.iter().map(Vec::len).max().unwrap_or(0);
        let fits = t
            .cells
            .iter()
            .all(|c| (c.row as usize) < nrows && (c.col as usize) < ncols);
        if nrows > 0 && ncols > 0 {
            self.out.push_str("<div class=\"tw\"><table>");
            if fits {
                let mut cells: Vec<&h::Cell> = t.cells.iter().collect();
                cells.sort_by_key(|c| (c.row, c.col));
                let mut k = 0;
                for r in 0..nrows {
                    self.out.push_str("<tr>");
                    while k < cells.len() && cells[k].row as usize == r {
                        let c = cells[k];
                        self.out.push_str("<td");
                        if c.row_span > 1 {
                            self.out.push_str(&format!(" rowspan=\"{}\"", c.row_span));
                        }
                        if c.col_span > 1 {
                            self.out.push_str(&format!(" colspan=\"{}\"", c.col_span));
                        }
                        self.out.push('>');
                        self.blocks(&c.blocks);
                        self.out.push_str("</td>");
                        k += 1;
                    }
                    self.out.push_str("</tr>");
                }
            } else {
                for row in &t.rows {
                    self.out.push_str("<tr>");
                    for c in row {
                        self.out.push_str("<td>");
                        esc(c, &mut self.out);
                        self.out.push_str("</td>");
                    }
                    self.out.push_str("</tr>");
                }
            }
            self.out.push_str("</table></div>");
        }
        if !before {
            self.caption(&t.caption);
        }
    }

    fn caption(&mut self, bs: &[h::Block]) {
        for b in bs {
            match b {
                h::Block::Para(p) => self.para(p, "caption"),
                other => self.blocks(core::slice::from_ref(other)),
            }
        }
    }
}
