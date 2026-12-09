# lockdiff signals: what to check for each

A signal reports only what is new in the PR's lockfile: a host, an install script or a hazard
already present on the base branch is not raised again. `proofkit lockdiff explain` lists every kind
this build knows, `proofkit lockdiff explain <kind>` one of them:

```console
$ proofkit lockdiff explain integrity-changed
integrity-changed   high   same name and version, different hash (npm integrity, Cargo checksum, wheel or sdist hash, go.sum line): the registry served other bytes or the lockfile was edited; compare with the registry (`npm view <name>@<version> dist.integrity`, PyPI's JSON API, sum.golang.org)
```

The commands below that start with `npm` read the registry, so they need network access and
npm; the answers in this file are npm's documented behaviour
([package-lock.json](https://docs.npmjs.com/cli/v11/configuring-npm/package-lock-json),
[npm view](https://docs.npmjs.com/cli/v11/commands/npm-view)).

## High: do not merge until explained

| signal | what happened | confirm | ask for |
|---|---|---|---|
| `integrity-changed` | same name@version, a different digest under the same algorithm | `npm view NAME@VERSION dist.integrity`; the public registry does not let a published version change its bytes, so the hash it prints should be the old one | where the new hash came from; a lockfile regenerated from the base branch |
| `resolved-mismatch` | the registry tarball URL names another package or version than the entry (`ms-evil-2.1.3.tgz` under `ms@2.1.3`) | `npm view NAME@VERSION dist.tarball` prints the URL npm would use | the edit to be reverted; npm installs what the URL serves, not what the entry says |
| `new-host` | a `resolved` URL on a host the base lockfile never used (registry.npmjs.org and registry.yarnpkg.com are not raised) | is the host in the project's `.npmrc` (`registry=`, `@scope:registry=`)? A deliberate move to a mirror or private registry changes `.npmrc` in the same PR. lockdiff reports the host npm connects to: in `https://registry.npmjs.org@evil.example/...` that is `evil.example` | the `.npmrc` change, or the edit reverted |
| `duplicate-key` | a JSON object repeats a key; npm keeps the last value, a reviewer reads the first | no package manager writes duplicate keys | a regenerated lockfile |
| `sections-disagree` | lockfileVersion 2 keeps the npm 6 tree (`dependencies`) and the npm 7+ tree (`packages`); they give a package different versions, hashes or tarballs | which npm the team and CI run: npm 6 installs one tree, npm 7+ the other | a lockfile regenerated with one npm version |

## Medium: explain in the review

| signal | what happened | confirm | then |
|---|---|---|---|
| `install-script` | a package name with no install script before now has one (`preinstall`, `install` or `postinstall`, which npm runs on `npm install`); lockfileVersion 1 does not record it | `npm view NAME@VERSION scripts`, then read the file the script runs in the package's published source | approve knowingly, or install with `--ignore-scripts` where the script is not needed; `--fail-on medium` makes CI stop on it |
| `non-registry-source` | a package now comes from git, a tarball URL or a local path | the manifest's spec for it (`git+https://...#sha`, a URL, `file:`) | prefer a registry release; otherwise a git URL pinned to a full commit hash |
| `integrity-removed` | an entry lost its integrity, so npm can no longer verify the download | nothing to look up: the hash was deleted | a regenerated lockfile |
| `range-mismatch` | a version the root or a workspace declares a range for is locked outside it (`npm ls` calls it invalid) | the manifest's `overrides`, which can force such a version on purpose | the override, or the lockfile regenerated so it matches the manifest |

## Low: note it

| signal | what happened | then |
|---|---|---|
| `insecure-url` | a new `http:`, `git:` or `git+http:` URL, fetched without transport security | ask for the `https:` / `git+https:` form |
| `integrity-missing` | a new registry package without integrity in a lockfileVersion 2+ file (npm 7+ always records one) | ask which tool wrote the entry; regenerate |

## What no signal covers

The signals compare two lockfiles. They cannot see malicious code in a version its maintainer
(or someone holding the maintainer's token) published normally: its hash matches the
registry, its URL is the registry's. For that, look at what lockdiff points to (new install
scripts, new packages, major jumps), and use the registry's own checks: after an install,
`npm audit signatures` verifies the registry signatures and provenance attestations of the
downloaded packages ([npm audit](https://docs.npmjs.com/cli/v11/commands/npm-audit)), and
`npm view NAME time` lists when each version was published; a release that is hours old
deserves more care than one that is weeks old.
