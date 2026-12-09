# glob-dialects: what each tool's own matcher answers

Evidence for the [glob-dialects skill](../../skills/glob-dialects/SKILL.md).
globdiff models the glob libraries (minimatch, picomatch, bash, one
`.gitignore` line, EditorConfig); the files below are read by tools that wrap
those libraries in their own rules (anchoring, base directory, which ignore
files count, re-includes). Rather than describe those rules from memory,
`run.mjs` lays out a small tree per case, writes the tool's own configuration
file and asks the tool itself which files it keeps:

| File | Tool asked | How |
|---|---|---|
| `.gitignore` | git (system git) | `git ls-files -o -i --exclude-standard` |
| `.dockerignore` | `docker build`'s matcher | [`dockerignore/main.go`](dockerignore/main.go): moby/patternmatcher `ignorefile.ReadAll` + tonistiigi/fsutil `FilterFS` walk, at the versions BuildKit pins |
| `.prettierignore`, `.gitignore` | Prettier 3.10.2 | `prettier --list-different .` over unformatted files |
| `eslint.config.mjs` `ignores`, `.eslintignore` | ESLint 10.16.0 | `eslint --format json .` |
| `tsconfig.json` `include`/`exclude` | TypeScript 6.0.3 and 7.0.2 | `tsc -p tsconfig.json --listFilesOnly` |
| `package.json` `jest.testMatch` | Jest 30.5.2 | `jest --listTests` |
| `package.json` `files`, `.npmignore` | npm 10.9.9 (Node 22) | `npm pack --dry-run --json` |

The answers are in [results.md](results.md). GitHub Actions `paths` filters and
CODEOWNERS run inside GitHub; the skill cites GitHub's documentation for the
first and the [`codeowners`](../../crates/codeowners) crate (checked against
hmarr/codeowners) for the second.

## Re-running

```sh
cd research/glob-dialects
npm ci --ignore-scripts
node run.mjs > results.md      # builds dockerignore/ with go (GOFLAGS=-mod=readonly)
git diff --exit-code results.md
```

Needs Node 22, Go (the module asks for go 1.25; `GOTOOLCHAIN=auto` fetches
it) and git. `--docker-oracle PATH` uses an already built
`dockerignore` binary. The output is deterministic for fixed versions; the git
line names the system git that answered.
