// msearch3: exact search for the smallest fan-in-2 AND/OR (= min/max) circuit computing a set K of
// threshold functions THR_k^n (n <= 5), with lower bounds from exact distances of restricted
// problems. Proofs of all rules: research/minmax-sort/fsearch/METHOD.md.
//
// usage: msearch3 n N [-k ranks] [-t table] [-D prefix] [-j threads] [-R restrict-level] [-v]
//   -R 0: count bounds only; 1: + exact distances of all 2-input restrictions (table);
//   2 (default): + exact distances of all 1-input restrictions (memoized sub-searches, n = 5).
// Exit 10 + "FOUND g" + gates if a circuit with <= N gates exists, else 20 + "NONE <= N".
#include <bits/stdc++.h>
#include <immintrin.h>
using namespace std;
typedef uint32_t tt;

static int NTHREADS = 4, VERB = 0, RLEVEL = 2, PREFIXD = 3;
static size_t PFROM = 0, PTO = SIZE_MAX;  // -P from:to, run only prefixes [from, to)
static int Mtab[8][256];
static bool exactM4 = true;  // m = 4 table entries are exact (each has a FOUND circuit); only used to skip checks  // proven lower bounds M_m(J) read from -t (only smaller problems)

// ---------------- per-arity constants ----------------
struct Level { int L; int pt[32]; };
struct Space {
    int m = 0, NP = 0; tt X[6] = {0}, THR[7] = {0}; tt FULL = 0;
    vector<Level> levels;
    void init(int m_) {
        m = m_; NP = 1 << m; FULL = NP == 32 ? 0xffffffffu : ((1u << NP) - 1);
        for (int i = 0; i < m; i++) { X[i] = 0; for (int x = 0; x < NP; x++) if (x >> i & 1) X[i] |= 1u << x; }
        for (int k = 1; k <= m; k++) { THR[k] = 0; for (int x = 0; x < NP; x++) if (__builtin_popcount(x) >= k) THR[k] |= 1u << x; }
        levels.clear();
        for (int w = 1; w <= m - 1; w++) { Level lv; lv.L = 0; for (int x = 0; x < NP; x++) if (__builtin_popcount(x) == w) lv.pt[lv.L++] = x; levels.push_back(lv); }
    }
    bool noOperand(tt f) const { return f == THR[1] || f == THR[m]; }
};
static Space SP[6];

// ---------------- exact table for 3 inputs ----------------
// dist3[J][U]: fewest gates computing THR_j^3 (j in J) from inputs + the functions in U
static vector<tt> F3;            // 3-input monotone functions that are not constant and not inputs
static int idx3[256];            // index into F3, -1 otherwise
static vector<uint8_t> dist3[8];
static void buildDist3() {
    const Space& S = SP[3];
    // enumerate monotone functions of 3 vars
    for (int f = 0; f < 256; f++) {
        bool mono = true;
        for (int x = 0; x < 8 && mono; x++) for (int i = 0; i < 3; i++) if (!(x >> i & 1) && (f >> x & 1) && !(f >> (x | 1 << i) & 1)) mono = false;
        idx3[f] = -1;
        if (!mono || f == 0 || f == 255) continue;
        bool inp = false; for (int i = 0; i < 3; i++) if ((tt)f == S.X[i]) inp = true;
        if (inp) continue;
        idx3[f] = F3.size(); F3.push_back(f);
    }
    int nf = F3.size();  // 15
    for (int J = 1; J < 8; J++) {
        auto& d = dist3[J]; d.assign(1u << nf, 255);
        for (int U = (1 << nf) - 1; U >= 0; U--) {
            vector<tt> av(S.X, S.X + 3);
            for (int i = 0; i < nf; i++) if (U >> i & 1) av.push_back(F3[i]);
            bool done = true;
            for (int k = 1; k <= 3; k++) if (J >> (k - 1) & 1) { int id = idx3[S.THR[k]]; if (!(U >> id & 1)) done = false; }
            if (done) { d[U] = 0; continue; }
            int best = 255;
            for (size_t a = 0; a < av.size(); a++) {
                if (S.noOperand(av[a])) continue;
                for (size_t b = a + 1; b < av.size(); b++) {
                    if (S.noOperand(av[b])) continue;
                    tt fs[2] = {av[a] & av[b], av[a] | av[b]};
                    for (tt f : fs) { int id = idx3[f]; if (id < 0 || (U >> id & 1)) continue; best = min(best, 1 + (int)d[U | 1 << id]); }
                }
            }
            d[U] = best;
        }
    }
}

// ---------------- restrictions ----------------
struct Restr { int F; int c; int o; tt rows; };  // fixed set F (bitmask), values c, o = popcount(c)
static vector<Restr> restrictionsOf(int m, int nfix) {
    vector<Restr> out;
    for (int F = 0; F < (1 << m); F++) {
        if (__builtin_popcount(F) != nfix) continue;
        for (int c = 0; c < (1 << m); c++) {
            if (c & ~F) continue;
            Restr r; r.F = F; r.c = c; r.o = __builtin_popcount(c); r.rows = 0;
            for (int x = 0; x < (1 << m); x++) if ((x & F) == c) r.rows |= 1u << x;
            out.push_back(r);
        }
    }
    return out;
}

