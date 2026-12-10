//! github.com/compose-spec/compose-go/v2 v2.17.0 `dotenv` package: what Docker Compose reads
//! from a project `.env` or a service `env_file` (`dotenv.ParseWithLookup`), in a clean
//! environment.
//!
//! Derived from godotenv but different in many details: a UTF-8 BOM is dropped, `\r\n` is
//! not normalised, a key on its own line means "inherit from the environment", keys may
//! contain `-`, `[` and `]`, double-quoted values understand Go-style escapes, and unquoted and
//! double-quoted values go through Compose's own interpolation (`$$`, `$NAME`, `${NAME}`,
//! `${NAME:-default}`, `${NAME-default}`, `${NAME:+alt}`, `${NAME+alt}`, `${NAME:?err}`,
//! `${NAME?err}`), where an invalid or failed reference fails the whole file.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::re::{Flavor, Regex, Scratch};
use super::tables::{go_is_space, go_letter_or_number};
use super::{Budget, Loaded, MAX_EXPANSION, TOO_LARGE};

/// `template.DefaultPattern`, verbatim from compose-go v2.17.0 `template/template.go`.
pub(crate) const TEMPLATE: &str = r"\$(?i:(?P<escaped>\$)|(?P<named>[_a-z][_a-z0-9]*)|{(?:(?P<braced>[_a-z][_a-z0-9]*(?::?[-+?](.*))?)}|(?P<invalid>)))";

struct Bad;

/// compose-go's `isSpace`: a space but not a line break.
fn is_space(r: char) -> bool {
    matches!(r, '\t' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{85}' | '\u{a0}')
}

/// How deep `template.Substitute` may recurse (through a default/alternative/error argument,
/// or through the text after a reference's closing brace) before the model gives up.
/// Following the recursion level by level re-reads the rest of the value at every level, so
/// the model's time would grow with the square of the depth; real files stay in single
/// digits. A value with this many `${NAME:-...}`-style references is refused before any work.
///
/// Fewer references around a long text cost as much: every level reads the text again, and
/// holds its copy while the levels below it work. So what the nested calls read is charged
/// to the allowance that the fetched values are charged to
/// ([`MAX_EXPANSION`](super::MAX_EXPANSION)), and the model gives up in the same way when
/// it is spent.
pub(crate) const MAX_SUBSTITUTION_DEPTH: u32 = 256;

/// The error the model reports when [`MAX_SUBSTITUTION_DEPTH`] is exceeded, or when the
/// nested calls have read more text again than the allowance holds.
pub const TOO_DEEP: &str = "interpolation too deep to model: ${NAME:-...}-style references, 256 or more in one value or with more than 1 MiB of text to read again inside them (the model's time grows with their number times the length of the text)";

struct Ctx<'r> {
    re: &'r Regex,
    sc: &'r mut Scratch,
    caps: Vec<Option<usize>>,
    /// Current `substitute` recursion depth.
    depth: u32,
    /// Set when the depth limit stopped the model.
    too_deep: bool,
    /// What the references may still fetch.
    budget: &'r mut Budget,
    /// Set when the budget stopped the model.
    too_large: bool,
    /// The first error of the current `substitute` level (Go keeps the first one).
    detail: Option<Detail>,
    /// Variables looked up as plain references (`$NAME`, `${NAME}`) and not found, in order:
    /// compose-go logs "The \"NAME\" variable is not set. Defaulting to a blank string."
    unset: Vec<String>,
}

/// Why `template.Substitute` failed (the first error, as compose-go reports it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detail {
    /// `InvalidTemplateError`: a `$` that starts no valid reference, with the template text
    /// of the innermost `Substitute` call that met it.
    Invalid { template: String },
    /// `MissingRequiredError` from `${NAME:?reason}` / `${NAME?reason}`.
    MissingRequired { variable: String, reason: String },
    /// The model's own depth limit: [`MAX_SUBSTITUTION_DEPTH`] references that can recurse
    /// in one value, or more text to read again inside such references than is left of
    /// the allowance.
    TooDeep,
    /// The model's own size limit: the references fetched more variable text than the
    /// allowance of the call ([`MAX_EXPANSION`](super::MAX_EXPANSION)) or of the
    /// interpolator ([`Interpolator::with_allowance`](crate::interpolation::Interpolator::with_allowance)).
    TooLarge,
}

