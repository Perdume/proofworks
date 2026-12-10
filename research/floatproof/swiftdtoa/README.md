# SwiftDtoa v2: pinned sources and harnesses

Method and results: [crates/floatproof/SWIFTDTOA.md](../../../crates/floatproof/SWIFTDTOA.md).

| file | source | SHA-256 |
|---|---|---|
| `vendor/swift-6.2.4/SwiftDtoa.cpp` | swiftlang/swift tag `swift-6.2.4-RELEASE`, `stdlib/public/runtime/SwiftDtoa.cpp` | `1cdf7d33001fd05a5f98f63b78fe4c7140176c69f3615f293e484b1c4d5f3e41` |
| `vendor/swift-6.2.4/SwiftDtoa.h` | same tag, `include/swift/Runtime/SwiftDtoa.h` | `4016b34b10353bf9da2165aa7060fe703b2c2413e8c53a8d8ea9980958527041` |
| `vendor/swift-6.4.3/FloatingPointToString.swift` | tag `swift-6.4.3-RELEASE`, `stdlib/public/core/FloatingPointToString.swift` | `8b663b96d8c42b06f4b54fa71f691ff3c88d1f561c7719c23023493bc01ebbc2` |
| `vendor/LICENSE.txt` | the Swift project's Apache 2.0 license with Runtime Library Exception | |

`SwiftDtoa.cpp` was removed from the runtime in Swift 6.3, when the printer was
ported to Swift; 6.2.4 is the last release with it.

* `extract_tables.py [--check]` writes (or compares) `crates/floatproof/src/swiftdtoa_tables.rs`
  from the C file and refuses unless the Swift file holds the same table words.
* `c/build.sh OUT` builds `c/harness.cpp` against the pinned C file with g++
  (`swift_dtoa_optimal_binary64_p`, `swift_dtoa_optimal_float80_p`; stdin lines
  `f64 HEX` or `f80 SEHEX SIGHEX`, one output per line).
* `swift/main.swift` prints `description` for the same lines; build it with
  `swiftc -O swift/main.swift -o OUT`. The run recorded in SWIFTDTOA.md used the
  Linux x86-64 toolchain `swift-6.4.3-RELEASE-ubuntu24.04.tar.gz` from
  download.swift.org, SHA-256
  `9456e95bcbf73849dde44c90e94c6e4f747f72b35f70891eb7ea8562a2aea202` (the
  signature key was not available offline, so the hash is what is pinned).
* `link.py FLOATPROOF_BIN [--cc BIN] [--swift BIN] [--random N]` compares the
  model with the real code on every certificate input and N random inputs per
  format (`make -C crates/floatproof harness-swiftdtoa`).
