# rostermodel

Shift-roster rules as weighted MaxSAT, with no dependencies (`no_std` + `alloc`,
`forbid(unsafe_code)`, builds for `wasm32-unknown-unknown`).

A head nurse, a guard-company manager or whoever draws up the on-call list describes the
month once: kinds of shift, people, and rules such as "at least five on D", "one senior per
shift", "no N→D", "at most three nights in a row", "two days off after nights", "8 to 10 days
off", "김 wants the 5th off". Each rule is hard (must hold) or soft with a weight.
`rostermodel` turns that into a weighted CNF any MaxSAT solver can take (the `satkit` crate
in this workspace solves it in the browser), turns the solver's answer back into a roster,
and checks any roster (solver-made or hand-edited) rule by rule with messages in plain
Korean, such as `5일 D: 1명 부족 (필요 5명, 배정 4명)`.

Engines in this workspace may not depend on each other, so this crate produces the formula
and the product bundle (`dutyroster`) solves it with `satkit`.

```rust
use rostermodel::{Model, encode, decode, check, capacity};

let m = Model::from_json(json_text)?;
println!("{}", capacity(&m)?.message()); // enough people at all?
let (wcnf, dec) = encode(&m)?;           // solve wcnf with any MaxSAT solver
let roster = decode(&dec, &solver_bits)?; // bits[v - 1] = value of variable v
let report = check(&m, &roster)?;        // also for rosters edited by hand
for v in &report.violations {
    println!("{}", v.message);
}
```

## Model JSON

```json
{
  "days": 31,
  "first_weekday": "fri",
  "holidays": [1],
  "shifts": [
    {"id": "D", "name": "데이"}, {"id": "E"}, {"id": "N", "name": "나이트"},
    {"id": "O", "name": "휴무", "work": false}
  ],
  "people": [
    {"name": "김", "grades": ["경력", "책임"], "cannot": ["N"], "history": ["N", "N", "O"]},
    "이"
  ],
  "rules": [
    {"type": "cover", "shift": "D", "min": 5, "max": 7, "weight": 100, "label": "필요 인원"},
    {"type": "cover", "shift": "N", "min": 1, "grade": "경력"},
    {"type": "forbid", "pattern": ["N", "D"]},
    {"type": "forbid", "pattern": ["N", "O", "D"], "weight": 5},
    {"type": "max_run", "shift": "N", "max": 3},
    {"type": "max_run", "shift": "work", "max": 5, "weight": 10},
    {"type": "rest_after", "shift": "N", "rest_days": 2},
    {"type": "count", "shift": "off", "min": 8, "max": 10},
    {"type": "count", "shift": "N", "max": 7, "weight": 3},
    {"type": "request", "who": "김", "day": 5, "shift": "O", "weight": 20},
    {"type": "request", "who": "이", "day": 9, "shift": "D"},
    {"type": "fair", "shift": "N", "weight": 2},
    {"type": "fair", "shift": "work", "days": "weekend_or_holiday", "weight": 2}
  ]
}
```

- `days`: length of the period (1-400). Days are numbered from 1 everywhere in JSON, in
  violations and in messages. `first_weekday`: weekday of day 1 (`mon` ... `sun`, default
  `mon`); Saturday and Sunday are the weekend. `holidays`: day numbers.
- `shifts`: every person has exactly one shift per day, so days off are a shift too
  (`"work": false`). A bare string is a working shift with that id. At most 64 shifts.
- `people`: unique `name`; `grades`: tags matched by a rule's `grade` (give a senior every
  grade up to theirs, e.g. `["경력", "책임"]`, so "at least one 경력" counts them);
  `cannot`: shifts this person never works (hard); `history`: the previous period's last
  days, oldest first, which `forbid`, `max_run` and `rest_after` look back into.
- A shift set (`shift`, pattern elements, `rest`, `cannot`) is an id, an array of ids, or
  `"work"` (all working shifts), `"off"` (all others), `"all"`. An id wins over these words.
- `days` (in `cover`, `count`, `fair`): `"all"` (default), `"weekdays"` (Mon-Fri, not
  holidays), `"weekend"`, `"holidays"`, `"weekend_or_holiday"`, or an array of day numbers.

Every rule may have `weight` (absent or `null` = hard; a number = soft, cost per unit of
violation; `0` switches the rule off), `label` (shown in its messages), `people` (names the
rule applies to) and `grade` (only people with this grade).

| `type` | fields | unit of violation (soft cost = weight x units) |
|---|---|---|
| `cover` | `shift`, `min`, `max`, `days` | on each selected day, one person short of `min` or over `max` among the people counted (`people`/`grade`) |
| `forbid` | `pattern` | one occurrence of the sequence on consecutive days, per person; windows reaching into `history` count, windows wholly in the history do not |
| `max_run` | `shift`, `max` | one window of `max + 1` consecutive days in `shift` ending in the period (a run of `max + 3` days costs 3) |
| `rest_after` | `shift`, `rest_days`, `rest` (default `"off"`) | after a block of `shift` ends (day in it, next day not), one day of the next `rest_days` inside the period that is not in `rest` |
| `count` | `shift`, `min`, `max`, `days` | per person, one selected day short of `min` or over `max` |
| `request` | `who`, `day`, `shift`, `want` (default `true`) | 1 if the cell is not in `shift` (or is, with `"want": false`); a hard request pins a cell |
| `fair` | `shift`, `days` | the spread (most minus fewest selected days in `shift`) across the rule's people |

A fairness target ("everyone 6 or 7 nights") is a soft `count` with `min` 6 and `max` 7;
`fair` minimizes the spread itself.

## Roster and report JSON

