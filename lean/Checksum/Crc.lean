import Checksum.Reduce

/-!
# The CRC algorithm misses an error exactly when `synSum p E = 0`

`Spec.lean` defines Hamming distance through remainders (`synSum`) and says in prose that
this is what a CRC check sees. This file proves it for the CRC algorithm itself: a
register of 64 bits, one message bit at a time (most significant bit first), any initial
value and any final XOR. The receiver recomputes the CRC of the received message and
compares it with the received check bits; flipping the codeword bits at the positions `E`
passes that comparison if and only if `synSum p E = 0` (`crc_undetected_iff`). So
`HDAtLeast p (k + 64) h` says exactly that every error of `1 .. h-1` flipped bits in a
codeword with `k` data bits is caught (`crc_detects`).

Positions count from the end of the codeword, as in `Spec.lean`: the last check bit is
position 0, check bit `i` is position `i`, and message bit `j` of a `k`-bit message
(`j = 0` sent first) is position `64 + (k - 1 - j)`. A reflected CRC (CRC-64/XZ, Go,
Redis, NVMe process each byte least significant bit first) is this algorithm on the bits
in the order it reads them, so the same theorems hold for that order of the bits.
-/

namespace Checksum

/-- One message bit into the CRC register (most significant bit first). -/
def crcStep (p reg : Nat) (b : Bool) : Nat :=
  mulx p (reg ^^^ (if b then 2 ^ 63 else 0))

/-- The register after the message `bs`, starting from `r`. -/
def crcReg (p : Nat) : Nat → List Bool → Nat
  | r, [] => r
  | r, b :: bs => crcReg p (crcStep p r b) bs

/-- The CRC of a message: initial register `init`, final XOR `xorout`. -/
def crc (p init xorout : Nat) (msg : List Bool) : Nat :=
  crcReg p init msg ^^^ xorout

/-- The remainder contributed by flipped message bits (first bit = highest position). -/
def msgRem (p : Nat) : List Bool → Nat
  | [] => 0
  | b :: bs => (if b then syn p (64 + bs.length) else 0) ^^^ msgRem p bs

/-- The bit a message bit puts into the register's top position. -/
def bit63 (b : Bool) : Nat := if b then 2 ^ 63 else 0

theorem bit63_xor (x y : Bool) : bit63 (x ^^ y) = bit63 x ^^^ bit63 y := by
  cases x <;> cases y <;> simp [bit63, Nat.xor_self]

theorem crcStep_eq (p r : Nat) (b : Bool) : crcStep p r b = mulx p (r ^^^ bit63 b) := rfl

theorem crcStep_xor (p a b : Nat) (x y : Bool) :
    crcStep p (a ^^^ b) (x ^^ y) = crcStep p a x ^^^ crcStep p b y := by
  rw [crcStep_eq, crcStep_eq, crcStep_eq, ← mulx_xor, bit63_xor]
  congr 1
  ac_rfl

/-- The register is affine: two message streams XOR, register by register. -/
theorem crcReg_xor (p : Nat) : ∀ (ms ds : List Bool) (a b : Nat), ms.length = ds.length →
    crcReg p (a ^^^ b) (List.zipWith (· ^^ ·) ms ds) = crcReg p a ms ^^^ crcReg p b ds
  | [], [], _, _, _ => rfl
  | m :: ms, d :: ds, a, b, h => by
    simp only [List.zipWith_cons_cons, crcReg]
    rw [crcStep_xor]
    exact crcReg_xor p ms ds _ _ (by simpa using h)

theorem mulx_two_pow_63 (p : Nat) : mulx p (2 ^ 63) = syn p 64 := by
  rw [syn_succ, syn_small p 63 (by decide)]

