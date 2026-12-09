// TabuCol (Hertz & de Werra 1987, Galinier-Hao tenure) for k-coloring a graph.
// stdin: "n m k" then m lines "i j" (0-based). Args: max_iters seed restarts.
// Prints "FOUND it" and the coloring, or "NOTFOUND best_conflicts".
#include <cstdio>
#include <cstdlib>
#include <vector>
#include <random>
#include <cstring>
using namespace std;
int main(int argc, char** argv) {
    long long maxit = argc > 1 ? atoll(argv[1]) : 10000000;
    unsigned seed = argc > 2 ? atoi(argv[2]) : 1;
    int restarts = argc > 3 ? atoi(argv[3]) : 1;
    int n, m, k;
    if (scanf("%d %d %d", &n, &m, &k) != 3) return 2;
    vector<vector<int>> adj(n);
    for (int e = 0; e < m; e++) { int i, j; if (scanf("%d %d", &i, &j) != 2) return 2; adj[i].push_back(j); adj[j].push_back(i); }
    mt19937_64 rng(seed);
    int best_overall = 1 << 30;
    for (int r = 0; r < restarts; r++) {
        vector<int> col(n);
        for (auto& c : col) c = rng() % k;
        // gamma[v*k+c] = number of neighbors of v with color c
        vector<int> gamma((size_t)n * k, 0);
        for (int v = 0; v < n; v++) for (int u : adj[v]) gamma[(size_t)v * k + col[u]]++;
        int conf = 0;
        for (int v = 0; v < n; v++) conf += gamma[(size_t)v * k + col[v]];
        conf /= 2;
        vector<long long> tabu((size_t)n * k, 0);
        int best = conf;
        for (long long it = 1; it <= maxit && conf > 0; it++) {
            int bv = -1, bc = -1, bd = 1 << 30, cnt = 0;
            for (int v = 0; v < n; v++) {
                int g = gamma[(size_t)v * k + col[v]];
                if (!g) continue;
                for (int c = 0; c < k; c++) if (c != col[v]) {
                    int d = gamma[(size_t)v * k + c] - g;
                    bool ok = tabu[(size_t)v * k + c] < it || conf + d < best;
                    if (!ok) continue;
                    if (d < bd) { bd = d; bv = v; bc = c; cnt = 1; }
                    else if (d == bd && (rng() % (++cnt)) == 0) { bv = v; bc = c; }
                }
            }
            if (bv < 0) continue;
            int old = col[bv];
            col[bv] = bc;
            for (int u : adj[bv]) { gamma[(size_t)u * k + old]--; gamma[(size_t)u * k + bc]++; }
            conf += bd;
            tabu[(size_t)bv * k + old] = it + (long long)(0.6 * conf) + (rng() % 10);
            if (conf < best) best = conf;
        }
        if (best < best_overall) best_overall = best;
        if (conf == 0) {
            printf("FOUND %d\n", r);
            for (int v = 0; v < n; v++) printf("%d%c", col[v], v + 1 < n ? ' ' : '\n');
            return 0;
        }
    }
    printf("NOTFOUND %d\n", best_overall);
    return 1;
}
