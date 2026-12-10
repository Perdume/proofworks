# secretscan

Offline finder and masker for API keys, tokens, private keys and passwords in
logs, configuration files and error messages. It tells a real-format secret
from a documentation example or an edited copy with the checks each format
allows (checksums, key arithmetic, binary structure), and never calls a
provider's API. `#![no_std]` (needs only `alloc`), `#![forbid(unsafe_code)]`,
builds for `wasm32-unknown-unknown`, **zero external dependencies**, linear
time. It is the engine of [secretmask](../secretmask).

```rust
use secretscan::{mask, restore, scan, Mode, Options, Verdict};

let log = "connect failed: postgres://app:s3cr3t-Pa55word@db.internal:5432/prod\n";
let found = scan(log, &Options::default());
assert_eq!(found[0].kind.id(), "db_password");
assert_eq!(found[0].verdict, Verdict::Unverifiable);

let partial = mask(log, &found, Mode::Partial);
assert_eq!(partial.text, "connect failed: postgres://app:********@db.internal:5432/prod\n");

let tokens = mask(log, &found, Mode::Token);
assert_eq!(tokens.text, "connect failed: postgres://app:[DB_PASSWORD_1]@db.internal:5432/prod\n");
assert_eq!(restore(&tokens.text, &tokens.map).text, log);
```

## Verdicts

| verdict | meaning | masked by default |
|---|---|---|
| `Valid` | the format's own check holds: a checksum matches, the key's numbers fit together, the Bech32/CRC-24 checksum is right | yes |
| `Unverifiable` | the shape is right but the format has nothing to check offline (most providers), the key is encrypted, the token is cut off, or it is one character away from a valid one | yes |
| `Invalid` | the check fails, or it is a placeholder or a documented example (`xxxx…`, `****`, `your-api-key`, `…EXAMPLE`, the Stripe docs key, the jwt.io sample), a password that is a docs word or a published default (`password`, `secret`, `changeme`, `guest`, `changeit`, …), or a URL password equal to its user name (`postgres:postgres`) | no (`MaskOptions::mask_invalid`) |

A GitHub or npm token whose checksum fails but would hold after changing one
character is `Unverifiable` (`one-edit`), not `Invalid`: a real token with a
typo is as good as leaked, since anyone can repair it in 30 × 61 tries. The
repair is found in 30 steps, not 1,830: CRC-32 is linear, so changing byte `k`
by `d` moves the CRC by `Z^(29-k)·T[d]`, and undoing one zero-byte step at a
time from the syndrome `crc(body) xor checksum` shows whether some `d` fits at
each position (`src/check.rs`, `crc62_check`). 0 of 220,000 random look-alikes
were one edit away by chance.

`Invalid` is a verdict on that string, not on what stands inside it. A key
block that does not parse, the shape of a JWT that does not decode and a name
that starts like a token's prefix (`pypi-upload-token=…`, a path with
`/pypi-simple/`) are all Invalid, and each can hold a real secret: a token
pasted between a BEGIN and an END line, the value after the name. A secret
that begins inside an Invalid finding is reported with the span, kind and
verdict it has alone, and the Invalid finding is reported only where nothing
was found in it. A finding that begins where the Invalid one begins is the
same string under another name (`GITHUB_TOKEN=<documented example>`) and
stays behind it, so a documented example is still one Invalid finding.

## Formats

A new prefix for an existing provider is one entry in that provider's prefix
list in `src/tokens.rs` (and, for a nicer preview, in `PREFIXES` in
`src/mask.rs`).

