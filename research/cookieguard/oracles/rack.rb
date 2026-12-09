# Rack::Utils.parse_cookies_header (Rails, Sinatra) on one Cookie header per
# input line (hex). Strings are written back as their bytes.
require "json"
require "rack/utils"

STDOUT.sync = false
STDIN.each_line do |line|
  h = [line.strip].pack("H*")
  pairs = Rack::Utils.parse_cookies_header(h).map do |k, v|
    [k.b.unpack1("H*"), v.nil? ? nil : v.b.unpack1("H*")]
  end
  STDOUT.write(JSON.generate({ "ok" => pairs }) + "\n")
end
