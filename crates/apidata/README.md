# apidata

Public data API answers (JSON, XML) to one Excel table. A student, researcher or civil servant
calls an OpenAPI on data.go.kr (or Seoul's open data plaza, or odcloud) and gets a JSON or XML
answer, often in several pages, sometimes an error instead of data, sometimes in EUC-KR.
apidata finds the records in each answer, flattens nested values into columns, joins the pages
into one table, keeps codes and leading zeros as text and amounts as numbers, explains an API
error in plain Korean, and writes an `.xlsx` (or a CSV Excel opens without broken Korean).

## 쓰는 법 (개발자가 아니어도)

1. [apidata.html](https://github.com/Perdume/proofworks/raw/main/apps/apidata/dist/apidata.html)을 받아요
   (링크를 열고 Ctrl+S, 또는 마우스 오른쪽 단추 → "다른 이름으로 링크 저장").
2. 받은 파일을 더블클릭하면 브라우저에서 열려요. 인터넷이 없어도 되고, 파일은 이 컴퓨터 밖으로 나가지 않아요.
3. API에서 받은 응답 파일을 끌어다 놓거나(쪽별로 받은 여러 파일도 한 번에), 브라우저에 뜬 응답을 Ctrl+U(소스 보기)로
   열어 복사해 붙여넣어요.
   파일마다 결과 코드, 건수, 쪽 정보가 보이고, 오류 응답이면 무엇을 하면 되는지 알려 줘요. **엑셀로 받기**를 누르면
   표가 엑셀 파일로 저장되고, 둘째 시트(정보)에 읽은 파일, 열, 알림이 남아요.

## What it does

| step | how |
|---|---|
| read | JSON or XML ([`treeflat`](../treeflat)) in UTF-8 (with or without BOM) or UTF-16 with a BOM; EUC-KR/CP949 answers ([`hanenc`](../hanenc)) are decoded when the bytes are not UTF-8 and either declare a Korean legacy encoding or read as CP949 with medium confidence (`decoded-cp949`). An HTML page, an empty file or something that is neither JSON nor XML is reported. |
| records | the record list is found (`response.body.items.item`, `data`, `row`, …) or given (`--path`, `$` for the whole document); other lists of records are offered as candidates, and values outside the records are named (`outside-list`), except counts, page numbers and result codes. A single record given as an object instead of a one-element list still makes one row. |
| columns | nested objects become dotted names (`place.addr.road`); an array inside a record becomes a column per element (`tags[0]`, `tags[1]`), one cell with a separator (`--join`), or a row per element (`--explode`). Pages are joined by column name, in file order. |
| kinds | a column is a number when every value is a plain decimal; otherwise text, and a column of numbers stays text when a value has a leading zero, more than 15 digits, or is text written as no quantity is (`2024.10` for October, `+82`, the list `140,144,145` beside `9401`), or when the column names a code, number, date or version (`sggCd`, `사업자등록번호`, `baseDate`); the reason is reported. Commas read as thousands separators are named (`thousands-separators`: `82,500` → 82500). Any column can be kept as text on request (`--text`). |
| header | `resultCode`, `resultMsg`, `totalCount`, `pageNo`, `numOfRows` of each answer, also under the other names services give them (`total_count`, `totalCnt`, `currentPage`, …); fewer records than `totalCount` across the pages of a request is reported (`partial-page`), and so is a page given twice (`repeated-page`). |
| errors | a gateway error (`OpenAPI_ServiceResponse`) or a result code other than success or no data, under any of the names these services use (`resultCode`, `headerCd`, `RESULT.CODE`, or `code`/`status` with a message in an answer without data), is explained in plain Korean with data.go.kr's table (1–5, 10–12, 20–23, 29–33, 99: server errors, bad or missing request values, no such service, missing key, daily or per-second quota exceeded, blocked IP, key not registered, key expired, unregistered IP, …) and Seoul's and NEIS's (`INFO-100`, `INFO-300`, `ERROR-…`); the service's own message stands beside it. The other pages still convert; the run exits 1. |
| write | **xlsx** (recommended, [`ooxml`](../ooxml), [`zipkit`](../zipkit)): sheet `데이터` with the header bold, frozen, with filter buttons, text columns formatted as text; numbers written as numbers when Excel holds them exactly (at most 15 significant digits after the exponent is applied: `1.50` → 1.5, `1e3` → 1000), else as their own text (`numbers-as-text`); sheet `정보` lists each file (format, encoding, result code, records), each column (kind and why) and every finding, also what Excel has no room for (`excel-limit`: past 16,384 columns or 32,767 characters in a cell values are lost, past 1,048,576 rows the table goes on in another sheet), which is told before saving too. **csv**: UTF-8 with BOM, CRLF, RFC 4180 quoting, the same cells, but for a `'` in front of text Excel would run as a formula (`=1+1`, `@SUM(1,1)`, `+82-10-…`; not `-3`), which is told with the columns it is in (`csv-formula`); a note when Excel would change codes, long numbers or months on opening it (`csv-zeros`). |

## Command line

```
apidata check [--path P] [--explode | --join SEP] [--json] [FILE...]
apidata convert [--path P] [--explode | --join SEP] [--drop NAME] [--text NAME]
                [--to xlsx|csv] [--json] [-o OUT] [FILE...]
apidata convert --opts JSON [--json] [-o OUT] FILE...     # the options the web page sends
```

```
$ apidata check 버스도착_1.xml 버스도착_2.xml
버스도착_1.xml:
  형식: XML UTF-8
  목록: response.body.items.item (3건, 3행)
  머리 정보: totalCount 6 · pageNo 1 · numOfRows 3
  열 5개:
    stationId	글자 (코드·번호·날짜 열이라 글자로 둠)
    stationName	글자
    routeId	글자 (코드·번호·날짜 열이라 글자로 둠)
    predictTime1	숫자
    remainSeatCnt1	숫자
  주의: 전체 6건 중 3건만 들어 있어요(pageNo 1, numOfRows 3). 나머지 페이지도 받아 함께 넣으면 모두 모여요 [apidata/partial-page]
버스도착_2.xml:
  형식: XML UTF-8
  문제: API 오류 23: 1초에 보낼 수 있는 요청 수를 넘었어요. 잠시 뒤 요청 사이에 간격을 두고 다시 받아 주세요 [LIMITED_NUMBER_OF_SERVICE_REQUESTS_PER_SECOND_EXCEEDS_ERROR (SERVICE ERROR)] [apidata/api-error]
$ apidata convert 아파트매매_p1.xml 아파트매매_p2.xml 아파트매매_p3.xml
참고: 쉼표를 천 단위 구분으로 읽고 숫자로 바꾼 열이에요: dealAmount(82,500 → 82500). 여러 값을 쉼표로 이은 열이면 '글자로 두기'를 골라 주세요 [apidata/thousands-separators]
apidata: 아파트매매_p1 외 2개.xlsx 씀: 8행 × 16열 (파일 3개, 숫자 칸 56개, 글자로 둔 열 9개)
```

`--json` prints JSON Lines (CLI.md): `check` one line per file (`input`, `ok`, `findings`, then the
format, encoding, record path, counts, header, API error, candidates and columns); `convert` one
line for the run, the summary the web page gets. Rules are named `apidata/<id>`.

Exit status: 0 every file was read and the table written; 1 a file could not be read as an
answer (broken, empty, an HTML page, an API error instead of data) or there is no table to
write; 2 usage or I/O error.

## WebAssembly

`src/wasm.rs` exports `mem_alloc`, `mem_free`, `op_load` (keep the packed files; the summary of
a dry conversion) and `op_convert` (the summary and preview, then the file; `dry` for the
summary only; the files of the last `op_load` when none are sent), with the workspace
convention `op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` and results
`[u32 LE JSON length][JSON][binary]`. The page is [`apps/apidata`](../../apps/apidata).

## Engines

`treeflat` (R4-10) reads the answers, finds the records, flattens them and explains the error
codes; `hanenc` decodes EUC-KR answers; `ooxml` and `zipkit` write the `.xlsx`. All from this
workspace, nothing from outside (`make hygiene.apidata`). `jsonguard` is a test-only
dependency: it reads every JSON number of the tests independently.

## Gates

`make verify.apidata` (no network) and `make verify-full.apidata` (openpyxl, LibreOffice,
Playwright): see the comment at the top of the [Makefile](Makefile). The fixture bundle
(`tests/data`, written by [`research/apidata/make_fixtures.py`](../../research/apidata/make_fixtures.py))
carries its expected tables: the generator derives them from the records it writes, with its
own flattening, not by running apidata.
