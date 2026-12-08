// Probe 2a: bitsliced 0-1 verifier + live min/max op count for median networks (n=9, n=25).
// A min/max network outputs the median for all inputs iff it does for all 0-1 inputs.
// Build: g++ -O3 -march=native verify_median.cpp -o verify_median
#include <cstdio>
#include <cstdint>
#include <vector>
#include <chrono>
typedef uint64_t V __attribute__((vector_size(64)));
struct Net { const char* name; int n; std::vector<int> ce; };   // flat (lo, hi) pairs: min -> lo, max -> hi
static int live_ops(const Net& N) {                            // ops left after dropping dead halves
  std::vector<char> live(N.n, 0); live[N.n / 2] = 1; int ops = 0;
  for (int k = (int)N.ce.size() - 2; k >= 0; k -= 2) { int a = N.ce[k], b = N.ce[k + 1];
    ops += live[a] + live[b]; live[a] = live[b] = (live[a] | live[b]); }
  return ops;
}
static long long verify(const Net& N, int drop) {             // returns number of failing 512-input blocks
  V lane[9]; for (int c = 0; c < 9; c++) for (int w = 0; w < 8; w++) { uint64_t x = 0;
    for (int b = 0; b < 64; b++) if (((w * 64 + b) >> c) & 1) x |= 1ULL << b; lane[c][w] = x; }
  long long bad = 0; int hi = N.n > 9 ? N.n - 9 : 0, lo = N.n - hi;
  for (long long blk = 0; blk < (1LL << hi); blk++) {
    V w[64]; for (int c = 0; c < lo; c++) w[c] = lane[c];
    for (int c = lo; c < N.n; c++) w[c] = V{} + (((blk >> (c - lo)) & 1) ? ~0ULL : 0);
    for (size_t k = 0; k < N.ce.size(); k += 2) { if ((int)k / 2 == drop) continue;
      int a = N.ce[k], b = N.ce[k + 1]; V x = w[a], y = w[b]; w[a] = x & y; w[b] = x | y; }
    V ones = V{}, cnt[6] = {}; for (int c = 0; c < N.n; c++) {   // bitsliced popcount >= n/2+1 vs median wire
      V carry = w[c]; for (int i = 0; i < 6; i++) { V t = cnt[i] & carry; cnt[i] ^= carry; carry = t; } }
    long long thr = N.n / 2 + 1; V ge = V{};                    // ge = (popcount >= thr), via comparison of 6-bit counter
    V gt = V{}, eq = V{} + ~0ULL; for (int i = 5; i >= 0; i--) { V tb = V{} + (((thr >> i) & 1) ? ~0ULL : 0);
      gt |= eq & cnt[i] & ~tb; eq &= ~(cnt[i] ^ tb); } ge = gt | eq; ones = ge ^ w[N.n / 2];
    uint64_t any = 0; for (int i = 0; i < 8; i++) any |= ones[i]; bad += any != 0;
  }
  return bad;
}
int main() {
  Net nets[] = {{"median9 (Paeth/Devillard, 19 CE)", 9, {1,2,4,5,7,8,0,1,3,4,6,7,1,2,4,5,7,8,0,3,5,8,4,7,3,6,1,4,2,5,4,7,4,2,6,4,4,2}},
    {"median25 (OpenCV 4.x / Dobbelaere, 85 CE)", 25, {12,13,6,7,0,1,14,15,13,15,2,3,4,5,4,6,1,3,0,2,10,11,5,7,12,14,3,7,8,9,9,11,11,15,7,15,8,10,10,14,2,6,3,11,8,12,1,5,0,4,9,13,4,12,1,9,0,8,18,19,16,17,16,18,17,19,20,21,22,23,20,22,16,20,8,16,12,20,1,12,21,23,19,23,7,23,6,14,3,19,14,19,18,22,5,13,6,22,13,22,17,21,5,21,11,21,11,13,7,13,2,10,11,14,9,17,10,18,3,5,4,10,2,9,9,10,5,11,10,12,18,20,10,16,9,16,11,20,11,17,12,18,3,12,11,24,14,18,7,14,5,16,7,16,6,12,12,17,7,11,16,24,6,11,12,16,11,12,12,16}}};
  for (auto& N : nets) { auto t0 = std::chrono::steady_clock::now(); long long bad = verify(N, -1);
    double s = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
    int ce = N.ce.size() / 2, killed = 0; for (int d = 0; d < ce; d++) killed += verify(N, d) > 0;
    printf("%s: CE=%d minmax_naive=%d minmax_live=%d | 2^%d inputs in %.4fs -> %s | single-CE deletions caught: %d/%d\n",
           N.name, ce, 2 * ce, live_ops(N), N.n, s, bad ? "WRONG" : "CORRECT", killed, ce); }
}
