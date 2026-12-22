# pwko-demo

The WebAssembly module of the [pwko](../pwko) demo page,
[apps/pwko](../../apps/pwko) (비밀번호 강도 검사): pwko's password check, its
2-beolsik decoder and its rule list behind the byte ABI the workspace's
offline web apps share. It is a bundle (`[package.metadata.proofworks]
bundle = true`): it depends on pwko and on nothing else.

Why a second crate: pwko is `#![no_std]` and `#![forbid(unsafe_code)]`, and
WebAssembly exports need `#[unsafe(no_mangle)]` and raw pointers. `forbid`
cannot be relaxed for one module, so the exports live here, the way
`k8squantity-ffi` sits next to `k8squantity` and the product crates keep
`unsafe` in `src/wasm.rs` alone (`#![deny(unsafe_code)]` everywhere else).

## Operations

`pwko_demo::run(op, input, options_json) -> (meta_json, bytes)`, exported as
`op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64` (result pointer << 32 |
length of `[u32 LE: JSON length][JSON][bytes]`, freed with `mem_free`):

| op | input | options | metadata |
|---|---|---|---|
| `check` | a password (UTF-8) | `min_score` 0..4 (3), `profile` `korean` or `zxcvbn` | `ok`, `min_score`, `profile`, `findings` and `report` exactly as `pwko check --json` writes them, `decoded` (the keys typed with Hangul on), `encoded` (the keys behind its Hangul) |
| `decode` | text | | `text`: `dkssud` → `안녕` |
| `encode` | text | | `text`: `안녕` → `dkssud` |
| `rules` | | | `rules`: `[{rule, severity, about}]` |
| `about` | | | `version`, `limit` (100), `lists`: `[{name, words}]` |

Input that is not UTF-8 and options that cannot be read give
`{"error": "..."}`. The estimators are built once, on first use.

## Gate

`make verify.pwko-demo`: hygiene (`unsafe` only in `src/wasm.rs`), the
operations' tests (`check` is the CLI's report for 40 reviewed passwords;
`apps/pwko/tests/golden.json` is what the engine gives today), the wasm32
build, `apps/pwko/build.py --check` and the node tests on the engine inside
the committed pages and on a fresh build. `make verify-full.pwko-demo` adds
the Chromium test of both pages (`apps/pwko/tests/e2e.js`). The module is
654 KB with custom sections stripped (the word lists are 384 KB of it).
