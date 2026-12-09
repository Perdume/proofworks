#!/usr/bin/env python3
"""Reference digests for the hanenc gate, from three independent sources.

Usage: oracle.py DATA_DIR (--write | --check) DIGESTS_TSV

  1. WHATWG index-euc-kr.txt, through a direct Python port of the Encoding Standard's
     euc-kr decoder and encoder (not Python's own codec):
        cp949-decode-pairs    all 32,256 sequences lead 0x81..=0xFE, trail 0x00..=0xFF
        cp949-decode-single   all 256 single bytes
        cp949-encode-scalars  every Unicode scalar value
     and Microsoft CP437.TXT (checked against Python's cp437): cp437-decode-single
  2. Chromium (Playwright's build): TextDecoder('euc-kr') on the same inputs must give the same
     two decode digests. Node 22 (ICU 78, Unicode 17): String.prototype.normalize on every
     scalar value gives nfc-scalars nfd-scalars nfkc-scalars nfkd-scalars. (Node's own
     TextDecoder('euc-kr') is not an oracle: it reads KS X 1001 only, see FINDINGS.md; the
     number of sequences where it differs from WHATWG is printed for the record.)
  3. Microsoft CP949.TXT and Python's cp949 codec: the two-byte mapping must equal the
     WHATWG index on all 17,048 codes, and Python's encoder must agree with WHATWG's on
     every scalar value that WHATWG can encode.

Serialization (tests/tables.rs uses the same): decode and normalization results are, per
input in order, a u32 LE count of code points and then each code point as u32 LE; encode
results are, per scalar value, a u8 length (0 = cannot encode) and the bytes.

--write records the digests; --check fails if a recorded digest no longer matches (oracle
drift) or if the sources disagree.
"""
import hashlib
import json
import os
import struct
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def load_index(data):
    index = {}
    for raw in open(os.path.join(data, "index-euc-kr.txt"), encoding="utf-8"):
        if raw.startswith("#") or not raw.strip():
            continue
        p, cp = raw.split()[:2]
        index[int(p)] = int(cp, 16)
    return index


def whatwg_decode(bs, index):
    """Encoding Standard 'euc-kr decoder', with error mode replacement."""
    out = []
    queue = list(bs)
    lead = 0
    i = 0
    while True:
        if i >= len(queue):
            if lead != 0:
                out.append(0xFFFD)
            return out
        byte = queue[i]
        i += 1
        if lead != 0:
            pointer = None
            if 0x41 <= byte <= 0xFE:
                pointer = (lead - 0x81) * 190 + (byte - 0x41)
            lead = 0
            cp = index.get(pointer) if pointer is not None else None
            if cp is not None:
                out.append(cp)
                continue
            if byte < 0x80:
                i -= 1  # restore byte to the queue
            out.append(0xFFFD)
            continue
        if byte < 0x80:
            out.append(byte)
        elif 0x81 <= byte <= 0xFE:
            lead = byte
        else:
            out.append(0xFFFD)


