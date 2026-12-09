# The plain-address gate, in six languages

Use this gate wherever an address decides **access**: a domain allow-list or deny-list, a
tenant chosen by domain, an invitation limited to colleagues. It accepts only addresses so
plain that every mail library reads the same mailbox, and it returns the one string the
code must both check and send to.

It is not a new regular expression. It is the HTML Standard's
[valid email address](https://html.spec.whatwg.org/multipage/input.html#valid-e-mail-address)
(what `<input type=email>` accepts, verbatim), matched against the **whole** string, plus
five rejections taken from emailguard's hazards: more than 254 octets, a local part over 64
octets, a dot at the start or end of the local part or two dots in a row, `%` or `!` (relay
routing), and `=?` (RFC 2047 encoded words). The domain is lower-cased (ASCII); the local
part is kept as typed.

What the gate guarantees was checked, not argued. The six versions below were run on all
110,618 strings of emailguard's corpus and accept exactly the same 11,554, returning the same
string for each. Every accepted string is a valid RFC 5321 `Mailbox` whose only hazard, if
any, is an `xn--` label, and all twelve libraries that emailguard models (Python
`email.utils` before and after the CVE-2023-27043 fix, email-validator, Django, Go
`net/mail`, validator.js, PHP `filter_var` with and without the Unicode flag, Jakarta Mail
with and without `validate()`, Ruby, Chromium) that accept one of them read the same local
part and domain and return an address that parses back to it. The single exception is
email-validator returning RFC 2142 role names (`Postmaster@`, `INFO@`) in lower case. The
check is [research/email-validation/check_plain_address.py](https://github.com/Perdume/proofworks/blob/main/research/email-validation/check_plain_address.py),
which reads the code blocks of this file, so the code here is the code that was tested.

Each version returns the address or nothing. Compare its domain (after the `@`) with the
company's domain for equality, `domain == "corp.example"`; if subdomains belong to the
company too, add `domain.endswith(".corp.example")`, never `endswith("corp.example")`.
Then send the confirmation mail to the returned string, store the returned string, and
grant access only after the link in that mail is used.

## Python

```python
import re

# The HTML Standard's "valid email address" (html.spec.whatwg.org), unchanged.
HTML_EMAIL = re.compile(
    r"[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?"
    r"(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*"
)


def plain_address(raw: str) -> str | None:
    """The address to check and to send to, or None if raw is not a plain address."""
    if len(raw) > 254 or not HTML_EMAIL.fullmatch(raw):  # fullmatch: "$" also matches before a final "\n"
        return None
    local, domain = raw.split("@")  # exactly one "@" once the pattern matched
    if len(local) > 64 or local.startswith(".") or local.endswith(".") or ".." in local:
        return None
    if "%" in local or "!" in local or "=?" in local:  # relay routing, RFC 2047 encoded words
        return None
    return local + "@" + domain.lower()
```

## JavaScript and TypeScript

```js
// The HTML Standard's "valid email address" (html.spec.whatwg.org), unchanged.
// No "g" flag: a global regex keeps lastIndex, so test() alternates true and false.
const HTML_EMAIL = /^[a-zA-Z0-9.!#$%&'*+\/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*$/;

// The address to check and to send to, or null if raw is not a plain address.
// TypeScript: function plainAddress(raw: string): string | null
function plainAddress(raw) {
  if (raw.length > 254 || !HTML_EMAIL.test(raw)) return null;
  const [local, domain] = raw.split("@");
  if (local.length > 64 || local.startsWith(".") || local.endsWith(".") || local.includes("..")) return null;
  if (/[%!]|=\?/.test(local)) return null; // relay routing, RFC 2047 encoded words
  return `${local}@${domain.toLowerCase()}`;
}
```

## Go

```go
package email

import (
	"regexp"
	"strings"
)

// The HTML Standard's "valid email address" (html.spec.whatwg.org), unchanged.
var htmlEmail = regexp.MustCompile("^[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*$")

// PlainAddress returns the address to check and to send to, or "" if raw is not a plain address.
func PlainAddress(raw string) string {
	if len(raw) > 254 || !htmlEmail.MatchString(raw) {
		return ""
	}
	local, domain, _ := strings.Cut(raw, "@")
	if len(local) > 64 || strings.HasPrefix(local, ".") || strings.HasSuffix(local, ".") || strings.Contains(local, "..") {
		return ""
	}
	if strings.ContainsAny(local, "%!") || strings.Contains(local, "=?") { // relay routing, RFC 2047 encoded words
		return ""
	}
	return local + "@" + strings.ToLower(domain)
}
```

## Java and Kotlin

```java
import java.util.Locale;
import java.util.regex.Pattern;

final class EmailAddresses {
    // The HTML Standard's "valid email address" (html.spec.whatwg.org), unchanged.
    private static final Pattern HTML_EMAIL = Pattern.compile(
        "[a-zA-Z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?"
        + "(?:\\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*");

    /** The address to check and to send to, or null if raw is not a plain address. */
    static String plainAddress(String raw) {
        if (raw.length() > 254 || !HTML_EMAIL.matcher(raw).matches()) return null; // matches(): the whole string
        int at = raw.indexOf('@');
        String local = raw.substring(0, at), domain = raw.substring(at + 1);
        if (local.length() > 64 || local.startsWith(".") || local.endsWith(".") || local.contains("..")) return null;
        if (local.contains("%") || local.contains("!") || local.contains("=?")) return null; // relay routing, encoded words
        return local + "@" + domain.toLowerCase(Locale.ROOT); // toLowerCase() in a Turkish locale turns I into ı
    }
}
```

Kotlin: the same calls (`Regex(...).matches(raw)` is also whole-string; use
`lowercase()`, which is locale-independent, not `toLowerCase()` on old Kotlin versions).

## PHP

```php
<?php
// The HTML Standard's "valid email address" (html.spec.whatwg.org), unchanged, ending in \z:
// "$" also matches before a final "\n".
const HTML_EMAIL = '/^[a-zA-Z0-9.!#$%&\'*+\/=?^_`{|}~-]+@[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?(?:\.[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?)*\z/';

/** The address to check and to send to, or null if $raw is not a plain address. */
function plain_address(string $raw): ?string {
    if (strlen($raw) > 254 || !preg_match(HTML_EMAIL, $raw)) return null;
    [$local, $domain] = explode('@', $raw);
    if (strlen($local) > 64 || $local[0] === '.' || str_ends_with($local, '.') || str_contains($local, '..')) return null;
    if (strpbrk($local, '%!') !== false || str_contains($local, '=?')) return null; // relay routing, encoded words
    return $local . '@' . strtolower($domain); // ASCII-only since PHP 8.2, whatever the locale
}
```

## Ruby

```ruby
require "uri"

# URI::MailTo::EMAIL_REGEXP is the HTML Standard's "valid email address", anchored with \A and \z.
# A pattern of your own written with ^ and $ matches any line of a multi-line string.
def plain_address(raw)
  return nil if raw.bytesize > 254 || !URI::MailTo::EMAIL_REGEXP.match?(raw)
  local, domain = raw.split("@", 2)
  return nil if local.bytesize > 64 || local.start_with?(".") || local.end_with?(".") || local.include?("..")
  return nil if local.match?(/[%!]|=\?/) # relay routing, RFC 2047 encoded words
  "#{local}@#{domain.downcase}"
end
```

## When the input may carry a display name

An invitation box that takes `Alice Example <alice@corp.example>` must parse it with the
library that will send the mail (Python `email.utils.parseaddr`, Go `mail.ParseAddress`,
Jakarta `InternetAddress`), then put **the parser's address**, not the raw text, through the
gate, and send to what the gate returns. Checking the parser's address but sending the raw
text is CVE-2023-27043's shape: Python before the fix read `alice@example.org` out of
`alice@example.org)<bob@example.org>`, which no other library accepts at all.

## Internationalized addresses

The gate accepts ASCII only. That is the right default for an allow-list: a company's own
domain is usually ASCII, and an IDN domain should be compared as its `xn--` form after the
same IDNA conversion the mailer applies (Django, for example, sends `user@bücher.de` as
`RCPT TO:<user@xn--bcher-kva.de>`). Non-ASCII local parts need SMTPUTF8 at every hop;
accept them only for a format check, with `proofkit emailguard check --smtputf8` to see what is
valid.
