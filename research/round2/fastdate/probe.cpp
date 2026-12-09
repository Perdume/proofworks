// Joffe 2025 (64-bit "Julian map") vs Hinnant civil_from_days; exhaustive over all int32 day counts + speed.
#include <cstdint>
#include <cstdio>
#include <chrono>
#include <thread>
#include <vector>
#include <atomic>
typedef unsigned __int128 u128;
struct YMD { int64_t y; unsigned m, d; };
static inline YMD hinnant(int64_t z) {          // reference (Hinnant, public domain)
  z += 719468; int64_t era = (z >= 0 ? z : z - 146096) / 146097; uint64_t doe = z - era * 146097;
  uint64_t yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; int64_t y = yoe + era * 400;
  uint64_t doy = doe - (365 * yoe + yoe / 4 - yoe / 100); uint64_t mp = (5 * doy + 2) / 153;
  unsigned d = doy - (153 * mp + 2) / 5 + 1, m = mp < 10 ? mp + 3 : mp - 9; return {y + (m <= 2), m, d};
}
static inline YMD joffe(int64_t days) {           // constants from benjoffe.com/fast-date-64
  const uint64_t ERAS = 4726498270ull, D_SHIFT = 146097ull * ERAS - 719469, Y_SHIFT = 400ull * ERAS - 1;
  const uint64_t C1 = 505054698555331ull, C2 = 50504432782230121ull, C3 = 8619973866219416ull;
  uint64_t rev = D_SHIFT - (uint64_t)days; uint64_t cen = (uint64_t)(((u128)rev * C1) >> 64);
  uint64_t jul = rev + cen - cen / 4; u128 num = (u128)jul * C2; uint64_t yrs = Y_SHIFT - (uint64_t)(num >> 64);
  uint64_t low = (uint64_t)num; uint64_t ypt = (uint64_t)(((u128)782432 * low) >> 64);
  bool bump = ypt < 126464; uint64_t shift = bump ? 191360 : 977792;
  uint64_t N = (yrs % 4) * 512 + shift - ypt; uint64_t D = (uint64_t)(((u128)(N % 65536) * C3) >> 64);
  return {(int64_t)(yrs + bump), (unsigned)(N / 65536), (unsigned)(D + 1)};
}
int main() {
  std::atomic<uint64_t> bad{0}; auto t0 = std::chrono::steady_clock::now(); int T = 4; std::vector<std::thread> th;
  for (int k = 0; k < T; k++) th.emplace_back([&, k] {
    uint64_t b = 0;
    for (int64_t z = INT32_MIN + k; z <= INT32_MAX; z += T) { YMD a = hinnant(z), c = joffe(z); b += (a.y != c.y) | (a.m != c.m) | (a.d != c.d); }
    bad += b; });
  for (auto &x : th) x.join();
  double s = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
  printf("exhaustive int32 days (2^32 values, ~±11.7M years): mismatches=%llu, %.1f s on %d threads\n", (unsigned long long)bad.load(), s, T);
  // sampled full claimed range (±1.89e12 years ~ ±6.9e14 days)
  uint64_t x = 88172645463325252ull, sb = 0; const int64_t R = 690000000000000ll;
  for (int i = 0; i < 20000000; i++) { x ^= x << 13; x ^= x >> 7; x ^= x << 17; int64_t z = (int64_t)(x % (2 * (uint64_t)R)) - R;
    YMD a = hinnant(z), c = joffe(z); sb += (a.y != c.y) | (a.m != c.m) | (a.d != c.d); }
  printf("sampled 2e7 days in ±6.9e14: mismatches=%llu\n", (unsigned long long)sb);
  // speed: sequential-ish days (log timestamps)
  for (int rep = 0; rep < 2; rep++) for (int alg = 0; alg < 2; alg++) {
    auto t = std::chrono::steady_clock::now(); uint64_t acc = 0;
    for (int64_t z = -100000000; z < 100000000; z++) { YMD r = alg ? joffe(z * 7919 % 3000000) : hinnant(z * 7919 % 3000000); acc += r.y + r.m + r.d; }
    double ns = std::chrono::duration<double, std::nano>(std::chrono::steady_clock::now() - t).count() / 2e8;
    if (rep) printf("%s: %.2f ns/date (acc %llu)\n", alg ? "joffe64" : "hinnant", ns, (unsigned long long)acc);
  }
}
