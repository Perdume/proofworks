// Vertex-criticality certificates by tabu search on the whole graph.
// A k-coloring of G with exactly one monochromatic edge (a,b) is a proper k-coloring of
// G - a and of G - b. TabuCol (as in tabucol.cpp) is run on G; every time it sits at one
// conflict, the edge is recorded, and the first coloring seen for each endpoint is printed
// as "v c_0 ... c_{n-1}". The search stops when every vertex in `need` is covered.
// stdin: "n m k" then m edges, then "r" and r vertex ids that need a certificate.
// Args: max_iters seed.
#include <cstdio>
#include <cstdlib>
#include <vector>
#include <random>
using namespace std;
int main(int argc, char** argv) {
    long long maxit = argc > 1 ? atoll(argv[1]) : 100000000;
    unsigned seed = argc > 2 ? atoi(argv[2]) : 1;
    int n, m, k;
    if (scanf("%d %d %d", &n, &m, &k) != 3) return 2;
    vector<vector<int>> adj(n);
    vector<pair<int,int>> edges(m);
    for (int e = 0; e < m; e++) { int i, j; if (scanf("%d %d", &i, &j) != 2) return 2; adj[i].push_back(j); adj[j].push_back(i); edges[e] = {i, j}; }
    int r; if (scanf("%d", &r) != 1) return 2;
    vector<char> need(n, 0); int left = 0;
    for (int t = 0; t < r; t++) { int v; if (scanf("%d", &v) != 1) return 2; if (!need[v]) { need[v] = 1; left++; } }
    mt19937_64 rng(seed);
    vector<int> col(n);
    for (auto& c : col) c = rng() % k;
    vector<int> gamma((size_t)n * k, 0);
    for (int v = 0; v < n; v++) for (int u : adj[v]) gamma[(size_t)v * k + col[u]]++;
    int conf = 0;
    for (int v = 0; v < n; v++) conf += gamma[(size_t)v * k + col[v]];
    conf /= 2;
    vector<long long> tabu((size_t)n * k, 0);
    int best = conf;
    auto emit = [&](int v) {
        printf("%d", v);
        for (int u = 0; u < n; u++) printf(" %d", u == v ? 0 : col[u]);
        printf("\n");
        fflush(stdout);
    };
    for (long long it = 1; it <= maxit && left > 0; it++) {
        if (conf == 1) {
            for (auto& e : edges) if (col[e.first] == col[e.second]) {
                for (int v : {e.first, e.second}) if (need[v]) { emit(v); need[v] = 0; left--; }
                break;
            }
        }
        int bv = -1, bc = -1, bd = 1 << 30, cnt = 0;
        for (int v = 0; v < n; v++) {
            int g = gamma[(size_t)v * k + col[v]];
            if (!g) continue;
            for (int c = 0; c < k; c++) if (c != col[v]) {
                int d = gamma[(size_t)v * k + c] - g;
                // aspiration only below 1 conflict: keeps the walk moving among 1-conflict states
                bool ok = tabu[(size_t)v * k + c] < it || conf + d < 1;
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
        if (conf == 0) { fprintf(stderr, "found a proper %d-coloring of G itself\n", k); return 3; }
    }
    fprintf(stderr, "left %d\n", left);
    return left ? 1 : 0;
}
