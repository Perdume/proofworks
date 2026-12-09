//! The name and email git writes on a commit, from `user.name`,
//! `user.email`, `author.*`, `committer.*` and `user.useConfigOnly`
//! (`fmt_ident` in git's ident.c), measured on git 2.43 and 2.52.0
//! (research/gitconfig/identity).
//!
//! git's rules:
//!
//! - `author.name` and `author.email` (`committer.*` for the committer) win
//!   over `user.name` and `user.email` whatever file each is in: an
//!   `author.email` in `~/.gitconfig` beats the `user.email` a repository
//!   sets for itself. `GIT_AUTHOR_NAME` and the like beat both.
//! - An empty `author.*` or `committer.*` falls back to `user.*`; an empty
//!   `user.*` falls back to nothing. Once any of `user.email`,
//!   `author.email` and `committer.email` is set (likewise for the names),
//!   git stops guessing the others from `EMAIL` or the account: with only
//!   `author.email` set, the committer's email is empty.
//! - `git commit` dies on an empty name and on a name of only "crud"
//!   (whitespace, `,` `:` `;` `<` `>` `"` `\` `'`); with
//!   `user.useConfigOnly`, also when no file sets a name or an email.
//! - git writes a name or email without leading and trailing crud and
//!   without `<`, `>` and newlines: `user.email = Ann <ann@example.com>`
//!   puts `Ann ann@example.com` on every commit.

use alloc::string::String;
use alloc::vec::Vec;

/// The identity keys as git has read them: the last value of each (an
/// empty value counts; a later one replaces it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// `user.name`.
    pub user_name: Option<Vec<u8>>,
    /// `user.email`.
    pub user_email: Option<Vec<u8>>,
    /// `author.name`.
    pub author_name: Option<Vec<u8>>,
    /// `author.email`.
    pub author_email: Option<Vec<u8>>,
    /// `committer.name`.
    pub committer_name: Option<Vec<u8>>,
    /// `committer.email`.
    pub committer_email: Option<Vec<u8>>,
    /// `user.useConfigOnly`.
    pub use_config_only: bool,
}

/// The environment variables git reads for an identity. A set but empty
/// `GIT_AUTHOR_EMAIL` is an empty email; an empty `EMAIL` counts as unset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IdentEnv<'a> {
    /// `GIT_AUTHOR_NAME`.
    pub author_name: Option<&'a [u8]>,
    /// `GIT_AUTHOR_EMAIL`.
    pub author_email: Option<&'a [u8]>,
    /// `GIT_COMMITTER_NAME`.
    pub committer_name: Option<&'a [u8]>,
    /// `GIT_COMMITTER_EMAIL`.
    pub committer_email: Option<&'a [u8]>,
    /// `EMAIL`.
    pub email: Option<&'a [u8]>,
}

/// The author or the committer of a commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// `git commit`'s author (also `git var GIT_AUTHOR_IDENT`).
    Author,
    /// The committer (also the tagger of `git tag -a`).
    Committer,
}

/// A name and email as git writes them on a commit; `None` where git
/// guesses from the system (the account's full name, `login@host`), or dies
/// if it cannot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// The name.
    pub name: Option<Vec<u8>>,
    /// The email.
    pub email: Option<Vec<u8>>,
}

/// Why `git commit` dies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Death {
    /// `user.useConfigOnly` and no file sets an email.
    NoEmail,
    /// `user.useConfigOnly` and no file sets a name.
    NoName,
    /// The name is empty (`email` is the email as given; `None` where git
    /// guessed it).
    EmptyName {
        /// The email, as given.
        email: Option<Vec<u8>>,
    },
    /// The name is only crud.
    OnlyCrud {
        /// The name, as given.
        name: Vec<u8>,
    },
}

impl Death {
    /// git's message (after `fatal: `), with `USER@HOST` for an email git
    /// guessed.
    pub fn message(&self) -> String {
        match self {
            Death::NoEmail => "no email was given and auto-detection is disabled".into(),
            Death::NoName => "no name was given and auto-detection is disabled".into(),
            Death::EmptyName { email } => alloc::format!(
                "empty ident name (for <{}>) not allowed",
                String::from_utf8_lossy(email.as_deref().unwrap_or(b"USER@HOST"))
            ),
            Death::OnlyCrud { name } => alloc::format!(
                "name consists only of disallowed characters: {}",
                String::from_utf8_lossy(name)
            ),
        }
    }
}

/// Whether git drops `c` at either end of a name or email.
pub fn crud(c: u8) -> bool {
    c <= 32 || matches!(c, b',' | b':' | b';' | b'<' | b'>' | b'"' | b'\\' | b'\'')
}

