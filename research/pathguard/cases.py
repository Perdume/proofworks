"""Inputs for the pathguard oracle corpus (deterministic; no arguments).

Every probe reads cases.txt: one user-supplied path per line, joined to the
fixed bases /srv/app (POSIX APIs) and C:\\srv\\app (Windows APIs).

The inputs are strings over path tokens, so they cover exactly the space the
escape search in crates/pathguard/src/search.rs walks:

  - every string of 1..3 tokens over the full alphabet,
  - every string of 4 tokens over the core alphabet,
  - 1000 seeded random strings of 4..8 tokens over the full alphabet,
  - hand-picked inputs (device paths, UNC, decode payloads, CVE shapes).
"""

import random

FULL = ["x", ".", "..", "/", "\\", "app", "app2", "C:", "c:", "D:", "?", " ", "%2e", "%2f", "%5c", "NUL"]
CORE = ["x", ".", "..", "/", "\\"]

HAND = [
    "",
    "/etc/passwd",
    "../../etc/passwd",
    "..\\..\\Windows\\win.ini",
    "../app2/secret",
    "..\\app2\\secret",
    "....//....//etc/passwd",
    "..././..././etc/passwd",
    "%2e%2e/%2e%2e/etc/passwd",
    "%2e%2e%2f%2e%2e%2fetc%2fpasswd",
    "%252e%252e/etc/passwd",
    "..%2f..%2fetc%2fpasswd",
    "..%5c..%5cWindows",
    "%2fetc%2fpasswd",
    "%E2%80%AE",
    "%",
    "%zz",
    "%2",
    "%C0%AE%C0%AE/",
    "+",
    "a+b%20c",
    "C:\\Windows\\win.ini",
    "C:/Windows/win.ini",
    "C:Windows",
    "c:..\\x",
    "D:\\x",
    "D:x",
    "\\x",
    "/x",
    "\\\\server\\share\\x",
    "//server/share/x",
    "\\\\server\\share",
    "\\\\server",
    "\\\\?\\C:\\srv\\app\\x",
    "\\\\?\\C:\\srv\\app\\..\\..\\x",
    "\\\\?\\C:\\x",
    "\\\\?\\UNC\\server\\share\\x",
    "\\\\.\\C:\\x",
    "\\\\.\\NUL",
    "\\\\.\\pipe\\x",
    "\\??\\C:\\x",
    "\\\\?\\..\\x",
    "//?/C:/x",
    "\\\\.\\..\\x",
    "NUL",
    "nul.txt",
    "CON",
    "con:",
    "COM1",
    "COM1.log",
    "LPT9",
    "AUX ",
    "CONIN$",
    "a/../C:x",
    "a/../C:/x",
    "a\\..\\C:x",
    "x/../../app2",
    "x/../NUL",
    "./C:x",
    "x:y",
    "x::$DATA",
    "x.",
    "x. ",
    "x .",
    "...",
    "....",
    ". .",
    ".. ",
    " ..",
    "..\\",
    "../",
    "x/",
    "x\\",
    "x//y",
    "x\\\\y",
    "//x",
    "///x",
    "////x",
    "\\\\\\x",
    "~",
    "~/x",
    "$HOME",
    "app/../app2",
    "../app",
    "../app/",
    "../app/x",
    "../../srv/app/x",
    "../../srv/app2/x",
    "..\\..\\srv\\app2\\x",
    "../app.",
    "..\\app.\\x",
    "..\\APP\\x",
    "..\\app \\x",
    "C:\\srv\\app2\\x",
    "c:\\SRV\\APP\\x",
    "/srv/app",
    "/srv/app/x",
    "/srv/app2",
    "/srv/app/../app2",
    "/srv/app/../../x",
    "\\\\?",
    "\\\\?\\",
    "\\\\.",
    "\\\\.\\",
    "\\\\?\\C:",
    "\\\\?\\c:x",
    "\\\\.\\C:",
    "\\??\\",
    "\\\\?\\UNC",
    "\\\\?\\UNC\\",
    "\\\\server\\",
    "\\\\server\\share\\..\\..\\x",
    "//server/share/../../x",
    "\\\\.\\C:\\..\\..\\x",
    "\\\\?\\C:\\..\\x",
    "C:..",
    "C:..\\..",
    "C:\\..",
    "C:\\..\\..",
    "C:",
    "C:\\",
    "C:/",
    "c:",
    "1:x",
    "CC:x",
    ":x",
    "C:x:y",
    "?:x",
    "\\?\\x",
    "\\\\x\\y\\z",
    "\\/x/y/z",
    "/\\x\\y\\z",
    "\\\\x/y/z",
    # Non-ASCII: case mappings that change length, astral characters, device
    # names with superscript digits, decoded surrogates, overlongs and
    # truncated sequences.
    "\u0130",
    "\u0130\\..\\..\\x",
    "\u212a",
    "\U0001d4b3",
    "\U0001d4b3:x",
    "\u00e9:x",
    "\u0131:x",
    "COM\u00b9",
    "com\u00b9.txt",
    "LPT\u00b2:",
    "\u1e9e",
    "x\u00a0",
    "NUL\u00e9",
    "NUL\U0001d4b3",
    "%F0%9D%92%B3",
    "%ED%A0%80",
    "%e9",
    "\u00e9%2e%2e",
    "%F0%9D%92",
    "%F0%9D%92x",
    "%F4%90%80%80",
    "%E0%80%AF",
    "%F0%80%80%AF",
    "%C2",
    "%C2x",
    "%E2%82",
    "%E2%82x",
    "%F8%88%80%80%80",
    "%80%BF",
    "%FF",
]


def strings(alphabet, n):
    out = [""]
    for _ in range(n):
        out = [s + t for s in out for t in alphabet]
    return out


def main():
    seen = set()
    cases = []

    def add(s):
        if s not in seen:
            seen.add(s)
            cases.append(s)

    for s in HAND:
        add(s)
    for n in (1, 2, 3):
        for s in strings(FULL, n):
            add(s)
    for s in strings(CORE, 4):
        add(s)
    rng = random.Random(20261209)
    for _ in range(1000):
        add("".join(rng.choice(FULL) for _ in range(rng.randint(4, 8))))
    for s in cases:
        assert "\t" not in s and "\n" not in s
    with open("cases.txt", "w", encoding="utf-8", newline="\n") as f:
        for s in cases:
            f.write(s + "\n")
    print(f"cases.txt: {len(cases)} inputs")


if __name__ == "__main__":
    main()
