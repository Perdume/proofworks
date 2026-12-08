// Probe 1d: baseline speed of a 32-key sorting network vs std::sort, one core.
// Batch layout: 2^20 independent arrays of 32 u32, network applied across 16-lane AVX-512 vectors (SoA).
#include <cstdio>
#include <cstdint>
#include <vector>
#include <algorithm>
#include <utility>
#include <chrono>
typedef uint32_t V __attribute__((vector_size(64)));
static std::vector<std::pair<int,int>> net;
static void merge(int lo, int n, int r) { int m = r * 2;
  if (m < n) { merge(lo, n, m); merge(lo + r, n, m); for (int i = lo + r; i + r < lo + n; i += m) net.push_back({i, i + r}); }
  else net.push_back({lo, lo + r}); }
static void sortnet(int lo, int n) { if (n > 1) { sortnet(lo, n / 2); sortnet(lo + n / 2, n / 2); merge(lo, n, 1); } }
int main() {
  sortnet(0, 32); const int A = 1 << 20; std::vector<uint32_t> aos(32 * A), soa(32 * A);
  uint64_t s = 88172645463325252ull; for (auto& x : aos) { s ^= s << 13; s ^= s >> 7; s ^= s << 17; x = (uint32_t)s; }
  for (int a = 0; a < A; a++) for (int k = 0; k < 32; k++) soa[k * A + a] = aos[a * 32 + k];
  auto t0 = std::chrono::steady_clock::now();
  for (int a = 0; a < A; a += 16) { V w[32];
    for (int k = 0; k < 32; k++) __builtin_memcpy(&w[k], &soa[k * A + a], 64);
    for (auto& p : net) { V x = w[p.first], y = w[p.second]; w[p.first] = x < y ? x : y; w[p.second] = x < y ? y : x; }
    for (int k = 0; k < 32; k++) __builtin_memcpy(&soa[k * A + a], &w[k], 64); }
  double tn = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
  t0 = std::chrono::steady_clock::now();
  for (int a = 0; a < A; a++) std::sort(&aos[a * 32], &aos[a * 32 + 32]);
  double ts = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
  long long bad = 0; for (int a = 0; a < A; a++) for (int k = 0; k < 32; k++) bad += soa[k * A + a] != aos[a * 32 + k];
  printf("2^20 arrays x 32 u32: Batcher network (%zu CE, depth 15) %.1f ms = %.1f ns/array | std::sort %.1f ms = %.1f ns/array | %.1fx | mismatches=%lld\n",
         net.size(), tn * 1e3, tn * 1e9 / A, ts * 1e3, ts * 1e9 / A, ts / tn, bad);
}
