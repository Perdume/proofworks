// carebits: bit-parallel care-set backend for window resynthesis of large min/max programs
// (OP-08: median25 has 10,400,600 care vectors, too many for resynth.py's numpy path).
//
// The care set is every admissible 0-1 vector of weight k-1 or k (k = (n+1)/2), packed
// 64 vectors per u64 word, one bit plane per input. A program is SSA: value i < n is an
// input, value n+j is op j = (kind[j] ? OR : AND)(a[j], b[j]).
//
// Window analysis (cb_analyze) returns, for every window-input pattern that occurs on a
// care vector where some forced combination of the window outputs breaks the final answer,
// the bitmask of output combinations that break it (observability don't-cares). Patterns
// that never constrain the window are left out: a replacement may do anything there.
// Work is done in blocks of BLK words so the fan-out cone stays in cache, split across
// threads.
//
// build: g++ -O3 -march=native -shared -fPIC -pthread -o libcarebits.so carebits.cpp
// Loaded by resynth3.py through ctypes.
#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <thread>
#include <vector>
using namespace std;
typedef uint64_t u64;

static const int BLK = 64;  // words per block (4096 vectors)

struct CB {
  int n, k;
  long rows, words;
  vector<u64> X;     // n * words input planes
  vector<u64> want;  // words: majority bit
  vector<u64> valid; // words: 1 = a real care vector (not padding)
  vector<u64> V;     // (n + nops) * words, last full evaluation
  int nvals = 0;
};

// cols = 0: all vectors of weight k-1, k over n inputs. cols > 0: cols sorted columns of
// height h (column-major, ascending), n = cols * h.
extern "C" void* cb_new(int n, int cols, int h) {
  CB* c = new CB();
  c->n = n;
  c->k = (n + 1) / 2;
  vector<u64> codes;
  if (cols == 0) {
    for (int w = c->k - 1; w <= c->k; w++) {
      if (w <= 0) continue;
      u64 v = (1ULL << w) - 1, lim = 1ULL << n;
      while (v < lim) {
        codes.push_back(v);
        u64 t = v | (v - 1);
        v = (t + 1) | (((~t & -~t) - 1) >> (__builtin_ctzll(v) + 1));
      }
    }
  } else {
    vector<int> st(cols, 0);
    while (true) {
      int s = 0;
      for (int x : st) s += x;
      if (s == c->k - 1 || s == c->k) {
        u64 v = 0;
        for (int ci = 0; ci < cols; ci++)
          for (int r = h - st[ci]; r < h; r++) v |= 1ULL << (ci * h + r);
        codes.push_back(v);
      }
      int i = 0;
      while (i < cols && st[i] == h) st[i++] = 0;
      if (i == cols) break;
      st[i]++;
    }
  }
  c->rows = codes.size();
  c->words = (c->rows + 63) / 64;
  c->words = (c->words + BLK - 1) / BLK * BLK;
  c->X.assign((size_t)n * c->words, 0);
  c->want.assign(c->words, 0);
  c->valid.assign(c->words, 0);
  for (long r = 0; r < c->rows; r++) {
    u64 v = codes[r];
    long w = r >> 6;
    u64 bit = 1ULL << (r & 63);
    for (int j = 0; j < n; j++)
      if (v >> j & 1) c->X[(size_t)j * c->words + w] |= bit;
    if (__builtin_popcountll(v) >= c->k) c->want[w] |= bit;
    c->valid[w] |= bit;
  }
  // padding vectors are all zero with want 0: every AND/OR program is right there, and
  // cb_analyze masks them out
  return c;
}

extern "C" long cb_rows(void* p) { return ((CB*)p)->rows; }
extern "C" long cb_words(void* p) { return ((CB*)p)->words; }

static void eval_range(CB* c, int nops, const int* kind, const int* a, const int* b, long w0, long w1) {
  long W = c->words;
  for (int j = 0; j < nops; j++) {
    u64* d = &c->V[(size_t)(c->n + j) * W];
    const u64* x = &c->V[(size_t)a[j] * W];
    const u64* y = &c->V[(size_t)b[j] * W];
    if (kind[j])
      for (long w = w0; w < w1; w++) d[w] = x[w] | y[w];
    else
      for (long w = w0; w < w1; w++) d[w] = x[w] & y[w];
  }
}

template <class F>
static void par(int threads, long nblocks, F f) {
  if (threads <= 1) {
    f(0, 0, nblocks);
    return;
  }
  vector<thread> ts;
  for (int t = 0; t < threads; t++) {
    long b0 = nblocks * t / threads, b1 = nblocks * (t + 1) / threads;
    ts.emplace_back([=] { f(t, b0, b1); });
  }
  for (auto& t : ts) t.join();
}

