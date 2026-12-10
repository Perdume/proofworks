//! `sh`: split a command line into words and quote words back, as POSIX
//! shells (and Python's `shlex`) do. Use it instead of string concatenation
//! when building a command from untrusted parts.
//!
//! Splitting is `shlex.split`. Quoting is `shlex.quote` and then some:
//! `shlex.quote` judges characters, and leaves a word bare when every
//! character in it is harmless. Some such words a shell still does not read
//! back as themselves. Which ones was measured in dash, bash, zsh, ksh93,
//! mksh, busybox sh and yash on 9,729 words
//! (`research/proofkit/sh-bare-words`), and exactly those are put in single
//! quotes here:
//!
//! - anywhere: a word that starts with `=`. zsh replaces `=ls` by the path
//!   of `ls`, and stops with an error when there is no such command.
//! - as the first word of a line, where the name of the command stands:
//!   an assignment (`A=b`, `A+=b`, for ksh93 `a.b=c`, for zsh `1=b` and
//!   `+=b`), a reserved word (`if`, `time`, `until`: zsh runs `until x` as a
//!   loop that never ends) and a word that starts with `%` (a job, for zsh).
//!
//! One kind of word is left as it is although a shell reads it otherwise:
//! the name of an alias. An alias is a setting of the shell that reads the
//! line, and quotes switch it off: mksh has `type`, `hash` and `local` from
//! aliases alone, and in quotes they are commands it does not find.

/// Split a command line into words.
pub fn split(line: &str) -> Result<Vec<String>, String> {
    shlex::split(line).map_err(|e| match e {
        shlex::SplitError::NoClosingQuote => "a quoted string is never closed".to_string(),
        shlex::SplitError::NoEscapedChar => "the line ends with a backslash that escapes nothing".to_string(),
        other => crate::words(&other),
    })
}

/// Words that open, continue or close a statement in one of the shells
/// measured when they stand where the name of a command is expected. The
/// first twelve are reserved in all of them, `in` in all but zsh, `function`
/// in all but dash, `select`, `time` and `coproc` in some, `namespace` in
/// ksh93 and the last four in zsh alone.
const RESERVED: &[&str] = &[
    "if", "then", "else", "elif", "fi", "case", "esac", "for", "while", "until", "do", "done", "in", "function", "select", "time", "coproc", "namespace", "foreach", "end", "nocorrect",
    "repeat",
];

