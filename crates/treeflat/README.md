# treeflat

JSON and XML API answers to one table (JSON·XML을 표로 펼치기). Reads the
answers public data APIs send (공공데이터포털 data.go.kr, 서울 열린데이터광장,
odcloud and the like), finds the list of records in them and turns each
record into a row whose columns are the paths below it. Nothing is rounded or
retyped on the way: numbers and text stay exactly as written (`00123`,
`"    82,500"`, `1.50`), and each column gets a kind a spreadsheet writer can
trust (number, or text and why). `#![no_std]` (needs only `alloc`),
`#![forbid(unsafe_code)]`, builds for `wasm32-unknown-unknown`, **zero
external dependencies**: its own JSON and XML readers. It is the engine of
the planned `apidata` app (공공데이터 JSON·XML을 엑셀로).

```rust
let r = treeflat::read(&std::fs::read("getRTMSDataSvcAptTrade.xml")?, &treeflat::Options::default());
if let Some(e) = &r.api_error {
    eprintln!("API 오류 {}: {}", e.code, e.explain); // 등록되지 않은 인증키예요. ...
}
for f in &r.findings {
    eprintln!("{} {}: {}", f.severity().as_str(), f.rule(), f.message); // Korean
}
// r.record_path = Some("response.body.items.item"), r.header.total_count = Some("2")
for c in &r.table.columns {
    // c.name = "dealAmount", c.kind = Number; "sggCd": Text, why = Some(CodeLike)
}
let cell = r.table.get(0, 6).unwrap(); // "    82,500", exactly as written
let n = r.table.number(0, 6); // Some("82500"): for the spreadsheet
let csv = r.table.to_csv(); // or to_tsv(), to_json()
```

## Where the records are

[research/treeflat/README.md](../../research/treeflat/README.md) is the full
spec (a Python reader written from it is held to the same output). In short,
the first rule that applies:

| answer | records |
|---|---|
| data.go.kr `{response: {header, body: {items: {item: [...]}}}}` (JSON or XML) | `response.body.items.item` |
| one result: `"item": {...}` instead of `[{...}]` | that object, one row (`single-record-object`, low) |
| no result: `"items": ""`, `"items": {}`, `null`, `<items/>` | none (`no-data`, low) |
| `items` an array, or `body.item` without `items` | that list |
| a `body` with neither | the list or the one record in it, found as below (`response.body.dataList`) |
| the gateway's own error `<OpenAPI_ServiceResponse><cmmMsgHeader>` | none: an API error explained |
| a result code (`resultCode`, `headerCd`, `RESULT.CODE`, ...) other than zeros (`00`), `INFO-000`, `200` or `OK`; in an answer without data also `code` or `status` beside a message | an API error explained; none when it means no data (`03`, `INFO-200`, or no records and a message that says so: `조회된 데이타가 없습니다`) |
| Seoul `{ServiceName: {list_total_count, RESULT, row: [...]}}` | `ServiceName.row` |
| NEIS, 경기데이터드림 `{ServiceName: [{head: [...]}, {row: [...]}]}` | `ServiceName[1].row`; the header fields are in `head` |
| odcloud `{currentCount, data: [...], totalCount, ...}` | `data` |
| a top-level array | the array |
| lists of objects | one where records are kept (`records`, `data.list`, `dataList`) before any other, then the longest, then the shallowest; an empty one (`"records": []`) beside other lists: none |
| no list of objects | one record: a `result` or `data` object, else the innermost object that holds everything (`dbs.db`); a list of plain values (`tags`) only when there is nothing else |
| `--path P` / `Options::path` | the list at `P` (`data[0].list`, `a\.b` for a key with a dot, `$` for the whole document) |

Values outside the records are not in the table. The ones that are not about
the answer itself (counts, page numbers, result codes) are named
(`outside-list`, medium); `--path $` makes one row of the whole document.

Header fields (`resultCode`, `resultMsg`, `totalCount`, `pageNo`,
`numOfRows`, and the other names services give them: `list_total_count`,
`total_count`, `totalCnt`, `currentPage`, `headerCd`, …) are read from outside
the record list. Fewer records than `totalCount` is `partial-page` (medium):
give the other pages too and they merge into one table (`Merged`). Pages are
judged list by list (the same place, the same `totalCount`), so two requests
cut short are both reported; a page given twice, or more records than
`totalCount`, is `repeated-page` (medium).

XML maps to the same tree: an element without attributes or children is its
text as written; otherwise attributes come first as `@name`, children by name
(a repeated name is an array), then `#text`. Prefixes are kept (`ns2:item`).

## Arrays inside a record

