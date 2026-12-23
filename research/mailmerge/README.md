# mailmerge research

Fixture generator, oracle and sources for [`crates/mailmerge`](../../crates/mailmerge) and
the page [`apps/mailmerge`](../../apps/mailmerge).

## Files

| file | what |
|---|---|
| [`make_fixtures.py`](make_fixtures.py) | writes `crates/mailmerge/tests/data`: seven lists (an `.xlsx` with a hidden first sheet, a title and a blank row above the header, amounts and dates formatted; a CP949 CSV; UTF-16LE tab text with BOM; a UTF-8 BOM CSV for e-mail; an HTML table in CP949 saved as `.xls`; long notices; particles after numbers, dates, times, Latin words, Hanja, brackets and quotes), each with `opts.json`, and the expected messages (`expect.tsv`) and findings (`expect.json`) computed by its own implementation of the rules. `make verify-full.mailmerge` checks that it reproduces the committed bundle byte for byte (openpyxl 3.1.5; fixed timestamps). |
| [`open_outputs.py`](open_outputs.py) | the verify-full oracle: the CLI writes every scenario's `.xlsx` and CSV; openpyxl, LibreOffice (headless, the sheet as shown) and Python's `csv` read them back and must give `expect.tsv`; byte counts are compared with Python's `cp949` codec. |

The expected values do not come from running mailmerge. The generator reads numbers in
Sino-Korean by four-digit groups (만 억 조 경) to find the last sound, tells dates and times by
patterns, takes a syllable's final consonant from its code point, counts bytes and tells CP949 from KS X 1001 with Python's
`cp949` and `euc_kr` codecs (`똠` is 2 bytes in the first and an 8-byte jamo sequence in the
second), and checks addresses with the WHATWG pattern. The Rust unit tests separately compare
every Hangul syllable with all 14 particle pairs against `hangulkit::josa_pick`, and the
numbers 1 to 120,000 and multiples of powers of ten up to 99·10^15 against `hangulkit::number_to_hangul`.

## Sources

The byte rules come from the Korean SMS gateways' API documentation (also summarized in
[`skills/text-length-limits`](../../skills/text-length-limits/SKILL.md#korean-limits)):

- NAVER Cloud Platform SENS, SMS send API: <https://api.ncloud-docs.com/docs/sens-sms-send>.
  SMS up to 90 bytes, LMS/MMS up to 2,000 bytes, subject up to 40 bytes; the content is
  counted in EUC-KR (Hangul 2 bytes, ASCII 1); emoji the gateway does not support make the
  send fail; a message past the limit is cut.
- NHN Cloud Notification SMS API guide: <https://docs.nhncloud.com/en/Notification/SMS/en/api-guide/>.
  The same limits and EUC-KR counting.

Neither page says whether "EUC-KR" means strict KS X 1001 or CP949 (Windows' extension that
holds all 11,172 syllables), so syllables outside KS X 1001 are a medium finding ("일부
휴대폰에서 ?로 보일 수 있어요"), not a failure, and the byte count uses CP949, where every
non-ASCII character is 2 bytes. Characters neither holds (emoji, no-break space, en dash,
zero-width space) are high: the send fails or shows `?`. Grouped emoji (ZWJ sequences, flags,
skin tones, keycaps) are reported as one picture each.

Phone number ranges follow the Korean numbering plan as carriers and bulk-SMS services
validate it: mobile 010 (11 digits) and the older 011/016/017/018/019 (10 or 11), area codes
02 and 031–064, 070 internet phones, 050x personal numbers, and the 15xx/16xx/18xx company
numbers (8 digits), which cannot receive texts. Excel drops the leading 0 of a number typed
as `01012345678`, leaving ten digits that start with `10`; the engine reads those back as
010 and says so.

## Not done

- No old binary `.xls` (BIFF8) fixture: LibreOffice writes one with the time of conversion
  inside, so it would not regenerate byte for byte; `xlslegacy` carries its own BIFF corpus
  and the HTML-table `.xls` path is covered here.
- Kakao notification talk (알림톡) templates and their own limits are not modelled.