impl Ctx<'_> {
    /// The limit that stopped the model, if one did.
    fn limit(&self) -> Option<Detail> {
        if self.too_deep {
            Some(Detail::TooDeep)
        } else if self.too_large {
            Some(Detail::TooLarge)
        } else {
            None
        }
    }

    /// Charge a value that a reference fetched to the allowance.
    fn charge(&mut self, bytes: usize) -> Result<(), Bad> {
        if self.budget.take(bytes) {
            return Ok(());
        }
        self.too_large = true;
        self.detail = Some(Detail::TooLarge);
        Err(Bad)
    }

    /// The value of a variable for a reference, charged to the allowance.
    fn fetch(&mut self, env: Lookup<'_>, name: &str) -> Result<Option<String>, Bad> {
        let value = env(name);
        if let Some(v) = &value {
            self.charge(v.len())?;
        }
        Ok(value)
    }
}

/// A variable lookup: `Some(value)` when the variable is set.
pub(crate) type Lookup<'l> = &'l dyn Fn(&str) -> Option<String>;

type Env = BTreeMap<String, String>;

/// compose-go's `getStatementStart`. Go recurses once per comment line; this loops, so a
/// file of millions of comment lines cannot exhaust the stack.
fn get_statement_start(mut src: &str) -> &str {
    loop {
        let Some(pos) = src.find(|r: char| !go_is_space(r)) else { return "" };
        let rest = &src[pos..];
        if !rest.starts_with('#') {
            return rest;
        }
        match rest.find('\n') {
            None => return "",
            Some(nl) => src = &rest[nl..],
        }
    }
}

/// Returns (key, rest, inherited).
fn locate_key_name(src: &str) -> Result<(&str, &str, bool), Bad> {
    let mut src = src;
    // ^export\s+ (RE2 \s: [\t\n\f\r ])
    if let Some(rest) = src.strip_prefix("export") {
        if rest.starts_with(['\t', '\n', '\u{c}', '\r', ' ']) {
            src = rest.trim_start_matches(is_space);
        }
    }
    let mut key = "";
    let mut offset = 0;
    let mut inherited = false;
    let mut terminated = false;
    for (i, r) in src.char_indices() {
        if is_space(r) {
            continue;
        }
        match r {
            '=' | ':' | '\n' => {
                key = &src[..i];
                offset = i + 1;
                inherited = r == '\n';
                terminated = true;
                break;
            }
            '_' | '.' | '-' | '[' | ']' => {}
            _ => {
                if go_letter_or_number(r) {
                    continue;
                }
                return Err(Bad);
            }
        }
    }
    if src.is_empty() {
        return Err(Bad);
    }
    if !terminated {
        key = src;
        offset = src.len();
        inherited = true;
    }
    let key = key.trim_end_matches(go_is_space);
    let cutset = src[offset..].trim_start_matches(is_space);
    Ok((key, cutset, inherited))
}

