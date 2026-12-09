<?php
// PHP's $_COOKIE for the request's Cookie header, flattened: nested arrays
// become name[key][key]; names and values as hex.
function flat($prefix, $v, &$out) {
    if (is_array($v)) {
        foreach ($v as $k => $x) flat($prefix . '[' . $k . ']', $x, $out);
    } else {
        $out[] = [bin2hex($prefix), bin2hex($v)];
    }
}
$out = [];
foreach ($_COOKIE as $k => $v) flat((string)$k, $v, $out);
header('Content-Type: application/json');
echo json_encode(['ok' => $out]);
