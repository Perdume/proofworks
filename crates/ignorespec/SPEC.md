# gitignore: a conformance specification

Version 0.1 (2026-12-09). Reference behavior: git 2.56.1 (`dir.c`,
`wildmatch.c`), Linux, nothing tracked. The rules are the same in git
2.43.0 except for the one change described in 4.3.

gitignore files are read by git and by a long list of tools that want to
skip what git skips: ripgrep, fd, Docker build contexts, npm, prettier,
eslint, VS Code, Cargo, black. There is no written specification beyond the
`gitignore(5)` manual page, which leaves out most of the cases where
implementations disagree. This document states the rules as git applies
them, and every example in it is a test whose expected result was produced
by git itself.

## How to read the examples

Each example is a small working tree:

```text
--- .gitignore           an ignore file and its lines (also sub/.gitignore,
*.o                      .git/info/exclude, core.excludesFile)
--- tree                 the other files of the working tree
a.o
--- expect               what `git check-ignore -v` says
I a.o ⇐ .gitignore:1:*.o
```

The `expect` section lists every path that some pattern matched, with the
pattern that decided (file, line number, and the pattern as git prints it):

- `I path` the path is ignored;
- `! path` a negative pattern decided, so the path is not ignored.

Every path not listed, including directories (written with a trailing `/`)
and the ignore files themselves, matched no pattern and is not ignored.

Bytes that would be invisible or ambiguous are written `⟨hh⟩` (hex): a
trailing space is `⟨20⟩`, a tab `⟨09⟩`, a carriage return `⟨0d⟩`.
`config ignorecase` at the top means `git -c core.ignoreCase=true`;
`config before-2.52` means the answers came from a git older than 2.52.0.

The expected sections are filled by `research/ignorespec/spec_fill.py`,
which builds each tree in a scratch repository and asks git; `make
verify-full` re-runs it with the installed git and fails if any answer
changed. `make verify` checks the `ignorespec` matcher against every
example.

## 1. Where patterns come from

### 1.1 Sources and their order

git consults these pattern lists, highest priority first:

1. patterns given on the command line (`--exclude`), not covered here;
2. the `.gitignore` files of the directories that contain the path, the
   deepest first;
3. `$GIT_DIR/info/exclude`;
4. the file named by `core.excludesFile` (default
   `$XDG_CONFIG_HOME/git/ignore`, else `~/.config/git/ignore`).

The first list that has a matching pattern decides, and within a list the
last matching line decides. A later list is not consulted, even when the
deciding pattern is a negation.

```case
--- .gitignore
*.log
--- sub/.gitignore
!keep.log
--- tree
a.log
sub/keep.log
sub/other.log
--- expect
I a.log ⇐ .gitignore:1:*.log
! sub/keep.log ⇐ sub/.gitignore:1:!keep.log
I sub/other.log ⇐ .gitignore:1:*.log
```

A negation in a more specific list re-includes what a less specific list
ignores, and the reverse:

```case
--- .git/info/exclude
*.tmp
--- core.excludesFile
*.tmp
*.bak
--- .gitignore
!x.tmp
!x.bak
--- tree
x.tmp
x.bak
y.tmp
y.bak
--- expect
! x.bak ⇐ .gitignore:2:!x.bak
! x.tmp ⇐ .gitignore:1:!x.tmp
I y.bak ⇐ core.excludesFile:2:*.bak
I y.tmp ⇐ .git/info/exclude:1:*.tmp
```

`info/exclude` is consulted before `core.excludesFile`:

```case
--- .git/info/exclude
!*.bak
--- core.excludesFile
*.bak
--- tree
x.bak
--- expect
! x.bak ⇐ .git/info/exclude:1:!*.bak
```

### 1.2 Last match wins

Within one file the last line that matches decides, whatever came before:

```case
--- .gitignore
*.o
!*.o
*.o
!keep.o
--- tree
a.o
keep.o
--- expect
I a.o ⇐ .gitignore:3:*.o
! keep.o ⇐ .gitignore:4:!keep.o
```

### 1.3 Patterns are relative to their file's directory

A pattern in `sub/.gitignore` is matched against the path below `sub/`. A
pattern with a slash is anchored there; a pattern without one matches at
any depth below it.

```case
--- sub/.gitignore
/top
deep
x/y
--- tree
top
sub/top
sub/a/top
sub/deep
sub/a/deep
sub/x/y
sub/a/x/y
--- expect
I sub/a/deep ⇐ sub/.gitignore:2:deep
I sub/deep ⇐ sub/.gitignore:2:deep
I sub/top ⇐ sub/.gitignore:1:/top
I sub/x/y ⇐ sub/.gitignore:3:x/y
```

## 2. Directories

### 2.1 An excluded directory excludes everything inside it

