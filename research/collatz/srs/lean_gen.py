#!/usr/bin/env python3
"""Generate lean/Srscert/Avoid.lean: Lean 4 proofs of the residue-avoidance theorems that the
exact graph prover (`srscert graph C K CLASSES`) decides for the Collatz map C.

For each claim "every trajectory that never reaches 1 meets A (mod M = 2^k) infinitely often"
the generated proof has the shape of the graph argument:

* the only expanding cycle in these graphs is the one of the 2-adic integer -1,
  `M-1 -> M-2 -> M-1`. Following it forever would make `2^j | n+1` for every j (one round
  multiplies n+1 by 3/2), so a trajectory leaves it through `e = M/2 - 1`.
* every other edge r -> r' decreases the weighted size `w(r) * n` once n >= N (even edges need
  w(r') < 2 w(r), odd edges 3 w(r') < w(r)); the integer weights come from a monotone
  fixpoint (the integer form of Bellman-Ford). Numbers below N are checked by evaluation.

Claims fall into four shapes, by what the cycle {M-1, M-2} touches:
  N  the cycle is broken (M-1 or M-2 in A): one weighted induction.
  X  the exit e hits A (e in A, or 3e+1 in A): pin the cycle first, then the induction treats
     entering the cycle as a contradiction.
  Y  the exit e is an ordinary vertex but nothing enters the cycle (M-4 in A): the induction
     first, then the cycle, whose exit lands in the induction's domain.
  Z  both: not generated (the graph prover still proves these).

    python3 lean_gen.py > ../../../lean/Srscert/Avoid.lean
"""
import sys

CLAIMS_FILE = __file__.rsplit("/", 1)[0] + "/graph-claims.txt"


def col(n):
    return n // 2 if n % 2 == 0 else 3 * n + 1


