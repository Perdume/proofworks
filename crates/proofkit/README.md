# proofkit

**Find input that different programs read differently.** One binary, no third-party code.

Two programs that read the same text do not always read the same thing:

- a browser sends `http://127.0.0.1:80\@example.com/` to `127.0.0.1`, while Python's `urllib` says the host is `example.com`;
- PHP and Node decode the base64 text `aGk=aGk=` to different bytes, and most other decoders reject it;
- `010` is ten for Go and Python and eight for C's `strtol`;
- `①②⑦.0.0.1` is not an IP address for Python or Go, and it is `127.0.0.1` for Node and for any browser that follows the URL Standard.

Each of these is how an allow-list, a signature check or a limit gets bypassed: one layer validates what it read, and the next layer acts on what *it* read. For a given value, proofkit shows **who reads what**, explains why it matters, and gives the one spelling every reader agrees on.

Files are input too. A `USER app` line inside a heredoc is an instruction to a Dockerfile scanner and plain text to `docker build`; `DB_PASS=p@ss#word` is nine characters for python-dotenv and four for Node. `proofkit scan` walks a repository and reports these with file and line.

> 한국어 요약: 같은 입력을 프로그램마다 다르게 읽는 지점을 찾아 주는 단일 바이너리입니다. 값 하나(URL, IP, 도메인, 쿠키, Content-Type, base64, 숫자, JSON, 쿼리 문자열, 컨테이너 이미지, 버전, 이메일 주소)를 넣으면 어떤 파서가 무엇으로 읽는지, 왜 위험한지, 모두가 똑같이 읽는 표기는 무엇인지 알려 줍니다. `proofkit scan`은 저장소의 파일(Dockerfile, `.env`, Terraform, TOML, JSON, CSV, git 설정)을 같은 방식으로 검사해 파일과 줄 번호로 알려 줍니다. `proofkit mcp`는 같은 검사를 MCP 서버로 제공해 Claude Code 같은 코딩 어시스턴트가 추측하지 않고 물어보게 하고, 같은 서버 하나가 devfacts 도구(git 무시 판정, CODEOWNERS, EditorConfig, robots.txt, cron, npm 범위, SPDX, Kubernetes 수량, 조합 테스트 표, lockfile 변경, CORS, 날짜 형식 문자열, 상대 URL 해석, 텍스트 길이, Python 의존성 줄)도 함께 제공합니다. 텍스트 속 비밀값(API 키, 토큰, 개인 키, 비밀번호)을 찾아 진짜 형식인지 문서 예시인지 체크섬으로 가려내고, 비밀값을 가린 텍스트를 돌려주는 도구도 같은 서버에 있습니다. 개발자용 도구 65개(globdiff, lockdiff, cronspec, ignorespec, corsguard, httpcache 등)도 `proofkit <도구>` 하위 명령으로 들어 있어, 이 바이너리 하나만 설치하면 됩니다. 외부 의존성은 없습니다.

## See it

A repository first. [`demo/`](demo) holds seven small files, each with something that two programs read two ways:

```console
$ proofkit scan demo
demo/.env:3  high  env/unquoted-hash
    DB_PASS: python, godotenv, compose, dotenvy read 9 characters; npm, node read 4
    characters
demo/.env:6  high  env/comment-after-empty
    API_KEY: python, npm, node, dotenvy read an empty value; godotenv, compose read 8
    characters
demo/.env:7  high  env/dollar
    PRICE: python, npm, node, compose read 4 characters; godotenv, dotenvy read an empty
    value
demo/.gitmodules:3  high  gitconfig/plaintext-password
    password in a URL, in plain text
demo/Dockerfile:1  high  dockerfile/runs-as-root
    the image runs as root: no USER instruction in the final stage (the USER text on
    line 4 is inside a heredoc and does not count)
demo/Dockerfile:4  high  dockerfile/heredoc-phantom-instruction
    `USER app` is heredoc text of the RUN at line 2 (shell, not an instruction); parsers
    without heredoc support read it as USER
demo/config.toml:2  medium  toml/big-integer
    integer beyond 2^53: JavaScript parsers that return numbers reject it by default
demo/config.toml:3  medium  toml/requires-1.1
    TOML 1.1 syntax: parsers that implement TOML 1.0 reject the whole document
demo/main.tf:3  medium  terraform/exponent-number
    Checkov's HCL parser (bc-python-hcl2 0.4.5) rejects the whole file, so its checks
    are skipped
demo/notes.csv:2  high  csv/bare-carriage-return
    carriage return outside a CRLF line break; against the RFC 4180 table: row 2 field 2
    is 17 characters instead of 18 characters for go
demo/orders.json:1  high  json/unsafe-integer
    an integer beyond the exact range of a 64-bit float: Python keeps every digit;
    JavaScript and Go (when decoding into float64 or interface{}) round to the nearest
    representable number

11 findings in 7 of 7 files checked: 8 high, 3 medium.
What a rule means: proofkit explain <rule>
```

Then single values:

```console
$ proofkit check url 'http://127.0.0.1:80\@example.com/'
DIVERGENT  url  http://127.0.0.1:80\@example.com/
Parsers do not agree on where this URL points.

  who reads what
    WHATWG (browsers, fetch, Node)   127.0.0.1 port 80
    Go net/url                       rejects (net/url: invalid userinfo)
    Python urllib.parse              example.com port 80 (userinfo)
    Python urllib3                   127.0.0.1 port 80
    Python requests connects to      127.0.0.1 port 80

  findings
    high    url/host-mismatch
            python urllib sees host example.com, WHATWG (browser/fetch) connects to
            127.0.0.1
    medium  url/backend-rejects
            go net/url rejects it, WHATWG accepts it

  what it means  (url/host-mismatch)
    A service that validates a URL with one parser and fetches it with another ends up
    checking one host and connecting to a different one. This is the mechanism behind
    many SSRF and open-redirect bypasses: the allow-list check passes, the request goes
    elsewhere. Validate and fetch with the same parser, or accept only URLs that every
    parser reads the same way.

  more: proofkit explain <rule>
```

```console
$ proofkit check base64 'aGk=aGk='
DIVERGENT  base64  aGk=aGk=
Decoders accept this string and return 2 different byte strings.

  who reads what
    "hi"  (5 of 25)
        node, node-base64url, ruby, perl, perl-url
    hex 68691a1a  (1 of 25)
        php
    rejects  (19 of 25)
        python, python-validate, python-urlsafe, go-std, go-std-strict, go-rawstd,
        go-rawstd-strict, go-url, go-url-strict, go-rawurl, go-rawurl-strict, node-atob,
        whatwg, java, java-url, java-mime, ruby-strict, ruby-urlsafe, php-strict

  findings
    high    base64/differential
            5 of 25 decoders read "hi"; 1 of 25 decoders read hex 68691a1a
    low     base64/padding-in-middle
            '=' at offset 3 is followed by more data
    low     base64/non-zero-unused-bits
            unused bits set in the symbol at offset 6 (non-canonical, RFC 4648 §3.5)

  what it means  (base64/differential)
    Two components that both decode this string successfully hold different data
    afterwards. A signature, token or checksum verified by one decoder does not cover
    what the other one uses.

  more: proofkit explain <rule>
```

The same question for the address a host string leads to, and for the cookies a server hands to the application:

