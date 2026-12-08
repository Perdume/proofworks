// Probe 3b: RS(10,4) encode throughput, one core: XOR schedule (bitmatrix packets) vs GFNI affine multiply.
// Build: g++ -O3 -march=native bench.cpp -o bench ; Run: ./bench schedule.txt
#include <immintrin.h>
#include <cstdio>
#include <cstdint>
#include <cstring>
#include <vector>
#include <chrono>
static uint8_t gmul(uint8_t a, uint8_t b) { uint8_t r = 0; while (b) { if (b & 1) r ^= a; a = (a << 1) ^ ((a & 0x80) ? 0x1d : 0); b >>= 1; } return r; }
static uint8_t ginv(uint8_t a) { for (int b = 1; b < 256; b++) if (gmul(a, b) == 1) return b; return 0; }
int main(int, char** argv) {
  const int K = 10, M = 4, B = 8192, P = B / 8, REP = 20000;      // 80 KiB stripe stays in L2
  FILE* f = fopen(argv[1], "r"); int nt; fscanf(f, "%d", &nt);
  std::vector<int> td(nt), ta(nt), tb(nt); for (int i = 0; i < nt; i++) fscanf(f, "%d %d %d", &td[i], &ta[i], &tb[i]);
  std::vector<std::vector<int>> out(32); char line[4096]; fgets(line, sizeof line, f);
  for (int r = 0; r < 32; r++) { fgets(line, sizeof line, f); int v, n; char* p = line; while (sscanf(p, "%d%n", &v, &n) == 1) { out[r].push_back(v); p += n; } }
  std::vector<uint8_t, std::allocator<uint8_t>> raw(((80 + nt) * P + 32 * P) + 64); uint8_t* buf = (uint8_t*)(((uintptr_t)raw.data() + 63) & ~(uintptr_t)63); for (int i = 0; i < K * B; i++) buf[i] = i * 2654435761u >> 13;
  auto pk = [&](int s) { return (__m512i*)&buf[(size_t)s * P]; }; uint8_t* par = &buf[(size_t)(80 + nt) * P];
  int xors = nt; for (auto& o : out) xors += o.size() - 1;
  auto t0 = std::chrono::steady_clock::now();
  for (int it = 0; it < REP; it++) {
    for (int i = 0; i < nt; i++) for (int w = 0; w < P / 64; w++) _mm512_store_si512(pk(td[i]) + w, _mm512_xor_si512(pk(ta[i])[w], pk(tb[i])[w]));
    for (int r = 0; r < 32; r++) for (int w = 0; w < P / 64; w++) { __m512i acc = pk(out[r][0])[w];
      for (size_t k = 1; k < out[r].size(); k++) acc = _mm512_xor_si512(acc, pk(out[r][k])[w]); _mm512_store_si512((__m512i*)(par + r * P) + w, acc); } }
  double sx = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
  uint64_t A[M][K];                                                   // GFNI: 8x8 bit-matrix of x -> c*x per coefficient
  for (int i = 0; i < M; i++) for (int j = 0; j < K; j++) { uint8_t c = ginv((K + i) ^ j); uint64_t a = 0;
    for (int bit = 0; bit < 8; bit++) { uint8_t row = 0; for (int k = 0; k < 8; k++) if ((gmul(c, 1 << k) >> bit) & 1) row |= 1 << k; a |= (uint64_t)row << (8 * (7 - bit)); } A[i][j] = a; }
  std::vector<uint8_t> gp(M * B); t0 = std::chrono::steady_clock::now();
  for (int it = 0; it < REP; it++) for (int w = 0; w < B / 64; w++) { __m512i acc[M] = {};
    for (int j = 0; j < K; j++) { __m512i d = _mm512_loadu_si512(&buf[j * B + w * 64]);
      for (int i = 0; i < M; i++) acc[i] = _mm512_xor_si512(acc[i], _mm512_gf2p8affine_epi64_epi8(d, _mm512_set1_epi64(A[i][j]), 0)); }
    for (int i = 0; i < M; i++) _mm512_storeu_si512(&gp[i * B + w * 64], acc[i]); }
  double sg = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
  int ok = 1; for (int i = 0; i < M; i++) for (int b = 0; b < 256; b++) { uint8_t e = 0; for (int j = 0; j < K; j++) e ^= gmul(ginv((K + i) ^ j), buf[j * B + b]); ok &= e == gp[i * B + b]; }
  double gb = (double)K * B * REP / 1e9;
  printf("RS(10,4) stripe=%d KiB x %d reps | XOR schedule (%d xors): %.2f GB/s | GFNI affine (40 mul): %.2f GB/s | gfni_check=%s\n",
         K * B / 1024, REP, xors, gb / sx, gb / sg, ok ? "OK" : "FAIL");
}
