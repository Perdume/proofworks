# Real archives rejected by the ambiguity rules

`make verify` replays every archive in `*.tsv` / `*.skel.gz`. Of 1,468 real
archives, 1,462 pass the ambiguity rules. The 6 below are rejected, and each
rejection is a true positive: the readers listed after `|` produce a different
member list from the others. Oracle letters: GNU tar 1.35, CPython 3.13
`tarfile`, Go 1.24 `archive/tar`, tar-rs 0.4.46, node-tar 7.5.24 and 8.1.5,
and GNU tar `--ignore-zeros` (`tar -i`). The splits were produced by
`research/tarsync/corpus/analyze.py`. The test fails if a rejection appears
that is not listed here, or if a listed archive is accepted again.

| archive | source | rule | reader split | what differs |
|---|---|---|---|---|
| aspell-is-0.50-4.tar.bz2 | GNU | M02 not-utf8 | gnu+python+go+rust \| node7+node8 | Latin-1 file names (Icelandic word lists). node-tar decodes names as UTF-8 and replaces the bytes with U+FFFD, so it extracts to different paths. |
| aspell-is-0.51.1-0.tar.bz2 | GNU | M02 not-utf8 | gnu+python+go+rust \| node7+node8 | Same as above. |
| gnu-objc-issues-1.0.tar.gz | GNU | M03 trailing-slash | gnu+python+go+node7+node8 \| rust | The first member is v7 typeflag `\0` with name `./`. Every reader treats it as a directory except tar-rs, which reports a regular file. |
| jlha-utils_0.1.6.orig.tar.gz | Debian | S05 data-after-end | 6 core readers \| tar -i | Stale bytes after the end marker hold two checksum-valid headers (`SJIS2EUCJPOutputStream.java`, `Unix2DOSOutputStream.java`). `tar --ignore-zeros` lists them as members; the other readers stop at the marker. |
| ocaml-lwt-dllist_1.0.1.orig.tar.bz2 | Debian | H03 numeric-field | gnu+python+go+rust \| node7+node8 | Every header's checksum field is eight octal digits with no NUL or space after them. node-tar reads the number on into the typeflag byte (`0`, another octal digit), gets eight times the checksum, and skips each header as invalid, so it lists no members. Found by the bounded model check; tarsync accepted it before. |
| ocaml-magic-mime_1.3.1.orig.tar.bz2 | Debian | H03 numeric-field | gnu+python+go+rust \| node7+node8 | Same writer, same checksum layout. |

The strict policy (`Policy::STRICT`, the default) additionally rejects 5
archives for P02 duplicate-path (the same path stored twice, where the last
copy wins on extraction): taler-wallet-webex, ruff-0.0.100, hdbc-postgresql,
rust-dockworker and @rollup/plugin-babel. Those are policy decisions, not
ambiguities, and the test checks that strict rejections are only ever policy
rules.