```console
$ proofkit check ip 0177.0.0.1
DIVERGENT  ip  0177.0.0.1
Readers do not take the same address from this host string.

  who reads what
    Python ipaddress, Go netip (strict)   not an IP address
    WHATWG URL parser (browsers, Node)    reads 127.0.0.1
    glibc getaddrinfo (connect, curl)     dials 127.0.0.1
    musl getaddrinfo (Alpine)             dials 127.0.0.1
    musl getaddrinfo, 32-bit              dials 127.0.0.1
    glibc inet_aton, inet_addr            reads 127.0.0.1

  findings
    high    ip/legacy-form
            the C library dials 127.0.0.1; strict parsers say this is not an IP address
    low     ip/not-public
            127.0.0.1 is loopback, not a public address

  what it means  (ip/legacy-form)
    Octal or hexadecimal parts, fewer than four parts, or leading zeros: 0177.0.0.1,
    0x7f.1, 2130706433 and 127.1 are all 127.0.0.1 for getaddrinfo, and so for
    connect(), curl and requests. Python's ipaddress, Go's net.ParseIP and Rust's IpAddr
    parser reject these spellings, so a filter built on them concludes "not an IP
    address, so a host name, so allowed" and the connection goes to the address anyway.
    Canonicalize or reject legacy forms before any allow-list decision.

  more: proofkit explain <rule>

$ proofkit check ip '①②⑦.0.0.1'
DIVERGENT  ip  ①②⑦.0.0.1
Readers do not take the same address from this host string.

  who reads what
    Python ipaddress, Go netip (strict)   not an IP address
    WHATWG URL parser (browsers, Node)    reads 127.0.0.1
    glibc getaddrinfo (connect, curl)     asks DNS for the name
    musl getaddrinfo (Alpine)             asks DNS for the name
    musl getaddrinfo, 32-bit              asks DNS for the name
    glibc inet_aton, inet_addr            rejects

  findings
    high    ip/url-parser-address
            a WHATWG URL parser reads 127.0.0.1; the C library asks DNS for the name

  what it means  (ip/url-parser-address)
    Before it looks for an address, a parser that follows the WHATWG URL Standard
    (browsers, Node) percent-decodes the host, applies IDNA mapping (fullwidth and
    circled digits become ASCII digits) and drops one trailing dot. 127.0.0.1.,
    ①②⑦.0.0.1 and %31%32%37.0.0.1 are all 127.0.0.1 there. Code that reads the raw
    string with a strict IP parser, or hands it to getaddrinfo, sees a host name. A
    filter on one side and a fetch on the other then disagree about where the request
    goes. Decide on the host the URL parser returns, not on the text it was given.

$ proofkit check cookie 'sid="a;b"; x=1'
DIVERGENT  cookie  sid="a;b"; x=1
Server stacks do not hand the same cookies to the application.

  who reads what
    sid="a | x=1  (4 of 10)
        node-cookie-0.7, node-cookie-2, tomcat, rust-cookie
    sid=a;b | x=1  (2 of 10)
        python, werkzeug
    x=1  (1 of 10)
        go
    =b" | sid="a | x=1  (1 of 10)
        django
    b" (no value) | sid="a | x=1  (1 of 10)
        rack
    b"= | sid="a | x=1  (1 of 10)
        php

  findings
    high    cookie/hidden
            sid: cookie hidden from the application (go)
    high    cookie/hidden
            cookie hidden from the application (go, python, werkzeug, node-cookie-0.7,
            node-cookie-2, rack, tomcat, php, rust-cookie)
    high    cookie/value
            sid: application sees another value (python, werkzeug)
    high    cookie/phantom
            b": application sees a cookie the header does not carry (rack, php)

  what it means  (cookie/hidden)
    One layer sees the cookie and another does not: a WAF that never sees the payload,
    or a CSRF or session check that never sees the token. A request usually crosses
    several parsers (CDN or WAF, proxy, framework, a second service), and they have to
    agree for a check in one of them to mean anything.

  more: proofkit explain <rule>
```

Structured data and plain numbers have the same problem:

```console
$ echo '{"id": 9007199254740993}' | proofkit check json
DIVERGENT  json  {"id": 9007199254740993}
Go, Python and JavaScript do not read the same value from this document.

  findings
    high    json/unsafe-integer
            An integer beyond the exact range of a 64-bit float

  what it means  (json/unsafe-integer)
    Python keeps every digit; JavaScript and Go (when decoding into float64 or
    interface{}) round to the nearest representable number. Identifiers and amounts
    above 2^53 change value between services. Beyond about 1.8e308 there is no such
    number: Go returns an error and JavaScript reads Infinity, and Python in turn
    refuses an integer of more than 4,300 digits.

$ proofkit check int 010
DIVERGENT  int  010
Go, Python, JavaScript and C do not read this the same way.

  findings
    high    int/leading-zero-octal
            A leading zero before other digits

  what it means  (int/leading-zero-octal)
    C's strtol with base 0 and other base-detecting parsers read "010" as octal 8; Go's
    Atoi and Python's int() read decimal 10. The same text is two different numbers.

$ proofkit check version 1.2.3-1
DIVERGENT  version  1.2.3-1
Package ecosystems do not agree on what this version string means.

  who reads what
    SemVer 2.0.0 (node-semver)                     valid
    PEP 440 (Python packaging)                     valid
    Go modules (x/mod/semver, with its v prefix)   valid

  findings
    high    version/pep440-post-not-pre
            A pre-release in SemVer, a post-release in PEP 440

  what it means  (version/pep440-post-not-pre)
    For a version like 1.2.3-1, SemVer sorts it before 1.2.3 and PEP 440 sorts it after.
    "Is this newer than the fixed version?" has opposite answers in the two ecosystems.

$ proofkit check email 'alice@example.org)<bob@example.org>'
DIVERGENT  email  alice@example.org)<bob@example.org>
Some libraries accept this address and others reject it.

  who reads what
    local part "alice", domain "example.org"  (1 of 15)
        Python parseaddr before the CVE-2023-27043 fix
    not a Mailbox: character not allowed here (at byte 17)  (1 of 15)
        RFC 5321 (what SMTP carries)
    neither an addr-spec nor a mailbox  (1 of 15)
        RFC 5322 (a message header)
    not a valid email address  (1 of 15)
        HTML Standard
    rejects  (11 of 15)
        Python email.utils.parseaddr, Python email-validator, Django EmailValidator, Go
        net/mail, validator.js isEmail, PHP filter_var, PHP filter_var with
        FILTER_FLAG_EMAIL_UNICODE, Jakarta Mail InternetAddress, Jakarta Mail
        InternetAddress.validate(), Ruby URI::MailTo, Chromium <input type=email>

  findings
    medium  email/acceptance-diverges
            1 of 12 libraries accept it; rejected by Python, email-validator, Django,
            Go, validator.js, PHP, PHP with the Unicode flag, Jakarta Mail, Jakarta Mail
            validate(), Ruby, Chromium
    medium  email/comment
            a comment, which parsers drop, keep, or stop at (byte 17)
    medium  email/angle-bracket
            '<' or '>': a display-name form, not a bare address (byte 18)

  what it means  (email/acceptance-diverges)
    A form validator that accepts what the mail library refuses lets a sign-up through
    that can never be mailed; the reverse turns away an address that works. The
    libraries that parse headers (Python email.utils, Go net/mail, Jakarta Mail) also
    accept a display name, comments and angle brackets around an address, which
    validators refuse: a string that only they accept is a header field, not an address
    to store. Validate with the rule of the component that will use the address.

  more: proofkit explain <rule>
```

(That string is CVE-2023-27043: Python before the fix reads an address in text that is none.)

And when everybody agrees, it says so and exits 0:

```console
$ proofkit check url 'HTTPS://Example.COM:443/a'
OK  url  HTTPS://Example.COM:443/a
Browsers and the server-side parsers extract the same host and port.

  who reads what
    WHATWG (browsers, fetch, Node)   example.com port 443
    Go net/url                       Example.COM port 443
    Python urllib.parse              example.com port 443
    Python urllib3                   example.com port 443
    Python requests connects to      example.com port 443

  canonical form
    https://example.com/a
```

## Install

```sh
cargo install --git https://github.com/Perdume/proofworks proofkit
```

