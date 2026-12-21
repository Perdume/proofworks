# blockplan

고교학점제 선택과목 블록·분반 편성, made on this computer. After course registration
(수강신청) a school puts each elective's sections into time blocks so that no student has two
courses at once, sections stay within their sizes and rooms, and as few choices as possible
are left out (선택 조정). blockplan reads the registration spreadsheet as schools keep it,
solves the [`blockmodel`](../blockmodel) engine's weighted MaxSAT with [`satkit`](../satkit),
improves the plan by re-solving parts of it, says why each left-out choice is left out and
what could change, and writes the workbook to print. Names and choices never leave the
computer. This crate is the engine of the offline page
[`apps/blockplan`](../../apps/blockplan) (one HTML file) and a CLI.

```sh
blockplan import 수강신청.xlsx --blocks 6 --rooms 10 --max 28 --min 5 -o 2학년.json
blockplan solve 2학년.json --seconds 60 -o 편성.json     # the plan, each left-out choice explained
blockplan solve 2학년.json --start 편성.json -o 편성2.json # again from that plan (after fixing a course)
blockplan xlsx 2학년.json 편성.json                      # 선택과목 블록 편성.xlsx
blockplan check 2학년.json 손본편성.json                  # a plan edited by hand, checked again
```

## Registration files it reads

| shape | what it looks like | found by |
|---|---|---|
| marks | a column per course, a mark where the student chose it (`O`, `○`, `V`, `✓`, `1`, `신청`; a number above 0 counts as a rank) | 90% of the filled cells are marks |
| names | the chosen course names in the cells (`선택1`, `선택2`, ...) or one Google Forms checkbox answer (`물리학, 화학`) | otherwise |
| rows | one row per choice (학번, 과목), as registration systems export it | the same student on many rows |

File kinds: `.xlsx`; an old `.xls` of any of the three kinds schools and government
systems hand out (binary Excel 97-2003, an HTML table or Excel 2003 XML saved with that name;
[`xlslegacy`](../xlslegacy)); CSV or TSV in UTF-8, UTF-16 or CP949 ([`hanenc`](../hanenc));
a range pasted from a spreadsheet. The first visible sheet with content is read.

The header row is the first of the top 15 rows with a `학번` or `이름` cell (titles above it
are skipped). A student is named by `학번`, or `학년`·`반`·`번호` put together (2, 3, 7 →
`20307`), or else the name. Columns a form adds (타임스탬프, 이메일, 비고, 연락처 ...) are not
choices. Course names that differ only in spaces (`사회와 문화`, `사회와문화`) are one course,
shown as most students wrote it, and the merge is reported; so are a student answering twice
(the later answer wins), a course chosen twice, students with no choice, and rows with no
학번.

## Project file

