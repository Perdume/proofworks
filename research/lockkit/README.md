# lockkit research: fixtures and oracles

Everything here uses only what is installed in the build environment: Python 3
with `cryptography`, `openpyxl`, `pypdf` 6.17, poppler (`pdfinfo`, `pdftotext`),
LibreOffice 24.2 through `import uno`, Info-ZIP `zip`, Node 22. Nothing is
installed from a package index.

| script | what |
|---|---|
| `gen_vectors.py OUT` | writes `tests/data/vectors.tsv`: the standards' inputs (FIPS 180-4, RFC 1321, RFC 2202, RFC 4231, RFC 6070) with outputs from hashlib/hmac |
| `office_oracle.py` | MS-CFB reader and MS-OFFCRYPTO Standard/Agile decryption written from the specs in Python (from `research/nondev/probes6/p16_officecrypt.py`); `facts`, `open`, and `lo` (LibreOffice opens a file with its password, cell values equal the original, a wrong password is refused) |
| `zip_oracle.py` | WinZip AES from the spec in Python (from `probes6/p17_aeszip.py`) plus Python's zipfile for ZipCrypto; `facts` and `check` (opens every entry lockkit wrote) |
| `pdf_oracle.py` | poppler and pypdf: `facts` for the fixtures, `check` for the files lockkit locked |
| `make_office_fixtures.py` | the LibreOffice-locked workbook `lo-standard.xlsx` from the synthetic `lo-plain.xlsx` (200 made-up payroll rows) |
| `make_pdf_fixtures.py` | `plain.pdf` built by hand, then copies locked by pypdf in every revision and by LibreOffice's PDF export |
| `fetch_libarchive.py` | re-fetches libarchive's WinZip AES test archives (verify-full drift check) |
| `wasmbench/` | a cdylib exporting the key stretches, timed in Node (`make wasm-speed`); outside the workspace because the export needs `no_mangle` |

## Fixture provenance (`crates/lockkit/tests/data/`)

- `office/mso-agile.docx`, `mso-agile.xlsx`, `mso-standard.docx`: msoffcrypto-tool's
  `tests/inputs/example_password.{docx,xlsx}` and `ecma376standard_password.docx`
  (MIT, password `Password1234_`), files saved by Microsoft Office. The recorded
  SHA-256 is that of msoffcrypto-tool's matching `tests/outputs/` plaintext, and
  `office_oracle.py` gets the same bytes.
- `office/lo-standard.xlsx`: LibreOffice 24.2 locking `lo-plain.xlsx` with `900101`
  (it writes Standard encryption, AES-128, SHA-1 x 50,000; probe P16 found the same).
- `zip/libarchive-*.zip`: libarchive's `test_read_format_zip_winzip_{aes128,aes256,
  aes256_stored,aes256_large}.zip.uu` (BSD-2-Clause), uudecoded; password `password`.
- `zip/zipcrypto.zip`, `zipcrypto-stream.zip`: Info-ZIP zip 3.0 here,
  `zip -X -P password zipcrypto.zip notes.txt blob.bin` and
  `cat notes.txt | zip -X -P password zipcrypto-stream.zip -` (random Korean text and
  random bytes; both set the data-descriptor bit, so the check byte is the DOS time's).
- `pdf/`: `make_pdf_fixtures.py` (pypdf user `900101` / owner `owner-pw`; `비밀번호` /
  `소유자`; owner-only copies with print permission; LibreOffice export with
  `900101` / `owner-pw`, which 24.2 writes as RC4-128 R3).

## Known answers for WinZip AES (tests/zip.rs)

Computed with hashlib's PBKDF2-HMAC-SHA1, `cryptography`'s AES-ECB over
little-endian counter blocks and hmac, salt `01 02 03 ...`:

```python
kl = 8 + 8 * strength; salt = bytes(range(1, kl // 2 + 1))
dk = hashlib.pbkdf2_hmac("sha1", pw, salt, 1000, 2 * kl + 2)
enc = ctr_le(dk[:kl], data); mac = hmac.new(dk[kl:2 * kl], enc, "sha1").digest()[:10]
expected = salt + dk[2 * kl:] + enc + mac
```
