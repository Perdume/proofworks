// Reads lines "f64 HEX" or "f80 SEHEX SIGHEX" and prints `description` of the
// value, as the Swift standard library of the running toolchain formats it.
while let line = readLine() {
  let f = line.split(separator: " ")
  if f.count >= 2 && f[0] == "f64" {
    let x = Double(bitPattern: UInt64(f[1], radix: 16)!)
    print(x.description)
  } else if f.count == 3 && f[0] == "f80" {
    let se = UInt16(f[1], radix: 16)!
    let sig = UInt64(f[2], radix: 16)!
    var x = Float80(0)
    withUnsafeMutableBytes(of: &x) { p in
      p.storeBytes(of: sig.littleEndian, toByteOffset: 0, as: UInt64.self)
      p.storeBytes(of: se.littleEndian, toByteOffset: 8, as: UInt16.self)
    }
    print(x.description)
  } else {
    print("?")
  }
}
