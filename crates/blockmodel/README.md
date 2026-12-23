# blockmodel

Elective blocks for high schools under the credit system (고교학점제 선택과목 블록·분반 편성)
as weighted MaxSAT, with no dependencies (`no_std` + `alloc`, `forbid(unsafe_code)`, builds
for `wasm32-unknown-unknown`).

After course registration (수강신청) every student has a list of chosen electives. The
person who draws up the timetable (교육과정 부장, 시간표 담당) then has to decide which time
blocks each course meets in, how many sections (분반) it gets and how large they are, which
teacher takes each section and which students sit in it, so that

- no student has two courses in one block,
- every section stays within its size limits and every course within its section count,
- no block needs more classrooms than it has,
- every section has a teacher who teaches that course, is free in that block (and comes
  to school then: a part-time teacher may come on some days only) and stays within their
  load,
- courses that must not meet together (a shared lab, a part-time teacher) do not.

When that is impossible the plan leaves the fewest choices out, and those are the students
to talk to about changing a choice. `blockmodel` turns the problem into a weighted CNF any
MaxSAT solver can take (the `satkit` crate in this workspace solves it in the browser),
turns the solver's answer back into a plan, checks any plan (solver-made or edited by hand)
rule by rule with messages in plain Korean, and finds reasons, before any solving, why some
choices must be left out.

Engines in this workspace may not depend on each other, so this crate produces the formula
and a product bundle solves it with `satkit`.

```rust
use blockmodel::{Model, bound, check, decode, encode};

let m = Model::from_json(json_text)?;
for msg in bound(&m)?.messages(&m) {
    println!("{msg}"); // reasons some choice must give, checkable by hand
}
let (wcnf, dec) = encode(&m)?;          // solve wcnf with any MaxSAT solver
let plan = decode(&dec, &solver_bits)?; // bits[v - 1] = value of variable v
let report = check(&m, &plan)?;         // also for plans edited by hand
for v in &report.violations {
    println!("{}", v.message);
}
```

## Model JSON

```json
{
  "blocks": [
    {"id": "A", "kind": "3학점", "rooms": 9},
    {"id": "B", "kind": "3학점", "rooms": 9},
    {"id": "C", "kind": "2학점"},
    "D"
  ],
  "courses": [
    {"id": "물리학", "kind": "3학점", "min": 10, "max": 28},
    {"id": "화학", "kind": "3학점", "max": 28, "sections": {"min": 1, "max": 3}, "per_block": 1},
    {"id": "경제", "kind": "3학점", "blocks": ["A"], "max": 30},
    {"id": "일본어", "kind": "2학점"},
    "진로 탐색"
  ],
  "teachers": [
    {"id": "김민수", "courses": ["물리학", "화학"], "max": 3},
    {"id": "박지영", "courses": ["화학"], "blocks": ["A", "C"]}
  ],
  "students": [
    {"id": "20101", "courses": ["물리학", "화학", "일본어"]},
    {"id": "20102", "courses": ["화학", "경제", "일본어", "진로 탐색"]}
  ],
  "rules": [
    {"type": "apart", "courses": ["물리학", "화학"]},
    {"type": "rooms", "name": "과학실", "rooms": 2, "courses": ["물리학", "화학", "생명과학"]}
  ],
  "allow_drop": true
}
```

- `blocks`: a block is a set of hours that recurs through the week (A 블록 = 월 2교시, 수 4교시,
  금 1교시). Every section in a block meets at the same time. `kind` (for example the
  credit count) keeps a course in blocks of its own kind; `rooms` caps the sections that
  can meet in the block (absent: no limit). A bare string is a block with that id.
- `courses`: `blocks` lists the blocks it may use (default: every block of its kind);
  `min` and `max` bound a section's size (default 1 and no limit); `sections` is the
  number of sections in all, a number or `{"min", "max"}` (default: from 0 up to as many as
  the students who chose it need, `ceil(chosen / max)`, or 1 without `max`; a course nobody
  chose gets none); `per_block` caps the sections in one block (default: no cap beyond
  `sections`). A bare string is a course with every default.
- `teachers`: the courses each one can teach, their most sections in all (`max`) and the
  blocks they can teach in (`blocks`, default every block: a part-time or visiting teacher,
  시간강사 or 순회교사, who comes on some days takes only the blocks that meet then). A
  course no teacher lists needs no teacher.
