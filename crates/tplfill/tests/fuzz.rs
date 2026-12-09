// Mutated templates: no panic, and a well-formed template always gives
// well-formed files (one person, and three people combined).
mod common;

use common::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use tplfill::{Images, Kind, Parts, Template};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

const WORDS: &[&str] = &[
    "{{",
    "}}",
    "{{이름}}",
    "{{금액:쉼표}}",
    "{{생일：날짜}}",
    "{",
    "}",
    ":",
    "<w:r>",
    "</w:r>",
    "<w:t>",
    "</w:t>",
    "<w:t xml:space=\"preserve\">",
    "<w:p>",
    "</w:p>",
    "<w:r><w:t>{{이름}}</w:t></w:r>",
    "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>",
    "<w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>",
    "<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>",
    "<w:r><w:instrText> MERGEFIELD 반 </w:instrText></w:r>",
    "<w:fldSimple w:instr=\" MERGEFIELD 번호 \">",
    "</w:fldSimple>",
    "<w:sdt><w:sdtPr><w:tag w:val=\"보호자\"/></w:sdtPr><w:sdtContent>",
    "</w:sdtContent></w:sdt>",
    "<w:del><w:r><w:delText>{{학년}}</w:delText></w:r></w:del>",
    "<w:ins>",
    "</w:ins>",
    "<w:proofErr w:type=\"spellStart\"/>",
    "<w:bookmarkStart w:id=\"9\" w:name=\"b\"/>",
    "<w:hyperlink r:id=\"rId99\">",
    "</w:hyperlink>",
    "<w:br/>",
    "<w:tab/>",
    "<hp:run charPrIDRef=\"0\">",
    "</hp:run>",
    "<hp:t>",
    "</hp:t>",
    "<hp:p id=\"0\" paraPrIDRef=\"0\" styleIDRef=\"0\">",
    "</hp:p>",
    "<hp:ctrl><hp:fieldBegin id=\"77\" type=\"CLICK_HERE\" name=\"반\"/></hp:ctrl>",
    "<hp:ctrl><hp:fieldEnd beginIDRef=\"77\"/></hp:ctrl>",
    "<hp:lineBreak/>",
    "<hp:linesegarray><hp:lineseg/></hp:linesegarray>",
    "&amp;",
    "&#x7b;",
    "<![CDATA[{{x}}]]>",
    "<!-- {{c}} -->",
];

fn mutate(r: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut b = src.to_vec();
    for _ in 0..1 + r.below(4) {
        let at = r.below(b.len() + 1);
        match r.below(6) {
            0 if !b.is_empty() => {
                let k = r.below(b.len());
                b[k] = r.next() as u8;
            }
            1 => {
                let w = WORDS[r.below(WORDS.len())];
                b.splice(at..at, w.bytes());
            }
            2 if !b.is_empty() => {
                let len = r.below(64).min(b.len() - at.min(b.len()));
                b.drain(at.min(b.len())..at.min(b.len()) + len);
            }
            3 if !b.is_empty() => {
                // copy a span elsewhere
                let a = r.below(b.len());
                let len = r.below(200).min(b.len() - a);
                let span = b[a..a + len].to_vec();
                let to = r.below(b.len() + 1);
                b.splice(to..to, span);
            }
            4 => {
                // a tag-aligned insertion: just before some `<`
                if let Some(p) = b[at.min(b.len())..].iter().position(|&c| c == b'<') {
                    let p = at + p;
                    let w = WORDS[r.below(WORDS.len())];
                    b.splice(p..p, w.bytes());
                }
            }
            _ => b.truncate(at),
        }
    }
    b
}

