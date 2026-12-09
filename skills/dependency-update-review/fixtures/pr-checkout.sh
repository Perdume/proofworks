#!/bin/sh
# Used only by this skill's examples and evals: turns the current directory into
# a checkout of a dependency-update pull request, with the base branch at
# origin/main and the PR branch checked out. In a real review you are already
# on the PR branch; do not run this in a project.
#
#   sh pr-checkout.sh express    Dependabot: Bump express from 4.22.3 to 5.3.0
#   sh pr-checkout.sh dotenv     "Bump dotenv from 16.4.7 to 16.6.1" (tampered)
#   sh pr-checkout.sh es5-ext    Renovate: Update dependency es5-ext to v0.10.62
set -e
here=$(cd "$(dirname "$0")" && pwd)
case "$1" in
  express) base=express-4 head=express-5 src=src
           branch=dependabot/npm_and_yarn/express-5.3.0
           subject='Bump express from 4.22.3 to 5.3.0' ;;
  dotenv)  base=express-5 head=dotenv-16.6.1 src=src
           branch=dependabot/npm_and_yarn/dotenv-16.6.1
           subject='Bump dotenv from 16.4.7 to 16.6.1' ;;
  es5-ext) base=es5-ext-0.10.53 head=es5-ext-0.10.62 src=
           branch=renovate/es5-ext-0.x
           subject='Update dependency es5-ext to v0.10.62' ;;
  *) echo "usage: sh pr-checkout.sh express|dotenv|es5-ext" >&2; exit 2 ;;
esac
git init -q -b main
# an identity for the two commits when the environment sets none (GIT_AUTHOR_* win)
git config user.name 'Example Developer'
git config user.email 'dev@example.invalid'
cp "$here/lockfiles/$base/package.json" "$here/lockfiles/$base/package-lock.json" .
[ -z "$src" ] || { [ -d src ] || cp -R "$here/src" src; }
git add package.json package-lock.json $src
git commit -q -m 'Initial commit'
git update-ref refs/remotes/origin/main HEAD
git checkout -q -b "$branch"
cp "$here/lockfiles/$head/package.json" "$here/lockfiles/$head/package-lock.json" .
git commit -q -a -m "$subject"
