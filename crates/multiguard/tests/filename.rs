//! filename::check / sanitize: the traversal and path-safety half of the CANDIDATES-15 gate.
mod common;

use multiguard::filename::{Unsafe, basename, check, sanitize};

#[test]
fn known_names() {
    use Unsafe::*;
    let table: &[(&str, Result<(), Unsafe>, Option<&str>)] = &[
        ("a.txt", Ok(()), Some("a.txt")),
        ("사진.png", Ok(()), Some("사진.png")),
        ("", Err(Empty), None),
        ("../../etc/passwd", Err(Separator), Some("passwd")),
        ("..\\..\\boot.ini", Err(Separator), Some("boot.ini")),
        ("/etc/passwd", Err(Separator), Some("passwd")),
        ("a/", Err(Separator), None),
        ("..", Err(DotName), None),
        (".", Err(DotName), None),
        ("a\u{0}.php", Err(Control), Some("a.php")),
        ("a\t.txt", Err(Control), Some("a.txt")),
        ("a\u{85}.txt", Err(Control), Some("a.txt")),
        ("a\u{200b}.txt", Err(Unprintable), Some("a.txt")),
        ("a\u{feff}.txt", Err(Unprintable), Some("a.txt")),
        ("a\u{a0}.txt", Err(Unprintable), Some("a.txt")),
        ("C:a.txt", Err(Colon), Some("C_a.txt")),
        ("a.txt:evil", Err(Colon), Some("a.txt_evil")),
        ("a<b.txt", Err(WindowsInvalid), Some("a_b.txt")),
        ("con", Err(Reserved), Some("_con")),
        ("NUL.tar.gz", Err(Reserved), Some("_NUL.tar.gz")),
        ("com1.txt", Err(Reserved), Some("_com1.txt")),
        ("LPT²", Err(Reserved), Some("_LPT²")),
        ("console.txt", Ok(()), Some("console.txt")),
        ("a.php.", Err(TrailingDotOrSpace), Some("a.php")),
        ("a.php ", Err(TrailingDotOrSpace), Some("a.php")),
        ("...", Err(TrailingDotOrSpace), None),
        ("-rf", Ok(()), Some("-rf")),
    ];
    for (name, want, safe) in table {
        assert_eq!(check(name), *want, "check({name:?})");
        assert_eq!(sanitize(name).as_deref(), *safe, "sanitize({name:?})");
    }
    assert_eq!(check(&"a".repeat(256)), Err(TooLong));
    let long = format!("{}.tar.gz", "x".repeat(300));
    let s = sanitize(&long).unwrap();
    assert!(s.len() <= 255 && s.ends_with(".gz") && check(&s).is_ok());
    assert_eq!(basename("a/b\\c"), "c");
}

#[test]
fn sanitize_always_yields_a_safe_name() {
    let alphabet: Vec<char> = "ab./\\:*?\"<>| \t\0\u{7f}\u{85}\u{a0}\u{200b}\u{feff}\u{e000}é한😀-_~CONULPT1²".chars().collect();
    let mut r = common::cases::Rng(7);
    let mut unsafe_in = 0;
    for _ in 0..200_000 {
        let n = r.below(12);
        let s: String = (0..n).map(|_| alphabet[r.below(alphabet.len())]).collect();
        unsafe_in += check(&s).is_err() as usize;
        if let Some(t) = sanitize(&s) {
            assert_eq!(check(&t), Ok(()), "sanitize({s:?}) = {t:?}");
            assert_eq!(sanitize(&t).as_deref(), Some(t.as_str()), "not idempotent on {s:?}");
        }
        if check(&s).is_ok() {
            assert_eq!(sanitize(&s).as_deref(), Some(s.as_str()), "a safe name must be kept: {s:?}");
        }
    }
    eprintln!("filename sanitizer: 200000 random names ({unsafe_in} unsafe): every sanitized name is safe, sanitizing is idempotent, safe names are kept");
}
