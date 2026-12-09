# proctor research notes

`fixtures.py` writes the three fixture schools in `crates/proctor/tests/fixtures/`
(deterministic; `--check` fails if the committed files differ):

| school | what | rules | result |
|---|---|---|---|
| `easy` (여유) | middle school, 3 grades × 6 rooms, 2 corridors, 42 teachers (3 with 감면, 3 away some days), 4 days × 2–3 periods | own subject: the whole period; homeroom; 2 a day; 2 in a row | assigned, fairest proven (0.1 s native, 0.15 s WASM) |
| `tight` (빠듯) | high school, 3 grades × 10 rooms, grade 1 with an assistant (부감독), 3 corridors, 68 teachers, 5 days × 2–3 periods | own subject: that grade only; homeroom; 2 a day; 2 in a row | assigned, fairest proven (0.45 s native, 0.5–0.65 s WASM) |
| `impossible` (불가능) | `tight` with 10 more teachers away on 12/16 (연수) | same | refused at once: 118 posts on 12/16, at most 113 duties that day |

It also writes `easy.xlsx` and `tight.xlsx` with openpyxl: the template's three sheets,
the date only on the first period of each day (real dates, `m월 d일(aaa)` format; the
reader carries it down, as it does a merged cell), corridors as rows of the rooms
sheet, and a fixed core.xml timestamp so the files are reproducible.

## Restarts: Glucose or Luby (2026-12-09)

seatplan found that satkit's default Glucose restarts could go 100,000 conflicts without
one restart on a rule-free class (research/seatplan/README.md), and switched to Luby.
`cargo run --release -p proctor --example restarts` runs the stage-1 model (every rule
assumed through its selector) of each fixture school under seeds 1–20 with both, with a
budget of 200,000 conflicts; the impossible school skips the counting precheck, so the
solver has to refute it itself:

| school | restarts | runs | sat / unsat / unknown | conflicts (median, max) | restarts fired (median) | time (median, max) |
|---|---|---:|---|---:|---:|---:|
| easy | Glucose (default) | 20 | 20 / 0 / 0 | 219, 380 | 2 | 4 ms, 6 ms |
| easy | Luby | 20 | 20 / 0 / 0 | 217, 449 | 2 | 4 ms, 8 ms |
| tight | Glucose (default) | 20 | 20 / 0 / 0 | 1406, 3439 | 10 | 34 ms, 79 ms |
| tight | Luby | 20 | 20 / 0 / 0 | 1342, 2301 | 8 | 32 ms, 54 ms |
| impossible | Glucose (default) | 20 | 0 / 0 / 20 | 200000, 200000 | 824 | 2957 ms, 3288 ms |
| impossible | Luby | 20 | 0 / 0 / 20 | 200000, 200000 | 509 | 3154 ms, 3434 ms |

1. **No stall here.** Glucose restarts fire on this model (2 to 824 per run), and the two
   policies are within noise on the satisfiable schools. proctor uses Luby anyway (same
   as seatplan), so a model shape that starves Glucose cannot freeze the page.
2. **The day-level count is a pigeonhole.** With the precheck skipped, neither policy
   refutes the impossible school in 200,000 conflicts (3 s): "118 posts from teachers
   who can give at most 113 that day" is a counting argument that resolution needs
   exponentially many steps for. That is why `solve::precheck` counts before any search
   (posts per period against free teachers, per corridor, per day against each teacher's
   most duties that day, a small DP over the daily and consecutive limits and the
   periods they are away) and reports the clash in words, naming the rules the count
   used. The tiny gate checks that every such clash is really unsatisfiable by
   enumeration (2,072 of the 2,512 tiny clashes are counted in words).
3. The MaxSAT stage (`satkit::maxsat::solve`) builds its own solver with the default
   restarts; it has no hook for the restart policy. Its budget is a deterministic poll
   count, and on these schools it proves the fairest answer in well under a second
   (tiny gate: 0 of 2,488 answers left unproven within the default budget), so it was
   left as it is.

## Hall cuts for the rooms (stage 2)

Stage 1 decides who proctors a room in each period; stage 2 matches those teachers to
rooms and roles (Hungarian method). Homeroom and own-grade rules make some teachers
unfit for some rooms, so stage 1 alone may pick a set that cannot be matched. The model
adds, per period, the Hall condition for each set of rooms that some rule shuts teachers
out of ("the teachers who may enter these rooms are at least their posts"), once for
each rule combination (homeroom only, subject only, both), each behind exactly the
selectors it needs. An early version guarded one cut by both rules; the tiny gate
caught a clash called minimal that was not (case 33 of 5,000): dropping the homeroom
rule alone did not drop the cut. When a stage-1 answer still cannot be matched, a
König violator becomes a late cut and stage 1 runs again (CEGAR); that is rare: 0 times
in the 300 random schools of the quick gate, 2 in the 3,000 of the long one.

## The reported cost (long gate, 2026-12-09)

The first long run (3,000 random schools) stopped at school 990: the solver said 220,
the timetable it gave costs 210 by the test's own count. The "over the share" counters
(1st and last periods, corridors) are one-sided totalizers: k inputs true force output
k true, nothing forces it false. At the MaxSAT optimum no output is needlessly true,
but a model cut short by the budget can leave one on, and the soft-clause cost of that
model overstates its counts. The model now keeps what each soft group counts
(`model::Term`) and `Model::cost` reads the cost from the counts; the answer reports
that, compares the MaxSAT model with the first SAT model by it, and calls an answer
fairest when that cost meets the proven lower bound. `cost_is_the_timetables_when_cut_short`
(gate) solves 80 schools on budgets of 2 to 31 polls (61 cut short) and fails without
the fix (first school: 6,010 reported, 5,740 real).
