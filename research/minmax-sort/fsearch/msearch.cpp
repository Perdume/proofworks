// msearch: exhaustive function-level search for the smallest fan-in-2 AND/OR (= min/max) circuit
// that computes a set K of threshold functions THR_k^n (the k-th largest of n values), n <= 5.
// Proof obligations for every pruning rule: research/minmax-sort/fsearch/METHOD.md.
//
// usage: msearch n N [-k ranks] [-t table] [-D prefix] [-F maxfixed] [-j threads] [-v]
//   -t table : proven lower bounds "m mask value" for M_m(J) (mask bit k-1 = THR_k^m); only entries
//              for strictly smaller problems (m < n, or m == n and J a proper subset of K) are read.
// Exit 10 + "FOUND g" and the gates if a circuit with <= N gates exists; exit 20 + "NONE <= N" else.
#include <bits/stdc++.h>
using namespace std;
typedef uint32_t tt;

static int n, NP, N, D = 3, NTHREADS = 4, VERB = 0, QF = 1;
static tt X[8], THR[8];
static vector<int> ranks;    // sorted target ranks
static vector<tt> TG;        // target truth tables
static int K;
static bool selfdual, twoUses;
static int Mtab[8][256];     // proven lower bounds, 0 = unknown

static inline bool noOperand(tt f) { return f == THR[1] || f == THR[n]; }
static int targetIndex(tt f) { for (int i = 0; i < K; i++) if (TG[i] == f) return i; return -1; }

// ---------- weight levels (cover bound) ----------
struct Level { int L; int pt[32]; };
static vector<Level> levels;  // levels[w-1] for w = 1..n-1
static inline uint32_t restrictLevel(const Level& lv, tt f) {
    uint32_t m = 0;
    for (int i = 0; i < lv.L; i++) if (f >> lv.pt[i] & 1) m |= 1u << i;
    return m;
}

// ---------- care-row sets ----------
struct Qset { tt rows; int val; int F; uint32_t constMask; int nfree; tt freeIn[8]; };
static vector<Qset> Qs;
static const int MAXQ = 512;

// ---------- symmetry ----------
static vector<vector<int>> perms;
static vector<array<array<tt, 256>, 4>> ptab;
static tt applyPerm(int g, tt f) {
    const auto& T = ptab[g];
    return T[0][f & 255] | T[1][(f >> 8) & 255] | T[2][(f >> 16) & 255] | T[3][f >> 24];
}
static tt dualOf(tt f) {
    tt r = 0;
    for (int x = 0; x < NP; x++) if (!(f >> (NP - 1 - x) & 1)) r |= (tt)1 << x;
    return r;
}
static void buildGroup() {
    vector<int> p(n); iota(p.begin(), p.end(), 0);
    do {
        vector<int> img(NP);
        for (int x = 0; x < NP; x++) { int y = 0; for (int i = 0; i < n; i++) if (x >> i & 1) y |= 1 << p[i]; img[x] = y; }
        perms.push_back(img);
    } while (next_permutation(p.begin(), p.end()));
    for (auto& img : perms) {
        array<array<tt, 256>, 4> T{};
        for (int b = 0; b < 4; b++) for (int v = 0; v < 256; v++) {
            tt r = 0;
            for (int i = 0; i < 8; i++) { int x = b * 8 + i; if (x < NP && (v >> i & 1)) r |= (tt)1 << img[x]; }
            T[b][v] = r;
        }
        ptab.push_back(T);
    }
}
static vector<tt> canonical(const vector<tt>& s) {
    vector<tt> best, cur(s.size());
    for (int d = 0; d < (selfdual ? 2 : 1); d++)
        for (size_t g = 0; g < perms.size(); g++) {
            for (size_t i = 0; i < s.size(); i++) cur[i] = applyPerm(g, d ? dualOf(s[i]) : s[i]);
            sort(cur.begin(), cur.end());
            if (best.empty() || cur < best) best = cur;
        }
    return best;
}
static bool realizable(tt f, const vector<tt>& A) {
    for (size_t i = 0; i < A.size(); i++) {
        if (noOperand(A[i])) continue;
        for (size_t j = i + 1; j < A.size(); j++) {
            if (noOperand(A[j])) continue;
            if ((A[i] & A[j]) == f || (A[i] | A[j]) == f) return true;
        }
    }
    return false;
}
static vector<tt> realizationOrder(vector<tt> s) {
    vector<tt> avail(X, X + n), out;
    while (!s.empty()) {
        bool moved = false;
        for (size_t i = 0; i < s.size(); i++)
            if (realizable(s[i], avail)) { avail.push_back(s[i]); out.push_back(s[i]); s.erase(s.begin() + i); moved = true; break; }
        if (!moved) { fprintf(stderr, "internal: set not realizable\n"); exit(3); }
    }
    return out;
}

