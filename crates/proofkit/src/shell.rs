//! `sh`: split a command line into words and quote words back, as POSIX
//! shells do. Use it instead of string concatenation when building a command
//! from untrusted parts.
//!
//! Splitting is what a shell does with quotes, backslashes, blanks and line
//! breaks, compared with dash, bash, zsh, ksh93, mksh, busybox sh and yash on
//! 2,848 lines (`research/proofkit/sh-split`). Python's `shlex.split` is not
//! quite that: in double quotes it keeps the backslash of `\$` and `` \` ``,
//! a carriage return ends a word, a line break is one more blank, and one
//! behind a backslash stays. The rest of a shell's grammar is not read:
//! expansions, operators and comments stay as they are written, and so does
//! `$'...'`, which is a kind of quotes for some shells and not for dash.
//!
//! Quoting is `shlex.quote` and then some: `shlex.quote` judges characters,
//! and leaves a word bare when every character in it is harmless. Some such
//! words a shell still does not read back as themselves. Which ones was
//! measured in the same seven shells on 9,729 words
//! (`research/proofkit/sh-bare-words`), and those are put in single quotes
//! here:
//!
//! - anywhere: a word that starts with `=`. zsh replaces `=ls` by the path
//!   of `ls`, and stops with an error when there is no such command.
//! - as the first word of a line, where the name of the command stands:
//!   an assignment (`A=b`, `A+=b`, for ksh93 `a.b=c`, for zsh `1=b` and
//!   `+=b`), a reserved word (`if`, `time`, `until`: zsh runs `until x` as a
//!   loop that never ends), a word that starts with `%` (a job, for zsh) and
//!   one that starts with `-` or `+`: every shell takes the line for its own
//!   options when it is the argument of `sh -c`.
//!
//! Two kinds of first words are not read as themselves in quotes either. One
//! that starts with `%` is a job for bash however it is written: `env` in
//! front of it runs a program of that name. And the name of an alias is left
//! bare. An alias is a setting of the shell that reads the line, and quotes
//! switch it off: mksh has `type`, `hash` and `local` from aliases alone, and
//! in quotes they are commands it does not find.

/// Split a command line into words: those of all its [`commands`], in order.
pub fn split(line: &str) -> Result<Vec<String>, String> {
    Ok(commands(line)?.concat())
}

/// Split a line into its commands, and each of them into its words. A line
/// break that is neither quoted nor escaped ends a command. One without words
/// is left out, so empty lines, and line breaks around the line, count for
/// nothing.
pub fn commands(line: &str) -> Result<Vec<Vec<String>>, String> {
    no_nul("the line", line)?;
    let never_closed = || "a quoted string is never closed".to_string();
    let (mut commands, mut command) = (Vec::new(), Vec::new());
    // The word that is being read: `''` is one, though it has no characters.
    let mut word: Option<String> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' => {
                command.extend(word.take());
                if c == '\n' && !command.is_empty() {
                    commands.push(core::mem::take(&mut command));
                }
            }
            '\'' => {
                let word = word.get_or_insert_with(String::new);
                loop {
                    match chars.next().ok_or_else(never_closed)? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_with(String::new);
                loop {
                    match chars.next().ok_or_else(never_closed)? {
                        '"' => break,
                        '\\' => match chars.next().ok_or_else(never_closed)? {
                            c @ ('$' | '`' | '"' | '\\') => word.push(c),
                            '\n' => {}
                            c => word.extend(['\\', c]),
                        },
                        c => word.push(c),
                    }
                }
            }
            '\\' => match chars.next() {
                // The line goes on: both characters are gone.
                Some('\n') => {}
                Some(c) => word.get_or_insert_with(String::new).push(c),
                None => return Err("the line ends with a backslash that escapes nothing".to_string()),
            },
            c => word.get_or_insert_with(String::new).push(c),
        }
    }
    command.extend(word);
    if !command.is_empty() {
        commands.push(command);
    }
    Ok(commands)
}

