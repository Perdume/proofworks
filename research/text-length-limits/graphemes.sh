#!/usr/bin/env bash
# Grapheme clusters as each language's usual API splits them, against Unicode 17.0
# (textmeasure = Node 22 Intl.Segmenter / ICU 78, recorded in crates/textmeasure/tests/data).
# Usage, from the repository root: bash research/text-length-limits/graphemes.sh
# Needs: python3 (+ pip: regex, grapheme), node 22, java 21, ruby, perl, php-intl, go, cargo.
set -u
ROOT=$PWD; HERE=$ROOT/research/text-length-limits; SEG=$HERE/seg
CORPUS=$ROOT/crates/textmeasure/tests/data/corpus.txt; REF=$ROOT/crates/textmeasure/tests/data/icu_graphemes.txt
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
python3 -m venv "$W/venv" && "$W/venv/bin/pip" -q install 'regex==2026.12.8' 'grapheme==0.6.0' >/dev/null
( cd "$W" && mkdir go && cp "$SEG/seg_uniseg.go" go/main.go && cd go && go mod init probe >/dev/null 2>&1 \
  && go get github.com/rivo/uniseg@v0.4.7 >/dev/null 2>&1 && go build -o "$W/uniseg" . )
mkdir -p "$W/rs/src" && cp "$SEG/seg_unicode_segmentation.rs" "$W/rs/src/main.rs"
printf '[package]\nname = "segprobe"\nversion = "0.0.0"\nedition = "2021"\n[dependencies]\nunicode-segmentation = "=1.14.0"\n[workspace]\n' > "$W/rs/Cargo.toml"
( cd "$W/rs" && cargo build -q --release ) && cp "$W/rs/target/release/segprobe" "$W/unicode-segmentation"
cp "$SEG/Seg.java" "$W/" && ( cd "$W" && env -u JAVA_TOOL_OPTIONS -u _JAVA_OPTIONS javac -d . Seg.java )
java_() { env -u JAVA_TOOL_OPTIONS -u _JAVA_OPTIONS java -cp "$W" Seg "$@"; }

declare -A RUN=(
  [node]="node $ROOT/research/textmeasure/oracle/segment.js"
  [py-regex]="$W/venv/bin/python3 -I $SEG/seg_regex.py"
  [py-grapheme]="$W/venv/bin/python3 -I $SEG/seg_grapheme.py"
  [java-bi]="java_ bi"
  [java-regex]="java_ x"
  [ruby]="ruby $SEG/seg.rb"
  [perl]="perl $SEG/seg.pl"
  [php-intl]="php $SEG/seg.php"
  [go-uniseg]="$W/uniseg"
  [rust-useg]="$W/unicode-segmentation"
)
ORDER="node py-regex py-grapheme java-bi java-regex ruby perl php-intl go-uniseg rust-useg"

echo "# versions"
node -e 'console.log(`node ${process.version}: ICU ${process.versions.icu}, Unicode ${process.versions.unicode}`)'
"$W/venv/bin/python3" -c 'import sys, unicodedata, regex; print("python", sys.version.split()[0], "unicodedata", unicodedata.unidata_version, "regex", regex.__version__, "grapheme 0.6.0 (Unicode 13.0 data)")'
env -u JAVA_TOOL_OPTIONS -u _JAVA_OPTIONS java -version 2>&1 | head -1
ruby -e 'puts "ruby #{RUBY_VERSION}: Unicode #{RbConfig::CONFIG["UNICODE_VERSION"]}, emoji #{RbConfig::CONFIG["UNICODE_EMOJI_VERSION"]}"'
perl -MUnicode::UCD -e 'printf "perl %vd: Unicode %s\n", $^V, Unicode::UCD::UnicodeVersion()'
php -r 'echo "php ", PHP_VERSION, ": intl ICU ", INTL_ICU_VERSION, ", Unicode ", implode(".", IntlChar::getUnicodeVersion()), "\n";'
echo "go $(go env GOVERSION): rivo/uniseg v0.4.7"
echo "rust $(rustc --version | cut -d' ' -f2): unicode-segmentation 1.14.0"

echo; echo "# texts people type (clusters per text; reference = Unicode 17.0)"
grep -v '^#' "$HERE/samples.txt" | cut -f1 > "$W/samples.hex"
node "$ROOT/research/textmeasure/oracle/segment.js" < "$W/samples.hex" > "$W/samples.ref"
printf '%-12s' text; for n in $ORDER; do printf ' %-11s' "$n"; done; echo
i=0
while IFS=$'\t' read -r hex label; do
  case $hex in \#*) continue;; esac
  i=$((i+1)); want=$(sed -n "${i}p" "$W/samples.ref" | wc -w)
  printf '%-12s' "$want"
  for n in $ORDER; do
    got=$(printf '%s\n' "$hex" | eval "${RUN[$n]}" | wc -w)
    if [ "$got" = "$want" ]; then printf ' %-11s' ok; else printf ' %-11s' "$got"; fi
  done
  printf '  %s\n' "$label"
done < "$HERE/samples.txt"

echo; echo "# official GraphemeBreakTest.txt: cases split exactly as the file says"
U18_SHA=b0cf047ee94485bbdc846de2b902f5f8a815f6b674f9d04223cddadd91c9df31
curl -fsS -o "$W/gbt18.txt" https://www.unicode.org/Public/18.0.0/ucd/auxiliary/GraphemeBreakTest.txt \
  && echo "$U18_SHA  $W/gbt18.txt" | sha256sum -c --quiet || { echo "could not fetch the pinned Unicode 18.0.0 test file"; exit 1; }
cp "$ROOT/crates/textmeasure/tests/data/GraphemeBreakTest.txt" "$W/gbt17.txt"
python3 -I "$HERE/gbt.py" "$W/gbt17.txt" "$W/gbt17.hex" "$W/gbt17.ref"
python3 -I "$HERE/gbt.py" "$W/gbt18.txt" "$W/gbt18.hex" "$W/gbt18.ref"
printf '%-12s %-18s %s\n' implementation "Unicode 17.0 (766)" "Unicode 18.0 (853)"
for n in textmeasure $ORDER; do
  printf '%-12s' "$n"
  for v in 17 18; do
    if [ "$n" = textmeasure ]; then
      r=$(textmeasure conformance "$W/gbt$v.txt" 2>/dev/null | tail -1)
      printf ' %-18s' "$(printf '%s' "$r" | grep -o '[0-9]*/[0-9]*' | sed 's,/, of ,')"
      continue
    fi
    eval "${RUN[$n]}" < "$W/gbt$v.hex" > "$W/gbt$v.$n" 2>/dev/null
    d=$(python3 -I "$HERE/compare.py" "$W/gbt$v.ref" "$W/gbt$v.$n" "$W/gbt$v.hex" "$n" | sed -n 's/.*: \([0-9]*\) of \([0-9]*\) differ/\1 \2/p')
    set -- $d; printf ' %-18s' "$(( $2 - $1 )) of $2"
  done
  echo
done

echo; echo "# corpus: crates/textmeasure/tests/data/corpus.txt (15,000 strings aimed at the delicate rules), against Unicode 17.0"
for n in $ORDER; do
  eval "${RUN[$n]}" < "$CORPUS" > "$W/$n.out" 2>"$W/$n.err" || { echo "$n: failed: $(head -c 300 "$W/$n.err")"; continue; }
  python3 -I "$HERE/compare.py" "$REF" "$W/$n.out" "$CORPUS" "$n"
done
