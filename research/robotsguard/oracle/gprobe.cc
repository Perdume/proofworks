// robotsguard oracle driver for google/robotstxt (research/robotsguard/oracle).
//
// stdin: one record per line
//   F <hex robots.txt>          start a new robots.txt body
//   Q <hex user-agent> <hex url> ask RobotsMatcher about the current body
// stdout: one line per record
//   F <events>   every parse callback, in order, space separated:
//                U|A|D|S<line>:<hex value>, X<line>:<hex key>:<hex value>,
//                M<line>:<flags> (LineMetadata bits, see below)
//   Q <allowed 0|1> <matching_line> <ever_seen_specific_agent 0|1>
// Metadata flag bits: 1 is_empty, 2 has_comment, 4 is_comment,
// 8 has_directive, 16 is_acceptable_typo, 32 is_line_too_long,
// 64 is_missing_colon_separator.
#include <iostream>
#include <string>
#include <vector>

#include "robots.h"

namespace {

std::string Hex(absl::string_view s) {
  static const char* kHex = "0123456789abcdef";
  std::string out;
  out.reserve(s.size() * 2);
  for (unsigned char c : s) {
    out.push_back(kHex[c >> 4]);
    out.push_back(kHex[c & 15]);
  }
  return out;
}

std::string Unhex(const std::string& s) {
  std::string out;
  for (size_t i = 0; i + 1 < s.size(); i += 2) {
    out.push_back(static_cast<char>(std::stoi(s.substr(i, 2), nullptr, 16)));
  }
  return out;
}

class Recorder : public googlebot::RobotsParseHandler {
 public:
  std::string out;
  void HandleRobotsStart() override {}
  void HandleRobotsEnd() override {}
  void HandleUserAgent(int n, absl::string_view v) override { Ev('U', n, v); }
  void HandleAllow(int n, absl::string_view v) override { Ev('A', n, v); }
  void HandleDisallow(int n, absl::string_view v) override { Ev('D', n, v); }
  void HandleSitemap(int n, absl::string_view v) override { Ev('S', n, v); }
  void HandleUnknownAction(int n, absl::string_view k,
                           absl::string_view v) override {
    out += " X" + std::to_string(n) + ":" + Hex(k) + ":" + Hex(v);
  }
  void ReportLineMetadata(int n, const LineMetadata& m) override {
    int f = (m.is_empty ? 1 : 0) | (m.has_comment ? 2 : 0) |
            (m.is_comment ? 4 : 0) | (m.has_directive ? 8 : 0) |
            (m.is_acceptable_typo ? 16 : 0) | (m.is_line_too_long ? 32 : 0) |
            (m.is_missing_colon_separator ? 64 : 0);
    out += " M" + std::to_string(n) + ":" + std::to_string(f);
  }

 private:
  void Ev(char t, int n, absl::string_view v) {
    out += " ";
    out += t;
    out += std::to_string(n) + ":" + Hex(v);
  }
};

}  // namespace

int main() {
  std::ios::sync_with_stdio(false);
  std::string line, body;
  while (std::getline(std::cin, line)) {
    if (line.size() >= 2 && line[0] == 'F') {
      body = Unhex(line.substr(2));
      Recorder r;
      googlebot::ParseRobotsTxt(body, &r);
      std::cout << "F" << r.out << "\n";
    } else if (line.size() >= 2 && line[0] == 'Q') {
      size_t sp = line.find(' ', 2);
      std::string agent = Unhex(line.substr(2, sp - 2));
      std::string url = Unhex(line.substr(sp + 1));
      googlebot::RobotsMatcher m;
      std::vector<std::string> agents(1, agent);
      bool allowed = m.AllowedByRobots(body, &agents, url);
      std::cout << "Q " << (allowed ? 1 : 0) << " " << m.matching_line() << " "
                << (m.ever_seen_specific_agent() ? 1 : 0) << "\n";
    }
  }
  return 0;
}