def whatwg_encoder(index):
    first = {}
    for p in sorted(index):
        first.setdefault(index[p], p)

    def encode(cp):
        if cp < 0x80:
            return bytes([cp])
        p = first.get(cp)
        if p is None:
            return None
        return bytes([p // 190 + 0x81, p % 190 + 0x41])
    return encode


def ser(cps):
    return struct.pack("<I", len(cps)) + b"".join(struct.pack("<I", c) for c in cps)


def scalars():
    for cp in range(0x110000):
        if not 0xD800 <= cp <= 0xDFFF:
            yield cp


def whatwg_digests(index):
    out = {}
    h = hashlib.sha256()
    n = 0
    for lead in range(0x81, 0xFF):
        for trail in range(0x100):
            h.update(ser(whatwg_decode(bytes([lead, trail]), index)))
            n += 1
    out["cp949-decode-pairs"] = (n, h.hexdigest())
    h = hashlib.sha256()
    for b in range(0x100):
        h.update(ser(whatwg_decode(bytes([b]), index)))
    out["cp949-decode-single"] = (256, h.hexdigest())
    enc = whatwg_encoder(index)
    h = hashlib.sha256()
    n = 0
    for cp in scalars():
        e = enc(cp)
        h.update(bytes([0]) if e is None else bytes([len(e)]) + e)
        n += 1
    out["cp949-encode-scalars"] = (n, h.hexdigest())
    return out


def cp437_digest(data):
    table = {}
    for raw in open(os.path.join(data, "CP437.TXT"), encoding="latin-1"):
        parts = raw.split("#", 1)[0].split()
        if len(parts) >= 2 and parts[0].startswith("0x"):
            table[int(parts[0], 16)] = int(parts[1], 16)
    problems = []
    h = hashlib.sha256()
    for b in range(0x100):
        h.update(ser([table[b]]))
        if bytes([b]).decode("cp437") != chr(table[b]):
            problems.append(f"Python cp437 decodes {b:#04x} as {bytes([b]).decode('cp437')!r}, CP437.TXT as U+{table[b]:04X}")
    return (256, h.hexdigest()), problems


def cross_check(data, index):
    pairs = {(p // 190 + 0x81, p % 190 + 0x41): cp for p, cp in index.items()}
    ms = {}
    for raw in open(os.path.join(data, "CP949.TXT"), encoding="latin-1"):
        parts = raw.split("#", 1)[0].split()
        if len(parts) < 2 or not parts[1].startswith("0x"):
            continue
        b = int(parts[0], 16)
        if b > 0xFF:
            ms[(b >> 8, b & 0xFF)] = int(parts[1], 16)
    py = {}
    for lead in range(0x81, 0xFF):
        for trail in range(0x100):
            try:
                s = bytes([lead, trail]).decode("cp949")
            except UnicodeDecodeError:
                continue
            if len(s) == 1:
                py[(lead, trail)] = ord(s)
    problems = []
    for name, other in (("Microsoft CP949.TXT", ms), ("Python cp949", py)):
        if other != pairs:
            diff = [k for k in set(pairs) | set(other) if pairs.get(k) != other.get(k)]
            problems.append(f"{name} differs from WHATWG on {len(diff)} codes, e.g. {sorted(diff)[:5]}")
    enc = whatwg_encoder(index)
    py_extra = []
    for cp in scalars():
        w = enc(cp)
        try:
            p = chr(cp).encode("cp949")
        except UnicodeEncodeError:
            p = None
        if w is not None and p != w:
            problems.append(f"Python cp949 encodes U+{cp:04X} as {p!r}, WHATWG as {w!r}")
        elif w is None and p is not None:
            py_extra.append(cp)
    return problems, len(ms), len(py), py_extra


def main():
    data, mode, path = sys.argv[1], sys.argv[2], sys.argv[3]
    index = load_index(data)
    digests = whatwg_digests(index)
    node = json.loads(subprocess.run(["node", os.path.join(HERE, "oracle_node.mjs")], check=True,
                                     capture_output=True, text=True).stdout)
    browser = json.loads(subprocess.run(["node", os.path.join(HERE, "oracle_browser.cjs")], check=True,
                                        capture_output=True, text=True).stdout)
    problems, n_ms, n_py, py_extra = cross_check(data, index)
    digests["cp437-decode-single"], p437 = cp437_digest(data)
    problems += p437
    for key in ("cp949-decode-pairs", "cp949-decode-single"):
        if tuple(browser[key]) != digests[key]:
            problems.append(f"Chromium TextDecoder('euc-kr') {key} {browser[key]} != WHATWG index {digests[key]}")
        if tuple(node[key]) != digests[key]:
            print(f"note: Node TextDecoder('euc-kr') {key} differs from WHATWG (known, FINDINGS.md)")
    for key in ("nfc-scalars", "nfd-scalars", "nfkc-scalars", "nfkd-scalars"):
        digests[key] = tuple(node[key])
    print(f"WHATWG index: {len(index)} codes; Microsoft CP949.TXT {n_ms}; Python cp949 {n_py}; "
          f"Chromium {browser['chromium']}; Node ICU {node['icu']} (Unicode {node['unicode']})")
    if py_extra:
        print(f"note: Python cp949 also encodes {len(py_extra)} scalar values WHATWG does not "
              f"(e.g. {', '.join('U+%04X' % c for c in py_extra[:6])}); the gate follows WHATWG")
    if problems:
        for p in problems:
            print("DISAGREE:", p)
        sys.exit(1)
    print("sources agree: WHATWG index = Chromium TextDecoder = Microsoft CP949.TXT = Python cp949 (two-byte map)")
    source = {"cp949-decode-pairs": "WHATWG index-euc-kr (= Chromium TextDecoder)",
              "cp949-decode-single": "WHATWG index-euc-kr (= Chromium TextDecoder)",
              "cp949-encode-scalars": "WHATWG index-euc-kr",
              "cp437-decode-single": "Microsoft CP437.TXT (= Python cp437)",
              "nfc-scalars": f"Node ICU {node['icu']}", "nfd-scalars": f"Node ICU {node['icu']}",
              "nfkc-scalars": f"Node ICU {node['icu']}", "nfkd-scalars": f"Node ICU {node['icu']}"}
    lines = ["# name\titems\tsha256\tsource  (research/hanenc/oracle.py; serialization in its docstring)"]
    for key in sorted(digests):
        n, h = digests[key]
        lines.append(f"{key}\t{n}\t{h}\t{source[key]}")
    text = "\n".join(lines) + "\n"
    if mode == "--write":
        open(path, "w").write(text)
        print(f"wrote {path}")
    else:
        recorded = open(path).read()
        if recorded != text:
            print("DRIFT: recorded digests differ from a fresh oracle run")
            print(text)
            sys.exit(1)
        print(f"oracle digests match {path} ({len(digests)} digests)")


if __name__ == "__main__":
    main()
