// Simulated annealing for sequence covering arrays SCA(N; 3, v).
// State: N permutations of v events. Cost: number of ordered triples (a,b,c)
// that no row contains as a subsequence. Move: take one event out of a row
// and reinsert it at another position. Only the C(v-1, 2) triples that
// contain the moved event change, so a move costs O(v^2).
//
//   sca_anneal N v seconds seed [T0] [out_file]
// Prints the best cost found; writes the array (one row per line) to
// out_file when the cost reaches 0 (or always, with SCA_WRITE_BEST=1, for
// the large-neighbourhood search in lns.py).
#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <random>
#include <vector>

static int N, V;
static std::vector<std::vector<int>> row, pos;  // row[r][i] = event, pos[r][e] = index
static std::vector<int> cov;                    // cov[(a*V+b)*V+c] = rows covering (a,b,c)
static int uncovered;

static inline int tid(int a, int b, int c) { return (a * V + b) * V + c; }

// add (+1) or remove (-1) the triples of row r that contain event e
static void touch(int r, int e, int d) {
    const std::vector<int>& p = pos[r];
    int pe = p[e];
    for (int b = 0; b < V; b++) {
        if (b == e) continue;
        for (int c = b + 1; c < V; c++) {
            if (c == e) continue;
            // order of {e,b,c} in row r
            int x = e, y = b, z = c;
            int px = pe, py = p[b], pz = p[c];
            // sort three by position
            if (py < px) { std::swap(x, y); std::swap(px, py); }
            if (pz < py) { std::swap(y, z); std::swap(py, pz); }
            if (py < px) { std::swap(x, y); std::swap(px, py); }
            int& k = cov[tid(x, y, z)];
            if (d > 0) { if (k == 0) uncovered--; k++; }
            else { k--; if (k == 0) uncovered++; }
        }
    }
}

static void move_ev(int r, int from, int to) {
    std::vector<int>& R = row[r];
    int e = R[from];
    if (from < to) for (int i = from; i < to; i++) { R[i] = R[i + 1]; pos[r][R[i]] = i; }
    else for (int i = from; i > to; i--) { R[i] = R[i - 1]; pos[r][R[i]] = i; }
    R[to] = e; pos[r][e] = to;
}

int main(int argc, char** argv) {
    if (argc < 5) { fprintf(stderr, "usage: sca_anneal N v seconds seed [T0] [out]\n"); return 2; }
    N = atoi(argv[1]); V = atoi(argv[2]);
    double secs = atof(argv[3]);
    unsigned seed = (unsigned)atoi(argv[4]);
    double T0 = argc > 5 ? atof(argv[5]) : 1.0;
    const char* out = argc > 6 ? argv[6] : nullptr;
    std::mt19937_64 rng(seed);
    row.assign(N, std::vector<int>(V)); pos.assign(N, std::vector<int>(V));
    for (int r = 0; r < N; r++) {
        for (int i = 0; i < V; i++) row[r][i] = i;
        if (r > 0) std::shuffle(row[r].begin(), row[r].end(), rng);
        for (int i = 0; i < V; i++) pos[r][row[r][i]] = i;
    }
    cov.assign(V * V * V, 0);
    uncovered = V * (V - 1) * (V - 2);
    for (int r = 0; r < N; r++)
        for (int i = 0; i < V; i++)
            for (int j = i + 1; j < V; j++)
                for (int k = j + 1; k < V; k++) {
                    int& c = cov[tid(row[r][i], row[r][j], row[r][k])];
                    if (c == 0) uncovered--;
                    c++;
                }
    int best = uncovered;
    std::vector<std::vector<int>> bestrow = row;
    auto t0 = std::chrono::steady_clock::now();
    std::uniform_real_distribution<double> U(0, 1);
    long long it = 0;
    double T = T0;
    long long since_improve = 0;
    while (true) {
        if ((it & 0xfff) == 0) {
            double el = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
            if (el > secs || best == 0) break;
            // reheat if stuck
            T = T0 * std::pow(0.05, std::fmod(el, 30.0) / 30.0);
        }
        it++;
        int r = 1 + (int)(rng() % (N - 1));
        int from = (int)(rng() % V), to = (int)(rng() % V);
        if (from == to) continue;
        int e = row[r][from];
        int before = uncovered;
        touch(r, e, -1);
        move_ev(r, from, to);
        touch(r, e, +1);
        int delta = uncovered - before;
        if (delta <= 0 || U(rng) < std::exp(-delta / T)) {
            if (uncovered < best) { best = uncovered; bestrow = row; since_improve = 0; }
        } else {
            touch(r, e, -1);
            move_ev(r, to, from);
            touch(r, e, +1);
        }
        since_improve++;
    }
    double el = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
    printf("N=%d v=%d seed=%u best_uncovered=%d iters=%lld secs=%.1f rate=%.2fM/s\n", N, V, seed, best, it, el,
           it / el / 1e6);
    if (out && (best == 0 || getenv("SCA_WRITE_BEST"))) {
        FILE* f = fopen(out, "w");
        for (auto& R : bestrow) {
            for (int i = 0; i < V; i++) fprintf(f, "%d%c", R[i], i + 1 < V ? ' ' : '\n');
        }
        fclose(f);
    }
    return best == 0 ? 0 : 1;
}
