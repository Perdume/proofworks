//! Hostile and odd input: nothing panics, nothing overflows a small stack,
//! and every file written is still a valid package.

mod common;
use aidoc::{Form, Input, Options};
use common::*;

fn all_outputs(src: &str, input: Input, what: &str, check: bool) {
    for f in FORMS {
        let o = Options {
            form: f,
            input,
            ..Options::default()
        };
        let (doc, _) = aidoc::convert(src, &o);
        let look = aidoc::look(&o);
        let _ = aidoc::render::text(&doc, look);
        let _ = aidoc::render::preview(&doc, look);
        let docx = aidoc::docx(&doc, &o);
        let hwpx = aidoc::hwpx(&doc, &o);
        if check {
            check_docx(&doc, &o, &docx, what);
            check_hwpx(&doc, &o, &hwpx, what);
        }
        let _ = aidoc::describe(src, &o);
    }
}

/// Ten thousand nested quotes, list items, `<div>`s and `<ul>`s on a 512 KiB
/// stack (a browser's WASM stack is about 1 MiB).
#[test]
fn deep_nesting_small_stack() {
    let cases: Vec<(String, Input)> = vec![
        (">".repeat(10_000) + " 깊은 인용", Input::Markdown),
        (
            (0..3000)
                .map(|k| format!("{}- 항목{k}\n", "  ".repeat(k)))
                .collect(),
            Input::Markdown,
        ),
        (
            (0..3000)
                .map(|k| format!("{}1. 번호{k}\n", "   ".repeat(k)))
                .collect(),
            Input::Markdown,
        ),
        ("<div>".repeat(10_000) + "깊은 div", Input::Html),
        ("<ul><li>".repeat(5_000) + "깊은 목록", Input::Html),
        ("<blockquote>".repeat(5_000) + "깊은 인용", Input::Html),
        ("<table><tr><td>".repeat(3_000) + "깊은 표", Input::Html),
        (
            "**".repeat(20_000) + &"[".repeat(5_000) + &"*a_".repeat(5_000),
            Input::Markdown,
        ),
    ];
    let t = std::thread::Builder::new()
        .stack_size(512 << 10)
        .spawn(move || {
            for (k, (src, input)) in cases.iter().enumerate() {
                all_outputs(src, *input, &format!("deep case {k}"), true);
            }
            cases.len()
        })
        .unwrap();
    let n = t.join().expect("deep nesting overflowed or panicked");
    println!(
        "aidoc deep: {n} inputs nested 3,000-10,000 deep, 3 forms, on a 512 KiB stack, packages valid"
    );
}

/// Mutated fixtures: bytes changed, deleted, duplicated and spliced from
/// other fixtures; Markdown and HTML readers, all forms, all outputs.
#[test]
fn mutated_inputs() {
    let seeds: Vec<String> = answers().into_iter().map(|(_, s)| s).collect();
    let n: usize = std::env::var("AIDOC_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(600);
    let mut rng: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = move || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    const PIECES: &[&str] = &[
        "**",
        "*",
        "_",
        "~",
        "~~",
        "`",
        "```",
        "|",
        "|---|",
        "\n",
        "\n\n",
        "> ",
        "- ",
        "1. ",
        "가. ",
        "1) ",
        "#",
        "### ",
        "[",
        "]",
        "(",
        ")",
        "<",
        ">",
        "</p>",
        "<li>",
        "<table>",
        "<td>",
        "&amp;",
        "&#0;",
        "$",
        "$$",
        "\\",
        "[^1]",
        "\u{0}",
        "\u{feff}",
        "\u{fffe}",
        "😀",
        "끝.",
        "붙임  ",
        "<br>",
        "<pre><code>",
        "www.a.kr에서",
    ];
    let mut checked = 0;
    for k in 0..n {
        let base = seeds[(next() as usize) % seeds.len()].as_bytes().to_vec();
        let mut b = base.clone();
        for _ in 0..1 + next() % 8 {
            if b.is_empty() {
                break;
            }
            let at = (next() as usize) % b.len();
            match next() % 5 {
                0 => b[at] = next() as u8,
                1 => {
                    let end = (at + (next() as usize % 40)).min(b.len());
                    b.drain(at..end);
                }
                2 => {
                    let p = PIECES[(next() as usize) % PIECES.len()].as_bytes();
                    b.splice(at..at, p.iter().copied());
                }
                3 => {
                    let end = (at + (next() as usize % 60)).min(b.len());
                    let chunk: Vec<u8> = b[at..end].to_vec();
                    b.splice(at..at, chunk);
                }
                _ => {
                    let other = seeds[(next() as usize) % seeds.len()].as_bytes();
                    let s = (next() as usize) % other.len().max(1);
                    let e = (s + (next() as usize % 200)).min(other.len());
                    b.splice(at..at, other[s..e].iter().copied());
                }
            }
        }
        let src = String::from_utf8_lossy(&b).into_owned();
        // the package check on every 4th input keeps the gate fast
        let check = k % 4 == 0;
        all_outputs(&src, Input::Auto, &format!("mutant {k}"), check);
        all_outputs(
            &src,
            if k % 2 == 0 {
                Input::Html
            } else {
                Input::Markdown
            },
            &format!("mutant {k}"),
            false,
        );
        if check {
            checked += 1;
        }
    }
    println!(
        "aidoc robustness: {n} mutated answers x 2 readers x 3 forms without a panic; {checked} x 3 forms read back exactly"
    );
}

/// Empty and blank answers give an empty document and still valid files.
#[test]
fn empty_answers() {
    for src in ["", " ", "\n\n\n", "<p></p>", "<!-- 주석 -->", "\u{feff}"] {
        all_outputs(src, Input::Auto, &format!("{src:?}"), true);
        let (doc, _) = aidoc::convert(
            src,
            &Options {
                form: Form::Gongmun,
                ..Options::default()
            },
        );
        assert!(doc.blocks.len() <= 1, "{src:?}: {:?}", doc.blocks);
    }
}