// ---------------- care-row count sets ----------------
struct Qset { tt rows; int val; uint32_t constMask; int F; int nfree; tt freeIn[6]; };

// ---------------- search engine ----------------
struct Cand { tt f; int j; };
static const int MAXG = 40;

struct Problem {
    int m; vector<int> ranks; vector<tt> TG; int K; uint32_t kmask;  // kmask: bit k-1 for THR_k
    bool top;          // top-level problem: inputs must be read (twoUses rule), prefix symmetry
    bool twoUses;
    vector<Qset> Qs;   // F = empty care-row sets (subsets of K)
    vector<Restr> R1, R2;  // 1- and 2-input restrictions used for exact-distance bounds
    // per restriction: restricted target ranks mask (bit k-1) and mask of targets constant under it
    vector<uint32_t> R1J, R1const, R2J, R2const;
};
static Problem makeProblem(int m, const vector<int>& ranks, bool top) {
    Problem P; P.m = m; P.ranks = ranks; sort(P.ranks.begin(), P.ranks.end()); P.K = P.ranks.size(); P.top = top;
    const Space& S = SP[m];
    P.kmask = 0; for (int k : P.ranks) { P.TG.push_back(S.THR[k]); P.kmask |= 1u << (k - 1); }
    P.twoUses = top && count(P.ranks.begin(), P.ranks.end(), 1) && count(P.ranks.begin(), P.ranks.end(), m);
    for (int sub = 1; sub < (1 << P.K); sub++) {
        if (sub == (1 << P.K) - 1) continue;
        uint32_t J = 0; for (int i = 0; i < P.K; i++) if (sub >> i & 1) J |= 1u << (P.ranks[i] - 1);
        int val = Mtab[m][J]; if (val <= 0) continue;
        Qset Q; Q.rows = 0; Q.val = val; Q.constMask = 0; Q.nfree = 0; Q.F = 0;
        for (int x = 0; x < S.NP; x++) { int w = __builtin_popcount(x); for (int i = 0; i < P.K; i++) if ((sub >> i & 1) && (w == P.ranks[i] - 1 || w == P.ranks[i])) Q.rows |= 1u << x; }
        for (int i = 0; i < P.K; i++) { tt v = P.TG[i] & Q.rows; if (v == 0 || v == Q.rows) Q.constMask |= 1u << i; }
        for (int i = 0; i < m; i++) Q.freeIn[Q.nfree++] = S.X[i] & Q.rows;
        P.Qs.push_back(Q);
    }
    // one fixed input: care rows of the restricted targets, counted with the (m-1)-input table
    if (top && m >= 4)
        for (int i = 0; i < m; i++) for (int c = 0; c <= 1; c++) {
            vector<int> valid;
            for (int ti = 0; ti < P.K; ti++) { int jj = P.ranks[ti] - c; if (jj >= 1 && jj <= m - 1) valid.push_back(ti); }
            for (int sub = 1; sub < (1 << valid.size()); sub++) {
                uint32_t J = 0; for (size_t b = 0; b < valid.size(); b++) if (sub >> b & 1) J |= 1u << (P.ranks[valid[b]] - c - 1);
                int val = Mtab[m - 1][J]; if (val <= 0) continue;
                Qset Q; Q.rows = 0; Q.val = val; Q.constMask = 0; Q.nfree = 0; Q.F = 1 << i;
                for (int x = 0; x < S.NP; x++) { if (((x >> i) & 1) != c) continue; int w = __builtin_popcount(x);
                    for (size_t b = 0; b < valid.size(); b++) if ((sub >> b & 1) && (w == P.ranks[valid[b]] - 1 || w == P.ranks[valid[b]])) Q.rows |= 1u << x; }
                for (int z = 0; z < P.K; z++) { tt v = P.TG[z] & Q.rows; if (v == 0 || v == Q.rows) Q.constMask |= 1u << z; }
                for (int z = 0; z < m; z++) if (z != i) Q.freeIn[Q.nfree++] = S.X[z] & Q.rows;
                if (P.Qs.size() < 64) P.Qs.push_back(Q);
            }
        }
    auto fill = [&](int nfix, vector<Restr>& RR, vector<uint32_t>& RJ, vector<uint32_t>& RC) {
        if (m - nfix < 2) return;
        RR = restrictionsOf(m, nfix);
        for (auto& r : RR) {
            uint32_t J = 0, C = 0;
            for (int i = 0; i < P.K; i++) { int jj = P.ranks[i] - r.o; if (jj >= 1 && jj <= m - nfix) J |= 1u << (jj - 1); else C |= 1u << i; }
            RJ.push_back(J); RC.push_back(C);
        }
    };
    if (m - 2 == 3) fill(2, P.R2, P.R2J, P.R2const);
    if (m - 1 == 3) fill(1, P.R1, P.R1J, P.R1const);
    if (m == 5) fill(1, P.R1, P.R1J, P.R1const);
    return P;
}


