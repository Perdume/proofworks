//! What each finding means: one entry per rule, shown by `proofkit explain`.
//!
//! Rule ids are `<kind>/<name>`. The name is derived from the engine's own
//! name for the hazard, so an engine that grows a new hazard still produces a
//! usable id; a rule without an entry here falls back to a generic description
//! instead of failing.

use crate::report::Severity;

/// The documentation of one rule.
#[derive(Clone, Copy, Debug)]
pub struct Rule {
    /// `<kind>/<name>`.
    pub id: &'static str,
    /// Default severity of a finding with this rule.
    pub severity: Severity,
    /// One line: what was found.
    pub title: &'static str,
    /// Who reads it how, and why that matters.
    pub detail: &'static str,
}

use Severity::{High, Low, Medium};

/// Shared by the `<kind>/not-checked` rules.
const NOT_CHECKED: &str = "The programs that read this file may well accept it, and the engine behind this check does not take it in: it is nested deeper, or repeats a construct more often, or is larger, than any file written by hand. Nothing in it was compared, so it is reported instead of passed: otherwise padding a file would be a way around the check. If the file is meant to look like this, leave it out of the scan; if it arrived in a change you are reviewing, look at why.";

/// Every documented rule.
pub const RULES: &[Rule] = &[
    // ---- url ---------------------------------------------------------------
    Rule {
        id: "url/host-mismatch",
        severity: High,
        title: "Parsers extract different hosts from the same URL",
        detail: "A service that validates a URL with one parser and fetches it with another ends up checking one host and connecting to a different one. This is the mechanism behind many SSRF and open-redirect bypasses: the allow-list check passes, the request goes elsewhere. Validate and fetch with the same parser, or accept only URLs that every parser reads the same way.",
    },
    Rule {
        id: "url/port-mismatch",
        severity: High,
        title: "Parsers agree on the host but not on the port",
        detail: "A port allow-list or deny-list checked with one parser does not hold for a client that uses another: the filter sees one port, the connection is made to a different one.",
    },
    Rule {
        id: "url/backend-rejects",
        severity: Medium,
        title: "A server-side parser rejects a URL that browsers accept",
        detail: "Code that treats a parse error as \"not a URL, nothing to check\" fails open: the filter skips the value, while a browser or fetch() still follows it. Treat a parse failure as a rejection.",
    },
    Rule {
        id: "url/whatwg-rejects",
        severity: Medium,
        title: "Browsers reject a URL that a server-side parser accepts",
        detail: "The server can be made to request a URL that no browser would follow, and a link validated on the server may not work in the client. The two sides do not share a definition of a valid URL here.",
    },
    Rule {
        id: "url/outside-proven-subset",
        severity: Low,
        title: "Outside the subset proven to be read identically",
        detail: "The parsers modelled here agree on this URL. It is still outside the strict subset (printable ASCII, no userinfo, no backslash, a canonical host and port) on which agreement is checked exhaustively, so a filter that must not be bypassed should reject it or re-serialize it first.",
    },
    // ---- ip ----------------------------------------------------------------
    Rule {
        id: "ip/legacy-form",
        severity: High,
        title: "An IPv4 address in a form only the C library reads",
        detail: "Octal or hexadecimal parts, fewer than four parts, or leading zeros: 0177.0.0.1, 0x7f.1, 2130706433 and 127.1 are all 127.0.0.1 for getaddrinfo, and so for connect(), curl and requests. Python's ipaddress, Go's net.ParseIP and Rust's IpAddr parser reject these spellings, so a filter built on them concludes \"not an IP address, so a host name, so allowed\" and the connection goes to the address anyway. Canonicalize or reject legacy forms before any allow-list decision.",
    },
    Rule {
        id: "ip/url-parser-address",
        severity: High,
        title: "A URL parser reads an IP address the C library does not dial",
        detail: "Before it looks for an address, a parser that follows the WHATWG URL Standard (browsers, Node) percent-decodes the host, applies IDNA mapping (fullwidth and circled digits become ASCII digits) and drops one trailing dot. 127.0.0.1., \u{2460}\u{2461}\u{2466}.0.0.1 and %31%32%37.0.0.1 are all 127.0.0.1 there. Code that reads the raw string with a strict IP parser, or hands it to getaddrinfo, sees a host name. A filter on one side and a fetch on the other then disagree about where the request goes. Decide on the host the URL parser returns, not on the text it was given.",
    },
    Rule {
        id: "ip/libcs-disagree",
        severity: High,
        title: "glibc and musl read the host differently",
        detail: "The same string dials different addresses, or fails, depending on the C library the process is linked against. A check that holds on a Debian or Ubuntu image (glibc) does not hold on an Alpine image (musl).",
    },
    Rule {
        id: "ip/inet-aton-prefix",
        severity: High,
        title: "inet_aton reads an address and ignores what follows it",
        detail: "inet_aton and inet_addr stop at the first space and accept the address before it (\"127.0.0.1 x\"). Code that validates the whole string and code that passes it to inet_aton do not see the same host.",
    },
    Rule {
        id: "ip/nul",
        severity: High,
        title: "A NUL byte in the host",
        detail: "C string functions see only the part before the NUL; languages with length-counted strings see all of it. The host that was validated and the host that is dialed differ.",
    },
    Rule {
        id: "ip/numeric-name",
        severity: Medium,
        title: "Ends in a number but is not an address",
        detail: "Strings such as 1.2.3.4.5 or 256.1.1.1 end in a numeric label. getaddrinfo does not read them as addresses and asks DNS for the name; a parser that follows the WHATWG URL Standard treats any host that ends in a number as IPv4 and refuses these as malformed. A URL that works in a server-side client does not work in a browser, and a validator built on one side misjudges the other.",
    },
    Rule {
        id: "ip/not-public",
        severity: Low,
        title: "The address is not publicly routable",
        detail: "Loopback, private, link-local (cloud metadata lives at 169.254.169.254), unique-local and similar ranges are reachable only from inside. Every reader agrees on the address; whether a server-side fetch may go there is a policy decision (SSRF).",
    },
    Rule {
        id: "ip/local-name",
        severity: Low,
        title: "A conventional name for this machine",
        detail: "localhost and its relatives resolve to the loopback interface without asking DNS. Readers agree; a server-side fetch to it reaches the server itself.",
    },
    Rule {
        id: "ip/single-label",
        severity: Low,
        title: "A host name without dots",
        detail: "Resolver search domains turn a single-label name into an internal name (db becomes db.corp.example). What it resolves to depends on the resolver configuration of the machine that connects.",
    },
    // ---- domain ------------------------------------------------------------
    Rule {
        id: "domain/different-ascii",
        severity: High,
        title: "IDNA standards produce different ASCII domains",
        detail: "Browsers follow UTS #46 nontransitional processing; Python's built-in idna codec and Java follow IDNA2003; curl (libidn2) and Python's idna package follow IDNA2008. For this name they do not arrive at the same ASCII domain, so an allow-list, a same-site test or a certificate check done with one library is about a different host than the request made with another. faß.de is xn--fa-hia.de in a browser and fass.de in Python's codec.",
    },
    Rule {
        id: "domain/partly-rejected",
        severity: Medium,
        title: "Some IDNA standards accept the name and others reject it",
        detail: "The standards that accept the name agree on its ASCII form, but at least one mapping standard refuses it. A validator on one side and a client on the other do not share a definition of a valid name: one of them fails where the other proceeds.",
    },
    Rule {
        id: "domain/only-unmapped-rejects",
        severity: Low,
        title: "Only IDNA2008 without mapping rejects the name",
        detail: "Full-width or compatibility forms and other characters that need mapping: the standards that map first (browsers, libidn2, IDNA2003) turn them into the same ASCII domain; strict IDNA2008 without mapping (Python's idna.encode(), registry validation) rejects the name. Map and normalize before strict validation.",
    },
    Rule {
        id: "domain/deviation",
        severity: Low,
        title: "A deviation character",
        detail: "The four characters UTS #46 calls deviations (ß, ς, zero-width joiner and non-joiner) are kept by browsers and by IDNA2008, and mapped away by IDNA2003 and by transitional processing.",
    },
    Rule {
        id: "domain/newer-than-unicode32",
        severity: Low,
        title: "A character newer than Unicode 3.2",
        detail: "IDNA2003 knows only Unicode 3.2 and passes later characters through unmapped; UTS #46 maps or disallows them.",
    },
    Rule {
        id: "domain/mapped-differently",
        severity: Low,
        title: "A character two standards map to different strings",
        detail: "UTS #46 and IDNA2003's nameprep both accept the character and map it to different text, so the resulting labels differ.",
    },
    Rule {
        id: "domain/idna2003-makes-dot",
        severity: Low,
        title: "IDNA2003 maps a character to text containing a dot",
        detail: "Under IDNA2003 the label splits into more labels, so the name has a different number of labels than under the other standards.",
    },
    Rule {
        id: "domain/idna2008-rejects",
        severity: Low,
        title: "A character UTS #46 accepts and IDNA2008 does not",
        detail: "Symbols, emoji and compatibility forms: browsers resolve the name; curl with libidn2 and Python's idna package reject it.",
    },
    Rule {
        id: "domain/only-idna2003-accepts",
        severity: Low,
        title: "A character only IDNA2003 accepts",
        detail: "UTS #46 disallows the character; Python's built-in idna codec and Java's IDN still accept it.",
    },
    Rule {
        id: "domain/needs-mapping",
        severity: Low,
        title: "A character that has to be mapped first",
        detail: "Uppercase, full-width or compatibility forms: IDNA2008 without mapping rejects them; the mapping standards turn them into the usual lowercase form.",
    },
    // ---- content-type ------------------------------------------------------
    Rule {
        id: "content-type/essence-differs",
        severity: High,
        title: "A backend reads a different media type than the browser",
        detail: "The server-side check decides on one type (say text/plain) and the browser renders another (say text/html). An upload filter or a sanitizer that trusts the backend's reading lets active content through.",
    },
    Rule {
        id: "content-type/charset-hidden",
        severity: High,
        title: "The browser decodes with a charset a backend does not see",
        detail: "The backend inspects the bytes in its default encoding; the browser decodes them with the charset it found in the header. Text that looks harmless in one encoding becomes markup in the other (the classic encoding-differential XSS).",
    },
    Rule {
        id: "content-type/charset-differs",
        severity: High,
        title: "A backend reads a different charset than the browser",
        detail: "Both find a charset parameter and they are not the same one. The bytes are inspected in one encoding and rendered in another.",
    },
    Rule {
        id: "content-type/charset-phantom",
        severity: Medium,
        title: "A backend sees a charset the browser does not use",
        detail: "The backend decodes with a charset parameter that the browser ignores, so the two inspect different text.",
    },
    Rule {
        id: "content-type/accepts-what-browser-rejects",
        severity: Medium,
        title: "A backend accepts a value for which the browser has no MIME type",
        detail: "The backend takes the value as a media type (Python falls back to text/plain); the browser finds no valid MIME type and sniffs the body instead, which can turn the response into HTML.",
    },
    Rule {
        id: "content-type/rejects-what-browser-accepts",
        severity: Medium,
        title: "A backend rejects a value the browser renders with a type",
        detail: "Code that treats a parse failure as \"no type, nothing to check\" fails open, while the browser goes on to render the response with the type it read.",
    },
    Rule {
        id: "content-type/browser-list",
        severity: Medium,
        title: "The browser reads a list where backends read one value",
        detail: "Fetch splits a Content-Type value at commas (and joins repeated headers) and keeps the last valid entry. Backends read the first header as a single value, so the two can end up with different types.",
    },
    Rule {
        id: "content-type/raises",
        severity: Medium,
        title: "A backend raises instead of answering",
        detail: "Python's get_content_charset() raises ValueError for a NUL in an RFC 2231 charset name. A request handler that does not expect the exception fails for this header.",
    },
    Rule {
        id: "content-type/unmodeled",
        severity: Low,
        title: "Python decodes the charset with a codec outside the model",
        detail: "An RFC 2231 charset parameter names one of Python's codecs that the model does not reproduce, so Python's reading is not compared here.",
    },
    // ---- data-url ----------------------------------------------------------
    Rule {
        id: "data-url/body",
        severity: High,
        title: "A backend decodes different bytes than the browser",
        detail: "Both load the data: URL and the bodies differ: the backend inspects content the browser never sees, and the browser runs content the backend never saw. A scanner or sanitizer on the server is looking at the wrong bytes.",
    },
    Rule {
        id: "data-url/type",
        severity: Medium,
        title: "A backend reports a different type than the browser",
        detail: "Both load the data: URL and disagree on its type/subtype. A check that allows only inert types passes on the server while the browser treats the content as something else. Rated high when either side sees a type browsers execute or render as markup (HTML, SVG, XML, JavaScript), and low when the backend reports no type at all.",
    },
    Rule {
        id: "data-url/backend-rejects",
        severity: Medium,
        title: "A backend rejects a data: URL the browser loads",
        detail: "A scanner that skips what it cannot parse never inspects this URL; the browser still loads it.",
    },
    Rule {
        id: "data-url/browser-rejects",
        severity: Low,
        title: "A backend loads a data: URL the browser rejects",
        detail: "The backend processes content that no browser would load. Usually harmless, but the two sides do not share a definition of a valid data: URL.",
    },
    Rule {
        id: "data-url/chromium-tab-or-newline",
        severity: Medium,
        title: "Chromium keeps a tab or newline the standard removes",
        detail: "The URL Standard removes tabs and newlines from a URL before anything else; Chromium percent-encodes them inside a data: URL instead. The decoded bytes, the ;base64 marker and the type can all change (data:,a%09b where the standard has data:,ab). Observed in Chromium 158; Firefox and Safari were not tested.",
    },
    Rule {
        id: "data-url/chromium-hierarchical",
        severity: High,
        title: "Chromium reads another type when a slash follows data:",
        detail: "For a data: URL written like a hierarchical URL (data://text/html,...) Chromium takes the type differently from the WHATWG processor: it renders data://text/html,<b> as text/html where the standard gives text/plain. A filter that follows the standard lets through content that Chromium treats as active. Observed in Chromium 158; Firefox and Safari were not tested.",
    },
    Rule {
        id: "data-url/chromium-charset",
        severity: Medium,
        title: "Chromium handles this charset parameter differently",
        detail: "When the charset parameter is repeated or is not an HTTP token, Chromium rejects some of these data: URLs and reports another charset than the WHATWG processor for others. Observed in Chromium 158; Firefox and Safari were not tested.",
    },
    // ---- cookie ------------------------------------------------------------
    Rule {
        id: "cookie/hidden",
        severity: High,
        title: "A cookie the header carries is hidden from some stacks",
        detail: "One layer sees the cookie and another does not: a WAF that never sees the payload, or a CSRF or session check that never sees the token. A request usually crosses several parsers (CDN or WAF, proxy, framework, a second service), and they have to agree for a check in one of them to mean anything.",
    },
    Rule {
        id: "cookie/phantom",
        severity: High,
        title: "Some stacks see a cookie the header does not carry",
        detail: "The parser splits or unquotes the header so that a name appears which the browser never sent as a cookie. An attacker who controls part of one cookie's value can make a second cookie appear in that stack.",
    },
    Rule {
        id: "cookie/value",
        severity: High,
        title: "Stacks see the same cookie with different values",
        detail: "Quoting, escapes or separators are handled differently, so the value changes on the way. A value validated by one layer is not the value used by the next.",
    },
    Rule {
        id: "cookie/resolution",
        severity: High,
        title: "A repeated name resolves to different cookies",
        detail: "When a name occurs more than once, Go, Flask, Express, Rack, Tomcat and PHP return the first one and Python's SimpleCookie, Django and the Rust cookie crate return the last. Browsers send the most specific cookie first, so an attacker who can set a cookie for a parent domain or path decides which value the last-wins stacks use (cookie tossing).",
    },
    Rule {
        id: "cookie/rejected",
        severity: Medium,
        title: "Some stacks reject the whole header",
        detail: "One parser raises an error for the header while the others read cookies from it. The request fails in one layer and succeeds in another.",
    },
    // ---- base64 ------------------------------------------------------------
    Rule {
        id: "base64/differential",
        severity: High,
        title: "Decoders accept the string and return different bytes",
        detail: "Two components that both decode this string successfully hold different data afterwards. A signature, token or checksum verified by one decoder does not cover what the other one uses.",
    },
    Rule {
        id: "base64/non-canonical",
        severity: Medium,
        title: "More than one spelling decodes to these bytes",
        detail: "Lenient decoders accept this spelling and strict decoders reject it. Because the same bytes have several accepted spellings, comparing or deduplicating the encoded text (token revocation lists, cache keys, signatures over the text) can be bypassed by respelling it. RFC 4648 section 3.5 defines the single canonical spelling.",
    },
    Rule {
        id: "base64/other-alphabet",
        severity: Low,
        title: "Canonical in one alphabet, read differently by decoders for the other",
        detail: "The text is the canonical spelling in its own dialect (for example unpadded URL-safe base64, as in a JWT). A lenient decoder for the other alphabet does not fail on it: Python's base64.b64decode drops '-' and '_' and decodes what is left, so it returns different bytes without an error. Decode it with a decoder for the dialect it was written in; nothing about the text needs to change.",
    },
    Rule {
        id: "base64/whitespace",
        severity: Low,
        title: "Whitespace inside the base64 text",
        detail: "Python, Ruby, PHP, Perl and Java's MIME decoder skip whitespace; Go skips only CR and LF; strict decoders reject it.",
    },
    Rule {
        id: "base64/stray-byte",
        severity: Low,
        title: "A byte that is not a base64 symbol",
        detail: "Lenient decoders (Python's default, PHP's default, Perl, Ruby's decode64) silently drop bytes outside the alphabet; Node stops or skips depending on the byte; strict decoders reject the string.",
    },
    Rule {
        id: "base64/mixed-alphabet",
        severity: Low,
        title: "Symbols of both the standard and the URL-safe alphabet",
        detail: "'+' '/' belong to standard base64 and '-' '_' to the URL-safe alphabet. Node accepts both in one string; most decoders treat the other alphabet's symbols as stray bytes and drop or reject them, so the decoded bytes differ.",
    },
    Rule {
        id: "base64/leading-padding",
        severity: Low,
        title: "'=' at the very start",
        detail: "Decoders stop at the padding, skip it, or reject the string.",
    },
    Rule {
        id: "base64/padding-in-middle",
        severity: Low,
        title: "'=' followed by more data",
        detail: "Some decoders stop at the first padding and return what came before it, some skip the padding and keep decoding, and strict decoders reject the string.",
    },
    Rule {
        id: "base64/excess-padding",
        severity: Low,
        title: "More '=' than the last group needs",
        detail: "Lenient decoders ignore the extra padding; strict decoders reject it.",
    },
    Rule {
        id: "base64/unpadded",
        severity: Low,
        title: "The last group has no '=' padding",
        detail: "Correct for unpadded codecs (JWT segments use unpadded base64url). Padded decoders such as Python's b64decode and Go's StdEncoding reject it; Node and PHP accept it.",
    },
    Rule {
        id: "base64/impossible-length",
        severity: Low,
        title: "One symbol more than a multiple of four",
        detail: "A single leftover symbol carries six bits, less than one byte. Decoders drop it or reject the string.",
    },
    Rule {
        id: "base64/non-zero-unused-bits",
        severity: Low,
        title: "The last symbol has unused bits set",
        detail: "The final symbol of a partial group carries bits that belong to no byte. Lenient decoders ignore them, so several different final symbols decode to the same bytes; Go's Strict() mode and other canonical decoders reject the string.",
    },
    // ---- hex ---------------------------------------------------------------
    Rule {
        id: "hex/whitespace",
        severity: High,
        title: "Whitespace inside hex text",
        detail: "Python's bytes.fromhex skips it, Go's hex.DecodeString rejects the string, and Node's Buffer.from(s, 'hex') stops at it and returns the bytes before it.",
    },
    Rule {
        id: "hex/invalid-char",
        severity: High,
        title: "A character that is not a hex digit",
        detail: "Go and Python reject the string; Node stops at the character and silently returns the bytes decoded so far.",
    },
    Rule {
        id: "hex/odd-length",
        severity: High,
        title: "An odd number of hex digits",
        detail: "Go and Python reject the string; Node drops the last digit and returns the rest.",
    },
    // ---- int ---------------------------------------------------------------
    Rule {
        id: "int/empty",
        severity: Medium,
        title: "Empty or whitespace-only text",
        detail: "JavaScript's Number(\"\") is 0; Go, Python and C reject it. A missing value becomes a valid zero in one layer only.",
    },
    Rule {
        id: "int/whitespace",
        severity: Medium,
        title: "Whitespace around the digits",
        detail: "Python's int(), JavaScript and C strtol strip it and accept the number; Go's strconv.Atoi rejects it.",
    },
    Rule {
        id: "int/leading-zero-octal",
        severity: High,
        title: "A leading zero before other digits",
        detail: "C's strtol with base 0 and other base-detecting parsers read \"010\" as octal 8; Go's Atoi and Python's int() read decimal 10. The same text is two different numbers.",
    },
    Rule {
        id: "int/radix-prefix",
        severity: High,
        title: "A 0x, 0o or 0b prefix",
        detail: "The value depends on whether the parser detects the base: JavaScript's Number and base-0 parsers read the prefix, decimal-only parsers reject the text or stop at the letter and read 0.",
    },
    Rule {
        id: "int/trailing-garbage",
        severity: High,
        title: "Digits followed by other characters",
        detail: "C's strtol and JavaScript's parseInt read the leading digits and ignore the rest (\"10abc\" is 10); Go and Python reject the text.",
    },
    Rule {
        id: "int/non-ascii-digit",
        severity: Medium,
        title: "A digit outside ASCII",
        detail: "Python's int() accepts Unicode decimal digits such as Arabic-Indic or fullwidth digits; Go, JavaScript and C reject them.",
    },
    Rule {
        id: "int/overflow",
        severity: High,
        title: "A magnitude beyond 64-bit integers",
        detail: "Python keeps the exact value, Go returns a range error, JavaScript rounds to a floating-point number, and C's strtol saturates at the limit. Limits checked in one layer do not hold in the next.",
    },
    Rule {
        id: "int/underscore",
        severity: High,
        title: "An underscore between digits",
        detail: "Python's int() and Go's base-0 parsing accept \"1_000\" as 1000; JavaScript's parseInt and C's strtol stop at the underscore and read 1.",
    },
    // ---- float -------------------------------------------------------------
    Rule {
        id: "float/empty",
        severity: Medium,
        title: "Empty or whitespace-only text",
        detail: "JavaScript's Number(\"\") is 0; Go, Python and C reject it.",
    },
    Rule {
        id: "float/whitespace",
        severity: Medium,
        title: "Whitespace around the number",
        detail: "Python, JavaScript and C accept it; Go's strconv.ParseFloat rejects it.",
    },
    Rule {
        id: "float/hex-float",
        severity: Medium,
        title: "A hexadecimal floating-point literal",
        detail: "Go and C accept forms like 0x1p-2; Python's float() and JavaScript reject them.",
    },
    Rule {
        id: "float/radix-prefix",
        severity: High,
        title: "A 0b or 0o prefix",
        detail: "JavaScript's Number(\"0b101\") is 5; other parsers reject the text or stop after the leading zero.",
    },
    Rule {
        id: "float/trailing-garbage",
        severity: High,
        title: "A number followed by other characters",
        detail: "C's strtod and JavaScript's parseFloat read the leading number and ignore the rest (\"1.5abc\" is 1.5, \"1,5\" is 1); Go and Python reject the text.",
    },
    Rule {
        id: "float/underscore",
        severity: High,
        title: "An underscore between digits",
        detail: "Python and Go accept \"1_000.5\"; JavaScript's parseFloat and C stop at the underscore, and Number() returns NaN.",
    },
    Rule {
        id: "float/inf-nan",
        severity: Medium,
        title: "An infinity or not-a-number token",
        detail: "Go, Python and C accept spellings such as inf, +Inf or nan; JavaScript's Number accepts only the exact spelling Infinity. Non-finite values then flow into code that assumed finite numbers.",
    },
    Rule {
        id: "float/overflow",
        severity: Medium,
        title: "A value too large for a 64-bit float",
        detail: "Go's ParseFloat reports a range error; Python, JavaScript and C quietly return infinity.",
    },
    // ---- percent -----------------------------------------------------------
    Rule {
        id: "percent/malformed-percent",
        severity: Medium,
        title: "A '%' that does not start a %XX escape",
        detail: "Python's unquote keeps it as a literal '%'; Go's url.QueryUnescape returns an error and JavaScript's decodeURIComponent throws.",
    },
    Rule {
        id: "percent/invalid-utf8",
        severity: High,
        title: "The decoded bytes are not valid UTF-8",
        detail: "Python replaces the bad bytes with U+FFFD, JavaScript throws, and Go keeps the raw bytes. Filters that inspect the decoded text see three different strings; overlong and invalid encodings are a classic way past them.",
    },
    Rule {
        id: "percent/plus-char",
        severity: High,
        title: "A literal '+'",
        detail: "Go's url.QueryUnescape (and form decoding in general) turns '+' into a space; Python's unquote, JavaScript's decodeURIComponent and Go's PathUnescape keep the '+'.",
    },
    // ---- json --------------------------------------------------------------
    Rule {
        id: "json/unsafe-integer",
        severity: High,
        title: "An integer beyond the exact range of a 64-bit float",
        detail: "Python keeps every digit; JavaScript and Go (when decoding into float64 or interface{}) round to the nearest representable number. Identifiers and amounts above 2^53 change value between services. Beyond about 1.8e308 there is no such number: Go returns an error and JavaScript reads Infinity, and Python in turn refuses an integer of more than 4,300 digits.",
    },
    Rule {
        id: "json/overflow",
        severity: Medium,
        title: "A number too large for a 64-bit float",
        detail: "Go's encoding/json returns an error; Python and JavaScript read infinity.",
    },
    Rule {
        id: "json/nan-infinity-literal",
        severity: Medium,
        title: "A NaN or Infinity literal",
        detail: "Python's json module accepts these non-standard literals by default; Go and JavaScript reject the document.",
    },
    Rule {
        id: "json/lone-surrogate",
        severity: High,
        title: "An unpaired UTF-16 surrogate escape in a string",
        detail: "Go replaces it with U+FFFD; Python and JavaScript keep the lone surrogate. Two services comparing or hashing the same string value get different results.",
    },
    Rule {
        id: "json/negative-zero",
        severity: Low,
        title: "Negative zero written as an integer",
        detail: "Go and JavaScript read \"-0\" as negative zero, Python as the integer 0, which has no sign. Written out again it is -0 from Go and 0 from Python and JavaScript, so re-serialized documents and signatures over them differ. (\"-0.0\" is a float to Python as well, and all three read negative zero.)",
    },
    Rule {
        id: "json/deep-nesting",
        severity: Medium,
        title: "Nested deeper than Go, Python and JavaScript all read",
        detail: "JSON sets no limit on nesting and lets every parser set its own (RFC 8259, section 9), and they differ. Measured for this rule: CPython 3.13 on Linux reads 9,998 levels of arrays and objects and raises RecursionError at the next, Go 1.24 reads 10,000 and refuses the next (\"exceeded max depth\"), and Node 22 read 50,000,000. Past 9,998 levels a document is valid JSON that one service reads and the next one refuses. Another Python stops elsewhere: near 3,000 levels on Windows, at 995 in CPython 3.11, and from 3.14 on where the stack runs out (3.14.6 read about 40,000 levels with 8 MiB of it and about 4,800 with 1 MiB). So a document meant for every reader should stay far below that line, and code that reads JSON from outside should refuse a document deeper than it needs before parsing it.",
    },
    Rule {
        id: "json/byte-order-mark",
        severity: Medium,
        title: "A byte order mark before the document",
        detail: "Python's json (given the bytes), Response.json and Node's require drop it and read the document; Go and JSON.parse refuse it. RFC 8259 (section 8.1) allows a parser either and tells writers not to put a mark there. In detail: json.loads of the bytes, Response.json in fetch, JSON.parse after a TextDecoder and require of a .json file read the document, and encoding/json, JSON.parse of buffer.toString() and json.loads of a str do not. Of two marks Response.json drops both, and it is the only one to read such a document. Editors and exports on Windows write the mark: save the file as UTF-8 without it.",
    },
    Rule {
        id: "json/utf16-or-utf32",
        severity: Medium,
        title: "JSON in UTF-16 or UTF-32",
        detail: "Python's json, given the bytes, recognises the encoding and reads the document; Go and JavaScript take the bytes for UTF-8, where they are not JSON. Python goes by the byte order mark of UTF-16 or UTF-32, or by which of the first four bytes are zero. (Of a bare number, Go's json.Decoder reads the first digit and looks no further.) The values were not compared, as nobody else reads them. JSON that leaves one system for another is UTF-8 (RFC 8259, section 8.1): convert the file.",
    },
    // ---- query -------------------------------------------------------------
    Rule {
        id: "query/semicolon-separator",
        severity: High,
        title: "A ';' in the query string",
        detail: "Go's net/url rejects the pair or the whole query; Python's parse_qs and Node's URLSearchParams keep ';' as part of a value. A proxy, cache or WAF in front and the application behind it then see different parameters (web-cache poisoning and filter-bypass class).",
    },
    Rule {
        id: "query/blank-drop",
        severity: Medium,
        title: "A key with an empty value",
        detail: "Python's parse_qs drops \"a\" and \"a=\" by default (keep_blank_values=False); Go and Node keep the key with an empty value. A check for \"is the parameter present\" gives different answers in different layers.",
    },
    // ---- image -------------------------------------------------------------
    Rule {
        id: "image/implied-registry",
        severity: Low,
        title: "No registry was written; Docker Hub is assumed",
        detail: "\"company/app\" always means docker.io/company/app, never a private registry. Every tool agrees on that reading, but it is a common way to pull a public image that happens to share a private image's name.",
    },
    Rule {
        id: "image/docker-hub-registry",
        severity: Low,
        title: "Docker Hub is spelled differently by different tools",
        detail: "distribution and containerd render the registry as docker.io; go-containerregistry (crane, ko, cosign) renders index.docker.io. Policies that compare the registry as text need both spellings.",
    },
    Rule {
        id: "image/uppercase-registry",
        severity: Medium,
        title: "A dot-less registry host with uppercase letters",
        detail: "distribution and containerd accept it as a registry host; go-containerregistry rejects the reference.",
    },
    Rule {
        id: "image/tag-and-digest",
        severity: Medium,
        title: "Both a tag and a digest",
        detail: "distribution keeps the tag next to the digest; containerd and go-containerregistry drop the tag. Tooling that reports or verifies the tag sees different references.",
    },
    // ---- version -----------------------------------------------------------
    Rule {
        id: "version/acceptance-diverges",
        severity: Medium,
        title: "Ecosystems disagree on whether this is a version",
        detail: "SemVer 2.0.0 (npm, Cargo), PEP 440 (Python) and Go module versions do not all accept the string. A version that one package manager resolves is an error, or a different kind of reference, in another.",
    },
    Rule {
        id: "version/pep440-post-not-pre",
        severity: High,
        title: "A pre-release in SemVer, a post-release in PEP 440",
        detail: "For a version like 1.2.3-1, SemVer sorts it before 1.2.3 and PEP 440 sorts it after. \"Is this newer than the fixed version?\" has opposite answers in the two ecosystems.",
    },
    Rule {
        id: "version/pep440-build-is-local",
        severity: High,
        title: "Build metadata in SemVer, a local version in PEP 440",
        detail: "For a version like 1.2.3+build, SemVer ignores the suffix when ordering; PEP 440 sorts the local version after 1.2.3. Version comparisons differ across ecosystems.",
    },
    // ---- files (proofkit scan) ----------------------------------------------
    // Rules that proofkit words itself. The rules the file engines document
    // (dockerfile/..., env/..., toml/...) are read from the engines by
    // `scan::rule_text`.
    Rule {
        id: "dockerfile/not-checked",
        severity: Medium,
        title: "The file was not checked",
        detail: NOT_CHECKED,
    },
    Rule {
        id: "env/not-checked",
        severity: Medium,
        title: "The file was not checked",
        detail: NOT_CHECKED,
    },
    Rule {
        id: "terraform/not-checked",
        severity: Medium,
        title: "The file was not checked",
        detail: NOT_CHECKED,
    },
    Rule {
        id: "toml/not-checked",
        severity: Medium,
        title: "The file was not checked",
        detail: NOT_CHECKED,
    },
    Rule {
        id: "json/not-checked",
        severity: Medium,
        title: "The document was not checked",
        detail: "The parsers compared here may well read this document, and the engine behind the check does not take it in, so nothing in it was compared. It is reported instead of passed: otherwise padding a document would be a way around the check. What leads here is bytes that are not UTF-8: Go puts U+FFFD where a byte inside a string is wrong and reads the rest, JavaScript does the same when the bytes are decoded the usual way (Buffer.toString, Response.json), and Python's json module refuses the bytes. (Depth does not lead here: a document of any depth is compared, and one deeper than all three read is json/deep-nesting.) If the document is meant to look like this, leave it out of the check; if it arrived in a change or a request you are reviewing, look at why.",
    },
    Rule {
        id: "gitconfig/not-checked",
        severity: Medium,
        title: "The file was not checked",
        detail: NOT_CHECKED,
    },
    Rule {
        id: "env/loaders-disagree",
        severity: High,
        title: "Loaders read different values for a key",
        detail: "The same .env file gives this variable one value in one runtime and another value, or none, in the next: python-dotenv, npm dotenv, Node's --env-file, godotenv, Docker Compose and dotenvy each have their own rules for quotes, comments, escapes and line continuations. A secret or a URL that is cut short, or a flag that stays unset, shows up only in the service that uses the other loader. Write the value in a form all six read alike. 'proofkit scan --show-values' prints what each loader gets.",
    },
    Rule {
        id: "env/loader-rejects",
        severity: Medium,
        title: "Some loaders refuse a file that the others read",
        detail: "One runtime starts with the variables set. Another stops with a parse error, or (where the wrapper ignores the error, as several do by default) starts with none of them set.",
    },
    Rule {
        id: "env/invalid",
        severity: Low,
        title: "No loader reads the file",
        detail: "All six modelled loaders report an error, so there is nothing to compare. Either this is not a .env file (a template, an encrypted copy) or it is broken for everyone.",
    },
    Rule {
        id: "toml/invalid",
        severity: Low,
        title: "Not a TOML document",
        detail: "The file is not valid TOML 1.1, and so not TOML 1.0 either: a conforming parser rejects it, and nothing was compared. A template that becomes TOML only after rendering ends up here. scan compares readers; it is not a syntax checker.",
    },
    Rule {
        id: "json/invalid",
        severity: Low,
        title: "Not a JSON document",
        detail: "Neither strict JSON (RFC 8259) nor JSON with comments and trailing commas, so no values were compared. JSON Lines, JSON5 and templates end up here. scan compares readers; it is not a syntax checker.",
    },
    Rule {
        id: "json/not-strict",
        severity: Low,
        title: "JSON with comments or trailing commas",
        detail: "Readers made for it accept the file (TypeScript for tsconfig.json, VS Code for its settings); JSON.parse, Python's json and Go's encoding/json reject it. That is fine while only the owning tool reads the file, and a failure on the day a script opens it with a plain JSON parser. The values in the file were compared as a JSONC reader sees them.",
    },
    Rule {
        id: "csv/readers-disagree",
        severity: High,
        title: "CSV readers return different tables",
        detail: "The models of Python csv, pandas, Go encoding/csv, Rust csv, papaparse, csv-parse, Ruby CSV and PHP fgetcsv were run on the file, and at least one returns rows or fields that differ from the table RFC 4180 describes. Data exported by one program and imported by another changes on the way: a field is split, a row is dropped, a line break inside a cell is altered.",
    },
    Rule {
        id: "csv/reader-rejects",
        severity: Medium,
        title: "Some CSV readers stop on a file that the others read",
        detail: "The models of the eight readers were run on the file, and at least one reports an error where the others return a table. An import job fails in one language and passes in another, or (where the error is caught and the rows so far are kept) loads only the first part of the file.",
    },
    Rule {
        id: "csv/not-comma-separated",
        severity: Low,
        title: "The fields are separated by another character",
        detail: "Split on that character (a semicolon, a tab, a bar) every row has the same number of fields; split on commas the rows do not line up. Every reader has to be told the delimiter, so comparing what they do with commas says nothing. papaparse guesses the delimiter and reads the table; readers that default to a comma see one column, or a ragged one where a decimal comma appears.",
    },
    Rule {
        id: "gitconfig/invalid",
        severity: Low,
        title: "git cannot parse the file",
        detail: "git stops with 'fatal: bad config line' at the line named, in every command that reads this file. Nothing else in it was checked.",
    },
    // ---- email -------------------------------------------------------------
    Rule {
        id: "email/domain-split",
        severity: High,
        title: "Libraries read different domains in the same address",
        detail: "A sign-up check, a domain allow-list (\"only addresses at our company may register\") or a single sign-on rule decides on the domain that one library reads, and the mailer or the identity provider acts on the domain that another library reads. The check passes for one domain; the message, the invitation or the account goes to another. Take the domain from the library that sends the mail, and store the address that library returns, not the string that was typed.",
    },
    Rule {
        id: "email/local-split",
        severity: High,
        title: "Libraries agree on the domain and read different mailboxes in it",
        detail: "Quotes, comments, backslashes and white space are part of the local part for one library and decoration for another, so the same string names two users of one domain. Python's email-validator also hands back the role names of RFC 2142 (info, postmaster, abuse and a dozen more) in lowercase, whatever their case in the input. An account keyed on one reading can be claimed or reset through the other. Normalize once, with the library that delivers the mail, and compare stored addresses in that form.",
    },
    Rule {
        id: "email/unstable-reparse",
        severity: Medium,
        title: "A parser reads its own answer as another mailbox",
        detail: "The library takes an address out of the string, and when that address is parsed again (after it was stored, logged or written into a header) the same library reads another mailbox, or none. What was checked the first time is not what is used the second time. Keep the parts the parser returned, or refuse input whose parsed form does not parse back to itself.",
    },
    Rule {
        id: "email/acceptance-diverges",
        severity: Medium,
        title: "Some libraries accept this address and others reject it",
        detail: "A form validator that accepts what the mail library refuses lets a sign-up through that can never be mailed; the reverse turns away an address that works. The libraries that parse headers (Python email.utils, Go net/mail, Jakarta Mail) also accept a display name, comments and angle brackets around an address, which validators refuse: a string that only they accept is a header field, not an address to store. Validate with the rule of the component that will use the address.",
    },
    Rule {
        id: "email/reader-not-modelled",
        severity: Low,
        title: "One library was left out of the comparison",
        detail: "The model of Python's email-validator is verified for ASCII input without xn-- labels. On other input the library applies Unicode normalization and IDNA 2008, which the model does not reproduce. The other libraries were compared; this one was not, and the report says so instead of counting it as agreeing.",
    },
    Rule {
        id: "email/not-checked",
        severity: Medium,
        title: "The address was not checked",
        detail: "Longer than 1,024 bytes. SMTP carries at most 256 octets of address (RFC 5321 section 4.5.3.1.3), and libraries differ on what they do with more: Django refuses an address of more than 320 characters, Python's parseaddr reads on. The libraries were not run on it, so it is reported instead of passed: otherwise padding an address would be a way around the check.",
    },
    Rule {
        id: "email/percent-hack",
        severity: High,
        title: "A % in the local part, which relays have routed as a second address",
        detail: "user%host@relay is the percent hack: a relay that honours it strips its own domain and forwards the message to user@host (RFC 1123 section 5.2.16 describes the practice as the \"%-hack\"). A validator sees an address at the relay's domain, and the message can end up at another host. Refuse % in the local part unless the system is known to need it.",
    },
    Rule {
        id: "email/bang-path",
        severity: High,
        title: "A ! in the local part: a UUCP bang path",
        detail: "host!user@relay asks a relay that knows UUCP addressing to deliver to user at host. Few systems route these today, and one that does delivers somewhere the validator never looked at.",
    },
    Rule {
        id: "email/encoded-word",
        severity: High,
        title: "An RFC 2047 encoded word",
        detail: "=?utf-8?q?...?= is how a header carries text that is not ASCII. A component that decodes it (a header parser, a ticket system, a mail client) gets other characters than the validator saw, an @ or a < among them, so the decoded text can be another address. RFC 2047 section 5 forbids encoded words inside an address; refuse them there.",
    },
    Rule {
        id: "email/quoted-local",
        severity: Low,
        title: "A quoted local part",
        detail: "\"a b\"@example.com is valid for SMTP and in a header (RFC 5321, RFC 5322). Browsers, Ruby and several validators reject it, and libraries differ on whether the quotes belong to the address they hand back. Fine for mail, surprising for anything that compares addresses as text.",
    },
    Rule {
        id: "email/quoted-at",
        severity: High,
        title: "An @ inside a quoted local part",
        detail: "\"a@b\"@example.com has two at signs. A component that splits at the first one, or with a regular expression, takes what follows it for the domain; a parser that honours the quotes takes example.com.",
    },
    Rule {
        id: "email/comment",
        severity: Medium,
        title: "A comment in the address",
        detail: "(text) is a comment in a message header (RFC 5322) and may stand around the local part and the domain. Parsers drop it, keep it as part of the address, or stop reading at it, so the address that comes out differs from library to library. SMTP has no comments.",
    },
    Rule {
        id: "email/multiple-at",
        severity: High,
        title: "More than one @ outside quotes",
        detail: "Not an address in any grammar. A library that accepts it anyway splits at the first @ or at the last, and the two choices name different domains.",
    },
    Rule {
        id: "email/address-list",
        severity: High,
        title: "A comma or semicolon: several addresses, or a group",
        detail: "A parser asked for one address returns the first of the list, the last, or cuts inside it. A field meant for one recipient can carry a second one past a check that looked at the first.",
    },
    Rule {
        id: "email/source-route",
        severity: High,
        title: "A source route, or a colon that may start one",
        detail: "<@a,@b:user@c> is the obsolete source route of RFC 5322 section 4.4: deliver by way of a and b. Parsers that accept it do not agree on which of the domains is the address's own.",
    },
    Rule {
        id: "email/angle-bracket",
        severity: Medium,
        title: "Angle brackets: what a header holds, not a bare address",
        detail: "Name <user@example.com> is the form of a header field. A header parser returns the address inside the brackets; a validator given the whole string rejects it. Text in front of the bracket can itself look like an address.",
    },
    Rule {
        id: "email/domain-literal",
        severity: Medium,
        title: "A domain literal, or a stray bracket",
        detail: "user@[192.0.2.1] names an IP address in place of a host name (RFC 5321 section 4.1.3). Libraries disagree on which literals they accept, and a domain allow-list has no name to match.",
    },
    Rule {
        id: "email/backslash",
        severity: Medium,
        title: "A backslash outside quotes",
        detail: "RFC 5321 and RFC 5322 let a backslash escape a character only inside a quoted string, a comment or a domain literal. Python's email.utils and Jakarta Mail accept one outside as well (Fred\\ Bloggs@example.com); the other libraries here reject the address. The character after the backslash is data for one and syntax for another.",
    },
    Rule {
        id: "email/whitespace",
        severity: Medium,
        title: "A space or tab outside quotes and comments",
        detail: "White space around the @ or between words is folding white space for a header parser, which drops it, and an error for a validator. A browser trims it at both ends before it validates.",
    },
    Rule {
        id: "email/line-break",
        severity: High,
        title: "A carriage return or line feed",
        detail: "In a header, the text after the line break is a new header field (To, Bcc, Subject); in an SMTP dialogue it is a new command. An address with a line break that reaches either is an injection. Chromium removes line breaks from the value before it validates, so what a form submits is not what a script set.",
    },
    Rule {
        id: "email/nul",
        severity: High,
        title: "A NUL character",
        detail: "Code in C stops reading at the NUL and code in other languages does not: the same bytes are two addresses on the two sides of a library boundary.",
    },
    Rule {
        id: "email/control",
        severity: Medium,
        title: "A control character",
        detail: "Invisible in most displays and logs, removed by some components and kept by others, so two systems hold different strings for what looks like one address.",
    },
    Rule {
        id: "email/dot-placement",
        severity: Low,
        title: "A local part that starts or ends with a dot, or has two in a row",
        detail: "Not valid for SMTP or in a header: a dot stands between two atoms (RFC 5321, RFC 5322). The HTML rule for <input type=email> accepts it, and with it Chromium and Ruby's URI::MailTo, and so does Python's parseaddr; the other libraries here reject it.",
    },
    Rule {
        id: "email/non-ascii",
        severity: Low,
        title: "Characters outside ASCII",
        detail: "Valid only where SMTPUTF8 (RFC 6531) and UTF-8 headers (RFC 6532) are supported. Libraries from before them reject the address, and others normalize it (NFC, IDNA), so what is stored can differ from what was typed.",
    },
    Rule {
        id: "email/folding",
        severity: Medium,
        title: "A character that case folding or IDNA mapping turns into another",
        detail: "The long s (U+017F) and the Kelvin sign (U+212A) become s and k, the dotted and dotless i of Turkish become i, sharp s becomes ss, fullwidth letters become ASCII. A system that folds or maps before it compares takes the address for equal to an ASCII one that another system keeps apart: one account in one place, two in the other.",
    },
    Rule {
        id: "email/invisible",
        severity: Medium,
        title: "An invisible character",
        detail: "A zero-width character, a soft hyphen or a direction control. Two addresses that look the same are different strings, and a direction control shows the parts of an address in another order than they are stored in.",
    },
    Rule {
        id: "email/lookalike-separator",
        severity: High,
        title: "A Unicode @ or dot that maps to the ASCII one",
        detail: "The fullwidth @ (U+FF20) and the ideographic, fullwidth and halfwidth full stops (U+3002, U+FF0E, U+FF61) become @ and . under NFKC or IDNA mapping. A component that normalizes sees a separator, and so another domain or local part, where a component that does not sees an ordinary character.",
    },
    Rule {
        id: "email/punycode",
        severity: Low,
        title: "An xn-- label in the domain",
        detail: "The domain is an internationalized name in its ASCII form. Software that decodes it for display shows other characters than the ones stored, which may imitate another domain. Compare and store the ASCII form.",
    },
];

