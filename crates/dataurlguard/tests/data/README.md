# Test data

| file | what | source |
|---|---|---|
| `data-urls.json` | WPT data: URL processor cases | web-platform-tests `fetch/data-urls/resources/data-urls.json` |
| `base64.json` | WPT forgiving-base64 cases | `fetch/data-urls/resources/base64.json` |
| `mime-types.json`, `generated-mime-types.json` | WPT MIME type parser cases | `mimesniff/mime-types/resources/` |
| `urltestdata.json` | WPT URL parser cases | `url/resources/urltestdata.json` |
| `corpus.json` | 2,687 differential inputs | `research/dataurlguard/gen_corpus.py` |
| `oracle-record.json` | 9 implementations on `corpus.json` | `research/dataurlguard/oracles.py` |
| `canon-corpus.json` | canonical forms of the loadable corpus inputs | `examples/dump.rs canon` |
| `canon-record.json` | 9 implementations on `canon-corpus.json` | `research/dataurlguard/oracles.py` |

WPT files: web-platform-tests master at commit
9886f6a3665754fc3e0f24e449e1915e1b487b6a (fetched 2026-12-09), SHA-256:

```
b3be3d6e1d0eb7f1b5b20d7410d30cb76216d41c9fe3d8364446abecff88bba5  data-urls.json
0cdb75b4fcc46e4a6caa0e3b0005157a0d0be03e00bcf7b7054a045b1267568d  base64.json
ad9f94d2b86d45a5156daab864b1c047df9105d09eab1fd2310a70b27f76b34a  mime-types.json
20924495060ac9633f10d57a326b95a5987863f27c5d4765b13b744304b33fed  generated-mime-types.json
b0e70aba2841c8c173381b0c5298a2905188742782d2373ef7254b7f5253f13f  urltestdata.json
```

WPT is released under the 3-Clause BSD License.

Regenerate corpora and records with `make -C crates/dataurlguard record`
(network once for `research/dataurlguard/setup.sh`).