struct Engine;
// memo for 4-input distance problems: key = (J, sorted restricted set)
struct MemoEntry { uint8_t lb, ub; };
struct Memo {  // per-thread counters
    uint64_t hits = 0, misses = 0;
};
// memo of restricted-problem facts shared by all threads (sharded); keys are full sets
struct SharedMemo {
    static const int SH = 256;
    struct Shard { mutex mu; unordered_map<string, MemoEntry> map; } sh[SH];
    size_t capPerShard = 200000;
    static size_t hashKey(const string& k) { return std::hash<string>()(k); }
    bool get(const string& k, MemoEntry& e) {
        Shard& s = sh[hashKey(k) % SH]; lock_guard<mutex> lk(s.mu);
        auto it = s.map.find(k); if (it == s.map.end()) return false; e = it->second; return true;
    }
    void put(const string& k, MemoEntry e) {
        Shard& s = sh[hashKey(k) % SH]; lock_guard<mutex> lk(s.mu);
        auto it = s.map.find(k);
        if (it != s.map.end()) { it->second.lb = max(it->second.lb, e.lb); it->second.ub = min(it->second.ub, e.ub); return; }
        if (s.map.size() >= capPerShard) s.map.clear();
        s.map.emplace(k, e);
    }
};
static SharedMemo gmemo;

static atomic<bool> found(false);
static mutex outMu;
static vector<tt> solution;

struct Engine {
    const Problem* P = nullptr; const Space* S = nullptr;
    int N = 0, base = 0;
    tt node[MAXG + 30]; int nn = 0, ninit = 0;   // inputs, initial set A, gates
    int pu[MAXG + 30], tix[MAXG + 30];
    vector<Cand> cand[MAXG + 2];
    vector<vector<uint8_t>> cov[MAXG + 2];
    tt qseen[64][MAXG + 30]; int qcnt[64];
    vector<uint16_t> U2[MAXG + 2];   // per depth: restricted-set masks for 2-input restrictions (n = 5)
    vector<uint16_t> U1[MAXG + 2];   // per depth: for 1-input restrictions when m = 4
    uint64_t nodesAt[MAXG + 2] = {0};
    uint64_t pr[8] = {0};  // prune counters: 0 use 1 Q 2 R2 3 R1 4 cover 5 exact
    bool isSub = false;   // sub-search: stop at first solution, no global flag
    bool subFound = false;
    Engine* child = nullptr;  // 4-input engine for 1-input restrictions of a 5-input problem
    Memo* memo = nullptr;
    Problem* subProblems[32] = {nullptr};  // by restricted J mask, for m = 4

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
    int targetIndex(tt f) const { for (int i = 0; i < P->K; i++) if (P->TG[i] == f) return i; return -1; }
    bool noOp(tt f) const { return S->noOperand(f); }

    void covAdd(vector<vector<uint8_t>>& C, tt f) {
        for (size_t li = 0; li < S->levels.size(); li++) {
            const Level& lv = S->levels[li];
            uint32_t full = (1u << lv.L) - 1, m1 = 0;
            for (int i = 0; i < lv.L; i++) if (f >> lv.pt[i] & 1) m1 |= 1u << i;
            uint32_t ms[2] = {m1, full & ~m1};
            for (int v = 0; v < 2; v++) {
                uint32_t mm = ms[v]; if (!mm) continue;
                auto& d = C[2 * li + v];
                for (uint32_t x = 0; x <= full; x++) { if (d[x] == 255) continue; uint32_t y = x | mm; if (d[x] + 1 < d[y]) d[y] = d[x] + 1; }
                if (d[mm] > 1) d[mm] = 1;
            }
        }
    }
    void placeNode(tt f, bool countReads) {
        int idx = nn;
        node[nn] = f; pu[nn] = 0; tix[nn] = targetIndex(f); nn++; hins(f);
        if (!countReads) return;
        int seen[MAXG + 30] = {0};
        for (int a = 0; a < idx; a++) {
            tt A = node[a]; if (noOp(A)) continue;
            bool sup = (A & f) == f, sub = (A & f) == A;
            if (!sup && !sub) continue;
            for (int b = a + 1; b < idx; b++) {
                tt B = node[b]; if (noOp(B)) continue;
                if ((sup && (A & B) == f) || (sub && (A | B) == f)) seen[a] = seen[b] = 1;
            }
        }
        for (int i = 0; i < idx; i++) pu[i] += seen[i];
    }
    uint64_t qAdd(tt f) {
        uint64_t mk = 0;
        for (size_t q = 0; q < P->Qs.size(); q++) {
            const Qset& Q = P->Qs[q];
            tt v = f & Q.rows;
            if (v == 0 || v == Q.rows) continue;
            bool dup = false;
            for (int i = 0; i < Q.nfree && !dup; i++) if (Q.freeIn[i] == v) dup = true;
            for (int i = 0; i < qcnt[q] && !dup; i++) if (qseen[q][i] == v) dup = true;
            if (dup) continue;
            qseen[q][qcnt[q]++] = v; mk |= 1ull << q;
        }
        return mk;
    }
    void qRemove(uint64_t mk) { for (size_t q = 0; q < P->Qs.size(); q++) if (mk >> q & 1) qcnt[q]--; }
    // restricted 3-input mask contributions of f
    void u2Add(vector<uint16_t>& U, tt f) {
        for (size_t q = 0; q < P->R2.size(); q++) { int id = idx3[_pext_u32(f, P->R2[q].rows)]; if (id >= 0) U[q] |= 1u << id; }
    }
    void u1Add(vector<uint16_t>& U, tt f) {
        for (size_t q = 0; q < P->R1.size(); q++) { int id = idx3[_pext_u32(f, P->R1[q].rows)]; if (id >= 0) U[q] |= 1u << id; }
    }

