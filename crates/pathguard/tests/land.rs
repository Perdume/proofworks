//! Where the OS opens a path: the documented examples of "File path formats
//! on Windows systems" (learn.microsoft.com/dotnet/standard/io/file-path-formats)
//! and the POSIX rules.

use pathguard::land::{Landing, inside, posix, windows};

const CWD: &str = "C:\\cwd\\sub";

fn w(p: &str) -> String {
    windows(CWD, p).to_string()
}

#[test]
fn windows_documented_paths() {
    // Absolute, current-drive-rooted, relative, drive-relative.
    assert_eq!(w("C:\\Documents\\Newsletters\\Summer2018.pdf"), "C:\\Documents\\Newsletters\\Summer2018.pdf");
    assert_eq!(
        w("\\Program Files\\Custom Utilities\\StringFinder.exe"),
        "C:\\Program Files\\Custom Utilities\\StringFinder.exe"
    );
    assert_eq!(w("2018\\January.xlsx"), "C:\\cwd\\sub\\2018\\January.xlsx");
    assert_eq!(w("..\\Publications\\TravelBrochure.pdf"), "C:\\cwd\\Publications\\TravelBrochure.pdf");
    assert_eq!(w("C:Projects\\apilibrary\\apilibrary.sln"), "C:\\cwd\\sub\\Projects\\apilibrary\\apilibrary.sln");
    // Another drive's current directory is its root here (no `=D:` variable).
    assert_eq!(w("D:Projects\\x"), "D:\\Projects\\x");
    // UNC: `..` stops at the share.
    assert_eq!(w("\\\\system07\\C$\\"), "\\\\system07\\C$");
    assert_eq!(w("\\\\Server2\\Share\\Test\\Foo.txt"), "\\\\Server2\\Share\\Test\\Foo.txt");
    assert_eq!(w("\\\\Server2\\Share\\..\\..\\x"), "\\\\Server2\\Share\\x");
    // DOS device paths: the volume segment names the drive or UNC share.
    assert_eq!(w("\\\\.\\C:\\Test\\Foo.txt"), "C:\\Test\\Foo.txt");
    assert_eq!(w("\\\\?\\C:\\Test\\Foo.txt"), "C:\\Test\\Foo.txt");
    assert_eq!(w("\\\\.\\UNC\\Server\\Share\\Test\\Foo.txt"), "\\\\Server\\Share\\Test\\Foo.txt");
    assert_eq!(w("\\\\?\\UNC\\Server\\Share\\Test\\Foo.txt"), "\\\\Server\\Share\\Test\\Foo.txt");
    assert_eq!(
        w("\\\\.\\Volume{b75e2c83-0000-0000-0000-602f00000000}\\Test\\Foo.txt"),
        "\\\\.\\Volume{b75e2c83-0000-0000-0000-602f00000000}\\Test\\Foo.txt"
    );
    // `..` in a `\\.\` path can climb past the volume (the root is `\\.\`).
    assert_eq!(w("\\\\.\\C:\\..\\pipe\\x"), "\\\\.\\pipe\\x");
    // `/` is a separator everywhere except in `\\?\` paths, which are not
    // normalized: `.`/`..` there are names the file system refuses.
    assert_eq!(w("C:/a//b/./c"), "C:\\a\\b\\c");
    assert!(matches!(windows(CWD, "\\\\?\\C:\\a\\..\\b"), Landing::Invalid(_)));
    assert!(matches!(windows(CWD, "\\\\?\\C:\\a/b"), Landing::Drive('C', ref c) if c == &["a/b"]));
    // `//?/` is not the exact `\\?\` prefix, so it is normalized.
    assert_eq!(w("//?/C:/a/../b"), "C:\\b");
    // `\??\` is passed through like `\\?\`.
    assert_eq!(w("\\??\\C:\\x"), "C:\\x");
    // Trimming: inner `x.` loses the dot, the last element its trailing dots
    // and spaces; `...` is a name.
    assert_eq!(w("C:\\a.\\b. ."), "C:\\a\\b");
    assert_eq!(w("C:\\...\\b"), "C:\\...\\b");
    assert_eq!(w("C:\\a\\.. "), "C:\\a");
    // Legacy device names (Windows 10 and earlier).
    assert_eq!(w("C:\\srv\\NUL"), "\\\\.\\NUL");
    assert_eq!(w("com1.txt"), "\\\\.\\com1");
    // Incomplete roots cannot be opened.
    assert!(matches!(windows(CWD, "\\\\server"), Landing::Invalid(_)));
    assert!(matches!(windows(CWD, "\\\\?\\"), Landing::Invalid(_)));
    assert!(matches!(windows(CWD, "1:x"), Landing::Invalid(_)));
    println!("land: Windows documented path forms ok");
}

#[test]
fn windows_inside() {
    let base = windows(CWD, "C:\\srv\\app");
    let yes = [
        "c:\\SRV\\APP\\x",
        "C:\\srv\\app",
        "\\\\?\\C:\\srv\\app\\x",
        "\\\\.\\c:\\srv\\app\\x\\..\\y",
        "C:\\srv\\app.\\x",
    ];
    let no =
        ["C:\\srv\\app2", "D:\\srv\\app", "\\\\host\\C$\\srv\\app", "C:\\srv\\app\\..", "\\\\?\\C:\\srv\\app\\..\\x"];
    for p in yes {
        assert!(inside(&base, &windows(CWD, p)), "{p} should be inside");
    }
    for p in no {
        assert!(!inside(&base, &windows(CWD, p)), "{p} should be outside");
    }
}

#[test]
fn posix_rules() {
    let p = |s: &str| posix("/cwd/sub", s).to_string();
    assert_eq!(p("/a/b/../c"), "/a/c");
    assert_eq!(p("/../../x"), "/x");
    assert_eq!(p("//x"), "/x");
    assert_eq!(p("x/./y/"), "/cwd/sub/x/y");
    assert_eq!(p("../.."), "/");
    assert_eq!(p("a\\..\\b"), "/cwd/sub/a\\..\\b");
    let base = posix("/", "/srv/app");
    assert!(inside(&base, &posix("/", "/srv/app/x/../y")));
    assert!(inside(&base, &posix("/", "/srv/app")));
    assert!(!inside(&base, &posix("/", "/srv/app2")));
    assert!(!inside(&base, &posix("/", "/srv/APP/x")));
}
