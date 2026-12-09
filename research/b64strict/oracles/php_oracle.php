<?php
// PHP base64_decode over the corpus. Usage: php php_oracle.php CORPUS OUTDIR
[$_, $corpus, $outdir] = $argv;
$cases = array_map('hex2bin', file($corpus, FILE_IGNORE_NEW_LINES));
foreach (['php' => false, 'php-strict' => true] as $name => $strict) {
    $w = fopen("$outdir/$name.txt", 'w');
    foreach ($cases as $s) {
        $r = base64_decode($s === false ? '' : $s, $strict);
        fwrite($w, ($r === false ? 'E' : bin2hex($r)) . "\n");
    }
    fclose($w);
}
fwrite(STDERR, 'php ' . PHP_VERSION . "\n");
