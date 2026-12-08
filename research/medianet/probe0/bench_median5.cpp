// Probe 2c: 5x5 median filter on an 8-bit 4096x4096 image, one core.
// (a) 85-CE median network (OpenCV/Dobbelaere) on 64-pixel u8 vectors, dead halves removed by the compiler
// (b) Huang sliding histogram (the O(r)-per-pixel family used by e.g. imageproc). Outputs are cross-checked.
#include <cstdio>
#include <cstdint>
#include <cstring>
#include <vector>
#include <chrono>
typedef uint8_t V __attribute__((vector_size(64)));
static const int CE[] = {12,13,6,7,0,1,14,15,13,15,2,3,4,5,4,6,1,3,0,2,10,11,5,7,12,14,3,7,8,9,9,11,11,15,7,15,8,10,10,14,2,6,3,11,8,12,1,5,0,4,9,13,4,12,1,9,0,8,18,19,16,17,16,18,17,19,20,21,22,23,20,22,16,20,8,16,12,20,1,12,21,23,19,23,7,23,6,14,3,19,14,19,18,22,5,13,6,22,13,22,17,21,5,21,11,21,11,13,7,13,2,10,11,14,9,17,10,18,3,5,4,10,2,9,9,10,5,11,10,12,18,20,10,16,9,16,11,20,11,17,12,18,3,12,11,24,14,18,7,14,5,16,7,16,6,12,12,17,7,11,16,24,6,11,12,16,11,12,12,16};
int main() {
  const int W = 4096, H = 4096; std::vector<uint8_t> img(W * H), a(W * H), b(W * H);
  uint32_t s = 12345; for (auto& p : img) { s = s * 1664525 + 1013904223; p = s >> 24; }
  auto t0 = std::chrono::steady_clock::now();
  for (int y = 2; y < H - 2; y++) for (int x = 2; x + 64 <= W - 2; x += 64) {   // interior, 64 pixels per step
    V p[25]; for (int k = 0; k < 25; k++) memcpy(&p[k], &img[(y + k / 5 - 2) * W + x + k % 5 - 2], 64);
    for (int i = 0; i < 170; i += 2) { V u = p[CE[i]], v = p[CE[i + 1]]; p[CE[i]] = u < v ? u : v; p[CE[i + 1]] = u < v ? v : u; }
    memcpy(&a[y * W + x], &p[12], 64); }
  double ta = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
  t0 = std::chrono::steady_clock::now();
  for (int y = 2; y < H - 2; y++) { int h[256] = {0}, m = 0, lt = 0;               // lt = #values < m
    for (int dy = -2; dy <= 2; dy++) for (int dx = 0; dx < 5; dx++) h[img[(y + dy) * W + dx]]++;
    for (int x = 2; x < W - 2; x++) {
      if (x > 2) for (int dy = -2; dy <= 2; dy++) { int o = img[(y + dy) * W + x - 3], n = img[(y + dy) * W + x + 2];
        h[o]--; lt -= o < m; h[n]++; lt += n < m; }
      while (lt > 12) { m--; lt -= h[m]; }
      while (lt + h[m] <= 12) { lt += h[m]; m++; }
      b[y * W + x] = m; } }
  double tb = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
  long long diff = 0; for (int y = 2; y < H - 2; y++) for (int x = 2; x + 64 <= W - 2; x++) diff += a[y * W + x] != b[y * W + x];
  double mp = (H - 4.0) * (W - 4.0) / 1e6;
  printf("5x5 median u8 %dx%d: network(146 live min/max, 64 lanes) %.1f ms = %.0f Mpix/s | Huang histogram %.1f ms = %.0f Mpix/s | speedup %.1fx | mismatches=%lld\n",
         W, H, ta * 1e3, mp / ta, tb * 1e3, mp / tb, tb / ta, diff);
}