// full evaluation into V; returns 1 if value `out` equals the majority on every care vector
extern "C" int cb_eval(void* p, int nops, const int* kind, const int* a, const int* b, int out, int threads) {
  CB* c = (CB*)p;
  long W = c->words;
  c->nvals = c->n + nops;
  if (c->V.size() < (size_t)c->nvals * W) c->V.resize((size_t)c->nvals * W);
  memcpy(c->V.data(), c->X.data(), (size_t)c->n * W * 8);
  long nb = W / BLK;
  par(threads, nb, [&](int, long b0, long b1) {
    for (long bl = b0; bl < b1; bl++) eval_range(c, nops, kind, a, b, bl * BLK, (bl + 1) * BLK);
  });
  const u64* o = &c->V[(size_t)out * W];
  for (long w = 0; w < W; w++)
    if (o[w] != c->want[w]) return 0;
  return 1;
}

// copy one value's bit plane (after cb_eval) into dst (words u64)
extern "C" void cb_value(void* p, int v, u64* dst) {
  CB* c = (CB*)p;
  memcpy(dst, &c->V[(size_t)v * c->words], c->words * 8);
}

// Fan-out cone of a set of values: ops (indices) that depend on any of them, in order.
static vector<int> cone_ops(int n, int nops, const int* a, const int* b, const vector<int>& src) {
  vector<char> in(n + nops, 0);
  for (int v : src) in[v] = 1;
  vector<int> ops;
  for (int j = 0; j < nops; j++)
    if (!in[n + j] && (in[a[j]] || in[b[j]])) {
      in[n + j] = 1;
      ops.push_back(j);
    }
  return ops;
}

// Window analysis on the program evaluated by the last cb_eval. ins[m] window inputs,
// outs[o] window outputs (o <= 5), out = program output. Only blocks with index % stride
// == phase are scanned (stride 1 = exact). Writes up to maxp entries: codes[i] (window
// input pattern, bit j = value of ins[j]) and bad[i] (bit c set = forcing the outputs to
// combo c, bit j of c = outs[j], gives a wrong answer on some vector with this pattern).
// Returns the number of entries, or -1 if more than maxp.
extern "C" long cb_analyze(void* p, int nops, const int* kind, const int* a, const int* b, int out, int m,
                const int* ins, int o, const int* outs, int stride, int phase, int threads,
                long maxp, uint32_t* codes, uint32_t* bad) {
  CB* c = (CB*)p;
  long W = c->words;
  int n = c->n;
  vector<int> src(outs, outs + o);
  vector<int> cops = cone_ops(n, nops, a, b, src);
  int ncomb = 1 << o;
  // local index of every value touched by the cone: forced outs + cone ops
  vector<int> loc(n + nops, -1);
  int nl = 0;
  for (int v : src) loc[v] = nl++;
  for (int j : cops) loc[n + j] = nl++;
  bool out_in_cone = loc[out] >= 0;
  size_t P = (size_t)1 << m;
  int T = max(1, threads);
  vector<vector<uint32_t>> badt(T, vector<uint32_t>(P, 0));
  long nb = W / BLK;
  par(T, nb, [&](int t, long b0, long b1) {
    vector<u64> F((size_t)nl * BLK);
    vector<u64> badw((size_t)ncomb * BLK);
    uint32_t* bm = badt[t].data();
    for (long bl = b0; bl < b1; bl++) {
      if (bl % stride != phase) continue;
      long w0 = bl * BLK;
      u64 any[BLK];
      memset(any, 0, sizeof any);
      for (int cb = 0; cb < ncomb; cb++) {
        for (int j = 0; j < o; j++) {
          u64 val = (cb >> j & 1) ? ~0ULL : 0ULL;
          u64* d = &F[(size_t)j * BLK];
          for (int w = 0; w < BLK; w++) d[w] = val;
        }
        for (int j : cops) {
          int la = loc[a[j]], lb = loc[b[j]];
          const u64* x = la >= 0 ? &F[(size_t)la * BLK] : &c->V[(size_t)a[j] * W + w0];
          const u64* y = lb >= 0 ? &F[(size_t)lb * BLK] : &c->V[(size_t)b[j] * W + w0];
          u64* d = &F[(size_t)loc[n + j] * BLK];
          if (kind[j])
            for (int w = 0; w < BLK; w++) d[w] = x[w] | y[w];
          else
            for (int w = 0; w < BLK; w++) d[w] = x[w] & y[w];
        }
        const u64* fo = out_in_cone ? &F[(size_t)loc[out] * BLK] : &c->V[(size_t)out * W + w0];
        u64* bw = &badw[(size_t)cb * BLK];
        for (int w = 0; w < BLK; w++) {
          bw[w] = (fo[w] ^ c->want[w0 + w]) & c->valid[w0 + w];
          any[w] |= bw[w];
        }
      }
      for (int w = 0; w < BLK; w++) {
        u64 msk = any[w];
        if (!msk) continue;
        u64 inw[32];
        for (int j = 0; j < m; j++) inw[j] = c->V[(size_t)ins[j] * W + w0 + w];
        while (msk) {
          int i = __builtin_ctzll(msk);
          msk &= msk - 1;
          uint32_t code = 0;
          for (int j = 0; j < m; j++) code |= (uint32_t)(inw[j] >> i & 1) << j;
          uint32_t bb = 0;
          for (int cb = 0; cb < ncomb; cb++) bb |= (uint32_t)(badw[(size_t)cb * BLK + w] >> i & 1) << cb;
          bm[code] |= bb;
        }
      }
    }
  });
  long cnt = 0;
  for (size_t q = 0; q < P; q++) {
    uint32_t bb = 0;
    for (int t = 0; t < T; t++) bb |= badt[t][q];
    if (!bb) continue;
    if (cnt >= maxp) return -1;
    codes[cnt] = (uint32_t)q;
    bad[cnt] = bb;
    cnt++;
  }
  return cnt;
}

