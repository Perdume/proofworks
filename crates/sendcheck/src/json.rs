//! JSON for the app and `sendcheck check --json`.

use std::collections::BTreeMap;
use std::string::String;
use std::vec::Vec;

use crate::{ACTIONS, Checked, Copied, Hit, Refusal, Summary, action_caution, action_label, ooxmlscan_fmt};
use ooxmlscan::json::push_str;
use ooxmlscan::{Report, TextItem};

/// Personal data examples shown per place.
pub const EXAMPLES: usize = 3;

struct Obj<'a> {
    out: &'a mut String,
    first: bool,
}

impl<'a> Obj<'a> {
    fn new(out: &'a mut String) -> Self {
        out.push('{');
        Obj { out, first: true }
    }
    fn key(&mut self, k: &str) -> &mut String {
        if !self.first {
            self.out.push(',');
        }
        self.first = false;
        push_str(self.out, k);
        self.out.push(':');
        self.out
    }
    fn str(&mut self, k: &str, v: &str) {
        let o = self.key(k);
        push_str(o, v);
    }
    fn num(&mut self, k: &str, v: u64) {
        let o = self.key(k);
        o.push_str(&std::format!("{v}"));
    }
    fn bool(&mut self, k: &str, v: bool) {
        let o = self.key(k);
        o.push_str(if v { "true" } else { "false" });
    }
    fn strs(&mut self, k: &str, v: &[String]) {
        let o = self.key(k);
        o.push('[');
        for (i, s) in v.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            push_str(o, s);
        }
        o.push(']');
    }
    fn end(self) {
        self.out.push('}');
    }
}

fn summary(out: &mut String, s: &Summary) {
    let mut o = Obj::new(out);
    o.num("hidden_places", s.hidden_places as u64);
    o.num("hidden_items", s.hidden_items);
    o.num("hidden_pii", s.hidden_pii as u64);
    o.num("visible_pii", s.visible_pii as u64);
    o.num("removable", s.removable as u64);
    o.end();
}

/// One line that says what the check found.
pub fn headline(s: &Summary) -> String {
    if s.hidden_pii > 0 {
        std::format!(
            "숨은 곳 {}곳에 개인정보 {}건이 있어요",
            ooxmlscan_fmt(s.hidden_places as u64),
            ooxmlscan_fmt(s.hidden_pii as u64)
        )
    } else if s.hidden_places > 0 {
        std::format!("숨은 곳이 {}곳 있어요. 그 안에서 개인정보는 찾지 못했어요", ooxmlscan_fmt(s.hidden_places as u64))
    } else {
        "숨은 곳이 없어요".into()
    }
}

/// `danger` (personal data in hidden places), `warn` (hidden places) or `clean`.
pub fn verdict(s: &Summary) -> &'static str {
    if s.hidden_pii > 0 {
        "danger"
    } else if s.hidden_places > 0 {
        "warn"
    } else {
        "clean"
    }
}

/// The masked value of a hit, its kind and why it was flagged.
fn example(out: &mut String, report: &Report, t: &TextItem, h: &Hit) {
    let f = &h.found;
    let value = t.text.get(f.start..f.end).unwrap_or("");
    let mut o = Obj::new(out);
    o.str("at", &report.location(t));
    o.str("kind", f.kind.id());
    o.str("label", f.kind.label());
    o.str("value", &kpii::mask_one(f.kind, value, f.detail, kpii::Style::Partial));
    o.str("confidence", f.confidence.id());
    o.str("why", f.reason.ko());
    o.end();
}

#[derive(Default)]
struct Tally<'a> {
    texts: u64,
    by_kind: BTreeMap<u8, u64>,
    examples: Vec<&'a Hit>,
    total: u64,
}

impl<'a> Tally<'a> {
    fn add(&mut self, h: &'a Hit) {
        self.total += 1;
        *self.by_kind.entry(h.found.kind as u8).or_default() += 1;
        if self.examples.len() < EXAMPLES && !self.examples.iter().any(|e| e.text == h.text) {
            self.examples.push(h);
        }
    }
    fn write(&self, o: &mut Obj, report: &Report) {
        o.num("texts", self.texts);
        o.num("pii", self.total);
        let out = o.key("by_kind");
        out.push('[');
        for (i, (k, n)) in self.by_kind.iter().enumerate() {
            let kind = kpii::Kind::ALL[*k as usize];
            if i > 0 {
                out.push(',');
            }
            let mut ko = Obj::new(out);
            ko.str("kind", kind.id());
            ko.str("label", kind.label());
            ko.num("count", *n);
            ko.end();
        }
        out.push(']');
        let out = o.key("pii_examples");
        out.push('[');
        for (i, h) in self.examples.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            example(out, report, &report.texts[h.text], h);
        }
        out.push(']');
    }
}