// ---------- search ----------
struct Cand { tt f; int j; };
static const int MAXG = 40;
static atomic<bool> found(false);
static mutex outMu;
static vector<tt> solution;

struct Searcher {
    tt node[MAXG + 8]; int nn = 0;
    int pu[MAXG + 8], tix[MAXG + 8];
    vector<Cand> cand[MAXG + 2];
    vector<vector<uint8_t>> cov[MAXG + 2];
    tt qseen[MAXQ][MAXG + 2]; int qcnt[MAXQ];
    uint64_t nodesAt[MAXG + 2] = {0};
    uint64_t pruneQ = 0, pruneLB = 0, pruneUse = 0, pruneExact = 0;
    int base = 0;

    tt hs[1024]; bool hu[1024];
    void hinit() { memset(hu, 0, sizeof hu); }
    static inline unsigned hh(tt f) { return (f * 2654435761u) >> 22; }
    bool hhas(tt f) const { unsigned i = hh(f); while (hu[i]) { if (hs[i] == f) return true; i = (i + 1) & 1023; } return false; }
    void hins(tt f) { unsigned i = hh(f); while (hu[i]) i = (i + 1) & 1023; hs[i] = f; hu[i] = true; }
    void hdel(tt f) {
        unsigned i = hh(f); while (!hu[i] || hs[i] != f) i = (i + 1) & 1023;
        hu[i] = false; unsigned j = (i + 1) & 1023;
        while (hu[j]) { tt g = hs[j]; hu[j] = false; hins(g); j = (j + 1) & 1023; }
    }

    void covAdd(vector<vector<uint8_t>>& C, tt f) {
        for (size_t li = 0; li < levels.size(); li++) {
            const Level& lv = levels[li];
            uint32_t full = (1u << lv.L) - 1, m1 = restrictLevel(lv, f), ms[2] = {m1, full & ~m1};
            for (int v = 0; v < 2; v++) {
                uint32_t m = ms[v]; if (!m) continue;
                auto& d = C[2 * li + v];
                for (uint32_t x = 0; x <= full; x++) { if (d[x] == 255) continue; uint32_t y = x | m; if (d[x] + 1 < d[y]) d[y] = d[x] + 1; }
                if (d[m] > 1) d[m] = 1;
            }
        }
    }
    // optimistic read counts: every operand of every realization of f from current nodes
    void place(tt f) {
        int idx = nn;
        node[nn] = f; pu[nn] = 0; tix[nn] = targetIndex(f); nn++; hins(f);
        int seen[MAXG + 8] = {0};
        for (int a = 0; a < idx; a++) {
            tt A = node[a]; if (noOperand(A)) continue;
            bool sup = (A & f) == f, sub = (A & f) == A;
            if (!sup && !sub) continue;
            for (int b = a + 1; b < idx; b++) {
                tt B = node[b]; if (noOperand(B)) continue;
                if ((sup && (A & B) == f) || (sub && (A | B) == f)) seen[a] = seen[b] = 1;
            }
        }
        for (int i = 0; i < idx; i++) pu[i] += seen[i];
    }
    void qAdd(tt f, bitset<MAXQ>& m) {
        for (size_t q = 0; q < Qs.size(); q++) {
            const Qset& Q = Qs[q];
            tt v = f & Q.rows;
            if (v == 0 || v == Q.rows) continue;
            bool dup = false;
            for (int i = 0; i < Q.nfree && !dup; i++) if (Q.freeIn[i] == v) dup = true;
            for (int i = 0; i < qcnt[q] && !dup; i++) if (qseen[q][i] == v) dup = true;
            if (dup) continue;
            qseen[q][qcnt[q]++] = v; m.set(q);
        }
    }
    void qRemove(const bitset<MAXQ>& m) { for (size_t q = 0; q < Qs.size(); q++) if (m[q]) qcnt[q]--; }

