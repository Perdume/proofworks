// cgp: Cartesian genetic programming over AND/OR (= min/max) programs with free fan-out,
// for medians of few inputs (OP-08: median9 below 30 ops?).
//
// Genome: S node slots after the n inputs; slot j = (kind, a, b) with a, b < n + j, plus an
// output gene. Only nodes reachable from the output are "active"; their number is the live
// op count. A genome is correct if the output equals the majority bit on every 0-1 vector of
// weight k-1 or k (k = (n+1)/2); by monotonicity and the 0-1 principle that makes it a
// median program. Search: (1 + lambda) evolution strategy with neutral drift (Miller &
// Thomson; Vasicek & Sekanina's circuit minimisation): each child gets mutations until an
// active gene changes; a child replaces the parent if it is correct and has no more live ops.
// Inactive slots carry neutral genetic material. Restarts from the best genome after STALL
// generations without a new best.
//
// build: g++ -O3 -march=native -o cgp cgp.cpp
// usage: cgp N SLOTS SECONDS SEED [start.mm] [lambda] [stall]
//   start.mm: an SSA-convertible .mm file (cx/min/max) to seed the parent; otherwise the
//   search starts from random genomes until one is correct (feasible only for small N).
// prints every new best as an .mm program on stdout (lines starting with "#best").
#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <random>
#include <sstream>
#include <string>
#include <vector>
using namespace std;
typedef uint64_t u64;

int n, k, S, W;  // inputs, threshold, slots, words
vector<u64> X;   // n * W input planes
vector<u64> want;
vector<u64> validm;

struct G {
  vector<uint8_t> kind;  // 0 AND (min), 1 OR (max)
  vector<int> a, b;
  int out;
};

mt19937_64 rng;
static inline int rnd(int m) { return (int)(rng() % (u64)m); }

static void active(const G& g, vector<char>& act) {
  act.assign(n + S, 0);
  act[g.out] = 1;
  for (int j = n + S - 1; j >= n; j--)
    if (act[j]) act[g.a[j - n]] = act[g.b[j - n]] = 1;
}
static int live(const G& g, vector<char>& act) {
  active(g, act);
  int c = 0;
  for (int j = n; j < n + S; j++) c += act[j];
  return c;
}
static vector<u64> V;
static bool correct(const G& g, const vector<char>& act) {
  if (g.out < n) return false;
  for (int j = n; j < n + S; j++) {
    if (!act[j]) continue;
    const u64* x = &V[(size_t)g.a[j - n] * W];
    const u64* y = &V[(size_t)g.b[j - n] * W];
    u64* d = &V[(size_t)j * W];
    if (g.kind[j - n])
      for (int w = 0; w < W; w++) d[w] = x[w] | y[w];
    else
      for (int w = 0; w < W; w++) d[w] = x[w] & y[w];
  }
  const u64* o = &V[(size_t)g.out * W];
  for (int w = 0; w < W; w++)
    if ((o[w] ^ want[w]) & validm[w]) return false;
  return true;
}
static void mutate(G& g, const vector<char>& act) {
  // mutate random genes until an active gene changed
  while (true) {
    int r = rnd(3 * S + 1);
    if (r == 3 * S) {
      int o = n + rnd(S);
      bool ch = o != g.out;
      g.out = o;
      if (ch) return;
      continue;
    }
    int j = r / 3, f = r % 3;
    bool was = act[n + j];
    if (f == 0) {
      g.kind[j] ^= 1;
    } else {
      int v = rnd(n + j);
      if (f == 1) g.a[j] = v; else g.b[j] = v;
    }
    if (was) return;
  }
}
static string to_mm(const G& g, const vector<char>& act, int lv, const string& note) {
  // renumber active nodes to SSA registers n, n+1, ...
  vector<int> id(n + S, -1);
  for (int i = 0; i < n; i++) id[i] = i;
  int nx = n;
  ostringstream os;
  os << "# " << note << "\nmedianet 1\nname median" << n << "-cgp\nn " << n << "\npre none\nspec median\nlive " << lv << "\n";
  for (int j = n; j < n + S; j++) {
    if (!act[j]) continue;
    id[j] = nx++;
    os << (g.kind[j - n] ? "max " : "min ") << id[j] << " " << id[g.a[j - n]] << " " << id[g.b[j - n]] << "\n";
  }
  os << "out " << id[g.out] << "\n";
  return os.str();
}

