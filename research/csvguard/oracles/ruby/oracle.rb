# csvguard oracle: Ruby's csv gem (default options: row_sep :auto, liberal_parsing false).
#
#   ruby oracle.rb < STREAM
#
# One JSON line per document: {"rows": [...], "err": null | "kind"}; rows read before the
# first error are kept. Blank lines read as [] (no fields); nil fields are JSON null.
require "csv"
require "json"

data = $stdin.binmode.read
out = []
i = 0
while i < data.bytesize
  nl = data.index("\n", i)
  n = data.byteslice(i, nl - i).to_i
  text = data.byteslice(nl + 1, n).force_encoding("UTF-8")
  i = nl + 1 + n
  rows = []
  err = nil
  begin
    CSV.new(text).each { |r| rows << r }
  rescue CSV::MalformedCSVError => e
    err = e.message.sub(/ in line \d+\.\z/, "")
  end
  out << JSON.generate({ "rows" => rows, "err" => err })
end
$stdout.write(out.map { |l| l + "\n" }.join)
