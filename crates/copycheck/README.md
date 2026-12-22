# copycheck

The passages students copied from one another: a class of essays or reports in Hangul (.hwp,
.hwpx), Word (.docx), OpenDocument (.odt), PDF, text or a web page, given one by one, as a folder,
or as the archive a learning platform hands out, compared every one with every other after every
k-gram of the assignment sheet is left out. A CLI and an offline single-file web app (안올림 · 과제 서로
베낀 곳 찾기) built from the same Rust code. A product bundle of workspace crates only:
[`simdoc`](../simdoc) (winnowing fingerprints, k = 12, w = 8: every shared passage of 19
normalized characters or more is found, spaces and punctuation aside), [`doctext`](../doctext)
(body of .docx, .hwpx, .odt), [`hwp5read`](../hwp5read) (Hangul's binary .hwp),
[`pdfpages`](../pdfpages) with [`pdftext`](../pdftext) (PDF text), [`zipkit`](../zipkit)
(packages and archives), [`hanenc`](../hanenc) (text file encodings and CP949 file names) and
[`ooxml`](../ooxml) (the Excel file).

## 사용법

수행평가 보고서·독후감을 걷었을 때 [`apps/copycheck/dist/copycheck.html`](../../apps/copycheck/dist/copycheck.html)을
내려받아 더블클릭하고, 학생 과제 파일을 한꺼번에 끌어다 놓는다. 파일 여러 개, 폴더 하나, 학습 플랫폼에서 받은 압축파일
(.zip, 학생마다 폴더가 있어도 되고 윈도우에서 만든 한글 파일 이름도 된다) 모두 된다. 과제 안내문·읽기 자료·빈 양식처럼
모두가 받은 글은 오른쪽 칸에 놓으면 그 글과 같은 부분은 베낀 곳으로 치지 않는다. 인터넷이 없어도 되고 학생 글은 그
컴퓨터 밖으로 나가지 않는다.

화면 맨 위에 "같은 구간이 있는 짝 6쌍"처럼 결론이 나오고, 짝은 같은 글자가 많은 순서로 나온다(같은 글자 수, 각 글에서
차지하는 비율, 같은 구간 수). 짝을 누르면 두 글이 나란히 나오고 같은 구간이 양쪽에 칠해지며, **다음 구간**(또는 `n`)으로
차례로 짚는다. 세 사람이 같은 글을 나눠 가졌으면 "같은 부분이 모두 ○○에도 있어요(그 글을 거쳤을 수 있어요)"라고 알려 준다.
읽지 못한 파일(스캔한 PDF, 암호 걸린 파일, 옛 .hwp 3.0·.doc, 사진, 브라우저가 열지 못한 파일이나 폴더 등)은
이유와 함께 따로 보여 주고 나머지는 비교한다. 스캔한 쪽이 섞인 PDF나 일부가 손상된 파일, 이름만 적고 손글씨 사진을 넣은 문서는
"일부만 읽은 파일"로 알리고, 그런 파일이 있으면 "짝이 없어요"를 초록색으로 보여 주지 않는다. 두 학생이 낸 파일이 통째로
똑같으면 스캔한 PDF나 사진처럼 글자를 읽지 못하는 파일이라도 "통째로 똑같은 파일"로 알려 준다. 학생마다 압축파일 하나씩이면
`20101 김하나.zip/독후감.hwp`처럼 압축파일 이름을 앞에 붙여 누구 것인지 알 수 있다. 안내문 칸에 넣지 않은 양식이나
안내문처럼 많은 파일(파일 수의 절반, 6~10개)에 똑같이 있는 글은 짝마다 세지 않고 "여러 파일에 함께 있는 글"로 파일 이름과
함께 한 번만 알려 준다. 받은 글이 아니라면 그 학생들이 함께 베낀 글일 수 있다. **엑셀 파일로 받기**는 짝 목록, 같은
구간마다 두 글의 줄과 본문, 여러 파일에 함께 있는 글, 과제 파일 목록을 시트별로 준다.

판정은 하지 않는다. "같은 문장이 있다"는 사실과 위치만 보여 주고, 인용·공동 조사·흔한 표현인지는 교사가 두 글을 보고
판단한다. 인터넷이나 다른 학교 글과는 비교하지 않는다.

명령줄:

```sh
copycheck --exclude 안내문.hwp 과제/                 # 폴더의 과제끼리 (종료 코드 0 없음, 1 같은 글, 똑같은 파일이나 다 못 읽은 파일 있음, 2 오류)
copycheck --exclude 안내문.hwpx 3반.zip --xlsx 결과.xlsx  # 압축파일 그대로, 엑셀로도
copycheck --min-shared 1 *.hwp                       # 지문 하나짜리 짧은 일치까지
copycheck --common 0 과제/                           # 여러 파일에 함께 있는 글도 짝마다
copycheck --text 01번.pdf                            # 비교하는 글(파일에서 읽어 낸 본문)
```

`--json`(화면이 받는 것과 같은 JSON, CLI.md 형식: 짝마다 `copycheck/shared-passage`, 다른 글을 거친 짝은
`copycheck/shared-via-other`, 여러 파일에 함께 있는 글은 `copycheck/common-passage`, 통째로 똑같은 파일은
`copycheck/same-file`, 못 읽은 파일은 `copycheck/unreadable`, 일부만 읽은 파일은 `copycheck/partly-read`), `--keep-case`,
`--keep-width`, `-k`, `-w`.

## What it reads

| input | how |
|---|---|
| `.docx`, `.hwpx`, `.odt` | unzipped with zipkit, read by doctext with tracked changes accepted (said): paragraphs with their list labels, table rows (cells joined by tabs), footnotes and endnotes after the body; headers and footers left out (the same on every student's copy of a template); under a password refused as locked; a web page put whole into a .docx (`altChunk`) is not read and said |
| `.hwp` (HWP 5.0) | hwp5read: the same block model; a password, distribution (배포용) or DRM document is refused with hwp5read's reason; a damaged one is read as far as it goes and marked as read in part |
| `.pdf` | pdfpages + pdftext, wired as in doccompare (`src/page.rs` is the same file): lines joined into paragraphs, a page set in columns read a column at a time, running headers, footers and page numbers left out (said); a page that is a picture (a scan, a photo of handwriting), bare or with a stamped line on it (a scanner app's mark, a fax header, a typed name: under 100 letters on less than 3 % of a page its images cover by two fifths or more), is left out and said; a PDF of nothing but such pages, a locked or broken one is refused with its reason; a page that does not decode or goes over pdftext's limits is said, and so are letters of fonts that do not say which they are: from one in twenty on the PDF counts as read in part, one of nothing else is refused |
| pictures in a document | counted and said: letters in them are not read; a document with under 100 letters beside its pictures is marked as read in part (a name line and a photo of the essay) |
| `.txt` | hanenc: UTF-8, UTF-16, CP949; broken letters are counted and said |
| `.html`, `.hml`, `.ipynb` | the text without its markup, which every student's file has alike (`src/markup.rs`): what a web page shows (the answers a learning platform exports, a page a word processor saved; not its title), the paragraphs, tables and notes of Hangul's XML file, and what was typed into the cells of a notebook, not its outputs |
| `.zip` that is not a document | every entry is one assignment, named by the archive, its folders and its file name (`김하나.zip/독후감.hwp`); names in UTF-8 or CP949; `__MACOSX`, `._*`, `.DS_Store`, `Thumbs.db`, `desktop.ini` left out and counted; an archive inside, an encrypted entry or one over 512 MB in all is refused with its reason, and an archive with no file in it is said |
| refused, with what to do | HWP 3.0, old .doc, encrypted OOXML, spreadsheets, presentations, RTF, Word 2003 XML and flat ODT, .mht and .eml, links to a document kept elsewhere (.gdoc, .url, .lnk), pictures, binary files, empty files, broken packages |

The format is found from the bytes, not the name. Files are taken in name order (the result does
not depend on the order they were given in), and files with the same name are told apart (`이름
(2)`). Files that are the same byte for byte are never dropped as given twice, since two students
may have handed in one file: they are said as a group (`copycheck/same-file`), also when their
text cannot be read. The command line reads one path once, however often it is named (alone and
with its folder); a link in a folder that leads to another folder, or to nothing, is not followed
and listed with the files not read.

## How it compares

Each text is normalized by simdoc (NFC, letters and digits only, case and width folded), cut into
k-grams of 12 characters, and winnowed with a window of 8: two texts that share 19 normalized
characters or more in a row share a fingerprint. The texts of the excluded files go in first and
every one of their k-grams is removed from every essay (P25: removing only their fingerprints
leaked 20+ false pairs out of 40 essays), their page headers and footers too: a one-page PDF of a
form does not say which of its lines are the margin. A pair is shown when it shares 2 fingerprints or more,
or a passage of 19 characters or more (`--min-shared`); its passages are the maximal shared runs,
mapped back to the original text (bytes, UTF-16 for the page, lines). A pair whose shared text is
all also in a third essay that shares more with each of them is marked as going through it.

A passage that at least half of the files share (never fewer than 6, never more than 10 needed;
`--common N`, 0 for never) is said once with its files and then left out like excluded text, as
MOSS ignores a passage in more than 10 files. 30 essays on one form that nobody gave as an
excluded file would otherwise be 435 pairs, with the real copies somewhere among them. The P25
essays without their prompt: 780 pairs with `--common 0`; by default the prompt once and the
same 24 pairs as with the prompt excluded.

## Gates

`make verify`: hygiene, `cargo test --release` (fixtures in 11 formats, the class as an archive, 24
refusals, scans with a stamped line, photos of an essay, damaged pages, sections and letters, PDFs
set in columns, web pages, HML and notebooks without their markup, one file from two students, a
form nobody gave, P25 in random formats = simdoc, 60 random classes = their planted copies, 4,200
mutated files, a forged 4 GB entry, speed, the CLI), the page fresh and under 1.5 MB, and its WASM
in Node = the CLI (JSON and workbook bytes). `make verify-full` adds the oracle (LibreOffice and
python-hwpx), a rebuild of the WASM and pages, and Chromium end to end (see the Makefile).

## Limits

- No web or database search: only the essays given are compared with each other.
- A copy shorter than 19 normalized characters may be missed; a paraphrase (same meaning, other
  words) is not found.
- A passage that few of the files share the same way (a quotation five were told to use) is a pair
  until that text is given as an excluded file.
- Columns in a PDF are told by the order it was painted in (pdftext's `columns`): a page that was
  painted across them, line by line, is read across them.
- The engine is 1.25 MB of WebAssembly; the page carries it zlib-compressed (0.49 MB) and
  inflates it with `DecompressionStream`, or with its own inflater where there is none.