| kind id | what | offline check | verdict when it holds | reference |
|---|---|---|---|---|
| `github` | `ghp_` `gho_` `ghu_` `ghr_` + 30 random + 6 checksum | CRC-32 of the 30 characters, base62, left-padded with `0` | Valid | [GitHub token formats](https://github.blog/engineering/platform-security/behind-githubs-new-authentication-token-formats/) |
| `github` | `ghs_<app id>_<JWT>` (installation tokens since 2026-04-27) | JWT header and payload parse | Unverifiable | [notice](https://github.blog/changelog/2026-04-24-notice-about-upcoming-new-format-for-github-app-installation-tokens/), [rollout](https://github.blog/changelog/2026-10-02-stateless-github-app-installation-tokens-rolled-out/) |
| `github` | legacy `ghs_` + 36 (issued until 2026-11-30) | CRC-32 as above | Valid | same |
| `github` | `github_pat_` 22 + `_` + 59 | none published | Unverifiable | [fine-grained tokens](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/managing-your-personal-access-tokens) |
| `npm` | `npm_` + 30 + 6 | CRC-32, base62 (same scheme as GitHub) | Valid | [npm token format](https://github.blog/security/announcing-npms-new-access-token-format/), [changelog](https://github.blog/changelog/2021-09-23-npm-has-a-new-access-token-format) |
| `pypi` | `pypi-` + base64url macaroon | macaroon v2 binary parses to the end (location, identifier, caveats, 32-byte signature); the HMAC needs PyPI's key | Unverifiable | [warehouse token scanning](https://warehouse.pypa.io/development/token-scanning.html), [pypitoken](https://pypitoken.readthedocs.io/en/stable/discussions.html) |
| `gitlab` | `glpat-` `gldt-` `glrt-` `glptt-` `glcbt-` `glimt-` `gloas-` `glsoat-` `glft-` `glagent-` `glffct-` `glwt-` | none | Unverifiable | [GitLab token overview](https://docs.gitlab.com/security/tokens/) |
| `slack` | `xoxb-` `xoxp-` `xoxa-` `xoxr-` `xoxs-` `xoxo-` `xoxe-` `xoxc-` `xoxd-` `xapp-` `xwfp-`, `xoxe.xoxp-` `xoxe.xoxb-` `xoxe.xapp-` | needs a digit group | Unverifiable | [Slack tokens](https://docs.slack.dev/authentication/tokens) |
| `slack_webhook` | `https://hooks.slack.com/services/…`, `/workflows/`, `/triggers/` | none | Unverifiable | [incoming webhooks](https://docs.slack.dev/messaging/sending-messages-using-incoming-webhooks) |
| `stripe` | `sk_live_` `rk_live_` `sk_test_` `rk_test_` `sk_org_` `whsec_` | none; the docs sample key is Invalid | Unverifiable | [Stripe API keys](https://docs.stripe.com/keys) |
| `openai` | `sk-proj-` `sk-svcacct-` `sk-admin-` `sk-None-` (`T3BlbkFJ` marker noted) | none | Unverifiable | [OpenAI authentication](https://platform.openai.com/docs/api-reference/authentication) |
| `anthropic` | `sk-ant-` | none | Unverifiable | [Claude API keys](https://docs.claude.com/en/api/overview) |
| `api_key` | `sk-or-v1-` + 64 (OpenRouter), other `sk-` + 32-256 alphanumerics with a digit and a letter | none | Unverifiable | [OpenRouter authentication](https://openrouter.ai/docs/api-reference/authentication) |
| `google` | `AIza` + 35, `GOCSPX-` client secrets | length | Unverifiable | [Google API keys](https://cloud.google.com/docs/authentication/api-keys) |
| `aws_key_id` | `AKIA` `ASIA` `ABIA` `ACCA` + 16 | length; `…EXAMPLE` is Invalid | Unverifiable | [IAM identifiers](https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_identifiers.html) |
| `aws_secret` | 40 characters of mixed case within 320 bytes after a key ID, or under an `aws_secret_access_key` name | none; `…EXAMPLEKEY` is Invalid | Unverifiable | same |
| `huggingface` | `hf_` + 30-64 | none | Unverifiable | [User access tokens](https://huggingface.co/docs/hub/security-tokens) |
| `sendgrid` | `SG.` + 22 + `.` + 43 | length and the dot | Unverifiable | [SendGrid API keys](https://www.twilio.com/docs/sendgrid/ui/account-and-settings/api-keys) |
| `age` | `AGE-SECRET-KEY-1` + 58 | Bech32 checksum (BIP-173), 32-byte payload, zero padding bits | Valid | [age spec](https://github.com/C2SP/C2SP/blob/main/age.md), [BIP-173](https://github.com/bitcoin/bips/blob/master/bip-0173.mediawiki) |
| `jwt` | `eyJ…` header.payload.signature, JWE with 5 parts | header is a JSON object with `alg`, payload a JSON object, signature base64url; empty signature only with `alg: none` | Unverifiable | [RFC 7519](https://www.rfc-editor.org/rfc/rfc7519), [RFC 7515](https://www.rfc-editor.org/rfc/rfc7515), [RFC 7516](https://www.rfc-editor.org/rfc/rfc7516) |
| `private_key` | PEM `RSA PRIVATE KEY` (PKCS#1), `PRIVATE KEY` (PKCS#8) | strict DER, then `n = p·q`, `dp = d mod (p−1)`, `dq = d mod (q−1)`, `e·dp ≡ 1 (mod p−1)`, `e·dq ≡ 1 (mod q−1)`, `qinv·q ≡ 1 (mod p)`, `qinv < p` | Valid | [RFC 7468](https://www.rfc-editor.org/rfc/rfc7468), [RFC 8017](https://www.rfc-editor.org/rfc/rfc8017#appendix-A.1.2), [RFC 5958](https://www.rfc-editor.org/rfc/rfc5958) |
| `private_key` | `OPENSSH PRIVATE KEY` (`openssh-key-v1`) | check ints equal, public blob matches the private one, RSA arithmetic as above (with `iqmp`), padding `1, 2, 3, …` | Valid for RSA, Unverifiable for Ed25519/ECDSA | [PROTOCOL.key](https://github.com/openssh/openssh-portable/blob/master/PROTOCOL.key) |
| `private_key` | `DSA PRIVATE KEY` | `y = g^x mod p`, `q | p−1`, `g^q ≡ 1 (mod p)` | Valid | [RFC 3279](https://www.rfc-editor.org/rfc/rfc3279#section-2.3.2) |
| `private_key` | `EC PRIVATE KEY`, PKCS#8 EC / Ed25519 / X25519 / Ed448 / X448 / DSA | structure and key lengths (no curve arithmetic) | Unverifiable | [RFC 5915](https://www.rfc-editor.org/rfc/rfc5915), [RFC 8410](https://www.rfc-editor.org/rfc/rfc8410) |
| `private_key` | `PGP PRIVATE KEY BLOCK` | CRC-24 of the armored data | Valid | [RFC 4880 §6](https://www.rfc-editor.org/rfc/rfc4880#section-6) |
| `private_key` | `ENCRYPTED PRIVATE KEY`, `Proc-Type: 4,ENCRYPTED`, a block without its END line | — | Unverifiable | |
| `db_password` | `scheme://user:password@host` for `postgres(ql)`, `mysql(x)`, `mariadb`, `mongodb(+srv)`, `redis`, `rediss`, `amqp(s)`, `mssql`, `sqlserver`, `oracle`, `clickhouse`, `cockroachdb`, `couchdb`, `neo4j`, `cassandra`, `memcached` | none | Unverifiable | [libpq URIs](https://www.postgresql.org/docs/current/libpq-connect.html#LIBPQ-CONNSTRING-URIS), [MongoDB](https://www.mongodb.com/docs/manual/reference/connection-string/) |
| `url_password` | any other `scheme://user:password@host` | none | Unverifiable | [RFC 3986 §3.2.1](https://www.rfc-editor.org/rfc/rfc3986#section-3.2.1) |
| `password` `secret` | `.env`, YAML, JSON, XML, INI, CLI flags, `Authorization:` headers, Korean labels (`비밀번호:`): names such as `password`, `passwd`, `pwd`, `secret`, `token`, `api_key`, `client_secret`, `private_key`, split on `_`, `-`, `.` and camelCase | references (`${VAR}`, `process.env.X`, `{{ }}`), status words (`required`, `optional`, `N/A`, `TBD`, `none`), code (`String password`, `password: str`), types and lengths after the name (`password_length`, `token_type`) are skipped; `secret`-like names need entropy | Unverifiable | |

### Key blocks in other text

- An END line closes the nearest BEGIN line of a private key before it. A
  BEGIN line that is followed by another one before any END line (a sentence
  that names the line, a copy that was cut off) is a block without its end.
  It does not take the key after it as its own body.
- A block without its END line is Unverifiable and hidden as far as its
  base64 lines go, and no further than the next BEGIN line of a private key.
- A key is the same key in the lines of other text: the `+` and `-` of a
  diff, the `> ` of quoted mail, a comment marker, the time and level a
  logger writes, line numbers, `grep -n`, `git blame`, and the name a log
  tool gives each line (`docker compose logs`, `kubectl logs --prefix`,
  `journalctl`), also when the first line holds the program's own words
  before the BEGIN line. What stands before the BEGIN line on its own line,
  or before the END line on its own, is taken off the lines of the block only
  when every one of them starts with it. Digits stand for any digits (a time,
  a line number), blanks for any blanks. In a block without its END line the
  start a line shares with the BEGIN line's own is taken off where a line of
  base64 is left.
- JSON strings with `\n`, YAML block scalars, quoted `.env` values and a key
  on one line with spaces for line ends are read as they always were.

## Measured (`make verify`, 4 vCPU)

| gate | result |
|---|---|
| recall | 31,075 / 31,075 generated secrets in 44 formats, inside 16 log, config, JSON, YAML, shell and multi-line contexts; every checksum and key-math format comes out Valid (RSA 512-2048, DSA, PGP, age, GitHub, npm) |
| false Valid | 0 of 220,000 random look-alikes (`ghp_`, `npm_`, age); 0 of 20,000 one-character edits of real tokens and keys; 27 documented examples and placeholders all Invalid (including `postgres://user:password@localhost`) |
| ordinary text | 0 findings in 50,000 log lines full of hashes, SHAs, UUIDs, base64 images, digests, k8s manifests, code and certificates (ceilings in `tests/data/fp-limits.tsv`); detect-secrets-style entropy rules flag 23,847 of them |
| round trip | `restore(mask(x)) == x` on 100,000 documents in all modes, also after tokens are rewritten as `[GITHUB TOKEN 1]`, `\[GITHUB_TOKEN_1\]`, `［GITHUB_TOKEN_1］` or bare `GITHUB_TOKEN_1`; a million in `verify-full` |
| reference agreement | 1,440 values from CPython `zlib`, the RFC 4880 CRC-24 routine, every BIP-173/350 test vector, CPython integers (190 bignum operations), CPython `base64` and pymacaroons 0.13.0 PyPI macaroons: 0 mismatches |
| live keys (`verify-full`) | 51 keys made by OpenSSL through pyca/cryptography 50.0.1 in every container, plus RSA keys with one CRT field changed (which OpenSSL refuses to load) and DSA keys with `x` changed: 0 mismatches. This check found that X448 keys (56 bytes, not 57) were reported Invalid; fixed |
| inside Invalid | 2,707 generated secrets of every format inside 7 kinds of Invalid finding (key blocks that do not parse, names and paths that start like a PyPI token, a placeholder in the form of a Slack token, a JWT shape): all found with the span, kind and verdict they have alone; a documented example under a name, in an `Authorization` header or as a URL password is still one Invalid finding. Before this gate such a secret was neither reported nor masked |
| key blocks in other text | 2,400 keys after a BEGIN line that is not theirs, 1,666 keys behind 17 kinds of line start (diff, quote, comment, log time, line number, `grep -n`, `git blame`, syslog) with LF and CRLF, 492 behind what a log tool puts before each line with the program's words before the BEGIN line: every one found with the verdict it has alone (RSA and DSA arithmetic included) and hidden whole; 360 cut off before the END line hidden as far as they go. Before this gate each of these was Invalid and left in the text |
| key previews | 109,476 key blocks in 60,000 texts of mixed line ends and header lines with dashes and END words: every partial preview is one of 28 written texts |
| robustness | 300,000 random texts and 20,000 random key blocks, no panic; 42 adversarial patterns grow at most ~5x for 4x input (a quadratic scan gives 16x); 1 MB worst case about 100 ms. Four of the patterns (BEGIN lines without an END line) took 2.4 to 14.6 s per MiB before a block without its end was read no further than the next BEGIN line |
| throughput | scan 34-39 MB/s, token mask 60-88 MB/s (8 MB corpus, native) |

The test fixtures are generated at run time. The repository holds no string
a secret scanner would take for a live credential: checksum-valid tokens are
built by the tests, oracle data is stored without provider prefixes, and the
documented examples are assembled with `concat!`.

## Masking

`mask(text, findings, mode)` with `Mode::Partial` (`ghp_********Ab12`, a JWT
keeps its header, a key block becomes a BEGIN line, `********` and an END
line, passwords become `********`), `Mode::Full` (`[GITHUB_TOKEN]`) or
`Mode::Token` (`[GITHUB_TOKEN_1]` with a `Map`). The preview of a key block is
written, not cut out of the block: the label of its BEGIN line when it is one
of the seven the scan checks (`PRIVATE KEY` otherwise), the END line when the
block has its own, a line break or a literal `\n` between them. That is 28
possible texts, and no layout of a block puts a part of the key into one. `mask_with(text, findings, mode, &base)` continues the numbering
of an existing map, so the same secret gets the same token across messages.
Token numbers that already occur in the text are skipped, so `restore` is exact
for any input that does not itself contain a token the base map knows.

`restore(text, &map)` accepts `[LABEL_N]`, `[LABEL N]`, `[label-n]`,
`\[LABEL_N\]`, full-width and lenticular brackets, and bare `LABEL_N` at word
boundaries; tokens not in the map are reported in `Restored::unknown`. `Map`
has a text form (`Map::to_text`, `Map::from_text`).

## CLI

```text
secretscan scan    [--kinds LIST] [FILE]
secretscan mask    [--kinds LIST] [--mode partial|full|token] [--mask-invalid] [--map OUT] [FILE]
secretscan restore --map MAP [FILE]
```

`scan` prints start, end, kind, verdict, code, a masked preview and the reason,
tab-separated; it never prints a secret. Exit status 0 when nothing needs
hiding, 1 when something does, 2 on error, so it works as a pre-commit or CI
check.

## Limits

- Most providers publish no checksum, so their keys are `Unverifiable` however
  well-formed; only a live API call could say more, and secretscan never makes
  one.
- GitHub fine-grained tokens (`github_pat_`) carry a checksum whose scheme is
  not published.
- EC and Edwards private keys are checked for structure, not against their
  public half (that needs curve arithmetic).
- Passwords under unusual names, or in prose without a label, are not found.
- A token starts at a letter or digit that does not follow another letter or
  digit. One glued to a word before it (`tokenghp_…`) is not found; after
  `=`, `:`, `_`, `-`, `/`, a quote, a blank or a letter outside ASCII it is.
- A password or an assigned value that holds a docs word (`example`, `dummy`,
  `placeholder`, `redacted`, `your-`, `insert`) or is mostly one character is
  taken for a placeholder, so a real password with such a word in it is
  Invalid.
- A key block that has its BEGIN and END line and does not parse (a character
  changed, a line lost in the middle) is Invalid like a documented example,
  and is hidden only with `mask_invalid`.
- Lines of another program between the lines of a key (two containers
  writing at once), or a line start that changes in more than its digits,
  leave a block that does not parse.
- secretscan finds secrets as tools and people write them by accident. It is
  no defence against someone who hides one on purpose (encoded, split across
  lines, glued to other text).

## Gate

`make verify` (about 35 s from a cold build): hygiene, wasm32 build, the tests
above. `make verify-full` adds the oracle re-derivation
(`research/secretscan/oracle.py`), the live key oracle
(`research/secretscan/keys_oracle.py`, needs python3 with `cryptography`;
OpenSSH-encrypted keys also need `bcrypt`) and a million-document round trip.
