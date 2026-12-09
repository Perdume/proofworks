//! git configuration: where a setting comes from and what git does with it.
//!
//! - `gitconfig_explain`: for the files git reads in the project (system,
//!   global, repository, worktree and everything they include), the value
//!   git uses for each key asked and every file and line that sets it, in
//!   git's order, with the ones it overrides; every `include.path` and
//!   `includeIf` with whether its condition held and why not; what
//!   `insteadOf` / `pushInsteadOf` turn a URL into and which rule did it;
//!   the credential helpers git runs for that URL, in order, and the
//!   `credential.<url>` entries that do not apply and why; the
//!   `http.<url>.*` settings for it; a remote's fetch and push URLs; the
//!   author and committer `git commit` writes; and why git refuses an
//!   alias.
//!
//! Engine: `gitconfig` (a line-by-line port of git's config parser, include
//! machinery, `insteadOf`, credential and alias code, measured against git
//! 2.43 and 2.52.0). The tool reads the same files git reads, wherever they
//! are: `~/.gitconfig` and `/etc/gitconfig` are outside the project, and
//! values that hold passwords or tokens are masked in the result.

use crate::root::{Root, MAX_FILE_BYTES, ROOT_DESCRIPTION};
use crate::val::{arr, b, get_str, get_strings, n, null, obj, opt_s, s};
use gitconfig::credential::{self, Matched, Miss, Request};
use gitconfig::ident::{IdentEnv, Identity, Role};
use gitconfig::include::{self, Env, Include, IncludeOutcome, Loaded, Options, Scope, StdEnv};
use gitconfig::lint::{self, AliasFailure, Finding, Hazard, Place, Severity};
use gitconfig::remote::{EmptyUrl, Rewrites};
use gitconfig::wildmatch::{wildmatch, CASEFOLD, PATHNAME};
use gitconfig::{Config, Dialect, Entry, Key};
use mcpserve::{Json, Tool, ToolResult};
use std::collections::BTreeMap;
use std::path::Path;

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![gitconfig_explain()]
}

/// Most keys in one call.
pub const MAX_KEYS: usize = 50;
/// Most aliases in one call.
pub const MAX_ALIASES: usize = 50;
/// Longest URL or remote name.
pub const MAX_URL_CHARS: usize = 4096;
/// Most findings listed in an overview.
const MAX_FINDINGS: usize = 100;
/// Most remote URLs quoted when a `hasconfig:` condition is false.
const MAX_QUOTED_URLS: usize = 5;

const GIT_VERSION_DESCRIPTION: &str = "The git version to answer for, e.g. \"2.43.0\" or the output of `git --version`. Up to 2.44 unquoted tabs inside a value became spaces; up to 2.45 an empty remote URL was a URL instead of clearing the list; 2.36 to 2.52 crash on a valueless remote.*.url when a hasconfig: condition is evaluated; up to 2.45 git did not know --no-lazy-fetch and --no-advice at the start of an alias. Default: current git.";