/// Balanced pieces: inserted before a tag they keep a document well-formed.
const BALANCED: &[&str] = &[
    "<w:r><w:t>{{이름}}</w:t></w:r>",
    "<w:r><w:t>{{</w:t></w:r>",
    "<w:r><w:t>}}</w:t></w:r>",
    "<w:r><w:rPr><w:b/></w:rPr><w:t>반}}</w:t></w:r>",
    "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>",
    "<w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>",
    "<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>",
    "<w:r><w:instrText> MERGEFIELD 반 \\* Upper </w:instrText></w:r>",
    "<w:fldSimple w:instr=\" MERGEFIELD 번호 \"><w:r><w:t>«번호»</w:t></w:r></w:fldSimple>",
    "<w:sdt><w:sdtPr><w:tag w:val=\"보호자\"/><w:showingPlcHdr/></w:sdtPr><w:sdtContent><w:r><w:t>x</w:t></w:r></w:sdtContent></w:sdt>",
    "<w:sdt><w:sdtPr><w:alias w:val=\"주소\"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t>y</w:t></w:r></w:p></w:sdtContent></w:sdt>",
    "<w:del><w:r><w:delText>{{학년}}</w:delText></w:r></w:del>",
    "<w:ins><w:r><w:t>{{연락처}}</w:t></w:r></w:ins>",
    "<w:proofErr w:type=\"spellStart\"/>",
    "<w:bookmarkStart w:id=\"9\" w:name=\"b\"/>",
    "<w:bookmarkEnd w:id=\"9\"/>",
    "<w:br/>",
    "<w:tab/>",
    "<w:p><w:r><w:t>{{주소}}</w:t></w:r></w:p>",
    "<hp:run charPrIDRef=\"0\"><hp:t>{{이름}}</hp:t></hp:run>",
    "<hp:run charPrIDRef=\"0\"><hp:t>{{</hp:t></hp:run>",
    "<hp:run charPrIDRef=\"0\"><hp:t>}}</hp:t></hp:run>",
    "<hp:ctrl><hp:fieldBegin id=\"77\" type=\"CLICK_HERE\" name=\"반\"/></hp:ctrl>",
    "<hp:ctrl><hp:fieldEnd beginIDRef=\"77\"/></hp:ctrl>",
    "<hp:lineBreak/>",
    "<hp:linesegarray><hp:lineseg/></hp:linesegarray>",
    "<hp:p id=\"0\" paraPrIDRef=\"0\" styleIDRef=\"0\"><hp:run charPrIDRef=\"0\"><hp:t>{{학년}}</hp:t></hp:run></hp:p>",
    "<![CDATA[{{x}}]]>",
    "<!-- {{c}} -->",
];

const TEXTS: &[&str] = &["{{", "}}", "{", "}", ":", "：", "{{반}}", "{{금액:쉼표}}", "{{생일:날짜:yy.M.d}}", " ", "x"];

/// Mutations that keep the part well-formed: balanced pieces before a tag,
/// text after a tag, and runs split in two.
fn mutate_wf(r: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut b = src.to_vec();
    let root = b.windows(2).position(|w| w[0] == b'<' && w[1] != b'?' && w[1] != b'!').unwrap_or(0);
    let root_end = b.iter().skip(root).position(|&c| c == b'>').map_or(b.len(), |p| root + p + 1);
    let last = b.iter().rposition(|&c| c == b'<').unwrap_or(b.len());
    if root_end >= last {
        return b;
    }
    for _ in 0..1 + r.below(4) {
        let last = b.iter().rposition(|&c| c == b'<').unwrap_or(b.len());
        let at = root_end + r.below(last - root_end);
        match r.below(3) {
            0 => {
                if let Some(p) = b[at..].iter().position(|&c| c == b'<') {
                    let p = at + p;
                    if p <= last {
                        b.splice(p..p, BALANCED[r.below(BALANCED.len())].bytes());
                    }
                }
            }
            1 => {
                if let Some(p) = b[at..].iter().position(|&c| c == b'>') {
                    let p = at + p + 1;
                    if p <= last {
                        b.splice(p..p, TEXTS[r.below(TEXTS.len())].bytes());
                    }
                }
            }
            _ => {
                // split the text of a run: `</w:t></w:r><w:r><w:t>` inside a `<w:t>`
                let (open, cut): (&[u8], &[u8]) = if b.windows(5).any(|w| w == b"<hp:t") {
                    (b"<hp:t>", b"</hp:t></hp:run><hp:run charPrIDRef=\"0\"><hp:t>")
                } else {
                    (b"<w:t>", b"</w:t></w:r><w:r><w:t>")
                };
                if let Some(p) = b[at..].windows(open.len()).position(|w| w == open) {
                    let s = at + p + open.len();
                    if let Some(e) = b[s..].iter().position(|&c| c == b'<') {
                        if e > 1 {
                            let mut m = s + 1 + r.below(e - 1);
                            while m < s + e && (b[m] & 0xC0) == 0x80 {
                                m += 1;
                            }
                            if m < s + e {
                                b.splice(m..m, cut.iter().copied());
                            }
                        }
                    }
                }
            }
        }
    }
    b
}

