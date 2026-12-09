//! The comparison report: one HTML file to keep, send or print. No script, no external
//! address (a Content-Security-Policy that forbids every load says so to the browser too).

use std::fmt::Write;

use crate::view::{self, esc, escaped};
use crate::{Change, Class, Comparison, Kind};

const STYLE: &str = r#"
:root{color-scheme:light;--ink:#1b2430;--soft:#5b6675;--line:#d9dee5;--del:#b3261e;--del-bg:#fde7e9;--ins:#0b6b3a;--ins-bg:#dff3e6;--key:#8a4b00;--key-bg:#fff3dc}
*{box-sizing:border-box}
body{margin:0 auto;max-width:960px;padding:32px 28px 48px;color:var(--ink);font:15px/1.65 "Pretendard","Apple SD Gothic Neo","Malgun Gothic","Noto Sans KR","Noto Sans CJK KR",sans-serif;word-break:keep-all;overflow-wrap:anywhere;-webkit-print-color-adjust:exact;print-color-adjust:exact}
.suite{margin:0;color:var(--soft);font-weight:700;font-size:13px;letter-spacing:.02em}
h1{margin:4px 0 14px;font-size:28px;line-height:1.25}
h2{margin:30px 0 10px;font-size:19px;border-bottom:2px solid var(--ink);padding-bottom:4px}
table{width:100%;border-collapse:collapse}
th,td{text-align:left;vertical-align:top;padding:7px 9px;border-bottom:1px solid var(--line)}
th{font-size:13px;color:var(--soft);font-weight:700;white-space:nowrap}
.meta th{width:7.5em}
.sum{display:flex;flex-wrap:wrap;gap:8px;margin:14px 0 0;padding:0;list-style:none}
.sum li{border:1px solid var(--line);border-radius:8px;padding:5px 11px;font-size:14px}
.sum li.key{border-color:var(--key);background:var(--key-bg);font-weight:700}
.chg td{font-size:14px}
.chg td.n{white-space:nowrap;color:var(--soft)}
.chg td.n a{color:inherit}
.chg .cls{display:inline-block;font-size:12px;font-weight:700;padding:1px 7px;border-radius:999px;border:1px solid var(--line);white-space:nowrap}
.chg .cls.key{background:var(--key-bg);border-color:var(--key);color:var(--key)}
.chg .old{color:var(--del)}.chg .new{color:var(--ins)}
.chg b{background:rgba(0,0,0,.08);border-radius:2px}
.ctx{display:block;color:var(--soft);font-size:12.5px}
.none{color:var(--soft)}
.iv p{margin:0 0 .55em;white-space:pre-wrap}
.iv .h{font-weight:800}
.iv .tr{display:flex;flex-wrap:wrap;gap:4px;margin:4px 0 8px;break-inside:avoid}.iv .tl{flex-basis:100%;font-size:11.5px;color:var(--soft)}.iv .td{flex:1 1 6em;border:1px solid var(--line);border-radius:5px;padding:2px 7px;white-space:pre-wrap}
.iv .tag{display:inline-block;font-size:11.5px;color:var(--soft);border:1px solid var(--line);border-radius:6px;padding:0 5px;margin-right:6px;vertical-align:1px}
del.d{color:var(--del);background:var(--del-bg);text-decoration:line-through;text-decoration-thickness:1.5px}
ins.i{color:var(--ins);background:var(--ins-bg);text-decoration:underline;text-decoration-thickness:1.5px;text-underline-offset:2px}
del.s,ins.s{font-weight:800}
.iv del.d+ins.i{margin-left:5px}
del.m,ins.m{background:#ede7fb;color:#4b2a9a}
.legend{font-size:13px;color:var(--soft)}
footer{margin-top:36px;padding-top:12px;border-top:1px solid var(--line);color:var(--soft);font-size:12.5px}
@page{size:A4;margin:16mm 14mm}
@media print{body{padding:0;max-width:none;font-size:10.5pt}h2{break-after:avoid}tr,.iv p{break-inside:avoid}.chg td.n a{text-decoration:none}}
"#;

fn change_row(out: &mut String, c: &Change) {
    let _ = write!(out, "<tr><td class=\"n\"><a href=\"#c{}\">{}</a></td>", c.n, c.n);
    let _ = write!(
        out,
        "<td><span class=\"cls{}\">{}</span><br>{}</td>",
        if c.is_key() { " key" } else { "" },
        c.label_ko(),
        c.kind_ko()
    );
    out.push_str("<td>");
    esc(out, &c.where_ko);
    if let Some(f) = &c.from_ko {
        out.push_str("<span class=\"ctx\">← ");
        esc(out, f);
        out.push_str("에서</span>");
    }
    let ctx = crate::json::context_html(c);
    if !ctx.is_empty() {
        let _ = write!(out, "<span class=\"ctx\">“{ctx}”</span>");
    }
    out.push_str("</td>");
    let old = if c.kind == Kind::Insert {
        String::from("<span class=\"none\">(없음)</span>")
    } else {
        crate::json::marked_html(&c.old, &c.old_parts, 400)
    };
    let new = if c.kind == Kind::Delete {
        String::from("<span class=\"none\">(삭제됨)</span>")
    } else {
        crate::json::marked_html(&c.new, &c.new_parts, 400)
    };
    let _ = write!(out, "<td class=\"old\">{old}</td><td class=\"new\">{new}</td></tr>");
}

fn change_table(out: &mut String, list: &[&Change]) {
    out.push_str("<table class=\"chg\"><thead><tr><th>번호</th><th>무엇</th><th>어디</th><th>바뀌기 전</th><th>바뀐 뒤</th></tr></thead><tbody>");
    for c in list {
        change_row(out, c);
    }
    out.push_str("</tbody></table>");
}

/// The report. `date`: when it was made, as the page or the command line says it (left out
/// when `None`, so the same inputs give the same bytes).
pub fn html(c: &Comparison, date: Option<&str>) -> String {
    let s = c.stats();
    let mut out = String::with_capacity(16384 + c.b.lin.text.len() * 3);
    out.push_str("<!DOCTYPE html>\n<html lang=\"ko\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n",
    );
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>문서 비교 보고서: ");
    esc(&mut out, c.a.title());
    out.push_str(" → ");
    esc(&mut out, c.b.title());
    out.push_str("</title>\n<style>");
    out.push_str(STYLE);
    out.push_str("</style>\n</head>\n<body>\n<header>\n<p class=\"suite\">안올림 · 문서 비교 보고서</p>\n<h1>");
    if c.changes.is_empty() {
        out.push_str("두 판의 내용이 같아요");
    } else {
        let _ = write!(out, "바뀐 곳 {}곳", c.changes.len());
        let key = c.key_changes().count();
        if key > 0 {
            let _ = write!(out, ", 그중 꼭 확인할 곳 {key}곳");
        }
    }
    out.push_str("</h1>\n<table class=\"meta\">");
    for (label, side) in [("옛 판", &c.a), ("새 판", &c.b)] {
        let _ = write!(out, "<tr><th>{label}</th><td>");
        esc(&mut out, side.title());
        let _ = write!(out, " <span class=\"ctx\">{} · 문단 {}개", side.format.label_ko(), side.lin.paragraphs);
        if side.lin.tables > 0 {
            let _ = write!(out, " · 표 {}개", side.lin.tables);
        }
        out.push_str("</span></td></tr>");
    }
    if let Some(d) = date {
        out.push_str("<tr><th>만든 때</th><td>");
        esc(&mut out, d);
        out.push_str("</td></tr>");
    }
    let any_tracked = c.a.tracked + c.b.tracked > 0;
    out.push_str("<tr><th>비교 방법</th><td>");
    esc(&mut out, &c.opts.describe_ko(any_tracked).join(" · "));
    let mut left_out = Vec::new();
    if s.ignored_space > 0 {
        left_out.push(format!("띄어쓰기만 다른 곳 {}곳", s.ignored_space));
    }
    if s.ignored_format > 0 {
        left_out.push(format!("숫자 표기만 다른 곳 {}곳", s.ignored_format));
    }
    if !left_out.is_empty() {
        let _ = write!(out, "<span class=\"ctx\">목록에서 뺀 곳: {}</span>", left_out.join(", "));
    }
    out.push_str("</td></tr>");
    for n in c.notes_ko() {
        out.push_str("<tr><th>참고</th><td>");
        esc(&mut out, &n);
        out.push_str("</td></tr>");
    }
    out.push_str("</table>\n");
    if !c.changes.is_empty() {
        out.push_str("<ul class=\"sum\">");
        for cl in Class::ALL {
            let k = s.count(cl);
            if k > 0 {
                let _ = write!(
                    out,
                    "<li{}>{} {k}곳</li>",
                    if cl.is_key_term() { " class=\"key\"" } else { "" },
                    cl.label_ko()
                );
            }
        }
        for (label, k) in [("추가", s.inserts), ("삭제", s.deletes), ("바꿈", s.replaces), ("이동", s.moves)] {
            if k > 0 {
                let _ = write!(out, "<li>{label} {k}</li>");
            }
        }
        let tables = c.changes.iter().filter(|x| x.in_table).count();
        if tables > 0 {
            let _ = write!(out, "<li>표 안 {tables}곳</li>");
        }
        out.push_str("</ul>\n");
    }
    out.push_str("</header>\n");
    let key: Vec<&Change> = c.key_changes().collect();
    if !key.is_empty() {
        out.push_str("<section>\n<h2>꼭 확인할 변경: 금액·날짜·기간·비율·조항</h2>\n");
        change_table(&mut out, &key);
        out.push_str("\n</section>\n");
    }
    if !c.changes.is_empty() {
        out.push_str("<section>\n<h2>바뀐 곳 전체</h2>\n");
        let all: Vec<&Change> = c.changes.iter().collect();
        change_table(&mut out, &all);
        out.push_str("\n</section>\n");
    }
    out.push_str("<section>\n<h2>새 판 전문 (바뀐 곳 표시)</h2>\n<p class=\"legend\"><del class=\"d\">지운 글자</del> · <ins class=\"i\">넣은 글자</ins> · <ins class=\"i m\">옮긴 문단</ins> · 굵은 글자는 그 안에서 실제로 다른 글자</p>\n");
    out.push_str(&view::inline(c, true));
    out.push_str("\n</section>\n<footer>안올림 문서 비교가 이 컴퓨터 안에서 만든 보고서예요. 두 파일은 어디에도 올리지 않았어요. 비교 대상: ");
    out.push_str(&escaped(c.a.title()));
    out.push_str(" → ");
    out.push_str(&escaped(c.b.title()));
    out.push_str("</footer>\n</body>\n</html>\n");
    out
}
