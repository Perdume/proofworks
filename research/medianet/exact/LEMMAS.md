# Lemmas behind the exact-synthesis CNFs

Every lower bound in `certs/` is "this CNF is unsatisfiable" (checked DRAT or LRAT proof) plus
the claim that the CNF is satisfiable whenever a small enough circuit exists. This file states
and proves the facts that the second half rests on. Notation: a *circuit* is a fan-in-2
AND/OR straight-line program on inputs x_0..x_{n-1}; size = number of gates; THR_k^n(x) = 1 iff
at least k inputs are 1; s(k, n) = minimum size of a circuit computing THR_k^n. A min/max
program computes the k-th largest of n reals iff, read as an AND/OR circuit, it computes
THR_k^n (0-1 principle), so s(k, n) is also the minimum number of min/max operations.

## L1. Slice principle

A monotone circuit that agrees with THR_k^n on the inputs of weight k-1 and k computes THR_k^n.
*Proof.* An input of weight >= k lies above some weight-k input, where the circuit outputs 1;
one of weight <= k-1 lies below some weight-(k-1) input, where it outputs 0. Monotonicity does
the rest. These C(n,k-1) + C(n,k) inputs are the *care rows*.

## L2. Duality

s(k, n) = s(n-k+1, n). *Proof.* Swapping AND and OR in a circuit for f gives a circuit of the
same size for the dual f*(x) = NOT f(NOT x), and THR_k^n* = THR_{n-k+1}^n. MAJ_n (n odd,
k = (n+1)/2) is self-dual, which is why `maj_cnf.py` may fix the first gate to AND only there.

## L3. Trivial entries

s(1, n) = s(n, n) = n - 1. An OR (AND) chain gives n - 1; a circuit whose output depends on all
n inputs has at least n - 1 fan-in-2 gates (each gate merges at most two connected pieces).

## L4. Normal form (symmetry breaking)

Among all relabelings of the inputs, topological orders of the gates and (for self-dual targets)
AND/OR dualization, take the one whose key sequence (b_i, a_i, t_i) over gates i (operands
a_i < b_i, type t_i) is lexicographically smallest. It satisfies all rules of `maj_cnf.py`:

* colex order of adjacent independent gates: otherwise swapping the two gates makes the sequence
  smaller at the first of the two positions;
* first use of input j is not later than first use of input j+1: otherwise swapping the two
  labels lowers the key of the first gate that reads j+1 and changes no earlier key;
* first gate reads (x_0, x_1): implied by the previous rule;
* first gate is an AND (self-dual targets only): dualization flips every type, and the smaller
  of the two sequences has t = AND at the first gate.

The rules *no dead gates* and *no two nodes equal on the care rows, no constant gate* hold in
every minimum circuit (L1 makes merging two nodes that agree on the care rows safe). Because they
exclude padded circuits, a lower bound G needs every h < G refuted, which the certificates do.

## L5. Restriction counting (`maj_cnf.py --restrict`)

Fix a set F of inputs to constants c with o ones. Let R(F, c) be the care rows of THR_k^n that
agree with c. They are exactly the care rows of THR_{k-o}^{n-|F|} on the free inputs.

On R(F, c) call a gate *new* if its value vector there is not constant, differs from every free
input and differs from every earlier gate.

**Claim.** In any circuit computing THR_k^n with h gates, at least s(k-o, n-|F|) gates are new
on R(F, c), whenever 1 <= k-o <= n-|F| and n-|F| >= 2.

*Proof.* Group gates by their value vector on R(F, c). The new gates are exactly the first gate
of each group that is not constant and not equal to a free input. Build a circuit on the free
inputs from the new gates only: wire each new gate j = op(a, b) to the representative of a and
of b (the constant, the free input, or the first gate with the same vector; always earlier than
j). If a representative were a constant or both operands had the same representative, gate j
would itself be constant or equal to an earlier node, so it would not be new; hence the result is
a valid fan-in-2 monotone circuit, and every new gate keeps its vector on R(F, c). The output
gate's vector is THR_{k-o}^{n-|F|} on its care rows, which is neither constant nor a single
input, so its group has a new gate. By L1 the new circuit computes THR_{k-o}^{n-|F|}, so it has
at least s(k-o, n-|F|) gates.

So the cardinality constraint "at least s(...) of the new-indicators are true" (with
new-indicators that imply the three "differs" conditions) removes no circuit that computes
THR_k^n. When s(...) > h the CNF gets a unit contradiction. The table may contain only proven
lower bounds; `certs/THR_table.md` lists each entry with the certificate it comes from, and
`check_certs.py` fails if the table of a record has an entry that no record proves.

**Selector-level form (`--structural`).** The same fact, stated on operand choices so that it
fires before any value is fixed: on R(F, c) a fixed input is a constant b. Call a gate *absorbed*
if it is an AND (b = 0) or OR (b = 1) that reads a fixed input or an absorbed gate; by induction an
absorbed gate is the constant b on R(F, c). A gate that reads a fixed input or an absorbed gate is
constant or equal to its other operand on R(F, c), so it is not new. The CNF has one indicator
per (fixed input, gate) that is forced true for absorbed gates, and clauses "reads a fixed input
or an absorbed gate => not new". A real circuit satisfies them with the indicators set exactly on
the absorbed gates, so no circuit is removed.

**Sanity checks.** `restrict_profile.py` counts the new gates of known circuits under every 1-
and 2-input restriction; every count is at or above the table value (median7: 15..17 new gates
under one fixed input, 10..12 under two; median5_exact: 7 and 2/4). On MAJ_5 the restricted
encoding still finds the 10-gate circuits at h = 10 (rdepth 1 and 2), and the THR values for
n <= 5 come out the same with and without restrictions.

## L6. Cube-and-conquer (`cube_prove.py`)

If base AND cube_i is unsatisfiable for every cube i, and base AND (NOT cube_1) AND ... AND
(NOT cube_m) is unsatisfiable, then base is unsatisfiable: a model of base satisfies some cube
(else it satisfies the cover CNF). All m + 1 refutations are checked proofs.
