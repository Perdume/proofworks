#!/usr/bin/env python3
"""Generate crates/gitconfig/src/lint/choices.rs from probe.py's records:
the keys whose value git checks against a list of words, and the words.

    gen.py OUT.rs probe-git-2.43.tsv probe-git-2.52.tsv

A key qualifies when git rejected the made-up words and none of the shapes
open-ended values take (`format:%h`, `-refname`, `2.weeks.ago`, `1.day`,
`x`, `#`, `a@b`), and it is not in SKIP (paths, commands, URLs, refs,
idents: their values fail for reasons other than spelling). Its words are
the values every recorded git accepted (of those that tried the value): a
value one release rejects stops that release, so lint reports it (as for
typed values). A key that accepts
git's boolean words (in any case) takes them too, and so any number when
every record accepted the numbers; a record that took some numbers and not
others checks a range, and the key is skipped. A word is matched without
regard to case when its upper-case and capitalized forms were accepted.
When `a,b` or `a b` was accepted for two words, a list of words is, with
those separators; such a key is kept only when `a,nonsense` was rejected
(git checks every item)."""
import collections, sys

SKIP = {
    "blame.ignorerevsfile": "a file",
    "core.notesref": "a ref",
    "diff.external": "a command",
    "diff.orderfile": "a file",
    "format.signaturefile": "a file",
    "format.from": "an identity",
    "pull.twohead": "a merge strategy, which can be any git-merge-* command",
    "remote.*.url": "a URL", "remote.*.pushurl": "a URL", "remote.*.fetch": "a refspec",
    "remote.*.receivepack": "a command", "remote.*.uploadpack": "a command",
    "remote.*.vcs": "a remote helper",
    "repack.writebitmaps": "true fails in an incremental repack, not on spelling",
    "core.sharedrepository": "also an octal mode",
    "core.commentchar": "any single character",
}
BOOL = ["true", "false", "yes", "no", "on", "off", "1", "0", "TRUE", "Off"]
OPEN = ["format:%h", "-refname", "version:refname", "2.weeks.ago", "1.day", "x", "#", "a@b"]
MADEUP = ["nonsense", "xyzzy", "blorp"]
NUMBERS = ["42", "-1", "0660"]

def load(path):
    rows = collections.defaultdict(dict)
    for line in open(path):
        if line.startswith("#"):
            continue
        k, _, v, b = line.rstrip("\n").split("\t")
        v = None if v == "-" else ("" if v == '""' else bytes.fromhex(v).decode())
        rows[k][v] = int(b)
    return rows

def norm(key):
    p = key.split(".")
    sec, name = p[0].lower(), p[-1].lower()
    return f"{sec}.*.{name}" if len(p) > 2 else f"{sec}.{name}"

out_rs, records = sys.argv[1], sys.argv[2:]
versions = [load(r) for r in records]
keys = sorted({norm(k) for v in versions for k in v})
entries, skipped = [], {}
for key in keys:
    recs = [{v: b for kk, vals in ver.items() if norm(kk) == key for v, b in vals.items()}
            for ver in versions]
    recs = [r for r in recs if r]
    reason = SKIP.get(key)
    if reason is None and any(r.get(v) == 0 for r in recs for v in OPEN + MADEUP):
        reason = "takes open-ended values"
    # git's boolean words (any case), and with them any number, when every
    # record accepts them; a record that takes some numbers and not others
    # checks a range.
    bool_text = all(r.get(v) == 0 for r in recs for v in BOOL if v not in ("1", "0"))
    numbers = all(r.get(v) == 0 for r in recs for v in NUMBERS + ["1", "0"])
    boolean = bool_text and numbers
    for r in recs:
        took = [r.get(v) == 0 for v in NUMBERS]
        if reason is None and any(took) and not all(took):
            reason = "takes numbers in a range"
    if reason is None and numbers and not bool_text:
        reason = "takes numbers"
    if reason:
        skipped[key] = reason
        continue
    # A value one record did not try (its candidates came from that
    # release's documentation and sources) goes by the records that did.
    probed = set.union(*(set(r) for r in recs))
    ok = {v for v in probed if all(r[v] == 0 for r in recs if v in r)}
    valueless = None in ok
    words = sorted(v for v in ok if v is not None and v not in MADEUP
                   and v not in NUMBERS and not (bool_text and v in BOOL))
    single = [w for w in words if "," not in w and " " not in w]
    # Lists: an accepted `a,b` (or `a b`) of two words, while `a,nonsense`
    # is rejected, in every record.
    seps, strict = "", False
    for sep in ", ":
        joined = [v for v in probed if v and v.count(sep) == 1 and v.count(", "[sep == ","]) == 0]
        pairs = [v for v in joined if all(p and p in single for p in v.split(sep))]
        if pairs and all(v in ok for v in pairs):
            seps += sep
        bad = [v for v in joined if v.split(sep)[1] == "nonsense" and v.split(sep)[0] in single]
        strict |= bool(bad) and not any(v in ok for v in bad)
    if seps and not strict:
        skipped[key] = "takes lists whose unknown items git may skip"
        continue
    icase = sorted(w for w in single if w and w.lower() == w and w.upper() in ok
                   and w.capitalize() in ok)
    if bool_text and not boolean:  # the words without the numbers
        icase = sorted(set(icase) | {"true", "false", "yes", "no", "on", "off"})
    exact = sorted(w for w in single if w not in icase and w.lower() not in icase)
    if not boolean and not any(exact + icase):
        skipped[key] = "no word accepted but the empty value"
        continue
    entries.append((key, boolean, valueless, exact, icase, seps))

def bs(ws):
    return "&[" + ", ".join('b"%s"' % w for w in ws) + "]"
with open(out_rs, "w") as o:
    o.write("//! Generated by research/gitconfig/enums/gen.py from the probes of\n")
    o.write("//! git 2.43 and git 2.52.0 (probe-git-*.tsv). Do not edit.\n\n")
    o.write("use super::Choice;\n\n")
    o.write(f"pub(super) const CHOICES: [Choice; {len(entries)}] = [\n")
    for key, boolean, valueless, exact, icase, seps in sorted(entries, key=lambda e: e[0].encode()):
        o.write("    Choice {\n")
        o.write(f'        key: b"{key}",\n')
        o.write(f"        boolean: {str(boolean).lower()},\n")
        o.write(f"        valueless: {str(valueless).lower()},\n")
        o.write(f"        words: {bs(exact)},\n")
        o.write(f"        words_icase: {bs(icase)},\n")
        o.write(f'        separators: b"{seps}",\n')
        o.write("    },\n")
    o.write("];\n")
sys.stderr.write(f"{len(entries)} keys, {len(skipped)} skipped:\n")
for k, r in sorted(skipped.items()):
    sys.stderr.write(f"  {k}: {r}\n")
