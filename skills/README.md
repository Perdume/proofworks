# Skills

Agent skills that make Claude (or any agent that reads `SKILL.md`) **run a verified tool
instead of guessing** how a scheduler, git, npm or a parser behaves. Each skill is a short
procedure around one of this workspace's engines, and every example in it is executed by
the repository's gate, so a skill cannot quietly drift from what the tool prints.

| skill | use it when | runs |
|---|---|---|
| [cron-schedules](cron-schedules/SKILL.md) | writing, converting, reviewing or debugging a cron schedule: GitHub Actions `on.schedule`, Kubernetes CronJob, crontab, Quartz, Spring `@Scheduled`, AWS EventBridge Scheduler; "when does this run", time zones, DST | `proofkit cronspec` ([cronspec](../crates/cronspec)) |
| [gitignore-doctor](gitignore-doctor/SKILL.md) | a file is ignored or not and nobody knows why, "I added it to .gitignore but it still shows in git status", a `!` negation that does nothing, writing or fixing a `.gitignore`, keeping an empty folder | `proofkit ignorespec` ([ignorespec](../crates/ignorespec)) |
| [glob-dialects](glob-dialects/SKILL.md) | writing or debugging a glob in `.gitignore`, `.dockerignore`, `.prettierignore`, ESLint `ignores`, tsconfig `include`, Jest `testMatch`, GitHub Actions `paths`, CODEOWNERS or package.json `files`: "why does this pattern not match", "why is this file in my image" | `proofkit globdiff`, `proofkit codeowners` ([globdiff](../crates/globdiff), [codeowners](../crates/codeowners)) |
| [parser-mismatch-review](parser-mismatch-review/SKILL.md) | reviewing code where one component checks untrusted input and another parses it again: SSRF filters and URL allow-lists, redirect checks, IP deny-lists, duplicate cookies or query parameters, signed JSON, base64 tokens, upload filenames, tar extraction | `proofkit check`, `proofkit multiguard`, `proofkit tarsync` ([proofkit](../crates/proofkit), [multiguard](../crates/multiguard), [tarsync](../crates/tarsync)) |
| [shell-quoting](shell-quoting/SKILL.md) | building a command line that a shell reads: `subprocess` with `shell=True`, `sh -c`, `ssh host "..."`, `sudo sh -c`, `docker exec ... sh -c`, `find -exec`, xargs, GitHub Actions `run:`, Makefile recipes, crontab; "quotes inside quotes", file names with spaces or `'` (POSIX shells only) | `proofkit sh` ([proofkit](../crates/proofkit), [shlex](../crates/shlex)) |
| [dependency-update-review](dependency-update-review/SKILL.md) | reviewing a Dependabot or Renovate PR, a "bump X from A to B" PR or any lockfile change: what really changed, which majors break the code, tampering signals (same version with a new hash, a URL on another host, a new install script), the official changelogs, a merge verdict | `proofkit lockdiff` ([lockdiff](../crates/lockdiff)) |
| [date-format-strings](date-format-strings/SKILL.md) | writing, converting or reviewing a date format string (Java `DateTimeFormatter`, `SimpleDateFormat`, ICU/Swift, date-fns, strftime in C, Python, Ruby, PHP; recorded outputs for moment, Day.js, Luxon, Go, PHP `date()`, PostgreSQL); `YYYY` vs `yyyy`, "the year is wrong in late December", timestamps for logs and file names | `proofkit datefmt` ([datefmt](../crates/datefmt)) |
| [text-length-limits](text-length-limits/SKILL.md) | how many characters or bytes a text is, input length validation (`maxlength`, `.length`, `len`, `max_length`, `VARCHAR(n)`, byte limits), browser and server disagreeing about a length, truncating text with emoji, Hangul or accents, moving a text column to another database, whether a message fits a post, an SMS or a Korean 90-byte 문자 | `proofkit textmeasure`, `proofkit unorm` ([textmeasure](../crates/textmeasure), [unorm](../crates/unorm)), `neiscount` for 생기부 ([neiscount](../crates/neiscount)) |
| [email-validation](email-validation/SKILL.md) | writing or reviewing an email regex or validator, sign-up and invitation code, a domain allow-list (only `@company.com` may join, SSO domain restriction), code that splits an address at the `@`; "a valid address is rejected" (`+`, apostrophes, new TLDs, IDN) | `proofkit emailguard` ([emailguard](../crates/emailguard)) |
| [http-caching](http-caching/SKILL.md) | writing or reviewing `Cache-Control`, `Expires`, `ETag` or `Vary`, setting up a CDN (Cloudflare, CloudFront, Fastly, Vercel, Netlify) or nginx `proxy_cache`; "users still get the old JS after a deploy", "the login page got cached", "another user's data showed up", "no-cache still caches" | `proofkit httpcache` ([httpcache](../crates/httpcache)) |
| [version-ranges](version-ranges/SKILL.md) | writing, reviewing or widening a dependency range in `package.json`, `Cargo.toml`, `requirements.txt`, `pyproject.toml` or `go.mod`; "does this version satisfy the range", `^0.x`, `~=`, pre-releases, "is 1.7.0-1 past the fix", whether a `python_version` marker applies, ranges copied between ecosystems | `proofkit semverreq`, `proofkit verdiff`, `proofkit check version` ([semverreq](../crates/semverreq), [verdiff](../crates/verdiff), [proofkit](../crates/proofkit)), MCP `semver_check`, `python_requirement_check` |
| [pairwise-tests](pairwise-tests/SKILL.md) | designing combination tests (browser x OS x locale, config and feature-flag matrices, table-driven and parametrized tests), finding the combinations an existing test table misses, cutting an oversized suite; "too many combinations", "pairwise", PICT models | `proofkit covarr` ([covarr](../crates/covarr)), MCP `test_matrix` |
| [safe-patch](safe-patch/SKILL.md) | applying a diff or `.patch` someone gave (file, PR, email, another AI), a patch that "applied cleanly" in the wrong place, `offset`/`fuzz` messages, making a patch to send | `proofkit patchguard` ([patchguard](../crates/patchguard)), MCP `patch_apply`, `diff_unique` |

