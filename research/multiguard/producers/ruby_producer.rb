# Ruby producer: Net::HTTP set_form(..., 'multipart/form-data').   ruby ruby_producer.rb BASE_URL
require 'json'
require 'net/http'
require 'stringio'

def content(s)
  return "\x89PNG\r\n\x1a\n".b if s == 'png'
  return (0..255).to_a.pack('C*') if s == 'bytes:0-255'
  s
end

base = ARGV[0]
JSON.parse(File.read(File.join(__dir__, 'forms.json'))).each do |name, f|
  next if name.start_with?('_')
  uri = URI("#{base}/ruby/#{name}")
  req = Net::HTTP::Post.new(uri)
  params = f['fields'].map { |n, v| [n, v] } +
           f['files'].map { |n, fn, t, c| [n, StringIO.new(content(c)), { filename: fn, content_type: t }] }
  req.set_form(params, 'multipart/form-data')
  Net::HTTP.start(uri.host, uri.port) { |h| h.request(req) }
end
