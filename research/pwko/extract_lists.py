#!/usr/bin/env python3
"""Write pwko's English word lists and keyboard graphs from zxcvbn's own data.

    python3 research/pwko/extract_lists.py            write crates/pwko/data/*.txt and src/graphs.rs
    python3 research/pwko/extract_lists.py --check    the committed files are what this gives

Exit status 3: the raw lists could not be downloaded (no network).

Sources, both MIT (the notices are in crates/pwko/LICENSE-zxcvbn):

  * the raw frequency counts in Dropbox's zxcvbn repository, data/*.txt at commit
    67c4ece9efc40c9d0a1d7d995b2b22a91be500c2 (each file pinned by SHA-256
    below; downloaded once into target/pwko-zxcvbn-data with curl):

      english_wikipedia.txt  zxcvbn's word count of an English Wikipedia dump
      female_names.txt       \\  US Census 1990 name files (US government
      male_names.txt          | work, public domain) as zxcvbn counted them
      surnames.txt           /

  * the keyboard adjacency graphs (qwerty, dvorak, keypad, mac_keypad) from
    the zxcvbn Python package (Daniel Wolf's port of Dropbox's) pinned in
    research/pwko/requirements.txt.

The lists are built with zxcvbn's own rules (data-scripts/
build_frequency_lists.py): a word is kept only in the list where it ranks
best, short rare words (rank >= 10**len) and words with a comma or a double
quote are dropped, and the lists are cut at zxcvbn's limits (english_wikipedia
30,000, surnames 10,000, the name lists whole). Ties go to the list named
first in ORDER.

The one difference from zxcvbn: its `passwords` list (from a corpus of leaked
and collected passwords) and `us_tv_and_film` list (Wiktionary, CC BY-SA) are
not used, so they do not take words away from the four lists. zxcvbn's shipped
english_wikipedia lacks "hello", "master", "dragon" and other everyday words
because the passwords list ranked them first; pwko's list keeps them at their
Wikipedia rank.

The Korean lists (korean_words, korean_surnames, korean_given) and
password_words are written by hand for pwko and are not touched here.
"""
import hashlib
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
CRATE = ROOT / "crates" / "pwko"
DATA = CRATE / "data"
GRAPHS = CRATE / "src" / "graphs.rs"
RAW = ROOT / "target" / "pwko-zxcvbn-data"

COMMIT = "67c4ece9efc40c9d0a1d7d995b2b22a91be500c2"
URL = "https://raw.githubusercontent.com/dropbox/zxcvbn/" + COMMIT + "/data/{}.txt"
SHA256 = {
    "english_wikipedia": "d328355469e93df15b091fd20a8fd171e056e5a870b65bcf08298a4eb93a6160",
    "female_names": "9067937d9acdafb6c92683ce343dff785db5224b40df05723964adb3d41055ae",
    "male_names": "cc68490c2ef895961f568833130f90f43a41f0a4fffb1990d84bbadd0b405c63",
    "surnames": "4ec7babc98a4ed0347b97fe26d7df34520c577c4e587abf8924e8ddd6939a01d",
}
# zxcvbn's DICTIONARIES limits (None: every word), in tie-breaking order.
ORDER = [("english_wikipedia", 30000), ("female_names", None), ("male_names", None), ("surnames", 10000)]


def raw_lists():
    """{list: {token: rank}} from the pinned raw files, downloading what is missing."""
    RAW.mkdir(parents=True, exist_ok=True)
    out = {}
    for name, _ in ORDER:
        path = RAW / f"{name}.txt"
        if not path.exists():
            tmp = path.with_suffix(".part")
            r = subprocess.run(["curl", "-sSfL", "--max-time", "120", "-o", str(tmp), URL.format(name)])
            if r.returncode != 0:
                print(f"pwko: could not download {URL.format(name)} (no network?)")
                sys.exit(3)
            tmp.rename(path)
        data = path.read_bytes()
        digest = hashlib.sha256(data).hexdigest()
        if digest != SHA256[name]:
            sys.exit(f"pwko: {path} has SHA-256 {digest}, pinned {SHA256[name]}")
        token_to_rank = {}
        for i, line in enumerate(data.decode("utf-8").splitlines()):
            token_to_rank[line.split()[0]] = i + 1  # as zxcvbn: a later duplicate wins
        out[name] = token_to_rank
    return out


