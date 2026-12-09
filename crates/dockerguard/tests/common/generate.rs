//! Deterministic Dockerfile generators for the differential gate. The same
//! (kind, index) always yields the same bytes, so the oracle's verdicts can be
//! recorded once (tests/data/*.tsv) and replayed without Go.
#![allow(dead_code)]

pub struct Rng(u64);

impl Rng {
    pub fn new(kind: &str, index: u64) -> Rng {
        let mut h: u64 = 0x243F6A8885A308D3;
        for b in kind.bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
        Rng(h ^ index.wrapping_mul(0x9E3779B97F4A7C15))
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn chance(&mut self, num: usize, den: usize) -> bool {
        self.below(den) < num
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

const NAMES: &[&str] = &[
    "EOF",
    "EOF",
    "EOF",
    "END",
    "eof",
    "E_O-F",
    "SCRIPT",
    "X",
    "PY",
    "\"EOF\"",
    "'EOF'",
    "E\"O\"F",
    "\"E O F\"",
    "'E O'",
    "EOF;",
    "EOF>file",
    "EOF)",
    "${X}",
    "$X",
    "X${a:-b}",
    "\\EOF",
    "E\\OF",
    "\"\"",
    "''",
    "ÉOF",
    "E\u{a0}F",
    "\"E\\\"F\"",
    "'E\"F'",
    "EOF'",
    "\"EOF",
    "${",
    "${a/b/c}",
    "${a:",
    "E$",
    "\u{feff}EOF",
    "E`F",
    "EOF#x",
    "-EOF",
    "0",
    "E\tF",
    "EOF\\",
    "${a#b}",
    "${a:#b}",
    "${:x}",
    "$@",
    "E<F",
];

const OPENERS: &[&str] = &[
    "<<",
    "<<",
    "<<",
    "<<-",
    "<<-",
    "<< ",
    "<<\t",
    "<<- ",
    "3<<",
    "1<<-",
    "<<<",
    "a<<",
    "99999999999999999999<<",
    "<<  ",
];

fn heredoc_word(r: &mut Rng) -> (String, String, bool) {
    let name = r.pick(NAMES).to_string();
    let opener = r.pick(OPENERS).to_string();
    let chomp = opener.contains('-');
    // what the terminator line most likely is (unquoted)
    let term: String = name
        .chars()
        .filter(|&c| c != '"' && c != '\'' && c != '\\')
        .collect();
    (format!("{opener}{name}"), term, chomp)
}

const BODY: &[&str] = &[
    "echo hello",
    "USER 1000",
    "USER root",
    "FROM scratch",
    "RUN rm -rf /",
    "COPY . /",
    "# comment",
    "",
    "  ",
    "\techo tab",
    "\t\tEOF",
    " EOF",
    "EOF ",
    "EOFX",
    "set -eux",
    "apt-get update && \\",
    "  apt-get install -y curl",
    "\\",
    "ENTRYPOINT [\"sh\"]",
    "cat <<INNER",
    "INNER",
    "ARG X=1",
    "HEALTHCHECK NONE",
    "#!/bin/sh",
    "print('x')",
    "\u{a0}USER 0",
    "EXPOSE 22",
    "ONBUILD RUN id",
    "WORKDIR /",
    "<<EOF",
    "END",
    "\tEND",
    "E O F",
    "x\ry",
];

fn eol(r: &mut Rng, crlf: bool) -> &'static str {
    if crlf || r.chance(1, 40) {
        "\r\n"
    } else {
        "\n"
    }
}

/// Heredoc-centred documents (the CANDIDATES-5 gate 3 family).
pub fn heredoc_doc(index: u64) -> Vec<u8> {
    let mut r = Rng::new("heredoc", index);
    let crlf = r.chance(1, 8);
    let mut s = String::new();
    if r.chance(1, 10) {
        s.push_str("# escape=`");
        s.push_str(eol(&mut r, crlf));
    }
    if r.chance(1, 10) {
        s.push_str("# syntax=docker/dockerfile:1");
        s.push_str(eol(&mut r, crlf));
    }
    s.push_str("FROM alpine:3.20");
    s.push_str(eol(&mut r, crlf));
    let n_instr = 1 + r.below(3);
    for _ in 0..n_instr {
        let cmd = *r.pick(&[
            "RUN",
            "RUN",
            "RUN",
            "COPY",
            "ADD",
            "run",
            "ONBUILD RUN",
            "ONBUILD COPY",
            "RUN --mount=type=cache,target=/c",
            "RUN --network=none",
            "COPY --chmod=755",
            "USER",
            "CMD",
            "ENTRYPOINT",
            "ENV",
            "LABEL",
            "FROB",
            "ONBUILD",
            "RUN [\"sh\", \"-c\", \"x\"]",
            "Run",
            "RUN --",
            "ONBUILD ONBUILD RUN",
        ]);
        let n_docs = 1 + r.below(3) * (r.below(2));
        let mut line = String::from(cmd);
        let mut docs = Vec::new();
        let shell_bits = [
            "cat",
            "bash",
            "python3",
            "> /tmp/x",
            "|",
            "&&",
            "tee /a",
            "-",
            "2>&1",
            "\"q <<X\"",
            "'s'",
            "${A}",
            "\\<<Z",
        ];
        if r.chance(1, 3) {
            line.push(' ');
            line.push_str(r.pick(&shell_bits));
        }
        for k in 0..n_docs {
            let (w, term, chomp) = heredoc_word(&mut r);
            line.push(' ');
            line.push_str(&w);
            if r.chance(1, 3) {
                line.push(' ');
                line.push_str(r.pick(&shell_bits));
            }
            if (cmd.starts_with("COPY") || cmd.starts_with("ADD")) && k + 1 == n_docs {
                line.push_str(" /dst");
            }
            docs.push((term, chomp));
        }
        if r.chance(1, 8) {
            // continuation inside the instruction line
            line.push_str(" \\");
            line.push_str(eol(&mut r, crlf));
            line.push_str("  && echo more");
        }
        s.push_str(&line);
        s.push_str(eol(&mut r, crlf));
        for (term, chomp) in docs {
            let lines = r.below(5);
            for _ in 0..lines {
                let b = *r.pick(BODY);
                if chomp && r.chance(1, 2) {
                    s.push('\t');
                }
                s.push_str(b);
                s.push_str(eol(&mut r, crlf));
            }
            match r.below(40) {
                0 => {} // unterminated (or terminated by a later line)
                1 => {
                    s.push('\t');
                    s.push_str(&term);
                    s.push_str(eol(&mut r, crlf));
                }
                2 => {
                    s.push_str(&term);
                    s.push(' ');
                    s.push_str(eol(&mut r, crlf));
                }
                3 => {
                    s.push_str(&term);
                    s.push('\r');
                    s.push_str(eol(&mut r, crlf));
                }
                4 => {
                    s.push_str("EOF");
                    s.push_str(eol(&mut r, crlf));
                }
                5 => {
                    s.push_str(&term);
                } // no final newline
                6..=8 if chomp => {
                    s.push_str("\t\t");
                    s.push_str(&term);
                    s.push_str(eol(&mut r, crlf));
                }
                _ => {
                    s.push_str(&term);
                    s.push_str(eol(&mut r, crlf));
                }
            }
        }
    }
    if r.chance(1, 2) {
        s.push_str(r.pick(&[
            "CMD [\"/bin/sh\"]",
            "USER 1000",
            "EXPOSE 80",
            "RUN echo done",
            "ENTRYPOINT x",
        ]));
        if r.chance(4, 5) {
            s.push_str(eol(&mut r, crlf));
        }
    }
    s.into_bytes()
}

const INSTR: &[&str] = &[
    "FROM",
    "RUN",
    "CMD",
    "LABEL",
    "MAINTAINER",
    "EXPOSE",
    "ENV",
    "ADD",
    "COPY",
    "ENTRYPOINT",
    "VOLUME",
    "USER",
    "WORKDIR",
    "ARG",
    "ONBUILD",
    "STOPSIGNAL",
    "HEALTHCHECK",
    "SHELL",
    "run",
    "Copy",
    "env",
    "FROB",
    "ENTRYPO\u{130}NT",
    "HEALTHCHEC\u{212a}",
    "ONBU\u{130}LD",
    "US\u{130}R",
    "\u{feff}RUN",
    "R\u{a0}UN",
];

const ATOMS: &[&str] = &[
    "a",
    "b=c",
    "x=",
    "=y",
    "\"q w\"",
    "'s t'",
    "\\",
    "\\ ",
    "\\\"",
    "`",
    "``",
    "--from=build",
    "--chown=1:1",
    "--mount=type=secret,id=x",
    "--unset",
    "--unset=false",
    "--unset=FALSE",
    "--",
    "--\"q\"=v",
    "--x='a b'",
    "--é=1",
    "--a\u{a0}b",
    "[\"a\"]",
    "[\"a\", \"b\",]",
    "[\"a\" \"b\"]",
    "[]",
    "[1]",
    "[\"a\", 1]",
    "[1e999]",
    "[\"a\", 1e999]",
    "[{\"k\":1}]",
    "[[\"x\"]]",
    "[\"\\u00e9\\ud800\"]",
    "[\"\\ud83d\\ude00\"]",
    "[\"a\\\\b\"]",
    "[ \"sp\" ]",
    "[\"x\"]junk",
    "[\"\t\"]",
    "[\"tab\\tx\"]",
    "[null]",
    "[true]",
    "$X",
    "${X}",
    "${X:-d}",
    "<<EOF",
    "\u{a0}",
    "\u{3000}",
    "\u{85}",
    "\u{200b}",
    "\x0b",
    "\x0c",
    "\r",
    "\t",
    "\u{0}",
    "#",
    "# c",
    "&&",
    "/bin/sh -c",
    "NONE",
    "CMD",
    "--interval=5s",
    "a\\ b",
    "'a\\'",
    "\"a\\\"",
    "\"",
    "'",
    "é",
    "日本",
];

/// Arbitrary-ish lines over the whole grammar.
pub fn mixed_doc(index: u64) -> Vec<u8> {
    let mut r = Rng::new("mixed", index);
    let mut out: Vec<u8> = Vec::new();
    let crlf = r.chance(1, 8);
    if r.chance(1, 20) {
        out.extend_from_slice(b"\xEF\xBB\xBF");
    }
    // directives
    let nd = if r.chance(1, 4) { 1 + r.below(2) } else { 0 };
    for _ in 0..nd {
        let d = *r.pick(&[
            "# escape=`",
            "#escape=\\",
            "# ESCAPE = `",
            "# escape=x",
            "# syntax=docker/dockerfile:1",
            "# check=skip=all",
            "#syntax = a b ",
            "# escape= ",
            "# foo=bar",
            "#",
            "  # escape=`",
            "# escape=`` ",
            "// syntax=x",
            "# escape=\t",
            "# escape=\x0b",
            "# escape=`",
            "# escape=`",
            "# syntax=x",
            "#check=error=true",
        ]);
        out.extend_from_slice(d.as_bytes());
        out.extend_from_slice(eol(&mut r, crlf).as_bytes());
    }
    let lines = 1 + r.below(7);
    for _ in 0..lines {
        match r.below(14) {
            0 => out.extend_from_slice(
                r.pick(&[
                    "# comment",
                    "  # indented",
                    "#",
                    "\u{a0}# nbsp",
                    "#  ",
                    "# a \\",
                ])
                .as_bytes(),
            ),
            1 => {}
            2 => out.extend_from_slice(
                r.pick(&[" ", "\t", "\u{3000}", "\\", "`", "\\ ", " \\"])
                    .as_bytes(),
            ),
            _ => {
                if r.chance(1, 10) {
                    out.extend_from_slice(r.pick(&[" ", "\t", "  \u{a0}"]).as_bytes());
                }
                out.extend_from_slice(r.pick(INSTR).as_bytes());
                let n = r.below(5);
                for _ in 0..n {
                    out.extend_from_slice(
                        r.pick(&[" ", " ", " ", "  ", "\t", "\u{a0}", ""])
                            .as_bytes(),
                    );
                    out.extend_from_slice(r.pick(ATOMS).as_bytes());
                }
                if r.chance(1, 5) {
                    // continuation, possibly with comments / empty lines inside
                    out.extend_from_slice(
                        r.pick(&[" \\", "\\", " `", " \\  ", " \\\\", "\\\t"])
                            .as_bytes(),
                    );
                    out.extend_from_slice(eol(&mut r, crlf).as_bytes());
                    for _ in 0..r.below(3) {
                        out.extend_from_slice(
                            r.pick(&["# inner", "", "   ", "  # x \\", "\u{a0}"])
                                .as_bytes(),
                        );
                        out.extend_from_slice(eol(&mut r, crlf).as_bytes());
                    }
                    out.extend_from_slice(
                        r.pick(&["  && b", "c \\", "", "ENV x", "\t[\"z\"]"])
                            .as_bytes(),
                    );
                }
            }
        }
        if r.chance(1, 30) {
            out.push(*r.pick(&[0x00u8, 0xff, 0xc2, 0x80, 0xa0, 0x85, 0xe2]));
        }
        out.extend_from_slice(eol(&mut r, crlf).as_bytes());
    }
    if r.chance(1, 6) {
        out.pop();
    }
    out
}

const TOKENS: &[&[u8]] = &[
    b"<<",
    b"<<-",
    b"\\\n",
    b"`\n",
    b"\\",
    b"`",
    b"\"",
    b"'",
    b"${",
    b"}",
    b"#",
    b"# escape=`\n",
    b"\r",
    b"\t",
    b"[",
    b"]",
    b",",
    b"--",
    b"=",
    b"\xa0",
    b"\xc2\xa0",
    b"\xef\xbb\xbf",
    b"\x00",
    b"\xff",
    b"\n",
    b"\n\n",
    b" ",
    b"EOF",
    b"EOF\n",
    b"\tEOF\n",
    b"RUN <<EOF\n",
    b"USER 1000\n",
    b"ONBUILD ",
    b"$",
    b"\xe3\x80\x80",
    b"\\ \n",
];

/// Byte-level mutations of a seed document.
pub fn mutate(seed: &[u8], index: u64) -> Vec<u8> {
    let mut r = Rng::new("mutate", index);
    let mut d = seed.to_vec();
    for _ in 0..1 + r.below(4) {
        let pos = if d.is_empty() {
            0
        } else {
            r.below(d.len() + 1)
        };
        match r.below(6) {
            0 | 1 => {
                let t = r.pick(TOKENS);
                d.splice(pos..pos, t.iter().copied());
            }
            2 if !d.is_empty() => {
                let len = 1 + r.below(8.min(d.len()));
                let p = pos.min(d.len() - len);
                d.drain(p..p + len);
            }
            3 if !d.is_empty() => {
                let p = pos.min(d.len() - 1);
                d[p] = r.next() as u8;
            }
            4 => {
                // duplicate a line
                let lines: Vec<&[u8]> = d.split_inclusive(|&b| b == b'\n').collect();
                if !lines.is_empty() {
                    let l = lines[r.below(lines.len())].to_vec();
                    d.splice(pos..pos, l);
                }
            }
            _ => {
                let t = r.pick(TOKENS);
                d.extend_from_slice(t);
            }
        }
    }
    d
}

/// Documents with lines around buildkit's 64 KiB scanner limit.
pub fn long_doc(index: u64) -> Vec<u8> {
    let mut r = Rng::new("long", index);
    let mut s: Vec<u8> = Vec::new();
    s.extend_from_slice(b"FROM a\n");
    let pre = *r.pick(&[
        &b"RUN "[..],
        b"RUN <<EOF\n",
        b"RUN a \\\n",
        b"ENV ",
        b"# ",
        b"RUN a \\\nRUN ",
        b"COPY <<A /x\n",
    ]);
    s.extend_from_slice(pre);
    let target = 65536 + r.below(5) as isize - 3 - s.len() as isize
        + r.below(2) as isize * (s.len() as isize);
    let fill = *r.pick(b"x =\\");
    for _ in 0..target.max(0) {
        s.push(fill);
    }
    if r.chance(2, 3) {
        s.push(b'\n');
    }
    s.extend_from_slice(r.pick(&[&b""[..], b"EOF\n", b"A\n", b"USER 1\n", b"x=1\n"]));
    s
}

/// Multi-stage files that build, for the effective-USER check against
/// buildkit's dockerfile2llb.
pub fn stages_doc(index: u64) -> Vec<u8> {
    let mut r = Rng::new("stages", index);
    let mut s = String::new();
    let mut names: Vec<String> = Vec::new();
    if r.chance(1, 4) {
        s.push_str("ARG BASE=alpine\n");
    }
    let n_stages = 1 + r.below(4);
    for k in 0..n_stages {
        let base = if !names.is_empty() && r.chance(1, 2) {
            let n = r.pick(&names).clone();
            if r.chance(1, 8) { n.to_uppercase() } else { n }
        } else {
            r.pick(&["alpine", "scratch", "busybox:1", "debian:12"])
                .to_string()
        };
        let kw = *r.pick(&["FROM", "FROM", "from", "From"]);
        s.push_str(&format!("{kw} {base}"));
        if r.chance(2, 3) {
            let nm = format!("{}{}", r.pick(&["build", "Stage", "base", "x"]), k);
            s.push_str(&format!(" {} {nm}", r.pick(&["AS", "as", "As"])));
            names.push(nm.to_lowercase());
        }
        s.push('\n');
        for _ in 0..r.below(5) {
            let line = match r.below(14) {
                0 => format!(
                    "USER {}",
                    r.pick(&[
                        "1000",
                        "root",
                        "0",
                        "app",
                        "app:app",
                        "0:0",
                        "root:wheel",
                        "65534",
                        "nobody"
                    ])
                ),
                1 => format!("user {}", r.pick(&["1000", "root"])),
                2 => format!(
                    "USER {}",
                    r.pick(&["1000 ", " 1000", "10\\\n00", "\"1000\"", "'root'"])
                ),
                3 => {
                    let d = *r.pick(&["END", "EOF"]);
                    format!("RUN <<{d}\nUSER {}\n{d}\n", r.pick(&["1000", "root"]))
                }
                4 => format!("RUN <<-EOF\n\tUSER {}\n\tEOF\n", r.pick(&["1000", "root"])),
                5 => "ONBUILD USER 1000".to_string(),
                6 => "RUN echo hi".to_string(),
                7 => "WORKDIR /app".to_string(),
                8 => "# USER 1000".to_string(),
                9 => "COPY <<EOF /etc/x\nUSER 1000\nEOF\n".to_string(),
                10 => format!("RUN echo \\\n  USER {}", r.pick(&["1000", "root"])),
                11 => "ENV USER=1000".to_string(),
                12 => format!(
                    "USER {}",
                    r.pick(&["00", "+0", ":1000", "0:0", "\"root\"", "'0'", "root:root"])
                ),
                _ => "CMD [\"sh\"]".to_string(),
            };
            s.push_str(line.trim_end_matches('\n'));
            s.push('\n');
        }
    }
    s.into_bytes()
}

/// Line continuation, CRLF and escape-directive documents (the CANDIDATES-5
/// verify-full scale-up axis).
pub fn cont_doc(index: u64) -> Vec<u8> {
    let mut r = Rng::new("cont", index);
    let mut out: Vec<u8> = Vec::new();
    let bt = r.chance(1, 3);
    let crlf = r.chance(1, 3);
    let nl = |r: &mut Rng| -> &'static [u8] {
        if crlf {
            if r.chance(1, 10) { b"\n" } else { b"\r\n" }
        } else if r.chance(1, 20) {
            b"\r\n"
        } else {
            b"\n"
        }
    };
    if bt {
        out.extend_from_slice(r.pick(&[
            &b"# escape=`"[..],
            b"#escape=`",
            b"# escape = `",
            b"  # ESCAPE=`",
        ]));
        out.extend_from_slice(nl(&mut r));
    }
    out.extend_from_slice(b"FROM alpine");
    out.extend_from_slice(nl(&mut r));
    for _ in 0..1 + r.below(4) {
        out.extend_from_slice(r.pick(&[
            &b"RUN"[..],
            b"ENV",
            b"LABEL",
            b"COPY",
            b"CMD",
            b"run",
            b"ONBUILD RUN",
            b"HEALTHCHECK CMD",
            b"USER",
        ]));
        for _ in 0..1 + r.below(6) {
            out.extend_from_slice(r.pick(&[
                &b" echo a"[..],
                b" a=b",
                b" \"x y\"",
                b" 'q'",
                b" [\"a\",",
                b" \"b\"]",
                b" --x=1",
                b" C:\\dir",
                b" `",
                b" \\\\",
                b" \\$X",
            ]));
            if r.chance(1, 2) {
                let esc: &[u8] = if bt && r.chance(4, 5) { b"`" } else { b"\\" };
                out.extend_from_slice(r.pick(&[&b" "[..], b"", b"  "]));
                out.extend_from_slice(esc);
                if r.chance(1, 5) {
                    out.extend_from_slice(r.pick(&[&b" "[..], b"\t", b" \t ", b"\r"]));
                }
                if r.chance(1, 8) {
                    out.extend_from_slice(esc);
                }
                out.extend_from_slice(nl(&mut r));
                for _ in 0..r.below(3) {
                    out.extend_from_slice(r.pick(&[
                        &b"# comment"[..],
                        b"",
                        b"   ",
                        b"\t# x `",
                        b"  # y \\",
                        b"\xc2\xa0",
                    ]));
                    out.extend_from_slice(nl(&mut r));
                }
                out.extend_from_slice(r.pick(&[&b"  "[..], b"", b"\t"]));
            }
        }
        out.extend_from_slice(nl(&mut r));
    }
    if r.chance(1, 5) {
        out.extend_from_slice(r.pick(&[&b"\\"[..], b"`", b"RUN x \\"]));
    }
    out
}

pub fn doc(kind: &str, index: u64, seeds: &[Vec<u8>]) -> Vec<u8> {
    match kind {
        "cont" => cont_doc(index),
        "stages" => stages_doc(index),
        "heredoc" => heredoc_doc(index),
        "mixed" => mixed_doc(index),
        "long" => long_doc(index),
        "mutate" => {
            let mut r = Rng::new("mutate-seed", index);
            let base = if r.chance(1, 2) || seeds.is_empty() {
                if r.chance(1, 2) {
                    heredoc_doc(index ^ 0xdead_0000)
                } else {
                    mixed_doc(index ^ 0xbeef_0000)
                }
            } else {
                seeds[r.below(seeds.len())].clone()
            };
            mutate(&base, index)
        }
        _ => panic!("unknown generator kind {kind}"),
    }
}
