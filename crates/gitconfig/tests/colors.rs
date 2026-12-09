//! `lint`'s color hazards against what git 2.43 does with each color key
//! (research/gitconfig/color/slots.sh): a key whose bad value made git die
//! gets `BadColor` (or `UnknownGrepColor`), a key git ignored gets nothing.

use gitconfig::lint::{Hazard, lint};

const MEASURED: &str = include_str!("../../../research/gitconfig/color/slots.LOG.txt");

fn color_findings(doc: &[u8]) -> Vec<Hazard> {
    lint(doc)
        .unwrap()
        .into_iter()
        .map(|f| f.hazard)
        .filter(|h| {
            matches!(
                h,
                Hazard::BadColor
                    | Hazard::ShortHexColor
                    | Hazard::UnknownGrepColor
                    | Hazard::CommentedHexColor
            )
        })
        .collect()
}

#[test]
fn color_slots_match_git() {
    let mut checked = 0;
    for line in MEASURED.lines() {
        let Some((prefix, rest)) = line.split_once(' ') else {
            continue;
        };
        let Some((section, group)) = prefix.split_once('.') else {
            continue;
        };
        if !(section == "color" || group == "color") {
            continue;
        }
        for tok in rest.split_whitespace() {
            let Some((slot, code)) = tok.split_once('=') else {
                continue;
            };
            let Ok(code) = code.parse::<u8>() else {
                continue;
            };
            let doc = format!("[{section} \"{group}\"]\n\t{slot} = nonsense\n");
            let got = color_findings(doc.as_bytes());
            let want: &[Hazard] = match (code, group, slot) {
                (0, ..) => &[],
                (128, "grep", "madeup") => &[Hazard::UnknownGrepColor],
                (128, ..) => &[Hazard::BadColor],
                _ => panic!("exit {code} in {line}"),
            };
            assert_eq!(got, want, "{prefix}.{slot}: git exited {code}");
            // A value git reads is fine at every key, except an unknown
            // grep slot, which dies whatever the value.
            let ok = format!("[{section} \"{group}\"]\n\t{slot} = \"bold #ff8800\"\n");
            let unknown_grep = group == "grep" && slot == "madeup";
            assert_eq!(
                color_findings(ok.as_bytes()),
                if unknown_grep { want } else { &[] },
                "{prefix}.{slot}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 88, "measured keys in slots.LOG.txt");
    println!("color slots: lint agrees with git 2.43 on {checked} measured keys");
}

#[test]
fn color_values() {
    let one = |v: &str| color_findings(format!("[color \"diff\"]\n\tmeta = {v}\n").as_bytes());
    assert_eq!(one("bold red"), []);
    assert_eq!(one("\"#f80\""), [Hazard::ShortHexColor]);
    assert_eq!(one("\"#ff8800\""), []);
    assert_eq!(one("bold #ff8800"), [Hazard::CommentedHexColor]);
    assert_eq!(one("#f80"), [Hazard::CommentedHexColor]);
    assert_eq!(one("bold # not a color"), []);
    assert_eq!(one("Bold"), [Hazard::BadColor]);
    assert_eq!(one("bold underline"), [Hazard::BadColor]);
    assert_eq!(one("red blue green"), [Hazard::BadColor]);
}
