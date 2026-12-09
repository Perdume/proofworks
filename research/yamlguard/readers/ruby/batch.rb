# Batch driver: Ruby Psych over hex-encoded YAML streams.
#
# usage: ruby batch.rb load|unsafe < hexlines > canonical-lines
#
#   load    each document as YAML.load reads it (Psych >= 4 defaults:
#           safe_load with permitted_classes [Symbol], no aliases)
#   unsafe  each document as YAML.unsafe_load reads it (Rails config files)
#
# Output: one canonical line per stream (see ../README.md).
require 'psych'
require 'date'

def jstr(s)
  out = +'"'
  s.each_char do |ch|
    o = ch.ord
    if ch == '"' then out << '\\"'
    elsif ch == '\\' then out << '\\\\'
    elsif o < 0x20 || o == 0x7f then out << format('\\u%04x', o)
    else out << ch
    end
  end
  out << '"'
end

def fbits(f)
  return 'nan' if f.nan?
  [f].pack('G').unpack1('H*')
end

def utc(t)
  t = t.getutc
  s = t.strftime('%Y-%m-%dT%H:%M:%S')
  ns = t.nsec
  s << ('.' + format('%09d', ns).sub(/0+\z/, '')) if ns != 0
  s + 'Z'
end

def canon(v)
  case v
  when nil then 'null'
  when true then 'true'
  when false then 'false'
  when Integer then %({"int":"#{v}"})
  when Float then %({"float":"#{fbits(v)}"})
  when String
    if v.encoding == Encoding::BINARY && !v.dup.force_encoding('UTF-8').valid_encoding?
      %({"binary":"#{v.unpack1('H*')}"})
    else
      jstr(v.dup.force_encoding('UTF-8'))
    end
  when Symbol then %({"symbol":#{jstr(v.to_s)}})
  when Time then %({"time":"#{utc(v)}"})
  when DateTime then %({"time":"#{utc(v.to_time)}"})
  when Date then %({"date":"#{v.iso8601}"})
  when Hash then '{"map":[' + v.map { |k, x| "[#{canon(k)},#{canon(x)}]" }.sort.join(',') + ']}'
  when Array then '[' + v.map { |x| canon(x) }.join(',') + ']'
  when Rational then %({"other":"Rational"})
  else %({"other":#{jstr(v.class.name)}})
  end
end

def load_docs(text, mode)
  stream = Psych.parse_stream(text)
  stream.children.map do |doc|
    if mode == 'unsafe'
      doc.to_ruby
    else
      cl = Psych::ClassLoader::Restricted.new(['Symbol'], [])
      scanner = Psych::ScalarScanner.new(cl, strict_integer: false)
      visitor = Psych::Visitors::NoAliasRuby.new(scanner, cl, symbolize_names: false, freeze: false)
      visitor.accept(doc)
    end
  end
end

mode = ARGV[0]
abort 'mode must be load or unsafe' unless %w[load unsafe].include?(mode)
$stdout.sync = true
$stdin.each_line do |line|
  text = [line.strip].pack('H*').force_encoding('UTF-8')
  res = begin
    '[' + load_docs(text, mode).map { |d| canon(d) }.join(',') + ']'
  rescue Exception => e # every failure is a verdict
    msg = e.message.to_s.gsub("\n", ' ')[0, 300]
    %({"error":#{jstr("#{e.class}: #{msg}")}})
  end
  puts res
end