/-- From register `r`, the message `bs` leaves `r · x^|bs|` plus its own remainder. -/
theorem crcReg_eq (p : Nat) : ∀ (bs : List Bool) (r : Nat),
    crcReg p r bs = step p bs.length r ^^^ msgRem p bs
  | [], r => by simp [crcReg, step, msgRem]
  | b :: bs, r => by
    rw [crcReg, crcReg_eq p bs, msgRem, List.length_cons]
    have hstep : crcStep p r b = mulx p r ^^^ (if b then syn p 64 else 0) := by
      rw [crcStep_eq, mulx_xor]
      cases b
      · show mulx p r ^^^ mulx p 0 = mulx p r ^^^ 0
        rw [mulx_zero]
      · show mulx p r ^^^ mulx p (2 ^ 63) = mulx p r ^^^ syn p 64
        rw [mulx_two_pow_63]
    have hshift : step p bs.length (if b then syn p 64 else 0)
        = (if b then syn p (64 + bs.length) else 0) := by
      cases b
      · simp [step_zero]
      · simp [Nat.add_comm 64, syn_add]
    rw [hstep, step_xor, hshift, ← step_one, ← step_add]
    ac_rfl

theorem crcReg_zero (p : Nat) (bs : List Bool) : crcReg p 0 bs = msgRem p bs := by
  rw [crcReg_eq, step_zero, Nat.zero_xor]

theorem xor_left_inj' {a x y : Nat} : a ^^^ x = a ^^^ y ↔ x = y := by
  constructor
  · intro h
    have := congrArg (a ^^^ ·) h
    simp only [← Nat.xor_assoc, Nat.xor_self, Nat.zero_xor] at this
    exact this
  · intro h; rw [h]

/-- The check sees only the error: flipping the message bits `dm` and the check bits `dc`
goes unnoticed iff the flipped message bits have remainder `dc`, whatever the message,
the initial value and the final XOR. -/
theorem undetected_iff (p init xorout : Nat) (msg dm : List Bool)
    (hl : msg.length = dm.length) (dc : Nat) :
    crc p init xorout (List.zipWith (· ^^ ·) msg dm) = crc p init xorout msg ^^^ dc ↔
      msgRem p dm = dc := by
  unfold crc
  have h1 := crcReg_xor p msg dm init 0 hl
  rw [Nat.xor_zero] at h1
  rw [h1, crcReg_zero]
  rw [show (crcReg p init msg ^^^ msgRem p dm) ^^^ xorout
      = (crcReg p init msg ^^^ xorout) ^^^ msgRem p dm by ac_rfl]
  exact xor_left_inj'

/-! ## Error patterns as bit flips -/

/-- `ind f E N = XOR of f q over q < N with q ∈ E`. -/
def ind (f : Nat → Nat) (E : List Nat) : Nat → Nat
  | 0 => 0
  | N + 1 => ind f E N ^^^ (if N ∈ E then f N else 0)

/-- The message bits a pattern flips: entry `j` of a `k`-bit message is position
`64 + (k - 1 - j)`. -/
def maskMsg (E : List Nat) : Nat → List Bool
  | 0 => []
  | k + 1 => decide (64 + k ∈ E) :: maskMsg E k

/-- The check bits a pattern flips, as the value XORed onto the received CRC. -/
def crcMask (E : List Nat) : Nat := ind (2 ^ ·) E 64

theorem maskMsg_length (E : List Nat) : ∀ k, (maskMsg E k).length = k
  | 0 => rfl
  | k + 1 => by simp [maskMsg, maskMsg_length E k]

