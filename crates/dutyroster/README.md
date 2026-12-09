# dutyroster

Next month's shift roster for a ward (or a security team, a care home, an on-call rota),
made on this computer: people, shifts, headcounts, forbidden sequences, requests and fairness
become rules of the [`rostermodel`](../rostermodel) engine and are solved as weighted MaxSAT
with [`satkit`](../satkit). Existing roster tools give no answer
when staff are short; dutyroster always returns a roster when one exists and lists the
shortfalls ("5일 N: 1명 부족 (필요 3명, 배정 2명)"). The offline page is [`apps/dutyroster`](../../apps/dutyroster).

## 쓰는 법 (개발자가 아니어도)

[dutyroster.html](https://github.com/Perdume/proofworks/raw/main/apps/dutyroster/dist/dutyroster.html)을 받아
더블클릭하세요. 인터넷이 없어도 되고, 이름과 요청은 이 컴퓨터 밖으로 나가지 않아요. 자세한 쓰는 법은 [앱 README](../../apps/dutyroster/README.md).

## Rules

Every rule is on or off, hard (must hold) or soft (each violation costs its weight, in units):

| rule | unit of violation | default |
|---|---|---|
| headcount minimum per day and shift (weekday / weekend-holiday) | one missing person | soft 100 |
| headcount maximum | one extra person | soft 20 |
| at least *k* people of grade *g* or above on a shift | one missing senior | soft 60 |
| forbidden sequences (`N-D`, `N-E`, `E-D`, `N-O-D`, user-defined, 2-5 codes) | one occurrence | hard |
| at most *k* nights in a row | one (k+1)-day window ending this month | hard, 3 |
| after a run of nights, *k* days off | one working day in the rest | soft 30, 2 |
| at most *k* working days in a row | one (k+1)-day window | hard, 5 |
| days off per month in [min, max] (per-person override) | one day outside | soft 20 |
| at most *k* nights per month (per-person override) | one night over | soft 20 |
| requests: "if possible" or "must" (leave) | one unmet request | soft 10 / hard |
| shifts a person cannot work; cells fixed by hand | always hard | |
| fairness of nights, weekend days, holidays worked | one unit outside the even share [floor, ceil] | soft 3 / 2 / 2 |

The last days of the previous month (per person) take part in sequences and runs. The
settings file is JSON (`model::model_from_json`; the page writes and reads it).

### Settings → engine rules

`model::engine::to_engine` turns the page's settings into `rostermodel` rules; codes keep
their numbers (working shift *s* is engine shift *s*, off is the last one), so rosters and
the previous month carry over as they are:

| page setting | `rostermodel` rule |
|---|---|
| headcount min / max per shift and day | `cover` per shift and distinct number, over a day list |
| seniors on a shift | `cover` with a grade tag; a person of grade *g* carries the tags of grades ≤ *g* ("책임 이상") |
| forbidden sequences | `forbid`, one per pattern |
| nights / working days in a row | `max_run` over the night shifts / every working shift |
| days off after nights | `rest_after` (nights, then off) |
| days off per month, nights per month | `count`, one per distinct per-person range |
| requests, fixed cells | `request` (fixed cells always hard, "고정 칸") |
| shifts a person cannot work | the person's `cannot` mask |
| fairness | `count` inside the even-share band, per person (nights over the people who can work nights; weekend and holiday days worked) |

Every engine rule remembers which page rule it came from, so a violation is marked on the
right row, day or setting; the text is the engine's ("5일 D: 1명 부족 (필요 3명, 배정 2명)").

## How it solves

1. **MaxSAT** (satkit linear search) on the whole month, hard rules hard, on the WCNF
   `rostermodel` writes: counting rules sit on totalizers built in both directions, so one
   soft unit clause per missing or extra unit charges exactly the units its checker counts.
2. **Large-neighbourhood search**: free a few people (or half the month of them, or a run of
   days for everyone), fix every other cell of the best roster, solve that smaller MaxSAT to
   the optimum, keep it when better. The neighbourhood grows when a step proves nothing better
   exists inside it and shrinks when a step runs out of time. Each step is exact, so hard
   rules keep holding and the cost only falls.
3. If phase 1 finds nothing (hard rules contradict each other, e.g. a "must" N on the 5th and a
   "must" D on the 6th with N→D forbidden), **relax**: hard rules become soft clauses heavier
   than all soft ones together, so the roster breaks as few hard units as possible and names
   them. Fixed cells and shifts people cannot work stay hard; a fixed cell on a shift the
   person cannot work is refused up front.

Before solving, the capacity arithmetic is stated (shifts needed vs. what people can work
while keeping their minimum days off): satkit measured that a counting argument is hopeless
for CDCL, so it is reported, not searched.

Every roster shown, the solver's or a hand-edited one, is judged by `model::check`, which is
`rostermodel::check`: it reads cells directly, never goes through the encoding, and words
each violation in Korean.

Restarts: satkit's default Glucose restarts stalled on one seating model (`seatplan` moved to
Luby). On the roster wards they do not: in a 10 s linear search on the fixture wards Glucose
restarts every 117-250 conflicts (Luby every 374-383), and neither policy wins across the wards
(fewest violated soft clauses 6 / 19 / 132 with Glucose, 6 / 16 / 140 with Luby), so the
default stays (`examples/restarts.rs`, `research/dutyroster/README.md`).

