# Length and cutting in each language

What each language's usual calls count, what the usual cut does to text, and a cut that
stays between grapheme clusters, for the [text-length-limits](../SKILL.md) procedure. Every
call below was run on the same text, `👍🏽한글é` written with a combining accent (4 grapheme
clusters, 6 code points, 8 UTF-16 units, 17 UTF-8 bytes), in Python 3.13, Node.js 22.23,
OpenJDK 21, Go 1.24, Ruby 3.3, PHP 8.3, Perl 5.38 and Rust 1.97
([units.LOG.txt](https://github.com/Perdume/proofworks/blob/main/research/text-length-limits/units.LOG.txt)).

## Counting

| Language | UTF-8 bytes | UTF-16 units | Code points | Grapheme clusters |
|---|---|---|---|---|
| JavaScript | `new TextEncoder().encode(s).length`, Node `Buffer.byteLength(s)` | `s.length` | `[...s].length` | `[...new Intl.Segmenter().segment(s)].length` |
| Python | `len(s.encode())` | `len(s.encode("utf-16-le")) // 2` | `len(s)` | none in the standard library; `len(regex.findall(r"\X", s))` with the `regex` package |
| Java, Kotlin | `s.getBytes(UTF_8).length` | `s.length()` | `s.codePointCount(0, s.length())` | `BreakIterator.getCharacterInstance()` (Unicode 15.0 in Java 21) |
| Go | `len(s)` | `len(utf16.Encode([]rune(s)))` | `utf8.RuneCountInString(s)` | none in the standard library; `uniseg.GraphemeClusterCount(s)` (`github.com/rivo/uniseg`) |
| Rust | `s.len()` | `s.encode_utf16().count()` | `s.chars().count()` | `textmeasure::grapheme_count(s)` or `unicode-segmentation` |
| Ruby | `s.bytesize` | `s.encode("UTF-16LE").bytesize / 2` | `s.length` | `s.grapheme_clusters.length` |
| PHP | `strlen($s)` | `strlen(mb_convert_encoding($s, 'UTF-16LE', 'UTF-8')) / 2` | `mb_strlen($s)` | `grapheme_strlen($s)` (intl) |
| Perl (decoded text) | `length(Encode::encode('UTF-8', $s))` | `length(Encode::encode('UTF-16LE', $s)) / 2` | `length($s)` | `my $n = () = $s =~ /\X/g` |
| C#, .NET | `Encoding.UTF8.GetByteCount(s)` | `s.Length` | `s.EnumerateRunes().Count()` | `new StringInfo(s).LengthInTextElements` (UAX #29 since .NET 5) |
| Swift | `s.utf8.count` | `s.utf16.count` | `s.unicodeScalars.count` | `s.count` |

C# and Swift were not run here; their rows follow the vendors' documentation
([.NET 5 change](https://learn.microsoft.com/en-us/dotnet/core/compatibility/globalization/5.0/uax29-compliant-grapheme-enumeration),
[Swift book](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/stringsandcharacters/#Counting-Characters)).
For a quick count, prefer `proofkit textmeasure TEXT`, which gives all of them at once.

## What the usual cut does

Each cut asked for the first 3 to 6 units of `👍🏽한글é`:

| Call | Result |
|---|---|
| JavaScript `s.slice(0, 3)`, Java `s.substring(0, 3)` | `👍` + half of the skin tone (a lone surrogate): `isWellFormed()` is false, and Java's UTF-8 encoder writes it as `?` |
| Go `s[:6]`, PHP `substr($s, 0, 6)`, Ruby `s.byteslice(0, 6)` | invalid UTF-8 (`"👍\xf0\x9f"`) |
| Rust `&s[..6]` | panics (not a char boundary); `s.get(..6)` is `None` |
| Python `s[:5]`, Ruby `s[0, 5]`, PHP `mb_substr($s, 0, 5)`, Go `string([]rune(s)[:5])`, Rust `s.chars().take(5)`, JavaScript `[...s].slice(0, 5)` | valid text that silently drops the accent: `👍🏽한글e` |
| Python `s[:1]` | `👍` without its skin tone |
| `proofkit textmeasure fit`, the functions below | `👍🏽한` (5 UTF-16 units), `👍🏽한글` (5 code points), `👍🏽한글é` (5 clusters) |

## Cut between grapheme clusters

Each function returns the longest start of `text` at most `max` long in a unit you choose,
cut between grapheme clusters, and stops at the first cluster that does not fit. They were
compared with `proofkit textmeasure fit` on 2,788 cuts (17 texts, 4 units, every limit 0 to 40):
JavaScript, Python and PHP gave the same cut every time; Java and Go differed only on texts
with the Devanagari conjunct `क्षि`, which their Unicode 15.0 data splits in two
([cut.LOG.txt](https://github.com/Perdume/proofworks/blob/main/research/text-length-limits/cut.LOG.txt)).

Additive units only (bytes, UTF-16 units, code points, clusters, CP949 bytes). For X use
`proofkit textmeasure fit --unit x` (a URL weighs 23 once it is complete); for SMS use `--unit sms`.

JavaScript (`Intl.Segmenter`, in browsers and Node.js 16+; the Unicode version is the
engine's ICU):

```js
// unitLength measures one cluster: (s) => s.length for UTF-16 units (JavaScript
// .length, HTML maxlength), (s) => [...s].length for code points,
// (s) => new TextEncoder().encode(s).length for UTF-8 bytes, () => 1 for clusters.
function cut(text, max, unitLength = (s) => s.length) {
  let used = 0, end = 0;
  for (const { segment, index } of new Intl.Segmenter().segment(text)) {
    const n = unitLength(segment);
    if (used + n > max) break;
    used += n;
    end = index + segment.length;
  }
  return text.slice(0, end);
}
```

Python (the [`regex`](https://pypi.org/project/regex/) package; 2026.12.8 implements Unicode
18.0):

```python
import regex  # pip install regex: the standard library has no grapheme clusters


def cut(text, limit, unit_length=len):
    """The longest start of text at most limit long, cut between grapheme clusters.

    unit_length measures one cluster: len for code points (Python len, PostgreSQL,
    MySQL VARCHAR), lambda s: len(s.encode()) for UTF-8 bytes,
    lambda s: len(s.encode("utf-16-le")) // 2 for UTF-16 units, lambda s: 1 for clusters,
    lambda s: len(s.encode("cp949")) for CP949 bytes (raises on a character CP949 lacks).
    """
    used = end = 0
    for m in regex.finditer(r"\X", text):
        n = unit_length(m.group())
        if used + n > limit:
            break
        used, end = used + n, m.end()
    return text[:end]
```

Java (`BreakIterator`; Unicode 15.0 in Java 21):

```java
/** unitLength measures one cluster: String::length for UTF-16 units,
 *  s -> s.codePointCount(0, s.length()) for code points,
 *  s -> s.getBytes(UTF_8).length for UTF-8 bytes, s -> 1 for clusters. */
static String cut(String text, int max, ToIntFunction<String> unitLength) {
    BreakIterator b = BreakIterator.getCharacterInstance();
    b.setText(text);
    int used = 0, end = 0;
    for (int start = b.first(), next = b.next(); next != BreakIterator.DONE; start = next, next = b.next()) {
        int n = unitLength.applyAsInt(text.substring(start, next));
        if (used + n > max) break;
        used += n;
        end = next;
    }
    return text.substring(0, end);
}
```

Go ([`github.com/rivo/uniseg`](https://github.com/rivo/uniseg) v0.4.7, Unicode 15.0):

```go
// unitLength measures one cluster: func(s string) int { return len(s) } for UTF-8
// bytes, utf8.RuneCountInString for code points,
// func(s string) int { return len(utf16.Encode([]rune(s))) } for UTF-16 units.
func cut(text string, max int, unitLength func(string) int) string {
	used, end := 0, 0
	state := -1
	rest := text
	for len(rest) > 0 {
		var cluster string
		cluster, rest, _, state = uniseg.FirstGraphemeClusterInString(rest, state)
		n := unitLength(cluster)
		if used+n > max {
			break
		}
		used += n
		end += len(cluster)
	}
	return text[:end]
}
```

PHP (intl extension; the Unicode version is the system ICU's, 15.1 with ICU 74):

```php
// $unitLength measures one cluster: 'strlen' for UTF-8 bytes, 'mb_strlen' for code
// points, fn($s) => strlen(mb_convert_encoding($s, 'UTF-16LE', 'UTF-8')) / 2 for UTF-16 units.
function cut(string $text, int $max, ?callable $unitLength = null): string {
    $unitLength ??= 'mb_strlen';
    $used = 0; $end = 0; $offset = 0;
    while ($offset < strlen($text)) {
        $cluster = grapheme_extract($text, 1, GRAPHEME_EXTR_COUNT, $offset, $next);
        if ($cluster === false || $cluster === '') break;
        $n = $unitLength($cluster);
        if ($used + $n > $max) break;
        $used += $n; $end = $next; $offset = $next;
    }
    return substr($text, 0, $end);
}
```

Rust (the [textmeasure](https://github.com/Perdume/proofworks/tree/main/crates/textmeasure)
library, no dependencies, `no_std`; every unit including X, SMS, CP949 and database
columns):

```rust
use textmeasure::{fit, Options, Unit};

let title = "가나다👍🏽라";
let f = fit(title, Unit::Utf16, 5, &Options::default());
assert_eq!(&title[..f.end], "가나다"); // f.complete is false: it had to cut
```

```toml
[dependencies]
proofkit textmeasure = { git = "https://github.com/Perdume/proofworks" }
```

## Grapheme APIs and Unicode versions

Measured on the official `GraphemeBreakTest.txt` files and on 15,000 strings aimed at the
rare rules ([graphemes.LOG.txt](https://github.com/Perdume/proofworks/blob/main/research/text-length-limits/graphemes.LOG.txt)):

| API | Unicode 17.0 test (766) | Unicode 18.0 test (853) |
|---|---|---|
| textmeasure 0.1.0, Node.js 22 `Intl.Segmenter` (ICU 78.3) | 766 | 843 |
| Python `regex` 2026.12.8, Rust `unicode-segmentation` 1.14.0 | 762 | 853 |
| PHP 8.3 intl (ICU 74.2) | 756 | 834 |
| Java 21 `BreakIterator` and `\X`, Ruby 3.3, Perl 5.38, Go `uniseg` 0.4.7, Python `grapheme` 0.6.0 | 749 | 827 |

All of them agree on accents, skin tones, ZWJ families, flags, tag flags, VS16, keycaps,
Emoji 15.1 and 16.0, Hangul jamo, Thai and CRLF. The differences are Indic conjuncts
(Unicode 15.1 and 18.0 changed those rules) and a few rare scripts. Say which version a
count of Indic text used.
