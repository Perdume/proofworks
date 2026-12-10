# Model syntax (PICT format, as covarr reads it)

A model is a text file: parameters first, then sub-models, then constraints. covarr reads
[Microsoft PICT's model format](https://github.com/microsoft/pict/blob/main/doc/pict.md), so
a model can be shared with PICT users; the differences are at the end.

[fixtures/features.model](../fixtures/features.model) uses every kind of line:

```text
# Every kind of line covarr reads, in PICT's model syntax.
# Comments are whole lines that start with #.

# An alias (Disk is another name for Local) and an invalid value (~).
Source:  Local | Disk, Network, ~Corrupt
Target:  Local | Disk, Network, Cloud
# All values are numbers, so <, <=, >, >= compare numbers.
Size:    10, 100, 1000, 10000
# (5) is a PICT weight; covarr accepts and ignores it.
Codec:   gzip (5), zstd, none
Level:   1, 3, 9
# The same values as Target.
Backup:  <Target>

# Every 3-way combination of these three; everything else pairwise.
{ Source, Target, Size } @ 3

IF [Source] = [Target] THEN [Size] <= 1000;
IF [Codec] = "none" THEN [Level] = 1 ELSE [Level] > 1;
IF [Target] LIKE "C*" THEN NOT [Codec] = "none";
[Backup] <> [Target];
```

```console
$ proofkit covarr gen features.model --quiet > cases.tsv
$ head -4 cases.tsv
Source	Target	Size	Codec	Level	Backup
Network	Local	100	gzip	3	Network
~Corrupt	Cloud	10000	zstd	3	Local
Local	Local	10	zstd	9	Cloud
$ proofkit covarr check features.model cases.tsv
34 rows: 0 violate constraints, 0 incomplete; 0 of 142 required 2-way and sub-model tuples missing (lower bound 34 rows)
```

34 rows is the lower bound, the 3 x 3 x 4 sub-model combinations less the two that
`[Source] = [Target]` with size 10000 rules out.

## Parameters

`Name: value, value, ...`, one parameter per line.

| Form | Meaning |
|---|---|
| `Local \| Disk` | aliases: one value with two names. Output uses the first; constraints and test tables may use any |
| `~Corrupt` | invalid value: at most one per row, and printed with the `~` |
| `gzip (5)` | PICT weight. Accepted and ignored: weights never change coverage |
| `<Target>` | all values of a parameter defined above |
| `10, 100, 1000` | when every value is a number, `<`, `<=`, `>`, `>=` compare numerically; otherwise as text |

Names and values are compared without regard to case unless `/c` is given. The value
separator is `,`; `/d:;` changes it (for values that contain commas). A comment is a line
that starts with `#`; anything else after a value is part of the value.

## Sub-models

`{ A, B, C } @ 3` requires every 3-way combination of A, B and C, on top of every
combination at the model's strength (`-t`, default 2) across all parameters. Use one per group
of parameters that interact. Several sub-models may overlap.

## Constraints

One statement per constraint, each ending in `;`:

```text
IF <predicate> THEN <predicate>;
IF <predicate> THEN <predicate> ELSE <predicate>;
<predicate>;
```

A predicate combines terms with `AND`, `OR`, `NOT` and parentheses; `AND` binds tighter than
`OR`, and `NOT` applies to the term or parenthesised group after it. Terms:

| Term | Example |
|---|---|
| compare with a value | `[OS] = "iOS"`, `[OS] <> "Linux"`, `[Size] >= 1000` (strings in double quotes, numbers bare) |
| compare two parameters | `[Source] = [Target]`, `[Min] <= [Max]` |
| set membership | `[OS] IN {"macOS", "iOS"}`, `[OS] NOT IN {"Linux"}` |
| wildcard | `[Browser] LIKE "Fire*"`, `[Code] NOT LIKE "4??"` (`*` any run, `?` one character) |

Tuples that no valid row can contain are left out of the coverage requirement, and every
generated row satisfies every constraint. `gen` and `check` warn when a constraint compares a
parameter with a value it does not have, and when the constraints leave a value with no
valid row (that value would never be tested).

When the constraints cannot all hold at once:

```console
$ printf 'A: 1, 2\nB: x, y\n[A] = 3;\n' > none.model
$ proofkit covarr gen none.model --quiet; echo "exit=$?"
covarr: warning: none.model line 3: "3" is not a value of [A]
covarr: no row satisfies the constraints
exit=2
```

## Seed and test tables

`gen --seeds FILE` and `check MODEL FILE` read the same format, which is also what `gen`
writes: a header line of parameter names separated by tabs, then one row per line. Columns
may be in any order and may be a subset (missing columns and empty cells are free; `check`
reports such rows as incomplete and does not count them). A `~` prefix is optional. A
header column that is not a parameter, or a value the parameter does not have, is an error
naming the line.

## Differences from PICT

| | PICT | covarr |
|---|---|---|
| seed row that breaks a constraint | skipped entirely (per its user guide) | error naming the line |
| aliases in the output | names rotated among test cases | first name |
| aliases in constraints | first name only | any name |
| weights | hints for value choice | ignored |
| constraint functions such as `ISNEGATIVE()` | supported | not supported: parse error |
| `/o:max`, `/a:`, `/n:`, `/s`, `/x` | supported | `/o:max` is an error; the others are ignored with a message |
| checking a finished table | no command for it | `covarr check` |