    uint32_t closure(uint32_t doneMask, const vector<Cand>& C) {
        uint32_t got = doneMask;
        for (int i = 0; i < K; i++) {
            if (got >> i & 1) continue;
            auto it = lower_bound(C.begin(), C.end(), TG[i], [](const Cand& c, tt v) { return c.f < v; });
            if (it != C.end() && it->f == TG[i]) got |= 1u << i;
        }
        uint32_t newly = got & ~doneMask;
        while (newly) {
            uint32_t add = 0;
            for (int i = 0; i < K; i++) {
                if ((got | add) >> i & 1) continue;
                tt T = TG[i]; bool ok = false;
                for (int q = 0; q < K && !ok; q++) {
                    if (!(newly >> q & 1)) continue;
                    tt A = TG[q]; if (noOperand(A)) continue;
                    bool sup = (A & T) == T, sub = (A & T) == A;
                    if (!sup && !sub) continue;
                    for (int s = 0; s < nn && !ok; s++) { tt B = node[s]; if (noOperand(B)) continue; if ((sup && (A & B) == T) || (sub && (A | B) == T)) ok = true; }
                    for (int s = 0; s < K && !ok; s++) {
                        if (!((got | add) >> s & 1) || s == q) continue;
                        tt B = TG[s]; if (noOperand(B)) continue;
                        if ((sup && (A & B) == T) || (sub && (A | B) == T)) ok = true;
                    }
                }
                if (ok) add |= 1u << i;
            }
            got |= add; newly = add;
        }
        return got;
    }
    void recordSolution(const vector<tt>& extra) {
        lock_guard<mutex> lk(outMu);
        if (found.exchange(true)) return;
        solution.assign(node + n, node + nn);
        vector<tt> avail(node, node + nn), rest = extra;
        while (!rest.empty()) {
            bool moved = false;
            for (size_t i = 0; i < rest.size(); i++) if (realizable(rest[i], avail)) { avail.push_back(rest[i]); solution.push_back(rest[i]); rest.erase(rest.begin() + i); moved = true; break; }
            if (!moved) { fprintf(stderr, "internal: solution not realizable\n"); exit(3); }
        }
    }
    bool oneExtra(uint32_t cl) {
        vector<tt> avail(node, node + nn);
        for (int i = 0; i < K; i++) if ((cl >> i & 1) && !hhas(TG[i])) avail.push_back(TG[i]);
        uint32_t need = ((1u << K) - 1) & ~cl;
        for (size_t a = 0; a < avail.size(); a++) {
            if (noOperand(avail[a])) continue;
            for (size_t b = a + 1; b < avail.size(); b++) {
                if (noOperand(avail[b])) continue;
                for (int op = 0; op < 2; op++) {
                    tt f = op ? (avail[a] | avail[b]) : (avail[a] & avail[b]);
                    if (find(avail.begin(), avail.end(), f) != avail.end()) continue;
                    vector<tt> extra{f};
                    uint32_t got = 0; int fi = targetIndex(f); if (fi >= 0) got |= 1u << fi;
                    bool progress = true;
                    while (progress && (got & need) != need) {
                        progress = false;
                        for (int i = 0; i < K; i++) {
                            if (!(need >> i & 1) || (got >> i & 1)) continue;
                            tt T = TG[i]; bool ok = false;
                            for (tt A : extra) {
                                if (noOperand(A)) continue;
                                bool sup = (A & T) == T, sub = (A & T) == A;
                                if (!sup && !sub) continue;
                                for (tt B : avail) { if (noOperand(B)) continue; if ((sup && (A & B) == T) || (sub && (A | B) == T)) { ok = true; break; } }
                                if (!ok) for (tt B : extra) { if (B == A || noOperand(B)) continue; if ((sup && (A & B) == T) || (sub && (A | B) == T)) { ok = true; break; } }
                                if (ok) break;
                            }
                            if (ok) { got |= 1u << i; extra.push_back(T); progress = true; }
                        }
                    }
                    if ((got & need) == need) {
                        vector<tt> ex(avail.begin() + nn, avail.end());
                        ex.insert(ex.end(), extra.begin(), extra.end());
                        recordSolution(ex);
                        return true;
                    }
                }
            }
        }
        return false;
    }
    int coverBound(uint32_t doneMask, int depth) {
        int best = 0; auto& C = cov[depth];
        for (int w = 0; w <= n - 1; w++) {
            int orp = 0;
            if (w >= 1) {
                bool need = false;
                for (int i = 0; i < K; i++) if (!(doneMask >> i & 1) && ranks[i] <= w) need = true;
                if (need) orp = C[2 * (w - 1)][(1u << levels[w - 1].L) - 1] - 1;
            }
            for (int w2 = 1; w2 <= n; w2++) {
                int andp = 0;
                if (w2 <= n - 1) {
                    bool need = false;
                    for (int i = 0; i < K; i++) if (!(doneMask >> i & 1) && ranks[i] > w2) need = true;
                    if (need) andp = C[2 * (w2 - 1) + 1][(1u << levels[w2 - 1].L) - 1] - 1;
                }
                int mid = 0;
                for (int i = 0; i < K; i++) if (!(doneMask >> i & 1) && ranks[i] > w && ranks[i] <= w2) mid++;
                best = max(best, orp + andp + mid);
            }
        }
        return best;
    }

