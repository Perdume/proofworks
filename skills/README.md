# Skills

Agent skills that make Claude (or any agent that reads `SKILL.md`) **run a verified tool
instead of guessing** how a scheduler, git, npm or a parser behaves. Each skill is a short
procedure around one of this workspace's engines, and every example in it is executed by
the repository's gate, so a skill cannot quietly drift from what the tool prints.

| skill | use it when | runs |
|---|---|---|
| [cron-schedules](cron-schedules/SKILL.md) | writing, converting, reviewing or debugging a cron schedule: GitHub Actions `on.schedule`, Kubernetes CronJob, crontab, Quartz, Spring `@Scheduled`, AWS EventBridge Scheduler; "when does this run", time zones, DST | [cronspec](../crates/cronspec) |
| [parser-mismatch-review](parser-mismatch-review/SKILL.md) | reviewing code where one component checks untrusted input and another parses it again: SSRF filters and URL allow-lists, redirect checks, IP deny-lists, duplicate cookies or query parameters, signed JSON, base64 tokens, upload filenames, tar extraction | [proofkit](../crates/proofkit), [multiguard](../crates/multiguard), [tarsync](../crates/tarsync) |
| [pairwise-tests](pairwise-tests/SKILL.md) | designing combination tests (browser x OS x locale, config and feature-flag matrices, table-driven and parametrized tests) and finding the combinations an existing test table misses; "too many combinations", "pairwise", PICT models | [covarr](../crates/covarr) |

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

The skills call the workspace's command-line tools. Install the ones a skill names (each is
a single binary without dependencies):

```sh
cargo install --git https://github.com/Perdume/proofworks cronspec     # cron-schedules
cargo install --git https://github.com/Perdume/proofworks proofkit     # parser-mismatch-review
cargo install --git https://github.com/Perdume/proofworks multiguard   # parser-mismatch-review
cargo install --git https://github.com/Perdume/proofworks tarsync      # parser-mismatch-review
cargo install --git https://github.com/Perdume/proofworks covarr       # pairwise-tests
```

When the `devfacts` MCP server is available it will be the first choice, and the skills say
so; until then they use the CLI.

## How these differ from other skills

- **Executed, not just written.** `scripts/skills-check.py` runs every ```` ```console ````
  block in every skill and compares the output line by line. If an engine or a CLI changes,
  the gate fails before the skill misleads anyone.
- **Engines checked against the real thing.** cronspec's cronie, Kubernetes and Quartz
  dialects are replayed against the actual implementations (11,052 recorded cases, 0
  mismatches), not against a description of them.
- **Differences, not one syntax.** Existing cron skills and MCP servers explain one
  five-field syntax. `cron-schedules` names the scheduler first, and shows with a witness date
  where GitHub, Kubernetes, crontab, Quartz and EventBridge read the same text differently,
  including daylight-saving days.
- **Coverage recounted, not assumed.** Pairwise skills and servers generate a table and
  trust it ([PictMCP](https://github.com/takeyaqa/pictmcp), archived in March 2026, says its
  cases "do not guarantee complete coverage"), or have the model write it. `pairwise-tests`
  recounts every pair of any table with `covarr check`, names the combinations an existing
  test table misses and the rows that break a constraint, and extends the table with only
  the missing rows instead of replacing the suite.
- **Nothing to install but a binary.** No Python or Node runtime, no network at run time.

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
- **Tool order**, stated in the body: (1) the devfacts MCP tool if connected, (2) the
  workspace CLI with its `cargo install --git https://github.com/Perdume/proofworks <crate>`
  line (the gate requires it for every binary the examples run), (3) plain tools such as git,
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
