# inkmask

Keep the ink of a scanned or photographed **seal (도장) or signature** and make
the paper transparent: shadows and lighting slopes divided out, the ink colour
found, a clean cut with soft edges, specks removed, and the colour as it would
print on white paper. Zero dependencies, `no_std` + `alloc`,
`#![forbid(unsafe_code)]`, integer arithmetic on every pixel, so the
`wasm32-unknown-unknown` build gives the same bytes as the native one (checked
on every gate run).

It is the engine of the Anollim tool `stampcut` (도장·서명 배경 제거): a
transparent PNG of a seal for an estimate or a contract, made in the browser
without uploading the seal anywhere. The caller decodes the picture; inkmask
takes and returns RGBA pixels.

![a photo of a square seal stamped over printed text, with a shadow across it; next to it the seal alone on a transparent background](../../research/inkmask/sample/before-after.jpg)

*A synthetic photo (JPEG, shadow, paper texture, black text under the seal)
and what `extract` with default options makes of it. Where the seal covers
the toner the toner wins, so those pixels are not kept.*

| step | what it does |
|---|---|
| paper | per block, the brightest fifth of the pixels; blocks off the page's paper tint or much darker than their neighbours are ink and are filled in from around them (push-pull pyramid); then blocks a quarter that size follow hard shadow edges, and across such an edge each pixel takes the paper whose brightness matches its own |
| ink colour | dark pixels sorted into red, blue, other and grey; `Auto` takes the heaviest colourful group when it is a tenth of the ink or more (a red seal over black printed text is red), else grey; refined to the darkest quarter of every pixel on that colour's line, so the dark middle of a thin pen line counts even after JPEG has blurred its colour away |
| score | in paper-divided space a pixel is `white - a (white - ink)`: the projection gives the coverage `a`, the distance off the line lowers it, and a pixel nearer another ink's line (the black text under the seal) is not this ink |
| cut | Otsu's threshold on the score, kept within 120..=144 (47 % to 56 % coverage); `softness` ramps the alpha around it without moving the mask |
| specks | 8-connected ink blobs under `min_speck` pixels go; soft edge pixels stay only when they touch kept ink |
| colour | edge pixels get the paper unmixed (colour divided by coverage), or every kept pixel is painted `recolor` |

## Use

```rust
use inkmask::{extract, Ink, Options};

// rgba: width * height * 4 bytes, from the browser's canvas or any decoder
let out = extract(width, height, &rgba, &Options::default())?;
out.rgba;        // same size, straight alpha, paper fully transparent (0, 0, 0, 0)
out.bbox;        // Some((x, y, w, h)): crop here for a tight PNG
out.ink;         // the ink colour kept, as on white paper
out.paper;       // the paper colour
out.auto_threshold; // Otsu's cut; out.threshold is the one used
out.ink_pixels;  // pixels with alpha >= 128

// a blue signature next to black printed text, hard edges, everything in navy
let o = Options { ink: Ink::Blue, softness: 0, recolor: Some([20, 40, 120]), ..Options::default() };
// the colour picked on the picture (an edge pixel is fine)
let o = Options { ink: Ink::Rgb([231, 120, 128]), ..Options::default() };
```

| option | default | meaning |
|---|---|---|
| `ink` | `Auto` | `Auto`, `Red` (인주), `Blue`, `Black`, `Rgb([r, g, b])` picked on the picture |
| `threshold` | `None` | cut on the 0..=255 score; `None`: Otsu's (`auto_threshold`) |
| `softness` | 35 | 0 hard edge .. 100 soft; never changes which pixels have alpha >= 128 |
| `flatten` | `true` | even out lighting slopes and shadows (off: one paper colour for the whole picture) |
| `min_speck` | `None` | remove ink blobs under this many pixels; `None`: `max(4, pixels / 250,000)`; `Some(0)`: no clean-up at all |
| `recolor` | `None` | paint every kept pixel this colour, alpha unchanged |

Errors: `BadSize` (buffer is not `width * height * 4` bytes, or a side is 0),
`TooLarge` (over `MAX_PIXELS`, 64 megapixels).

## Command line

```console
$ magick research/inkmask/sample/seal-photo.jpg pam:- | inkmask --json --trim - seal.pam
{"input":"-","ok":true,"findings":[],"width":640,"height":480,"ink":"#af2c44","paper":"#c0bbb1","threshold":122,"auto_threshold":122,"bbox":[115,3,424,424],"ink_pixels":42618}
$ magick seal.pam seal.png
```

