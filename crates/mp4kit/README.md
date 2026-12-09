# mp4kit

Read and write the **MP4 / QuickTime MOV container** without decoding a
frame. Zero dependencies, `no_std` + `alloc`, `#![forbid(unsafe_code)]`,
builds for `wasm32-unknown-unknown`, so the same code runs in a CLI and in a
single offline HTML page.

It is the container engine of the Anollim tool `vidshrink` (make a video
smaller, in the browser): mp4kit says where every frame and audio packet is,
when it is shown and whether it is a key frame; the browser's WebCodecs
decodes and re-encodes the video; mp4kit writes the new frames and the
untouched AAC packets into a new MP4 with the index in front.

| side | boxes |
|---|---|
| read | `ftyp`; `moov/mvhd`; `trak/tkhd` (matrix → clockwise rotation); `edts/elst` (v0, v1); `mdia/mdhd` (timescale, language), `hdlr`; `stsd`: avc1/avc3 + `avcC`, hvc1/hev1 + `hvcC`, mp4a + `esds` (also inside QuickTime `wave`, sound description v0/v1/v2), Opus + `dOps`, vp09 + `vpcC`, av01 + `av1C`, fLaC, alac; `stts`, `ctts` (v0 and signed v1), `stss`, `stps`, `sbgp rap `, `stsz`, `stz2`, `stsc`, `stco`, `co64`; fragments: `mvex/trex`, `moof/traf/tfhd/tfdt/trun` (base-data-offset, default-base-is-moof, implicit offsets) |
| write | `ftyp`, `moov` first (faststart), one `mdat` (64-bit size past 4 GiB); sample entries built from a configuration record (`avc1`/`avc3` + `avcC`, `hvc1`/`hev1` + `hvcC`, `vp09`, `av01`, `mp4a` with a fresh `esds` and bitrates, `Opus` + `dOps`), any other entry copied as read; `stts`, `ctts` (v1 when an offset is negative), `stss`, `stsc`, `stsz`, `stco` or `co64`, `elst`, the `tkhd` matrix as given |

The codec string of every track is the RFC 6381 form WebCodecs and
`canPlayType` take (`avc1.64001f`, `hvc1.1.6.L93.B0`, `mp4a.40.2`, `opus`,
`vp09.00.10.08`, `av01.0.04M.08`), and `codec_config` is the `description`
a WebCodecs decoder wants (the `avcC` / `hvcC` payload, or the AAC
AudioSpecificConfig).

## The timeline is FFmpeg's

`Movie::samples` gives the tables as stored (decode order, media time).
`Movie::packets` gives the presentation timeline computed the way FFmpeg
6.1's `mov` demuxer computes it, so `ffprobe -show_packets` is an oracle
packet for packet (position, size, pts, dts, key, discard):

- timestamps start at minus the DTS shift (the largest negative composition
  offset; FFmpeg leaves the last two `ctts` entries out);
- each non-empty edit starts decoding at the last key frame at or before its
  media time (audio: up to one second earlier, for decoder pre-roll), stops
  after the first key frame past its end (one more with B-frames), and flags
  what falls outside as discard; AAC priming that straddles the start is kept
  and the timeline moved back by the skipped part;
- discarded samples before an edit's first shown one get timestamps counted
  back from it; video then moves so its first shown frame starts at the sum
  of leading empty edits;
- fragmented files (empty `moov` tables): timestamps are the fragment decode
  times minus the first edit's media time; a sample whose time does not move
  past the previous fragment's is discarded.

## Use

```rust
use mp4kit::{Movie, Muxer, MuxOptions, Part, Payload, SampleMeta, TrackInfo, Kind};

let movie = Movie::open(&file)?;            // file: anything implementing Source
for (i, t) in movie.tracks().iter().enumerate() {
    // t.kind, t.codec ("avc1.64001f"), t.codec_config, t.width, t.height,
    // t.rotation (clockwise), t.timescale, t.sample_rate, t.channels, t.edits
    for s in movie.samples(i) { /* s.offset, s.size, s.dts, s.cts, s.duration, s.key */ }
    let shown = movie.packets(i)?;          // pts / dts / discard as FFmpeg plays it
}

// New H.264 from WebCodecs (timestamps in microseconds) + the original AAC copied.
let mut v = TrackInfo::new(Kind::Video, *b"avc1", avcc_from_encoder, 1_000_000);
v.width = 1280;
v.height = 720;
let v = v.with_rotation(movie.track(0).unwrap().rotation);
let mut mux = Muxer::new(MuxOptions::default());
let vid = mux.add_track(&v)?;
let aud = mux.add_track(movie.track(1).unwrap())?;   // AAC: same config, edits (priming) kept
mux.push(vid, SampleMeta { dts: 0, cts: 0, duration: 33_333, key: true }, Payload::Bytes(chunk))?;
for s in movie.samples(1) {
    let meta = SampleMeta { dts: s.dts, cts: s.cts, duration: s.duration, key: s.key };
    mux.push(aud, meta, Payload::Ref { source: 0, offset: s.offset, len: s.size })?;
}
let parts: Vec<Part> = mux.finish()?;     // head bytes, then samples in storage order
```

