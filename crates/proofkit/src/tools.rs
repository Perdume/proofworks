//! `proofkit <tool> ARGS`: every developer tool of the workspace in this one
//! binary.
//!
//! The workspace ships each engine with a command line of its own
//! (`globdiff`, `lockdiff`, `cronspec`, ...). proofkit compiles those same
//! sources in (the `#[path]` modules below), so `proofkit globdiff ARGS` runs
//! exactly the code of `globdiff ARGS`: same options, output and exit status.
//! The shared command-line layer (`scripts/cli_std.rs`) knows when it is
//! compiled into this library: it leaves the subcommand word out of the
//! arguments, and its usage text, `--version` and the "Try" line of a usage
//! error name `proofkit globdiff`.
//!
//! [`TOOLS`] lists them for the help and `proofkit list tools`; `run`
//! starts one. The table is part of every build; the command lines are not
//! compiled for wasm32, where there is no process to run them in, nor when
//! rustdoc collects doctests (their usage texts are not Rust examples).
//!
//! The standalone binaries stay, for scripts that call them by name.

/// One tool: the name it runs under (`proofkit <name>`, the same as its own
/// binary), the group the help lists it in, and what it answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tool {
    /// The subcommand, equal to the tool's own binary name.
    pub name: &'static str,
    /// The heading it is listed under.
    pub group: &'static str,
    /// What it answers, in a few words.
    pub about: &'static str,
    /// The crate of this workspace it comes from.
    pub krate: &'static str,
}