struct Tallies<'a> {
    visible: Tally<'a>,
    per: Vec<Tally<'a>>,
    /// Hidden findings: those with personal data first, then by group.
    order: Vec<usize>,
}

fn tallies(c: &Checked) -> Tallies<'_> {
    let r = &c.report;
    // Which finding each text belongs to (texts without one go to the first
    // finding of their place).
    let mut first_of_place = BTreeMap::new();
    for (i, f) in r.findings.iter().enumerate() {
        first_of_place.entry(f.place.id()).or_insert(i);
    }
    let owner = |t: &TextItem| -> Option<usize> {
        if !t.place.is_hidden() {
            return None;
        }
        t.finding.map(|i| i as usize).or_else(|| first_of_place.get(t.place.id()).copied())
    };
    let mut visible = Tally::default();
    let mut per: Vec<Tally> = (0..r.findings.len()).map(|_| Tally::default()).collect();
    for t in &r.texts {
        match owner(t) {
            Some(i) => per[i].texts += 1,
            None if !t.place.is_hidden() => visible.texts += 1,
            None => {}
        }
    }
    for h in &c.hits {
        let t = &r.texts[h.text];
        match owner(t) {
            Some(i) => per[i].add(h),
            None if !t.place.is_hidden() => visible.add(h),
            None => {}
        }
    }
    let mut order: Vec<usize> = (0..r.findings.len()).filter(|&i| r.findings[i].place.is_hidden()).collect();
    order.sort_by_key(|&i| (core::cmp::Reverse(per[i].total), r.findings[i].place.group(), i));
    Tallies { visible, per, order }
}

fn kinds_text(t: &Tally) -> String {
    let mut s = String::new();
    for (k, n) in &t.by_kind {
        if !s.is_empty() {
            s.push_str(", ");
        }
        s.push_str(&std::format!("{} {}", kpii::Kind::ALL[*k as usize].label(), ooxmlscan_fmt(*n)));
    }
    s
}

fn examples_text(t: &Tally, r: &Report) -> String {
    let mut s = String::new();
    for h in &t.examples {
        let item = &r.texts[h.text];
        let f = &h.found;
        let v = item.text.get(f.start..f.end).unwrap_or("");
        if !s.is_empty() {
            s.push_str(", ");
        }
        s.push_str(&std::format!(
            "{} {} ({})",
            r.location(item),
            kpii::mask_one(f.kind, v, f.detail, kpii::Style::Partial),
            f.kind.label()
        ));
    }
    s
}

/// The check as plain Korean text, for the command line.
pub fn text(c: &Checked, name: &str) -> String {
    let r = &c.report;
    let t = tallies(c);
    let mut out = std::format!("{name}: {}\n", headline(&c.summary));
    if !t.order.is_empty() {
        out.push_str("\n숨은 곳\n");
    }
    for &i in &t.order {
        let f = &r.findings[i];
        let tally = &t.per[i];
        out.push_str(&std::format!("  - {}: {}", f.place.label_ko(), f.summary));
        if tally.total > 0 {
            out.push_str(&std::format!(" 개인정보 {}건 ({}).", ooxmlscan_fmt(tally.total), kinds_text(tally)));
            out.push_str(&std::format!("\n      예: {}", examples_text(tally, r)));
        }
        out.push_str(&std::format!("\n      처리: {}\n", action_label(f.action)));
    }
    out.push_str(&std::format!(
        "\n보이는 곳: 글 {}개, 개인정보 {}건",
        ooxmlscan_fmt(t.visible.texts),
        ooxmlscan_fmt(t.visible.total)
    ));
    if t.visible.total > 0 {
        out.push_str(&std::format!(" ({})\n      예: {}", kinds_text(&t.visible), examples_text(&t.visible, r)));
    }
    out.push('\n');
    for (sheet, n) in &c.references {
        out.push_str(&std::format!(
            "\n주의: 숨긴 시트 '{sheet}'를 수식 {}곳이 쓰고 있어요. 사본에서는 이 시트를 남기고 개인정보만 가려요.\n",
            ooxmlscan_fmt(*n)
        ));
    }
    for n in &r.notes {
        out.push_str(&std::format!("참고: {n}\n"));
    }
    out
}

/// The check as JSON.
pub fn check(c: &Checked) -> String {
    check_with(c, false)
}

