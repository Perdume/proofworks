<?php
// PHP DateTimeImmutable::format (the same letters as date()): render every
// php case of cases.tsv at every instant of instants.txt in the zone TZ.
// Usage: php probe.php DIR
$dir = $argv[1];
$zone = getenv('TZ') ?: 'UTC';
$tz = new DateTimeZone($zone);
$read = fn($f) => array_values(array_filter(explode("\n", file_get_contents("$dir/$f")),
    fn($l) => $l !== '' && $l[0] !== '#'));
$instants = $read('instants.txt');
foreach ($read('cases.tsv') as $line) {
    [$d, $p] = explode("\t", $line . "\t", 3);
    if ($d !== 'php') continue;
    foreach ($instants as $s) {
        $t = (new DateTimeImmutable($s))->setTimezone($tz);
        echo "php\t$zone\t$s\t$p\t" . $t->format($p) . "\n";
    }
}