## Verified

`make verify.dutyroster` (about 60 s warm on 4 vCPU):

- **Settings → engine = the product's own checker, by brute force**: the checker this crate
  had before `rostermodel` merged is kept as a test oracle (`tests/oracle`), written in the
  page's terms (headcount per day, off-day ranges, bands). On 6,000 random small models (1-3
  people, 2-5 days, 1-2 shifts, every rule kind at random on/off, hard/soft and weight,
  previous-month days, requests, fixed cells) the MaxSAT optimum of the engine's encoding
  equals the least oracle cost over every roster, strict (3,258 models with an optimum, 2,742
  with no valid roster) and relaxed (2,503 of those resolved); the engine's checker agrees
  with the oracle roster by roster (a seventh of all rosters); the decoded roster costs
  exactly the optimum; JSON round trip.
- **Rule by rule**: 3,000 larger random models (1-8 people, 1-21 days, 1-3 shifts, up to 7
  previous-month days), 20 random rosters and the solver's answer each: units per page rule
  (hard and soft) are the same in the engine's report and the oracle's, every violation has
  a text and sits inside the month; every one of the 15 rule kinds occurs.
- **Wards** (`tests/data`, made by `research/dutyroster/make_fixtures.py`; January 2027, D/E/N,
  N-D, N-E, E-D, N-O-D forbidden, at most 3 nights and 5 working days in a row, 11-13 days off,
  one senior per shift, made-up names):

  | ward | people | shifts needed / workable | result |
  |---|---|---|---|
  | enough | 20 | 319 / 400 | every hard rule, no shortfall, every leave kept |
  | tight | 16 | 308 / 320 | every hard rule, no shortfall, every leave kept |
  | short | 12 | 308 / 240 | every hard rule; 68 missing = 25 shortfalls listed + 43 days off worked |

- Fixed cells survive solving again; contradicting "must" requests give `conflict` with one
  hard unit broken and named; hand edits are re-checked; the `.xlsx` reads back cell for cell;
  3,000 mutated settings files never panic (and the engine agrees with the oracle on each
  one that parses).
- **The page's engine = the CLI**: the WASM inside `dist/dutyroster.html`, run in Node, gives
  the same roster, check report and `.xlsx` bytes on every ward (deterministic poll budget).
- `make verify-full.dutyroster`: both editions in Chromium from `file://` (example ward, pasted
  request table, stop a long search, edit and fix a cell, solve again around it, `.xlsx` = CLI
  bytes, settings round trip, next month): 0 network requests, 0 console errors.

### Solve times

Native, 4 vCPU (`make timing`); the WASM in Node gives the same costs at the same limits.
The first roster (one SAT call on the hard clauses) takes 13-41 ms natively on every ward; a
time limit ends within 10 ms of it.

| ward | 5 s limit | 20 s limit |
|---|---|---|
| enough (20 people, 25,639 variables, 156,380 hard + 4,887 soft clauses) | cost 28 | cost 28 |
| tight (16 people, 19,641 variables) | cost 467 | cost 449 |
| short (12 people, 14,304 variables) | cost 6,166, 25 short | cost 5,397-5,460 (two runs), 19 short |

The page's example ward (14 people, 6 seniors) reaches cost 3 in 5 s. In the "enough" ward
the remaining cost is structural: one senior per shift needs 93 senior shifts from 5 seniors,
more nights each than the even share.

## CLI

```
dutyroster solve MODEL.json [--seconds S] [--polls N] [--json] [-o ROSTER.json]
dutyroster check MODEL.json ROSTER.json [--json]
dutyroster xlsx  MODEL.json ROSTER.json [-o OUT.xlsx] [--title TEXT]
dutyroster wcnf  MODEL.json [-o OUT.wcnf]      # the rules as DIMACS WCNF for any MaxSAT solver
```

The binary follows the workspace's command-line conventions ([CLI.md](../../CLI.md), `make
cli`): `--help` and `--version` anywhere, `-` reads the settings from standard input, and
`--json` writes one JSON line per run: `input`, `ok` (every hard rule holds), `findings` (one
per violation, `dutyroster/cover-min` style, `high` for a hard rule, with `who` and `day`),
then the report the web page gets. Exit status 0 when every hard rule holds, 1 when the
roster breaks a hard rule, none was found, or a file is not a valid settings file or roster
(with `--json`, a line with `error`), 2 on usage or I/O errors.

## WebAssembly

`mem_alloc`/`mem_free` and `op_solve`, `op_check`, `op_xlsx`, `op_wcnf` with the family call
convention (`src/wasm.rs`); `op_solve` imports `env.now_ms` and `env.progress`.

## Engines

`rostermodel` (rules → WCNF, decoding, checking with Korean explanations), `satkit` (MaxSAT),
`ooxml` + `zipkit` (the workbook): all workspace crates, no outside dependency. `.ics` export
per person waits for `icskit` (R4-05), importing people from an `.xlsx` for `xlsxread`
(R2-01); pasting from Excel works now.
