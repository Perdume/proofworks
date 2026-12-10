# composespec

The effective Compose configuration, byte for byte what `docker compose config` prints,
computed without Docker: interpolation, `.env` / `--env-file` / `env_file` precedence,
multi-file merge with `!reset` / `!override`, `extends`, profiles, defaults,
normalization, the warnings docker compose logs, and the exact YAML text.

`docker compose config` is the only complete definition of what a Compose project
means, and it needs the Docker CLI plugin, its Go runtime and a matching version on
every machine that wants the answer: CI linters, editors, policy checks, web pages,
tools written in other languages. composespec is a port of docker compose v5.8.1's
`config` command and of the compose-go v2.17.0 loader it embeds, checked case by case
against that exact docker compose build.

- **Library**: `no_std` + `alloc`, `#![forbid(unsafe_code)]`, zero external
  dependencies (it reuses two crates of this workspace: the YAML 1.2 parser of
  [yamlguard](../yamlguard) and the interpolation model of
  [dotenv-canon](../dotenv-canon)), builds for `wasm32-unknown-unknown`. The file
  system is a callback ([`Fs`]), so the engine runs in a browser or any host;
  [`MemFs`] is an in-memory implementation and [`StdFs`] the real one.
- **Command line**: `composespec config` takes docker compose's own options and prints
  the same stdout; warnings go to stderr.

## Use

```
composespec config                                 # like `docker compose config`
composespec config -f compose.yaml -f prod.yaml --env-file prod.env --profile debug
composespec -p demo --project-directory ./app config
composespec config --json                          # one JSON line (below)
```

Files are read from the file system and variables from the environment exactly as
docker compose reads them (`COMPOSE_FILE`, `COMPOSE_PROFILES`, `COMPOSE_PROJECT_NAME`,
`COMPOSE_PATH_SEPARATOR`, `COMPOSE_DISABLE_ENV_FILE`, compose file discovery from the
current directory upwards, the `.env` of the project directory). Exit status: 0 the
configuration resolved, 1 docker compose rejects it (its message on stderr) or it needs
something composespec does not implement (below), 2 usage error.

`--json` writes one line ([CLI.md](../../CLI.md)): `input` (the `-f` files), `ok`,
`findings` (each warning, with rule `composespec/unset-variable`,
`composespec/obsolete-version`, `composespec/yaml11-boolean`, `composespec/swarm-only`
or `composespec/warning`, and `variable` for an unset variable), then `name`, `files`
(the compose files read), `yaml`, and `variables`: every variable interpolation looked
up, with its value, where it came from (`shell`, `env-file` with the `file`, `compose`
for `PWD` / `COMPOSE_PROJECT_NAME`, or `unset`) and the model path it was used in. A
rejected configuration gives `error` and `kind` (`config`, `missing-required` with the
`variable` and `path` of a `${VAR:?message}`, or `unsupported`).

```rust
use composespec::{config, MemFs, Options, VarSource};

let mut fs = MemFs::new();
fs.insert("/srv/app/compose.yaml", "services:\n  web:\n    image: nginx:${TAG}\n");
fs.insert("/srv/app/.env", "TAG=1.27\n");
let o = Options { cwd: "/srv/app".into(), ..Options::default() };
let p = config(&o, &fs).unwrap();
assert!(p.yaml.contains("image: nginx:1.27"));
assert_eq!(p.variables[0].source, VarSource::DotEnv("/srv/app/.env".into()));
```

`config` returns the YAML text, the same document as a value tree, the project name,
the files read, every variable lookup and the typed warnings; an `Error` carries
docker compose's message, its kind and the warnings logged before it.

## What it reproduces

The whole of `docker compose [-f …] [--env-file …] [--profile …] [-p …]
[--project-directory …] config`:

- docker compose's own layer: the env-file pre-pass that exports `COMPOSE_*` variables
  from the env files into the environment, `--env-file` normalization, the `raw`
  env_file format (docker/cli's key=value parser), the Swarm-only attribute warnings
  (`deploy.placement`, `ports[].mode: host`, `credential_spec`, …), the post-processing
  of `config` (`$` escaped as `$$`, environment resolved twice), go-connections v0.8.2
  port specs;
- compose-go's loader: project options and name, YAML through go-yaml v4 (including its
  error messages, libyaml's indentation leniencies, merge keys and anchors), the
  `!reset` / `!override` pass, interpolation with its type casts, `extends` (files,
  cycles, merge), multi-file merge rules per attribute, the Compose Specification JSON
  Schema check with compose-go's messages, canonical (long) syntax, defaults, relative
  path resolution, normalization, profiles, consistency checks, `env_file` /
  `label_file`, and go-yaml's emitter (quoting, block scalars, key order).

Not implemented (reported as `ErrorKind::Unsupported`, never as a wrong answer):
`include` with entries, `jobs`, a compose file on standard input (`-f -`), remote
compose files (git / OCI), and a raw U+2028 / U+2029 inside a compose file (go-yaml
reads them as line breaks that keep their character).

Two limits of the interpolation model are reported in the same way, because docker compose
has neither. The variable references of a project, in its `.env` and `env_file` files and
in every string of its compose files, may fetch 16 MiB of values in all
(`MAX_EXPANSION`): a reference copies a value and a value may refer to an earlier one, so
a `.env` of 392 bytes makes compose-go build a value of 100 MB, and one more line asks for
a gigabyte. And one value may hold 255 references of the `${NAME:-default}` kind; the
text that such references make the model read again counts towards the same 16 MiB.

## Verification

`make verify` (about 35 s cold):

- **The recorded corpus**: 4,627 generated cases (`research/composespec/gen.py`: every
  interpolation form, `.env` / env_file precedence, every service field with valid and
  invalid values, YAML scalars and errors, merge, extends, profiles, schema errors,
  project names and file discovery, top-level resources, and the docker compose layer
  above). [`record.py`](../../research/composespec/record.py) runs docker compose
  v5.8.1's own `config` command in-process
  ([`oracle/main.go`](../../research/composespec/oracle/main.go), pinned in its
  `go.mod`) over each case, twice, and refuses records that depend on Go map order.
  The engine gives the same YAML byte for byte or the same error message, and the same
  warnings, on all 4,603 cases it supports; the other 24 are the U+2028 / U+2029 cases.
- API, the command-line tool, unit tests; the `no_std` wasm32 build.

`make verify-full` adds:

- `scripts/oracle-drift.sh composespec`: the corpus, the record and `src/gotypes.rs`
  (the Go struct layout the engine binds to, dumped from compose-go's types by
  `research/composespec/typedump`) re-derived from the pinned modules on the pinned Go
  toolchain in a scratch tree, byte for byte.
- `dockercheck`: docker compose v5.8.1 built from the same pinned module and run as a
  real CLI process (`docker-compose -f … config` with exactly the case's environment
  and working directory) over every case: stdout, error and warnings equal the record
  on all of them. The same check against the docker compose v5.7.1 installed from
  Docker's packages agreed with a v5.7.1 build of the in-process oracle on all 3,987
  cases of an earlier corpus.

Why v5.8.1: it is the current release, and it is the first with compose-go v2.17.0
(v5.7.1 embeds v2.16.2, whose schema and messages differ). Moving to another release is
a change of `research/composespec/oracle/go.mod`, a re-record and the mismatches it
shows.

## License

MIT OR Apache-2.0. `src/compose-spec.json` is the Compose Specification schema as
compose-go v2.17.0 embeds it (Apache-2.0, © The Compose Specification Authors).