fn gitconfig_explain() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{
"root":{{"type":"string","description":"{ROOT_DESCRIPTION} git runs here: the repository is found from it as git finds it."}},
"keys":{{"type":"array","items":{{"type":"string","minLength":1,"maxLength":{MAX_URL_CHARS}}},"minItems":1,"maxItems":{MAX_KEYS},"description":"Config keys to explain, as git config takes them: user.email, core.autocrlf, remote.origin.url, pull.rebase. Section and name in any case, the subsection as written. For http.<url>.* settings give url instead."}},
"url":{{"type":"string","minLength":1,"maxLength":{MAX_URL_CHARS},"description":"A repository URL as written in a remote, a submodule or a clone/fetch/push command (https://github.com/org/repo.git, git@github.com:org/repo.git): what url.<base>.insteadOf and pushInsteadOf turn it into and which rule did it, the credential helpers git runs for it in order (http and https), credential.<url> entries for the same host that do not apply and why, and the http.<url>.* settings that apply to it."}},
"remote":{{"type":"string","minLength":1,"maxLength":{MAX_URL_CHARS},"description":"A remote name (origin): its fetch and push URLs as git remote get-url [--push] --all prints them, each with the setting it comes from and the rewrite rule applied."}},
"aliases":{{"type":"array","items":{{"type":"string","minLength":1,"maxLength":200}},"minItems":1,"maxItems":{MAX_ALIASES},"description":"Alias names to check (lg for git lg): what git runs, or why it refuses to (the message and exit status git gives). Without keys, url, remote or aliases, the result lists every alias git cannot run or never runs."}},
"git_version":{{"type":"string","description":"{git_version}"}}
}},"additionalProperties":false}}"#,
        git_version = GIT_VERSION_DESCRIPTION.replace('"', "\\\"")
    );
    let location = r#"{"type":"object","properties":{"file":{"type":"string"},"line":{"type":"integer"}},"required":["file","line"],"additionalProperties":false}"#;
    let finding = r#"{"type":"object","properties":{"kind":{"type":"string","description":"The gitconfig lint finding, e.g. BadValue, UnknownKey, GitdirPattern, PlaintextSecret."},"severity":{"type":"string","enum":["breaks","silent","secret"],"description":"breaks: git dies or aborts on it; silent: git silently does something other than what the file says; secret: a password or token in plain text."},"message":{"type":"string"},"file":{"type":"string"},"line":{"type":"integer"}},"required":["kind","severity","message","file","line"],"additionalProperties":false}"#;
    let rule = format!(
        r#"{{"type":["object","null"],"description":"The url.<base>.insteadOf (or pushInsteadOf) entry that rewrote it; null when no rule matches.","properties":{{"setting":{{"type":"string","enum":["insteadOf","pushInsteadOf"]}},"base":{{"type":"string"}},"prefix":{{"type":"string"}},"location":{location}}},"required":["setting","base","prefix","location"],"additionalProperties":false}}"#
    );
    let remote_url = format!(
        r#"{{"type":"object","properties":{{"url":{{"type":"string","description":"The URL git uses."}},"written":{{"type":"string","description":"As the setting writes it (or the remote's name, for a remote without a URL)."}},"setting":{{"type":"string","enum":["url","pushurl","name"]}},"location":{{"anyOf":[{location},{{"type":"null"}}]}},"rule":{rule}}},"required":["url","written","setting","location","rule"],"additionalProperties":false}}"#
    );
    let output = format!(
        r#"{{"type":"object","properties":{{
"repository":{{"type":["object","null"],"description":"The repository git finds from the root; null outside one.","properties":{{"git_dir":{{"type":"string","description":"Its git directory, symbolic links resolved (what gitdir: conditions match first)."}},"branch":{{"type":["string","null"],"description":"The branch HEAD points to; null when detached."}}}},"required":["git_dir","branch"],"additionalProperties":false}},
"files":{{"type":"array","description":"The files git reads here, in git's order: system, global, repository (local), worktree, each followed by the files it includes. Paths inside the root are relative to it, paths under $HOME start with ~/.","items":{{"type":"object","properties":{{"file":{{"type":"string"}},"scope":{{"type":"string","enum":["system","global","local","worktree"]}},"exists":{{"type":"boolean","description":"false: git looks for this file and skips it, as it does not exist."}},"included_from":{{"anyOf":[{location},{{"type":"null"}}]}},"outside_root":{{"type":"boolean"}}}},"required":["file","scope","exists","included_from","outside_root"],"additionalProperties":false}}}},
"includes":{{"type":"array","description":"Every include.path and includeIf.<condition>.path git meets, in order.","items":{{"type":"object","properties":{{"location":{location},"condition":{{"type":["string","null"],"description":"The includeIf condition as written (gitdir:~/work/); null for include.path."}},"held":{{"type":"boolean"}},"pattern":{{"type":["string","null"],"description":"The pattern git matched, as git builds it (~/ expanded, **/ in front of a relative gitdir: pattern, ** after a trailing /)."}},"target":{{"type":["string","null"],"description":"The file git looked for."}},"outcome":{{"type":"string","enum":["read","missing","condition_false","failed"]}},"why":{{"type":"string"}}}},"required":["location","condition","held","pattern","target","outcome","why"],"additionalProperties":false}}}},
"error":{{"type":["object","null"],"description":"git stops reading its configuration here: every git command dies with this message.","properties":{{"message":{{"type":"string"}},"location":{{"anyOf":[{location},{{"type":"null"}}]}}}},"required":["message","location"],"additionalProperties":false}},
"keys":{{"type":"array","items":{{"type":"object","properties":{{
"key":{{"type":"string","description":"The key as git names it (section and name in lower case)."}},
"error":{{"type":["string","null"],"description":"git config refuses the key itself (invalid key)."}},
"found":{{"type":"boolean"}},
"value":{{"type":["string","null"],"description":"What git config --get prints: the last value git reads; null when not set or set without = (then a boolean reads it as true)."}},
"valueless":{{"type":"boolean","description":"The value git uses is written without = (a boolean reads it as true)."}},
"values":{{"type":"array","description":"Every value in the order git reads them; the last one git reads wins for a single-valued key, settings that take a list (remote.*.fetch, credential.helper, ...) use all of them.","items":{{"type":"object","properties":{{"value":{{"type":["string","null"]}},"location":{location},"scope":{{"type":"string","enum":["system","global","local","worktree"]}},"included":{{"type":"boolean"}},"read_by_git":{{"type":"boolean","description":"false: git ignores the key in this file (safe.directory in a repository's config, for example)."}},"effective":{{"type":"boolean"}}}},"required":["value","location","scope","included","read_by_git","effective"],"additionalProperties":false}}}},
"explanation":{{"type":"string"}},
"suggestion":{{"type":["string","null"],"description":"The key git knows that this one is likely a misspelling of."}},
"findings":{{"type":"array","items":{finding}}}
}},"required":["key","error","found","value","valueless","values","explanation","suggestion","findings"],"additionalProperties":false}}}},
"identity":{{"type":["object","null"],"description":"The author and committer git commit writes, from user.*, author.*, committer.* and the environment.","properties":{{"author":{{"anyOf":[{{"type":"object","properties":{{"name":{{"type":["string","null"]}},"email":{{"type":["string","null"]}}}},"required":["name","email"],"additionalProperties":false}},{{"type":"null"}}]}},"committer":{{"anyOf":[{{"type":"object","properties":{{"name":{{"type":["string","null"]}},"email":{{"type":["string","null"]}}}},"required":["name","email"],"additionalProperties":false}},{{"type":"null"}}]}},"dies":{{"type":["string","null"],"description":"git commit dies with this message."}},"notes":{{"type":"array","items":{{"type":"string"}}}}}},"required":["author","committer","dies","notes"],"additionalProperties":false}},
"url":{{"type":["object","null"],"properties":{{
"url":{{"type":"string"}},
"fetch_url":{{"type":"string","description":"What git clone, fetch and ls-remote contact."}},
"fetch_rule":{rule},
"push_url":{{"type":"string","description":"What git push contacts when the URL is a remote's url (or given to git push): pushInsteadOf first, else insteadOf."}},
"push_rule":{rule},
"credential":{{"type":["object","null"],"description":"The credential helpers for the fetch URL; null for URLs git asks no helper for (ssh, scp-like user@host:path, local paths).","properties":{{
"complete":{{"type":"boolean","description":"The URL holds a user name and a password: git asks no helper."}},
"helpers":{{"type":"array","items":{{"type":"object","properties":{{"helper":{{"type":"string"}},"command":{{"type":"string","description":"The shell command git runs for a get."}},"location":{location},"partial_url":{{"type":"boolean"}}}},"required":["helper","command","location","partial_url"],"additionalProperties":false}}}},
"cleared":{{"type":"array","description":"Helpers an empty helper = later in git's order threw away.","items":{{"type":"object","properties":{{"helper":{{"type":"string"}},"location":{location},"cleared_by":{location}}},"required":["helper","location","cleared_by"],"additionalProperties":false}}}},
"username":{{"type":["string","null"]}},
"username_from":{{"type":["string","null"],"enum":["url","config",null]}},
"path_sent":{{"type":["boolean","null"],"description":"For http(s): whether helpers get the URL's path (credential.useHttpPath)."}},
"prompt":{{"type":"string","description":"What git asks at the terminal when no helper answers."}},
"not_applied":{{"type":"array","items":{{"type":"object","properties":{{"key":{{"type":"string"}},"location":{location},"why":{{"type":"string"}}}},"required":["key","location","why"],"additionalProperties":false}}}},
"cargo_helpers":{{"type":["array","null"],"description":"The helpers cargo (git2-rs) runs instead, when they differ from git's; null when the same.","items":{{"type":"object","properties":{{"helper":{{"type":"string"}},"location":{location}}},"required":["helper","location"],"additionalProperties":false}}}}
}},"required":["complete","helpers","cleared","username","username_from","path_sent","prompt","not_applied","cargo_helpers"],"additionalProperties":false}},
"credential_note":{{"type":["string","null"]}},
"http":{{"type":"array","description":"The http.* settings for the fetch URL (git config --get-urlmatch http URL): the most specific matching http.<url>.<name>, else http.<name>.","items":{{"type":"object","properties":{{"key":{{"type":"string"}},"value":{{"type":["string","null"]}},"url_pattern":{{"type":["string","null"]}},"location":{location}}},"required":["key","value","url_pattern","location"],"additionalProperties":false}}}},
"error":{{"type":["string","null"]}}
}},"required":["url","fetch_url","fetch_rule","push_url","push_rule","credential","credential_note","http","error"],"additionalProperties":false}},
"remote":{{"type":["object","null"],"properties":{{"name":{{"type":"string"}},"configured":{{"type":"boolean","description":"Some remote.<name>.* setting exists; false: git takes the name for a URL."}},"fetch_urls":{{"type":"array","items":{remote_url}}},"push_urls":{{"type":"array","items":{remote_url}}},"error":{{"type":["string","null"]}}}},"required":["name","configured","fetch_urls","push_urls","error"],"additionalProperties":false}},
"aliases":{{"type":"array","items":{{"type":"object","properties":{{
"name":{{"type":"string"}},
"defined":{{"type":"boolean"}},
"value":{{"type":["string","null"]}},
"location":{{"anyOf":[{location},{{"type":"null"}}]}},
"builtin":{{"type":"boolean","description":"A git command has this name: git runs the command and never reads the alias."}},
"shell":{{"type":"boolean","description":"The value starts with ! and runs in a shell."}},
"runs":{{"type":"boolean","description":"git gets to run a command (built-in, shell, or a git-<name> program it looks for)."}},
"failure":{{"type":["object","null"],"properties":{{"kind":{{"type":"string"}},"alias":{{"type":"string","description":"The alias in the chain whose value fails."}},"message":{{"type":"string","description":"git's error message: the first line it prints to stderr (for a bare !, the fatal: line that follows git 2.43's 'error: cannot run'); empty when it only prints a path."}},"exit_code":{{"type":"integer"}}}},"required":["kind","alias","message","exit_code"],"additionalProperties":false}},
"explanation":{{"type":"string"}}
}},"required":["name","defined","value","location","builtin","shell","runs","failure","explanation"],"additionalProperties":false}}}},
"findings":{{"type":"array","description":"Without keys, url, remote or aliases: what breaks git, what git silently ignores and plain-text secrets in the files git reads.","items":{finding}}}
}},"required":["repository","files","includes","error","keys","identity","url","remote","aliases","findings"],"additionalProperties":false}}"#
    );
    Tool::new(
        "gitconfig_explain",
        "Where a git setting comes from, and what git does with it",
        "Explains the git configuration that applies in the project, from the files git itself reads (system, ~/.gitconfig, ~/.config/git/config, .git/config, config.worktree and everything they include): the value git uses for each key and every file and line that sets it in git's order, with the ones it overrides; whether each includeIf condition (gitdir:, gitdir/i:, onbranch:, hasconfig:remote.*.url:) holds and why not (gitdir:~/work without a trailing slash, a symbolic link, an unknown condition); what url.<base>.insteadOf and pushInsteadOf turn a URL into; the credential helpers git runs for a URL, in order, and the credential.<url> sections that do not apply and why; the http.<url>.* settings for a URL; a remote's fetch and push URLs; the author and committer git commit writes (author.email in ~/.gitconfig beats a repository's user.email); and why git refuses an alias (git lg = --no-pager log). Call it instead of reading config files by hand when a commit has the wrong name or email, an includeIf does not apply, git push or fetch goes to an unexpected URL, git keeps asking for a password, or an alias fails. Read-only; values holding passwords or tokens are masked.",
        &input,
        handler,
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

fn handler(args: &Json) -> ToolResult {
    explain_with(args, &|k| std::env::var_os(k).map(|v| v.into_encoded_bytes()))
}

// ---------------------------------------------------------------------------
// the git version
// ---------------------------------------------------------------------------

/// What differs between git releases for these questions.
#[derive(Clone, Copy, Debug)]
struct Release {
    dialect: Dialect,
    crashes_on_valueless_url: bool,
    empty_url: EmptyUrl,
    older_alias_options: bool,
}

impl Release {
    fn current() -> Release {
        Release {
            dialect: Dialect::default(),
            crashes_on_valueless_url: false,
            empty_url: EmptyUrl::Resets,
            older_alias_options: false,
        }
    }

    fn parse(text: &str) -> Option<Release> {
        let t = text.trim();
        let t = t.strip_prefix("git version ").unwrap_or(t);
        let mut it = t.split('.');
        let major: u32 = it.next()?.trim().parse().ok()?;
        let minor: u32 = it.next()?.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()?;
        let v = (major, minor);
        Some(Release {
            dialect: if v <= (2, 44) { Dialect::Git244 } else { Dialect::Git245 },
            crashes_on_valueless_url: (2, 36) <= v && v <= (2, 52),
            empty_url: if v <= (2, 45) { EmptyUrl::Kept } else { EmptyUrl::Resets },
            older_alias_options: v <= (2, 45),
        })
    }
}

// ---------------------------------------------------------------------------
// the files git reads
// ---------------------------------------------------------------------------

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn scope_name(s: Scope) -> &'static str {
    match s {
        Scope::System => "system",
        Scope::Global => "global",
        Scope::Local => "local",
        Scope::Worktree => "worktree",
    }
}

fn place(scope: Scope, included: bool) -> Place {
    match (scope, included) {
        (Scope::System, false) => Place::System,
        (Scope::System, true) => Place::SystemInclude,
        (Scope::Global, false) => Place::Global,
        (Scope::Global, true) => Place::GlobalInclude,
        (Scope::Local, false) => Place::Local,
        (Scope::Local, true) => Place::LocalInclude,
        (Scope::Worktree, false) => Place::Worktree,
        (Scope::Worktree, true) => Place::WorktreeInclude,
    }
}