// Observability: for every op j, the number of scanned care vectors on which the output
// changes when op j's value is flipped (forced to 0 vs 1). Uses the last cb_eval.
extern "C" void cb_observe(void* p, int nops, const int* kind, const int* a, const int* b, int out, int stride,
                int threads, double* frac) {
  CB* c = (CB*)p;
  long W = c->words;
  int n = c->n;
  long nb = W / BLK;
  int T = max(1, threads);
  vector<vector<long>> cnt(T, vector<long>(nops, 0));
  vector<vector<int>> cones(nops);
  for (int j = 0; j < nops; j++) cones[j] = cone_ops(n, nops, a, b, vector<int>{n + j});
  long scanned = 0;
  for (long bl = 0; bl < nb; bl += stride)
    for (int w = 0; w < BLK; w++) scanned += __builtin_popcountll(c->valid[bl * BLK + w]);
  par(T, nb, [&](int t, long b0, long b1) {
    vector<u64> F((size_t)(n + nops) * BLK);
    vector<int> loc(n + nops);
    for (long bl = b0; bl < b1; bl++) {
      if (bl % stride) continue;
      long w0 = bl * BLK;
      for (int j = 0; j < nops; j++) {
        u64 res[2][BLK];
        for (int f = 0; f < 2; f++) {
          fill(loc.begin(), loc.end(), -1);
          int nl = 0;
          loc[n + j] = nl++;
          for (int w = 0; w < BLK; w++) F[w] = f ? ~0ULL : 0;
          for (int q : cones[j]) {
            int la = loc[a[q]], lb = loc[b[q]];
            const u64* x = la >= 0 ? &F[(size_t)la * BLK] : &c->V[(size_t)a[q] * W + w0];
            const u64* y = lb >= 0 ? &F[(size_t)lb * BLK] : &c->V[(size_t)b[q] * W + w0];
            loc[n + q] = nl;
            u64* d = &F[(size_t)nl++ * BLK];
            if (kind[q])
              for (int w = 0; w < BLK; w++) d[w] = x[w] | y[w];
            else
              for (int w = 0; w < BLK; w++) d[w] = x[w] & y[w];
          }
          const u64* fo = loc[out] >= 0 ? &F[(size_t)loc[out] * BLK] : &c->V[(size_t)out * W + w0];
          memcpy(res[f], fo, sizeof res[f]);
        }
        long s = 0;
        for (int w = 0; w < BLK; w++) s += __builtin_popcountll((res[0][w] ^ res[1][w]) & c->valid[w0 + w]);
        cnt[t][j] += s;
      }
    }
  });
  double tot = (double)scanned;
  for (int j = 0; j < nops; j++) {
    long s = 0;
    for (int t = 0; t < T; t++) s += cnt[t][j];
    frac[j] = s / tot;
  }
}

extern "C" void cb_free(void* p) { delete (CB*)p; }

