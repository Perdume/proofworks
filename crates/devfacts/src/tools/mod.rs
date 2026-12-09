//! Every devfacts tool, one module per group. A group module exports
//! `tools() -> Vec<Tool>`; [`all`] lists them in the order clients see.

use mcpserve::Tool;

pub mod cache;
pub mod compose;
pub mod cors;
pub mod csp;
pub mod dates;
pub mod gitconfig;
pub mod glob;
pub mod lockfile;
pub mod matrix;
pub mod patch;
pub mod python;
pub mod repo;
pub mod robots;
pub mod schedule;
pub mod text;
pub mod url;
pub mod wheel;

/// Every tool, in registration order (the order of `tools/list`).
pub fn all() -> Vec<Tool> {
    let mut tools = Vec::new();
    tools.extend(repo::tools());
    tools.extend(patch::tools());
    tools.extend(robots::tools());
    tools.extend(schedule::tools());
    tools.extend(matrix::tools());
    tools.extend(lockfile::tools());
    tools.extend(cors::tools());
    tools.extend(csp::tools());
    tools.extend(cache::tools());
    tools.extend(dates::tools());
    tools.extend(url::tools());
    tools.extend(text::tools());
    tools.extend(python::tools());
    tools.extend(wheel::tools());
    tools.extend(gitconfig::tools());
    tools.extend(compose::tools());
    tools.extend(glob::tools());
    tools
}
