<?php
// PHP oracle: filter_var($s, FILTER_VALIDATE_EMAIL[, FILTER_FLAG_EMAIL_UNICODE]) on each hex line of stdin.
//   php -n run.php php|php-unicode < corpus.hex
// Output: {"a": "<hex of the returned value>"} or {"r": 1}.
$flags = ($argv[1] ?? 'php') === 'php-unicode' ? FILTER_FLAG_EMAIL_UNICODE : 0;
$in = fopen('php://stdin', 'r');
$out = fopen('php://stdout', 'w');
while (($line = fgets($in)) !== false) {
    $s = hex2bin(rtrim($line, "\n"));
    $r = filter_var($s, FILTER_VALIDATE_EMAIL, $flags);
    fwrite($out, $r === false ? "{\"r\":1}\n" : '{"a":"' . bin2hex($r) . "\"}\n");
}
