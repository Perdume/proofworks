# treeflat: the spec both readers implement

`crates/treeflat` (Rust, no dependencies) and `oracle.py` (Python's `json`
and `xml.etree.ElementTree`, written from this page) each read an API answer
and print the same "dump" (§9). `compare.sh` and the quick gate hold them to
the same lines. Every fixture is synthetic: the shapes are those public data
APIs document (공공데이터포털 data.go.kr, 서울 열린데이터광장, odcloud), no
request was made and no real key is used.

## 1. Bytes to text

1. `EF BB BF`: UTF-8 after the mark. `FF FE` / `FE FF`: UTF-16 LE / BE
   after the mark.
2. No mark, at least 4 bytes: `00 xx 00` with `xx` < 0x80 is UTF-16 BE;
   `xx 00 ?? 00` with `xx` < 0x80 is UTF-16 LE (ASCII text in UTF-16).
3. Otherwise strict UTF-8. Bytes that are not UTF-8 are not read
   (`not-utf8`, high, with the line of the first bad byte); the message names
   the encoding the XML declaration gives, or says EUC-KR/CP949 when most
   non-ASCII bytes pair up as CP949 (lead 0x81-0xFE, trail 0x41-0xFE). The
   caller decodes such files (hanenc) and passes text (`read_str`).
4. UTF-16: an unpaired surrogate and a last odd byte each become U+FFFD
   (`bad-utf16`, medium, with the count).
5. A U+FEFF at the very start of the text is dropped.
6. An XML declaration's `encoding` is reported as written. When it is not
   UTF-8 (nor UTF-16 for a UTF-16 file), `declared-encoding` (low) says the
   text was read as it is: all ASCII, or UTF-8 (UTF-16) anyway.

## 2. Which format

Skip leading space, tab, LF and CR (only these four, everywhere below where
"white space" is said). Nothing left: `empty` (high). `<`: XML. `{` or `[`:
JSON. Anything else is plain text: when it contains one of the data.go.kr
error names (§5.4) or, under 200 bytes, `Unauthorized` / `Forbidden`, it is
an API error (`api-error`, high); otherwise `not-json-xml` (high).

## 3. JSON

RFC 8259 structure; anything else is `parse-error` (high) with line and
column. Numbers are kept as the exact text written (`1.50`, `1e999`,
`-0`). Read anyway, with a low finding, and kept as written:

| input | finding | kept as |
|---|---|---|
| `00123` (leading zeros) | `leading-zero-number` | the number text `00123` |
| `NaN`, `Infinity`, `-Infinity` | `non-standard-number` | the number text |
| a raw control character inside a string | `control-char` | the character |
| an unknown escape `\x` | `bad-escape` | the two characters `\x` |
| an unpaired `\uD800`-`\uDFFF` | `lone-surrogate` | U+FFFD |
| a key twice in one object | `duplicate-key` | the last value, in the first key's place |

More than 256 nested arrays and objects: `too-deep` (high); nothing deeper is
built, so no walk can overflow a stack.

## 4. XML to the same tree

The document is `{root element name: root element}`. An element is:

* its text, exactly as written, when it has neither attributes nor child
  elements (`<amt>    82,500</amt>` is `"    82,500"`, `<a/>` is `""`);
* otherwise an object: attributes first as `@name` (in document order),
  then child elements by name in the order each name first appears (a name
  that appears more than once is an array of those elements, in document
  order), then `#text` when the element's own text (its text pieces between
  children, joined) is not only white space: as written when there are no
  child elements, trimmed of white space otherwise.

Names keep their prefixes as written (`ns2:item`); namespace declarations are
not attributes and are listed apart (prefix, URI). CR LF and CR become LF
before anything else; in attribute values a literal tab or LF becomes a space.
CDATA is text. Comments and processing instructions are skipped. The five
predefined entities and character references are decoded; an undefined
entity (`&nbsp;`, `unknown-entity`) or a bare `&` (`bare-ampersand`) is kept
as written; a character XML does not allow (`U+0001`) is kept
(`control-char`); a DOCTYPE is skipped and an internal subset is not used
(`dtd`). A DOCTYPE `html` or a root element `html` (any case) is
`html-page` (high). More than 256 open elements: `too-deep` (high).