/// Every tool, in the order the help lists them.
pub const TOOLS: &[Tool] = &[
    Tool { name: "urlguard", group: "who reads input how", about: "URLs whose host differs between browsers and backend parsers", krate: "urlguard" },
    Tool { name: "ipresolve", group: "who reads input how", about: "the address glibc and musl really dial for a host string", krate: "ipresolve" },
    Tool { name: "idnaguard", group: "who reads input how", about: "domains through UTS #46, IDNA2003 and IDNA2008", krate: "idnaguard" },
    Tool { name: "mimeguard", group: "who reads input how", about: "Content-Type values that browsers and backends read differently", krate: "mimeguard" },
    Tool { name: "dataurlguard", group: "who reads input how", about: "data: URLs that backends decode differently", krate: "dataurlguard" },
    Tool { name: "b64strict", group: "who reads input how", about: "canonical base64, and what 25 real decoders make of a string", krate: "b64strict" },
    Tool { name: "qsguard", group: "who reads input how", about: "query strings and parameter pollution across parsers", krate: "qsguard" },
    Tool { name: "cookieguard", group: "who reads input how", about: "cookies as browsers store them and server stacks read them", krate: "cookieguard" },
    Tool { name: "emailguard", group: "who reads input how", about: "email addresses per RFC 5321/5322/HTML and twelve real parsers", krate: "emailguard" },
    Tool { name: "jsonguard", group: "who reads input how", about: "JSON values that Go, Python and Node read differently", krate: "jsonguard" },
    Tool { name: "numguard", group: "who reads input how", about: "integers that Go, Python, Node and C read differently", krate: "numguard" },
    Tool { name: "floatparse", group: "who reads input how", about: "floats that Go, Python, Node and C read differently", krate: "floatparse" },
    Tool { name: "hexguard", group: "who reads input how", about: "hex that Go, Python and Node decode differently", krate: "hexguard" },
    Tool { name: "pctguard", group: "who reads input how", about: "percent-encoding that Go, Python and Node decode differently", krate: "pctguard" },
    Tool { name: "csvguard", group: "who reads input how", about: "CSV that eight readers split into different tables", krate: "csvguard" },
    Tool { name: "multiguard", group: "who reads input how", about: "multipart bodies that form parsers read differently", krate: "multiguard" },
    Tool { name: "tarsync", group: "who reads input how", about: "tar archives that tar readers unpack differently", krate: "tarsync" },
    Tool { name: "ignorespec", group: "repository and infrastructure files", about: "is a path ignored by git, and which line decides", krate: "ignorespec" },
    Tool { name: "globdiff", group: "repository and infrastructure files", about: "does a glob match a path, per tool (gitignore, minimatch, bash)", krate: "globdiff" },
    Tool { name: "codeowners", group: "repository and infrastructure files", about: "who owns a path under CODEOWNERS (GitHub and gitignore rules)", krate: "codeowners" },
    Tool { name: "gitconfig", group: "repository and infrastructure files", about: "read, list and edit git config files byte for byte like git", krate: "gitconfig" },
    Tool { name: "ecfg", group: "repository and infrastructure files", about: "effective .editorconfig properties of a file", krate: "ecfg" },
    Tool { name: "dotenv-canon", group: "repository and infrastructure files", about: ".env files that six loaders read differently", krate: "dotenv-canon" },
    Tool { name: "tomlguard", group: "repository and infrastructure files", about: "TOML 1.0/1.1 parsing, downgrade and portability lint", krate: "tomlguard" },
    Tool { name: "yamlguard", group: "repository and infrastructure files", about: "YAML 1.2 parsing to events, nodes and JSON, with alias limits", krate: "yamlguard" },
    Tool { name: "dockerguard", group: "repository and infrastructure files", about: "Dockerfiles as BuildKit parses them, and lines scanners misread", krate: "dockerguard" },
    Tool { name: "composespec", group: "repository and infrastructure files", about: "the effective Compose file, as docker compose config prints it", krate: "composespec" },
    Tool { name: "hclguard", group: "repository and infrastructure files", about: "Terraform HCL as Terraform parses it, and scanner desyncs", krate: "hclguard" },
    Tool { name: "ghaflow", group: "repository and infrastructure files", about: "the jobs a GitHub Actions strategy.matrix expands to", krate: "ghaflow" },
    Tool { name: "cronspec", group: "repository and infrastructure files", about: "when a cron line runs in cronie, Kubernetes, Quartz, GitHub, AWS", krate: "cronspec" },
    Tool { name: "k8sq", group: "repository and infrastructure files", about: "Kubernetes resource quantities as the API server stores them", krate: "k8squantity" },
    Tool { name: "robotsguard", group: "repository and infrastructure files", about: "robots.txt as Googlebot and Python's robotparser read it", krate: "robotsguard" },
    Tool { name: "patchguard", group: "repository and infrastructure files", about: "apply a diff only where every hunk matches one place", krate: "patchguard" },
    Tool { name: "datefmt", group: "repository and infrastructure files", about: "date format strings as Java, ICU, date-fns, strftime read them", krate: "datefmt" },
    Tool { name: "lockdiff", group: "packages and versions", about: "what a lockfile change adds, upgrades and hides", krate: "lockdiff" },
    Tool { name: "semverreq", group: "packages and versions", about: "does an npm range accept a version (node-semver)", krate: "semverreq" },
    Tool { name: "verdiff", group: "packages and versions", about: "versions that SemVer, PEP 440 and Go read differently", krate: "verdiff" },
    Tool { name: "wheeltags", group: "packages and versions", about: "does pip install this wheel here, and if not, why not", krate: "wheeltags" },
    Tool { name: "spdx", group: "packages and versions", about: "SPDX license expressions as npm validates them", krate: "spdx" },
    Tool { name: "purl", group: "packages and versions", about: "Package URLs parsed and normalized like packageurl-go", krate: "purl" },
    Tool { name: "imgref", group: "packages and versions", about: "container image references across distribution, containerd, ggcr", krate: "imgref" },
    Tool { name: "corsguard", group: "web and HTTP", about: "why Chrome blocks a cross-origin fetch(), and the fix", krate: "corsguard" },
    Tool { name: "httpcache", group: "web and HTTP", about: "HTTP cache verdicts (RFC 9111) from the headers alone", krate: "httpcache" },
    Tool { name: "uritemplate", group: "web and HTTP", about: "RFC 6570 URI Template expansion", krate: "uritemplate" },
    Tool { name: "uriref", group: "web and HTTP", about: "RFC 3986 reference resolution and dot segments", krate: "uriref" },
    Tool { name: "sfield", group: "web and HTTP", about: "RFC 8941 HTTP Structured Fields", krate: "sfield" },
    Tool { name: "httpdate", group: "web and HTTP", about: "RFC 9110 HTTP dates", krate: "httpdate" },
    Tool { name: "ipcanon", group: "web and HTTP", about: "strict IPv4/IPv6 and CIDR, RFC 5952 text", krate: "ipcanon" },
    Tool { name: "punycode", group: "web and HTTP", about: "RFC 3492 Punycode (xn-- labels)", krate: "punycode" },
    Tool { name: "jcs", group: "web and HTTP", about: "RFC 8785 JSON canonicalization", krate: "jcs" },
    Tool { name: "jsonpatch", group: "web and HTTP", about: "RFC 6902 JSON Patch, RFC 7386 Merge Patch, RFC 6901 Pointer", krate: "jsonpatch" },
    Tool { name: "cbor", group: "web and HTTP", about: "RFC 8949 CBOR decoding and deterministic encoding", krate: "cbor" },
    Tool { name: "textmeasure", group: "text, codecs and checksums", about: "text length in bytes, UTF-16, code points, graphemes, columns", krate: "textmeasure" },
    Tool { name: "unorm", group: "text, codecs and checksums", about: "Unicode normalization (NFC, NFD, NFKC, NFKD)", krate: "unorm" },
    Tool { name: "shlex", group: "text, codecs and checksums", about: "POSIX shell words: split and quote like Python's shlex", krate: "shlex" },
    Tool { name: "base32", group: "text, codecs and checksums", about: "strict base32 and base32hex", krate: "base32" },
    Tool { name: "base85", group: "text, codecs and checksums", about: "Ascii85 and RFC 1924 base85", krate: "base85" },
    Tool { name: "qprint", group: "text, codecs and checksums", about: "quoted-printable", krate: "qprint" },
    Tool { name: "uucode", group: "text, codecs and checksums", about: "uuencode and uudecode", krate: "uucode" },
    Tool { name: "mimeword", group: "text, codecs and checksums", about: "RFC 2047 encoded-word headers", krate: "mimeword" },
    Tool { name: "maildate", group: "text, codecs and checksums", about: "RFC 5322 email Date: headers", krate: "maildate" },
    Tool { name: "checksum", group: "text, codecs and checksums", about: "CRC-32, CRC-32C, Adler-32, CRC-64/XZ", krate: "checksum" },
    Tool { name: "fnv", group: "text, codecs and checksums", about: "FNV-1 and FNV-1a hashes", krate: "fnv" },
    Tool { name: "checkdigit", group: "text, codecs and checksums", about: "check digits (Luhn, ISBN, IBAN, ...) and the errors they miss", krate: "checkdigit" },
    Tool { name: "covarr", group: "test design", about: "pairwise and t-wise test tables, with a certificate", krate: "covarr" },
];