Rust 1.85 or newer. The build downloads nothing from crates.io: every dependency is a crate of this repository.

## Every developer tool of the workspace, as a subcommand

The workspace ships each engine with a command line of its own. proofkit compiles those command lines in, so this one binary runs all 65 of them: `proofkit <tool> [ARGS...]` takes the tool's own arguments and prints what the tool prints, with the tool's exit status.

```console
$ proofkit globdiff -d minimatch10,gitignore,fnmatch,gha '*.js' src/app.js
*.js  vs  src/app.js
  no     minimatch10   minimatch 10.2.6
  yes    gitignore     gitignore (git 2.56)
  yes    fnmatch       Python fnmatch.fnmatchcase
  no     gha           GitHub Actions filter
  => DIFFER
```

| group | tools |
|---|---|
| who reads input how | [`urlguard`](../urlguard), [`ipresolve`](../ipresolve), [`idnaguard`](../idnaguard), [`mimeguard`](../mimeguard), [`dataurlguard`](../dataurlguard), [`b64strict`](../b64strict), [`qsguard`](../qsguard), [`cookieguard`](../cookieguard), [`emailguard`](../emailguard), [`jsonguard`](../jsonguard), [`numguard`](../numguard), [`floatparse`](../floatparse), [`hexguard`](../hexguard), [`pctguard`](../pctguard), [`csvguard`](../csvguard), [`multiguard`](../multiguard), [`tarsync`](../tarsync) |
| repository and infrastructure files | [`ignorespec`](../ignorespec), [`globdiff`](../globdiff), [`codeowners`](../codeowners), [`gitconfig`](../gitconfig), [`ecfg`](../ecfg), [`dotenv-canon`](../dotenv-canon), [`tomlguard`](../tomlguard), [`yamlguard`](../yamlguard), [`dockerguard`](../dockerguard), [`composespec`](../composespec), [`hclguard`](../hclguard), [`ghaflow`](../ghaflow), [`cronspec`](../cronspec), [`k8sq`](../k8squantity), [`robotsguard`](../robotsguard), [`patchguard`](../patchguard), [`datefmt`](../datefmt) |
| packages and versions | [`lockdiff`](../lockdiff), [`semverreq`](../semverreq), [`verdiff`](../verdiff), [`wheeltags`](../wheeltags), [`spdx`](../spdx), [`purl`](../purl), [`imgref`](../imgref) |
| web and HTTP | [`corsguard`](../corsguard), [`httpcache`](../httpcache), [`uritemplate`](../uritemplate), [`uriref`](../uriref), [`sfield`](../sfield), [`httpdate`](../httpdate), [`ipcanon`](../ipcanon), [`punycode`](../punycode), [`jcs`](../jcs), [`jsonpatch`](../jsonpatch), [`cbor`](../cbor) |
| text, codecs and checksums | [`textmeasure`](../textmeasure), [`unorm`](../unorm), [`shlex`](../shlex), [`base32`](../base32), [`base85`](../base85), [`qprint`](../qprint), [`uucode`](../uucode), [`mimeword`](../mimeword), [`maildate`](../maildate), [`checksum`](../checksum), [`fnv`](../fnv), [`checkdigit`](../checkdigit) |
| test design | [`covarr`](../covarr) |

`proofkit list tools` prints them with a line each, and `proofkit <tool> --help` shows a tool's options. The only differences from the tool's own binary are the ones that name it: `--version` prints `proofkit <tool> 0.1.0`, and the help and the "Try ... --help" line of a usage error say `proofkit <tool>`. `make cli` checks every tool against its own binary. The standalone binaries remain, for scripts that call them by name.

## Scan a repository

`proofkit scan [PATH...]` checks files the way `check` checks a value. Without a path it checks the current directory. `proofkit scan --help` lists every option.

| kind | files | what it finds | readers |
|---|---|---|---|
| `dockerfile` | `Dockerfile`, `Dockerfile.*`, `*.dockerfile`, `Containerfile` | lines that `docker build` and a Dockerfile scanner read differently | BuildKit v0.35 against parsers without its heredoc, directive and Unicode rules; Checkov 3.4 is the recorded case |
| `env` | `.env`, `.env.*`, `*.env` | keys that loaders read as different values | python-dotenv 1.2, npm `dotenv` 18, Node.js 22 `--env-file`, godotenv 1.5, Docker Compose, dotenvy 0.15 |
| `terraform` | `*.tf`, `*.tfvars`, `*.hcl` | valid Terraform that IaC scanners cannot read, and so do not check | Terraform (hashicorp/hcl v2.25) against Checkov's parser, python-hcl2 8 and hcl-rs 0.20 |
| `toml` | `*.toml` | valid TOML that popular parsers reject or read differently | TOML 1.0 and 1.1 against 14 recorded parsers |
| `json` | `*.json` | numbers, strings, nesting and encodings that Go, Python and JavaScript read differently | Go `encoding/json`, Python `json`, JavaScript `JSON.parse` |
| `csv` | `*.csv` | CSV that readers split into different tables | Python `csv`, pandas 3.1, Go `encoding/csv`, Rust `csv` 1.3, papaparse 5.7, csv-parse 6.1, Ruby `csv` 3.2, PHP `fgetcsv` |
| `gitconfig` | `.gitmodules`, `.gitconfig`, `.lfsconfig`, `*.gitconfig` | git config that breaks git, or that git and other readers read differently | git 2.45 and later against git 2.44, libgit2, go-git, dulwich, GitPython and gix-config |

`--as KIND` reads a named file, or standard input (`-`), as a kind its name does not say: `git show HEAD:Dockerfile | proofkit scan --as dockerfile -`.

### One scale for every kind

| severity | meaning | by default |
|---|---|---|
| `high` | readers accept the file and read different things from it | fails the run |
| `medium` | some readers accept what others reject, or the file could not be compared (see below) | fails the run |
| `low` | a note: nothing modelled here reads the file two ways | hidden; `--notes` shows it |

A file that no reader accepts gets a note, not a failure: `scan` compares readers, it is not a syntax checker. What an image runs as is a note too (`dockerfile/runs-as-root`), until a scanner is shown another user than the one the image gets.

`--fail-on high` fails only on the first row, `--fail-on low` on all three. `--only KINDS` restricts the kinds, `--disable RULES` leaves rules out (`csv/*` for every rule of a kind), and the last line of the output says how many findings that removed.

### Which files

A directory is walked the way git sees it: every committed file, and every other file that `.gitignore` does not leave out (`.git/info/exclude` and your global excludes file count too). A committed file is checked even when an ignore pattern matches it, as in git itself, so a line added to `.gitignore` cannot hide a file from the scan. `.git` is never entered, symbolic links are not followed, and a directory with a `.git` of its own (a submodule) goes by its own rules.

- A file that you name is always checked.
- `--exclude PATTERN` leaves out more. The syntax is `.gitignore`'s, anchored at the directory you named; repeat the option for several patterns.
- `--no-ignore` reads everything except `.git`.

### Values stay out of the report

A `.env` file holds secrets, a CSV file holds data, and a report ends up in a build log. A finding names the key, the row and the lengths:

```console
$ proofkit scan --only env demo
demo/.env:3  high  env/unquoted-hash
    DB_PASS: python, godotenv, compose, dotenvy read 9 characters; npm, node read 4
    characters
demo/.env:6  high  env/comment-after-empty
    API_KEY: python, npm, node, dotenvy read an empty value; godotenv, compose read 8
    characters
demo/.env:7  high  env/dollar
    PRICE: python, npm, node, compose read 4 characters; godotenv, dotenvy read an empty
    value

3 findings in 1 of 1 file checked: 3 high.
What a rule means: proofkit explain <rule>

$ proofkit scan --only env --show-values demo
demo/.env:3  high  env/unquoted-hash
    DB_PASS is "p@ss#word" for python, godotenv, compose, dotenvy; "p@ss" for npm, node
demo/.env:6  high  env/comment-after-empty
    API_KEY is "" for python, npm, node, dotenvy; "# set me" for godotenv, compose
demo/.env:7  high  env/dollar
    PRICE is "$100" for python, npm, node, compose; "" for godotenv, dotenvy

3 findings in 1 of 1 file checked: 3 high.
What a rule means: proofkit explain <rule>
```

