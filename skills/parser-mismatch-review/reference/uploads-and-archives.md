# Upload bodies and tar archives

A multipart body and a tar archive are read twice as often as a URL: by a WAF, a scanner,
a gateway or a "list the contents first" check, and then by the parser or extractor that
acts. `proofkit check` does not take whole bodies or archives; these two tools do. Both
accept an input only when every parser they model reads it the same way, and name the rule
that makes it ambiguous otherwise.

## Multipart uploads: `multiguard`

Parsers modelled (`proofkit multiguard targets`): Go `mime/multipart` (`go-reader`, `go-form`),
Starlette with python-multipart, Werkzeug (Flask), Django, busboy, formidable, undici
(`Request.formData()` in Node), multer (Rust), Rack, PHP. Versions are in multiguard's
[README](https://github.com/Perdume/proofworks/blob/main/crates/multiguard/README.md).

1. Get the raw body: a captured request (`--http FILE` reads the headers too), a test
   fixture, or one written by hand with `printf` and `\r\n` line ends.
2. `proofkit multiguard verify -b BOUNDARY FILE` (or `-c 'CONTENT-TYPE'`). `-t` limits the semantic
   rules to the parsers you run; framing rules always apply.
3. `proofkit multiguard explain RULE` names the split: which parsers read what.

```console
$ proofkit multiguard verify -b X uploads/avatar.bin uploads/avatar-path.bin; echo "exit=$?"
uploads/avatar.bin: accepted, 1 part
uploads/avatar-path.bin: rejected: F02 path-separator: a `/` or `\` in a filename (path traversal) (part 0, byte 62)
exit=1
$ proofkit multiguard explain F02
F02 path-separator

  rejects:  a `/` or `\` in a filename (path traversal)
  split:    `../../etc/passwd`: Go, Django, busboy, Rack and PHP keep `passwd`, Starlette, Werkzeug, formidable, undici and multer hand the whole path to the application
  kind:     semantic: applies when a target is one of go-reader, go-form, django, busboy, rack, php
```

`app/uploads.py` runs on Starlette, which hands `../../etc/cron.d/x` to
`os.path.join(UPLOAD_DIR, file.filename)` unchanged, so the write goes to `/etc/cron.d/x`.
With only Starlette as the target, the split rule does not apply but the filename policy
does:

```console
$ proofkit multiguard verify -t starlette -b X uploads/avatar-path.bin
uploads/avatar-path.bin: rejected: P01 unsafe-filename: a filename that is not safe as one path component on Linux, macOS and Windows (see `filename::check`) (part 0, byte 62)
$ proofkit multiguard list -b X uploads/avatar.bin
0	file 	avatar	me.png	image/png	3
```

Fix: never build a path from the client's filename. Store under a name the server makes
(a UUID), keep the client's name only as data, and if it must be shown or reused, reduce it
with one function on every side (`proofkit multiguard filename` prints the safe form; Werkzeug's
`secure_filename` does a similar job in Flask).

The rule list (`proofkit multiguard explain` without a rule) has the splits behind each rule, among
them fields that only one parser sees and filenames that parsers decode differently.
Public reproducers are in multiguard's
[FINDINGS.md](https://github.com/Perdume/proofworks/blob/main/crates/multiguard/FINDINGS.md);
cite those, not unpublished ones.

## Tar archives: `tarsync`

Readers modelled: GNU tar, CPython `tarfile`, Go `archive/tar`, tar-rs, node-tar. `.tar.gz`,
`.tgz` and `.crate` are decompressed with a built-in strict decoder.

`app/plugins.py` checks member names with `tarfile` and then runs `tar -xzf`. The check
only looks at names; the extractor also acts on link members and on repeated paths:

```console
$ proofkit tarsync verify archives/plugin.tar.gz archives/symlink.tar.gz archives/duplicate.tar.gz; echo "exit=$?"
OK      archives/plugin.tar.gz (2 members)
REJECT  archives/symlink.tar.gz: P04 through-symlink at offset 512
REJECT  archives/duplicate.tar.gz: P02 duplicate-path at offset 1024
exit=1
$ proofkit tarsync explain P04; proofkit tarsync explain P02
P04 through-symlink

 Policy: a member below a path that an earlier member made a symlink.
P02 duplicate-path

 Policy: two members with the same normalized path; which one ends up
 on disk depends on the extractor.
$ proofkit tarsync list archives/plugin.tar.gz
F 0644         18 plugin/manifest.json
F 0644         15 plugin/main.py
```

`symlink.tar.gz` makes `plugin/conf` a link to `/etc` and then stores
`plugin/conf/cron.d/x`; an extractor that follows the link writes into `/etc`. In
`duplicate.tar.gz` the check can read one `manifest.json` while another lands on disk.
`--policy ambiguity` keeps only the reader-disagreement rules and drops the policy rules
P01-P04; use it to ask "do the readers agree", and the default `strict` to ask "is it safe
to extract".

Fix: verify with `proofkit tarsync verify` (or the `tarsync` crate) before extracting, extract with
the reader you verified with, and refuse links that leave the destination. tarsync's
[FINDINGS.md](https://github.com/Perdume/proofworks/blob/main/crates/tarsync/FINDINGS.md)
lists reader splits that the rules H01-X14 catch.
