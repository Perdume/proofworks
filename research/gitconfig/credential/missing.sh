#!/bin/bash
# What git does with a credential helper that is not installed: for each
# form (a name, git credential-<name>; an absolute path; a ! shell
# command), configure it before a helper that logs itself, and run
# `git credential fill`. git prints an error and goes on with the next
# helper (FINDINGS.md §24). GIT=... selects git (GIT_EXEC_PATH too).
set -u
G="${GIT:-git}"
W=$(mktemp -d)
cat > "$W/h.sh" <<'H'
#!/bin/sh
echo "ran $1" >> "$CRED_LOG"; cat >/dev/null
H
chmod +x "$W/h.sh"
echo "# $($G --version)"
for helper in "nosuch" "nosuch --opt" "osxkeychain" "manager-core" "/nonexistent/helper" \
              "!nosuch-cmd" "cache --timeout=1" "store --file=$W/nofile"; do
  printf '[credential]\n\thelper = %s\n\thelper = !%s after\n' "$helper" "$W/h.sh" > "$W/global"
  : > "$W/log"
  err=$(printf 'url=https://example.com/r\n\n' | env -u GIT_CONFIG_COUNT -u GIT_CONFIG_PARAMETERS \
        HOME="$W" XDG_CONFIG_HOME="$W" GIT_CONFIG_GLOBAL="$W/global" GIT_CONFIG_NOSYSTEM=1 \
        GIT_TERMINAL_PROMPT=0 CRED_LOG="$W/log" "$G" credential fill 2>&1 | grep -v 'could not read')
  echo "[${helper//$W/W}] then: $(tr '\n' ' ' < "$W/log")| ${err//$W/W}"
done
rm -rf "$W"
