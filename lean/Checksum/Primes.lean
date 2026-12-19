import Checksum.Order

/-!
# The primes in the orders of `x`

`2^64 - 1 = 3 · 5 · 17 · 257 · 641 · 65537 · 6700417` (Jones, NVMe and ISO: `x` has order
`2^64 - 1`, the generator is primitive) and `2 · 7 · 31 · 151 · 131071 = 8589606914`
(ECMA-182: `g = (x+1)^2 · m1 · m3 · m5 · p17`, with `m1` primitive of degree 15 and `p17`
primitive of degree 17, so the order is `2 · (2^15 - 1) · (2^17 - 1)`).
Each primality proof is trial division up to `√q` in the kernel; the largest
(`6700417`, divisors below 2589) takes a few seconds.
-/

namespace Checksum

theorem isPrime_2 : IsPrime 2 := isPrime_of_check (B := 2) (by decide) (by decide) (by decide +kernel)
theorem isPrime_3 : IsPrime 3 := isPrime_of_check (B := 2) (by decide) (by decide) (by decide +kernel)
theorem isPrime_5 : IsPrime 5 := isPrime_of_check (B := 3) (by decide) (by decide) (by decide +kernel)
theorem isPrime_7 : IsPrime 7 := isPrime_of_check (B := 3) (by decide) (by decide) (by decide +kernel)
theorem isPrime_17 : IsPrime 17 := isPrime_of_check (B := 5) (by decide) (by decide) (by decide +kernel)
theorem isPrime_31 : IsPrime 31 := isPrime_of_check (B := 6) (by decide) (by decide) (by decide +kernel)
theorem isPrime_151 : IsPrime 151 :=
  isPrime_of_check (B := 13) (by decide) (by decide) (by decide +kernel)
theorem isPrime_257 : IsPrime 257 :=
  isPrime_of_check (B := 17) (by decide) (by decide) (by decide +kernel)
theorem isPrime_641 : IsPrime 641 :=
  isPrime_of_check (B := 26) (by decide) (by decide) (by decide +kernel)
theorem isPrime_65537 : IsPrime 65537 :=
  isPrime_of_check (B := 257) (by decide) (by decide) (by decide +kernel)
theorem isPrime_131071 : IsPrime 131071 :=
  isPrime_of_check (B := 363) (by decide) (by decide) (by decide +kernel)
theorem isPrime_6700417 : IsPrime 6700417 :=
  isPrime_of_check (B := 2589) (by decide) (by decide) (by decide +kernel)

/-- The prime factors of `2^64 - 1`. -/
theorem primes_two_pow_64 : ∀ q ∈ [3, 5, 17, 257, 641, 65537, 6700417], IsPrime q := by
  intro q hq
  simp only [List.mem_cons, List.not_mem_nil, or_false] at hq
  rcases hq with rfl | rfl | rfl | rfl | rfl | rfl | rfl
  · exact isPrime_3
  · exact isPrime_5
  · exact isPrime_17
  · exact isPrime_257
  · exact isPrime_641
  · exact isPrime_65537
  · exact isPrime_6700417

/-- The prime factors of `8589606914`, the order of `x` modulo ECMA-182. -/
theorem primes_ecma : ∀ q ∈ [2, 7, 31, 151, 131071], IsPrime q := by
  intro q hq
  simp only [List.mem_cons, List.not_mem_nil, or_false] at hq
  rcases hq with rfl | rfl | rfl | rfl | rfl
  · exact isPrime_2
  · exact isPrime_7
  · exact isPrime_31
  · exact isPrime_151
  · exact isPrime_131071

end Checksum