/// The check as JSON; with `texts`, every text item (place, location, text).
pub fn check_with(c: &Checked, texts: bool) -> String {
    let r = &c.report;
    let t = tallies(c);
    let (visible, per, order) = (t.visible, t.per, t.order);
    let mut out = String::new();
    let mut o = Obj::new(&mut out);
    o.bool("ok", true);
    o.str("verdict", verdict(&c.summary));
    o.str("headline", &headline(&c.summary));
    summary(o.key("summary"), &c.summary);
    {
        let f = o.key("file");
        let mut fo = Obj::new(f);
        fo.num("size", c.size as u64);
        fo.num("parts", c.parts as u64);
        let s = fo.key("sheets");
        s.push('[');
        for (i, sh) in r.sheets.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let mut so = Obj::new(s);
            so.str("name", &sh.name);
            so.str("state", &sh.state);
            so.num("cells", sh.cells);
            so.end();
        }
        s.push(']');
        fo.end();
    }
    {
        let v = o.key("visible");
        let mut vo = Obj::new(v);
        visible.write(&mut vo, r);
        vo.end();
    }
    {
        let h = o.key("hidden");
        h.push('[');
        for (n, &i) in order.iter().enumerate() {
            let f = &r.findings[i];
            if n > 0 {
                h.push(',');
            }
            let mut fo = Obj::new(h);
            fo.num("index", i as u64);
            fo.str("place", f.place.id());
            fo.str("label", f.place.label_ko());
            fo.str("explain", f.place.explain_ko());
            fo.str("group", f.place.group().id());
            fo.str("group_label", f.place.group().label_ko());
            match &f.sheet {
                Some(s) => fo.str("sheet", s),
                None => fo.key("sheet").push_str("null"),
            }
            fo.num("count", f.count);
            fo.str("summary", &f.summary);
            fo.strs("examples", &f.examples);
            fo.str("action", f.action.id());
            fo.str("action_label", action_label(f.action));
            per[i].write(&mut fo, r);
            fo.end();
        }
        h.push(']');
    }
    {
        // Cleaning actions that apply to this file.
        let recommended = crate::CopyOptions::recommended().remove;
        let a = o.key("actions");
        a.push('[');
        let mut first = true;
        for act in ACTIONS {
            let found: Vec<&ooxmlscan::Finding> = r.hidden_findings().filter(|f| f.action == act).collect();
            if found.is_empty() {
                continue;
            }
            if !first {
                a.push(',');
            }
            first = false;
            let mut ao = Obj::new(a);
            ao.str("id", act.id());
            ao.str("label", action_label(act));
            ao.num("places", found.len() as u64);
            ao.num("items", found.iter().map(|f| f.count).sum());
            ao.bool("recommended", recommended.covers(act));
            match action_caution(act) {
                Some(c) => ao.str("caution", c),
                None => ao.key("caution").push_str("null"),
            }
            ao.end();
        }
        a.push(']');
    }
    let mut warnings = Vec::new();
    for (sheet, n) in &c.references {
        warnings.push(std::format!(
            "숨긴 시트 '{sheet}'를 다른 곳의 수식 {}곳이 쓰고 있어요. 지우면 그 수식이 깨지므로 사본에서는 시트를 남기고 개인정보만 가려요.",
            ooxmlscan_fmt(*n)
        ));
    }
    o.strs("warnings", &warnings);
    o.strs("notes", &r.notes);
    if texts {
        let a = o.key("texts");
        a.push('[');
        for (i, t) in r.texts.iter().enumerate() {
            if i > 0 {
                a.push(',');
            }
            let mut to = Obj::new(a);
            to.str("place", t.place.id());
            to.bool("hidden", t.place.is_hidden());
            to.str("at", &r.location(t));
            if let ooxmlscan::Where::Cell { sheet, row, col } = t.at {
                to.str("sheet", r.sheets.get(sheet as usize).map_or("", |s| s.name.as_str()));
                to.str("cell", &ooxmlscan::report::cell_ref(row, col));
            }
            to.str("text", &t.text);
            to.end();
        }
        a.push(']');
    }
    o.end();
    out
}

/// The copy as JSON (without its bytes).
pub fn copy(c: &Copied) -> String {
    let mut out = String::new();
    let mut o = Obj::new(&mut out);
    o.bool("ok", true);
    o.num("size", c.bytes.len() as u64);
    o.strs("done", &c.done);
    o.strs("warnings", &c.warnings);
    o.num("masked", c.masked as u64);
    o.num("unmaskable", c.unmaskable as u64);
    o.strs("kept_sheets", &c.kept_sheets);
    summary(o.key("before"), &c.before);
    summary(o.key("after"), &c.after);
    o.str("after_headline", &headline(&c.after));
    o.strs("left", &c.left);
    o.strs("problems", &c.problems);
    o.end();
    out
}

/// A refusal as JSON.
pub fn refusal(r: &Refusal) -> String {
    let mut out = String::new();
    let mut o = Obj::new(&mut out);
    o.bool("ok", false);
    o.str("error", r.code());
    o.str("message", &r.message_ko());
    o.end();
    out
}

/// A usage error as JSON.
pub fn usage(msg: &str) -> String {
    let mut out = String::new();
    let mut o = Obj::new(&mut out);
    o.bool("ok", false);
    o.str("error", "usage");
    o.str("message", msg);
    o.end();
    out
}
