# Findings: where Googlebot and Python's robotparser read the same robots.txt differently

Observed with google/robotstxt at commit 22b355f (the parser Googlebot uses, built with cmake)
and CPython's `urllib.robotparser` in 3.12.13, 3.13.13, 3.13.18, 3.14.4 and 3.14.6. Every file
below except R20 is a case of the committed corpus (`research/robotsguard/gen_cases.py`), so
`make verify-full` runs the real parsers on it and checks the models against them; `robotsguard
check FILE URL` prints the same table from the models. The crawler is `Googlebot` unless a row
says otherwise. Files are written as `printf` strings.

Most of these behaviours are documented somewhere: in RFC 9309, in Google's documentation or in
the CPython source. What is new here is having them side by side, as executable models that
match the real parsers on 4,101 files and 27,576 queries (about 220,000 more in `verify-full`),
and a lint that points at the lines where they part.

## The group a crawler obeys

| # | file | URL | Google | Python |
|---|---|---|---|---|
| R1 | `\xef\xbb\xbfUser-agent: *\nDisallow: /\n` (UTF-8 byte order mark) | `/x` | disallowed: Google skips the BOM | allowed in every release: the BOM stays part of the key, so line 1 is not `User-agent` and the rules belong to no group |
| R2 | `User-agent: *\n\nDisallow: /\n` (blank line inside a group) | `/x` | disallowed | allowed before 3.13.14 (a blank line ends the group); disallowed from 3.13.14 |
| R3 | `User-agent: bot\nDisallow: /\n` | `/x` | allowed: `bot` is not `Googlebot` | disallowed in every release: Python applies a group when its name is part of the crawler's name |
| R4 | `User-agent: Googlebot\nDisallow: /a\n\nUser-agent: Googlebot-News\nDisallow: /b\n`, crawler `Googlebot-News` | `/b` | disallowed: the `Googlebot-News` group | allowed before 3.13.14, which takes the first group whose name is part of the crawler's (`Googlebot`); disallowed from 3.13.14, which looks for an exact name first |
| R5 | `User-agent:\nDisallow: /\n` (empty name) | `/x` | allowed | disallowed in every release: the empty name is part of every name |
| R6 | `User-agent: Googlebot/2.1\nDisallow: /\n` | `/x` | disallowed: Google keeps the name up to the first character outside `[A-Za-z_-]` | allowed in every release: Python looks for `googlebot/2.1` in `googlebot` |
| R7 | `User-agent: * Disallow: /\n` (U+2028 LINE SEPARATOR, as UTF-8) | `/x` | allowed: one line, whose agent is not `*` | disallowed: Python's `splitlines()` also splits on U+2028, U+2029, U+0085, `\v`, `\f` and `\x1c`–`\x1e` |

## The rule that decides

| # | file | URL | Google | Python |
|---|---|---|---|---|
| R8 | `User-agent: *\nDisallow: /\nAllow: /public\n` | `/public/x` | allowed: longest match | disallowed before 3.13.14 (first match); allowed from 3.13.14 |
| R9 | `User-agent: *\nAllow: /a\nDisallow: /a/b\n` | `/a/b/c` | disallowed | allowed before 3.13.14; disallowed from 3.13.14 |
| R10 | `User-agent: *\nDisallow:\nDisallow: /x\n` | `/x` | disallowed: the empty Disallow is ignored | allowed before 3.13.14, which reads an empty Disallow as "allow everything" and stops at the first match; disallowed from 3.13.14 |
| R11 | `User-agent: *\nDisallow: /private/\nAllow: /*.html\n` | `/private/a.html` | disallowed: `/private/` (9 bytes) is longer than `/*.html` (7) | disallowed before 3.13.14 (`*` is literal); **allowed** from 3.13.14, which ranks a wildcard rule by the length of the URL it matched (16) |
| R12 | `User-agent: *\nDisallow: /dir/\nAllow: /dir/index.html\n` | `/dir/` | allowed: Google treats `Allow: …/index.htm(l)` as also allowing the directory | disallowed in every release |
| R13 | `User-agent: *\nDisallow: /\n` | `/robots.txt` | disallowed | disallowed before 3.13.14; allowed from 3.13.14, which always allows `/robots.txt` |
| R14 | `User-agent: *\nDisallow: /page$\n` | `/page#top` | disallowed: the library compares the path without the fragment | allowed in every release: Python keeps the fragment, so `$` does not match |

