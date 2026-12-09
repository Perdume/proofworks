//! Generator -> writer -> reader round trip in every format: the reader must
//! give back exactly the generated messages (time, sender, kind, text),
//! number their lines, and mark none of them as doubtful except where the
//! name rule is expected to fire.

use kakaolog::synth::{Options, synth};
use kakaolog::{Format, Kind, Reason, parse};

fn seeds() -> u64 {
    std::env::var("KAKAOLOG_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(60)
}

#[test]
fn roundtrip_every_format() {
    let mut total = 0usize;
    let mut name_only = 0usize;
    let mut per_format = Vec::new();
    for f in Format::ALL {
        let mut n = 0usize;
        for seed in 0..seeds() {
            let s = synth(&Options::new(f, 300 + (seed as usize * 37) % 700, seed));
            let (text, first_lines) = s.render();
            let chat = parse(text.as_bytes());
            assert_eq!(chat.format, f, "seed {seed}: detected {:?}", chat.format);
            assert!(
                chat.unparsed.is_empty(),
                "{f:?} seed {seed}: unparsed {:?}",
                &chat.unparsed[..chat.unparsed.len().min(5)]
            );
            if f != Format::Csv {
                assert_eq!(chat.room.as_deref(), Some(s.room.as_str()));
                assert_eq!(chat.saved.as_deref(), Some(s.saved.as_str()));
            }
            assert_eq!(chat.messages.len(), s.msgs.len(), "{f:?} seed {seed}");
            for (k, (got, want)) in chat.messages.iter().zip(&s.msgs).enumerate() {
                let ctx = || format!("{f:?} seed {seed} message {k}: got {got:?}\nwant {want:?}");
                assert_eq!(got.at, want.at, "{}", ctx());
                assert_eq!(got.sec, want.sec, "{}", ctx());
                assert_eq!(got.timed, want.timed, "{}", ctx());
                assert_eq!(got.sender, want.sender, "{}", ctx());
                assert_eq!(got.kind, want.kind, "{}", ctx());
                assert_eq!(got.text, want.text, "{}", ctx());
                assert_eq!(got.line_no, first_lines[k], "{}", ctx());
                let extra = want.text.matches('\n').count() as u32;
                assert_eq!(got.last_line, got.line_no + extra, "{}", ctx());
                // A clean chat has no pasted lines: only the name rule (a
                // person's first message in the same minute as the message
                // before) may fire.
                if let Some(d) = got.doubt {
                    assert!(
                        !d.contains(Reason::ORDER | Reason::DATE | Reason::DAY | Reason::TRAIL),
                        "{}",
                        ctx()
                    );
                    name_only += 1;
                }
                if got.kind == Kind::System {
                    assert!(got.sender.is_empty());
                }
            }
            n += s.msgs.len();
        }
        per_format.push(format!("{} {}", f.id(), n));
        total += n;
    }
    println!(
        "roundtrip: {total} generated messages in {} formats read back identically ({}); {name_only} carry a name mark ({:.3}%)",
        Format::ALL.len(),
        per_format.join(", "),
        100.0 * name_only as f64 / total as f64
    );
}

#[test]
fn crlf_bom_and_utf16_read_the_same() {
    let s = synth(&Options::new(Format::PcKo, 400, 7));
    let (text, _) = s.render();
    let base = parse(text.as_bytes());
    let crlf = text.replace('\n', "\r\n");
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend_from_slice(crlf.as_bytes());
    let mut le = vec![0xFF, 0xFE];
    for u in text.encode_utf16() {
        le.extend_from_slice(&u.to_le_bytes());
    }
    let mut be = vec![0xFE, 0xFF];
    for u in text.encode_utf16() {
        be.extend_from_slice(&u.to_be_bytes());
    }
    for (name, bytes) in [("crlf+bom", bom), ("utf-16le", le), ("utf-16be", be)] {
        let c = parse(&bytes);
        assert_eq!(c.messages, base.messages, "{name}");
        assert_eq!(c.room, base.room, "{name}");
    }
    println!("roundtrip: CRLF + BOM, UTF-16LE and UTF-16BE copies read the same as LF UTF-8");
}