`Payload::Ref` means "these bytes are in your source number `source` at
`offset`": the muxer never holds them, and `finish` returns them as
`Part::Ref` ranges (adjacent ones merged). In a browser the parts become one
`Blob`: `Part::Bytes` as `Uint8Array`, `Part::Ref` as
`file.slice(offset, offset + len)` (or a slice of the encoder's output
buffers when you number them as sources), so neither the original file nor
the audio passes through WASM memory.

`Source` is two methods, `size()` and `read_at(offset, buf) -> bool`; the
reader only fetches box headers, the `moov` and each `moof`. In a Web Worker,
`FileReaderSync.readAsArrayBuffer(file.slice(a, b))` implements it
synchronously from a host import.

Times: `SampleMeta` and `Sample` are media times in the track's timescale
(before the edit list). The muxer starts each track's decode times at 0 and
shifts the edits' media times with it. A last edit of length 0 (how
fragmented files say "to the end") is written out as the real length.

## CLI

```
mp4kit info <file>                 brands, timescale and tracks as JSON
mp4kit samples <file> [track]      track, index, offset, size, dts, cts, duration, key
mp4kit packets <file>              stream,pts,dts,size,pos,flags as ffprobe prints them
mp4kit remux <in> <out> [--gap N]  every writable track into a faststart MP4
```

Exit status: 0 ok, 1 input rejected (not MP4, no `moov`, a cap reached),
2 usage or I/O error. `remux` drops samples of fragments that overlap in time
(FFmpeg discards them too; a progressive file cannot hold them) and says so.

## Caps

`Limits` (defaults): `moov` up to 256 MiB, one `moof` up to 64 MiB, at most
4,194,304 samples and never more samples than the input has bytes, 256
tracks, 65,536 edits, 1,048,576 top-level boxes; the timeline never has more
packets than the input has bytes. Counts are cut to what their box can hold
before anything is allocated. Peak heap for a whole open + timeline + remux
pass stays under 160 bytes per input byte + 1 MiB (the gate measures it on
every truncated and mutated file; the worst real case, as many samples as
bytes, uses about 105).

## Gate

`make verify.mp4kit` (about 30 s on 4 vCPU): hygiene, `no_std` and wasm32
builds; tests on 11 recorded fixtures (ffmpeg 6.1.1 and a Chromium
MediaRecorder clip) whose every packet must equal the recorded ffprobe row;
faststart remux of each (same samples, bytes and timeline, a fixed point);
one hour of tables, `co64` past 4 GiB and a 5 GiB `mdat`; every truncation,
40,000 mutations and hand-made lies without a panic under the heap cap; and,
when ffmpeg is installed, a live oracle: ffprobe on every fixture, ffprobe
and `ffmpeg -f null` on every file the tests wrote, 60 fresh random edit-list
variants, and a one-hour 25 fps + AAC file (118,126 packets).
`make verify-full.mp4kit` adds fixture rebuilds with today's ffmpeg (drift),
a million mutations, 1,000 edit-list variants, a full decode of the one-hour
remux, a 4.4 GB sparse remux with `co64`, and a fresh MediaRecorder clip.
Scripts: `research/mp4kit/` (`make_fixtures.sh`, `record.js`, `oracle.py`).

## Not covered

- QuickTime uncompressed audio that FFmpeg regroups into 1024-sample packets
  (`stts` delta 1): `packets` lists the stored samples instead.
- A video track with an empty `stss`: FFmpeg finds key frames by parsing the
  bitstream; here only the first sample is key.
- Several sample descriptions in one track: the first is reported.
- Compressed `moov` (`cmov`) is refused; encrypted tracks (`encv`, `enca`)
  are listed but not decrypted.
- Negative composition offsets in fragments: FFmpeg's DTS shift grows as it
  reads fragments; here it is the whole file's.
- The writer makes one progressive file (no fragments) with one sample
  description per track.