The project is a `blockmodel` model (blocks with rooms, courses with section sizes, section
counts and allowed blocks, teachers, students' choices, `apart` rules, `allow_drop`) with two
fields the engine ignores: a `title` and each student's `name`. `import` drafts one: as many
blocks as the most courses one student chose (or `--blocks`), `--rooms` per block, sections
of `--min` to `--max` students (default 1 to 30), as many sections as the takers need, every
course allowed in every block. Edit it (or let the page edit it) before solving: a course
offered only in some blocks, a fixed number of sections, teachers and their loads.

## How it solves

1. **Linear MaxSAT search** on the whole school until it proves the optimum, stops improving
   for 15% of the time, or half the time is gone. With a spare block this is usually the end:
   240 students, 5 choices, 6 blocks solve to 0 left out, proven, in about 1.3 s.
2. **Large-neighbourhood steps** on the best plan. A step keeps the sections of every course
   but two or three (the course of a left-out choice and the same student's other courses,
   which are what stands in its way; more when steps keep proving nothing better exists) and
   the place of every student who chose none of them and has nothing left out, and solves the
   rest. The search starts from the best plan (`satkit`'s `Options::hint`), so its first
   answer is that plan and the time goes into finding better ones. One step in four frees
   two blocks whole instead. A step's plan is kept only when the engine's checker confirms it
   leaves fewer choices out.
3. **Core-guided search (OLL)** in the last 10% of the time, which can prove that some choices
   must be left out whatever the plan (a lower bound) and sometimes reaches the optimum.

When every choice must be placed (`allow_drop: false`) and no plan does that, the search runs
again with leaving out allowed, and the answer says so (`relaxed`). Settings that contradict
each other (a section that must open but cannot fill, teachers' loads, rooms) give `noplan`.
Before solving, [`blockmodel::bound`](../blockmodel) gives reasons a person can check by hand
("홍길동: 고른 과목 3개 중 서로 다른 블록에 넣을 수 있는 것은 2개뿐"; "블록 A, B, C, D의 교실이
모두 32개라 반은 32개까지인데, 신청 인원대로 열려면 반이 34개 필요해요. 반 2개를 줄이면 가장 적게
빠지는 경우에도 3명이 빠져요"). Their count is where the search starts its lower bound, so a plan
that reaches it ends the search as proven: the page's example school (192 students, 4 of 16
courses, 4 blocks of 8 rooms) reaches 3 and stops in about 11 s of its 30.

Thirty seconds on one core, made-up schools (20 electives, half the students leaning to
science and half to social studies, sections of 5 to 28, 10 rooms per block):

| school | choices | blockplan | plain linear search |
|---|---|---|---|
| 240 students, 5 choices, 6 blocks | 1,200 | 0 left out (proven in 1.5 s) | 0 (proven) |
| 240 students, 5 choices, 5 blocks | 1,200 | 22 left out (at least 20) | 38 |
| 240 students, 6 choices, 6 blocks | 1,440 | 1 left out (proven in 14 s) | 1 |
| 300 students, 4 choices, 4 blocks | 1,200 | 131 to 150 left out (at least 123) | 175 |
| 60 students, 5 choices, 5 blocks | 300 | 46 left out (at least 7) | 53 |

With as many blocks as choices every student's courses must use every block, which is why
those rows leave choices out; a school usually adds a block or offers courses in fixed
groups (a course's allowed blocks). The "at least" of the 5-block and 4-block rows is the
rooms reason, known before the search (50 rooms for the 55 sections the takers need, 40 for
53), and the 6-choice row is proven when the search reaches the same reason's 1 (60 rooms
for 61 sections); the 60-student row's 7 is the core-guided search's. The 300-student row
moves with the clock: five runs gave 131, 131, 147, 147 and 150. On the 60-student school a
separate annealing search over where each section goes, ignoring section sizes, finds 44 at
best. Another 240-student school with 5 blocks reaches 8 to 10 in 30 s (16 to 19 without
the hint).

## Why a choice is left out

[`explain`](src/explain.rs) gives each left-out choice one line for the talk with the student,
and what could change:

| case | reason | advice |
|---|---|---|
| a full section | `A 블록 반은 다 참 (28/28명)` | courses with seats in the student's free blocks |
| a clash | `B 블록은 화학 수업` | `화학을 C 블록으로 옮기면 B 블록에 넣을 수 있어요` when 화학 has a seat in a free block and its section stays above its smallest size |
| a course that did not open | `반이 열리지 않았어요: 고른 학생이 4명뿐이라 반의 최소 인원 5명이 안 돼요` | |
| a seat the plan already has (a hand edit, or a search stopped early) | `C 블록에 자리가 있음` | `C 블록에 바로 넣을 수 있어요` |

## Workbook

Six sheets, the same bytes for the same input: **블록 편성** (a row per block: each section
with its size and teacher, to print), **반별 명단** (a row per student per section, filters on),
**학생별** (every student's course in each block, left-out choices in red), **조정 필요**
(학번, 이름, 과목, 이유, 할 수 있는 일, 빈 블록), **과목별 인원** (chosen, placed, left out,
sections and their blocks), **점검** (how the search ended, the checker's verdict, the
reasons found before solving). 학번 cells are text, so leading zeros stay.

## CLI

`blockplan import | bound | solve | check | xlsx | wcnf` (`blockplan --help`). `--json`
prints one JSON line per CLI.md (`input`, `ok`, `findings`: one `blockplan/left-out` per
left-out choice with its reason and advice, one per broken rule), then the report the page
uses. Exit status: 0 nothing left out and every rule kept, 1 choices left out or a rule broken
or no plan, 2 usage or I/O error, 3 no plan found in the time. `wcnf` writes the instance for
any MaxSAT solver. `solve --start PLAN.json` begins from a plan (a course fixed to a block,
a setting changed): its sections, blocks and left-out choices are pinned for a moment, and
when they still fit the project the search goes on from there, so the answer leaves out no
more choices than that plan (`started` in the JSON is its count). A plan that no longer fits
is set aside, and the text output says so.

## WebAssembly

`mem_alloc`, `mem_free` and `op_import`, `op_bound`, `op_solve`, `op_check`, `op_xlsx`,
`op_wcnf` (`op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64`, result
`[u32 LE JSON length][JSON][binary]`), the same protocol as the other bundles. `op_solve`
imports `env.now_ms()` and `env.progress(ptr, len)` (`{"cost", "plan"}` of each better plan,
at most every 250 ms); its options are `seconds`, `polls` and `start` (a plan, as `--start`;
the page sends the plan on screen, so re-solving after fixing a course never ends worse). The JSON of each operation is in [`ops`](src/ops.rs). The project
JSON leaves out what the engine works out from the rest (a course's blocks when it may use
all of its kind, its section count when it is what the takers need, `per_block` when it does
not limit), so an edit of `max`, of the blocks or of the students is followed.

## Gates

`make verify.blockplan` (about a minute on 4 vCPU): import of every shape and file kind,
solving (every plan checked by the engine's checker; proven optimum with a spare block; the
tight case at most 12 left out with a fixed budget where plain linear search leaves 25; the
same budget gives the same plan; the time limit; a start plan is the floor and keeps a fixed
course; relaxed, no plan, nothing found), every
reason, the workbook read back, the CLI. `make verify-full.blockplan` adds the comparison with
plain linear search and the five-school table with a fixed budget. Both also check the page
(`apps/blockplan`): see its README.
