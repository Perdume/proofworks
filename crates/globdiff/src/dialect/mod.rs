//! The registry of dialects: one module per tool family, one row per
//! dialect in [`TABLE`]. A new dialect adds a module, a [`Dialect`]
//! variant and a row; nothing else changes.

pub mod bash;
pub mod braces;
pub mod codeowners;
pub mod dockerignore;
pub mod editorconfig;
pub mod gha;
pub mod gitignore;
pub mod golang;
pub mod minimatch;
pub mod minimatch11;
pub mod picomatch;
pub mod python;

use crate::{Dialect, Options, PatternError};

/// How a file of patterns combines its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListRule {
    /// The last pattern that matches decides; `!pattern` re-includes
    /// (gitignore, and `.dockerignore`, `.prettierignore` and the like;
    /// GitHub Actions filter lists; CODEOWNERS, where a line without owners
    /// unowns).
    LastMatchWins,
    /// Each pattern stands alone and a path is selected when any of them
    /// matches (an array given to picomatch or micromatch, `files` lists,
    /// EditorConfig sections).
    AnyMatches,
}

/// One row of the registry.
pub struct Row {
    pub dialect: Dialect,
    /// Stable identifier used by the CLI and the JSON output.
    pub id: &'static str,
    /// Library and version, or tool.
    pub name: &'static str,
    /// Where this dialect is what decides.
    pub used_by: &'static str,
    /// Which of [`Options`] the dialect reads (`dot`, `nocase`,
    /// `match_base`); `is_dir` is always read.
    pub options: &'static [&'static str],
    pub list: ListRule,
    pub matches: fn(&str, &str, &Options) -> Result<bool, PatternError>,
}

