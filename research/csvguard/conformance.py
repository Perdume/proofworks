#!/usr/bin/env python3
"""Build crates/csvguard/conformance/cases.jsonl: named CSV inputs, what the eight real
readers return for each, the RFC 4180 table and the portable-profile rules csvguard reports.

    cargo build --release -p csvguard
    python3 research/csvguard/conformance.py [--check]

One JSON object per line: {"id", "input", "note", "rfc", "issues", "rules",
"strict_rules", "readers": {reader: {"rows", "err", "row_count"?}}}. Rows past the 20th
are cut ("row_count" keeps the real number). --check compares with the file instead of
writing it (exit 1 on drift). tests/conformance.rs checks the models against it.
"""
import json, os, subprocess, sys
import run

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "crates/csvguard/conformance/cases.jsonl")
BIN = os.path.join(ROOT, "target/release/csvguard")

CASES = [
    # RFC 4180 section 2, read alike by everyone
    ("rfc-crlf", "aaa,bbb,ccc\r\nzzz,yyy,xxx\r\n", "2.1: records end in CRLF"),
    ("rfc-no-final-break", "aaa,bbb,ccc\r\nzzz,yyy,xxx", "2.2: the last record may lack a line break"),
    ("rfc-spaces", "aaa , bbb ,ccc\r\n", "2.4: spaces are part of a field"),
    ("rfc-quoted", "\"aaa\",\"bbb\",\"ccc\"\r\nzzz,yyy,xxx\r\n", "2.5: fields may be quoted"),
    ("rfc-quoted-crlf", "\"aaa\",\"b\r\nbb\",\"ccc\"\r\nzzz,yyy,xxx\r\n", "2.6: CRLF inside quotes (Go drops the CR)"),
    ("rfc-quoted-lf", "\"aaa\",\"b\nbb\",\"ccc\"\nzzz,yyy,xxx\n", "2.6 with LF line breaks: read alike but for papaparse's final row"),
    ("rfc-doubled-quote", "\"aaa\",\"b\"\"bb\",\"ccc\"\r\n", "2.7: a quote inside quotes is doubled"),
    ("lf", "a,b\nc,d\n", "LF line breaks"),
    ("lf-no-final-break", "a,b\nc,d", "no final line break: the strict profile's shape"),
    ("quoted-empty-line", "a\n\"\"\nb\n", "a quoted empty value on its own line is a row, not a blank line"),
    # Byte order mark, empty input
    ("bom", "\ufeffid,name\n1,x\n", "B01: five readers keep the BOM in the first field"),
    ("empty", "", "E01: pandas fails on an empty document"),
    ("only-line-break", "\n", "one blank line: seven different readings"),
    # Quotes
    ("bare-quote", "a,b\"c\n", "R01: quote inside an unquoted field"),
    ("space-before-quote", "a, \"b\"\n", "R01: PHP skips the space and reads the quoted value"),
    ("text-after-quote", "\"a\"b,c\n", "R02: text after the closing quote"),
    ("text-after-quote-nul", "\"a\"\x00b,c\n", "R02: csv-parse lets a NUL after a closing quote pass"),
    ("unterminated", "a,\"b\n", "R03: unterminated quoted field"),
    ("backslash-escaped-quote", "\"b\\\"c\",d\n", "R02/X01: backslash-escaped quote (MySQL-style export): four readings"),
    ("backslash-before-closing-quote", "\"C:\\temp\\\",x\n", "X01: a quoted value ending in a backslash swallows the closing quote in PHP"),
    ("backslash-doubled-quote", "\"a\\\"\"\",b\n", "X01: PHP reads \\\" as an escaped quote"),
    # Line breaks
    ("crlf-in-quotes-lf-file", "a,\"x\r\ny\"\nb,c\n", "C01: Go drops the CR; Ruby picks CRLF as row separator from inside the quotes"),
    ("bare-cr", "a,b\rc,d", "C01: a lone CR ends a record for five readers, not for Go and PHP"),
    ("bare-cr-final", "a,b\rc,d\r", "C01: classic Mac line breaks"),
    ("cr-in-quotes", "a,\"x\ry\"\nb,c\n", "C01: Ruby picks CR as row separator from inside the quotes"),
    ("mixed-breaks", "a,b\r\nc,d\ne,f\n", "L01: CRLF then LF"),
    ("lf-in-quotes-before-crlf", "\"x\ny\",b\r\nc,d\r\n", "L02: Ruby takes the LF inside quotes as the row separator"),
    # Blank lines and whitespace
    ("blank-line", "a,b\n\nc,d\n", "K01: [], [null], [\"\"], skipped, or an error"),
    ("blank-line-one-column", "a\n\nc\n", "K01 in a one-column file"),
    ("whitespace-line", "a\n \nc\n", "K02: pandas skips a line of spaces"),
    ("cr-space-loop", ",\n\r a", "pandas up to 3.0 returned 262,145 rows for these 5 bytes; 3.1 returns two"),
    ("buffer-overflow", "x\ny\r  a", "pandas up to 3.0 failed with 'Buffer overflow caught'; 3.1 returns three rows"),
    # Field counts
    ("ragged-short", "a,b\nc\n", "F01: errors, padding or ragged rows"),
    ("ragged-long", "a,b\nc,d,e\n", "F01: pandas fails on a long row"),
    # Values
    ("nul", "a,b\x00c\n", "a NUL in a value: read alike since pandas 3.1 (up to 3.0 pandas cut the value at the NUL)"),
    ("empty-unquoted", "a,,c\n", "Z01: Ruby reads nil"),
    ("empty-quoted", "a,\"\",c\n", "a quoted empty value is \"\" everywhere"),
    ("final-line-break", "a,b,c\n", "T01: papaparse adds a row [\"\"]"),
    ("one-column", "a\nb", "P02: papaparse reports UndetectableDelimiter"),
    ("semicolon-guess", "a;b;c,d\ne;f;g,h\n", "P01: papaparse splits on ';'"),
    ("semicolon-quoted", "\"a;b;c\",d\n\"e;f;g\",h\n", "P01 avoided by quoting"),
    ("tab-guess", "a\tb\tc,d\ne\tf\tg,h\n", "P01: papaparse splits on TAB"),
    ("non-ascii", "名前,値\né,\u00a0x\u2028y\n", "non-ASCII, NBSP and U+2028 read alike"),
]


