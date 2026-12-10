//! Executable models of six `.env` loaders, each checked against the real implementation
//! (see `tests/corpus.rs` and `research/dotenv-canon/`).
//!
//! A model answers one question: given the bytes of a `.env` file, which variables does the
//! loader put into a process environment that did not define any of them before? References
//! to variables the file does not define resolve as unset. Models take `&str`: decoding is not
//! modelled, and the strict parser rejects files that are not UTF-8.

use alloc::collections::BTreeMap;
use alloc::string::String;

pub(crate) mod compose;
mod dotenvy;
mod godotenv;
mod node;
mod npm;
mod python;
pub(crate) mod re;
pub(crate) mod tables;

/// A `.env` loader, at the version this crate models.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dialect {
    /// python-dotenv 1.2.4, `load_dotenv()`.
    Python,
    /// npm `dotenv` 18.0.10, `dotenv.config()`.
    Npm,
    /// Node.js 22.23.5, `node --env-file` / `process.loadEnvFile()`.
    Node,
    /// github.com/joho/godotenv 1.5.1, `godotenv.Load()`.
    Godotenv,
    /// Docker Compose, compose-go 2.17.0 `dotenv` (project `.env` and `env_file:`).
    Compose,
    /// dotenvy 0.15.7, `dotenvy::dotenv()`.
    Dotenvy,
}

/// What a loader did with a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// The variables it set (for a failed load: what it set before failing, which is only
    /// ever non-empty for dotenvy).
    pub vars: BTreeMap<String, String>,
    /// `Some(reason)` if the loader reported an error, or if the model stopped at one of
    /// its own limits ([`Loaded::beyond_model`]).
    pub error: Option<&'static str>,
}

impl Loaded {
    /// Did the model stop at one of its own limits ([`TOO_LARGE`], [`TOO_DEEP`])? Then
    /// `error` is that text, `vars` is empty, and the load says nothing about the real
    /// loader, which has no such limit: the file was not read, not refused.
    pub fn beyond_model(&self) -> bool {
        self.error.is_some_and(is_model_limit)
    }
}

/// Is this error of a [`Loaded`] a limit of the model ([`TOO_LARGE`], [`TOO_DEEP`]), and not
/// an error of the loader?
pub fn is_model_limit(error: &str) -> bool {
    matches!(error, TOO_LARGE | TOO_DEEP)
}

/// How many bytes of variable values the references of one file (`$NAME`, `${NAME}` and
/// their kin) may fetch before a model gives up with [`TOO_LARGE`]. The text that the
/// Docker Compose model reads again inside `${NAME:-...}`-style references counts towards
/// the same allowance, and spending it there ends in [`TOO_DEEP`].
///
/// A value may refer to an earlier one any number of times, so each line can multiply the
/// size of the last: seven lines of ten references each turn ten bytes into 100 MB, which
/// python-dotenv, godotenv, compose-go and dotenvy were measured to build, and an eighth
/// line asks for a gigabyte. A megabyte is past what an environment holds: Linux hands a
/// new process at most 128 KiB in one variable and, by default, 2 MiB of arguments and
/// variables together.
pub const MAX_EXPANSION: usize = 1 << 20;

/// The error of a load whose references fetch more than [`MAX_EXPANSION`] bytes.
pub const TOO_LARGE: &str = "expansion too large to model: the $NAME references of the file fetch more than 1 MiB of variable values (each line can multiply the size of an earlier value)";

pub use compose::TOO_DEEP;

/// What is left of an expansion allowance.
pub(crate) struct Budget {
    left: usize,
}

impl Budget {
    pub(crate) fn new(bytes: usize) -> Budget {
        Budget { left: bytes }
    }

    /// Charge a value that a reference fetched: false when it is more than what is left,
    /// and nothing is left from then on.
    pub(crate) fn take(&mut self, bytes: usize) -> bool {
        match self.left.checked_sub(bytes) {
            Some(left) => {
                self.left = left;
                true
            }
            None => {
                self.left = 0;
                false
            }
        }
    }

    /// What is left.
    pub(crate) fn left(&self) -> usize {
        self.left
    }
}

impl Dialect {
    /// All six, in a fixed order (the column order of the oracle record).
    pub const ALL: [Dialect; 6] =
        [Dialect::Python, Dialect::Npm, Dialect::Node, Dialect::Godotenv, Dialect::Compose, Dialect::Dotenvy];

    /// Short identifier used on the command line and in reports.
    pub fn id(self) -> &'static str {
        match self {
            Dialect::Python => "python",
            Dialect::Npm => "npm",
            Dialect::Node => "node",
            Dialect::Godotenv => "godotenv",
            Dialect::Compose => "compose",
            Dialect::Dotenvy => "dotenvy",
        }
    }

    /// The implementation and version modelled.
    pub fn version(self) -> &'static str {
        match self {
            Dialect::Python => "python-dotenv 1.2.4",
            Dialect::Npm => "npm dotenv 18.0.10",
            Dialect::Node => "Node.js 22.23.5 --env-file",
            Dialect::Godotenv => "godotenv 1.5.1",
            Dialect::Compose => "compose-go 2.17.0 (Docker Compose)",
            Dialect::Dotenvy => "dotenvy 0.15.7",
        }
    }

    /// Inverse of [`Dialect::id`].
    pub fn from_id(id: &str) -> Option<Dialect> {
        Dialect::ALL.into_iter().find(|d| d.id() == id)
    }

    /// Run the model on a file. (For many files, [`Loader`] reuses compiled patterns.)
    pub fn load(self, text: &str) -> Loaded {
        Loader::new().load(self, text)
    }
}

/// Runs the models with their compiled regular expressions kept between calls.
pub struct Loader {
    npm: re::Regex,
    compose: re::Regex,
    scratch: re::Scratch,
}

impl Default for Loader {
    fn default() -> Self {
        Self::new()
    }
}

impl Loader {
    pub fn new() -> Loader {
        Loader { npm: npm::compile(), compose: compose::compile(), scratch: re::Scratch::new() }
    }

    /// Run one model on a file.
    pub fn load(&mut self, dialect: Dialect, text: &str) -> Loaded {
        match dialect {
            Dialect::Python => python::load(text),
            Dialect::Npm => npm::load(&self.npm, &mut self.scratch, text),
            Dialect::Node => node::load(text),
            Dialect::Godotenv => godotenv::load(text),
            Dialect::Compose => compose::load(&self.compose, &mut self.scratch, text),
            Dialect::Dotenvy => dotenvy::load(text),
        }
    }

    /// Run all six models, in [`Dialect::ALL`] order.
    pub fn load_all(&mut self, text: &str) -> [Loaded; 6] {
        Dialect::ALL.map(|d| self.load(d, text))
    }
}
