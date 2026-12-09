<?php
// Character sets of PHP's PCRE2 in UTF mode (FILTER_FLAG_EMAIL_UNICODE uses /iu),
// printed as code point ranges: \pL, \pN, and the non-ASCII characters that
// case-insensitively match each ASCII letter.
//   php -n pcre_props.php > pcre_props.txt
function ranges($test) {
    $out = []; $start = -1; $prev = -2;
    for ($c = 0; $c <= 0x10FFFF; $c++) {
        if ($c >= 0xD800 && $c <= 0xDFFF) continue;
        if ($test($c)) {
            if ($c != $prev + 1 && !($prev == 0xD7FF && $c == 0xE000)) {
                if ($start >= 0) $out[] = [$start, $prev];
                $start = $c;
            }
            $prev = $c;
        }
    }
    if ($start >= 0) $out[] = [$start, $prev];
    return $out;
}
function utf8($c) {
    if ($c < 0x80) return chr($c);
    if ($c < 0x800) return chr(0xC0 | ($c >> 6)) . chr(0x80 | ($c & 0x3F));
    if ($c < 0x10000) return chr(0xE0 | ($c >> 12)) . chr(0x80 | (($c >> 6) & 0x3F)) . chr(0x80 | ($c & 0x3F));
    return chr(0xF0 | ($c >> 18)) . chr(0x80 | (($c >> 12) & 0x3F)) . chr(0x80 | (($c >> 6) & 0x3F)) . chr(0x80 | ($c & 0x3F));
}
$ch = fn($c) => utf8($c);
echo "# pcre2 ", PCRE_VERSION, " (php ", PHP_VERSION, ")\n";
foreach (['L' => '/^\pL$/u', 'N' => '/^\pN$/u'] as $name => $re) {
    $r = ranges(fn($c) => preg_match($re, $ch($c)) === 1);
    echo $name, " ", count($r), "\n";
    foreach ($r as [$a, $b]) printf("%X %X\n", $a, $b);
}
foreach (range('a', 'z') as $l) {
    $extra = [];
    for ($c = 0x80; $c <= 0x10FFFF; $c++) {
        if ($c >= 0xD800 && $c <= 0xDFFF) continue;
        if (preg_match('/^' . $l . '$/iu', $ch($c)) === 1) $extra[] = sprintf('%X', $c);
    }
    if ($extra) echo "fold $l ", implode(' ', $extra), "\n";
}
