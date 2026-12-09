# Finding the official changelog of a major change

Link what the package's maintainers published, for the exact range the PR crosses, and only
links you have opened. Do not reconstruct a changelog from memory: release notes are the one
part of this review a model reliably gets wrong, and they change after its training.

## 1. Ask the registry where the source lives

```sh
npm view express@5.3.0 repository.url repository.directory homepage
# repository.url = 'git+https://github.com/expressjs/express.git'
# homepage = 'https://expressjs.com/'
```

(Needs network access. `repository.directory` appears for packages published from a
monorepo; their changelog usually sits in that directory.) Turn
`git+https://github.com/OWNER/REPO.git` into `https://github.com/OWNER/REPO`.

The `repository` field is written by whoever published the package, and npm does not check
it unless the version was published with provenance (`npm view NAME@VERSION
dist.attestations` then lists a provenance attestation that ties the tarball to a source
repository and build). Otherwise treat it as "where the publisher says the source is".

## 2. Look in this order

1. **A release for the new version's tag.** With the GitHub CLI:
   `gh api repos/OWNER/REPO/releases/tags/v5.3.0 --jq .html_url`. Tags are spelled
   differently across projects (`v5.3.0`, `5.3.0`, `express@5.3.0` in monorepos); when the
   first try is a 404, list them: `gh api 'repos/OWNER/REPO/releases?per_page=100' --jq
   '.[].tag_name'`.
2. **A changelog file** on the default branch: `CHANGELOG.md`, `HISTORY.md`, `History.md`,
   `CHANGES.md`, `NEWS.md` (in `repository.directory` for a monorepo package). See what
   exists with `gh api repos/OWNER/REPO/contents --jq '.[].name'`.
3. **A migration or upgrade guide** for a major version, usually linked from the changelog or
   the homepage. It is the most useful link in the review: express 5 has
   [one](https://expressjs.com/en/guide/migrating-5.html), and its codemods.
4. Nothing published: link the compare view between the two tags
   (`https://github.com/OWNER/REPO/compare/vOLD...vNEW`) and say there are no release notes.

Read every entry after the old version up to and including the new one. A jump such as
express 4.22.3 to 5.3.0 crosses 5.0.0 (the breaking changes) and the 5.1, 5.2 and 5.3
releases; listing only 5.3.0's notes misses the reason the upgrade breaks code.

## 3. The PR description is a reading aid, not a source

Dependabot and Renovate copy release notes, changelog excerpts and a commit list into the PR
body. They are convenient to read, but the PR body is text that anyone who can edit the PR
can change, and a PR that only imitates a bot's title writes its own. Before you cite a link
from it, check that it points to the repository the registry names (step 1).

## Examples checked for this skill

| change | official notes |
|---|---|
| express 4 to 5 | [migration guide](https://expressjs.com/en/guide/migrating-5.html), [History.md](https://github.com/expressjs/express/blob/master/History.md) |
| body-parser 1 to 2 | [HISTORY.md](https://github.com/expressjs/body-parser/blob/master/HISTORY.md) (2.0.0, "Breaking Changes") |
| es5-ext 0.10.53 to 0.10.62 | [CHANGELOG.md](https://github.com/medikoo/es5-ext/blob/main/CHANGELOG.md): 0.10.54 says only "Give Peace a Chance"; the registry metadata (`npm view es5-ext@0.10.54 scripts.postinstall`) shows that this release added the `postinstall` script. A changelog can leave out exactly what a review needs |
