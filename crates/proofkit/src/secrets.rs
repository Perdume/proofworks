//! Secrets in a text: what the `find_secrets` and `mask_secrets` tools of
//! `proofkit mcp` answer with.
//!
//! Finding and masking are the `secretscan` engine's: which strings are
//! credentials, which of them a checksum or the key's own arithmetic
//! confirms, and what a masked preview keeps. This module adds what a caller
//! needs around that: the place as a line and a column, the kind and the
//! reason in English, and one rule of its own, that nothing it returns
//! carries a secret it found. A [`Found`] has no field for the value, and a
//! [`Masked`] does not keep the engine's token map, which would undo the
//! masking.

use crate::report::visible;
use secretscan::{Finding, Kind, KindSet, Map, MaskOptions, Mode, Options, Verdict};

/// The longest preview and replacement shown, in characters.
const SHOWN: usize = 200;

/// One secret in a text, without its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The line it starts on, from 1.
    pub line: usize,
    /// The character of that line it starts at, from 1.
    pub column: usize,
    /// Where it starts, in bytes of the text as UTF-8.
    pub start: usize,
    /// Where it ends, in bytes of the text as UTF-8.
    pub end: usize,
    pub kind: Kind,
    pub verdict: Verdict,
    /// The engine's code for the reason (`crc32`, `placeholder`, `format`).
    pub code: &'static str,
    /// The engine's partial mask of the value: the public prefix and the
    /// last four characters of a long token, the header of a JWT, a BEGIN
    /// and an END line written from the label of a private key, nothing of
    /// a password.
    pub preview: String,
}

impl Found {
    /// Whether this is something to hide: every finding but an example, a
    /// placeholder or a value whose checksum or structure is broken.
    pub fn is_secret(&self) -> bool {
        self.verdict != Verdict::Invalid
    }

    /// The kind in words.
    pub fn label(&self) -> &'static str {
        label(self.kind)
    }

    /// Why the engine gave this verdict.
    pub fn why(&self) -> &'static str {
        reason(self.kind, self.verdict, self.code)
    }
}

/// The kinds with these ids; all of them when the list is empty. An id that
/// is no kind is left out.
pub fn kinds(ids: &[String]) -> KindSet {
    if ids.is_empty() {
        return KindSet::all();
    }
    ids.iter().filter_map(|id| Kind::from_id(id)).fold(KindSet::EMPTY, KindSet::with)
}

/// Lines and columns of rising byte offsets, in one pass over the text.
struct Places<'a> {
    bytes: &'a [u8],
    at: usize,
    line: usize,
    column: usize,
}

impl Places<'_> {
    fn of(text: &str) -> Places<'_> {
        Places { bytes: text.as_bytes(), at: 0, line: 1, column: 1 }
    }

    /// The line and column of the character that starts at byte `to`, which
    /// is not before the last one asked for.
    fn seek(&mut self, to: usize) -> (usize, usize) {
        let to = to.clamp(self.at, self.bytes.len());
        for &byte in &self.bytes[self.at..to] {
            if byte == b'\n' {
                self.line += 1;
                self.column = 1;
            } else if byte & 0xC0 != 0x80 {
                // Not a continuation byte: one more character.
                self.column += 1;
            }
        }
        self.at = to;
        (self.line, self.column)
    }
}

fn found(places: &mut Places, text: &str, finding: &Finding) -> Found {
    let (line, column) = places.seek(finding.span.start);
    let preview = visible(&secretscan::partial(finding.kind, &text[finding.span.clone()]), SHOWN);
    Found { line, column, start: finding.span.start, end: finding.span.end, kind: finding.kind, verdict: finding.verdict, code: finding.code, preview }
}

/// The secrets of these kinds in `text`, in the order of the text.
pub fn find(text: &str, kinds: KindSet) -> Vec<Found> {
    let mut places = Places::of(text);
    secretscan::scan(text, &Options { kinds }).iter().map(|finding| found(&mut places, text, finding)).collect()
}

/// A text with its secrets replaced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Masked {
    /// The text after the replacements.
    pub text: String,
    /// What was replaced, where it stood in the text before, and what stands
    /// there now.
    pub replaced: Vec<(Found, String)>,
    /// Findings left as written: examples and placeholders, unless they
    /// were asked for too.
    pub left: Vec<Found>,
}

