# Turns this directory into the example repository that the console blocks of
# SKILL.md and reference/*.md run in. Not part of the procedure: in a real
# repository, skip this step.
#
# The story: .env was committed before .gitignore listed it, and the user has
# changed it since. .git/info/exclude holds the user's own pattern for vim swap
# files. Everything else is untracked.
#
# (proofworks tracks these fixture files with `git add -f`, because the
# fixture's own .gitignore ignores several of them.)
set -e
git -c init.defaultBranch=main init -q
printf '*.swp\n' > .git/info/exclude
git add .gitignore src packages/web/.gitignore packages/web/src
git add -f .env
git commit -qm 'initial commit'
printf 'API_KEY=dev-only\n' >> .env
rm -f make-example-repo.sh
