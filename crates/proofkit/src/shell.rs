//! `sh`: split a command line into words and quote words back, exactly as
//! POSIX shells (and Python's `shlex`) do. Use it instead of string
//! concatenation when building a command from untrusted parts.

/// Split a command line into words.
pub fn split(line: &str) -> Result<Vec<String>, String> {
    shlex::split(line).map_err(|e| match e {
        shlex::SplitError::NoClosingQuote => "a quoted string is never closed".to_string(),
        shlex::SplitError::NoEscapedChar => "the line ends with a backslash that escapes nothing".to_string(),
        other => crate::words(&other),
    })
}

/// One word, quoted so a POSIX shell reads it back unchanged.
pub fn quote(word: &str) -> String {
    shlex::quote(word)
}

/// Words joined into one command line a POSIX shell splits back into them.
pub fn join(words: &[String]) -> String {
    shlex::join(words.iter().map(String::as_str))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_join_are_inverse() {
        let words = vec!["rm".to_string(), "-rf".to_string(), "my file; echo pwned".to_string(), "it's".to_string(), String::new()];
        let line = join(&words);
        assert_eq!(line, "rm -rf 'my file; echo pwned' 'it'\"'\"'s' ''");
        assert_eq!(split(&line).unwrap(), words);
        assert!(split("echo 'open").is_err());
        assert_eq!(quote("$(reboot)"), "'$(reboot)'");
    }
}