/// `text` with every secret of these kinds replaced the way `mode` says.
/// `invalid` also replaces what the engine calls invalid.
///
/// With [`Mode::Token`] the same value gets the same number, and the map from
/// numbers to values is dropped here: it holds the secrets.
pub fn mask(text: &str, kinds: KindSet, mode: Mode, invalid: bool) -> Masked {
    let findings = secretscan::scan(text, &Options { kinds });
    let masked = secretscan::mask_opts(text, &findings, &MaskOptions { mode, mask_invalid: invalid }, &Map::default());
    let mut places = Places::of(text);
    let (mut replaced, mut left) = (Vec::new(), Vec::new());
    let mut spans = masked.spans.iter();
    for (index, finding) in findings.iter().enumerate() {
        let found = found(&mut places, text, finding);
        if masked.skipped.contains(&index) {
            left.push(found);
        } else if let Some(span) = spans.next() {
            replaced.push((found, visible(&masked.text[span.clone()], SHOWN)));
        }
    }
    Masked { text: masked.text, replaced, left }
}

/// A kind in words.
pub fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Github => "GitHub token",
        Kind::Gitlab => "GitLab token",
        Kind::Npm => "npm token",
        Kind::Pypi => "PyPI token",
        Kind::Slack => "Slack token",
        Kind::SlackWebhook => "Slack webhook URL",
        Kind::Stripe => "Stripe key",
        Kind::Openai => "OpenAI key",
        Kind::Anthropic => "Anthropic key",
        Kind::Google => "Google key",
        Kind::AwsKeyId => "AWS access key ID",
        Kind::AwsSecret => "AWS secret access key",
        Kind::Huggingface => "Hugging Face token",
        Kind::Sendgrid => "SendGrid key",
        Kind::Age => "age secret key",
        Kind::ApiKey => "API key",
        Kind::Jwt => "JSON Web Token",
        Kind::PrivateKey => "private key",
        Kind::DbPassword => "password in a database URL",
        Kind::UrlPassword => "password in a URL",
        Kind::Password => "password",
        Kind::Secret => "secret value",
    }
}

/// What a verdict means, whatever the kind.
pub fn verdict_meaning(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Valid => "a checksum or the key's own arithmetic holds: the form of a real secret",
        Verdict::Unverifiable => "the form of a secret, with nothing in it that can be verified offline",
        Verdict::Invalid => "a broken checksum or structure, a placeholder or a documented example",
    }
}