def succ(r, m):
    if r % 2 == 0:
        return sorted({(r // 2) % m, (r // 2 + m // 2) % m}), "even"
    return [(3 * r + 1) % m], "odd"


def steps_to_one(n):
    s = 0
    while n != 1:
        n, s = col(n), s + 1
    return s


def shape(m, avoid):
    top, second, exit_, entry = m - 1, m - 2, m // 2 - 1, m - 4
    if top in avoid or second in avoid:
        return "N"
    if exit_ in avoid or (3 * exit_ + 1) % m in avoid:
        return "X"
    if entry in avoid:
        return "Y"
    return "Z"


def weights(m, avoid, cyc):
    R = [r for r in range(m) if r not in avoid and r not in cyc]
    edges = []
    for r in R:
        ss, kind = succ(r, m)
        for s in ss:
            if s in R:
                edges.append((r, s, kind))
    w = {r: 1 for r in R}
    while True:
        changed = False
        for r, s, kind in edges:
            need = 3 * w[s] + 1 if kind == "odd" else w[s] // 2 + 1
            if w[r] < need:
                w[r], changed = need, True
        if not changed:
            break
        if max(w.values()) > 10**9:
            return None, None
    n0 = 2
    for r, s, kind in edges:
        if kind == "odd":
            n0 = max(n0, w[s] // (w[r] - 3 * w[s]) + 1)
    return w, n0


def lit(avoid):
    return "[" + ", ".join(str(a) for a in sorted(avoid)) + "]"


def gen_claim(k, avoid):
    m = 1 << k
    avoid = set(avoid)
    sh = shape(m, avoid)
    if sh == "Z":
        return gen_claim_z(k, avoid)
    cyc = set() if sh == "N" else {m - 1, m - 2}
    w, n0 = weights(m, avoid, cyc)
    if w is None:
        return None, "no-weights"
    A = lit(avoid)
    name = f"C{m}_" + "_".join(str(a) for a in sorted(avoid))
    top, second, e = m - 1, m - 2, m // 2 - 1
    L = []
    L.append(f"namespace {name}\n")
    L.append(f"/-- Weights of the potential for the graph mod {m} without {A}. -/")
    L.append("def w : Nat → Nat")
    for r in sorted(w):
        L.append(f"  | {r} => {w[r]}")
    L.append("  | _ => 1\n")

    def hit_exit(var, hyp, hn):
        # var % m = e ; show contradiction with ¬ HitsIn
        if e in avoid:
            return f"absurd (hitsIn_self (by rw [{hyp}]; decide)) {hn}"
        return (f"absurd (hitsIn_col (by rw [col_odd (n := {var}) (by omega)]; "
                f"exact hitsIn_self (by rw [show (3 * ({var}) + 1) % {m} = {(3 * e + 1) % m} by omega]; decide))) {hn}")

    pin_dvd_tail = [
        "      have he : (3 * n + 1) / 2 + 1 = 3 * ((n + 1) / 2) := by omega",
        "      rw [he] at hd",
        "      have hc : (2 ^ j).Coprime 3 := Nat.Coprime.pow_left j (by decide)",
        "      obtain ⟨c, hc'⟩ := Nat.Coprime.dvd_of_dvd_mul_left hc hd",
        "      have e3 : n + 1 = 2 * ((n + 1) / 2) := by omega",
        "      exact ⟨c, by rw [e3, hc', Nat.pow_succ, Nat.mul_comm (2 ^ j) 2, Nat.mul_assoc]⟩\n",
    ]
    pin_head = [
        "  induction j with",
        "  | succ j ih =>",
        "    intro n htop hn" + (" hr" if sh == "Y" else ""),
        "    have h1 : col n = 3 * n + 1 := col_odd (by omega)",
        "    have h2 : col (3 * n + 1) = (3 * n + 1) / 2 := col_even (by omega)",
        "    have e2 : iter 2 n = (3 * n + 1) / 2 := by show col (col n) = _; rw [h1, h2]",
        f"    have hnx : ¬ HitsIn {m} {A} ((3 * n + 1) / 2) := fun h =>",
        "      hn (hitsIn_iter (k := 2) (by rw [e2]; exact h))",
    ]

    if sh == "X":
        L.append(f"/-- The cycle of −1 (`{top} → {second} → {top}`): staying on it forever would make "
                 "`2^j ∣ n + 1` for every `j`. -/")
        L.append(f"theorem pin (j : Nat) : ∀ n, n % {m} = {top} → ¬ HitsIn {m} {A} n → 2 ^ j ∣ n + 1 := by")
        L += pin_head[:1]
        L.append("  | zero => intro n _ _; exact Nat.one_dvd _")
        L += pin_head[1:]
        L.append(f"    have hx : ((3 * n + 1) / 2) % {m} = {e} ∨ ((3 * n + 1) / 2) % {m} = {top} := by omega")
        L.append("    rcases hx with hlo | htop'")
        L.append("    · exact " + hit_exit("(3 * n + 1) / 2", "hlo", "hnx"))
        L.append("    · have hd := ih _ htop' hnx")
        L += pin_dvd_tail
        L.append(f"theorem hits_top {{n : Nat}} (h : n % {m} = {top}) : HitsIn {m} {A} n := by")
        L.append("  apply Classical.byContradiction")
        L.append("  intro hn")
        L.append("  have := Nat.le_of_dvd (by omega) (pin (n + 1) n h hn)")
        L.append("  have := @Nat.lt_two_pow_self (n + 1)")
        L.append("  omega\n")
        L.append(f"theorem hits_second {{n : Nat}} (h : n % {m} = {second}) : HitsIn {m} {A} n := by")
        L.append("  apply Classical.byContradiction")
        L.append("  intro hn")
        L.append("  have hc : col n = n / 2 := col_even (by omega)")
        L.append(f"  have hx : (n / 2) % {m} = {e} ∨ (n / 2) % {m} = {top} := by omega")
        L.append(f"  have hn' : ¬ HitsIn {m} {A} (n / 2) := fun h' => hn (hitsIn_col (by rw [hc]; exact h'))")
        L.append("  rcases hx with hlo | htop'")
        L.append("  · exact " + hit_exit("n / 2", "hlo", "hn'"))
        L.append("  · exact hn' (hits_top htop')\n")

    # the weighted induction
    excl = sh == "Y"
    hyp = f" n % {m} ≠ {top} → n % {m} ≠ {second} →" if excl else ""
    L.append(f"/-- A trajectory that never meets {A} (mod {m}) reaches 1"
             + (f" (outside the cycle `{{{second}, {top}}}`)" if excl else "") + ". -/")
    L.append(f"theorem reach : ∀ μ n, w (n % {m}) * n = μ → 1 ≤ n →{hyp}")
    L.append(f"    ¬ HitsIn {m} {A} n → Reaches n := by")
    L.append("  intro μ")
    L.append("  induction μ using Nat.strongRecOn with")
    L.append("  | _ μ ih =>")
    L.append("  intro n hm hpos" + (" htop hsec" if excl else "") + " hn")
    L.append("  have step : ∀ n', col n = n' → 1 ≤ n' →" + (f" n' % {m} ≠ {top} → n' % {m} ≠ {second} →" if excl else ""))
    L.append(f"      w (n' % {m}) * n' < μ → Reaches n := by")
    L.append("    intro n' hc hp" + (" a b" if excl else "") + " hl")
    L.append("    subst hc")
    L.append("    exact reaches_col (ih _ hl (col n) rfl hp" + (" a b" if excl else "") + " (fun h => hn (hitsIn_col h)))")
    L.append(f"  by_cases hs : n < {n0}")
    small = list(range(1, n0))
    L.append("  · have : " + " ∨ ".join(f"n = {i}" for i in small) + " := by omega")
    L.append("    rcases this with " + " | ".join("rfl" for _ in small))
    for i in small:
        L.append(f"    · exact ⟨{steps_to_one(i)}, by decide +kernel⟩")
    residues = [r for r in range(m) if not (excl and r in cyc)]
    L.append("  have hr : " + " ∨ ".join(f"n % {m} = {r}" for r in residues) + " := by omega")
    L.append("  rcases hr with " + " | ".join("h" for _ in residues))
    for r in residues:
        L.append(f"  · -- {r} (mod {m})")
        if r in avoid:
            L.append("    exact absurd (hitsIn_self (by rw [h]; decide)) hn")
            continue
        if sh == "X" and r == top:
            L.append("    exact absurd (hits_top h) hn")
            continue
        if sh == "X" and r == second:
            L.append("    exact absurd (hits_second h) hn")
            continue
        ss, kind = succ(r, m)
        if kind == "even":
            L.append("    have hc : col n = n / 2 := col_even (by omega)")
            tgt = "n / 2"
        else:
            L.append("    have hc : col n = 3 * n + 1 := col_odd (by omega)")
            tgt = "3 * n + 1"
        if len(ss) == 1:
            L.append(f"    have h' : ({tgt}) % {m} = {ss[0]} := by omega")
            branches = [(ss[0], "    ")]
        else:
            L.append(f"    have h' : ({tgt}) % {m} = {ss[0]} ∨ ({tgt}) % {m} = {ss[1]} := by omega")
            L.append("    rcases h' with h' | h'")
            branches = [(s, "    · ") for s in ss]
        for s, pre in branches:
            if s in avoid:
                L.append(f"{pre}exact absurd (hitsIn_col (by rw [hc]; exact hitsIn_self (by rw [h']; decide))) hn")
            elif sh == "X" and s == top:
                L.append(f"{pre}exact absurd (hitsIn_col (by rw [hc]; exact hits_top h')) hn")
            elif sh == "X" and s == second:
                L.append(f"{pre}exact absurd (hitsIn_col (by rw [hc]; exact hits_second h')) hn")
            else:
                assert s in w, (k, avoid, r, s)
                extra = " (by omega) (by omega)" if excl else ""
                L.append(f"{pre}exact step _ hc (by omega){extra} (by rw [← hm, h, h']; simp only [w]; omega)")
    L.append("")

    if sh == "Y":
        L.append(f"/-- The cycle of −1 (`{top} → {second} → {top}`), left only through {e}. -/")
        L.append(f"theorem pin (j : Nat) :")
        L.append(f"    ∀ n, n % {m} = {top} → ¬ HitsIn {m} {A} n → ¬ Reaches n → 2 ^ j ∣ n + 1 := by")
        L += pin_head[:1]
        L.append("  | zero => intro n _ _ _; exact Nat.one_dvd _")
        L += pin_head[1:]
        L.append("    have hrx : ¬ Reaches ((3 * n + 1) / 2) := fun h =>")
        L.append("      hr (reaches_iter (k := 2) (by rw [e2]; exact h))")
        L.append(f"    have hx : ((3 * n + 1) / 2) % {m} = {e} ∨ ((3 * n + 1) / 2) % {m} = {top} := by omega")
        L.append("    rcases hx with hlo | htop'")
        L.append("    · exact absurd (reach _ _ rfl (by omega) (by omega) (by omega) hnx) hrx")
        L.append("    · have hd := ih _ htop' hnx hrx")
        L += pin_dvd_tail

    L.append(f"/-- A trajectory of `n ≥ 1` that never meets {A} (mod {m}) reaches 1. -/")
    L.append(f"theorem reaches_all (n : Nat) (hpos : 1 ≤ n) (hn : ¬ HitsIn {m} {A} n) : Reaches n := by")
    if sh == "Y":
        L.append(f"  have top : ∀ x, x % {m} = {top} → ¬ HitsIn {m} {A} x → Reaches x := fun x h hx => by")
        L.append("    apply Classical.byContradiction")
        L.append("    intro hr")
        L.append("    have := Nat.le_of_dvd (by omega) (pin (x + 1) x h hx hr)")
        L.append("    have := @Nat.lt_two_pow_self (x + 1)")
        L.append("    omega")
        L.append(f"  by_cases h1 : n % {m} = {top}")
        L.append("  · exact top n h1 hn")
        L.append(f"  by_cases h2 : n % {m} = {second}")
        L.append("  · have hc : col n = n / 2 := col_even (by omega)")
        L.append(f"    have hn' : ¬ HitsIn {m} {A} (n / 2) := fun h => hn (hitsIn_col (by rw [hc]; exact h))")
        L.append("    apply reaches_col")
        L.append("    rw [hc]")
        L.append(f"    have : (n / 2) % {m} = {e} ∨ (n / 2) % {m} = {top} := by omega")
        L.append("    rcases this with h | h")
        L.append("    · exact reach _ _ rfl (by omega) (by omega) (by omega) hn'")
        L.append("    · exact top _ h hn'")
        L.append("  · exact reach _ n rfl hpos h1 h2 hn\n")
    else:
        L.append("  exact reach _ n rfl hpos hn\n")
    L.append(f"/-- **Theorem.** Every Collatz trajectory that never reaches 1 meets {A} (mod {m})")
    L.append("infinitely often. -/")
    L.append(f"theorem avoid (n : Nat) (hn : 1 ≤ n) (hnc : ∀ t, iter t n ≠ 1) :")
    L.append(f"    ∀ t, ∃ s, t ≤ s ∧ iter s n % {m} ∈ {A} :=")
    L.append("  avoid_of_reaches (fun x hx h => reaches_all x hx h) n hn hnc\n")
    L.append(f"end {name}\n")
    return "\n".join(L), sh


def gen_claim_z(k, avoid):
    """Shape Z: the cycle {M-1, M-2} is entered from M-4 and left through e = M/2-1, both
    ordinary vertices. Since the cycle is its own strongly connected component, nothing that e
    reaches leads back into it: prove those vertices (`after`) first, then the cycle, then the
    rest, which may step into the cycle or into `after`."""
    m = 1 << k
    avoid = set(avoid)
    top, second, e = m - 1, m - 2, m // 2 - 1
    cyc = {top, second}
    w, n0 = weights(m, avoid, cyc)
    if w is None:
        return None, "no-weights"
    after, todo = {e}, [e]
    while todo:
        r = todo.pop()
        for s in succ(r, m)[0]:
            if s not in avoid and s not in after:
                after.add(s)
                todo.append(s)
    if after & cyc:
        return None, "Z-not-isolated"
    A = lit(avoid)
    name = f"C{m}_" + "_".join(str(a) for a in sorted(avoid))
    aft = sorted(after)
    inaft = lambda v: "(" + " ∨ ".join(f"{v} % {m} = {a}" for a in aft) + ")"
    small = list(range(1, n0))
    L = [f"namespace {name}\n"]
    L.append(f"/-- Weights of the potential for the graph mod {m} without {A}. -/")
    L.append("def w : Nat → Nat")
    for r in sorted(w):
        L.append(f"  | {r} => {w[r]}")
    L.append("  | _ => 1\n")

    def small_cases(L):
        L.append(f"  by_cases hs : n < {n0}")
        L.append("  · have : " + " ∨ ".join(f"n = {i}" for i in small) + " := by omega")
        L.append("    rcases this with " + " | ".join("rfl" for _ in small))
        for i in small:
            L.append(f"    · exact ⟨{steps_to_one(i)}, by decide +kernel⟩")

    def induction_head(L, name_, extra_hyp, extra_names):
        L.append(f"theorem {name_} : ∀ μ n, w (n % {m}) * n = μ → 1 ≤ n →{extra_hyp}")
        L.append(f"    ¬ HitsIn {m} {A} n → Reaches n := by")
        L.append("  intro μ")
        L.append("  induction μ using Nat.strongRecOn with")
        L.append("  | _ μ ih =>")
        L.append(f"  intro n hm hpos{extra_names} hn")

    # 1. the part after the cycle's exit
    L.append(f"/-- Vertices reachable from the exit {e} of the cycle of −1 never lead back into it. -/")
    induction_head(L, "reach_after", " " + inaft("n") + " →", " hin")
    L.append("  have step : ∀ n', col n = n' → 1 ≤ n' → " + inaft("n'") + " →")
    L.append(f"      w (n' % {m}) * n' < μ → Reaches n := by")
    L.append("    intro n' hc hp hi hl")
    L.append("    subst hc")
    L.append("    exact reaches_col (ih _ hl (col n) rfl hp hi (fun h => hn (hitsIn_col h)))")
    small_cases(L)
    L.append("  rcases hin with " + " | ".join("h" for _ in aft))
    for r in aft:
        L += step_lines(r, m, avoid, w, lambda s: s in after, "    ", ["(by omega)"])
    L.append("")

    # 2. the cycle
    L.append(f"/-- The cycle of −1 (`{top} → {second} → {top}`), left only through {e}. -/")
    L.append(f"theorem pin (j : Nat) :")
    L.append(f"    ∀ n, n % {m} = {top} → ¬ HitsIn {m} {A} n → ¬ Reaches n → 2 ^ j ∣ n + 1 := by")
    L.append("  induction j with")
    L.append("  | zero => intro n _ _ _; exact Nat.one_dvd _")
    L.append("  | succ j ih =>")
    L.append("    intro n htop hn hr")
    L.append("    have h1 : col n = 3 * n + 1 := col_odd (by omega)")
    L.append("    have h2 : col (3 * n + 1) = (3 * n + 1) / 2 := col_even (by omega)")
    L.append("    have e2 : iter 2 n = (3 * n + 1) / 2 := by show col (col n) = _; rw [h1, h2]")
    L.append(f"    have hnx : ¬ HitsIn {m} {A} ((3 * n + 1) / 2) := fun h =>")
    L.append("      hn (hitsIn_iter (k := 2) (by rw [e2]; exact h))")
    L.append("    have hrx : ¬ Reaches ((3 * n + 1) / 2) := fun h =>")
    L.append("      hr (reaches_iter (k := 2) (by rw [e2]; exact h))")
    L.append(f"    have hx : ((3 * n + 1) / 2) % {m} = {e} ∨ ((3 * n + 1) / 2) % {m} = {top} := by omega")
    L.append("    rcases hx with hlo | htop'")
    L.append("    · exact absurd (reach_after _ _ rfl (by omega) (by omega) hnx) hrx")
    L.append("    · have hd := ih _ htop' hnx hrx")
    L.append("      have he : (3 * n + 1) / 2 + 1 = 3 * ((n + 1) / 2) := by omega")
    L.append("      rw [he] at hd")
    L.append("      have hc : (2 ^ j).Coprime 3 := Nat.Coprime.pow_left j (by decide)")
    L.append("      obtain ⟨c, hc'⟩ := Nat.Coprime.dvd_of_dvd_mul_left hc hd")
    L.append("      have e3 : n + 1 = 2 * ((n + 1) / 2) := by omega")
    L.append("      exact ⟨c, by rw [e3, hc', Nat.pow_succ, Nat.mul_comm (2 ^ j) 2, Nat.mul_assoc]⟩\n")
    L.append(f"theorem reaches_top {{n : Nat}} (h : n % {m} = {top}) (hn : ¬ HitsIn {m} {A} n) : Reaches n := by")
    L.append("  apply Classical.byContradiction")
    L.append("  intro hr")
    L.append("  have := Nat.le_of_dvd (by omega) (pin (n + 1) n h hn hr)")
    L.append("  have := @Nat.lt_two_pow_self (n + 1)")
    L.append("  omega\n")
    L.append(f"theorem reaches_second {{n : Nat}} (h : n % {m} = {second}) (hn : ¬ HitsIn {m} {A} n) : Reaches n := by")
    L.append("  have hc : col n = n / 2 := col_even (by omega)")
    L.append(f"  have hn' : ¬ HitsIn {m} {A} (n / 2) := fun h' => hn (hitsIn_col (by rw [hc]; exact h'))")
    L.append("  apply reaches_col")
    L.append("  rw [hc]")
    L.append(f"  have : (n / 2) % {m} = {e} ∨ (n / 2) % {m} = {top} := by omega")
    L.append("  rcases this with h' | h'")
    L.append("  · exact reach_after _ _ rfl (by omega) (by omega) hn'")
    L.append("  · exact reaches_top h' hn'\n")

    # 3. everything
    L.append(f"/-- A trajectory of `n ≥ 1` that never meets {A} (mod {m}) reaches 1. -/")
    induction_head(L, "reach", "", "")
    L.append(f"  have step : ∀ n', col n = n' → 1 ≤ n' → w (n' % {m}) * n' < μ → Reaches n := by")
    L.append("    intro n' hc hp hl")
    L.append("    subst hc")
    L.append("    exact reaches_col (ih _ hl (col n) rfl hp (fun h => hn (hitsIn_col h)))")
    small_cases(L)
    L.append("  have hr : " + " ∨ ".join(f"n % {m} = {r}" for r in range(m)) + " := by omega")
    L.append("  rcases hr with " + " | ".join("h" for _ in range(m)))
    for r in range(m):
        if r in avoid:
            L.append(f"  · exact absurd (hitsIn_self (by rw [h]; decide)) hn")
        elif r == top:
            L.append("  · exact reaches_top h hn")
        elif r == second:
            L.append("  · exact reaches_second h hn")
        elif r in after:
            L.append("  · exact reach_after _ n rfl hpos (by omega) hn")
        else:
            L += step_lines(r, m, avoid, w, lambda s: s not in after and s not in cyc, "    ", [],
                            special={top: "reaches_top", second: "reaches_second"}, after=after)
    L.append("")
    L.append(f"theorem reaches_all (n : Nat) (hpos : 1 ≤ n) (hn : ¬ HitsIn {m} {A} n) : Reaches n :=")
    L.append("  reach _ n rfl hpos hn\n")
    L.append(f"/-- **Theorem.** Every Collatz trajectory that never reaches 1 meets {A} (mod {m})")
    L.append("infinitely often. -/")
    L.append(f"theorem avoid (n : Nat) (hn : 1 ≤ n) (hnc : ∀ t, iter t n ≠ 1) :")
    L.append(f"    ∀ t, ∃ s, t ≤ s ∧ iter s n % {m} ∈ {A} :=")
    L.append("  avoid_of_reaches (fun x hx h => reaches_all x hx h) n hn hnc\n")
    L.append(f"end {name}\n")
    return "\n".join(L), "Z"


def step_lines(r, m, avoid, w, in_ind, ind, extra, special=None, after=None):
    """Case `n % m = r` of a weighted induction: step to each successor."""
    special = special or {}
    after = after or set()
    L = [f"  · -- {r} (mod {m})"]
    ss, kind = succ(r, m)
    if kind == "even":
        L.append(ind + "have hc : col n = n / 2 := col_even (by omega)")
        tgt = "n / 2"
    else:
        L.append(ind + "have hc : col n = 3 * n + 1 := col_odd (by omega)")
        tgt = "3 * n + 1"
    if len(ss) == 1:
        L.append(ind + f"have h' : ({tgt}) % {m} = {ss[0]} := by omega")
        branches = [(ss[0], ind)]
    else:
        L.append(ind + f"have h' : ({tgt}) % {m} = {ss[0]} ∨ ({tgt}) % {m} = {ss[1]} := by omega")
        L.append(ind + "rcases h' with h' | h'")
        branches = [(s, ind + "· ") for s in ss]
    for s, pre in branches:
        if s in avoid:
            L.append(f"{pre}exact absurd (hitsIn_col (by rw [hc]; exact hitsIn_self (by rw [h']; decide))) hn")
        elif s in special:
            L.append(f"{pre}exact reaches_col (by rw [hc]; exact {special[s]} h' "
                     f"(fun h => hn (hitsIn_col (by rw [hc]; exact h))))")
        elif s in after and not in_ind(s):
            L.append(f"{pre}exact reaches_col (by rw [hc]; exact reach_after _ _ rfl (by omega) (by omega) "
                     f"(fun h => hn (hitsIn_col (by rw [hc]; exact h))))")
        else:
            assert in_ind(s) and s in w, (m, avoid, r, s)
            ex = "".join(" " + x for x in extra)
            L.append(f"{pre}exact step _ hc (by omega){ex} (by rw [← hm, h, h']; simp only [w]; omega)")
    return L


PRELUDE = '''import Srscert.Mod16

/-!
# Residue-avoidance theorems for the Collatz map, one per proved line of `graph-claims.txt`

Generated by `research/collatz/srs/lean_gen.py`; do not edit by hand. Each namespace
`C<M>_<classes>` proves `avoid`: every trajectory of `n ≥ 1` that never reaches 1 meets the
classes (mod `M`) infinitely often. The proofs follow the graph argument of
`crates/srscert/src/graph.rs`: the cycle of the 2-adic integer −1 is pinned (`pin`), and every
other edge decreases an integer potential `w (n % M) * n` (`reach`, strong induction).
`Srscert/Mod16.lean` proves 6 and 12 (mod 16) by hand; the generated versions here are
independent re-proofs of the same statements.
-/

namespace Srscert.Collatz

/-- The trajectory of `n` meets one of the classes `A` (mod `M`). -/
def HitsIn (M : Nat) (A : List Nat) (n : Nat) : Prop := ∃ s, iter s n % M ∈ A

theorem hitsIn_iter {M : Nat} {A : List Nat} {k n : Nat} (h : HitsIn M A (iter k n)) :
    HitsIn M A n := by
  obtain ⟨s, hs⟩ := h; exact ⟨k + s, by rw [iter_add]; exact hs⟩

theorem hitsIn_col {M : Nat} {A : List Nat} {n : Nat} (h : HitsIn M A (col n)) : HitsIn M A n :=
  hitsIn_iter (k := 1) h

theorem hitsIn_self {M : Nat} {A : List Nat} {n : Nat} (h : n % M ∈ A) : HitsIn M A n := ⟨0, h⟩

/-- From "avoiding `A` forever means reaching 1" to "never reaching 1 means meeting `A`
infinitely often". -/
theorem avoid_of_reaches {M : Nat} {A : List Nat}
    (hr : ∀ x, 1 ≤ x → ¬ HitsIn M A x → Reaches x) (n : Nat) (hn : 1 ≤ n)
    (hnc : ∀ t, iter t n ≠ 1) : ∀ t, ∃ s, t ≤ s ∧ iter s n % M ∈ A := by
  intro t
  by_cases h : HitsIn M A (iter t n)
  · obtain ⟨s, hs⟩ := h
    exact ⟨t + s, by omega, by rw [iter_add]; exact hs⟩
  · obtain ⟨s, hs⟩ := hr _ (iter_pos t hn) h
    exact absurd (by rw [iter_add]; exact hs) (hnc (t + s))

'''


def main():
    out = [PRELUDE]
    done, skipped = [], []
    for line in open(CLAIMS_FILE):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        mp, k, cls, status = line.split()
        if mp != "C" or status != "proved":
            continue
        avoid = [int(x) for x in cls.split(",")]
        text, sh = gen_claim(int(k), avoid)
        if text is None:
            skipped.append((k, cls, sh))
            continue
        out.append(text)
        done.append((int(k), cls, sh))
    out.append("end Srscert.Collatz\n")
    names = [f"C{1 << k}_" + "_".join(c.split(",")) for k, c, _ in done]
    for nm in names:
        out.append(f"/-- info: 'Srscert.Collatz.{nm}.avoid' depends on axioms: [propext, Classical.choice, Quot.sound] -/")
        out.append(f"#guard_msgs in #print axioms Srscert.Collatz.{nm}.avoid\n")
    sys.stdout.write("\n".join(out))
    print(f"lean_gen: {len(done)} claims generated, skipped {skipped}", file=sys.stderr)
    print("lean_gen: shapes " + " ".join(f"{n}:{s}" for n, (_, _, s) in zip(names, done)), file=sys.stderr)


if __name__ == "__main__":
    main()
