import Checksum.Crc
import Checksum.Ecma
import Checksum.Jones
import Checksum.Nvme
import Checksum.Iso

/-!
# The model computes the catalogued CRC-64s

`crc` (`Crc.lean`) is the textbook bit-serial algorithm, and the tables are about four
generators. This file pins the two together: run on the catalogue's check message
`"123456789"`, the model reproduces the check value of every catalogued CRC-64 built on
those generators (Greg Cook's RevEng catalogue; `crates/checksum` tests the same values).
The comparisons are kernel computations (`decide +kernel`), so these are theorems.

A reflected CRC (`refin = refout = true`: CRC-64/XZ, which is Go's `crc64.ECMA`, Go's
`crc64.ISO`, Redis, NVMe) reads each byte least significant bit first and reverses the
register at the end (`crcBytesRefl`): the same register, fed the bits in another order.
-/

namespace Checksum

/-- The bits of a byte, most significant first. -/
def bitsMsb (b : Nat) : List Bool := [7, 6, 5, 4, 3, 2, 1, 0].map b.testBit

/-- The bits of a byte, least significant first. -/
def bitsLsb (b : Nat) : List Bool := [0, 1, 2, 3, 4, 5, 6, 7].map b.testBit

/-- The 64 bits of `u` in reverse order. -/
def rev64 (u : Nat) : Nat :=
  (List.range 64).foldl (fun acc i => 2 * acc + if u.testBit i then 1 else 0) 0

/-- A CRC with `refin = refout = false`, on a message of bytes. -/
def crcBytes (p init xorout : Nat) (msg : List Nat) : Nat :=
  crc p init xorout (msg.flatMap bitsMsb)

/-- A CRC with `refin = refout = true`, on a message of bytes. -/
def crcBytesRefl (p init xorout : Nat) (msg : List Nat) : Nat :=
  rev64 (crcReg p init (msg.flatMap bitsLsb)) ^^^ xorout

/-- `"123456789"`, the catalogue's check message. -/
def checkMsg : List Nat := [0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39]

/-- All 64 bits set. -/
def ones : Nat := 2 ^ 64 - 1

/-- CRC-64/ECMA-182: init 0, xorout 0, not reflected. -/
theorem check_ecma182 : crcBytes Ecma.p 0 0 checkMsg = 0x6c40df5f0b497347 := by
  decide +kernel

/-- CRC-64/WE: the ECMA-182 generator, init and xorout all ones, not reflected. -/
theorem check_we : crcBytes Ecma.p ones ones checkMsg = 0x62ec59e3f1a4f00a := by
  decide +kernel

/-- CRC-64/XZ (Go `crc64.ECMA`): the ECMA-182 generator, init and xorout all ones,
reflected. -/
theorem check_xz : crcBytesRefl Ecma.p ones ones checkMsg = 0x995dc9bbdf1939fa := by
  decide +kernel

/-- CRC-64/REDIS: the Jones generator, init 0, xorout 0, reflected. -/
theorem check_redis : crcBytesRefl Jones.p 0 0 checkMsg = 0xe9c6d914c4b8d9ca := by
  decide +kernel

/-- CRC-64/NVME: the NVMe (Rocksoft) generator, init and xorout all ones, reflected. -/
theorem check_nvme : crcBytesRefl Nvme.p ones ones checkMsg = 0xae8b14860a799888 := by
  decide +kernel

/-- CRC-64/GO-ISO (Go `crc64.ISO`): the ISO generator, init and xorout all ones,
reflected. -/
theorem check_go_iso : crcBytesRefl Iso.p ones ones checkMsg = 0xb90956c775a41001 := by
  decide +kernel

end Checksum
