# Perl: regex \X.
use strict; use warnings; binmode STDOUT;
while (my $line = <STDIN>) {
  $line =~ s/^\s+|\s+$//g; next if $line eq "";
  my $s = join "", map { chr hex } split / /, $line;
  my @g = $s =~ /(\X)/gs;
  print join(" ", map { length } @g), "\n";
}
