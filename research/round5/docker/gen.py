"""Random-ish Dockerfiles probing line continuations, comments, parser
directives, heredocs, escape directive, and instruction tokenization.
Oracle = buildkit frontend/dockerfile/parser (the real docker build parser)."""
import json, random
R = random.Random(13)

# Each snippet is a full Dockerfile body; we care about how instructions tokenize.
CASES = [
    "FROM alpine\nRUN echo a \\\n  && echo b\n",
    "FROM alpine\nRUN echo a \\ \n  && echo b\n",            # trailing space after backslash
    "FROM alpine\n# comment\nRUN echo hi\n",
    "FROM alpine\nRUN echo a \\\n# comment in continuation\n  echo b\n",
    "FROM alpine\nRUN echo \"a  b\"\n",
    "FROM alpine\nENV a=1 b=2\n",
    "FROM alpine\nENV a 1 b 2\n",                            # legacy ENV form
    "FROM alpine\nLABEL \"a\"='b'\n",
    "FROM alpine\nRUN echo a&&echo b\n",
    "# escape=`\nFROM alpine\nRUN echo a `\n  echo b\n",     # backtick escape directive
    "#escape=`\nFROM alpine\nRUN dir C:\\\n",
    "# syntax=docker/dockerfile:1\nFROM alpine\nRUN x\n",
    "\n\nFROM alpine\nRUN x\n",                              # leading blank lines
    "FROM alpine\r\nRUN echo crlf\r\n",                      # CRLF
    "FROM alpine\nRUN echo a \\\r\n  echo b\r\n",
    "FROM alpine\nCOPY <<EOF /x\nhello\nEOF\n",              # heredoc
    "FROM alpine\nRUN <<EOF\necho a\necho b\nEOF\n",
    "FROM alpine\nRUN <<-EOF\n\techo a\nEOF\n",
    "FROM alpine\n   RUN echo indented\n",                   # leading whitespace before instruction
    "FROM alpine\nrun echo lower\n",                         # lowercase instruction
    "FROM alpine\nRUN echo a # not a comment\n",             # inline # (not a comment in RUN)
    "FROM alpine\nADD --chown=1:1 x /y\n",
    "FROM alpine\nONBUILD RUN echo x\n",
    "FROM alpine AS build\nFROM build\n",
    "FROM alpine\nHEALTHCHECK --interval=5s CMD x\n",
    "FROM alpine\nSHELL [\"/bin/sh\",\"-c\"]\n",
    "FROM alpine\nRUN echo a;\\\necho b\n",
    "FROM alpine\nRUN echo \\\n\n  echo b\n",                # blank line inside continuation
    "FROM alpine\nCMD [\"a\", \"b\",]\n",                    # trailing comma in JSON form
    "FROM alpine\nCMD [\"a\" \"b\"]\n",                      # missing comma -> shell form fallback?
    "FROM alpine\nENTRYPOINT echo hi\n",
    "FROM scratch\nCOPY . .\n",
    "FROM alpine\nARG X=\nRUN echo $X\n",
    "FROM alpine\n\tRUN echo tab\n",                         # leading tab
    "FROM alpine\nRUN echo 'a\\\nb'\n",                      # continuation inside single quote
]
# A few random concatenations
pool = CASES[:]
for _ in range(30):
    n = R.randint(2, 3)
    body = "FROM alpine\n" + "".join(R.choice(CASES).split("FROM alpine\n", 1)[-1] for _ in range(n))
    pool.append(body)
json.dump(pool, open("/tmp/probe_r5/docker/docs.json", "w"))
print(len(pool), "dockerfiles")
