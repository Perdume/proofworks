# Ruby base64 decoders over the corpus. Usage: ruby ruby_oracle.rb CORPUS OUTDIR
require "base64"
corpus, outdir = ARGV
cases = File.readlines(corpus, chomp: true).map { |h| [h].pack("H*").force_encoding(Encoding::BINARY) }
calls = {
  "ruby" => ->(s) { Base64.decode64(s) },
  "ruby-strict" => ->(s) { Base64.strict_decode64(s) },
  "ruby-urlsafe" => ->(s) { Base64.urlsafe_decode64(s) },
}
calls.each do |name, f|
  File.open("#{outdir}/#{name}.txt", "w") do |w|
    cases.each do |s|
      begin
        w.write(f.call(s.dup).unpack1("H*"), "\n")
      rescue ArgumentError
        w.write("E\n")
      end
    end
  end
end
warn "ruby #{RUBY_VERSION}"