/// Why the engine gave `verdict` with `code` to a finding of `kind`: the
/// engine's reasons, which it gives in Korean, by its code. A code that is
/// not known here gets what the verdict alone says.
pub fn reason(kind: Kind, verdict: Verdict, code: &str) -> &'static str {
    use Verdict::{Invalid, Unverifiable, Valid};
    let key = kind == Kind::PrivateKey;
    match (verdict, code) {
        (Valid, "crc32") => "the last six characters are the CRC-32 of the thirty before them, as in a token the provider issued",
        (Valid, "bech32") => "the Bech32 checksum of the key holds",
        (Valid, "crc24") => "the CRC-24 of the OpenPGP block holds",
        (Valid, "rsa-math") => "the key's own arithmetic holds (n = p·q, the exponents and the coefficient agree): a key that works",
        (Valid, "dsa-math") => "the key's own arithmetic holds (y = g^x mod p): a key that works",

        (Unverifiable, "one-edit") => "the checksum fails and changing one character makes it hold: a real token with a typo is easily repaired, so it counts as a secret",
        (Unverifiable, "truncated") if key => "a private key without its END line: part of a key can be enough to do harm",
        (Unverifiable, "truncated") => "a token cut short after its thirty random characters: what is missing is their checksum, which anyone can compute",
        (Unverifiable, "format") if kind == Kind::Pypi => "one of many starts of a PyPI token in a single run of characters: it was not read to its end, so it counts as a secret",
        (Unverifiable, "format") => "the form of a secret of this kind, with nothing in it that can be verified offline",
        (Unverifiable, "jwt") => "a well-formed JWT: its signature cannot be verified offline",
        (Unverifiable, "macaroon") => "a PyPI token whose macaroon parses to its end: its signature cannot be verified offline",
        (Unverifiable, "near-key-id") => "forty characters of base64 close to an AWS access key ID",
        (Unverifiable, "url") => "the password in the user information of a URL",
        (Unverifiable, "assignment") => "a value given to a name that says password, secret, token or key",
        (Unverifiable, "header") => "the credential of an Authorization header",
        (Unverifiable, "label") => "a value written after a label that says password",
        (Unverifiable, "encrypted") => "a private key locked with a passphrase: its content cannot be checked, and it is still a secret",
        (Unverifiable, "rsa-multiprime") => "a multi-prime RSA private key: its structure parses, its arithmetic is not checked",
        (Unverifiable, "structure") => "a private key whose structure parses: there is no arithmetic check for this type of key",

        (Invalid, "placeholder") => "a placeholder or a published default (xxxx, 1234..., your-api-key, changeme, a password equal to the user name)",
        (Invalid, "example") => "a value printed in the provider's own documentation",
        (Invalid, "crc32-mismatch") => "the CRC-32 fails by more than one character: a documentation example or an edited token",
        (Invalid, "bech32-mismatch") => "the Bech32 checksum fails: an example or an edited key",
        (Invalid, "crc24-mismatch") => "the CRC-24 of the OpenPGP block fails: an example or an edited key",
        (Invalid, "jwt-structure") => "the shape of a JWT, and it does not decode as one",
        (Invalid, "structure") if key => "the structure of the key is broken or its parts contradict each other: an example, or a key that was cut or edited",
        (Invalid, "structure") => "does not begin as every PyPI token does, with a version 2 macaroon",
        (Invalid, "base64") => "the body is not base64: cut or edited",
        (Invalid, "macaroon") => "the macaroon inside does not parse to its end: cut or edited",
        (Invalid, "empty") => "the header of a private key with no key in it",
        (Invalid, "der") => "the structure of the key is broken: cut or edited",
        (Invalid, "rsa-math" | "dsa-math") => "the key's own arithmetic fails: an example or an edited key",
        (Invalid, "checkint") => "the two check values of the OpenSSH key differ: an edited key",

        (verdict, _) => verdict_meaning(verdict),
    }
}

/// Secrets for the tests, made when a test runs: no credential of any form
/// is written in this repository.
#[cfg(test)]
pub(crate) mod fixtures {
    use secretscan::check::{base62_6, crc32};

