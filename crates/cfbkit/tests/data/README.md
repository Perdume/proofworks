# cfbkit fixtures

Made by `research/cfbkit/make_fixtures.py`; `expected.tsv` is what LibreOffice 24.2's own
compound file reader (`com.sun.star.embed.OLESimpleStorage`) lists in each file: path
(control characters as `\xNN`, storages end in `/`), size and SHA-256.

| file | made by | what it covers |
|---|---|---|
| `lo-sheet.xls` | LibreOffice, Excel 97 filter | BIFF8 workbook: one large stream, small summary streams |
| `lo-letter.doc` | LibreOffice, Word 97 filter | every stream under 4096 bytes (mini stream only) |
| `lo-locked.xlsx` | LibreOffice, password `900101` | encrypted Office file (`EncryptionInfo`, `EncryptedPackage`) |
| `py-v3.cfb` | `research/cfbkit/pycfb.py` | another writer's layout: nested and empty storages, empty stream, Hangul names |
| `py-v4.cfb` | `research/cfbkit/pycfb.py` | the same map with 4096-byte sectors (version 4); LibreOffice cannot read version 4, so its expectation comes from pycfb's reader and equals `py-v3.cfb`'s |

All content is synthetic.