git checks each directory on the way down, from the top. When a directory
is excluded, git does not look inside it: everything below is excluded by
the same pattern, a `.gitignore` inside it is never read, and no negation
can re-include a path inside it.

```case
--- .gitignore
build/
!build/keep.txt
--- tree
build/keep.txt
build/out/a.o
--- expect
I build/ ⇐ .gitignore:1:build/
I build/keep.txt ⇐ .gitignore:1:build/
I build/out/ ⇐ .gitignore:1:build/
I build/out/a.o ⇐ .gitignore:1:build/
```

```case
--- .gitignore
build
--- build/.gitignore
!*
--- tree
build/a
--- expect
I build/ ⇐ .gitignore:1:build
I build/.gitignore ⇐ .gitignore:1:build
I build/a ⇐ .gitignore:1:build
```

To keep one file of a directory, exclude the directory's contents instead
of the directory:

```case
--- .gitignore
build/*
!build/keep.txt
--- tree
build/keep.txt
build/a.o
build/sub/b.o
--- expect
I build/a.o ⇐ .gitignore:1:build/*
! build/keep.txt ⇐ .gitignore:2:!build/keep.txt
I build/sub/ ⇐ .gitignore:1:build/*
I build/sub/b.o ⇐ .gitignore:1:build/*
```

### 2.2 A negation that names a directory only works if that directory's parent is not excluded

```case
--- .gitignore
/*
!/src/
src/*
!src/main/
--- tree
README
src/main/a.c
src/test/b.c
--- expect
I .gitignore ⇐ .gitignore:1:/*
I README ⇐ .gitignore:1:/*
! src/ ⇐ .gitignore:2:!/src/
! src/main/ ⇐ .gitignore:4:!src/main/
I src/test/ ⇐ .gitignore:3:src/*
I src/test/b.c ⇐ .gitignore:3:src/*
```

### 2.3 Directory-only patterns

A pattern that ends in `/` matches only directories. The trailing slash is
removed before matching; only one is removed.

```case
--- .gitignore
a/
b//
--- tree
a
x/a/f
b/f
--- expect
I x/a/ ⇐ .gitignore:1:a/
I x/a/f ⇐ .gitignore:1:a/
```

A file is not a directory, but a directory's contents are excluded with
it, so `x/` reaches every file below a directory named `x`:

```case
--- .gitignore
logs/
--- tree
logs
src/logs/today
--- expect
I src/logs/ ⇐ .gitignore:1:logs/
I src/logs/today ⇐ .gitignore:1:logs/
```

## 3. Reading an ignore file

### 3.1 Lines

Lines end at LF. One CR before the LF is removed. A UTF-8 byte order mark
at the start of the file is skipped. Line numbers count every line,
including comments and blank ones.

```case
--- .gitignore
⟨ef⟩⟨bb⟩⟨bf⟩a⟨0d⟩
# comment

b⟨0d⟩⟨0d⟩
--- tree
a
b
b⟨0d⟩
--- expect
I a ⇐ .gitignore:1:a
I b⟨0d⟩ ⇐ .gitignore:4:b⟨0d⟩
```

### 3.2 Comments

A line is a comment only if its first byte is `#`. `\#` starts a pattern
with a literal `#`; a `#` anywhere else is an ordinary byte.

```case
--- .gitignore
#a
\#b
 #c
d#
--- tree
#a
#b
 #c
d#
--- expect
I  #c ⇐ .gitignore:3: #c
I #b ⇐ .gitignore:2:\#b
I d# ⇐ .gitignore:4:d#
```

### 3.3 Trailing spaces

Trailing spaces are removed unless escaped with a backslash. Only spaces:
trailing tabs stay part of the pattern. A line of only spaces becomes an
empty pattern, which matches nothing.

```case
--- .gitignore
a⟨20⟩⟨20⟩
b\⟨20⟩⟨20⟩
c⟨09⟩
⟨20⟩⟨20⟩
--- tree
a
a⟨20⟩
b⟨20⟩
b⟨20⟩⟨20⟩
c
c⟨09⟩
--- expect
I a ⇐ .gitignore:1:a
I b⟨20⟩ ⇐ .gitignore:2:b\⟨20⟩
I c⟨09⟩ ⇐ .gitignore:3:c⟨09⟩
```

Leading spaces are kept:

```case
--- .gitignore
 a
--- tree
a
 a
--- expect
I  a ⇐ .gitignore:1: a
```

### 3.4 A trailing backslash

A pattern that ends in a lone backslash matches nothing.

```case
--- .gitignore
a\
--- tree
a
a\
--- expect
```

## 4. Parsing a pattern

### 4.1 Negation

