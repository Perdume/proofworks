# research/pwko

Where pwko's data comes from and what it is checked against
([crates/pwko](../../crates/pwko)).

| File | What it does |
|---|---|
| `requirements.txt` | the pinned oracle: `zxcvbn==4.5.0` (Python port of Dropbox's zxcvbn, MIT) |
| `extract_lists.py` | rebuilds `crates/pwko/data/{english_wikipedia,female_names,male_names,surnames}.txt` from zxcvbn's raw counts (dropbox/zxcvbn `data/*.txt` at commit `67c4ece9`, each file pinned by SHA-256, downloaded once into `target/pwko-zxcvbn-data`) with zxcvbn's own `build_frequency_lists.py` rules, leaving out its `passwords` and `us_tv_and_film` lists; writes `crates/pwko/src/graphs.rs` from the installed zxcvbn's keyboard graphs. `--check` proves the committed files are what this gives |
| `oracle.py` | zxcvbn with exactly the four lists of pwko's zxcvbn profile: `corpus` (zxcvbn's demo examples, then 2,000 generated passwords, seed 20261211), `gen N SEED`, `score FILE` (score, guesses, cheapest sequence per password) |
| `beolsik.py` | an independent 2-beolsik decoder (Unicode NFD/NFC and jamo names, a look-ahead parse): `syllables` (keys of 가..힣), `random N SEED`, `decode FILE` |
| `compare.sh` | `make verify-full` in crates/pwko: the data check, the committed corpus re-scored byte for byte, 20,000 fresh passwords and 20,000 fresh key strings compared with pwko |

The recordings the quick gate reads are in `crates/pwko/tests/data/oracle/`:
`zxcvbn.tsv` (`oracle.py corpus | oracle.py score`), `beolsik-syllables.tsv`
(`beolsik.py syllables`) and `beolsik-random.tsv` (`beolsik.py random 3000
20261211`).

```sh
python3 -m venv target/pwko-venv && target/pwko-venv/bin/pip install -r research/pwko/requirements.txt
target/pwko-venv/bin/python -I research/pwko/extract_lists.py --check
bash research/pwko/compare.sh 20000            # N fresh passwords, random seed
```

No leaked-password list is downloaded or read by any of these scripts.
