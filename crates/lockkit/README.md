# lockkit

Open and lock files **whose password you know**: Office documents, zip
entries, PDFs. Zero dependencies, `no_std` + `alloc`, `#![forbid(unsafe_code)]`,
builds for `wasm32-unknown-unknown`, so the same code runs in a command line
and in a single offline HTML page.

It is the engine of the Anollim tools that open a shop's AES zip on a
computer without 7-Zip, open a locked workbook without Excel, and lock payroll
files before sending them (`filelock`, `payslip`, `shipform`).

> **하지 않는 것**: 암호 추측, 사전 대입, 무차별 대입, "암호를 잊었을 때" 복구, 여는 암호 없이 PDF 권한 제한(인쇄·복사 금지) 벗기기.
> 모든 함수는 사용자가 입력한 암호 하나를 받아 맞는지 틀린지만 답한다.
>
> **What it does not do**: guess passwords, try word lists or every
> combination, recover forgotten passwords, or remove a PDF's permission
> restrictions without its owner password. Every entry point takes the one
> password the user typed and says whether it is right.

| module | what |
|---|---|
| `office` | MS-OFFCRYPTO on the `EncryptionInfo` and `EncryptedPackage` streams: **open** Agile (Excel 2010+, AES-128/192/256-CBC, SHA-1/256/384/512, any spin count up to 10,000,000, HMAC checked) and Standard (Excel 2007, LibreOffice: AES-ECB, SHA-1 x 50,000); **lock** with Agile the way Excel does (AES-256, SHA-512 x 100,000, HMAC-SHA-512) and return the four `\x06DataSpaces` streams Excel requires. Extensible and RC4 CryptoAPI encryption are refused as unsupported. |
| `zipaes` | WinZip AES (AE-1, AE-2; AES-128/192/256) on one entry's stored bytes and extra field: **open** (PBKDF2-HMAC-SHA1 x 1,000, 2-byte verifier, AES-CTR with a little-endian counter, HMAC-SHA1/80 checked) and **lock** (AE-2); the old ZipCrypto **open only** (it is broken, nothing here writes it). |
| `pdf` | standard security handler, revisions 2 to 6 (RC4-40, RC4-128, AES-128 `/AESV2`, AES-256 `/AESV3` with algorithm 2.B): file key from the user or owner password, `/Perms` check, string and stream decryptor and encryptor shaped for `pdfpages`' `Doc::open_with` and `assemble_with`; new AES-256 (R6) or AES-128 (R4) encryption with permission flags. Certificate and DRM handlers are refused. |
| `aes`, `hash`, `mac` | AES-128/192/256 (ECB, CBC, little-endian CTR), MD5, SHA-1, SHA-256/384/512, HMAC, PBKDF2, RC4, constant-time comparison, and `Rng` (HMAC_DRBG over SHA-512) seeded by the caller. Table-driven AES, not constant time: the keys protect files at rest. |

The containers around the encrypted bytes belong to other engines: the
Compound File of an Office file (`cfbkit`), the zip archive (`zipkit`), the
objects of a PDF (`pdfpages`). Products bundle them; the engine depends on
none. It has no entropy source either: whoever locks a file passes at least
32 random bytes (`crypto.getRandomValues` in a browser, `/dev/urandom` on the
command line) to `Rng::new`.

## Use

```rust
use lockkit::{mac::Rng, office, pdf, zipaes};

// Office: streams out of the Compound File (cfbkit), password from the user.
let zip = office::decrypt(&info, &package, "900101")?;          // Err(WrongPassword) / Err(Integrity)
let mut rng = Rng::new(&random_64_bytes).unwrap();
let locked = office::encrypt(&zip, "900101", &mut rng)?;         // locked.info, .package, .dataspaces

// Zip: one entry from zipkit (`raw()` and the extra field).
let (method, compressed) = zipaes::decrypt(&raw, &entry.extra, b"password")?;
let (raw, extra) = zipaes::encrypt(&deflated, 8, 3, b"password", &mut rng)?; // method 99, flag bit 0, CRC 0

// PDF, through pdfpages' hooks (map pdfpages::Obj <-> pdf::Value and Kind).
let d = pdf::EncryptDict::from_value(&encrypt_dict_value)?;
let key = pdf::open_key(&d, &id0, "900101")?;                   // key.auth: User or Owner
let dec = pdf::object_decryptor(&key);                           // -> Doc::open_with
if !key.can_drop_protection() { /* keep the restrictions when saving */ }
let new = pdf::new_encryption("900101", "", pdf::Permissions::ALL, &mut rng)?;
// new.dict.to_value() -> /Encrypt, new.id -> /ID, new.encryptor.hook() -> assemble_with
```

`crates/lockkit/tests/pdf.rs` has the 20-line mapping between
`pdfpages::Obj` and `pdf::Value` a product needs.

Notes for products:

- **Zip passwords are bytes.** 7-Zip and WinZip use UTF-8 for AES; ZipCrypto
  archives from Korean Windows often used CP949. Try UTF-8, then the CP949
  bytes (the `hanenc` engine), of the same password the user typed.