/// Masks the password of every `scheme://user:password@` in a text.
pub fn mask_userinfo(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("://") {
        out.push_str(&rest[..i + 3]);
        rest = &rest[i + 3..];
        let end = rest.find(['/', '?', '#', ' ', '\t', '"']).unwrap_or(rest.len());
        let authority = &rest[..end];
        if let Some(at) = authority.rfind('@') {
            let userinfo = &authority[..at];
            if let Some(colon) = userinfo.find(':') {
                out.push_str(&userinfo[..colon + 1]);
                out.push_str("****");
                out.push_str(&authority[at..]);
                rest = &rest[end..];
                continue;
            }
        }
        out.push_str(authority);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// A secret value as the result shows it: a header keeps its name and
/// scheme (`Authorization: Bearer ****`), anything else becomes `****`.
fn mask_secret(value: &str) -> String {
    if let Some(colon) = value.find(':') {
        let (name, rest) = value.split_at(colon + 1);
        let words: Vec<&str> = rest.split_whitespace().collect();
        if !name.contains(char::is_whitespace) && !words.is_empty() {
            let mut out = name.to_string();
            for w in &words[..words.len() - 1] {
                out.push(' ');
                out.push_str(w);
            }
            out.push_str(" ****");
            return out;
        }
    }
    "****".to_string()
}

/// One file git reads, as the result lists it.
struct FileInfo {
    shown: String,
    scope: Scope,
    exists: bool,
    included_from: Option<(String, usize)>,
    outside_root: bool,
}

/// Where an entry of the merged configuration comes from.
#[derive(Clone)]
struct Origin {
    /// Index into `Loaded::files`.
    file: usize,
    scope: Scope,
    included: bool,
    /// The line where the entry starts (lint's line numbers).
    start_line: usize,
}

struct Ctx {
    root: Root,
    home: Option<String>,
    release: Release,
    env: StdEnv,
    roots: Vec<(Scope, Vec<u8>)>,
    loaded: Loaded,
    cfg: Config,
    origins: Vec<Origin>,
    files: Vec<FileInfo>,
    /// Displayed path of each entry of `Loaded::files`.
    shown: Vec<String>,
    /// Lint findings by index of `Loaded::files` (empty when unreadable).
    findings: Vec<Vec<Finding>>,
    /// Entries whose value is a secret (by index in `cfg`).
    secret: Vec<bool>,
    vars: BTreeMap<String, Vec<u8>>,
}

const VARS: &[&str] = &[
    "HOME",
    "XDG_CONFIG_HOME",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_COMMON_DIR",
    "GIT_AUTHOR_NAME",
    "GIT_AUTHOR_EMAIL",
    "GIT_COMMITTER_NAME",
    "GIT_COMMITTER_EMAIL",
    "EMAIL",
];

fn line_starts(bytes: &[u8]) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (i, &c) in bytes.iter().enumerate() {
        if c == b'\n' && i + 1 < bytes.len() {
            starts.push(i + 1);
        }
    }
    starts
}

fn line_of(starts: &[usize], offset: usize) -> usize {
    match starts.binary_search(&offset) {
        Ok(i) => i + 1,
        Err(i) => i,
    }
}

impl Ctx {
    fn open(args: &Json, vars: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Ctx, String> {
        let root = Root::from_args(args)?;
        let release = match get_str(args, "git_version") {
            Some(v) => Release::parse(v).ok_or_else(|| format!("git_version {v:?}: expected a version such as \"2.43.0\""))?,
            None => Release::current(),
        };
        let vars: BTreeMap<String, Vec<u8>> = VARS.iter().filter_map(|k| vars(k).map(|v| (k.to_string(), v))).collect();
        let home = vars.get("HOME").filter(|h| !h.is_empty()).cloned();
        let mut env = StdEnv::new(&root.dir)
            .map_err(|e| format!("root {}: {e}", root.dir.display()))?
            .with_pwd(Some(root.dir.as_os_str().as_encoded_bytes()))
            .with_home(home.as_deref())
            .discover_below(&[]);
        let roots = env.config_scopes(|k| vars.get(k).cloned()).map_err(|e| format!("git: {e}"))?;
        let refs: Vec<&[u8]> = roots.iter().map(|(_, p)| p.as_slice()).collect();
        let loaded = include::load(&mut env, &refs, Options::git(release.dialect, release.crashes_on_valueless_url));
        let cfg = loaded.config();
        let home = home.map(|h| lossy(&h).trim_end_matches('/').to_string()).filter(|h| !h.is_empty());
        let mut ctx = Ctx {
            root,
            home,
            release,
            env,
            roots,
            cfg,
            origins: Vec::new(),
            files: Vec::new(),
            shown: Vec::new(),
            findings: Vec::new(),
            secret: Vec::new(),
            vars,
            loaded,
        };
        ctx.index();
        Ok(ctx)
    }

    /// How the result names a path: relative to the root inside it, `~/`
    /// under `$HOME` (also inside the root, when `$HOME` is below the root),
    /// else as git names it.
    fn show(&self, p: &[u8]) -> String {
        let text = lossy(p);
        let path = Path::new(&text);
        // The more specific of the two when the home is inside the root.
        let home_inside = self.home.as_ref().is_some_and(|h| Path::new(h).starts_with(&self.root.dir) && path.starts_with(h));
        if let (Ok(rel), false) = (path.strip_prefix(&self.root.dir), home_inside) {
            let r = rel.to_string_lossy().replace('\\', "/");
            return if r.is_empty() { ".".into() } else { r };
        }
        if let Some(home) = &self.home {
            if let Some(rest) = text.strip_prefix(home.as_str()) {
                if rest.is_empty() {
                    return "~".into();
                }
                if let Some(rest) = rest.strip_prefix('/') {
                    return format!("~/{rest}");
                }
            }
        }
        text
    }

    /// A path or pattern with `$HOME` shortened to `~`, never relative to
    /// the root (for git directories and gitdir: patterns).
    fn show_abs(&self, p: &[u8]) -> String {
        let text = lossy(p);
        if let Some(home) = &self.home {
            if let Some(rest) = text.strip_prefix(home.as_str()) {
                if rest.is_empty() || rest.starts_with('/') {
                    return format!("~{rest}");
                }
            }
        }
        text
    }

    fn inside_root(&self, p: &[u8]) -> bool {
        Path::new(&lossy(p)).starts_with(&self.root.dir)
    }

    /// Files, entry origins, lint findings and secrets.
    fn index(&mut self) {
        let files = self.loaded.files().to_vec();
        self.shown = files.iter().map(|f| self.show(f)).collect();
        // Each opened file is a top-level file or the target of the next
        // include recorded as read whose including file is already open.
        let reads: Vec<&Include> = self.loaded.includes().iter().filter(|r| r.outcome == IncludeOutcome::Read).collect();
        let (mut next_root, mut next_read) = (0usize, 0usize);
        let mut seen: Vec<&[u8]> = Vec::new();
        let mut infos = Vec::new();
        let mut scope_of_file = Vec::new();
        let mut current = Scope::System;
        for f in &files {
            let is_read = reads
                .get(next_read)
                .is_some_and(|r| r.target.as_deref() == Some(f.as_slice()) && seen.contains(&r.file.as_slice()));
            if is_read {
                let r = reads[next_read];
                next_read += 1;
                infos.push(FileInfo {
                    shown: self.show(f),
                    scope: current,
                    exists: true,
                    included_from: Some((self.show(&r.file), r.line)),
                    outside_root: !self.inside_root(f),
                });
            } else {
                while next_root < self.roots.len() && self.roots[next_root].1 != *f {
                    let (sc, p) = &self.roots[next_root];
                    infos.push(FileInfo { shown: self.show(p), scope: *sc, exists: false, included_from: None, outside_root: !self.inside_root(p) });
                    next_root += 1;
                }
                if let Some((sc, _)) = self.roots.get(next_root) {
                    current = *sc;
                    next_root += 1;
                }
                infos.push(FileInfo { shown: self.show(f), scope: current, exists: true, included_from: None, outside_root: !self.inside_root(f) });
            }
            scope_of_file.push(current);
            seen.push(f);
        }
        // Top-level files git looked for after the last one it read.
        for (sc, p) in &self.roots[next_root.min(self.roots.len())..] {
            infos.push(FileInfo { shown: self.show(p), scope: *sc, exists: false, included_from: None, outside_root: !self.inside_root(p) });
        }
        self.files = infos;

        // Lint each opened file once (a file opened twice is linted twice;
        // it is cheap) and find each entry's starting line.
        let mut starts_of = Vec::new();
        for f in &files {
            let bytes = read_capped(f);
            self.findings.push(bytes.as_deref().and_then(|b| lint::lint(b).ok()).unwrap_or_default());
            starts_of.push(bytes.map(|b| line_starts(&b)));
        }
        let mut origins = Vec::new();
        for l in self.loaded.entries() {
            let file = files.iter().position(|f| std::ptr::eq(f.as_slice(), l.path)).or_else(|| files.iter().position(|f| f.as_slice() == l.path)).unwrap_or(0);
            let start_line = match &starts_of[file] {
                Some(st) => line_of(st, l.entry.span().start),
                None => l.entry.line(),
            };
            let scope = self.roots.get(l.root).map_or(scope_of_file[file], |(s, _)| *s);
            origins.push(Origin { file, scope, included: l.included, start_line });
        }
        self.secret = origins
            .iter()
            .map(|o| {
                self.findings[o.file]
                    .iter()
                    .any(|f| f.line == o.start_line && matches!(f.hazard, Hazard::PlaintextSecret | Hazard::PlaintextPassword))
            })
            .collect();
        self.origins = origins;
    }

    fn entry_index(&self, e: &Entry) -> Option<usize> {
        self.cfg.entries().iter().position(|x| std::ptr::eq(x, e))
    }

    fn location_of(&self, i: usize) -> Json {
        let o = &self.origins[i];
        obj(vec![("file", s(self.shown[o.file].clone())), ("line", n(self.cfg.entries()[i].line()))])
    }

    fn at(&self, i: usize) -> String {
        let o = &self.origins[i];
        format!("{}:{}", self.shown[o.file], self.cfg.entries()[i].line())
    }

    fn entry_location(&self, e: &Entry) -> Json {
        match self.entry_index(e) {
            Some(i) => self.location_of(i),
            None => obj(vec![("file", s("")), ("line", n(e.line()))]),
        }
    }

    fn entry_at(&self, e: &Entry) -> String {
        self.entry_index(e).map_or_else(|| format!("line {}", e.line()), |i| self.at(i))
    }

    /// An entry's value as the result shows it.
    fn value_of(&self, i: usize) -> Option<String> {
        let v = self.cfg.entries()[i].value()?;
        let text = lossy(v);
        Some(if self.secret[i] && !text.contains("://") { mask_secret(&text) } else { mask_userinfo(&text) })
    }

    fn key_shown(&self, key: &[u8]) -> String {
        mask_userinfo(&lossy(key))
    }

    /// Whether git reads the entry where it is.
    fn read_by_git(&self, i: usize) -> bool {
        let o = &self.origins[i];
        match lint::scoped_key(self.cfg.entries()[i].key()) {
            Some(k) => k.read_from.contains(&place(o.scope, o.included)),
            None => true,
        }
    }

    fn findings_at(&self, i: usize) -> Vec<(Finding, String)> {
        let o = &self.origins[i];
        let e = &self.cfg.entries()[i];
        self.findings[o.file]
            .iter()
            .filter(|f| f.line == o.start_line && f.hazard.severity() != Severity::Portability)
            .map(|f| (*f, finding_message(f.hazard, e.key(), e.value())))
            .collect()
    }

    fn finding_json(&self, file: usize, f: Finding, message: String) -> Json {
        obj(vec![
            ("kind", s(format!("{:?}", f.hazard))),
            ("severity", s(severity_name(f.hazard.severity()))),
            ("message", s(message)),
            ("file", s(self.shown[file].clone())),
            ("line", n(f.line)),
        ])
    }

    fn var(&self, k: &str) -> Option<&[u8]> {
        self.vars.get(k).map(|v| v.as_slice())
    }
}

fn read_capped(path: &[u8]) -> Option<Vec<u8>> {
    let p = Path::new(std::ffi::OsStr::from_bytes_compat(path));
    let meta = std::fs::metadata(p).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    std::fs::read(p).ok()
}

/// `OsStr` from bytes on every platform the server builds for.
trait FromBytesCompat {
    fn from_bytes_compat(b: &[u8]) -> &std::ffi::OsStr;
}

impl FromBytesCompat for std::ffi::OsStr {
    #[cfg(unix)]
    fn from_bytes_compat(b: &[u8]) -> &std::ffi::OsStr {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::OsStr::from_bytes(b)
    }
    #[cfg(not(unix))]
    fn from_bytes_compat(b: &[u8]) -> &std::ffi::OsStr {
        std::ffi::OsStr::new(std::str::from_utf8(b).unwrap_or(""))
    }
}

fn severity_name(s: Severity) -> &'static str {
    match s {
        Severity::Breaks => "breaks",
        Severity::Silent => "silent",
        Severity::Secret => "secret",
        Severity::Portability => "portability",
    }
}

fn finding_message(h: Hazard, key: &[u8], value: Option<&[u8]>) -> String {
    let mut m = h.summary().to_string();
    match h {
        Hazard::BadValue => {
            if let Some(w) = value.and_then(|v| lint::suggest_value(key, v)) {
                m.push_str(&format!("; did you mean '{w}'?"));
            }
            if let Some(r) = value.and_then(|v| lint::suggest_refspec(key, v)) {
                m.push_str(&format!("; did you mean '{}'?", lossy(&r)));
            }
        }
        Hazard::UnknownKey => {
            if let Some(k) = lint::suggest(key) {
                m.push_str(&format!("; did you mean {k}?"));
            }
        }
        _ => {}
    }
    m
}

// ---------------------------------------------------------------------------
// the handler
// ---------------------------------------------------------------------------

/// The tool with the environment variables git would see given by `vars`
/// (`HOME`, `XDG_CONFIG_HOME`, `GIT_CONFIG_GLOBAL`, `GIT_CONFIG_SYSTEM`,
/// `GIT_CONFIG_NOSYSTEM`, `GIT_COMMON_DIR`, `GIT_AUTHOR_*`,
/// `GIT_COMMITTER_*`, `EMAIL`); the MCP tool passes the server's own.
pub fn explain_with(args: &Json, vars: &dyn Fn(&str) -> Option<Vec<u8>>) -> ToolResult {
    let mut ctx = match Ctx::open(args, vars) {
        Ok(c) => c,
        Err(e) => return ToolResult::error(e),
    };
    let keys = get_strings(args, "keys");
    let url = get_str(args, "url");
    let remote = get_str(args, "remote");
    let alias_names = get_strings(args, "aliases");
    let overview = keys.is_empty() && url.is_none() && remote.is_none() && alias_names.is_empty();

    let mut sentences: Vec<String> = Vec::new();
    let error = load_error(&ctx);
    if let Some((msg, _)) = &error {
        sentences.push(format!("git stops reading its configuration: {msg}; every git command dies here, and the values below are only those before the error."));
    }

    let includes = includes_json(&mut ctx);
    let not_applied: Vec<String> = ctx
        .loaded
        .includes()
        .iter()
        .filter(|r| r.condition.is_some() && r.outcome == IncludeOutcome::ConditionFalse)
        .map(|r| format!("includeIf \"{}\" at {}:{}", lossy(r.condition.as_deref().unwrap_or_default()), ctx.show(&r.file), r.line))
        .collect();

    let mut keys_json = Vec::new();
    let mut ident_asked = overview;
    for k in &keys {
        let (j, sentence) = explain_key(&ctx, k);
        keys_json.push(j);
        sentences.push(sentence);
        let lower = k.to_ascii_lowercase();
        if lower.starts_with("user.") || lower.starts_with("author.") || lower.starts_with("committer.") {
            ident_asked = true;
        }
    }

    let identity = if ident_asked { Some(identity_json(&ctx, &mut sentences, !keys.is_empty())) } else { None };

    let url_json = url.map(|u| explain_url(&ctx, u, &mut sentences));
    let remote_json = remote.map(|r| explain_remote(&ctx, r, &mut sentences));

    let aliases_json = if overview {
        overview_aliases(&ctx, &mut sentences)
    } else {
        alias_names.iter().map(|a| explain_alias(&ctx, a, &mut sentences)).collect()
    };

    let mut findings = Vec::new();
    if overview {
        let mut seen = std::collections::BTreeSet::new();
        for (fi, list) in ctx.findings.iter().enumerate() {
            if !seen.insert(ctx.loaded.files()[fi].clone()) {
                continue;
            }
            for f in list.iter().filter(|f| f.hazard.severity() != Severity::Portability) {
                if findings.len() >= MAX_FINDINGS {
                    break;
                }
                let entry = ctx.origins.iter().position(|o| o.file == fi && o.start_line == f.line);
                let (key, value) = entry.map_or((&b""[..], None), |i| (ctx.cfg.entries()[i].key(), ctx.cfg.entries()[i].value()));
                findings.push(ctx.finding_json(fi, *f, finding_message(f.hazard, key, value)));
            }
        }
        let read = ctx.files.iter().filter(|f| f.exists).count();
        let mut first = format!(
            "git reads {} here ({})",
            crate::val::plural(read, "config file", "config files"),
            ctx.files.iter().filter(|f| f.exists).map(|f| f.shown.clone()).collect::<Vec<_>>().join(", ")
        );
        if !findings.is_empty() {
            first.push_str(&format!("; {} that break git, that git silently ignores, or secrets", crate::val::plural(findings.len(), "finding", "findings")));
        }
        first.push('.');
        sentences.insert(usize::from(error.is_some()), first);
    }
    if !not_applied.is_empty() {
        sentences.push(format!(
            "Not applied: {} (see includes for why).",
            not_applied.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
                + &if not_applied.len() > 3 { format!(" and {} more", not_applied.len() - 3) } else { String::new() }
        ));
    }

    let repository = ctx.env.git_dir().map(|gd| {
        let branch = ctx.env.head_branch();
        obj(vec![("git_dir", s(ctx.show_abs(&gd.real))), ("branch", opt_s(branch.map(|b| lossy(&b))))])
    });
    let files: Vec<Json> = ctx
        .files
        .iter()
        .map(|f| {
            obj(vec![
                ("file", s(f.shown.clone())),
                ("scope", s(scope_name(f.scope))),
                ("exists", b(f.exists)),
                (
                    "included_from",
                    f.included_from.as_ref().map_or(null(), |(file, line)| obj(vec![("file", s(file.clone())), ("line", n(*line))])),
                ),
                ("outside_root", b(f.outside_root)),
            ])
        })
        .collect();
    let error_json = error.map_or(null(), |(message, loc)| {
        obj(vec![("message", s(message)), ("location", loc.map_or(null(), |(f, l)| obj(vec![("file", s(f)), ("line", n(l))])))])
    });
    let summary = sentences.join(" ");
    let result = obj(vec![
        ("repository", repository.unwrap_or(null())),
        ("files", arr(files)),
        ("includes", arr(includes)),
        ("error", error_json),
        ("keys", arr(keys_json)),
        ("identity", identity.unwrap_or(null())),
        ("url", url_json.unwrap_or(null())),
        ("remote", remote_json.unwrap_or(null())),
        ("aliases", arr(aliases_json)),
        ("findings", arr(findings)),
    ]);
    ToolResult::ok(summary, result)
}

/// git's fatal error while reading the files, and where.
fn load_error(ctx: &Ctx) -> Option<(String, Option<(String, usize)>)> {
    let e = ctx.loaded.result().err()?;
    let file = ctx.show(&e.file);
    let message = match e.kind {
        _ if e.is_bad_config_line() => format!("fatal: bad config line {} in file {file}", e.line),
        include::LoadErrorKind::Inaccessible => format!("fatal: unable to access '{}'", ctx.show(&e.target)),
        include::LoadErrorKind::TooDeep => format!("fatal: exceeded maximum include depth ({}) while including {} from {file}", include::MAX_DEPTH, ctx.show(&e.target)),
        include::LoadErrorKind::RemoteUrlInHasconfig => {
            "fatal: remote URLs cannot be configured in file directly or indirectly included by includeIf.hasconfig:remote.*.url".to_string()
        }
        include::LoadErrorKind::InvalidPath => format!("fatal: Invalid path '{}'", ctx.show(&e.target)),
        include::LoadErrorKind::ValuelessRemoteUrl => {
            format!("a remote.*.url without a value at {file}:{}: git 2.36 to 2.52 crash (segmentation fault) evaluating a hasconfig: condition", e.line)
        }
        _ => format!("fatal: unable to read config file '{file}'"),
    };
    let loc = (e.line > 0).then_some((file, e.line));
    Some((message, loc))
}

// ---------------------------------------------------------------------------
// includes
// ---------------------------------------------------------------------------

fn includes_json(ctx: &mut Ctx) -> Vec<Json> {
    let gd = ctx.env.git_dir();
    let branch = ctx.env.head_branch();
    let records: Vec<Include> = ctx.loaded.includes().to_vec();
    let urls: Vec<String> = ctx
        .cfg
        .entries()
        .iter()
        .filter(|e| e.section() == b"remote" && e.subsection().is_some() && e.name() == b"url")
        .filter_map(|e| e.value().map(|v| mask_userinfo(&lossy(v))))
        .collect();
    let mut out = Vec::new();
    for r in &records {
        let file_index = ctx.loaded.files().iter().position(|f| *f == r.file);
        let lint_notes: Vec<String> = file_index
            .map(|fi| {
                ctx.findings[fi]
                    .iter()
                    .filter(|f| f.line == r.line && matches!(f.hazard, Hazard::UnknownCondition | Hazard::GitdirPattern | Hazard::OnbranchPattern))
                    .map(|f| f.hazard.summary().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let why = include_why(ctx, r, gd.as_ref(), branch.as_deref(), &urls, &lint_notes);
        out.push(obj(vec![
            ("location", obj(vec![("file", s(ctx.show(&r.file))), ("line", n(r.line))])),
            ("condition", opt_s(r.condition.as_deref().map(lossy))),
            ("held", b(r.held)),
            ("pattern", opt_s(r.pattern.as_deref().map(|p| ctx.show_abs(p)))),
            ("target", opt_s(r.target.as_deref().map(|t| ctx.show(t)))),
            (
                "outcome",
                s(match r.outcome {
                    IncludeOutcome::Read => "read",
                    IncludeOutcome::Missing => "missing",
                    IncludeOutcome::ConditionFalse => "condition_false",
                    IncludeOutcome::Failed => "failed",
                }),
            ),
            ("why", s(why)),
        ]));
    }
    out
}

fn include_why(ctx: &Ctx, r: &Include, gd: Option<&include::GitDir>, branch: Option<&[u8]>, urls: &[String], lint_notes: &[String]) -> String {
    let target = r.target.as_deref().map(|t| ctx.show(t)).unwrap_or_default();
    let mut why = match r.outcome {
        IncludeOutcome::Read => match &r.condition {
            Some(c) => format!("the condition {} holds, so git reads {target}", lossy(c)),
            None => format!("git reads {target} right here, so its settings override those above this line and are overridden by those below"),
        },
        IncludeOutcome::Missing => {
            let written = ctx
                .cfg
                .entries()
                .iter()
                .enumerate()
                .find(|(i, e)| e.line() == r.line && e.name() == b"path" && ctx.loaded.files()[ctx.origins[*i].file] == r.file)
                .and_then(|(_, e)| e.value());
            let relative = written.is_some_and(|w| !w.starts_with(b"/") && !w.starts_with(b"~") && !w.starts_with(b"%(prefix)/"));
            format!(
                "{target} does not exist, and git skips a missing include without a word{}",
                if relative {
                    format!(" (the relative path {} is taken from the directory of {}, not from the current directory)", lossy(written.unwrap_or_default()), ctx.show(&r.file))
                } else {
                    String::new()
                }
            )
        }
        IncludeOutcome::Failed => match load_error(ctx) {
            Some((m, _)) => format!("git stops here: {m}"),
            None => "git stops here".to_string(),
        },
        IncludeOutcome::ConditionFalse => condition_false_why(ctx, r, gd, branch, urls),
    };
    for note in lint_notes {
        why.push_str("; ");
        why.push_str(note);
    }
    why
}

fn condition_false_why(ctx: &Ctx, r: &Include, gd: Option<&include::GitDir>, branch: Option<&[u8]>, urls: &[String]) -> String {
    let cond = r.condition.as_deref().unwrap_or_default();
    let cond_text = lossy(cond);
    let pattern = r.pattern.clone().unwrap_or_default();
    let shown_pattern = ctx.show_abs(&pattern);
    let (gitdir, icase) = if let Some(p) = cond.strip_prefix(b"gitdir:") {
        (Some(p), false)
    } else if let Some(p) = cond.strip_prefix(b"gitdir/i:") {
        (Some(p), true)
    } else {
        (None, false)
    };
    if let Some(raw) = gitdir {
        let Some(gd) = gd else {
            return "there is no repository here, and a gitdir: condition is false outside one".to_string();
        };
        let mut why = format!(
            "the repository's git directory {} does not match the pattern {shown_pattern}",
            ctx.show_abs(&gd.real)
        );
        if gd.absolute != gd.real {
            why.push_str(&format!(" (nor does {}, the path through symbolic links)", ctx.show_abs(&gd.absolute)));
        }
        let texts = [&gd.real, &gd.absolute];
        let flags = PATHNAME | if icase { CASEFOLD } else { 0 };
        let mut slash = pattern.clone();
        slash.extend_from_slice(b"/**");
        if !raw.ends_with(b"/") && texts.iter().any(|t| wildmatch(&slash, t, flags)) {
            why.push_str(&format!(
                "; without a trailing slash the pattern matches only a git directory at exactly that path: write {cond_text}/ to cover every repository below it"
            ));
        } else if !icase && texts.iter().any(|t| wildmatch(&pattern, t, flags | CASEFOLD)) {
            why.push_str(&format!("; it matches only when case is ignored: write gitdir/i:{}", lossy(raw)));
        } else if raw.first().is_some_and(|c| c.is_ascii_whitespace()) {
            why.push_str("; the pattern starts with a blank, which git keeps");
        } else if raw.ends_with(b".git/") {
            why.push_str("; git appends ** after the trailing slash, so .git/ at the end matches only paths inside .git");
        }
        return why;
    }
    if let Some(p) = cond.strip_prefix(b"onbranch:") {
        return match branch {
            None if gd.is_none() => "there is no repository here, and an onbranch: condition is false outside one".to_string(),
            None => "HEAD is detached (no branch is checked out), and an onbranch: condition is then false".to_string(),
            Some(br) => {
                let mut why = format!("HEAD is on branch {}, which does not match {}", lossy(br), lossy(&pattern));
                if p.starts_with(b"refs/") {
                    why.push_str(&format!("; git matches the short branch name: write onbranch:{}", lossy(p.strip_prefix(b"refs/heads/").unwrap_or(p))));
                }
                why
            }
        };
    }
    if cond.starts_with(b"hasconfig:remote.*.url:") {
        return if urls.is_empty() {
            "no file git reads here sets a remote.*.url, so hasconfig:remote.*.url: is false".to_string()
        } else {
            format!(
                "no remote.*.url matches {} (the URLs: {}{})",
                lossy(&pattern),
                urls.iter().take(MAX_QUOTED_URLS).cloned().collect::<Vec<_>>().join(", "),
                if urls.len() > MAX_QUOTED_URLS { ", ..." } else { "" }
            )
        };
    }
    format!(
        "git does not know the condition {cond_text:?} and treats it as false, without a warning; git knows gitdir:, gitdir/i:, onbranch: and hasconfig:remote.*.url:, spelled exactly so"
    )
}

// ---------------------------------------------------------------------------
// keys
// ---------------------------------------------------------------------------

fn explain_key(ctx: &Ctx, asked: &str) -> (Json, String) {
    let key = match Key::parse(asked.as_bytes()) {
        Ok(k) => k,
        Err(e) => {
            let msg = format!("git config refuses the key {asked:?}: {e}");
            let j = obj(vec![
                ("key", s(mask_userinfo(asked))),
                ("error", s(e.to_string())),
                ("found", b(false)),
                ("value", null()),
                ("valueless", b(false)),
                ("values", arr(vec![])),
                ("explanation", s(msg.clone())),
                ("suggestion", null()),
                ("findings", arr(vec![])),
            ]);
            return (j, msg + ".");
        }
    };
    let kb = key.as_bytes();
    let shown_key = ctx.key_shown(kb);
    let idx: Vec<usize> = ctx.cfg.entries().iter().enumerate().filter(|(_, e)| e.key() == kb).map(|(i, _)| i).collect();
    let effective = idx.iter().rev().copied().find(|&i| ctx.read_by_git(i));
    let suggestion = lint::suggest(kb).map(str::to_string);
    let mut findings = Vec::new();
    let values: Vec<Json> = idx
        .iter()
        .map(|&i| {
            for (f, m) in ctx.findings_at(i) {
                findings.push(ctx.finding_json(ctx.origins[i].file, f, m));
            }
            let o = &ctx.origins[i];
            obj(vec![
                ("value", opt_s(ctx.value_of(i))),
                ("location", ctx.location_of(i)),
                ("scope", s(scope_name(o.scope))),
                ("included", b(o.included)),
                ("read_by_git", b(ctx.read_by_git(i))),
                ("effective", b(Some(i) == effective)),
            ])
        })
        .collect();

    let mut explanation = String::new();
    match effective {
        None if idx.is_empty() => {
            explanation.push_str(&format!("No file git reads here sets {shown_key}"));
            if let Some(sug) = &suggestion {
                explanation.push_str(&format!("; git does not know {shown_key}: did you mean {sug}?"));
            } else {
                explanation.push_str(", so git uses its default");
            }
            explanation.push('.');
        }
        None => {
            explanation.push_str(&format!(
                "{shown_key} is set only where git does not read it ({}): {}.",
                idx.iter().map(|&i| ctx.at(i)).collect::<Vec<_>>().join(", "),
                lint::scoped_key(kb).map_or("", |k| k.where_read)
            ));
        }
        Some(i) => {
            let v = match ctx.value_of(i) {
                Some(v) => format!("{shown_key} = {v}"),
                None => format!("{shown_key} is set without a value (true as a boolean)"),
            };
            explanation.push_str(&format!("{v}, from {}", ctx.at(i)));
            explanation.push_str(&provenance(ctx, i));
            let earlier: Vec<String> = idx.iter().copied().filter(|&j| j < i && ctx.read_by_git(j)).map(|j| format!("{} ({})", ctx.at(j), ctx.value_of(j).unwrap_or_else(|| "no value".into()))).collect();
            if !earlier.is_empty() {
                explanation.push_str(&format!(
                    "; git reads files in the order system, global, local, worktree, an included file at the line that includes it, and the last value wins, so it overrides {}: {}",
                    crate::val::plural(earlier.len(), "earlier value", "earlier values"),
                    earlier.join(", ")
                ));
            }
            let ignored: Vec<String> = idx.iter().copied().filter(|&j| !ctx.read_by_git(j)).map(|j| ctx.at(j)).collect();
            if !ignored.is_empty() {
                explanation.push_str(&format!(
                    "; git ignores it at {} ({})",
                    ignored.join(", "),
                    lint::scoped_key(kb).map_or("", |k| k.where_read)
                ));
            }
            if let Some(sug) = &suggestion {
                explanation.push_str(&format!("; git does not know {shown_key} and ignores it: did you mean {sug}?"));
            }
            explanation.push('.');
        }
    }
    let sentence = explanation.clone();
    let j = obj(vec![
        ("key", s(shown_key)),
        ("error", null()),
        ("found", b(effective.is_some())),
        ("value", opt_s(effective.and_then(|i| ctx.value_of(i)))),
        ("valueless", b(effective.is_some_and(|i| ctx.cfg.entries()[i].value().is_none()))),
        ("values", arr(values)),
        ("explanation", s(explanation)),
        ("suggestion", opt_s(suggestion)),
        ("findings", arr(findings)),
    ]);
    (j, sentence)
}

/// ", included by X:4 (includeIf "gitdir:~/work/")" for an entry from an
/// included file, following the chain to the top-level file.
fn provenance(ctx: &Ctx, i: usize) -> String {
    let o = &ctx.origins[i];
    if !o.included {
        return format!(" ({} config)", scope_name(o.scope));
    }
    let mut chain = Vec::new();
    let mut file = ctx.loaded.files()[o.file].clone();
    for _ in 0..include::MAX_DEPTH + 1 {
        let Some(r) = ctx.loaded.includes().iter().find(|r| r.outcome == IncludeOutcome::Read && r.target.as_deref() == Some(file.as_slice())) else {
            break;
        };
        chain.push(match &r.condition {
            Some(c) => format!("{}:{} (includeIf \"{}\")", ctx.show(&r.file), r.line, lossy(c)),
            None => format!("{}:{}", ctx.show(&r.file), r.line),
        });
        file = r.file.clone();
    }
    if chain.is_empty() {
        return String::new();
    }
    format!(", included by {} ({} config)", chain.join(", included by "), scope_name(o.scope))
}

// ---------------------------------------------------------------------------
// identity
// ---------------------------------------------------------------------------

fn identity_json(ctx: &Ctx, sentences: &mut Vec<String>, from_keys: bool) -> Json {
    let read: Vec<&Entry> = ctx.cfg.entries().iter().enumerate().filter(|(i, _)| ctx.read_by_git(*i)).map(|(_, e)| e).collect();
    let id = Identity::read(read.iter().copied());
    let env = IdentEnv {
        author_name: ctx.var("GIT_AUTHOR_NAME"),
        author_email: ctx.var("GIT_AUTHOR_EMAIL"),
        committer_name: ctx.var("GIT_COMMITTER_NAME"),
        committer_email: ctx.var("GIT_COMMITTER_EMAIL"),
        email: ctx.var("EMAIL"),
    };
    let person = |p: Result<gitconfig::ident::Person, gitconfig::ident::Death>| match p {
        Ok(p) => obj(vec![("name", opt_s(p.name.as_deref().map(lossy))), ("email", opt_s(p.email.as_deref().map(lossy)))]),
        Err(_) => null(),
    };
    let author = id.person(Role::Author, &env);
    let committer = id.person(Role::Committer, &env);
    let dies = id.commit(&env).err().map(|d| format!("fatal: {}", d.message()));
    let mut notes = Vec::new();
    let last = |key: &[u8]| ctx.cfg.entries().iter().enumerate().rev().find(|(i, e)| e.key() == key && ctx.read_by_git(*i)).map(|(i, _)| i);
    for (who, env_name, env_email) in [("author", "GIT_AUTHOR_NAME", "GIT_AUTHOR_EMAIL"), ("committer", "GIT_COMMITTER_NAME", "GIT_COMMITTER_EMAIL")] {
        for (field, var) in [("email", env_email), ("name", env_name)] {
            let own = last(format!("{who}.{field}").as_bytes());
            let user = last(format!("user.{field}").as_bytes());
            if ctx.var(var).is_some() {
                notes.push(format!("${var} is set in the environment and beats every config file for the {who}'s {field}"));
            } else if let (Some(a), Some(u)) = (own, user) {
                if ctx.cfg.entries()[a].value().is_some_and(|v| !v.is_empty()) {
                    notes.push(format!(
                        "{who}.{field} at {} beats user.{field} at {} for the {who}, whatever file each is in",
                        ctx.at(a),
                        ctx.at(u)
                    ));
                }
            }
        }
    }
    if id.author_email.is_some() && id.user_email.is_none() && id.committer_email.is_none() && env.committer_email.is_none() {
        notes.push("author.email is set but not user.email: git stops guessing, and the committer email is empty (<>)".to_string());
    }
    for k in [&b"user.email"[..], b"user.name"] {
        if let Some(i) = last(k) {
            if ctx.cfg.entries()[i].value().is_some_and(gitconfig::ident::mangled) {
                notes.push(format!(
                    "{} at {} holds characters git drops (<, > or a newline, or crud at either end): git writes {:?}",
                    lossy(k),
                    ctx.at(i),
                    lossy(&gitconfig::ident::written(ctx.cfg.entries()[i].value().unwrap_or_default()))
                ));
            }
        }
    }
    let describe = |p: &Result<gitconfig::ident::Person, gitconfig::ident::Death>| match p {
        Ok(p) => format!(
            "{} <{}>",
            p.name.as_deref().map_or_else(|| "(the account's full name)".to_string(), lossy),
            p.email.as_deref().map_or_else(|| "(login@host, guessed)".to_string(), lossy)
        ),
        Err(d) => format!("nobody (git commit dies: {})", d.message()),
    };
    if from_keys || dies.is_some() {
        let mut sentence = match &dies {
            Some(d) => format!("git commit dies here: {d}."),
            None => format!("git commit writes author {} and committer {}.", describe(&author), describe(&committer)),
        };
        if let Some(first) = notes.first() {
            sentence.push_str(&format!(" Note: {first}."));
        }
        sentences.push(sentence);
    }
    obj(vec![
        ("author", person(author)),
        ("committer", person(committer)),
        ("dies", opt_s(dies)),
        ("notes", arr(notes.into_iter().map(s).collect())),
    ])
}

// ---------------------------------------------------------------------------
// URLs and remotes
// ---------------------------------------------------------------------------

fn rule_json(ctx: &Ctx, rewrites: &Rewrites, url: &[u8], push: bool) -> Json {
    let Some((base, prefix)) = rewrites.rule(url, push) else {
        return null();
    };
    let name: &[u8] = if push { b"pushinsteadof" } else { b"insteadof" };
    let entry = ctx
        .cfg
        .entries()
        .iter()
        .position(|e| e.section() == b"url" && e.subsection() == Some(base) && e.name() == name && e.value() == Some(prefix));
    obj(vec![
        ("setting", s(if push { "pushInsteadOf" } else { "insteadOf" })),
        ("base", s(mask_userinfo(&lossy(base)))),
        ("prefix", s(mask_userinfo(&lossy(prefix)))),
        ("location", entry.map_or_else(|| obj(vec![("file", s("")), ("line", n(0))]), |i| ctx.location_of(i))),
    ])
}

fn rule_sentence(rule: &Json) -> String {
    match rule {
        Json::Object(p) => {
            let get = |k: &str| p.iter().find(|(x, _)| x == k).map(|(_, v)| v);
            let text = |v: Option<&Json>| match v {
                Some(Json::String(t)) => t.clone(),
                _ => String::new(),
            };
            let loc = match get("location") {
                Some(Json::Object(l)) => {
                    let f = l.iter().find(|(x, _)| x == "file").map(|(_, v)| v);
                    let ln = l.iter().find(|(x, _)| x == "line").map(|(_, v)| v);
                    format!("{}:{}", text(f), match ln {
                        Some(Json::Number(x)) => *x as usize,
                        _ => 0,
                    })
                }
                _ => String::new(),
            };
            format!("url.\"{}\".{} = {} at {loc}", text(get("base")), text(get("setting")), text(get("prefix")))
        }
        _ => String::new(),
    }
}

fn is_http(url: &[u8]) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with(b"http://") || lower.starts_with(b"https://")
}

fn explain_url(ctx: &Ctx, url: &str, sentences: &mut Vec<String>) -> Json {
    let shown_url = mask_userinfo(url);
    let fail = |msg: String| {
        obj(vec![
            ("url", s(shown_url.clone())),
            ("fetch_url", s(shown_url.clone())),
            ("fetch_rule", null()),
            ("push_url", s(shown_url.clone())),
            ("push_rule", null()),
            ("credential", null()),
            ("credential_note", null()),
            ("http", arr(vec![])),
            ("error", s(msg)),
        ])
    };
    let rewrites = match Rewrites::new(&ctx.cfg) {
        Ok(r) => r,
        Err(m) => {
            let msg = format!("fatal: missing value for '{}': git dies before contacting any URL", lossy(&m.key));
            sentences.push(format!("{msg}."));
            return fail(msg);
        }
    };
    let u = url.as_bytes();
    let fetch = rewrites.rewrite(u).unwrap_or_else(|| u.to_vec());
    let fetch_rule = rule_json(ctx, &rewrites, u, false);
    let (push, push_rule) = match rewrites.rewrite_push(u) {
        Some(p) => (p, rule_json(ctx, &rewrites, u, true)),
        None => (fetch.clone(), fetch_rule.clone()),
    };
    let fetch_shown = mask_userinfo(&lossy(&fetch));
    let push_shown = mask_userinfo(&lossy(&push));
    let mut sentence = if fetch == u {
        format!("{shown_url} is fetched as written")
    } else {
        format!("{shown_url} is fetched from {fetch_shown} ({})", rule_sentence(&fetch_rule))
    };
    if push != fetch {
        sentence.push_str(&format!(" and pushed to {push_shown} ({})", rule_sentence(&push_rule)));
    } else if fetch != u {
        sentence.push_str(" and pushed there too");
    }

    let mut credential_note = None;
    let mut credential_json = null();
    if is_http(&fetch) {
        match credential_section(ctx, &fetch) {
            Ok((j, helpers_sentence)) => {
                credential_json = j;
                sentence.push_str(&format!("; {helpers_sentence}"));
            }
            Err(msg) => {
                credential_note = Some(msg.clone());
                sentence.push_str(&format!("; {msg}"));
            }
        }
    } else {
        let note = "git asks no credential helper for this URL: ssh and scp-like URLs (user@host:path) authenticate with ssh keys, local paths need none".to_string();
        credential_note = Some(note);
    }

    let mut http = Vec::new();
    if is_http(&fetch) {
        if let Ok(m) = ctx.cfg.get_urlmatch("http", &fetch) {
            for w in m.iter() {
                let i = ctx.entry_index(w.entry);
                let pattern = w.entry.subsection().filter(|_| w.entry.key().iter().filter(|&&c| c == b'.').count() >= 2);
                http.push(obj(vec![
                    ("key", s(lossy(w.key))),
                    ("value", opt_s(i.and_then(|i| ctx.value_of(i)))),
                    ("url_pattern", opt_s(pattern.map(|p| mask_userinfo(&lossy(p))))),
                    ("location", ctx.entry_location(w.entry)),
                ]));
            }
        }
    }
    sentence.push('.');
    sentences.push(sentence);
    obj(vec![
        ("url", s(shown_url)),
        ("fetch_url", s(fetch_shown)),
        ("fetch_rule", fetch_rule),
        ("push_url", s(push_shown)),
        ("push_rule", push_rule),
        ("credential", credential_json),
        ("credential_note", opt_s(credential_note)),
        ("http", arr(http)),
        ("error", null()),
    ])
}

fn credential_section(ctx: &Ctx, url: &[u8]) -> Result<(Json, String), String> {
    let request = Request::from_url(url).map_err(|_| format!("git refuses this URL as a credential request (credential url cannot be parsed: {})", mask_userinfo(&lossy(url))))?;
    let st = credential::settings_for(ctx.cfg.entries(), request).map_err(|e| {
        let at = ctx.entry_at(e.entry());
        match e {
            credential::ConfigError::MissingValue(_) => format!("git dies reading credential settings: {} at {at} has no value", lossy(e.entry().key())),
            credential::ConfigError::BadBool(_) => format!("git dies reading credential settings: bad boolean value for {} at {at}", lossy(e.entry().key())),
        }
    })?;
    if st.complete {
        let j = obj(vec![
            ("complete", b(true)),
            ("helpers", arr(vec![])),
            ("cleared", arr(vec![])),
            ("username", opt_s(st.request.username.as_deref().map(lossy))),
            ("username_from", s("url")),
            ("path_sent", null()),
            ("prompt", s("")),
            ("not_applied", arr(vec![])),
            ("cargo_helpers", null()),
        ]);
        return Ok((j, "the URL holds a user name and a password, so git asks no credential helper".to_string()));
    }
    let partial = |e: &Entry| st.applied.iter().any(|(x, how)| std::ptr::eq(*x, e) && *how == Matched::Partial);
    let helpers: Vec<Json> = st
        .helpers
        .iter()
        .map(|e| {
            let v = e.value().unwrap_or_default();
            obj(vec![
                ("helper", s(lossy(v))),
                ("command", s(lossy(&credential::helper_command(v, "get")))),
                ("location", ctx.entry_location(e)),
                ("partial_url", b(partial(e))),
            ])
        })
        .collect();
    let mut cleared = Vec::new();
    let mut pending: Vec<&Entry> = Vec::new();
    for (e, _) in &st.applied {
        if e.name() == b"helper" {
            if e.value() == Some(b"".as_slice()) {
                for p in pending.drain(..) {
                    cleared.push(obj(vec![
                        ("helper", s(lossy(p.value().unwrap_or_default()))),
                        ("location", ctx.entry_location(p)),
                        ("cleared_by", ctx.entry_location(e)),
                    ]));
                }
            } else {
                pending.push(e);
            }
        }
    }
    let r = &st.request;
    let username_from = r.username.as_ref().map(|_| if r.username_from_url { "url" } else { "config" });
    let full_path = Request::from_url(url).ok().and_then(|f| f.path);
    let path_sent = full_path.as_ref().map(|_| r.path.is_some());
    let (what, desc) = st.prompt();
    let prompt = format!("{what} for '{}': ", mask_userinfo(&lossy(&desc)));
    let not_applied: Vec<Json> = st
        .missed
        .iter()
        .map(|(e, why)| {
            obj(vec![
                ("key", s(ctx.key_shown(e.key()))),
                ("location", ctx.entry_location(e)),
                (
                    "why",
                    s(match why {
                        Miss::Scheme => "another scheme",
                        Miss::Port => "another port (a partial URL compares the port as written)",
                        Miss::HostCase => "the host differs in case, and git compares a partial URL case-sensitively",
                        Miss::User => "another user name",
                        Miss::UserNotInUrl => "it names a user the URL does not have; credential.username does not count here",
                        Miss::Path => "its path does not cover this URL's path",
                    }),
                ),
            ])
        })
        .collect();
    let user = Request::from_url(url).ok().and_then(|f| f.username).filter(|u| !u.is_empty());
    let g = credential::git2_settings(&ctx.cfg, url, user.as_deref());
    let same = g.helpers.len() == st.helpers.len() && g.helpers.iter().zip(&st.helpers).all(|(a, b)| a.value() == b.value());
    let cargo = if same {
        null()
    } else {
        arr(g
            .helpers
            .iter()
            .map(|e| obj(vec![("helper", s(lossy(e.value().unwrap_or_default()))), ("location", ctx.entry_location(e))]))
            .collect())
    };
    let mut sentence = if st.helpers.is_empty() {
        format!("git runs no credential helper for {} and prompts {}", mask_userinfo(&lossy(url)), prompt.trim_end())
    } else {
        format!(
            "git asks {} for {}, in this order: {}",
            crate::val::plural(st.helpers.len(), "credential helper", "credential helpers"),
            mask_userinfo(&lossy(url)),
            st.helpers.iter().map(|e| format!("{} ({})", lossy(e.value().unwrap_or_default()), ctx.entry_at(e))).collect::<Vec<_>>().join(", ")
        )
    };
    if !cleared.is_empty() {
        sentence.push_str(&format!(", after an empty helper = cleared {}", crate::val::plural(cleared.len(), "earlier one", "earlier ones")));
    }
    if !not_applied.is_empty() {
        sentence.push_str(&format!("; {} for the same host {} not apply", crate::val::plural(not_applied.len(), "credential entry", "credential entries"), if not_applied.len() == 1 { "does" } else { "do" }));
    }
    let j = obj(vec![
        ("complete", b(false)),
        ("helpers", arr(helpers)),
        ("cleared", arr(cleared)),
        ("username", opt_s(r.username.as_deref().map(lossy))),
        ("username_from", opt_s(username_from)),
        ("path_sent", path_sent.map_or(null(), b)),
        ("prompt", s(prompt)),
        ("not_applied", arr(not_applied)),
        ("cargo_helpers", cargo),
    ]);
    Ok((j, sentence))
}

fn explain_remote(ctx: &Ctx, name: &str, sentences: &mut Vec<String>) -> Json {
    let nb = name.as_bytes();
    let empty = ctx.release.empty_url;
    let engine = gitconfig::remote::remote(&ctx.cfg, nb, empty);
    let fail = |msg: String, configured: bool| {
        obj(vec![
            ("name", s(name)),
            ("configured", b(configured)),
            ("fetch_urls", arr(vec![])),
            ("push_urls", arr(vec![])),
            ("error", s(msg)),
        ])
    };
    let engine = match engine {
        Ok(r) => r,
        Err(m) => {
            let msg = format!("fatal: missing value for '{}'", lossy(&m.key));
            sentences.push(format!("git dies reading the remotes: {msg}."));
            return fail(msg, true);
        }
    };
    let Some(engine) = engine else {
        let msg = format!("error: No such remote '{name}'");
        sentences.push(format!("No file git reads here configures a remote named {name}; git remote get-url says \"{msg}\", and git fetch {name} takes the name for a URL."));
        return fail(msg, false);
    };
    let rewrites = Rewrites::new(&ctx.cfg).unwrap_or_default();
    // The settings behind each URL, in git's order (as remote::remote).
    let mut urls: Vec<(Vec<u8>, &'static str, Option<usize>)> = Vec::new();
    let mut pushes: Vec<(Vec<u8>, &'static str, Option<usize>)> = Vec::new();
    for (i, e) in ctx.cfg.entries().iter().enumerate() {
        if (e.section(), e.subsection()) != (b"remote", Some(nb)) {
            continue;
        }
        let list = match e.name() {
            b"url" => &mut urls,
            b"pushurl" => &mut pushes,
            _ => continue,
        };
        let Some(v) = e.value() else { continue };
        if v.is_empty() && empty == EmptyUrl::Resets {
            list.clear();
        } else {
            list.push((v.to_vec(), if e.name() == b"url" { "url" } else { "pushurl" }, Some(i)));
        }
    }
    let item = |written: &[u8], setting: &str, at: Option<usize>, used: Vec<u8>, rule: Json| {
        obj(vec![
            ("url", s(mask_userinfo(&lossy(&used)))),
            ("written", s(mask_userinfo(&lossy(written)))),
            ("setting", s(setting)),
            ("location", at.map_or(null(), |i| ctx.location_of(i))),
            ("rule", rule),
        ])
    };
    let mut fetch_json = Vec::new();
    let mut push_json = Vec::new();
    if urls.is_empty() {
        let used = rewrites.rewrite(nb).unwrap_or_else(|| nb.to_vec());
        fetch_json.push(item(nb, "name", None, used, rule_json(ctx, &rewrites, nb, false)));
    } else {
        for (w, setting, at) in &urls {
            let used = rewrites.rewrite(w).unwrap_or_else(|| w.clone());
            fetch_json.push(item(w, setting, *at, used, rule_json(ctx, &rewrites, w, false)));
        }
    }
    if !pushes.is_empty() {
        for (w, setting, at) in &pushes {
            let used = rewrites.rewrite(w).unwrap_or_else(|| w.clone());
            push_json.push(item(w, setting, *at, used, rule_json(ctx, &rewrites, w, false)));
        }
    } else {
        let sources: Vec<(Vec<u8>, &str, Option<usize>)> = if urls.is_empty() { vec![(nb.to_vec(), "name", None)] } else { urls.iter().map(|(w, st, at)| (w.clone(), *st, *at)).collect() };
        for (w, setting, at) in &sources {
            match rewrites.rewrite_push(w) {
                Some(p) => push_json.push(item(w, setting, *at, p, rule_json(ctx, &rewrites, w, true))),
                None => {
                    let used = rewrites.rewrite(w).unwrap_or_else(|| w.clone());
                    push_json.push(item(w, setting, *at, used, rule_json(ctx, &rewrites, w, false)));
                }
            }
        }
    }
    // The engine's lists are the answer; the annotations must agree.
    let urls_of = |list: &[Json]| -> Vec<String> {
        list.iter()
            .filter_map(|j| match j {
                Json::Object(p) => p.iter().find(|(k, _)| k == "url").and_then(|(_, v)| match v {
                    Json::String(t) => Some(t.clone()),
                    _ => None,
                }),
                _ => None,
            })
            .collect()
    };
    let want_fetch: Vec<String> = engine.urls.iter().map(|u| mask_userinfo(&lossy(u))).collect();
    let want_push: Vec<String> = engine.push_urls.iter().map(|u| mask_userinfo(&lossy(u))).collect();
    if urls_of(&fetch_json) != want_fetch {
        fetch_json = want_fetch.iter().map(|u| obj(vec![("url", s(u.clone())), ("written", s(u.clone())), ("setting", s("url")), ("location", null()), ("rule", null())])).collect();
    }
    if urls_of(&push_json) != want_push {
        push_json = want_push.iter().map(|u| obj(vec![("url", s(u.clone())), ("written", s(u.clone())), ("setting", s("url")), ("location", null()), ("rule", null())])).collect();
    }
    let mut sentence = format!("Remote {name} fetches from {}", want_fetch.join(", "));
    if want_push != want_fetch {
        sentence.push_str(&format!(" and pushes to {}", want_push.join(", ")));
        if pushes.is_empty() {
            sentence.push_str(" (pushInsteadOf)");
        } else {
            sentence.push_str(" (pushurl)");
        }
    } else {
        sentence.push_str(" and pushes there too");
    }
    sentence.push('.');
    sentences.push(sentence);
    obj(vec![
        ("name", s(name)),
        ("configured", b(true)),
        ("fetch_urls", arr(fetch_json)),
        ("push_urls", arr(push_json)),
        ("error", null()),
    ])
}

// ---------------------------------------------------------------------------
// aliases
// ---------------------------------------------------------------------------

fn alias_lookup(ctx: &Ctx) -> BTreeMap<Vec<u8>, usize> {
    let mut by_name = BTreeMap::new();
    for (i, e) in ctx.cfg.entries().iter().enumerate() {
        if let (b"alias", None) = (e.section(), e.subsection()) {
            by_name.insert(e.name().to_ascii_lowercase(), i);
        }
    }
    by_name
}

fn failure_kind(f: &AliasFailure) -> &'static str {
    match f {
        AliasFailure::BadString(_) => "bad_string",
        AliasFailure::ChangesEnvironment(_) => "changes_environment",
        AliasFailure::UnknownOption(_) => "unknown_option",
        AliasFailure::MissingArgument(_) => "missing_argument",
        AliasFailure::Empty => "empty",
        AliasFailure::Recursive => "recursive",
        AliasFailure::Loop(_) => "loop",
        AliasFailure::NotACommand(_) => "not_a_command",
        AliasFailure::Query(_) => "query",
        AliasFailure::EmptyShell => "empty_shell",
    }
}

fn failure_advice(f: &AliasFailure, value: &str) -> String {
    match f {
        AliasFailure::ChangesEnvironment(o) => format!(
            "an alias may not start with {}, an option that changes git's environment; run git through a shell instead: !git {value}",
            lossy(o)
        ),
        AliasFailure::BadString(why) => format!("the value does not split into words ({why})"),
        AliasFailure::UnknownOption(o) => format!("git does not know the option {} at the start", lossy(o)),
        AliasFailure::MissingArgument(m) => format!("an option at the end lacks its argument ({m})"),
        AliasFailure::Empty => "the value holds only options and no command".to_string(),
        AliasFailure::Recursive => "the alias runs itself".to_string(),
        AliasFailure::Loop(names) => format!("the aliases expand into each other in a loop ({})", names.iter().map(|n| lossy(n)).collect::<Vec<_>>().join(" -> ")),
        AliasFailure::NotACommand(w) => format!("what it runs, {:?}, can never be a git command (empty, with a space, or --help/--version)", lossy(w)),
        AliasFailure::Query(o) => format!("{} prints a path and exits: git runs nothing else", lossy(o)),
        AliasFailure::EmptyShell => "! alone: there is no shell command".to_string(),
    }
}

fn explain_alias(ctx: &Ctx, name: &str, sentences: &mut Vec<String>) -> Json {
    let by_name = alias_lookup(ctx);
    let entries = ctx.cfg.entries();
    let lookup = |n: &[u8]| by_name.get(&n.to_ascii_lowercase()).and_then(|&i| entries[i].value());
    let nb = name.as_bytes();
    let def = by_name.get(&nb.to_ascii_lowercase()).copied();
    let builtin = lint::builtin_command(nb).is_some();
    let value = def.and_then(|i| entries[i].value()).map(lossy);
    let shell = value.as_deref().is_some_and(|v| v.starts_with('!'));
    let run = if builtin { None } else { lint::alias_run(lookup, nb, ctx.release.older_alias_options) };
    let (runs, failure, explanation) = match (&run, def, builtin) {
        (_, Some(i), true) => (
            true,
            null(),
            format!("git {name} runs git's own {name} command: git looks for a built-in command before an alias, so alias.{name} at {} is never used, without a warning", ctx.at(i)),
        ),
        (_, None, true) => (true, null(), format!("{name} is a git command, not an alias")),
        (None, None, false) => (
            false,
            null(),
            format!("no file git reads here defines alias.{name}; git {name} runs a git-{name} program if one is on PATH, else fails with \"git: '{name}' is not a git command\""),
        ),
        (None, Some(i), false) => (
            true,
            null(),
            format!(
                "git {name} runs {} (alias.{name} at {})",
                if shell { format!("the shell command {}", value.as_deref().unwrap_or_default().trim_start_matches('!')) } else { format!("git {}", value.as_deref().unwrap_or_default()) },
                ctx.at(i)
            ),
        ),
        (Some(r), _, false) => {
            let msg = r.message(nb);
            let advice = failure_advice(&r.failure, lookup(&r.alias).map(lossy).unwrap_or_default().trim());
            let at = by_name.get(&r.alias.to_ascii_lowercase()).map(|&i| ctx.at(i)).unwrap_or_default();
            let text = format!(
                "git {name} fails{}: {advice} (alias.{} at {at}){}",
                if msg.is_empty() { String::new() } else { format!(" with {msg:?}") },
                lossy(&r.alias),
                if r.exit_code() == 0 { "; it exits 0 having run nothing".to_string() } else { format!("; exit status {}", r.exit_code()) }
            );
            let f = obj(vec![
                ("kind", s(failure_kind(&r.failure))),
                ("alias", s(lossy(&r.alias))),
                ("message", s(msg)),
                ("exit_code", n(r.exit_code() as usize)),
            ]);
            (false, f, text)
        }
    };
    sentences.push(format!("{explanation}."));
    obj(vec![
        ("name", s(name)),
        ("defined", b(def.is_some())),
        ("value", opt_s(value)),
        ("location", def.map_or(null(), |i| ctx.location_of(i))),
        ("builtin", b(builtin)),
        ("shell", b(shell)),
        ("runs", b(runs)),
        ("failure", failure),
        ("explanation", s(explanation)),
    ])
}

/// Every alias git cannot run or never runs, for the overview.
fn overview_aliases(ctx: &Ctx, sentences: &mut Vec<String>) -> Vec<Json> {
    let by_name = alias_lookup(ctx);
    let entries = ctx.cfg.entries();
    let lookup = |n: &[u8]| by_name.get(&n.to_ascii_lowercase()).and_then(|&i| entries[i].value());
    let names: Vec<&[u8]> = by_name.keys().map(|k| k.as_slice()).collect();
    let runs = lint::alias_runs(lookup, &names, ctx.release.older_alias_options);
    let mut out = Vec::new();
    let mut scratch = Vec::new();
    for (name, r) in names.iter().zip(&runs) {
        if r.is_some() || lint::builtin_command(name).is_some() {
            out.push(explain_alias(ctx, &lossy(name), &mut scratch));
        }
    }
    if !out.is_empty() {
        sentences.push(format!("{} git cannot run or never runs.", crate::val::plural(out.len(), "alias", "aliases")));
    }
    out
}