## 5. Where the records are

### 5.1 The gateway's own error

A root `OpenAPI_ServiceResponse` (data.go.kr's gateway) is an API error: the
code is `returnReasonCode`, else `returnAuthMsg`; the message is
`returnAuthMsg (errMsg)`. Its fields may sit in `cmmMsgHeader` or directly
below the root. No records.

### 5.2 A path from the caller

`--path P` / `Options::path`: `response.body.items.item`, `data[0].list`,
`$` (the whole document; `$.a` and `$[0]` are read as `a` and `[0]`). In a
key, `\` escapes `.`, `[`, `]`, `\` and a leading `$`. A key step finds the
key's last value in an object, an index step the element of an array; a path
that finds nothing is `path-not-found` (high) with the arrays that exist. An
array found is the record list; `null` or a white-space string is no
records; anything else is one record.

### 5.3 Found by shape, first rule that applies

1. **data.go.kr**: `base` is the root's `response` object if there is one,
   else the root. If `base` has `body`:
   * `body.items` an array: the records.
   * `body.items` an object: its `item` (by the item rule below), else its
     only key when it has exactly one and that key does not start with `@`
     (by the item rule), else `items` itself is one record. `{}`, `null` or
     a white-space string: no records (`"items": ""` is how some services
     say "none").
   * no `items`: `body.item` by the item rule; no `item` either: `body`
     itself when it is an array, else what rules 6 and 7 find in it (whole
     paths, `response.body.dataList`); no records when it holds no data.

   The item rule: an array is the records; `null` or a white-space string is
   none; anything else is one record. One record where a list was expected
   (the last key is `item`, `row` or `items`) is reported as
   `single-record-object` (low): many services send one result as an object.
2. `base` has `header`, and no other key of it holds data (§5.5): no records
   (an error or an empty answer).
3. **Seoul**: the root is an object with one key whose value has `row`,
   `RESULT` or `list_total_count`: its `row` by the item rule, else no
   records. NEIS, 경기데이터드림 and 열린국회정보 send this in JSON as an array:
   when the value of the root's only key is an array of objects with one key
   each, `head` or `row`, whose value is an array, the first `row` is the
   records (`schoolInfo[1].row`); without one there are none. A root with
   `RESULT` and no other key that holds data: no records.
4. **odcloud**: the root's `data` is an array and the root has `totalCount`,
   `currentCount`, `matchCount` or `perPage`: `data`.
5. The root is an array: the records.
6. **A list**: the arrays reachable from the root through object keys only
   (not inside another array), non-empty, whose elements are at least half
   objects, or at least half objects and arrays. An array of plain values is
   not a list of records here. First those with a record path, then those
   whose elements are at least half objects, then the longest, then the
   shallowest, then the first in document order.

   A *record name* is one of `item items row rows record records list data
   result results entry entries`, or ends with `list` (`dataList`). A
   *record path* ends with a record name, and every key before it is a record
   name or one of `response body msgbody content contents payload output`; the
   root's only key may have any name. Names are compared as in §5.5. So
   `records` wins over a longer `fields`, and `meta.data` does not win over
   `stores`.

   An empty array with a record path is an answer without results: when no
   array found by this rule has a record path, and no value beside the empty
   one (in the same object) is data (§5.5), there are no records.
7. **One record**: start at the root, or inside its only key when that value
   is an object (every XML document). Go into the first key with a record
   name whose value is an object that holds data (§5.5), if there is one.
   From there, as long as exactly one key holds data, go into its value; an
   array reached this way is the list of records (plain values: a row each).
   The object where this ends is the record. A document that holds no data is
   the record itself, or no records when it has an array. Such a record, or
   the whole document when the caller asks for `$`, is a *whole answer*: it
   may be an error and no record at all (§5.4).

A record that is not an object (`["a", "b"]`) gives one cell, named by the
list's last key, else `value`.

### 5.4 Header and result codes

Header fields are looked for breadth first over the objects of the document,
not inside arrays (but in the `head` arrays of §5.3's rule 3, whose objects
come after the root) and not inside the record list; the first one found wins;
keys are compared without a namespace prefix (`ns2:resultCode`):

* the result code: `resultCode`, `headerCd`, `CODE` inside a `RESULT` object,
  and `errorCode` or `err` when the same object has a value `errorMessage` or
  `errMsg`;
* its message: `resultMsg`, `resultMessage`, `headerMsg`, `MESSAGE` or `MSG`
  inside a `RESULT` object, and that `errorMessage` or `errMsg`;
* totalCount: `totalcount`, `listtotalcount`, `totcount`, `totalcnt` or
  `totcnt`; pageNo: `pageno`, `pagenum`, `pageindex` or `currentpage`;
  numOfRows: `numofrows`, `pagesize` or `countperpage`, all compared as in
  §5.5 (`total_count`, `@totalCount`); and at the root only `page` (as pageNo)
  and `perPage` (as numOfRows).

Values are kept as written. When this finds no result code, a whole answer
(§5.3's rule 7) is searched in the same way for the code and its message. When
there is still none and the document holds no data (§5.5), the first object,
in the same order, that has a value named `code`, else `status`, and one named
`message`, else `msg`, gives both.

A result code (white space trimmed) is fine when it is empty, all zeros,
`INFO-000`, `200`, or `ok`, `success` or `true` in any case. It means "no
data" when

* it is `INFO-200`;
* it is digits whose value is 3 (`03`), in a `resultCode` outside a
  `msgHeader` or in `RESULT.CODE`: under other names services number their
  codes in their own way;
* there are no records, or one that is a whole answer, and the message says
  so: it has the words `no data` (in any case, the space perhaps `_` or left
  out, no ASCII letter before or after), or, white space aside, `데이터`,
  `데이타`, `자료` or `결과`, then perhaps `가`, `이`, `는` or `은`, then `없`
  or `존재하지않`.

Any other code is an API error (`api-error`, high). A whole answer that holds
no data and has a result code is no record; nor is one that means "no data",
unless the caller asked for it and it holds data.

An error is explained from data.go.kr's table (a number only where 3 counts
as well): 01 APPLICATION_ERROR, 02 DB_ERROR, 03 NODATA_ERROR, 04 HTTP_ERROR,
05 SERVICETIME_OUT (or SERVICETIMEOUT_ERROR), 10
INVALID_REQUEST_PARAMETER_ERROR, 11 NO_MANDATORY_REQUEST_PARAMETERS_ERROR, 12
NO_OPENAPI_SERVICE_ERROR, 20 SERVICE_ACCESS_DENIED_ERROR (or
SERVICE_KEY_IS_NULL, PERMISSION_DENIED), 21
TEMPORARILY_DISABLE_THE_SERVICEKEY_ERROR, 22
LIMITED_NUMBER_OF_SERVICE_REQUESTS_EXCEEDS_ERROR, 23
LIMITED_NUMBER_OF_SERVICE_REQUESTS_PER_SECOND_EXCEEDS_ERROR, 29
BLACKLIST_IP_ACCESS_ERROR, 30 SERVICE_KEY_IS_NOT_REGISTERED_ERROR, 31
DEADLINE_HAS_EXPIRED_ERROR, 32 UNREGISTERED_IP_ERROR, 33 UNSIGNED_CALL_ERROR,
99 UNKNOWN_ERROR; a name in the code or message counts too, also with spaces
for `_`. Then from Seoul's and NEIS's: `INFO-100`, `INFO-300`, `ERROR-290` (a
bad key), `ERROR-337` (the daily limit), any other `ERROR-3xx` (a bad request
value), any other `ERROR-` (the server).

No records and no error: `no-data` (low). Some records, but fewer than
`totalCount` (digits only, white space around allowed): `partial-page`
(medium) with pageNo and numOfRows.

### 5.5 Data, and what an answer says about itself

A value is a scalar that is not null and not only white space. Names are
compared without a namespace prefix, `@` and `_`, ASCII letters in lower case
(`list_total_count` is `listtotalcount`). A value is about the answer when

* its name is a count, a page or a stamp of the answer: `totalcount
  listtotalcount totcount totalcnt totcnt total count currentcount matchcount
  itemcount pageablecount page pageno pagenum pageindex currentpage pagecount
  totalpage totalpages startpage perpage pagesize numofrows countperpage
  display start isend datatype apiversion querytime lastbuilddate`;
* its name is a result's: `resultcode resultmsg resultmessage headercd
  headermsg errorcode errormessage err errmsg`;
* it is a `code` or `status` with a `message` or `msg` value beside it (in
  the same object), or that `message` or `msg`;
* it is a `code`, `status` or `success` that says all is well: all zeros,
  `INFO-000`, `200`, or `ok`, `success`, `true` in any case.

Every other value is **data**. An object holds data when a value in it, at
any depth, is data; an array when any value in it is not empty (a value inside
an object in it: when it is data).

Data that §5.3 leaves outside the records is `outside-list` (medium): the
paths of the values, and an array that holds data once, with its length. There
a `code` or `status` with a message is data after all, with its message,
unless it says all is well. Nothing is reported when the document holds no
data, when the caller gave the path, or when the answer is an API error
without records.

## 6. Records to rows

A cell's column is its path below the record: keys joined with `.`, array
elements as `[i]` (`addr.road`, `photos[0].url`); a record that is a bare
value is named as in §5.3. Strings, numbers, `true`/`false` and `null` are
cells (null is an empty cell that is not missing). Empty objects and arrays
give no cell. An array inside a record, by mode:

* **index** (default): numbered, `tags[0]`, `tags[1]`.
* **join SEP**: each element is flattened the same way (nested arrays joined
  too; a column repeated inside one element keeps its last value in its
  first place). One element: its cells as they are. Several: the columns are
  the union in first-appearance order, and each is one text cell of the
  elements' values joined with SEP, an element without the column giving an
  empty part (`menus.name` = `김밥;라면`, `menus.price` = `3500;4500`). When
  columns × elements is over 10,000 and over twice the values in the
  elements (mostly empty parts), that array is numbered as in index mode,
  nested arrays included, and `join-capped` (medium) is reported.
* **explode**: a row per element, the record's other cells repeated in each;
  several arrays multiply (every combination, in document order: the first
  key's elements vary slowest). An array or element that would take a
  record past 10,000 rows is numbered as in index mode instead, nested
  arrays included, and `explode-capped` (medium) is reported.

A column name that appears twice in one row (`"a.b": 1` next to
`"a": {"b": 2}`) keeps the last value in the first place (`same-column`,
low). The table's columns are in the order they first appear, row by row;
a missing cell is distinct from an empty one.

## 7. Column kinds

A column is **number** or **text**, and text says why when the values look
like numbers. Cells that are null, empty or `-` (after trimming white space)
say nothing. A value is a number when, white space trimmed, it is an optional
sign, then digits or 1-3 digits followed by `,ddd` groups, then optionally
`.` and digits, then optionally `e`/`E`, a sign and digits. In quoted text (a
JSON string, any XML text) an exponent counts only with a sign or after a
fraction: `1E+5` and `1.0E5` are how programs write numbers, `1E5` is a name.
The first that applies:

1. no value is a number: text;
2. numbers and other values (or `true`/`false`): text, `mixed`;
3. a number whose integer part (separators dropped) has more than one digit
   and starts with `0` (`00123`, `0500`): text, `leading-zero`;
4. more than 15 significant digits, or an exponent beyond ±300: text,
   `long-number` (a spreadsheet would round it);
5. quoted text written in a way a number would lose and no quantity has:
   text, `as-written`. One of
   * a value starts with `+` and none with `-` (`+82`);
   * a value has `,` groups and a quoted one has none and more than three
     digits before the point (`140,144,145` and `9401`: lists);
   * every value is quoted and a month, a year from 1900 to 2099, `.` and
     `1`-`12` or `01`-`12`, and one of them ends with `.10` (`2024.10` would
     be 2024.1);
6. the column's name says identifier: text, `code-like`. The name's last
   part (after the last `.`, before `[`, without `@`), ASCII letters
   lowercased, ends with `cd code id no seq dong tel phone fax zip date dt
   ymd ym`, starts with `tel zip phone`, or contains `code jibun bonbun bubun
   regno bizno serial ymd postno zipno version 코드 번호 우편 전화 팩스 휴대
   법정동 지번 본번 부번 사업자 주민 계좌 카드 일자 날짜 연월 년월 버전
   아이디`;
7. number.

A number cell is handed to a spreadsheet normalized: white space, `,` and a
`+` sign dropped (`"    82,500"` → `82500`); its text stays as written.

## 8. Pages

Several answers make one table: rows in file order, columns joined by name in
first-appearance order, kinds worked out over all rows. One answer reports
its own `partial-page`. Several are judged list by list: pages belong to one
list when their records are at the same path and they give the same
`totalCount`. Errors and answers without records or `totalCount` take no part.

* A page whose cells are all those of an earlier page is `repeated-page`
  (medium) and is left out of the counts below.
* A page with all of its list (as many records as `totalCount`) is a request
  of its own. The other pages of a list have to give `totalCount` records
  together: fewer is `partial-page`, said once for the list, or by the page
  itself when it is the only one and other files hold records too.
* Each page of one request has its own `pageNo`. When the most frequent
  `pageNo` comes k times, the pages are k requests with equal totals if every
  `pageNo` comes k times and there are k × `totalCount` records (without
  `pageNo`: any multiple of `totalCount`). Otherwise a `pageNo` that comes
  more than once, or more records than `totalCount`, is `repeated-page`: rows
  may be there twice.

Record lists found at different paths are reported (`different-paths`, low),
and the same values left out of several answers once (`outside-list`).

## 9. The dump (`oracle.py dump`, `tests/common/mod.rs`)

For each file: `=== NAME`, then `!error` when the file is not read into a
tree (not UTF-8, not JSON or XML, a syntax error, too deep, an HTML page);
otherwise `format`, `path` (`-` for none; `$` for the root), `records`,
`header` (five fields, `~` for absent), `error` (the API error code or `-`),
`rules` (the sorted subset of `api-error duplicate-key no-data outside-list
partial-page same-column single-record-object` found, `same-column` in index
mode), then
for each mode `index`, `join` with `;`, `explode`: `mode`, `columns`, `kinds`
(`number`, `text` or `text:WHY`) and one `row` line per row with each cell
`~` (missing) or `s:` / `n:` / `b:` / `z:` (string, number, boolean, null)
and the text with `\`, tab, LF and CR escaped.

## 10. Where the two readers differ on purpose

`crates/treeflat/tests/data/edge/` holds what treeflat reads and Python
refuses, so it is out of the oracle corpus: leading-zero numbers and unknown
escapes (`json` refuses), unknown entities, bare `&` and control characters
(expat refuses), and internal DTD entities (expat expands them; treeflat
does not use a DTD). Python keeps an unpaired `\uD800` as a lone surrogate
where treeflat writes U+FFFD; the random generators do not write one. The
depth limit is treeflat's (`deep.json`, `deep.xml`).

pandas (`json_normalize`, pinned in `requirements.txt`) is compared on JSON
answers whose records hold no arrays: it puts a record's top-level values
before nested ones (treeflat keeps document order), so columns are compared
as sets; it cannot tell a missing key from `null`, so both count as missing.

## 11. Known limits

* EUC-KR/CP949 bytes are reported, not decoded (no dependency); decode with
  hanenc and use `read_str`.
* Namespace prefixes are kept as written, not resolved: the same URI under
  two prefixes gives two names.
* Arrays inside arrays (`pages[0].items`) are not candidates for the record
  list; name them with `--path`.
* The names of §5.3 and §5.5 are guesses about answers nobody described: a
  list that is not the one wanted is chosen when its name or length says so.
  What it leaves out is reported, and `--path $` keeps the whole document.
