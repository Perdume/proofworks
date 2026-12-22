# piscan

**내 PC 개인정보 파일 찾기.** Find the files in a folder that hold Korean
personal data (주민등록번호 first), offline: for the monthly PC check of
schools and offices, where files with registration numbers must be deleted or
encrypted. Every file gets one of three answers: personal data found (with a
masked example and its place), nothing found, or **not read, and why** (a
scanned PDF, a locked file, a damaged file, an old format), so that "0건" is
never read as "safe" when a document was not opened.

A product crate (`bundle = true`): it bundles engines of this workspace and
nothing else.

- [kpii](../kpii) finds the values; table cells are read with their column
  header as context.
- [xlsxread](../xlsxread) and [xlslegacy](../xlslegacy) read workbooks (`.xlsx`,
  `.xls` BIFF, Excel 2003 XML, HTML saved as `.xls`), hidden sheets included. A
  whole number is read by its digits, however it is stored (`9.001011234568E12`)
  or shown (`9,001,011,234,568`).
- [doctext](../doctext) reads `.docx`, `.hwpx` and `.odt` (tracked deletions
  included, they are still in the file); [hwp5read](../hwp5read) reads `.hwp`;
  [pdfpages](../pdfpages) and [pdftext](../pdftext) read PDF text, lines and
  tables, and tell scanned pages.
- [lockkit](../lockkit) opens locked Office files, PDFs and ZIP members with a
  password the user typed (never guessed; a PDF with an empty user password
  opens by itself), and writes the AES-256 ZIP copy.
- [zipkit](../zipkit), [cfbkit](../cfbkit), [hanenc](../hanenc) (CP949 and
  UTF-16 text, CP949 ZIP names) and [ooxml](../ooxml) (the result workbook).

The page for people is [apps/piscan](../../apps/piscan): one HTML file that
runs this crate as WebAssembly, offline.

## Sure and to check

| tier | when |
|---|---|
| 확실 (sure) | a registration number with a separator (`900101-1234568`), or under a column header that names it (`주민등록번호`, `주민번호`), or a number stored as a number that lost its leading zero under such a header |
| 확인 필요 (check) | 13 bare digits that pass the date and check-digit test without such a header: it may be an order number |

Other kinds (passport, driver's licence, card, account; phone and e-mail when
asked) are sure when kpii is highly confident (a context word, a check digit).
Values are counted once per file (distinct values), with the first place seen.

## Command line

```console
$ piscan 2024
[개인정보] 2024/명단.xlsx: 확실 6건, 확인 필요 0건
    확실	주민등록번호	650617-2******	명단 B2
    ...
[읽지 못함] 2024/스캔.pdf: 글자가 없는 그림(스캔) PDF라 읽지 못했어요. 그림 속 번호는 찾지 못해요 (1쪽 모두 그림)
[읽지 못함] 2024/잠긴.pdf: 암호가 걸려 있어 열지 않았어요. 암호를 알면 넣고 다시 살펴볼 수 있어요
파일 30개를 살펴봤어요. 개인정보가 있는 파일 17개(확실 56건, 확인 필요 1건), 읽지 못한 문서 7개, 건너뛴 파일 2개. 읽지 못한 문서는 직접 열어 확인하세요.

$ piscan report 2024 -o 결과.xlsx --password-file 암호.txt
$ piscan lock 2024/명단.xlsx 2024/잠긴.pdf -o 보관.zip --password-file 새암호.txt
```

`scan` (the default) reads files and folders (subfolders too; links to folders
are not followed; `-` or no operand reads standard input). It exits 0 when
nothing was found and every document was read, 1 when something was found or
a document could not be read, 2 on usage or I/O errors; `--fail-on sure`
ignores to-check finds and `--fail-on never` always exits 0. `--json` writes
one line per file (CLI.md): `input`, `ok`, `findings` (`piscan/rrn`,
`piscan/locked`, `piscan/partial`, …; a sure registration number is `high`),
then the report the page gets (`format`, `status`, `why`, `message`, `sure`,
`check`, `kinds`, `hits` with masked values, `notes`, `incomplete`, `entries`
for ZIP members). `--kinds` picks the kinds (`default`: rrn, frn, passport,
license, card, account; `all` adds phone and email). `--year` is the year
after which no one is born yet (default: this year).

`report` writes the result workbook (one row per file and ZIP member: path,
format, result, sure, check, kinds, a masked example, its place, notes); its
exit status is `scan`'s. `lock` puts files and folders into one ZIP whose
members are AES-256 encrypted (WinZip AE-2, the format 7-Zip, 반디집 and 알집
open; Windows' built-in extractor may not), names relative to each operand's
parent; `--seed HEX` fixes the salts for tests. Nothing is ever deleted, and
nothing written over: `-o` names a new file, and one that is already there is an
error (exit 2).

## Library

```rust
let s = piscan::Settings { year: 2026, password: Some("1234".into()), ..Default::default() };
let r = piscan::skip_by_name(path, size).unwrap_or_else(|| piscan::scan_file(path, &bytes, &s));
let (sure, check) = r.counts();
let line = piscan::out::line(path, &r, piscan::out::FailOn::Check);
let book = piscan::xlsx::workbook(&records)?; // records: out::record lines
let zip = piscan::lock::lock(&members, "new password", &seed)?;
```

## WebAssembly

`mem_alloc`, `mem_free`, `op_scan` (options `name`, `kinds`, `year`,
`password`, `size`: with `size` and no bytes, the answer is either the report
of a file not read by its name and size, or `{"ok":true,"need":true}`),
`op_report` (records → `.xlsx`), `op_lock` (records of
`[u32 name length][name][u64 mtime][u32 length][data]`, options `password` and
`seed` → `.zip`) and `op_version`, with the workspace's result layout
`[u32 LE JSON length][JSON][bytes]`.

## How it is checked

`make verify.piscan`: 29 cases written by other programs (openpyxl, reportlab,
pypdf, Info-ZIP, LibreOffice; [research/piscan](../../research/piscan)) match
a manifest of what was planted, value by value and tier by tier, with the
reason for every file not read; locked files open with their password only;
Hangul 5.0 files and encrypted workbooks are built in the tests; the locked
copy reopens with its password only; the result workbook holds no value piscan
can find; 1,664 cut or bit-flipped files read without a panic; the page's
engine gives the command line's reports, workbook bytes and locked-copy bytes.
`make verify-full.piscan` regenerates the cases, runs probe P28's 600-file
folder through the real engine (every planted value found, 0 sure false
alarms) and drives the pages in Chromium.

## Limits

- Text in pictures is not read: scanned PDFs and photos of documents are
  listed (PDFs as not read, pictures as skipped), not searched.
- Old binary Word and PowerPoint (`.doc`, `.ppt`), HWP 3.0 and archives other
  than ZIP (7z, rar, alz, egg, gz) are listed as not read. Encrypted `.xls`
  (RC4) cannot be opened.
- ZIP files are opened two levels deep; members of a locked ZIP need the
  password.
- A 13-digit number without a separator and without a header is only "to
  check": an order number can pass the check digit by chance (1 in 10).
  Registration numbers issued since October 2020 have no check digit, so bare
  13 digits of those birth dates are not reported unless a header names them.
