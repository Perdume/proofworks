//! devfacts: an MCP server that answers what developer tools actually do.
//!
//! An AI agent asked "is this file ignored?", "who has to review this
//! path?" or "what indentation does this file use?" usually answers from a
//! mental model of git, GitHub or EditorConfig, and the model is wrong in the
//! common traps: a tracked file is not affected by `.gitignore`, `!keep.txt`
//! cannot re-include a file inside an excluded directory, the last matching
//! CODEOWNERS line wins, `apps/*` on GitHub owns only direct children,
//! Googlebot takes the longest robots.txt rule and older Pythons the first,
//! a credentialed fetch() is refused `Access-Control-Allow-Origin: *`,
//! `no-cache` lets every cache store a response,
//! `YYYY` in a Java date pattern is the week-based year, an emoji is 1
//! character to a reader, 2 to JavaScript and 4 bytes to MySQL, `**/*.js`
//! matches `a.js` in minimatch but not in Python's fnmatch or Go. Each
//! devfacts tool answers from an engine of this workspace that is checked
//! against the real program, and says which rule decided.
//!
//! [`server`] builds the MCP server; the `devfacts` binary serves it over
//! stdio (`devfacts mcp`) and calls single tools from the command line
//! (`devfacts call <tool> JSON`).

#![forbid(unsafe_code)]

pub mod root;
pub mod tools;
pub mod val;

/// The crate version, reported by `--version` and in the MCP server info.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What every client is told about when to use this server. The list of
/// tools is appended by [`instructions`].
pub const INSTRUCTIONS: &str = "devfacts gives the exact answer of git, GitHub, EditorConfig, URL resolvers and other developer tools for questions about this project. When you need to know how git, GitHub, npm, cron, Kubernetes or the browser treats something (whether a path is ignored, what a .gitignore edit changes, where a git setting comes from and why an includeIf does not apply, what insteadOf makes of a remote URL, which credential helpers git runs for it, why a git alias fails, who owns a path under CODEOWNERS, which editor settings apply to a file, whether robots.txt lets a crawler fetch a URL, when a cron line runs in a given scheduler and time zone, which versions an npm range accepts, whether a license expression is valid for npm and meets an approved list, what Kubernetes stores for a quantity, which rows a pairwise or t-wise test table needs and which value combinations an existing test table misses, what a lockfile change adds, removes or upgrades and whether it carries tampering signals, why the browser blocks a cross-origin fetch() under CORS and which response headers fix it, whether a page's Content-Security-Policy lets it load a script, style, image, fetch, frame or object or run inline code, an event handler, eval or WebAssembly, which directive decides, the console message Chrome prints and the smallest policy or markup change that allows it, whether a CDN or the browser stores a response, for how long it stays fresh and when a repeat request is revalidated (with which If-None-Match / If-Modified-Since), what a date format string such as yyyy-MM-dd or %Y-%m-%d prints in Java, ICU, date-fns, C, Python, Ruby or PHP, what a relative URL or redirect resolves to in browsers, RFC 3986, Python's urljoin and Go, what a Python dependency line (requirements.txt, pyproject.toml, Requires-Dist) or version specifier such as ~=1.4 or ==2.*; python_version < \"3.10\" means to pip, which versions it accepts and whether its marker applies on a given Python and platform, whether a wheel file (manylinux, musllinux, macosx, win, abi3, cp313t) installs with pip on a given Python and machine or under pip download --platform and why not, how long a text is in bytes, UTF-16 units, code points or grapheme clusters and whether it fits a maxlength, a VARCHAR(n) column, an X post or an SMS, and where to cut it, what docker compose config resolves the project's compose files to: merged services, which file and line set each key, which variables were interpolated and from where, and which services profiles leave out, whether a glob pattern or a .gitignore, .dockerignore, CODEOWNERS or GitHub Actions paths list selects a path in minimatch, picomatch, bash, git, Python, Go, BuildKit or GitHub, and whether a workflow runs for a push), call the matching tool instead of reasoning it out: the common mental models are wrong in exactly the cases that matter, and each tool reports the rule that decided. To apply a diff, use patch_apply (it applies only where every hunk matches exactly one place) rather than editing by hand or running git apply, and write diffs for others with diff_unique. Paths are relative to the project root and may not leave it.";

/// The server instructions: [`INSTRUCTIONS`] and one line per tool.
pub fn instructions() -> String {
    let mut text = String::from(INSTRUCTIONS);
    text.push_str("\n\nTools:");
    for tool in tools::all() {
        text.push_str(&format!("\n- {}: {}", tool.name, tool.title));
    }
    text
}

/// The devfacts MCP server with every tool registered.
pub fn server() -> mcpserve::Server {
    let mut server = mcpserve::Server::new("devfacts", VERSION)
        .title("devfacts: what git, GitHub, EditorConfig, robots.txt readers, cron, npm, Kubernetes, Chrome's CORS and Content-Security-Policy checks, HTTP caches, date libraries, URL resolvers, pip's dependency specifiers and wheel tags, text-length limits, Docker Compose and glob matchers actually do")
        .instructions(&instructions());
    for tool in tools::all() {
        server = server.tool(tool);
    }
    server
}
