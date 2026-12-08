// Probe 1a: bitsliced 0-1 principle verifier for n=32 sorting networks (all 2^32 inputs).
// Build: g++ -O3 -march=native -fopenmp verify32.cpp -o verify32 ; Run: ./verify32 [drop_index]
#include <cstdio>
#include <cstdint>
#include <cstdlib>
#include <vector>
#include <utility>
#include <chrono>
typedef uint64_t V __attribute__((vector_size(64)));          // 512 inputs per vector (AVX-512)
static std::vector<std::pair<int,int>> net;
static void batcher(int lo, int n, int r) {                    // Batcher odd-even merge (Knuth 5.3.4 M)
  int m = r * 2;
  if (m < n) { batcher(lo, n, m); batcher(lo + r, n, m);
    for (int i = lo + r; i + r < lo + n; i += m) net.push_back({i, i + r}); }
  else net.push_back({lo, lo + r});
}
static void sort_rec(int lo, int n) { if (n > 1) { int m = n / 2; sort_rec(lo, m); sort_rec(lo + m, m); batcher(lo, n, 1); } }
int main(int argc, char** argv) {
  sort_rec(0, 32);
  if (argc > 1) net.erase(net.begin() + atoi(argv[1]));       // mutant: drop one comparator
  printf("comparators=%zu\n", net.size());
  V lane[9];                                                   // channels 0..8 vary inside a 512-bit vector
  for (int c = 0; c < 9; c++) for (int w = 0; w < 8; w++) { uint64_t x = 0;
    for (int b = 0; b < 64; b++) if (((w * 64 + b) >> c) & 1) x |= 1ULL << b; lane[c][w] = x; }
  auto t0 = std::chrono::steady_clock::now();
  long long bad = 0; long long first = -1;
  #pragma omp parallel for schedule(dynamic, 4096) reduction(+:bad)
  for (long long blk = 0; blk < (1LL << 23); blk++) {          // channels 9..31 come from blk
    V w[32];
    for (int c = 0; c < 9; c++) w[c] = lane[c];
    for (int c = 9; c < 32; c++) { uint64_t m = ((blk >> (c - 9)) & 1) ? ~0ULL : 0; w[c] = V{} + m; }
    for (auto& p : net) { V a = w[p.first], b = w[p.second]; w[p.first] = a & b; w[p.second] = a | b; }
    V acc = V{};
    for (int c = 0; c < 31; c++) acc |= w[c] & ~w[c + 1];      // a 1 above a 0 => unsorted
    uint64_t any = 0; for (int k = 0; k < 8; k++) any |= acc[k];
    if (any) { bad++;
      #pragma omp critical
      if (first < 0) first = blk; }
  }
  double s = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
  printf("inputs=2^32 time=%.3fs rate=%.2e inputs/s  failing_blocks=%lld first_block=%lld -> %s\n",
         s, 4294967296.0 / s, bad, first, bad ? "NOT SORTING" : "SORTS ALL INPUTS");
}
