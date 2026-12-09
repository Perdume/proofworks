# shlex

Zero-dependency **POSIX shell word splitting and shell-safe quoting** for Rust,
matching Python's `shlex.split`, `shlex.quote` and `shlex.join` byte for byte.
`#![no_std]` (uses `alloc`), `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`.

Parsing a command line without starting a shell, or building one from
untrusted pieces, is where injection bugs come from. `split` turns a string
into the argument list a POSIX shell would produce; `quote` and `join` go the
other way, and `split(&join(parts)) == parts` always holds.

| function | matches Python |
|---|---|
| `split(s)` | `shlex.split(s)` (POSIX mode, `whitespace_split=True`, comments off), including its two errors: unterminated quotation and no escaped character |
| `quote(s)` | `shlex.quote(s)` |
| `join(parts)` | `shlex.join(parts)` |

## Usage

```rust
assert_eq!(shlex::split(r#"cp "my file" dst"#).unwrap(), ["cp", "my file", "dst"]);
assert_eq!(shlex::quote("a b"), "'a b'");
assert_eq!(shlex::quote("safe.txt"), "safe.txt");
assert_eq!(shlex::join(["echo", "a b"]), "echo 'a b'");
```

Rules reproduced exactly: inside single quotes everything is literal; inside
double quotes only `"` and `\` can be escaped; an unquoted backslash escapes
the next character; `''` and `""` produce an empty word.

## CLI

```
$ printf 'cp "my file" dst\n' | shlex split
cp
my file
dst
$ shlex join echo 'a b' "it's"
echo 'a b' 'it'"'"'s'
$ shlex quote 'x y'
'x y'
```

## Guarantees checked by `make verify.shlex`

- **Oracle**: 1,906 `split` and 767 `quote` cases against Python's `shlex`,
  errors included.
- **Round trip**: 200k random argument lists satisfy `split(join(p)) == p`.
- **Robustness**: 500k random strings split without panicking.

Oracle generator: [`research/round50/shlex`](../../research/round50/shlex).
`make verify-full` regenerates it (needs Python 3).

## License

MIT OR Apache-2.0.