`--show-values` prints values from `.env`, CSV and JSON files. The password of a URL in a git config file is never printed.

### What cannot be compared is said

A file that readers may accept and an engine cannot take in is reported as medium `<kind>/not-checked`. It never passes as clean, so padding or nesting a file is not a way around the check:

- nested deeper than the engine reads: a TOML key of more than 64 dotted parts, `${...}` in a `.env` value more than 32 deep, Terraform beyond hclguard's limits;
- a `.env` file whose `$NAME` references fetch more than 1 MiB of values, or wrap a long text in so many `${NAME:-...}` that reading it level by level is more than that: a few hundred bytes can ask a loader for gigabytes, and the engine does not follow them there;
- text that is not UTF-8 in a `.env`, TOML or JSON file that is otherwise read (some readers refuse such a file, others replace the bytes); UTF-16 and UTF-32 in a JSON file have a rule of their own, below;
- a Dockerfile, `.env`, Terraform or git config file over 4 MiB that is found in a directory.

A value is treated the same way: `check json` ends in `NOT CHECKED`, not in `OK` or `REJECTED`, for a document that is not UTF-8 (see [the verdicts](#what-it-checks)).

JSON is read at any depth, in a file and as a value. A document deeper than Go, Python and JavaScript all read (9,998 levels) is one that some of them refuse, and gets a finding of its own, medium `json/deep-nesting`.

So does a JSON document that some readers decode first and others refuse. Python's `json` (given the bytes), `Response.json()` and Node's `require` drop a byte order mark, and Go and `JSON.parse` do not: medium `json/byte-order-mark`, and what follows the mark is compared as in any other document. JSON in UTF-16 or UTF-32, which Python's `json` alone recognises, is medium `json/utf16-or-utf32`.

Data is allowed to be large. A JSON, TOML or CSV file over 4 MiB, and a CSV file of more than 250,000 cells, is left alone when it is found in a directory and listed on the last line; name the file to check it anyway. A rule that fires thousands of times in one file is listed a hundred times and counted.

### In CI

| `--format` | output |
|---|---|
| `text` (default) | `path:line  severity  rule`, the message, and a last line with the totals |
| `json` (or `--json`) | one object per file, one per line: `path`, `kind`, `ok`, `findings` (each with `rule`, `severity`, `message` and, when known, `line`), and `omitted` (`rule`, `severity`, `count`) when a rule was cut at a hundred. Notes are always included. A file that was left alone has `skipped` instead of `ok`; a path that could not be read has `"ok": false` and `error` |
| `github` | workflow commands (`::error file=...,line=...`) that GitHub Actions shows as annotations on the changed lines |
| `sarif` | one SARIF 2.1.0 log for code scanning; files left alone and paths that could not be read are notifications of the run |

Exit status: `0` no finding at or above `--fail-on`, `1` at least one, `2` a usage error or a path that could not be read.

```yaml
# Annotations on the pull request
- run: proofkit scan --format github .

# Or findings in GitHub code scanning (the job needs `security-events: write`)
- run: proofkit scan --format sarif . > proofkit.sarif
  continue-on-error: true
- uses: github/codeql-action/upload-sarif@v4
  with:
    sarif_file: proofkit.sarif
    category: proofkit
```

A good first run is `proofkit scan --fail-on high`: it fails only where readers already read different things.

## Use it from a coding assistant (MCP)

`proofkit mcp` serves the same checks over the [Model Context Protocol](https://modelcontextprotocol.io), so that an assistant asks how parsers read something instead of answering from memory. The same server also answers what git, GitHub, EditorConfig, robots.txt readers, cron, npm, pip, Kubernetes, browsers, date libraries and text length limits do: it registers every tool of [devfacts](../devfacts) after its own, so one server is all an assistant needs. Two of its own tools answer a different question, whether a text carries a credential: see [Secrets in a text](#secrets-in-a-text).

```sh
claude mcp add proofkit -- proofkit mcp
```

That line is for Claude Code. For any other client the server is the command `proofkit` with the argument `mcp`, on standard input and output. In a project's `.mcp.json`:

```json
{ "mcpServers": { "proofkit": { "command": "proofkit", "args": ["mcp"] } } }
```

VS Code reads `.vscode/mcp.json`, with `"servers"` in place of `"mcpServers"` and `"type": "stdio"` in the entry.

| tool | what the assistant gets | the command it mirrors |
|---|---|---|
| `check_value` | who reads a value how, the findings, the spelling every reader agrees on | `proofkit check` |
| `scan_files` | findings by file and line, for files below the root | `proofkit scan` |
| `scan_text` | the same for text it is about to write, without the disk | `proofkit scan --as KIND -` |
| `canonical_form` | the canonical spelling of a value | `proofkit canon` |
| `explain_rule` | what a rule id means | `proofkit explain` |
| `find_secrets` | the credentials in a text, each with its place, its kind and whether its checksum says it is real | none: the [secretscan](../secretscan) engine |
| `mask_secrets` | the same text with its credentials replaced | none: the same engine |
| `quote_shell_words` | one POSIX shell command line that splits back into exactly the given words | `proofkit sh quote` |
| `split_shell_words` | the words a POSIX shell passes to the program for a command line, and those of each command when a line break makes it several | `proofkit sh split` |

The [devfacts tools](../devfacts/README.md#tools) follow: `gitignore_check` and `gitignore_whatif` (git's verdict for a path, and what a `.gitignore` edit would change), `codeowners_lookup`, `editorconfig_resolve`, `robots_check`, `cron_schedule`, `semver_check`, `license_check`, `k8s_quantity`, `test_matrix`, `lockfile_diff`, `cors_check`, `csp_check`, `http_cache_check`, `date_format`, `url_resolve`, `text_measure`, `python_requirement_check`, `wheel_compat`, `gitconfig_explain` (where a git setting comes from, why an `includeIf` does not apply, what `insteadOf` and the credential helpers do with a URL, why an alias fails), `compose_config` (the effective `docker compose config`, with the file and line behind each key) and `glob_match`. `proofkit mcp tools` lists every tool the server has.

`proofkit mcp call` runs one tool from the shell and prints what the assistant would get: a sentence, then the data.

```console
$ proofkit mcp call check_value '{"kind":"int","value":"010"}'
DIVERGENT: Go, Python, JavaScript and C do not read this the same way. Findings:
int/leading-zero-octal (high).
{
  "kind": "int",
  "ok": false,
  "verdict": "divergent",
  "summary": "Go, Python, JavaScript and C do not read this the same way.",
  "findings": [
    {
      "rule": "int/leading-zero-octal",
      "severity": "high",
      "message": "A leading zero before other digits",
      "detail": "C's strtol with base 0 and other base-detecting parsers read \"010\" as octal 8; Go's Atoi and Python's int() read decimal 10. The same text is two different numbers."
    }
  ],
  "readings": [],
  "canonical": null
}

$ proofkit mcp call scan_text '{"kind":"env","content":"DB_PASS=p@ss#word\n"}'
1 finding: 1 high.
{
  "kind": "env",
  "ok": false,
  "counts": {
    "high": 1,
    "medium": 0,
    "low": 0
  },
  "findings": [
    {
      "line": 1,
      "severity": "high",
      "rule": "env/unquoted-hash",
      "message": "DB_PASS: python, godotenv, compose, dotenvy read 9 characters; npm, node read 4 characters"
    }
  ]
}
```

### Secrets in a text

`find_secrets` and `mask_secrets` are for text that is about to leave the machine or enter a repository's history: a file before a commit, a log before it goes into an issue, an error message before it is pasted into a chat. The finding and the masking are the [secretscan](../secretscan) engine's, which looks for 22 kinds of credential (provider tokens and keys, private keys, JWTs, passwords in URLs, assignments and `Authorization` headers) and makes no network call.

What an assistant cannot do by reading is the part the engine computes. A GitHub or npm token ends in the CRC-32 of its thirty random characters; an age key carries a Bech32 checksum and a PGP block a CRC-24; an RSA or DSA private key holds numbers that must fit together. So every finding comes with a verdict:

| verdict | what it says | `mask_secrets` |
|---|---|---|
| `valid` | the checksum or the key's own arithmetic holds: the form of a real secret | replaces it |
| `unverifiable` | the form of a secret, with nothing in it that can be verified offline (a password in a URL, a Slack or Stripe key); to be treated as real | replaces it |
| `invalid` | a placeholder, a documented example, or a value whose checksum or structure is broken: not a secret | leaves it, unless `mask_invalid` is set |

A verdict is about the form. Nothing is sent anywhere, so none of them says whether a credential is still in use.

```console
$ proofkit mcp call find_secrets '{"text":"aws_access_key_id = AKIAIOSFODNN7EXAMPLE\nDATABASE_URL=postgres://app:s3cr3t-Pa55word@db.internal:5432/prod\n"}'
1 secret: 1 unverifiable (db_password at 2:29). Also 1 example or placeholder (invalid),
which is not a secret.
{
  "ok": false,
  "counts": {
    "valid": 0,
    "unverifiable": 1,
    "invalid": 1
  },
  "findings": [
    {
      "line": 1,
      "column": 21,
      "start": 20,
      "end": 40,
      "kind": "aws_key_id",
      "label": "AWS access key ID",
      "verdict": "invalid",
      "code": "example",
      "why": "a value printed in the provider's own documentation",
      "preview": "AKIA********MPLE"
    },
    {
      "line": 2,
      "column": 29,
      "start": 69,
      "end": 84,
      "kind": "db_password",
      "label": "password in a database URL",
      "verdict": "unverifiable",
      "code": "url",
      "why": "the password in the user information of a URL",
      "preview": "********"
    }
  ]
}

$ proofkit mcp call mask_secrets '{"text":"aws_access_key_id = AKIAIOSFODNN7EXAMPLE\nDATABASE_URL=postgres://app:s3cr3t-Pa55word@db.internal:5432/prod\n","mode":"token"}'
1 value masked: 1 unverifiable. 1 example or placeholder is left as written
(mask_invalid: true replaces them too).
{
  "masked": "aws_access_key_id = AKIAIOSFODNN7EXAMPLE\nDATABASE_URL=postgres://app:[DB_PASSWORD_1]@db.internal:5432/prod\n",
  "changed": true,
  "counts": {
    "valid": 0,
    "unverifiable": 1,
    "invalid": 0
  },
  "replaced": [
    {
      "line": 2,
      "column": 29,
      "start": 69,
      "end": 84,
      "kind": "db_password",
      "label": "password in a database URL",
      "verdict": "unverifiable",
      "code": "url",
      "why": "the password in the user information of a URL",
      "as": "[DB_PASSWORD_1]"
    }
  ],
  "left": 1
}
```

The first line of that text is the key AWS prints in its documentation, and the answer says so instead of raising an alarm. A token whose checksum holds comes back as `"verdict": "valid"` with the preview `ghp_********Ab12`: the public prefix and the last four characters, as the provider's own dashboard shows it. (No such token is written on this page, or anywhere in this repository; the tests make theirs when they run.)

`mask_secrets` has three modes. `partial`, the default, writes that preview and nothing of a password; `full` writes the kind, `[DB_PASSWORD]`; `token` adds a number, `[DB_PASSWORD_1]`, the same number wherever the same value stood, so a masked log still shows which lines share a credential. `only` narrows either tool to some kinds, and the answer then says that it looked for nothing else.

The text can be whatever a secret ends up in. A private key is the same key in the added lines of a diff, in quoted mail and in a log whose lines start with a time, a line number or the name a log tool gives them (`docker compose logs`, `kubectl logs --prefix`, `journalctl`), and a key that stops before its END line is hidden as far as it goes. `invalid` is a verdict on that string and not on what stands inside it: a token pasted between the lines of an example key block, or the value after a name such as `pypi-upload-token=`, is reported with the verdict it has alone.

Limits to keep in mind:

- The engine finds the forms it knows, and a secret in another form stays where it is: a clean answer says which kinds it covers, never that the text is safe. A token glued to a word before it (`tokenghp_…`) is one of the forms it does not find.
- What the engine takes for a placeholder or an example is `invalid`: listed in the answer, and left in the text unless `mask_invalid` is set. A real password that holds a word of documentation (`example`, `dummy`, `your-`) is taken for a placeholder, and a real key with a character changed in copying no longer passes its check. When a text must not carry even those, set `mask_invalid`.
- It finds what tools and people write by accident. It is no defence against someone who hides a secret on purpose (encoded, split across lines).
- To call either tool, the text has to be in the assistant's hands already; for files that the assistant should not read at all, run the check outside it.

### What the server can touch

- `scan_files` checks files below one directory, the root, and no others. The root is `--root DIR`; without it, the project directory that the client names (Claude Code sets `CLAUDE_PROJECT_DIR`); without that, the directory the server is started in. A path that leads out of the root is refused, whether it is absolute, goes through `..` or goes through a symbolic link. To walk the root as git sees it, the walk also reads git's ignore rules and index when the root is inside a repository; nothing of those is part of a result. `check_value`, `scan_text`, `canonical_form`, `explain_rule`, `find_secrets`, `mask_secrets`, `quote_shell_words` and `split_shell_words` read nothing but their arguments.
- The devfacts tools that read the project (`gitignore_check`, `gitignore_whatif`, `codeowners_lookup`, `editorconfig_resolve`, `diff_unique`, `robots_check`, `lockfile_diff`, `gitconfig_explain`, `compose_config`, `glob_match`) take paths below the same root unless a call names another in its `root` argument. A path that leads out of it is refused in the same way, or counts as missing (`compose_config`).
- Settings are read where git and editors keep them, and that can be outside the root. The two `gitignore` tools read git's configuration and ignore rules: the repository's, those in the home directory and `/etc/gitconfig`. `editorconfig_resolve` reads the `.editorconfig` files of the directories above, up to one that says `root = true`. `gitconfig_explain` reads every file git takes its configuration from (`/etc/gitconfig`, `~/.gitconfig`, the repository's, and the files these include), and its answer quotes the values asked for, with passwords and tokens masked.
- No tool writes a file or opens a connection. The one program a tool runs is `git`, read-only (no optional locks, no hooks), when `lockfile_diff` reads a lockfile at a revision. proofkit's own nine tools are declared read-only and idempotent; each devfacts tool declares its own hints.
- devfacts tools that write files (`patch_apply`) are not registered in this server, which only takes the devfacts tools declared read-only; use `devfacts mcp` for them.
- Values from `.env`, CSV and JSON files on disk are never part of a `scan_files` result, and the caller cannot ask for them. `scan_text` can quote values, from text that the caller sent.
- No result of `find_secrets` or `mask_secrets` carries a secret that was found. A finding has a masked preview; the numbered placeholders of `mask_secrets` come without the map that would turn them back into values, and there is no argument that asks for it.
- One call does a bounded amount of work: for `scan_files`, at most 10,000 files or 64 MiB, and a hundred findings listed unless `limit` says otherwise (the counts always cover every finding). A run that stops early says `"complete": false` and is not `ok`. `check_value` takes a value of at most 100,000 characters and lists at most ten findings of one rule; the rest are counted in `not_listed` and named in the summary. `find_secrets` and `mask_secrets` take a text of at most 1,048,576 characters; a longer one is refused, not cut. `split_shell_words` takes a line of at most 100,000 characters, and `quote_shell_words` at most 10,000 words of 100,000 characters in all.
- Arguments are checked against the tool's schema before anything runs; a call that does not fit comes back as an error that names the field, for the assistant to correct.

The protocol layer is [`mcpserve`](../mcpserve), a crate of this repository: MCP 2026-07-28 and, for older clients, the `initialize` handshake of 2024-11-05 to 2025-11-25, checked against the official schemas of each revision.

## What it checks

`proofkit check <kind> [VALUE...]`. `proofkit check --help` lists the readers behind each kind and an input to try.

| kind | the question | readers |
|---|---|---|
| `url` | which host and port does each parser extract? | WHATWG (browsers, `fetch`, Node), Go `net/url`, Python `urllib.parse`, urllib3, and where Python `requests` connects |
| `ip` | which address does a host string lead to? | Python `ipaddress` and Go `netip` (strict); the WHATWG URL host parser (browsers, Node); `getaddrinfo` and `inet_aton` of glibc and musl |
| `domain` | which ASCII domain does each IDNA standard produce? | UTS #46 (browsers), IDNA2008 (libidn2, curl, Python `idna`), IDNA2003 (Python's codec, Java) |
| `query` | which parameters does each parser see? | Go `net/url`, Python `parse_qs`, Node `URLSearchParams` |
| `cookie` | which cookies does each server stack hand to the application? | Go, Python, Django, Flask, Express, Rack, Tomcat, PHP, Rust `cookie` |
| `content-type` | which type and charset does each parser read? | browsers (WHATWG MIME Sniffing), Go `mime`, Python `email.message` |
| `data-url` | which type and body does each client decode? | browsers (WHATWG Fetch), Python `urllib`, PHP, axios, node-fetch, Rust `data-url` |
| `base64` | which bytes does each decoder return? | 25 decoder calls across Python, Go, Node, browsers, Java, Ruby, PHP and Perl |
| `hex` | which bytes does each decoder return? | Go `encoding/hex`, Python `bytes.fromhex`, Node `Buffer` |
| `percent` | what does each percent-decoder return? | Python `unquote`, JavaScript `decodeURIComponent`, Go `QueryUnescape` |
| `int` | which integer does each parser read? | Go `strconv`, Python `int()`, JavaScript `parseInt`/`Number`, C `strtol` |
| `float` | which number does each parser read? | Go `strconv.ParseFloat`, Python `float()`, JavaScript `Number`/`parseFloat`, C `strtod` |
| `json` | do parsers agree on the document's value? | Go `encoding/json`, Python `json`, JavaScript `JSON.parse` |
| `image` | how do container tools resolve the reference? | distribution, containerd, go-containerregistry |
| `version` | do package ecosystems agree on the version? | SemVer 2.0.0 (node-semver), PEP 440 (packaging), Go modules (a leading `v` is how Go writes versions, not a difference) |
| `email` | which mailbox does each library read in the address? | Python `email.utils` (before and after the fix of CVE-2023-27043) and `email-validator`, Django, Go `net/mail`, validator.js, PHP `filter_var`, Jakarta Mail, Ruby `URI::MailTo`, Chromium `<input type=email>`; beside them RFC 5321, RFC 5322 and the HTML Standard |

A check ends in one of four verdicts:

| verdict | meaning | exit status |
|---|---|---|
| `OK` | every reader accepts the value and reads the same thing | 0 |
| `DIVERGENT` | readers disagree: different values, or some accept what others reject | 1 |
| `REJECTED` | not valid input of this kind; there is nothing to disagree about | 1 |
| `NOT CHECKED` | readers may well accept the value, and it is beyond what the engine reads: nothing was compared, so nothing is claimed | 1 |

`NOT CHECKED` is the answer of `check json` to a document whose bytes are not UTF-8: Go reads it with U+FFFD in place of a wrong byte and Python refuses the bytes, so calling it invalid would be wrong, and calling it fine would make the encoding a way around the check. It is also the answer of `check email` to an address longer than 1,024 bytes, four times what SMTP carries: the libraries are not run on it. Like `REJECTED` it fails at every `--fail-on` level; `proofkit explain json/not-checked` has the measurements. A byte order mark is no reason for it, and neither is UTF-16 or UTF-32: some readers take the document and others refuse it, so it is `DIVERGENT`, with `json/byte-order-mark` or `json/utf16-or-utf32`. Nor is depth: a JSON document of any depth is compared, and one deeper than the 9,998 levels that Go, Python and JavaScript all read is `DIVERGENT` with `json/deep-nesting` (CPython 3.13 refuses it from 9,999 levels, Go from 10,001, Node reads it, and CPython 3.14 reads as deep as its stack goes).

Every finding has a stable rule id, and `proofkit explain <rule>` describes it:

```console
$ proofkit explain query/semicolon-separator
query/semicolon-separator  (high)
A ';' in the query string

  Go's net/url rejects the pair or the whole query; Python's parse_qs and Node's
  URLSearchParams keep ';' as part of a value. A proxy, cache or WAF in front and the
  application behind it then see different parameters (web-cache poisoning and
  filter-bypass class).
```

## The one spelling everybody agrees on

`proofkit canon <form> [TEXT]` prints the canonical spelling of a value, so text can be compared, signed, cached or de-duplicated safely.

```console
$ proofkit canon json '{"b": 1.0, "a": [1e2, "é"]}'
{"a":[100,"é"],"b":1}

$ proofkit canon url 'HTTP://EXAMPLE.com:80/a/../b'
http://example.com/b

$ proofkit canon ip 2001:0DB8:0:0:0:0:0:1
2001:db8::1

$ proofkit canon image nginx
docker.io/library/nginx:latest

$ proofkit canon email 'User.Name+tag@Example.COM'
User.Name+tag@example.com

$ proofkit canon email INFO@example.com
proofkit: email: libraries read different mailboxes of the same domain in this address (email/local-split)
```

| form | rule |
|---|---|
| `json` | RFC 8785 JSON Canonicalization Scheme |
| `url` | WHATWG URL serialization, as a browser's `location.href` |
| `ip` | RFC 5952 text for IPv6; strict dotted-quad IPv4 |
| `cidr` | address/prefix with the address in canonical text |
| `image` | container image reference as distribution resolves it |
| `email` | RFC 5321 Mailbox in its preferred form (a Dot-string local part where its value is one) with the domain in lowercase; given only for an address that the twelve libraries of `check email` all read as the same mailbox, and refused with the check's reason otherwise, also when one of them could not be compared (email-validator, for a domain with an `xn--` label). The local part keeps its case: RFC 5321 leaves it to the receiving host. |

## Strict codecs, checksums and shell words

Encoding matches the reference implementation byte for byte. Decoding accepts only the canonical spelling, so two different texts never decode to the same bytes; when a decoder refuses, `check` shows how the lenient ones would have read it.

```console
$ proofkit encode base64url 'hello?'
aGVsbG8_

$ proofkit decode base64url aGVsbG8_
hello?

$ proofkit decode base64 aGk
proofkit: base64: cannot decode: missing '=' padding at offset 3 (`proofkit check base64` shows how each decoder reads it)

$ proofkit hash crc32 123456789
cbf43926

$ proofkit sh quote rm -rf 'my file; reboot'
rm -rf 'my file; reboot'

$ proofkit sh quote -- PATH=/tmp printf '%s\n' -- =ls --json
'PATH=/tmp' printf '%s\n' -- '=ls' --json

$ proofkit sh split "git commit -m 'it works'"
git
commit
-m
it works
```

- Codecs: `base64`, `base64-nopad`, `base64url`, `base64url-pad`, `base32`, `base32hex`, `hex`, `ascii85`, `base85`, `percent`, `qp`, `uu`, `punycode`.
- Checksums: `crc32`, `crc32c`, `adler32`, `crc64-xz`, `fnv1-32`, `fnv1a-32`, `fnv1-64`, `fnv1a-64`, `fnv1-128`, `fnv1a-128`. These catch accidental corruption; none of them resists a deliberate collision.
- `sh split` reads quotes, backslashes, blanks and line breaks as a POSIX shell does: on 2,848 lines it finds the words that dash, bash, zsh, ksh93, mksh, busybox sh and yash all find. Python's `shlex.split` is close and not the same: in double quotes it keeps the backslash of `\$` and `` \` ``, a carriage return ends a word, a line break behind a backslash stays, and any other line break is one more blank. For a shell that one ends the command, so `rm -rf a`, a line break and `b` are two commands: `sh split` warns on standard error, and `--json` adds `commands`, the words of each. A carriage return is a character of the word also at the end of the input, where a file from Windows has one.
- `sh split` reads nothing else of the shell: variables, `$(...)`, `~`, globs, operators such as `;` and `|`, comments and `$'...'` stay as they are written.
- `sh quote` writes a line that sh (dash, busybox, yash), bash, zsh, ksh93 and mksh split back into exactly the words given, the first as the name of the command. Use it instead of string concatenation when a command line is built from parts you do not control. A word that holds a NUL character is refused: no argument of a program can hold one, and a shell drops it from the line or stops there.
- From the first word on, everything `sh quote` is given is a word (`--`, `--json` and `--help` too), as after `env` or `sudo`. Put `--` before the words whenever they come from somewhere else: `proofkit sh quote -- "$@"`.
- `sh quote` quotes as Python's `shlex.quote` does, and goes further in one respect. `shlex.quote` leaves a word bare when each of its characters is harmless, and some such words a shell still does not read as themselves: zsh puts the path of `ls` where `=ls` stands, every shell takes `A=b` in front of a command for an assignment and `if` for the start of a statement, and zsh runs `until x` as a loop that never ends. Which words these are was measured in seven shells (dash, bash, zsh, ksh93, mksh, busybox sh, yash) on 9,729 words, and exactly those are put in single quotes, where it matters: a word that starts with `=` anywhere, and an assignment (for ksh93 also `a.b=c`), a reserved word or a job (`%1`) when it is the first word. A first word that starts with `-` or `+` is put in quotes as well: a line of a script runs it either way, and `sh -c` takes a line that starts so for an option of the shell.
- Quotes do not help a first word that starts with `%` in bash, which looks for a job of that name all the same. `env` in front of it does: `env %1` runs a program called `%1` in every one of these shells.
- What `sh quote` leaves to the reading shell is its aliases. Quotes would switch an alias off, and mksh has `type`, `hash` and `local` from aliases alone, so a first word that is the name of an alias stays bare: mksh reads `r` as `fc -e -`, and any shell reads what its own startup files made an alias.

## In scripts and CI

- **Input.** The value is the argument, or standard input when the argument is missing or `-`. One trailing newline of standard input is dropped (`--raw` keeps it). `--lines` treats every line as a separate value. A value may start with a dash (`-5`); put `--` before one that starts with two.
- **Exit status.** `0` every reader agrees, `1` readers disagree or the input is rejected, `2` usage or I/O error.
- **Threshold.** `--fail-on low|medium|high` (default `medium`). Low findings on an `OK` verdict are notes and do not fail a run unless you ask for `--fail-on low`.
- **Errors.** `proofkit: <message>` on standard error; a usage error adds `Try 'proofkit --help'.`
- **JSON.** `--json` prints one object per value, one per line. Every object has `ok` (whether that value passed); input failures are objects too, with `error`.

```console
$ proofkit check int --json 010
{"input":"010","ok":false,"kind":"int","verdict":"divergent","summary":"Go, Python, JavaScript and C do not read this the same way.","findings":[{"rule":"int/leading-zero-octal","severity":"high","message":"A leading zero before other digits","detail":"C's strtol with base 0 and other base-detecting parsers read \"010\" as octal 8; Go's Atoi and Python's int() read decimal 10. The same text is two different numbers."}],"readings":[],"canonical":null}
```

Keys of a check result: `input`, `ok`, `kind`, `verdict` (`consistent`, `divergent`, `rejected`, `not-checked`), `summary`, `findings` (each with `rule`, `severity`, `message`, and `detail` when the rule is documented), `readings` (each with `reader`, `result`) and `canonical` (or `null`).

A report is something to read, however long the value is. A rule that fires on every byte of a value is listed ten times and counted: the text form says how many more findings the rule has, and the JSON form has `omitted` (each with `rule`, `severity`, `count`) after `findings` when anything was left out. The verdict, the exit status and the canonical form are those of the whole value.

`scan` has its own formats and options: see [In CI](#in-ci) above.

Hostile input is never echoed raw: control characters and direction overrides are shown as escapes.

## Why trust it

proofkit adds wording, not judgement. Every check is a thin adapter over an engine crate of this repository, and each engine is tested against the real programs it describes:

| kind | engine | compared with |
|---|---|---|
| `url` | [`urlguard`](../urlguard) | models of the WHATWG URL Standard, Go 1.24 `net/url`, CPython 3.13 `urllib.parse`, urllib3 2.8 and requests 2.34 |
| `ip` | [`ipresolve`](../ipresolve), [`ipcanon`](../ipcanon), [`urlguard`](../urlguard) | `getaddrinfo` and `inet_aton` of glibc 2.39 and musl 1.2 (64- and 32-bit); CPython `ipaddress` and Go `netip`; the URL parser of Node.js 22 |
| `domain` | [`idnaguard`](../idnaguard) | the official UTS #46 test file (IdnaTestV2, Unicode 18), plus IDNA2008 and IDNA2003 engines as libidn2, Python and Java apply them |
| `cookie` | [`cookieguard`](../cookieguard) | ten server stacks: Go 1.24, Python 3.13, Django 6.1, Werkzeug 3.1, npm `cookie` 0.7 and 2.0, Rack 3.2, Tomcat 11, PHP 8.3, Rust `cookie` 0.18 |
| `content-type` | [`mimeguard`](../mimeguard) | the web-platform-tests MIME suite, Go `mime.ParseMediaType` and Python `email.message` |
| `data-url` | [`dataurlguard`](../dataurlguard) | the WHATWG `data:` URL processor, CPython 3.13 `urllib`, PHP 8.3, axios 1.22, node-fetch 3.3 and the Rust `data-url` crate 0.3 |
| `base64` | [`b64strict`](../b64strict) | 25 decoder calls in CPython 3.13, Go 1.24, Node.js 22, OpenJDK 21, Ruby 3.3, PHP 8.3 and Perl 5.38, plus the WHATWG forgiving-base64 algorithm |
| `hex`, `percent`, `json`, `query` | [`hexguard`](../hexguard), [`pctguard`](../pctguard), [`jsonguard`](../jsonguard), [`qsguard`](../qsguard) | differential tests against Go, Python and Node |
| `int`, `float` | [`numguard`](../numguard), [`floatparse`](../floatparse) | differential tests against Go, Python, Node and C |
| `image` | [`imgref`](../imgref) | distribution, containerd and go-containerregistry |
| `version` | [`verdiff`](../verdiff) | node-semver, Python `packaging` and `golang.org/x/mod/semver` |
| `email` | [`emailguard`](../emailguard) | twelve library calls: CPython 3.13 `email.utils.parseaddr` (strict and not), email-validator 2.4, Django 6.1, Go 1.24 `net/mail`, validator.js 13.15, PHP 8.3 `filter_var` (with and without the Unicode flag), Jakarta Mail 2.1 (with and without `validate()`), Ruby 3.3 and Chromium 158, each model equal to the real library on 110,618 strings; the RFC 5321, RFC 5322 and HTML judgements against the ABNF of the texts |

The file kinds of `scan` are adapters of the same sort:

| kind | engine | compared with |
|---|---|---|
| `dockerfile` | [`dockerguard`](../dockerguard) | the parser of moby/buildkit v0.35, byte for byte; Checkov 3.4 for what a scanner sees |
| `env` | [`dotenv-canon`](../dotenv-canon) | python-dotenv, npm `dotenv`, Node.js `--env-file`, godotenv, Docker Compose and dotenvy, on a generated corpus of 91,364 files |
| `terraform` | [`hclguard`](../hclguard) | hashicorp/hcl v2.25 (what Terraform accepts); bc-python-hcl2 (Checkov), python-hcl2 and hcl-rs for what a scanner rejects |
| `toml` | [`tomlguard`](../tomlguard) | TOML 1.0.0 and 1.1.0, and 14 parsers recorded on valid documents |
| `json` | [`jsonguard`](../jsonguard) | Go, Python and Node |
| `csv` | [`csvguard`](../csvguard) | eight readers, each model checked against the real one |
| `gitconfig` | [`gitconfig`](../gitconfig) | git itself, and libgit2, go-git, dulwich, GitPython and gix-config |
| the walk | [`ignorespec`](../ignorespec) | `git check-ignore` for which paths are ignored; git's index for which are committed |

Each engine's README says how its corpus was produced and how to regenerate it.

proofkit's own gate (`make verify.proofkit`) adds these:

1. on tens of thousands of generated inputs, every verdict equals the judgement of the engine behind it; on generated files of every kind, every finding is the engine's (same rule, same line), and a file inside an engine's proven-portable profile has none;
2. hostile bytes never panic a check or a scan, every report is printable and valid JSON, every finding has an explanation, and every canonical form offered is itself read consistently and is its own canonical form;
3. files and values built to exhaust a parser (millions of levels of nesting, a hundred thousand parts in one key, a comment block that never ends) end in a report, on a stack of 1 MiB; an email address is run through the libraries up to 1,024 bytes, and at that length every address made of one or two repeated characters ends in a verdict on a stack of 512 KiB;
4. on generated `.env`, CSV, JSON and git config files that carry a marked value, no finding quotes it;
5. the reader of git's index lists exactly what `git ls-files` lists for index files that git wrote (format versions 2, 3 and 4, SHA-1 and SHA-256), refuses a split index, and takes no damaged file for a whole one ([`research/proofkit/git-index.sh`](../../research/proofkit/git-index.sh) records them and compares the whole walk with git in a live repository);
6. what proofkit derives itself is compared with records of the real readers: which words `sh quote` must quote although no character in them needs it, with dash 0.5, bash 5.2, zsh 5.9, ksh 93u+m, mksh R59, busybox 1.36 and yash 2.55, each given 9,729 words bare and quoted, as an argument and as the name of the command ([`tests/data/sh-bare-words.tsv`](tests/data/sh-bare-words.tsv), written by [`research/proofkit/sh-bare-words`](../../research/proofkit/sh-bare-words)); into which commands and words `sh split` divides a line, with the same seven shells on 2,848 lines ([`tests/data/sh-split.tsv`](tests/data/sh-split.tsv), written by [`research/proofkit/sh-split`](../../research/proofkit/sh-split)); what a URL parser makes of a host string in `check ip`, with Node.js 22 on 4,000 host strings ([`tests/data/whatwg-host.tsv`](tests/data/whatwg-host.tsv), written by [`research/proofkit/whatwg-host.mjs`](../../research/proofkit/whatwg-host.mjs)); and who accepts a JSON document at all (everybody, Python alone because of a `NaN` or `Infinity` where a value stands, everybody but Go because of a number beyond a float64, or nobody), with CPython 3.13, Go 1.24 and Node.js 22 on 4,000 documents, for `check json` and for `scan` ([`tests/data/json-accept.tsv`](tests/data/json-accept.tsv), written by [`research/proofkit/json-readers`](../../research/proofkit/json-readers));
7. the MCP server, started as a client starts it: both generations of the protocol, every way out of the root refused (absolute paths, `..`, symbolic links), the limits of one call, no value from a file on disk in a result; and in process, tens of thousands of tool calls with generated and hostile arguments, each answered with a result inside the tool's output schema and equal to what the command line says;
8. every console example in this README is run and compared byte for byte.

Outside the gate, [`research/proofkit/sarif-validate.py`](../../research/proofkit/sarif-validate.py) validates the SARIF output against the OASIS schema.

**On real projects.** `scan` was run over the published packages of 117 projects from PyPI, npm and crates.io (2,789 files of the kinds above, 16 seconds). At the default threshold no Dockerfile (98), TOML file (469) or Terraform file (5) fails. Three of 1,964 JSON files do, each for an integer beyond 2^53 or a lone surrogate that is really there. (That run is older than the rule `json/byte-order-mark`; a JSON file with such a mark counted as not valid, a note, and fails now.) So do 3 of 7 `.env` files and 1 of 5 git config files, all of them test fixtures (bat, environs), and 45 of 237 CSV files: most are fixtures written to be irregular (csvkit, agate, bat, papaparse), the rest are data in Latin-1 or with mixed line breaks. CSV is the least uniform of these formats; `--disable 'csv/*'` or `--exclude` is there for a repository where that is not news.

The whole build is `#![forbid(unsafe_code)]` and contains no third-party code.

### What it does not claim

- The engines describe the parser versions listed above. A newer release of a runtime can change behaviour.
- The URL parser row of `check ip` follows the URL Standard and UTS #46 as of December 2026. Node.js 22 is behind that text in two corners of `xn--` label handling; the row says so where it applies, and addresses are not affected.
- `url`, `ip`, `domain`, `query`, `cookie`, `content-type`, `data-url`, `base64` and `version` run a model of each reader and print what each one returns. `hex`, `percent`, `int`, `float`, `json` and `image` report behaviours measured for the listed parsers as findings; they do not print a per-reader table yet.
- `version` compares which ecosystems accept the string and flags the reinterpretations listed under `proofkit list rules`. It does not compare the full ordering of two versions across ecosystems.
- An `OK` verdict means the listed readers agree. It says nothing about a parser that is not listed.
- `scan` compares the readers listed for each kind. A file with no findings is read alike by those; it is not thereby valid, safe or well written. `scan` is not a syntax checker, a secret scanner or a policy linter.
- A file kind is recognised by its name. YAML, Compose files, Kubernetes manifests and `package.json` semantics are not checked; `*.json` is checked as JSON whatever it describes, and a `.json` file with comments (`tsconfig.json`) is read as JSONC with a note.
- For a file that is not valid for its main reader (TOML that is not TOML 1.1, a git config that git refuses, a Dockerfile that `docker build` stops at), `scan` reports a note and compares nothing. A lenient reader that accepts such a file is outside the model.
- CSV is compared as comma-separated text against the RFC 4180 reading. A file that another character splits into a regular table gets a note and no comparison.
- The MCP server gives an assistant the answers of the command line; it does not decide what the assistant does with them. Findings quote names from the files they are about (a key, an instruction), so text from a file can reach the assistant's context, as with any tool that reads files.
- The walk takes ignore rules and the list of committed files from the repository on disk. With a split index, or an index version other than 2 to 4, it says so on standard error and falls back to ignore rules alone. Case-insensitive matching of committed paths (`core.ignoreCase`) is not applied.

## Roadmap

- `proofkit check http`: a whole request (URL, `Host`, cookies, `Content-Type`, query, body) checked in one go, on the command line and as an MCP tool.
- A browser playground built from the same library.
