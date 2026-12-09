#!/usr/bin/env bash
# Build the vidshrink test videos with the local ffmpeg (6.1.1 when recorded).
#
#   research/vidshrink/make_fixtures.sh small <out-dir>   the committed 2-second clips
#                                                         (apps/vidshrink/tests/fixtures)
#   research/vidshrink/make_fixtures.sh big <out-dir>     the browser gate's phone-sized
#                                                         videos (not committed, ~70 MB)
#
# small: land (H.264 with B-frames + AAC), portrait (rotation 90), vfr (QuickTime,
# timescale 600, uneven frame times, like an iPhone), silent (no sound), hevc
# (HEVC + AAC: the browser here cannot decode it), frag (fragmented MP4 like a
# browser or screen recorder writes), trim (edit list that starts mid-GOP).
# big: big-1080 (1080p 30 s, H.264 High + AAC 128k, ~12 Mb/s with film grain),
# big-portrait (1080p coded, rotation 90, 10 s), big-vfr (720p QuickTime VFR,
# 10 s), big-silent (720p, no sound, 10 s).
set -euo pipefail
what="$1"; out="$2"; mkdir -p "$out"; cd "$out"
FF=(ffmpeg -nostdin -v error -y -threads 1)
BX=(-fflags +bitexact -flags:v +bitexact -flags:a +bitexact)
X264=(-c:v libx264 -preset veryfast -pix_fmt yuv420p)

if [ "$what" = small ]; then
  V=(-f lavfi -i testsrc2=s=320x180:r=25:d=2)
  A=(-f lavfi -i sine=f=440:r=44100:d=2)
  AAC=(-c:a aac -b:a 48k -ac 2)
  "${FF[@]}" "${V[@]}" "${A[@]}" "${X264[@]}" -g 25 "${AAC[@]}" "${BX[@]}" land.mp4
  "${FF[@]}" -display_rotation 90 -i land.mp4 -c copy "${BX[@]}" portrait.mp4
  "${FF[@]}" -f lavfi -i testsrc2=s=320x240:r=30:d=2 -f lavfi -i sine=f=330:r=48000:d=2 \
    -vf "select='not(eq(mod(n\,7)\,3))'" -fps_mode passthrough "${X264[@]}" -g 30 -bf 0 \
    -video_track_timescale 600 -c:a aac -b:a 32k -ac 1 -f mov "${BX[@]}" vfr.mov
  "${FF[@]}" "${V[@]}" "${X264[@]}" -g 25 -bf 0 -an "${BX[@]}" silent.mp4
  "${FF[@]}" "${V[@]}" "${A[@]}" -c:v libx265 -x265-params log-level=error:pools=1:frame-threads=1 \
    -g 25 -tag:v hvc1 "${AAC[@]}" "${BX[@]}" hevc.mov
  "${FF[@]}" "${V[@]}" "${A[@]}" "${X264[@]}" -g 25 "${AAC[@]}" -movflags frag_keyframe+empty_moov "${BX[@]}" frag.mp4
  "${FF[@]}" -ss 0.5 -i land.mp4 -c copy "${BX[@]}" trim.mp4
elif [ "$what" = big ]; then
  GRAIN="noise=alls=12:allf=t"
  AAC=(-c:a aac -b:a 128k -ac 2)
  "${FF[@]}" -f lavfi -i "testsrc2=s=1920x1080:r=30:d=30,$GRAIN" -f lavfi -i "sine=f=440:r=48000:d=30" \
    -threads 0 "${X264[@]}" -profile:v high -b:v 12M -maxrate 14M -bufsize 20M -g 60 "${AAC[@]}" big-1080.mp4
  "${FF[@]}" -f lavfi -i "testsrc2=s=1920x1080:r=30:d=10,$GRAIN" -f lavfi -i "sine=f=550:r=48000:d=10" \
    -threads 0 "${X264[@]}" -profile:v high -b:v 12M -g 60 "${AAC[@]}" big-portrait-src.mp4
  "${FF[@]}" -display_rotation 90 -i big-portrait-src.mp4 -c copy big-portrait.mp4
  rm big-portrait-src.mp4
  "${FF[@]}" -f lavfi -i "testsrc2=s=1280x720:r=30:d=10,$GRAIN" -f lavfi -i "sine=f=330:r=44100:d=10" \
    -vf "select='not(eq(mod(n\,7)\,3))'" -fps_mode passthrough -threads 0 "${X264[@]}" -bf 0 -b:v 8M -g 30 \
    -video_track_timescale 600 "${AAC[@]}" -f mov big-vfr.mov
  "${FF[@]}" -f lavfi -i "testsrc2=s=1280x720:r=30:d=10,$GRAIN" -threads 0 "${X264[@]}" -b:v 6M -g 60 -an big-silent.mp4
else
  echo "usage: make_fixtures.sh small|big <out-dir>" >&2; exit 2
fi