## Install

As a Claude Code plugin (the skills, namespaced `proofworks:<skill>`):

```sh
claude plugin marketplace add Perdume/proofworks
claude plugin install proofworks@proofworks
```

or, inside a session, `/plugin install proofworks --marketplace perdume/proofworks`
(Claude Code 2.1.275 or later).

By hand: copy a skill directory to `~/.claude/skills/<skill>/` (all your projects) or to
`.claude/skills/<skill>/` in a repository (everyone working in it). The skills only link to
files inside their own directory, so a copy works on its own.

The skills call one binary, [proofkit](../crates/proofkit): its subcommands are the
workspace's command-line tools (the "runs" column above names the ones each skill uses;
`proofkit list tools` lists them all), and `proofkit mcp` is the MCP server below. Install
it once (no dependencies):

```sh
cargo install --git https://github.com/Perdume/proofworks proofkit
```

The plugin also registers that MCP server, the first choice wherever a skill names one of
its tools: `proofkit mcp` carries proofkit's parser checks (used by parser-mismatch-review)
and every [devfacts](../crates/devfacts) tool (`gitignore_check`, `codeowners_lookup`,
`cron_schedule`, `lockfile_diff`, `date_format`, ...). The standalone binaries (`cronspec`,
`globdiff`, `devfacts`, ...) still exist and behave the same, for setups that installed them.
Without proofkit installed, Claude Code shows the server as failed and the skills say that
their answers are not tool-checked.

One skill has a companion outside proofkit: text-length-limits uses `neiscount` for the
byte rules of the Korean school record (나이스 생활기록부), a tool for teachers rather than
developers (`cargo install --git https://github.com/Perdume/proofworks neiscount`).

## How these differ from other skills

