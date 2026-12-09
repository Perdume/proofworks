//! The tools `merge.tool` and `diff.tool` name: the ones git knows, which
//! command each serves, and the programs git looks for, as git 2.43 and
//! 2.52.0 run them (research/gitconfig/tools).

/// A tool git knows by name (`merge.tool = meld`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tool {
    /// The name, compared exactly (`Meld` is not `meld`).
    pub name: &'static str,
    /// `git mergetool` can use it.
    pub merge: bool,
    /// `git difftool` can use it.
    pub diff: bool,
    /// The programs git looks for: any one will do (`bcomp` or
    /// `bcompare`).
    pub programs: &'static [&'static str],
    /// The programs `git difftool` looks for, where they differ
    /// (codecompare runs `CodeCompare`, not `CodeMerge`).
    pub diff_programs: &'static [&'static str],
    /// The first release that knows it, if later than 2.43.
    pub since: Option<&'static str>,
}

const fn both(name: &'static str, programs: &'static [&'static str]) -> Tool {
    Tool {
        name,
        merge: true,
        diff: true,
        programs,
        diff_programs: &[],
        since: None,
    }
}

const fn merge_only(name: &'static str, programs: &'static [&'static str]) -> Tool {
    Tool {
        merge: true,
        diff: false,
        ..both(name, programs)
    }
}

/// Every tool git 2.43 or 2.52.0 lists in `git mergetool --tool-help` or
/// `git difftool --tool-help`.
pub const TOOLS: [Tool; 35] = [
    both("araxis", &["compare"]),
    both("bc", &["bcomp", "bcompare"]),
    both("bc3", &["bcomp", "bcompare"]),
    both("bc4", &["bcomp", "bcompare"]),
    Tool {
        diff_programs: &["CodeCompare"],
        ..both("codecompare", &["CodeMerge"])
    },
    both("deltawalker", &["DeltaWalker"]),
    both("diffmerge", &["diffmerge"]),
    both("diffuse", &["diffuse"]),
    both("ecmerge", &["ecmerge"]),
    both("emerge", &["emacs"]),
    both("examdiff", &["ExamDiff.com"]),
    both("guiffy", &["guiffy"]),
    both("gvimdiff", &["gvim"]),
    merge_only("gvimdiff1", &["gvim"]),
    merge_only("gvimdiff2", &["gvim"]),
    merge_only("gvimdiff3", &["gvim"]),
    both("kdiff3", &["kdiff3", "kdiff3.exe"]),
    Tool {
        merge: false,
        ..both("kompare", &["kompare"])
    },
    both("meld", &["meld"]),
    both("nvimdiff", &["nvim"]),
    merge_only("nvimdiff1", &["nvim"]),
    merge_only("nvimdiff2", &["nvim"]),
    merge_only("nvimdiff3", &["nvim"]),
    both("opendiff", &["opendiff"]),
    both("p4merge", &["p4merge"]),
    both("smerge", &["smerge"]),
    both("tkdiff", &["tkdiff"]),
    merge_only("tortoisemerge", &["tortoisegitmerge", "tortoisemerge"]),
    both("vimdiff", &["vim"]),
    merge_only("vimdiff1", &["vim"]),
    merge_only("vimdiff2", &["vim"]),
    merge_only("vimdiff3", &["vim"]),
    Tool {
        since: Some("2.47"),
        ..both("vscode", &["code"])
    },
    both("winmerge", &["WinMergeU.exe"]),
    both("xxdiff", &["xxdiff"]),
];

impl Tool {
    /// The programs git looks for in `git mergetool` (`diff` false) or
    /// `git difftool`.
    pub fn programs_for(&self, diff: bool) -> &'static [&'static str] {
        if diff && !self.diff_programs.is_empty() {
            self.diff_programs
        } else {
            self.programs
        }
    }
}

/// The tool git knows by this name, in any release.
///
/// ```
/// use gitconfig::lint::merge_tool;
/// assert_eq!(merge_tool(b"bc4").unwrap().programs, &["bcomp", "bcompare"]);
/// assert_eq!(merge_tool(b"vscode").unwrap().since, Some("2.47"));
/// assert!(merge_tool(b"Meld").is_none());
/// ```
pub fn merge_tool(name: &[u8]) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name.as_bytes() == name)
}

/// For a name git does not know, the tool it most likely means: the same
/// name in other case, or one or two edits away.
///
/// ```
/// use gitconfig::lint::suggest_tool;
/// assert_eq!(suggest_tool(b"vimdif"), Some("vimdiff"));
/// assert_eq!(suggest_tool(b"Meld"), Some("meld"));
/// assert_eq!(suggest_tool(b"kdiff"), Some("kdiff3"));
/// assert_eq!(suggest_tool(b"meld"), None);
/// assert_eq!(suggest_tool(b"intellij"), None);
/// ```
pub fn suggest_tool(name: &[u8]) -> Option<&'static str> {
    if merge_tool(name).is_some() {
        return None;
    }
    let mut lower = [0u8; 64];
    let n = super::lowered(name, &mut lower)?;
    let limit = if n.len() <= 4 { 1 } else { 2 };
    TOOLS
        .iter()
        .filter_map(|t| Some((super::distance(n, t.name.as_bytes(), limit)?, t.name)))
        .min_by_key(|&(d, _)| d)
        .map(|(_, name)| name)
}
