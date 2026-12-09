#!/usr/bin/env bash
# Runtime check (needs a Docker daemon, no network): builds each case in
# cases/ with `docker build` and runs it, printing the uid the container
# process actually gets, next to dockerguard's verdict.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$here/../../.."
dg="$root/target/release/dockerguard"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp "$here/whoami.go.txt" "$work/main.go"
(cd "$work" && go mod init whoami >/dev/null 2>&1 && CGO_ENABLED=0 go build -o whoami . && cp whoami sh)
printf 'root:x:0:0:root:/:/bin/sh\napp:x:1000:1000::/:/bin/sh\n' > "$work/passwd"
printf 'FROM scratch\nCOPY whoami /whoami\nCOPY sh /bin/sh\nCOPY passwd /etc/passwd\nENTRYPOINT ["/whoami"]\n' > "$work/Dockerfile.base"
DOCKER_BUILDKIT=1 docker build --network none -q -t dg-base -f "$work/Dockerfile.base" "$work" >/dev/null
printf '%-30s %-40s %s\n' case "runtime (docker run)" "dockerguard DG201"
for f in "$here"/cases/*.Dockerfile; do
  name="$(basename "$f" .Dockerfile)"
  if out="$(DOCKER_BUILDKIT=1 docker build --network none -q -t "dg-case-$name" -f "$f" "$work" 2>&1)"; then
    uid="$(docker run --rm --network none "dg-case-$name" 2>/dev/null | tr -d '\r' || echo run-failed)"
  else
    uid="build-failed"
  fi
  verdict="$("$dg" lint --fail-on never "$f" | grep -o 'DG201' | head -1 || true)"
  printf "%-30s %-40s %s\n" "$name" "$uid" "${verdict:-not-root}"
done
