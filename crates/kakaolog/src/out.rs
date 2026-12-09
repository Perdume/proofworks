//! JSON and TSV views of a [`Chat`] (used by the CLI and by the WASM bundle).

use alloc::string::String;
use core::fmt::Write;

use crate::{Chat, Msg};

impl Chat {
    /// The whole chat as one JSON object:
    ///
    /// ```text
    /// {"format":"pc-ko","format_label":"PC(윈도우) 한국어","encoding":"utf-8-bom",
    ///  "room":"우리 반","saved":"2024-01-02 09:00:00","lines":8,"doubtful":0,
    ///  "messages":[{"line":5,"last_line":6,"at":[2024,1,1,0,0],"sec":null,"timed":true,
    ///               "sender":"박[팀장]","kind":"text","text":"...","doubt":null}],
    ///  "unparsed":[]}
    /// ```
    ///
    /// `doubt` is `null` or a list of reason ids (`["order","name"]`).
    pub fn to_json(&self) -> String {
        let mut o = String::with_capacity(64 + self.messages.len() * 96);
        o.push_str("{\"format\":");
        json_str(&mut o, self.format.id());
        o.push_str(",\"format_label\":");
        json_str(&mut o, self.format.label_ko());
        o.push_str(",\"encoding\":");
        json_str(&mut o, self.encoding.id());
        if let crate::Encoding::Utf8Lossy { replaced } = self.encoding {
            let _ = write!(o, ",\"replaced\":{replaced}");
        }
        o.push_str(",\"room\":");
        json_opt(&mut o, self.room.as_deref());
        o.push_str(",\"saved\":");
        json_opt(&mut o, self.saved.as_deref());
        let _ = write!(
            o,
            ",\"lines\":{},\"doubtful\":{},\"messages\":[",
            self.lines,
            self.doubtful()
        );
        for (k, m) in self.messages.iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            msg_json(&mut o, m);
        }
        o.push_str("],\"unparsed\":[");
        for (k, n) in self.unparsed.iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            let _ = write!(o, "{n}");
        }
        o.push_str("]}");
        o
    }

    /// A tab-separated table, one message per line, after `#` header lines
    /// (tabs shown as `→` here):
    ///
    /// ```text
    /// # format: pc-ko
    /// # encoding: utf-8-bom
    /// # room: 우리 반
    /// # saved: 2024-01-02 09:00:00
    /// # unparsed:
    /// line→last→date→time→sender→kind→doubt→text
    /// 5→6→2024-01-01→00:00→박[팀장]→text→→새해 복 많이\n받으세요 : )
    /// ```
    ///
    /// A time copied from the message before (no time of its own) is
    /// written `~00:00`. Backslash, tab, CR and LF in fields are escaped.
    pub fn to_tsv(&self) -> String {
        let mut o = String::with_capacity(128 + self.messages.len() * 64);
        let _ = writeln!(o, "# format: {}", self.format.id());
        let _ = writeln!(o, "# encoding: {}", self.encoding.id());
        let _ = writeln!(
            o,
            "# room: {}",
            tsv_escape(self.room.as_deref().unwrap_or(""))
        );
        let _ = writeln!(
            o,
            "# saved: {}",
            tsv_escape(self.saved.as_deref().unwrap_or(""))
        );
        o.push_str("# unparsed:");
        for n in &self.unparsed {
            let _ = write!(o, " {n}");
        }
        o.push_str("\nline\tlast\tdate\ttime\tsender\tkind\tdoubt\ttext\n");
        for m in &self.messages {
            msg_tsv(&mut o, m);
        }
        o
    }
}

fn msg_json(o: &mut String, m: &Msg) {
    let (y, mo, d, h, mi) = m.at;
    let _ = write!(
        o,
        "{{\"line\":{},\"last_line\":{},\"at\":[{y},{mo},{d},{h},{mi}],\"sec\":",
        m.line_no, m.last_line
    );
    match m.sec {
        Some(s) => {
            let _ = write!(o, "{s}");
        }
        None => o.push_str("null"),
    }
    let _ = write!(o, ",\"timed\":{},\"sender\":", m.timed);
    json_str(o, &m.sender);
    o.push_str(",\"kind\":");
    json_str(o, m.kind.id());
    o.push_str(",\"text\":");
    json_str(o, &m.text);
    o.push_str(",\"doubt\":");
    match m.doubt {
        None => o.push_str("null"),
        Some(r) => {
            o.push('[');
            for (k, one) in r.iter().enumerate() {
                if k > 0 {
                    o.push(',');
                }
                json_str(o, one.id());
            }
            o.push(']');
        }
    }
    o.push('}');
}

fn msg_tsv(o: &mut String, m: &Msg) {
    let (y, mo, d, h, mi) = m.at;
    let _ = write!(o, "{}\t{}\t{y:04}-{mo:02}-{d:02}\t", m.line_no, m.last_line);
    if !m.timed {
        o.push('~');
    }
    let _ = write!(o, "{h:02}:{mi:02}");
    if let Some(s) = m.sec {
        let _ = write!(o, ":{s:02}");
    }
    o.push('\t');
    o.push_str(&tsv_escape(&m.sender));
    o.push('\t');
    o.push_str(m.kind.id());
    o.push('\t');
    if let Some(r) = m.doubt {
        for (k, one) in r.iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str(one.id());
        }
    }
    o.push('\t');
    o.push_str(&tsv_escape(&m.text));
    o.push('\n');
}

fn tsv_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => o.push_str("\\\\"),
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            c => o.push(c),
        }
    }
    o
}

fn json_opt(o: &mut String, s: Option<&str>) {
    match s {
        Some(s) => json_str(o, s),
        None => o.push_str("null"),
    }
}

fn json_str(o: &mut String, s: &str) {
    o.push('"');
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
}