/// A name or email as git writes it: without leading and trailing crud,
/// and without `<`, `>` and newlines.
///
/// ```
/// use gitconfig::ident::written;
/// assert_eq!(written(b"Ann <ann@example.com>"), b"Ann ann@example.com");
/// assert_eq!(written(b"'Ann Lee', "), b"Ann Lee");
/// ```
pub fn written(v: &[u8]) -> Vec<u8> {
    let start = v.iter().position(|&c| !crud(c)).unwrap_or(v.len());
    let end = v.iter().rposition(|&c| !crud(c)).map_or(start, |i| i + 1);
    v[start..end]
        .iter()
        .copied()
        .filter(|c| !matches!(c, b'<' | b'>' | b'\n'))
        .collect()
}

/// Whether git writes `v` other than as given apart from its ends: a `<`,
/// `>` or newline between other characters.
pub fn mangled(v: &[u8]) -> bool {
    let start = v.iter().position(|&c| !crud(c)).unwrap_or(v.len());
    let end = v.iter().rposition(|&c| !crud(c)).map_or(start, |i| i + 1);
    v[start..end]
        .iter()
        .any(|c| matches!(c, b'<' | b'>' | b'\n'))
}

impl Identity {
    /// Takes in one entry, in the order git reads them; whether it is an
    /// identity key. A valueless entry is not (git refuses the file).
    pub fn set(&mut self, key: &[u8], value: Option<&[u8]>) -> bool {
        let Some(v) = value else {
            return false;
        };
        let slot = match key {
            b"user.name" => &mut self.user_name,
            b"user.email" => &mut self.user_email,
            b"author.name" => &mut self.author_name,
            b"author.email" => &mut self.author_email,
            b"committer.name" => &mut self.committer_name,
            b"committer.email" => &mut self.committer_email,
            b"user.useconfigonly" => {
                // git dies on a value that is not a boolean.
                if let Ok(b) = crate::value::boolean(Some(v)) {
                    self.use_config_only = b;
                }
                return true;
            }
            _ => return false,
        };
        *slot = Some(v.to_vec());
        true
    }

    /// The identity keys among `entries`, in the order git reads them.
    pub fn read<'a>(entries: impl IntoIterator<Item = &'a crate::Entry>) -> Identity {
        let mut id = Identity::default();
        for e in entries {
            id.set(e.key(), e.value());
        }
        id
    }

    fn mail_given(&self) -> bool {
        self.user_email.is_some() || self.author_email.is_some() || self.committer_email.is_some()
    }

    fn name_given(&self) -> bool {
        self.user_name.is_some() || self.author_name.is_some() || self.committer_name.is_some()
    }

    /// The author's or the committer's name and email as `git commit`
    /// writes them, or why it dies.
    pub fn person(&self, role: Role, env: &IdentEnv<'_>) -> Result<Person, Death> {
        fn nonempty(v: &Option<Vec<u8>>) -> Option<&[u8]> {
            v.as_deref().filter(|v| !v.is_empty())
        }
        let (env_name, env_email, own_name, own_email) = match role {
            Role::Author => (
                env.author_name,
                env.author_email,
                nonempty(&self.author_name),
                nonempty(&self.author_email),
            ),
            Role::Committer => (
                env.committer_name,
                env.committer_email,
                nonempty(&self.committer_name),
                nonempty(&self.committer_email),
            ),
        };
        let email: Option<&[u8]> = match env_email.or(own_email) {
            Some(e) => Some(e),
            None if self.use_config_only && !self.mail_given() => return Err(Death::NoEmail),
            None if self.mail_given() => Some(self.user_email.as_deref().unwrap_or_default()),
            None => env.email.filter(|e| !e.is_empty()),
        };
        let name: Option<&[u8]> = match env_name.or(own_name) {
            Some(n) => Some(n),
            None if self.use_config_only && !self.name_given() => return Err(Death::NoName),
            None if self.name_given() => Some(self.user_name.as_deref().unwrap_or_default()),
            None => None,
        };
        if let Some(n) = name {
            if n.is_empty() {
                return Err(Death::EmptyName {
                    email: email.map(<[u8]>::to_vec),
                });
            }
            if n.iter().all(|&c| crud(c)) {
                return Err(Death::OnlyCrud { name: n.to_vec() });
            }
        }
        Ok(Person {
            name: name.map(written),
            email: email.map(written),
        })
    }

    /// The author and the committer `git commit` writes (the author is
    /// worked out first), or why it dies.
    pub fn commit(&self, env: &IdentEnv<'_>) -> Result<(Person, Person), Death> {
        Ok((
            self.person(Role::Author, env)?,
            self.person(Role::Committer, env)?,
        ))
    }
}
