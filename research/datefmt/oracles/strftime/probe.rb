# datefmt oracle: Ruby Time#strftime (Ruby's own strftime.c, not the C library).
#
#   ruby probe.rb CONTEXTS PATTERNS > out.tsv
#
# The zone is applied through ENV["TZ"] (Ruby resets its zone cache on
# assignment); the Time carries nanoseconds.
def unesc(s) = s.gsub(/\\(.)/) { { "t" => "\t", "n" => "\n", "r" => "\r" }.fetch($1, $1) }
def esc(s) = s.gsub("\\", "\\\\\\\\").gsub("\t", "\\t").gsub("\n", "\\n").gsub("\r", "\\r")

ctx = File.readlines(ARGV[0], chomp: true, encoding: "UTF-8").reject(&:empty?).map { |l| l.split("\t") }
times = ctx.map do |_, s, ns, z, _|
  ENV["TZ"] = z
  Time.at(Integer(s), Integer(ns), :nanosecond).localtime
end
out = File.readlines(ARGV[1], chomp: true, encoding: "UTF-8").map do |line|
  p = unesc(line)
  errs = 0
  fields = times.zip(ctx).map do |t, c|
    ENV["TZ"] = c[3]
    esc(t.strftime(p))
  rescue ArgumentError, Errno::ERANGE
    errs += 1
    "!ERR format"
  end
  errs == times.size ? "!ERR pattern" : fields.join("\t")
end
$stdout.write(out.join("\n") + "\n")
