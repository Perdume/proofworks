# blockplan

고교학점제 선택과목 블록·분반 편성, made on this computer. After course registration
(수강신청) a school puts each elective's sections into time blocks so that no student has two
courses at once, sections stay within their sizes and rooms, and as few choices as possible
are left out (선택 조정). blockplan reads the registration spreadsheet as schools keep it,
solves the [`blockmodel`](../blockmodel) engine's weighted MaxSAT with [`satkit`](../satkit),
improves the plan by re-solving parts of it, says why each left-out choice is left out and
what could change, tries one change of the settings at a time (one more section, one more
student per section, one more classroom) to say how many fewer choices each would leave
out, after 수강 정정 solves again moving as few students as it can from the plan they were
told, and writes the workbook to print. Then it makes the exam timetable
(고사 시간표) of the same students: the period of each course's written exam, so that no
student has two at once and as few as possible have a heavy day, seats the students for
each exam out of their own classrooms with as few proctors as the rooms allow (고사실 배정),
and hands it to the proctoring app [`proctor`](../proctor) (시험 감독 배정) as the workbook it
reads. Names and
choices never leave the computer. This crate is the engine of the offline page
[`apps/blockplan`](../../apps/blockplan) (one HTML file) and a CLI.

```sh
blockplan import 수강신청.xlsx --blocks 6 --rooms 10 --max 28 --min 5 -o 2학년.json
blockplan import 수강신청.xlsx --by-groups --rooms 10 -o 2학년.json   # 선택군 = 블록
blockplan solve 2학년.json --seconds 60 -o 편성.json     # the plan, each left-out choice explained
blockplan solve 2학년.json --start 편성.json -o 편성2.json # again from that plan (after fixing a course)
blockplan solve 정정.json --keep 편성.json -o 편성2.json   # after 수강 정정: who moves, as few as it can
blockplan xlsx 정정.json 편성2.json --keep 편성.json       # with the sheet 바뀐 학생
blockplan xlsx 2학년.json 편성.json                      # 선택과목 블록 편성.xlsx
blockplan check 2학년.json 손본편성.json                  # a plan edited by hand, checked again
blockplan whatif 2학년.json 편성.json --seconds 60        # what one more section, seat, room or teacher would buy
blockplan exam-draft 2학년.json 편성.json --days '7/6(화),7/7(수),7/8(목),7/9(금)' --common 문학,영어Ⅰ -o 고사.json
blockplan exam-roster 1학년명단.xlsx --common 공통국어1,공통수학1,공통영어1,한국사1 -o 1학년.json
blockplan exam-merge 1학년.json 고사.json 3학년.json -o 전교.json # the grades' weeks as one, to share rooms
blockplan exam-solve 고사.json --seconds 30 -o 시간표.json # the exam timetable
blockplan exam-xlsx 고사.json 시간표.json --title '1학기 기말고사'
blockplan exam-proctor 고사.json 시간표.json --first-day 2027-07-06   # for the proctor app
blockplan exam-rooms 고사.json 시간표.json --mode move -o 고사실.json  # rooms and seats, fewest proctors
blockplan exam-rooms-check 고사.json 시간표.json 손본고사실.json       # a seating edited by hand
blockplan exam-xlsx 고사.json 시간표.json --seating 고사실.json        # rolls and envelopes by exam room
blockplan exam-proctor 고사.json 시간표.json --seating 고사실.json --first-day 2027-07-06  # proctors by exam room
blockplan exam-seatmap 고사.json 시간표.json --seating 고사실.json --columns 6  # seat charts to print (좌석 배치도)
blockplan exam-slips 고사.json 시간표.json --seating 고사실.json      # each student's slip to print (개인별 시험 안내)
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
are skipped). A marks table may have its courses under 선택군 labels (`1군(택1)` over
물리학Ⅰ, 화학Ⅰ, ...): in the header row with the course names in the row under it (학번 and
이름 merged down over both, or written again), or in a row over the header row. The course
names are then read from their own row, each label becomes a group over the courses up to the
next ([`Group`](src/import.rs)), and the students who did not pick as many of a group as its
label says (`택1`, `택 2`, `택일`, `택1~2`, `2과목`) are reported by 학번 with their count.
A row only looks like that when its labels sit over the courses alone (two or more, or one
that says how many) or the names under them are words over marks: course codes, a title, or
course names in the cells (the names shape) read as before. A names table (a form's answers)
has its 선택군 in its questions: a column headed `[1군] 다음 중 1과목을 고르세요` or `2군 (택2)`
is a group of the courses named in it (a question like `선택1` or `선택 과목` is none). A column of totals (합계, 신청 수)
or one without a header is no course. A student is named by `학번`, or `학년`·`반`·`번호` put together (2, 3, 7 →
`20307`), or else the name. Columns a form adds (타임스탬프, 이메일, 비고, 연락처 ...) are not
choices. Course names that differ only in spaces (`사회와 문화`, `사회와문화`) are one course,
shown as most students wrote it, and the merge is reported; so are a student answering twice
(the later answer wins), a course chosen twice, students with no choice, and rows with no
학번.

## Project file

The project is a `blockmodel` model (blocks with rooms, courses with section sizes, section
counts and allowed blocks, teachers, students' choices, `apart` rules, special rooms some
courses share, `allow_drop`) with two
fields the engine ignores: a `title` and each student's `name`. `import` drafts one: as many
blocks as the most courses one student chose (or `--blocks`), `--rooms` per block, sections
of `--min` to `--max` students (default 1 to 30), as many sections as the takers need, every
course allowed in every block. Edit it (or let the page edit it) before solving: a course
offered only in some blocks, a fixed number of sections, teachers and their loads, and the
special rooms: `{"type": "rooms", "name": "과학실", "rooms": 2, "courses": ["물리학", "화학",
"생명과학", "지구과학"]}` lets those courses open at most two sections together in each block
(two labs), on top of the block's classroom count. A school with two science labs and eight
science sections over six blocks gets no more than two in a block; without the rule the
search may put three in one (made-up school of 240: science sections per block 1, 3, 3, 2,
2, 2 without it, 2 in each with it; left out 0 without, 14 with, and the bound sees 12).

A part-time or visiting teacher (시간강사, 순회교사) comes on some days only, so they can take
only the blocks that meet then: `{"id": "박강사", "courses": ["음악 연주"], "max": 2, "blocks":
["A", "C"]}`. A course with teachers then opens only in the blocks one of them comes to (one
section a block each), the bound reckons with those blocks and names them (`물리학은 교사가 올 수
있는 A 블록에만`), and a left-out choice says so (`C 블록엔 이 과목 교사가 오지 않음`, or `A 블록은
이 과목 교사가 모두 다른 반 수업 중`). On the page's example school, a teacher of 물리학 and
지구과학 who comes on A's day only leaves 49 choices out (one section of the two can meet), which
the bound says before solving (`박강사가 맡는 지구과학, 물리학은 반을 합쳐 1개까지 열 수 있는데
(박강사 A 블록에만 와서 1개), ...`, the teachers of courses no one else teaches counted
together), and coming on C's day too brings that to 23.

A school that sets its blocks before 수강신청 (선택군 = 블록) gets them with `--by-groups`
(the page's 선택군대로 블록 정하기; [`group_blocks`](src/project.rs)): each 선택군 as many blocks
as a student picks of it (`택2` two: `2군-1`, `2군-2`; with no count, as many as one student
picked), named after its `N군` word or its label without the count (A, B, ... when the labels
give no short distinct names), its courses only there; the courses in no 선택군 may go
anywhere, and blocks are added for them, as many as one student chose of them. A 선택군 holds
courses of one kind; the old blocks' classroom count stays when they all had the same.

## How it solves

0. **A first plan, without search** ([`first`](src/first.rs), a few milliseconds): each
   course's sections spread over the blocks where its students clash least (its fewest
   sections first, within classrooms, special rooms, `apart`, teachers one section a block
   in the blocks they come to and within their loads), each student matched to the sections of their courses, sections too
   small closed. The search starts from it, and it is the answer when there is no time to
   search. Without it the solver's first answer left every choice out, and the bound the
   linear search tightens (a totalizer as large as that count) took much of the memory: the
   page's engine on made-up schools of 400 students with 7 choices in 7 blocks went from
   11.8 s and 1,067 MB to the optimum to 5.2 s and 396 MB, and 500 students with 8 choices in
   8 blocks from 37 s and 2,098 MB to 14 s and 851 MB (350 students with 6 choices in 7
   blocks: 1.3 s, 347 MB). The search's re-solving steps no longer copy the formula either
   (the pins come off after each solve).
1. **Linear MaxSAT search** on the whole school until it proves the optimum, stops improving
   for 15% of the time, or half the time is gone. With a spare block this is usually the end:
   240 students, 5 choices, 6 blocks solve to 0 left out, proven, in about 0.3 s.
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
courses, 4 blocks of 8 rooms) reaches 3 and stops in about 8 s of its 30 (11 s before the
first plan).

Thirty seconds on one core, made-up schools (20 electives, half the students leaning to
science and half to social studies, sections of 5 to 28, 10 rooms per block):

| school | choices | blockplan | plain linear search |
|---|---|---|---|
| 240 students, 5 choices, 6 blocks | 1,200 | 0 left out (proven in 0.3 s) | 0 (proven) |
| 240 students, 5 choices, 5 blocks | 1,200 | 22 left out (at least 20) | 38 |
| 240 students, 6 choices, 6 blocks | 1,440 | 1 left out (proven in 8 s) | 1 |
| 300 students, 4 choices, 4 blocks | 1,200 | 136 to 142 left out (at least 123) | 175 |
| 60 students, 5 choices, 5 blocks | 300 | 47 left out (at least 7) | 53 |

With as many blocks as choices every student's courses must use every block, which is why
those rows leave choices out; a school usually adds a block or offers courses in fixed
groups (a course's allowed blocks). The "at least" of the 5-block and 4-block rows is the
rooms reason, known before the search (50 rooms for the 55 sections the takers need, 40 for
53), and the 6-choice row is proven when the search reaches the same reason's 1 (60 rooms
for 61 sections); the 60-student row's 7 is the core-guided search's. The 300-student row
moves with the clock: four runs gave 136, 138, 142 and 142 (131 to 150 before the first
plan). On the 60-student school a separate annealing search over where each section goes,
ignoring section sizes, finds 44 at best. Another 240-student school with 5 blocks reaches 9
in 30 s (8 to 10 before the first plan, 16 to 19 without the hint); with the same
deterministic budget, eight more such schools leave 105 out in all from the first plan and
118 without it (better on five, worse on one).

## Why a choice is left out

[`explain`](src/explain.rs) gives each left-out choice one line for the talk with the student,
and what could change:

| case | reason | advice |
|---|---|---|
| a full section | `A 블록 반은 다 참 (28/28명)` | courses with seats in the student's free blocks |
| a clash | `B 블록은 화학 수업` | `화학을 C 블록으로 옮기면 B 블록에 넣을 수 있어요` when 화학 has a seat in a free block and its section stays above its smallest size |
| a course that did not open | `반이 열리지 않았어요: 고른 학생이 4명뿐이라 반의 최소 인원 5명이 안 돼요` | |
| a seat the plan already has (a hand edit, or a search stopped early) | `C 블록에 자리가 있음` | `C 블록에 바로 넣을 수 있어요` |

Where the course could not open a section in a free block because its special rooms were all
in use there, the reason says so: `A 블록은 경제 수업, B, C 블록은 과학실 1개 모두 사용 중`.

## What one change would buy (바꿔 보기)

When choices are left out, the question in the room is what to change: open one more section
(a teacher's hours), take one more student in each section, find one more classroom, and
with the teachers listed, give a teacher one more section, ask a part-time teacher to come
on one more block's day, or find one more teacher (a part-time teacher, 시간강사).
[`whatif`](src/whatif.rs) tries each alone, from the plan on
screen, and says how many choices the plan with that change leaves out:

- **which changes**: for each course with choices left out, one more section when its
  sections are all open, with what it needs in the block where most of its left-out
  students are free: one more classroom when that block's rooms are all in use, and a
  teacher when none of the course's teachers could teach it there (each who comes then
  teaches a section there or has as many as they may: one of them free there takes one
  more, `김교사 맡는 반도 하나 더 (4개 → 5개)`, else one who does not come then and has a
  section to spare comes then too, `박강사 C 블록에도 수업 (A, B → A, B, C)`, else `화학 교사도
  한 명 더 (1명 → 2명)`, a new teacher for one section); that teacher alone when the course may open more sections but has no teacher
  for one there; one more student each when one of its sections is full; one more classroom
  in each block whose rooms are all in use where such a course may go; one more of a
  `rooms` rule's special rooms (`과학실 하나 더 (1개 → 2개)`) when they are all in use in a
  block where one of its courses with choices left out may go. Those that may help
  the most left-out choices first, ties cheapest first (a seat, a room, a section or a
  teacher's section or day or a special room, a new teacher; what a section comes with
  adds to it), each edit once
  (a teacher of two such courses), at most 8.
- **credited fairly**: the settings as they are get the same search time first, from the
  plan on screen, and each change is solved from the best plan of the unchanged settings
  found so far. A change's plan that does not need the change is a plan of the unchanged
  settings (it lowers their count instead), and a plan found for one change that fits
  another's settings is shared (a section with its room whose plan uses only the room counts
  for that room alone too). A plan's teachers are its own to choose: a plan whose sections
  the unchanged teachers can teach (one section a block each, in the blocks they come to,
  within their loads: a flow, `restaff`) does not use a change of teachers, whatever teacher the search gave a section.
  A change whose plan does not need the classroom or the teacher it came with (the new
  section met in another block) is shown and taken without it.
  A change's gain is how many fewer it leaves out than the unchanged settings' best, so
  searching longer is not taken for the change's doing.
- **the same settings the page will have**: a change is an edit of the project JSON (a
  course's `sections` or `max`, a block's `rooms`, a `rooms` rule's `rooms` found by its
  `name`, a teacher's `max` or `blocks`, or one more teacher
  `새 교사(화학)` of that course for one section, who joins the list); one more student each
  keeps the course's section count when the count worked out from the takers would fall.
  The plan a change found passes the checker against the project with that edit, so taking
  it is one click.
  Each change only loosens the settings, so the plan on screen still fits and no change
  leaves out more.

On a small school where X's one section of 10 leaves 5 of its 15 out and the classrooms of
X's block are all in use: `X 반 하나 더 (1개 → 2개), A 블록 교실도 하나 더 (2개 → 3개)` 5 → 0,
`X 반 정원 한 명 더 (10명 → 11명)` 5 → 4, `A 블록 교실 하나 더` alone 5 → 5 (no section to put
there). On a made-up school of 180 students in 5 blocks of 8 classrooms (16 left out, 1,000
polls a search), one more room in B gives 3, in A 8, in E 9. When X's one teacher 김 teaches
its section in the block where its left-out are free: `X 반 하나 더 (1개 → 2개), X 교사도 한 명
더 (1명 → 2명)` 5 → 0 (`새 교사(X)는 A 블록`); when they are free in another block and 김 may
teach one section: `X 반 하나 더 (1개 → 2개), 김 맡는 반도 하나 더 (1개 → 2개)` 5 → 0. On the
made-up school in 6 blocks with ten teachers of two courses each, at most four sections (69
left out after searching as long), `교사1 맡는 반 하나 더 (4개 → 5개)` gives 51. When 물리학 (20
takers, sections of 10) and 화학 (10) share one 과학실 in two blocks, `과학실 하나 더 (1개 →
2개)` 10 → 0. When X's teacher 김 comes on A's and B's days only and X's five left out are
free in C: `김 C 블록에도 수업 (A, B → A, B, C)` 5 → 0 (`김은 C 블록 X`).

## After 수강 정정 (앞 편성 지키기)

Registration is changed after the plan is out (수강 정정): some students leave, some come, some
change a choice. Solving afresh gives a plan as good as the first, but moves most students
to other blocks and sections, after the timetables went out. [`keep`](src/keep.rs) solves the
new registration from the earlier plan (`solve --keep EARLIER.json`; the page keeps the plan
on screen when the registration file is read again) and weighs two plans:

- **the plan that moves fewest**: the earlier plan mended to fit the new registration (its
  sections whose course or block no longer fits closed, as are those over the teachers who
  come to their block, too-big ones trimmed, the choices that lost their place left out),
  then a search in which every place of that plan stays and each choice left out, each earlier place not kept (a student's course in the block of
  the earlier plan) and each earlier section's teacher not kept in its block weighs one.
- **the plan that leaves out fewest**: a search for the fewest left out from the mended plan
  (about half the time), then a search under that count for the most earlier places and
  teachers kept, trying the first plan's values first.

When one plan is no worse on both counts, it alone is shown. Otherwise the plan that leaves
out fewer is shown first unless it moves more than 5 more earlier choices for each choice
fewer it leaves out (`STAY_WORTH`), and the other is one click away (`other` in the JSON,
`조정을 2개로 줄이려면 앞 편성의 선택 397개를 옮겨야 해요`). A course
whose section count the school did not set keeps as many sections as the earlier plan had
where fewer would do (`raised`; check and xlsx of that plan need `--keep` too, the page
writes the count in the course table). Each earlier choice is then 그대로 (same section),
같은 블록 다른 반, 블록이 바뀜 or 빠짐 (조정), each new one 새로 넣음, and a section that only
changed its name (물리학 3반 now 물리학 2반, the same students) is said so; sections are numbered
in the earlier order where they pair up, by teacher first. `check --keep` gives the same
comparison for any plan, and `xlsx --keep` adds the sheet 바뀐 학생 (the counts, then a row per
moved or new choice: 학번, 이름, 과목, 바뀐 것, 앞 반, 앞 블록, 새 반, 새 블록).

On a made-up school of 240 after 정정 (12 students fewer, 12 more, 8 with a choice changed),
solving afresh moves 926 of the 1,132 earlier choices to another block; keeping moves 5 and
leaves out no more. With 40 students fewer, 10 courses would need fewer sections: with the
fewest sections 348 choices move, keeping the earlier sections none. With two teachers per
course, all 32 earlier sections keep their teacher in their block (6 afresh); there the plan
that keeps the most leaves out 3 and moves 5, the other leaves out none and moves 137, so
the first is shown. On the page's example school (192, 6 leave, 6 come, 4 change a choice,
10 seconds) the plan shown moves no student and leaves out 8, and leaving out 2 would move
397 earlier choices.

## Workbook

Six sheets (seven after 수강 정정, with 바뀐 학생), the same bytes for the same input: **블록 편성** (a row per block: each section
with its size and teacher, to print), **반별 명단** (a row per student per section, filters on),
**학생별** (every student's course in each block, left-out choices in red), **조정 필요**
(학번, 이름, 과목, 이유, 할 수 있는 일, 빈 블록), **과목별 인원** (chosen, placed, left out,
sections and their blocks), **점검** (how the search ended, the checker's verdict, the
reasons found before solving, each special room with its courses and how many of their
sections each block uses, and each teacher who comes on some blocks' days with what they
teach then). 학번 cells are text, so leading zeros stay.

## Exam timetable (고사 시간표)

Under 고교학점제 every student has their own courses, so before each exam week the school
works out which exams may share a period (no student takes both) and how to spread each
student's exams over the days; schools do this by hand or with a spreadsheet macro.
[`exam`](src/exam.rs) does it for the students of a project:

- `exam-draft` makes the exam week: an exam for each course someone takes (each student sits
  the courses of the sections they are in, so left-out choices sit nothing; without a plan,
  their choices), minus `--skip` (courses without a written exam), plus `--common` (exams
  everyone sits, such as 공통과목, which a registration of electives does not list); `--days`
  as a count or as names (the page names them from the first exam day, weekdays only),
  `--periods` a day (3). An exam may be fixed to a day, a period or both.
- Hard rules: each exam in one period it may use; no student with two exams in one period;
  no student with more than `max_per_day` exams in a day (default: the periods). Soft: each
  exam a student has in a day beyond `easy_per_day` (default 2) counts 1, and the solver
  makes the count as small as it can.
- Before solving, [`bound`](src/exam.rs) gives reasons a person can check: a student whose
  exams the days cannot hold (`20101 학생: 시험이 5과목인데 하루 최대 2과목씩 2일이면 4과목까지라
  시간표가 없어요`), exams that pairwise share students and outnumber the periods (`과목 5개(…)는
  둘씩 모두 함께 보는 학생이 있어 서로 다른 시간이 5개 필요한데, 시험 시간은 4개뿐이에요`), two
  fixed exams in one period with a student in both, and students whose exam count forces a
  heavy day (a lower bound on the count).

The encoding: one variable per exam and period it may use (exactly one each); a clause per
pair of exams with a shared student and per period; per group of students with the same
exams and per day, a sequential counter over "this exam is on this day" with the day's limit
hard and each exam beyond the easy number soft, weighted by the group's size. The search:

1. **Linear MaxSAT search** until it has a timetable and 20% of the time is gone (70% at
   most). A school whose electives each sit in one block (선택군) ends here: its exams fall
   into one period per block and the optimum is proven in milliseconds.
2. **Simulated annealing** from the best timetable until 75% of the time. A move takes an
   exam to another period it may use with its Kempe chain (the exams of the two periods
   linked to it through shared students swap periods), so no student ever has two exams at
   once; a move that puts too many exams in someone's day is undone; the count is kept
   exactly per student and day. Its random numbers and its e^-x use plain arithmetic, so a
   poll budget gives the same timetable natively and in WebAssembly.
3. **Core-guided search (OLL)** from the best timetable for the rest: a lower bound, and the
   optimum when it meets the best timetable.

| exam week | result |
|---|---|
| the page's example school after its plan: 192 students, 16 exams, 4 days of 3 periods | 0 heavy days, proven in 20 ms |
| 240 students, 5 electives in 6 선택군 blocks: 20 exams, 3 days of 3 | 0, proven in 31 ms |
| 400 students, 6 blocks of 4 courses with 3 popular ones also in the next block, 2 exams for everyone, 4 days of 3 (5,000 polls, 3 s) | 126 exams over two a day; plain linear search with the same budget ends at 192 |
| another such school, 30 s by the clock | 140 after 2 s; linear search alone reaches 254 in 30 s and no better from 140 in 120 s |
| 600 random small weeks | the optimum every time, against every timetable there is |

A course whose sections run in several blocks shares students with nearly every other exam,
so it needs a period of its own; with as many such courses as there are spare periods, some
heavy days cannot be avoided, and the lower bound the solver proves there is far below what
it finds (11 to 19 against 140): more days, or fewer courses spread over blocks, is the remedy.

The workbook (seven sheets): **고사 시간표** (days by periods, each exam with its takers),
**과목별** (each exam's day, period and takers by homeroom), **학생별** (each student's exam in
every period and their busiest day), **고사실 명단** (per period, the students sitting an exam,
by homeroom and 학번, for exams sat in the students' own rooms), **시험지 봉투** (an envelope for
each exam and room with its count of papers, for packing the papers of a period whose rooms
hold several electives), **하루 많은 날** (each student
day over the easy number, red over the limit), **점검** (the checker's verdict, the reasons,
how the search ended).

### The whole school in one week (전교 고사 시간표)

A registration is one grade's, so `exam-draft` makes one grade's week; but the exam rooms
and the proctors are the school's: with students out of their own classrooms (below) a room
may hold 1학년 and 3학년 at once, and a teacher proctors for every grade. `exam-merge`
([`merge`](src/exam.rs)) makes one week of the grades' weeks:

- The days and periods must be the same, or a week may stop early (its days the first days
  of the longest); otherwise it names the two that differ.
- An exam in two grades' weeks is two papers (1학년 수학 is not 2학년 수학), so each is named
  after its grade, `수학(1학년)` and `수학(2학년)`, the grade read from the week's 학번s (or
  `수학(2번째)` after its week); an exam in `--shared` stays one paper, sat by both grades in
  one period. Weeks of one grade share their papers. A day or period fixed in a week holds;
  fixed differently in two, it says so.
- Students are matched by 학번: one in two weeks sits the exams of both. The day limits are
  the first week's, and it notes limits that differ. The title is `--title`, else the
  weeks' own when they share one, else after the grades (`1·2·3학년 고사`, `전교 고사` when
  a week's 학번s do not tell its grade): a school's week is no one grade's.

A grade whose students all sit the same exams (1학년's 공통과목) has no registration:
`exam-roster` ([`roster_week`](src/exam.rs)) makes its week from a list of students (.xlsx,
.xls, CSV or text, the 학번 and 이름 columns found as a registration's, or 학년·반·번호; other
columns such as 생년월일 are left alone), each student sitting every `--common` exam.

The page does it in one step: `op_exam_draft` with `"grades"` (each grade's week, drafted
once from its project file, registration or list of students, with its own `common` and
`skip`) makes each grade's week again with the page's days, periods and limits
([`reshape`](src/exam.rs): the same as drafting it with those settings, which
`tests/exam.rs` checks) and merges them after the page's own grade.

The merged week is solved, checked and written as any other. Grades without a student in
common share periods freely, and every rule of a grade holds in the merged week, so a
timetable of it is a timetable of each grade's week: `tests/exam.rs` merges 60 random sets
of two to four weeks and checks each timetable found against each week's own rules.

### On to the proctoring rota (감독 배정)

`exam-proctor` (the page's "감독 배정 양식 받기") writes the timetable as the template of the
proctor app ([`apps/proctor`](../../apps/proctor)), which finds each sheet by its headings:
**시험 시간표** (날짜, 교시, 시작, 끝 and a column per grade; the exams of a period, electives
side by side, share a cell as `물리학Ⅰ, 화학Ⅰ`; for a merged week a grade's column names its
exams without the grade, `수학` for `수학(1학년)`), **교사 명단** (the headings, to fill or to
replace with the school's own list dropped in with it), **고사실** (each homeroom with one
정감독, since the exams are sat in the students' own rooms: a grade's rooms are watched
whenever any of it sits an exam, the rest studying), **학부모 감독** (the headings: parents who
help when proctors run short take 부감독 posts only, never in a room where their child's class
sits) and **쓰는 법**. Grades and homerooms come
from five-digit 학번s (20305: 2학년 3반); without them there are no rooms and it says so.
`--first-day` (the page's first exam day) fills the date column with the school days from it,
the rule the page names the days by, so the proctor app's days read `7/6(화)` as here; without
it the days' names go in and the help sheet asks for dates. The proctor app keeps every
teacher of an exam sat in a period off duty then (or off that grade's rooms), electives
included. `tests/proctor.rs` reads the workbook with the proctor app's own reader, adds a
teacher list and assigns the rota with its solver, and checks against blockplan's timetable
that no teacher watches a room while their own exam is sat (240 students, 22 exams in 12
periods, 6 of them with electives side by side: 96 duties); the page's e2e drops the
downloaded workbook into the proctor page and assigns.

## Exam rooms (고사실 배정)

From the 2026 2학기 기말고사 high school students sit their exams in a room other than their
own classroom, two proctors to a room (교육부, 「스마트기기 활용 부정행위 대응 방안」,
2026-11-24). `exam-rooms` ([`seating`](src/seating.rs)) gives every student a room and a seat
for each exam of a timetable, one of two ways:

- **고사실 고정** (`--mode fixed`, the default): one room and seat for the whole week; then as
  few (class, room) pairs as it can, so that a class moves together;
- **교시마다 이동** (`--mode move`): a room and seat for each period, the sitters of an exam
  side by side; then as few (exam, room) pairs, so that the papers of an exam go to few rooms.

Either way no room holds more than its seats, nobody sits in their own classroom (the room
named `2-3` or `2학년 3반` for 학번 203xx; `--own-room` allows it), and the proctors over the
week are as few as it can find: 2 for a room in a period an exam is sat in it, 1 for a room
whose students only study then (`--exam-staff`, `--study-staff`). A student with no exam in a
period their grade sits one studies in a room (`--no-study`: they are elsewhere). The rooms are
the students' classrooms, each with as many seats as its class has students (or `--seats`),
or a file of lines such as `2-1 28` and `시청각실 40`.

What any seating needs comes first: in each period, the fewest rooms that seat its sitters and
the fewest that seat everyone present, each kept out of their own classroom (a set of rooms
does when its seats hold them all and, for each room in it, the others hold that room's class:
Hall's condition, as a room keeps out at most one class). The bound says no, word for word,
exactly when no seating exists, and an answer that meets it is the optimum. A room for each
period meets it unless those two sets of rooms clash; one room for the week cannot when
electives scatter, as a room then holds a sitter in nearly every period:

| week | one room for the week | a room for each period | bound |
|---|---|---|---|
| three grades of 10 classes of 28 in their 30 classrooms, electives in 6 periods | 271 | 271 | 271 |
| the same, students without an exam elsewhere | 262 | 262 | 262 |
| one grade of 8 classes of 30, 5 of 20 electives, one exam a period (20 periods) | 285 | 211 | 211 |
| the same, students without an exam elsewhere | 254 | 102 | 102 |
| 3,000 random small weeks, half each way | the fewest proctors, then the fewest pairs, every time, against every seating there is | | |

The search: a greedy start (one room for the week: students by grade, periods present and
class, filling the rooms from each place in their list in turn, so that grade 1 fills grade
2's classrooms and so on; a room for each period: the period's sitters by exam, the biggest
first, then those studying), then simulated annealing over moves, swaps, ejection chains,
three-cycles, swaps of whole rooms and gathering a class or an exam into one room, the cost
kept as the checker counts it; room by period it takes each period in turn, the budget going
to the periods its start leaves room to better. `exam-rooms -o SEATING.json` writes the
seating with its rooms and rules, which `exam-rooms-check` checks again (for example after a
hand edit).

`exam-xlsx --seating SEATING.json` writes the exam workbook by exam room (eight sheets):
**학생별** gains each student's room and seat (one room for the week: in two columns; a room
for each period: in each period's cell, `국어 (2-5 12번)`, or `자습 (2-5 12번)` for a period
they study), **과목별** each exam's takers by exam room, **고사실 명단** lists each period by
room and seat (자습 for those studying), **시험지 봉투** counts each exam's papers for the
rooms it is sat in, the new **고사실 사용** has each room's periods in use (the exams sat in
it with their sitters, those studying, the proctors) and **점검** adds the rules, the proctors
against the bound, any rule broken and each period's proctors.

`exam-proctor --seating SEATING.json` (the "감독 배정 양식 받기 (이 고사실대로)" button of the
page's card 5) writes the proctor app's workbook for that seating: **고사실 사용** takes the
place of **고사실**, a row for each room in each period it is used (날짜, 교시, 고사실,
정감독 1 and the rest 부감독 as the seating counts its proctors, the exams sat in it or 자습,
the classes sitting one there, the head counts). The proctor app reads it as rooms used slot
by slot: each slot's posts are the room's own, a teacher whose own exam is sat in a room keeps
off that room (by-room subject rule) and a homeroom teacher off the rooms where their class
sits an exam, so the posts are the seating's proctors. `tests/proctor.rs` seats the made-up
school both ways, reads the workbook back through the proctor app's reader, assigns every post
(고사실 고정 167 duties, 교시마다 이동 149, the seatings' counts) and checks against
blockplan's own seating that no homeroom teacher watches a room where their class sits an
exam and no teacher a room where their own exam is sat; the page's e2e drops the downloaded
workbook into the proctor page with a teacher list and assigns.

`exam-seatmap --seating SEATING.json` ([`seatmap`](src/seatmap.rs), the "좌석 배치도 받기
(인쇄용)" button) writes the seat charts to post on each room's door as one HTML page, plain
HTML and CSS with no script, A4 landscape, a printed page a chart: the room, who is in it and
its proctors, then its desks seen from the back with the front (교탁) at the top, seat 1 at
the front of the first column and the seats down each column (분단, `--columns`, default 6)
and on to the next, each desk with its 학번 and name. One room for the week gives a chart a
room with its periods beside the desks (the exams sat in each, with their seat numbers when
there is more than one, so each desk gets the right paper, and the proctors), or on a page of
their own when they do not fit; a room for each period gives a chart a room and period, in
period order, a desk showing its exam when the room holds more than one. A room with more
seats than ten rows takes more pages. `tests/seating.rs` reads the charts back: every student
at their seat once (once a period), the seats down each column, names escaped, a 200-seat hall
on two pages; the made-up school of 576 students prints on 26 pages (24 rooms) one way and 272
the other, a chart a page.

`exam-slips` ([`slips`](src/slips.rs), the "개인별 시험 안내 받기" buttons of the exam card and
the seating card) writes every student's exam week on a slip of their own, to print and hand
out in homeroom, as one HTML page in the same plain style, A4 portrait: the week's title, the
class, 학번 and name, then the days down and the periods across, each cell the exam sat then
(the periods a day lacks shaded), and a line of the exams the timetable gives no period. With
`--seating` each slip also says where: the room and seat for the week under the name when the
room is fixed, or the room and seat in each cell when it changes by period (and 자습 with its
room and seat for a period spent studying in a room). Slips come class by class in 학번 order,
each class from a new page (a homeroom teacher's pile), two across when the periods fit and
as many down as the slip's height allows (the longest exam and room names set it), with
dashed lines to cut along; students without an exam that week get none. `tests/seating.rs`
reads every slip back against the timetable and the seating, without one and seated both
ways, and a small week by hand (a day of two periods, an exam without a period, a name to
escape, a 학번 that tells no class); the CLI test and the page's e2e check the bytes against
the op, and the e2e prints the page and checks no slip is cut off and each page prints on one.

## CLI

`blockplan import | bound | solve | check | whatif | xlsx | wcnf`, `blockplan exam-draft |
exam-roster | exam-merge | exam-bound | exam-solve | exam-check | exam-xlsx | exam-proctor` and `blockplan exam-rooms |
exam-rooms-check | exam-seatmap | exam-slips` (`blockplan --help`). `--json`
prints one JSON line per CLI.md (`input`, `ok`, `findings`: one `blockplan/left-out` per
left-out choice with its reason and advice, one per broken rule; for `whatif` one
`blockplan/what-if` per change that helps, low), then the report the page uses (for `whatif`
each change's edit of the project and its plan). Exit status: 0 nothing left out and every rule kept, 1 choices left out or a rule broken
or no plan, 2 usage or I/O error, 3 no plan found in the time. `wcnf` writes the instance for
any MaxSAT solver. `solve --start PLAN.json` begins from a plan (a course fixed to a block,
a setting changed): its sections, blocks and left-out choices are pinned for a moment, and
when they still fit the project the search goes on from there, so the answer leaves out no
more choices than that plan (`started` in the JSON is its count). A plan that no longer fits
is set aside, and the text output says so. `solve --keep EARLIER.json` (an earlier plan, or
a project file with one) solves after 수강 정정 keeping that plan (not with `--start`), says what
moved, and puts the other plan in the JSON (`keep`, `raised`, `stays`, `other`); `check --keep`
and `xlsx --keep` compare a plan with it (exit 1 when the file has no sections).
`exam-solve --start TT.json` does the same for a timetable. The exam commands exit 1 when no timetable can exist (`exam-draft`, `exam-roster`,
`exam-merge`, `exam-bound`, `exam-solve`; `exam-roster` also when the list has no students,
`exam-merge` when the weeks cannot be one, and `exam-roster` exits 2 without `--common`) or a timetable breaks a hard rule (`exam-check`, one `blockplan/exam-rule`
finding each), and `exam-solve` 3 when nothing was found in the time. `exam-proctor` exits 1
when the students' 학번s name no homerooms or `--first-day` is no date. `exam-rooms` exits 1
when no seating can exist (one `blockplan/seat-reason` finding per reason) or the timetable
has a student sit two exams at once, and 3 when nothing was found in the time;
`exam-rooms-check` exits 1 with one `blockplan/seat-rule` finding per broken rule, and
`exam-xlsx --seating`, `exam-proctor --seating`, `exam-seatmap` and `exam-slips --seating` when
the seating is not JSON or not one of that week and timetable (`exam-seatmap` exits 2 without
`--seating` or with `--columns` outside 1 to 12); `exam-slips` also exits 1 when the timetable
has a student sit two exams at once.

## WebAssembly

`mem_alloc`, `mem_free` and `op_import`, `op_bound`, `op_solve`, `op_check`, `op_compare`, `op_whatif`,
`op_xlsx`, `op_wcnf`, `op_exam_draft` (with `grades` and `shared`, the whole school), `op_exam_roster` (file
bytes; `common`, `days`, `periods`), `op_exam_merge` (a list of weeks; `shared`, `title`), `op_exam_bound`, `op_exam_solve`, `op_exam_check`, `op_exam_xlsx` (with an optional `"seating"`),
`op_exam_proctor` (with an optional `"seating"`), `op_exam_rooms`, `op_exam_rooms_check`, `op_exam_seatmap` (`"seating"`, `"columns"`; the HTML page), `op_exam_slips` (an optional `"seating"`; the HTML page) (`op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64`, result
`[u32 LE JSON length][JSON][binary]`), the same protocol as the other bundles. `op_solve`
imports `env.now_ms()` and `env.progress(ptr, len)` (`{"cost", "plan"}` of each better plan,
at most every 250 ms); its options are `seconds`, `polls` and `start` (a plan, as `--start`;
the page sends the plan on screen, so re-solving after fixing a course never ends worse) or
`keep` (the earlier plan, as `--keep`). `op_compare` takes `{plan, earlier}` and answers as
`op_check` with `keep` and `raised`; `op_xlsx` adds 바뀐 학생 for a plan with `earlier`.
`op_exam_solve` reports `{"cost", "timetable"}` the same way and takes the same options
with a timetable as `start`; `op_exam_rooms` reports `{"cost"}` of each better seating, its
options the timetable and the rules (`timetable`, `rooms`, `seats`, `mode`, `own_room`,
`study`, `exam_staff`, `study_staff`, `seconds`, `polls`). `op_whatif` takes the plan on screen (`plan`), `seconds` for all
its searches (or `polls` for each) and `limit`, and reports `{"done", "of", "same", "trial"}`
after each search. The JSON of each operation is in [`ops`](src/ops.rs). The project
JSON leaves out what the engine works out from the rest (a course's blocks when it may use
all of its kind, its section count when it is what the takers need, `per_block` when it does
not limit), so an edit of `max`, of the blocks or of the students is followed.

## Gates

`make verify.blockplan` (about a minute on 4 vCPU): import of every shape and file kind,
solving (every plan checked by the engine's checker; the first plan accepted by it and
reported first, with labs, `apart` and teachers too; proven optimum with a spare block; the
tight case at most 13 left out with a fixed budget where plain linear search leaves 25; the
same budget gives the same plan; the time limit; a start plan is the floor and keeps a fixed
course; no time: the first plan, or nothing found when there is none; relaxed, no plan), every
reason (a teacher who does not come, or teaches another section then, among them), what one
change would buy (the small schools word for word, a part-time teacher's day among them; on
the 180-student school
every change's edit gives the settings it was solved with, the plan on screen fits them
leaving out as many, every plan passes the checker, a plan that does not need its change
counts for the unchanged settings; the JSON answer the same twice and sorted by gain), 수강
정정 (keeping moves under a tenth of what solving afresh moves and leaves out no more;
sections kept where fewer would do; teachers keep their blocks; a teacher who stops coming
on a block's day hands the section to another teacher of the course and nobody moves, and
when none of them comes then only that section's students move; the other plan compared the
same), the workbook read back, the CLI; for exams, 600 random weeks against every timetable
there is (the encoding's cost is the checker's on each, the solver's answer is the optimum,
the reasons never claim too much), the reasons word for word, a school after its block plan
(common exams, a fixed exam, a start timetable as the floor), the spread-course school
against plain linear search, the annealing's counts against the checker after every move,
the exam commands, the exam rooms (3,000 random weeks both ways against every seating, the
reasons word for word, a week worked out by hand, a grade whose electives scatter, three
grades in their classrooms, the JSON operation and its refusals, the CLI's exit codes), and
the proctoring workbook read and solved by the proctor app's code
(`tests/proctor.rs`, with the school days from a first day over weekends, month and leap
year ends). `make verify-full.blockplan` adds the comparison with plain linear
search and the five-school table with a fixed budget. Both also check the page
(`apps/blockplan`): see its README.
