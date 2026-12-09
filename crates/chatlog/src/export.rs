//! The evidence documents: printable HTML and `.xlsx`.
//!
//! Both carry the same header (original file, its SHA-256, format, the
//! filter, counts, what was hidden, when the document was made) and the same
//! notes, then the messages with their original line numbers. Messages the
//! engine marked as possibly pasted are highlighted with the reason and the
//! line to check in the original file.
use crate::{
    ExportOptions, Kind, Loaded, Masker, Msg, Selection, at_text, date_text, day, filter_text, lines_text, reasons_ko, sha256, stats,
    time_text, weekday,
};
use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter};

/// Tool name and version printed in the header.
pub const TOOL: &str = concat!("안올림 카톡 대화 정리 (chatlog ", env!("CARGO_PKG_VERSION"), ")");

struct Doc<'a> {
    l: &'a Loaded,
    sel: &'a Selection,
    o: &'a ExportOptions,
    mk: Masker,
}

impl<'a> Doc<'a> {
    fn new(l: &'a Loaded, sel: &'a Selection, o: &'a ExportOptions) -> Doc<'a> {
        Doc { l, sel, o, mk: Masker::new(&o.mask, &l.names()) }
    }

    fn rows(&self) -> impl Iterator<Item = (&'a Msg, bool)> + '_ {
        self.sel.rows.iter().map(|(i, c)| (&self.l.chat.messages[*i], *c))
    }

    fn doubtful(&self) -> usize {
        self.rows().filter(|(m, _)| m.doubt.is_some()).count()
    }

    fn untimed(&self) -> bool {
        self.rows().any(|(m, _)| !m.timed)
    }

    /// Label and value pairs of the header.
    fn header(&self) -> Vec<(&'static str, String)> {
        let l = self.l;
        let c = &l.chat;
        let mut h = Vec::new();
        let name = if l.name.is_empty() { "(이름 없음)".to_string() } else { self.mk.text(&l.name) };
        h.push(("원본 파일", name));
        h.push(("파일 크기", format!("{} 바이트", group(l.size))));
        h.push(("원본 SHA-256", sha256::hex(&l.sha256)));
        if let Some((n, size, d)) = &l.inner {
            h.push(("압축 안의 대화 파일", format!("{} ({} 바이트)", self.mk.text(n), group(*size))));
            h.push(("그 파일의 SHA-256", sha256::hex(d)));
        }
        h.push(("내보내기 형식", format!("{} · 글자 방식 {}", c.format.label_ko(), l.encoding())));
        if let Some(r) = &c.room {
            h.push(("대화방", self.mk.text(r)));
        }
        if let Some(s) = &c.saved {
            h.push(("저장한 날짜 (원본에 적힌 그대로)", s.clone()));
        }
        let all = stats(l, 0..c.messages.len());
        if let Some((a, b)) = all.span {
            h.push(("원본의 대화 기간", format!("{} ~ {}", at_text(a), at_text(b))));
        }
        h.push(("원본 내용", format!("{}줄, 메시지 {}건 (알림 줄 포함)", group(c.lines as usize), group(c.messages.len()))));
        h.push(("거른 조건", filter_text(&self.o.filter, &self.mk)));
        let ctx = self.sel.context();
        let mut n = format!("{}건", group(self.sel.hits.len()));
        if ctx > 0 {
            n.push_str(&format!(" (앞뒤 맥락 {}건을 더해 모두 {}건)", group(ctx), group(self.sel.rows.len())));
        }
        h.push(("이 문서에 담은 메시지", n));
        h.push(("확인이 필요한 메시지", format!("{}건", group(self.doubtful()))));
        let mut hid = Vec::new();
        if !self.mk.hidden.is_empty() {
            hid.push(format!(
                "이름 {}명 ({})",
                self.mk.hidden.len(),
                self.mk.hidden.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join(", ")
            ));
        }
        if self.o.mask.pii {
            hid.push("전화번호·주민등록번호·이메일·계좌번호 등 일부".into());
        }
        h.push(("가린 정보", if hid.is_empty() { "없음".into() } else { hid.join(", ") }));
        h.push(("만든 시각", if self.o.now.is_empty() { "(기록 안 됨)".into() } else { self.o.now.clone() }));
        h.push(("만든 도구", format!("{TOOL}, 인터넷 연결 없이 이 컴퓨터 안에서 만듦")));
        h
    }

    /// Notes printed under the header.
    fn notes(&self) -> Vec<(bool, String)> {
        let mut v = vec![
            (
                false,
                "원본 파일도 함께 보관하세요. 원본 파일의 SHA-256 값이 위 값과 같으면 이 문서를 만든 뒤 원본이 바뀌지 않은 거예요. \
                 확인하는 법: 윈도우 명령 프롬프트에서 certutil -hashfile \"파일 이름\" SHA256, 맥 터미널에서 shasum -a 256 \"파일 이름\"."
                    .to_string(),
            ),
            (
                false,
                "이 문서는 카카오톡 대화 내보내기 파일의 내용을 옮겨 정리한 것이에요. 법적 효력이나 증거 능력은 판단하지 않아요."
                    .to_string(),
            ),
        ];
        let d = self.doubtful();
        if d > 0 {
            v.push((
                true,
                format!(
                    "⚠ 표시한 {}건은 메시지 안에 붙여 넣은 다른 대화일 수도 있어요. 카카오톡 내보내기 파일은 붙여 넣은 대화와 진짜 메시지를 글자만으로 구별할 수 없어요. \
                     원본 파일에서 적힌 줄 번호를 직접 확인하세요.",
                    group(d)
                ),
            ));
        }
        if self.untimed() {
            v.push((
                false,
                "시각 앞의 ~ 표시는 원본에 시각이 없는 줄(들어옴·나감 알림 등)이라 바로 앞 메시지의 시각을 붙였다는 뜻이에요.".to_string(),
            ));
        }
        if !self.mk.is_noop() {
            v.push((false, "이 문서는 일부 이름과 개인정보를 가렸어요. 가린 부분은 원본 파일과 다르게 보여요.".to_string()));
        }
        let un = &self.l.chat.unparsed;
        if !un.is_empty() {
            let list = un.iter().take(20).map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
            let more = if un.len() > 20 { format!(" 외 {}줄", un.len() - 20) } else { String::new() };
            v.push((
                false,
                format!("원본에서 대화로 읽지 못한 줄이 {}줄 있어요 ({list}{more}번째 줄). 이 문서에는 들어 있지 않아요.", un.len()),
            ));
        }
        v
    }

    fn when(&self, m: &Msg) -> String {
        if m.timed { time_text(m) } else { format!("~{}", time_text(m)) }
    }

    fn check(&self, m: &Msg) -> String {
        match m.doubt {
            Some(r) => format!("⚠ 확인 필요: {}. 원본 파일 {}번째 줄을 확인하세요.", reasons_ko(r), m.line_no),
            None => String::new(),
        }
    }
}

/// `1234567` → `1,234,567`.
fn group(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Standard base64 with padding (for the CSP hash source).
fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                out.push(A[(n >> (18 - 6 * k)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn esc(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
}

const CSS: &str = "@page{size:A4;margin:14mm 12mm 16mm}\
body{font:13px/1.5 system-ui,-apple-system,\"Apple SD Gothic Neo\",\"Malgun Gothic\",\"Noto Sans KR\",sans-serif;color:#111;margin:24px auto;max-width:960px;padding:0 16px;word-break:keep-all;overflow-wrap:anywhere}\
h1{font-size:22px;margin:0 0 12px}\
table{border-collapse:collapse;width:100%}\
.meta th{text-align:left;font-weight:600;width:13em;vertical-align:top;padding:3px 10px 3px 0;color:#333}\
.meta td{padding:3px 0;vertical-align:top}\
.hash{font-family:ui-monospace,Consolas,Menlo,monospace;font-size:12.5px;letter-spacing:.02em}\
.notes{margin:12px 0 16px;padding:10px 14px;border:1px solid #bbb;border-radius:6px;background:#fafafa}\
.notes p{margin:4px 0}.notes p.warn{color:#8a1c00;font-weight:600}\
.log{font-size:12.5px}\
.log th,.log td{border:1px solid #c8c8c8;padding:4px 6px;vertical-align:top;text-align:left}\
.log thead th{background:#eee}\
.log thead{display:table-header-group}\
.log tr{break-inside:avoid}\
.log td.n,.log td.t{white-space:nowrap;font-variant-numeric:tabular-nums;color:#333}\
.log td.s{white-space:nowrap;font-weight:600}\
.log td.x{white-space:pre-wrap}\
.log tr.day td{background:#f1f3f6;font-weight:700;text-align:center}\
.log tr.sys td.x{color:#555}\
.log tr.ctx td{color:#666}\
.log tr.doubt td{background:#fff1bf}\
.log .chk{display:block;margin-top:3px;color:#8a1c00;font-weight:600;white-space:normal}\
.foot{margin-top:16px;color:#555;font-size:12px}\
@media print{body{margin:0;max-width:none;padding:0}.notes{background:none}}";

/// The printable evidence document (UTF-8 HTML, no scripts, no outside
/// resources).
pub fn evidence_html(l: &Loaded, sel: &Selection, o: &ExportOptions) -> Vec<u8> {
    let d = Doc::new(l, sel, o);
    let mut s = String::with_capacity(4096 + sel.rows.len() * 160);
    let title = match &l.chat.room {
        Some(r) => format!("카카오톡 대화 기록 발췌 · {}", d.mk.text(r)),
        None => "카카오톡 대화 기록 발췌".to_string(),
    };
    // the one style element is allowed by its hash: no inline style attribute,
    // script or outside resource can apply
    let style = format!(
        "{CSS}@page{{@bottom-right{{content:counter(page) \" / \" counter(pages);font-size:10px}}@bottom-left{{content:\"원본 SHA-256 {}\";font-size:9px}}}}",
        sha256::hex(&l.sha256)
    );
    s.push_str("<!DOCTYPE html>\n<html lang=\"ko\">\n<head>\n<meta charset=\"utf-8\">\n");
    s.push_str("<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'sha256-");
    s.push_str(&base64(&sha256::digest(style.as_bytes())));
    s.push_str("'\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>");
    esc(&title, &mut s);
    s.push_str("</title>\n<style>");
    s.push_str(&style);
    s.push_str("</style>\n</head>\n<body>\n<h1>");
    esc(&title, &mut s);
    s.push_str("</h1>\n<table class=\"meta\">\n");
    for (k, v) in d.header() {
        s.push_str("<tr><th>");
        esc(k, &mut s);
        s.push_str("</th><td");
        if k.contains("SHA-256") {
            s.push_str(" class=\"hash\"");
        }
        s.push('>');
        esc(&v, &mut s);
        s.push_str("</td></tr>\n");
    }
    s.push_str("</table>\n<div class=\"notes\">\n");
    for (warn, n) in d.notes() {
        s.push_str(if warn { "<p class=\"warn\">" } else { "<p>" });
        esc(&n, &mut s);
        s.push_str("</p>\n");
    }
    s.push_str(
        "</div>\n<table class=\"log\">\n<thead><tr><th>원본 줄</th><th>시각</th><th>보낸 사람</th><th>내용</th></tr></thead>\n<tbody>\n",
    );
    let mut last_day = None;
    for (m, ctx) in d.rows() {
        let today = day(m);
        if today != last_day {
            s.push_str("<tr class=\"day\"><td colspan=\"4\">");
            match today {
                Some(t) => {
                    let _ = std::fmt::Write::write_fmt(&mut s, format_args!("{} ({})", date_text(t), weekday(t)));
                }
                None => s.push_str("날짜 없음"),
            }
            s.push_str("</td></tr>\n");
            last_day = today;
        }
        let mut class = Vec::new();
        if m.kind == Kind::System {
            class.push("sys");
        }
        if ctx {
            class.push("ctx");
        }
        if m.doubt.is_some() {
            class.push("doubt");
        }
        s.push_str("<tr");
        if !class.is_empty() {
            s.push_str(" class=\"");
            s.push_str(&class.join(" "));
            s.push('"');
        }
        s.push_str("><td class=\"n\">");
        s.push_str(&lines_text(m));
        s.push_str("</td><td class=\"t\">");
        s.push_str(&d.when(m));
        s.push_str("</td><td class=\"s\">");
        esc(&d.mk.sender(&m.sender), &mut s);
        s.push_str("</td><td class=\"x\">");
        esc(&d.mk.text(&m.text), &mut s);
        if m.doubt.is_some() {
            s.push_str("<span class=\"chk\">");
            esc(&d.check(m), &mut s);
            s.push_str("</span>");
        }
        s.push_str("</td></tr>\n");
    }
    if sel.rows.is_empty() {
        s.push_str("<tr><td colspan=\"4\">조건에 맞는 메시지가 없어요.</td></tr>\n");
    }
    s.push_str("</tbody>\n</table>\n<p class=\"foot\">");
    esc(&format!("{TOOL} · 원본 SHA-256 {}", sha256::hex(&l.sha256)), &mut s);
    s.push_str("</p>\n</body>\n</html>\n");
    s.into_bytes()
}

/// The evidence workbook: 대화 (the messages), 정보 (header and notes),
/// 사람별 and 날짜별 (participation of the matching messages).
pub fn evidence_xlsx(l: &Loaded, sel: &Selection, o: &ExportOptions) -> Vec<u8> {
    let d = Doc::new(l, sel, o);
    let mut w = WorkbookWriter::new();
    let bold = Look { bold: true, ..Look::default() };
    let warn = Look { fill: Fill::Changed, ..Look::default() };
    fn t(s: &str) -> Value<'_> {
        Value::Text(s)
    }

    w.start_sheet("대화", SheetOptions { header_rows: 1, text_columns: vec![2, 3, 4, 5, 6, 7], autofilter: true });
    w.push_row(&[t("원본 줄"), t("끝 줄"), t("날짜"), t("시각"), t("보낸 사람"), t("종류"), t("내용"), t("확인 필요")]);
    for (m, ctx) in d.rows() {
        let (a, b) = (m.line_no.to_string(), m.last_line.to_string());
        let date = day(m).map(date_text).unwrap_or_default();
        let when = d.when(m);
        let who = d.mk.sender(&m.sender);
        let text = d.mk.text(&m.text);
        let mut kind = m.kind.label_ko().to_string();
        if ctx {
            kind.push_str(" (맥락)");
        }
        let chk = d.check(m);
        let look = if m.doubt.is_some() { warn } else { Look::default() };
        w.push_row_styled(&[
            (Value::Number(&a), look),
            (Value::Number(&b), look),
            (t(&date), look),
            (t(&when), look),
            (t(&who), look),
            (t(&kind), look),
            (t(&text), look),
            (t(&chk), look),
        ]);
    }

    w.start_sheet("정보", SheetOptions::default());
    w.push_row_styled(&[(t("카카오톡 대화 기록 발췌"), bold)]);
    w.push_row(&[]);
    for (k, v) in d.header() {
        w.push_row_styled(&[(t(k), bold), (t(&v), Look::default())]);
    }
    w.push_row(&[]);
    for (wn, n) in d.notes() {
        w.push_row_styled(&[(t(if wn { "주의" } else { "안내" }), bold), (t(&n), if wn { warn } else { Look::default() })]);
    }

    let st = stats(l, sel.hits.iter().copied());
    w.start_sheet("사람별", SheetOptions { header_rows: 1, text_columns: vec![0], autofilter: true });
    w.push_row(&[t("보낸 사람"), t("메시지 수"), t("글자 수 (글 메시지)")]);
    for (name, n, chars) in &st.people {
        let (n, chars, who) = (n.to_string(), chars.to_string(), d.mk.sender(name));
        w.push_row(&[t(&who), Value::Number(&n), Value::Number(&chars)]);
    }
    w.start_sheet("날짜별", SheetOptions { header_rows: 1, text_columns: vec![0], autofilter: true });
    w.push_row(&[t("날짜"), t("요일"), t("메시지 수")]);
    for (day, n) in &st.days {
        let (date, n) = (date_text(*day), n.to_string());
        w.push_row(&[t(&date), t(weekday(*day)), Value::Number(&n)]);
    }

    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    let opt = zipkit::write::FileOptions::default();
    for p in &pkg.parts {
        // names are ASCII and unique: cannot fail
        let _ = z.add_file(p.name.as_bytes(), &p.data, &opt);
    }
    z.finish(b"")
}

#[cfg(test)]
mod tests {
    use super::{base64, group};

    #[test]
    fn base64_rfc4648() {
        let v =
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")];
        for (a, b) in v {
            assert_eq!(base64(a.as_bytes()), b);
        }
    }

    #[test]
    fn thousands() {
        assert_eq!(group(0), "0");
        assert_eq!(group(999), "999");
        assert_eq!(group(1000), "1,000");
        assert_eq!(group(1234567), "1,234,567");
    }
}
