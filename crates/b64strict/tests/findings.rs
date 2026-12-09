//! Every reading quoted in FINDINGS.md, checked against the models. The quoted strings are
//! part of the oracle corpus (tests/common/corpus.rs QUOTED), so the record pins each of
//! these readings to the real runtime.

use b64strict::model::Model::{self, *};
use b64strict::{STANDARD, URL_SAFE};

fn reads(s: &[u8], ms: &[Model], want: Option<&[u8]>) {
    for &m in ms {
        assert_eq!(m.decode(s).as_deref(), want, "{} on {:?}", m.name(), String::from_utf8_lossy(s));
    }
}

const ALL_STD_PADDED_OK: [Model; 1] = [GoStd];

#[test]
fn f1_unused_bits() {
    // "aGVsbG8=" and "aGVsbG9=" (and "Zg==" / "Zh==") are one value to most decoders.
    let lenient = [
        Python,
        PythonValidate,
        PythonUrlsafe,
        GoStd,
        GoUrl,
        Node,
        NodeUrl,
        NodeAtob,
        Whatwg,
        Java,
        JavaUrl,
        JavaMime,
        Ruby,
        Php,
        PhpStrict,
        Perl,
        PerlUrl,
    ];
    reads(b"aGVsbG9=", &lenient, Some(b"hello"));
    reads(b"Zh==", &lenient, Some(b"f"));
    reads(b"aGVsbG9=", &[GoStdStrict, GoUrlStrict, RubyStrict, RubyUrlsafe], None);
    assert!(STANDARD.decode("aGVsbG9=").is_err());
    let _ = ALL_STD_PADDED_OK;
    let n = Model::ALL.iter().filter(|m| m.decode(b"aGVsbG9=").as_deref() == Some(b"hello")).count();
    assert_eq!(n, 17);
}

#[test]
fn f2_padding_inside_three_way_split() {
    reads(b"ab==cd", &[Python, PythonUrlsafe, Php], Some(b"i\xb7\x1d"));
    reads(b"ab==cd", &[Node, NodeUrl, Ruby, Perl, PerlUrl], Some(b"i"));
    reads(
        b"ab==cd",
        &[PythonValidate, GoStd, GoStdStrict, NodeAtob, Whatwg, Java, JavaMime, RubyStrict, PhpStrict],
        None,
    );
}

#[test]
fn f3_other_alphabet_silently_dropped() {
    reads(b"-_-_aGk=", &[Python, JavaMime, Ruby, Php, Perl], Some(b"hi"));
    reads(b"-_-_aGk=", &[PythonUrlsafe, GoUrl, Node, NodeUrl, JavaUrl, RubyUrlsafe, PerlUrl], Some(b"\xfb\xff\xbfhi"));
    reads(b"-_-_aGk=", &[PythonValidate, GoStd, NodeAtob, Whatwg, Java, RubyStrict, PhpStrict], None);
    assert_eq!(URL_SAFE.decode("-_-_aGk=").unwrap(), b"\xfb\xff\xbfhi");
}

#[test]
fn f4_data_after_padding() {
    reads(b"aGVsbG8=aGVsbG8=", &[Node, NodeUrl, Ruby, Perl, PerlUrl], Some(b"hello"));
    reads(b"aGVsbG8=aGVsbG8=", &[Php], Some(b"hello\x1a\x19\x5b\x1b\x1b"));
    reads(b"YWRtaW4=.ZXZpbA==", &[Node, Ruby, Perl], Some(b"admin"));
    let accept = Model::ALL.iter().filter(|m| m.decode(b"aGVsbG8=aGVsbG8=").is_some()).count();
    assert_eq!(accept, 6);
}

#[test]
fn f5_node_never_fails() {
    for s in [&b"!!!!"[..], b"+/+/a", b"aGVsbG8!!", b"", b"=", b"\x80\xff"] {
        assert!(Node.decode(s).is_some());
    }
    reads(b"!!!!", &[Node, NodeUrl, Ruby, Php, Perl], Some(b""));
    reads(b"+/+/a", &[Node, NodeUrl, Ruby, Php, Perl], Some(b"\xfb\xff\xbf"));
    reads(b"aGVsbG8!!", &[Node, JavaMime, Ruby, Php, Perl], Some(b"hello"));
}

#[test]
fn f6_go_strict_skips_newlines() {
    reads(b"aGVs\nbG8=", &[GoStd, GoStdStrict], Some(b"hello"));
    reads(b"aGVs\r\nbG8=", &[GoStd, GoStdStrict], Some(b"hello"));
    reads(b"\n", &[GoStdStrict], Some(b""));
}

#[test]
fn f8_php_strict_is_lenient() {
    reads(b"aGVs bG8=", &[PhpStrict, NodeAtob, Whatwg, Python], Some(b"hello"));
    reads(b"aGVsbG8", &[PhpStrict, Java, NodeAtob], Some(b"hello"));
    reads(b"aGVsbG8", &[Python, PythonValidate, GoStd, RubyStrict], None);
}

#[test]
fn f9_python_validate() {
    reads(b"QUJD\nREVG", &[Python, GoStd, GoStdStrict, NodeAtob, PhpStrict], Some(b"ABCDEF"));
    reads(b"QUJD\nREVG", &[PythonValidate, Java, RubyStrict], None);
    reads(b"Zh", &[Java, NodeAtob, PhpStrict, Node, GoRawStd], Some(b"f"));
}
