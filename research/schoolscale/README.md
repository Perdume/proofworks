# schoolscale: made-up high schools, from the registration to the proctors' rota

blockplan and proctor tried on whole schools of realistic sizes: 수강신청 files in, block
plans, exam week, exam rooms and proctors' rota out, every handed-out file read back and
checked by code that shares nothing with the programs. Tried on commit 2f9938ae
(2026-12-22). Nothing in `crates/` or `apps/` is changed here; what was found is listed
below with the way to see it again.

| file | what it does |
|---|---|
| `schools.py` | writes a school's files from a size and a seed (2 to 18 classes a grade) |
| `run.py` | runs one school through every step of the command line, timed and checked |
| `verify.py` | the checks: plans, timetables, seats, duties and every workbook, from the files alone |
| `oddfiles.py` | the same small school in the shapes schools keep files in: what is read wrong, and whether anything is said |
| `oracle.py` | CP-SAT on the same block plan or exam week, for a second opinion (`pip install ortools`) |
| `page.mjs` | the school in the page itself: standstill of the page and memory at each step |

```
cargo build --release -p blockplan -p proctor
python3 run.py MAX --periods 4 --dir /tmp/max      # about 80 s; XS S M L XL XXL MAX
node page.mjs /tmp/max --slow 4                    # the files run.py left, in Chromium
python3 oddfiles.py                                # about 20 s
```

The courses, 선택군 and 택N follow the 2022 curriculum tables that 계남고, 덕산고 and ps.hs.kr
schools publish for the 2025 and 2026 entrants; class sizes lie around the 2026 average of 23.1.
No real registration file was available, so what students choose together is a guess.

## Results: sizes

Limits: 30 s a block plan, 15 s the exam week, 10 s the rooms, 4 cores of a cloud machine, one
thread each. No handed-out file was wrong, nothing hung, no step ran past its limit.

| school | classes a grade | students | choices left out, grades 2 and 3 | exams beyond two a day (bound) | duties, seats fixed / moving (bound) | largest memory | whole chain |
|---|---|---|---|---|---|---|---|
| XS | 2 | 91 | 4 and 11 (both the fewest possible) | 0 (0) | 92 / 89 (89) | 56 MB | 27 s |
| S | 4 | 234 | 2 and 0 (fewest) | 36 (14) | 221 / 199 (199) | 71 MB | 66 s |
| M | 7 | 499 | 0 and 0 | 28 (0) | 466 / 402 (396) | 91 MB | 49 s |
| L | 10 | 770 | 0 and 0 | 4 (0) | 695 / 585 (583) | 191 MB | 70 s |
| XL | 12 | 1,059 | 0 and 0 | 69 (0) | 895 / 736 (733) | 429 MB | 73 s |
| XXL | 15 | 1,473 | 0 and 0 | 101 (0) | 1,133 / 919 (910) | 470 MB | 80 s |
| MAX | 18 | 1,827 | 0 and 0 | 122 (0) | 1,335 / 1,096 (1,092) | 716 MB | 82 s |

- With rooms to spare a block plan takes under two seconds at every size. `--planted` (a plan
  that seats everyone is known to exist) and `--tight` (no room, lab or teacher to spare)
  also end at 0 for M and up.
- The fairest rota for 133 teachers takes about 3 s. With fixed seats, two proctors a
  room do not fit "하루 2번" in S, XL, XXL and MAX; the program says so in a hundredth of a second, with the day and the
  counts, and "하루 3번" gives a rota.
- In the page, MAX with the page's thread slowed four times stands still for at most 1.8 s
  (making the exam-room workbook) and under 0.6 s anywhere else.

## Findings

Numbers are the ones `oddfiles.py` prints. ✗ marks what goes wrong without a word.

Files read wrong:

- (2) ✗ A 합계, 소계, 신청 인원 or 계 row with the word in the 학번 column becomes a student who
  chose every course. With the word in the 이름 column it is dropped, with a note.
- (4) One text column more in a table of O marks (진로희망, 계열, 담임) turns the whole table
  into the "cells hold course names" shape: half the choices, courses called O and 의사.
- (5) ✗ An 이수학점 column (12 for everyone) becomes a course.
- (6) One row a choice with a 교과군 column before 과목명: every choice becomes "탐구".
- (7) 학번(5자리), 학번 (예: 20101), 학년/반/번호 are not taken as the 학번 column: students go by
  name, namesakes merge, the numbers become courses. 학번(필수) and 학번을 입력하세요 in a form
  are refused.
- (8) One sheet a class: only the first is read, with a note. A cover sheet first: refused.
- (9) ✗ In a form the 개인정보 동의 answer, 건의 사항 and 예비 choices count as courses, and
  "(3학점)" on some answers makes a second course of the same name. The page has no way to
  drop a column or a course afterwards.
- (10) 1학년 명단: classes side by side (명렬표) give the first class only, 학년반 (1-3) with 번호
  gives names for ids, ✗ no 학년 column gives ids like 0101.
- (11) Four-digit 학번 (2315): exam rooms fail with "고사실이 없어요", not with the reason.
- (12) Teacher list: ✗ a 담임 cell that Excel turned into a date (2-3 to 2026-02-03), ✗ 담임학년
  and 담임반 in two columns, ✗ 교과 written once for a group of rows. The rota then warns only
  that no room fits.
- (13) Students who chose nothing are left out with a note, and so are missing from the exam
  week and its rooms.

Rules and options that quietly do not apply:

- (3) ✗ "자기 과목 시간에는 감독하지 않기" compares the teacher's 과목 with the exam's name. A
  staff list says 국어, 수학, 사회; the 2022 curriculum's exams are 공통국어1, 대수, 통합사회1. In 20
  rotas of six exams, 51 duties fell on the teacher's own subject, with no warning.
- (1) ✗ Command line only: `--seconds 1.5` drops every option. `solve --keep` no longer keeps,
  `exam-solve --start` starts from nothing, `whatif` says there is no plan. The options go
  through a JSON reader that takes whole numbers only, and `ops.rs` replaces what it cannot
  read with nothing.

Search:

- (14) Short of rooms, a large grade stays well above what is possible. XL with 12 rooms a block
  (`run.py XL --narrow --only blocks`), grade 2: 120 left out after 30 s, 119 after 180 s,
  while CP-SAT finds a plan with 101 that `blockplan check` accepts. The two plans differ in the
  sections of two courses: 중국어 (66 students) has three and 사회와 문화 (142) four, against two
  and five. With those two numbers typed in, blockplan reaches 106 in 30 s. A search step
  frees the sections of two or three courses for at most 1.5 s, and none made that exchange.
  Elsewhere the gap is small: 120 against 116 for grade 3 of XL, 17 against 15 for grade 2 of L.
- (15) The exam week's first stage takes memory: 1,193 MB in the page for MAX with a 5 s limit
  (six days of four periods). On the command line that week takes 841 MB and XL's 602 MB;
  started from a finished timetable, 249 and 382 MB. So most of it is the counter built over
  the poor first answers, as it was for block plans before 8976b21b.

To see (14):

```
python3 run.py XL --narrow --only blocks --dir /tmp/xl
python3 oracle.py plan /tmp/xl/2.json /tmp/xl/2.plan --seconds 80 --out /tmp/xl/cp.plan
../../target/release/blockplan check /tmp/xl/2.json /tmp/xl/cp.plan
```

## Not tried

The proctor page at these sizes, repair after an absence, swaps and parents at these sizes, 택1
arts groups together with "선택군대로 블록 정하기", and any file from a real school.