    bool dfs(int k) {
        if (found.load(memory_order_relaxed)) return true;
        nodesAt[k]++;
        uint32_t doneMask = 0;
        for (int i = n; i < nn; i++) if (tix[i] >= 0) doneMask |= 1u << tix[i];
        uint32_t undone = ((1u << K) - 1) & ~doneMask;
        int t = __builtin_popcount(undone), r = N - k;
        if (t == 0) { recordSolution({}); return true; }
        if (r < t) return false;
        uint32_t cl = closure(doneMask, cand[k]);
        if (cl == (1u << K) - 1) {
            vector<tt> ex; for (int i = 0; i < K; i++) if (undone >> i & 1) ex.push_back(TG[i]);
            recordSolution(ex); return true;
        }
        if (r <= t) return false;
        int rn[8];
        for (int i = 0; i < n; i++) rn[i] = max(0, (twoUses ? 2 : 1) - pu[i]);
        {
            int def = 0;
            for (int i = 0; i < n; i++) def += rn[i];
            for (int i = n; i < nn; i++) if (tix[i] < 0 && pu[i] == 0) def++;
            if (def > r + t) { pruneUse++; return false; }
        }
        for (size_t q = 0; q < Qs.size(); q++) {
            const Qset& Q = Qs[q];
            int need = Q.val - qcnt[q];
            if (need <= 0) continue;
            int nonnew = __builtin_popcount(undone & Q.constMask);
            for (int i = 0; i < n; i++) if (Q.F >> i & 1) nonnew = max(nonnew, rn[i]);
            if (need + nonnew > r) { pruneQ++; return false; }
        }
        if (coverBound(doneMask, k) > r) { pruneLB++; return false; }
        if (r == t + 1) { if (oneExtra(cl)) return true; pruneExact++; return false; }
        const vector<Cand>& C = cand[k];
        vector<Cand>& NC = cand[k + 1];
        for (size_t ci = 0; ci < C.size(); ci++) {
            tt f = C[ci].f;
            int j = max(C[ci].j, base);
            if (j < k && !(f > node[n + j])) continue;  // lex rule; node[n+j] = gate j+1
            int savePu[MAXG + 8]; memcpy(savePu, pu, sizeof(int) * nn);
            place(f);
            bitset<MAXQ> qm; qAdd(f, qm);
            vector<Cand> fresh;
            if (!noOperand(f))
                for (int s = 0; s < nn - 1; s++) {
                    tt S = node[s]; if (noOperand(S)) continue;
                    tt a = f & S, o = f | S;
                    if (!hhas(a)) fresh.push_back({a, k + 1});
                    if (!hhas(o)) fresh.push_back({o, k + 1});
                }
            sort(fresh.begin(), fresh.end(), [](const Cand& x, const Cand& y) { return x.f < y.f; });
            NC.clear();
            size_t p = 0, q = 0;
            while (p < C.size() || q < fresh.size()) {
                if (q < fresh.size() && q > 0 && fresh[q].f == fresh[q - 1].f) { q++; continue; }
                if (p < C.size() && (q >= fresh.size() || C[p].f <= fresh[q].f)) {
                    if (q < fresh.size() && C[p].f == fresh[q].f) q++;
                    if (C[p].f != f) NC.push_back(C[p]);
                    p++;
                } else { NC.push_back(fresh[q]); q++; }
            }
            cov[k + 1] = cov[k]; covAdd(cov[k + 1], f);
            bool res = dfs(k + 1);
            qRemove(qm);
            nn--; hdel(f);
            memcpy(pu, savePu, sizeof(int) * nn);
            if (res) return true;
        }
        return false;
    }