def csvguard(cmd, data):
    p = subprocess.run([BIN, *cmd, "-"], input=data, capture_output=True)
    return p.stdout.decode("utf-8")


def build():
    docs = [c[1].encode("utf-8") for c in CASES]
    res = run.run_all(docs)
    lines = []
    for k, (cid, text, note) in enumerate(CASES):
        d = docs[k]
        rfc = [json.loads(l) for l in csvguard(["read"], d).splitlines()]
        rules = sorted({l.split(" ")[1] for l in csvguard(["check"], d).splitlines()})
        strict = sorted({l.split(" ")[1] for l in csvguard(["check", "--strict"], d).splitlines()})
        readers = {}
        for o in run.ORACLES:
            r = res[o][k]
            entry = {"rows": r["rows"][:20], "err": r["err"]}
            if len(r["rows"]) > 20:
                entry["row_count"] = len(r["rows"])
            readers[o] = entry
        case = {"id": cid, "input": text, "note": note, "rfc": rfc, "rules": rules, "strict_rules": strict, "readers": readers}
        lines.append(json.dumps(case, ensure_ascii=False) + "\n")
    return "".join(lines)


def main():
    text = build()
    if "--check" in sys.argv:
        old = open(OUT, encoding="utf-8").read()
        if old != text:
            print("conformance/cases.jsonl differs from what the real readers return now")
            sys.exit(1)
        print(f"conformance: {len(CASES)} cases, real readers unchanged")
        return
    open(OUT, "w", encoding="utf-8").write(text)
    print(f"wrote {OUT}: {len(CASES)} cases")


if __name__ == "__main__":
    main()