RFC 9309 §2.2.2 says the most specific match is "the match that has the most octets". R11 is the
case where Google reads that as the rule's octets and CPython 3.13.14+ (gh-138907) as the URL's.
R8 is the shape of the common `Disallow: /wp-admin/` followed by `Allow:
/wp-admin/admin-ajax.php`: Python before 3.13.14 never reaches the Allow, so it disallows
`/wp-admin/admin-ajax.php`, which Google allows. Putting the longer rule first makes every reader
agree.

## Keys, values and encodings

| # | file | URL | Google | Python |
|---|---|---|---|---|
| R15 | `User-agent: *\nDissallow: /\n` (also `Disalow`, `Diasllow`, `Useragent`, `User agent`, `Site-map`, ...) | `/x` | disallowed: Google accepts these typos | allowed in every release |
| R16 | `User-agent: *\nDisallow /\n` (no colon) | `/x` | disallowed: Google accepts a missing colon | allowed in every release |
| R17 | `User-agent: *\nDisallow: /%%7Ea\n` | `/~a` | allowed: Google compares bytes, and `%7E` is not `~` | disallowed: Python decodes both sides (also `%2F` against `/`, `%61` against `a`) |
| R18 | `User-agent: *\nDisallow: /b%%c3%%a4\n` | `/bä` (not escaped) | allowed: the library does not escape the URL (Googlebot sends it escaped) | disallowed |
| R19 | `User-agent: *\nDisallow: /caf\xe9\n` (Latin-1, not UTF-8) | `/x` | allowed | 3.12 (and 3.13.0–3.13.7, 3.14.0): `read()` raises `UnicodeDecodeError`; later releases read the file |
| R20 | 600,000 bytes with a `Disallow: /secret` after the first 500 KiB | `/secret` | Googlebot ignores everything after 512,000 bytes (its documented limit; the library has none, `--no-size-limit`) | Python reads the whole file |

## Files that Python cannot read

`RobotFileParser.read()` raises instead of reading these files. A crawler that does not catch
the exception stops; one that does is left with a parser that disallows everything
(`can_fetch` returns False until a read succeeds).

| # | file | releases that raise |
|---|---|---|
| R21 | `User-agent: *\nCrawl-delay: \xc2\xb2\n` (superscript two; also other non-ASCII digits, in `Request-rate` too) | 3.12, 3.13.0–3.13.14, 3.14.0–3.14.6: `str.isdigit()` accepts `²`, `int()` does not. 3.13.15 checks `isdecimal()` instead and reads the file |
| R22 | `User-agent: *\nCrawl-delay: ` followed by 4,301 digits | every release: `int()` refuses strings of more than 4,300 digits (4,300 are read) |
| R23 | `User-agent: *\nAllow: /\nDisallow: //[x]/\nDisallow: /y\n` (a rule path that `urlparse` rejects) | 3.12 (and 3.13.0–3.13.7, 3.14.0) |

Google reads all of these files. R21 is already fixed upstream on the 3.13 branch; these rows
are here so that a site can avoid them, not as new defects.

## Reproducing

```
printf 'User-agent: *\nDisallow: /private/\nAllow: /*.html\n' > r11.txt
robotsguard check r11.txt /private/a.html
robotsguard lint r11.txt
```

`robotsguard lint` reports every row above with an id, except R13, R14 and R18, which depend on
the URL rather than the file.
