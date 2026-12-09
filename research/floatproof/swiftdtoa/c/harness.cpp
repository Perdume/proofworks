// Reads lines "f64 HEX" or "f80 SEHEX SIGHEX" and prints what the pinned
// SwiftDtoa.cpp (swift-6.2.4-RELEASE) writes for each, one line per input.
#include <cstdio>
#include <cstring>
#include <cstdint>
#include <cstdlib>
#include "swift/Runtime/SwiftDtoa.h"
int main() {
  char line[256], buf[128];
  while (fgets(line, sizeof line, stdin)) {
    char kind[8];
    unsigned long long a = 0, b = 0;
    int n = sscanf(line, "%7s %llx %llx", kind, &a, &b);
    if (n >= 2 && strcmp(kind, "f64") == 0) {
      uint64_t bits = a;
      swift_dtoa_optimal_binary64_p(&bits, buf, sizeof buf);
    } else if (n == 3 && strcmp(kind, "f80") == 0) {
      uint64_t raw[2] = {b, a};
      swift_dtoa_optimal_float80_p(raw, buf, sizeof buf);
    } else {
      strcpy(buf, "?");
    }
    puts(buf);
  }
  return 0;
}