/// The tool named `name`.
pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// Run the tool named `name` as this process: it reads its arguments (the
/// program's, after the subcommand word), standard input and output itself
/// and may exit the process. `None` when no tool has that name.
#[cfg(not(any(target_arch = "wasm32", doctest)))]
pub fn run(name: &str) -> Option<std::process::ExitCode> {
    use std::process::Termination;
    Some(match name {
        "urlguard" => urlguard_cli::main().report(),
        "ipresolve" => ipresolve_cli::main().report(),
        "idnaguard" => idnaguard_cli::main().report(),
        "mimeguard" => mimeguard_cli::main().report(),
        "dataurlguard" => dataurlguard_cli::main().report(),
        "b64strict" => b64strict_cli::main().report(),
        "qsguard" => qsguard_cli::main().report(),
        "cookieguard" => cookieguard_cli::main().report(),
        "emailguard" => emailguard_cli::main().report(),
        "jsonguard" => jsonguard_cli::main().report(),
        "numguard" => numguard_cli::main().report(),
        "floatparse" => floatparse_cli::main().report(),
        "hexguard" => hexguard_cli::main().report(),
        "pctguard" => pctguard_cli::main().report(),
        "csvguard" => csvguard_cli::main().report(),
        "multiguard" => multiguard_cli::main().report(),
        "tarsync" => tarsync_cli::main().report(),
        "ignorespec" => ignorespec_cli::main().report(),
        "globdiff" => globdiff_cli::main().report(),
        "codeowners" => codeowners_cli::main().report(),
        "gitconfig" => gitconfig_cli::main().report(),
        "ecfg" => ecfg_cli::main().report(),
        "dotenv-canon" => dotenv_canon_cli::main().report(),
        "tomlguard" => tomlguard_cli::main().report(),
        "yamlguard" => yamlguard_cli::main().report(),
        "dockerguard" => dockerguard_cli::main().report(),
        "composespec" => composespec_cli::main().report(),
        "hclguard" => hclguard_cli::main().report(),
        "ghaflow" => ghaflow_cli::main().report(),
        "cronspec" => cronspec_cli::main().report(),
        "k8sq" => k8sq_cli::main().report(),
        "robotsguard" => robotsguard_cli::main().report(),
        "patchguard" => patchguard_cli::main().report(),
        "datefmt" => datefmt_cli::main().report(),
        "lockdiff" => lockdiff_cli::main().report(),
        "semverreq" => semverreq_cli::main().report(),
        "verdiff" => verdiff_cli::main().report(),
        "wheeltags" => wheeltags_cli::main().report(),
        "spdx" => spdx_cli::main().report(),
        "purl" => purl_cli::main().report(),
        "imgref" => imgref_cli::main().report(),
        "corsguard" => corsguard_cli::main().report(),
        "httpcache" => httpcache_cli::main().report(),
        "uritemplate" => uritemplate_cli::main().report(),
        "uriref" => uriref_cli::main().report(),
        "sfield" => sfield_cli::main().report(),
        "httpdate" => httpdate_cli::main().report(),
        "ipcanon" => ipcanon_cli::main().report(),
        "punycode" => punycode_cli::main().report(),
        "jcs" => jcs_cli::main().report(),
        "jsonpatch" => jsonpatch_cli::main().report(),
        "cbor" => cbor_cli::main().report(),
        "textmeasure" => textmeasure_cli::main().report(),
        "unorm" => unorm_cli::main().report(),
        "shlex" => shlex_cli::main().report(),
        "base32" => base32_cli::main().report(),
        "base85" => base85_cli::main().report(),
        "qprint" => qprint_cli::main().report(),
        "uucode" => uucode_cli::main().report(),
        "mimeword" => mimeword_cli::main().report(),
        "maildate" => maildate_cli::main().report(),
        "checksum" => checksum_cli::main().report(),
        "fnv" => fnv_cli::main().report(),
        "checkdigit" => checkdigit_cli::main().report(),
        "covarr" => covarr_cli::main().report(),
        _ => return None,
    })
}

