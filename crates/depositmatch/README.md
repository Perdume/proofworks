# depositmatch

Match a bank statement's deposits against a roster of who should pay: class fees, club dues,
orders paid by transfer. Every deposit is paired with the person or people it pays for, **with
the reasons**, or left for a person to choose (확인 필요, with the candidates and a suggestion)
or as unknown (모르는 입금). A CLI and an offline single-file web app (안올림 · 입금 대조)
built from the same Rust code. No dependency outside this workspace:
[`xlsxread`](../xlsxread) (.xlsx), [`xlslegacy`](../xlslegacy) (old .xls from banks),
[`zipkit`](../zipkit) (ZIP), [`hanenc`](../hanenc) (CP949, UTF-16 and encoding detection),
[`csvguard`](../csvguard) (CSV) and [`ooxml`](../ooxml) (.xlsx writer).

## 사용법

인터넷뱅킹에서 받은 **거래내역** 파일(.xls, .xlsx, .csv 무엇이든)을 1번 칸에, 누가 얼마를 내야
하는지 적힌 **명단**을 2번 칸에 놓으세요. 명단은 엑셀이나 CSV 파일이어도 되고, 엑셀에서 복사해
붙여 넣거나 이름만 한 줄에 하나씩 적어도 됩니다(그때는 "모두가 낼 돈"을 적어 주세요). 낼 돈은
숫자로 적어 주세요. `3만원`이나 `면제`처럼 숫자가 아닌 칸은 짐작하지 않고 누구 것인지 알려
줍니다. 위쪽의 제목 줄, 아래쪽의 합계 줄은 알아서 건너뛰고, 날짜·입금액·보낸 사람·메모 열을 열
이름으로 찾습니다. 못 찾으면 첫 줄들을 보여 주고 머리글 줄과 열을 고르게 합니다. 두 줄에 걸쳐
합친 칸은 한 번만 세서, 그런 입금액은 입금 한 건이고 그런 이름은 한 사람입니다. 나간 돈은 세지
않고, 금액이나 날짜를 읽지 못한 입금은 몇 행인지 알려 줍니다. 은행이 되돌린 입금(`입금취소`)과
`환불`이라고 적힌 입금은 확인 필요로 둡니다. 두 번 받은 파일을 이어 붙여 시각과 잔액까지 똑같은
줄이 있으면 한 번만 세고 알려 줍니다.

결과는 세 가지로 나뉩니다. **확실**: 입금자명이 이름이나 명단의 입금자명(보호자 이름 등)과
같거나, 이름 옆에 `회비`, `맘`, `3월`처럼 흔한 말만 붙어 있고 금액이 맞을 때만입니다.
**확인 필요**: 후보가 있지만 사람이 골라야 할 때(같은 이름 두 명, `하은맘`처럼 성이 빠진
이름, `남궁민`처럼 잘린 이름, 한 글자 다른 이름, 금액이 이상할 때, `강도윤외1`). 고칠 만한
후보 하나가 있으면 추천으로 보여 주고, 버튼 하나로 정할 수 있어요. **모르는 입금**: 명단의
누구와도 이어지지 않는 입금. 그다음 명단의 사람마다 냄·덜 냄·더 냄·안 냄과 어느 입금으로
냈는지가 나옵니다. 결과는 엑셀(요약, 명단별, 입금별)로 받고, 직접 정한 입금자명(`하은맘`은
이하은)을 기억한 명단도 받을 수 있어 다음 달에는 그 입금이 바로 확실이 됩니다. 파일은 이
컴퓨터 밖으로 나가지 않습니다.

## What it does

- **Reading** (`read::open`): `.xlsx`; old `.xls` as banks export them: Excel 97-2003
  (BIFF8), HTML tables named `.xls` (euc-kr or UTF-8) and Excel 2003 XML; text tables in UTF-8
  (with or without BOM), CP949 or UTF-16, comma or tab. Cells as Excel shows them; date cells
  become `YYYY-MM-DD HH:MM:SS`. A cell merged down over rows stands for each of them (a class
  over its members, a due over several names), with two exceptions: an amount of the statement
  over several lines of text is one deposit, whose memo takes in the lines below, and a name
  over several rows of the roster is one person, with the depositor names of them all and their
  dues added up. An encrypted file is refused with a pointer to the 파일 암호 열기 tool.
