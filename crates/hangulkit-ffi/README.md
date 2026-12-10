# hangulkit-ffi

C ABI and WebAssembly exports for [hangulkit](../hangulkit), the zero-dependency Hangul toolkit
with the behaviour of es-hangul 2.4.0.

The core crate is `#![forbid(unsafe_code)]`. Exporting a symbol needs `#[unsafe(no_mangle)]`,
so the exports live in this separate crate, and its only unsafe code turns caller-provided
(pointer, length) pairs into slices (plus a small allocator for the freestanding wasm build).

## Build

```sh
cargo build --release -p hangulkit-ffi                                  # libhangulkit_ffi.a / .so for C
cargo build --release -p hangulkit-ffi --target wasm32-unknown-unknown  # hangulkit_ffi.wasm (about 220 KB)
```

## C

[`include/hangulkit.h`](include/hangulkit.h) declares 34 functions, generated from
`src/lib.rs` by `research/hangulkit/gen_header.py` (`make header` in crates/hangulkit; the gate
fails if the committed header is stale).

- Strings go in as UTF-8 (pointer, length) pairs.
- Text comes back in the caller's (out, cap) buffer; the return value is its full length. If
  that is larger than `cap`, nothing usable was written: retry with a buffer that large.
- A negative return is an error: `HK_ERROR_CODE(r)` is one of the `HK_E_*` codes and
  `HK_ERROR_LEN(r)` bytes of es-hangul's error message are in `out` (when they fit).
- Predicates (`hk_has_batchim`, `hk_is_hangul`, `hk_choseong_includes`, ...) return 1 or 0.

```c
#include <stdio.h>
#include <string.h>
#include "hangulkit.h"

int main(void) {
    char out[256];
    const char *word = "사과", *pair = "이/가";
    int64_t n = hk_josa((const uint8_t *)word, strlen(word), (const uint8_t *)pair, strlen(pair),
                        (uint8_t *)out, sizeof out);
    if (n >= 0) printf("%.*s\n", (int)n, out);                 /* 사과가 */

    n = hk_number_to_hangul(12345, /* spacing */ 1, (uint8_t *)out, sizeof out);
    printf("%.*s\n", (int)n, out);                              /* 일만 이천삼백사십오 */

    n = hk_days(31, 0, (uint8_t *)out, sizeof out);
    if (n < 0 && HK_ERROR_CODE(n) == HK_E_OUT_OF_RANGE)
        printf("%.*s\n", (int)HK_ERROR_LEN(n), out);           /* 지원하지 않는 숫자입니다. */
    return 0;
}
```

```sh
cc -O2 -Icrates/hangulkit-ffi/include main.c target/release/libhangulkit_ffi.a -lpthread -ldl -lm
```

[`c/example.c`](c/example.c) is a longer example that the gate builds and runs.

| Code | Meaning |
|---|---|
| `HK_E_INVALID_JAMO` (1) | es-hangul's `Invalid hangul Characters: ...` |
| `HK_E_INVALID_SOURCE` (2), `HK_E_INVALID_NEXT` (3) | `binaryAssembleCharacters` arguments |
| `HK_E_EMPTY_INPUT` (4) | `assemble` of nothing |
| `HK_E_OUT_OF_RANGE` (5) | a number outside the function's range (`days(31)`) |
| `HK_E_INVALID_NUMBER` (6) | not a number, or not a whole one where one is needed |
| `HK_E_UNSUPPORTED` (7) | a number JavaScript writes with an exponent (`1e21`) |
| `HK_E_UNKNOWN_JOSA` (8) | not one of the 14 josa pairs |
| `HK_E_UTF8` (9) | an input is not UTF-8 |
| `HK_E_NONE` (10) | no answer (`hk_hangul_to_number` of text that is not number words) |

## JavaScript

[`js/hangulkit.mjs`](js/hangulkit.mjs) wraps the wasm build with es-hangul's function names and
option objects, with no dependencies (Node 18+, Deno, Bun, browsers):

```js
import { load, HangulkitError } from './hangulkit.mjs';

const hangul = await load(await fetch('hangulkit_ffi.wasm'));   // or bytes, or a WebAssembly.Module
hangul.disassemble('값');                                  // 'ㄱㅏㅂㅅ'
hangul.assemble(['ㅇㅏㄴ', 'ㄴㅕㅇ']);                      // '안녕'
hangul.getChoseong('띄어 쓰기');                            // 'ㄸㅇ ㅆㄱ'
hangul.chosungIncludes('프론트엔드', 'ㅍㄹㅌ');              // true
hangul.josa('URL', '으로/로');                             // 'URL로'
hangul.josa.pick('사과', '을/를');                          // '를'
hangul.numberToHangul(12345, { spacing: true });          // '일만 이천삼백사십오'
hangul.standardizePronunciation('굳이');                   // '구지'
hangul.romanize('신라');                                   // 'silla'
hangul.convertQwertyToHangul('dkssud');                   // '안녕'
hangul.gongmunAmount(113560);                             // '금113,560원(금일십일만삼천오백육십원)'
hangul.hangulToNumber('일억이천만');                        // 120000000n
try { hangul.days(31); } catch (e) { e instanceof HangulkitError && e.code; }  // 5, es-hangul's message
```

Errors are thrown as `HangulkitError` with es-hangul's message and a numeric `code`
(`ERROR_CODES`). Strings cross into wasm as UTF-8, so a lone surrogate becomes U+FFFD.
`loadSync(bytes)` instantiates without awaiting.

## Tests

`make verify.hangulkit` runs the C ABI unit test, checks the header, builds and runs the C
example, and (when Node is installed) replays every native answer of the spec and random
corpora through the wasm build with [`js/test.mjs`](js/test.mjs): 8,971 calls over 32
functions must be identical.

## License

MIT OR Apache-2.0.
