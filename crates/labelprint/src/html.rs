//! The print-ready page: every label an absolutely placed box in millimetres on pages of
//! the template's size (`@page` with no margin). The page and the command line print the
//! same markup; all text from the list is escaped.

use crate::layout::{Layout, num};

/// The style every printout carries (fonts: the common Korean system fonts, then any).
pub const STYLE: &str = ".lp-doc{font-family:\"Malgun Gothic\",\"맑은 고딕\",\"Apple SD Gothic Neo\",\"Noto Sans KR\",\"Noto Sans CJK KR\",\"Nanum Gothic\",\"나눔고딕\",\"WenQuanYi Zen Hei\",sans-serif;color:#000;-webkit-print-color-adjust:exact;print-color-adjust:exact}\
.lp-page{position:relative;overflow:hidden;background:#fff;break-after:page;page-break-after:always}\
.lp-page:last-child{break-after:auto;page-break-after:auto}\
.lp-box{position:absolute;overflow:hidden;box-sizing:border-box}\
.lp-guides .lp-box{outline:0.2mm dashed #8a8a8a;outline-offset:-0.1mm}\
.lp-line{position:absolute;white-space:pre;line-height:1;margin:0;padding:0}\
.lp-b{font-weight:700}";

/// Escape text for HTML (element content and attribute values).
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            // controls would print as nothing or as boxes; a tab becomes a space
            '\t' => o.push(' '),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {}
            c => o.push(c),
        }
    }
    o
}

fn mm(x: f64) -> String {
    format!("{}mm", num(x))
}

/// The markup of the pages (with its own style): what the page shows and prints.
pub fn fragment(l: &Layout) -> String {
    let t = &l.template;
    let mut o = String::new();
    o.push_str("<style>@page{size:");
    o.push_str(&mm(t.page_w));
    o.push(' ');
    o.push_str(&mm(t.page_h));
    o.push_str(";margin:0}");
    o.push_str(STYLE);
    o.push_str("</style>\n");
    o.push_str(&format!(
        "<div class=\"lp-doc{}\" data-template=\"{}\" data-pages=\"{}\" data-labels=\"{}\">\n",
        if l.guides { " lp-guides" } else { "" },
        esc(&t.id),
        l.pages,
        l.labels
    ));
    let mut bi = 0;
    for p in 0..l.pages {
        o.push_str(&format!("<div class=\"lp-page\" style=\"width:{};height:{}\">\n", mm(t.page_w), mm(t.page_h)));
        while bi < l.blocks.len() && l.blocks[bi].page == p {
            let b = &l.blocks[bi];
            o.push_str(&format!(
                "<div class=\"lp-box\" data-row=\"{}\" style=\"left:{};top:{};width:{};height:{}\">",
                b.row,
                mm(b.x + l.offset_x),
                mm(b.y + l.offset_y),
                mm(b.w),
                mm(b.h)
            ));
            for line in &b.lines {
                o.push_str(&format!(
                    "<div class=\"lp-line{}\" style=\"left:{};top:{};font-size:{}pt\">{}</div>",
                    if line.bold { " lp-b" } else { "" },
                    mm(line.x),
                    mm(line.y),
                    num(line.pt),
                    esc(&line.text)
                ));
            }
            o.push_str("</div>\n");
            bi += 1;
        }
        o.push_str("</div>\n");
    }
    o.push_str("</div>\n");
    o
}

/// A whole HTML file to open in a browser and print (what "인쇄용 파일 받기" saves).
pub fn document(l: &Layout, title: &str) -> String {
    let t = &l.template;
    let mut o = String::from("<!DOCTYPE html>\n<html lang=\"ko\">\n<head>\n<meta charset=\"utf-8\">\n");
    o.push_str("<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n");
    o.push_str(&format!("<title>{}</title>\n", esc(title)));
    o.push_str("<style>html,body{margin:0;padding:0}@media screen{body{background:#e9e9e9;padding:8mm 0}.lp-page{margin:0 auto 8mm;box-shadow:0 0 2mm rgba(0,0,0,.25)}.lp-help{max-width:");
    o.push_str(&mm(t.page_w));
    o.push_str(";margin:0 auto 6mm;font:14px/1.6 sans-serif;color:#222;background:#fffbe6;border:1px solid #e6d58a;padding:10px 14px;box-sizing:border-box}}@media print{.lp-help{display:none}}</style>\n</head>\n<body>\n");
    o.push_str(&format!(
        "<div class=\"lp-help\"><b>{}</b> · {}쪽, 라벨 {}개<br>인쇄할 때: 배율 <b>100%(실제 크기)</b>, 여백 <b>없음</b>, 머리글·바닥글 <b>끄기</b>{}. 라벨 용지에 찍기 전에 보통 종이에 한 장 찍어 용지와 겹쳐 보세요.</div>\n",
        esc(&t.title),
        l.pages,
        l.labels,
        if t.envelope { ", 용지 크기는 봉투 크기" } else { ", 용지 A4" }
    ));
    o.push_str(&fragment(l));
    o.push_str("</body>\n</html>\n");
    o
}
