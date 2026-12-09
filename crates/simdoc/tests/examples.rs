//! The README's examples, run.
use std::process::Command;

#[test]
fn readme_command_line() {
    let d = std::env::temp_dir().join(format!("simdoc-readme-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let prompt = "다음 글을 읽고 자신의 생각을 논리적으로 서술하시오.";
    let shared = "기후 변화는 먼 미래의 일이 아니라 지금 우리 생활을 바꾸고 있는 현실이다";
    std::fs::write(d.join("안내문.txt"), prompt).unwrap();
    std::fs::write(d.join("민수.txt"), format!("{prompt}\n나는 이렇게 생각한다. {shared}. 그래서 실천이 중요하다."))
        .unwrap();
    std::fs::write(d.join("지아.txt"), format!("{prompt}\n첫째,\n{}\n둘째, 끝.", shared.replace(' ', ""))).unwrap();
    std::fs::write(d.join("서준.txt"), format!("{prompt}\n나는 반대 의견을 가지고 있다. 이유는 다음과 같다.")).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_simdoc"))
        .current_dir(&d)
        .args(["--exclude", "안내문.txt", "민수.txt", "지아.txt", "서준.txt"])
        .output()
        .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    let readme = include_str!("../README.md");
    let block = readme
        .split("$ simdoc --exclude 안내문.txt 민수.txt 지아.txt 서준.txt\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    assert_eq!(out, block);
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn readme_library() {
    use simdoc::{Corpus, Options};
    let assignment_text = "다음 글을 읽고 자신의 생각을 논리적으로 서술하시오.";
    let essays = [
        (
            "민수",
            "다음 글을 읽고 자신의 생각을 논리적으로 서술하시오. 기후 변화는 먼 미래의 일이 아니라 지금 우리 생활을 바꾸고 있는 현실이다.",
        ),
        (
            "지아",
            "다음 글을 읽고 자신의 생각을 논리적으로 서술하시오. 첫째, 기후변화는 먼 미래의 일이 아니라, 지금 우리 생활을 바꾸고 있는 현실이다!",
        ),
        ("서준", "다음 글을 읽고 자신의 생각을 논리적으로 서술하시오. 나는 반대한다."),
    ];
    let mut c = Corpus::new(Options::default());
    c.exclude(assignment_text);
    for (name, text) in essays {
        c.add(name, text);
    }
    let pairs = c.pairs(2);
    assert_eq!(pairs.len(), 1);
    let p = &pairs[0];
    assert_eq!((c.id(p.a), c.id(p.b), p.shared_chars), ("민수", "지아", 30));
    assert_eq!(
        &c.text(p.a)[p.spans[0].a.clone()],
        "기후 변화는 먼 미래의 일이 아니라 지금 우리 생활을 바꾸고 있는 현실이다"
    );
    assert_eq!(
        &c.text(p.b)[p.spans[0].b.clone()],
        "기후변화는 먼 미래의 일이 아니라, 지금 우리 생활을 바꾸고 있는 현실이다"
    );
    assert_eq!(p.via, None);
    println!("examples: README command line output and library example reproduced");
}