/// `(\\(?:[abcfnrtv$"\\]|0\d{0,3}))` through `strconv.UnquoteChar`, `\$` -> `$$`.
fn expand_escapes(v: &str) -> String {
    let s = v.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] != b'\\' || i + 1 >= s.len() {
            out.push(s[i]);
            i += 1;
            continue;
        }
        let c = s[i + 1];
        let simple = |c: u8| match c {
            b'a' => Some(7u8),
            b'b' => Some(8),
            b'f' => Some(12),
            b'n' => Some(10),
            b'r' => Some(13),
            b't' => Some(9),
            b'v' => Some(11),
            b'"' => Some(b'"'),
            b'\\' => Some(b'\\'),
            _ => None,
        };
        match c {
            b'$' => {
                out.extend_from_slice(b"$$");
                i += 2;
            }
            b'c' => {
                // in the regex class but not a Go escape: UnquoteChar fails, kept as is
                out.extend_from_slice(b"\\c");
                i += 2;
            }
            b'0' => {
                let mut j = i + 2;
                while j < s.len() && j < i + 5 && s[j].is_ascii_digit() {
                    j += 1;
                }
                // `\0ddd` -> `\ddd`: exactly three octal digits, value <= 255
                let d = &s[i + 2..j];
                let ok = d.len() == 3 && d.iter().all(|&x| (b'0'..=b'7').contains(&x));
                let val =
                    if ok { (d[0] - b'0') as u32 * 64 + (d[1] - b'0') as u32 * 8 + (d[2] - b'0') as u32 } else { 256 };
                if val <= 255 {
                    let ch = char::from_u32(val).unwrap();
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                } else {
                    // expandEscapes has already rewritten the match to `\ddd` when
                    // UnquoteChar fails, and returns the rewritten text: the `0` is lost.
                    out.push(b'\\');
                    out.extend_from_slice(d);
                }
                i = j;
            }
            _ => match simple(c) {
                Some(b) => {
                    out.push(b);
                    i += 2;
                }
                None => {
                    out.push(b'\\');
                    i += 1;
                }
            },
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Clone, Copy, PartialEq)]
enum Sep {
    ReqEmptyOrUnset,
    ReqUnset,
    DefEmptyOrUnset,
    DefUnset,
    AltNotEmpty,
    AltSet,
}

impl Sep {
    fn text(self) -> &'static str {
        match self {
            Sep::ReqEmptyOrUnset => ":?",
            Sep::ReqUnset => "?",
            Sep::DefEmptyOrUnset => ":-",
            Sep::DefUnset => "-",
            Sep::AltNotEmpty => ":+",
            Sep::AltSet => "+",
        }
    }
}

/// `getSubstitutionFunctionForTemplate`: the separator that occurs first in the matched text.
/// (When none occurs the choice does not matter: every function then reports "not applied".)
fn first_sep(t: &str) -> Sep {
    let all = [Sep::ReqEmptyOrUnset, Sep::ReqUnset, Sep::DefEmptyOrUnset, Sep::DefUnset, Sep::AltNotEmpty, Sep::AltSet];
    let mut best = Sep::ReqEmptyOrUnset;
    let mut best_i = usize::MAX;
    for s in all {
        if let Some(i) = t.find(s.text()) {
            if i < best_i {
                best_i = i;
                best = s;
            }
        }
    }
    best
}

fn first_brace_closing_index(s: &[u8]) -> Option<usize> {
    let mut open = 0i32;
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'}' {
            open -= 1;
            if open == 0 {
                return Some(i);
            }
        }
        if s[i] == b'{' {
            open += 1;
            i += 1;
        }
        i += 1;
    }
    None
}

fn partition<'a>(s: &'a str, sep: &str) -> (&'a str, &'a str) {
    match s.find(sep) {
        Some(i) => (&s[..i], &s[i + sep.len()..]),
        None => (s, ""),
    }
}