A leading `!` makes the pattern negative. `\!` is a literal `!`. `!` alone
is an empty negative pattern and matches nothing.

```case
--- .gitignore
*
!a
\!b
!
--- tree
a
!b
c
--- expect
I !b ⇐ .gitignore:3:\!b
I .gitignore ⇐ .gitignore:1:*
! a ⇐ .gitignore:2:!a
I c ⇐ .gitignore:1:*
```

### 4.2 Anchoring

A pattern that contains a slash anywhere but at the end is matched against
the path relative to its file's directory; a leading slash only marks
this. A pattern without such a slash is matched against the last path
component (the base name) at any depth.

```case
--- .gitignore
/a
b/c
d
--- tree
a
x/a
b/c
x/b/c
d
x/d
--- expect
I a ⇐ .gitignore:1:/a
I b/c ⇐ .gitignore:2:b/c
I d ⇐ .gitignore:3:d
I x/d ⇐ .gitignore:3:d
```

### 4.3 The literal prefix (changed in git 2.52)

git compares the part of a path pattern before its first wildcard as plain
bytes and runs the wildcard matcher on the rest only. Since git 2.52.0 the
matcher is handed the rest together with the last byte of the literal part,
so it can still tell whether a `**` starts a path component. A `**` glued to
a name is then an ordinary `*`, as everywhere else: `x/a**/b` matches what
`x/a*/b` matches.

```case
--- .gitignore
x/a**/b
--- tree
x/a/b
x/a/c/b
x/ac/b
x/ac/d/b
xa/b
--- expect
I x/a/b ⇐ .gitignore:1:x/a**/b
I x/ac/b ⇐ .gitignore:1:x/a**/b
```

Before 2.52.0 (tested: 2.43.0) the matcher got the rest alone, and a `**`
at its start counted as "any number of directories": `x/a**/b` also matched
`x/a/c/b` and `x/ac/d/b`. The `Before2_52` dialect of `ignorespec`
reproduces this.

```case
config before-2.52
--- .gitignore
x/a**/b
--- tree
x/a/b
x/a/c/b
x/ac/b
x/ac/d/b
xa/b
--- expect
I x/a/b ⇐ .gitignore:1:x/a**/b
I x/a/c/b ⇐ .gitignore:1:x/a**/b
I x/ac/b ⇐ .gitignore:1:x/a**/b
I x/ac/d/b ⇐ .gitignore:1:x/a**/b
```

The glued `**` after a wildcard was always an ordinary `*`:

```case
--- .gitignore
x*/a**/b
--- tree
x/a/b
x/a/c/b
x/ac/b
--- expect
I x/a/b ⇐ .gitignore:1:x*/a**/b
I x/ac/b ⇐ .gitignore:1:x*/a**/b
```

## 5. Wildcards

### 5.1 `?` and `*`

`?` matches one byte other than `/`. `*` matches any run of bytes without
`/`. In a base-name pattern there is no `/` to stop at.

```case
--- .gitignore
?.c
/src/*.h
--- tree
a.c
ab.c
src/a.h
src/x/a.h
--- expect
I a.c ⇐ .gitignore:1:?.c
I src/a.h ⇐ .gitignore:2:/src/*.h
```

### 5.2 `**`

`**` matches across slashes when it is a whole path component: `**/x`
matches `x` at any depth, `x/**` everything inside `x`, and `a/**/b`
zero or more directories between `a` and `b`. Elsewhere it is `*`.

```case
--- .gitignore
**/f1
d2/**
a/**/b
x**y
--- tree
f1
p/q/f1
d2/r/s
d2x
a/b
a/m/n/b
xy
xzzy
x/y
--- expect
I a/b ⇐ .gitignore:3:a/**/b
I a/m/n/b ⇐ .gitignore:3:a/**/b
I d2/r/ ⇐ .gitignore:2:d2/**
I d2/r/s ⇐ .gitignore:2:d2/**
I f1 ⇐ .gitignore:1:**/f1
I p/q/f1 ⇐ .gitignore:1:**/f1
I xy ⇐ .gitignore:4:x**y
I xzzy ⇐ .gitignore:4:x**y
```

`/**/` matches every directory, so it excludes every file inside one, but
not the files at the top, which are not directories.

```case
--- .gitignore
/**/
--- tree
a
d/b
--- expect
I d/ ⇐ .gitignore:1:/**/
I d/b ⇐ .gitignore:1:/**/
```

### 5.3 Bracket expressions

`[...]` matches one byte from a set; `[!...]` and `[^...]` one byte not in
it. `]` is a member when it comes first; `-` is a member when it comes
first or last; `a-c` is a range. A bracket expression never matches `/`
in a path pattern.

