import Lean.Elab.Term
import Lean.Meta.Tactic.BVDecide.LRAT.Trim
import Std.Tactic.BVDecide.LRAT.Parser
import Covarr.Lower.Encode

/-!
`lrat_cert% N t k v` runs the SAT solver while the file is elaborated, the way
`bv_decide` does: it writes `Covarr.Lower.dimacs N t k v` to a temporary file, runs
CaDiCaL (the `cadical` binary shipped next to `lean` in every Lean toolchain),
trims the LRAT refutation with `bv_decide`'s trimmer and returns it as a string
literal.

Nothing here is trusted. The string is only ever used as the certificate argument
of `Std.Tactic.BVDecide.Reflect.verifyCert`, whose soundness theorem
(`verifyCert_correct`) is proved in Lean; a wrong or truncated proof makes the
check return `false` and the build fail. Proofs are produced at build time instead
of being stored in the repository: the largest is about 37 MB of text.
-/

namespace Covarr.Lower

open Lean Elab Term

/-- Seconds CaDiCaL may spend on one instance before the elaboration fails. -/
def satTimeout : Nat := 600

def lratCert (N t k v : Nat) : IO String := do
  let cadical := (← IO.appDir) / "cadical"
  IO.FS.withTempDir fun dir => do
    let cnf := dir / "ca.cnf"
    let proof := dir / "ca.lrat"
    IO.FS.writeFile cnf (dimacs N t k v)
    let out ← IO.Process.output {
      cmd := cadical.toString
      args := #["-q", "-t", toString satTimeout, "--lrat=true", "--binary=false",
        cnf.toString, proof.toString] }
    if out.exitCode != 20 then
      throw <| IO.userError s!"CaDiCaL did not refute CA({N};{t},{k},{v}) (exit code {out.exitCode}; 10 = satisfiable, 0 = timeout)"
    let actions ← IO.ofExcept (Std.Tactic.BVDecide.LRAT.parseLRATProof (← IO.FS.readBinFile proof))
    let trimmed ← IO.ofExcept (Lean.Meta.Tactic.BVDecide.LRAT.trim actions)
    return Std.Tactic.BVDecide.LRAT.lratProofToString trimmed

/-- The trimmed LRAT refutation of `encode N t k v`, as a string literal. -/
elab "lrat_cert%" N:num t:num k:num v:num : term => do
  let cert ← lratCert N.getNat t.getNat k.getNat v.getNat
  return mkStrLit cert

end Covarr.Lower
