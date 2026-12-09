# toml-test corpus (vendored)

Copied from <https://github.com/toml-lang/toml-test>, `tests/` at commit
`96fd088448ec0f4d9f061c730ed7854399c46faf` (2026-10-27, after v2.2.0):
every file named in `files-toml-1.0.0` or `files-toml-1.1.0`, and those two
lists. MIT license, see `LICENSE`.

`tests/suite.rs` runs tomlguard over both lists (pinned to the matching TOML
version) and compares values with the `.json` expectations; `make verify-full`
also runs the official `toml-test` runner at the same commit.
