# kanon research: generator, oracle, region table

Scripts behind [crates/kanon](../../crates/kanon)'s gate. They use only what this environment already
has (Python 3.13 + numpy, Node 22) and the 11th-round probe
[`../nondev/probes11/p34_kanon.py`](../nondev/probes11/), whose shape the generator follows. Run them
with `python3 -I`, writing into a separate folder.

```sh
python3 -I research/kanon/gen.py OUT [N] [--extra] [--seed S]     # P34-shaped people: OUT/records.csv, truth.json
python3 -I research/kanon/oracle.py target/release/kanon GATE [quick|full]
python3 -I research/kanon/fetch_bjd.py /tmp/bjd/bjd.csv            # the official 법정동코드 list (data.go.kr)
python3 -I research/kanon/mk_regions.py /tmp/bjd/bjd.csv [crates/kanon/src/region_table.rs | --check RS]
python3 -I research/kanon/mk_spellings.py /tmp/bjd/bjd.csv [crates/kanon/tests/data/regions.tsv | --check TSV]
node research/kanon/wasmbench/bench.mjs kanon_wasmbench.wasm records.csv [k] [l] [budget]
```

- `gen.py`: ages ~ N(45, 20) clipped to 0..99, sex, a 시군구 drawn by population (17 old 시도
  weights, Zipf inside each), a day of 2025, a diagnosis out of 30 (Zipf); `--extra` adds 직업 code,
  학력 (with `edu_map.csv` for `--map`), 혼인 and 우편번호 for the 8-column lattice. Values are spelled
  the many ways real files spell them (`만 34세`, `2025.3.5`, Excel serials, `종로구(서울)`, codes, old
  시도 names, road addresses) and 0.4 % of regions are unreadable at the 시군구 level. `truth.json`
  holds what each person really is. `crates/kanon/tests/data/people300.csv` is `gen.py OUT 300`.
- `oracle.py`: for every setting (k, l, suppression share, column limits), groups the truth with numpy
  at every node of the lattice (one `np.unique` per node, as P34 does) and compares the minimal passing
  nodes, their suppressed rows and classes, and the risk at the bottom node with `kanon --json`. The
  CSV's spellings are never parsed here, so a match also says kanon read every spelling as the person
  really is.
- `fetch_bjd.py`: the three requests data.go.kr's page makes to hand out dataset 15123287 (the file
  of version 2026-09-29 by default), and the SHA-256 to compare with SPEC.md. The file is data and is
  not committed.
- `mk_regions.py`: the 시도, 시군구 units (일반구 folded into their 시), 일반구, abolished units and
  the 동 of the 2026 인천 split, as `crates/kanon/src/region_table.rs`. Each hand-listed rename is
  checked against the 동 names the old and the new unit share.
- `mk_spellings.py`: 489 ways to write a place, with the answer taken from the official list, not from
  kanon's table (crates/kanon/tests/regions.rs).
- `wasmbench/`: kanon built for `wasm32-unknown-unknown` behind four exports (not a workspace member);
  `bench.mjs` times CSV text → columns → search in node, as a page would run it.