int main(int argc, char** argv) {
  if (argc < 5) {
    fprintf(stderr, "usage: cgp N SLOTS SECONDS SEED [start.mm] [lambda] [stall]\n");
    return 2;
  }
  n = atoi(argv[1]);
  S = atoi(argv[2]);
  double secs = atof(argv[3]);
  u64 seed = atoll(argv[4]);
  string start = argc > 5 ? argv[5] : "";
  int lambda = argc > 6 ? atoi(argv[6]) : 4;
  long stall = argc > 7 ? atol(argv[7]) : 2000000;
  rng.seed(seed);
  k = (n + 1) / 2;
  vector<u64> rows;
  for (u64 v = 0; v < (1ULL << n); v++) {
    int w = __builtin_popcountll(v);
    if (w == k - 1 || w == k) rows.push_back(v);
  }
  W = (rows.size() + 63) / 64;
  X.assign((size_t)n * W, 0);
  want.assign(W, 0);
  validm.assign(W, 0);
  for (size_t r = 0; r < rows.size(); r++) {
    for (int j = 0; j < n; j++)
      if (rows[r] >> j & 1) X[(size_t)j * W + r / 64] |= 1ULL << (r % 64);
    if (__builtin_popcountll(rows[r]) >= k) want[r / 64] |= 1ULL << (r % 64);
    validm[r / 64] |= 1ULL << (r % 64);
  }
  V.assign((size_t)(n + S) * W, 0);
  memcpy(V.data(), X.data(), (size_t)n * W * 8);

  G par;
  par.kind.resize(S);
  par.a.resize(S);
  par.b.resize(S);
  for (int j = 0; j < S; j++) {
    par.kind[j] = rnd(2);
    par.a[j] = rnd(n + j);
    par.b[j] = rnd(n + j);
  }
  par.out = n + S - 1;
  vector<char> act;
  if (!start.empty()) {
    // parse cx/min/max lines into SSA nodes in the first slots
    ifstream in(start);
    string line;
    vector<int> cur(4096);
    for (int i = 0; i < 4096; i++) cur[i] = i < n ? i : -1;
    int slot = 0, outreg = -1;
    while (getline(in, line)) {
      auto h = line.find('#');
      if (h != string::npos) line = line.substr(0, h);
      istringstream is(line);
      string kw;
      if (!(is >> kw)) continue;
      if (kw == "cx") {
        int a, b;
        is >> a >> b;
        int ra = cur[a], rb = cur[b];
        par.kind[slot] = 0; par.a[slot] = ra; par.b[slot] = rb; cur[a] = n + slot++;
        par.kind[slot] = 1; par.a[slot] = ra; par.b[slot] = rb; cur[b] = n + slot++;
      } else if (kw == "min" || kw == "max") {
        int d, a, b;
        is >> d >> a >> b;
        par.kind[slot] = kw == "max"; par.a[slot] = cur[a]; par.b[slot] = cur[b];
        cur[d] = n + slot++;
      } else if (kw == "out") {
        is >> outreg;
      }
      if (slot > S) { fprintf(stderr, "start program needs more than %d slots\n", S); return 2; }
    }
    par.out = cur[outreg];
    // move the seeded nodes to random positions? keep them first; fill the rest randomly
  }
  int plive = live(par, act);
  bool pok = correct(par, act);
  long gen = 0, evals = 0, accepted = 0;
  auto t0 = chrono::steady_clock::now();
  auto el = [&] { return chrono::duration<double>(chrono::steady_clock::now() - t0).count(); };
  // phase 1 (no start): find any correct genome by minimising wrong rows
  if (!pok) {
    fprintf(stderr, "no correct start: random restarts are not implemented; give start.mm\n");
    return 2;
  }
  G best = par;
  int blive = plive;
  printf("start live=%d slots=%d rows=%zu lambda=%d seed=%llu\n", plive, S, rows.size(), lambda,
         (unsigned long long)seed);
  fflush(stdout);
  long since = 0;
  double last = 0;
  vector<char> cact;
  while (el() < secs) {
    gen++;
    G bestc;
    int bl = 1 << 30;
    bool any = false;
    for (int c = 0; c < lambda; c++) {
      G ch = par;
      active(par, act);
      mutate(ch, act);
      int lv = live(ch, cact);
      evals++;
      if (lv > plive) continue;
      if (!correct(ch, cact)) continue;
      if (lv <= bl) { bl = lv; bestc = ch; any = true; }
    }
    if (any) { par = bestc; plive = bl; accepted++; }
    if (plive < blive) {
      blive = plive;
      best = par;
      since = 0;
      live(best, act);
      printf("#best live=%d gen=%ld evals=%ld t=%.1fs\n%s", blive, gen, evals, el(),
             to_mm(best, act, blive, "cgp.cpp: CGP neutral search, seed " + to_string(seed)).c_str());
      fflush(stdout);
    } else if (++since > stall) {
      par = best;
      plive = blive;
      since = 0;
    }
    if (el() - last > 300) {
      last = el();
      printf("progress t=%.0fs gen=%ld evals=%ld accepted=%ld best=%d cur=%d\n", el(), gen, evals, accepted, blive, plive);
      fflush(stdout);
    }
  }
  printf("done live=%d gen=%ld evals=%ld accepted=%ld t=%.0fs\n", blive, gen, evals, accepted, el());
  return 0;
}
