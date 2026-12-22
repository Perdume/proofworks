//! Robustness: seeded mutations of content streams, CMaps and dumps never
//! panic; nesting, recursion and size limits hold. PDFTEXT_FUZZ sets the
//! number of mutations per target (verify-full raises it).
mod common;
use common::*;
use pdftext::cmap::{CMap, Chars};
use pdftext::{
    FormInput, Mode, Options, PageInput, Resources, columns, dump, lex::Lexer, lines, page, plain,
    tables,
};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

fn iters() -> usize {
    std::env::var("PDFTEXT_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000)
}

const TOKENS: &[&[u8]] = &[
    b" q ",
    b" Q ",
    b" BT ",
    b" ET ",
    b" cm ",
    b" Tf ",
    b" Tj ",
    b" TJ ",
    b" ' ",
    b" \" ",
    b" Td ",
    b" Tm ",
    b" T* ",
    b" re ",
    b" f ",
    b" W n ",
    b" Do ",
    b" gs ",
    b" BI /W 4 /H 4 ID ",
    b" EI ",
    b" [ ",
    b" ] ",
    b" << ",
    b" >> ",
    b" ( ",
    b" ) ",
    b" < ",
    b" > ",
    b" /F1 ",
    b" 1e308 ",
    b" -1e308 ",
    b" 0 ",
    b" NaN ",
    b" 3 Tr ",
    b" 7 Tr ",
    b" 0 0 0 0 0 0 cm ",
    b" 1e30 0 0 1e30 0 0 cm ",
    b" 0 1000 Td ",
    b" BDC ",
    b" EMC ",
    b"\\",
    b"%",
    b"\r",
    b"#",
];

fn mutate(r: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut v = src.to_vec();
    for _ in 0..1 + r.below(8) {
        let at = r.below(v.len() + 1);
        match r.below(6) {
            0 if !v.is_empty() => {
                let i = r.below(v.len());
                v[i] ^= 1 << r.below(8);
            }
            1 => {
                let t = TOKENS[r.below(TOKENS.len())];
                v.splice(at..at, t.iter().copied());
            }
            2 if !v.is_empty() => {
                let end = (at + r.below(64)).min(v.len());
                v.drain(at.min(end)..end);
            }
            3 => v.truncate(at),
            4 if !v.is_empty() => {
                let a = r.below(v.len());
                let b = (a + r.below(256)).min(v.len());
                let chunk = v[a..b].to_vec();
                v.splice(at..at, chunk);
            }
            _ => v.insert(at.min(v.len()), r.next() as u8),
        }
    }
    v
}

fn exercise(p: &PageInput) {
    let o = Options {
        paint_log: true,
        max_ops: 200_000,
        ..Options::default()
    };
    let t = page(p, &o);
    let _ = plain(std::slice::from_ref(&t));
    for m in [Mode::Auto, Mode::Lattice, Mode::Stream] {
        let _ = columns(&t, lines(&t), &tables(&t, m));
    }
}

#[test]
fn content_streams() {
    let n = iters();
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let all: Vec<PageInput> = dumps().iter().flat_map(|f| pages(f)).collect();
    for k in 0..n * 4 {
        let mut p = all[k % all.len()].clone();
        p.content = mutate(&mut r, &p.content);
        exercise(&p);
    }
    println!("robust: {} mutated content streams, no panic", n * 4);
}

#[test]
fn cmaps_and_fonts() {
    let n = iters();
    let mut r = Rng(0x2545_f491_4f6c_dd1d);
    let mut cmaps: Vec<Vec<u8>> = Vec::new();
    let all: Vec<PageInput> = dumps().iter().flat_map(|f| pages(f)).collect();
    for p in &all {
        for (_, f) in &p.resources.fonts {
            if let Some(t) = &f.to_unicode {
                cmaps.push(t.clone());
            }
            if let pdftext::Encoding::EmbeddedCMap(c) = &f.encoding {
                cmaps.push(c.clone());
            }
        }
    }
    assert!(!cmaps.is_empty());
    let mut out = Chars::default();
    for k in 0..n * 4 {
        let m = mutate(&mut r, &cmaps[k % cmaps.len()]);
        let c = CMap::parse(&m);
        for code in [0u32, 1, 0x20, 0x41, 0xac00, 0xffff, r.next() as u32] {
            for len in 1..=4 {
                let _ = c.lookup(len, code, &mut out);
                let _ = c.cid(len, code);
            }
        }
        let _ = c.code_len(&m[..m.len().min(4)]);
        // and through a page that uses it as ToUnicode and as encoding
        let mut p = all[k % all.len()].clone();
        for (_, f) in &mut p.resources.fonts {
            if f.to_unicode.is_some() {
                f.to_unicode = Some(m.clone());
            }
            if matches!(f.encoding, pdftext::Encoding::EmbeddedCMap(_)) {
                f.encoding = pdftext::Encoding::EmbeddedCMap(m.clone());
            }
        }
        exercise(&p);
    }
    println!("robust: {} mutated CMaps, no panic", n * 4);
}

#[test]
fn dumps_mutated() {
    let n = iters();
    let mut r = Rng(0x1234_5678_9abc_def1);
    let files: Vec<Vec<u8>> = dumps().iter().map(|f| read(&format!("{f}.dump"))).collect();
    let mut ok = 0;
    for k in 0..n {
        let m = mutate(&mut r, &files[k % files.len()]);
        if let Ok(ps) = dump::read(&m) {
            ok += 1;
            for p in ps.iter().take(2) {
                exercise(p);
            }
        }
    }
    println!("robust: {n} mutated dumps, {ok} still readable, no panic");
}

#[test]
fn lexer_garbage() {
    let n = iters();
    let mut r = Rng(42);
    for _ in 0..n * 4 {
        let len = r.below(512);
        let b: Vec<u8> = (0..len)
            .map(|_| b"()<>[]{}/%\\BTETQq 0123456789.-+#\r\nIDEIabc"[r.below(41)])
            .collect();
        let _ = Lexer::new(&b).count();
    }
    println!("robust: {} random token soups lexed", n * 4);
}

fn form_page(content: &[u8], forms: Vec<(Vec<u8>, FormInput)>) -> PageInput {
    PageInput {
        media_box: [0.0, 0.0, 612.0, 792.0],
        rotate: 0,
        content: content.to_vec(),
        resources: Resources {
            forms,
            ..Resources::default()
        },
    }
}

#[test]
fn nesting_and_recursion() {
    // A form that draws itself (inherits the page's resources): stops at
    // max_depth.
    let selfish = FormInput {
        matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        bbox: None,
        content: b"q 1 0 0 1 1 1 cm 0 0 5 5 re f /X Do Q".to_vec(),
        resources: None,
    };
    let p = form_page(b"/X Do", vec![(b"X".to_vec(), selfish)]);
    let t = page(
        &p,
        &Options {
            paint_log: true,
            ..Options::default()
        },
    );
    let fills = t.paint.len();
    assert!(
        fills <= Options::default().max_depth as usize + 1,
        "{fills} fills"
    );
    // Forms nested deeper than the dump reader allows: an error, not a crash.
    let mut d = String::from("%pdftext-dump 1\n");
    let deep = 2000;
    d.push_str("<< /MediaBox [0 0 10 10] /Contents (/X Do) /Resources ");
    for _ in 0..deep {
        d.push_str("<< /XObject << /X << /Subtype /Form /Contents (/X Do) /Resources ");
    }
    d.push_str("<< >>");
    for _ in 0..deep {
        d.push_str(" >> >> >>");
    }
    d.push_str(" >>\n");
    let _ = dump::read(d.as_bytes());
    // Deep arrays and dictionaries in a content stream.
    let mut c = Vec::new();
    c.extend(std::iter::repeat_n(b'[', 200_000));
    c.extend(b" BT /F1 12 Tf (x) Tj ET ");
    c.extend(std::iter::repeat_n(b'<', 100_000));
    let _ = page(&form_page(&c, vec![]), &Options::default());
    let mut c = Vec::new();
    c.extend(std::iter::repeat_n(b'(', 200_000));
    let _ = page(&form_page(&c, vec![]), &Options::default());
    println!(
        "robust: self-drawing form stopped at depth {}, 2000-deep dump and 200k-deep arrays refused without a crash",
        Options::default().max_depth
    );
}

#[test]
fn size_limits() {
    let p = pages("lo_doc");
    let full = page(&p[0], &Options::default());
    assert!(!full.truncated);
    let t = page(
        &p[0],
        &Options {
            max_glyphs: 10,
            ..Options::default()
        },
    );
    assert!(t.truncated && t.glyphs.len() <= 10);
    let t = page(
        &p[0],
        &Options {
            max_ops: 50,
            ..Options::default()
        },
    );
    assert!(t.truncated);
    // A huge glyph count from one string: capped.
    let mut c = b"BT /F1 1 Tf ".to_vec();
    for _ in 0..50 {
        c.extend(b"(");
        c.extend(std::iter::repeat_n(b'a', 100_000));
        c.extend(b") Tj ");
    }
    c.extend(b"ET");
    let mut q = p[0].clone();
    q.content = c;
    let t = page(
        &q,
        &Options {
            max_glyphs: 1_000_000,
            ..Options::default()
        },
    );
    assert!(t.truncated && t.glyphs.len() <= 1_000_000);
    // Rulings: a grid of 2000×2000 lines stays within max_segments.
    let mut c = Vec::new();
    for i in 0..3000 {
        c.extend(format!("0 {i} m 600 {i} l S {i} 0 m {i} 600 l S ").bytes());
    }
    q.content = c;
    let t = page(
        &q,
        &Options {
            max_segments: 1000,
            ..Options::default()
        },
    );
    assert!(t.truncated && t.segments.len() <= 1000);
    let _ = tables(&t, Mode::Lattice);
    println!("robust: glyph, operator and segment limits set the truncated flag");
}
