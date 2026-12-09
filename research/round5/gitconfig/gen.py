"""git-config (.gitconfig / INI-ish) corpus. Oracle = `git config -f F --list`."""
import json, random
R = random.Random(5)
CASES = [
    "[core]\n\tbare = true\n",
    "[core]\n\tbare\n",                                  # valueless key -> "true"
    "[CORE]\n\tBare = TRUE\n",                            # case-insensitive section/key
    '[remote "origin"]\n\turl = https://x\n',            # subsection (case-sensitive)
    '[remote "Origin"]\n\turl = https://x\n',            # subsection case kept
    "[core]\n\teditor = vim -f\n",
    '[core]\n\teditor = "vim -f"\n',                     # quoted value
    '[alias]\n\tlg = log --oneline\n',
    "[core]\n\texcludesfile = ~/.gitignore\n",
    "[core]\n\tfoo = a\\\n b\n",                         # line continuation
    '[core]\n\tfoo = "a\\tb"\n',                         # escaped tab in quotes
    "[core]\n\tfoo = a ; inline comment\n",              # inline ; comment
    "[core]\n\tfoo = a # inline comment\n",              # inline # comment
    '[core]\n\tfoo = "a ; not comment"\n',               # ; inside quotes
    "[core]\n\tfoo = a\n\tfoo = b\n",                    # multi-value (last wins for --get, both for --get-all)
    "[branch.master]\n\tremote = origin\n",              # deprecated dotted subsection
    "[core]\n\tfoo = \n",                                # empty value
    "[core]\n\tautocrlf = input\n",
    "  [core]\n    bare = true\n",                       # leading whitespace
    "[core] ; comment after section\n\tbare = true\n",
    "[http \"https://x.com/\"]\n\tsslVerify = false\n",  # subsection with special chars
    "[core]\n\tfoo = value with spaces\n",
    "[core]\n\tfoo = tab\there\n",
    '[core]\n\tfoo = "unterminated\n',                   # unterminated quote -> error
    "[core\n\tbare = true\n",                            # malformed section -> error
    "[core]\nbare=true\n",                               # no indentation, no spaces
    "[core]\n\tnumber = 0x10\n",                         # hex-ish value (string to git)
    "[user]\n\tname = Zoë\n",                            # unicode value
    "[include]\n\tpath = /dev/null\n",
    "[core]\n\tfoo = a\\\n",                             # trailing continuation at EOF
]
pool = CASES[:]
for _ in range(30):
    pool.append("".join(R.choice(CASES) for _ in range(R.randint(2, 3))))
json.dump(pool, open("/tmp/probe_r5/gitconfig/docs.json", "w"))
print(len(pool), "configs")
