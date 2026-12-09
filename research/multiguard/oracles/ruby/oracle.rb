# Ruby oracle for multiguard: Rack::Multipart.parse_multipart (rack 3.2.9), the
# params hash a Rails / Sinatra / Rack handler sees. Prints the M view (see ../run.py).
# Nested names (a[b], a[]) are flattened as a[b] / a[0].
require 'rack'
require 'stringio'

def hx(s) = s.nil? ? '-' : s.to_s.b.unpack1('H*')

def flat(prefix, v, fields, files)
  if v.is_a?(Hash) && v.key?(:tempfile)
    v[:tempfile].rewind
    files << [prefix, v[:filename], v[:type], v[:tempfile].read.unpack1('H*')]
  elsif v.is_a?(Hash)
    v.each { |k, x| flat("#{prefix}[#{k}]", x, fields, files) }
  elsif v.is_a?(Array)
    v.each_with_index { |x, i| flat("#{prefix}[#{i}]", x, fields, files) }
  else
    fields << [prefix, v]
  end
end

def view(ct, body)
  env = { 'REQUEST_METHOD' => 'POST', 'CONTENT_TYPE' => ct, 'CONTENT_LENGTH' => body.bytesize.to_s,
          'rack.input' => StringIO.new(body) }
  mt = Rack::MediaType.type(ct)
  return 'E:not-multipart' unless mt == 'multipart/form-data'
  params = Rack::Multipart.parse_multipart(env)
  return 'E:nil' if params.nil?
  fields = []
  files = []
  params.each { |k, v| flat(k.to_s, v, fields, files) }
  by = ->(a, b) { a[0].b <=> b[0].b }
  fields = fields.each_with_index.sort { |(a, i), (b, j)| [a[0].b, i] <=> [b[0].b, j] }.map(&:first)
  files = files.each_with_index.sort { |(a, i), (b, j)| [a[0].b, i] <=> [b[0].b, j] }.map(&:first)
  out = fields.map { |n, v| "n=#{hx(n)};f=-;t=-;d=#{hx(v)}" } +
        files.map { |n, fn, t, d| "n=#{hx(n)};f=#{hx(fn)};t=#{hx(t)};d=#{d}" }
  'M:' + out.join('|')
end

def short(e) = "#{e.class}:#{e.message}"[0, 40].gsub(/[^ -~]|[|;\t]/, '_')

$stdout.binmode
$stdin.each_line do |line|
  id, cth, bh = line.chomp.split("\t")
  ct = [cth].pack('H*').force_encoding('ISO-8859-1').encode('UTF-8')
  body = [bh || ''].pack('H*').b
  v = begin
    view(ct, body)
  rescue StandardError => e
    'E:' + short(e)
  end
  $stdout.write("#{id}\t#{v}\n")
end
