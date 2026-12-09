# Findings

What the oracle runs for hanenc found. Machine: Node 22.23.5 (ICU 78.3, Unicode 17.0),
Chromium 158.0.8127.88 (Playwright), Python 3.13 `cp949` codec, WHATWG `index-euc-kr.txt`
(identifier 1d97134c…, 2024-09-18) and Microsoft `CP949.TXT` pinned in
`research/hanenc/SOURCES.sha256`.

| # | Finding | Where | Kind | Inputs affected |
|---|---|---|---|---|
| 1 | Node's `TextDecoder('euc-kr')` decodes classic EUC-KR (KS X 1001) only, not the Encoding Standard's `euc-kr` (= CP949) | Node 22.23.5 | spec deviation | 8,824 of 17,048 two-byte codes, incl. all 8,822 CP949-only Hangul syllables |
| 2 | The WHATWG index, Microsoft CP949.TXT and Python `cp949` are the same table | — | agreement | 17,048 of 17,048 codes |

## 1. Node's `TextDecoder('euc-kr')` is not the Encoding Standard decoder

The Encoding Standard's `euc-kr` is Microsoft's CP949 (Unified Hangul Code): all 11,172
Hangul syllables, 8,822 of them outside KS X 1001 at lead bytes 0x81..=0xC6. Chromium
implements exactly that. Node 22.23.5 accepts the label but decodes KS X 1001 only:

```console
$ python3 -c "print('똠햏뷁'.encode('cp949').hex())"
8c63c16494ee
$ node -e "console.log(new TextDecoder('euc-kr').decode(Buffer.from('8c63c16494ee','hex')))"
c�N쪄          # Node: U+008C 'c', then garbage
                 # Chromium and the Encoding Standard: 똠햏뷁
```

Over all 32,256 two-byte sequences Node differs from the standard (and from Chromium) on
13,171; 8,824 of them are valid CP949 codes, including every one of the 8,822 Hangul
syllables that only CP949 has, so a Node server reading a CP949 CSV with `TextDecoder`
silently corrupts names like `똠`, `햏`, `뷁`, `쀍`, `똘`. It also returns single bytes
0x80..=0xFF as U+0080..=U+00FF instead of U+FFFD. Reproduce with
`node research/hanenc/oracle_node.mjs` (the `cp949-decode-*` digests differ from
`tests/data/digests.tsv`) against `node research/hanenc/oracle_browser.cjs`.

This is why the hanenc gate uses Chromium, not Node, as the browser oracle for CP949, and
Node only for normalization. A related Node `TextDecoder` deviation for `windows-1252` is
reported upstream as [nodejs/node#60888](https://github.com/nodejs/node/issues/60888); we
found no report for `euc-kr`.

## 2. The three CP949 tables agree

`research/hanenc/oracle.py` compares the WHATWG index, Microsoft's CP949.TXT and Python's
`cp949` codec on every two-byte code (17,048 in each, identical) and Python's encoder on
every scalar value (identical to the WHATWG encoder where WHATWG encodes, and it encodes
nothing more). So "browser CP949", "Windows CP949" and "Python CP949" are one table, and
hanenc's output is readable by all three.