fn well_formed(parts: &Parts) -> bool {
    parts.iter().filter(|(n, _)| is_xml(n)).all(|(_, d)| tplfill::xml::check(d).is_ok())
}

#[test]
fn mutated_templates() {
    let n: usize = std::env::var("TPLFILL_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(4000);
    let seed: u64 = std::env::var("TPLFILL_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x9E37_79B9_7F4A_7C15);
    let mut r = Rng(seed);
    let seeds: Vec<(&str, Parts)> = TEMPLATES.iter().map(|t| (*t, parts_of(t))).collect();
    let recs = people(3);
    let imgs: Vec<Images> = (0..3).map(pictures).collect();
    let (mut opened, mut wf_in, mut rejected) = (0, 0, 0);
    for i in 0..n {
        let (name, base) = &seeds[r.below(seeds.len())];
        let kind = if name.ends_with(".hwpx") { Kind::Hwpx } else { Kind::Docx };
        let targets: Vec<usize> = base
            .iter()
            .enumerate()
            .filter(|(_, (p, _))| {
                p == "word/document.xml"
                    || p.starts_with("word/header")
                    || p.starts_with("word/footnotes")
                    || p.starts_with("Contents/section")
                    || p.ends_with(".rels")
                    || p == "[Content_Types].xml"
                    || p == "Contents/content.hpf"
            })
            .map(|(k, _)| k)
            .collect();
        let mut parts = base.clone();
        let k = targets[r.below(targets.len())];
        parts[k].1 = if i % 2 == 0 { mutate(&mut r, &parts[k].1) } else { mutate_wf(&mut r, &parts[k].1) };
        let wf = well_formed(&parts);
        let res = catch_unwind(AssertUnwindSafe(|| {
            let Ok(t) = Template::open(parts.clone(), kind) else { return None };
            let _ = t.placeholders();
            let _ = t.report(&recs);
            let _ = t.preview(&recs[0]);
            let f = t.fill(&recs[0], &imgs[0]);
            let c = t.combine(&recs, &imgs);
            Some((well_formed(&f.parts), well_formed(&c)))
        }));
        match res {
            Err(_) => {
                let path = format!("{}/../../target/tplfill-fuzz-{i}.bin", env!("CARGO_MANIFEST_DIR"));
                let _ = std::fs::write(&path, &parts[k].1);
                panic!("{name} mutant {i} ({}) panicked; part saved to {path}", parts[k].0);
            }
            Ok(None) => rejected += 1,
            Ok(Some((a, b))) => {
                opened += 1;
                if wf {
                    wf_in += 1;
                    if !(a && b) {
                        let path = format!("{}/../../target/tplfill-fuzz-{i}.bin", env!("CARGO_MANIFEST_DIR"));
                        let _ = std::fs::write(&path, &parts[k].1);
                        panic!(
                            "{name} mutant {i} ({}): well-formed template gave a broken file (fill {a}, combine {b}); saved to {path}",
                            parts[k].0
                        );
                    }
                }
            }
        }
    }
    println!(
        "fuzz: {n} mutated templates, no panic; {opened} opened ({wf_in} well-formed, every output well-formed), {rejected} refused"
    );
}

#[test]
fn random_bytes_and_empty_parts() {
    let mut r = Rng(7);
    for i in 0..2000 {
        let len = r.below(300);
        let junk: Vec<u8> = (0..len).map(|_| r.next() as u8).collect();
        for kind in [Kind::Docx, Kind::Hwpx] {
            let name = if kind == Kind::Docx { "word/document.xml" } else { "Contents/section0.xml" };
            let parts: Parts = vec![(name.to_string(), junk.clone())];
            if let Ok(t) = Template::open(parts, kind) {
                let f = t.fill(&person(i), &Images::new());
                assert!(!f.parts.is_empty());
            }
        }
    }
    assert!(Template::open(Vec::new(), Kind::Docx).is_err());
    assert!(Template::open(Vec::new(), Kind::Hwpx).is_err());
    assert!(Template::open_any(Vec::new()).is_err());
    println!("fuzz: 4,000 random-byte parts, no panic");
}