// The command lines, each its own binary's source.
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../urlguard/src/bin/urlguard.rs"]
mod urlguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../ipresolve/src/bin/ipresolve.rs"]
mod ipresolve_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../idnaguard/src/bin/idnaguard/main.rs"]
mod idnaguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../mimeguard/src/bin/mimeguard.rs"]
mod mimeguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../dataurlguard/src/bin/dataurlguard.rs"]
mod dataurlguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../b64strict/src/bin/b64strict.rs"]
mod b64strict_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../qsguard/src/bin/qsguard.rs"]
mod qsguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../cookieguard/src/bin/cookieguard.rs"]
mod cookieguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../emailguard/src/bin/emailguard.rs"]
mod emailguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../jsonguard/src/bin/jsonguard.rs"]
mod jsonguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../numguard/src/bin/numguard.rs"]
mod numguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../floatparse/src/bin/floatparse.rs"]
mod floatparse_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../hexguard/src/bin/hexguard.rs"]
mod hexguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../pctguard/src/bin/pctguard.rs"]
mod pctguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../csvguard/src/bin/csvguard.rs"]
mod csvguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../multiguard/src/main.rs"]
mod multiguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../tarsync/src/bin/tarsync.rs"]
mod tarsync_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../ignorespec/src/bin/ignorespec.rs"]
mod ignorespec_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../globdiff/src/bin/globdiff.rs"]
mod globdiff_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../codeowners/src/bin/codeowners.rs"]
mod codeowners_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../gitconfig/src/bin/gitconfig.rs"]
mod gitconfig_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../ecfg/src/bin/ecfg.rs"]
mod ecfg_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../dotenv-canon/src/bin/dotenv-canon.rs"]
mod dotenv_canon_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../tomlguard/src/bin/tomlguard.rs"]
mod tomlguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../yamlguard/src/bin/yamlguard.rs"]
mod yamlguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../dockerguard/src/bin/dockerguard.rs"]
mod dockerguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../composespec/src/bin/composespec.rs"]
mod composespec_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../hclguard/src/bin/hclguard.rs"]
mod hclguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../ghaflow/src/bin/ghaflow.rs"]
mod ghaflow_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../cronspec/src/bin/cronspec.rs"]
mod cronspec_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../k8squantity/src/bin/k8sq.rs"]
mod k8sq_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../robotsguard/src/bin/robotsguard.rs"]
mod robotsguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../patchguard/src/bin/patchguard.rs"]
mod patchguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../datefmt/src/bin/datefmt.rs"]
mod datefmt_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../lockdiff/src/bin/lockdiff.rs"]
mod lockdiff_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../semverreq/src/bin/semverreq.rs"]
mod semverreq_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../verdiff/src/bin/verdiff.rs"]
mod verdiff_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../wheeltags/src/bin/wheeltags.rs"]
mod wheeltags_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../spdx/src/bin/spdx.rs"]
mod spdx_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../purl/src/bin/purl.rs"]
mod purl_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../imgref/src/bin/imgref.rs"]
mod imgref_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../corsguard/src/bin/corsguard.rs"]
mod corsguard_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../httpcache/src/bin/httpcache.rs"]
mod httpcache_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../uritemplate/src/bin/uritemplate.rs"]
mod uritemplate_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../uriref/src/main.rs"]
mod uriref_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../sfield/src/main.rs"]
mod sfield_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../httpdate/src/main.rs"]
mod httpdate_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../ipcanon/src/main.rs"]
mod ipcanon_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../punycode/src/main.rs"]
mod punycode_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../jcs/src/main.rs"]
mod jcs_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../jsonpatch/src/main.rs"]
mod jsonpatch_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../cbor/src/main.rs"]
mod cbor_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../textmeasure/src/bin/textmeasure/main.rs"]
mod textmeasure_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../unorm/src/bin/unorm.rs"]
mod unorm_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../shlex/src/main.rs"]
mod shlex_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../base32/src/main.rs"]
mod base32_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../base85/src/main.rs"]
mod base85_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../qprint/src/main.rs"]
mod qprint_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../uucode/src/main.rs"]
mod uucode_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../mimeword/src/main.rs"]
mod mimeword_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../maildate/src/main.rs"]
mod maildate_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../checksum/src/main.rs"]
mod checksum_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../fnv/src/main.rs"]
mod fnv_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../checkdigit/src/main.rs"]
mod checkdigit_cli;
#[cfg(not(any(target_arch = "wasm32", doctest)))]
#[path = "../../covarr/src/bin/covarr.rs"]
mod covarr_cli;