- **AE-2** is written: CRC-32 field 0, compressed size = `raw.len()`, method 99.
  AE-1 entries carry a CRC-32 the caller checks after inflating
  (`AesExtra::crc_checked`).
- **ZipCrypto** checks one byte of the header; one wrong password in 256 gets
  past it, and the CRC-32 after inflating is what decides.
- **PDF passwords**: revisions 5 and 6 use UTF-8 (SASLprep is not applied;
  it leaves ASCII and Hangul syllables unchanged). Revisions 2 to 4 predate
  Unicode passwords: `open_key` tries PDFDocEncoding, then UTF-8, and the
  AES-128 writer accepts only printable Latin-1 passwords.
- **Owner password**: an empty owner password means "the same as the user
  password". Opening a restricted PDF with its user password (or the empty
  one) reads it; `can_drop_protection` is true only with the owner password
  or when the file grants every permission.

## Command line

```
lockkit office info <file>          encryption of a locked .xlsx/.docx/.pptx
lockkit office open <in> <out>      decrypt with the password
lockkit office lock <in> <out>      lock as Excel 2010+ does
lockkit zip check <zip>             check the password and HMAC of every AES entry
lockkit pdf info <pdf>              the /Encrypt; with a password, user or owner and permissions
lockkit bench                       time each format's key stretching
```

The password is read from `--password-file <file>` (first line; `-` for
standard input) or `LOCKKIT_PASSWORD`, never from an argument. Exit status 0
ok, 1 refused (wrong password, changed data, unsupported), 2 usage or I/O.
The command line wraps Office streams with a minimal Compound File reader and
writer of its own (`src/cfb_min.rs`, not part of the library).

## Key stretching cost

Each format makes opening slow on purpose; measured on this repository's
4-vCPU build machine (`lockkit bench`, `make wasm-speed`):

| work | native (release) | wasm32 in Node 22 | CPython hashlib |
|---|---|---|---|
| Office Agile key, SHA-512 x 100,000 | 31 ms | 36-47 ms | 45-48 ms (probe P16b) |
| Office Standard key, SHA-1 x 50,000 | 9 ms | 14 ms | 21-30 ms (P16, with decryption) |
| WinZip AES key, PBKDF2-HMAC-SHA1 x 1,000 | 1.6 ms | 2 ms | 0.3-0.5 ms (P17, OpenSSL) |
| PDF R6 new encryption (four 2.B hashes) | 13 ms | 16 ms | |

SHA-512 x 100,000 in WebAssembly stays far below the 0.5 s budget, so a page
can open an Excel 2010+ file without a visible pause. Bulk AES-256-CBC with
HMAC-SHA-512 runs at about 135 MB/s native.

## Gate

`make verify` (about 25 s, no network, no LibreOffice):

- **primitives** against FIPS-197, SP 800-38A, FIPS 180-4, RFC 1321, RFC 2202,
  RFC 4231, RFC 6070, RFC 6229 and RFC 4648 (307 vectors; hashes and HMACs
  computed by Python's hashlib from the standards' inputs).
- **Office**: two Agile files and one Standard file from Microsoft Office
  (msoffcrypto-tool's test set, MIT) and a workbook LibreOffice 24.2 locked
  open to the recorded SHA-256; wrong passwords refused; files this engine
  locks (ASCII and Korean passwords, 51 sizes around segment and block
  edges) reopen; any changed package byte fails the HMAC; the DataSpaces
  streams equal msoffcrypto-tool's bytes; 14,000 mutated inputs, no panic.
- **zip**: libarchive's WinZip AES archives (AES-128, AES-256, stored, a
  1.4 MB member; BSD-2-Clause) and Info-ZIP ZipCrypto archives (with and
  without data descriptors) open to the recorded SHA-256; three entries
  byte-equal to an independent Python implementation; 12 locked entries
  reopen through zipkit; one-byte changes refused; 4,000 mutated entries.
- **PDF**: pypdf-locked files of every revision (RC4-40, RC4-128, AES-128,
  AES-256 R5 and R6, Korean passwords, owner-only restrictions) and a
  LibreOffice export open through pdfpages with the user and the owner
  password, content streams equal to the original; files locked through
  pdfpages' `assemble_with` reopen; 3,000 mutated dictionaries.
- **oracles** (when python3 with cryptography, pypdf and poppler are
  installed): every fixture's facts recomputed by independent Python code
  (`research/lockkit/office_oracle.py`, `zip_oracle.py`) and by poppler;
  every zip and PDF the tests locked opened by Python, `pdfinfo`,
  `pdftotext` and pypdf, wrong and missing passwords refused.

`make verify-full` adds LibreOffice opening the Office files this engine
locked (ASCII and Korean passwords: same 201 rows, wrong password refused),
regenerating the PDF and LibreOffice fixtures and re-fetching libarchive's
archives to catch drift, RFC 6070's 16,777,216-round vector, and the
WebAssembly timing.
