//! `hash`: non-cryptographic checksums, bit-exact against zlib and Go.
//!
//! These detect accidental corruption and spread keys in hash tables. None of
//! them resists a deliberate collision; they are not a substitute for SHA-2.

/// One checksum.
pub struct Algo {
    /// Name on the command line.
    pub name: &'static str,
    /// Where it is used.
    pub about: &'static str,
    run: fn(&[u8]) -> String,
}

/// Every checksum, in the order `proofkit list` prints them.
pub const ALGOS: &[Algo] = &[
    Algo { name: "crc32", about: "CRC-32 (IEEE): gzip, zip, PNG; equals zlib.crc32", run: |d| format!("{:08x}", checksum::crc32(d)) },
    Algo { name: "crc32c", about: "CRC-32C (Castagnoli): iSCSI, ext4, Btrfs, gRPC", run: |d| format!("{:08x}", checksum::crc32c(d)) },
    Algo { name: "adler32", about: "Adler-32: zlib stream trailer", run: |d| format!("{:08x}", checksum::adler32(d)) },
    Algo { name: "crc64-xz", about: "CRC-64/XZ (ECMA-182): the .xz container", run: |d| format!("{:016x}", checksum::crc64_xz(d)) },
    Algo { name: "fnv1-32", about: "FNV-1, 32-bit", run: |d| format!("{:08x}", fnv::fnv1_32(d)) },
    Algo { name: "fnv1a-32", about: "FNV-1a, 32-bit", run: |d| format!("{:08x}", fnv::fnv1a_32(d)) },
    Algo { name: "fnv1-64", about: "FNV-1, 64-bit", run: |d| format!("{:016x}", fnv::fnv1_64(d)) },
    Algo { name: "fnv1a-64", about: "FNV-1a, 64-bit: Go hash/fnv New64a", run: |d| format!("{:016x}", fnv::fnv1a_64(d)) },
    Algo { name: "fnv1-128", about: "FNV-1, 128-bit", run: |d| format!("{:032x}", fnv::fnv1_128(d)) },
    Algo { name: "fnv1a-128", about: "FNV-1a, 128-bit", run: |d| format!("{:032x}", fnv::fnv1a_128(d)) },
];

/// The checksum of `data` as lowercase hex of the algorithm's full width.
pub fn hash(algo: &str, data: &[u8]) -> Result<String, String> {
    match ALGOS.iter().find(|a| a.name == algo) {
        Some(a) => Ok((a.run)(data)),
        None => {
            let names: Vec<&str> = ALGOS.iter().map(|a| a.name).collect();
            Err(format!("unknown checksum '{algo}' (checksums: {})", names.join(", ")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_values() {
        // The standard "123456789" check values, and FNV's published vectors for "a".
        for (algo, data, want) in [
            ("crc32", &b"123456789"[..], "cbf43926"),
            ("crc32c", b"123456789", "e3069283"),
            ("adler32", b"123456789", "091e01de"),
            ("crc64-xz", b"123456789", "995dc9bbdf1939fa"),
            ("fnv1-32", b"a", "050c5d7e"),
            ("fnv1a-32", b"a", "e40c292c"),
            ("fnv1-64", b"a", "af63bd4c8601b7be"),
            ("fnv1a-64", b"a", "af63dc4c8601ec8c"),
            ("fnv1a-128", b"a", "d228cb696f1a8caf78912b704e4a8964"),
        ] {
            assert_eq!(hash(algo, data).unwrap(), want, "{algo}");
        }
        assert_eq!(hash("fnv1-128", b"").unwrap().len(), 32);
        assert!(hash("sha256", b"").unwrap_err().contains("unknown checksum"));
    }
}
