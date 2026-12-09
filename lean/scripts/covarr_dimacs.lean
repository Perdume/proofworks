import Covarr.Lower.Encode

/-! Print `Covarr.Lower.dimacs N t k v` (the CNF of `Covarr.Lower.encode`) to stdout.
usage: lake env lean --run scripts/covarr_dimacs.lean N t k v -/

def main (args : List String) : IO UInt32 := do
  match args.map String.toNat? with
  | [some N, some t, some k, some v] =>
    IO.print (Covarr.Lower.dimacs N t k v)
    return 0
  | _ =>
    IO.eprintln "usage: covarr_dimacs.lean N t k v"
    return 2