    bool runPrefix(const vector<tt>& pre) {
        hinit(); nn = 0;
        for (int i = 0; i < n; i++) { node[nn] = X[i]; pu[nn] = 0; tix[nn] = -1; hins(X[i]); nn++; }
        for (int d = 0; d <= MAXG + 1; d++) cov[d].assign(2 * levels.size(), {});
        for (size_t li = 0; li < levels.size(); li++)
            for (int v = 0; v < 2; v++) { cov[0][2 * li + v].assign(1u << levels[li].L, 255); cov[0][2 * li + v][0] = 0; }
        for (int i = 0; i < n; i++) covAdd(cov[0], X[i]);
        for (size_t q = 0; q < Qs.size(); q++) qcnt[q] = 0;
        for (tt f : pre) { place(f); bitset<MAXQ> m; qAdd(f, m); covAdd(cov[0], f); }
        // optimistic reads inside the prefix: every realization from the whole prefix set
        for (int i = 0; i < nn; i++) pu[i] = 0;
        for (int g = n; g < nn; g++) {
            vector<int> seen(nn, 0);
            for (int a = 0; a < nn; a++) {
                if (a == g || noOperand(node[a])) continue;
                for (int b = a + 1; b < nn; b++) {
                    if (b == g || noOperand(node[b])) continue;
                    if ((node[a] & node[b]) == node[g] || (node[a] | node[b]) == node[g]) seen[a] = seen[b] = 1;
                }
            }
            for (int a = 0; a < nn; a++) pu[a] += seen[a];
        }
        base = (int)pre.size();
        vector<Cand> C;
        for (int a = 0; a < nn; a++) {
            if (noOperand(node[a])) continue;
            for (int b = a + 1; b < nn; b++) {
                if (noOperand(node[b])) continue;
                tt x = node[a] & node[b], o = node[a] | node[b];
                if (!hhas(x)) C.push_back({x, base});
                if (!hhas(o)) C.push_back({o, base});
            }
        }
        sort(C.begin(), C.end(), [](const Cand& x, const Cand& y) { return x.f < y.f; });
        C.erase(unique(C.begin(), C.end(), [](const Cand& x, const Cand& y) { return x.f == y.f; }), C.end());
        cand[base] = C; cov[base] = cov[0];
        return dfs(base);
    }
};

static int maskOfRanks(const vector<int>& rk) { int m = 0; for (int k : rk) m |= 1 << (k - 1); return m; }

