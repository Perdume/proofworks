// selhunt: randomized search for median-selection networks under a care set
// (k sorted columns of height k, or no precondition), minimizing live min/max ops.
//
// State space: every admissible 0-1 input restricted to the two weight slices around the
// median (enough for monotone programs). A compare-exchange (a,b) maps each vector by
// swapping bits a,b when v[a]=1, v[b]=0. A network is done when some register equals the
// majority bit on every state. Each round: random greedy growth -> redundancy pruning ->
// liveness count. Rounds keep a prefix of the best network (SorterHunter style).
//
// build: g++ -O3 -march=native -o selhunt selhunt.cpp
// usage: selhunt k seconds seed [plain]
#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <random>
#include <vector>
using namespace std;
typedef uint64_t u64;

int n, k, thr;
vector<u64> init_states;
vector<char> target;  // majority bit per state

static inline void apply(vector<u64>& st, int a, int b) {
  u64 ma = 1ULL << a, mb = 1ULL << b;
  for (auto& v : st)
    if ((v & ma) && !(v & mb)) v ^= ma | mb;
}
// returns a register that equals the target on all states, or -1
static int solved(const vector<u64>& st, u64 cand_mask = ~0ULL) {
  u64 ok = cand_mask & ((n == 64) ? ~0ULL : ((1ULL << n) - 1));
  for (size_t s = 0; s < st.size() && ok; s++) ok &= target[s] ? st[s] : ~st[s];
  return ok ? __builtin_ctzll(ok) : -1;
}
static int live_ops(const vector<pair<int, int>>& net, int out) {
  vector<char> live(n, 0);
  live[out] = 1;
  int ops = 0;
  for (int i = (int)net.size() - 1; i >= 0; i--) {
    int a = net[i].first, b = net[i].second;
    int la = live[a], lb = live[b];
    ops += la + lb;
    live[a] = live[b] = (la | lb);
  }
  return ops;
}
static int check(const vector<pair<int, int>>& net) {
  vector<u64> st = init_states;
  for (auto& p : net) apply(st, p.first, p.second);
  return solved(st);
}

int main(int argc, char** argv) {
  k = atoi(argv[1]);
  double secs = atof(argv[2]);
  unsigned seed = atoi(argv[3]);
  bool plain = argc > 4;
  n = plain ? k : k * k;
  thr = (n + 1) / 2;
  // enumerate states
  if (plain) {
    for (u64 v = 0; v < (1ULL << n); v++) {
      int w = __builtin_popcountll(v);
      if (w == thr || w == thr - 1) { init_states.push_back(v); target.push_back(w >= thr); }
    }
  } else {
    vector<int> d(k, 0);
    while (true) {
      u64 v = 0; int w = 0;
      for (int c = 0; c < k; c++) { for (int j = k - d[c]; j < k; j++) v |= 1ULL << (c * k + j); w += d[c]; }
      if (w == thr || w == thr - 1) { init_states.push_back(v); target.push_back(w >= thr); }
      int c = 0;
      while (c < k && ++d[c] > k) d[c++] = 0;
      if (c == k) break;
    }
  }
  fprintf(stderr, "n=%d states=%zu\n", n, init_states.size());
  mt19937_64 rng(seed);
  vector<pair<int, int>> best;
  int best_live = 1 << 30, best_out = -1;
  auto t0 = chrono::steady_clock::now();
  long rounds = 0;
  while (chrono::duration<double>(chrono::steady_clock::now() - t0).count() < secs) {
    rounds++;
    vector<pair<int, int>> net;
    if (!best.empty() && rng() % 4) {  // keep a random prefix of the best network
      size_t keep = rng() % (best.size() + 1);
      net.assign(best.begin(), best.begin() + keep);
    }
    vector<u64> st = init_states;
    for (auto& p : net) apply(st, p.first, p.second);
    int out;
    int guard = 0;
    while ((out = solved(st)) < 0 && guard++ < 4000) {
      // registers that still vary
      u64 one = 0, zero = 0;
      for (auto v : st) { one |= v; zero |= ~v; }
      u64 varying = one & zero & ((1ULL << n) - 1);
      vector<int> vr;
      for (int r = 0; r < n; r++) if (varying >> r & 1) vr.push_back(r);
      if (vr.size() < 2) break;
      int a = vr[rng() % vr.size()], b = vr[rng() % vr.size()];
      if (a == b) continue;
      if (a > b) swap(a, b);  // min to the lower register
      u64 ma = 1ULL << a, mb = 1ULL << b;
      bool useful = false;
      for (auto v : st) if ((v & ma) && !(v & mb)) { useful = true; break; }
      if (!useful) continue;
      apply(st, a, b);
      net.push_back({a, b});
    }
    if (out < 0) continue;
    // prune redundant comparators (try each, last first)
    for (int i = (int)net.size() - 1; i >= 0; i--) {
      auto trial = net;
      trial.erase(trial.begin() + i);
      int o = check(trial);
      if (o >= 0) { net = trial; }
    }
    out = check(net);
    // pick the output register giving the fewest live ops
    vector<u64> st2 = init_states;
    for (auto& p : net) apply(st2, p.first, p.second);
    u64 okmask = (1ULL << n) - 1;
    for (size_t s = 0; s < st2.size(); s++) okmask &= target[s] ? st2[s] : ~st2[s];
    int lv = 1 << 30, lo = -1;
    for (int r = 0; r < n; r++) if (okmask >> r & 1) { int x = live_ops(net, r); if (x < lv) { lv = x; lo = r; } }
    // drop dead comparators entirely (both halves dead) to keep prefixes clean
    {
      vector<char> live(n, 0); live[lo] = 1; vector<pair<int, int>> kept;
      for (int i = (int)net.size() - 1; i >= 0; i--) {
        int a = net[i].first, b = net[i].second;
        if (live[a] | live[b]) { kept.push_back(net[i]); live[a] = live[b] = 1; }
      }
      reverse(kept.begin(), kept.end());
      net = kept;
    }
    if (lv < best_live || (lv == best_live && net.size() < best.size())) {
      if (lv < best_live)
        fprintf(stderr, "round %ld: live=%d ce=%zu out=%d (%.1fs)\n", rounds, lv, net.size(), lo,
                chrono::duration<double>(chrono::steady_clock::now() - t0).count());
      best_live = lv; best = net; best_out = lo;
    }
  }
  printf("# selhunt k=%d %s seed=%u rounds=%ld\n", k, plain ? "plain" : "cols", seed, rounds);
  printf("medianet 1\nname %s%d-selhunt\nn %d\n", plain ? "median" : "sel", plain ? n : k, n);
  if (plain) printf("pre none\n"); else printf("pre cols %d %d\n", k, k);
  printf("spec median\nlive %d\n", best_live);
  for (auto& p : best) printf("cx %d %d\n", p.first, p.second);
  printf("out %d\n", best_out);
}
