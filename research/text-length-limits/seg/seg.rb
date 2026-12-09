# Ruby: String#grapheme_clusters.
STDIN.each_line do |line|
  line = line.strip
  next if line.empty?
  s = line.split.map { |h| h.to_i(16) }.pack("U*")
  puts s.grapheme_clusters.map(&:length).join(" ")
end