- **The statement** (`table::statement`): the header row is the row in the first 40 with a date
  word and a deposit or amount word and the most distinct roles; where `거래금액` stands over
  `출금 | 입금`, the lower row's words count. Roles by header words (spaces and punctuation
  removed, substring): date (`거래일시`, `거래일자`, `일자`, `날짜`, `입금일` …), time
  (`거래시간`, `시각`), deposit (`입금`, `입금액`, `맡기신금액`, `받은금액`; not `입금자`),
  withdrawal (`출금`, `찾으신금액`, `지급`), signed amount (`거래금액`, `입출금액`, `금액`), kind
  (`구분`, `입출금`, `거래유형`), who (in this order: `보낸분`, `보내는분`, `보낸사람`, `받는분`,
  `의뢰인`, `수취인`, `송금인`, `입금자`, `입금인`, `입금처`, `상대방`, `예금주`, `거래처`,
  `이름`, `성명`, `성함`, `기재내용`, `내용`, `거래내용`, `거래기록사항`, `표시내용`, `적요`; a
  column that only says how the money came, such as `타행이체` and `ATM이체`, names nobody, and
  one of a few names loses to one of many), memo (`메모`, `송금메모`, `비고`), balance. A bank,
  an account or a number (`입금은행`, `보낸분계좌번호`) has no role, nor has money that is left
  or did not move (`거래후금액`, `수수료금액`, `출금가능액`). Of several headings for one role,
  the one over dates or amounts is taken. Dates are read as `2026.03.05 14:22:10`, `26.03.05`,
  `20260305`, `2026년 3월 5일 오후 2:22`, with the month first where the year can only be last
  (`03/05/2026`, `03-05-26`), and as Excel's bare day numbers, from 1900 or 1904 as the workbook
  says.
- **What a row did.** A deposit is a row with a date and a deposit above zero. In a file with one
  amount column the kind says which way the money went (입금, 받음, `+`; 출금, 보냄, 결제, `-`),
  in whatever column such words stand; else the sign does. Where neither tells, as for `이체`
  among `입금` and `출금`, the row is not counted but listed, and so is one whose amount
  (`3만원`, `30,000 30,000`) or date cannot be read. A deposit taken back (`입금취소`, one below
  zero, a withdrawal that says 입금취소 or 환불) puts the last deposit before it with the same
  name and amount in doubt, and the words 취소, 환불, 착오 in a deposit's own text do the same:
  확인 필요, with nobody suggested. Withdrawals are counted; totals (`합계`, `일계` in a row with
  no sender, time of day or direction: `계` in a memo may be a savings club), a balance carried
  over and rows without money are skipped and counted. A row that says the same as an earlier
  one, down to the time and the balance after it (two downloads that overlap), counts once and is
  listed.
- **The roster** (`table::roster`): name (`이름`, `성명`, `회원명`, `학생명`, `원생`, `주문자`,
  `고객명`, `참가자`, `거래처명`, `상호`, `세대주` …; `호수` or `세대` only where no such column
  stands beside it), depositor names (any number of columns: `입금자명`, `보호자`, `학부모`,
  `예금주`, `별칭`, `통장표시` …; a cell may hold several split by `, / · ; |`), the due (`금액`,
  `회비`, `수강료`, `교육비`, `원비`, `참가비`, `결제금액`, `납부액`, `청구액` …), and every
  other column as extra values (`반`). The header row is the row in the first 20 with the most
  kinds of these headings: a title above it (`3월 회원 명단`) holds a name word too, and a person
  may be called 박상호. The due is the heading that stands over amounts (`회비`, not
  `회비납부여부`), else another one that ends in 비, 료, 금, 액, 세 … if only one does. Without a
  header the name is the first column of names that differ, the due the first one of amounts from
  100원 up. `--amount` gives the due of everyone whose amount cell is empty; one that holds no
  amount (`3만원`, `면제`, `-`) is not guessed: it is listed with its person, and their deposits
  are 확인 필요. What stands beside a name is no part of it: a class or a home (`1반 김철수`,
  `김철수(3반)`, `101호 김철수`) tells people of one name apart, a running number or a title
  (`3. 김철수`, `김철수님`) is left out. Lines under the list (`합계`, `계 (2명)`, `총 인원 2명`,
  `평균`, `이하 여백`) are skipped; the same name twice is reported.