| mode | `{"tags": ["분식", "포장"], "menus": [{"name": "김밥", "price": 3500}, {"name": "라면", "price": 4500}]}` |
|---|---|
| index (default) | `tags[0]`, `tags[1]`, `menus[0].name`, `menus[0].price`, `menus[1].name`, ... in one row |
| `--join ;` | `tags` = `분식;포장`, `menus.name` = `김밥;라면`, `menus.price` = `3500;4500` in one row |
| `--explode` | a row per element; several arrays multiply (2 × 2 = 4 rows here) |

Explode stops at 10,000 rows per record and join at mostly empty arrays
(more than 10,000 parts and more than twice the values); past that the array
is numbered as in index mode and reported (`explode-capped`, `join-capped`).

## Column kinds

A column is a number only when every value is a plain decimal number (signs,
`,` thousands groups, fractions, exponents, white space around allowed; empty,
`-` and null say nothing; `1E5` in quotes is a name, not a number) and none of
these holds:

| why (`TextWhy`) | when | example |
|---|---|---|
| `mixed` | numbers and other text in one column | `fcstValue`: `-3`, `강수없음` |
| `leading-zero` | a value starts with 0 | `bonbun` `0123`, `baseTime` `0500` |
| `long-number` | more than 15 significant digits (a spreadsheet would round it) | a 20-digit ID |
| `as-written` | text a number would lose, written as no quantity is: a month (`.10` would be `.1`), `+` without any `-`, comma lists | `2024.10`, `+82`, `140,144,145` beside `9401` |
| `code-like` | the column's name says code, number, ID, date or version | `sggCd`, `법정동코드`, `stationId`, `baseDate`, `기준년월` |

`number_text` gives a number cell as a spreadsheet wants it: `"    82,500"`
→ `82500`, `"+3"` → `3`, `1.50` stays `1.50`.

## Encodings

UTF-8 with or without BOM, UTF-16 LE/BE with BOM or by its NUL bytes.
EUC-KR/CP949 bytes are reported (`not-utf8`, high, saying which line and that
it looks like CP949), not decoded: decode them first (for example with
`hanenc`) and call `read_str`. An XML declaration that names another encoding
than the bytes have is reported (`declared-encoding`, low).

## API

* `read(bytes, &Options) -> Report`, `read_str(&str, &Options)`;
  `Options { path: Option<String>, arrays: Arrays::{Index, Join(sep), Explode} }`.
* `Report { format, encoding, declared_encoding, namespaces, record_path,
  records, candidates, header, api_error, table, findings }`,
  `Report::ok()` (no high finding), `Report::to_json()`.
* `Table { columns, rows }` with `get(row, col)`, `number(row, col)`,
  `column(name)`, `cells()`, `append(other)`, `to_tsv()`, `to_csv()` (for
  Excel: UTF-8 BOM, CRLF, a `'` in front of what it would run as a formula),
  `to_json()`. `Column { name, kind: ColumnKind::{Number, Text}, why:
  Option<TextWhy> }`, `Cell { text, kind: CellKind::{Str, Num, Bool, Null} }`;
  a missing cell is `None`.
* `Merged::new()`, `add(Report)`, `finish() -> (Table, page findings, run
  findings)`: pages of one request (or several requests) as one table,
  columns joined by name.
* `Header { result_code, result_msg, total_count, page_no, num_of_rows }`
  (as written; `total()` as a number), `ApiError { code, message, explain }`,
  `explain(code, message)`: data.go.kr's error codes (01-99, e.g. 22 하루
  요청 한도 초과, 30 등록되지 않은 인증키), and Seoul's and NEIS's (`INFO-100`,
  `ERROR-290`, ...), in Korean, with what to do.
* `Finding { check, line, count, message }` (Korean message), `rule()` =
  `treeflat/<id>`; `Check::ALL`, `Check::about()`, `severity()`.
* `parse(bytes) -> Doc` / `parse_str`: the tree only (`Node`, numbers as
  written), `Path::parse` / `Display`, `column_kind`, `code_like`,
  `number_text`, `json_str`; `runs_as_formula(text)`: `=1+1`, `@SUM(1,1)`
  and `+82-10-…` in a CSV, not `-3` or `+82`.

## CLI

```
treeflat flat [--path P] [--explode | --join SEP] [--tsv | --csv | --json] [FILE...]
treeflat inspect [--json] [--path P] [--explode | --join SEP] [FILE...]
treeflat checks
```

