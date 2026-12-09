<?php
// csvguard oracle: PHP fgetcsv() with its default arguments (separator ",", enclosure '"',
// escape "\\") on a stream holding the document.
//
//   php oracle.php < STREAM
//
// One JSON line per document: {"rows": [...], "err": null}. fgetcsv never fails on
// content; a blank line reads as [null] (JSON null).
$data = stream_get_contents(STDIN);
$i = 0;
$len = strlen($data);
$out = '';
while ($i < $len) {
    $nl = strpos($data, "\n", $i);
    $n = (int) substr($data, $i, $nl - $i);
    $doc = substr($data, $nl + 1, $n);
    $i = $nl + 1 + $n;
    $f = fopen('php://memory', 'r+');
    fwrite($f, $doc);
    rewind($f);
    $rows = [];
    while (($row = fgetcsv($f)) !== false) {
        $rows[] = $row;
    }
    fclose($f);
    $out .= json_encode(['rows' => $rows, 'err' => null], JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_INVALID_UTF8_SUBSTITUTE) . "\n";
}
fwrite(STDOUT, $out);
