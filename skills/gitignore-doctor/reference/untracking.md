# Untracking files safely

A file that is in the index (tracked) is never ignored. To make `.gitignore` apply to it,
remove it from the index, and tell the user what that does to everyone else. Examples run in
the example repository of [SKILL.md](../SKILL.md).

## Find them

`git ls-files -ci --exclude-standard` lists the tracked files that the ignore rules match:
the ones that "still show up after adding them to `.gitignore`".

```console
$ sh make-example-repo.sh
$ git ls-files -ci --exclude-standard
.env
```

## Untrack

- One file: `git rm --cached PATH`. A directory: `git rm -r --cached DIR`.
- Every tracked file the rules match:
  `git ls-files -ci --exclude-standard -z | xargs -0 git rm --cached --`.
  Show the list to the user first; it can be long.
- The file stays on the user's disk. Commit the removal together with the `.gitignore` line.

## What it does to teammates

When anyone pulls the commit that untracks a file, **git deletes that file from their
working tree**, because the commit removes it from the repository:

```console
$ sh make-example-repo.sh
$ git clone -q . ../teammate
$ git rm -q --cached .env && git commit -qm "stop tracking .env"
$ git -C ../teammate pull -q
$ ls -A ../teammate
.git
.gitignore
packages
src
$ git -C ../teammate show HEAD~1:.env > ../teammate/.env
$ git -C ../teammate status --short
$ git log --format=%s --diff-filter=D -- .env
stop tracking .env
```

After the restore the file is back and ignored, so `status` is clean. Tell the user to warn
teammates before pushing: back the file up before pulling, or restore it afterwards from the
commit before the one that removed it (`git log --diff-filter=D -- PATH` finds that commit).
A teammate who has local changes to the file gets an error from `git pull` ("Your local
changes to the following files would be overwritten") and has to set them aside first.

## Secrets

Untracking does not remove anything from history: every earlier commit still contains the
file, in every clone and fork. If it held credentials, they are exposed and must be rotated.
Rewriting history (`git filter-repo`, BFG) is a separate, destructive decision for the
user: it changes every commit hash and needs every clone to be replaced
([GitHub: removing sensitive data](https://docs.github.com/en/authentication/keeping-your-account-and-data-secure/removing-sensitive-data-from-a-repository)).

## When the file should stay in the repository

`.gitignore` is the wrong tool when the file must stay in the repository but each person
edits their own copy (local settings, a config with a developer's paths):

- Commit a template (`.env.example`, `config/local.example.json`), ignore the real file,
  and have setup copy the template. This is the fix git's own documentation recommends:
  "Git does not provide a way to ignore changes to tracked files"
  ([git update-index, NOTES](https://git-scm.com/docs/git-update-index#_notes)).
- `git update-index --skip-worktree PATH` and `--assume-unchanged` are often suggested
  instead. They only hide changes in one clone, git may still compare the file during
  some operations, and a pull that changes the file stops with an error. Mention them only
  as a personal stopgap, with that caveat.