```console
$ treeflat flat tests/data/answers/apt-trade.xml
aptDong	aptNm	aptSeq	bonbun	bubun	buildYear	dealAmount	dealDay	dealMonth	dealYear	excluUseAr	floor	jibun	rgstDate	sggCd	umdCd	umdNm
	래미안광화문	11110-2245	0123	0000	2008	    82,500	8	1	2025	84.97	12	123	25.01.20	11110	10100	사직동
102	경희궁자이	11110-2381	0045	0002	2017	   185,000	21	1	2025	59.92	3	45-2		11110	11500	홍파동
$ treeflat inspect tests/data/answers/apt-trade.xml
apt-trade.xml
  format: xml (utf-8, declared UTF-8)
  records: response.body.items.item: 2 records, 2 rows
  header: resultCode=000, resultMsg=OK, totalCount=2, pageNo=1, numOfRows=100
  columns (17):
    aptDong	text (code-like: 코드·번호·날짜 열이라 글자로 둠)
    ...
    bonbun	text (leading-zero: 앞자리 0이 있어 글자로 둠)
    dealAmount	number
    jibun	text (mixed: 숫자와 글자가 섞여 있어 글자로 둠)
    ...
$ treeflat flat tests/data/answers/service-key-error.xml
treeflat: tests/data/answers/service-key-error.xml: high: API 오류 30: 등록되지 않은 인증키예요. 키를 빠짐없이 복사했는지, 인코딩 키와 디코딩 키를 바꿔 넣지 않았는지, 승인 뒤 1~2시간이 지났는지 확인해 주세요 [SERVICE_KEY_IS_NOT_REGISTERED_ERROR (SERVICE ERROR)] [treeflat/api-error]
$ echo $?
1
```

Several files given to `flat` are pages: one table, columns joined by name,
and one `partial-page` for the pages of a list together when records are
still missing.
Findings go to standard error as `treeflat: FILE[:LINE]: severity: message
[rule]`; an answer with no records writes no table.

`--json` follows the repository's JSON Lines shape ([CLI.md](../../CLI.md)).
`flat --json` writes one line for the run: `input` (the files), `ok`,
`findings` (each with `file`, `line`, `count`), `record_paths`, `records`,
`columns`, `kinds`, `why`, `rows` (cells as strings, `null` for missing or
null). `inspect --json` writes one line per file with the fields of
`Report::to_json()`: `format`, `encoding`, `declared_encoding`,
`record_path`, `records`, `rows`, `columns` (`name`, `kind`, `why`),
`header`, `api_error` (`code`, `message`, `explain`), `candidates` (other
lists with their lengths), `namespaces`. `treeflat checks` lists the 28
checks with their severity and meaning.

Exit status (CLI.md): 0 read (no high finding); 1 a file is empty, broken,
too deep, not JSON or XML, not UTF-8, an HTML page or an API error instead of
data, or `--path` finds nothing; 2 usage or I/O error.

## Gate

`make verify` (no network, about a minute on 4 vCPU from a cold build):
hygiene (no_std, forbid(unsafe_code)), no_std and wasm32 builds, and
`cargo test --release`:

* fixtures: 68 synthetic answers (data.go.kr weather, air quality, bus and
  apartment-trade shapes in JSON and XML, one result as an object, no result
  as `""`, gateway, plain-text and quota errors, result codes and counts
  under other names, Seoul, NEIS, DART and odcloud shapes, values beside the
  list, text that looks like numbers, EUC-KR, BOM and UTF-16 files, an HTML
  page, broken and too deep files, dotted keys, namespaces) give exactly the
  reviewed reports in `tests/data/*/*.expected` (every check about one answer
  shown by some file); pages merge, and pages missing or given twice are
  reported;
* oracle: the committed corpus (the answers and 200 random ones) gives the
  same tables, in all three array modes, as an independent Python reader on
  `json` + `xml.etree` (`tests/data/oracle/python.txt`); every number and
  string of about 1,700 JSON documents is the one `jsonguard` (this
  workspace's strict JSON reader) sees;
* roundtrip: 3,000 random record lists written as JSON and as XML read back
  cell for cell (one record as an object, none as `""`); paths, number
  normalizing, TSV and CSV read back; split pages merge into the whole;
* robustness: 40,000 random and mutated inputs without a panic, findings
  ordered and capped, rows as wide as the columns, JSON on one line; a
  million levels of nesting refused without a stack overflow; linear time at
  16 MB (records, long strings, wide objects, arrays everywhere, dotted keys,
  entities, `--explode`, `--join`);
* cli: flat, inspect, checks, standard input, exit codes.

`make verify-full` adds `research/treeflat/compare.sh`: the Python reader
re-reads the committed corpus byte for byte, both readers agree on 300 fresh
answers from each one's generator and 300 in no known shape, and
`pandas.json_normalize` (pinned in `research/treeflat/requirements.txt`)
flattens the same cells; plus a million fuzz inputs and 30,000 round-trip
answers.