/// References that can make `template.Substitute` recurse: `${NAME` followed by `:-`, `-`,
/// `:+`, `+`, `:?` or `?`. Every recursive call works on text after one of them, so the
/// recursion is never deeper than this count plus one.
fn recursing_references(template: &str) -> usize {
    let b = template.as_bytes();
    let mut n = 0;
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == b'$' && b[i + 1] == b'{' {
            let mut j = i + 2;
            if j < b.len() && (b[j] == b'_' || b[j].is_ascii_alphabetic()) {
                j += 1;
                while j < b.len() && (b[j] == b'_' || b[j].is_ascii_alphanumeric()) {
                    j += 1;
                }
                if j < b.len() && b[j] == b':' {
                    j += 1;
                }
                if j < b.len() && matches!(b[j], b'-' | b'+' | b'?') {
                    n += 1;
                }
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    n
}

/// `template.Substitute`: Ok(result) or Err for an invalid template or a failed `?` check.
fn substitute(ctx: &mut Ctx<'_>, template: &str, env: Lookup<'_>) -> Result<String, Bad> {
    // A value with fewer recursing references than the limit cannot reach it; one with
    // more is refused up front, before re-scanning level by level (each level re-reads the
    // rest of the value) costs seconds on a megabyte line.
    if ctx.depth == 0 && recursing_references(template) >= MAX_SUBSTITUTION_DEPTH as usize {
        ctx.too_deep = true;
        ctx.detail = Some(Detail::TooDeep);
        return Err(Bad);
    }
    if ctx.depth >= MAX_SUBSTITUTION_DEPTH {
        ctx.too_deep = true;
        ctx.detail = Some(Detail::TooDeep);
        return Err(Bad);
    }
    // A nested call reads text that the level above it has read, and that level keeps its
    // own copy until the call returns: 255 references around a megabyte were 8 seconds and
    // 4 GB. What is read again is charged like a value that is fetched.
    if ctx.depth > 0 && !ctx.budget.take(template.len()) {
        ctx.too_deep = true;
        ctx.detail = Some(Detail::TooDeep);
        return Err(Bad);
    }
    ctx.depth += 1;
    let r = substitute_at_depth(ctx, template, env);
    ctx.depth -= 1;
    r
}

fn substitute_at_depth(ctx: &mut Ctx<'_>, template: &str, env: Lookup<'_>) -> Result<String, Bad> {
    let t: Vec<char> = template.chars().collect();
    // char index -> byte offset
    let mut off = Vec::with_capacity(t.len() + 1);
    let mut b = 0;
    for c in &t {
        off.push(b);
        b += c.len_utf8();
    }
    off.push(b);
    let mut out = String::new();
    let mut err = false;
    let mut first: Option<Detail> = None;
    let mut last = 0;
    let mut pos = 0;
    while pos <= t.len() {
        let mut caps = core::mem::take(&mut ctx.caps);
        let found = ctx.re.find_from(&t, pos, &mut caps, ctx.sc);
        if !found {
            ctx.caps = caps;
            break;
        }
        let (a, e) = (caps[0].unwrap(), caps[1].unwrap());
        ctx.caps = caps;
        out.push_str(&template[off[last]..off[a]]);
        match replacement(ctx, &template[off[a]..off[e]], env) {
            Ok(r) => out.push_str(&r),
            Err(Bad) => {
                let mut d = ctx.detail.take();
                // only the first error is kept: fill in the template once, not for every
                // later error of a long value
                if !err {
                    if let Some(Detail::Invalid { template: t }) = &mut d {
                        if t.is_empty() {
                            *t = String::from(template);
                        }
                    }
                    first = d;
                }
                err = true;
                if ctx.too_deep || ctx.too_large {
                    break;
                }
            }
        }
        last = e;
        pos = e;
    }
    out.push_str(&template[off[last]..]);
    if err {
        ctx.detail = ctx.limit().or(first);
        Err(Bad)
    } else {
        Ok(out)
    }
}

/// `DefaultReplacementAppliedFunc` for one matched substring.
fn replacement(ctx: &mut Ctx<'_>, substring: &str, env: Lookup<'_>) -> Result<String, Bad> {
    let sep = first_sep(substring);
    let (substring, rest) = match first_brace_closing_index(substring.as_bytes()) {
        Some(i) => (&substring[..=i], &substring[i + 1..]),
        None => (substring, ""),
    };
    let t: Vec<char> = substring.chars().collect();
    let mut caps = core::mem::take(&mut ctx.caps);
    let found = ctx.re.find_from(&t, 0, &mut caps, ctx.sc);
    let group = |k: usize| -> String {
        match (caps[2 * k], caps[2 * k + 1]) {
            (Some(a), Some(b)) if found => t[a..b].iter().collect(),
            _ => String::new(),
        }
    };
    // groups: 1 escaped, 2 named, 3 braced, 4 the (.*) inside braced, 5 invalid
    let escaped = group(1);
    let named = group(2);
    let braced_group = group(3);
    ctx.caps = caps;
    if !escaped.is_empty() {
        return Ok(escaped);
    }
    let (substitution, braced) = if !named.is_empty() { (named, false) } else { (braced_group, true) };
    if substitution.is_empty() {
        ctx.detail = Some(Detail::Invalid { template: String::new() });
        return Err(Bad);
    }
    if braced {
        let sub = substitution.as_str();
        let applied: Option<String> = if sub.contains(sep.text()) {
            let (name, arg) = partition(sub, sep.text());
            let value = ctx.fetch(env, name)?;
            Some(match sep {
                Sep::DefEmptyOrUnset | Sep::DefUnset => {
                    let use_default = match &value {
                        None => true,
                        Some(v) => sep == Sep::DefEmptyOrUnset && v.is_empty(),
                    };
                    if use_default { substitute(ctx, arg, env)? } else { value.unwrap() }
                }
                Sep::AltNotEmpty | Sep::AltSet => {
                    let use_alt = match &value {
                        None => false,
                        Some(v) => sep == Sep::AltSet || !v.is_empty(),
                    };
                    if use_alt { substitute(ctx, arg, env)? } else { value.unwrap_or_default() }
                }
                Sep::ReqEmptyOrUnset | Sep::ReqUnset => {
                    let ok = match &value {
                        None => false,
                        Some(v) => sep == Sep::ReqUnset || !v.is_empty(),
                    };
                    if !ok {
                        let reason = substitute(ctx, arg, env)?;
                        ctx.detail = Some(Detail::MissingRequired { variable: String::from(name), reason });
                        return Err(Bad);
                    }
                    value.unwrap()
                }
            })
        } else {
            None
        };
        if let Some(v) = applied {
            let nested = substitute(ctx, rest, env)?;
            let mut r = v;
            r.push_str(&nested);
            return Ok(r);
        }
    }
    match ctx.fetch(env, &substitution)? {
        Some(v) => Ok(v),
        None => {
            ctx.unset.push(substitution);
            Ok(String::new())
        }
    }
}

fn extract_var_value<'a>(ctx: &mut Ctx<'_>, src: &'a str, env: Lookup<'_>) -> Result<(String, &'a str), Bad> {
    let quote = match src.as_bytes().first() {
        Some(&q @ (b'"' | b'\'')) => q,
        _ => {
            let (value, rest) = match src.find('\n') {
                Some(i) => (&src[..i], &src[i + 1..]),
                None => (src, ""),
            };
            let value = match value.find(" #") {
                Some(i) => &value[..i],
                None => value,
            };
            let value = value.trim_end_matches(go_is_space);
            return Ok((substitute(ctx, value, env)?, rest));
        }
    };
    let s = src.as_bytes();
    let mut prev_escape = false;
    let mut chars: Vec<u8> = Vec::new();
    for i in 1..s.len() {
        let c = s[i];
        if c != quote {
            if !prev_escape && c == b'\\' {
                prev_escape = true;
                continue;
            }
            if prev_escape {
                prev_escape = false;
                chars.push(b'\\');
            }
            chars.push(c);
            continue;
        }
        if prev_escape {
            prev_escape = false;
            chars.push(c);
            continue;
        }
        let mut value = String::from_utf8_lossy(&chars).into_owned();
        if quote == b'"' {
            value = substitute(ctx, &expand_escapes(&value), env)?;
        }
        return Ok((value, &src[i + 1..]));
    }
    Err(Bad)
}

fn parse(ctx: &mut Ctx<'_>, src: &str, lookup: Lookup<'_>) -> Result<Env, Bad> {
    parse_into(ctx, src, lookup, Env::new(), false)
}

/// `parser.parse(src, out, lookupFn)` writing into `out`: a key alone on its line takes the
/// value of `lookup` (then of `out` when `inherit_out`), and `$` references look in `lookup`
/// first, then in `out` as it is so far.
fn parse_into(ctx: &mut Ctx<'_>, src: &str, lookup: Lookup<'_>, mut out: Env, inherit_out: bool) -> Result<Env, Bad> {
    let mut cutset = src;
    loop {
        cutset = get_statement_start(cutset);
        if cutset.is_empty() {
            break;
        }
        let (key, left, inherited) = locate_key_name(cutset)?;
        if key.is_empty() || key.contains(' ') {
            return Err(Bad);
        }
        if inherited {
            // lookupFn: in a clean environment it finds nothing and the key stays unset
            let v = match lookup(key) {
                Some(v) => Some(v),
                None if inherit_out => out.get(key).cloned(),
                None => None,
            };
            if let Some(v) = v {
                // a key alone on its line copies a value too
                ctx.charge(v.len())?;
                out.insert(String::from(key), v);
            }
            cutset = left;
            continue;
        }
        let key = String::from(key);
        // expandVariables: lookupFn first, then the variables read so far
        let (value, left) = {
            let file = &out;
            let both = |n: &str| lookup(n).or_else(|| file.get(n).cloned());
            extract_var_value(ctx, left, &both)?
        };
        out.insert(key, value);
        cutset = left;
    }
    Ok(out)
}

pub(crate) fn compile() -> Regex {
    Regex::new(TEMPLATE, Flavor::Go)
}

impl<'r> Ctx<'r> {
    fn new(re: &'r Regex, sc: &'r mut Scratch, budget: &'r mut Budget) -> Ctx<'r> {
        let caps = vec![None; re.slots()];
        Ctx { re, sc, caps, depth: 0, too_deep: false, budget, too_large: false, detail: None, unset: Vec::new() }
    }
}

pub(super) fn load(re: &Regex, sc: &mut Scratch, text: &str) -> Loaded {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut budget = Budget::new(MAX_EXPANSION);
    let mut ctx = Ctx::new(re, sc, &mut budget);
    match parse(&mut ctx, text, &|_| None) {
        Ok(vars) => Loaded { vars, error: None },
        Err(Bad) if ctx.too_deep => Loaded { vars: BTreeMap::new(), error: Some(TOO_DEEP) },
        Err(Bad) if ctx.too_large => Loaded { vars: BTreeMap::new(), error: Some(TOO_LARGE) },
        Err(Bad) => Loaded { vars: BTreeMap::new(), error: Some("parse error") },
    }
}

/// `template.Substitute` with a lookup: the result or the first error, and the variables
/// compose-go warns about as unset.
pub(crate) fn substitute_with(
    re: &Regex,
    sc: &mut Scratch,
    budget: &mut Budget,
    template: &str,
    lookup: Lookup<'_>,
) -> (Result<String, Detail>, Vec<String>) {
    let mut ctx = Ctx::new(re, sc, budget);
    let r = substitute(&mut ctx, template, lookup);
    let unset = core::mem::take(&mut ctx.unset);
    match r {
        Ok(v) => (Ok(v), unset),
        Err(Bad) => (Err(ctx.detail.take().unwrap_or(Detail::Invalid { template: String::from(template) })), unset),
    }
}

/// `dotenv.ParseWithLookup` (a UTF-8 BOM dropped first): the variables, or why parsing
/// failed, and the unset variables compose-go warns about.
pub(crate) fn parse_with(
    re: &Regex,
    sc: &mut Scratch,
    budget: &mut Budget,
    text: &str,
    lookup: Lookup<'_>,
) -> (Result<Env, Option<Detail>>, Vec<String>) {
    parse_into_with(re, sc, budget, text, lookup, Env::new(), false)
}

/// [`parse_with`] writing over `vars` (see [`parse_into`]).
pub(crate) fn parse_into_with(
    re: &Regex,
    sc: &mut Scratch,
    budget: &mut Budget,
    text: &str,
    lookup: Lookup<'_>,
    vars: Env,
    inherit_out: bool,
) -> (Result<Env, Option<Detail>>, Vec<String>) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut ctx = Ctx::new(re, sc, budget);
    let r = parse_into(&mut ctx, text, lookup, vars, inherit_out);
    let unset = core::mem::take(&mut ctx.unset);
    match r {
        Ok(v) => (Ok(v), unset),
        Err(Bad) => (Err(ctx.detail.take()), unset),
    }
}