- **Executed, not just written.** `scripts/skills-check.py` runs every ```` ```console ````
  block in every skill and compares the output line by line. If an engine or a CLI changes,
  the gate fails before the skill misleads anyone.
- **Engines checked against the real thing.** cronspec's cronie, Kubernetes and Quartz
  dialects are replayed against the actual implementations (11,052 recorded cases, 0
  mismatches), not against a description of them; ignorespec gives git's answer on 2,929
  recorded cases and 20,000 fresh random ones, where widely used gitignore libraries do not
  ([FINDINGS](../crates/ignorespec/FINDINGS.md)); patchguard is compared with git apply, GNU
  patch, jsdiff, diffy and patch-ng on 6,900 recorded runs of its drift benchmark, and
  whenever it applies, git apply writes the same bytes.
- **Differences, not one syntax.** Existing cron skills and MCP servers explain one
  five-field syntax. `cron-schedules` names the scheduler first, and shows with a witness date
  where GitHub, Kubernetes, crontab, Quartz and EventBridge read the same text differently,
  including daylight-saving days. Existing gitignore MCP servers hand out templates or
  filter file lists; `gitignore-doctor` says which file and line decide, that a tracked file
  is never ignored, which `!` lines git never applies, and which files an edit would newly
  ignore or expose, before it is written.
- **Coverage recounted, not assumed.** Pairwise skills and servers generate a table and
  trust it ([PictMCP](https://github.com/takeyaqa/pictmcp), archived in March 2026, says its
  cases "do not guarantee complete coverage"), or have the model write it. `pairwise-tests`
  recounts every pair of any table with `covarr check`, names the combinations an existing
  test table misses and the rows that break a constraint, and extends the table with only
  the missing rows instead of replacing the suite.
- **Refuse instead of guess.** Existing apply-patch skills and agents' fuzzy apply put a
  hunk at the nearest or closest match. `safe-patch` applies a hunk only where it matches
  exactly one place, shows every candidate when it does not, and writes patches whose
  context can only match where they were meant.
- **Nothing to install but one binary.** No Python or Node runtime, no network at run time.

## Writing a skill here

Layout:

```
.claude-plugin/marketplace.json    marketplace `proofworks`, one plugin whose source is ./skills
skills/.claude-plugin/plugin.json  plugin `proofworks`; "skills": "./" loads skills/<name>/SKILL.md
skills/<name>/
  SKILL.md            frontmatter + procedure (<= 500 lines)
  reference/*.md      longer material, each linked from SKILL.md
  fixtures/           files the console examples run against
  evals/<case>/       test prompts for `claude plugin eval` (at least 3)
```

The plugin's root is `skills/`, not the repository, so installing it copies about 200 KB of
skills instead of the whole 100 MB workspace.

- **Frontmatter**: `name` equal to the directory, kebab-case, at most 64 characters, without
  `claude` or `anthropic`; `description` at most 1024 characters, third person, saying what
  the skill does *and when to use it* in the words users type. Only keys Claude Code knows
  are allowed (a misspelt key would be ignored silently).
- **Tool order**, stated in the body: (1) the proofkit MCP server's tool if connected, (2) the
  workspace CLI as a proofkit subcommand (`proofkit <tool>`), with the
  `cargo install --git https://github.com/Perdume/proofworks proofkit` line (the gate requires
  an install line for every workspace binary the examples run), (3) plain tools such as git,
  with their limits.
- **Console examples**: in SKILL.md and reference/*.md, a ```` ```console ```` block holds
  `$ command` lines, each followed by its expected output (stdout and stderr together, as a
  terminal shows them; trailing spaces ignored; a line `...` matches any number of lines).
  Each block runs in a fresh copy of `fixtures/`, with `target/release` first on `PATH`,
  `TZ=UTC`, an empty `HOME` and fixed git identity and dates; commands in one block share the
  directory. The exit status is not compared, so write `; echo "exit=$?"` when it matters.
  Make time-dependent output deterministic with options such as `--from`.
- **Links** stay inside the skill directory; link repository files by their GitHub URL.
  Facts that only a vendor's documentation can give get a link to that documentation.
- **Evals**: one folder per realistic request, in the layout `claude plugin eval` reads:
  `prompt.md` (settings block, then the prompt as a user would type it), `case.yaml`
  (`schema_version: "1.1"`, `name`, `expected_outcome`), `graders/NN-*.md` (one checkable
  statement each; `type: llm` with the statement as body, or `type: tool_used` with
  `tool: Skill` to check the skill fired). An older skill-creator `evals/evals.json` is also
  accepted. Evals need a model, so CI only checks their shape. To run them (billed model
  runs, with and without the plugin): `claude plugin eval skills --eval-dir <name>/evals
  --allow-tools Bash` from the repository root.
- Add the skill to the table above.

Check one skill or all of them:

```sh
make skills                                          # build the binaries, check every skill
python3 scripts/skills-check.py --build <name>       # one skill
python3 scripts/skills-check.py --no-run             # static checks only
claude plugin validate skills                        # Claude Code's own manifest check (CI runs it too)
```
