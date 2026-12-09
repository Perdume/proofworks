# Resuming the strength-2 record hunt

This folder has everything needed to pick up the search that produced the
records in `crates/covarr/records.toml` (section 8 of `../README.md`). The
search runs on one machine with no network access except the one clone below.

| file | what it does |
|---|---|
| `make_list.py` | start list for `extend2` from the living table: one line per table array, with the best known size for each of the next 60 column counts |
| `chain.sh` | one array, one column at a time: `covarr extend`, then the reducer alone, keep the smaller; stops at the first step not below the table |
| `front.py` | every verified array under the table in some output folders, without the ones another result beats |
| `mkrec.py` | writes record certificates (with the previous bound, the start file and its sha256, the method) and prints their `records.toml` entries |

## 1. Build and fetch the table

```sh
cargo build --release -p covarr --bin covarr --example extend2 --example postopt_hunt
git clone --depth 1 https://github.com/chrispbsmolen/ca-tools /tmp/ca-tools
```

`/tmp/ca-tools/table/ca_frame.csv` lists the best known size of every
(t, k, v) with the construction behind it; `table/arrays/` holds the arrays.
Note the clone date: every record names it. The records so far are measured
against the clone of 2026-12-09; if the table has moved since, compare the
old records against it too (`front.py` on `crates/covarr/catalog/records`).

## 2. Extension chains (`extend2`)

```sh
H=research/covarr/records/hunt
python3 $H/make_list.py /tmp/ca-tools 2 7 690 710 > /tmp/list.txt
mkdir -p /tmp/out
nohup target/release/examples/extend2 /tmp/list.txt /tmp/out 20000 1000000 2 > /tmp/out/log.tsv &
```

Arguments: list, output folder, tabu steps for the new column, reducer moves
per column, threads (one start line per thread), optional seed. Each line of
`log.tsv` is one step: `path t v k N_start uncovered extra N_ext N_final best tag secs`.
A chain stops once it drifts more than 2 % (at least 2 rows) above the table.
Arrays below the table are written as `CA_N_2_k_v_L.ca` (L is the list line),
every step as `ext_N_2_k_v_L_s0.ca`. One step on a 7-symbol array with 700
columns takes about 70 s, on a 9-symbol array with 1300 columns 4 to 6 min.

## 3. Long chains on one array (`chain.sh`) and the reducer alone

When a result is a few rows under the table, alternating one extension step
with a long run of the reducer alone carries it further (this is how
CA(122;2,129,7) became CA(126;2,139,7)):

```sh
$H/chain.sh /tmp/out/CA_151_2_744_7_8.ca /tmp/out/v7 7 155 155 155 155
```

The targets are the best known sizes for the next columns (the numbers after
the third field of that array's line in `/tmp/list.txt`). For the reducer
alone on one array, write `path 2 v target` to a list and run
`target/release/examples/postopt_hunt LIST OUTDIR MOVES THREADS`; it writes
`CA_*.ca` only below the target. It reads space-separated rows, so expand
compact rows first (`grep -v '^#' X.ca | grep -v '^ca ' | sed 's/./& /g'`).
It helps on extension results with 7, 9, 17 and 18 symbols and never on the
table's own arrays (they are already reducer-tight). Above about 500 columns a
run of 4e7 moves takes hours.

## 4. Turning results into records

```sh
python3 $H/front.py /tmp/ca-tools /tmp/out
```

prints `t v k N previous path | note` for every verified array under the
table that no other result beats (a CA(N; 2, k, v) also covers every smaller
k, so an entry with more columns and no more rows wins). For each new entry:

1. `python3 $H/mkrec.py /tmp/ca-tools 2026-12-09 'PATH|/tmp/ca-tools/table/arrays/START.txt|METHOD.'`
   with the start array from the note and a one-sentence method (copy the
   wording of an existing certificate in `crates/covarr/catalog/records/`,
   for example "covarr examples/extend2.rs adds 51 column(s) one at a time
   (tabu over the new column, coordinate-ascent extra rows, then the reducer;
   2e4 tabu steps and 1e6 reducer moves per column).").
2. Remove the certificates the new one beats (`git rm`), and their entries
   in `crates/covarr/records.toml`; append the printed entries and update the
   count in its status comment.
3. `python3 crates/covarr/tools/check_records.py crates/covarr/records.toml`.
4. `python3 lean/scripts/gen_covarr_catalog.py`, then delete the
   `lean/Covarr/Catalog/CA_*.lean` files of removed certificates. Arrays over
   50,000 cells get no Lean copy (`MAX_CELLS`).
5. Update the counts in `crates/covarr/README.md`, `lean/Covarr/README.md`
   (theorem count, records with and without a Lean copy), `GAPS.md` (G3) and
   the table in section 8 of `../README.md`.
6. `make verify` (pause running searches with `pkill -STOP extend2` and
   resume with `pkill -CONT extend2`); with Lean files changed, also
   `cd lean && make verify` with Lean 4.36 on the path.

## 5. Where the hunt stopped (2026-12-09)

Two `extend2` runs were stopped when the work was wrapped up:

- 7 to 9 symbols, ascending: the starts `CA_133_2_502_7` to `CA_151_2_693_7`
  are done. The last one ran out of targets, not out of room: its chain ended
  at CA(154;2,753,7), still under the table (155 up to 800 columns). Not yet
  run: `CA_152_2_708_7`, the 8-symbol arrays `CA_176_2_727_8` to
  `CA_184_2_743_8`, and the 9-symbol arrays `CA_225_2_988_9` to
  `CA_238_2_1024_9`. Lists: `make_list.py /tmp/ca-tools 2 7 700 710`,
  `... 2 8 720 745`, `... 2 9 980 1030`.
- 9 symbols near 1300 columns, descending: `CA_254_2_1313_9`,
  `CA_252_2_1311_9`, `CA_251_2_1307_9` and `CA_250_2_1305_9` are done
  (records up to CA(255;2,1327,9), table 256); these chains drifted above
  the table by 1330 columns. Not yet run: `CA_249_2_1300_9` and the
  8-symbol `CA_185_2_746_8`, `CA_186_2_748_8`
  (`make_list.py /tmp/ca-tools 2 9 1300 1300`, `... 2 8 746 748`).

Next steps, most promising first:

1. Continue the 7-symbol chain past 753 columns. The table's next 7-symbol
   entry is CA(155;2,800,7), so the target is 155 for every column up to 800:
   `chain.sh crates/covarr/catalog/records/CA_154_2_753_7.ca /tmp/out/v7 7 $(yes 155 | head -47)`.
2. The starts not yet run, above.
3. `chain.sh` from the other records that are 2 or more rows under the table
   at their last column (CA(133;2,518,7), CA(145;2,667,7), CA(249;2,1323,9)).

What gave nothing, so is not worth repeating: one column on the table's
arrays with large jumps at 10, 16, 22 and 24 symbols (the new column leaves
hundreds of pairs uncovered), the reducer alone on 8-symbol results and on
the table's own arrays, and strength 3 and 4 extensions (section 3 of
`../README.md`).
