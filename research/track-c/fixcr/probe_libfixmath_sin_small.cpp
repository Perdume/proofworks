#include <cmath>
#include <cstdio>
#include <cstdint>
extern "C" {
#include "fix16.h"
}
int main() {  // libfixmath sin restricted to |x| <= pi (no range-reduction error), every raw input
  long long n = 0, ok = 0, big = 0, maxe = 0; double wx = 0;
  for (int32_t raw = -205887; raw <= 205887; raw++) {
    long double y = sinl(raw / 65536.0L) * 65536.0L; long long want = (long long)floorl(y + 0.5L);
    long long e = llabs((long long)fix16_sin(raw) - want); n++; if (!e) ok++; if (e > 1) big++;
    if (e > maxe) { maxe = e; wx = raw / 65536.0; }
  }
  printf("sin |x|<=pi: inputs=%lld CR=%.3f%% >1ulp=%lld max=%lld ulp @x=%.6f\n", n, 100.0 * ok / n, big, maxe, wx);
}