/// Whether `name`, standing before `=` (or before `+=` when `append`), makes
/// the word an assignment for one of the shells measured.
fn assigned(name: &[u8], append: bool) -> bool {
    // zsh: a positional parameter (`1=`), and no name at all before `+=`.
    if name.iter().all(u8::is_ascii_digit) {
        return true;
    }
    // Every shell: an identifier. ksh93: identifiers with dots between and
    // around them, the variables of a compound (`a.b=c`, `.sh.x=1`). After
    // a dot it takes one more dot, and then a letter, or the `=` itself.
    let letter = |b: u8| b.is_ascii_alphabetic() || b == b'_';
    if !(letter(name[0]) || name[0] == b'.') {
        return false;
    }
    let mut at = 0;
    while at < name.len() {
        if name[at] == b'.' {
            at += 1;
            if name.get(at) == Some(&b'.') {
                at += 1;
            }
            match name.get(at) {
                None => return !append,
                Some(&b) if letter(b) => {}
                Some(_) => return false,
            }
        } else if !(name[at].is_ascii_alphanumeric() || name[at] == b'_') {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether a shell reads this bare word, standing first on a line, as
/// something else than the name of a command.
fn not_a_command_name(word: &str) -> bool {
    // A job, for zsh: `%1`, `%name`.
    if word.starts_with('%') || RESERVED.contains(&word) {
        return true;
    }
    // An assignment: `NAME=` everywhere, `NAME+=` in bash, zsh, ksh93 and mksh.
    let Some((name, _)) = word.split_once('=') else { return false };
    match name.strip_suffix('+') {
        Some(name) => assigned(name.as_bytes(), true),
        None => assigned(name.as_bytes(), false),
    }
}

fn quote_at(word: &str, first: bool) -> String {
    let quoted = shlex::quote(word);
    // Left bare, so every character is one that needs no quoting, and there
    // is no single quote in the word to step around.
    if quoted == word && (word.starts_with('=') || (first && not_a_command_name(word))) {
        return format!("'{word}'");
    }
    quoted
}

/// One word, quoted so that a shell reads it back unchanged as an argument.
pub fn quote(word: &str) -> String {
    quote_at(word, false)
}

/// Words joined into one command line that a shell splits back into them:
/// the first as the name of the command, the others as its arguments.
pub fn join(words: &[String]) -> String {
    let quoted: Vec<String> = words.iter().enumerate().map(|(i, word)| quote_at(word, i == 0)).collect();
    quoted.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(words: &[&str]) -> String {
        join(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn split_and_join_are_inverse() {
        let words = vec!["rm".to_string(), "-rf".to_string(), "my file; echo pwned".to_string(), "it's".to_string(), String::new()];
        let line = join(&words);
        assert_eq!(line, "rm -rf 'my file; echo pwned' 'it'\"'\"'s' ''");
        assert_eq!(split(&line).unwrap(), words);
        assert!(split("echo 'open").is_err());
        assert_eq!(quote("$(reboot)"), "'$(reboot)'");
    }

    #[test]
    fn a_word_of_harmless_characters_that_a_shell_reads_otherwise_is_quoted() {
        // zsh: the path of the command, or an error, wherever the word stands.
        assert_eq!(line(&["printf", "%s", "=ls", "a=ls", "="]), "printf %s '=ls' a=ls '='");
        assert_eq!(quote("=ls"), "'=ls'");
        // First on the line: an assignment, a reserved word, a job.
        assert_eq!(line(&["PATH=/tmp", "ls"]), "'PATH=/tmp' ls");
        assert_eq!(line(&["a+=b", "x"]), "'a+=b' x");
        assert_eq!(line(&["1=a", "x"]), "'1=a' x");
        assert_eq!(line(&["+=a", "x"]), "'+=a' x");
        assert_eq!(line(&["until", "x"]), "'until' x");
        assert_eq!(line(&["in", "x"]), "'in' x");
        assert_eq!(line(&["namespace", "x"]), "'namespace' x");
        assert_eq!(line(&["%1"]), "'%1'");
        // ksh93: the variables of a compound.
        for word in ["a.b=c", ".sh.x=1", "a..b=c", "a.b+=c", "a.=", ".=", "..=x", "a.b..=c"] {
            assert_eq!(line(&[word, "x"]), format!("'{word}' x"), "{word}");
        }
        // The same words as arguments are what they look like.
        assert_eq!(line(&["env", "PATH=/tmp", "if", "time", "%1", "a+=b"]), "env PATH=/tmp if time %1 a+=b");
        assert_eq!(quote("PATH=/tmp"), "PATH=/tmp");
        // Not assignments, and not reserved: left as they are, first or not.
        for word in ["--opt=value", "1a=b", "a-=b", "a:=b", "a.1=b", "a.+=b", "...=", "1.5=x", "./a=b", "If", "iff", "done1", "export", "exec", "ls", "-", "--", "./a.out", "x@y", "100%", "a,b"] {
            assert_eq!(line(&[word, "x"]), format!("{word} x"), "{word}");
        }
        // The name of an alias that a shell brings along (mksh: `r`, `type`,
        // `local`) is left to that shell.
        for word in ["r", "type", "hash", "local", "integer", "run-help"] {
            assert_eq!(line(&[word, "x"]), format!("{word} x"), "{word}");
        }
        // What shlex quotes stays as shlex quotes it.
        assert_eq!(line(&["=a b", "A=b c", "if;"]), "'=a b' 'A=b c' 'if;'");
    }

    #[test]
    fn whatever_is_quoted_splits_back() {
        let mut state = 0x5eed_u64;
        let mut next = move || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (state >> 33) as usize
        };
        let alphabet: Vec<char> = "ab0=+%:,./-_ '\"\\$`*~#;|&<>(){}[]!\n\t한".chars().collect();
        for _ in 0..20_000 {
            let words: Vec<String> = (0..1 + next() % 4).map(|_| (0..next() % 6).map(|_| alphabet[next() % alphabet.len()]).collect()).collect();
            let line = join(&words);
            assert_eq!(split(&line).as_ref(), Ok(&words), "{line:?}");
        }
    }
}