(`convert` instead of `magick` on ImageMagick 6.)

Input is 8-bit Netpbm (PAM with or without alpha, PPM, PGM); output is PAM
RGB_ALPHA, or the alpha plane as PGM with `--mask`. `--ink`, `--threshold`,
`--softness`, `--no-flatten`, `--min-speck`, `--recolor` set the options.
Without file names it reads standard input and writes standard output.
Exit status 0 done, 1 the input is not a picture inkmask reads (format,
size), 2 bad usage or a file that cannot be read or written. `--json` follows
[CLI.md](../../CLI.md): `input`, `ok` and `findings` (`inkmask/no-ink`, or
`inkmask/not-a-picture` on an `ok: false` line) before the report.

## Gate (`make verify.inkmask`, about 40 s cold on 4 vCPU)

Synthetic scenes drawn from signed distance functions, so every pixel's true
ink coverage is known: round and square seals (a third of the square ones
carved the other way, solid red with paper strokes) with Hangul-like glyphs,
a seal stamped over lines of black printed text, blue and black pen
signatures, and blank paper. Each gets a paper tint and fibre texture, a
lighting slope, half of them a shadow (3 to 40 px penumbra), a colour cast,
sensor noise, uneven seal paste, and 80 % a JPEG round trip at quality 50..95
with 4:2:0 chroma. The truth is coverage >= 50 %; where the seal and the
printed text overlap the pixel does not count (the toner hides the seal).

| kind | mean IoU (bar) | lowest IoU (bar) | Pillow JPEG: mean / lowest | stand-in it replaces: mean / lowest |
|---|---|---|---|---|
| round seal | 0.990 (0.98) | 0.976 (0.95) | 0.988 / 0.970 | 0.973 / 0.198 |
| square seal | 0.994 (0.98) | 0.974 (0.95) | 0.993 / 0.978 | 0.985 / 0.340 |
| seal over printed text | 0.990 (0.98) | 0.969 (0.92) | 0.989 / 0.969 | 0.973 / 0.212 |
| blue pen signature | 0.975 (0.96) | 0.929 (0.88) | 0.973 / 0.940 | 0.674 / 0.030 |
| black pen signature | 0.979 (0.96) | 0.925 (0.88) | 0.977 / 0.912 | 0.795 / 0.036 |
| blank paper | no ink pixel (bar: none) | | none | |

200 scenes per kind (seed 0) with default options; the same with the ink
named gives the same numbers. "Pillow JPEG" is 100 scenes per kind sent
through Pillow's real JPEG codec (libjpeg, quality 50..95, 4:2:0) and the CLI
instead of the test's own JPEG round trip. The stand-in is the engine the
stamp app used before this one (`research/inkmask/stand_in.rs`). The quick
gate runs 50 per kind in both modes, `verify-full` 500 per kind with a random
seed; while tuning, 15 seeds x 500 scenes x 6 kinds x 2 modes (90,000 runs)
all held the bars, the lowest single scene being 0.906 (a 2 px pen line at
JPEG quality 50). Ink 3 px or more from any true ink is under 0.1 % of the ink
in every kind.

Also in the quick gate: 4,000 random pictures with random options plus
extreme shapes (1 x 1 to 5000 x 2, transparent, constant, mutated scenes) with
every output invariant checked; softness never moves the mask, a higher cut or
speck size only removes ink, paper colour and exposure do not change the mask;
192 outputs pinned in `tests/data/digest.txt`, and the same 192 run in Node
from the wasm32 build give the same bytes (`research/inkmask/wasmcheck`).

Speed: a 12-megapixel picture (4000 x 3000) in about 0.5 s on one core of the
gate machine (25 MP/s), peak heap 1.7x the input (the output buffer
included).

## Limits

- The ink has to differ from the paper by colour or darkness: an ink lighter
  than 175 in its darkest channel (after the paper is divided out) is not
  found by `Auto`; pick it with `Ink::Rgb` or set `threshold`.
- Hard-edged shadows are followed to a few pixels; a grey pencil stroke much
  wider than a quarter block can be taken for shadow. Crop to the seal first
  (the app does): a table or a second sheet in the picture is not paper.
- Where a seal covers black toner the pixel is the toner's; that part of the
  seal is lost, as it is on the paper.
