// Probe C1-a: exhaustive Q16.16 sweep of libfixmath vs long-double reference.
// Build: g++ -O3 -fopenmp -DFIXMATH_NO_CACHE -I$LFM probe_libfixmath.cpp $LFM/*.c
// Counts, over every raw input of each function's domain (sin: all 2^32): correctly-rounded (nearest, ties->+inf),
// |err|==1 ulp, |err|>1 ulp, max |err|, and "ambiguous" (ref within 1e-9 ulp of a tie).
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <chrono>
#include <omp.h>
extern "C" {
#include "fix16.h"
}
typedef fix16_t (*fn_t)(fix16_t);
typedef long double (*ref_t)(long double);
static long double r_sqrt(long double x) { return x < 0 ? NAN : sqrtl(x); }
static long double r_log(long double x) { return x <= 0 ? NAN : logl(x); }
struct Case { const char* name; fn_t f; ref_t r; int64_t lo, hi; };
int main() {
  setvbuf(stdout, nullptr, _IONBF, 0);
  Case cs[] = {{"sqrt", fix16_sqrt, r_sqrt, 0, 1LL << 31},
               {"exp", fix16_exp, expl, -(12LL << 16), 11LL << 16},   // outside: 0 or overflow
               {"log", fix16_log, r_log, 1, 1LL << 31},
               {"sin", fix16_sin, sinl, -(1LL << 31), 1LL << 31}};
  for (auto& c : cs) {
    auto t0 = std::chrono::steady_clock::now();
    uint64_t ok = 0, one = 0, big = 0, amb = 0, dom = 0; long long maxe = 0; int64_t worst = 0;
#pragma omp parallel for reduction(+:ok,one,big,amb,dom) schedule(static, 1 << 16)
    for (int64_t i = c.lo; i < c.hi; i++) {
      int32_t raw = (int32_t)i;
      long double y = c.r((long double)raw / 65536.0L) * 65536.0L;
      if (!std::isfinite((double)y) || y >= 2147483647.5L || y < -2147483648.5L) { dom++; continue; }
      long double fl = floorl(y + 0.5L);                      // nearest, ties toward +inf
      if (fabsl(y - floorl(y) - 0.5L) < 1e-9L) amb++;
      long long e = (long long)c.f(raw) - (long long)fl, a = e < 0 ? -e : e;
      if (a == 0) ok++; else if (a == 1) one++; else big++;
      if (a > maxe) {
#pragma omp critical
        if (a > maxe) { maxe = a; worst = raw; }
      }
    }
    double s = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
    uint64_t n = ok + one + big;
    printf("%-5s in-range=%llu CR=%.4f%% 1ulp=%llu >1ulp=%llu max=%lld ulp @raw=%d(x=%.6f) amb=%llu out=%llu  %.1fs %.0f Mevals/s\n",
           c.name, (unsigned long long)n, 100.0 * ok / n, (unsigned long long)one, (unsigned long long)big, maxe,
           (int)worst, worst / 65536.0, (unsigned long long)amb, (unsigned long long)dom, s, (c.hi - c.lo) / s / 1e6);
  }
}
