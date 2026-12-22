# mailmerge

Make one text message or e-mail per person from a list, with each person's name, amount or
date filled in, the particle after each name chosen for that name (`민수가`, `민준이`,
`한별로`, `김민수(3반)가`, `KT로`), and every message checked before it is sent: its EUC-KR
byte count (SMS 90, LMS 2,000, LMS subject 40), emoji and characters a phone network cannot
carry, syllables some phones show as `?`, empty cells, numbers that are not mobile phones or
lost their leading zero in Excel, mistyped e-mail domains, people who would get it twice.

## 쓰는 법 (개발자가 아니어도)

1. [mailmerge.html](https://github.com/Perdume/proofworks/raw/main/apps/mailmerge/dist/mailmerge.html)을 받아요
   (링크를 열고 Ctrl+S, 또는 마우스 오른쪽 단추 → "다른 이름으로 링크 저장").
2. 받은 파일을 더블클릭하면 브라우저에서 열려요. 인터넷이 없어도 되고, 명단은 이 컴퓨터 밖으로 나가지 않아요.
3. 엑셀·CSV 명단을 끌어다 놓거나 엑셀에서 표를 복사해 붙여 넣고, `{이름}님, {금액}원이 들어왔어요`처럼 문구를 써요.
   열 이름 단추를 누르면 `{열}`이 들어가요. 사람마다 만든 문구와 확인할 점이 바로 보이고, **엑셀로 받기**를 누르면
   받는 사람·문구·바이트·확인할 점이 한 줄씩 든 파일이 저장돼요. 문자 서비스의 대량 발송에 그대로 올릴 수 있어요.

## What it does

| step | how |
|---|---|
| read | `.xlsx`/`.xlsm` ([`xlsxread`](../xlsxread); values as Excel shows them, so `50,000` and `2026-03-05` stay as written), `.xls` ([`xlslegacy`](../xlslegacy): BIFF, Excel 2003 XML, and the HTML tables Korean web services save as `.xls`), CSV/TSV/TXT in UTF-8 (with or without BOM), CP949 or UTF-16 ([`hanenc`](../hanenc)), or a table pasted from Excel. The first visible sheet; the header row is, of the top 30 rows that fill six in ten of the usual width, the one with the most everyday column names (이름, 휴대폰, 번호, …), never one below people; without such names it is the first of them, for certain only when it holds no values (title rows above it are passed over). Both can be set. Rows Excel does not show (left out by a filter, or hidden) are read like any other, so they are a high finding. |
| fields | `{열 이름}` takes the cell of that column (spacing and case need not match); `{직함|고객}` writes `고객` when the cell is empty; `{{` and `}}` are literal braces. A field the list lacks is reported with the closest column name and left in the text. |
| particles | written right after a field in either notation: `이/가`, `을/를`, `은/는`, `과/와`, `(으)로`, `(이)나`, `아/야`, `이에요/예요` and the other pairs of [`hangulkit::Josa`](../hangulkit) (`c/v`, `v/c`, `c(v)`, `v(c)`, `(c)v`, `(v)c`, `(이)v`, `(으)v`). The choice follows the last sound of what was filled in: a Hangul syllable's final consonant (ㄹ takes `로`); a number read in Sino-Korean (`3`→삼, `10`→십, `50,000`→오만, `10^12`→조, decimals and `010-...` digit by digit), the same reading as `hangulkit::number_to_hangul`; a date by 일 (`2026-03-05`, `2026. 3. 5.`, `3/5`) and a time by 시, 분 or 초 (`14:00`, `14:05`); upper-case Latin letters by the last one's name (`KT`→티, `URL`→엘); quotes skipped, and so is a remark in brackets (`김민수(3반)`→수), while `신청하신 [요가]` goes by the word inside. Where the reading is unknown (`Smith`, `iPhone`, `金`; capitals that can be spoken, `NAVER`; a unit, `10KG`; a month or a number, `2026-12`) both forms are written, `Smith이(가)`, and reported. A particle written in one form only (`{이름}은`) is reported and fixed on request (`--fix-josa`). |
| bytes | counted as the Korean SMS services count (EUC-KR/CP949): ASCII 1, everything else 2. 90 bytes or fewer is an SMS, up to 2,000 an LMS (subject up to 40), more cannot be sent in one message. Emoji (joined sequences and flags counted once) and characters CP949 lacks (no-break space, en dash, zero-width space) make the send fail and are high findings, with a look-alike when one exists (`❤️`→`♥`); syllables CP949 holds outside KS X 1001 (`똠`) are medium (some phones show `?`). |
| recipients | the column by its header (휴대폰, 연락처, 이메일, …) and its values (a 집전화 column of landlines is passed over for one with mobile numbers), else the column whose values mostly read as phone numbers (or addresses). When another column would reach other people (학생 휴대폰, 보호자 휴대폰), a high finding names the column used and the ones not used, until one is chosen. Mobile numbers 010 (11 digits) and 011/016–019 are written `010-1234-5678`; `+82 10-...` is rewritten; ten digits starting `10` lost their 0 in Excel (medium, fixed); 02, 031–064, 070, 050x, 15xx/16xx/18xx are not mobile (medium); anything else is not a number (high). Addresses follow the HTML `valid e-mail address` rule ([`emailguard`](../emailguard)) with a dot in the domain; common domain slips (`gmail.con`, `naver.co`, `hanmail.ne`, …) are medium with the likely address. Repeats (same digits, same address in any case) are medium. |
| fix | the report offers the template with emoji replaced or removed and one-form particles given both forms; the page applies it with one button. |
| write | **xlsx** ([`ooxml`](../ooxml), sheet `문구`): 받는 사람, 제목 (if any), 문구, 바이트 and 종류 (texts), 확인할 점, then every column of the list; all text cells except the byte count, header frozen with filter buttons. **csv**: the same columns, UTF-8 with BOM, CRLF; a cell a spreadsheet would run (`=1+1`, `@SUM(…)`, `+82 10-…`, not `-5`) gets a `'` in front as in [`csvfix`](../csvfix), and the report says how many, since a text service would send the mark along. Named `<list name> 문구.xlsx`. |

## Command line

```
mailmerge check [options] [--json] [--fail-on low|medium|high|never] LIST...
mailmerge make [options] [-o OUT] LIST          # -o - writes CSV to standard output
mailmerge count [--json] [TEXT...]              # one message from standard input if none
mailmerge columns [--json] LIST...
options: -t TEMPLATE | -T FILE, -s SUBJECT, --email, --to COLUMN, --fix-josa,
         --sheet N|NAME, --header-row N, --format xlsx|csv, --opts JSON (what the page sends)
```

```
$ mailmerge check -t '{보호자}님, {학생}이/가 3월 현장학습에 가요.' '3반 명단.xlsx'
명단: 3반 명단.xlsx (시트 '3반', 열 이름 3행, 9명)
받는 사람: '휴대폰' 열 (문자)
문구: 단문(SMS) 9명 · 장문(LMS) 0명 · 너무 긺 0명 (가장 긴 문구 44바이트)
확인할 점:
  [높음] 1명: 칸이 비어 있어 문구에 빈자리가 생겨요 (11행)
      11행: ‘보호자’ 칸이 비어 있어요
  [높음] 1명: 받는 사람 칸이 비어 있어요 (9행)
      9행: 받는 사람 번호가 비어 있어요
  [높음] 1명: 휴대폰 번호로 읽을 수 없어요 (10행)
      10행: 휴대폰 번호로 읽을 수 없어요: 010-9876-543
  ...
  [보통] 1명: 엑셀이 번호 앞의 0을 지운 것 같아요 (6행)
      6행: 1034567890 → 010-3456-7890
  [낮음] 1명: 조사를 정하지 못해 두 가지를 함께 썼어요 (8행)
      8행: ‘Smith’ 뒤 조사를 정하지 못해 두 가지를 함께 썼어요: 이(가)
$ mailmerge count '김민수님, 3월 수업료 50,000원이 입금되었어요.'
45바이트 · 단문(SMS) · 29자
```

Exit status: 0 nothing at the `--fail-on` level (default high) / written / sendable; 1 such a
finding, an unreadable list, or (count) a message that cannot be sent; 2 usage or I/O error.
`check --json` writes one JSON line per list, the report the page shows, with `input` first.

## WebAssembly

`src/wasm.rs` exports `mem_alloc`, `mem_free`, `op_load` (read a file or pasted text and keep
it; JSON list description, first rows, guessed phone and e-mail columns; with no input,
describe the kept list again for another sheet or header row) and `op_merge` (JSON report;
with a `target`, then the output file), with the workspace convention
`op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` and results `[u32 LE JSON length][JSON][binary]`.
The page is [`apps/mailmerge`](../../apps/mailmerge).

## Engines

`hangulkit` (particle pairs and their forms, the number reading the tests compare with),
`hanenc` (encoding detection and decoding, CP949 and KS X 1001 membership, look-alikes),
`xlsxread`, `xlslegacy` and `zipkit` (workbooks), `ooxml` (the `.xlsx` written),
`emailguard` (the address rule). All from this workspace, nothing from outside
(`make hygiene.mailmerge`).

## Gates

`make verify.mailmerge` (no network, ~60 s cold on 4 vCPU) and `make verify-full.mailmerge`
(openpyxl, LibreOffice, Playwright): see the comment at the top of the [Makefile](Makefile).
The fixture bundle (`tests/data`, written by [`research/mailmerge/make_fixtures.py`](../../research/mailmerge/make_fixtures.py))
carries its expected messages: the generator computes them with its own implementation of the
rules (Korean number reading, Python's cp949 and euc_kr codecs, the WHATWG address pattern), not
by running mailmerge. Sources for the byte limits: [`research/mailmerge/README.md`](../../research/mailmerge/README.md).
