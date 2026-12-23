<?php
// datefmt oracle: PHP DateTimeInterface::format(), the formatter behind
// date() (the PHP line is pinned in scripts/oracle-pins.env).
//
//   php -n probe.php CONTEXTS PATTERNS > out.tsv
//
// The instant is built with its microseconds (createFromFormat 'U.u') and
// moved into the context's zone; date() takes whole seconds, so there u and
// v print zeros. format() has no locale and never fails.
//
// `I` is the DST flag of the zone, and for Dublin that depends on how the tz
// database was built (summer in the rearguard form, winter in IANA's main form).
// London has had the same clock since 1972 and the flag in summer in both, so
// Dublin's `I` is London's.
function unesc($s) { return preg_replace_callback('/\\\\(.)/s', fn($m) => ['t' => "\t", 'n' => "\n", 'r' => "\r"][$m[1]] ?? $m[1], $s); }
function esc($s) { return str_replace(["\\", "\t", "\n", "\r"], ["\\\\", "\\t", "\\n", "\\r"], $s); }
function with_flag($p, $flag) { return preg_replace_callback('/\\\\.|I/s', fn($m) => $m[0] === 'I' ? "\\$flag" : $m[0], $p); }
$dts = [];
foreach (file($argv[1], FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES) as $l) {
    $c = explode("\t", $l);
    $us = intdiv((int)$c[2], 1000);
    $dt = DateTimeImmutable::createFromFormat('U.u', sprintf('%d.%06d', (int)$c[1], $us), new DateTimeZone('UTC'));
    if ($dt === false || $dt->getTimestamp() !== (int)$c[1] || (int)$dt->format('u') !== $us) {
        fwrite(STDERR, "probe.php: cannot build instant {$c[1]}.{$c[2]}\n");
        exit(1);
    }
    $dts[] = $dt->setTimezone(new DateTimeZone($c[3]));
}
$out = [];
foreach (file($argv[2], FILE_IGNORE_NEW_LINES) as $line) {
    $p = unesc($line);
    $fields = [];
    foreach ($dts as $dt) {
        $q = $dt->getTimezone()->getName() === 'Europe/Dublin' ? with_flag($p, $dt->setTimezone(new DateTimeZone('Europe/London'))->format('I')) : $p;
        $fields[] = esc($dt->format($q));
    }
    $out[] = implode("\t", $fields);
}
echo implode("\n", $out), "\n";