theorem ind_congr {f g : Nat → Nat} {E E' : List Nat} :
    ∀ N, (∀ q, q < N → f q = g q ∧ (q ∈ E ↔ q ∈ E')) → ind f E N = ind g E' N
  | 0, _ => rfl
  | N + 1, h => by
    simp only [ind]
    rw [ind_congr N (fun q hq => h q (by omega))]
    obtain ⟨hf, hm⟩ := h N (by omega)
    by_cases hN : N ∈ E
    · simp [hN, hm.mp hN, hf]
    · have : N ∉ E' := fun h' => hN (hm.mpr h')
      simp [hN, this]

theorem msgRem_maskMsg (p : Nat) (E : List Nat) :
    ∀ k, ind (syn p) E (64 + k) = ind (syn p) E 64 ^^^ msgRem p (maskMsg E k)
  | 0 => by simp [maskMsg, msgRem]
  | k + 1 => by
    rw [← Nat.add_assoc, ind, msgRem_maskMsg p E k, maskMsg, msgRem, maskMsg_length]
    by_cases h : 64 + k ∈ E <;> simp [h, Nat.xor_assoc] <;> ac_rfl

theorem synSum_perm (p : Nat) {l₁ l₂ : List Nat} (h : l₁.Perm l₂) :
    synSum p l₁ = synSum p l₂ := by
  induction h with
  | nil => rfl
  | cons x _ ih => simp only [synSum, ih]
  | swap x y l => simp only [synSum]; ac_rfl
  | trans _ _ ih₁ ih₂ => exact ih₁.trans ih₂

/-- For a list without repeats below `N`, `synSum` is the indicator sum. -/
theorem synSum_eq_ind (p : Nat) :
    ∀ N (E : List Nat), E.Nodup → (∀ e ∈ E, e < N) → synSum p E = ind (syn p) E N
  | 0, E, _, h => by
    match E, h with
    | [], _ => rfl
    | e :: _, h => exact absurd (h e List.mem_cons_self) (Nat.not_lt_zero e)
  | N + 1, E, hnd, h => by
    by_cases hN : N ∈ E
    · rw [synSum_perm p (List.perm_cons_erase hN), synSum,
        synSum_eq_ind p N (E.erase N) (hnd.erase N) ?_, ind, ite_eq_left hN]
      · rw [Nat.xor_comm]
        congr 1
        apply ind_congr
        intro q hq
        refine ⟨rfl, ?_⟩
        rw [hnd.mem_erase_iff]
        constructor
        · intro hm; exact hm.2
        · intro hm; exact ⟨by omega, hm⟩
      · intro e he
        rw [hnd.mem_erase_iff] at he
        have := h e he.2
        omega
    · rw [synSum_eq_ind p N E hnd ?_, ind, ite_eq_right hN, Nat.xor_zero]
      intro e he
      have := h e he
      have : e ≠ N := fun heq => hN (heq ▸ he)
      omega

theorem crcMask_eq (p : Nat) (E : List Nat) : ind (syn p) E 64 = crcMask E := by
  unfold crcMask
  apply ind_congr
  intro q hq
  exact ⟨syn_small p q hq, Iff.rfl⟩

/-- **The CRC check misses exactly the patterns with `synSum p E = 0`.** Flip the bits at
the positions `E` (no repeats, all inside the `k + 64`-bit codeword) in a transmitted
message and its CRC: the receiver's recomputed CRC matches the received one iff
`synSum p E = 0`. Any `p`, initial value and final XOR. -/
theorem crc_undetected_iff (p init xorout : Nat) (msg : List Bool) (E : List Nat)
    (hnd : E.Nodup) (hlt : ∀ e ∈ E, e < msg.length + 64) :
    crc p init xorout (List.zipWith (· ^^ ·) msg (maskMsg E msg.length)) =
        crc p init xorout msg ^^^ crcMask E ↔ synSum p E = 0 := by
  rw [undetected_iff p init xorout msg _ (maskMsg_length E _).symm]
  rw [synSum_eq_ind p (64 + msg.length) E hnd (fun e he => by have := hlt e he; omega),
    msgRem_maskMsg, crcMask_eq]
  constructor
  · intro h; rw [h, Nat.xor_self]
  · intro h; exact (xor_eq_zero h).symm

/-- `HDAtLeast` means what it says: with `k` data bits, every error of `1 .. h-1` flipped
bits (message or check bits) makes the receiver's CRC comparison fail. -/
theorem crc_detects {p n h : Nat} (H : HDAtLeast p n h) (init xorout : Nat)
    (msg : List Bool) (hn : msg.length + 64 = n) (E : List Nat) (hE : Pattern E)
    (hl : E.length < h) (hlt : ∀ e ∈ E, e < n) :
    crc p init xorout (List.zipWith (· ^^ ·) msg (maskMsg E msg.length)) ≠
      crc p init xorout msg ^^^ crcMask E := by
  intro hc
  have hnd : E.Nodup := hE.2.imp (fun h => Nat.ne_of_lt h)
  rw [crc_undetected_iff p init xorout msg E hnd (fun e he => hn ▸ hlt e he)] at hc
  exact H E hE hl hlt hc

end Checksum