```case
--- .gitignore
[ab]1
[!ab]2
[^ab]3
[]]4
[a-]5
[a-c]6
--- tree
a1
c1
a2
c2
a3
c3
]4
-5
b5
b6
d6
--- expect
I -5 ⇐ .gitignore:5:[a-]5
I ]4 ⇐ .gitignore:4:[]]4
I a1 ⇐ .gitignore:1:[ab]1
I b6 ⇐ .gitignore:6:[a-c]6
I c2 ⇐ .gitignore:2:[!ab]2
I c3 ⇐ .gitignore:3:[^ab]3
```

A backslash escapes the next byte inside brackets too:

```case
--- .gitignore
[\]]1
[a\-c]2
--- tree
]1
\1
-2
b2
--- expect
I -2 ⇐ .gitignore:2:[a\-c]2
I ]1 ⇐ .gitignore:1:[\]]1
```

### 5.4 Character classes

`[[:alnum:]]`, `alpha`, `blank`, `cntrl`, `digit`, `graph`, `lower`,
`print`, `punct`, `space`, `upper`, `xdigit` are ASCII-only. `space` is
tab, LF, CR and space; it does not include vertical tab or form feed. Bytes
above 0x7f belong to no class.

```case
--- .gitignore
s[[:space:]]
d[[:digit:]]
u[[:upper:]]
--- tree
s⟨09⟩
s⟨0b⟩
s⟨0c⟩
s x
d7
dx
uQ
uq
u⟨c3⟩⟨89⟩
--- expect
I d7 ⇐ .gitignore:2:d[[:digit:]]
I s⟨09⟩ ⇐ .gitignore:1:s[[:space:]]
I uQ ⇐ .gitignore:3:u[[:upper:]]
```

An unknown class name makes the whole pattern match nothing. So does an
unterminated bracket expression.

```case
--- .gitignore
a[[:bogus:]]
b[c
[[:alpha:]
--- tree
a
ab
b[c
bc
[
--- expect
```

`[[=a=]]` and `[[.a.]]` are not special: the first `[` is a member, and
the first `]` ends the expression.

```case
--- .gitignore
x[[=a=]]
--- tree
x[]
xa]
x=]
xa
--- expect
I x=] ⇐ .gitignore:1:x[[=a=]]
I x[] ⇐ .gitignore:1:x[[=a=]]
I xa] ⇐ .gitignore:1:x[[=a=]]
```

### 5.5 Backslash

A backslash makes the next byte literal, including `*`, `?`, `[`, `\`,
`!`, `#` and space.

```case
--- .gitignore
\*
\?a
\[b]
c\\
\d
--- tree
*
x
?a
xa
[b]
b
c\
d
--- expect
I * ⇐ .gitignore:1:\*
I ?a ⇐ .gitignore:2:\?a
I [b] ⇐ .gitignore:3:\[b]
I c\ ⇐ .gitignore:4:c\\
I d ⇐ .gitignore:5:\d
```

## 6. Case-insensitive matching (`core.ignoreCase`)

With `core.ignoreCase=true` (the default on macOS and Windows file
systems that fold case), letters compare without regard to ASCII case.
Bytes above 0x7f are compared as they are.

```case
config ignorecase
--- .gitignore
*.TXT
/Build/
--- tree
a.txt
b.Txt
build/x
⟨c3⟩⟨89⟩
--- expect
I a.txt ⇐ .gitignore:1:*.TXT
I b.Txt ⇐ .gitignore:1:*.TXT
I build/ ⇐ .gitignore:2:/Build/
I build/x ⇐ .gitignore:2:/Build/
```

git folds the path, but compares an escaped byte and a single byte inside
brackets as written. So an uppercase letter after `\` or alone in `[...]`
matches nothing, while a lowercase one matches both cases. Ranges and
`[:upper:]` do fold.

```case
config ignorecase
--- .gitignore
\A1
[A]2
[a]3
[A-C]4
[[:upper:]]5
--- tree
A1
a1
A2
a2
A3
a3
b4
B4
q5
--- expect
I A3 ⇐ .gitignore:3:[a]3
I B4 ⇐ .gitignore:4:[A-C]4
I a3 ⇐ .gitignore:3:[a]3
I b4 ⇐ .gitignore:4:[A-C]4
I q5 ⇐ .gitignore:5:[[:upper:]]5
```

## 7. Out of scope

- Tracked files are never ignored, whatever the patterns say; every path
  here is untracked.
- `.gitignore` files that are symbolic links are not read (git 2.32 and
  later); not tested here.
- Sparse-checkout cone patterns, pathspecs and `.gitattributes` use other
  matchers.
- Command-line `--exclude` lists: they work like an extra file of the
  highest priority.
- Since git 2.45.3 and 2.46.0, an ignore file of 100 MiB or more is skipped
  (with a warning in current releases).