/// NUL ends a string for the system, so no argument holds it, and shells drop
/// it from a line or stop there: what is split and what is quoted has none.
fn no_nul(what: &str, text: &str) -> Result<(), String> {
    if text.contains('\0') {
        return Err(format!("{what} holds a NUL character, and no argument of a program can hold one"));
    }
    Ok(())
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
    // A job, for zsh: `%1`, `%name`. An option of the shell, where the line
    // is the argument of `sh -c`: `-x`, `+x`, `--`.
    if word.starts_with(['%', '-', '+']) || RESERVED.contains(&word) {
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
/// A word that holds a NUL character is refused: no argument can.
pub fn quote(word: &str) -> Result<String, String> {
    no_nul("the word", word)?;
    Ok(quote_at(word, false))
}

/// Words joined into one command line that a shell splits back into them:
/// the first as the name of the command, the others as its arguments. Refused
/// like [`quote`] when one of them holds a NUL character.
pub fn join(words: &[String]) -> Result<String, String> {
    let mut line = String::new();
    for (i, word) in words.iter().enumerate() {
        no_nul(&format!("word {}", i + 1), word)?;
        if i > 0 {
            line.push(' ');
        }
        line.push_str(&quote_at(word, i == 0));
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(words: &[&str]) -> String {
        join(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>()).expect("no NUL in it")
    }

    #[test]
    fn split_and_join_are_inverse() {
        let words = vec!["rm".to_string(), "-rf".to_string(), "my file; echo pwned".to_string(), "it's".to_string(), String::new()];
        let line = join(&words).unwrap();
        assert_eq!(line, "rm -rf 'my file; echo pwned' 'it'\"'\"'s' ''");
        assert_eq!(split(&line).unwrap(), words);
        assert_eq!(quote("$(reboot)").as_deref(), Ok("'$(reboot)'"));
        for (never_closed, reason) in [("echo 'open", "a quoted string is never closed"), ("echo \"open\\\"", "a quoted string is never closed"), ("echo \\", "the line ends with a backslash that escapes nothing")] {
            assert_eq!(split(never_closed).unwrap_err(), reason, "{never_closed:?}");
        }
    }

    #[test]
    fn nul_is_refused_wherever_it_stands() {
        assert_eq!(quote("a\0").unwrap_err(), "the word holds a NUL character, and no argument of a program can hold one");
        assert_eq!(join(&["rm".to_string(), "\0".to_string()]).unwrap_err(), "word 2 holds a NUL character, and no argument of a program can hold one");
        for line in ["\0", "a 'b\0c'", "a \\\0", "a \"\0\""] {
            assert_eq!(split(line).unwrap_err(), "the line holds a NUL character, and no argument of a program can hold one", "{line:?}");
        }
    }

    #[test]
    fn a_line_break_outside_quotes_ends_a_command() {
        let words = |line: &str| commands(line).unwrap().iter().map(|command| command.join("|")).collect::<Vec<_>>();
        assert_eq!(words("rm -rf a\nb c"), ["rm|-rf|a", "b|c"]);
        assert_eq!(words("\n\n a \n\t\n b\n"), ["a", "b"]);
        assert_eq!(words("a 'b\nc' \"d\ne\" f\\\ng \\\nh"), ["a|b\nc|d\ne|fg|h"]);
        assert_eq!(words("a\r\nb\r\n"), ["a\r", "b\r"], "the carriage returns of a file from Windows are part of the words");
        assert_eq!(words(" \t\n"), [""; 0]);
        assert_eq!(split("rm -rf a\nb c").unwrap(), ["rm", "-rf", "a", "b", "c"]);
        assert_eq!(commands("a ''\n\"\"").unwrap(), [vec!["a", ""], vec![""]]);
    }

    #[test]
    fn a_line_is_split_as_sh_splits_it() {
        // What dash 0.5.12 and bash 5.2 pass on for these lines.
        for (line, words) in [
            // In double quotes a backslash escapes $ ` " \ and a line break, and stands for itself before anything else.
            (r#""a\$b" "a\`b" "a\"b" "a\\b""#, &["a$b", "a`b", "a\"b", "a\\b"][..]),
            (r#""a\nb" "a\!b" "a\'b" "a\ b""#, &["a\\nb", "a\\!b", "a\\'b", "a\\ b"]),
            ("\"a\\\rb\"", &["a\\\rb"]),
            // Outside them it escapes any character but a line break, with which it goes.
            (r"a\ b \$x \\ \'", &["a b", "$x", "\\", "'"]),
            ("a\\\nb a \\\n b \"a\\\nb\" 'a\\\nb'", &["ab", "a", "b", "ab", "a\\\nb"]),
            // Only a space, a tab and a line break end a word.
            ("a\rb a\u{b}b a\u{c}b a\u{a0}b\tc\r", &["a\rb", "a\u{b}b", "a\u{c}b", "a\u{a0}b", "c\r"]),
        ] {
            assert_eq!(split(line).unwrap(), words, "{line:?}");
        }
    }

    #[test]
    fn a_word_of_harmless_characters_that_a_shell_reads_otherwise_is_quoted() {
        // zsh: the path of the command, or an error, wherever the word stands.
        assert_eq!(line(&["printf", "%s", "=ls", "a=ls", "="]), "printf %s '=ls' a=ls '='");
        assert_eq!(quote("=ls").as_deref(), Ok("'=ls'"));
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
        assert_eq!(quote("PATH=/tmp").as_deref(), Ok("PATH=/tmp"));
        // `sh -c '-x a'`: the shell reads options of its own.
        for word in ["-x", "-", "--", "--opt=value", "-rf", "+", "+x", "+1"] {
            assert_eq!(line(&[word, word]), format!("'{word}' {word}"), "{word}");
        }
        // Not assignments, and not reserved: left as they are, first or not.
        for word in ["1a=b", "a-=b", "a:=b", "a.1=b", "a.+=b", "...=", "1.5=x", "./a=b", "If", "iff", "done1", "export", "exec", "ls", "./a.out", "x@y", "100%", "a,b"] {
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
        let alphabet: Vec<char> = "ab0=+%:,./-_ '\"\\$`*~#;|&<>(){}[]!\n\r\t한".chars().collect();
        for _ in 0..20_000 {
            let words: Vec<String> = (0..1 + next() % 4).map(|_| (0..next() % 6).map(|_| alphabet[next() % alphabet.len()]).collect()).collect();
            let line = join(&words).unwrap();
            assert_eq!(commands(&line).as_deref(), Ok(&[words][..]), "{line:?}");
        }
    }
}
