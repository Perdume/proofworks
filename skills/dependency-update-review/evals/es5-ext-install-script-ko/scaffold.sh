#!/usr/bin/env bash
# Seeds the empty workspace with the pull request this case reviews: a git
# checkout of the PR branch with the base branch at origin/main.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
sh "$here/../../fixtures/pr-checkout.sh" es5-ext