    uint32_t closure(uint32_t doneMask, const vector<Cand>& C) {
        int K = P->K; uint32_t got = doneMask;
        for (int i = 0; i < K; i++) {
            if (got >> i & 1) continue;
            auto it = lower_bound(C.begin(), C.end(), P->TG[i], [](const Cand& c, tt v) { return c.f < v; });
            if (it != C.end() && it->f == P->TG[i]) got |= 1u << i;
        }
        uint32_t newly = got & ~doneMask;
        while (newly) {
            uint32_t add = 0;
            for (int i = 0; i < K; i++) {
                if ((got | add) >> i & 1) continue;
                tt T = P->TG[i]; bool ok = false;
                for (int q = 0; q < K && !ok; q++) {
                    if (!(newly >> q & 1)) continue;
                    tt A = P->TG[q]; if (noOp(A)) continue;
                    bool sup = (A & T) == T, sub = (A & T) == A;
                    if (!sup && !sub) continue;
                    for (int s = 0; s < nn && !ok; s++) { tt B = node[s]; if (noOp(B)) continue; if ((sup && (A & B) == T) || (sub && (A | B) == T)) ok = true; }
                    for (int s = 0; s < K && !ok; s++) {
                        if (!((got | add) >> s & 1) || s == q) continue;
                        tt B = P->TG[s]; if (noOp(B)) continue;
                        if ((sup && (A & B) == T) || (sub && (A | B) == T)) ok = true;
                    }
                }
                if (ok) add |= 1u << i;
            }
            got |= add; newly = add;
        }
        return got;
    }
    bool realizableFrom(tt f, const vector<tt>& A) const {
        for (size_t i = 0; i < A.size(); i++) { if (noOp(A[i])) continue; for (size_t j = i + 1; j < A.size(); j++) { if (noOp(A[j])) continue; if ((A[i] & A[j]) == f || (A[i] | A[j]) == f) return true; } }
        return false;
    }
    bool record(const vector<tt>& extra) {
        if (isSub) { subFound = true; return true; }
        lock_guard<mutex> lk(outMu);
        if (found.exchange(true)) return true;
        solution.assign(node + S->m, node + nn);
        vector<tt> avail(node, node + nn), rest = extra;
        while (!rest.empty()) {
            bool moved = false;
            for (size_t i = 0; i < rest.size(); i++) if (realizableFrom(rest[i], avail)) { avail.push_back(rest[i]); solution.push_back(rest[i]); rest.erase(rest.begin() + i); moved = true; break; }
            if (!moved) { fprintf(stderr, "internal: solution not realizable\n"); exit(3); }
        }
        return true;
    }
    bool oneExtra(uint32_t cl) {
        int K = P->K;
        vector<tt> avail(node, node + nn);
        for (int i = 0; i < K; i++) if ((cl >> i & 1) && !hhas(P->TG[i])) avail.push_back(P->TG[i]);
        uint32_t need = ((1u << K) - 1) & ~cl;
        for (size_t a = 0; a < avail.size(); a++) {
            if (noOp(avail[a])) continue;
            for (size_t b = a + 1; b < avail.size(); b++) {
                if (noOp(avail[b])) continue;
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
                            tt T = P->TG[i]; bool ok = false;
                            for (tt A : extra) {
                                if (noOp(A)) continue;
                                bool sup = (A & T) == T, sub = (A & T) == A;
                                if (!sup && !sub) continue;
                                for (tt B : avail) { if (noOp(B)) continue; if ((sup && (A & B) == T) || (sub && (A | B) == T)) { ok = true; break; } }
                                if (!ok) for (tt B : extra) { if (B == A || noOp(B)) continue; if ((sup && (A & B) == T) || (sub && (A | B) == T)) { ok = true; break; } }
                                if (ok) break;
                            }
                            if (ok) { got |= 1u << i; extra.push_back(T); progress = true; }
                        }
                    }
                    if ((got & need) == need) {
                        vector<tt> ex(avail.begin() + nn, avail.end()); ex.insert(ex.end(), extra.begin(), extra.end());
                        return record(ex);
                    }
                }
            }
        }
        return false;
    }
    int coverBound(uint32_t doneMask, int depth) {
        int best = 0, K = P->K, m = S->m; auto& C = cov[depth];
        for (int w = 0; w <= m - 1; w++) {
            int orp = 0;
            if (w >= 1) { bool need = false; for (int i = 0; i < K; i++) if (!(doneMask >> i & 1) && P->ranks[i] <= w) need = true;
                if (need) orp = C[2 * (w - 1)][(1u << S->levels[w - 1].L) - 1] - 1; }
            for (int w2 = 1; w2 <= m; w2++) {
                int andp = 0;
                if (w2 <= m - 1) { bool need = false; for (int i = 0; i < K; i++) if (!(doneMask >> i & 1) && P->ranks[i] > w2) need = true;
                    if (need) andp = C[2 * (w2 - 1) + 1][(1u << S->levels[w2 - 1].L) - 1] - 1; }
                int mid = 0; for (int i = 0; i < K; i++) if (!(doneMask >> i & 1) && P->ranks[i] > w && P->ranks[i] <= w2) mid++;
                best = max(best, orp + andp + mid);
            }
        }
        return best;
    }

    // ---- exact distance of a 1-input restriction (m = 5 -> 4) ----
    // returns true if dist(restricted problem) > thr (so the caller may prune)
    // exact distance of a 1-input restriction (5 -> 4 inputs): true if it exceeds thr.
    // memoOnly: answer from the memo only (false when unknown).
    bool restrictedDistExceeds(int q, int thr, bool memoOnly = false) {
        const Restr& R = P->R1[q];
        uint32_t J = P->R1J[q];
        if (!J) return false;
        const Space& S4 = SP[4];
        vector<tt> A;
        for (int i = 0; i < nn; i++) {
            tt v = _pext_u32(node[i], R.rows);
            if (v == 0 || v == S4.FULL) continue;
            bool inp = false; for (int z = 0; z < 4; z++) if (v == S4.X[z]) inp = true;
            if (inp) continue;
            A.push_back(v);
        }
        sort(A.begin(), A.end()); A.erase(unique(A.begin(), A.end()), A.end());
        string key; key.reserve(1 + 2 * A.size());
        key.push_back((char)J);
        for (tt v : A) { key.push_back((char)(v & 255)); key.push_back((char)(v >> 8)); }
        MemoEntry e{0, 255};
        if (gmemo.get(key, e)) memo->hits++;
        if (e.lb > thr) return true;
        if (e.ub <= thr || memoOnly) return false;
        if (thr >= Mtab[4][J] && Mtab[4][J] > 0 && exactM4) return false;  // fits from scratch
        memo->misses++;
        Problem* SPp = subProblems[J];
        if (!SPp) {
            vector<int> rk; for (int k = 1; k <= 4; k++) if (J >> (k - 1) & 1) rk.push_back(k);
            SPp = new Problem(makeProblem(4, rk, false)); subProblems[J] = SPp;
        }
        bool fits = child->solveFrom(SPp, A, thr);
        if (fits) e.ub = min<int>(e.ub, thr); else e.lb = max<int>(e.lb, thr + 1);
        gmemo.put(key, e);
        return !fits;
    }

    bool dfs(int k) {
        if (!isSub && found.load(memory_order_relaxed)) return true;
        nodesAt[k]++;
        int K = P->K, m = S->m;
        uint32_t doneMask = 0;
        for (int i = m; i < nn; i++) if (tix[i] >= 0) doneMask |= 1u << tix[i];
        uint32_t undone = ((1u << K) - 1) & ~doneMask;
        int t = __builtin_popcount(undone), r = N - k;
        if (t == 0) return record({});
        if (r < t) return false;
        uint32_t cl = closure(doneMask, cand[k]);
        if (cl == (1u << K) - 1) { vector<tt> ex; for (int i = 0; i < K; i++) if (undone >> i & 1) ex.push_back(P->TG[i]); return record(ex); }
        if (r <= t) return false;
        int rn[6] = {0};
        if (P->top) for (int i = 0; i < m; i++) rn[i] = max(0, (P->twoUses ? 2 : 1) - pu[i]);
        {
            int def = 0;
            for (int i = 0; i < m; i++) def += rn[i];
            for (int i = ninit; i < nn; i++) if (tix[i] < 0 && pu[i] == 0) def++;
            if (def > r + t) { pr[0]++; return false; }
        }
        for (size_t q = 0; q < P->Qs.size(); q++) {
            int need = P->Qs[q].val - qcnt[q];
            if (need <= 0) continue;
            int nonnew = __builtin_popcount(undone & P->Qs[q].constMask);
            if (P->Qs[q].F) nonnew = max(nonnew, rn[__builtin_ctz(P->Qs[q].F)]);
            if (need + nonnew > r) { pr[1]++; return false; }
        }
        if (RLEVEL >= 1) {
            // 2-input restrictions (m = 5) or 1-input restrictions (m = 4): exact 3-input distances
            const vector<Restr>& RR = (m == 5) ? P->R2 : P->R1;
            const vector<uint32_t>& RJ = (m == 5) ? P->R2J : P->R1J;
            const vector<uint32_t>& RC = (m == 5) ? P->R2const : P->R1const;
            const vector<uint16_t>& U = (m == 5) ? U2[k] : U1[k];
            if (m == 5 || m == 4)
                for (size_t q = 0; q < RR.size(); q++) {
                    if (!RJ[q]) continue;
                    int d = dist3[RJ[q]][U[q]];
                    int nonnew = __builtin_popcount(undone & RC[q]);
                    for (int i = 0; i < m; i++) if (RR[q].F >> i & 1) nonnew = max(nonnew, rn[i]);
                    if (d + nonnew > r) { pr[2]++; return false; }
                }
        }
        if (coverBound(doneMask, k) > r) { pr[4]++; return false; }
        if (r == t + 1) { if (oneExtra(cl)) return true; pr[5]++; return false; }
        if (RLEVEL >= 2 && m == 5 && child) {
            for (int pass = 0; pass < 2; pass++)
                for (size_t q = 0; q < P->R1.size(); q++) {
                    uint32_t J = P->R1J[q]; if (!J) continue;
                    int nonnew = max(__builtin_popcount(undone & P->R1const[q]), rn[__builtin_ctz(P->R1[q].F)]);
                    int thr = r - nonnew;
                    if (thr >= 10) continue;   // a sort4 circuit (10 gates) computes every restricted target set
                    if (restrictedDistExceeds(q, thr, pass == 0)) { pr[3]++; return false; }
                }
        }
        const vector<Cand>& C = cand[k];
        vector<Cand>& NC = cand[k + 1];
        for (size_t ci = 0; ci < C.size(); ci++) {
            tt f = C[ci].f;
            int j = max(C[ci].j, base);
            if (j < k && !(f > node[ninit + j])) continue;  // lex rule; node[ninit+j] = gate j+1
            int savePu[MAXG + 30]; memcpy(savePu, pu, sizeof(int) * nn);
            placeNode(f, true);
            uint64_t qm = qAdd(f);
            vector<Cand> fresh;
            if (!noOp(f))
                for (int s = 0; s < nn - 1; s++) {
                    tt Sx = node[s]; if (noOp(Sx)) continue;
                    tt a = f & Sx, o = f | Sx;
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
            if (m == 5) { U2[k + 1] = U2[k]; u2Add(U2[k + 1], f); }
            if (m == 4) { U1[k + 1] = U1[k]; u1Add(U1[k + 1], f); }
            bool res = dfs(k + 1);
            qRemove(qm);
            nn--; hdel(f);
            memcpy(pu, savePu, sizeof(int) * nn);
            if (res) return true;
        }
        return false;
    }

    // set up: inputs, then initial functions (prefix gates for the top problem, restricted set A for
    // sub-problems); gates are counted only after the initial block.
    void setup(const Problem* P_, const vector<tt>& init, bool initAreGates, int N_) {
        P = P_; S = &SP[P->m]; N = N_;
        int m = S->m;
        hinit(); nn = 0;
        for (int i = 0; i < m; i++) { node[nn] = S->X[i]; pu[nn] = 0; tix[nn] = -1; hins(S->X[i]); nn++; }
        cov[0].assign(2 * S->levels.size(), {});
        for (size_t li = 0; li < S->levels.size(); li++) for (int v = 0; v < 2; v++) { cov[0][2 * li + v].assign(1u << S->levels[li].L, 255); cov[0][2 * li + v][0] = 0; }
        for (int i = 0; i < m; i++) covAdd(cov[0], S->X[i]);
        for (size_t q = 0; q < P->Qs.size(); q++) qcnt[q] = 0;
        vector<uint16_t> u(m == 5 ? P->R2.size() : P->R1.size(), 0);
        for (tt f : init) { placeNode(f, false); qAdd(f); covAdd(cov[0], f); if (m == 5) u2Add(u, f); if (m == 4) u1Add(u, f); }
        for (int i = 0; i < nn; i++) pu[i] = 0;
        if (initAreGates) {
            // optimistic reads inside the prefix: every realization from the whole prefix set
            for (int g = m; g < nn; g++) {
                vector<int> seen(nn, 0);
                for (int a = 0; a < nn; a++) { if (a == g || noOp(node[a])) continue;
                    for (int b = a + 1; b < nn; b++) { if (b == g || noOp(node[b])) continue;
                        if ((node[a] & node[b]) == node[g] || (node[a] | node[b]) == node[g]) seen[a] = seen[b] = 1; } }
                for (int a = 0; a < nn; a++) pu[a] += seen[a];
            }
            ninit = m; base = init.size();
        } else {
            ninit = nn; base = 0;
        }
        vector<Cand> C;
        for (int a = 0; a < nn; a++) { if (noOp(node[a])) continue;
            for (int b = a + 1; b < nn; b++) { if (noOp(node[b])) continue;
                tt x = node[a] & node[b], o = node[a] | node[b];
                if (!hhas(x)) C.push_back({x, base}); if (!hhas(o)) C.push_back({o, base}); } }
        sort(C.begin(), C.end(), [](const Cand& x, const Cand& y) { return x.f < y.f; });
        C.erase(unique(C.begin(), C.end(), [](const Cand& x, const Cand& y) { return x.f == y.f; }), C.end());
        cand[base] = C; cov[base] = cov[0];
        if (m == 5) U2[base] = u; if (m == 4) U1[base] = u;
    }
    // sub-problem: can the targets be completed from A with <= budget new gates?
    bool solveFrom(const Problem* P_, const vector<tt>& A, int budget) {
        isSub = true; subFound = false;
        setup(P_, A, false, budget);
        dfs(0);
        return subFound;
    }
};

