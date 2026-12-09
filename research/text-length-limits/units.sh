#!/usr/bin/env bash
# How each language's usual calls count and cut the same text.
# Text: U+1F44D U+1F3FD (thumbs up, skin tone) 한글 e U+0301 (e + combining acute):
# 4 grapheme clusters, 6 code points, 8 UTF-16 code units, 17 UTF-8 bytes.
# Usage, from the repository root after `cargo build --release -p textmeasure`:
#   PATH=$PWD/target/release:$PATH bash research/text-length-limits/units.sh
set -u
export LC_ALL=C.UTF-8
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT; cd "$W" || exit 2
T=$(printf '\U1F44D\U1F3FD한글é')
export T
run() { printf '\n## %s\n$ %s\n' "$1" "$2"; bash -c "$2" 2>&1; }

run "textmeasure: every unit" 'textmeasure "$T"'
run "textmeasure fit: the longest start within 5 of each unit, cut between clusters" \
  'for u in utf8 utf16 code_points graphemes; do printf "%-12s " $u; textmeasure fit --unit $u --max 5 "$T"; done'

run "Python: len = code points; slicing cuts code points" \
  "python3 -c 'import os; t = os.environ[\"T\"]; print(len(t), len(t.encode()), len(t.encode(\"utf-16-le\")) // 2); print(ascii(t[:5]), ascii(t[:1]))'"

run "Node.js: .length = UTF-16 units; slice cuts UTF-16 units (a lone surrogate); Intl.Segmenter = clusters" \
  "node -e 'const t = process.env.T; const g = [...new Intl.Segmenter().segment(t)].map(s => s.segment);
console.log(t.length, [...t].length, Buffer.byteLength(t), new TextEncoder().encode(t).length, g.length);
console.log(JSON.stringify(t.slice(0, 3)), t.slice(0, 3).isWellFormed(), JSON.stringify([...t].slice(0, 5).join(\"\")));
let out = \"\"; for (const s of g) { if ((out + s).length > 5) break; out += s; } console.log(JSON.stringify(out));'"

cat > Units.java <<'J'
import java.nio.charset.StandardCharsets; import java.text.BreakIterator;
public class Units { public static void main(String[] a) {
  String t = System.getenv("T");
  BreakIterator b = BreakIterator.getCharacterInstance(); b.setText(t); int n = 0; while (b.next() != BreakIterator.DONE) n++;
  System.out.println(t.length() + " " + t.codePointCount(0, t.length()) + " " + t.getBytes(StandardCharsets.UTF_8).length + " " + n);
  String cut = t.substring(0, 3);
  System.out.println(cut.codePoints().mapToObj(c -> String.format("U+%04X", c)).toList() + " -> UTF-8 bytes " + java.util.Arrays.toString(cut.getBytes(StandardCharsets.UTF_8)));
  b.setText(t); int end = 0; for (int e = b.next(); e != BreakIterator.DONE && e <= 5; e = b.next()) end = e;
  System.out.println(t.substring(0, end)); } }
J
run "Java 21: length() = UTF-16 units; substring cuts UTF-16 units (lone surrogate becomes ? in UTF-8); BreakIterator = clusters (Unicode 15.0)" \
  "env -u JAVA_TOOL_OPTIONS -u _JAVA_OPTIONS java Units.java"

cat > units.go <<'G'
package main

import (
	"fmt"
	"os"
	"unicode/utf16"
	"unicode/utf8"
)

func main() {
	t := os.Getenv("T")
	fmt.Println(len(t), utf8.RuneCountInString(t), len(utf16.Encode([]rune(t))))
	cut := t[:6]
	fmt.Printf("%q valid=%v\n", cut, utf8.ValidString(cut))
	r := []rune(t)
	fmt.Printf("%q\n", string(r[:5]))
}
G
run "Go: len = UTF-8 bytes; s[:n] cuts bytes (invalid UTF-8); []rune cuts code points; no grapheme API in the standard library" \
  "go run units.go"

run "Ruby: length = code points; bytesize = UTF-8; grapheme_clusters (Unicode 15.0)" \
  "ruby -e 't = ENV[\"T\"].dup.force_encoding(\"UTF-8\"); p [t.length, t.bytesize, t.encode(\"UTF-16LE\").bytesize / 2, t.grapheme_clusters.length]; p t[0, 5]; p t.byteslice(0, 6).valid_encoding?'"

run "PHP 8.3: strlen = bytes, mb_strlen = code points, grapheme_strlen = clusters (intl); substr cuts bytes, mb_substr code points, grapheme_substr clusters" \
  "php -r '\$t = getenv(\"T\"); echo strlen(\$t), \" \", mb_strlen(\$t), \" \", strlen(mb_convert_encoding(\$t, \"UTF-16LE\", \"UTF-8\")) / 2, \" \", grapheme_strlen(\$t), \"\n\"; var_dump(mb_check_encoding(substr(\$t, 0, 6), \"UTF-8\"), mb_substr(\$t, 0, 5), grapheme_substr(\$t, 0, 3));'"

run "Perl: length = code points (after decoding); \\X = clusters" \
  "perl -CSA -Mutf8 -e 'my \$t = \$ENV{T}; utf8::decode(\$t); my @g = \$t =~ /(\\X)/g; print length(\$t), \" \", scalar(@g), \"\n\";'"

cat > units.rs <<'R'
fn main() {
    let t = std::env::var("T").unwrap();
    println!("{} {} {}", t.len(), t.chars().count(), t.encode_utf16().count());
    println!("{} {}", t.is_char_boundary(6), t.get(..6).is_none());
    let r = std::panic::catch_unwind(|| { let t = std::env::var("T").unwrap(); t[..6].to_string() });
    println!("t[..6] panics: {}", r.is_err());
    println!("{:?}", t.chars().take(5).collect::<String>());
}
R
run "Rust: len = UTF-8 bytes; &s[..n] panics off a char boundary; chars().take(n) cuts code points" \
  "rustc -O -o units_rs units.rs 2>&1 && ./units_rs 2>/dev/null"

run "versions" "python3 --version; node --version; env -u JAVA_TOOL_OPTIONS -u _JAVA_OPTIONS java -version 2>&1 | head -1; go version; ruby --version; php --version | head -1; perl -e 'printf qq{perl %vd\n}, \$^V'; rustc --version; textmeasure --version"