    /// `length` letters and digits that follow from `seed`.
    pub fn random(length: usize, seed: u64) -> String {
        const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
        let mut state = seed;
        let mut next = || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ALPHABET[(state >> 33) as usize % 62] as char
        };
        (0..length).map(|_| next()).collect()
    }

    /// A token of the form GitHub and npm issue: thirty characters and
    /// their CRC-32.
    pub fn token(prefix: &str, seed: u64) -> String {
        let body = random(30, seed);
        format!("{prefix}{body}{}", String::from_utf8_lossy(&base62_6(crc32(body.as_bytes()))))
    }

    /// `token` with two characters changed: the checksum fails, and no
    /// single change repairs it.
    pub fn edited(token: &str) -> String {
        let mut bytes = token.as_bytes().to_vec();
        for at in [10, 20] {
            bytes[at] = if bytes[at] == b'A' { b'B' } else { b'A' };
        }
        String::from_utf8(bytes).expect("ASCII")
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{edited, random, token};
    use super::*;

    #[test]
    fn a_finding_has_its_place_and_no_value() {
        let secret = token("ghp_", 1);
        let text = format!("# 설정\nurl = \"é\"; token = {secret}\nDATABASE_URL=postgres://app:{}@db.internal/app\n", "s3cr3t-Zq8vLm2x");
        let all = find(&text, KindSet::all());
        assert_eq!(all.len(), 2, "{all:?}");
        let github = &all[0];
        assert_eq!((github.kind, github.verdict, github.code), (Kind::Github, Verdict::Valid, "crc32"));
        // Line 2; the column counts characters, and é is one (in bytes it would be 21).
        assert_eq!((github.line, github.column), (2, 20));
        assert_eq!(text.lines().nth(1).unwrap().chars().skip(19).collect::<String>(), secret);
        assert_eq!(&text[github.start..github.end], secret);
        assert_eq!(github.preview, format!("ghp_********{}", &secret[secret.len() - 4..]));
        assert!(github.is_secret() && github.why().contains("CRC-32"));
        let password = &all[1];
        assert_eq!((password.kind, password.verdict, password.line), (Kind::DbPassword, Verdict::Unverifiable, 3));
        assert_eq!(password.preview, "********");
        assert_eq!(&text[password.start..password.end], "s3cr3t-Zq8vLm2x");
        // Only the kinds asked for.
        assert_eq!(find(&text, kinds(&["db_password".to_string()])).len(), 1);
        assert!(find(&text, kinds(&["npm".to_string()])).is_empty());
        assert!(find("nothing here\n", KindSet::all()).is_empty());
    }

    #[test]
    fn an_example_is_told_from_a_secret() {
        let real = token("ghp_", 2);
        let text = format!("real: {real}\nexample: {}\npassword = changeme\n", edited(&real));
        let all = find(&text, KindSet::all());
        let verdicts: Vec<(Verdict, &str)> = all.iter().map(|f| (f.verdict, f.code)).collect();
        assert_eq!(verdicts, [(Verdict::Valid, "crc32"), (Verdict::Invalid, "crc32-mismatch"), (Verdict::Invalid, "placeholder")]);
        assert!(all[0].is_secret() && !all[1].is_secret() && !all[2].is_secret());
    }

    #[test]
    fn masking_replaces_secrets_and_leaves_examples() {
        let (first, second) = (token("ghp_", 3), token("npm_", 4));
        let text = format!("a={first}\nb={second}\nagain={first}\npassword = changeme\n");
        let partial = mask(&text, KindSet::all(), Mode::Partial, false);
        assert_eq!(partial.text, format!("a=ghp_********{}\nb=npm_********{}\nagain=ghp_********{}\npassword = changeme\n", &first[36..], &second[36..], &first[36..]));
        assert_eq!((partial.replaced.len(), partial.left.len()), (3, 1));
        assert_eq!((partial.replaced[2].0.line, partial.replaced[2].0.column), (3, 7));
        assert_eq!(partial.left[0].code, "placeholder");

        let full = mask(&text, KindSet::all(), Mode::Full, true);
        assert_eq!(full.text, "a=[GITHUB_TOKEN]\nb=[NPM_TOKEN]\nagain=[GITHUB_TOKEN]\npassword = [PASSWORD]\n");
        assert!(full.left.is_empty());

        // The same value, the same number.
        let numbered = mask(&text, KindSet::all(), Mode::Token, false);
        assert_eq!(numbered.text, "a=[GITHUB_TOKEN_1]\nb=[NPM_TOKEN_1]\nagain=[GITHUB_TOKEN_1]\npassword = changeme\n");
        assert_eq!(numbered.replaced.iter().map(|(_, shown)| shown.as_str()).collect::<Vec<_>>(), ["[GITHUB_TOKEN_1]", "[NPM_TOKEN_1]", "[GITHUB_TOKEN_1]"]);
        for masked in [&partial, &full, &numbered] {
            assert!(!masked.text.contains(&first) && !masked.text.contains(&second));
        }
        // Nothing to replace: the text as it was.
        assert_eq!(mask("plain\n", KindSet::all(), Mode::Partial, true).text, "plain\n");
    }

    #[test]
    fn a_preview_of_a_key_is_one_printable_line() {
        // A key block that stops before its END line: the engine hides what is there.
        let begin = ["-----BEGIN RSA PRIVATE", " KEY-----"].concat();
        let text = format!("{begin}\n{}\n{}\n{}\n", random(64, 5), random(64, 6), random(64, 7));
        let all = find(&text, KindSet::all());
        assert_eq!(all.len(), 1, "{all:?}");
        assert_eq!((all[0].kind, all[0].verdict, all[0].code), (Kind::PrivateKey, Verdict::Unverifiable, "truncated"));
        assert_eq!(all[0].preview, format!("{begin}\\n********"));
        assert!(all[0].why().contains("END line"));
    }

    #[test]
    fn every_reason_of_the_engine_has_its_own_words() {
        // The verdicts and codes the engine gives (read from its sources), and a kind each comes with.
        let given = [
            (Verdict::Valid, "crc32", Kind::Github),
            (Verdict::Valid, "bech32", Kind::Age),
            (Verdict::Valid, "crc24", Kind::PrivateKey),
            (Verdict::Valid, "rsa-math", Kind::PrivateKey),
            (Verdict::Valid, "dsa-math", Kind::PrivateKey),
            (Verdict::Unverifiable, "one-edit", Kind::Npm),
            (Verdict::Unverifiable, "truncated", Kind::Github),
            (Verdict::Unverifiable, "truncated", Kind::PrivateKey),
            (Verdict::Unverifiable, "format", Kind::Slack),
            (Verdict::Unverifiable, "format", Kind::Pypi),
            (Verdict::Unverifiable, "jwt", Kind::Jwt),
            (Verdict::Unverifiable, "macaroon", Kind::Pypi),
            (Verdict::Unverifiable, "near-key-id", Kind::AwsSecret),
            (Verdict::Unverifiable, "url", Kind::UrlPassword),
            (Verdict::Unverifiable, "assignment", Kind::Secret),
            (Verdict::Unverifiable, "header", Kind::Secret),
            (Verdict::Unverifiable, "label", Kind::Password),
            (Verdict::Unverifiable, "encrypted", Kind::PrivateKey),
            (Verdict::Unverifiable, "rsa-multiprime", Kind::PrivateKey),
            (Verdict::Unverifiable, "structure", Kind::PrivateKey),
            (Verdict::Invalid, "placeholder", Kind::Password),
            (Verdict::Invalid, "example", Kind::AwsKeyId),
            (Verdict::Invalid, "crc32-mismatch", Kind::Github),
            (Verdict::Invalid, "bech32-mismatch", Kind::Age),
            (Verdict::Invalid, "crc24-mismatch", Kind::PrivateKey),
            (Verdict::Invalid, "jwt-structure", Kind::Jwt),
            (Verdict::Invalid, "structure", Kind::PrivateKey),
            (Verdict::Invalid, "structure", Kind::Pypi),
            (Verdict::Invalid, "base64", Kind::Pypi),
            (Verdict::Invalid, "macaroon", Kind::Pypi),
            (Verdict::Invalid, "empty", Kind::PrivateKey),
            (Verdict::Invalid, "der", Kind::PrivateKey),
            (Verdict::Invalid, "rsa-math", Kind::PrivateKey),
            (Verdict::Invalid, "dsa-math", Kind::PrivateKey),
            (Verdict::Invalid, "checkint", Kind::PrivateKey),
        ];
        let mut seen = std::collections::BTreeSet::new();
        for (verdict, code, kind) in given {
            let words = reason(kind, verdict, code);
            assert_ne!(words, verdict_meaning(verdict), "{verdict:?} {code}");
            assert!(!words.ends_with('.') && words.chars().all(|c| !c.is_control()), "{words}");
            seen.insert(words);
        }
        // The two meanings of `truncated` and of an invalid `structure` are told apart.
        assert_eq!(seen.len(), given.len() - 1, "only a failing RSA and a failing DSA key share their words");
        // A code this table does not know still gets a true sentence.
        assert_eq!(reason(Kind::Github, Verdict::Valid, "a-new-check"), verdict_meaning(Verdict::Valid));
        // Every kind has a name of its own.
        let labels: std::collections::BTreeSet<&str> = Kind::ALL.iter().map(|kind| label(*kind)).collect();
        assert_eq!(labels.len(), Kind::ALL.len());
    }

    #[test]
    fn places_count_lines_and_characters() {
        let text = "ab\n한글 x\r\n\nz";
        let mut places = Places::of(text);
        let offsets: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
        let seen: Vec<(usize, usize)> = offsets.iter().map(|at| places.seek(*at)).collect();
        assert_eq!(seen, [(1, 1), (1, 2), (1, 3), (2, 1), (2, 2), (2, 3), (2, 4), (2, 5), (2, 6), (3, 1), (4, 1)]);
        // Past the end, and never backwards.
        assert_eq!(places.seek(1000), (4, 2));
        assert_eq!(places.seek(0), (4, 2));
    }
}
