//! The HTML Standard's "valid email address" and `<input type=email>`.
//!
//! <https://html.spec.whatwg.org/multipage/input.html#valid-e-mail-address>:
//! a "willful violation" of RFC 5322 that browsers implement, and that Ruby's
//! `URI::MailTo::EMAIL_REGEXP` copies.

/// `/^[a-zA-Z0-9.!#$%&'*+\/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*$/`
pub fn is_valid_email(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else { return false };
    !local.is_empty()
        && local.bytes().all(|c| c.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&c))
        && domain.split('.').all(|l| {
            let b = l.as_bytes();
            (1..=63).contains(&b.len())
                && b[0].is_ascii_alphanumeric()
                && b[b.len() - 1].is_ascii_alphanumeric()
                && b.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

/// The value sanitization algorithm of `<input type=email>` (without
/// `multiple`): strip newlines, then leading and trailing ASCII whitespace.
pub fn sanitize(s: &str) -> alloc::string::String {
    let no_nl: alloc::string::String = s.chars().filter(|&c| c != '\n' && c != '\r').collect();
    no_nl.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\u{c}' | '\r')).into()
}

/// What a form submits for `<input type=email>` set to `s` by script, if the
/// field is valid and non-empty (Chromium, `HTMLInputElement.value` then
/// `validity.typeMismatch`).
pub fn input_value(s: &str) -> Option<alloc::string::String> {
    let v = sanitize(s);
    if !v.is_empty() && is_valid_email(&v) { Some(v) } else { None }
}