// Global resubstitution with complete observability don't-cares (OP-08). For op value v:
// C = care vectors on which flipping v flips the output (uses the last cb_eval). Candidates
// that equal v on every vector of C, built from values outside v's fan-out cone:
//   type 0: an existing value u;  type 1/2: AND/OR(u, w) of two existing values.
// Writes up to maxres candidates (type, u, w); returns their number.
extern "C" long cb_resub(void* p, int nops, const int* kind, const int* a, const int* b, int out, int v,
                         int pairs, long maxres, int* rt, int* ru, int* rw) {
  CB* c = (CB*)p;
  long W = c->words;
  int n = c->n;
  int nv = n + nops;
  vector<int> cone = cone_ops(n, nops, a, b, vector<int>{v});
  vector<char> tfo(nv, 0);
  tfo[v] = 1;
  for (int q : cone) tfo[n + q] = 1;
  // care mask
  vector<u64> C(W);
  long nb = W / BLK;
  {
    vector<u64> F((size_t)(cone.size() + 1) * BLK);
    vector<int> loc(nv, -1);
    loc[v] = 0;
    int nl = 1;
    for (int q : cone) loc[n + q] = nl++;
    for (long bl = 0; bl < nb; bl++) {
      long w0 = bl * BLK;
      u64 res[2][BLK];
      for (int f = 0; f < 2; f++) {
        for (int w = 0; w < BLK; w++) F[w] = f ? ~0ULL : 0;
        for (int q : cone) {
          int la = loc[a[q]], lb = loc[b[q]];
          const u64* x = la >= 0 ? &F[(size_t)la * BLK] : &c->V[(size_t)a[q] * W + w0];
          const u64* y = lb >= 0 ? &F[(size_t)lb * BLK] : &c->V[(size_t)b[q] * W + w0];
          u64* d = &F[(size_t)loc[n + q] * BLK];
          if (kind[q])
            for (int w = 0; w < BLK; w++) d[w] = x[w] | y[w];
          else
            for (int w = 0; w < BLK; w++) d[w] = x[w] & y[w];
        }
        const u64* fo = loc[out] >= 0 ? &F[(size_t)loc[out] * BLK] : &c->V[(size_t)out * W + w0];
        memcpy(res[f], fo, sizeof res[f]);
      }
      for (int w = 0; w < BLK; w++) C[w0 + w] = (res[0][w] ^ res[1][w]) & c->valid[w0 + w];
    }
  }
  // words where C is nonzero, ordered so that the most constraining come first
  vector<long> idx;
  for (long w = 0; w < W; w++)
    if (C[w]) idx.push_back(w);
  const u64* tv = &c->V[(size_t)v * W];
  long cnt = 0;
  auto ok1 = [&](int u) {
    const u64* x = &c->V[(size_t)u * W];
    for (long w : idx)
      if ((x[w] ^ tv[w]) & C[w]) return false;
    return true;
  };
  for (int u = 0; u < nv && cnt < maxres; u++)
    if (!tfo[u] && ok1(u)) { rt[cnt] = 0; ru[cnt] = u; rw[cnt] = u; cnt++; }
  if (!pairs) return cnt;
  // pair candidates: AND(u, w) must be >= v on C (both u, w >= v there where v = 1) etc.
  // prefilter: for AND, u and w must be 1 wherever v = 1 on C; for OR, 0 wherever v = 0.
  vector<int> up, dn;  // up: u >= v on C (AND operands), dn: u <= v on C (OR operands)
  for (int u = 0; u < nv; u++) {
    if (tfo[u]) continue;
    const u64* x = &c->V[(size_t)u * W];
    bool ge = true, le = true;
    for (long w : idx) {
      if (tv[w] & C[w] & ~x[w]) ge = false;
      if (~tv[w] & C[w] & x[w]) le = false;
      if (!ge && !le) break;
    }
    if (ge) up.push_back(u);
    if (le) dn.push_back(u);
  }
  for (int t = 1; t <= 2; t++) {
    vector<int>& L = t == 1 ? up : dn;
    for (size_t i = 0; i < L.size() && cnt < maxres; i++)
      for (size_t j = i + 1; j < L.size() && cnt < maxres; j++) {
        const u64* x = &c->V[(size_t)L[i] * W];
        const u64* y = &c->V[(size_t)L[j] * W];
        bool good = true;
        for (long w : idx) {
          u64 g = t == 1 ? (x[w] & y[w]) : (x[w] | y[w]);
          if ((g ^ tv[w]) & C[w]) { good = false; break; }
        }
        if (good) { rt[cnt] = t; ru[cnt] = L[i]; rw[cnt] = L[j]; cnt++; }
      }
  }
  return cnt;
}