int main(int argc, char** argv) {
    if (argc < 3) { fprintf(stderr, "usage: msearch n N [-k ranks] [-t table] [-D depth] [-F maxfixed] [-j threads] [-v]\n"); return 2; }
    n = atoi(argv[1]); N = atoi(argv[2]);
    string rk, tabfile;
    for (int i = 3; i < argc; i++) {
        string a = argv[i];
        if (a == "-k") rk = argv[++i];
        else if (a == "-t") tabfile = argv[++i];
        else if (a == "-D") D = atoi(argv[++i]);
        else if (a == "-F") QF = atoi(argv[++i]);
        else if (a == "-j") NTHREADS = atoi(argv[++i]);
        else if (a == "-v") VERB++;
        else { fprintf(stderr, "unknown option %s\n", a.c_str()); return 2; }
    }
    if (n < 2 || n > 5) { fprintf(stderr, "n must be 2..5\n"); return 2; }
    NP = 1 << n;
    for (int i = 0; i < n; i++) { X[i] = 0; for (int x = 0; x < NP; x++) if (x >> i & 1) X[i] |= 1u << x; }
    for (int k = 1; k <= n; k++) { THR[k] = 0; for (int x = 0; x < NP; x++) if (__builtin_popcount(x) >= k) THR[k] |= 1u << x; }
    if (rk.empty()) for (int k = 1; k <= n; k++) ranks.push_back(k);
    else { stringstream ss(rk); string tok; while (getline(ss, tok, ',')) ranks.push_back(stoi(tok)); }
    sort(ranks.begin(), ranks.end());
    K = ranks.size();
    for (int k : ranks) TG.push_back(THR[k]);
    { vector<int> dr; for (int k : ranks) dr.push_back(n + 1 - k); sort(dr.begin(), dr.end()); selfdual = dr == ranks; }
    twoUses = count(ranks.begin(), ranks.end(), 1) && count(ranks.begin(), ranks.end(), n);
    for (int w = 1; w <= n - 1; w++) { Level lv; lv.L = 0; for (int x = 0; x < NP; x++) if (__builtin_popcount(x) == w) lv.pt[lv.L++] = x; levels.push_back(lv); }
    // table
    memset(Mtab, 0, sizeof Mtab);
    int Kmask = maskOfRanks(ranks);
    if (!tabfile.empty()) {
        ifstream in(tabfile); string line;
        while (getline(in, line)) {
            if (line.empty() || line[0] == '#') continue;
            stringstream ss(line); int m, mask, v;
            if (!(ss >> m >> mask >> v)) continue;
            bool smaller = m < n || (m == n && (mask & ~Kmask) == 0 && mask != Kmask);
            if (!smaller) continue;  // never use the problem itself or unrelated same-size entries
            Mtab[m][mask] = max(Mtab[m][mask], v);
        }
    }
    // care-row sets
    for (int F = 0; F < (1 << n); F++) {
        if (__builtin_popcount(F) > QF) continue;
        for (int c = 0; c < (1 << n); c++) {
            if (c & ~F) continue;
            int o = __builtin_popcount(c), m = n - __builtin_popcount(F);
            if (m < 2) continue;
            vector<int> valid;
            for (int ti = 0; ti < K; ti++) { int jj = ranks[ti] - o; if (jj >= 1 && jj <= m) valid.push_back(ti); }
            for (int sub = 1; sub < (1 << valid.size()); sub++) {
                int Jmask = 0, tmask = 0;
                for (size_t b = 0; b < valid.size(); b++) if (sub >> b & 1) { Jmask |= 1 << (ranks[valid[b]] - o - 1); tmask |= 1 << valid[b]; }
                if (F == 0 && tmask == (1 << K) - 1) continue;   // the problem itself
                int val = Mtab[m][Jmask];
                if (val <= 0) continue;
                Qset Q; Q.rows = 0; Q.val = val; Q.F = F; Q.nfree = 0; Q.constMask = 0;
                for (int x = 0; x < NP; x++) {
                    if ((x & F) != c) continue;
                    int w = __builtin_popcount(x);
                    for (size_t b = 0; b < valid.size(); b++)
                        if ((sub >> b & 1) && (w == ranks[valid[b]] - 1 || w == ranks[valid[b]])) Q.rows |= 1u << x;
                }
                for (int ti = 0; ti < K; ti++) { tt v = TG[ti] & Q.rows; if (v == 0 || v == Q.rows) Q.constMask |= 1u << ti; }
                for (int i = 0; i < n; i++) if (!(F >> i & 1)) Q.freeIn[Q.nfree++] = X[i] & Q.rows;
                if (Qs.size() >= MAXQ) { fprintf(stderr, "too many care-row sets\n"); return 2; }
                Qs.push_back(Q);
            }
        }
    }
    if (VERB) fprintf(stderr, "care-row sets: %zu\n", Qs.size());
    buildGroup();
    auto t0 = chrono::steady_clock::now();
    vector<vector<tt>> layer = {{}};
    for (int d = 0; d < D; d++) {
        set<vector<tt>> nxt;
        for (auto& s : layer) {
            vector<tt> avail(X, X + n); avail.insert(avail.end(), s.begin(), s.end());
            set<tt> have(avail.begin(), avail.end());
            for (size_t a = 0; a < avail.size(); a++) {
                if (noOperand(avail[a])) continue;
                for (size_t b = a + 1; b < avail.size(); b++) {
                    if (noOperand(avail[b])) continue;
                    for (int op = 0; op < 2; op++) {
                        tt f = op ? (avail[a] | avail[b]) : (avail[a] & avail[b]);
                        if (have.count(f)) continue;
                        vector<tt> s2 = s; s2.push_back(f);
                        nxt.insert(canonical(s2));
                    }
                }
            }
        }
        layer.assign(nxt.begin(), nxt.end());
        if (VERB) fprintf(stderr, "prefix depth %d: %zu canonical sets\n", d + 1, layer.size());
    }
    vector<vector<tt>> prefixes;
    for (auto& s : layer) prefixes.push_back(realizationOrder(s));
    atomic<size_t> next(0);
    vector<Searcher*> S(NTHREADS);
    vector<thread> th;
    for (int ti = 0; ti < NTHREADS; ti++) {
        S[ti] = new Searcher();
        th.emplace_back([&, ti]() {
            while (!found.load()) {
                size_t i = next.fetch_add(1);
                if (i >= prefixes.size()) break;
                if (S[ti]->runPrefix(prefixes[i])) break;
                if (VERB >= 2) fprintf(stderr, "prefix %zu/%zu done\n", i + 1, prefixes.size());
            }
        });
    }
    for (auto& t : th) t.join();
    double secs = chrono::duration<double>(chrono::steady_clock::now() - t0).count();
    uint64_t tot = 0, pq = 0, pl = 0, pu_ = 0, pe = 0;
    vector<uint64_t> per(MAXG + 2, 0);
    for (auto* s : S) { for (int d = 0; d <= MAXG + 1; d++) { per[d] += s->nodesAt[d]; tot += s->nodesAt[d]; } pq += s->pruneQ; pl += s->pruneLB; pu_ += s->pruneUse; pe += s->pruneExact; }
    fprintf(stderr, "n=%d N=%d ranks=", n, N);
    for (int k : ranks) fprintf(stderr, "%d,", k);
    fprintf(stderr, " D=%d F=%d Q=%zu prefixes=%zu nodes=%llu (", D, QF, Qs.size(), prefixes.size(), (unsigned long long)tot);
    for (int d = 0; d <= N; d++) if (per[d]) fprintf(stderr, "%d:%llu ", d, (unsigned long long)per[d]);
    fprintf(stderr, ") pruneQ=%llu pruneLB=%llu pruneUse=%llu pruneExact=%llu time=%.2fs\n",
            (unsigned long long)pq, (unsigned long long)pl, (unsigned long long)pu_, (unsigned long long)pe, secs);
    if (found) {
        printf("FOUND %zu\n", solution.size());
        for (tt f : solution) printf("%08x\n", f);
        return 10;
    }
    printf("NONE <= %d\n", N);
    return 20;
}
