# research/vcardkit

* `make_fixtures.py` — writes `crates/vcardkit/tests/data/export/*.vcf` and
  `lint/*.vcf` (`make -C crates/vcardkit fixtures`). Standard library only.
  The exports are made in the shapes the apps write, from their public
  documentation and exported samples: Apple Contacts (vCard 3.0, `item1.`
  groups with `X-ABLabel`, `X-ABADR`, folded base64 `PHOTO`, `BDAY` with
  `X-APPLE-OMIT-YEAR=1604`, a company card with an empty `N`), Google
  Contacts (3.0, `CATEGORIES:myContacts`, custom labels), Samsung/Android
  (2.1, every octet of Korean text as `=XX` with a soft line break every 67
  encoded characters, also inside a character, base64 photo lines led by
  spaces and ended by a blank line) and Outlook (2.1, `CHARSET=utf-8` 8-bit
  text, `LABEL` in quoted-printable). The broken files are one per kind of
  problem (an Outlook file in `ks_c_5601-1987`, octets that are not UTF-8,
  a UTF-16 file as old macOS Address Book wrote them, folds that cut a
  syllable, structure, names, numbers, 2.1 and 3.0 slips, line ends). Every
  name, number and address is made up.
* `oracle.py` — Python's vobject (pinned in `requirements.txt`) as an
  independent reader: `read FILE...` prints one tab-separated line per
  contact, the same line `crates/vcardkit/tests/oracle.rs` prints from
  `vcardkit::read`. `write DIR N SEED` writes N random files of Korean
  contacts: two in three by vobject (vCard 3.0), one in three by a vCard 2.1
  writer in the script whose quoted-printable soft breaks fall anywhere,
  also inside a character.
* `compare.sh [N] [SEED]` — part of `make verify-full` in `crates/vcardkit`:
  vobject re-reads the committed corpus and must print
  `crates/vcardkit/tests/data/oracle/python.tsv` exactly; then each writer
  makes N fresh files and both readers must read all 2N the same way. The
  venv is kept in `target/vcardkit-venv`.

The committed corpus (`tests/data/oracle/`): 24 files from `oracle.py write
… 24 20261211` and 24 from vcardkit (`VCARDKIT_GEN_DIR=… VCARDKIT_GEN_N=24
VCARDKIT_SEED=20261211 cargo test -p vcardkit --test oracle env_write_dir`),
read with the four exports: 119 contacts in vCard 2.1, 3.0 and 4.0.

## How vobject is used, and the one place it is not followed

`readComponents(…, transform=False, allowQP=True)` does the parsing:
unfolding, quoted-printable soft breaks and decoding by `CHARSET`, groups,
parameters (2.1 bare ones in `singletonparams`) and TEXT unescaping. The
script only picks values out. N and ADR parts are split with
`vobject.vcard.splitFields` in vCard 3.0 and 4.0 (a part split into a list
at commas is joined back with `,`) and with `splitComponents` in 2.1, which
has no comma lists: `splitFields` drops a trailing empty list item, so a 2.1
given name `a,` would read as `a` (found by the first committed corpus;
vcardkit keeps the comma).

Seeds tried before committing: `compare.sh 300` with seeds 1, 2 and 3, and
`compare.sh 3000 777` (6,000 files, 13,364 contacts), all identical.
