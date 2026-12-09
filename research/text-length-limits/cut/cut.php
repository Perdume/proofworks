<?php
// The longest start of $text at most $max long, cut between grapheme clusters (intl).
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

// cut.sh: lines "UNIT MAX HEX..." in, the cut as hex out
$units = ['utf8' => 'strlen', 'code_points' => 'mb_strlen', 'graphemes' => fn($s) => 1,
          'utf16' => fn($s) => strlen(mb_convert_encoding($s, 'UTF-16LE', 'UTF-8')) / 2];
while (($line = fgets(STDIN)) !== false) {
    $f = preg_split('/\s+/', trim($line)); if (count($f) < 2) continue;
    $text = ''; foreach (array_slice($f, 2) as $h) $text .= mb_chr(hexdec($h), 'UTF-8');
    $out = cut($text, (int)$f[1], $units[$f[0]]);
    echo implode(' ', array_map(fn($c) => sprintf('%04X', mb_ord($c, 'UTF-8')), mb_str_split($out, 1, 'UTF-8'))), "\n";
}
