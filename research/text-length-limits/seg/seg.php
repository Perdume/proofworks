<?php
// PHP intl: IntlBreakIterator::createCharacterInstance().
while (($line = fgets(STDIN)) !== false) {
  $line = trim($line); if ($line === "") continue;
  $s = ""; foreach (explode(" ", $line) as $h) $s .= mb_chr(hexdec($h), "UTF-8");
  $b = IntlBreakIterator::createCharacterInstance("en"); $b->setText($s);
  $o = []; $st = $b->first();
  for ($e = $b->next(); $e != IntlBreakIterator::DONE; $st = $e, $e = $b->next()) $o[] = mb_strlen(substr($s, $st, $e - $st), "UTF-8");
  echo implode(" ", $o), "\n";
}
