<?php
// datefmt oracle: PHP strftime() (deprecated since PHP 8.1, still present in
// 8.x; it hands a struct tm built by timelib to the C library's strftime).
//
//   php probe.php CONTEXTS PATTERNS > out.tsv
//
// The zone is applied through date_default_timezone_set(). strftime() has no
// sub-second input. The deprecation notice is silenced; false is "!ERR format".
//
// %s prints the DST flag of the zone, and for Dublin that depends on how the tz
// database was built (summer in the rearguard form, winter in IANA's main form).
// London has had the same clock since 1972 and the flag in summer in both.
error_reporting(E_ALL & ~E_DEPRECATED);
function unesc($s) { return preg_replace_callback('/\\\\(.)/s', fn($m) => ['t' => "\t", 'n' => "\n", 'r' => "\r"][$m[1]] ?? $m[1], $s); }
function esc($s) { return str_replace(["\\", "\t", "\n", "\r"], ["\\\\", "\\t", "\\n", "\\r"], $s); }
$ctx = [];
foreach (file($argv[1], FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES) as $l) $ctx[] = explode("\t", $l);
$out = [];
foreach (file($argv[2], FILE_IGNORE_NEW_LINES) as $line) {
    $p = unesc($line);
    $fields = [];
    $errs = 0;
    foreach ($ctx as $c) {
        date_default_timezone_set($c[3] === 'Europe/Dublin' && str_contains($p, '%s') ? 'Europe/London' : $c[3]);
        $r = strftime($p, (int)$c[1]);
        if ($r === false) { $errs++; $fields[] = '!ERR format'; } else $fields[] = esc($r);
    }
    $out[] = $errs === count($ctx) ? '!ERR pattern' : implode("\t", $fields);
}
echo implode("\n", $out), "\n";
