# piscan

**내 PC 개인정보 파일 찾기.** Find the files in a folder that hold Korean
personal data (주민등록번호 first), offline: for the monthly PC check of
schools and offices, where files with registration numbers must be deleted or
encrypted. Every file gets one of three answers: personal data found (with a
masked example and its place), nothing found, or **not read, and why** (a
scan, a locked file, a damaged file, an old format, a file of no known kind),
so that "0건" is never read as "safe" when a document was not opened.

A product crate (`bundle = true`): it bundles engines of this workspace and
nothing else.

- [kpii](../kpii) finds the values; table cells are read with the name of their
  column, or the label to their left, as context. The row that names the columns
  may stand below titles, and further tables below the first. A number split
  over cells (`900101 | 1234568`, a box for each digit) is put together.
- [xlsxread](../xlsxread) and [xlslegacy](../xlslegacy) read workbooks (`.xlsx`,
  `.xls` BIFF, Excel 2003 XML, HTML saved as `.xls`), hidden sheets included. A
  whole number is read by its digits, however it is stored (`9.001011234568E12`)
  or shown (`9,001,011,234,568`).
- [doctext](../doctext) reads `.docx`, `.hwpx` and `.odt` (tracked deletions
  included, they are still in the file); [hwp5read](../hwp5read) reads `.hwp`;
  [pdfpages](../pdfpages) and [pdftext](../pdftext) read PDF text, lines and
  tables, and tell the pages that are pictures and the letters without a
  character.
- What stands beside the text is read too: comments and memos, text boxes,
  charts, page headers, picture descriptions, file properties, the source a
  pivot table keeps, notes and form fields of a PDF, hidden comments of Hangul,
  and the files put into a document (a workbook in a Word file, the attachments
  of a PDF), each with its own result.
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
| 확실 (sure) | a registration number with a hyphen or another dash (`900101-1234568`), or in a table under a title or beside a label that names it (`주민등록번호`, `주민번호`), also as a number that lost its leading zeros; with a space in the middle when the check digit or a word before it agrees |
| 확인 필요 (check) | 13 bare digits elsewhere that begin with a date and pass the check digit (or follow such a word), and with a space in the middle when neither agrees: it may be an order number |

Other kinds (passport, driver's licence, card, account; phone and e-mail when
asked) are sure when kpii is highly confident (a context word, a check digit).
Values are counted once per file (distinct values), with the first place seen.

## Command line

```console
$ piscan 2024
[개인정보] 2024/명단.xlsx: 확실 6건, 확인 필요 0건
    확실	주민등록번호	650617-2******	명단 B2
    ...
[읽지 못함] 2024/스캔.pdf: 글자가 거의 없는 그림(스캔) 문서라 읽지 못했어요. 그림 속 번호는 찾지 못해요 (1쪽 모두 그림)
[읽지 못함] 2024/잠긴.pdf: 암호가 걸려 있어 열지 않았어요. 암호를 알면 넣고 다시 살펴볼 수 있어요
파일 30개를 살펴봤어요. 개인정보가 있는 파일 17개(확실 56건, 확인 필요 1건), 읽지 못한 문서 7개, 건너뛴 파일 2개. 읽지 못한 문서는 직접 열어 확인하세요.

$ piscan report 2024 -o 결과.xlsx --password-file 암호.txt
$ piscan lock 2024/명단.xlsx 2024/잠긴.pdf -o 보관.zip --password-file 새암호.txt
```

`scan` (the default) reads files and folders (subfolders too; `-` or no operand
reads standard input). A link to a folder is not followed; one that leads out of
the folder given is listed as not opened. It exits 0 when nothing was found and
every document was read, 1 when something was found or a file could not be
opened or read, 2 on usage or I/O errors; `--fail-on sure` ignores to-check
finds, and `--fail-on never` leaves 1 for what could not be opened. `--json`
writes one line per file (CLI.md): `input`, `ok`, `findings` (`piscan/rrn`,
`piscan/locked`, `piscan/partial`, …; a sure registration number is `high`),
then the report the page gets (`format`, `status`, `why`, `message`, `sure`,
`check`, `kinds`, `hits` with masked values, `notes`, `incomplete`, `entries`
for the files inside). `--kinds` picks the kinds (`default`: rrn, frn, passport,
license, card, account; `all` adds phone and email). `--year` is the year
after which no one is born yet (default: this year).

`report` writes the result workbook (one row per file and per file inside it:
path, format, result, sure, check, kinds, a masked example, its place, notes);
its exit status is `scan`'s. `lock` puts files and folders into one ZIP whose
members are AES-256 encrypted (WinZip AE-2, the format 7-Zip, 반디집 and 알집
open; Windows' built-in extractor may not), names relative to each operand's
parent, times as they are in Korea; `--seed HEX` fixes the salts for tests.
Nothing is ever deleted, and nothing written over: `-o` names a new file, and
one that is already there is an error (exit 2).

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
reason for every file not read; locked files open with their password only; the
locked copy reopens with its password only; the result workbook holds no value
piscan can find; 1,664 cut or bit-flipped files read without a panic; the page's
engine gives the command line's reports, workbook bytes and locked-copy bytes.
What those programs do not write is built in the tests and must be found, or
listed as not read: numbers with every kind of dash and space, titles above the
header row, memos, form fields, files inside documents, pages of pictures or of
letters without a character, files of other formats, Hangul 5.0 files, documents
saved with a password. The time grows with the size of a file, not with its square.
`make verify-full.piscan` regenerates the cases, runs probe P28's 600-file
folder through the real engine (every planted value found, 0 sure false
alarms) and drives the pages in Chromium.

## Limits

- Text in pictures is not read. A picture file is listed as skipped. A document
  that holds pictures and fewer than 40 letters, and a PDF page that is a scan
  or whose letters were turned into shapes, are listed as not read; pictures
  beside more text are only mentioned in a note.
- Listed as not read, too: old binary Word and PowerPoint (`.doc`, `.ppt`), HWP
  3.0, `.xlsb`, OpenDocument sheets and slides, Numbers, Pages and Keynote,
  databases (SQLite, Access, dBASE, Outlook `.pst`), archives other than ZIP
  (7z, rar, alz, egg, tar, gz, bz2, xz, cab, lzh, disk images) and files of no
  known kind.
- HWP, HWPX, ODT and `.xls` files saved with a password are not opened, even with
  the password: they stay listed as locked.
- RTF, mail with packed parts (base64, quoted-printable), the earlier versions
  in a Hangul file and the tables of a workbook's data model (Power Pivot) are
  read in part or not, and the file is listed as read in part.
- ZIP files, and files inside documents, are opened two levels deep; members of
  a locked ZIP need the password.
- 13 bare digits outside a table that names them are only "to check": an order
  number can pass the check digit by chance (1 in 10). Registration numbers
  issued since October 2020 have no check digit, so bare 13 digits of those birth
  dates are not reported unless a title, a label or a word before them names them.
- A company's 법인등록번호 has the same shape. Where no label or title says so
  (`가나상사 110111-3…`), it may be listed as a registration number.
- Only a dash or a space is read between the two halves of a number: one written
  with a dot or a slash (`900101.1234568`) is not found.
