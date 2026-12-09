#!/usr/bin/env bash
# curl as a producer (-F). Filenames with a quote go through ;filename="...".
#   curl.sh BASE_URL
set -euo pipefail
B="$1"; T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
printf 'hello file\n' > "$T/a.txt"
printf '\x89PNG\r\n\x1a\n' > "$T/p.png"
printf 'x' > "$T/x.txt"
python3 -c 'import sys; sys.stdout.buffer.write(bytes(range(256)))' > "$T/data.bin"
printf '1' > "$T/1"; printf '2' > "$T/2"
c() { curl -s -o /dev/null "$@"; }
c -F 'title=hello' -F "upload=@$T/a.txt;filename=a.txt;type=text/plain" "$B/curl/simple"
c -F 'korean=안녕하세요' -F 'emoji=😀' -F "photo=@$T/p.png;filename=사진.png;type=image/png" "$B/curl/unicode"
c -F 'quote=say "hi"' --form-string $'note=line1\r\nline2' -F 'empty=' -F "weird=@$T/x.txt;filename=\"a\\\"b.txt\";type=text/plain" "$B/curl/tricky"
c -F 'n=1' -F "blob=@$T/data.bin;filename=data.bin;type=application/octet-stream" "$B/curl/binary"
c -F 'tags[]=a' -F 'tags[]=b' -F "files=@$T/1;filename=one.txt;type=text/plain" -F "files=@$T/2;filename=two.txt;type=text/plain" "$B/curl/multi"