/// The rule with this id.
pub fn find(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| r.id == id)
}

/// Severity and title for a rule id, with a fallback for rules an engine
/// reports that have no entry yet.
pub fn describe(id: &str) -> (Severity, String) {
    match find(id) {
        Some(rule) => (rule.severity, rule.title.to_string()),
        None => (Severity::Medium, format!("{} (reported by the engine; no description yet)", id)),
    }
}

/// A rule in one sentence, for a finding that is shown without the rule's
/// page: the title, and the first sentence of the detail.
pub fn sentence(id: &str) -> String {
    match find(id) {
        Some(rule) => {
            let first = rule.detail.split_inclusive(". ").next().unwrap_or(rule.detail).trim_end();
            format!("{}: {first}", rule.title)
        }
        None => describe(id).1,
    }
}

/// `HostMismatch { .. }` / `OddLength` to `host-mismatch` / `odd-length`: the
/// engine's own name for a hazard, as a rule name.
pub fn name_of(debug: &str) -> String {
    let ident: String = debug.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    let mut out = String::new();
    let chars: Vec<char> = ident.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() {
            let prev_lower = i > 0 && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit());
            let next_lower = i + 1 < chars.len() && chars[i + 1].is_ascii_lowercase();
            if i > 0 && (prev_lower || next_lower) {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_engine() {
        assert_eq!(name_of("OddLength"), "odd-length");
        assert_eq!(name_of("HostMismatch { backend: Go }"), "host-mismatch");
        assert_eq!(name_of("Pep440PostNotPre"), "pep440-post-not-pre");
        assert_eq!(name_of("InvalidUtf8"), "invalid-utf8");
        assert_eq!(name_of("NanInfinityLiteral"), "nan-infinity-literal");
        assert_eq!(name_of("BackendRejects(Go)"), "backend-rejects");
    }

    #[test]
    fn ids_are_unique_and_well_formed() {
        for (i, rule) in RULES.iter().enumerate() {
            assert!(rule.id.split_once('/').is_some(), "{} has no kind", rule.id);
            assert!(RULES[i + 1..].iter().all(|other| other.id != rule.id), "duplicate {}", rule.id);
            assert!(!rule.title.is_empty() && !rule.detail.is_empty());
        }
    }

    #[test]
    fn unknown_rules_degrade_gracefully() {
        let (severity, title) = describe("hex/brand-new");
        assert_eq!(severity, Severity::Medium);
        assert!(title.contains("hex/brand-new"));
    }
}
