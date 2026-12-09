<?php
// Oracle: PHP's data: stream wrapper (RFC 2397, main/streams/memory.c) via
// fopen(). Output: JSON array, one result per line:
//   [1, stream_get_meta_data()["mediatype"] or null, body_hex]  or  [0, "fail"]
$corpus = json_decode(file_get_contents($argv[1]));
$out = [];
foreach ($corpus as $u) {
    if (!preg_match('/^data:/', $u)) { $out[] = [0, "not-data"]; continue; } // never touch local files
    try { $fp = @fopen($u, 'rb'); } catch (\Throwable $e) { $fp = false; }
    if (!$fp) { $out[] = [0, "fail"]; continue; }
    $m = stream_get_meta_data($fp);
    $out[] = [1, $m["mediatype"] ?? null, bin2hex(stream_get_contents($fp))];
    fclose($fp);
}
echo "[\n", implode(",\n", array_map(fn($x) => json_encode($x, JSON_UNESCAPED_SLASHES), $out)), "\n]\n";
