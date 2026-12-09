//! restore(mask(x)) == x on 100,000 documents (SECRETSCAN_DOCS to change),
//! with tokens already in the text, Invalid findings masked or not, a map
//! carried across documents, and tokens rewritten the way chat assistants
//! and Markdown rewrite them.
mod common;
use common::*;
use secretscan::{Map, MaskOptions, Mode, Options, mask_opts, partial, restore, scan};

const TOKEN_LIKE: [&str; 12] = [
    "[GITHUB_TOKEN_1]",
    "GITHUB_TOKEN_2",
    "\\[SECRET\\_1\\]",
    "[password 1]",
    "［JWT_1］",
    "【AWS-KEY-ID-1】",
    "DB_PASSWORD_12",
    "[SECRET_",
    "PASSWORD_1x",
    "[API_KEY_01]",
    "github_token_3",
    "[GITHUB_TOKEN_",
];

fn doc(r: &mut Rng) -> String {
    let mut d = String::new();
    for _ in 0..r.range(1, 6) {
        d.push_str(&filler(r));
        match r.below(5) {
            0 | 1 => {
                let name = r.pick(&FORMATS[..FORMATS.len() - 1]);
                let s = format_secret(r, name);
                // sometimes glue the secret to token-like text
                if r.chance(0.2) {
                    d.push_str(r.pick(&TOKEN_LIKE));
                }
                d.push_str(&embed(r, &s.text, false).0);
                if r.chance(0.2) {
                    d.push_str(r.pick(&TOKEN_LIKE));
                }
            }
            2 => d.push_str(&context_secret(r).0),
            3 => d.push_str(r.pick(&TOKEN_LIKE)),
            _ => {
                // an invalid look-alike
                d.push_str(&format!("ghp_{} ", r.from(ALNUM, 36)));
            }
        }
        d.push(if r.chance(0.7) { '\n' } else { ' ' });
    }
    d
}

fn rewrite(text: &str, spans: &[std::ops::Range<usize>], r: &mut Rng) -> String {
    let mut out = String::new();
    let mut pos = 0;
    for s in spans {
        out.push_str(&text[pos..s.start]);
        let t = &text[s.clone()]; // [LABEL_n]
        let inner = &t[1..t.len() - 1];
        let (label, n) = inner.rsplit_once('_').unwrap();
        let w = match r.below(6) {
            0 => format!("[{label} {n}]").replace('_', " "),
            1 => format!("\\[{}\\_{n}\\]", label.replace('_', "\\_")),
            2 => format!("［{}_{n}］", label.to_lowercase()),
            3 => format!("【{}-{n}】", label.replace('_', "-")),
            // a bare token only where it stands alone, as an assistant writes it
            4 if !text[..s.start].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
                && !text[s.end..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') =>
            {
                format!("{label}_{n}")
            }
            _ => t.to_string(),
        };
        out.push_str(&w);
        pos = s.end;
    }
    out.push_str(&text[pos..]);
    out
}

#[test]
fn roundtrip() {
    let docs: usize = std::env::var("SECRETSCAN_DOCS")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(100_000);
    let mut r = Rng::new(42);
    let opts = Options::default();
    let mut tokens = 0;
    let mut session = Map::default();
    let mut rewritten = 0;
    let mut carried_conflicts = 0;
    for i in 0..docs {
        let d = doc(&mut r);
        let f = scan(&d, &opts);
        let mo = MaskOptions {
            mode: Mode::Token,
            mask_invalid: r.chance(0.5),
        };
        // a fresh map, or one carried over a session of documents
        let mut base = if i % 3 == 0 {
            Map::default()
        } else {
            session.clone()
        };
        // A text that already holds a token the map knows (an earlier answer
        // pasted back) is restored to that token's value, by design: the
        // round trip is exact for texts the map knows no token of.
        if restore(&d, &base).replaced > 0 {
            base = Map::default();
            carried_conflicts += 1;
        }
        let m = mask_opts(&d, &f, &mo, &base);
        tokens += m.spans.len();
        // no secret survives in the masked text
        for (k, x) in f.iter().enumerate() {
            if !m.skipped.contains(&k) && x.span.len() >= 12 {
                assert!(
                    !m.text.contains(&d[x.span.clone()]),
                    "secret left in masked text: {:?}\n{}",
                    &d[x.span.clone()],
                    m.text
                );
            }
        }
        let back = restore(&m.text, &m.map);
        assert_eq!(
            back.text,
            d,
            "round trip failed\nmasked: {}\nmap: {}",
            m.text,
            m.map.to_text()
        );
        assert_eq!(back.replaced, m.spans.len());
        if i % 4 == 0 {
            let w = rewrite(&m.text, &m.spans, &mut r);
            let back = restore(&w, &m.map);
            assert_eq!(back.text, d, "rewritten round trip failed\nrewritten: {w}");
            rewritten += 1;
        }
        // partial and full never panic and never contain the secret
        let p = mask_opts(
            &d,
            &f,
            &MaskOptions {
                mode: Mode::Partial,
                mask_invalid: true,
            },
            &Map::default(),
        );
        for x in &f {
            let pv = partial(x.kind, &d[x.span.clone()]);
            assert!(x.span.len() < 12 || !pv.contains(&d[x.span.clone()]));
        }
        assert!(p.text.len() <= d.len() + 64 * f.len());
        session = Map::from_text(&m.map.to_text()).unwrap();
        assert_eq!(session, m.map);
    }
    println!(
        "roundtrip: restore(mask(x)) == x on {docs} documents ({tokens} tokens; {rewritten} also after assistant-style rewrites; maps carried across documents, {carried_conflicts} documents already holding a known token started a fresh map; token maps survive their text form)"
    );
}
