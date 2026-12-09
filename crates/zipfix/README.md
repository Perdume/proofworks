# zipfix

Fix Korean file names in ZIP archives that travel between macOS and Windows, without touching
the data. A CLI and an offline single-file web app (안올림 · 압축파일 이름 고치기) built from the
same Rust code. Depends only on two workspace crates: [`zipkit`](../zipkit) (ZIP reading,
name-only rewriting, writing) and [`hanenc`](../hanenc) (CP949, Unicode NFC, Windows names).

## 사용법

**맥에서 보낼 때.** 맥 Finder의 "압축하기"는 이름을 자소가 분리된 UTF-8(NFD)로, 그것도 UTF-8 표시
없이 저장하고 `__MACOSX`·`.DS_Store`를 같이 넣습니다. 그래서 윈도우에서 풀면 `보고서`가
`�뉌뀳���⒰꼮��`나 `ㅂㅗㄱㅗㅅㅓ`로 보이고 쓸데없는 폴더가 딸려 옵니다. 보내기 전에 압축파일을
zipfix 화면의 "받은 압축 고치기"에 놓고 "고친 압축 받기"를 누르세요(명령줄은 `zipfix fix 보고서.zip`). 이름은 합쳐진
한글(NFC)에 UTF-8 표시를 붙여 다시 쓰고, 맥 찌꺼기는 빼고, 윈도우가 거부하는 글자(`: * ? " < > |`,
`CON` 같은 예약 이름, 끝 마침표·공백)는 비슷한 전각 글자로 바꿉니다. 처음부터 새로 만들려면 "보낼
압축 만들기"에 폴더를 놓으면 됩니다(`zipfix make 보고서.zip 보고서/`).

**윈도우에서 받을 때.** 윈도우 탐색기·옛 알집이 만든 압축은 이름이 CP949라 맥·리눅스·파이썬에서
`░Φ╛α╝¡`처럼 깨지고, 맥에서 온 압축은 윈도우에서 깨집니다. 받은 압축파일을 그대로 놓으면 항목마다
어떤 방식으로 저장됐는지 판별해 "지금 보이는 이름"과 "고친 이름"을 나란히 보여 주고, 내려받은
파일은 어느 운영체제에서 풀어도 같은 이름으로 나옵니다. 아주 옛 프로그램(윈도우 7 이전 탐색기,
알집 구버전)으로 풀어야 하면 "옛 윈도우·알집용"을 고르세요(`--cp949`). 파일 내용은 한 바이트도
바뀌지 않고, 압축을 풀거나 다시 압축하지 않으며, 암호가 걸린 압축도 이름만 고칩니다. 화면은 인터넷
연결 없이 이 컴퓨터 안에서만 동작합니다.

## What it does

For each entry, the name's encoding is read in this order: the UTF-8 flag (bit 11), a valid
Info-ZIP Unicode Path extra (0x7075, only when its CRC matches the header name), plain ASCII,
then UTF-8 against CP949 by strict decoding and a plausibility score (Hangul syllables, Latin,
digits, punctuation against rare Hanja, private use and control characters). When both
readings are valid, the archive's other names decide. The report also says what the name
looks like in the other world: what Windows shows for an unflagged UTF-8 name, what
macOS / Python / unzip show for a CP949 name, the separated jamo for a decomposed one.

Then:

- names are composed to NFC (macOS writes `ᄇ ᅩ ᄀ ᅩ ᄉ ᅥ`), with every directory level;
- `__MACOSX/`, `._*`, `.DS_Store`, `.Spotlight-V100`, `.Trashes`, `.fseventsd`, `Thumbs.db`,
  `ehthumbs.db`, `desktop.ini` are dropped (optional);
- `\` becomes `/`, drive letters and leading `/` are removed, `.` and `..` segments are removed
  (no extraction outside the target folder);
- characters and names Windows refuses are replaced with full-width look-alikes, trailing
  dots and spaces are dropped, segments over 255 UTF-16 units are shortened;
- names that now collide (after NFC, or case-insensitively on Windows) get ` (2)`, ` (3)`;
  a duplicate directory entry is dropped;
- the archive is written back with only the local headers and the central directory
  rewritten. Data is copied byte for byte, so CRCs and encryption stay valid. The SFX prefix and
  trailing garbage go, ZIP64 is added when the new offsets need it.

Targets:

| Target | Names | Flag | Host byte |
|---|---|---|---|
| UTF-8 (default) | NFC UTF-8 | bit 11 set | Unix, with modes from the original attributes |
| CP949 (`--cp949`) | CP949; characters CP949 lacks become a look-alike (`—`→`-`, `✔`→`√`) or `_`, never `?`, and are listed | clear | MS-DOS |

The host byte matters: Debian/Ubuntu's Info-ZIP UnZip 6.0 translates names of FAT-host entries
through the OEM code page even when the UTF-8 flag is set, which garbles them. Marking UTF-8
archives as Unix and CP949 archives as MS-DOS makes `unzip` (and `unzip -O cp949`) list them
correctly. See zipkit's README for the details.

## CLI

```
zipfix check <zip> [options]             what each name looks like elsewhere and what it becomes
zipfix fix <zip> [-o <out.zip>] [options] rewrite the names; data bytes are copied untouched
zipfix make <out.zip> <file or folder>... new archive with composed, Windows-safe names

  --cp949        write CP949 names (old Windows tools, ALZip) instead of UTF-8 with the flag
  --keep-junk    keep __MACOSX, ._*, .DS_Store, Thumbs.db, desktop.ini
  --no-windows   do not change characters and names Windows refuses
  --json         one JSON line: input, ok, findings (names that change or are left
                 out) and the report; a rejected archive is {"input","ok":false,"error"}