// ---------------- symmetry for the prefix ----------------
static int gN;
static vector<vector<int>> perms;
static bool selfdualTop;
static tt applyPerm(const vector<int>& img, tt f, int NP) { tt r = 0; for (int x = 0; x < NP; x++) if (f >> x & 1) r |= 1u << img[x]; return r; }
static tt dualOf(tt f, int NP) { tt r = 0; for (int x = 0; x < NP; x++) if (!(f >> (NP - 1 - x) & 1)) r |= 1u << x; return r; }
static vector<tt> canonical(const vector<tt>& s, int n) {
    int NP = 1 << n; vector<tt> best, cur(s.size());
    for (int d = 0; d < (selfdualTop ? 2 : 1); d++)
        for (auto& img : perms) {
            for (size_t i = 0; i < s.size(); i++) cur[i] = applyPerm(img, d ? dualOf(s[i], NP) : s[i], NP);
            sort(cur.begin(), cur.end());
            if (best.empty() || cur < best) best = cur;
        }
    return best;
}

int main(int argc, char** argv) {
    if (argc < 3) { fprintf(stderr, "usage: msearch3 n N [-k ranks] [-t table] [-D prefix] [-j threads] [-R level] [-v]\n"); return 2; }
    int n = atoi(argv[1]); int N = atoi(argv[2]); gN = N;
    string rk, tabfile;
    for (int i = 3; i < argc; i++) {
        string a = argv[i];
        if (a == "-k") rk = argv[++i]; else if (a == "-t") tabfile = argv[++i];
        else if (a == "-D") PREFIXD = atoi(argv[++i]); else if (a == "-j") NTHREADS = atoi(argv[++i]);
        else if (a == "-R") RLEVEL = atoi(argv[++i]); else if (a == "-v") VERB++;
        else if (a == "-F") ++i;  /* accepted for build_table.py compatibility */
        else if (a == "-P") { string s = argv[++i]; size_t c = s.find(':'); PFROM = stoul(s.substr(0, c)); if (c + 1 < s.size()) PTO = stoul(s.substr(c + 1)); }
        else { fprintf(stderr, "unknown option %s\n", a.c_str()); return 2; }
    }
    if (n < 2 || n > 5) { fprintf(stderr, "n must be 2..5\n"); return 2; }
    for (int m = 2; m <= 5; m++) SP[m].init(m);
    buildDist3();
    vector<int> ranks;
    if (rk.empty()) for (int k = 1; k <= n; k++) ranks.push_back(k);
    else { stringstream ss(rk); string tok; while (getline(ss, tok, ',')) ranks.push_back(stoi(tok)); }
    sort(ranks.begin(), ranks.end());
    uint32_t Kmask = 0; for (int k : ranks) Kmask |= 1u << (k - 1);
    memset(Mtab, 0, sizeof Mtab);
    if (!tabfile.empty()) {
        ifstream in(tabfile); string line;
        while (getline(in, line)) {
            if (line.empty() || line[0] == '#') continue;
            stringstream ss(line); int m, mask, v; if (!(ss >> m >> mask >> v)) continue;
            bool smaller = m < n || (m == n && (mask & ~Kmask) == 0 && (uint32_t)mask != Kmask);
            if (!smaller) continue;
            Mtab[m][mask] = max(Mtab[m][mask], v);
        }
    }
    // the 3-input table is exact and self-computed; cross-check against the file where present
    for (int J = 1; J < 8; J++) { int v = dist3[J][0]; if (Mtab[3][J] && Mtab[3][J] != v) { fprintf(stderr, "table mismatch M3(%d): %d vs %d\n", J, Mtab[3][J], v); return 3; } Mtab[3][J] = v; }
    Problem top = makeProblem(n, ranks, true);
    { vector<int> dr; for (int k : ranks) dr.push_back(n + 1 - k); sort(dr.begin(), dr.end()); selfdualTop = dr == top.ranks; }
    if (VERB) fprintf(stderr, "Q=%zu R1=%zu R2=%zu\n", top.Qs.size(), top.R1.size(), top.R2.size());
    { vector<int> p(n); iota(p.begin(), p.end(), 0);
      do { vector<int> img(1 << n); for (int x = 0; x < (1 << n); x++) { int y = 0; for (int i = 0; i < n; i++) if (x >> i & 1) y |= 1 << p[i]; img[x] = y; } perms.push_back(img); } while (next_permutation(p.begin(), p.end())); }
    auto t0 = chrono::steady_clock::now();
    const Space& S = SP[n];
    int D = min(PREFIXD, N);
    vector<vector<tt>> layer = {{}};
    for (int d = 0; d < D; d++) {
        set<vector<tt>> nxt;
        for (auto& s : layer) {
            vector<tt> avail(S.X, S.X + n); avail.insert(avail.end(), s.begin(), s.end());
            set<tt> have(avail.begin(), avail.end());
            for (size_t a = 0; a < avail.size(); a++) { if (S.noOperand(avail[a])) continue;
                for (size_t b = a + 1; b < avail.size(); b++) { if (S.noOperand(avail[b])) continue;
                    for (int op = 0; op < 2; op++) { tt f = op ? (avail[a] | avail[b]) : (avail[a] & avail[b]);
                        if (have.count(f)) continue; vector<tt> s2 = s; s2.push_back(f); nxt.insert(canonical(s2, n)); } } }
        }
        layer.assign(nxt.begin(), nxt.end());
    }
    // realization order for each prefix
    vector<vector<tt>> prefixes;
    for (auto s : layer) {
        vector<tt> avail(S.X, S.X + n), out;
        while (!s.empty()) {
            bool moved = false;
            for (size_t i = 0; i < s.size(); i++) {
                bool ok = false;
                for (size_t a = 0; a < avail.size() && !ok; a++) { if (S.noOperand(avail[a])) continue; for (size_t b = a + 1; b < avail.size(); b++) { if (S.noOperand(avail[b])) continue; if ((avail[a] & avail[b]) == s[i] || (avail[a] | avail[b]) == s[i]) { ok = true; break; } } }
                if (ok) { avail.push_back(s[i]); out.push_back(s[i]); s.erase(s.begin() + i); moved = true; break; }
            }
            if (!moved) { fprintf(stderr, "internal: prefix not realizable\n"); return 3; }
        }
        prefixes.push_back(out);
    }
    if (PTO > prefixes.size()) PTO = prefixes.size();
    atomic<size_t> next(PFROM);
    vector<Engine*> E(NTHREADS);
    vector<thread> th;
    for (int ti = 0; ti < NTHREADS; ti++) {
        E[ti] = new Engine(); E[ti]->child = new Engine(); E[ti]->memo = new Memo();
        th.emplace_back([&, ti]() {
            while (!found.load()) {
                size_t i = next.fetch_add(1);
                if (i >= PTO) break;
                E[ti]->setup(&top, prefixes[i], true, N);
                E[ti]->dfs(E[ti]->base);
                if (VERB >= 2 || (VERB && (i + 1) % max<size_t>(1, prefixes.size() / 20) == 0))
                    fprintf(stderr, "prefix %zu/%zu done (%.0fs)\n", i + 1, prefixes.size(), chrono::duration<double>(chrono::steady_clock::now() - t0).count());
            }
        });
    }
    for (auto& t : th) t.join();
    double secs = chrono::duration<double>(chrono::steady_clock::now() - t0).count();
    uint64_t tot = 0, prs[8] = {0}, hits = 0, misses = 0, subnodes = 0;
    vector<uint64_t> per(MAXG + 2, 0);
    for (auto* e : E) {
        for (int d = 0; d <= MAXG + 1; d++) { per[d] += e->nodesAt[d]; tot += e->nodesAt[d];  subnodes += e->child->nodesAt[d]; }
        for (int i = 0; i < 8; i++) prs[i] += e->pr[i];
        hits += e->memo->hits; misses += e->memo->misses;
    }
    fprintf(stderr, "n=%d N=%d ranks=", n, N); for (int k : ranks) fprintf(stderr, "%d,", k);
    fprintf(stderr, " D=%d R=%d Q=%zu prefixes=%zu (ran %zu..%zu) nodes=%llu (", D, RLEVEL, top.Qs.size(), prefixes.size(), PFROM, PTO, (unsigned long long)tot);
    for (int d = 0; d <= N; d++) if (per[d]) fprintf(stderr, "%d:%llu ", d, (unsigned long long)per[d]);
    fprintf(stderr, ") prune use=%llu Q=%llu R2=%llu R1=%llu cover=%llu exact=%llu  memo hit/miss=%llu/%llu subnodes=%llu time=%.2fs\n",
            (unsigned long long)prs[0], (unsigned long long)prs[1], (unsigned long long)prs[2], (unsigned long long)prs[3], (unsigned long long)prs[4], (unsigned long long)prs[5],
            (unsigned long long)hits, (unsigned long long)misses, (unsigned long long)subnodes, secs);
    if (found) { printf("FOUND %zu\n", solution.size()); for (tt f : solution) printf("%08x\n", f); return 10; }
    if (PFROM > 0 || PTO < prefixes.size()) printf("NONE <= %d in prefixes [%zu, %zu) of %zu\n", N, PFROM, PTO, prefixes.size());
    else printf("NONE <= %d\n", N);
    return 20;
}