Roster: `{"people": [{"name": "김", "shifts": ["D", "D", "N", ...]}, ...]}` (every person of
the model once, one id per day). `check(...).to_json()`:

```json
{"feasible": false, "hard": 1, "cost": 30, "violations": [
  {"rule": 0, "kind": "short", "who": null, "name": null, "day": 5, "how_much": 1, "hard": false, "cost": 10,
   "message": "[필요 인원] 5일 D: 1명 부족 (필요 5명, 배정 4명)"}, ...]}
```

`kind` is one of `short`, `over` (cover), `forbid`, `run`, `rest`, `too_few`, `too_many`
(count), `request`, `unfair`, `cannot`; `rule` indexes `rules` (`null` for `cannot`).
`tally` gives per-person days per shift, working days, weekend and holiday work.
`rostermodel check --json` writes this report on one line after `input` (the roster file),
`ok` and `findings` (one `rostermodel/<kind>` per violation, `high` when hard), as every
proofworks tool does ([CLI.md](../../CLI.md)); `capacity --json` adds
`rostermodel/not-enough-people` when the bound is above 0.

## The encoding

Variable `x(p, d, s) = 1 + (p * days + d) * shifts + s` (`Decoder::var`); exactly one shift
per cell is hard. Cardinalities are totalizers cut at the largest bound asked, built over
the cheaper side of a shift set (counting `O` rather than `D, E or N`) and, wherever a soft
clause reads them, in both directions: then no counter output can be lazily false, and the
cost of **every** assignment that satisfies the hard clauses equals the checker's cost of
its roster (not only the optimum). Each soft clause is one unit of violation of one rule
(`Decoder::soft_rule`). `fair` uses "someone has at least j" / "everyone has at least j"
indicators per level j, so the violated levels are exactly the spread. History days are
constants folded into the clauses.

On the round-4 probe month (25 nurses x 31 days x D/E/N/O, cover 5/5/4, no N→D / N→E / E→D,
at most 3 nights in a row, 2 days off after nights, 8-10 days off; `tests/data/p13.json`):

| | variables | clauses | literals |
|---|---|---|---|
| probe CNF (sequential counters, `research/nondev/probes4/p13_roster.py`) | 79,050 | 159,641 | 387,511 |
| `rostermodel` | 13,262 (17%) | 44,249 (28%) | 115,640 |

`satkit` solves it in about 20 ms and the checker finds no violation.

`capacity` is a counting bound computed before solving, which CDCL solvers are poor at:
per-person working days (period minus hard minimum days off, hard day-off requests) against
the cover minimums (largest over disjoint shift sets). It is sound: no roster that keeps the
hard rules misses fewer person-shifts than `bound`. For the understaffed month
(`tests/data/p13-understaffed.json`, D/E 7, N 6) it reports
`필요한 근무 620칸, 할 수 있는 근무 최대 575칸: 최소 45칸 부족`; with hard cover there is no
roster, so the product should offer soft cover and show the shortfall.

## Command line

```
rostermodel encode [--cnf] [-o OUT] MODEL.json      DIMACS WCNF (or the hard part as CNF)
rostermodel decode MODEL.json SOLUTION              solver answer -> roster JSON
rostermodel check [--json] MODEL.json ROSTER.json   violations in Korean, or a JSON report
rostermodel capacity [--json] MODEL.json            need vs. available working days
rostermodel stats MODEL.json                        encoding size
```

```
$ rostermodel encode tests/data/p13.json -o p13.wcnf
$ satkit maxsat --time 10 p13.wcnf > p13.sol
$ rostermodel decode tests/data/p13.json p13.sol > roster.json
$ rostermodel check tests/data/p13.json roster.json
```

## Gates

`make verify` (no network, about 10 s on 4 vCPU from a warm build): no_std / no unsafe,
no_std and wasm32 builds, and `cargo test --release`:

- **random vs brute force**: 20,000 random small models (1-3 people, 1-6 days, 2-4 shifts,
  every rule kind, hard and soft, filters, history, holidays): the MaxSAT optimum of the
  encoding (satkit, dev-dependency only) equals the smallest checker cost over every roster
  (enumerated, up to 4,096 per model); "no roster" is exactly "hard clauses unsatisfiable";
  the solver's roster passes the checker at that cost; two random rosters per model pinned:
  the lowest and the highest cost any assignment can give them both equal the checker's
  cost; the capacity bound never exceeds the real shortfall.
- **random medium**: 300 models of 4-8 people x 5-10 days x 3-5 shifts: solver cost =
  checker cost, pinned rosters cost-exact.
- **fixtures**: positive and negative rosters for every rule kind, history, day selections,
  grades, labels, switched-off rules; exact violations and messages; pinned encoding agrees.
- **p13**: encoding smaller than the probe CNF, solved, roster checked; understaffed month:
  capacity 620/575/45, MaxSAT roster within 4 s, solver cost = checker cost, shortfall ≥ 45.
- **oracle corpus**: 400 committed (model, roster) cases scored by an independent Python
  checker written from this README (`research/rostermodel/oracle.py`); the Rust checker
  agrees on every hard-unit count and cost.
- **fuzz**: 100,000 byte-mutated and 60,000 structurally mutated model JSON documents,
  mutated rosters, garbage solver bits, invalid models built in code: no panic, accepted
  models round-trip through JSON.
- **cli**: encode, decode (bit string and literal lines), check, capacity, stats, errors.

`make verify-full` adds a fresh 5,000-case Python oracle corpus and a mutation run: 13
deliberate encoder bugs (window bounds, history offsets, totalizer directions and limits,
fairness links, grade filter, literal signs), each of which the random gate must catch.