exit status: 0 ok (check: nothing to fix), 1 check found names to fix or the archive was
rejected, 2 usage or I/O error
```

```
$ zipfix check windows-explorer.zip
rename cp949        계약서/  [elsewhere: ░Φ╛α╝¡/]
rename cp949        계약서/2026 용역 계약서.hwp  [elsewhere: ░Φ╛α╝¡/2026 ┐δ┐¬ ░Φ╛α╝¡.hwp]
rename cp949        계약서/견적서_v2.xlsx  [elsewhere: ░Φ╛α╝¡/░▀└√╝¡_v2.xlsx]
drop   cp949        계약서/Thumbs.db  [elsewhere: ░Φ╛α╝¡/Thumbs.db]  junk:thumbs-db
drop   cp949        계약서/desktop.ini  [elsewhere: ░Φ╛α╝¡/desktop.ini]  junk:desktop-ini
rename cp949        똠방각하.txt  [elsewhere: îc╣µ░ó╟╧.txt]
# 6 entries, origin windows, 4 renamed, 2 dropped, 4 garbled elsewhere, 0 decomposed (macOS), 0 encrypted
```

## Library and WASM

```rust
let zip = std::fs::read("보고서.zip")?;
let (report, fixed) = zipfix::fix(&zip, &zipfix::Options::default())?;
// report.items: index, raw bytes, source (utf8-flag, unicode-path, ascii, utf8, cp949, cp437),
// the name as read, as seen elsewhere, the new name, action (keep, rename, drop) and notes
std::fs::write("보고서 (이름 고침).zip", fixed)?;
```

`zipfix::analyze` gives the report without writing, `zipfix::make` builds a new archive from
`InFile { path, data, mtime }`. The `wasm32` build exports `mem_alloc`, `mem_free`,
`op_analyze`, `op_fix` and `op_make` with the workspace convention (`[u32 LE JSON length][JSON][bytes]`);
only `src/wasm.rs` has `unsafe`.

## The app

`apps/zipfix/` holds the page source, `build.py` and the two built pages:

- `dist/zipfix.html`: a single offline file with a strict CSP (`default-src 'none'`), no
  network access, to save and open from disk;
- `dist/zipfix.artifact.html`: the same page without the CSP meta, for hosting.

The WASM (363 KB) runs in a Web Worker. Two tabs: 받은 압축 고치기 (drop an archive, see each name
before and after, download) and 보낼 압축 만들기 (drop files or a folder). Developer details stay inside
"자세히".

## How it is checked

`make verify.zipfix` (no network, about 20 s warm, 40 s cold on 4 vCPU):

```
fixtures: 10 archives, 45 entries, every kept name as intended, only housekeeping dropped, data bytes identical, second pass clean
zipfix robustness: 100000 mutated archives x 2 option sets through fix, no panic (68328 still fixed)
detection: 300000 single-name archives (100,000 random Korean names x CP949 / NFC UTF-8 / NFD UTF-8, no flag): 0 wrong, 4583 valid both ways
zipfix readers (python-zipfile, unzip): 20 fixed archives, 76 names exactly as intended, CRC and passwords ok
before fixing, the same fixtures: python-zipfile shows 13/38 intended names, unzip 17/38; python-zipfile cannot open flag-lies.zip (UnicodeDecodeError)
zipfix app: dist is fresh: zipfix.html 516,713 B, zipfix.artifact.html 516,527 B (WASM 363,098 B, budget 1,500,000 B)
app engine (dist/zipfix.html WASM + glue in Node): 20 fixes byte-identical to the CLI, reports identical, make identical, garbage refused
```

The fixtures (`research/zipfix/make_fixtures.py`, expected names in `tests/data/expected.tsv`)
reproduce what Korean users receive: macOS Finder (NFD, no flag, `__MACOSX`), Windows Explorer
(CP949, `Thumbs.db`, `똠` outside KS X 1001), ALZip with a Unicode Path extra, 7-Zip (flagged
UTF-8), a flag set over CP949 bytes, Linux Info-ZIP, a traditionally encrypted archive
(password checked after the fix), hostile paths (`../`, `C:\`, `CON.txt`, `a:b`), a mixed archive
and emoji. zipkit's 12 fixtures from real writers (Info-ZIP, Python, Java with UTF-8 and MS949, Go, macOS, Windows,
an SFX prefix, descriptors without a signature, ZIP64) run
through both targets too. Every fixed archive is listed by Python `zipfile` and Info-ZIP `unzip`
(CP949 target through `metadata_encoding='cp949'` and `unzip -O cp949`), plus bsdtar and 7z when
installed.

`make verify-full.zipfix` rebuilds the WASM and both pages and runs `apps/zipfix/tests/e2e.mjs`
in Chromium (Playwright) from `file://`: drop a macOS archive, the download equals the CLI's
bytes, the CP949 option, the folder tab; 0 network requests, 0 console errors.

## License

MIT OR Apache-2.0.