- `students`: unique `id` and the chosen courses (no repeats, at most 64).
- `rules`: `apart` keeps the listed courses out of each other's blocks; `rooms` is a set of
  special rooms the listed courses share (a lab, a computer room): in each block their
  sections together are at most `rooms` (1 or more, required). `name` names them in messages
  (default `특별실`). The block's own `rooms` still count every section.
- `allow_drop` (default `true`): a choice may be left out at cost 1. With `false` every
  choice must fit, or there is no plan at all.

Names are matched exactly. Limits: 256 blocks, 4,096 courses and teachers, 50,000 students,
sizes and counts up to 100,000. `Model::validate` checks the same rules for models built in
code; `encode`, `check` and `bound` call it first.

## Plan and report JSON

Plan (`decode`, `Plan::to_json`; `size` is ignored on reading):

```json
{"sections": [
  {"course": "물리학", "block": "A", "teacher": "김민수", "size": 2, "students": ["20101", "20103"]}
 ],
 "dropped": [{"student": "20102", "course": "경제"}]}
```

`check(...).to_value()`:

```json
{"feasible": false, "hard": 1, "cost": 1, "violations": [
  {"kind": "too_large", "hard": true, "cost": 0, "message": "물리학 A 블록 1반: 31명, 최대 28명보다 많음"},
  {"kind": "dropped", "hard": false, "cost": 1, "message": "20102: 경제를 넣지 못함 (선택 조정 필요)"}]}
```

| `kind` | what is wrong |
|---|---|
| `wrong_block` | a section in a block its course may not use, or naming a course, block, teacher or student that does not exist |
| `empty_section`, `too_small`, `too_large` | a section's size |
| `per_block`, `section_count` | sections of a course in one block, in all |
| `rooms` | more sections in a block than classrooms |
| `no_teacher`, `not_qualified`, `teacher_away`, `teacher_clash`, `teacher_load` | teachers (`teacher_away`: a block they cannot come to) |
| `missing`, `twice`, `student_clash`, `not_chosen` | a choice in no section, in two places (sections or the drop list), two courses of one student in one block, a student in a course they did not choose |
| `drop_not_allowed` | a choice left out under `"allow_drop": false` |
| `apart` | courses of an `apart` rule in one block |
| `special_rooms` | more sections of a `rooms` rule's courses in a block than its rooms (`A 블록: 과학실을 쓰는 반 3개, 과학실 2개보다 많음`) |
| `dropped` | (soft, cost 1) a choice left out |

Messages pick the Korean particle from the last syllable (`물리학을`, `지리를`, `물리학(심화)을`,
`화학Ⅱ를`); where the text does not tell (Latin letters) they write both (`AI을(를)`).
`blockmodel check --json` writes this report on one line after `input` (the plan file),
`ok` and `findings` (one `blockmodel/<kind>` per violation, `high` when hard, `medium` for
a choice left out), as every proofworks tool does ([CLI.md](../../CLI.md)).

## The encoding

- `sec(c, b, k)`: course `c` has more than `k` sections in block `b`, a ladder for
  `k < per_block`, so section counts have one value each.
- `take(s, i, b)`: student `s` takes their `i`-th choice in block `b`; `drop(s, i)`: it is
  left out (only with `allow_drop`). Exactly one of them per choice; at most one course
  per student per block; a taken course has a section in that block.
- Sizes: `k` sections of a course in a block hold between `min·k` and `max·k` of its
  takers there (totalizers cut at the largest threshold asked, in the directions needed).
  Any such count splits into `k` sections of allowed size, so `decode` splits the takers
  as evenly as it can and the checker agrees.
- `teach(t, c, b)`: as many qualified teachers as sections, at most one section per
  teacher per block, at most `max` in all; only for the blocks the teacher can come to, so
  a block none of a course's teachers comes to gets no section of it.
- `apart`: at most one of the listed courses has a section in each block.
- `rooms` rules: in each block, at most `rooms` of the listed courses' sections (a totalizer
  over their section ladders).
- Soft clauses: `¬drop(s, i)`, weight 1 each. The cost of every assignment that satisfies
  the hard clauses is the number of choices its plan leaves out, which is exactly the cost
  the checker reports for that plan.

The encoding does not say which section of a course a student sits in, nor which teacher
takes which section: `decode` fills those in. A hand-edited plan can still break them (an
uneven split, two sections swapped between teachers), and the checker reports it.

