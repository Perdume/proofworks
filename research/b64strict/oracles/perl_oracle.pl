# Perl MIME::Base64 decoders over the corpus. Usage: perl perl_oracle.pl CORPUS OUTDIR
use strict;
use warnings;
local $SIG{__WARN__} = sub {};
use MIME::Base64 qw(decode_base64 decode_base64url);
my ($corpus, $outdir) = @ARGV;
open(my $in, '<', $corpus) or die;
my @cases = map { chomp; pack('H*', $_) } <$in>;
my %calls = ('perl' => \&decode_base64, 'perl-url' => \&decode_base64url);
for my $name (sort keys %calls) {
    open(my $w, '>', "$outdir/$name.txt") or die;
    for my $s (@cases) {
        print $w unpack('H*', $calls{$name}->($s)), "\n";
    }
    close $w;
}
print STDERR "perl $^V MIME::Base64 $MIME::Base64::VERSION\n";
