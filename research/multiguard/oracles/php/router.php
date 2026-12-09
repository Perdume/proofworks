<?php
// PHP oracle for multiguard: $_POST / $_FILES as a PHP application sees them
// (SAPI rfc1867 parser, run under `php -S`). Prints the M view (see ../run.py).
// Nested names (a[b], a[]) are flattened as a[b] / a[0] so that they never
// equal the raw name another parser reports.
function hx($s) { return bin2hex((string)$s); }
function flat($prefix, $v, &$out) {
    if (is_array($v)) { foreach ($v as $k => $x) flat($prefix . '[' . $k . ']', $x, $out); }
    else $out[] = [$prefix, $v];
}
$fields = [];
foreach ($_POST as $k => $v) flat((string)$k, $v, $fields);
$files = [];
foreach ($_FILES as $k => $f) {
    $names = []; flat((string)$k, $f['name'], $names);
    $types = []; flat('', $f['type'], $types);
    $tmps = []; flat('', $f['tmp_name'], $tmps);
    $errs = []; flat('', $f['error'], $errs);
    foreach ($names as $i => [$n, $fn]) {
        $err = $errs[$i][1];
        $d = $err == 0 ? bin2hex(file_get_contents($tmps[$i][1])) : '!' . $err;
        $files[] = [$n, $fn, $types[$i][1], $d];
    }
}
$cmp = fn($a, $b) => strcmp($a[0], $b[0]);
usort($fields, $cmp);   // usort is stable since PHP 8.0
usort($files, $cmp);
$out = [];
foreach ($fields as [$n, $v]) $out[] = 'n=' . hx($n) . ';f=-;t=-;d=' . hx($v);
foreach ($files as [$n, $fn, $t, $d]) $out[] = 'n=' . hx($n) . ';f=' . hx($fn) . ';t=' . ($t === '' ? '-' : hx($t)) . ';d=' . $d;
header('Content-Type: text/plain');
echo 'M:' . implode('|', $out);