On made-up school years (`tests/common/mod.rs`, `school`: 240 students in classes of 30,
half leaning to science, choosing electives out of 20 by popularity; sections of 5 to 28;
10 rooms per block; two teachers of at most 4 sections for the ten most popular courses):

| students x choices, blocks | variables | hard clauses | satkit |
|---|---|---|---|
| 240 x 5, 6 blocks | 53,749 | 599,021 | every choice kept, proven optimal in 1.5 s |
| 240 x 6, 7 blocks | 85,753 | 994,975 | every choice kept, proven optimal in 1.6 s |
| 240 x 5, 5 blocks (every student needs every block) | 44,965 | 496,229 | 24 choices left out after 5 s, 17 after 60 s; not proven optimal |

With exactly as many blocks as choices the search stays open: the product should show the
best plan so far and keep improving it while the user reads it.

## Bound

`bound` finds, before any solving, reasons that a plan must leave choices out, each one a
person can check by hand:

- `홍길동: 고른 과목 3개 중 서로 다른 블록에 넣을 수 있는 것은 2개뿐 (1개는 조정 필요)`
  (a matching between the student's courses and the blocks they may use falls short);
- `물리학: 3명이 골랐지만 열 수 있는 반의 자리는 2명뿐 (1명은 조정 필요)` (sections times size),
  `물리학: 2명만 골라 반의 최소 인원 5명이 안 되므로 반을 열 수 없음 (2명은 조정 필요)` (a closed
  course; its choices are left out whatever happens and the student reasons skip it);
- `블록 A, B의 교실이 모두 2개라 반은 2개까지인데, 신청 인원대로 열려면 반이 4개 필요해요. 반 2개를
  줄이면 가장 적게 빠지는 경우에도 2명이 빠져요 (물리학 반 2→1개 1명, 화학 반 1→0개 1명)` (rooms:
  when every block of a kind has a room count, that kind's sections cannot outnumber the rooms
  in all; the sections given up are the ones that leave out the fewest students, the part-filled
  section of a course before its full ones, so no plan does better. A block's rooms also cap the
  sections each course can have there, which tightens the seat count above);
- `물리학, 화학은 블록 A에만 둘 수 있는데 교실이 모두 1개라 반은 1개까지예요. 신청 인원대로
  열려면 반이 2개 필요해요. 반 1개를 줄이면 가장 적게 빠지는 경우에도 1명이 빠져요 (물리학 반
  1→0개 1명)` (the same for the courses kept to some blocks, as a school that runs its 선택군 as
  blocks keeps them: those blocks' rooms over the courses kept within them. Sets of blocks that
  share no block hold different courses, so their losses add up; a kind counts whichever says
  more, its blocks in all or such sets);
- `과학실 1개를 함께 쓰는 물리학, 화학은 블록 A, B에서 반을 2개까지 열 수 있는데, 신청 인원대로
  열려면 반이 3개 필요해요. 반 1개를 줄이면 가장 적게 빠지는 경우에도 1명이 빠져요 (물리학 반
  2→1개 1명)` (the same for a `rooms` rule: its rooms, or the block's if fewer, in each block its
  courses may use; rules with no course in common add up, and this counts against the classroom
  reasons whichever says more), and `프로그래밍: 5명이 골랐지만 컴퓨터실이 1개라 반은 블록마다
  1개까지, 열 수 있는 반의 자리는 4명뿐 (1명은 조정 필요)` (a rule's rooms also cap each of its
  courses' sections in a block, which tightens its seats);
- `김민수, 박지영이 맡는 물리학, 화학은 반을 합쳐 2개까지 열 수 있는데 (김민수 최대 1개, 박지영 B
  블록에만 와서 1개), 신청 인원대로 열려면 반이 3개 필요해요. 반 1개를 줄이면 가장 적게 빠지는
  경우에도 1명이 빠져요 (화학 반 2→1개 1명)` (the same for teachers: the courses only some
  teachers can teach have no more sections than those teachers can take, each one section a
  block of those courses that they come to, and no more than their most. The sets looked at are
  each course's teachers and each group of teachers linked by courses they share; sets with no
  course in common add up, even when they share a teacher, and this too counts against the
  classroom reasons whichever says more);
- `과목 3개(물리학, 화학, 경제)는 반이 하나씩인데 둘씩 모두 함께 고른 학생이 있어 서로 다른 블록이
  3개 필요하지만, 쓸 수 있는 블록은 2개(A, B)뿐 (함께 고른 학생: 물리학·화학=1, 물리학·경제=3,
  화학·경제=2)` (single-section courses pairwise chosen together; looked for only when the
  others find nothing, since it never raises the bound above 1).

A course with teachers opens only in the blocks one of them can come to, and every reason
above reckons with those blocks: `1: 고른 과목 2개 중 서로 다른 블록에 넣을 수 있는 것은 1개뿐 (1개는
조정 필요, 물리학은 교사가 올 수 있는 B 블록에만, 화학은 교사가 올 수 있는 B 블록에만)`, `물리학:
3명이 골랐지만 교사가 올 수 있는 블록이 B뿐이라 열 수 있는 반의 자리는 2명뿐 (1명은 조정 필요)`, and
`경제: 1명이 골랐지만 가르칠 교사가 이 과목의 블록(A, B)에 올 수 없어 반을 열 수 없음 (1명은 조정
필요)`.

`drops` is the larger of two sums over disjoint sets of choices, each plus the choices of
closed courses: the students' matching shortfalls, and the open courses' seat shortfalls plus
the students the rooms or the teachers leave out (or 1 for a clique). It never exceeds the
true minimum (the random gate compares it with brute force on 2,000 models, and it is exact
on 733 of the 771 that must leave choices out, some with special rooms or part-time
teachers; on 600 small 선택군 schools, the kept-blocks rooms reason speaks in 244 and is exact
in 241); it is often lower. With
`"allow_drop": false` a positive bound means there is no plan, and the messages say why.

## Command line

```
blockmodel encode [--cnf] [-o OUT] MODEL.json   DIMACS WCNF (or the hard part as CNF)
blockmodel decode MODEL.json SOLUTION           solver answer -> plan JSON
blockmodel check [--json] MODEL.json PLAN.json  violations in Korean, or a JSON report
blockmodel bound [--json] MODEL.json            reasons choices must be left out
blockmodel stats MODEL.json                     model and encoding size
```

```
$ blockmodel encode model.json -o model.wcnf
$ satkit maxsat --time 10 model.wcnf > model.sol
$ blockmodel decode model.json model.sol > plan.json
$ blockmodel check model.json plan.json
쓸 수 있는 편성표: 반드시 지킬 규칙 위반 0건, 넣지 못한 선택 0개
```

Exit status: 0 nothing to report, 1 problems found (`check`) or choices that must be left
out (`bound`), 2 usage or input error.

## Gates

`make verify` (no network, about 25 s on 4 vCPU from a warm build): no_std / no unsafe,
no_std and wasm32 builds, and `cargo test --release`:

- **random vs brute force**: 2,000 random small models (1-3 blocks, 1-4 courses, 1-4
  students, kinds, rooms, block lists, sizes, section counts, per-block caps, teachers
  with loads and some with the blocks they come to, `apart`, special rooms, drops allowed
  or not): the MaxSAT optimum of the encoding (satkit,
  dev-dependency only) equals the fewest choices left out over every plan (enumerated);
  "no plan" is exactly "hard clauses unsatisfiable"; the solver's plan passes the checker
  at that cost and reads back from its JSON; the bound never exceeds the optimum.
- **pinned plans**: 3,000 random plans, valid or not (choices dropped, missing, in two
  blocks; section counts and teachers around what is needed), pinned into the encoding:
  satisfiable exactly when the checker finds no hard violation, at the checker's cost.
- **random medium**: 60 models of 3-6 blocks, 4-10 courses, 8-40 students: whatever plan
  the solver returns in 1.5 s passes the checker at the solver's cost.
- **fixtures**: a valid plan and one fault at a time for every rule; exact violations and
  messages; the pinned encoding agrees. The bound's reasons word for word, special rooms,
  part-time teachers and teachers of several courses among them.
- **school**: the table above (spare block: optimum 0 required; no spare block: a checked
  plan within 5 s).
- **fuzz**: 60,000 byte-mutated and 40,000 tree-mutated model JSON documents, mutated plan
  JSON, garbage solver bits, plans with indices out of range, 33 invalid models built in
  code: no panic; accepted models read back from their own JSON unchanged.
- **cli**: encode (file, `-o`, standard input), decode (bit string and literal lines),
  check (good plan, broken plan, `--json`), bound, stats, errors.

`make verify-full` runs the random tests with ten times the cases and gives the tight
school 60 s.
