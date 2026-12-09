# Ruby oracle: URI::MailTo::EMAIL_REGEXP.match?(s) on each hex line of stdin.
# Output: {"a": "<hex of s>"} or {"r": 1}.
require 'uri'
$stdout.binmode
STDIN.each_line do |line|
  s = [line.chomp].pack('H*').force_encoding(Encoding::UTF_8)
  if URI::MailTo::EMAIL_REGEXP.match?(s)
    $stdout.write("{\"a\":\"#{s.unpack1('H*')}\"}\n")
  else
    $stdout.write("{\"r\":1}\n")
  end
end