- **Matching** (`matching::run`), on names normalized (NFC, full-width folded, lower case,
  only Hangul syllables, letters, digits and CJK kept):
  - *strong evidence*, in the who text and in the memo: equal to a name or depositor name; or a
    name (2+ letters) inside the text with only known words glued to it (`회비`, `맘`, `님`,
    `엄마`, `외`, another roster name …; digits, `3월`, `1반` and punctuation never glue, so
    `이영희3월` is 이영희, but `이수진` is not 이수; one-letter endings of given names are not
    glue words). Of names that overlap, those with only known words around them win (이서 and
    민이하 in `이서민이하`, not 이서민), then the longer one. A name that is also what someone
    else is called counts for both unless it stands alone: `서진맘` is a parent of 서진 or of
    김서진. A number counts whole: `101호` is not in `1101호`, nor `김민수1` in `김민수12` or
    `김민수1월`; and with 김민수1 and 김민수2 on the roster, `김민수 2월` may be either. A
    depositor name that is only a label, a glue word or a month (`어머니`, `회비`, `3월`) names
    nobody.
  - *weak evidence* (on unless `--no-fuzzy`, and only when nobody has strong evidence): the given
    name alone (`하은맘` → 이하은, with no letter right before it; two-letter surnames 남궁,
    황보, 제갈, 선우 …), a cut name (`남궁민` → 남궁민서; a text of 7 letters or more may have
    been cut anywhere, so `3월회비 김민` → 김민수, and 김민 too if there is one), a name one jamo
    away (3+ letters, `윤지후` → 윤지호); a name with unknown letters glued to it is a weak
    candidate too, as 이건 is in `이건모`.
  - *amount only*: nobody on the roster is named, and exactly one person still owes exactly this
    amount. The reason says whether there is no name (`현금입금`) or an unknown one (`홍길동`,
    who may be somebody's parent).
- **Verdicts.** 확실 when one person has strong evidence and the amount is up to the due, the
  due, or 2–12 times it; or several people do (two names, a depositor name two siblings share)
  and their dues add up to the amount (the deposit is split); or same-name people are told apart
  by one of their extra values in the text (`김민수3반`; a month, an amount or a word like `현금`
  and `회원` tells nobody apart); or the user decided. 확인 필요 with candidates, and a
  suggestion when exactly one choice fits: one weak candidate; the one same-name person whose due
  equals the amount; everyone, when one person's name is the others' depositor name and their
  dues add up; the one subset of the named people whose dues add up; `외N`, `N명` or `N인분`
  beside a name (the named person plus the unpaid people with the same surname whose dues make up
  the rest). A second name in doubt beside a clear one (`이영희 회비 김이`, which may be 김이수
  cut short) leaves the deposit 확인 필요 too. Pass 1 makes the sure pairs (so the order of the
  statement never matters); pass 2 looks for candidates against what pass 1 left owed. A deposit
  decided to be several people's gives each their due when it is all the dues together, or 2–12
  times that; any other amount fills what each still owes, in roster order, and the rest goes to
  the last. People without a due share equally.
- **Per person**: paid, status (냄, 덜 냄, 더 냄, 안 냄; 모름 for someone who paid but whose due
  cannot be read), the deposits it came from, the 확인 필요 deposits that name them, a note
  (`2번에 나눠 냈어요`, `60,000원 더 냈어요`).
- **Learned depositor names**: a decision whose who text did not name everyone chosen plainly
  teaches that text to each of them (`하은맘`, `윤지후`; `강도윤외1` to both), so that next month
  the same deposit is split between the same people. Bank labels (`현금입금`, `ATM`, `이자`,
  `국민은행`, `토스`) and glue-only texts are never learned. The roster copy (`--roster-out`)
  puts the names in its `입금자명` column (or a new one) and keeps every row where it was, titles
  and totals too, the cells merged down over rows, and what each cell showed: amounts stay
  numbers, and `010-1234-5678`, `00007` or a date is written as it looked. A list without a
  header gets one.

## CLI

```
depositmatch [선택] <거래내역> <명단>       pair the deposits; findings for 안 냄, 덜 냄, 더 냄, 확인 필요
depositmatch --inspect [--json] <거래내역> [<명단>]   the header rows and columns found
  --amount N                      the due of everyone without one
  --decide 행=명단행[+명단행...][,...]   decide 확인 필요 deposits (명단행 0 = unrelated)
  --no-fuzzy                      no given-name, cut-name or similar-name candidates
  --opts JSON                     the web page's options object (sheet, header row, columns)
  -o 결과.xlsx                    the result workbook (요약, 명단별, 입금별)
  --roster-out 명단.xlsx          the roster with the learned depositor names
  --json                          one line: input, ok, findings, then the page's whole result

exit status: 0 everybody paid exactly, every deposit and due was read and nothing waits for a
choice, 1 findings or a file that cannot be read, 2 usage error or missing file
```

An unreadable file (empty, encrypted, not a table, no deposit column) exits 1 with the error in
the `--json` line, as [CLI.md](../../CLI.md) says for a rejected input; the design draft had 2
there. Findings: `depositmatch/unread` (a row of the statement whose money is not counted), `due`
(a due that is no amount), `unpaid`, `short`, `over`, `check` (medium), and `unknown`, `repeated`
(rows counted once) and `no-dues` (the roster has no dues; all low, they do not make `ok` false).

```console
$ depositmatch --decide 13=11,14=12 -o 결과.xlsx --roster-out 명단2.xlsx 거래내역.xls 명단.xlsx
명단2.xlsx: 입금자명 2개를 더했어요
명단 22명: 냄 11, 덜 냄 1, 더 냄 1, 안 냄 9
입금 20건: 확실 12, 확인 필요 6, 모르는 입금 2, 관계없음 0
  10행 김민수: 안 냄 (낼 돈 50,000원)
  ...
  12행 2026-03-05 09:45:30 김민수 50,000원: 확인 필요 (후보 김민수(9행), 김민수(10행); 추천 김민수(10행); 입금자명이 이름(김민수)과 같아요; 같은 이름이 2명이에요(9행, 10행))
  ...
  25행 2026-03-12 13:30:00 홍길동 30,000원: 모르는 입금
```

## Library and WASM

```rust
let o = depositmatch::Options { amount: Some(30_000), ..Default::default() };
let run = depositmatch::run(&std::fs::read("거래내역.xls")?, &std::fs::read("명단.xlsx")?, &o)?;
for (d, out) in run.statement.deposits.iter().zip(&run.matched.outcomes) {
    println!("{} {} {}: {}", d.row, d.who, d.amount, out.verdict.ko());
}
std::fs::write("결과.xlsx", depositmatch::report::xlsx(&run)?)?;
```

The `wasm32` build exports `mem_alloc`, `mem_free` and `op_inspect`, `op_match`, `op_xlsx`,
`op_roster` with the workspace convention (input `[u32 LE statement length][statement][roster]`,
options one JSON object, result `[u32 LE JSON length][JSON][bytes]`); the reports are the same
JSON as `--json` after its `input`, `ok` and `findings`. Options:
`{"statement":{"sheet","header","columns":{"date","time","in","out","amount","kind","who","memo"}},
"roster":{"sheet","header","columns":{"name","amount","alias":[...]}}, "amount", "decide":[{"row","to":[...]}],
"fuzzy"}` (header rows 1-based, 0 = the roster has none; a column -1 or null = none). Only
`src/wasm.rs` has `unsafe`.

## How it is checked

`make verify.depositmatch` (no network, no LibreOffice):

```
designed month: 21 file pairs, 420 deposits and 462 people as expected
small months, the roster's header row: 126 as a careful person would say
small months, dues: 66 as a careful person would say
small months, the saved roster: 12 as a careful person would say
small months, the statement's columns: 26 as a careful person would say
small months, dates and times: 21 as a careful person would say
small months, deposits that cannot be read: 44 as a careful person would say
small months, money out and cancelled deposits: 38 as a careful person would say
small months, total rows: 19 as a careful person would say
small months, a row that is there twice: 5 as a careful person would say
small months, records of several lines: 11 as a careful person would say
small months, a name over several rows: 15 as a careful person would say
small months, the sender and the memo: 12 as a careful person would say
small months, digits next to a name: 41 as a careful person would say
small months, a class, a number or a title with a name: 82 as a careful person would say
small months, cut names and others paid for: 29 as a careful person would say
small months, texts that may name someone else too: 16 as a careful person would say
small months, an amount without a known name: 8 as a careful person would say
small months, a shared deposit: 9 as a careful person would say
small months, learned names: 20 as a careful person would say
small months, long memos: 60 KB of text in one cell in 0.04 s
decisions: 7 choices, 5 depositor names learned, next month 4 more deposits 확실
options: names-only roster, --amount, --no-fuzzy, columns by hand
errors: empty, zip, encrypted, no_columns, no_rows, sheet, input
randomized: 150 rosters, 5651 deposits, 0 wrong 확실; named 3626/3626 확실, weak hints offered 437/437; order-independent
randomized, names in names: 600 rosters, 8587 deposits, 0 wrong 확실; named 3682/3850 확실, weak hints offered 694/694; order-independent
depositmatch robustness: 8255 runs on mutated statements, rosters and options, no panic
command line: help, usage errors, findings, unreadable file, inspect, files, all clear
depositmatch timing: 20,000 deposits x 1,000 people in 0.68 s (JSON and workbook included); 40,000 in 1.43 s
depositmatch readers: openpyxl 3.1.5 read both workbooks as the report says (22 people, 20 deposits, 5 learned names)
depositmatch app: dist is fresh: depositmatch.html 1,479,817 B, depositmatch.artifact.html 1,479,631 B (WASM 1,076,676 B, budget 1,500,000 B)
app engine (dist/depositmatch.html WASM + glue in Node v22.24.0): 35 reports identical to the CLI, 4 files byte-identical; garbage refused
```

The fixtures (`research/depositmatch/make_fixtures.py`) render one month of a class's fees,
22 people and 23 transactions, each deposit written down with the verdict a careful person
would give, as seven statement files (`.xlsx` with title rows and date cells; the same saved by
LibreOffice as BIFF8 `.xls`; an HTML table in euc-kr named `.xls`; Excel 2003 XML; CP949 CSV
with `"30,000"`; a UTF-8 CSV with a signed amount, a kind column and separate date and time; a
UTF-16 TSV with `맡기신금액`/`찾으신금액` and `y/m/d` dates) and three rosters (`.xlsx` with a
title and a 합계 row, CP949 CSV, pasted TSV), plus a names-only list. The expected verdicts
and statuses are written from that list, never from the files. The month holds a split
payment, a guardian's name, siblings paying together, two people called 김민수, `하은맘`, a cut
and a misspelt name, `강도윤외1`, three months at once, an odd amount, a part payment, a cash
deposit with no name, a name with a letter glued on, two names in one text, a name only in
the memo, a stranger and the bank's interest.

The small months (`tests/small_months.rs`) are a statement and a roster of a few lines each.
Every test is about one way to put money under the wrong name or to lose it, and what a careful
person would say of the deposits and of the people on the list is written beside the lines.

The randomized check builds rosters of 5–64 people (same names, siblings sharing a depositor
name) and statements where every deposit's truth is known: plainly named (must be 확실 for
exactly those people), a weak hint (never 확실; the person must be among the candidates), a same
name without its tag (never 확실), a stranger (never 확실); then shuffles the statement and
requires the same outcome for every deposit. A second one, `names in names`, does the same with
rosters whose names stand in each other (이수, 이수진, 김이수; 김민수1, 김민수12; `101호`,
`1101호`; some with a class, a number or a title in the cell) and texts that can be taken for
someone else: `김민수1` and `2월회비`, `이건모`, `이수맘`, two people in one text or one in each
column, `외1`, a text cut off after two letters of a name. The named deposits that are not 확실
there are 확인 필요: the text can mean somebody else as well, as `김하수122월` can, or the amount
is not what that home owes.

`make verify-full.depositmatch` adds LibreOffice (both workbooks, every sheet exported "as
shown", must agree with the report), rebuilds the WASM and the pages, and runs
`apps/depositmatch/tests/e2e.mjs` in Chromium from `file://`, both editions: drop the bank's
HTML `.xls` and the roster, take the suggestion on every 확인 필요 card and mark one deposit
unrelated, and both downloads equal the CLI's files with the same `--decide`, byte for byte;
undo that one and give it to someone with "다른 사람…", roster copy = CLI; paste a roster as
text with a CP949 statement; the example; a statement and a roster with cells that are no
amounts, each named on the page; a 확실 deposit and a 모르는 입금 given to other people with
바꾸기, both downloads = CLI; `3만원` as everyone's due refused; 0 network requests, 0 console
errors.

## License

MIT OR Apache-2.0.