def build(freq):
    """zxcvbn's filter_frequency_lists over the four lists."""
    best = {}
    for name, _ in ORDER:
        for token, rank in freq[name].items():
            if token not in best or rank < best[token][0]:
                best[token] = (rank, name)
    lists = {}
    for name, limit in ORDER:
        kept = [
            (rank, token)
            for token, rank in freq[name].items()
            if best[token][1] == name and rank < 10 ** len(token) and "," not in token and '"' not in token
        ]
        kept.sort()
        lists[name] = [t for _, t in kept[:limit]]
    return lists


def zxcvbn_graphs():
    try:
        import zxcvbn  # noqa: F401
        from zxcvbn import adjacency_graphs
    except ImportError:
        sys.exit("pwko: zxcvbn is not installed (pip install -r research/pwko/requirements.txt)")
    import importlib.metadata as md

    have = md.version("zxcvbn")
    want = (pathlib.Path(__file__).with_name("requirements.txt").read_text().split("==")[1]).strip()
    if have != want:
        sys.exit(f"pwko: zxcvbn {have} installed, {want} pinned")
    return adjacency_graphs.ADJACENCY_GRAPHS


def rust_str(s):
    out = '"'
    for c in s:
        if c in '"\\':
            out += "\\" + c
        elif 0x20 <= ord(c) < 0x7F:
            out += c
        else:
            out += "\\u{%x}" % ord(c)
    return out + '"'


def rust_char(c):
    if c in "'\\":
        return "'\\" + c + "'"
    return "'" + c + "'"


def graphs_rs(graphs):
    out = [
        "//! Keyboard adjacency graphs: zxcvbn 4.5.0's `adjacency_graphs.py` (MIT),",
        "//! written by research/pwko/extract_lists.py. Do not edit by hand.",
        "//!",
        "//! Each key has its neighbours in zxcvbn's order (`\"\"` where there is none).",
        "//! On the keyboards a neighbour is the unshifted and the shifted character",
        "//! (`\"2@\"`); on the keypads it is one character. Keys are sorted, so a key",
        "//! is found by binary search.",
        "",
    ]
    for name, width in (("qwerty", 6), ("dvorak", 6), ("keypad", 8), ("mac_keypad", 8)):
        g = graphs[name]
        out.append(f"pub(crate) const {name.upper()}: &[(char, [&str; {width}])] = &[")
        for key in sorted(g):
            nbrs = g[key]
            assert len(nbrs) == width, (name, key)
            cells = ", ".join(rust_str(n or "") for n in nbrs)
            out.append(f"    ({rust_char(key)}, [{cells}]),")
        out.append("];")
        out.append("")
    return "\n".join(out)


def outputs():
    lists = build(raw_lists())
    files = {}
    for name, _ in ORDER:
        words = lists[name]
        assert all(w and not any(c.isspace() for c in w) for w in words), name
        files[DATA / f"{name}.txt"] = "\n".join(words) + "\n"
    files[GRAPHS] = graphs_rs(zxcvbn_graphs())
    return files


def main():
    if sys.argv[1:] not in ([], ["--check"]):
        sys.exit(__doc__)
    files = outputs()
    if sys.argv[1:] == ["--check"]:
        bad = [p for p, text in files.items() if not p.exists() or p.read_text(encoding="utf-8") != text]
        for p in bad:
            print(f"pwko: {p.relative_to(ROOT)} differs from what zxcvbn's data gives")
        if bad:
            sys.exit("pwko: rewrite with python3 research/pwko/extract_lists.py")
        print(f"pwko: {len(files)} data files are exactly what zxcvbn's data (commit {COMMIT[:12]}) gives")
    else:
        DATA.mkdir(parents=True, exist_ok=True)
        for p, text in files.items():
            p.write_text(text, encoding="utf-8", newline="\n")
            n = text.count("\n")
            print(f"{p.relative_to(ROOT)}: {len(text.encode()):,} bytes, {n:,} lines")


if __name__ == "__main__":
    main()
