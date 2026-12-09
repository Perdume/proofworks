#!/usr/bin/env bash
# Build the mp4kit fixtures with the local ffmpeg (6.1.1 when they were recorded)
# and record what ffprobe reads from each: the packet table and stream facts.
#
#   research/mp4kit/make_fixtures.sh <out-dir> [long]
#
# Writes <name>.mp4/.mov, <name>.packets (ffprobe -show_packets as
# stream,pts,dts,size,pos,flags) and facts.tsv. With "long", also long.mp4:
# one hour of 16x16 video at 25 fps plus 8 kHz AAC (118,126 samples) for the
# table-size gate; it is not committed (1.7 MB), the gate rebuilds it
# ("long-only" builds just that file).
set -euo pipefail
out="$1"; mkdir -p "$out"; cd "$out"
LONG=(-f lavfi -i color=c=gray:s=16x16:r=25:d=3600 -f lavfi -i anullsrc=r=8000:cl=mono -t 3600
      -c:v libx264 -preset ultrafast -g 250 -c:a aac -b:a 8k)
if [ "${2:-}" = long-only ]; then
  ffmpeg -nostdin -v error -y -threads 1 "${LONG[@]}" -fflags +bitexact -flags:v +bitexact -flags:a +bitexact long.mp4
  exit 0
fi
FF=(ffmpeg -nostdin -v error -y -threads 1)
BX=(-fflags +bitexact -flags:v +bitexact -flags:a +bitexact)
V=(-f lavfi -i testsrc2=s=64x48:r=25:d=2)
A=(-f lavfi -i sine=f=440:r=44100:d=2)
X264=(-c:v libx264 -preset veryfast -g 12)
AAC=(-c:a aac -b:a 32k)

"${FF[@]}" "${V[@]}" "${A[@]}" "${X264[@]}" "${AAC[@]}" "${BX[@]}" h264-bframes-aac.mp4
"${FF[@]}" "${V[@]}" "${A[@]}" "${X264[@]}" -x264-params bframes=0 "${AAC[@]}" "${BX[@]}" h264-nob-aac.mp4
"${FF[@]}" -display_rotation 90 -i h264-nob-aac.mp4 -c copy "${BX[@]}" rotate90.mp4
"${FF[@]}" -ss 0.5 -i h264-bframes-aac.mp4 -c copy "${BX[@]}" editlist-trim.mp4
"${FF[@]}" -i h264-bframes-aac.mp4 -itsoffset 0.3 -i h264-bframes-aac.mp4 -map 0:v -map 1:a -c copy "${BX[@]}" editlist-delay.mp4
"${FF[@]}" "${V[@]}" "${A[@]}" "${X264[@]}" "${AAC[@]}" -movflags frag_keyframe+empty_moov "${BX[@]}" frag.mp4
"${FF[@]}" "${V[@]}" "${A[@]}" -c:v libx265 -x265-params log-level=error:pools=1:frame-threads=1 -g 12 -tag:v hvc1 "${AAC[@]}" "${BX[@]}" hevc.mov
"${FF[@]}" "${V[@]}" "${X264[@]}" -an "${BX[@]}" noaudio.mp4
"${FF[@]}" "${V[@]}" "${A[@]}" "${X264[@]}" -tag:v avc3 -c:a libopus -b:a 24k "${BX[@]}" avc3-opus.mp4
"${FF[@]}" "${V[@]}" "${A[@]}" "${X264[@]}" "${AAC[@]}" -movflags negative_cts_offsets "${BX[@]}" negative-cts.mp4

if [ "${2:-}" = long ]; then
  "${FF[@]}" "${LONG[@]}" "${BX[@]}" long.mp4
fi

printf '# name\tstream\tcodec_name\twidth\theight\tsample_rate\tchannels\trotation\tlevel\n' > facts.tsv
for f in *.mp4 *.mov; do
  [ "$f" = long.mp4 ] && [ "${2:-}" != long ] && continue
  ffprobe -v error -show_entries packet=stream_index,pts,dts,size,pos,flags -of csv=p=0 "$f" \
    | cut -d, -f1-6 > "${f%.*}.packets"
  ffprobe -v error -show_entries stream=index,codec_name,width,height,sample_rate,channels,level:stream_side_data=rotation \
    -of json "$f" | python3 -c '
import json, sys
name = sys.argv[1]
for s in json.load(sys.stdin)["streams"]:
    rot = next((d["rotation"] for d in s.get("side_data_list", []) if "rotation" in d), 0)
    cols = [name, s["index"], s["codec_name"], s.get("width", 0), s.get("height", 0),
            s.get("sample_rate", 0), s.get("channels", 0), rot, s.get("level", 0)]
    print("\t".join(str(c) for c in cols))' "$f" >> facts.tsv
done
