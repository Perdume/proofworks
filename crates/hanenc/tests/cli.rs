//! The command line tool.
use std::process::Command;

fn hanenc(args: &[&str], stdin: &[u8]) -> (i32, Vec<u8>, String) {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_hanenc"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), out.stdout, String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn detect_and_convert() {
    let dir = std::env::temp_dir().join(format!("hanenc-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cp949_file = dir.join("orders.csv");
    let text = "주문번호,메모\r\n1,확인✔︎ 😀\r\n";
    let e = hanenc::cp949::encode(text, hanenc::cp949::Fallback::Question);
    std::fs::write(&cp949_file, &e.bytes).unwrap();
    let path = cp949_file.to_str().unwrap();
    let (code, out, _) = hanenc(&["detect", path], b"");
    let out = String::from_utf8(out).unwrap();
    assert_eq!(code, 0);
    assert!(out.contains("cp949 (high confidence)"), "{out}");
    let (code, out, err) = hanenc(&["convert", "--to", "utf-8-bom", path], b"");
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "\u{FEFF}주문번호,메모\r\n1,확인? ?\r\n".as_bytes());
    // UTF-8 to CP949 lists what it could not keep.
    let (code, out, err) = hanenc(&["convert", "--to", "cp949", "-"], text.as_bytes());
    assert_eq!(code, 1);
    assert_eq!(hanenc::cp949::decode(&out).text, "주문번호,메모\r\n1,확인√ ?\r\n");
    assert!(err.contains("2 places CP949 cannot hold") && err.contains("U+2714 U+FE0E"), "{err}");
    let (code, out, _) = hanenc(&["nfc"], "\u{1112}\u{1161}\u{11AB}".as_bytes());
    assert_eq!((code, out), (0, "한".as_bytes().to_vec()));
    let (code, out, _) = hanenc(&["winname", "a:b.txt", "ok.txt"], b"");
    let out = String::from_utf8(out).unwrap();
    assert_eq!(code, 1);
    assert!(out.contains("\"a:b.txt\": forbidden ':' -> \"a_b.txt\"") && out.contains("\"ok.txt\": ok"), "{out}");
    let (code, _, _) = hanenc(&["bogus"], b"");
    assert_eq!(code, 2);
    std::fs::remove_dir_all(&dir).ok();
}
