# maskcheck research: fixture generators and the photo sweep

Scripts behind [crates/maskcheck](../../crates/maskcheck)'s gate. They use only what this environment
already has (Python 3.13 + Pillow, numpy, pypdf, reportlab; LibreOffice for one PDF) and the 10th-round
probes in [`../nondev/probes10/`](../nondev/probes10/), whose generators they load instead of copying.
Run them with `python3 -I`, writing into a separate folder.

```sh
python3 -I research/maskcheck/mk_images.py crates/maskcheck/tests/data [--check]     # P32 box fragments, thumbnails
python3 -I research/maskcheck/mk_paintlogs.py crates/maskcheck/tests/data [--check]  # P33 paint logs, revision PDFs
python3 -I research/maskcheck/difflib_cases.py [seed] [count] > crates/maskcheck/tests/data/difflib.jsonl
python3 -I research/maskcheck/imgsweep.py target/release/maskcheck /tmp/sweep [cards]
```

- `mk_images.py`: the P32 card (seed 999) masked 15 ways (opaque black at JPEG quality 50/60/75/85/95,
  semi-transparent 80/90/95/98 %, mosaic 8/12/16 px, blur 3/6 px, unmasked), each cut to its box plus 12
  px, in grey; `images.tsv` says what each one is. Plus the masked card at half size with two 160×101
  thumbnails, one made before masking, one after.
- `mk_paintlogs.py`: the P33 trap and correct PDFs, built by P33's own builders (loaded from
  `p33_pdfcover.py`), read by `record()`, which is P33's content-stream reader writing each filled
  path as painted (subpaths, clip, glyph clip) so the engine's own rules are tested. Glyphs carry boxes
  only. Image pixels go in as tiles around the places the engine looks. Two Hancom-shaped pages (gradient
  text under a glyph clip, a band under a `re W n` clip, 2.5 pt strips) and two hand-made PDFs (an
  incremental save, a linearized file) for the revision check. `pdflogs.tsv` holds what P33's `check()`
  found on each, which the gate must reproduce.
- `difflib_cases.py`: random pairs and edits of each other with CPython's `SequenceMatcher(None, a, b,
  autojunk=False).get_opcodes()`.
- `imgsweep.py`: 100 cards × 11 ways through the CLI, with and without the box given, and both
  thumbnails; fails when an opaque fill is not called opaque or anything else is, when a thumbnail is
  judged wrong, or when something not opaque is reported where nothing was covered.

Nothing here recovers anything; the recovery measurements are P32's and P33's, in `../nondev/probes10/`.