/// Every dialect, in display order.
pub static TABLE: &[Row] = &[
    Row {
        dialect: Dialect::Minimatch9,
        id: "minimatch9",
        name: "minimatch 9.0.9",
        used_by: "npm 10 (bundled), glob 10, many CLI tools pinned to minimatch ^9",
        options: &["dot", "nocase", "match_base"],
        list: ListRule::AnyMatches,
        matches: minimatch::matches_9,
    },
    Row {
        dialect: Dialect::Minimatch10,
        id: "minimatch10",
        name: "minimatch 10.2.6",
        used_by: "glob 11/12, rimraf 6, the latest 10.x line",
        options: &["dot", "nocase", "match_base"],
        list: ListRule::AnyMatches,
        matches: minimatch::matches_10,
    },
    Row {
        dialect: Dialect::Minimatch11,
        id: "minimatch11",
        name: "minimatch 11.0.12",
        used_by: "the current minimatch (non-recursive matcher, no RegExp)",
        options: &["dot", "nocase", "match_base"],
        list: ListRule::AnyMatches,
        matches: minimatch11::matches,
    },
    Row {
        dialect: Dialect::Picomatch4,
        id: "picomatch4",
        name: "picomatch 4.0.7",
        used_by: "Jest 30 (jest-util), Rollup/Vite createFilter; tinyglobby with --posix",
        options: &["dot", "nocase", "match_base", "posix"],
        list: ListRule::AnyMatches,
        matches: |p, f, o| picomatch::matches(picomatch::Version::V4_0_7, p, f, o),
    },
    Row {
        dialect: Dialect::Picomatch403,
        id: "picomatch403",
        name: "picomatch 4.0.3",
        used_by: "npm 10 (bundled), lockfiles resolved before 2026 (before the 4.0.4 extglob rewrite)",
        options: &["dot", "nocase", "match_base", "posix"],
        list: ListRule::AnyMatches,
        matches: |p, f, o| picomatch::matches(picomatch::Version::V4_0_3, p, f, o),
    },
    Row {
        dialect: Dialect::Picomatch2,
        id: "picomatch2",
        name: "picomatch 2.3.2",
        used_by: "micromatch 4 (lint-staged, anymatch); fast-glob 3 with --posix",
        options: &["dot", "nocase", "match_base", "posix"],
        list: ListRule::AnyMatches,
        matches: |p, f, o| picomatch::matches(picomatch::Version::V2_3_2, p, f, o),
    },
    Row {
        dialect: Dialect::Bash,
        id: "bash",
        name: "bash 5.3 (globstar, extglob)",
        used_by: "shell scripts and CI steps: `for f in **/*.js`, `ls src/*.{c,h}` (shopt -s globstar)",
        options: &["dot", "nocase"],
        list: ListRule::AnyMatches,
        matches: bash::matches,
    },
    Row {
        dialect: Dialect::Gitignore,
        id: "gitignore",
        name: "gitignore (git 2.56)",
        used_by: ".gitignore, .git/info/exclude, core.excludesFile",
        options: &["nocase"],
        list: ListRule::LastMatchWins,
        matches: gitignore::matches,
    },
    Row {
        dialect: Dialect::EditorConfig,
        id: "editorconfig",
        name: "EditorConfig section",
        used_by: "[section] headers of .editorconfig (EditorConfig core 0.17)",
        options: &[],
        list: ListRule::AnyMatches,
        matches: editorconfig::matches,
    },
    Row {
        dialect: Dialect::Fnmatch,
        id: "fnmatch",
        name: "Python fnmatch.fnmatchcase",
        used_by: "fnmatch.fnmatch, fnmatchcase and filter on POSIX (CPython 3.11-3.15): `*` crosses `/`",
        options: &[],
        list: ListRule::AnyMatches,
        matches: python::fnmatch,
    },
    Row {
        dialect: Dialect::Pathlib311,
        id: "pathlib311",
        name: "Python PurePath.match (3.11)",
        used_by: "PurePosixPath.match in CPython 3.11 and earlier (component by component, from the right)",
        options: &[],
        list: ListRule::AnyMatches,
        matches: python::pathlib311,
    },
    Row {
        dialect: Dialect::Pathlib312,
        id: "pathlib312",
        name: "Python PurePath.match (3.12)",
        used_by: "PurePosixPath.match in CPython 3.12 (one regex over the whole path)",
        options: &["nocase"],
        list: ListRule::AnyMatches,
        matches: python::pathlib312,
    },
    Row {
        dialect: Dialect::Pathlib313,
        id: "pathlib313",
        name: "Python PurePath.match (3.13+)",
        used_by: "PurePosixPath.match in CPython 3.13 to 3.15",
        options: &["nocase"],
        list: ListRule::AnyMatches,
        matches: python::pathlib313,
    },
    Row {
        dialect: Dialect::FullMatch,
        id: "fullmatch",
        name: "Python PurePath.full_match",
        used_by: "PurePosixPath.full_match in CPython 3.13 to 3.15 (whole path, `**` recursive)",
        options: &["nocase"],
        list: ListRule::AnyMatches,
        matches: python::full_match,
    },
    Row {
        dialect: Dialect::PyGlob,
        id: "pyglob",
        name: "Python glob.glob (recursive)",
        used_by: "glob.glob/iglob with recursive=True (CPython 3.11-3.15); `dot` is include_hidden",
        options: &["dot"],
        list: ListRule::AnyMatches,
        matches: python::glob,
    },
    Row {
        dialect: Dialect::GoPath,
        id: "gopath",
        name: "Go path.Match",
        used_by: "path.Match (Go 1.16+), fs.Glob, embed patterns' syntax check",
        options: &[],
        list: ListRule::AnyMatches,
        matches: golang::path_match,
    },
    Row {
        dialect: Dialect::GoFilepath,
        id: "gofilepath",
        name: "Go filepath.Match (Unix)",
        used_by: "filepath.Match and filepath.Glob on Unix (Go 1.16+)",
        options: &[],
        list: ListRule::AnyMatches,
        matches: golang::filepath_match,
    },
    Row {
        dialect: Dialect::Dockerignore,
        id: "dockerignore",
        name: ".dockerignore (BuildKit)",
        used_by: "docker build / buildx (BuildKit v0.35: moby/patternmatcher 0.6.1 + fsutil), .containerignore readers using patternmatcher",
        options: &[],
        list: ListRule::LastMatchWins,
        matches: dockerignore::matches,
    },
    Row {
        dialect: Dialect::GithubActions,
        id: "gha",
        name: "GitHub Actions filter",
        used_by: "on.push/pull_request paths, paths-ignore, branches, tags (and workflow_run branches)",
        options: &[],
        list: ListRule::LastMatchWins,
        matches: gha::matches,
    },
    Row {
        dialect: Dialect::Codeowners,
        id: "codeowners",
        name: "CODEOWNERS (GitHub)",
        used_by: ".github/CODEOWNERS, CODEOWNERS, docs/CODEOWNERS on GitHub",
        options: &[],
        list: ListRule::LastMatchWins,
        matches: codeowners::matches,
    },
];

/// The registry row of a dialect.
pub fn row(d: Dialect) -> &'static Row {
    TABLE.iter().find(|r| r.dialect == d).expect("every dialect has a row")
}
