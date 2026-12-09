# research/kakaolog

* `oracle.py` — an independent reader of KakaoTalk exports in Python (`re` +
  `csv`), written from `crates/kakaolog/SPEC.md`. It prints the same table as
  `kakaolog --tsv` without the doubt column.
* `compare.sh BINARY [SEEDS]` — runs the Rust reader and the oracle on the
  committed fixtures and on synthetic exports with pasted chats in every
  format (`kakaolog synth`), and fails on any difference. Part of
  `make verify-full` in `crates/kakaolog`.

The round-5 probe that measured the ambiguity of the format is
`research/nondev/probes5/p15_kakao.py`. No real conversation is used here.
