#!/usr/bin/env bash
# Regenerate the yarn and pnpm fixture lockfiles
# (crates/lockdiff/tests/data/yarn/*.lock, crates/lockdiff/tests/data/pnpm/*.yaml)
# from the fixture projects in this directory:
#
#   research/lockdiff/fixtures/generate-yarn-pnpm.sh OUT_DIR
#
# <project>-yarn1.lock   yarn 1.22.22
# <project>-berry3.lock  Yarn 3.8.7  (@yarnpkg/cli-dist, lockfile __metadata version 6)
# <project>-berry4.lock  Yarn 4.19.0 (@yarnpkg/cli-dist, __metadata version 10, cacheKey 10c0)
# <project>-pnpm7.yaml   pnpm 7.33.7  (lockfileVersion 5.4)
# <project>-pnpm8.yaml   pnpm 8.15.9  (6.0)
# <project>-pnpm10.yaml  pnpm 10.34.9 (9.0)
# <project>-pnpm12.yaml  pnpm 12.28.0 (9.0)
#
# Like generate.sh, the output follows the registry, so it is an input and
# not an oracle: only the package managers' reading of the committed files
# (research/lockdiff/gen.py) is checked byte for byte.
#
# Every tool resolves without installing (yarn 1 has no lockfile-only mode,
# so it installs with --ignore-scripts into a scratch copy). git is pointed at
# https:// for github.com, so no ssh key is needed. Yarn 1 cannot fetch the
# `github:` shorthand over https, so its copy of `sources` names the same tag
# as a git+https URL.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$(mkdir -p "$1" && cd "$1" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export GIT_CONFIG_COUNT=2 \
  GIT_CONFIG_KEY_0=url.https://github.com/.insteadOf GIT_CONFIG_VALUE_0=ssh://git@github.com/ \
  GIT_CONFIG_KEY_1=url.https://github.com/.insteadOf GIT_CONFIG_VALUE_1=git+ssh://git@github.com/ \
  YARN_ENABLE_TELEMETRY=0 YARN_ENABLE_GLOBAL_CACHE=0 YARN_IGNORE_PATH=1 COREPACK_ENABLE_STRICT=0
failed=0

gen() { # tool project
  local tool="$1" p="$2" name="$2-$1" file dir
  dir="$work/$name"
  rm -rf "$dir"
  cp -R "$here/$p" "$dir"
  case "$tool" in
    yarn1)
      file=yarn.lock
      if [ "$p" = sources ]; then
        sed -i 's|"github:isaacs/abbrev-js#v1.1.1"|"git+https://github.com/isaacs/abbrev-js.git#v1.1.1"|' "$dir/package.json"
      fi
      (cd "$dir" && npx --yes yarn@1.22.22 install --ignore-scripts --non-interactive \
        --no-progress --cache-folder "$work/.yarn1-cache") ;;
    berry3|berry4)
      file=yarn.lock
      local v=3.8.7
      local approve=()
      # Yarn 4 asks before cloning git dependencies; Yarn 3 rejects the setting.
      [ "$tool" = berry4 ] && v=4.19.0 && approve=(YARN_APPROVED_GIT_REPOSITORIES='**')
      touch "$dir/yarn.lock"
      (cd "$dir" && env YARN_CACHE_FOLDER="$work/.$tool-cache" "${approve[@]}" \
        npx --yes -p "@yarnpkg/cli-dist@$v" yarn install --mode=update-lockfile) ;;
    pnpm*)
      file=pnpm-lock.yaml
      local v
      case "$tool" in
        pnpm7) v=7.33.7 ;; pnpm8) v=8.15.9 ;; pnpm10) v=10.34.9 ;; pnpm12) v=12.28.0 ;;
      esac
      if [ -d "$dir/packages" ]; then
        printf "packages:\n  - 'packages/*'\nlinkWorkspacePackages: true\n" >"$dir/pnpm-workspace.yaml"
      fi
      (cd "$dir" && npx --yes "pnpm@$v" install --lockfile-only --ignore-scripts \
        --store-dir "$work/.pnpm-store") ;;
  esac >"$work/$name.log" 2>&1 || { echo "FAILED $name"; tail -n 20 "$work/$name.log"; failed=1; return; }
  local ext=yaml
  [ "$file" = yarn.lock ] && ext=lock
  cp "$dir/$file" "$out/$name.$ext"
  echo "$name.$ext"
}

# TOOLS="berry3 pnpm8" limits the run to some package managers.
for p in basic basic-old sources workspaces peers; do
  for tool in ${TOOLS:-yarn1 berry3 berry4 pnpm7 pnpm8 pnpm10 pnpm12}; do
    gen "$tool" "$p"
  done
done
exit "$failed"
